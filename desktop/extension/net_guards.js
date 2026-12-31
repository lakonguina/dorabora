/**
 * Pure, dependency-free network guards, DNR rule compilers, Cloud URL/query
 * normalizers, and Safari-style scroll-pill state machine shared by the MV3
 * extension runtime and automated `node --test` unit suites.
 */

export const REQUIRED_TERMS_VERSION = '2026-12-23';
export const FIREBASE_INIT_JSON_URL =
  'https://dorabora.firebaseapp.com/__/firebase/init.json';
export const DEFAULT_CLOUD_API_URL =
  'https://europe-west1-dorabora.cloudfunctions.net/api';
export const MAX_DNR_RULES = 4500;
export const SAFESEARCH_ELEMENT_ID =
  'google.com|Strict SafeSearch (all search engines)';
export const MAX_FETCH_BYTES = 15 * 1024 * 1024;
export const FETCH_TIMEOUT_MS = 10_000;

export function isTransientNetworkError(err) {
  if (!err || typeof err !== 'object') return false;
  if (err.name === 'AbortError' || err.name === 'TimeoutError') return true;
  if (
    err.name === 'TypeError' &&
    typeof err.message === 'string' &&
    err.message.includes('fetch')
  ) {
    return true;
  }
  return false;
}

export function isBlockedSsrfHost(hostname) {
  const h = String(hostname || '')
    .trim()
    .toLowerCase()
    .replace(/^\[|\]$/g, '');
  if (
    !h ||
    h === 'localhost' ||
    h.endsWith('.localhost') ||
    h.endsWith('.local') ||
    h.endsWith('.internal')
  ) {
    return true;
  }
  if (
    h === '::1' ||
    h === '::' ||
    h.startsWith('fe80:') ||
    h.startsWith('fc') ||
    h.startsWith('fd')
  ) {
    return true;
  }
  if (h.startsWith('::ffff:')) {
    const mapped = h.slice(7);
    if (mapped.includes('.')) {
      return isBlockedSsrfHost(mapped);
    }
    const hexMatch = /^([0-9a-f]{1,4}):([0-9a-f]{1,4})$/.exec(mapped);
    if (hexMatch) {
      const hi = parseInt(hexMatch[1], 16);
      const lo = parseInt(hexMatch[2], 16);
      return isBlockedSsrfHost(
        `${(hi >> 8) & 0xff}.${hi & 0xff}.${(lo >> 8) & 0xff}.${lo & 0xff}`,
      );
    }
  }
  const m = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(h);
  if (m) {
    const [a, b, c, d] = [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4])];
    if (a > 255 || b > 255 || c > 255 || d > 255) return true;
    if (
      a === 0 ||
      a === 10 ||
      a === 127 ||
      (a === 100 && b >= 64 && b <= 127) ||
      (a === 169 && b === 254) ||
      (a === 172 && b >= 16 && b <= 31) ||
      (a === 192 && b === 168) ||
      a >= 224
    ) {
      return true;
    }
  }
  return false;
}

const ALLOWED_CLOUD_API_HOSTS = new Set([
  'europe-west1-dorabora.cloudfunctions.net',
  'dorabora.web.app',
  'dorabora.firebaseapp.com',
  'api.dorabora.app',
]);

export function isAllowedCloudApiUrl(raw) {
  const trimmed = String(raw ?? '').trim();
  if (!trimmed) return true;
  try {
    const u = new URL(trimmed);
    const host = u.hostname.toLowerCase();
    return (
      u.protocol === 'https:' &&
      Boolean(host) &&
      !u.username &&
      !u.password &&
      !isBlockedSsrfHost(host) &&
      ALLOWED_CLOUD_API_HOSTS.has(host)
    );
  } catch {
    return false;
  }
}

export function normalizeCloudApiUrl(raw, fallback = DEFAULT_CLOUD_API_URL) {
  const trimmed = String(raw ?? '')
    .trim()
    .replace(/\/+$/, '');
  return trimmed && isAllowedCloudApiUrl(trimmed) ? trimmed : fallback;
}

export function buildStatsOverviewQuery({
  days = 7,
  platform = 'all',
} = {}) {
  const numDays = Number(days);
  const clampedDays = Number.isFinite(numDays)
    ? Math.min(90, Math.max(1, Math.round(numDays)))
    : 7;
  const normPlatform =
    platform === 'pc' ||
    platform === 'linux' ||
    platform === 'macos' ||
    platform === 'windows' ||
    platform === 'android'
      ? platform
      : 'all';
  return new URLSearchParams({
    days: String(clampedDays),
    platform: normPlatform,
  }).toString();
}

export function buildDnrRulesFromPatterns(
  patterns,
  makeRedirectUrl,
  maxRules = MAX_DNR_RULES,
) {
  if (!Array.isArray(patterns)) return [];
  const rules = [];
  let nextId = 1;
  for (const rawPattern of patterns) {
    if (nextId > maxRules) break;
    const clean = String(rawPattern || '')
      .trim()
      .toLowerCase();
    if (!clean) continue;
    const urlFilter = clean.includes('/') ? `||${clean}` : `||${clean}^`;
    rules.push({
      id: nextId++,
      priority: 1,
      action: {
        type: 'redirect',
        redirect: { url: makeRedirectUrl(clean) },
      },
      condition: {
        urlFilter,
        resourceTypes: ['main_frame'],
      },
    });
  }
  return rules;
}

/**
 * Network-level DeclarativeNetRequest queryTransform rules enforcing Strict
 * SafeSearch before search-engine requests leave Chromium (zero flicker).
 */
export function buildSafeSearchDnrRules(startId = 1) {
  let nextId = Math.max(1, Math.trunc(Number(startId) || 1));
  const specs = [
    {
      regexFilter:
        '^https?://(www\\.|images\\.|video\\.)?google\\.([a-z]{2,3}|co\\.[a-z]{2}|com\\.[a-z]{2})/(search|images|videosearch)\\?',
      params: [
        { key: 'safe', value: 'active' },
        { key: 'ssui', value: 'on' },
      ],
    },
    {
      regexFilter:
        '^https?://(www\\.|cn\\.)?bing\\.com/(images/|videos/|news/)?search\\?',
      params: [{ key: 'adlt', value: 'strict' }],
    },
    {
      regexFilter: '^https?://([a-z0-9-]+\\.)?duckduckgo\\.com/\\?(.*&)?q=',
      params: [{ key: 'kp', value: '1' }],
    },
    {
      regexFilter:
        '^https?://search\\.brave\\.com/(search|images|videos|news)\\?',
      params: [{ key: 'safesearch', value: 'strict' }],
    },
    {
      regexFilter: '^https?://(www\\.)?ecosia\\.org/(search|images|videos)\\?',
      params: [{ key: 'safe', value: 'active' }],
    },
    {
      regexFilter: '^https?://(www\\.)?qwant\\.com/\\?(.*&)?q=',
      params: [
        { key: 's', value: '2' },
        { key: 'safe', value: '1' },
      ],
    },
    {
      regexFilter: '^https?://([a-z0-9-]+\\.)?search\\.yahoo\\.com/search',
      params: [{ key: 'vm', value: 'r' }],
    },
  ];

  return specs.map((spec) => ({
    id: nextId++,
    priority: 2,
    action: {
      type: 'redirect',
      redirect: {
        transform: {
          queryTransform: {
            addOrReplaceParams: spec.params,
          },
        },
      },
    },
    condition: {
      regexFilter: spec.regexFilter,
      resourceTypes: ['main_frame'],
    },
  }));
}

/**
 * Safari-style scroll-direction controller for the Floating Navigation Pill:
 * - Visible by default (`hidden === false`), on short pages (`maxScroll <= 32`),
 *   and near the top (`y <= 24`).
 * - Hides after scrolling downward `>= 20px` past `y > 44`.
 * - Reveals immediately after scrolling upward `>= 10px`.
 */
export function createScrollPillTracker() {
  let hidden = false;
  let downAcc = 0;
  let upAcc = 0;
  let prevY = null;

  return {
    get hidden() {
      return hidden;
    },
    reset() {
      hidden = false;
      downAcc = 0;
      upAcc = 0;
      prevY = null;
      return hidden;
    },
    onScrollSample(rawY, maxScroll) {
      if (maxScroll <= 32) {
        downAcc = 0;
        upAcc = 0;
        hidden = false;
        return hidden;
      }
      const y = Math.max(0, Math.min(rawY, maxScroll));
      if (prevY === null) {
        prevY = y;
        return hidden;
      }
      const dy = y - prevY;
      prevY = y;
      if (dy === 0) return hidden;

      if (y <= 24) {
        downAcc = 0;
        upAcc = 0;
        hidden = false;
        return hidden;
      }

      if (dy > 0) {
        downAcc += dy;
        upAcc = 0;
        if (y > 44 && downAcc >= 20) {
          hidden = true;
        }
      } else {
        upAcc += -dy;
        downAcc = 0;
        if (upAcc >= 10) {
          hidden = false;
        }
      }
      return hidden;
    },
  };
}
