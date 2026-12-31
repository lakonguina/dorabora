//! Platform-agnostic core for Dorabora.
//!
//! Holds all intent state, one-way reflection delay commitment logic, schedules, quotas,
//! rule lists, imported blocklist parsing/matching, and declarative reconcile planning.

pub const CORE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod catalog;
pub mod cloud;
pub mod cosmetics;
pub mod imported;
pub mod model;
pub mod pending;
pub mod rpc;
pub mod store;
pub mod telemetry;
pub mod time;
pub mod url_rules;

pub use catalog::{
    blocklist_presets, bundled_supplement_for_source, default_services, element_catalog,
    elements_for, expand_blocklist_sources, format_delay, is_legacy_stevenblack_adult_url,
    BlocklistPreset, ElementRule, ServiceDef, ADULT_MEGALIST_PRIMARY_URL, ADULT_MEGALIST_SOURCES,
    BUNDLED_NITTER_LIST, BUNDLED_NSFW_BYPASSES_LIST, BUNDLED_REDLIB_LIST, CATEGORY_ADULT,
    CATEGORY_CUSTOM, CATEGORY_DATING, CATEGORY_GAMBLING, CATEGORY_GAMES, CATEGORY_MESSAGING,
    CATEGORY_SEARCH_AI, CATEGORY_SHOPPING, CATEGORY_SOCIAL, CATEGORY_VIDEO, DELAY_CHOICES_MINUTES,
    GAMBLING_MEGALIST_PRIMARY_URL, GITHUB_REPO, LEGACY_STEVENBLACK_GAMBLING_URL, NITTER_SOURCE_URL,
    NSFW_BYPASSES_SOURCE_URL, REDLIB_SOURCE_URL,
};
pub use cosmetics::build_cosmetic_script;
pub use imported::{parse_and_merge_blocklists, parse_blocklist, suffix_match};
pub use model::{
    Bookmark, CloudBlocklistRef, CloudListLink, DownloadEntry, HistoryEntry, PendingAction,
    PendingKind, ReconcilePlan, RuleList, ScheduleKeys, SharedListRules, Snapshot, StoreState,
    Window, DEFAULT_LIST_ID, SCHEMA_VERSION,
};
pub use pending::PendingQueue;
pub use rpc::{CoreRpcRequest, CoreRpcResponse, RpcOutcome};
pub use store::{schedule_key_of, schedule_payload, schedule_target_of, Store};
