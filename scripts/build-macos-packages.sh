#!/usr/bin/env bash
# Builds Pure Chromium macOS .dmg packages (arm64 Apple Silicon + x64 Intel) in parallel
# with universal/native Rust binaries, ad-hoc code signature, and LaunchDaemon manifest.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "${ROOT_DIR}/desktop/daemon/Cargo.toml" | head -n 1)"
if [ -z "${VERSION}" ]; then
  echo "Error: could not read version from desktop/daemon/Cargo.toml" >&2
  exit 1
fi

OUT_DIR="${ROOT_DIR}/desktop/release"
mkdir -p "${OUT_DIR}"
rm -f \
  "${OUT_DIR}/Dorabora_${VERSION}_macos_arm64.dmg" \
  "${OUT_DIR}/Dorabora_${VERSION}_macos_x64.dmg"

CACHE_ROOT="${HOME}/.cache/dorabora/chromium-macos"
mkdir -p "${CACHE_ROOT}"

fetch_chromium_mac() {
  local bucket_prefix="$1"
  local arch_tag="$2"
  local target_dir="${CACHE_ROOT}/${arch_tag}"
  if [ -d "${target_dir}/chrome-mac/Chromium.app" ]; then
    return 0
  fi
  echo "==> Downloading official Pure Chromium ${bucket_prefix} snapshot..."
  mkdir -p "${target_dir}"
  local rev
  rev="$(curl -fsSL "https://www.googleapis.com/download/storage/v1/b/chromium-browser-snapshots/o/${bucket_prefix}%2FLAST_CHANGE?alt=media")"
  local zip_path="${target_dir}/chrome-mac-${rev}.zip"
  curl -fL --retry 3 \
    "https://www.googleapis.com/download/storage/v1/b/chromium-browser-snapshots/o/${bucket_prefix}%2F${rev}%2Fchrome-mac.zip?alt=media" \
    -o "${zip_path}"
  rm -rf "${target_dir}/chrome-mac"
  ditto -x -k "${zip_path}" "${target_dir}"
  rm -f "${zip_path}"
}

echo "==> Parallel build: Rust release targets (arm64 + x64) + MV3 extension + Chromium snapshots..."
(
  cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" --target aarch64-apple-darwin -p dorabora_daemon --bin dorabora_daemon --bin dorabora_nmh
  cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" --target x86_64-apple-darwin -p dorabora_daemon --bin dorabora_daemon --bin dorabora_nmh
) &
PID_RUST=$!

fetch_chromium_mac "Mac_Arm" "arm64" &
PID_CHR_ARM=$!

fetch_chromium_mac "Mac" "x64" &
PID_CHR_X64=$!

"${ROOT_DIR}/scripts/build-extension.sh"
wait "${PID_RUST}"
wait "${PID_CHR_ARM}"
wait "${PID_CHR_X64}"

WORK_DIR="$(mktemp -d)"
cleanup() {
  rm -rf "${WORK_DIR}"
}
trap cleanup EXIT

# Generate native macOS app.icns from icon-512.png (all 10 standard Retina slots)
ICONSET_DIR="${WORK_DIR}/app.iconset"
mkdir -p "${ICONSET_DIR}"
SRC_PNG="${ROOT_DIR}/desktop/chromium/icons/icon-512.png"
for sz in 16 32 128 256 512; do
  sips -z "${sz}" "${sz}" "${SRC_PNG}" --out "${ICONSET_DIR}/icon_${sz}x${sz}.png" >/dev/null
done
cp "${ICONSET_DIR}/icon_32x32.png" "${ICONSET_DIR}/icon_16x16@2x.png"
sips -z 64 64 "${SRC_PNG}" --out "${ICONSET_DIR}/icon_32x32@2x.png" >/dev/null
cp "${ICONSET_DIR}/icon_256x256.png" "${ICONSET_DIR}/icon_128x128@2x.png"
cp "${ICONSET_DIR}/icon_512x512.png" "${ICONSET_DIR}/icon_256x256@2x.png"
sips -z 1024 1024 "${SRC_PNG}" --out "${ICONSET_DIR}/icon_512x512@2x.png" >/dev/null
iconutil -c icns "${ICONSET_DIR}" -o "${WORK_DIR}/app.icns"

build_macos_dmg() {
  local arch_tag="$1"
  local rust_target="$2"
  local stage_dir="${WORK_DIR}/stage-${arch_tag}"
  local app_dir="${stage_dir}/Dorabora.app"
  mkdir -p \
    "${app_dir}/Contents/MacOS" \
    "${app_dir}/Contents/Resources/bin"

  ditto "${CACHE_ROOT}/${arch_tag}/chrome-mac/Chromium.app" "${app_dir}/Contents/Resources/Chromium.app"
  cp "${WORK_DIR}/app.icns" "${app_dir}/Contents/Resources/app.icns"
  cp "${ROOT_DIR}/target/${rust_target}/release/dorabora_daemon" "${app_dir}/Contents/Resources/bin/dorabora_daemon"
  cp "${ROOT_DIR}/target/${rust_target}/release/dorabora_nmh" "${app_dir}/Contents/Resources/bin/dorabora_nmh"
  chmod 0755 \
    "${app_dir}/Contents/Resources/bin/dorabora_daemon" \
    "${app_dir}/Contents/Resources/bin/dorabora_nmh"

  cp -a "${ROOT_DIR}/desktop/extension" "${app_dir}/Contents/Resources/extension"
  rm -f "${app_dir}/Contents/Resources/extension/"*.test.mjs
  cp -a "${ROOT_DIR}/desktop/chromium/theme" "${app_dir}/Contents/Resources/theme"
  rm -f "${app_dir}/Contents/Resources/theme/Cached Theme.pak"

  cat > "${app_dir}/Contents/Resources/com.dorabora.daemon.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.dorabora.daemon</string>
  <key>ProgramArguments</key>
  <array>
    <string>/usr/local/bin/dorabora_daemon</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>USER</key>
    <string>root</string>
    <key>DORABORA_DRY_RUN</key>
    <string>0</string>
    <key>DORABORA_STATE_PATH</key>
    <string>/Library/Application Support/Dorabora/state.json</string>
    <key>DORABORA_SOCKET_PATH</key>
    <string>/var/run/dorabora/daemon.sock</string>
    <key>DORABORA_HOSTS_PATH</key>
    <string>/etc/hosts</string>
    <key>DORABORA_PROXY_LISTEN</key>
    <string>127.0.0.1:0</string>
  </dict>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>StandardErrorPath</key>
  <string>/var/log/dorabora-daemon.log</string>
</dict>
</plist>
PLIST

  cat > "${app_dir}/Contents/Resources/com.dorabora.watchdog.plist" <<'WPLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.dorabora.watchdog</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/sh</string>
    <string>-c</string>
    <string>S="/Library/Application Support/Dorabora/state.json"; LOCKED=no; if [ -f "$S" ]; then LOCKED=$(/usr/bin/python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); d=int(s.get("delay_minutes") or 0); ld=max([int(v or 0) for v in (s.get("list_delays") or {}).values()] or [0]); print("yes" if max(d,ld)&gt;0 and not s.get("uninstall_authorized") else "no")' "$S" 2&gt;/dev/null || echo yes); fi; if [ "$LOCKED" = "yes" ]; then /bin/launchctl print system/com.dorabora.daemon &gt;/dev/null 2&gt;&amp;1 || /bin/launchctl bootstrap system /Library/LaunchDaemons/com.dorabora.daemon.plist &gt;/dev/null 2&gt;&amp;1 || true; /bin/launchctl kickstart system/com.dorabora.daemon &gt;/dev/null 2&gt;&amp;1 || true; for p in "/Applications/Dorabora.app" "/Applications/Dorabora.app/Contents/MacOS/Dorabora" "/usr/local/bin/dorabora_daemon" "/usr/local/bin/dorabora_nmh" "/usr/local/bin/dorabora-uninstall" "/Library/LaunchDaemons/com.dorabora.daemon.plist" "/Library/LaunchDaemons/com.dorabora.watchdog.plist" "/Library/Managed Preferences/org.chromium.Chromium.plist"; do [ -e "$p" ] &amp;&amp; /usr/bin/chflags uchg "$p" &gt;/dev/null 2&gt;&amp;1 || true; done; fi</string>
  </array>
  <key>StartInterval</key>
  <integer>60</integer>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
WPLIST

  cat > "${app_dir}/Contents/Resources/org.chromium.Chromium.plist" <<'PPLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>IncognitoModeAvailability</key>
  <integer>1</integer>
  <key>BrowserGuestModeEnabled</key>
  <false/>
  <key>BrowserAddPersonEnabled</key>
  <false/>
  <key>DnsOverHttpsMode</key>
  <string>off</string>
  <key>NTPFooterExtensionAttributionEnabled</key>
  <false/>
  <key>NTPFooterManagementNoticeEnabled</key>
  <false/>
  <key>ExtensionInstallForcelist</key>
  <array>
    <string>oclcgaodkiogpemoldgomamcodpjjaap;https://dorabora.web.app/extension/updates.xml</string>
  </array>
</dict>
</plist>
PPLIST

  cat > "${app_dir}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDisplayName</key>
  <string>Dorabora</string>
  <key>CFBundleName</key>
  <string>Dorabora</string>
  <key>CFBundleIdentifier</key>
  <string>com.dorabora.browser</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleExecutable</key>
  <string>Dorabora</string>
  <key>CFBundleIconFile</key>
  <string>app.icns</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

  cat > "${app_dir}/Contents/MacOS/Dorabora" <<'LAUNCHER'
#!/usr/bin/env bash
set -euo pipefail

CONTENTS_DIR="$(cd "$(dirname "$0")/.." && pwd)"
RES_DIR="${CONTENTS_DIR}/Resources"
CHROME_BIN="${RES_DIR}/Chromium.app/Contents/MacOS/Chromium"
EXT_DIR="${RES_DIR}/extension"
THEME_DIR="${RES_DIR}/theme"
EXT_ID="oclcgaodkiogpemoldgomamcodpjjaap"
PROFILE_DIR="${DORABORA_PROFILE_DIR:-${HOME}/Library/Application Support/Dorabora/chromium-profile}"
NMH_BIN="/usr/local/bin/dorabora_nmh"
if [ ! -x "${NMH_BIN}" ]; then
  NMH_BIN="${RES_DIR}/bin/dorabora_nmh"
fi

export GOOGLE_API_KEY="no"
export GOOGLE_DEFAULT_CLIENT_ID="no"
export GOOGLE_DEFAULT_CLIENT_SECRET="no"

mkdir -p "${PROFILE_DIR}/Default" "${PROFILE_DIR}/NativeMessagingHosts"

cat > "${PROFILE_DIR}/NativeMessagingHosts/com.dorabora.daemon.json" <<EOF
{
  "name": "com.dorabora.daemon",
  "description": "Dorabora system blocking daemon bridge",
  "path": "${NMH_BIN}",
  "type": "stdio",
  "allowed_origins": [
    "chrome-extension://${EXT_ID}/"
  ]
}
EOF

socket_connectable() {
  python3 - "$1" <<'PY' >/dev/null 2>&1
import socket, sys
s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
s.settimeout(0.25)
try:
    s.connect(sys.argv[1])
except Exception:
    sys.exit(1)
finally:
    s.close()
PY
}

LOCAL_SOCK="${HOME}/Library/Application Support/Dorabora/dorabora.sock"
if ! socket_connectable "/var/run/dorabora/daemon.sock" && ! socket_connectable "${LOCAL_SOCK}"; then
  mkdir -p "${HOME}/Library/Application Support/Dorabora"
  rm -f "${LOCAL_SOCK}"
  DORABORA_DRY_RUN="0" \
  DORABORA_PROXY_LISTEN="127.0.0.1:0" \
  DORABORA_STATE_PATH="${HOME}/Library/Application Support/Dorabora/state.json" \
  DORABORA_SOCKET_PATH="${LOCAL_SOCK}" \
  "${RES_DIR}/bin/dorabora_daemon" >/dev/null 2>&1 &
fi

if command -v python3 >/dev/null 2>&1 && [ ! -e "${PROFILE_DIR}/SingletonLock" ]; then
  python3 - "${PROFILE_DIR}/Default/Preferences" <<'PY'
import json, os, sys
path = sys.argv[1]
data = {}
if os.path.isfile(path):
    try:
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
    except Exception:
        data = {}
if not isinstance(data, dict):
    data = {}
ntp_page = data.setdefault("NewTabPage", {})
if isinstance(ntp_page, dict):
    ntp_page["FooterVisible"] = False
ntp_footer = data.setdefault("ntp_footer", {})
if isinstance(ntp_footer, dict):
    settings = ntp_footer.setdefault("settings", {})
    if isinstance(settings, dict):
        settings["extension_attribution"] = False
        settings["management_notice"] = False
with open(path, "w", encoding="utf-8") as f:
    json.dump(data, f)
PY
fi

LOAD_EXT_ARG="${EXT_DIR},${THEME_DIR}"
if [ -f "/Library/Managed Preferences/org.chromium.Chromium.plist" ] && grep -q "https://dorabora.web.app/extension/updates.xml" "/Library/Managed Preferences/org.chromium.Chromium.plist" 2>/dev/null; then
  LOAD_EXT_ARG="${THEME_DIR}"
  if [ ! -e "${PROFILE_DIR}/SingletonLock" ] && command -v python3 >/dev/null 2>&1; then
    python3 - "${EXT_DIR}/manifest.json" "${PROFILE_DIR}/Default" "${EXT_ID}" <<'PY' || true
import json, pathlib, shutil, sys, urllib.request
bundled_manifest, default_dir, ext_id = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), sys.argv[3]
def parse_ver(v):
    try: return tuple(int(p) for p in v.strip().split("."))
    except Exception: return (0,)
try: bundled_ver = parse_ver(json.loads(bundled_manifest.read_text(encoding="utf-8")).get("version", "0"))
except Exception: sys.exit(0)
ext_dir = default_dir / "Extensions" / ext_id
if not ext_dir.is_dir(): sys.exit(0)
installed_vers = []
for m in ext_dir.glob("*/manifest.json"):
    try: installed_vers.append(parse_ver(json.loads(m.read_text(encoding="utf-8")).get("version", "0")))
    except Exception: pass
if not installed_vers or max(installed_vers) >= bundled_ver: sys.exit(0)
try:
    with urllib.request.urlopen("https://dorabora.web.app/extension/updates.xml", timeout=2.5) as resp:
        if resp.status != 200: sys.exit(0)
except Exception:
    sys.exit(0)
shutil.rmtree(ext_dir, ignore_errors=True)
prefs_path = default_dir / "Preferences"
if prefs_path.is_file():
    try:
        prefs = json.loads(prefs_path.read_text(encoding="utf-8"))
        settings = prefs.get("extensions", {}).get("settings")
        if isinstance(settings, dict) and ext_id in settings:
            del settings[ext_id]
            prefs_path.write_text(json.dumps(prefs), encoding="utf-8")
    except Exception:
        pass
PY
  fi
fi

STARTUP_ARGS=("$@")
if [ "${#STARTUP_ARGS[@]}" -eq 0 ]; then
  STARTUP_ARGS=("about:blank")
fi

exec "${CHROME_BIN}" \
  --user-data-dir="${PROFILE_DIR}" \
  --load-extension="${LOAD_EXT_ARG}" \
  --disable-features=NtpFooter,Ntp1PFooterRedesign \
  --no-first-run \
  --no-default-browser-check \
  "${STARTUP_ARGS[@]}"
LAUNCHER
  chmod 0755 "${app_dir}/Contents/MacOS/Dorabora"

  ln -s /Applications "${stage_dir}/Applications"
  xattr -cr "${app_dir}" || true
  # Sign our Rust binaries and outer Dorabora.app WITHOUT `--deep` so Chromium.app's
  # upstream inside-out V8 JIT & sandbox helper entitlements remain untouched.
  codesign --force --sign - "${app_dir}/Contents/Resources/bin/dorabora_daemon"
  codesign --force --sign - "${app_dir}/Contents/Resources/bin/dorabora_nmh"
  codesign --force --sign - "${app_dir}"

  hdiutil create \
    -volname "Dorabora" \
    -srcfolder "${stage_dir}" \
    -ov \
    -format ULFO \
    "${OUT_DIR}/Dorabora_${VERSION}_macos_${arch_tag}.dmg"
}

build_macos_dmg "arm64" "aarch64-apple-darwin" &
PID_DMG_ARM=$!
build_macos_dmg "x64" "x86_64-apple-darwin" &
PID_DMG_X64=$!
wait "${PID_DMG_ARM}"
wait "${PID_DMG_X64}"

echo "Done! macOS packages generated in ${OUT_DIR}:"
ls -lh "${OUT_DIR}/Dorabora_${VERSION}_macos_"*.dmg
