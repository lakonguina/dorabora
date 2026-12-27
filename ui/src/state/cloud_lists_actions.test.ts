/**
 * @fileoverview Unit tests for Cloud & Public Rule Lists actions:
 * URL/ID parsing, dirty local-edit detection, publishing, batch update checks,
 * and self-commitment lock confirmation on import/update.
 */

import assert from 'node:assert/strict';
import test from 'node:test';

import type {
  CloudSharedList,
  ModalDialogState,
  RuleList,
  SharedListRules,
  Snapshot,
} from '../model/types.ts';
import {
  applyRemoteCloudListToStoreAction,
  autoSyncPrivateListsAction,
  checkCloudListUpdatesAction,
  hasUnpublishedLocalListEdits,
  parseCloudListIdInput,
  publishLocalListToCloudAction,
  requestImportOrUpdateCloudListAction,
  toggleListPublicVisibilityAction,
} from './cloud_lists_actions.ts';
import type {StoreController} from './store_controller.ts';

function makeRules(overrides: Partial<SharedListRules> = {}): SharedListRules {
  return {
    websites: ['youtube.com', 'x.com/explore'],
    elements: ['youtube.com|Home Feed'],
    apps: ['discord'],
    blocklists: [],
    window: null,
    quotaMinutes: null,
    suggestedDelayMinutes: 60,
    ...overrides,
  };
}

function makeRemoteList(
  overrides: Partial<CloudSharedList> = {},
): CloudSharedList {
  const rules = overrides.rules ?? makeRules();
  return {
    cloudId: 'lst_a1b2c3d4e5f6a7b8c9d0',
    name: 'Deep Work Setup',
    description: 'Blocks feeds and chat during work blocks',
    authorName: 'Laury',
    visibility: 'public',
    version: 2,
    contentHash: 'abc123hash',
    ruleCount:
      rules.websites.length +
      rules.elements.length +
      rules.apps.length +
      rules.blocklists.length,
    counts: {
      websites: rules.websites.length,
      elements: rules.elements.length,
      apps: rules.apps.length,
      blocklists: rules.blocklists.length,
    },
    importsCount: 14,
    updatedAtMs: 1_700_000_000_000,
    isOwner: false,
    shareUrl: 'https://dorabora.web.app/lists/lst_a1b2c3d4e5f6a7b8c9d0',
    rules,
    ...overrides,
  };
}

function makeMinimalSnapshot(overrides: Partial<Snapshot> = {}): Snapshot {
  return {
    delay_minutes: 60,
    pending_delay: null,
    blocked_apps: [],
    effective_blocked_apps: [],
    blocked_web: [],
    effective_blocked_web: [],
    enabled_elements: [],
    effective_enabled_elements: [],
    user_rules: [],
    pending_unblocks: {},
    pending_web_removals: {},
    pending_elements: {},
    pending_list_removals: {},
    pending_list_delays: {},
    pending_schedules: {},
    rule_lists: [
      {id: 'default', name: 'Default', is_default: true, source_url: null},
    ],
    list_members: {default: []},
    list_delays: {},
    list_import_counts: {},
    list_local_hashes: {default: 'fnv_hash_1'},
    windows: {},
    quotas: {},
    usage_seconds: {},
    services: [],
    firewall_enabled: false,
    firewall_lockdown: false,
    bookmarks: [],
    history: [],
    downloads: [],
    saved_tabs: [],
    saved_tab_index: 0,
    ...overrides,
  };
}

test('parseCloudListIdInput extracts canonical lst_ IDs from URLs and raw strings', () => {
  assert.equal(
    parseCloudListIdInput(
      'https://dorabora.web.app/lists/lst_a1b2c3d4e5f6a7b8c9d0',
    ),
    'lst_a1b2c3d4e5f6a7b8c9d0',
  );
  assert.equal(
    parseCloudListIdInput('  LST_A1B2C3D4E5F6A7B8C9D0  '),
    'lst_a1b2c3d4e5f6a7b8c9d0',
  );
  assert.equal(parseCloudListIdInput('https://dorabora.web.app/lists/'), null);
  assert.equal(parseCloudListIdInput('lst_short'), null);
});

test('hasUnpublishedLocalListEdits detects owner edits only when live hash diverges', () => {
  const ownedList: RuleList = {
    id: 'work',
    name: 'Work',
    is_default: false,
    source_url: null,
    cloud: {
      cloud_id: 'lst_a1b2c3d4e5f6a7b8c9d0',
      owner_uid: 'uid_owner',
      author_name: 'Laury',
      description: '',
      visibility: 'public',
      synced_version: 1,
      updated_at_ms: 1000,
      synced_hash: 'hash_v1',
    },
  };
  const snapClean = makeMinimalSnapshot({
    rule_lists: [ownedList],
    list_local_hashes: {work: 'hash_v1'},
  });
  const snapDirty = makeMinimalSnapshot({
    rule_lists: [ownedList],
    list_local_hashes: {work: 'hash_v2_edited'},
  });

  assert.equal(hasUnpublishedLocalListEdits(ownedList, snapClean, 'uid_owner'), false);
  assert.equal(hasUnpublishedLocalListEdits(ownedList, snapDirty, 'uid_owner'), true);
  // Non-owners subscribed to someone else's public list do not get owner publish prompts
  assert.equal(hasUnpublishedLocalListEdits(ownedList, snapDirty, 'uid_other'), false);
  assert.equal(hasUnpublishedLocalListEdits(ownedList, snapDirty, null), false);
});

test('requestImportOrUpdateCloudListAction opens confirm-lock modal when delay_minutes > 0', () => {
  let openedDialog: ModalDialogState = {kind: 'none'};
  const fakeStore = {
    snapshot: makeMinimalSnapshot({delay_minutes: 120}),
    openDialog(d: ModalDialogState) {
      openedDialog = d;
    },
  } as unknown as StoreController;

  const remote = makeRemoteList();
  requestImportOrUpdateCloudListAction(fakeStore, remote);

  assert.equal(openedDialog.kind, 'confirm-lock');
  if (openedDialog.kind === 'confirm-lock') {
    assert.equal(openedDialog.delayMinutes, 120);
    assert.equal(openedDialog.action.op, 'cloud-list');
    if (openedDialog.action.op === 'cloud-list') {
      assert.equal(openedDialog.action.isUpdate, false);
      assert.equal(openedDialog.action.remote.cloudId, remote.cloudId);
    }
  }
});

test('publishLocalListToCloudAction exports rules, publishes via bridge, and links snapshot', async () => {
  const remote = makeRemoteList({
    ownerUid: 'uid_me',
    isOwner: true,
    version: 3,
  });
  let linkedCloudId = '';
  let stampedHash = false;
  let lastToast = '';

  const snap = makeMinimalSnapshot({
    rule_lists: [
      {id: 'focus', name: 'Deep Work Setup', is_default: false, source_url: null},
    ],
  });

  const fakeStore = {
    snapshot: snap,
    cloudStatus: {signedIn: true, uid: 'uid_me'},
    cloudListsBusy: false,
    cloudListsError: '',
    shareDialogShareUrl: '',
    availableCloudUpdates: new Map<string, CloudSharedList>([
      [remote.cloudId, remote],
    ]),
    bridge: {
      async exportListRules(listId: string) {
        assert.equal(listId, 'focus');
        return {
          listId: 'focus',
          name: 'Deep Work Setup',
          rules: remote.rules,
          cloud: null,
        };
      },
      async cloudListsCall(action: string, payload: Record<string, unknown>) {
        assert.equal(action, 'publish_list');
        assert.equal(payload.visibility, 'public');
        return {ok: true, list: remote};
      },
      async setListCloudLink(
        _listId: string,
        cloud: {readonly cloud_id: string} | null,
        stampCurrentHash: boolean,
      ) {
        linkedCloudId = cloud?.cloud_id ?? '';
        stampedHash = stampCurrentHash;
        return snap;
      },
    },
    applySnapshot(next: Snapshot) {
      this.snapshot = next;
    },
    emitChange() {},
    closeDialog() {},
    showToast(msg: string) {
      lastToast = msg;
    },
  } as unknown as StoreController;

  await publishLocalListToCloudAction(fakeStore, {
    listId: 'focus',
    visibility: 'public',
    description: 'Blocks feeds and chat during work blocks',
  });

  assert.equal(linkedCloudId, remote.cloudId);
  assert.equal(stampedHash, true);
  assert.equal(fakeStore.availableCloudUpdates.has(remote.cloudId), false);
  assert.match(lastToast, /Published "Deep Work Setup" \(v3\)/);
});

test('toggleListPublicVisibilityAction blocks publishing 0-rule lists and autoSyncPrivateListsAction skips public lists', async () => {
  let toast = '';
  const publishedCalls: string[] = [];
  const snap = makeMinimalSnapshot({
    rule_lists: [
      {id: 'empty', name: 'Empty', is_default: false, source_url: null},
      {id: 'priv', name: 'Private', is_default: false, source_url: null},
      {
        id: 'pub',
        name: 'Public',
        is_default: false,
        source_url: null,
        cloud: {
          cloud_id: 'lst_a1b2c3d4e5f6a7b8c9d0',
          owner_uid: 'uid_me',
          author_name: 'Laury',
          description: '',
          visibility: 'public',
          synced_version: 1,
          updated_at_ms: 1000,
          synced_hash: 'old_hash',
        },
      },
    ],
    list_members: {empty: [], priv: ['web:x.com'], pub: ['web:youtube.com']},
    list_local_hashes: {empty: 'h0', priv: 'h1', pub: 'edited_hash'},
  });

  const fakeStore = {
    snapshot: snap,
    cloudStatus: {signedIn: true, uid: 'uid_me'},
    cloudListsBusy: false,
    cloudListsError: '',
    availableCloudUpdates: new Map<string, CloudSharedList>(),
    bridge: {
      async exportListRules(listId: string) {
        return {listId, name: listId, rules: makeRules(), cloud: null};
      },
      async cloudListsCall(action: string, payload: Record<string, unknown>) {
        if (action === 'publish_list') {
          publishedCalls.push(String(payload.localListId));
        }
        return {ok: true, list: makeRemoteList({visibility: 'private'})};
      },
      async setListCloudLink() {
        return snap;
      },
    },
    applySnapshot() {},
    emitChange() {},
    showToast(msg: string) {
      toast = msg;
    },
  } as unknown as StoreController;

  await toggleListPublicVisibilityAction(fakeStore, 'empty', true);
  assert.match(toast, /Add at least 1 rule/);

  await autoSyncPrivateListsAction(fakeStore);
  assert.deepEqual(publishedCalls, ['priv']);

  publishedCalls.length = 0;
  (fakeStore as {cloudAutoSyncLists: boolean}).cloudAutoSyncLists = false;
  await autoSyncPrivateListsAction(fakeStore);
  assert.deepEqual(publishedCalls, []);
});

test('checkCloudListUpdatesAction & applyRemoteCloudListToStoreAction detect and apply updates', async () => {
  const remoteV2 = makeRemoteList({
    version: 2,
    rules: makeRules({
      blocklists: [
        {
          name: 'StevenBlack Adult',
          url: 'https://raw.githubusercontent.com/StevenBlack/hosts/master/alternates/porn-only/hosts',
        },
      ],
    }),
  });

  const snapV1 = makeMinimalSnapshot({
    delay_minutes: 0,
    rule_lists: [
      {
        id: 'sub1',
        name: 'Deep Work Setup',
        is_default: false,
        source_url: null,
        cloud: {
          cloud_id: remoteV2.cloudId,
          owner_uid: 'uid_author',
          author_name: 'Laury',
          description: '',
          visibility: 'public',
          synced_version: 1,
          updated_at_ms: 1000,
          synced_hash: 'h1',
        },
      },
    ],
  });

  let importedBlocklistUrl = '';
  const fakeStore = {
    hostInfo: {platform: 'android'},
    snapshot: snapV1,
    cloudStatus: {signedIn: false, uid: null},
    cloudListsBusy: false,
    cloudCheckingUpdates: false,
    lastCloudUpdateCheckMs: 0,
    availableCloudUpdates: new Map<string, CloudSharedList>(),
    bridge: {
      async cloudListsCall(action: string, payload?: Record<string, unknown>) {
        if (action === 'check_updates') {
          const items = payload?.items as Array<{cloudId: string; version: number}>;
          assert.equal(items.length, 1);
          assert.equal(items[0]?.version, 1);
          return {updates: [remoteV2]};
        }
        return {};
      },
      async applyCloudList(params: {targetPlatform: string}) {
        assert.equal(params.targetPlatform, 'android');
        return {
          snapshot: snapV1,
          listId: 'sub1',
          missingBlocklists: remoteV2.rules.blocklists,
        };
      },
      async importBlocklistUrl(_name: string, url: string, targetListId: string) {
        importedBlocklistUrl = `${targetListId}|${url}`;
        return snapV1;
      },
      async setListCloudLink() {
        return snapV1;
      },
    },
    applySnapshot(next: Snapshot) {
      this.snapshot = next;
    },
    closeDialog() {
      this.dialog = {kind: 'none'};
    },
    emitChange() {},
    showToast() {},
  } as unknown as StoreController;

  await checkCloudListUpdatesAction(fakeStore, false);
  assert.equal(fakeStore.availableCloudUpdates.size, 1);
  assert.equal(
    fakeStore.availableCloudUpdates.get(remoteV2.cloudId)?.version,
    2,
  );

  await applyRemoteCloudListToStoreAction(fakeStore, remoteV2, true, false);
  assert.equal(fakeStore.availableCloudUpdates.size, 0);
  assert.match(importedBlocklistUrl, /^sub1\|https:\/\/raw\.githubusercontent\.com\//);
});
