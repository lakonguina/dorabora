#!/bin/bash
# Post-installation script for the Dorabora Debian package.
# Installs the lightweight launcher, multi-browser Enterprise Policies & Native Messaging
# Host manifests, and registers + starts the privileged systemd enforcement daemon.

if type update-alternatives >/dev/null 2>&1; then
    if [ -L '/usr/bin/${executable}' -a -e '/usr/bin/${executable}' -a "`readlink '/usr/bin/${executable}'`" != '/etc/alternatives/${executable}' ]; then
        rm -f '/usr/bin/${executable}'
    fi
    update-alternatives --install '/usr/bin/${executable}' '${executable}' '/opt/${sanitizedProductName}/${executable}' 100 || ln -sf '/opt/${sanitizedProductName}/${executable}' '/usr/bin/${executable}'
else
    ln -sf '/opt/${sanitizedProductName}/${executable}' '/usr/bin/${executable}'
fi

if hash update-desktop-database 2>/dev/null; then
    update-desktop-database /usr/share/applications || true
fi

if [ -e /usr/bin/dorabora_daemon ]; then
  chmod 0755 /usr/bin/dorabora_daemon || true
fi
if [ -e /usr/bin/dorabora_nmh ]; then
  chmod 0755 /usr/bin/dorabora_nmh || true
fi

# Install Enterprise Policy (force-installs & locks Dorabora extension) and
# Native Messaging Host manifests across all installed Chromium-family browsers.
POLICY_SRC='/opt/${sanitizedProductName}/resources/chromium/policy/dorabora.json'
NMH_SRC='/opt/${sanitizedProductName}/resources/chromium/native-messaging/com.dorabora.daemon.json'
if [ -f "$POLICY_SRC" ]; then
  for pdir in \
    /etc/opt/chrome/policies/managed \
    /etc/chromium/policies/managed \
    /etc/brave/policies/managed \
    /etc/opt/edge/policies/managed \
    /etc/vivaldi/policies/managed; do
    mkdir -p "$pdir" || true
    cp -f "$POLICY_SRC" "$pdir/dorabora.json" || true
    chmod 0644 "$pdir/dorabora.json" || true
  done
fi
if [ -f "$NMH_SRC" ]; then
  for ndir in \
    /etc/opt/chrome/native-messaging-hosts \
    /etc/chromium/native-messaging-hosts \
    /etc/brave/native-messaging-hosts \
    /etc/opt/edge/native-messaging-hosts \
    /etc/vivaldi/native-messaging-hosts; do
    mkdir -p "$ndir" || true
    cp -f "$NMH_SRC" "$ndir/com.dorabora.daemon.json" || true
    chmod 0644 "$ndir/com.dorabora.daemon.json" || true
  done

  # Brave on Linux reads user-level NativeMessagingHosts under ~/.config/BraveSoftware/Brave-Browser/
  for home_dir in /home/*; do
    [ -d "$home_dir" ] || continue
    owner="$(stat -c '%u:%g' "$home_dir" 2>/dev/null || true)"
    for bdir in \
      "$home_dir/.config/BraveSoftware/Brave-Browser" \
      "$home_dir/.config/google-chrome" \
      "$home_dir/.config/chromium"; do
      if [ -d "$bdir" ]; then
        mkdir -p "$bdir/NativeMessagingHosts" || true
        cp -f "$NMH_SRC" "$bdir/NativeMessagingHosts/com.dorabora.daemon.json" || true
        chmod 0644 "$bdir/NativeMessagingHosts/com.dorabora.daemon.json" || true
        if [ -n "$owner" ]; then
          chown -R "$owner" "$bdir/NativeMessagingHosts" || true
        fi
      fi
    done
  done
fi

FF_POLICY_SRC='/opt/${sanitizedProductName}/resources/chromium/policy/firefox-policies.json'
FF_NMH_SRC='/opt/${sanitizedProductName}/resources/chromium/native-messaging/com.dorabora.daemon.firefox.json'
if [ -f "$FF_POLICY_SRC" ]; then
  mkdir -p /etc/firefox/policies || true
  cp -f "$FF_POLICY_SRC" /etc/firefox/policies/policies.json || true
  chmod 0644 /etc/firefox/policies/policies.json || true
fi
if [ -f "$FF_NMH_SRC" ]; then
  mkdir -p /usr/lib/mozilla/native-messaging-hosts || true
  cp -f "$FF_NMH_SRC" /usr/lib/mozilla/native-messaging-hosts/com.dorabora.daemon.json || true
  chmod 0644 /usr/lib/mozilla/native-messaging-hosts/com.dorabora.daemon.json || true
fi

if [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then
  systemctl daemon-reload || true
  systemctl enable dorabora-daemon.service || true
  systemctl restart dorabora-daemon.service || true
  systemctl enable --now dorabora-watchdog.timer || true
fi

exit 0
