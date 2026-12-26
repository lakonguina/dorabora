//! Discovers installed launchable desktop applications across Linux (`.desktop`),
//! macOS (`/Applications/*.app`), and Windows (Start Menu & Program Files),
//! mirroring Android's `PackageManager` app & icon resolution.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::env;
use std::fs;
#[cfg(target_os = "windows")]
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const APP_DISCOVERY_CACHE_TTL: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApp {
    /// Lowercased executable basename matched against `/proc/<pid>/comm`, `exe`, and `cmdline`.
    pub app_id: String,
    /// Human-readable display name from `Name=` in the `.desktop` entry.
    pub label: String,
    /// Resolved absolute path to the application's PNG/SVG icon on disk, if found.
    #[serde(default)]
    pub icon_path: Option<String>,
}

const IGNORED_BINARIES: &[&str] = &[
    "dorabora",
    "dorabora_daemon",
    "dorabora_nmh",
    "dorabora-desktop",
    "electron",
    "uninstall",
    "unins000",
    "sh",
    "bash",
    "dash",
    "zsh",
    "env",
    "xdg-open",
    "gio",
    "gtk-launch",
    "dex",
];

fn xdg_data_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(data_home) = env::var("XDG_DATA_HOME") {
        if !data_home.trim().is_empty() {
            roots.push(PathBuf::from(data_home));
        }
    } else if let Ok(home) = env::var("HOME") {
        roots.push(PathBuf::from(home).join(".local/share"));
    }

    let data_dirs = env::var("XDG_DATA_DIRS").unwrap_or_else(|_| {
        "/usr/local/share:/usr/share:/var/lib/flatpak/exports/share:/var/lib/snapd/desktop"
            .to_string()
    });
    for part in data_dirs.split(':') {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            roots.push(PathBuf::from(trimmed));
        }
    }
    roots
}

fn xdg_application_dirs() -> Vec<PathBuf> {
    xdg_data_roots()
        .into_iter()
        .map(|root| root.join("applications"))
        .collect()
}

fn rank_icon_subdir(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower == "scalable" {
        0
    } else if lower.starts_with("256") {
        1
    } else if lower.starts_with("192") {
        2
    } else if lower.starts_with("128") {
        3
    } else if lower.starts_with("512") {
        4
    } else if lower.starts_with("96") {
        5
    } else if lower.starts_with("64") {
        6
    } else if lower.starts_with("48") {
        7
    } else if lower == "0x0" || lower.starts_with("1024") {
        8
    } else if lower.starts_with("36") || lower.starts_with("32") {
        9
    } else if lower.starts_with("24") || lower.starts_with("22") {
        10
    } else if lower.starts_with("16") {
        11
    } else if lower.contains("symbolic") {
        30
    } else {
        15
    }
}

fn rank_theme_name(name: &str) -> u8 {
    match name.to_ascii_lowercase().as_str() {
        "hicolor" => 0,
        "papirus" | "papirus-dark" => 1,
        "adwaita" => 2,
        "breeze" | "yaru" => 3,
        _ => 5,
    }
}

fn sorted_subdirs(dir: &Path, rank_fn: fn(&str) -> u8) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.is_dir() {
                return None;
            }
            let name = e.file_name().to_str()?.to_string();
            if name == "cursors" {
                return None;
            }
            Some(name)
        })
        .collect();
    names.sort_by_key(|n| (rank_fn(n), n.clone()));
    names
}

fn build_icon_search_dirs() -> Vec<PathBuf> {
    let roots = xdg_data_roots();
    let mut icon_roots = Vec::new();
    if let Ok(home) = env::var("HOME") {
        let legacy_icons = PathBuf::from(home).join(".icons");
        if legacy_icons.is_dir() {
            icon_roots.push(legacy_icons);
        }
    }
    for root in &roots {
        let ir = root.join("icons");
        if ir.is_dir() && !icon_roots.contains(&ir) {
            icon_roots.push(ir);
        }
    }

    let mut dirs = Vec::new();
    let mut symbolic_dirs = Vec::new();

    for icons_root in icon_roots {
        for theme in sorted_subdirs(&icons_root, rank_theme_name) {
            let tp = icons_root.join(&theme);
            for sub1 in sorted_subdirs(&tp, rank_icon_subdir) {
                let p1 = tp.join(&sub1);
                let is_sym1 = sub1.to_ascii_lowercase().contains("symbolic");
                for sub2 in sorted_subdirs(&p1, rank_icon_subdir) {
                    let p2 = p1.join(&sub2);
                    if is_sym1 || sub2.to_ascii_lowercase().contains("symbolic") {
                        symbolic_dirs.push(p2);
                    } else {
                        dirs.push(p2);
                    }
                }
                if is_sym1 {
                    symbolic_dirs.push(p1);
                } else {
                    dirs.push(p1);
                }
            }
        }
        dirs.push(icons_root);
    }

    for root in &roots {
        let pixmaps = root.join("pixmaps");
        if pixmaps.is_dir() && !dirs.contains(&pixmaps) {
            dirs.push(pixmaps);
        }
    }
    let usr_pixmaps = PathBuf::from("/usr/share/pixmaps");
    if usr_pixmaps.is_dir() && !dirs.contains(&usr_pixmaps) {
        dirs.push(usr_pixmaps);
    }
    dirs.extend(symbolic_dirs);
    dirs
}

fn is_supported_icon_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "svg" | "webp" | "ico")
    )
}

/// Resolves a `.desktop` `Icon=` value (either an absolute path or an XDG theme icon name)
/// to an existing `.png` / `.svg` / `.webp` / `.ico` file on disk.
pub fn resolve_desktop_icon(icon_raw: &str, search_dirs: &[PathBuf]) -> Option<String> {
    let trimmed = icon_raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let direct = Path::new(trimmed);
    if direct.is_absolute() {
        if direct.is_file() {
            return Some(trimmed.to_string());
        }
        return None;
    }

    let has_image_ext = matches!(
        direct
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("png" | "svg" | "webp" | "ico")
    );
    for dir in search_dirs {
        if has_image_ext {
            let candidate = dir.join(trimmed);
            if is_supported_icon_file(&candidate) {
                return candidate.to_str().map(str::to_string);
            }
        } else {
            for ext in ["png", "svg", "webp", "ico"] {
                let candidate = dir.join(format!("{trimmed}.{ext}"));
                if candidate.is_file() {
                    return candidate.to_str().map(str::to_string);
                }
            }
        }
    }
    if !has_image_ext && !trimmed.ends_with("-symbolic") {
        for dir in search_dirs {
            let sym = dir.join(format!("{trimmed}-symbolic.svg"));
            if sym.is_file() {
                return sym.to_str().map(str::to_string);
            }
        }
    }
    None
}

/// Extracts the target executable basename from a `.desktop` `Exec=` line.
pub fn parse_exec_binary(exec_raw: &str) -> Option<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for ch in exec_raw.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            continue;
        }
        if ch.is_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
            continue;
        }
        cur.push(ch);
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }

    let mut idx = 0;
    while idx < tokens.len() {
        let t = &tokens[idx];
        let base = Path::new(t)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(t.as_str());
        if base == "env" || (t.contains('=') && !t.starts_with('/') && !t.starts_with('-')) {
            idx += 1;
            continue;
        }
        if base == "flatpak" {
            for arg in &tokens[idx + 1..] {
                if let Some(cmd) = arg.strip_prefix("--command=") {
                    if let Some(cmd_base) = Path::new(cmd).file_name().and_then(|s| s.to_str()) {
                        let lower = cmd_base.trim().to_ascii_lowercase();
                        if !lower.is_empty() && !IGNORED_BINARIES.contains(&lower.as_str()) {
                            return Some(lower);
                        }
                    }
                }
            }
            if let Some(app_ref) = tokens[idx + 1..]
                .iter()
                .rfind(|a| !a.starts_with('-') && !a.starts_with('%') && a.contains('.'))
            {
                if let Some(seg) = app_ref.rsplit('.').next() {
                    let lower = seg.trim().to_ascii_lowercase();
                    if !lower.is_empty() && !IGNORED_BINARIES.contains(&lower.as_str()) {
                        return Some(lower);
                    }
                }
            }
            return None;
        }

        if t.starts_with('%') {
            idx += 1;
            continue;
        }

        let lower = base.trim().to_ascii_lowercase();
        if lower.is_empty() || IGNORED_BINARIES.contains(&lower.as_str()) {
            return None;
        }
        return Some(lower);
    }
    None
}

/// Parses a single `.desktop` file's `[Desktop Entry]` group.
pub fn parse_desktop_entry(contents: &str) -> Option<(InstalledApp, Option<String>)> {
    let mut in_entry = false;
    let mut entry_type: Option<&str> = None;
    let mut no_display = false;
    let mut hidden = false;
    let mut name: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut icon: Option<String> = None;

    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if line == "[Desktop Entry]" {
                in_entry = true;
                continue;
            }
            if in_entry {
                break;
            }
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "Type" => entry_type = Some(val),
            "NoDisplay" => no_display = val.eq_ignore_ascii_case("true"),
            "Hidden" => hidden = val.eq_ignore_ascii_case("true"),
            "Name" if name.is_none() && !val.is_empty() => {
                name = Some(val.to_string());
            }
            "Exec" if exec.is_none() && !val.is_empty() => {
                exec = Some(val.to_string());
            }
            "Icon" if icon.is_none() && !val.is_empty() => {
                icon = Some(val.to_string());
            }
            _ => {}
        }
    }

    if !in_entry || no_display || hidden {
        return None;
    }
    if let Some(t) = entry_type {
        if t != "Application" {
            return None;
        }
    }
    let label = name?;
    let app_id = parse_exec_binary(&exec?)?;
    Some((
        InstalledApp {
            app_id,
            label,
            icon_path: None,
        },
        icon,
    ))
}

/// Extracts `(app_id, label)` from a macOS `Contents/Info.plist` XML file.
pub fn parse_macos_info_plist(plist_xml: &str, fallback_stem: &str) -> Option<(String, String)> {
    fn extract_plist_string(xml: &str, key: &str) -> Option<String> {
        let needle = format!("<key>{key}</key>");
        let idx = xml.find(&needle)?;
        let rest = &xml[idx + needle.len()..];
        let s_open = rest.find("<string>")?;
        let next_key = rest.find("<key>").unwrap_or(usize::MAX);
        if s_open > next_key {
            return None;
        }
        let after_open = &rest[s_open + "<string>".len()..];
        let s_close = after_open.find("</string>")?;
        let val = after_open[..s_close].trim();
        (!val.is_empty()).then(|| val.to_string())
    }

    let exec = extract_plist_string(plist_xml, "CFBundleExecutable")
        .unwrap_or_else(|| fallback_stem.to_string());
    let app_id = exec.trim().to_ascii_lowercase();
    if app_id.is_empty() || IGNORED_BINARIES.contains(&app_id.as_str()) {
        return None;
    }
    let label = extract_plist_string(plist_xml, "CFBundleDisplayName")
        .or_else(|| extract_plist_string(plist_xml, "CFBundleName"))
        .unwrap_or_else(|| fallback_stem.to_string());
    Some((app_id, label))
}

/// Normalizes a Windows Start Menu `.lnk` or `.exe` stem into `(app_id, label)`,
/// skipping uninstallers, setup wizards, documentation links, and Dorabora itself.
pub fn normalize_windows_app_stem(raw_stem: &str) -> Option<(String, String)> {
    let label = raw_stem.trim();
    if label.is_empty() {
        return None;
    }
    let lower = label.to_ascii_lowercase();
    if IGNORED_BINARIES.contains(&lower.as_str())
        || lower.contains("uninstall")
        || lower.starts_with("unins0")
        || lower.contains("readme")
        || lower.contains("help")
        || lower.contains("website")
        || lower.contains("updater")
        || lower.contains("crashhandler")
    {
        return None;
    }
    let compact_id: String = lower
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    let compact_id = compact_id.trim_matches('.').to_string();
    if compact_id.is_empty() || IGNORED_BINARIES.contains(&compact_id.as_str()) {
        return None;
    }
    Some((compact_id, label.to_string()))
}

/// Extracts a target `.exe` stem from a Windows MS-SHLLINK (`.lnk`) binary shortcut if present,
/// so Start Menu shortcuts like `"Google Chrome.lnk"` resolve to their real process name (`chrome`).
pub fn extract_lnk_exe_stem(bytes: &[u8]) -> Option<String> {
    let mut ascii_candidates = Vec::new();
    // Scan ASCII strings ending in `.exe` inside MS-SHLLINK LocalBasePath.
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_graphic() && !matches!(bytes[i], b'?' | b'*' | b'"') {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_graphic() || bytes[i] == b' ')
                && !matches!(bytes[i], b'?' | b'*' | b'"')
            {
                i += 1;
            }
            if i - start >= 5 {
                if let Ok(seg) = std::str::from_utf8(&bytes[start..i]) {
                    let lower = seg.trim().to_ascii_lowercase();
                    if lower.ends_with(".exe") && (lower.contains('\\') || lower.contains('/')) {
                        if let Some(fname) = lower.rsplit(['\\', '/']).next() {
                            if let Some(stem) = fname.strip_suffix(".exe") {
                                if !stem.is_empty() {
                                    ascii_candidates.push(stem.to_string());
                                }
                            }
                        }
                    }
                }
            }
            i = i.max(start + 1);
        } else {
            i += 1;
        }
    }
    if let Some(last) = ascii_candidates.pop() {
        return Some(last);
    }
    // Fallback: scan UTF-16LE paths ending in `.exe`.
    if bytes.len() >= 12 {
        let mut utf16 = Vec::with_capacity(bytes.len() / 2);
        for &chunk in bytes.as_chunks::<2>().0 {
            utf16.push(u16::from_le_bytes(chunk));
        }
        let decoded = String::from_utf16_lossy(&utf16);
        for part in decoded.split('\0') {
            let trimmed = part.trim().to_ascii_lowercase();
            if trimmed.ends_with(".exe") && (trimmed.contains('\\') || trimmed.contains('/')) {
                if let Some(fname) = trimmed.rsplit(['\\', '/']).next() {
                    if let Some(stem) = fname.strip_suffix(".exe") {
                        if !stem.is_empty() && stem.chars().all(|c| c.is_ascii_graphic()) {
                            return Some(stem.to_string());
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn discover_macos_apps() -> Vec<InstalledApp> {
    let mut dirs = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
    ];
    if let Ok(home) = env::var("HOME") {
        dirs.push(PathBuf::from(home).join("Applications"));
    }
    let mut by_id: BTreeMap<String, InstalledApp> = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("app") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let plist_path = path.join("Contents/Info.plist");
            let plist_xml = fs::read(&plist_path).ok().and_then(|raw| {
                if raw.starts_with(b"bplist00") {
                    std::process::Command::new("/usr/bin/plutil")
                        .args(["-convert", "xml1", "-o", "-"])
                        .arg(&plist_path)
                        .output()
                        .ok()
                        .filter(|o| o.status.success())
                        .and_then(|o| String::from_utf8(o.stdout).ok())
                } else {
                    String::from_utf8(raw).ok()
                }
            });
            let parsed = plist_xml
                .as_deref()
                .and_then(|xml| parse_macos_info_plist(xml, stem))
                .or_else(|| {
                    let lower = stem.trim().to_ascii_lowercase();
                    (!lower.is_empty() && !IGNORED_BINARIES.contains(&lower.as_str()))
                        .then(|| (lower, stem.to_string()))
                });
            let Some((app_id, label)) = parsed else {
                continue;
            };
            if by_id.contains_key(&app_id) {
                continue;
            }
            by_id.insert(
                app_id.clone(),
                InstalledApp {
                    app_id,
                    label,
                    icon_path: None,
                },
            );
        }
    }
    let mut list: Vec<InstalledApp> = by_id.into_values().collect();
    list.sort_by_key(|a| a.label.to_lowercase());
    list
}

#[cfg(target_os = "windows")]
fn discover_windows_apps() -> Vec<InstalledApp> {
    fn collect_start_menu_lnks(
        dir: &Path,
        depth: usize,
        budget: &mut usize,
        out: &mut BTreeMap<String, InstalledApp>,
    ) {
        if depth > 2 || *budget == 0 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if *budget == 0 {
                break;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if ft.is_dir() {
                collect_start_menu_lnks(&path, depth + 1, budget, out);
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            let is_lnk = path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case("lnk"));
            if !is_lnk {
                continue;
            }
            *budget = budget.saturating_sub(1);
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some((mut app_id, label)) = normalize_windows_app_stem(stem) else {
                continue;
            };
            // Read at most the first 4 KiB header of `.lnk` so Windows Defender never scans large payloads.
            if let Ok(f) = fs::File::open(&path) {
                let mut buf = Vec::with_capacity(4096);
                if f.take(4096).read_to_end(&mut buf).is_ok() {
                    if let Some(target_stem) = extract_lnk_exe_stem(&buf) {
                        if let Some((real_id, _)) = normalize_windows_app_stem(&target_stem) {
                            app_id = real_id;
                        }
                    }
                }
            }
            out.entry(app_id.clone()).or_insert(InstalledApp {
                app_id,
                label,
                icon_path: None,
            });
        }
    }

    fn collect_local_programs_top_exes(dir: &Path, out: &mut BTreeMap<String, InstalledApp>) {
        let Ok(app_dirs) = fs::read_dir(dir) else {
            return;
        };
        for app_dir in app_dirs.flatten().take(80) {
            if !app_dir.file_type().is_ok_and(|ft| ft.is_dir()) {
                continue;
            }
            let Ok(files) = fs::read_dir(app_dir.path()) else {
                continue;
            };
            for file in files.flatten().take(32) {
                if !file.file_type().is_ok_and(|ft| ft.is_file()) {
                    continue;
                }
                let path = file.path();
                let is_exe = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("exe"));
                if !is_exe {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let Some((app_id, label)) = normalize_windows_app_stem(stem) else {
                    continue;
                };
                out.entry(app_id.clone()).or_insert(InstalledApp {
                    app_id,
                    label,
                    icon_path: None,
                });
            }
        }
    }

    let mut by_id: BTreeMap<String, InstalledApp> = BTreeMap::new();
    let mut lnk_budget: usize = 350;
    if let Ok(ad) = env::var("APPDATA") {
        let p = PathBuf::from(ad).join("Microsoft\\Windows\\Start Menu\\Programs");
        collect_start_menu_lnks(&p, 0, &mut lnk_budget, &mut by_id);
    }
    if let Ok(pd) = env::var("ProgramData") {
        let p = PathBuf::from(pd).join("Microsoft\\Windows\\Start Menu\\Programs");
        collect_start_menu_lnks(&p, 0, &mut lnk_budget, &mut by_id);
    }
    if let Ok(lad) = env::var("LOCALAPPDATA") {
        collect_local_programs_top_exes(&PathBuf::from(lad).join("Programs"), &mut by_id);
    }
    let mut list: Vec<InstalledApp> = by_id.into_values().collect();
    list.sort_by_key(|a| a.label.to_lowercase());
    list
}

fn discover_installed_apps_uncached() -> Vec<InstalledApp> {
    #[cfg(target_os = "macos")]
    {
        discover_macos_apps()
    }
    #[cfg(target_os = "windows")]
    {
        discover_windows_apps()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let icon_dirs = build_icon_search_dirs();
        let mut by_id: BTreeMap<String, InstalledApp> = BTreeMap::new();
        for dir in xdg_application_dirs() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("desktop") {
                    continue;
                }
                let Ok(contents) = fs::read_to_string(&path) else {
                    continue;
                };
                if let Some((mut app, raw_icon)) = parse_desktop_entry(&contents) {
                    if by_id.contains_key(&app.app_id) {
                        continue;
                    }
                    if let Some(icon_name) = raw_icon {
                        app.icon_path = resolve_desktop_icon(&icon_name, &icon_dirs);
                    }
                    by_id.insert(app.app_id.clone(), app);
                }
            }
        }
        let mut list: Vec<InstalledApp> = by_id.into_values().collect();
        list.sort_by_key(|a| a.label.to_lowercase());
        list
    }
}

/// Scans standard OS application folders (cached briefly for 10s so concurrent startup
/// RPC bursts do not re-walk the filesystem) and returns launchable apps sorted by label.
pub fn discover_installed_apps() -> Vec<InstalledApp> {
    type AppDiscoveryCache = OnceLock<Mutex<Option<(Instant, Vec<InstalledApp>)>>>;
    static CACHE: AppDiscoveryCache = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some((ts, ref cached)) = *guard {
            if ts.elapsed() < APP_DISCOVERY_CACHE_TTL {
                return cached.clone();
            }
        }
    }
    let fresh = discover_installed_apps_uncached();
    if let Ok(mut guard) = cache.lock() {
        *guard = Some((Instant::now(), fresh.clone()));
    }
    fresh
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_native_and_flatpak_desktop_entries() {
        let discord = "\
[Desktop Entry]
Name=Discord
Exec=/usr/share/discord/Discord --no-sandbox %U
Icon=discord
Type=Application
";
        assert_eq!(
            parse_desktop_entry(discord),
            Some((
                InstalledApp {
                    app_id: "discord".into(),
                    label: "Discord".into(),
                    icon_path: None,
                },
                Some("discord".into()),
            ))
        );

        let flatpak = "\
[Desktop Entry]
Name=Telegram Desktop
Exec=/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=telegram-desktop org.telegram.desktop -- %u
Type=Application
";
        assert_eq!(
            parse_desktop_entry(flatpak),
            Some((
                InstalledApp {
                    app_id: "telegram-desktop".into(),
                    label: "Telegram Desktop".into(),
                    icon_path: None,
                },
                None,
            ))
        );

        let hidden = "\
[Desktop Entry]
Name=Hidden Helper
Exec=/usr/bin/helper
Type=Application
NoDisplay=true
";
        assert_eq!(parse_desktop_entry(hidden), None);
    }

    #[test]
    fn parses_macos_plist_and_windows_shortcut_stems() {
        let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleDisplayName</key><string>Discord</string>
  <key>CFBundleExecutable</key><string>Discord</string>
</dict></plist>"#;
        assert_eq!(
            parse_macos_info_plist(plist, "Discord"),
            Some(("discord".into(), "Discord".into()))
        );
        assert_eq!(
            parse_macos_info_plist(plist.replace("Discord", "Dorabora").as_str(), "Dorabora"),
            None
        );

        assert_eq!(
            normalize_windows_app_stem("Steam"),
            Some(("steam".into(), "Steam".into()))
        );
        assert_eq!(normalize_windows_app_stem("Uninstall Steam"), None);
        assert_eq!(normalize_windows_app_stem("Dorabora"), None);

        let mut lnk_blob: Vec<u8> = (0u8..=255u8).collect();
        lnk_blob.extend_from_slice(
            b"\x00\"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe\"\x00",
        );
        assert_eq!(extract_lnk_exe_stem(&lnk_blob), Some("chrome".into()));
    }
}
