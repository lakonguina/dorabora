//! Cross-platform enforcement port (`PlatformEnforcer`) and native OS adapter (`LinuxEnforcer`)
//! supporting Linux (`nftables` + `chattr +i` + `/etc/hosts` + `/proc` `SIGTERM`),
//! macOS (`chflags uchg` + `/etc/hosts` + `mDNSResponder` flush + `SIGTERM`), and
//! Windows (`attrib +R` + `drivers\etc\hosts` + `ipconfig /flushdns` + `taskkill`).

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{self, Write};
use std::net::UdpSocket;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use dorabora_core::ReconcilePlan;

use crate::dns::{parse_question, DnsFilterHandle};
use crate::hide_console_window;
use crate::usage::collect_running_pids;

/// OS-specific adapter that pushes a declarative `ReconcilePlan` onto the host machine.
pub trait PlatformEnforcer: Send {
    fn apply(&mut self, plan: &ReconcilePlan) -> io::Result<EnforceReport>;
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EnforceReport {
    pub killed_pids: Vec<u32>,
    pub killed_apps: Vec<String>,
    pub hosts_domains_written: usize,
    pub dns_domains_loaded: usize,
    pub nft_active: bool,
    pub dry_run: bool,
}

const HOSTS_BEGIN: &str = "# BEGIN DORABORA MANAGED BLOCK";
const HOSTS_END: &str = "# END DORABORA MANAGED BLOCK";
const NFT_TABLE: &str = "dorabora";
/// Maximum domains mirrored into `/etc/hosts` when the local DNS filter is active, keeping glibc
/// `getaddrinfo()` instant while `DnsFilterHandle` enforces 600,000+ domains in `O(labels)`.
const MAX_HOSTS_FILE_DOMAINS: usize = 5_000;

/// System files locked with OS immutability (`chattr +i` on Linux, `chflags uchg` on macOS,
/// `attrib +R` on Windows) while the daemon runs in production and uninstall is not authorized.
pub fn protected_system_paths() -> &'static [&'static str] {
    #[cfg(target_os = "macos")]
    {
        &[
            "/Applications/Dorabora.app",
            "/Applications/Dorabora.app/Contents/MacOS/Dorabora",
            "/usr/local/bin/dorabora_daemon",
            "/usr/local/bin/dorabora_nmh",
            "/usr/local/bin/dorabora-uninstall",
            "/Library/LaunchDaemons/com.dorabora.daemon.plist",
            "/Library/LaunchDaemons/com.dorabora.watchdog.plist",
            "/Library/Google/Chrome/NativeMessagingHosts/com.dorabora.daemon.json",
            "/Library/Application Support/Chromium/NativeMessagingHosts/com.dorabora.daemon.json",
            "/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts/com.dorabora.daemon.json",
            "/Library/Application Support/Microsoft Edge/NativeMessagingHosts/com.dorabora.daemon.json",
            "/Library/Application Support/Mozilla/NativeMessagingHosts/com.dorabora.daemon.json",
            "/Library/Managed Preferences/com.google.Chrome.plist",
            "/Library/Managed Preferences/org.chromium.Chromium.plist",
            "/Library/Managed Preferences/com.brave.Browser.plist",
            "/Library/Managed Preferences/com.microsoft.edgemac.plist",
            "/Applications/Firefox.app/Contents/Resources/distribution/policies.json",
        ]
    }
    #[cfg(target_os = "windows")]
    {
        &[
            r"C:\Program Files\Dorabora\Dorabora.exe",
            r"C:\Program Files\Dorabora\dorabora_daemon.exe",
            r"C:\Program Files\Dorabora\dorabora_nmh.exe",
            r"C:\Program Files\Dorabora\com.dorabora.daemon.json",
            r"C:\Program Files\Dorabora\run-daemon.cmd",
            r"C:\Program Files\Dorabora\uninstall-service.ps1",
            r"C:\Program Files\Dorabora\unins000.exe",
        ]
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        PROTECTED_SYSTEM_PATHS
    }
}

pub const PROTECTED_SYSTEM_PATHS: &[&str] = &[
    "/opt/Dorabora/dorabora",
    "/usr/bin/dorabora_daemon",
    "/usr/bin/dorabora_nmh",
    "/lib/systemd/system/dorabora-daemon.service",
    "/lib/systemd/system/dorabora-watchdog.service",
    "/lib/systemd/system/dorabora-watchdog.timer",
    "/var/lib/dpkg/info/dorabora.prerm",
    "/etc/opt/chrome/policies/managed/dorabora.json",
    "/etc/chromium/policies/managed/dorabora.json",
    "/etc/brave/policies/managed/dorabora.json",
    "/etc/opt/edge/policies/managed/dorabora.json",
    "/etc/vivaldi/policies/managed/dorabora.json",
    "/etc/opt/chrome/native-messaging-hosts/com.dorabora.daemon.json",
    "/etc/chromium/native-messaging-hosts/com.dorabora.daemon.json",
    "/etc/brave/native-messaging-hosts/com.dorabora.daemon.json",
    "/etc/opt/edge/native-messaging-hosts/com.dorabora.daemon.json",
    "/etc/vivaldi/native-messaging-hosts/com.dorabora.daemon.json",
    "/etc/firefox/policies/policies.json",
    "/usr/lib/mozilla/native-messaging-hosts/com.dorabora.daemon.json",
];

fn set_path_immutable(path: &Path, immutable: bool) {
    if !path.exists() {
        return;
    }
    #[cfg(target_os = "linux")]
    {
        let flag = if immutable { "+i" } else { "-i" };
        let _ = Command::new("chattr")
            .arg(flag)
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(target_os = "macos")]
    {
        let flag = if immutable { "uchg" } else { "nouchg" };
        let _ = Command::new("/usr/bin/chflags")
            .arg(flag)
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(target_os = "windows")]
    {
        let flag = if immutable { "+R" } else { "-R" };
        let mut cmd = Command::new("attrib");
        let _ = hide_console_window(&mut cmd)
            .arg(flag)
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        // Restrict protected files to SYSTEM full control + Admins/Users read-execute while locked,
        // restoring Administrators full control when unlocked for legitimate uninstall/upgrades.
        let mut acl = Command::new("icacls.exe");
        let acl_args: &[&str] = if immutable {
            &[
                "/inheritance:r",
                "/grant",
                "*S-1-5-18:F",
                "*S-1-5-32-544:RX",
                "*S-1-5-32-545:RX",
            ]
        } else {
            &[
                "/inheritance:r",
                "/grant",
                "*S-1-5-18:F",
                "*S-1-5-32-544:F",
                "*S-1-5-32-545:RX",
            ]
        };
        let _ = hide_console_window(&mut acl)
            .arg(path)
            .args(acl_args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Applies or removes OS file immutability on Dorabora's critical daemon/service/policy files.
pub fn set_system_files_immutable(immutable: bool) {
    for raw in protected_system_paths() {
        set_path_immutable(Path::new(raw), immutable);
    }
    #[cfg(target_os = "windows")]
    {
        // Lock C:\ProgramData\Dorabora to SYSTEM full control + Administrators read-only while a
        // wait timer is active so impulsive admin edits/deletes of state.json are blocked.
        let data_dir = Path::new(r"C:\ProgramData\Dorabora");
        if data_dir.exists() {
            let mut acl = Command::new("icacls.exe");
            let acl_args: &[&str] = if immutable {
                &[
                    "/inheritance:r",
                    "/grant",
                    "*S-1-5-18:(OI)(CI)F",
                    "*S-1-5-32-544:(OI)(CI)RX",
                ]
            } else {
                &[
                    "/inheritance:r",
                    "/grant",
                    "*S-1-5-18:(OI)(CI)F",
                    "*S-1-5-32-544:(OI)(CI)F",
                ]
            };
            let _ = hide_console_window(&mut acl)
                .arg(data_dir)
                .args(acl_args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

fn is_system_hosts_path(path: &Path) -> bool {
    #[cfg(windows)]
    {
        path.to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(r"\drivers\etc\hosts")
    }
    #[cfg(not(windows))]
    {
        path.as_os_str() == "/etc/hosts"
    }
}

fn is_system_daemon_flag_path(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        path.starts_with("/Library/Application Support/Dorabora")
    }
    #[cfg(target_os = "windows")]
    {
        path.to_string_lossy()
            .to_ascii_lowercase()
            .contains(r"programdata\dorabora")
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        path.starts_with("/var/lib/dorabora")
    }
}

fn flush_os_dns_cache() {
    let _ = &hide_console_window;
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("/usr/bin/dscacheutil")
            .arg("-flushcache")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = Command::new("/usr/bin/killall")
            .args(["-HUP", "mDNSResponder"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("ipconfig");
        let _ = hide_console_window(&mut cmd)
            .arg("/flushdns")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn terminate_process(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("taskkill");
        hide_console_window(&mut cmd)
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

/// Linux enforcement adapter:
/// - Scans `/proc` (`comm` + `exe` basename) for blocked app executables and sends `SIGTERM`.
/// - Updates the local UDP/TCP DNS filter (`DnsFilterHandle`) with all controlled + imported domains.
/// - Manages an `nftables` redirect rule (`inet dorabora`) sending non-root DNS traffic to our
///   filtering DNS while leaving root (`dorabora_daemon` + its authenticated browser proxy) exempt.
/// - **Fail-open health watchdog**: verifies the local DNS port is live before installing or keeping
///   `nftables` rules; if the DNS socket is ever unreachable, `nftables` is removed immediately so
///   host networking is never disrupted.
pub struct LinuxEnforcer {
    pub dry_run: bool,
    pub hosts_path: Option<PathBuf>,
    pub dns_handle: Option<DnsFilterHandle>,
    pub nft_enabled: bool,
    pub uninstall_flag_path: Option<PathBuf>,
    nft_installed: bool,
    nft_lockdown: bool,
    system_files_locked: bool,
    last_firewall_domains: Option<Arc<HashSet<String>>>,
    last_hosts_written: usize,
}

impl LinuxEnforcer {
    pub fn new(dry_run: bool, hosts_path: Option<PathBuf>) -> Self {
        Self {
            dry_run,
            hosts_path,
            dns_handle: None,
            nft_enabled: false,
            uninstall_flag_path: None,
            nft_installed: false,
            nft_lockdown: false,
            system_files_locked: false,
            last_firewall_domains: None,
            last_hosts_written: 0,
        }
    }

    pub fn with_dns(mut self, dns_handle: DnsFilterHandle, nft_enabled: bool) -> Self {
        self.dns_handle = Some(dns_handle);
        self.nft_enabled = nft_enabled;
        self
    }

    pub fn with_uninstall_flag(mut self, path: Option<PathBuf>) -> Self {
        self.uninstall_flag_path = path;
        self
    }

    fn find_matching_pids(blocked_apps: &BTreeSet<String>) -> Vec<(u32, String)> {
        if blocked_apps.is_empty() {
            return Vec::new();
        }
        let needles: HashSet<String> = blocked_apps
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| {
                !matches!(
                    s.as_str(),
                    "" | "dorabora"
                        | "dorabora_daemon"
                        | "dorabora_nmh"
                        | "dorabora-desktop"
                        | "electron"
                )
            })
            .collect();
        let mut pids = Vec::new();
        for (pid, names) in collect_running_pids() {
            if let Some(matched_app) = names.iter().find(|n| needles.contains(*n)) {
                pids.push((pid, matched_app.clone()));
            }
        }
        pids
    }

    fn update_hosts_file(path: &PathBuf, domains: &BTreeSet<String>) -> io::Result<usize> {
        let existing = if path.exists() {
            fs::read_to_string(path)?
        } else {
            String::new()
        };
        let mut kept = String::new();
        let mut inside = false;
        for line in existing.lines() {
            if line.trim() == HOSTS_BEGIN {
                inside = true;
                continue;
            }
            if line.trim() == HOSTS_END {
                inside = false;
                continue;
            }
            if !inside {
                kept.push_str(line);
                kept.push('\n');
            }
        }
        if !domains.is_empty() {
            kept.push_str(HOSTS_BEGIN);
            kept.push('\n');
            for domain in domains {
                let d = domain.trim().trim_end_matches('.');
                if d.is_empty()
                    || !d
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
                {
                    continue;
                }
                kept.push_str("0.0.0.0 ");
                kept.push_str(d);
                kept.push('\n');
                kept.push_str("0.0.0.0 www.");
                kept.push_str(d);
                kept.push('\n');
            }
            kept.push_str(HOSTS_END);
            kept.push('\n');
        }
        let is_system_hosts = is_system_hosts_path(path);
        if is_system_hosts {
            set_path_immutable(path, false);
        }
        // Atomic write via sibling temp file (0644) to avoid transient empty hosts reads.
        let tmp_path = path.with_file_name(".dorabora-hosts.tmp");
        let write_result = if fs::write(&tmp_path, &kept).is_ok() {
            #[cfg(unix)]
            let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o644));
            if fs::rename(&tmp_path, path).is_ok() {
                Ok(domains.len())
            } else {
                let _ = fs::remove_file(&tmp_path);
                fs::write(path, kept).map(|()| domains.len())
            }
        } else {
            fs::write(path, kept).map(|()| domains.len())
        };
        if is_system_hosts {
            flush_os_dns_cache();
            if !domains.is_empty() {
                set_path_immutable(path, true);
            }
        }
        write_result
    }

    /// Performs a sub-millisecond in-memory loopback probe (`healthcheck.dorabora.invalid`,
    /// zero external network traffic) to prove the UDP DNS listener is bound and actively replying
    /// before `nftables` redirects system DNS traffic to it.
    fn probe_local_dns_alive(dns: &DnsFilterHandle) -> bool {
        if !dns.is_healthy() {
            return false;
        }
        let Ok(probe) = UdpSocket::bind("127.0.0.1:0") else {
            return dns.is_healthy();
        };
        let _ = probe.set_read_timeout(Some(Duration::from_millis(120)));
        // Minimal DNS A query for `healthcheck.dorabora.invalid` (tx_id = 0x7374).
        let pkt: &[u8] = &[
            0x73, 0x74, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, //
            11, b'h', b'e', b'a', b'l', b't', b'h', b'c', b'h', b'e', b'c', b'k', //
            8, b'd', b'o', b'r', b'a', b'b', b'o', b'r', b'a', //
            7, b'i', b'n', b'v', b'a', b'l', b'i', b'd', 0, //
            0x00, 0x01, 0x00, 0x01,
        ];
        debug_assert_eq!(
            parse_question(pkt).as_deref(),
            Some("healthcheck.dorabora.invalid")
        );
        if probe.connect(dns.listen_addr()).is_err() || probe.send(pkt).is_err() {
            return false;
        }
        let mut buf = [0u8; 96];
        matches!(probe.recv(&mut buf), Ok(n) if n >= 12 && buf[0] == 0x73 && buf[1] == 0x74)
    }

    fn apply_nft_redirect(dns_port: u16, ipv6_enabled: bool, lockdown: bool) -> bool {
        let ipv6_dns_rules = if ipv6_enabled {
            format!(
                "                 meta nfproto ipv6 meta skuid != 0 udp dport 53 redirect to :{dns_port}\n\
                 meta nfproto ipv6 meta skuid != 0 tcp dport 53 redirect to :{dns_port}\n"
            )
        } else {
            String::new()
        };
        // `reject` is invalid in Linux `type nat` chains (-EOPNOTSUPP); place DoT port-853
        // lockdown rules in a dedicated `type filter` output chain inside the same table.
        let filter_chain = if lockdown {
            "               chain filter_output {\n\
                 type filter hook output priority filter; policy accept;\n\
                 meta skuid != 0 tcp dport 853 reject\n\
                 meta skuid != 0 udp dport 853 reject\n\
               }\n"
        } else {
            ""
        };
        let script = format!(
            "table inet {NFT_TABLE}\n\
             delete table inet {NFT_TABLE}\n\
             table inet {NFT_TABLE} {{\n\
               chain output {{\n\
                 type nat hook output priority dstnat; policy accept;\n\
                 meta nfproto ipv4 meta skuid != 0 udp dport 53 redirect to :{dns_port}\n\
                 meta nfproto ipv4 meta skuid != 0 tcp dport 53 redirect to :{dns_port}\n\
{ipv6_dns_rules}\
               }}\n\
{filter_chain}\
             }}\n"
        );
        let Ok(mut child) = Command::new("nft")
            .args(["-f", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(script.as_bytes());
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    }

    fn clear_nft_redirect() {
        let _ = Command::new("nft")
            .args(["delete", "table", "inet", NFT_TABLE])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

impl Drop for LinuxEnforcer {
    fn drop(&mut self) {
        if self.nft_installed {
            Self::clear_nft_redirect();
            self.nft_installed = false;
        }
    }
}

impl PlatformEnforcer for LinuxEnforcer {
    fn apply(&mut self, plan: &ReconcilePlan) -> io::Result<EnforceReport> {
        let is_system_daemon = !self.dry_run
            && self
                .uninstall_flag_path
                .as_ref()
                .is_some_and(|p| is_system_daemon_flag_path(p));

        if let Some(ref flag_path) = self.uninstall_flag_path {
            if plan.uninstall_authorized || plan.zero_delay_unlocked {
                if !flag_path.exists() {
                    if let Some(parent) = flag_path.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::write(flag_path, "authorized\n");
                }
            } else if flag_path.exists() {
                let _ = fs::remove_file(flag_path);
            }
        }

        if plan.uninstall_authorized {
            if is_system_daemon {
                set_system_files_immutable(false);
                self.system_files_locked = false;
                if let Some(ref hosts) = self.hosts_path {
                    if is_system_hosts_path(hosts) {
                        let _ = Self::update_hosts_file(hosts, &BTreeSet::new());
                        set_path_immutable(hosts, false);
                    }
                }
            }
            if self.nft_installed {
                Self::clear_nft_redirect();
                self.nft_installed = false;
                self.nft_lockdown = false;
            }
            return Ok(EnforceReport {
                dry_run: self.dry_run,
                ..EnforceReport::default()
            });
        }

        if is_system_daemon {
            let should_lock_files = !plan.zero_delay_unlocked;
            if should_lock_files && !self.system_files_locked {
                set_system_files_immutable(true);
                self.system_files_locked = true;
            } else if !should_lock_files && self.system_files_locked {
                set_system_files_immutable(false);
                self.system_files_locked = false;
            }
        }

        let matched = Self::find_matching_pids(&plan.blocked_apps);
        let mut killed = Vec::new();
        let mut killed_apps = Vec::new();
        if !self.dry_run {
            for (pid, app_name) in &matched {
                if terminate_process(*pid) {
                    killed.push(*pid);
                    if !killed_apps.contains(app_name) {
                        killed_apps.push(app_name.clone());
                    }
                }
            }
        }

        let domains_changed = self.last_firewall_domains.as_ref().is_none_or(|prev| {
            !Arc::ptr_eq(prev, &plan.firewall_domains) && prev != &plan.firewall_domains
        });

        let mut dns_domains_loaded = plan.firewall_domains.len();
        let mut nft_active = false;
        if let Some(ref dns) = self.dns_handle {
            if domains_changed {
                dns.update_domains_arc(Arc::clone(&plan.firewall_domains));
            }
            if self.nft_enabled && !self.dry_run {
                let want_nft = !plan.firewall_domains.is_empty();
                let dns_alive = want_nft && Self::probe_local_dns_alive(dns);
                if want_nft && dns_alive {
                    if (!self.nft_installed || self.nft_lockdown != plan.firewall_lockdown)
                        && Self::apply_nft_redirect(
                            dns.listen_addr().port(),
                            dns.ipv6_enabled(),
                            plan.firewall_lockdown,
                        )
                    {
                        self.nft_installed = true;
                        self.nft_lockdown = plan.firewall_lockdown;
                    }
                    nft_active = self.nft_installed;
                } else if self.nft_installed || (!want_nft && domains_changed) {
                    // Either no firewall domains remain OR local DNS failed health probe -> fail-safe!
                    Self::clear_nft_redirect();
                    self.nft_installed = false;
                    self.nft_lockdown = false;
                }
            }
        } else {
            dns_domains_loaded = 0;
        }

        let hosts_domains_written = match (&self.hosts_path, self.dry_run) {
            (Some(path), false) if domains_changed => {
                // Always cap OS `hosts` entries to `MAX_HOSTS_FILE_DOMAINS` across Linux, macOS,
                // and Windows so 600k+ mega-lists never freeze Windows `Dnscache` or `mDNSResponder`.
                let res = if plan.firewall_domains.len() > MAX_HOSTS_FILE_DOMAINS {
                    Self::update_hosts_file(path, &plan.controlled_domains)
                } else {
                    let sorted: BTreeSet<String> = plan.firewall_domains.iter().cloned().collect();
                    Self::update_hosts_file(path, &sorted)
                };
                match res {
                    Ok(written) => {
                        self.last_hosts_written = written;
                        written
                    }
                    Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                        // Unprivileged user-mode fallback (portable .zip / .dmg without sudo):
                        // record domain generation so we don't retry every 5s.
                        self.last_firewall_domains = Some(Arc::clone(&plan.firewall_domains));
                        0
                    }
                    Err(e) => return Err(e),
                }
            }
            (Some(_), false) => self.last_hosts_written,
            _ => 0,
        };

        if domains_changed {
            self.last_firewall_domains = Some(Arc::clone(&plan.firewall_domains));
        }

        Ok(EnforceReport {
            killed_pids: killed,
            killed_apps,
            hosts_domains_written,
            dns_domains_loaded,
            nft_active,
            dry_run: self.dry_run,
        })
    }
}
