/**
 * @fileoverview Material 3 modal dialogs for Systematic Lock Confirmation,
 * Allowed Hours & Daily Limit, Unlock Wait Time, Lists, and Blocklist Import.
 */

import {html, nothing, type TemplateResult} from 'lit';

import {CHROME_ICONS} from '../icons/chrome_icons.ts';
import type {CloudSharedList, Snapshot} from '../model/types.ts';
import {hasUnpublishedLocalListEdits} from '../state/cloud_lists_actions.ts';
import type {StoreController} from '../state/store_controller.ts';
import {
  displayListName,
  formatCountdown,
  formatDelay,
  hhMmToMinutes,
  minutesToHhMm,
} from '../utils/format.ts';
import {renderMaterialSearchField} from './dorabora-pages.ts';

export function renderModalDialog(store: StoreController): TemplateResult {
  const snap = store.snapshot;
  const dialog = store.dialog;
  if (!snap || dialog.kind === 'none') {
    return html`${nothing}`;
  }

  const onBackdropClick = (e: MouseEvent): void => {
    if (e.target === e.currentTarget) {
      store.closeDialog();
    }
  };

  if (dialog.kind === 'confirm-lock') {
    const waitLabel = formatDelay(dialog.delayMinutes, store.isDevSandbox);
    const hasDelay = dialog.delayMinutes > 0;

    return html`
      <div class="cr-dialog-scrim" @click=${onBackdropClick}>
        <div
          class="cr-dialog"
          role="alertdialog"
          aria-modal="true"
          aria-labelledby="cr-confirm-lock-title"
        >
          <h1 id="cr-confirm-lock-title" class="cr-dialog-title">
            ${dialog.title}
          </h1>
          <div class="cr-row-subtitle" style="font-size:13px">
            ${dialog.detail}
          </div>

          <div
            class="cr-confirm-banner ${hasDelay ? 'is-delayed' : 'is-instant'}"
          >
            ${CHROME_ICONS.lock}
            <div>
              ${hasDelay
                ? html`<strong>Wait time: ${waitLabel}.</strong> Once locked,
                    you will have to wait <strong>${waitLabel}</strong> before
                    unlocking it.`
                : html`<strong>No wait time active.</strong> You can unlock this
                    anytime.`}
            </div>
          </div>

          ${dialog.isSystemTool
            ? html`
                <div class="cr-confirm-banner is-danger">
                  ${CHROME_ICONS.warning}
                  <div>
                    <strong>System utility warning:</strong> Blocking this tool
                    may prevent changing network or device settings while
                    locked.
                  </div>
                </div>
              `
            : nothing}

          <div class="cr-dialog-actions">
            <button
              type="button"
              class="cr-btn cr-btn-outline"
              autofocus
              @click=${() => store.closeDialog()}
            >
              Cancel
            </button>
            <button
              type="button"
              class="cr-btn ${dialog.isSystemTool
                ? 'cr-btn-danger'
                : 'cr-btn-primary'}"
              @click=${() => void store.executeConfirmedLock(dialog.action)}
            >
              ${dialog.confirmLabel}
            </button>
          </div>
        </div>
      </div>
    `;
  }

  if (dialog.kind === 'schedule') {
    const existingWin = snap.windows[dialog.key];
    const existingQuota = snap.quotas[dialog.key];
    const pendingAt = snap.pending_schedules[dialog.key];

    const submitSchedule = (form: HTMLFormElement): void => {
      const hoursToggle = form.elements.namedItem(
        'hoursEnabled',
      ) as HTMLInputElement;
      const startInput = form.elements.namedItem(
        'startTime',
      ) as HTMLInputElement;
      const endInput = form.elements.namedItem('endTime') as HTMLInputElement;
      const quotaInput = form.elements.namedItem(
        'quotaMin',
      ) as HTMLInputElement;

      let win = null;
      if (hoursToggle.checked) {
        const startMin = hhMmToMinutes(startInput.value) ?? 540;
        const endMin = hhMmToMinutes(endInput.value) ?? 1080;
        win = {start_min: startMin, end_min: endMin};
      }
      const rawQuota = quotaInput.value.trim();
      const parsedQuota = rawQuota ? Number(rawQuota) : null;
      const quota =
        parsedQuota !== null && Number.isFinite(parsedQuota) && parsedQuota > 0
          ? Math.round(parsedQuota)
          : null;
      void store.requestSchedule(dialog.key, win, quota);
    };

    return html`
      <div class="cr-dialog-scrim" @click=${onBackdropClick}>
        <form
          class="cr-dialog"
          @submit=${(e: Event) => {
            e.preventDefault();
            submitSchedule(e.currentTarget as HTMLFormElement);
          }}
        >
          <h2 class="cr-dialog-title">${dialog.title}</h2>
          ${pendingAt !== undefined
            ? html`<div class="cr-pending-chip">
                Changes apply in ${formatCountdown(pendingAt, store.nowMs)}
              </div>`
            : nothing}

          <label
            style="display:flex;align-items:center;justify-content:space-between;gap:8px;cursor:pointer"
          >
            <span style="font-weight:500">Only allow during set hours</span>
            <input
              type="checkbox"
              name="hoursEnabled"
              .checked=${store.dialogScheduleHoursEnabled}
              @change=${(e: Event) => {
                store.setDialogScheduleHoursEnabled(
                  (e.target as HTMLInputElement).checked,
                );
              }}
            />
          </label>

          <div
            data-hours-fields
            style=${`display:${store.dialogScheduleHoursEnabled ? 'flex' : 'none'};gap:10px;align-items:center`}
          >
            <div style="flex:1">
              <div class="cr-row-subtitle" style="margin-bottom:4px">From</div>
              <input
                type="time"
                name="startTime"
                class="cr-input"
                value=${minutesToHhMm(existingWin?.start_min ?? 540)}
              />
            </div>
            <div style="flex:1">
              <div class="cr-row-subtitle" style="margin-bottom:4px">Until</div>
              <input
                type="time"
                name="endTime"
                class="cr-input"
                value=${minutesToHhMm(existingWin?.end_min ?? 1260)}
              />
            </div>
          </div>

          ${existingWin !== undefined
            ? html`
                <button
                  type="button"
                  class="cr-btn cr-btn-danger"
                  style="align-self:flex-start"
                  @click=${() =>
                    void store.requestSchedule(
                      dialog.key,
                      null,
                      existingQuota ?? null,
                    )}
                >
                  ${CHROME_ICONS.trash}
                  <span>Remove allowed hours</span>
                </button>
              `
            : nothing}

          <div>
            <div class="cr-row-subtitle" style="margin-bottom:4px">
              Daily time limit (minutes per day, leave blank for no limit)
            </div>
            <input
              type="number"
              min="1"
              max="1440"
              name="quotaMin"
              class="cr-input"
              placeholder="No daily limit"
              value=${existingQuota !== undefined ? String(existingQuota) : ''}
            />
          </div>

          <div class="cr-dialog-actions">
            <button
              type="button"
              class="cr-btn cr-btn-outline"
              autofocus
              @click=${() => store.closeDialog()}
            >
              Cancel
            </button>
            <button type="submit" class="cr-btn cr-btn-primary">Save</button>
          </div>
        </form>
      </div>
    `;
  }

  if (dialog.kind === 'delay') {
    const isList = dialog.listId !== null;
    const currentMin = isList
      ? (snap.list_delays[dialog.listId] ?? null)
      : snap.delay_minutes;
    const draftMin = store.dialogDelayDraft;
    const targetEffectiveMin = draftMin ?? snap.delay_minutes;
    const targetLabel =
      draftMin === null
        ? `Same as default (${formatDelay(snap.delay_minutes, store.isDevSandbox)})`
        : formatDelay(draftMin, store.isDevSandbox);
    const effectiveWaitLabel = formatDelay(
      targetEffectiveMin,
      store.isDevSandbox,
    );
    const isUnchanged = draftMin === currentMin;

    if (store.dialogDelayConfirming) {
      return html`
        <div class="cr-dialog-scrim" @click=${onBackdropClick}>
          <div
            class="cr-dialog"
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="cr-confirm-delay-title"
          >
            <h1 id="cr-confirm-delay-title" class="cr-dialog-title">
              Confirm ${effectiveWaitLabel} unlock wait time?
            </h1>
            <div class="cr-row-subtitle" style="font-size:13px">
              ${dialog.title}
            </div>

            <div class="cr-confirm-banner is-delayed">
              ${CHROME_ICONS.lock}
              <div>
                <strong>Applies immediately.</strong> Once set, you will have to
                wait <strong>${effectiveWaitLabel}</strong> before unlocking
                rules, lowering this timer, or uninstalling Dorabora.
              </div>
            </div>

            <div class="cr-dialog-actions">
              <button
                type="button"
                class="cr-btn cr-btn-outline"
                autofocus
                @click=${() => store.cancelDialogDelayConfirm()}
              >
                Back
              </button>
              <button
                type="button"
                class="cr-btn cr-btn-primary"
                @click=${() => void store.confirmDialogDelay()}
              >
                Confirm ${effectiveWaitLabel}
              </button>
            </div>
          </div>
        </div>
      `;
    }

    return html`
      <div class="cr-dialog-scrim" @click=${onBackdropClick}>
        <form
          class="cr-dialog"
          aria-labelledby="cr-delay-dialog-title"
          @submit=${(e: Event) => {
            e.preventDefault();
            void store.stageOrApplyDialogDelay();
          }}
        >
          <h1 id="cr-delay-dialog-title" class="cr-dialog-title">
            ${dialog.title}
          </h1>
          <div class="cr-row-subtitle">
            Choose a wait time, then click Apply to confirm. Increasing wait
            time applies right away; lowering it waits out your current timer.
          </div>

          <div class="cr-chip-grid">
            ${isList
              ? html`
                  <button
                    type="button"
                    class="cr-choice-chip ${draftMin === null &&
                    store.dialogDelayCustomText === ''
                      ? 'selected'
                      : ''}"
                    @click=${() => store.selectDialogDelayDraft(null)}
                  >
                    Same as default (${formatDelay(
                      snap.delay_minutes,
                      store.isDevSandbox,
                    )})
                  </button>
                `
              : nothing}
            ${store.meta.delay_choices.map(
              (m) => html`
                <button
                  type="button"
                  class="cr-choice-chip ${draftMin === m &&
                  store.dialogDelayCustomText === ''
                    ? 'selected'
                    : ''}"
                  @click=${() => store.selectDialogDelayDraft(m)}
                >
                  ${formatDelay(m, store.isDevSandbox)}
                </button>
              `,
            )}
          </div>

          <div style="display:flex;gap:8px;align-items:center">
            <input
              type="number"
              min="0"
              name="customMin"
              class="cr-input"
              placeholder="Custom minutes…"
              .value=${store.dialogDelayCustomText}
              @input=${(e: Event) =>
                store.setDialogDelayCustomText(
                  (e.target as HTMLInputElement).value,
                )}
            />
          </div>

          <div class="cr-dialog-actions">
            <button
              type="button"
              class="cr-btn cr-btn-outline"
              @click=${() => store.closeDialog()}
            >
              Cancel
            </button>
            <button
              type="submit"
              class="cr-btn cr-btn-primary"
              ?disabled=${isUnchanged}
            >
              ${targetEffectiveMin > 0 ? `Apply (${targetLabel})` : 'Apply'}
            </button>
          </div>
        </form>
      </div>
    `;
  }

  if (dialog.kind === 'new-list' || dialog.kind === 'rename-list') {
    const isRename = dialog.kind === 'rename-list';
    return html`
      <div class="cr-dialog-scrim" @click=${onBackdropClick}>
        <form
          class="cr-dialog"
          @submit=${(e: Event) => {
            e.preventDefault();
            const input = (
              e.currentTarget as HTMLFormElement
            ).elements.namedItem('listName') as HTMLInputElement;
            if (isRename) {
              void store.renameList(dialog.listId, input.value);
            } else {
              void store.createList(input.value);
            }
          }}
        >
          <h2 class="cr-dialog-title">
            ${isRename ? 'Rename list' : 'New list'}
          </h2>
          <input
            type="text"
            name="listName"
            class="cr-input"
            placeholder="e.g. Work hours, Evenings…"
            value=${isRename ? dialog.currentName : ''}
            autofocus
          />
          <div class="cr-dialog-actions">
            <button
              type="button"
              class="cr-btn cr-btn-outline"
              autofocus
              @click=${() => store.closeDialog()}
            >
              Cancel
            </button>
            <button type="submit" class="cr-btn cr-btn-primary">
              ${isRename ? 'Rename' : 'Create'}
            </button>
          </div>
        </form>
      </div>
    `;
  }

  if (dialog.kind === 'import-blocklist') {
    const targetListId = dialog.listId;
    return html`
      <div class="cr-dialog-scrim" @click=${onBackdropClick}>
        <div class="cr-dialog">
          <h2 class="cr-dialog-title">Import website blocklist</h2>
          <div class="cr-row-subtitle">
            Pick a ready-made list or paste a public blocklist link (hosts,
            AdGuard, or domain list):
          </div>

          <div class="cr-chip-grid">
            ${store.meta.blocklist_presets.map(
              (preset) => html`
                <button
                  type="button"
                  class="cr-choice-chip"
                  @click=${() =>
                    void store.importBlocklist(
                      preset.label,
                      preset.url,
                      targetListId,
                    )}
                >
                  + ${preset.label}
                </button>
              `,
            )}
          </div>

          <form
            style="display:flex;flex-direction:column;gap:10px"
            @submit=${(e: Event) => {
              e.preventDefault();
              const form = e.currentTarget as HTMLFormElement;
              const name = (
                form.elements.namedItem('blName') as HTMLInputElement
              ).value;
              const url = (form.elements.namedItem('blUrl') as HTMLInputElement)
                .value;
              if (url.trim()) {
                void store.importBlocklist(
                  name || 'Imported list',
                  url.trim(),
                  targetListId,
                );
              }
            }}
          >
            <input
              type="text"
              name="blName"
              class="cr-input"
              placeholder="List name (e.g. Adult sites)"
            />
            <input
              type="url"
              name="blUrl"
              class="cr-input"
              placeholder="https://raw.githubusercontent.com/.../hosts"
              required
            />
            <div class="cr-dialog-actions">
              <button
                type="button"
                class="cr-btn cr-btn-outline"
                @click=${() => store.closeDialog()}
              >
                Cancel
              </button>
              <button type="submit" class="cr-btn cr-btn-primary">Import</button>
            </div>
          </form>
        </div>
      </div>
    `;
  }

  if (dialog.kind === 'add-path-rule') {
    return html`
      <div class="cr-dialog-scrim" @click=${onBackdropClick}>
        <form
          class="cr-dialog"
          @submit=${(e: Event) => {
            e.preventDefault();
            const input = (
              e.currentTarget as HTMLFormElement
            ).elements.namedItem('pattern') as HTMLInputElement;
            if (input.value.trim()) {
              store.requestLockPathRule(input.value, dialog.listId);
            }
          }}
        >
          <h2 class="cr-dialog-title">Block a website or page</h2>
          <div class="cr-row-subtitle">
            Type a full site (<code>news.ycombinator.com</code>) or a single
            section (<code>x.com/explore</code>, <code>reddit.com/r/popular</code>).
          </div>
          <input
            type="text"
            name="pattern"
            class="cr-input"
            placeholder="example.com/explore"
            value=${dialog.initialDomain ? `${dialog.initialDomain}/` : ''}
            autofocus
          />
          <div class="cr-dialog-actions">
            <button
              type="button"
              class="cr-btn cr-btn-outline"
              autofocus
              @click=${() => store.closeDialog()}
            >
              Cancel
            </button>
            <button type="submit" class="cr-btn cr-btn-primary">
              Continue
            </button>
          </div>
        </form>
      </div>
    `;
  }

  if (dialog.kind === 'edit-bookmark') {
    const existingFolders = Array.from(
      new Set(
        snap.bookmarks
          .map((b) => (b.folder ?? '').trim())
          .filter((f) => f.length > 0),
      ),
    ).sort((a, b) => a.localeCompare(b));

    return html`
      <div class="cr-dialog-scrim" @click=${onBackdropClick}>
        <form
          class="cr-dialog"
          @submit=${(e: Event) => {
            e.preventDefault();
            const form = e.currentTarget as HTMLFormElement;
            const titleVal = (
              form.elements.namedItem('bmTitle') as HTMLInputElement
            ).value;
            const folderVal = (
              form.elements.namedItem('bmFolder') as HTMLInputElement
            ).value;
            void store.saveBookmarkDetails(dialog.url, titleVal, folderVal);
          }}
        >
          <h2 class="cr-dialog-title">
            ${dialog.isNew ? 'Bookmark added' : 'Edit bookmark'}
          </h2>

          <div>
            <div class="cr-row-subtitle" style="margin-bottom:4px">Name</div>
            <input
              type="text"
              name="bmTitle"
              class="cr-input"
              value=${dialog.title}
              autofocus
            />
          </div>

          <div>
            <div class="cr-row-subtitle" style="margin-bottom:4px">
              Folder (leave blank for Bookmarks bar)
            </div>
            <input
              type="text"
              name="bmFolder"
              list="cr-bm-folder-options"
              class="cr-input"
              placeholder="Bookmarks bar"
              value=${dialog.folder}
            />
            <datalist id="cr-bm-folder-options">
              ${existingFolders.map((f) => html`<option value=${f}></option>`)}
            </datalist>
            ${existingFolders.length > 0
              ? html`
                  <div class="cr-chip-grid" style="margin-top:8px">
                    <button
                      type="button"
                      class="cr-choice-chip"
                      @click=${(e: Event) => {
                        const input = (e.currentTarget as HTMLElement)
                          .closest('form')
                          ?.querySelector<HTMLInputElement>(
                            'input[name="bmFolder"]',
                          );
                        if (input) input.value = '';
                      }}
                    >
                      Bookmarks bar
                    </button>
                    ${existingFolders.map(
                      (f) => html`
                        <button
                          type="button"
                          class="cr-choice-chip"
                          @click=${(e: Event) => {
                            const input = (e.currentTarget as HTMLElement)
                              .closest('form')
                              ?.querySelector<HTMLInputElement>(
                                'input[name="bmFolder"]',
                              );
                            if (input) input.value = f;
                          }}
                        >
                          ${f}
                        </button>
                      `,
                    )}
                  </div>
                `
              : nothing}
          </div>

          <div
            class="cr-dialog-actions"
            style="justify-content:space-between;align-items:center"
          >
            <button
              type="button"
              class="cr-btn cr-btn-danger"
              @click=${() => void store.removeBookmark(dialog.url)}
            >
              Remove
            </button>
            <div style="display:flex;gap:8px">
              <button
                type="button"
                class="cr-btn cr-btn-outline"
                @click=${() => store.closeDialog()}
              >
                Cancel
              </button>
              <button type="submit" class="cr-btn cr-btn-primary">Done</button>
            </div>
          </div>
        </form>
      </div>
    `;
  }

  if (dialog.kind === 'share-list') {
    return renderShareListDialog(store, snap, dialog.listId, onBackdropClick);
  }

  if (dialog.kind === 'cloud-directory') {
    return renderCloudDirectoryDialog(store, snap, onBackdropClick);
  }

  return html`${nothing}`;
}

function renderShareListDialog(
  store: StoreController,
  snap: Snapshot,
  listId: string,
  onBackdropClick: (e: MouseEvent) => void,
): TemplateResult {
  const list = snap.rule_lists.find((l) => l.id === listId);
  if (!list) {
    return html`${nothing}`;
  }
  const title = displayListName(list);
  const memberCount = snap.list_members[list.id]?.length ?? 0;
  const signedIn = Boolean(store.cloudStatus?.signedIn);
  const cloudLink = list.cloud;
  const isSubscribedExternal = Boolean(
    cloudLink?.cloud_id &&
      cloudLink.owner_uid &&
      cloudLink.owner_uid !== store.cloudStatus?.uid,
  );
  const hasLocalEdits = hasUnpublishedLocalListEdits(
    list,
    snap,
    store.cloudStatus?.uid,
  );
  const shareUrl =
    store.shareDialogShareUrl ||
    (cloudLink?.cloud_id && cloudLink.visibility === 'public'
      ? `https://dorabora.web.app/lists/${cloudLink.cloud_id}`
      : '');
  const showShareUrl =
    Boolean(shareUrl) &&
    (isSubscribedExternal ||
      cloudLink?.visibility === 'public' ||
      store.shareDialogVisibility === 'public');

  const requiresAtLeastOneRule =
    store.shareDialogVisibility === 'public' && memberCount === 0;

  let primaryLabel =
    store.shareDialogVisibility === 'public'
      ? 'Publish list'
      : 'Sync to account';
  if (cloudLink && !isSubscribedExternal) {
    if (
      hasLocalEdits ||
      cloudLink.visibility !== store.shareDialogVisibility ||
      (cloudLink.description ?? '') !== store.shareDialogDescription.trim()
    ) {
      primaryLabel = hasLocalEdits
        ? `Publish v${cloudLink.synced_version + 1}`
        : 'Save changes';
    } else {
      primaryLabel = 'Sync now';
    }
  } else if (isSubscribedExternal) {
    primaryLabel =
      store.shareDialogVisibility === 'public'
        ? 'Publish my own copy'
        : 'Save copy to my account';
  }

  return html`
    <div class="cr-dialog-scrim" @click=${onBackdropClick}>
      <div
        class="cr-dialog cr-dialog-medium"
        role="dialog"
        aria-modal="true"
        aria-labelledby="cr-share-list-title"
      >
        <div class="cr-dialog-head">
          <div>
            <h2 id="cr-share-list-title" class="cr-dialog-title">
              Share &amp; sync "${title}"
            </h2>
            <div class="cr-row-subtitle">
              ${memberCount} ${memberCount === 1 ? 'rule' : 'rules'} in this
              list
              ${cloudLink?.cloud_id
                ? ` · v${cloudLink.synced_version}`
                : ''}
            </div>
          </div>
          <button
            type="button"
            class="cr-icon-btn"
            aria-label="Close dialog"
            @click=${() => store.closeDialog()}
          >
            ${CHROME_ICONS.close}
          </button>
        </div>

        ${isSubscribedExternal && cloudLink
          ? html`
              <div class="cr-confirm-banner is-instant">
                ${CHROME_ICONS.globe}
                <div>
                  <strong>
                    Subscribed to ${cloudLink.author_name || 'Community'} ·
                    v${cloudLink.synced_version}.
                  </strong>
                  Updates from the author can be checked and applied anytime.
                </div>
              </div>
            `
          : nothing}

        ${showShareUrl
          ? html`
              <div class="cr-share-url-box">
                <div class="cr-share-url-text" title=${shareUrl}>
                  ${shareUrl}
                </div>
                <button
                  type="button"
                  class="cr-btn cr-btn-tonal cr-copy-btn ${store.copyLinkCopied
                    ? 'is-copied'
                    : ''}"
                  aria-label="Copy share link"
                  @click=${() => void store.copyShareLink(shareUrl)}
                >
                  ${store.copyLinkCopied
                    ? CHROME_ICONS.check
                    : CHROME_ICONS.copy}
                  <span>${store.copyLinkCopied ? 'Copied' : 'Copy link'}</span>
                </button>
              </div>
            `
          : nothing}
        <span role="status" class="cr-sr-only">
          ${store.copyLinkAnnouncement}
        </span>

        ${!signedIn
          ? html`
              <div class="cr-cloud-signin-box">
                <div class="cr-row-title">Sign in to sync or publish</div>
                <div
                  class="cr-row-subtitle"
                  style="white-space:normal;text-wrap:pretty"
                >
                  Use your Google account to sync private lists across your PC
                  and phone, or publish public lists for the Dorabora community.
                </div>
                <button
                  type="button"
                  class="cr-btn cr-btn-primary"
                  style="align-self:flex-start;margin-top:4px"
                  ?disabled=${store.cloudBusy}
                  @click=${() => void store.cloudSignInWithGoogle()}
                >
                  ${store.cloudBusy ? 'Signing in…' : 'Continue with Google'}
                </button>
              </div>
            `
          : html`
              <div
                class="cr-share-options"
                role="radiogroup"
                aria-label="List visibility"
              >
                <button
                  type="button"
                  role="radio"
                  aria-checked=${store.shareDialogVisibility === 'private'
                    ? 'true'
                    : 'false'}
                  class="cr-share-option ${store.shareDialogVisibility ===
                  'private'
                    ? 'selected'
                    : ''}"
                  @click=${() => store.setShareDialogVisibility('private')}
                >
                  <span class="cr-icon-tile surface" aria-hidden="true">
                    ${CHROME_ICONS.devices}
                  </span>
                  <div class="cr-row-body">
                    <div class="cr-row-title">My devices only (Private)</div>
                    <div
                      class="cr-row-subtitle"
                      style="white-space:normal;text-wrap:pretty"
                    >
                      Visible only in your account so you can import and update
                      it across Linux, macOS, Windows, and Android.
                    </div>
                  </div>
                </button>

                <button
                  type="button"
                  role="radio"
                  aria-checked=${store.shareDialogVisibility === 'public'
                    ? 'true'
                    : 'false'}
                  class="cr-share-option ${store.shareDialogVisibility ===
                  'public'
                    ? 'selected'
                    : ''}"
                  @click=${() => store.setShareDialogVisibility('public')}
                >
                  <span class="cr-icon-tile emerald" aria-hidden="true">
                    ${CHROME_ICONS.globe}
                  </span>
                  <div class="cr-row-body">
                    <div class="cr-row-title">Public on Dorabora</div>
                    <div
                      class="cr-row-subtitle"
                      style="white-space:normal;text-wrap:pretty"
                    >
                      Listed in the public directory with a shareable link.
                      Anyone can import it in 1 click and pull your updates.
                    </div>
                  </div>
                </button>
              </div>

              <div>
                <div class="cr-row-subtitle" style="margin-bottom:4px">
                  Short description (optional)
                </div>
                <input
                  type="text"
                  maxlength="240"
                  class="cr-input"
                  placeholder="e.g. Deep work setup: blocks algorithmic feeds and gaming"
                  .value=${store.shareDialogDescription}
                  @input=${(e: Event) =>
                    store.setShareDialogDescription(
                      (e.target as HTMLInputElement).value,
                    )}
                />
              </div>

              ${requiresAtLeastOneRule
                ? html`
                    <div class="cr-confirm-banner is-delayed">
                      ${CHROME_ICONS.info}
                      <div>
                        Add at least 1 rule to this list before publishing it
                        publicly.
                      </div>
                    </div>
                  `
                : nothing}
            `}

        ${store.cloudListsError
          ? html`
              <div class="cr-confirm-banner is-danger">
                ${CHROME_ICONS.warning}
                <div>${store.cloudListsError}</div>
              </div>
            `
          : nothing}

        <div
          class="cr-dialog-actions"
          style="justify-content:space-between;align-items:center;flex-wrap:wrap"
        >
          <div>
            ${cloudLink?.cloud_id
              ? isSubscribedExternal
                ? html`
                    <button
                      type="button"
                      class="cr-btn cr-btn-outline"
                      ?disabled=${store.cloudListsBusy}
                      @click=${() =>
                        void store.unlinkSubscribedCloudList(list.id)}
                    >
                      Disconnect sync
                    </button>
                  `
                : signedIn
                  ? html`
                      <button
                        type="button"
                        class="cr-btn cr-btn-danger"
                        ?disabled=${store.cloudListsBusy}
                        @click=${() => void store.unpublishCloudList(list.id)}
                      >
                        ${CHROME_ICONS.trash}
                        <span>Unpublish</span>
                      </button>
                    `
                  : nothing
              : nothing}
          </div>
          <div style="display:flex;gap:8px;margin-left:auto">
            <button
              type="button"
              class="cr-btn cr-btn-outline"
              @click=${() => store.closeDialog()}
            >
              Close
            </button>
            ${signedIn
              ? html`
                  <button
                    type="button"
                    class="cr-btn cr-btn-primary"
                    ?disabled=${store.cloudListsBusy || requiresAtLeastOneRule}
                    @click=${() => void store.publishLocalListToCloud(list.id)}
                  >
                    ${store.cloudListsBusy ? 'Saving…' : primaryLabel}
                  </button>
                `
              : nothing}
          </div>
        </div>
      </div>
    </div>
  `;
}

function renderCloudDirectoryDialog(
  store: StoreController,
  snap: Snapshot,
  onBackdropClick: (e: MouseEvent) => void,
): TemplateResult {
  const tab = store.cloudDirectoryTab;
  const activeItems =
    tab === 'public' ? store.cloudPublicLists : store.cloudMyLists;

  return html`
    <div class="cr-dialog-scrim" @click=${onBackdropClick}>
      <div
        class="cr-dialog cr-dialog-wide"
        role="dialog"
        aria-modal="true"
        aria-labelledby="cr-cloud-dir-title"
      >
        <div class="cr-dialog-head">
          <div>
            <h2 id="cr-cloud-dir-title" class="cr-dialog-title">
              Community &amp; synced lists
            </h2>
            <div class="cr-row-subtitle">
              Import public setups or sync your own rule lists across devices.
            </div>
          </div>
          <button
            type="button"
            class="cr-icon-btn"
            aria-label="Close dialog"
            @click=${() => store.closeDialog()}
          >
            ${CHROME_ICONS.close}
          </button>
        </div>

        <div
          class="cr-blocking-tabs"
          role="tablist"
          aria-label="Cloud list sources"
        >
          <button
            type="button"
            role="tab"
            class="cr-blocking-tab ${tab === 'public' ? 'is-active' : ''}"
            aria-selected=${tab === 'public' ? 'true' : 'false'}
            @click=${() => store.setCloudDirectoryTab('public')}
          >
            Public lists
          </button>
          <button
            type="button"
            role="tab"
            class="cr-blocking-tab ${tab === 'mine' ? 'is-active' : ''}"
            aria-selected=${tab === 'mine' ? 'true' : 'false'}
            @click=${() => store.setCloudDirectoryTab('mine')}
          >
            My account
          </button>
          <button
            type="button"
            role="tab"
            class="cr-blocking-tab ${tab === 'link' ? 'is-active' : ''}"
            aria-selected=${tab === 'link' ? 'true' : 'false'}
            @click=${() => store.setCloudDirectoryTab('link')}
          >
            By link
          </button>
        </div>

        ${tab === 'public'
          ? html`
              <div class="cr-cloud-toolbar">
                <div style="flex:1;min-width:200px">
                  ${renderMaterialSearchField(
                    'Search public lists…',
                    store.cloudDirectoryQuery,
                    (q) => store.setCloudDirectoryQuery(q),
                  )}
                </div>
                <div style="display:flex;align-items:center;gap:6px">
                  <button
                    type="button"
                    class="cr-choice-chip ${store.cloudDirectorySort ===
                    'popular'
                      ? 'selected'
                      : ''}"
                    @click=${() => store.setCloudDirectorySort('popular')}
                  >
                    Popular
                  </button>
                  <button
                    type="button"
                    class="cr-choice-chip ${store.cloudDirectorySort ===
                    'recent'
                      ? 'selected'
                      : ''}"
                    @click=${() => store.setCloudDirectorySort('recent')}
                  >
                    Recent
                  </button>
                  <button
                    type="button"
                    class="cr-icon-btn"
                    aria-label="Reload directory"
                    title="Reload directory"
                    ?disabled=${store.cloudListsLoading}
                    @click=${() => void store.loadCloudListsDirectory()}
                  >
                    ${CHROME_ICONS.reload}
                  </button>
                </div>
              </div>
            `
          : nothing}

        ${store.cloudListsError
          ? html`
              <div class="cr-confirm-banner is-danger">
                ${CHROME_ICONS.warning}
                <div>${store.cloudListsError}</div>
              </div>
            `
          : nothing}

        ${tab === 'link'
          ? html`
              <form
                style="display:flex;gap:8px;align-items:center;flex-wrap:wrap"
                @submit=${(e: Event) => {
                  e.preventDefault();
                  void store.lookupCloudListByLink();
                }}
              >
                <input
                  type="text"
                  class="cr-input"
                  style="flex:1;min-width:220px"
                  placeholder="https://dorabora.web.app/lists/lst_... or lst_..."
                  .value=${store.cloudLinkInput}
                  @input=${(e: Event) =>
                    store.setCloudLinkInput(
                      (e.target as HTMLInputElement).value,
                    )}
                  autofocus
                />
                <button
                  type="submit"
                  class="cr-btn cr-btn-primary"
                  ?disabled=${store.cloudListsLoading ||
                  !store.cloudLinkInput.trim()}
                >
                  ${store.cloudListsLoading ? 'Loading…' : 'Preview list'}
                </button>
              </form>

              ${store.cloudLinkPreview
                ? html`
                    <div class="cr-cloud-dir-list">
                      ${renderCloudDirectoryCard(
                        store,
                        snap,
                        store.cloudLinkPreview,
                      )}
                    </div>
                  `
                : html`
                    <div class="cr-cloud-empty">
                      Paste a shared Dorabora list link or ID to inspect its
                      rules before importing.
                    </div>
                  `}
            `
          : tab === 'mine' && !store.cloudStatus?.signedIn
            ? html`
                <div class="cr-cloud-signin-box">
                  <div class="cr-row-title">
                    Sign in to access your synced lists
                  </div>
                  <div
                    class="cr-row-subtitle"
                    style="white-space:normal;text-wrap:pretty"
                  >
                    Lists you sync on PC or Android appear here so you can
                    import them onto any device in one click.
                  </div>
                  <button
                    type="button"
                    class="cr-btn cr-btn-primary"
                    style="align-self:flex-start;margin-top:4px"
                    ?disabled=${store.cloudBusy}
                    @click=${() => void store.cloudSignInWithGoogle()}
                  >
                    ${store.cloudBusy ? 'Signing in…' : 'Continue with Google'}
                  </button>
                </div>
              `
            : store.cloudListsLoading
              ? html`
                  <div class="cr-cloud-empty">Loading rule lists…</div>
                `
              : activeItems.length === 0
                ? html`
                    <div class="cr-cloud-empty">
                      ${tab === 'mine'
                        ? 'No lists saved to your account yet. Open any list and tap "Share & sync" to add one.'
                        : store.cloudDirectoryQuery.trim()
                          ? 'No public lists match your search.'
                          : 'No public lists published yet. Open any of your rule lists and tap "Share & sync" to publish the first one.'}
                    </div>
                  `
                : html`
                    <div class="cr-cloud-dir-list">
                      ${activeItems.map((item) =>
                        renderCloudDirectoryCard(store, snap, item),
                      )}
                    </div>
                  `}
      </div>
    </div>
  `;
}

function renderCloudDirectoryCard(
  store: StoreController,
  snap: Snapshot,
  item: CloudSharedList,
): TemplateResult {
  const localMatch = snap.rule_lists.find(
    (l) => l.cloud?.cloud_id === item.cloudId,
  );
  const syncedVersion = localMatch?.cloud?.synced_version ?? 0;
  const hasNewerVersion = Boolean(localMatch && syncedVersion < item.version);
  const isUpToDate = Boolean(localMatch && syncedVersion >= item.version);

  const countParts: string[] = [];
  if (item.counts.websites > 0) {
    countParts.push(
      `${item.counts.websites} ${
        item.counts.websites === 1 ? 'site' : 'sites'
      }`,
    );
  }
  if (item.counts.elements > 0) {
    countParts.push(
      `${item.counts.elements} ${
        item.counts.elements === 1 ? 'feed filter' : 'feed filters'
      }`,
    );
  }
  if (item.counts.apps > 0) {
    countParts.push(
      `${item.counts.apps} ${item.counts.apps === 1 ? 'app' : 'apps'}`,
    );
  }
  if (item.counts.blocklists > 0) {
    countParts.push(
      `${item.counts.blocklists} ${
        item.counts.blocklists === 1 ? 'blocklist' : 'blocklists'
      }`,
    );
  }
  if (item.rules.window) {
    countParts.push(
      `${minutesToHhMm(item.rules.window.start_min)}–${minutesToHhMm(
        item.rules.window.end_min,
      )}`,
    );
  }
  if (item.rules.quotaMinutes !== null && item.rules.quotaMinutes > 0) {
    countParts.push(`${item.rules.quotaMinutes} min/day`);
  }

  const previewSamples: string[] = [
    ...item.rules.websites.slice(0, 3),
    ...item.rules.elements.slice(0, 2).map((e) => e.replace('|', ' · ')),
    ...item.rules.apps.slice(0, 2),
    ...item.rules.blocklists.slice(0, 1).map((b) => b.name),
  ].slice(0, 5);
  const remainingPreview = Math.max(0, item.ruleCount - previewSamples.length);

  return html`
    <div class="cr-cloud-item-card">
      <div class="cr-cloud-item-top">
        <div class="cr-row-body">
          <div class="cr-row-title-line" style="flex-wrap:wrap">
            <div class="cr-row-title">${item.name}</div>
            <span
              class="cr-cloud-badge ${item.visibility === 'public'
                ? 'is-public'
                : ''}"
            >
              ${item.visibility === 'private' ? 'Private' : 'Public'} ·
              v${item.version}
            </span>
          </div>
          <div class="cr-row-subtitle">
            by ${item.authorName}
            ${item.visibility === 'public'
              ? ` · ${item.importsCount} ${
                  item.importsCount === 1 ? 'import' : 'imports'
                }`
              : ''}
            ${countParts.length > 0 ? ` · ${countParts.join(' · ')}` : ''}
          </div>
        </div>

        ${hasNewerVersion
          ? html`
              <button
                type="button"
                class="cr-btn cr-btn-primary"
                ?disabled=${store.cloudListsBusy}
                @click=${() => store.requestImportOrUpdateCloudList(item)}
              >
                Update to v${item.version}
              </button>
            `
          : isUpToDate
            ? html`
                <span class="cr-cloud-installed-pill">
                  ${CHROME_ICONS.check}
                  <span>Installed</span>
                </span>
              `
            : html`
                <button
                  type="button"
                  class="cr-btn cr-btn-primary"
                  ?disabled=${store.cloudListsBusy}
                  @click=${() => store.requestImportOrUpdateCloudList(item)}
                >
                  Import
                </button>
              `}
      </div>

      ${item.description
        ? html`
            <div class="cr-cloud-item-desc">${item.description}</div>
          `
        : nothing}

      ${previewSamples.length > 0
        ? html`
            <div class="cr-cloud-preview-chips">
              ${previewSamples.map(
                (sample) => html`<span class="cr-cat-badge">${sample}</span>`,
              )}
              ${remainingPreview > 0
                ? html`<span class="cr-cat-badge">
                    +${remainingPreview} more
                  </span>`
                : nothing}
            </div>
          `
        : nothing}
    </div>
  `;
}
