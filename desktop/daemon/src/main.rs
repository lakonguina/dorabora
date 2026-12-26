#![cfg_attr(windows, windows_subsystem = "windows")]
//! Dorabora desktop daemon entry point (Linux, macOS, Windows).
//!
//! Runs a local IPC server (Unix domain socket on Linux/macOS, loopback TCP on Windows) backed
//! by `dorabora_core::Store`, a local UDP DNS filter, an authenticated exempt proxy for the
//! embedded browser, desktop app usage metering, and 24-hour blocklist auto-refresh.

use std::env;
use std::net::SocketAddr;
#[cfg(windows)]
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use dorabora_core::Store;
use dorabora_daemon::blocklists::refresh_due_blocklists;
use dorabora_daemon::dns::start_dns_filter;
use dorabora_daemon::enforcer::LinuxEnforcer;
use dorabora_daemon::proxy::start_browser_proxy;
use dorabora_daemon::updater::{
    check_and_apply_deb_update, installed_deb_version, UPDATE_CHECK_INTERVAL_SECS,
};
use dorabora_daemon::usage::{collect_running_pids, meter_running_apps};
#[cfg(unix)]
use dorabora_daemon::{bind_socket, handle_connection};
#[cfg(windows)]
use dorabora_daemon::{handle_tcp_connection, DEFAULT_WINDOWS_IPC_ADDR};
use dorabora_daemon::{DaemonState, DEV_MAX_DELAY_SECS};

const TICK_INTERVAL_SECS: u64 = 5;
const REFRESH_CHECK_EVERY_TICKS: u64 = 60; // check 24h refresh due every ~5 min
const UPDATE_CHECK_EVERY_TICKS: u64 = UPDATE_CHECK_INTERVAL_SECS / TICK_INTERVAL_SECS; // every 6h

fn default_state_path() -> PathBuf {
    if let Ok(p) = env::var("DORABORA_STATE_PATH") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    #[cfg(target_os = "macos")]
    {
        if env::var("USER").as_deref() == Ok("root") {
            return PathBuf::from("/Library/Application Support/Dorabora/state.json");
        }
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home).join("Library/Application Support/Dorabora/state.json");
        }
        PathBuf::from("/Library/Application Support/Dorabora/state.json")
    }
    #[cfg(target_os = "windows")]
    {
        let pd = env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string());
        PathBuf::from(pd).join(r"Dorabora\state.json")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        if env::var("USER").as_deref() == Ok("root") || env::var("HOME").as_deref() == Ok("/root") {
            return PathBuf::from("/var/lib/dorabora/state.json");
        }
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home).join(".local/share/dorabora/state.json");
        }
        PathBuf::from("/var/lib/dorabora/state.json")
    }
}

#[cfg(unix)]
fn default_socket_path() -> PathBuf {
    if let Ok(p) = env::var("DORABORA_SOCKET_PATH") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    #[cfg(target_os = "macos")]
    {
        if env::var("USER").as_deref() == Ok("root") {
            return PathBuf::from("/var/run/dorabora/daemon.sock");
        }
        if let Ok(home) = env::var("HOME") {
            return PathBuf::from(home).join("Library/Application Support/Dorabora/dorabora.sock");
        }
        PathBuf::from("/var/run/dorabora/daemon.sock")
    }
    #[cfg(not(target_os = "macos"))]
    {
        if env::var("USER").as_deref() == Ok("root") || env::var("HOME").as_deref() == Ok("/root") {
            return PathBuf::from("/run/dorabora/daemon.sock");
        }
        if let Ok(runtime) = env::var("XDG_RUNTIME_DIR") {
            return PathBuf::from(runtime).join("dorabora.sock");
        }
        PathBuf::from("/run/dorabora/daemon.sock")
    }
}

fn default_hosts_path(dry_run: bool) -> Option<PathBuf> {
    if let Ok(explicit) = env::var("DORABORA_HOSTS_PATH") {
        let trimmed = explicit.trim();
        return (!trimmed.is_empty()).then(|| PathBuf::from(trimmed));
    }
    if dry_run {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        Some(PathBuf::from("/etc/hosts"))
    }
    #[cfg(target_os = "windows")]
    {
        let sys_root = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
        Some(PathBuf::from(sys_root).join(r"System32\drivers\etc\hosts"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

fn is_pid_alive(ppid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        let _ = &collect_running_pids;
        PathBuf::from(format!("/proc/{ppid}")).exists()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        let _ = &collect_running_pids;
        std::process::Command::new("/bin/kill")
            .args(["-0", &ppid.to_string()])
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(not(unix))]
    {
        collect_running_pids().iter().any(|(pid, _)| *pid == ppid)
    }
}

fn main() -> std::io::Result<()> {
    let dev_sandbox = env::var("DORABORA_DEV_SANDBOX")
        .map(|v| v == "1")
        .unwrap_or(false);
    let sentry_dsn = env::var("DORABORA_SENTRY_DSN")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            option_env!("SENTRY_DSN_DAEMON")
                .or(option_env!("SENTRY_DSN"))
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
        });
    let _sentry_guard = sentry_dsn.map(|dsn| {
        let mut opts = sentry::ClientOptions::default();
        opts.release = Some(format!("dorabora-daemon@{}", env!("CARGO_PKG_VERSION")).into());
        opts.environment = Some(if dev_sandbox { "dev" } else { "production" }.into());
        opts.attach_stacktrace = true;
        opts.send_default_pii = false;
        sentry::init((dsn, opts))
    });
    let state_path = default_state_path();
    let dry_run = env::var("DORABORA_DRY_RUN")
        .map(|v| v == "1")
        .unwrap_or(true);
    let parent_pid = env::var("DORABORA_PARENT_PID")
        .ok()
        .and_then(|s| s.parse::<u32>().ok());
    let hosts_path = default_hosts_path(dry_run);
    let nft_enabled = env::var("DORABORA_NFT_ENABLED")
        .map(|v| v == "1")
        .unwrap_or(false);

    let store = Store::load_from_file(&state_path)?;
    let mut store = if dev_sandbox {
        store.with_dev_delay_seconds_cap(Some(DEV_MAX_DELAY_SECS))
    } else {
        store
    };
    if store.seed_builtin_blocklists() {
        let _ = store.save_to_file(&state_path);
    }

    let uninstall_flag_path = state_path.parent().map(|d| d.join("uninstall_authorized"));
    let mut enforcer =
        LinuxEnforcer::new(dry_run, hosts_path).with_uninstall_flag(uninstall_flag_path);

    if let Ok(dns_addr_str) = env::var("DORABORA_DNS_LISTEN") {
        if let Ok(dns_addr) = dns_addr_str.parse::<SocketAddr>() {
            let upstream: SocketAddr = env::var("DORABORA_DNS_UPSTREAM")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or_else(|| "1.1.1.1:53".parse().expect("valid default upstream DNS"));
            match start_dns_filter(dns_addr, upstream) {
                Ok(handle) => {
                    eprintln!(
                        "dorabora_daemon DNS filter listening on {} (upstream: {}, nft: {})",
                        handle.listen_addr(),
                        upstream,
                        nft_enabled && !dry_run
                    );
                    enforcer = enforcer.with_dns(handle, nft_enabled);
                }
                Err(e) => eprintln!("warning: failed to start DNS filter on {dns_addr}: {e}"),
            }
        }
    }

    let state = Arc::new(Mutex::new(
        DaemonState::new(store, state_path.clone(), Box::new(enforcer))
            .with_dry_run(dry_run)
            .with_dev_sandbox(dev_sandbox),
    ));

    // Default browser exempt proxy to `127.0.0.1:0` whenever `!dry_run` across Linux, macOS,
    // and Windows so feed-filtered or scheduled domains sinkholed in `hosts` continue working
    // inside Dorabora's embedded Chromium browser.
    let proxy_listen_raw = env::var("DORABORA_PROXY_LISTEN").ok().or_else(|| {
        if !dry_run {
            Some("127.0.0.1:0".to_string())
        } else {
            None
        }
    });
    let _proxy_guard = proxy_listen_raw
        .filter(|s| {
            !matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "" | "0" | "off" | "false"
            )
        })
        .and_then(|s| s.parse::<SocketAddr>().ok())
        .and_then(|addr| match start_browser_proxy(addr, Arc::clone(&state)) {
            Ok(handle) => {
                if let Ok(mut guard) = state.lock() {
                    guard.set_proxy_url(Some(handle.proxy_url()));
                }
                eprintln!(
                    "dorabora_daemon browser proxy listening on {}",
                    handle.listen_addr()
                );
                Some(handle)
            }
            Err(e) => {
                eprintln!("warning: failed to start browser proxy on {addr}: {e}");
                None
            }
        });

    {
        let mut guard = state.lock().expect("lock poisoned");
        let plan = guard.store.reconcile();
        let _ = guard.enforcer.apply(&plan);
    }

    if !dev_sandbox {
        let refresh_state = Arc::clone(&state);
        let update_dir = state_path
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir);
        thread::spawn(move || {
            refresh_due_blocklists(&refresh_state);
            if !dry_run {
                let cur = installed_deb_version(env!("CARGO_PKG_VERSION"));
                let outcome = check_and_apply_deb_update(&cur, &update_dir, dry_run);
                eprintln!("dorabora_daemon auto-update check: {}", outcome.summary());
            }
        });
    }

    #[cfg(unix)]
    let socket_path = default_socket_path();
    #[cfg(unix)]
    let bg_socket_cleanup = Some(socket_path.clone());
    #[cfg(not(unix))]
    let bg_socket_cleanup: Option<PathBuf> = None;

    let bg_state = Arc::clone(&state);
    let bg_update_dir = state_path
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    thread::spawn(move || {
        let mut tick: u64 = 0;
        loop {
            thread::sleep(Duration::from_secs(TICK_INTERVAL_SECS));
            if let Some(ppid) = parent_pid {
                if !is_pid_alive(ppid) {
                    if let Ok(mut guard) = bg_state.lock() {
                        guard.telemetry.flush_all(dorabora_core::time::now_ms());
                        let _ = guard.telemetry.save_queue(&guard.telemetry_queue_path);
                        if guard.usage_dirty {
                            let _ = guard.store.save_to_file(&guard.state_path);
                            guard.usage_dirty = false;
                        }
                    }
                    if let Some(ref sock) = bg_socket_cleanup {
                        let _ = std::fs::remove_file(sock);
                    }
                    std::process::exit(0);
                }
            }
            tick = tick.wrapping_add(1);
            if let Ok(mut guard) = bg_state.lock() {
                let metered = if dry_run {
                    false
                } else {
                    meter_running_apps(&mut guard.store, TICK_INTERVAL_SECS as i32)
                };
                let (_, matured_actions) = guard
                    .store
                    .mature_with_events(dorabora_core::time::now_ms());
                let matured = !matured_actions.is_empty();
                let plan = guard.store.reconcile();
                let _ = guard.enforcer.apply(&plan);
                let flush_dirty_usage = guard.usage_dirty && tick.is_multiple_of(3);
                if metered || matured || flush_dirty_usage {
                    let _ = guard.store.save_to_file(&guard.state_path);
                    guard.usage_dirty = false;
                }
            }
            if !dev_sandbox && tick.is_multiple_of(REFRESH_CHECK_EVERY_TICKS) {
                let refresh_state = Arc::clone(&bg_state);
                thread::spawn(move || refresh_due_blocklists(&refresh_state));
            }
            if !dev_sandbox && !dry_run && tick.is_multiple_of(UPDATE_CHECK_EVERY_TICKS) {
                let dir = bg_update_dir.clone();
                thread::spawn(move || {
                    let cur = installed_deb_version(env!("CARGO_PKG_VERSION"));
                    let outcome = check_and_apply_deb_update(&cur, &dir, dry_run);
                    eprintln!("dorabora_daemon auto-update check: {}", outcome.summary());
                });
            }
        }
    });

    let bg_telemetry_state = Arc::clone(&state);
    thread::spawn(move || {
        let mut bg_tick: u64 = 0;
        loop {
            thread::sleep(Duration::from_secs(5));
            bg_tick = bg_tick.wrapping_add(1);
            let should_probe = bg_telemetry_state
                .lock()
                .ok()
                .is_some_and(|guard| guard.should_poll_background_telemetry());
            if !should_probe {
                continue;
            }
            let cached_locked = if bg_tick == 1 || bg_tick.is_multiple_of(2) {
                dorabora_daemon::context::probe_session_locked()
            } else {
                None
            };
            let native_app = dorabora_daemon::context::probe_native_foreground_app();
            if let Ok(mut guard) = bg_telemetry_state.lock() {
                guard.poll_background_telemetry(cached_locked, native_app);
            }
        }
    });

    let active_ipc_clients = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    const MAX_IPC_CLIENTS: usize = 64;

    #[cfg(unix)]
    {
        let listener = bind_socket(&socket_path)?;
        eprintln!(
            "dorabora_daemon listening on {} (state: {}, dry_run: {})",
            socket_path.display(),
            state_path.display(),
            dry_run
        );
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let cur = active_ipc_clients.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if cur >= MAX_IPC_CLIENTS {
                        active_ipc_clients.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                        continue;
                    }
                    let counter = Arc::clone(&active_ipc_clients);
                    let conn_state = Arc::clone(&state);
                    thread::spawn(move || {
                        let _ = handle_connection(stream, conn_state);
                        counter.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    });
                }
                Err(e) => eprintln!("accept error: {e}"),
            }
        }
    }

    #[cfg(windows)]
    {
        let bind_addr = env::var("DORABORA_SOCKET_ADDR")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_WINDOWS_IPC_ADDR.to_string());
        let listener = TcpListener::bind(&bind_addr)?;
        eprintln!(
            "dorabora_daemon listening on {} (state: {}, dry_run: {})",
            bind_addr,
            state_path.display(),
            dry_run
        );
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let cur = active_ipc_clients.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if cur >= MAX_IPC_CLIENTS {
                        active_ipc_clients.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                        continue;
                    }
                    let counter = Arc::clone(&active_ipc_clients);
                    let conn_state = Arc::clone(&state);
                    thread::spawn(move || {
                        let _ = handle_tcp_connection(stream, conn_state);
                        counter.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                    });
                }
                Err(e) => eprintln!("accept error: {e}"),
            }
        }
    }

    Ok(())
}
