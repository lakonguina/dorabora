import assert from 'node:assert/strict';
import test from 'node:test';

import {
  buildDnrRulesFromPatterns,
  buildSafeSearchDnrRules,
  buildStatsOverviewQuery,
  createScrollPillTracker,
  DEFAULT_CLOUD_API_URL,
  isAllowedCloudApiUrl,
  isBlockedSsrfHost,
  normalizeCloudApiUrl,
  SAFESEARCH_ELEMENT_ID,
} from './net_guards.js';

test('isBlockedSsrfHost blocks loopback, private LAN, link-local metadata, and IPv6 ULA/mapped IPs', () => {
  assert.equal(isBlockedSsrfHost(''), true);
  assert.equal(isBlockedSsrfHost('localhost'), true);
  assert.equal(isBlockedSsrfHost('api.localhost'), true);
  assert.equal(isBlockedSsrfHost('nas.local'), true);
  assert.equal(isBlockedSsrfHost('metadata.google.internal'), true);
  assert.equal(isBlockedSsrfHost('127.0.0.1'), true);
  assert.equal(isBlockedSsrfHost('10.24.0.8'), true);
  assert.equal(isBlockedSsrfHost('172.16.0.1'), true);
  assert.equal(isBlockedSsrfHost('172.31.255.254'), true);
  assert.equal(isBlockedSsrfHost('192.168.1.42'), true);
  assert.equal(isBlockedSsrfHost('169.254.169.254'), true);
  assert.equal(isBlockedSsrfHost('100.64.0.1'), true);
  assert.equal(isBlockedSsrfHost('[::1]'), true);
  assert.equal(isBlockedSsrfHost('[fe80::1]'), true);
  assert.equal(isBlockedSsrfHost('[fd00::1234]'), true);
  assert.equal(isBlockedSsrfHost('[::ffff:127.0.0.1]'), true);
  assert.equal(isBlockedSsrfHost('[::ffff:7f00:0001]'), true);

  assert.equal(isBlockedSsrfHost('172.32.0.1'), false);
  assert.equal(isBlockedSsrfHost('raw.githubusercontent.com'), false);
  assert.equal(
    isBlockedSsrfHost('europe-west1-dorabora.cloudfunctions.net'),
    false,
  );
});

test('Cloud API URL and stats query normalizers match dorabora_core::cloud', () => {
  assert.equal(isAllowedCloudApiUrl(''), true);
  assert.equal(isAllowedCloudApiUrl(DEFAULT_CLOUD_API_URL), true);
  assert.equal(
    isAllowedCloudApiUrl('http://europe-west1-dorabora.cloudfunctions.net/api'),
    false,
  );
  assert.equal(isAllowedCloudApiUrl('https://127.0.0.1:5001/api'), false);
  assert.equal(
    isAllowedCloudApiUrl('https://169.254.169.254/computeMetadata/v1/'),
    false,
  );
  assert.equal(isAllowedCloudApiUrl('https://attacker.example.com/api'), false);

  assert.equal(normalizeCloudApiUrl(''), DEFAULT_CLOUD_API_URL);
  assert.equal(
    normalizeCloudApiUrl('https://api.dorabora.app/v1///'),
    'https://api.dorabora.app/v1',
  );
  assert.equal(
    normalizeCloudApiUrl('https://attacker.example.com/v1'),
    DEFAULT_CLOUD_API_URL,
  );
  assert.equal(
    normalizeCloudApiUrl('http://evil.example.com'),
    DEFAULT_CLOUD_API_URL,
  );

  assert.equal(
    buildStatsOverviewQuery({ days: 30, platform: 'pc' }),
    'days=30&platform=pc',
  );
  assert.equal(
    buildStatsOverviewQuery({ days: 14, platform: 'macos' }),
    'days=14&platform=macos',
  );
  assert.equal(
    buildStatsOverviewQuery({ days: -5, platform: 'invalid' }),
    'days=1&platform=all',
  );
});

test('buildDnrRulesFromPatterns compiles domain and path filters cleanly and enforces cap', () => {
  const rules = buildDnrRulesFromPatterns(
    ['  YouTube.com ', '', 'X.com/explore'],
    (target) => `chrome-extension://id/ui/index.html#blocked?url=${target}`,
    2,
  );
  assert.equal(rules.length, 2);
  assert.deepEqual(rules[0], {
    id: 1,
    priority: 1,
    action: {
      type: 'redirect',
      redirect: {
        url: 'chrome-extension://id/ui/index.html#blocked?url=youtube.com',
      },
    },
    condition: {
      urlFilter: '||youtube.com^',
      resourceTypes: ['main_frame'],
    },
  });
  assert.equal(rules[1].id, 2);
  assert.equal(rules[1].condition.urlFilter, '||x.com/explore');

  const capped = buildDnrRulesFromPatterns(
    ['a.com', 'b.com', 'c.com'],
    (t) => `ext://${t}`,
    2,
  );
  assert.equal(capped.length, 2);
});

test('buildSafeSearchDnrRules emits queryTransform rules for major search engines', () => {
  assert.equal(
    SAFESEARCH_ELEMENT_ID,
    'google.com|Strict SafeSearch (all search engines)',
  );
  const rules = buildSafeSearchDnrRules(10);
  assert.equal(rules.length, 7);
  assert.equal(rules[0].id, 10);
  assert.equal(rules[6].id, 16);
  for (const r of rules) {
    assert.equal(r.priority, 2);
    assert.equal(r.action.type, 'redirect');
    assert.ok(
      Array.isArray(
        r.action.redirect.transform.queryTransform.addOrReplaceParams,
      ),
    );
    assert.deepEqual(r.condition.resourceTypes, ['main_frame']);
    assert.equal(typeof r.condition.regexFilter, 'string');
  }
  const googleRe = new RegExp(rules[0].condition.regexFilter);
  assert.equal(googleRe.test('https://www.google.fr/search?q=test'), true);
  assert.equal(googleRe.test('https://accounts.google.com/signin'), false);
  assert.equal(googleRe.test('https://docs.google.com/document/d/1'), false);

  const bingRe = new RegExp(rules[1].condition.regexFilter);
  assert.equal(bingRe.test('https://www.bing.com/videos/search?q=test'), true);

  const ddgRe = new RegExp(rules[2].condition.regexFilter);
  assert.equal(ddgRe.test('https://duckduckgo.com/?q=test&iax=images'), true);
  assert.equal(ddgRe.test('https://duckduckgo.com/'), false);
});

test('createScrollPillTracker implements Safari-style hide on downward scroll and reveal on upward scroll', () => {
  const pill = createScrollPillTracker();
  assert.equal(pill.hidden, false);

  // Non-scrollable or short page never hides
  assert.equal(pill.onScrollSample(10, 20), false);

  // Initial scroll baseline at y=0
  assert.equal(pill.onScrollSample(0, 1200), false);

  // Small scroll above y=44 threshold stays visible
  assert.equal(pill.onScrollSample(30, 1200), false);

  // Scroll down past y=44 by >=20px -> hides pill
  assert.equal(pill.onScrollSample(70, 1200), true);
  assert.equal(pill.hidden, true);

  // Bottom elastic overscroll bounce (> maxScroll) clamped so it does not falsely reveal
  assert.equal(pill.onScrollSample(1240, 1200), true);
  assert.equal(pill.onScrollSample(1205, 1200), true);

  // Deliberate upward scroll >= 10px -> reveals immediately
  assert.equal(pill.onScrollSample(1185, 1200), false);
  assert.equal(pill.hidden, false);

  // Hide again, then scroll back near top (y <= 24) -> always visible
  assert.equal(pill.onScrollSample(1200, 1200), false); // only +15px (<20px)
  assert.equal(pill.onScrollSample(900, 1200), false);
  assert.equal(pill.onScrollSample(930, 1200), true);
  assert.equal(pill.onScrollSample(16, 1200), false);

  // Route reset always restores visibility
  pill.onScrollSample(200, 1200);
  assert.equal(pill.hidden, true);
  assert.equal(pill.reset(), false);
});
