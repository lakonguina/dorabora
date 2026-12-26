/**
 * DeclarativeNetRequest rule synchronization, exempt loopback proxy wiring,
 * authoritative `check_url` navigation enforcement, and active-tab quota +
 * telemetry sampling for Pure Chromium.
 */

import { blockedPageUrl, sendDaemonRpc } from './daemon_rpc.js';
import { buildDnrRulesFromPatterns } from './net_guards.js';

/**
 * Configures Chrome's proxy settings when `dorabora_daemon` runs its exempt
 * loopback proxy, allowing feed-controlled sites (e.g. YouTube with Shorts
 * hidden) to resolve past `/etc/hosts`.
 */
export async function syncDaemonProxyConfig() {
  const resp = await sendDaemonRpc({ op: 'get_proxy_info' });
  const proxyUrl = resp?.status === 'proxy_info' ? resp.proxy_url : null;
  const { activeProxyUrl = null } =
    await chrome.storage.session.get('activeProxyUrl');
  if (proxyUrl === activeProxyUrl) return;

  if (typeof proxyUrl === 'string' && proxyUrl.startsWith('http://')) {
    try {
      const u = new URL(proxyUrl);
      await chrome.proxy.settings.set({
        value: {
          mode: 'fixed_servers',
          rules: {
            singleProxy: {
              scheme: 'http',
              host: u.hostname,
              port: Number(u.port),
            },
            bypassList: ['localhost', '127.0.0.1', '[::1]'],
          },
        },
        scope: 'regular',
      });
      await chrome.storage.session.set({ activeProxyUrl: proxyUrl });
    } catch {}
  } else {
    try {
      await chrome.proxy.settings.clear({ scope: 'regular' });
      await chrome.storage.session.set({ activeProxyUrl: null });
    } catch {}
  }
}

const REMOTE_COSMETICS_URL =
  'https://raw.githubusercontent.com/lakonguina/dorabora/main/cosmetics.json';
const REMOTE_COSMETICS_TTL_MS = 24 * 3_600_000;

let lastAppliedWebKey = null;
let lastAppliedCosmeticsKey = null;
let lastKnownHasQuotas = true;
let lastKnownHasPending = true;
let lastQueuedCount = null;
let lastRemoteFetchMs = 0;
const recentUrlChecks = new Map();

async function maybeRefreshRemoteCosmetics(enabled) {
  if (!enabled) return;
  const now = Date.now();
  if (now - lastRemoteFetchMs < REMOTE_COSMETICS_TTL_MS) return;
  lastRemoteFetchMs = now;
  try {
    const res = await fetch(REMOTE_COSMETICS_URL, {
      cache: 'no-cache',
      signal: AbortSignal.timeout(8_000),
    });
    if (!res.ok) return;
    const parsed = await res.json();
    const rawRules = Array.isArray(parsed?.rules) ? parsed.rules : [];
    const safeRules = rawRules
      .filter((r) => r && typeof r.host === 'string' && r.host.length <= 255)
      .slice(0, 500)
      .map((r) => ({
        host: r.host.trim().toLowerCase(),
        ...(typeof r.path === 'string' ? { path: r.path.slice(0, 256) } : {}),
        ...(typeof r.css === 'string' ? { css: r.css.slice(0, 16384) } : {}),
        ...(Array.isArray(r.selectors)
          ? {
              selectors: r.selectors
                .filter((s) => typeof s === 'string' && s.length <= 512)
                .slice(0, 100),
            }
          : {}),
      }));
    await chrome.storage.local.set({ remoteCosmeticsRules: safeRules });
  } catch {}
}

/**
 * Syncs `blocked_web`, `enabled_elements`, and `remote_cosmetics_enabled` from
 * `dorabora_core` Snapshot into `chrome.declarativeNetRequest` and storage,
 * skipping LevelDB writes and DNR re-indexing when rules have not changed.
 */
export async function applySnapshotState(snapshot) {
  if (!snapshot || typeof snapshot !== 'object') return;

  const activeElements = Array.isArray(snapshot.effective_enabled_elements)
    ? snapshot.effective_enabled_elements
    : Array.isArray(snapshot.enabled_elements)
      ? snapshot.enabled_elements
      : [];
  const activeBlockedWeb = Array.isArray(snapshot.effective_blocked_web)
    ? snapshot.effective_blocked_web
    : Array.isArray(snapshot.blocked_web)
      ? snapshot.blocked_web
      : [];
  const remoteCosmetics = Boolean(
    snapshot.remote_cosmetics_enabled ?? snapshot.remote_cosmetics,
  );

  lastKnownHasQuotas = Boolean(
    snapshot.quotas && Object.keys(snapshot.quotas).length > 0,
  );
  lastKnownHasPending = Boolean(
    snapshot.pending_delay !== null ||
      snapshot.pending_uninstall_at != null ||
      (snapshot.pending_unblocks && Object.keys(snapshot.pending_unblocks).length > 0) ||
      (snapshot.pending_web_removals && Object.keys(snapshot.pending_web_removals).length > 0) ||
      (snapshot.pending_elements && Object.keys(snapshot.pending_elements).length > 0) ||
      (snapshot.pending_list_removals && Object.keys(snapshot.pending_list_removals).length > 0) ||
      (snapshot.pending_list_delays && Object.keys(snapshot.pending_list_delays).length > 0) ||
      (snapshot.pending_schedules && Object.keys(snapshot.pending_schedules).length > 0) ||
      (snapshot.windows && Object.keys(snapshot.windows).length > 0),
  );

  const cosmeticsKey = JSON.stringify([activeElements, remoteCosmetics]);
  if (cosmeticsKey !== lastAppliedCosmeticsKey) {
    lastAppliedCosmeticsKey = cosmeticsKey;
    await chrome.storage.local.set({
      enabledElements: activeElements,
      remoteCosmetics,
    });
  }

  void maybeRefreshRemoteCosmetics(remoteCosmetics);

  const webKey = JSON.stringify(activeBlockedWeb);
  if (webKey !== lastAppliedWebKey) {
    lastAppliedWebKey = webKey;
    const existing = await chrome.declarativeNetRequest.getDynamicRules();
    const removeRuleIds = existing.map((r) => r.id);
    const addRules = buildDnrRulesFromPatterns(activeBlockedWeb, blockedPageUrl);

    await chrome.declarativeNetRequest.updateDynamicRules({
      removeRuleIds,
      addRules,
    });
  }
}

export async function syncAllFromDaemon(force = true) {
  if (!force && !lastKnownHasPending && !lastKnownHasQuotas && lastAppliedWebKey !== null) {
    return;
  }
  await syncDaemonProxyConfig();
  const snapResp = await sendDaemonRpc({ op: 'get_snapshot' });
  if (snapResp?.status === 'snapshot' && snapResp.snapshot) {
    await applySnapshotState(snapResp.snapshot);
  }
}

/**
 * Authoritative URL check against `dorabora_core` (covers 600,000+ imported
 * blocklists, allowed-hours schedules, exhausted daily quotas, and path rules),
 * deduplicating paired `onBeforeNavigate` + `tabs.onUpdated` events within 500ms.
 */
export async function enforceTabUrlCheck(tabId, rawUrl) {
  if (
    !rawUrl ||
    (!rawUrl.startsWith('http://') && !rawUrl.startsWith('https://'))
  ) {
    return;
  }
  const now = Date.now();
  const dedupKey = `${tabId}|${rawUrl}`;
  const prevTs = recentUrlChecks.get(dedupKey);
  if (prevTs && now - prevTs < 500) return;
  if (recentUrlChecks.size > 128) recentUrlChecks.clear();
  recentUrlChecks.set(dedupKey, now);

  const resp = await sendDaemonRpc({ op: 'check_url', url: rawUrl });
  if (resp?.status === 'url_check' && resp.blocked) {
    try {
      await chrome.tabs.update(tabId, { url: blockedPageUrl(rawUrl) });
    } catch {}
  }
}

/**
 * Samples strictly the single active foreground Chromium tab for cross-device
 * telemetry and ticks live daily web usage quotas while the user is focused.
 */
export async function sampleTelemetryAndQuotaTick() {
  try {
    const idleState = await chrome.idle.queryState(60);
    const isIdle = idleState !== 'active';
    const focusedWin = await chrome.windows
      .getLastFocused({ populate: false })
      .catch(() => null);
    const browserFocused = Boolean(focusedWin?.focused);
    const activeTabs = browserFocused
      ? await chrome.tabs.query({
          active: true,
          ...(focusedWin?.id ? { windowId: focusedWin.id } : { lastFocusedWindow: true }),
        })
      : [];
    const activeTabObj = activeTabs[0] || null;

    const nowMs = Date.now();
    const { lastQuotaTickAtMs = 0 } =
      await chrome.storage.session.get('lastQuotaTickAtMs');
    const elapsedSec =
      lastQuotaTickAtMs > 0
        ? Math.min(35, Math.max(1, Math.round((nowMs - lastQuotaTickAtMs) / 1000)))
        : 15;
    await chrome.storage.session.set({ lastQuotaTickAtMs: nowMs });

    if (
      lastKnownHasQuotas &&
      !isIdle &&
      browserFocused &&
      activeTabObj?.id &&
      activeTabObj.url &&
      /^https?:\/\//i.test(activeTabObj.url)
    ) {
      const tickResp = await sendDaemonRpc({
        op: 'tick_usage',
        url: activeTabObj.url,
        seconds: elapsedSec,
      });
      if (tickResp?.status === 'tick_result') {
        if (
          Array.isArray(tickResp.newly_hidden_elements) &&
          tickResp.newly_hidden_elements.length > 0
        ) {
          await syncAllFromDaemon(true);
        }
        if (tickResp.url_now_blocked) {
          await chrome.tabs.update(activeTabObj.id, {
            url: blockedPageUrl(activeTabObj.url),
          });
        }
      }
    }

    const { cloudPrefs } = await chrome.storage.local.get('cloudPrefs');
    if (!cloudPrefs?.termsAcceptedVersion || cloudPrefs?.telemetryEnabled === false) {
      return;
    }

    const activeTab =
      browserFocused &&
      activeTabObj?.url &&
      /^https?:\/\//i.test(activeTabObj.url)
        ? {
            url: activeTabObj.url,
            title: String(activeTabObj.title || '').slice(0, 120),
            incognito: Boolean(activeTabObj.incognito),
          }
        : null;

    const sampleResp = await sendDaemonRpc({
      op: 'record_telemetry_sample',
      sample: {
        isUserIdle: isIdle,
        timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC',
        activeApp: browserFocused
          ? { appId: 'dorabora', appLabel: 'Dorabora' }
          : null,
        activeTab,
      },
    });
    if (
      typeof sampleResp?.queued_count === 'number' &&
      sampleResp.queued_count !== lastQueuedCount
    ) {
      lastQueuedCount = sampleResp.queued_count;
      await chrome.storage.local.set({
        cloudQueuedEvents: sampleResp.queued_count,
      });
    }
  } catch {}
}
