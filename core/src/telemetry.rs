//! Cross-platform active-focus activity telemetry tracker (Linux, macOS, Windows, Android).
//!
//! Strictly records ONLY foreground active app and focused active web-tab sessions while the
//! user is not idle, with exact hour-boundary splitting, URL query/fragment sanitization,
//! deterministic `event_id` generation for idempotent cloud sync, and bounded offline persistence.
//! Background apps, background browser tabs, notifications, GPS, Bluetooth, and behavioral agent
//! events are never collected.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::Path;

pub const TELEMETRY_SCHEMA_VERSION: u32 = 3;
pub const MAX_QUEUED_EVENTS: usize = 5_000;
pub const MAX_SEGMENT_MS: i64 = 15 * 60 * 1_000; // Flush long sessions every 15 minutes
pub const MAX_SAMPLE_GAP_MS: i64 = 90_000; // Treat >90s gap (sleep/suspend) as a new session
const MAX_PATH_CHARS: usize = 256;
const MAX_TITLE_CHARS: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityPlatform {
    Linux,
    Macos,
    Windows,
    Android,
}

impl ActivityPlatform {
    pub const fn current_desktop() -> Self {
        #[cfg(target_os = "macos")]
        {
            ActivityPlatform::Macos
        }
        #[cfg(target_os = "windows")]
        {
            ActivityPlatform::Windows
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            ActivityPlatform::Linux
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            ActivityPlatform::Linux => "linux",
            ActivityPlatform::Macos => "macos",
            ActivityPlatform::Windows => "windows",
            ActivityPlatform::Android => "android",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    App,
    Web,
}

impl ActivityKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            ActivityKind::App => "app",
            ActivityKind::Web => "web",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityState {
    Active,
}

impl ActivityState {
    pub const fn as_str(self) -> &'static str {
        match self {
            ActivityState::Active => "active",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub capture_page_titles: bool,
    #[serde(default)]
    pub excluded_domains: BTreeSet<String>,
}

fn default_true() -> bool {
    true
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            capture_page_titles: true,
            excluded_domains: BTreeSet::new(),
        }
    }
}

/// One completed or flushed active-focus segment ready for BigQuery batch ingestion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent {
    pub event_id: String,
    pub schema_version: u32,
    pub device_id: String,
    pub platform: ActivityPlatform,
    pub kind: ActivityKind,
    pub state: ActivityState,
    pub started_at_ms: i64,
    pub ended_at_ms: i64,
    pub duration_sec: u32,
    pub timezone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSample {
    pub app_id: String,
    #[serde(default)]
    pub app_label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TabSample {
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub incognito: bool,
}

/// Periodic point-in-time foreground snapshot reported by the OS host (Desktop or Android).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySample {
    #[serde(default)]
    pub is_user_idle: bool,
    #[serde(default)]
    pub timezone: String,
    #[serde(default)]
    pub active_app: Option<AppSample>,
    #[serde(default)]
    pub active_tab: Option<TabSample>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedWebTarget {
    pub host: String,
    pub path: String,
    pub page_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct SegmentKey {
    kind: ActivityKind,
    app_id: Option<String>,
    host: Option<String>,
    path: Option<String>,
}

#[derive(Debug, Clone)]
struct OpenSegment {
    started_at_ms: i64,
    last_seen_ms: i64,
    timezone: String,
    app_label: Option<String>,
    page_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RawPersistedQueue {
    events: Vec<Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PersistedQueue<'a> {
    events: &'a VecDeque<ActivityEvent>,
}

/// Coalesces periodic foreground OS/browser samples into clean, sanitized, hour-bounded
/// active-focus [`ActivityEvent`]s stored in a bounded offline ring buffer until acknowledged.
#[derive(Debug)]
pub struct ActivityTracker {
    device_id: String,
    platform: ActivityPlatform,
    config: TelemetryConfig,
    open_segments: BTreeMap<SegmentKey, OpenSegment>,
    queue: VecDeque<ActivityEvent>,
    last_sample_ms: Option<i64>,
}

impl ActivityTracker {
    pub fn new(device_id: String, platform: ActivityPlatform, config: TelemetryConfig) -> Self {
        Self {
            device_id,
            platform,
            config,
            open_segments: BTreeMap::new(),
            queue: VecDeque::new(),
            last_sample_ms: None,
        }
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn set_device_id(&mut self, device_id: String) {
        if !device_id.trim().is_empty() {
            self.device_id = device_id.trim().to_string();
        }
    }

    /// Loads persisted offline events, silently discarding any legacy `open` or `event` entries.
    pub fn load_queue(&mut self, path: &Path) -> io::Result<()> {
        if !path.exists() {
            return Ok(());
        }
        let raw = fs::read_to_string(path)?;
        if raw.trim().is_empty() {
            return Ok(());
        }
        if let Ok(parsed) = serde_json::from_str::<RawPersistedQueue>(&raw) {
            self.queue = parsed
                .events
                .into_iter()
                .filter_map(|v| serde_json::from_value::<ActivityEvent>(v).ok())
                .collect();
            while self.queue.len() > MAX_QUEUED_EVENTS {
                self.queue.pop_front();
            }
        }
        Ok(())
    }

    pub fn save_queue(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = PersistedQueue {
            events: &self.queue,
        };
        let bytes = serde_json::to_vec(&payload)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn config(&self) -> &TelemetryConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: TelemetryConfig, now_ms: i64) {
        if !config.enabled && self.config.enabled {
            self.flush_all(now_ms);
        }
        self.config = config;
    }

    pub fn queued_count(&self) -> usize {
        self.queue.len()
    }

    /// Returns up to `max` oldest queued events without removing them (for retry-safe sync).
    pub fn peek_batch(&self, max: usize) -> Vec<ActivityEvent> {
        self.queue.iter().take(max).cloned().collect()
    }

    /// Removes acknowledged `event_id`s from the offline queue after successful cloud sync.
    pub fn ack_events(&mut self, event_ids: &[String]) -> usize {
        if event_ids.is_empty() {
            return 0;
        }
        let acked: HashSet<&str> = event_ids.iter().map(String::as_str).collect();
        let before = self.queue.len();
        self.queue.retain(|e| !acked.contains(e.event_id.as_str()));
        before - self.queue.len()
    }

    /// Processes a periodic foreground sample taken at `now_ms`.
    /// Returns the number of newly finalized active segments appended to the offline queue.
    pub fn record_sample(&mut self, now_ms: i64, sample: &ActivitySample) -> usize {
        if !self.config.enabled {
            return 0;
        }
        let before_queue = self.queue.len();

        // Detect suspend/sleep gap: close stale active segment at its last known timestamp first.
        if let Some(prev_ms) = self.last_sample_ms {
            if now_ms - prev_ms > MAX_SAMPLE_GAP_MS || now_ms < prev_ms {
                self.close_all_at_last_seen();
            }
        }
        self.last_sample_ms = Some(now_ms);

        let tz = if sample.timezone.trim().is_empty() {
            "UTC".to_string()
        } else {
            truncate_chars(sample.timezone.trim(), 64)
        };

        struct PresentMeta {
            app_label: Option<String>,
            page_title: Option<String>,
        }

        let mut present: BTreeMap<SegmentKey, PresentMeta> = BTreeMap::new();

        // Single active focus invariant (only when user is not idle):
        // At any instant on one device, a human has AT MOST ONE active focus target.
        // If a trackable web tab is active inside Dorabora, attribute 100% of that active time
        // to the website (`kind = web`) instead of double-counting it as `app: dorabora`.
        if !sample.is_user_idle {
            let active_web = sample
                .active_tab
                .as_ref()
                .and_then(|tab| sanitize_web_target(tab, &self.config));

            if let Some(target) = active_web {
                present.insert(
                    SegmentKey {
                        kind: ActivityKind::Web,
                        app_id: None,
                        host: Some(target.host),
                        path: Some(target.path),
                    },
                    PresentMeta {
                        app_label: None,
                        page_title: target.page_title,
                    },
                );
            } else if let Some(ref app) = sample.active_app {
                if let Some(clean_id) = sanitize_app_id(&app.app_id) {
                    let label = app
                        .app_label
                        .as_deref()
                        .map(|s| truncate_chars(s.trim(), 120))
                        .filter(|s| !s.is_empty());
                    present.insert(
                        SegmentKey {
                            kind: ActivityKind::App,
                            app_id: Some(clean_id),
                            host: None,
                            path: None,
                        },
                        PresentMeta {
                            app_label: label,
                            page_title: None,
                        },
                    );
                }
            }
        }

        let disappeared: Vec<SegmentKey> = self
            .open_segments
            .keys()
            .filter(|k| !present.contains_key(*k))
            .cloned()
            .collect();
        for key in disappeared {
            if let Some(seg) = self.open_segments.remove(&key) {
                self.emit_segment(&key, &seg, now_ms);
            }
        }

        for (key, meta) in present {
            if let Some(seg) = self.open_segments.get_mut(&key) {
                let crossed_hour = hour_bucket(seg.started_at_ms) != hour_bucket(now_ms);
                let reached_cap = now_ms - seg.started_at_ms >= MAX_SEGMENT_MS;
                if crossed_hour || reached_cap {
                    let split_at = if crossed_hour {
                        next_hour_boundary_ms(seg.started_at_ms).min(now_ms)
                    } else {
                        now_ms
                    };
                    let finished = seg.clone();
                    seg.started_at_ms = split_at;
                    seg.last_seen_ms = now_ms;
                    seg.timezone = tz.clone();
                    if meta.app_label.is_some() {
                        seg.app_label = meta.app_label;
                    }
                    if meta.page_title.is_some() {
                        seg.page_title = meta.page_title;
                    }
                    self.emit_segment(&key, &finished, split_at);
                } else {
                    seg.last_seen_ms = now_ms;
                    if meta.app_label.is_some() {
                        seg.app_label = meta.app_label;
                    }
                    if meta.page_title.is_some() {
                        seg.page_title = meta.page_title;
                    }
                }
            } else {
                self.open_segments.insert(
                    key,
                    OpenSegment {
                        started_at_ms: now_ms,
                        last_seen_ms: now_ms,
                        timezone: tz.clone(),
                        app_label: meta.app_label,
                        page_title: meta.page_title,
                    },
                );
            }
        }

        self.queue.len().saturating_sub(before_queue)
    }

    /// Flushes any active segment up to `now_ms` (e.g. on clean shutdown or sync tick),
    /// clamping across sleep/suspend gaps (> `MAX_SAMPLE_GAP_MS`) so idle sleep never counts.
    pub fn flush_all(&mut self, now_ms: i64) -> usize {
        let before = self.queue.len();
        let keys: Vec<SegmentKey> = self.open_segments.keys().cloned().collect();
        for key in keys {
            if let Some(seg) = self.open_segments.remove(&key) {
                let end =
                    if now_ms - seg.last_seen_ms > MAX_SAMPLE_GAP_MS || now_ms < seg.last_seen_ms {
                        seg.last_seen_ms
                    } else {
                        now_ms
                    };
                self.emit_segment(&key, &seg, end);
            }
        }
        self.queue.len().saturating_sub(before)
    }

    fn close_all_at_last_seen(&mut self) {
        let keys: Vec<SegmentKey> = self.open_segments.keys().cloned().collect();
        for key in keys {
            if let Some(seg) = self.open_segments.remove(&key) {
                self.emit_segment(&key, &seg, seg.last_seen_ms);
            }
        }
    }

    fn emit_segment(&mut self, key: &SegmentKey, seg: &OpenSegment, raw_end_ms: i64) {
        let end_ms = raw_end_ms.max(seg.started_at_ms);
        let duration_ms = end_ms - seg.started_at_ms;
        if duration_ms < 1_000 {
            return;
        }
        let mut cursor = seg.started_at_ms;
        while cursor < end_ms {
            let boundary = next_hour_boundary_ms(cursor).min(end_ms);
            let slice_sec = ((boundary - cursor) / 1_000) as u32;
            if slice_sec > 0 {
                let event_id = deterministic_event_id(
                    &self.device_id,
                    cursor,
                    key.kind,
                    key.app_id.as_deref().unwrap_or(""),
                    key.host.as_deref().unwrap_or(""),
                    key.path.as_deref().unwrap_or(""),
                );
                self.push_event(ActivityEvent {
                    event_id,
                    schema_version: TELEMETRY_SCHEMA_VERSION,
                    device_id: self.device_id.clone(),
                    platform: self.platform,
                    kind: key.kind,
                    state: ActivityState::Active,
                    started_at_ms: cursor,
                    ended_at_ms: boundary,
                    duration_sec: slice_sec,
                    timezone: seg.timezone.clone(),
                    app_id: key.app_id.clone(),
                    app_label: seg.app_label.clone(),
                    host: key.host.clone(),
                    path: key.path.clone(),
                    page_title: seg.page_title.clone(),
                });
            }
            cursor = boundary;
        }
    }

    fn push_event(&mut self, event: ActivityEvent) {
        if self.queue.len() >= MAX_QUEUED_EVENTS {
            self.queue.pop_front();
        }
        self.queue.push_back(event);
    }
}

/// Sanitizes an active browser tab into `(host, clean_path, optional_title)` or `None` if private/excluded.
///
/// Privacy invariants:
/// - Incognito tabs are NEVER recorded.
/// - Only `http://` and `https://` URLs are recorded (never `dorabora://`, `file://`, `about:`, `data:`).
/// - Localhost, loopback IPs, `.local` hosts, and user-excluded domains are NEVER recorded.
/// - All query parameters (`?...`) and URL fragments (`#...`) are stripped to prevent secret leakage.
pub fn sanitize_web_target(
    tab: &TabSample,
    config: &TelemetryConfig,
) -> Option<SanitizedWebTarget> {
    if tab.incognito {
        return None;
    }
    let raw = tab.url.trim();
    let rest = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))?;
    if rest.is_empty() {
        return None;
    }

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host_raw = if host_port.starts_with('[') {
        host_port
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    let host = host_raw.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty()
        || is_private_host(&host)
        || is_excluded_host(&host, &config.excluded_domains)
    {
        return None;
    }

    let after_authority = &rest[authority_end..];
    let raw_path = if after_authority.starts_with('/') {
        let path_end = after_authority
            .find(['?', '#'])
            .unwrap_or(after_authority.len());
        &after_authority[..path_end]
    } else {
        "/"
    };
    let clean_path = if raw_path.is_empty() {
        "/".to_string()
    } else {
        truncate_chars(raw_path, MAX_PATH_CHARS)
    };

    let page_title = if config.capture_page_titles {
        tab.title
            .as_deref()
            .map(|t| truncate_chars(t.trim(), MAX_TITLE_CHARS))
            .filter(|t| !t.is_empty())
    } else {
        None
    };

    Some(SanitizedWebTarget {
        host,
        path: clean_path,
        page_title,
    })
}

fn sanitize_app_id(raw: &str) -> Option<String> {
    let clean = raw.trim().to_ascii_lowercase();
    if clean.is_empty() {
        None
    } else {
        Some(truncate_chars(&clean, 128))
    }
}

fn is_private_host(host: &str) -> bool {
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return true;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                v4.is_private()
                    || v4.is_loopback()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
            }
            IpAddr::V6(v6) => {
                let seg0 = v6.segments()[0];
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (seg0 & 0xfe00) == 0xfc00
                    || (seg0 & 0xffc0) == 0xfe80
            }
        };
    }
    false
}

fn is_excluded_host(host: &str, excluded: &BTreeSet<String>) -> bool {
    excluded.iter().any(|rule| {
        let r = rule.trim().trim_start_matches("www.").to_ascii_lowercase();
        !r.is_empty() && (host == r || host.ends_with(&format!(".{r}")))
    })
}

fn truncate_chars(input: &str, max_units: usize) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for ch in input.chars() {
        let u = ch.len_utf16();
        if units + u > max_units {
            break;
        }
        out.push(ch);
        units += u;
    }
    out
}

fn hour_bucket(ts_ms: i64) -> i64 {
    ts_ms.div_euclid(3_600_000)
}

fn next_hour_boundary_ms(ts_ms: i64) -> i64 {
    (hour_bucket(ts_ms) + 1) * 3_600_000
}

fn deterministic_event_id(
    device_id: &str,
    started_at_ms: i64,
    kind: ActivityKind,
    app_id: &str,
    host: &str,
    path: &str,
) -> String {
    const FNV_OFFSET: u128 = 0x6c62272e07bb0142_62b821756295c58d;
    const FNV_PRIME: u128 = 0x0000000001000000_000000000000013b;
    let mut hash = FNV_OFFSET;
    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= b as u128;
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        hash ^= 0x1f;
        hash = hash.wrapping_mul(FNV_PRIME);
    };
    feed(device_id.as_bytes());
    feed(&started_at_ms.to_be_bytes());
    feed(kind.as_str().as_bytes());
    feed(ActivityState::Active.as_str().as_bytes());
    feed(app_id.as_bytes());
    feed(host.as_bytes());
    feed(path.as_bytes());
    format!("{hash:032x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_urls_and_strips_sensitive_queries_and_private_hosts() {
        let mut cfg = TelemetryConfig {
            enabled: true,
            capture_page_titles: true,
            excluded_domains: BTreeSet::from(["mybank.fr".to_string()]),
        };

        let ok = sanitize_web_target(
            &TabSample {
                url: "https://GitHub.com/lakonguina/dorabora?token=secret123#readme".into(),
                title: Some("  Dorabora Repo  ".into()),
                incognito: false,
            },
            &cfg,
        )
        .expect("public https URL should sanitize");
        assert_eq!(ok.host, "github.com");
        assert_eq!(ok.path, "/lakonguina/dorabora");
        assert_eq!(ok.page_title.as_deref(), Some("Dorabora Repo"));

        assert!(sanitize_web_target(
            &TabSample {
                url: "https://github.com/a".into(),
                incognito: true,
                ..Default::default()
            },
            &cfg
        )
        .is_none());
        assert!(sanitize_web_target(
            &TabSample {
                url: "http://localhost:3000/admin".into(),
                ..Default::default()
            },
            &cfg
        )
        .is_none());
        assert!(sanitize_web_target(
            &TabSample {
                url: "http://192.168.1.42/router".into(),
                ..Default::default()
            },
            &cfg
        )
        .is_none());
        assert!(sanitize_web_target(
            &TabSample {
                url: "https://portal.mybank.fr/accounts".into(),
                ..Default::default()
            },
            &cfg
        )
        .is_none());
        assert!(sanitize_web_target(
            &TabSample {
                url: "dorabora://settings".into(),
                ..Default::default()
            },
            &cfg
        )
        .is_none());

        cfg.capture_page_titles = false;
        let no_title = sanitize_web_target(
            &TabSample {
                url: "https://youtube.com/watch?v=abc".into(),
                title: Some("Secret Video".into()),
                ..Default::default()
            },
            &cfg,
        )
        .unwrap();
        assert_eq!(no_title.path, "/watch");
        assert_eq!(no_title.page_title, None);
    }

    #[test]
    fn coalesces_strictly_active_focus_and_splits_clock_hours() {
        let cfg = TelemetryConfig {
            enabled: true,
            capture_page_titles: true,
            excluded_domains: BTreeSet::new(),
        };
        let mut tracker = ActivityTracker::new("macos-1".into(), ActivityPlatform::Macos, cfg);

        let t0 = 1_700_000_000_000_i64 - (1_700_000_000_000_i64 % 3_600_000) + 3_540_000;
        let t1 = t0 + 30_000;
        let t2 = t0 + 90_000;
        let t3 = t0 + 120_000;

        let sample = ActivitySample {
            is_user_idle: false,
            timezone: "Europe/Paris".into(),
            active_app: Some(AppSample {
                app_id: "dorabora".into(),
                app_label: Some("Dorabora".into()),
            }),
            active_tab: Some(TabSample {
                url: "https://github.com/lakonguina/dorabora".into(),
                title: Some("Dorabora".into()),
                incognito: false,
            }),
        };

        tracker.record_sample(t0, &sample);
        tracker.record_sample(t1, &sample);
        tracker.record_sample(t2, &sample);
        tracker.flush_all(t3);

        let events = tracker.peek_batch(100);
        assert_eq!(
            events.len(),
            2,
            "must emit strictly active web focus without background rows"
        );
        assert_eq!(events[0].platform, ActivityPlatform::Macos);
        assert_eq!(events[0].kind, ActivityKind::Web);
        assert_eq!(events[0].state, ActivityState::Active);
        assert_eq!(events[0].duration_sec, 60);
        assert_eq!(events[1].duration_sec, 60);
    }

    #[test]
    fn user_idle_and_sleep_gaps_emit_zero_background_events() {
        let cfg = TelemetryConfig {
            enabled: true,
            capture_page_titles: true,
            excluded_domains: BTreeSet::new(),
        };
        let mut tracker = ActivityTracker::new("windows-1".into(), ActivityPlatform::Windows, cfg);
        let t0 = 1_700_000_100_000_i64;

        let active_app_sample = ActivitySample {
            is_user_idle: false,
            timezone: "UTC".into(),
            active_app: Some(AppSample {
                app_id: "code".into(),
                app_label: Some("VS Code".into()),
            }),
            active_tab: None,
        };
        tracker.record_sample(t0, &active_app_sample);
        tracker.record_sample(t0 + 20_000, &active_app_sample);

        // User becomes idle -> active segment closes cleanly at t0 + 40s, zero events during idle
        let idle_sample = ActivitySample {
            is_user_idle: true,
            timezone: "UTC".into(),
            active_app: Some(AppSample {
                app_id: "code".into(),
                app_label: Some("VS Code".into()),
            }),
            active_tab: None,
        };
        tracker.record_sample(t0 + 40_000, &idle_sample);
        tracker.record_sample(t0 + 80_000, &idle_sample);
        tracker.flush_all(t0 + 100_000);

        let events = tracker.peek_batch(10);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].app_id.as_deref(), Some("code"));
        assert_eq!(events[0].duration_sec, 40);
    }

    #[test]
    fn load_queue_drops_legacy_open_and_agent_events_while_keeping_active() {
        let tmp = std::env::temp_dir().join("dorabora_telemetry_migrate_test.json");
        fs::write(
            &tmp,
            r#"{
              "events": [
                {
                  "eventId": "0123456789abcdef0123456789abcdef",
                  "schemaVersion": 2,
                  "deviceId": "linux-1",
                  "platform": "linux",
                  "kind": "web",
                  "state": "active",
                  "startedAtMs": 1700000000000,
                  "endedAtMs": 1700000030000,
                  "durationSec": 30,
                  "timezone": "UTC",
                  "host": "github.com",
                  "path": "/"
                },
                {
                  "eventId": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                  "schemaVersion": 2,
                  "deviceId": "linux-1",
                  "platform": "linux",
                  "kind": "web",
                  "state": "open",
                  "startedAtMs": 1700000000000,
                  "endedAtMs": 1700000030000,
                  "durationSec": 30,
                  "timezone": "UTC",
                  "host": "youtube.com"
                },
                {
                  "eventId": "cccccccccccccccccccccccccccccccc",
                  "schemaVersion": 2,
                  "deviceId": "linux-1",
                  "platform": "linux",
                  "kind": "notification",
                  "state": "event",
                  "startedAtMs": 1700000000000,
                  "endedAtMs": 1700000000000,
                  "durationSec": 0,
                  "timezone": "UTC"
                }
              ]
            }"#,
        )
        .unwrap();

        let mut tracker = ActivityTracker::new(
            "linux-1".into(),
            ActivityPlatform::Linux,
            TelemetryConfig::default(),
        );
        tracker.load_queue(&tmp).unwrap();
        let batch = tracker.peek_batch(10);
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].host.as_deref(), Some("github.com"));
        let _ = fs::remove_file(&tmp);
    }
}
