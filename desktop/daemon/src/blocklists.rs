//! Multi-source blocklist fetcher and periodic 24-hour auto-refresh (parity with Android `ImportedLists`).

use std::collections::HashSet;
use std::net::ToSocketAddrs;
use std::process::Command;
use std::sync::{Arc, Mutex};

use dorabora_core::{expand_blocklist_sources, parse_and_merge_blocklists, time};

use crate::{hide_console_window, DaemonState};

/// Re-fetch each imported list at most once per 24 hours.
pub const REFRESH_INTERVAL_MS: i64 = 24 * 3_600_000;

/// Checks all imported blocklists due for refresh, fetches their upstream text(s) outside the
/// state lock, and applies updated domain sets cleanly. Silent on network errors.
pub fn refresh_due_blocklists(state: &Arc<Mutex<DaemonState>>) {
    let due: Vec<(String, String)> = {
        let Ok(mut guard) = state.lock() else {
            return;
        };
        let now = time::now_ms();
        let mut to_fetch = Vec::new();
        let lists = guard.store.rule_lists();
        for list in lists {
            let Some(url) = list.source_url else {
                continue;
            };
            if now - guard.store.last_import_refresh(&list.id) < REFRESH_INTERVAL_MS {
                continue;
            }
            // Stamp first so a failing URL isn't retried every tick.
            guard.store.mark_import_refreshed(&list.id, now);
            to_fetch.push((list.id, url));
        }
        if !to_fetch.is_empty() {
            let _ = guard.store.save_to_file(&guard.state_path);
        }
        to_fetch
    };

    for (list_id, url) in due {
        let Ok(domains) = fetch_and_parse_blocklist(&url) else {
            continue;
        };
        if domains.is_empty() {
            continue;
        }
        if let Ok(mut guard) = state.lock() {
            if !guard.store.rule_lists().iter().any(|l| l.id == list_id) {
                continue;
            }
            if !guard.store.import_domains_equal(&list_id, &domains) {
                guard.store.set_import_domains(&list_id, domains);
                let plan = guard.store.reconcile();
                let _ = guard.enforcer.apply(&plan);
                let _ = guard.store.save_to_file(&guard.state_path);
            }
        }
    }
}

/// Expands `source_url` (supporting multi-source global mega-lists like `No porn` and `No gambling`),
/// downloads all reachable HTTPS sources with SSRF protection, and returns the deduplicated root-domain set.
pub fn fetch_and_parse_blocklist(source_url: &str) -> Result<HashSet<String>, String> {
    let sources = expand_blocklist_sources(source_url);
    if sources.is_empty() {
        return Err("Invalid blocklist URL (HTTPS required)".into());
    }
    let mut chunks = Vec::with_capacity(sources.len());
    for url in &sources {
        if let Some(text) = fetch_url_text(url) {
            chunks.push(text);
        }
    }
    if chunks.is_empty() {
        return Err("Could not download blocklist from upstream URL".into());
    }
    let domains = parse_and_merge_blocklists(chunks.iter().map(String::as_str));
    if domains.is_empty() {
        return Err("No valid domains found in downloaded blocklist".into());
    }
    Ok(domains)
}

fn is_safe_public_https_url(url: &str) -> bool {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://")
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let rest = &trimmed["https://".len()..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = host_port
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if host.is_empty() || host == "localhost" || host.ends_with(".local") {
        return false;
    }
    if let Ok(addrs) = (host.as_str(), 443u16).to_socket_addrs() {
        for addr in addrs {
            let ip = addr.ip();
            let is_private_v4 = match ip {
                std::net::IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
                std::net::IpAddr::V6(v6) => (v6.segments()[0] & 0xfe00) == 0xfc00,
            };
            if ip.is_loopback() || ip.is_unspecified() || is_private_v4 {
                return false;
            }
        }
    }
    true
}

fn fetch_url_text(url: &str) -> Option<String> {
    if !is_safe_public_https_url(url) {
        return None;
    }
    let mut cmd = Command::new("curl");
    let out = hide_console_window(&mut cmd)
        .args([
            "-fsSL",
            "--compressed",
            "--max-time",
            "25",
            "--max-filesize",
            "33554432",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--",
            url.trim(),
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}
