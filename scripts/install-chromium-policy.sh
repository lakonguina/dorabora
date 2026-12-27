#!/usr/bin/env bash
set -euo pipefail

# Installs multi-browser Enterprise Managed Policy locking Dorabora against
# uninstall/disable (`ExtensionInstallForcelist`) on Linux.
# Usage:
#   sudo ./scripts/install-chromium-policy.sh        # local dev loopback CRX server
#   sudo ./scripts/install-chromium-policy.sh --prod # production HTTPS updates.xml

EXT_ID="oclcgaodkiogpemoldgomamcodpjjaap"
UPDATE_URL="http://127.0.0.1:43821/updates.xml"
if [ "${1:-}" = "--prod" ]; then
  UPDATE_URL="https://dorabora.cc/extension/updates.xml"
fi

if [ "$(id -u)" -ne 0 ]; then
  echo "Run with sudo: sudo $0 $*" >&2
  exit 1
fi

for dir in \
  /etc/opt/chrome/policies/managed \
  /etc/chromium/policies/managed \
  /etc/brave/policies/managed \
  /etc/opt/edge/policies/managed \
  /etc/vivaldi/policies/managed; do
  mkdir -p "${dir}"
  cat > "${dir}/dorabora.json" <<EOF
{
  "IncognitoModeAvailability": 1,
  "BrowserGuestModeEnabled": false,
  "BrowserAddPersonEnabled": false,
  "ExtensionInstallForcelist": [
    "${EXT_ID};${UPDATE_URL}"
  ]
}
EOF
  chmod 0644 "${dir}/dorabora.json"
  echo "Installed ${dir}/dorabora.json (${UPDATE_URL})"
done
