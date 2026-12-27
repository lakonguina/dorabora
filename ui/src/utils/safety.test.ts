/**
 * @fileoverview Unit tests for system-utility safety classification and
 * governing reflection wait-time resolution.
 */

import assert from 'node:assert/strict';
import test from 'node:test';

import type {ElementRule, ServiceDef, Snapshot} from '../model/types.ts';
import {
  buildUnifiedServices,
  effectiveDelayForFacet,
  formatFacetLabel,
  inferWebsiteCategory,
  isSystemUtilityApp,
} from './format.ts';

test('isSystemUtilityApp hides OS configuration utilities while keeping user apps visible', () => {
  // Dangerous Linux utilities -> hidden by default
  assert.equal(
    isSystemUtilityApp(
      'nm-connection-editor',
      'Advanced Network Configuration',
      'desktop',
    ),
    true,
  );
  assert.equal(
    isSystemUtilityApp('gnome-control-center', 'Settings', 'desktop'),
    true,
  );
  assert.equal(
    isSystemUtilityApp('gnome-terminal', 'Terminal', 'desktop'),
    true,
  );

  // User desktop apps -> visible by default
  assert.equal(
    isSystemUtilityApp(
      'beeper-4.3.366-x86_64.appimage',
      'Beeper',
      'desktop',
    ),
    false,
  );
  assert.equal(
    isSystemUtilityApp('brave-browser-stable', 'Brave Web Browser', 'desktop'),
    false,
  );
  assert.equal(isSystemUtilityApp('discord', 'Discord', 'desktop'), false);

  // Android system apps vs user apps
  assert.equal(
    isSystemUtilityApp('com.android.settings', 'Settings', 'android'),
    true,
  );
  assert.equal(
    isSystemUtilityApp('com.google.android.dialer', 'Phone', 'android'),
    true,
  );
  assert.equal(
    isSystemUtilityApp('com.twitter.android', 'X', 'android'),
    false,
  );
  assert.equal(
    isSystemUtilityApp('com.beeper.android', 'Beeper', 'android'),
    false,
  );
});

test('effectiveDelayForFacet resolves list override or inherits global delay', () => {
  const mockSnap = {
    delay_minutes: 1440,
    list_members: {
      default: ['web:x.com'],
      work: ['app:discord'],
      quick: ['web:reddit.com'],
    },
    list_delays: {
      work: 60,
    },
  } as unknown as Snapshot;

  assert.equal(effectiveDelayForFacet('web:x.com', mockSnap), 1440);
  assert.equal(effectiveDelayForFacet('app:discord', mockSnap), 60);
  assert.equal(effectiveDelayForFacet('web:reddit.com', mockSnap), 1440);
  assert.equal(effectiveDelayForFacet('app:unassigned', mockSnap), 1440);
});

test('website and filter categories resolve cleanly and match search queries', () => {
  const services: readonly ServiceDef[] = [
    {
      id: 'x.com',
      label: 'Twitter / X',
      packages: ['com.twitter.android'],
      linux_apps: ['twitter'],
      domain: 'x.com',
      category: 'Social & Feeds',
    },
    {
      id: 'reddit.com',
      label: 'Reddit',
      packages: ['com.reddit.frontpage'],
      linux_apps: ['reddit'],
      domain: 'reddit.com',
      category: 'Social & Feeds',
    },
    {
      id: 'onlyfans.com',
      label: 'OnlyFans',
      packages: [],
      linux_apps: [],
      domain: 'onlyfans.com',
      category: 'Adult & NSFW',
    },
  ];
  const elements: readonly ElementRule[] = [
    {
      site: 'x.com',
      name: 'Feed',
      ext_id: 'feedx',
      category: 'Social & Feeds',
    },
    {
      site: 'x.com',
      name: 'Sensitive content & search',
      ext_id: 'xsensitive',
      category: 'Adult & NSFW',
    },
    {
      site: 'reddit.com',
      name: 'Mature (18+) & NSFW settings',
      ext_id: 'rdnsfw',
      category: 'Adult & NSFW',
    },
  ];
  const snap = {
    services,
    blocked_apps: [],
    blocked_web: [],
    user_rules: [],
    rule_lists: [
      {
        id: 'imp1',
        name: 'Adult & NSFW sites (Global list)',
        is_default: false,
        source_url: 'https://nsfw.oisd.nl/domainswild2',
      },
    ],
  } as unknown as Snapshot;

  assert.equal(
    inferWebsiteCategory('https://old.reddit.com/prefs', services),
    'Social & Feeds',
  );
  assert.equal(inferWebsiteCategory('onlyfans.com', services), 'Adult & NSFW');

  const xFilterInfo = formatFacetLabel(
    'elem:x.com|Sensitive content & search',
    snap,
    [],
    elements,
  );
  assert.equal(xFilterInfo.kind, 'Filter');
  assert.equal(xFilterInfo.category, 'Adult & NSFW');

  const impInfo = formatFacetLabel('import:imp1', snap, [], elements);
  assert.equal(impInfo.kind, 'Blocklist');
  assert.equal(impInfo.category, 'Adult & NSFW');

  // Searching "sensitive" or "nsfw" surfaces the parent website owning that filter
  const nsfwMatches = buildUnifiedServices(
    snap,
    [],
    'desktop',
    'nsfw',
    elements,
  );
  assert.deepEqual(
    nsfwMatches.map((m) => m.domain),
    ['onlyfans.com', 'reddit.com', 'x.com'],
  );
});
