//! Multi-source blocklist fetcher and periodic 24-hour auto-refresh (parity with Android `ImportedLists`).

use std::collections::HashSet;
use std::net::ToSocketAddrs;
use std::process::Command;
use std::sync::{Arc, Mutex};

use dorabora_core::{
    bundled_supplement_for_source, cloud::is_blocked_ssrf_host, expand_blocklist_sources,
    parse_and_merge_blocklists, time,
};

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

/// Expands `source_url` (supporting multi-source global mega-lists like `Adult & NSFW` and `No gambling`),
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
    if let Some(supp) = bundled_supplement_for_source(source_url) {
        chunks.push(supp.to_string());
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

fn resolve_safe_public_https_ip(url: &str) -> Option<(String, u16, std::net::IpAddr)> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://")
        || trimmed.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    let rest = &trimmed["https://".len()..];
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let (h, tail) = bracketed.split_once(']')?;
        let p = if tail.is_empty() {
            443u16
        } else {
            tail.strip_prefix(':')?.parse::<u16>().ok()?
        };
        (h.trim().to_ascii_lowercase(), p)
    } else if let Some((h, p_str)) = authority.rsplit_once(':') {
        let p = p_str.parse::<u16>().ok()?;
        (h.trim().to_ascii_lowercase(), p)
    } else {
        (authority.trim().to_ascii_lowercase(), 443u16)
    };
    if host.is_empty() || is_blocked_ssrf_host(&host) {
        return None;
    }
    let addrs: Vec<_> = (host.as_str(), port).to_socket_addrs().ok()?.collect();
    if addrs.is_empty() {
        return None;
    }
    for addr in &addrs {
        if is_blocked_ssrf_host(&addr.ip().to_string()) {
            return None;
        }
    }
    Some((host, port, addrs[0].ip()))
}

fn fetch_url_text(url: &str) -> Option<String> {
    let (host, port, validated_ip) = resolve_safe_public_https_ip(url)?;
    let mut cmd = Command::new("curl");
    let mut args = vec![
        "-fsS".to_string(),
        "--compressed".to_string(),
        "--max-time".to_string(),
        "25".to_string(),
        "--max-filesize".to_string(),
        "33554432".to_string(),
        "--proto".to_string(),
        "=https".to_string(),
    ];
    // Pin DNS resolution to the pre-validated IP when `host` is a domain name (blocks DNS rebinding).
    if host.parse::<std::net::IpAddr>().is_err() {
        args.push("--resolve".to_string());
        args.push(format!("{host}:{port}:{validated_ip}"));
    }
    args.push("--".to_string());
    args.push(url.trim().to_string());
    let out = hide_console_window(&mut cmd).args(&args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}
