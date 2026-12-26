/**
 * Cloud Account (1-click Google Sign-In via `dorabora_nmh`), Firebase Auth
 * token refresh via Hosting `/__/firebase/init.json`, Terms consent, and
 * BigQuery batch telemetry sync + Activity Overview.
 */

import { sampleTelemetryAndQuotaTick } from './blocking_dnr.js';
import { NATIVE_HOST, sendDaemonRpc } from './daemon_rpc.js';
import {
  buildStatsOverviewQuery,
  DEFAULT_CLOUD_API_URL,
  FETCH_TIMEOUT_MS,
  FIREBASE_INIT_JSON_URL,
  isAllowedCloudApiUrl,
  isTransientNetworkError,
  normalizeCloudApiUrl,
  REQUIRED_TERMS_VERSION,
} from './net_guards.js';

let cachedFirebaseApiKey = '';

const AUTH_DB_NAME = 'dorabora_trusted_auth';
const AUTH_STORE_NAME = 'kv';

function openTrustedAuthDb() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(AUTH_DB_NAME, 1);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(AUTH_STORE_NAME)) {
        db.createObjectStore(AUTH_STORE_NAME);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

async function readTrustedCloudAuth() {
  try {
    const db = await openTrustedAuthDb();
    const val = await new Promise((resolve, reject) => {
      const tx = db.transaction(AUTH_STORE_NAME, 'readonly');
      const r = tx.objectStore(AUTH_STORE_NAME).get('cloudAuth');
      r.onsuccess = () => resolve(r.result || null);
      r.onerror = () => reject(r.error);
    });
    db.close();
    if (val) return val;
  } catch {}
  // One-time migration from legacy chrome.storage.local (immediately purged afterwards).
  const legacy = await chrome.storage.local.get('cloudAuth');
  if (legacy?.cloudAuth) {
    await writeTrustedCloudAuth(legacy.cloudAuth);
    await chrome.storage.local.remove('cloudAuth');
    return legacy.cloudAuth;
  }
  return null;
}

async function writeTrustedCloudAuth(authObj) {
  try {
    const db = await openTrustedAuthDb();
    await new Promise((resolve, reject) => {
      const tx = db.transaction(AUTH_STORE_NAME, 'readwrite');
      if (authObj) {
        tx.objectStore(AUTH_STORE_NAME).put(authObj, 'cloudAuth');
      } else {
        tx.objectStore(AUTH_STORE_NAME).delete('cloudAuth');
      }
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
    db.close();
  } catch {}
}

export async function clearCloudAuthStorage() {
  await writeTrustedCloudAuth(null);
  await chrome.storage.local.remove(['cloudAuth', 'cloudLastSyncError']);
}

async function resolveCoreCloudDefaults() {
  const hostInfo = await sendDaemonRpc({ nmh_op: 'nmh_host_info' });
  return {
    hostInfo,
    defaultApiUrl:
      typeof hostInfo?.defaultCloudApiUrl === 'string' &&
      hostInfo.defaultCloudApiUrl
        ? hostInfo.defaultCloudApiUrl
        : DEFAULT_CLOUD_API_URL,
    requiredTermsVersion:
      typeof hostInfo?.requiredTermsVersion === 'string' &&
      hostInfo.requiredTermsVersion
        ? hostInfo.requiredTermsVersion
        : REQUIRED_TERMS_VERSION,
  };
}

function resolveDesktopPlatform(hostInfo) {
  const p = String(hostInfo?.osPlatform || '').toLowerCase();
  if (p === 'macos' || p === 'windows') return p;
  return 'linux';
}

export async function getOrCreateDeviceId(prefetchedHostInfo = null) {
  const { cloudDeviceId } = await chrome.storage.local.get('cloudDeviceId');
  if (typeof cloudDeviceId === 'string' && cloudDeviceId.length >= 8) {
    return cloudDeviceId;
  }
  const hostInfo =
    prefetchedHostInfo || (await sendDaemonRpc({ nmh_op: 'nmh_host_info' }));
  const osPlat = resolveDesktopPlatform(hostInfo);
  const rawHost = String(hostInfo?.hostname || 'pc')
    .toLowerCase()
    .replace(/[^a-z0-9-]/g, '')
    .slice(0, 20);
  const randBytes = new Uint8Array(6);
  crypto.getRandomValues(randBytes);
  const hex = Array.from(randBytes, (b) =>
    b.toString(16).padStart(2, '0'),
  ).join('');
  const created = `${osPlat}-${rawHost || 'pc'}-${hex}`;
  await chrome.storage.local.set({ cloudDeviceId: created });
  return created;
}

export async function getCloudState(defaultApiUrl = DEFAULT_CLOUD_API_URL) {
  const [auth, stored] = await Promise.all([
    readTrustedCloudAuth(),
    chrome.storage.local.get([
      'cloudPrefs',
      'cloudLastSyncMs',
      'cloudLastSyncError',
      'cloudQueuedEvents',
    ]),
  ]);
  const prefs = {
    apiUrl: defaultApiUrl,
    telemetryEnabled: true,
    capturePageTitles: true,
    excludedDomains: [],
    termsAcceptedVersion: null,
    ...(stored.cloudPrefs || {}),
  };
  prefs.apiUrl = normalizeCloudApiUrl(prefs.apiUrl, defaultApiUrl);
  return {
    auth,
    prefs,
    lastSyncMs: stored.cloudLastSyncMs || null,
    lastSyncError: stored.cloudLastSyncError || null,
    queuedEvents:
      typeof stored.cloudQueuedEvents === 'number'
        ? stored.cloudQueuedEvents
        : 0,
  };
}

export async function pushTelemetryConfigToDaemon() {
  const { hostInfo, defaultApiUrl, requiredTermsVersion } =
    await resolveCoreCloudDefaults();
  const deviceId = await getOrCreateDeviceId(hostInfo);
  const { auth, prefs } = await getCloudState(defaultApiUrl);
  const focusInfo = await sendDaemonRpc({
    nmh_op: 'nmh_desktop_focus_status',
  });
  const enabled = Boolean(
    auth?.uid && prefs.termsAcceptedVersion === requiredTermsVersion,
  );
  const resp = await sendDaemonRpc({
    op: 'set_telemetry_config',
    device_id: deviceId,
    focus_file_path:
      typeof focusInfo?.focusFilePath === 'string'
        ? focusInfo.focusFilePath
        : null,
    timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
    config: {
      enabled,
      capturePageTitles: true,
      excludedDomains: [],
    },
  });
  if (typeof resp?.queued_count === 'number') {
    await chrome.storage.local.set({ cloudQueuedEvents: resp.queued_count });
  }
}

export async function buildCloudStatus() {
  const { hostInfo, defaultApiUrl, requiredTermsVersion } =
    await resolveCoreCloudDefaults();
  const deviceId = await getOrCreateDeviceId(hostInfo);
  const { auth, prefs, lastSyncMs, lastSyncError, queuedEvents } =
    await getCloudState(defaultApiUrl);
  const focusInfo = await sendDaemonRpc({
    nmh_op: 'nmh_desktop_focus_status',
  });
  return {
    signedIn: Boolean(auth?.uid),
    uid: auth?.uid || null,
    email: auth?.email || null,
    deviceId,
    apiUrl: normalizeCloudApiUrl(prefs.apiUrl, defaultApiUrl),
    telemetryEnabled: Boolean(prefs.telemetryEnabled),
    capturePageTitles: true,
    excludedDomains: [],
    queuedEvents,
    lastSyncMs,
    lastSyncError,
    usageAccessGranted: true,
    desktopFocusGranted: focusInfo?.desktopFocusGranted ?? true,
    desktopFocusNeedsRelogin: Boolean(focusInfo?.desktopFocusNeedsRelogin),
    termsAcceptedVersion: prefs.termsAcceptedVersion || null,
    requiredTermsVersion,
    isDefaultBrowser: Boolean(focusInfo?.isDefaultBrowser),
  };
}

export async function broadcastCloudStatus() {
  const status = await buildCloudStatus();
  chrome.runtime
    .sendMessage({ type: 'cloud_status_changed', payload: status })
    .catch(() => {});
  return status;
}

async function resolveFirebaseWebApiKey() {
  if (cachedFirebaseApiKey) return cachedFirebaseApiKey;
  const { firebaseWebApiKey } =
    await chrome.storage.local.get('firebaseWebApiKey');
  if (typeof firebaseWebApiKey === 'string' && firebaseWebApiKey.length >= 20) {
    cachedFirebaseApiKey = firebaseWebApiKey;
    return cachedFirebaseApiKey;
  }
  const res = await fetch(FIREBASE_INIT_JSON_URL, {
    signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
  });
  const json = await res.json().catch(() => ({}));
  const key = typeof json?.apiKey === 'string' ? json.apiKey.trim() : '';
  if (!res.ok || key.length < 20) {
    throw new Error(`Could not fetch Firebase Web config (${res.status})`);
  }
  cachedFirebaseApiKey = key;
  await chrome.storage.local.set({ firebaseWebApiKey: key });
  return key;
}

export async function getFreshIdToken() {
  const { auth } = await getCloudState();
  if (!auth?.refreshToken || !auth?.uid) return null;
  if (auth.idToken && auth.expiresAtMs && Date.now() < auth.expiresAtMs) {
    return auth.idToken;
  }
  const apiKey = await resolveFirebaseWebApiKey();
  const res = await fetch(
    `https://securetoken.googleapis.com/v1/token?key=${encodeURIComponent(apiKey)}`,
    {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        grant_type: 'refresh_token',
        refresh_token: auth.refreshToken,
      }),
      signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
    },
  );
  const json = await res.json().catch(() => ({}));
  if (!res.ok || !json.id_token) {
    throw new Error(
      json?.error?.message || `Token refresh failed (${res.status})`,
    );
  }
  const updatedAuth = {
    ...auth,
    idToken: json.id_token,
    refreshToken: json.refresh_token || auth.refreshToken,
    expiresAtMs:
      Date.now() + Math.max(60, Number(json.expires_in || 3600) - 120) * 1000,
  };
  await writeTrustedCloudAuth(updatedAuth);
  return updatedAuth.idToken;
}

async function registerCloudDevice() {
  const { hostInfo, defaultApiUrl } = await resolveCoreCloudDefaults();
  const { auth, prefs } = await getCloudState(defaultApiUrl);
  if (!auth?.uid) return;
  const api = normalizeCloudApiUrl(prefs.apiUrl, defaultApiUrl);
  try {
    const token = await getFreshIdToken();
    if (!token) return;
    const deviceId = await getOrCreateDeviceId(hostInfo);
    const manifest = chrome.runtime.getManifest();
    const res = await fetch(`${api}/v1/devices/register`, {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        authorization: `Bearer ${token}`,
      },
      body: JSON.stringify({
        deviceId,
        name: hostInfo?.hostname || 'Desktop',
        platform: resolveDesktopPlatform(hostInfo),
        osVersion: hostInfo?.osVersion || 'Desktop',
        appVersion: manifest.version,
        timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
      }),
      signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
    });
    const json = await res.json().catch(() => null);
    if (res.ok && json?.user?.termsAcceptedVersion) {
      await chrome.storage.local.set({
        cloudPrefs: {
          ...prefs,
          telemetryEnabled: true,
          capturePageTitles: true,
          termsAcceptedVersion: String(json.user.termsAcceptedVersion).trim(),
        },
      });
      await pushTelemetryConfigToDaemon();
    }
  } catch {}
}

export async function signInWithGoogleNativeTab(senderTab) {
  const oauthResult = await new Promise((resolve, reject) => {
    let authTabId = null;
    let settled = false;
    const port = chrome.runtime.connectNative(NATIVE_HOST);

    const finish = (err, data) => {
      if (settled) return;
      settled = true;
      try {
        port.disconnect();
      } catch {}
      if (authTabId !== null) {
        chrome.tabs.remove(authTabId).catch(() => {});
      }
      if (senderTab?.id) {
        chrome.tabs.update(senderTab.id, { active: true }).catch(() => {});
      }
      if (err) reject(err);
      else resolve(data);
    };

    port.onMessage.addListener((msg) => {
      if (!msg || typeof msg !== 'object') return;
      if (
        msg.status === 'oauth_listening' &&
        typeof msg.auth_url === 'string'
      ) {
        chrome.tabs
          .create({ url: msg.auth_url, active: true })
          .then((created) => {
            authTabId = created?.id ?? null;
          })
          .catch((e) => finish(e));
      } else if (msg.status === 'oauth_complete') {
        finish(null, msg);
      } else if (msg.status === 'error') {
        finish(new Error(msg.message || 'Google Sign-In failed'));
      }
    });

    port.onDisconnect.addListener(() => {
      const lastErr = chrome.runtime.lastError;
      finish(new Error(lastErr?.message || 'Google Sign-In cancelled'));
    });

    port.postMessage({ nmh_op: 'nmh_oauth_listen' });
  });

  const { prefs } = await getCloudState();
  await writeTrustedCloudAuth({
    uid: String(oauthResult.uid),
    email: String(oauthResult.email || ''),
    refreshToken: String(oauthResult.refreshToken),
    idToken: String(oauthResult.idToken || ''),
    expiresAtMs: Date.now() + 50 * 60 * 1000,
  });
  await chrome.storage.local.set({
    cloudPrefs: {
      ...prefs,
      telemetryEnabled: true,
    },
    cloudLastSyncError: null,
  });

  await pushTelemetryConfigToDaemon();
  await registerCloudDevice();
  return broadcastCloudStatus();
}

export async function acceptCloudTerms(rawVersion) {
  const { defaultApiUrl, requiredTermsVersion } =
    await resolveCoreCloudDefaults();
  const { auth, prefs } = await getCloudState(defaultApiUrl);
  const version = String(rawVersion || '').trim() || requiredTermsVersion;
  const nextPrefs = {
    ...prefs,
    termsAcceptedVersion: version,
    telemetryEnabled: true,
  };
  await chrome.storage.local.set({ cloudPrefs: nextPrefs });
  await pushTelemetryConfigToDaemon();
  if (auth?.uid) {
    const api = normalizeCloudApiUrl(nextPrefs.apiUrl, defaultApiUrl);
    getFreshIdToken()
      .then((token) =>
        token
          ? fetch(`${api}/v1/profile`, {
              method: 'PATCH',
              headers: {
                'content-type': 'application/json',
                authorization: `Bearer ${token}`,
              },
              body: JSON.stringify({
                timezone:
                  Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
                telemetryEnabled: true,
                capturePageTitles: true,
                excludedDomains: [],
                termsAcceptedVersion: version,
              }),
              signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
            })
          : null,
      )
      .catch(() => {});
  }
  return broadcastCloudStatus();
}

export async function updateCloudPrefs(patch = {}) {
  const { defaultApiUrl } = await resolveCoreCloudDefaults();
  const { prefs } = await getCloudState(defaultApiUrl);
  const nextPrefs = { ...prefs };
  if (typeof patch.apiUrl === 'string') {
    const clean = patch.apiUrl.trim().replace(/\/+$/, '');
    if (isAllowedCloudApiUrl(clean)) {
      nextPrefs.apiUrl = clean || defaultApiUrl;
    }
  }
  if (typeof patch.telemetryEnabled === 'boolean') {
    nextPrefs.telemetryEnabled = patch.telemetryEnabled;
  }
  await chrome.storage.local.set({ cloudPrefs: nextPrefs });
  await pushTelemetryConfigToDaemon();
  return broadcastCloudStatus();
}

export async function syncTelemetryToCloud() {
  const { hostInfo, defaultApiUrl, requiredTermsVersion } =
    await resolveCoreCloudDefaults();
  const { auth, prefs } = await getCloudState(defaultApiUrl);
  if (!auth?.uid || prefs.termsAcceptedVersion !== requiredTermsVersion) {
    return buildCloudStatus();
  }
  const api = normalizeCloudApiUrl(prefs.apiUrl, defaultApiUrl);
  try {
    await sampleTelemetryAndQuotaTick();
    await sendDaemonRpc({ op: 'flush_telemetry' });
    const token = await getFreshIdToken();
    if (!token) return buildCloudStatus();
    const deviceId = await getOrCreateDeviceId(hostInfo);
    const manifest = chrome.runtime.getManifest();

    for (let round = 0; round < 10; round++) {
      const batchResp = await sendDaemonRpc({
        op: 'peek_telemetry_batch',
        max: 500,
      });
      const events = Array.isArray(batchResp?.events) ? batchResp.events : [];
      const queuedCount =
        typeof batchResp?.queued_count === 'number'
          ? batchResp.queued_count
          : 0;
      await chrome.storage.local.set({ cloudQueuedEvents: queuedCount });
      if (events.length === 0) break;

      const res = await fetch(`${api}/v1/activity/sync`, {
        method: 'POST',
        headers: {
          'content-type': 'application/json',
          authorization: `Bearer ${token}`,
        },
        body: JSON.stringify({
          deviceId,
          platform: resolveDesktopPlatform(hostInfo),
          appVersion: manifest.version,
          osVersion: hostInfo?.osVersion || 'Desktop',
          events,
        }),
        signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
      });
      const json = await res.json().catch(() => ({}));
      if (!res.ok) {
        if (res.status === 400) {
          const dropIds = events.map((e) => e.eventId);
          const ackResp = await sendDaemonRpc({
            op: 'ack_telemetry_events',
            event_ids: dropIds,
          });
          await chrome.storage.local.set({
            cloudQueuedEvents:
              typeof ackResp?.queued_count === 'number'
                ? ackResp.queued_count
                : 0,
          });
          continue;
        }
        throw new Error(json?.error || `HTTP ${res.status}`);
      }
      const acceptedIds = Array.isArray(json.acceptedIds)
        ? json.acceptedIds
        : events.map((e) => e.eventId);
      const ackResp = await sendDaemonRpc({
        op: 'ack_telemetry_events',
        event_ids: acceptedIds,
      });
      await chrome.storage.local.set({
        cloudQueuedEvents:
          typeof ackResp?.queued_count === 'number'
            ? ackResp.queued_count
            : 0,
      });
      if (events.length < 500) break;
    }

    await chrome.storage.local.set({
      cloudLastSyncMs: Date.now(),
      cloudLastSyncError: null,
    });
  } catch (err) {
    await chrome.storage.local.set({
      cloudLastSyncError: isTransientNetworkError(err)
        ? 'Offline (will retry)'
        : err instanceof Error
          ? err.message
          : String(err),
    });
  }
  return broadcastCloudStatus();
}

export async function fetchCloudStatsOverview({
  days = 7,
  platform = 'all',
  flush = false,
} = {}) {
  const { defaultApiUrl } = await resolveCoreCloudDefaults();
  const { auth, prefs } = await getCloudState(defaultApiUrl);
  const api = normalizeCloudApiUrl(prefs.apiUrl, defaultApiUrl);
  if (!auth?.uid) {
    throw new Error('Sign in with Google in Settings to view activity stats');
  }
  if (flush) {
    await syncTelemetryToCloud().catch(() => {});
  }
  const token = await getFreshIdToken();
  if (flush) {
    await fetch(`${api}/v1/stats/flush`, {
      method: 'POST',
      headers: { authorization: `Bearer ${token}` },
      signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
    }).catch(() => {});
  }
  const qs = buildStatsOverviewQuery({ days, platform });
  const res = await fetch(`${api}/v1/stats/overview?${qs}`, {
    headers: { authorization: `Bearer ${token}` },
    signal: AbortSignal.timeout(15_000),
  });
  const json = await res.json().catch(() => ({}));
  if (!res.ok || !json.ok) {
    throw new Error(
      json?.error || `Stats request failed (HTTP ${res.status})`,
    );
  }
  return json;
}

const VALID_CLOUD_LIST_ID = /^lst_[a-z0-9]{16,32}$/;

function formatCloudListsError(json, status) {
  const code = String(json?.error || '');
  if (code === 'verified_email_required') {
    return 'A verified Google email address is required to publish public lists';
  }
  if (code === 'list_not_found') {
    return 'List not found or private';
  }
  const fieldMsg =
    json?.details?.formErrors?.[0] ||
    Object.values(json?.details?.fieldErrors || {}).flat?.()[0];
  if (typeof fieldMsg === 'string' && fieldMsg) {
    return fieldMsg;
  }
  return code || `Cloud lists request failed (HTTP ${status})`;
}

export async function callCloudListsApi(action, payload = {}) {
  const { defaultApiUrl } = await resolveCoreCloudDefaults();
  const { auth, prefs } = await getCloudState(defaultApiUrl);
  const api = normalizeCloudApiUrl(prefs.apiUrl, defaultApiUrl);

  const needsAuth =
    action === 'list_mine' ||
    action === 'publish_list' ||
    action === 'delete_list';

  let token = null;
  if (needsAuth) {
    if (!auth?.uid) {
      throw new Error('Sign in with Google in Account to sync or publish lists');
    }
    token = await getFreshIdToken();
    if (!token) {
      throw new Error('Sign in with Google in Account to sync or publish lists');
    }
  } else if (auth?.uid) {
    token = await getFreshIdToken().catch(() => null);
  }

  const headers = {};
  if (token) {
    headers.authorization = `Bearer ${token}`;
  }

  let url = '';
  let method = 'GET';
  let bodyStr = undefined;

  if (action === 'list_public') {
    const sort = payload?.sort === 'recent' ? 'recent' : 'popular';
    const q = String(payload?.q || '').trim().slice(0, 80);
    const limit = Math.min(60, Math.max(1, Number(payload?.limit || 30)));
    const qs = new URLSearchParams({ sort, limit: String(limit) });
    if (q) qs.set('q', q);
    url = `${api}/v1/lists/public?${qs.toString()}`;
  } else if (action === 'list_mine') {
    url = `${api}/v1/lists/mine`;
  } else if (action === 'get_list') {
    const id = String(payload?.cloudId || '').trim();
    if (!VALID_CLOUD_LIST_ID.test(id)) {
      throw new Error('Invalid Dorabora list link or ID');
    }
    url = `${api}/v1/lists/${encodeURIComponent(id)}`;
  } else if (action === 'import_list') {
    const id = String(payload?.cloudId || '').trim();
    if (!VALID_CLOUD_LIST_ID.test(id)) {
      throw new Error('Invalid Dorabora list link or ID');
    }
    method = 'POST';
    url = `${api}/v1/lists/${encodeURIComponent(id)}/import`;
    headers['content-type'] = 'application/json';
    bodyStr = '{}';
  } else if (action === 'publish_list') {
    method = 'POST';
    url = `${api}/v1/lists`;
    headers['content-type'] = 'application/json';
    bodyStr = JSON.stringify(payload || {});
  } else if (action === 'delete_list') {
    const id = String(payload?.cloudId || '').trim();
    if (!VALID_CLOUD_LIST_ID.test(id)) {
      throw new Error('Invalid Dorabora list ID');
    }
    method = 'POST';
    url = `${api}/v1/lists/${encodeURIComponent(id)}/delete`;
    headers['content-type'] = 'application/json';
    bodyStr = '{}';
  } else if (action === 'check_updates') {
    method = 'POST';
    url = `${api}/v1/lists/check-updates`;
    headers['content-type'] = 'application/json';
    bodyStr = JSON.stringify({ items: Array.isArray(payload?.items) ? payload.items : [] });
  } else {
    throw new Error(`Unsupported cloud lists action: ${action}`);
  }

  const res = await fetch(url, {
    method,
    headers,
    ...(bodyStr !== undefined ? { body: bodyStr } : {}),
    signal: AbortSignal.timeout(FETCH_TIMEOUT_MS),
  });
  const json = await res.json().catch(() => ({}));
  if (!res.ok || !json?.ok) {
    throw new Error(formatCloudListsError(json, res.status));
  }
  return json;
}
