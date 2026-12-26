/**
 * @fileoverview Hides and enforces Reddit's Mature (18+) / NSFW preference rows,
 * Safe Search toggles, and `/over18` unlock prompts across modern Shreddit and
 * `old.reddit.com`, independent of UI language.
 */
(() => {
  'use strict';

  const PAGE_ATTR = 'data-tst-rdnsfw-page';
  const ROW_ATTR = 'data-tst-rdnsfw-hidden';
  const OVER18_PATH_RE = /^(\/r\/[^/]+)?\/over18(\/|$)/i;
  const SETTINGS_PATH_RE = /^\/(settings(\/(preferences|feed))?|prefs)(\/|$)/i;
  const ATTR_KEY_RE = /(over_?18|nsfw|blur_?nsfw|mature[_-]?content|adult[_-]?content|safe[_-]?search)/i;
  const LABEL_RE = /(\b18\s*\+|\bnsfw\b|mature\s+content|adult\s+content|contenu\s+mature|contenu\s+sensible|contenu\s+pour\s+adultes|safe\s+search|recherche\s+s[eé]curis[eé]e)/i;

  function enforceUrlGuards() {
    const path = location.pathname || '/';
    const root = document.documentElement;
    if (OVER18_PATH_RE.test(path)) {
      if (root && root.getAttribute(PAGE_ATTR) !== '1') {
        root.setAttribute(PAGE_ATTR, '1');
      }
      try {
        location.replace('/');
      } catch (_) {}
      return true;
    }
    if (root && root.hasAttribute(PAGE_ATTR)) {
      root.removeAttribute(PAGE_ATTR);
    }

    if (path.startsWith('/search')) {
      try {
        const u = new URL(location.href);
        let dirty = false;
        for (const key of ['include_over_18', 'nsfw']) {
          if (u.searchParams.has(key)) {
            u.searchParams.delete(key);
            dirty = true;
          }
        }
        if (u.searchParams.get('safe') === 'false') {
          u.searchParams.set('safe', 'true');
          dirty = true;
        }
        if (dirty) {
          location.replace(u.toString());
          return true;
        }
      } catch (_) {}
    }
    return false;
  }

  function hideMatchingRow(control) {
    const row =
      control.closest(
        'tr, li, faceplate-tracker, [role="listitem"], div.flex.justify-between, div[class*=" justify-between"]',
      ) || control.parentElement;
    const target = row || control;
    if (target && target.getAttribute(ROW_ATTR) !== '1') {
      target.setAttribute(ROW_ATTR, '1');
      target.style.setProperty('display', 'none', 'important');
    }
  }

  const observedShadows = new WeakSet();
  let scanScheduled = false;

  function scheduleScan() {
    if (scanScheduled) return;
    scanScheduled = true;
    requestAnimationFrame(() => {
      setTimeout(() => {
        scanScheduled = false;
        if (!document.hidden) apply();
      }, 150);
    });
  }

  function scanSettingsAndSearchDom(rootNode) {
    if (!rootNode || !rootNode.querySelectorAll) return;
    const path = location.pathname || '/';
    const inSettings = SETTINGS_PATH_RE.test(path);
    const inSearch = path.startsWith('/search');
    if (!inSettings && !inSearch) return;

    const controls = rootNode.querySelectorAll(
      'faceplate-switch-input, input[type="checkbox"], button[role="switch"], [role="switch"]',
    );
    for (const el of controls) {
      const attrs = [
        el.id,
        el.getAttribute('name'),
        el.getAttribute('aria-label'),
        el.getAttribute('data-testid'),
      ]
        .filter(Boolean)
        .join(' ');
      if (ATTR_KEY_RE.test(attrs)) {
        hideMatchingRow(el);
        continue;
      }
      const container = el.closest(
        'tr, li, faceplate-tracker, [role="listitem"], label, div.flex.justify-between, div[class*=" justify-between"]',
      );
      if (container) {
        const text = (container.textContent || '').trim();
        if (text.length > 0 && text.length < 360 && LABEL_RE.test(text)) {
          hideMatchingRow(el);
        }
      }
    }

    // Only walk custom elements (tag names containing `-`) for open ShadowRoots instead of `*`.
    const allEls = rootNode.querySelectorAll('*');
    for (const el of allEls) {
      if (el.tagName && el.tagName.includes('-') && el.shadowRoot) {
        if (!observedShadows.has(el.shadowRoot)) {
          observedShadows.add(el.shadowRoot);
          new MutationObserver(scheduleScan).observe(el.shadowRoot, {
            childList: true,
            subtree: true,
          });
        }
        scanSettingsAndSearchDom(el.shadowRoot);
      }
    }
  }

  function apply() {
    if (enforceUrlGuards()) return;
    scanSettingsAndSearchDom(document);
  }

  apply();
  if (document.documentElement) {
    new MutationObserver(scheduleScan).observe(document.documentElement, {
      childList: true,
      subtree: true,
    });
  }
  window.navigation?.addEventListener?.('navigate', () => queueMicrotask(apply));
  window.addEventListener('popstate', apply);
  window.addEventListener('hashchange', apply);
  document.addEventListener('DOMContentLoaded', apply);
  setInterval(() => {
    if (!document.hidden) apply();
  }, 1200);
})();
