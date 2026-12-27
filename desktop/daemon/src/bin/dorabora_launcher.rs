#![cfg_attr(windows, windows_subsystem = "windows")]
//! Lightweight GUI launcher (`Dorabora.exe`) that opens the Dorabora Blocking dashboard
//! directly inside the user's installed browser (Chrome, Brave, Edge, Vivaldi, or Chromium)
//! where the system-managed Dorabora extension is enforced.

use std::env;
#[cfg(windows)]
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use dorabora_daemon::{hide_console_window, DEFAULT_WINDOWS_IPC_ADDR};
use serde_json::json;

const EXT_ID: &str = "oclcgaodkiogpemoldgomamcodpjjaap";
const BLOCKING_URL: &str =
    "chrome-extension://oclcgaodkiogpemoldgomamcodpjjaap/ui/index.html#blocking";

fn ensure_windows_daemon_running(here: &Path) {
    #[cfg(windows)]
    {
        if let Ok(addr) = DEFAULT_WINDOWS_IPC_ADDR.parse::<SocketAddr>() {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
                return;
            }
        }
        let daemon_exe = here.join("dorabora_daemon.exe");
        if daemon_exe.is_file() {
            let base = env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".to_string());
            let user_state_dir = PathBuf::from(base).join("Dorabora");
            let _ = fs::create_dir_all(&user_state_dir);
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
            DEFAULT_WINDOWS_IPC_ADDR,
            Duration::from_millis(1),
            SocketAddr::from(([127, 0, 0, 1], 0)),
            TcpStream::connect_timeout,
            hide_console_window as fn(&mut Command) -> &mut Command,
        );
    }
}

fn register_portable_nmh(here: &Path) {
    #[cfg(windows)]
    {
        let nmh_bin = here.join("dorabora_nmh.exe");
        if !nmh_bin.is_file() {
            return;
        }
        let base = env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".to_string());
        let dir = PathBuf::from(base).join("Dorabora");
        let _ = fs::create_dir_all(&dir);
        let manifest_path = dir.join("com.dorabora.daemon.json");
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
            if fs::write(&manifest_path, bytes).is_ok() {
                let manifest_str = manifest_path.to_string_lossy().to_string();
                for key in [
                    r"HKCU\Software\Google\Chrome\NativeMessagingHosts\com.dorabora.daemon",
                    r"HKCU\Software\Chromium\NativeMessagingHosts\com.dorabora.daemon",
                    r"HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\com.dorabora.daemon",
                    r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts\com.dorabora.daemon",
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
    #[cfg(not(windows))]
    {
        let _ = (here, EXT_ID, json!({}));
    }
}

fn find_system_browser() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let pf = env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
        let pf86 =
            env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
        let local = env::var("LOCALAPPDATA").unwrap_or_default();
        let candidates = [
            format!(r"{pf}\Google\Chrome\Application\chrome.exe"),
            format!(r"{pf86}\Google\Chrome\Application\chrome.exe"),
            format!(r"{local}\Google\Chrome\Application\chrome.exe"),
            format!(r"{pf}\BraveSoftware\Brave-Browser\Application\brave.exe"),
            format!(r"{local}\BraveSoftware\Brave-Browser\Application\brave.exe"),
            format!(r"{pf86}\Microsoft\Edge\Application\msedge.exe"),
            format!(r"{pf}\Microsoft\Edge\Application\msedge.exe"),
            format!(r"{local}\Vivaldi\Application\vivaldi.exe"),
            format!(r"{local}\Chromium\Application\chrome.exe"),
        ];
        candidates
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
    }
    #[cfg(not(windows))]
    {
        for bin in [
            "google-chrome",
            "google-chrome-stable",
            "brave-browser",
            "microsoft-edge",
            "chromium",
            "chromium-browser",
            "vivaldi",
        ] {
            if let Ok(out) = Command::new("which").arg(bin).output() {
                if out.status.success() {
                    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !p.is_empty() {
                        return Some(PathBuf::from(p));
                    }
                }
            }
        }
        None
    }
}

fn main() {
    let exe_path = env::current_exe().expect("failed to resolve Dorabora launcher path");
    let here = exe_path
        .parent()
        .expect("missing launcher parent directory");

    register_portable_nmh(here);
    ensure_windows_daemon_running(here);

    if let Some(browser) = find_system_browser() {
        let mut cmd = Command::new(&browser);
        cmd.arg(format!("--app={BLOCKING_URL}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let _ = cmd.spawn();
    } else {
        #[cfg(windows)]
        {
            let mut cmd = Command::new("cmd.exe");
            let _ = hide_console_window(&mut cmd)
                .args(["/C", "start", "", "https://dorabora.cc/#platforms"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
}
