/**
 * @fileoverview Blocks access to X/Twitter's sensitive media & search settings
 * (`/settings/content_you_see` and `/settings/search`) across direct loads and
 * SPA navigations, language-independently.
 */
(() => {
  'use strict';

  const ATTR = 'data-tst-xsensitive';
  const SENSITIVE_PATH_RE = /^\/settings\/(content_you_see|search|search_settings)(\/|$)/i;

  function onSensitiveSettings() {
    return SENSITIVE_PATH_RE.test(location.pathname || '/');
  }

  function bounceAway() {
    try {
      location.replace('/home');
    } catch (_) {}
  }

  function apply() {
    const root = document.documentElement;
    if (!root) {
      return;
    }
    if (onSensitiveSettings()) {
      if (root.getAttribute(ATTR) !== '1') {
        root.setAttribute(ATTR, '1');
      }
      bounceAway();
    } else if (root.hasAttribute(ATTR)) {
      root.removeAttribute(ATTR);
    }
  }

  apply();
  if (document.documentElement) {
    new MutationObserver(apply).observe(document.documentElement, {
      attributes: true,
      attributeFilter: [ATTR],
    });
  }
  window.navigation?.addEventListener?.('navigate', () => queueMicrotask(apply));
  window.addEventListener('popstate', apply);
  window.addEventListener('hashchange', apply);
  document.addEventListener('DOMContentLoaded', apply);
  setInterval(() => {
    if (!document.hidden) apply();
  }, 750);
})();
