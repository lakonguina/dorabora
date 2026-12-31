/**
 * Injects active Dorabora cosmetic feed-hiding CSS & JS rules at `document_start`
 * before first paint, using pre-compiled functions from `cosmetics_rules.js`
 * (zero `eval()`, 100% CSP-immune, live-reacting to `chrome.storage.onChanged`).
 */
(() => {
  if (window.top !== window) return;

  const host = (window.location?.hostname || '').toLowerCase().replace(/\.+$/, '');
  if (
    !host ||
    host === 'accounts.google.com' ||
    host === 'accounts.youtube.com' ||
    host === 'myaccount.google.com'
  ) {
    return;
  }

  const GOOGLE_SEARCH_HOST_RE =
    /^(www\.|images\.|video\.)?google\.([a-z]{2,3}|co\.[a-z]{2}|com\.[a-z]{2})$/;

  function isSearchEngineHost(h) {
    return (
      GOOGLE_SEARCH_HOST_RE.test(h) ||
      h === 'bing.com' ||
      h === 'www.bing.com' ||
      h === 'cn.bing.com' ||
      h === 'duckduckgo.com' ||
      h.endsWith('.duckduckgo.com') ||
      h === 'search.brave.com' ||
      h === 'ecosia.org' ||
      h === 'www.ecosia.org' ||
      h === 'qwant.com' ||
      h === 'www.qwant.com' ||
      h === 'search.yahoo.com' ||
      h.endsWith('.search.yahoo.com')
    );
  }

  function matchesSite(site, extId) {
    if (extId === 'safesearch') return isSearchEngineHost(host);
    if (host === site || host.endsWith(`.${site}`)) return true;
    if (site === 'x.com' && (host === 'twitter.com' || host.endsWith('.twitter.com'))) {
      return true;
    }
    return false;
  }

  const appliedJsRules = new Set();

  function upsertCss(styleId, cssText) {
    let el = document.getElementById(styleId);
    if (!el) {
      el = document.createElement('style');
      el.id = styleId;
      el.textContent = cssText;
      const root = document.head || document.documentElement;
      if (root) {
        root.appendChild(el);
      } else {
        document.addEventListener(
          'DOMContentLoaded',
          () => (document.head || document.documentElement)?.appendChild(el),
          { once: true },
        );
      }
    } else if (el.textContent !== cssText) {
      el.textContent = cssText;
    }
  }

  function removeCss(styleId) {
    document.getElementById(styleId)?.remove();
  }

  function applyState(enabledElements) {
    const enabledSet = new Set(Array.isArray(enabledElements) ? enabledElements : []);
    const catalog = globalThis.__DORABORA_COSMETIC_CATALOG || [];

    for (const rule of catalog) {
      if (!matchesSite(rule.site, rule.extId)) continue;
      const styleId = `dorabora-rule-${rule.extId}`;
      if (enabledSet.has(rule.id)) {
        if (rule.css) upsertCss(styleId, rule.css);
        if (typeof rule.runJs === 'function' && !appliedJsRules.has(rule.id)) {
          appliedJsRules.add(rule.id);
          try {
            rule.runJs();
          } catch {}
        }
      } else {
        removeCss(styleId);
      }
    }
  }

  const extApi = globalThis.browser ?? globalThis.chrome;
  if (!extApi?.storage?.local) return;

  extApi.storage.local
    .get('enabledElements')
    .then(({ enabledElements }) => {
      applyState(Array.isArray(enabledElements) ? enabledElements : []);
    })
    .catch(() => {});

  extApi.storage.onChanged.addListener((changes, areaName) => {
    if (areaName !== 'local' || !changes.enabledElements) return;
    applyState(
      Array.isArray(changes.enabledElements.newValue)
        ? changes.enabledElements.newValue
        : [],
    );
  });
})();
