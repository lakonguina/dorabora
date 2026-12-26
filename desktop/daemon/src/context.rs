//! Lightweight foreground window focus and session-lock helpers for active-only telemetry.
//!
//! Never collects Bluetooth devices, battery, Wi-Fi, audio state, or background running apps.

use dorabora_core::telemetry::AppSample;
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CMD_TIMEOUT: Duration = Duration::from_millis(1_500);
const MAX_FOCUS_FILE_BYTES: u64 = 16_384;

/// Validates that a client-supplied focus-bridge path stays strictly under a user home/runtime
/// directory, has no `..` traversal, and targets `active-window.json`.
pub fn is_safe_focus_bridge_path(path: &Path) -> bool {
    if !path.is_absolute() {
        return false;
    }
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    if path.file_name().and_then(|n| n.to_str()) != Some("active-window.json") {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        path.starts_with("/Users") || path.starts_with("/var/folders")
    }
    #[cfg(target_os = "windows")]
    {
        let s = path.to_string_lossy().to_ascii_lowercase();
        s.contains("\\users\\") || s.contains("/users/")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        path.starts_with("/home") || path.starts_with("/run")
    }
}

/// Reads Focus Bridge's `active-window.json` into an [`AppSample`].
/// Rejects symlinks, special files (FIFOs/devices), traversal paths, and oversized files.
pub fn read_focus_bridge_file(path: &Path) -> Option<AppSample> {
    if !is_safe_focus_bridge_path(path) {
        return None;
    }
    read_focus_bridge_file_bounded(path)
}

fn read_focus_bridge_file_bounded(path: &Path) -> Option<AppSample> {
    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NOFOLLOW | O_NONBLOCK prevents TOCTOU symlink swaps and blocking FIFO traps.
        #[cfg(target_os = "macos")]
        const NOFOLLOW_NONBLOCK: i32 = 0x0100 | 0x0004;
        #[cfg(not(target_os = "macos"))]
        const NOFOLLOW_NONBLOCK: i32 = 0o400000 | 0o4000;
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(NOFOLLOW_NONBLOCK)
            .open(path)
            .ok()?
    };
    #[cfg(not(unix))]
    let file = {
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.file_type().is_file() {
            return None;
        }
        fs::File::open(path).ok()?
    };
    let meta = file.metadata().ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_FOCUS_FILE_BYTES {
        return None;
    }
    let mut raw = String::new();
    file.take(MAX_FOCUS_FILE_BYTES)
        .read_to_string(&mut raw)
        .ok()?;
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    let app_id = parsed.get("appId")?.as_str()?.trim().to_ascii_lowercase();
    if app_id.is_empty() {
        return None;
    }
    let app_label = parsed
        .get("appLabel")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    Some(AppSample { app_id, app_label })
}

fn run_command_with_timeout(bin: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdout_handle = child.stdout.take().map(|mut pipe| {
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = pipe.read_to_string(&mut buf);
            buf
        })
    });
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                return stdout_handle
                    .and_then(|h| h.join().ok())
                    .or_else(|| Some(String::new()));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Probes whether the active graphical session is locked (called strictly outside `DaemonState`'s mutex).
pub fn probe_session_locked() -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        let text =
            run_command_with_timeout("loginctl", &["list-sessions", "--no-legend"], CMD_TIMEOUT)?;
        let mut any_active = false;
        let mut all_locked = true;
        for line in text.lines() {
            let Some(sid) = line.split_whitespace().next() else {
                continue;
            };
            let Some(body) = run_command_with_timeout(
                "loginctl",
                &[
                    "show-session",
                    sid,
                    "-p",
                    "Active",
                    "-p",
                    "Type",
                    "-p",
                    "LockedHint",
                ],
                CMD_TIMEOUT,
            ) else {
                continue;
            };
            let is_active = body.lines().any(|l| l.trim() == "Active=yes");
            let is_graphical = body
                .lines()
                .any(|l| matches!(l.trim(), "Type=wayland" | "Type=x11"));
            if is_active && is_graphical {
                any_active = true;
                let locked = body.lines().any(|l| l.trim() == "LockedHint=yes");
                if !locked {
                    all_locked = false;
                }
            }
        }
        Some(any_active && all_locked)
    }
    #[cfg(target_os = "macos")]
    {
        let out =
            run_command_with_timeout("/usr/sbin/ioreg", &["-n", "Root", "-d1", "-a"], CMD_TIMEOUT)?;
        let locked = out.contains("<key>CGSSessionScreenIsLocked</key>")
            && out
                .split("<key>CGSSessionScreenIsLocked</key>")
                .nth(1)
                .and_then(|tail| tail.lines().nth(1))
                .is_some_and(|line| line.contains("<true/>"));
        Some(locked)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = CMD_TIMEOUT;
        let _ = run_command_with_timeout;
        None
    }
}

/// Probes the currently focused foreground desktop application when the browser is closed.
/// Called strictly outside `DaemonState`'s mutex.
pub fn probe_native_foreground_app() -> Option<AppSample> {
    #[cfg(target_os = "macos")]
    {
        // Use lsappinfo instead of osascript so a root LaunchDaemon never triggers TCC Automation prompts.
        let front = run_command_with_timeout("/usr/bin/lsappinfo", &["front"], CMD_TIMEOUT)?;
        let asn = front.trim();
        if asn.is_empty() || asn == "NULL" {
            return None;
        }
        let info = run_command_with_timeout(
            "/usr/bin/lsappinfo",
            &["info", "-only", "name", asn],
            CMD_TIMEOUT,
        )?;
        let label = info
            .split('"')
            .nth(3)
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        Some(AppSample {
            app_id: label.to_ascii_lowercase(),
            app_label: Some(label.to_string()),
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_focus_bridge_json_cleanly() {
        let tmp = std::env::temp_dir().join("dorabora_focus_bridge_test.json");
        fs::write(
            &tmp,
            r#"{"appId":"Code","appLabel":"Visual Studio Code","tsMs":123}"#,
        )
        .unwrap();
        let sample = read_focus_bridge_file_bounded(&tmp).expect("must parse active-window.json");
        assert_eq!(sample.app_id, "code");
        assert_eq!(sample.app_label.as_deref(), Some("Visual Studio Code"));
        let _ = fs::remove_file(&tmp);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn validates_focus_bridge_paths_strictly() {
        assert!(is_safe_focus_bridge_path(Path::new(
            "/home/alice/.cache/dorabora/active-window.json"
        )));
        assert!(is_safe_focus_bridge_path(Path::new(
            "/run/user/1000/dorabora/active-window.json"
        )));
        assert!(!is_safe_focus_bridge_path(Path::new("/etc/shadow")));
        assert!(!is_safe_focus_bridge_path(Path::new(
            "/home/alice/../../etc/active-window.json"
        )));
        assert!(!is_safe_focus_bridge_path(Path::new(
            "/home/alice/.cache/dorabora/other.json"
        )));
        assert!(!is_safe_focus_bridge_path(Path::new(
            "/tmp/active-window.json"
        )));
    }
}
