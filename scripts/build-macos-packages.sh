#!/usr/bin/env bash
# Builds lightweight macOS .dmg packages (arm64 Apple Silicon + x64 Intel) in parallel
# without bundling Chromium (~5 MB instead of ~150 MB), installing multi-browser policies
# and the privileged LaunchDaemon + watchdog.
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

echo "==> Parallel build: Rust release targets (arm64 + x64) + MV3 extension..."
(
  cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" --target aarch64-apple-darwin -p dorabora_daemon --bin dorabora_daemon --bin dorabora_nmh
  cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" --target x86_64-apple-darwin -p dorabora_daemon --bin dorabora_daemon --bin dorabora_nmh
) &
PID_RUST=$!

"${ROOT_DIR}/scripts/build-extension.sh"
wait "${PID_RUST}"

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

  cp "${WORK_DIR}/app.icns" "${app_dir}/Contents/Resources/app.icns"
  cp "${ROOT_DIR}/target/${rust_target}/release/dorabora_daemon" "${app_dir}/Contents/Resources/bin/dorabora_daemon"
  cp "${ROOT_DIR}/target/${rust_target}/release/dorabora_nmh" "${app_dir}/Contents/Resources/bin/dorabora_nmh"
  chmod 0755 \
    "${app_dir}/Contents/Resources/bin/dorabora_daemon" \
    "${app_dir}/Contents/Resources/bin/dorabora_nmh"

  cp -a "${ROOT_DIR}/desktop/extension" "${app_dir}/Contents/Resources/extension"
  rm -f "${app_dir}/Contents/Resources/extension/"*.test.mjs "${app_dir}/Contents/Resources/extension/floating_nav_content.js"
  cp -f "${ROOT_DIR}/desktop/chromium/policy/firefox-policies.json" "${app_dir}/Contents/Resources/firefox-policies.json"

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
    <string>S="/Library/Application Support/Dorabora/state.json"; LOCKED=no; if [ -f "$S" ]; then LOCKED=$(/usr/bin/python3 -c 'import json,sys; s=json.load(open(sys.argv[1])); d=int(s.get("delay_minutes") or 0); ld=max([int(v or 0) for v in (s.get("list_delays") or {}).values()] or [0]); print("yes" if max(d,ld)&gt;0 and not s.get("uninstall_authorized") else "no")' "$S" 2&gt;/dev/null || echo yes); fi; if [ "$LOCKED" = "yes" ]; then /bin/launchctl print system/com.dorabora.daemon &gt;/dev/null 2&gt;&amp;1 || /bin/launchctl bootstrap system /Library/LaunchDaemons/com.dorabora.daemon.plist &gt;/dev/null 2&gt;&amp;1 || true; /bin/launchctl kickstart system/com.dorabora.daemon &gt;/dev/null 2&gt;&amp;1 || true; for p in "/Applications/Dorabora.app" "/Applications/Dorabora.app/Contents/MacOS/Dorabora" "/usr/local/bin/dorabora_daemon" "/usr/local/bin/dorabora_nmh" "/usr/local/bin/dorabora-uninstall" "/Library/LaunchDaemons/com.dorabora.daemon.plist" "/Library/LaunchDaemons/com.dorabora.watchdog.plist" "/Library/Managed Preferences/com.google.Chrome.plist" "/Library/Managed Preferences/org.chromium.Chromium.plist" "/Library/Managed Preferences/com.brave.Browser.plist" "/Library/Managed Preferences/com.microsoft.edgemac.plist"; do [ -e "$p" ] &amp;&amp; /usr/bin/chflags uchg "$p" &gt;/dev/null 2&gt;&amp;1 || true; done; fi</string>
  </array>
  <key>StartInterval</key>
  <integer>60</integer>
  <key>RunAtLoad</key>
  <true/>
</dict>
</plist>
WPLIST

  cat > "${app_dir}/Contents/Resources/dorabora-browser-policy.plist" <<'PPLIST'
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
  <key>ExtensionInstallForcelist</key>
  <array>
    <string>oclcgaodkiogpemoldgomamcodpjjaap;https://dorabora.cc/extension/updates.xml</string>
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
  <string>com.dorabora.app</string>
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
BLOCKING_URL="chrome-extension://oclcgaodkiogpemoldgomamcodpjjaap/ui/index.html#blocking"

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

for app_bin in \
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
  "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser" \
  "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge" \
  "/Applications/Vivaldi.app/Contents/MacOS/Vivaldi" \
  "/Applications/Chromium.app/Contents/MacOS/Chromium"; do
  if [ -x "${app_bin}" ]; then
    exec "${app_bin}" --app="${BLOCKING_URL}" "$@"
  fi
done

open "https://dorabora.cc/#platforms"
LAUNCHER
  chmod 0755 "${app_dir}/Contents/MacOS/Dorabora"

  ln -s /Applications "${stage_dir}/Applications"
  xattr -cr "${app_dir}" || true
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

echo "Done! Lightweight macOS packages generated in ${OUT_DIR}:"
ls -lh "${OUT_DIR}/Dorabora_${VERSION}_macos_"*.dmg
