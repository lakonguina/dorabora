/**
 * @fileoverview Cloud & Public Rule Lists actions:
 * - Publish / sync local rule lists to `dorabora-cloud` (Private across my devices or Public)
 * - Browse & search Public community lists and My Account lists
 * - Paste share URL / list ID lookup
 * - Self-commitment-safe Import & Update (with automatic cross-OS app translation)
 * - Background & 1-click batch update checks (`POST /v1/lists/check-updates`)
 */

import type {
  CloudListLink,
  CloudSharedList,
  RuleList,
  Snapshot,
} from '../model/types.ts';
import type {StoreController} from './store_controller.ts';
import {displayListName} from '../utils/format.ts';

const LIST_ID_IN_URL_RE = /\b(lst_[a-z0-9]{16,32})\b/i;

/** Extracts a canonical `lst_...` identifier from a pasted share URL or bare ID. */
export function parseCloudListIdInput(raw: string): string | null {
  const match = LIST_ID_IN_URL_RE.exec(raw.trim());
  return match ? match[1]!.toLowerCase() : null;
}

/** Returns true when a cloud-linked list has local edits not yet pushed to `dorabora-cloud`. */
export function hasUnpublishedLocalListEdits(
  list: RuleList,
  snap: Snapshot,
  currentUid: string | null | undefined,
): boolean {
  const link = list.cloud;
  if (!link || !link.synced_hash || !currentUid) return false;
  if (link.owner_uid && link.owner_uid !== currentUid) return false;
  const liveHash = snap.list_local_hashes?.[list.id];
  return Boolean(liveHash && liveHash !== link.synced_hash);
}

function toCloudListLink(
  remote: CloudSharedList,
  fallbackOwnerUid = '',
): CloudListLink {
  return {
    cloud_id: remote.cloudId,
    owner_uid:
      remote.ownerUid ||
      (remote.isOwner ? fallbackOwnerUid : ''),
    author_name: remote.authorName,
    description: remote.description,
    visibility: remote.visibility,
    synced_version: remote.version,
    updated_at_ms: remote.updatedAtMs || Date.now(),
    synced_hash: '',
  };
}

/** Publishes or updates a local rule list on `dorabora-cloud`. */
export async function publishLocalListToCloudAction(
  store: StoreController,
  params: {
    readonly listId: string;
    readonly visibility: 'private' | 'public';
    readonly description: string;
    readonly silent?: boolean;
  },
): Promise<void> {
  if (!store.snapshot) return;
  if (!store.cloudStatus?.signedIn) {
    store.cloudListsError =
      'Sign in with Google first to sync or publish rule lists';
    store.emitChange();
    return;
  }
  store.cloudListsBusy = true;
  store.cloudListsError = '';
  store.emitChange();
  try {
    const exported = await store.bridge.exportListRules(params.listId);
    const listObj = store.snapshot.rule_lists.find(
      (l) => l.id === params.listId,
    );
    const cleanTitle = listObj ? displayListName(listObj) : exported.name;
    const existingCloudId =
      exported.cloud?.owner_uid === store.cloudStatus.uid
        ? exported.cloud.cloud_id
        : undefined;

    const resp = await store.bridge.cloudListsCall<{
      readonly ok: boolean;
      readonly list: CloudSharedList;
    }>('publish_list', {
      ...(existingCloudId ? {cloudId: existingCloudId} : {}),
      localListId: params.listId,
      name: cleanTitle,
      description: params.description.trim(),
      visibility: params.visibility,
      rules: exported.rules,
    });

    const remote = resp.list;
    const link = toCloudListLink(remote, store.cloudStatus.uid ?? '');
    const snap = await store.bridge.setListCloudLink(
      params.listId,
      link,
      true,
    );
    store.availableCloudUpdates.delete(remote.cloudId);
    store.applySnapshot(snap);
    if (!params.silent) {
      store.showToast(
        params.visibility === 'public'
          ? `Published "${remote.name}" (v${remote.version})`
          : `"${remote.name}" is now private`,
      );
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : 'Failed to publish list';
    store.cloudListsError = msg;
    if (!params.silent) {
      store.showToast(msg);
    }
  } finally {
    store.cloudListsBusy = false;
    store.emitChange();
  }
}

/** Toggles a list between Public (listed in Explore with share link) and Private (auto-synced to account). */
export async function toggleListPublicVisibilityAction(
  store: StoreController,
  listId: string,
  makePublic: boolean,
): Promise<void> {
  const snap = store.snapshot;
  if (!snap) return;
  const list = snap.rule_lists.find((l) => l.id === listId);
  if (!list || list.source_url !== null) return;

  if (makePublic) {
    if (!store.cloudStatus?.signedIn) {
      await store.cloudSignInWithGoogle();
      if (!store.cloudStatus?.signedIn) return;
    }
    const members = store.snapshot?.list_members[listId] ?? [];
    if (members.length === 0) {
      store.showToast('Add at least 1 rule before making this list public');
      return;
    }
    await publishLocalListToCloudAction(store, {
      listId,
      visibility: 'public',
      description: list.cloud?.description ?? '',
    });
    return;
  }

  if (!list.cloud?.cloud_id) return;
  if (!store.cloudStatus?.signedIn) {
    await store.unlinkSubscribedCloudList(listId);
    return;
  }
  await publishLocalListToCloudAction(store, {
    listId,
    visibility: 'private',
    description: list.cloud?.description ?? '',
  });
}

/** Silently syncs owned private rule lists to the signed-in Google account in the background. */
export async function autoSyncPrivateListsAction(
  store: StoreController,
  specificListId?: string,
): Promise<void> {
  const snap = store.snapshot;
  const uid = store.cloudStatus?.uid;
  if (!snap || !store.cloudStatus?.signedIn || !uid) return;

  const candidates = snap.rule_lists.filter((l) => {
    if (l.source_url !== null) return false;
    if (specificListId && l.id !== specificListId) return false;
    const link = l.cloud;
    if (link) {
      if (link.owner_uid && link.owner_uid !== uid) return false;
      if (link.visibility === 'public') return false;
      return hasUnpublishedLocalListEdits(l, snap, uid);
    }
    return (snap.list_members[l.id]?.length ?? 0) > 0;
  });

  for (const list of candidates) {
    try {
      const exported = await store.bridge.exportListRules(list.id);
      const cleanTitle = displayListName(list);
      const existingCloudId =
        exported.cloud?.owner_uid === uid ? exported.cloud.cloud_id : undefined;
      const resp = await store.bridge.cloudListsCall<{
        readonly ok: boolean;
        readonly list: CloudSharedList;
      }>('publish_list', {
        ...(existingCloudId ? {cloudId: existingCloudId} : {}),
        localListId: list.id,
        name: cleanTitle,
        description: list.cloud?.description ?? '',
        visibility: 'private',
        rules: exported.rules,
      });
      const remote = resp.list;
      const link = toCloudListLink(remote, uid);
      const updatedSnap = await store.bridge.setListCloudLink(
        list.id,
        link,
        true,
      );
      store.applySnapshot(updatedSnap);
    } catch {
      // Background auto-sync stays non-intrusive when offline or rate-limited.
    }
  }
}

/** Unpublishes a cloud list owned by the current user and unlinks it locally. */
export async function unpublishCloudListAction(
  store: StoreController,
  listId: string,
): Promise<void> {
  const list = store.snapshot?.rule_lists.find((l) => l.id === listId);
  const cloudId = list?.cloud?.cloud_id;
  if (!cloudId) return;

  store.cloudListsBusy = true;
  store.cloudListsError = '';
  store.emitChange();
  try {
    if (
      store.cloudStatus?.signedIn &&
      (!list.cloud?.owner_uid || list.cloud.owner_uid === store.cloudStatus.uid)
    ) {
      await store.bridge.cloudListsCall('delete_list', {cloudId});
    }
    const snap = await store.bridge.setListCloudLink(listId, null, false);
    store.availableCloudUpdates.delete(cloudId);
    store.applySnapshot(snap);
    store.closeDialog();
    store.showToast('Removed list from Cloud');
  } catch (err) {
    const msg =
      err instanceof Error ? err.message : 'Failed to unpublish cloud list';
    store.cloudListsError = msg;
    store.showToast(msg);
  } finally {
    store.cloudListsBusy = false;
    store.emitChange();
  }
}

/** Loads either the Community directory or My Devices lists inside the Explore tab. */
export async function loadCloudListsDirectoryAction(
  store: StoreController,
): Promise<void> {
  const tab = store.cloudDirectoryTab;
  if (tab === 'mine' && !store.cloudStatus?.signedIn) {
    store.cloudMyLists = [];
    store.emitChange();
    return;
  }

  store.cloudListsLoading = true;
  store.cloudListsError = '';
  store.emitChange();
  try {
    if (tab === 'community') {
      const resp = await store.bridge.cloudListsCall<{
        readonly lists?: readonly CloudSharedList[];
      }>('list_public', {
        sort: store.cloudDirectorySort,
        q: store.cloudDirectoryQuery.trim(),
        limit: 40,
      });
      store.cloudPublicLists = Array.isArray(resp.lists) ? resp.lists : [];
    } else {
      await autoSyncPrivateListsAction(store);
      const resp = await store.bridge.cloudListsCall<{
        readonly lists?: readonly CloudSharedList[];
      }>('list_mine');
      store.cloudMyLists = Array.isArray(resp.lists) ? resp.lists : [];
    }
  } catch (err) {
    store.cloudListsError =
      err instanceof Error ? err.message : 'Failed to load cloud lists';
  } finally {
    store.cloudListsLoading = false;
    store.emitChange();
  }
}

/** Fetches a single cloud list preview from a pasted share link or `lst_...` ID. */
export async function lookupCloudListByLinkAction(
  store: StoreController,
  rawInput: string,
): Promise<void> {
  const cloudId = parseCloudListIdInput(rawInput);
  if (!cloudId) {
    store.cloudListsError =
      'Paste a valid Dorabora list link (https://dorabora.web.app/lists/lst_...) or ID';
    store.cloudLinkPreview = null;
    store.emitChange();
    return;
  }
  store.cloudListsLoading = true;
  store.cloudListsError = '';
  store.emitChange();
  try {
    const resp = await store.bridge.cloudListsCall<{
      readonly list?: CloudSharedList;
    }>('get_list', {cloudId});
    store.cloudLinkPreview = resp.list ?? null;
  } catch (err) {
    store.cloudLinkPreview = null;
    store.cloudListsError =
      err instanceof Error ? err.message : 'List not found or private';
  } finally {
    store.cloudListsLoading = false;
    store.emitChange();
  }
}

/** Requests importing or updating a Cloud List (routing through lock confirmation when delay > 0). */
export function requestImportOrUpdateCloudListAction(
  store: StoreController,
  remote: CloudSharedList,
): void {
  const snap = store.snapshot;
  if (!snap) return;
  const existing = snap.rule_lists.find(
    (l) => l.cloud?.cloud_id === remote.cloudId,
  );
  const isUpdate = Boolean(existing);
  const effectiveDelay = existing
    ? (snap.list_delays[existing.id] ?? snap.delay_minutes)
    : snap.delay_minutes;
  const applySchedule = Boolean(
    remote.rules.window !== null || remote.rules.quotaMinutes !== null,
  );

  if (effectiveDelay > 0 && remote.ruleCount > 0) {
    store.openDialog({
      kind: 'confirm-lock',
      title: isUpdate
        ? `Update "${remote.name}" to v${remote.version}?`
        : `Import & lock "${remote.name}"?`,
      detail: `${remote.ruleCount} ${
        remote.ruleCount === 1 ? 'rule' : 'rules'
      } by ${remote.authorName} (v${remote.version}). New rules lock immediately; any removed rules respect your active wait timer.`,
      delayMinutes: effectiveDelay,
      isSystemTool: false,
      confirmLabel: isUpdate
        ? `Apply v${remote.version}`
        : 'Import & lock list',
      action: {
        op: 'cloud-list',
        remote,
        isUpdate,
        applySchedule,
      },
    });
    return;
  }

  void applyRemoteCloudListToStoreAction(
    store,
    remote,
    isUpdate,
    applySchedule,
  );
}

/** Applies a confirmed Cloud List import or update to `dorabora_core` + downloads any new blocklists. */
export async function applyRemoteCloudListToStoreAction(
  store: StoreController,
  remote: CloudSharedList,
  isUpdate: boolean,
  applySchedule: boolean,
): Promise<void> {
  store.cloudListsBusy = true;
  store.emitChange();
  try {
    // Record non-owner import metric (also fetches canonical latest rules).
    let freshRemote = remote;
    if (!isUpdate) {
      const impResp = await store.bridge
        .cloudListsCall<{readonly list?: CloudSharedList}>('import_list', {
          cloudId: remote.cloudId,
        })
        .catch(() => null);
      if (impResp?.list) {
        freshRemote = impResp.list;
      }
    }

    const link = toCloudListLink(freshRemote, store.cloudStatus?.uid ?? '');
    const applied = await store.bridge.applyCloudList({
      cloud: link,
      name: freshRemote.name,
      rules: freshRemote.rules,
      targetPlatform: store.hostInfo.platform,
      applySchedule,
      applySuggestedDelay: false,
    });

    let finalSnap = applied.snapshot;
    if (applied.missingBlocklists.length > 0) {
      for (const bl of applied.missingBlocklists) {
        finalSnap = await store.bridge.importBlocklistUrl(
          bl.name,
          bl.url,
          applied.listId,
        );
      }
      finalSnap = await store.bridge.setListCloudLink(
        applied.listId,
        link,
        true,
      );
    }

    store.availableCloudUpdates.delete(freshRemote.cloudId);
    store.applySnapshot(finalSnap);
    store.showToast(
      isUpdate
        ? `Updated "${freshRemote.name}" to v${freshRemote.version}`
        : `Imported "${freshRemote.name}" (v${freshRemote.version})`,
    );
  } catch (err) {
    store.showToast(
      err instanceof Error ? err.message : 'Failed to apply cloud list',
    );
  } finally {
    store.cloudListsBusy = false;
    store.emitChange();
  }
}

/** Checks `dorabora-cloud` in a single batched RPC for updates across all linked local lists. */
export async function checkCloudListUpdatesAction(
  store: StoreController,
  showFeedbackToast = false,
): Promise<void> {
  const snap = store.snapshot;
  if (!snap) return;
  const linked = snap.rule_lists.filter(
    (l) => l.source_url === null && Boolean(l.cloud?.cloud_id),
  );
  if (linked.length === 0) {
    store.availableCloudUpdates.clear();
    if (showFeedbackToast) {
      store.showToast('No subscribed cloud lists to check');
    }
    store.emitChange();
    return;
  }

  store.cloudCheckingUpdates = true;
  store.emitChange();
  try {
    const items = linked.map((l) => ({
      cloudId: l.cloud!.cloud_id,
      version: l.cloud!.synced_version || 0,
    }));
    const resp = await store.bridge.cloudListsCall<{
      readonly updates?: readonly CloudSharedList[];
    }>('check_updates', {items});

    store.availableCloudUpdates.clear();
    const updates = Array.isArray(resp.updates) ? resp.updates : [];
    for (const u of updates) {
      store.availableCloudUpdates.set(u.cloudId, u);
    }
    store.lastCloudUpdateCheckMs = Date.now();

    if (showFeedbackToast) {
      store.showToast(
        updates.length === 0
          ? 'All cloud lists are up to date'
          : `${updates.length} list ${
              updates.length === 1 ? 'update' : 'updates'
            } available`,
      );
    }
  } catch (err) {
    if (showFeedbackToast) {
      store.showToast(
        err instanceof Error ? err.message : 'Could not check list updates',
      );
    }
  } finally {
    store.cloudCheckingUpdates = false;
    store.emitChange();
  }
}
