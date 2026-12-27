#![cfg_attr(windows, windows_subsystem = "windows")]
//! Cross-platform Dorabora Desktop App (`dorabora` / `Dorabora.app` / `Dorabora.exe`).
//!
//! Runs a lightweight single-instance loopback HTTP server (`127.0.0.1:<port>`) serving
//! the bundled Material 3 UI (`resources/ui`) and an authenticated `POST /api/rpc` bridge
//! to `dorabora_daemon` / `dorabora_nmh`, then opens a clean standalone app window
//! (`--app=...`) without tabs, address bar, or browser theme interference.

use std::collections::hash_map::RandomState;
use std::env;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use dorabora_daemon::{hide_console_window, DEFAULT_WINDOWS_IPC_ADDR};
use serde_json::{json, Value};

const EXT_ID: &str = "oclcgaodkiogpemoldgomamcodpjjaap";
const MAX_HTTP_BODY_BYTES: usize = 2 * 1024 * 1024;
const DAEMON_TIMEOUT: Duration = Duration::from_secs(15);

struct ServerConfig {
    port: u16,
    token: String,
    ui_dir: PathBuf,
    nmh_bin: PathBuf,
}

fn runtime_state_file() -> PathBuf {
    #[cfg(windows)]
    {
        let base = env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".to_string());
        PathBuf::from(base).join(r"Dorabora\ui-server.json")
    }
    #[cfg(target_os = "macos")]
    {
        let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
        PathBuf::from(home).join("Library/Application Support/Dorabora/ui-server.json")
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let base = env::var("XDG_RUNTIME_DIR")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| "/tmp".to_string());
        PathBuf::from(base).join("dorabora-ui-server.json")
    }
}

fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    #[cfg(unix)]
    {
        if let Ok(mut f) = fs::File::open("/dev/urandom") {
            if f.read_exact(&mut bytes).is_ok() {
                return hex_encode(&bytes);
            }
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    for (i, chunk) in bytes.chunks_mut(8).enumerate() {
        let state = RandomState::new();
        let mut hasher = state.build_hasher();
        hasher.write_u128(nanos);
        hasher.write_u32(std::process::id());
        hasher.write_usize(i);
        chunk.copy_from_slice(&hasher.finish().to_le_bytes());
    }
    hex_encode(&bytes)
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn resolve_nmh_binary(here: &Path) -> PathBuf {
    if let Ok(explicit) = env::var("DORABORA_NMH_BIN") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() {
            return p;
        }
    }
    #[cfg(windows)]
    {
        let local = here.join("dorabora_nmh.exe");
        if local.is_file() {
            return local;
        }
        PathBuf::from(r"C:\Program Files\Dorabora\dorabora_nmh.exe")
    }
    #[cfg(target_os = "macos")]
    {
        let sys = PathBuf::from("/usr/local/bin/dorabora_nmh");
        if sys.is_file() {
            return sys;
        }
        here.join("../Resources/bin/dorabora_nmh")
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let sys = PathBuf::from("/usr/bin/dorabora_nmh");
        if sys.is_file() {
            return sys;
        }
        here.join("dorabora_nmh")
    }
}

fn resolve_ui_dir(here: &Path) -> PathBuf {
    if let Ok(explicit) = env::var("DORABORA_UI_DIR") {
        let p = PathBuf::from(explicit.trim());
        if p.is_dir() {
            return p;
        }
    }
    let candidates = [
        here.join("resources").join("ui"),
        here.join("../Resources/ui"),
        PathBuf::from("/opt/Dorabora/resources/ui"),
        PathBuf::from("ui/dist"),
    ];
    for c in candidates {
        if c.join("index.html").is_file() {
            return c;
        }
    }
    here.join("resources").join("ui")
}

/// Ensures user-level Native Messaging manifests exist for browsers that ignore system-wide
/// `/etc/brave/native-messaging-hosts` (notably Brave on Linux).
fn ensure_user_nmh_manifests(here: &Path) {
    let nmh_bin = resolve_nmh_binary(here);
    if !nmh_bin.is_file() {
        return;
    }
    let manifest = json!({
        "name": "com.dorabora.daemon",
        "description": "Dorabora system blocking daemon bridge",
        "path": nmh_bin.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": [
            format!("chrome-extension://{EXT_ID}/")
        ]
    });
    let Ok(bytes) = serde_json::to_vec_pretty(&manifest) else {
        return;
    };

    #[cfg(windows)]
    {
        let base = env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".to_string());
        let dir = PathBuf::from(base).join("Dorabora");
        let _ = fs::create_dir_all(&dir);
        let manifest_path = dir.join("com.dorabora.daemon.json");
        if fs::write(&manifest_path, &bytes).is_ok() {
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

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let Ok(home) = env::var("HOME") else {
            return;
        };
        let config_root = PathBuf::from(home).join(".config");
        for browser_dir in [
            "BraveSoftware/Brave-Browser",
            "google-chrome",
            "chromium",
            "microsoft-edge",
            "vivaldi",
        ] {
            let bdir = config_root.join(browser_dir);
            if bdir.is_dir() {
                let nmh_dir = bdir.join("NativeMessagingHosts");
                if fs::create_dir_all(&nmh_dir).is_ok() {
                    let _ = fs::write(nmh_dir.join("com.dorabora.daemon.json"), &bytes);
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let _ = bytes;
    }
}

fn ensure_daemon_running_fallback(here: &Path) {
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
            hide_console_window as fn(&mut Command) -> &mut Command,
        );
    }
}

fn ping_ui_server(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
    let req =
        format!("GET /api/ping HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut resp = String::new();
    let _ = stream.read_to_string(&mut resp);
    resp.starts_with("HTTP/1.1 200")
}

fn read_running_ui_server() -> Option<(u16, String)> {
    let path = runtime_state_file();
    let raw = fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let port = val.get("port")?.as_u64()? as u16;
    let token = val.get("token")?.as_str()?.to_string();
    if port == 0 || token.is_empty() {
        return None;
    }
    if ping_ui_server(port) {
        Some((port, token))
    } else {
        None
    }
}

fn forward_to_daemon(request_json: &str) -> Value {
    #[cfg(unix)]
    {
        let mut sockets = Vec::new();
        if let Ok(explicit) = env::var("DORABORA_SOCKET_PATH") {
            if !explicit.trim().is_empty() {
                sockets.push(PathBuf::from(explicit.trim()));
            }
        }
        #[cfg(target_os = "macos")]
        {
            sockets.push(PathBuf::from("/var/run/dorabora/daemon.sock"));
            if let Ok(home) = env::var("HOME") {
                sockets.push(
                    PathBuf::from(home).join("Library/Application Support/Dorabora/dorabora.sock"),
                );
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            sockets.push(PathBuf::from("/run/dorabora/daemon.sock"));
            if let Ok(rt) = env::var("XDG_RUNTIME_DIR") {
                if !rt.trim().is_empty() {
                    sockets.push(PathBuf::from(rt.trim()).join("dorabora.sock"));
                }
            }
        }
        for sock in sockets {
            if !sock.exists() {
                continue;
            }
            if let Ok(mut stream) = UnixStream::connect(&sock) {
                let _ = stream.set_read_timeout(Some(DAEMON_TIMEOUT));
                let _ = stream.set_write_timeout(Some(DAEMON_TIMEOUT));
                let mut wire = request_json.trim().to_string();
                wire.push('\n');
                if stream.write_all(wire.as_bytes()).is_ok() && stream.flush().is_ok() {
                    let mut reader = BufReader::new(stream);
                    let mut line = String::new();
                    if reader.read_line(&mut line).ok().unwrap_or(0) > 0 {
                        if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                            return v;
                        }
                    }
                }
            }
        }
        json!({ "status": "error", "message": "dorabora_daemon socket unavailable" })
    }
    #[cfg(windows)]
    {
        let Ok(addr) = DEFAULT_WINDOWS_IPC_ADDR.parse::<SocketAddr>() else {
            return json!({ "status": "error", "message": "invalid Windows IPC address" });
        };
        if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
            let _ = stream.set_read_timeout(Some(DAEMON_TIMEOUT));
            let _ = stream.set_write_timeout(Some(DAEMON_TIMEOUT));
            let mut wire = request_json.trim().to_string();
            wire.push('\n');
            if stream.write_all(wire.as_bytes()).is_ok() && stream.flush().is_ok() {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                if reader.read_line(&mut line).ok().unwrap_or(0) > 0 {
                    if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                        return v;
                    }
                }
            }
        }
        json!({ "status": "error", "message": "dorabora_daemon TCP endpoint unavailable" })
    }
}

fn call_nmh_once(nmh_bin: &Path, payload: &[u8]) -> Value {
    if !nmh_bin.is_file() {
        return json!({ "status": "error", "message": "dorabora_nmh binary not found" });
    }
    let mut cmd = Command::new(nmh_bin);
    #[cfg(windows)]
    {
        hide_console_window(&mut cmd);
    }
    let Ok(mut child) = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return json!({ "status": "error", "message": "failed to spawn dorabora_nmh" });
    };
    if let Some(mut stdin) = child.stdin.take() {
        let len = payload.len() as u32;
        let _ = stdin.write_all(&len.to_le_bytes());
        let _ = stdin.write_all(payload);
        let _ = stdin.flush();
    }
    let Ok(output) = child.wait_with_output() else {
        return json!({ "status": "error", "message": "dorabora_nmh failed" });
    };
    if output.stdout.len() < 4 {
        return json!({ "status": "error", "message": "empty dorabora_nmh response" });
    }
    let resp_len = u32::from_le_bytes([
        output.stdout[0],
        output.stdout[1],
        output.stdout[2],
        output.stdout[3],
    ]) as usize;
    if output.stdout.len() < 4 + resp_len {
        return json!({ "status": "error", "message": "truncated dorabora_nmh response" });
    }
    serde_json::from_slice::<Value>(&output.stdout[4..4 + resp_len]).unwrap_or_else(
        |_| json!({ "status": "error", "message": "invalid JSON from dorabora_nmh" }),
    )
}

fn content_type_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "json" => "application/json; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn resolve_static_file(ui_dir: &Path, url_path: &str) -> Option<PathBuf> {
    let clean = url_path.split('?').next().unwrap_or("/");
    let rel = clean.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let mut out = ui_dir.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            _ => return None,
        }
    }
    if out.is_file() {
        Some(out)
    } else if !rel.contains('.') {
        let idx = ui_dir.join("index.html");
        idx.is_file().then_some(idx)
    } else {
        None
    }
}

fn handle_http_client(mut stream: TcpStream, cfg: Arc<ServerConfig>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).ok().unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let target = parts[1];

    let mut host = String::new();
    let mut token = String::new();
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok().unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vl = v.trim();
            if kl == "host" {
                host = vl.to_string();
            } else if kl == "x-dorabora-token" {
                token = vl.to_string();
            } else if kl == "content-length" {
                content_len = vl.parse::<usize>().unwrap_or(0);
            }
        }
    }

    let expected_host = format!("127.0.0.1:{}", cfg.port);
    if !host.is_empty() && host != expected_host {
        let _ = write_http_response(&mut stream, "403 Forbidden", "text/plain", b"Invalid Host");
        return;
    }

    if method == "GET" && target == "/api/ping" {
        let _ = write_http_response(&mut stream, "200 OK", "text/plain", b"ok");
        return;
    }

    if method == "POST" && target == "/api/rpc" {
        if !constant_time_eq(&token, &cfg.token) {
            let _ = write_http_response(
                &mut stream,
                "401 Unauthorized",
                "application/json",
                br#"{"status":"error","message":"Unauthorized"}"#,
            );
            return;
        }
        if content_len > MAX_HTTP_BODY_BYTES {
            let _ = write_http_response(
                &mut stream,
                "413 Payload Too Large",
                "application/json",
                br#"{"status":"error","message":"Body too large"}"#,
            );
            return;
        }
        let mut body = vec![0u8; content_len];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let reply = match serde_json::from_slice::<Value>(&body) {
            Ok(val) if val.get("nmh_op").is_some() => call_nmh_once(&cfg.nmh_bin, &body),
            Ok(_) => {
                let text = String::from_utf8_lossy(&body);
                forward_to_daemon(&text)
            }
            Err(_) => json!({ "status": "error", "message": "Invalid JSON body" }),
        };
        let encoded = serde_json::to_vec(&reply).unwrap_or_else(|_| b"{}".to_vec());
        let _ = write_http_response(&mut stream, "200 OK", "application/json", &encoded);
        return;
    }

    if method == "GET" {
        if let Some(file_path) = resolve_static_file(&cfg.ui_dir, target) {
            if let Ok(bytes) = fs::read(&file_path) {
                let _ = write_http_response(
                    &mut stream,
                    "200 OK",
                    content_type_for(&file_path),
                    &bytes,
                );
                return;
            }
        }
        let _ = write_http_response(&mut stream, "404 Not Found", "text/plain", b"Not Found");
        return;
    }

    let _ = write_http_response(
        &mut stream,
        "405 Method Not Allowed",
        "text/plain",
        b"Method Not Allowed",
    );
}

fn run_ui_server(here: &Path) {
    let listener = match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => l,
        Err(_) => return,
    };
    let Ok(addr) = listener.local_addr() else {
        return;
    };
    let port = addr.port();
    let token = generate_session_token();
    let state_path = runtime_state_file();
    if let Some(parent) = state_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let meta = json!({ "port": port, "token": token, "pid": std::process::id() });
    if let Ok(bytes) = serde_json::to_vec(&meta) {
        if fs::write(&state_path, bytes).is_ok() {
            #[cfg(unix)]
            {
                let _ = fs::set_permissions(&state_path, fs::Permissions::from_mode(0o600));
            }
        }
    }

    let cfg = Arc::new(ServerConfig {
        port,
        token,
        ui_dir: resolve_ui_dir(here),
        nmh_bin: resolve_nmh_binary(here),
    });

    for incoming in listener.incoming().flatten() {
        let c = Arc::clone(&cfg);
        thread::spawn(move || handle_http_client(incoming, c));
    }
}

fn open_app_window(url: &str) {
    #[cfg(windows)]
    {
        let pf = env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".to_string());
        let pf86 =
            env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());
        let local = env::var("LOCALAPPDATA").unwrap_or_default();
        let candidates = [
            format!(r"{pf}\BraveSoftware\Brave-Browser\Application\brave.exe"),
            format!(r"{local}\BraveSoftware\Brave-Browser\Application\brave.exe"),
            format!(r"{pf}\Google\Chrome\Application\chrome.exe"),
            format!(r"{pf86}\Google\Chrome\Application\chrome.exe"),
            format!(r"{local}\Google\Chrome\Application\chrome.exe"),
            format!(r"{pf86}\Microsoft\Edge\Application\msedge.exe"),
            format!(r"{pf}\Microsoft\Edge\Application\msedge.exe"),
            format!(r"{local}\Vivaldi\Application\vivaldi.exe"),
            format!(r"{local}\Chromium\Application\chrome.exe"),
        ];
        if let Some(browser) = candidates
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.is_file())
        {
            let _ = Command::new(browser)
                .arg(format!("--app={url}"))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            return;
        }
        let mut cmd = Command::new("cmd.exe");
        let _ = hide_console_window(&mut cmd)
            .args(["/C", "start", "", url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    #[cfg(target_os = "macos")]
    {
        for bin in [
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Vivaldi.app/Contents/MacOS/Vivaldi",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ] {
            if Path::new(bin).is_file() {
                let _ = Command::new(bin)
                    .arg(format!("--app={url}"))
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
                return;
            }
        }
        let _ = Command::new("open").arg(url).spawn();
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        for bin in [
            "brave-browser",
            "google-chrome",
            "google-chrome-stable",
            "microsoft-edge",
            "microsoft-edge-stable",
            "chromium",
            "chromium-browser",
            "vivaldi",
            "vivaldi-stable",
        ] {
            if let Ok(out) = Command::new("which").arg(bin).output() {
                if out.status.success() {
                    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !p.is_empty() {
                        let _ = Command::new(p)
                            .arg(format!("--app={url}"))
                            .arg("--class=dorabora")
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .spawn();
                        return;
                    }
                }
            }
        }
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

fn main() {
    let exe_path = env::current_exe().expect("failed to resolve Dorabora launcher path");
    let here = exe_path
        .parent()
        .expect("missing launcher parent directory");

    if env::args().any(|a| a == "--serve-ui") {
        run_ui_server(here);
        return;
    }

    ensure_user_nmh_manifests(here);
    ensure_daemon_running_fallback(here);

    let (port, token) = match read_running_ui_server() {
        Some(existing) => existing,
        None => {
            let mut cmd = Command::new(&exe_path);
            #[cfg(windows)]
            {
                hide_console_window(&mut cmd);
            }
            let _ = cmd
                .arg("--serve-ui")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            let mut resolved = None;
            for _ in 0..40 {
                thread::sleep(Duration::from_millis(50));
                if let Some(s) = read_running_ui_server() {
                    resolved = Some(s);
                    break;
                }
            }
            match resolved {
                Some(s) => s,
                None => return,
            }
        }
    };

    let url = format!("http://127.0.0.1:{port}/?token={token}#blocking");
    open_app_window(&url);
}
