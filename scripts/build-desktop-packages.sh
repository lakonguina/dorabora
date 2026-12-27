#!/usr/bin/env bash
# Builds lightweight Linux packages (.deb with systemd daemon/NMH/multi-browser Enterprise policy + portable .AppImage)
# without bundling Chromium (~5 MB instead of ~150 MB).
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
  "${OUT_DIR}/Dorabora_${VERSION}_amd64.deb" \
  "${OUT_DIR}/Dorabora_${VERSION}_amd64.AppImage" \
  "${OUT_DIR}/dorabora.crx" \
  "${OUT_DIR}/updates.xml"

TOOLS_DIR="${HOME}/.cache/dorabora/tools"
APPIMAGETOOL="${TOOLS_DIR}/appimagetool-x86_64.AppImage"

echo "==> Parallel build: Rust release binaries + Lit UI / MV3 extension + cached appimagetool..."
(
  cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" -p dorabora_daemon --bin dorabora_daemon --bin dorabora_nmh
  chmod 0755 "${ROOT_DIR}/target/release/dorabora_daemon" "${ROOT_DIR}/target/release/dorabora_nmh"
) &
PID_RUST=$!

(
  if [ ! -x "${APPIMAGETOOL}" ]; then
    echo "==> Downloading official appimagetool..."
    mkdir -p "${TOOLS_DIR}"
    curl -fL --retry 3 \
      "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage" \
      -o "${APPIMAGETOOL}"
    chmod 0755 "${APPIMAGETOOL}"
  fi
) &
PID_APPIMAGETOOL=$!

DORABORA_RELEASE_CRX_DIR="${OUT_DIR}" "${ROOT_DIR}/scripts/build-extension.sh"
wait "${PID_RUST}"
wait "${PID_APPIMAGETOOL}"

WORK_DIR="$(mktemp -d)"
cleanup() {
  rm -rf "${WORK_DIR}"
}
trap cleanup EXIT

populate_opt_dorabora() {
  local opt_dir="$1"
  mkdir -p "${opt_dir}/resources/chromium"
  cp -a "${ROOT_DIR}/desktop/extension" "${opt_dir}/resources/extension"
  rm -f "${opt_dir}/resources/extension/"*.test.mjs "${opt_dir}/resources/extension/floating_nav_content.js"
  cp -a "${ROOT_DIR}/desktop/chromium/policy" "${opt_dir}/resources/chromium/policy"
  cp -a "${ROOT_DIR}/desktop/chromium/native-messaging" "${opt_dir}/resources/chromium/native-messaging"
  cp -a "${ROOT_DIR}/desktop/packaging/gnome-focus-extension" "${opt_dir}/resources/gnome-focus-extension"
  chmod -R a+rX "${opt_dir}"

  cat > "${opt_dir}/dorabora" <<'LAUNCHER'
#!/usr/bin/env bash
set -euo pipefail

BLOCKING_URL="chrome-extension://oclcgaodkiogpemoldgomamcodpjjaap/ui/index.html#blocking"

for bin in \
  google-chrome \
  google-chrome-stable \
  brave-browser \
  microsoft-edge \
  microsoft-edge-stable \
  chromium \
  chromium-browser \
  vivaldi \
  vivaldi-stable; do
  if command -v "${bin}" >/dev/null 2>&1; then
    exec "${bin}" --app="${BLOCKING_URL}" "$@"
  fi
done

if command -v xdg-open >/dev/null 2>&1; then
  exec xdg-open "https://dorabora.cc/#platforms"
fi

echo "Dorabora requires Chrome, Brave, Edge, Chromium, or Vivaldi installed." >&2
exit 1
LAUNCHER
  chmod 0755 "${opt_dir}/dorabora"
}

write_desktop_entry() {
  local dest="$1"
  local exec_cmd="$2"
  cat > "${dest}" <<EOF
[Desktop Entry]
Name=Dorabora
GenericName=Distraction Blocker
Comment=System-level distraction blocker with enforced unlock wait timers
Exec=${exec_cmd}
Terminal=false
Type=Application
Icon=dorabora
StartupWMClass=dorabora
StartupNotify=true
Categories=Utility;Network;
Keywords=Focus;Blocker;Productivity;Dorabora;
EOF
  chmod 0644 "${dest}"
}

copy_hicolor_icons() {
  local icons_root="$1"
  for size in 48 128 256 512; do
    mkdir -p "${icons_root}/${size}x${size}/apps"
    cp -f "${ROOT_DIR}/desktop/chromium/icons/icon-${size}.png" \
      "${icons_root}/${size}x${size}/apps/dorabora.png"
  done
}

echo "==> Staging and compressing lightweight .deb and .AppImage in parallel..."
umask 022
DEB_ROOT="${WORK_DIR}/deb"
mkdir -p \
  "${DEB_ROOT}/DEBIAN" \
  "${DEB_ROOT}/opt/Dorabora" \
  "${DEB_ROOT}/usr/bin" \
  "${DEB_ROOT}/lib/systemd/system" \
  "${DEB_ROOT}/usr/share/applications"
chmod 0755 "${DEB_ROOT}" "${DEB_ROOT}/DEBIAN"

populate_opt_dorabora "${DEB_ROOT}/opt/Dorabora"
install -m 0755 "${ROOT_DIR}/target/release/dorabora_daemon" "${DEB_ROOT}/usr/bin/dorabora_daemon"
install -m 0755 "${ROOT_DIR}/target/release/dorabora_nmh" "${DEB_ROOT}/usr/bin/dorabora_nmh"
install -m 0644 "${ROOT_DIR}/desktop/packaging/dorabora-daemon.service" "${DEB_ROOT}/lib/systemd/system/dorabora-daemon.service"
install -m 0644 "${ROOT_DIR}/desktop/packaging/dorabora-watchdog.service" "${DEB_ROOT}/lib/systemd/system/dorabora-watchdog.service"
install -m 0644 "${ROOT_DIR}/desktop/packaging/dorabora-watchdog.timer" "${DEB_ROOT}/lib/systemd/system/dorabora-watchdog.timer"
write_desktop_entry "${DEB_ROOT}/usr/share/applications/dorabora.desktop" "/usr/bin/dorabora %U"
copy_hicolor_icons "${DEB_ROOT}/usr/share/icons/hicolor"

INSTALLED_KB="$(du -sk "${DEB_ROOT}" | awk '{print $1}')"
cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: dorabora
Version: ${VERSION}
Section: utils
Priority: optional
Architecture: amd64
Installed-Size: ${INSTALLED_KB}
Maintainer: lakonguina <laury.akonguina@icloud.com>
Homepage: https://dorabora.cc
Depends: ca-certificates, curl
Description: System-level distraction blocker and managed browser extension
 Dorabora locks distracting websites, infinite feeds, and addictive apps
 across your computer and phone with an enforced unlock wait timer.
EOF

sed \
  -e 's/${executable}/dorabora/g' \
  -e 's/${sanitizedProductName}/Dorabora/g' \
  "${ROOT_DIR}/desktop/packaging/postinst.sh" > "${DEB_ROOT}/DEBIAN/postinst"
chmod 0755 "${DEB_ROOT}/DEBIAN/postinst"
cp "${ROOT_DIR}/desktop/packaging/prerm.sh" "${DEB_ROOT}/DEBIAN/prerm"
chmod 0755 "${DEB_ROOT}/DEBIAN/prerm"

APPDIR="${WORK_DIR}/AppDir"
mkdir -p "${APPDIR}/opt" "${APPDIR}/usr/bin"
cp -al "${DEB_ROOT}/opt/Dorabora" "${APPDIR}/opt/Dorabora"
install -m 0755 "${ROOT_DIR}/target/release/dorabora_daemon" "${APPDIR}/usr/bin/dorabora_daemon"
install -m 0755 "${ROOT_DIR}/target/release/dorabora_nmh" "${APPDIR}/usr/bin/dorabora_nmh"
write_desktop_entry "${APPDIR}/dorabora.desktop" "dorabora %U"
copy_hicolor_icons "${APPDIR}/usr/share/icons/hicolor"
cp "${APPDIR}/usr/share/icons/hicolor/256x256/apps/dorabora.png" "${APPDIR}/dorabora.png"
ln -s "dorabora.png" "${APPDIR}/.DirIcon"

cat > "${APPDIR}/AppRun" <<'APPRUN'
#!/usr/bin/env bash
set -euo pipefail

APPDIR="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")" && pwd)"
export DORABORA_NMH_BIN="${APPDIR}/usr/bin/dorabora_nmh"

if [ ! -S "/run/dorabora/daemon.sock" ]; then
  RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp}"
  LOCAL_SOCK="${RUNTIME_DIR}/dorabora.sock"
  STATE_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/dorabora"
  mkdir -p "${STATE_DIR}"
  if [ ! -S "${LOCAL_SOCK}" ]; then
    DORABORA_SOCKET_PATH="${LOCAL_SOCK}" \
    DORABORA_STATE_PATH="${STATE_DIR}/state.json" \
      "${APPDIR}/usr/bin/dorabora_daemon" >/dev/null 2>&1 &
    for _ in $(seq 1 30); do
      [ -S "${LOCAL_SOCK}" ] && break
      sleep 0.1
    done
  fi
fi

exec "${APPDIR}/opt/Dorabora/dorabora" "$@"
APPRUN
chmod 0755 "${APPDIR}/AppRun"

dpkg-deb -Zxz -z1 --threads-max=0 --build --root-owner-group \
  "${DEB_ROOT}" "${OUT_DIR}/Dorabora_${VERSION}_amd64.deb" &
PID_DEB=$!

ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "${APPIMAGETOOL}" \
  "${APPDIR}" "${OUT_DIR}/Dorabora_${VERSION}_amd64.AppImage" >/dev/null &
PID_APPIMG=$!

wait "${PID_DEB}"
wait "${PID_APPIMG}"
chmod 0755 "${OUT_DIR}/Dorabora_${VERSION}_amd64.AppImage"

echo "Done. Lightweight packages written to ${OUT_DIR}:"
ls -lh "${OUT_DIR}/Dorabora_${VERSION}_amd64.deb" "${OUT_DIR}/Dorabora_${VERSION}_amd64.AppImage"
