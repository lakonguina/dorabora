/**
 * @fileoverview Enforces Strict SafeSearch via standard URL query parameters
 * and cookies at `document_start` across Google, Bing, DuckDuckGo, Brave Search,
 * Ecosia, Qwant, and Yahoo Search (zero DOM/CSS selectors).
 */
(() => {
  'use strict';

  const GOOGLE_HOST_RE = /^(www\.|images\.|video\.)?google\.([a-z]{2,3}|co\.[a-z]{2}|com\.[a-z]{2})$/i;

  function redirectCleanly(targetUrl) {
    try {
      location.replace(targetUrl);
    } catch (_) {}
    return true;
  }

  function setCookieSafe(cookieStr) {
    try {
      document.cookie = cookieStr;
    } catch (_) {}
  }

  function enforceSafeSearch() {
    const host = (location.hostname || '').toLowerCase().replace(/\.+$/, '');
    const path = location.pathname || '/';
    let u;
    try {
      u = new URL(location.href);
    } catch (_) {
      return false;
    }

    // 1. Google Search / Images / Videos (never Gmail/Docs/Drive/OAuth)
    if (GOOGLE_HOST_RE.test(host)) {
      if (path === '/safesearch' || path.startsWith('/safesearch/')) {
        u.pathname = '/';
        u.search = '';
        return redirectCleanly(u.toString());
      }
      if (path === '/search' || path === '/images' || path === '/videosearch') {
        let dirty = false;
        if (u.searchParams.get('safe') !== 'active') {
          u.searchParams.set('safe', 'active');
          dirty = true;
        }
        if (u.searchParams.get('ssui') !== 'on') {
          u.searchParams.set('ssui', 'on');
          dirty = true;
        }
        if (dirty) {
          return redirectCleanly(u.toString());
        }
      }
    }

    // 2. Microsoft Bing (Search, Images, Videos, News)
    if (host === 'bing.com' || host === 'www.bing.com' || host === 'cn.bing.com') {
      setCookieSafe('SRCHHPGUSR=ADLT=STRICT; path=/; domain=.bing.com; max-age=31536000; SameSite=Lax');
      if (
        path === '/search' ||
        path.startsWith('/images/search') ||
        path.startsWith('/videos/search') ||
        path.startsWith('/news/search')
      ) {
        if ((u.searchParams.get('adlt') || '').toLowerCase() !== 'strict') {
          u.searchParams.set('adlt', 'strict');
          return redirectCleanly(u.toString());
        }
      }
    }

    // 3. DuckDuckGo
    if (host === 'duckduckgo.com' || host.endsWith('.duckduckgo.com')) {
      setCookieSafe('p=1; path=/; domain=.duckduckgo.com; max-age=31536000; SameSite=Lax');
      if (path === '/settings' || path.startsWith('/settings/')) {
        return redirectCleanly('https://safe.duckduckgo.com/');
      }
      if (u.searchParams.has('q') && u.searchParams.get('kp') !== '1') {
        u.searchParams.set('kp', '1');
        return redirectCleanly(u.toString());
      }
    }

    // 4. Brave Search
    if (host === 'search.brave.com') {
      setCookieSafe('safesearch=strict; path=/; max-age=31536000; SameSite=Lax');
      if (path === '/goggles' || path.startsWith('/goggles/')) {
        return redirectCleanly('https://search.brave.com/');
      }
      if (
        (path === '/search' || path === '/images' || path === '/videos' || path === '/news') &&
        u.searchParams.get('safesearch') !== 'strict'
      ) {
        u.searchParams.set('safesearch', 'strict');
        return redirectCleanly(u.toString());
      }
    }

    // 5. Ecosia
    if (host === 'ecosia.org' || host === 'www.ecosia.org') {
      if (
        (path === '/search' || path === '/images' || path === '/videos') &&
        u.searchParams.get('safe') !== 'active'
      ) {
        u.searchParams.set('safe', 'active');
        return redirectCleanly(u.toString());
      }
    }

    // 6. Qwant
    if (host === 'qwant.com' || host === 'www.qwant.com') {
      if (u.searchParams.has('q') && (u.searchParams.get('s') !== '2' || u.searchParams.get('safe') !== '1')) {
        u.searchParams.set('s', '2');
        u.searchParams.set('safe', '1');
        return redirectCleanly(u.toString());
      }
    }

    // 7. Yahoo Search / Images / Videos
    if (host === 'search.yahoo.com' || host.endsWith('.search.yahoo.com')) {
      if (path.startsWith('/search') && u.searchParams.get('vm') !== 'r') {
        u.searchParams.set('vm', 'r');
        return redirectCleanly(u.toString());
      }
    }

    return false;
  }

  enforceSafeSearch();
  window.navigation?.addEventListener?.('navigate', () => queueMicrotask(enforceSafeSearch));
  window.addEventListener('popstate', enforceSafeSearch);
  window.addEventListener('hashchange', enforceSafeSearch);
})();
