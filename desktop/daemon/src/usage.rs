//! Cross-platform process inspection & app quota usage metering (Linux, macOS, Windows).
//!
//! Mirrors Android's `AppUsage` + `PolicyManager` quota-folding: every app belonging to
//! a list with a shared daily quota (or carrying its own per-app quota) accumulates daily
//! seconds while running, and is closed as soon as its quota is exhausted.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::process::{Command, Stdio};

use dorabora_core::{time, ScheduleKeys, Store};

/// Collects running `(pid, candidate_lowercased_names)` across Linux, macOS, and Windows.
pub fn collect_running_pids() -> Vec<(u32, Vec<String>)> {
    let self_pid = std::process::id();

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir("/proc") else {
            return out;
        };
        let mut names = HashSet::new();
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let Ok(pid) = name.parse::<u32>() else {
                continue;
            };
            if pid <= 1 || pid == self_pid {
                continue;
            }
            let proc_path = entry.path();
            // Never meter or terminate root/system daemons (UID < 1000).
            if fs::metadata(&proc_path).is_ok_and(|m| m.uid() < 1000) {
                continue;
            }
            names.clear();
            collect_pid_names(&proc_path, &mut names);
            if !names.is_empty() {
                out.push((pid, names.iter().cloned().collect()));
            }
        }
        out
    }

    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("/bin/ps");
        cmd.args(["-axo", "pid=,uid=,comm="])
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(output) = cmd.output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                return parse_ps_comm_output(&text, self_pid);
            }
        }
        Vec::new()
    }

    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("tasklist");
        crate::hide_console_window(&mut cmd)
            .args(["/FO", "CSV", "/NH"])
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(output) = cmd.output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                return parse_tasklist_csv(&text, self_pid);
            }
        }
        Vec::new()
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = self_pid;
        Vec::new()
    }
}

/// Parses macOS/BSD `ps -axo pid=,uid=,comm=` (or `pid=,comm=`) lines into `(pid, candidate_app_ids)`.
/// Skips system processes (`uid < 501` or `/System/*`), and skips Dorabora's own `.app` bundle.
pub fn parse_ps_comm_output(output: &str, self_pid: u32) -> Vec<(u32, Vec<String>)> {
    let mut out = Vec::new();
    for raw in output.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let Some(pid_str) = parts.next() else {
            continue;
        };
        let Ok(pid) = pid_str.trim().parse::<u32>() else {
            continue;
        };
        if pid <= 1 || pid == self_pid {
            continue;
        }
        let Some(after_pid) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        // Support both `pid=,uid=,comm=` and legacy `pid=,comm=` test fixtures.
        let comm_raw = {
            let mut sub = after_pid.splitn(2, char::is_whitespace);
            let first = sub.next().unwrap_or("");
            if let (Ok(uid), Some(rest)) = (first.trim().parse::<u32>(), sub.next()) {
                if uid < 501 {
                    continue;
                }
                rest.trim()
            } else {
                after_pid
            }
        };
        if comm_raw.is_empty()
            || comm_raw.contains("/Dorabora.app/")
            || comm_raw.starts_with("/System/Library/")
            || comm_raw.starts_with("/usr/libexec/")
            || comm_raw.starts_with("/sbin/")
            || comm_raw.starts_with("/usr/sbin/")
        {
            continue;
        }
        let mut names = Vec::new();
        if let Some(base) = Path::new(comm_raw).file_name().and_then(|s| s.to_str()) {
            let clean = base.trim().to_ascii_lowercase();
            if !clean.is_empty() {
                names.push(clean);
            }
        }
        // Also extract `<BundleName>.app` from paths like `/Applications/Discord.app/Contents/MacOS/Discord`
        for seg in comm_raw.split('/') {
            if let Some(stem) = seg
                .strip_suffix(".app")
                .or_else(|| seg.strip_suffix(".APP"))
            {
                let clean = stem.trim().to_ascii_lowercase();
                if !clean.is_empty() && !names.contains(&clean) {
                    names.push(clean);
                }
            }
        }
        if !names.is_empty() {
            out.push((pid, names));
        }
    }
    out
}

/// Parses Windows `tasklist /FO CSV /NH` lines (`"Discord.exe","4812","Console","1","142,000 K"`)
/// into `(pid, candidate_app_ids)` with `.exe` stripped and lowercased, skipping Session 0
/// `Services` processes and protected Windows shell/system binaries.
pub fn parse_tasklist_csv(output: &str, self_pid: u32) -> Vec<(u32, Vec<String>)> {
    let mut out = Vec::new();
    for raw in output.lines() {
        let line = raw.trim();
        if !line.starts_with('"') {
            continue;
        }
        let cols: Vec<&str> = line.trim_matches('"').split("\",\"").collect();
        if cols.len() < 4 {
            continue;
        }
        let image_raw = cols[0];
        let Ok(pid) = cols[1].trim().parse::<u32>() else {
            continue;
        };
        if pid <= 4 || pid == self_pid {
            continue;
        }
        let session_name = cols[2].trim();
        let session_num = cols[3].trim();
        if session_name.eq_ignore_ascii_case("Services") || session_num == "0" {
            continue;
        }
        let lower = image_raw.trim().to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        let stem = lower.strip_suffix(".exe").unwrap_or(&lower).to_string();
        if matches!(
            stem.as_str(),
            "" | "dorabora"
                | "dorabora_daemon"
                | "dorabora_nmh"
                | "dorabora_launcher"
                | "csrss"
                | "wininit"
                | "winlogon"
                | "lsass"
                | "services"
                | "smss"
                | "svchost"
                | "explorer"
                | "dwm"
                | "sihost"
                | "taskhostw"
                | "ctfmon"
                | "conhost"
                | "msmpeng"
        ) {
            continue;
        }
        let mut names = vec![stem.clone()];
        if lower != stem {
            names.push(lower);
        }
        out.push((pid, names));
    }
    out
}

/// Returns lowercased process names currently running on the host OS.
pub fn running_process_names() -> HashSet<String> {
    let mut names = HashSet::new();
    for (_, proc_names) in collect_running_pids() {
        for n in proc_names {
            names.insert(n);
        }
    }
    names
}

/// Collects lowercased `comm` and `exe` basename for a single Linux `/proc/<pid>` directory,
/// skipping zombie (`Z`) and dead (`X`) processes so unreaped processes never drain quotas.
pub fn collect_pid_names(proc_dir: &Path, out: &mut HashSet<String>) {
    if let Ok(stat) = fs::read_to_string(proc_dir.join("stat")) {
        if let Some(after_comm) = stat.rsplit_once(')').map(|(_, rest)| rest.trim_start()) {
            if let Some(state_ch) = after_comm.chars().next() {
                if state_ch == 'Z' || state_ch == 'X' {
                    return;
                }
            }
        }
    }
    if let Ok(comm) = fs::read_to_string(proc_dir.join("comm")) {
        let trimmed = comm.trim().to_ascii_lowercase();
        if !trimmed.is_empty() {
            out.insert(trimmed);
        }
    }
    if let Ok(exe_path) = fs::read_link(proc_dir.join("exe")) {
        // Never match Dorabora's own bundled Chromium binary under `/opt/Dorabora/`.
        if exe_path.starts_with("/opt/Dorabora") {
            out.clear();
            return;
        }
        if let Some(base) = exe_path.file_name().and_then(|s| s.to_str()) {
            let cleaned = base.trim_end_matches(" (deleted)").to_ascii_lowercase();
            if !cleaned.is_empty() {
                out.insert(cleaned);
            }
        }
    }
    if let Ok(cmdline) = fs::read(proc_dir.join("cmdline")) {
        if let Some(arg0) = cmdline.split(|&b| b == 0).next() {
            if let Ok(arg0_str) = std::str::from_utf8(arg0) {
                if let Some(base) = Path::new(arg0_str.trim())
                    .file_name()
                    .and_then(|s| s.to_str())
                {
                    let cleaned = base.to_ascii_lowercase();
                    if !cleaned.is_empty() {
                        out.insert(cleaned);
                    }
                }
            }
        }
    }
}

/// Credits `elapsed_secs` against every metered app present in `running_names` that is not
/// already effectively blocked. Returns `true` if any usage counter changed.
pub fn meter_apps_with_snapshot(
    store: &mut Store,
    running_names: &HashSet<String>,
    elapsed_secs: i32,
) -> bool {
    if elapsed_secs <= 0 || running_names.is_empty() {
        return false;
    }
    let metered = store.metered_apps();
    if metered.is_empty() {
        return false;
    }
    let now_min = time::now_minute_of_day();
    let already_blocked = store.effective_blocked_apps(now_min);
    let mut changed = false;
    for app in metered {
        if already_blocked.contains(&app) {
            continue;
        }
        let needle = app.trim().to_ascii_lowercase();
        if !needle.is_empty() && running_names.contains(&needle) {
            store.add_usage_seconds(&ScheduleKeys::app(&app), elapsed_secs);
            changed = true;
        }
    }
    changed
}

/// Scans running OS processes and credits `elapsed_secs` against running metered apps.
pub fn meter_running_apps(store: &mut Store, elapsed_secs: i32) -> bool {
    if elapsed_secs <= 0 || store.metered_apps().is_empty() {
        return false;
    }
    let running = running_process_names();
    meter_apps_with_snapshot(store, &running, elapsed_secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_macos_ps_and_windows_tasklist_outputs() {
        let ps = "\
  101 /sbin/launchd
 4512 /Applications/Discord.app/Contents/MacOS/Discord
 8910 /Users/alice/Library/Application Support/Steam/Steam.AppBundle/Steam/Contents/MacOS/steam_osx
";
        let mac = parse_ps_comm_output(ps, 101);
        assert_eq!(mac.len(), 2);
        assert_eq!(mac[0].0, 4512);
        assert!(mac[0].1.contains(&"discord".to_string()));
        assert_eq!(mac[1].0, 8910);
        assert!(mac[1].1.contains(&"steam_osx".to_string()));

        let csv = "\
\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\"
\"Steam.exe\",\"7420\",\"Console\",\"1\",\"218,412 K\"
\"VALORANT-Win64-Shipping.exe\",\"9912\",\"Console\",\"1\",\"1,940,100 K\"
";
        let win = parse_tasklist_csv(csv, 0);
        assert_eq!(win.len(), 2);
        assert_eq!(win[0].0, 7420);
        assert_eq!(win[0].1[0], "steam");
        assert_eq!(win[1].0, 9912);
        assert_eq!(win[1].1[0], "valorant-win64-shipping");
    }
}
