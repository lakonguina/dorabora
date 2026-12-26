/**
 * @fileoverview Applies validated remote cosmetic rules cached in privileged
 * extension storage (`remoteCosmeticsRules`) via CSP-immune `adoptedStyleSheets`
 * without touching webpage `window.sessionStorage` or issuing per-origin fetches.
 */
(() => {
  'use strict';

  let activeRules = null;
  let lastPath = null;
  let adoptedSheet = null;

  function hostMatches(pageHost, ruleHost) {
    return pageHost === ruleHost || pageHost.endsWith('.' + ruleHost);
  }

  function cssFor(rules) {
    const host = location.hostname.replace(/^www\./, '').toLowerCase();
    const path = location.pathname || '/';
    const out = [];
    for (const rule of rules) {
      if (!rule || typeof rule.host !== 'string' || !hostMatches(host, rule.host)) {
        continue;
      }
      if (typeof rule.path === 'string' && !path.startsWith(rule.path)) {
        continue;
      }
      if (typeof rule.css === 'string' && rule.css) {
        out.push(rule.css);
      } else if (Array.isArray(rule.selectors) && rule.selectors.length > 0) {
        out.push(`${rule.selectors.join(',')}{display:none!important}`);
      }
    }
    return out.join('\n');
  }

  function applyCss(css) {
    try {
      if (
        typeof CSSStyleSheet !== 'undefined' &&
        'adoptedStyleSheets' in document
      ) {
        if (!adoptedSheet) {
          adoptedSheet = new CSSStyleSheet();
          document.adoptedStyleSheets =
              document.adoptedStyleSheets.concat([adoptedSheet]);
        }
        adoptedSheet.replaceSync(css);
        return;
      }
    } catch {}

    let existing = document.querySelector('style[data-forcelist="remote"]');
    if (!css) {
      existing?.remove();
      return;
    }
    if (!existing) {
      existing = document.createElement('style');
      existing.setAttribute('data-forcelist', 'remote');
      (document.head || document.documentElement)?.appendChild(existing);
    }
    existing.textContent = css;
  }

  function syncPath() {
    if (!activeRules) return;
    const path = location.pathname || '/';
    if (path === lastPath) return;
    lastPath = path;
    applyCss(cssFor(activeRules));
  }

  function setRules(rules) {
    if (!Array.isArray(rules)) return;
    activeRules = rules;
    lastPath = null;
    syncPath();
  }

  window.navigation?.addEventListener?.('navigate', () => queueMicrotask(syncPath));
  window.addEventListener('popstate', syncPath);
  window.addEventListener('hashchange', syncPath);
  setInterval(() => {
    if (!document.hidden) syncPath();
  }, 1000);

  const extApi = globalThis.browser ?? globalThis.chrome;
  if (!extApi?.storage?.local) return;

  extApi.storage.local
    .get('remoteCosmeticsRules')
    .then(({ remoteCosmeticsRules }) => {
      if (Array.isArray(remoteCosmeticsRules)) setRules(remoteCosmeticsRules);
    })
    .catch(() => {});

  extApi.storage.onChanged.addListener((changes, areaName) => {
    if (areaName === 'local' && changes.remoteCosmeticsRules) {
      setRules(changes.remoteCosmeticsRules.newValue || []);
    }
  });
})();
