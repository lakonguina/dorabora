#![cfg_attr(windows, windows_subsystem = "windows")]
//! Native GUI launcher (`Dorabora.exe`) for Pure Chromium + Dorabora MV3 extension on Windows
//! (and portable desktop builds). Configures the isolated Dorabora Chromium profile, Native
//! Messaging Host manifest, NTP footer suppression, and launches Chromium without a console flash.

use std::env;
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use dorabora_daemon::{hide_console_window, DEFAULT_WINDOWS_IPC_ADDR};
use serde_json::{json, Value};

const EXT_ID: &str = "oclcgaodkiogpemoldgomamcodpjjaap";

fn default_profile_dir() -> PathBuf {
    if let Ok(explicit) = env::var("DORABORA_PROFILE_DIR") {
        if !explicit.trim().is_empty() {
            return PathBuf::from(explicit);
        }
    }
    #[cfg(windows)]
    {
        let base = env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".to_string());
        PathBuf::from(base).join(r"Dorabora\chromium-profile")
    }
    #[cfg(target_os = "macos")]
    {
        let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        PathBuf::from(home).join("Library/Application Support/Dorabora/chromium-profile")
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let base = env::var("XDG_CONFIG_HOME").unwrap_or_else(|_| {
            let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
            format!("{home}/.config")
        });
        PathBuf::from(base).join("dorabora/chromium-profile")
    }
}

fn patch_ntp_preferences(prefs_path: &Path) {
    let mut data: Value = fs::read_to_string(prefs_path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let root = data.as_object_mut().expect("object");
    let ntp = root.entry("NewTabPage").or_insert_with(|| json!({}));
    if let Some(obj) = ntp.as_object_mut() {
        obj.insert("FooterVisible".to_string(), Value::Bool(false));
    }
    let footer = root.entry("ntp_footer").or_insert_with(|| json!({}));
    if let Some(fobj) = footer.as_object_mut() {
        let settings = fobj.entry("settings").or_insert_with(|| json!({}));
        if let Some(sobj) = settings.as_object_mut() {
            sobj.insert("extension_attribution".to_string(), Value::Bool(false));
            sobj.insert("management_notice".to_string(), Value::Bool(false));
        }
    }
    if let Ok(encoded) = serde_json::to_vec(&data) {
        let _ = fs::write(prefs_path, encoded);
    }
}

fn ensure_windows_daemon_running(here: &Path, profile_dir: &Path) {
    #[cfg(windows)]
    {
        if let Ok(addr) = DEFAULT_WINDOWS_IPC_ADDR.parse::<SocketAddr>() {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
                return;
            }
        }
        let daemon_exe = here.join("dorabora_daemon.exe");
        if daemon_exe.is_file() {
            // Portable .zip / non-service fallback: store state inside the user's LOCALAPPDATA
            // directory (since C:\ProgramData\Dorabora is locked to SYSTEM/Administrators).
            let user_state_dir = profile_dir.parent().unwrap_or(profile_dir);
            let _ = fs::create_dir_all(user_state_dir);
            let mut cmd = Command::new(&daemon_exe);
            let _ = hide_console_window(&mut cmd)
                .env("DORABORA_DRY_RUN", "0")
                .env("DORABORA_STATE_PATH", user_state_dir.join("state.json"))
                .env("DORABORA_PROXY_LISTEN", "127.0.0.1:0")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (
            here,
            profile_dir,
            DEFAULT_WINDOWS_IPC_ADDR,
            Duration::from_millis(1),
            SocketAddr::from(([127, 0, 0, 1], 0)),
            TcpStream::connect_timeout,
            hide_console_window as fn(&mut Command) -> &mut Command,
        );
    }
}

fn main() {
    let exe_path = env::current_exe().expect("failed to resolve Dorabora launcher path");
    let here = exe_path
        .parent()
        .expect("missing launcher parent directory");

    let chrome_bin = if cfg!(windows) {
        here.join(r"chromium\chrome.exe")
    } else {
        here.join("chromium/chrome")
    };
    let ext_dir = here.join("resources").join("extension");
    let theme_dir = here.join("resources").join("chromium").join("theme");
    let nmh_bin = if cfg!(windows) {
        here.join("dorabora_nmh.exe")
    } else {
        here.join("dorabora_nmh")
    };

    let profile_dir = default_profile_dir();
    let default_dir = profile_dir.join("Default");
    let nmh_dir = profile_dir.join("NativeMessagingHosts");
    let _ = fs::create_dir_all(&default_dir);
    let _ = fs::create_dir_all(&nmh_dir);

    if nmh_bin.is_file() {
        let manifest = json!({
            "name": "com.dorabora.daemon",
            "description": "Dorabora system blocking daemon bridge",
            "path": nmh_bin.to_string_lossy(),
            "type": "stdio",
            "allowed_origins": [
                format!("chrome-extension://{EXT_ID}/")
            ]
        });
        if let Ok(bytes) = serde_json::to_vec_pretty(&manifest) {
            let manifest_path = nmh_dir.join("com.dorabora.daemon.json");
            let _ = fs::write(&manifest_path, bytes);
            #[cfg(windows)]
            {
                // Chromium on Windows looks up Native Messaging Hosts exclusively in the Registry
                // (`HKCU` then `HKLM`), so register `HKCU` automatically for portable `.zip` builds too.
                let manifest_str = manifest_path.to_string_lossy().to_string();
                for key in [
                    r"HKCU\Software\Chromium\NativeMessagingHosts\com.dorabora.daemon",
                    r"HKCU\Software\Google\Chrome\NativeMessagingHosts\com.dorabora.daemon",
                ] {
                    let mut reg = Command::new("reg.exe");
                    let _ = hide_console_window(&mut reg)
                        .args(["add", key, "/ve", "/t", "REG_SZ", "/d", &manifest_str, "/f"])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
            }
        }
    }

    patch_ntp_preferences(&default_dir.join("Preferences"));
    ensure_windows_daemon_running(here, &profile_dir);

    let enterprise_forced = {
        #[cfg(windows)]
        {
            let mut q = Command::new("reg.exe");
            hide_console_window(&mut q)
                .args([
                    "query",
                    r"HKLM\SOFTWARE\Policies\Chromium\ExtensionInstallForcelist",
                ])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
                .filter(|out| out.status.success())
                .is_some_and(|out| String::from_utf8_lossy(&out.stdout).contains(EXT_ID))
        }
        #[cfg(not(windows))]
        {
            false
        }
    };

    let load_ext = if enterprise_forced {
        theme_dir.to_string_lossy().to_string()
    } else {
        format!(
            "{},{}",
            ext_dir.to_string_lossy(),
            theme_dir.to_string_lossy()
        )
    };
    let mut args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        args.push("about:blank".to_string());
    }

    let mut cmd = Command::new(&chrome_bin);
    cmd.env("GOOGLE_API_KEY", "no")
        .env("GOOGLE_DEFAULT_CLIENT_ID", "no")
        .env("GOOGLE_DEFAULT_CLIENT_SECRET", "no")
        .arg(format!("--user-data-dir={}", profile_dir.to_string_lossy()))
        .arg(format!("--load-extension={load_ext}"))
        .arg("--disable-features=NtpFooter,Ntp1PFooterRedesign")
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _ = cmd.spawn();
}
