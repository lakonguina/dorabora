/**
 * @fileoverview Immutable domain, browser, theme, and host-capability types
 * shared across PC (Pure Chromium Extension) and Android (GeckoView + WebUI).
 *
 * Follows the Google TypeScript Style Guide: named exports only, readonly
 * data structures, and strict nullability.
 */

/** Host platform running the unified Chrome WebUI. */
export type HostPlatform = 'desktop' | 'android';

/** Material You tonal seed palettes ("Customize Chrome" style). */
export type ThemeSeed = 'sage' | 'cobalt' | 'lavender' | 'terracotta';

/** Light / Dark appearance preference. */
export type ColorMode = 'system' | 'light' | 'dark';

/** Configurable omnibox & context-menu web search engines. */
export type SearchEngineId =
  | 'google'
  | 'duckduckgo'
  | 'brave'
  | 'ecosia'
  | 'startpage';

/** Browser startup behavior preference. */
export type StartupMode = 'restore' | 'newtab';

/** Internal `dorabora://` browser pages (analogous to `chrome://`). */
export type InternalPageKind =
  | 'newtab'
  | 'blocking'
  | 'activity'
  | 'bookmarks'
  | 'history'
  | 'downloads'
  | 'settings';

/** Dedicated subpage sections inside `dorabora://settings`. */
export type SettingsSection =
  | 'account'
  | 'search'
  | 'appearance'
  | 'permissions'
  | 'dev';

/** Runtime metadata and capability flags provided by the native host. */
export interface HostInfo {
  readonly platform: HostPlatform;
  readonly appVersion: string;
  readonly coreVersion: string;
  readonly isDev: boolean;
  readonly enforcementActive: boolean;
  readonly enforcementSummary: string;
  readonly chromeExtension?: boolean;
}

/** Daily allowed-hours window in minutes from local midnight (`0..1440`). */
export interface WindowRule {
  readonly start_min: number;
  readonly end_min: number;
}

/** Referenced HTTPS domain blocklist bundled inside a shared Cloud Rule List. */
export interface CloudBlocklistRef {
  readonly name: string;
  readonly url: string;
}

/** Cross-platform rule payload synced or published via `dorabora-cloud` (`/v1/lists`). */
export interface SharedListRules {
  readonly websites: readonly string[];
  readonly elements: readonly string[];
  readonly apps: readonly string[];
  readonly blocklists: readonly CloudBlocklistRef[];
  readonly window: WindowRule | null;
  readonly quotaMinutes: number | null;
  readonly suggestedDelayMinutes: number | null;
}

/** Cloud sync & subscription metadata persisted on a local `RuleList`. */
export interface CloudListLink {
  readonly cloud_id: string;
  readonly owner_uid: string;
  readonly author_name: string;
  readonly description: string;
  readonly visibility: 'private' | 'public' | string;
  readonly synced_version: number;
  readonly updated_at_ms: number;
  readonly synced_hash: string;
}

/** Remote shared/public list returned by `dorabora-cloud` (`/v1/lists*`). */
export interface CloudSharedList {
  readonly cloudId: string;
  readonly name: string;
  readonly description: string;
  readonly authorName: string;
  readonly visibility: 'private' | 'public';
  readonly version: number;
  readonly contentHash: string;
  readonly ruleCount: number;
  readonly counts: {
    readonly websites: number;
    readonly elements: number;
    readonly apps: number;
    readonly blocklists: number;
  };
  readonly importsCount: number;
  readonly updatedAtMs: number;
  readonly isOwner: boolean;
  readonly shareUrl: string;
  readonly ownerUid?: string;
  readonly localListId?: string;
  readonly rules: SharedListRules;
}

export type CloudListsApiAction =
  | 'list_public'
  | 'list_mine'
  | 'get_list'
  | 'publish_list'
  | 'delete_list'
  | 'import_list'
  | 'check_updates';

/** Rule list ("playlist") or imported hosts domain blocklist. */
export interface RuleList {
  readonly id: string;
  readonly name: string;
  readonly is_default: boolean;
  readonly source_url: string | null;
  readonly cloud?: CloudListLink | null;
}

/** Cross-platform service grouping apps and web domain for one product. */
export interface ServiceDef {
  readonly id: string;
  readonly label: string;
  readonly packages: readonly string[];
  readonly linux_apps: readonly string[];
  readonly domain: string | null;
  readonly category?: string;
}

/** Hideable cosmetic element backed by a bundled CSS/JS rule in `dorabora_core`. */
export interface ElementRule {
  readonly site: string;
  readonly name: string;
  readonly ext_id: string;
  readonly category?: string;
}

/** Built-in hosts blocklist preset. */
export interface BlocklistPreset {
  readonly label: string;
  readonly url: string;
  readonly category?: string;
}

/** Saved browser bookmark entry (with optional folder name). */
export interface Bookmark {
  readonly url: string;
  readonly title: string;
  readonly folder?: string;
}

/** Timestamped browser history entry. */
export interface HistoryEntry {
  readonly url: string;
  readonly title: string;
  readonly visited_ms: number;
}

/** Recorded browser download entry. */
export interface DownloadEntry {
  readonly url: string;
  readonly name: string;
  readonly time_ms: number;
}

/** Discovered launchable OS application (Android package or Linux `.desktop`). */
export interface InstalledApp {
  readonly app_id: string;
  readonly label: string;
  readonly icon_url?: string | null;
  readonly icon_symbolic?: boolean;
}

/** Static metadata returned once at startup by `get_meta`. */
export interface CoreMeta {
  readonly core_version: string;
  readonly element_catalog: readonly ElementRule[];
  readonly delay_choices: readonly number[];
  readonly blocklist_presets: readonly BlocklistPreset[];
}

/** Result of a 1-second quota usage tick. */
export interface TickOutcome {
  readonly newly_hidden_elements: readonly string[];
  readonly url_now_blocked: boolean;
}

/** Immutable snapshot of core state serialized by `dorabora_core` (snake_case). */
export interface Snapshot {
  readonly delay_minutes: number;
  readonly pending_delay: readonly [number, number] | null;
  readonly blocked_apps: readonly string[];
  readonly effective_blocked_apps: readonly string[];
  readonly blocked_web: readonly string[];
  readonly effective_blocked_web: readonly string[];
  readonly enabled_elements: readonly string[];
  readonly effective_enabled_elements: readonly string[];
  readonly user_rules: readonly string[];
  readonly pending_unblocks: Readonly<Record<string, number>>;
  readonly pending_web_removals: Readonly<Record<string, number>>;
  readonly pending_elements: Readonly<Record<string, number>>;
  readonly pending_list_removals: Readonly<Record<string, number>>;
  readonly pending_list_delays: Readonly<Record<string, number>>;
  readonly pending_schedules: Readonly<Record<string, number>>;
  readonly pending_uninstall_at?: number | null;
  readonly uninstall_authorized?: boolean;
  readonly rule_lists: readonly RuleList[];
  readonly list_members: Readonly<Record<string, readonly string[]>>;
  readonly list_delays: Readonly<Record<string, number>>;
  readonly list_import_counts: Readonly<Record<string, number>>;
  readonly list_local_hashes?: Readonly<Record<string, string>>;
  readonly windows: Readonly<Record<string, WindowRule>>;
  readonly quotas: Readonly<Record<string, number>>;
  readonly usage_seconds: Readonly<Record<string, number>>;
  readonly services: readonly ServiceDef[];
  readonly remote_cosmetics_enabled: boolean;
  readonly firewall_enabled: boolean;
  readonly firewall_lockdown: boolean;
  readonly bookmarks: readonly Bookmark[];
  readonly history: readonly string[];
  readonly history_entries?: readonly HistoryEntry[];
  readonly downloads: readonly DownloadEntry[];
  readonly saved_tabs: readonly string[];
  readonly saved_tab_index: number;
}

/** Live UI model of one browser tab (Android native GeckoView + internal pages). */
export interface BrowserTab {
  readonly id: string;
  readonly url: string;
  readonly title: string;
  readonly loading: boolean;
  readonly progress: number;
  readonly canGoBack: boolean;
  readonly canGoForward: boolean;
  readonly blockedUrl: string | null;
  readonly networkError: string | null;
  readonly sslErrorHost: string | null;
  readonly desktopMode: boolean;
  readonly audible: boolean;
  readonly incognito: boolean;
  readonly referrerHost: string;
  readonly internalHistory: readonly string[];
  readonly internalIndex: number;
}

/** Tri-state site permission setting matching Google Chrome Site Settings. */
export type SitePermissionDecision = 'ask' | 'allow' | 'block';

/** Descriptor for a standard Chrome site permission category. */
export interface SitePermissionDef {
  readonly id: string;
  readonly label: string;
  readonly defaultDecision: SitePermissionDecision;
}

/** Global default permissions + per-origin overrides (`"<origin>|<permission>"`). */
export interface SitePermissionsSnapshot {
  readonly defaults: Readonly<Record<string, SitePermissionDecision>>;
  readonly overrides: Readonly<Record<string, 'allow' | 'block'>>;
}

/** Cross-device Firebase account & activity telemetry status (PC + Android). */
export interface CloudAccountStatus {
  readonly signedIn: boolean;
  readonly uid: string | null;
  readonly email: string | null;
  readonly deviceId: string;
  readonly apiUrl: string;
  readonly telemetryEnabled: boolean;
  readonly capturePageTitles: boolean;
  readonly excludedDomains: readonly string[];
  readonly queuedEvents: number;
  readonly lastSyncMs: number | null;
  readonly lastSyncError: string | null;
  readonly usageAccessGranted?: boolean;
  readonly desktopFocusGranted?: boolean;
  readonly desktopFocusNeedsRelogin?: boolean;
  readonly termsAcceptedVersion?: string | null;
  readonly requiredTermsVersion?: string;
  readonly isDefaultBrowser?: boolean;
}

/** Cross-device BigQuery activity overview returned by `GET /v1/stats/overview`. */
export interface CloudActivityOverview {
  readonly totals: {
    readonly totalSec: number;
    readonly linuxSec: number;
    readonly androidSec: number;
    readonly webSec: number;
    readonly appSec: number;
    readonly segmentCount: number;
  };
  readonly devices: readonly {
    readonly deviceId: string;
    readonly name: string;
    readonly platform: string;
    readonly appVersion: string;
    readonly lastSeenAt: string | null;
  }[];
  readonly daily: readonly {
    readonly day: string;
    readonly linuxSec: number;
    readonly androidSec: number;
    readonly totalSec: number;
  }[];
  readonly hourly: readonly {
    readonly hour: number;
    readonly webSec: number;
    readonly appSec: number;
    readonly totalSec: number;
  }[];
  readonly targets: readonly {
    readonly target: string;
    readonly label: string;
    readonly kind: string;
    readonly platform: string;
    readonly path: string | null;
    readonly totalSec: number;
    readonly segments: number;
  }[];
}

/** Active foreground browser tab reported to the Rust activity tracker. */
export interface OpenTabsTelemetryPayload {
  readonly activeTab: {
    readonly url: string;
    readonly title: string;
    readonly incognito: boolean;
  } | null;
}

/** Anchor coordinates for the Back/Forward tab navigation history popover. */
export interface NavHistoryPopoverState {
  readonly x: number;
  readonly y: number;
}

/** Autocomplete suggestion item displayed in the Chrome Omnibox dropdown. */
export interface OmniboxSuggestion {
  readonly kind:
    | 'navigate'
    | 'search'
    | 'bookmark'
    | 'history'
    | 'internal'
    | 'tab';
  readonly label: string;
  readonly secondary?: string;
  readonly value: string;
  readonly faviconDomain?: string;
  readonly tabId?: string;
}

/** Pure data descriptor for a pending lock confirmation action. */
export type LockActionSpec =
  | {readonly op: 'web'; readonly pattern: string}
  | {readonly op: 'path'; readonly pattern: string; readonly listId?: string}
  | {readonly op: 'app'; readonly appId: string}
  | {readonly op: 'element'; readonly id: string}
  | {
      readonly op: 'list-batch';
      readonly listId: string;
      readonly addFacets: readonly string[];
    }
  | {
      readonly op: 'cloud-list';
      readonly remote: CloudSharedList;
      readonly isUpdate: boolean;
      readonly applySchedule: boolean;
    };

/** Modal schedule/delay/list/confirmation dialog state. */
export type ModalDialogState =
  | {readonly kind: 'none'}
  | {
      readonly kind: 'confirm-lock';
      readonly title: string;
      readonly detail: string;
      readonly delayMinutes: number;
      readonly isSystemTool: boolean;
      readonly confirmLabel: string;
      readonly action: LockActionSpec;
    }
  | {
      readonly kind: 'schedule';
      readonly key: string;
      readonly title: string;
    }
  | {
      readonly kind: 'delay';
      readonly listId: string | null;
      readonly title: string;
    }
  | {readonly kind: 'new-list'}
  | {
      readonly kind: 'rename-list';
      readonly listId: string;
      readonly currentName: string;
    }
  | {readonly kind: 'import-blocklist'; readonly listId?: string}
  | {
      readonly kind: 'add-path-rule';
      readonly initialDomain: string;
      readonly listId?: string;
    }
  | {
      readonly kind: 'edit-bookmark';
      readonly url: string;
      readonly title: string;
      readonly folder: string;
      readonly isNew: boolean;
    }
  | {
      readonly kind: 'share-list';
      readonly listId: string;
    }
  | {
      readonly kind: 'cloud-directory';
    };
