<p align="center">
  <img src="docs/logo.svg" width="68" height="68" alt="Dorabora logo" />
</p>

<h1 align="center">Dorabora</h1>

<p align="center">
  <strong>Block distractions with no way to undo it on impulse.</strong><br />
  Lock any app, website, or feed in one click on Windows, macOS, Linux, and Android. Free, open-source, and impossible to bypass until your countdown runs out.
</p>

<p align="center">
  <a href="https://dorabora.cc"><strong>Install for free</strong></a> ·
  <a href="https://github.com/lakonguina/dorabora/releases/latest">Releases</a> ·
  <a href="https://dorabora.cc/uninstall">Uninstall guide</a> ·
  <a href="https://github.com/lakonguina/dorabora/issues">Feedback &amp; Issues</a>
</p>

<p align="center">
  <img src="docs/showcase.gif" width="900" alt="Dorabora blocking social feeds, video games, and adult sites across Windows, macOS, Linux, and Android" />
</p>

## Why Dorabora

**Standard blockers all share the same flaw.** Browser extensions, Digital Wellbeing, and parental controls all take **five seconds to turn off** the moment willpower drops. Dorabora **locks your rules into the operating system itself**, so **giving in at midnight stops being an option** and **your hours stay yours.**

- **1 click to block. Your wait time to unlock.** Set your rules while clear-headed. Loosening or removing an active rule always enforces the wait time you chose in advance, from 5 minutes to several days.
- **Impossible to force-stop or uninstall.** Device Owner mode on Android and native background protection on Windows, macOS, and Linux block force-stop, Safe Mode, and package deletion until your timer hits zero.
- **Cut the feed, keep the tool.** Hide YouTube Shorts, Instagram Reels, recommendation feeds, and 18+ settings while keeping search, tutorials, and direct messages working normally.
- **100% free and open-source.** No subscription, no paywall, and no ads. Blocking works out of the box with optional account sync across PC and phone, and every line of code is auditable on GitHub.

## Install

- **Android**: 1-click browser USB installer (activates Device Owner without wiping your photos, chats, contacts, or banking apps) or QR code setup at [dorabora.cc](https://dorabora.cc). Direct APK updates also work with **Obtainium** (`https://github.com/lakonguina/dorabora`).
- **Windows**: 1-click PowerShell setup (`irm https://dorabora.cc/install.ps1 | iex`) or `.exe` installer at [dorabora.cc](https://dorabora.cc).
- **macOS**: 1-click Terminal setup (`curl -fsSL https://dorabora.cc/install.sh | bash`) or Apple Silicon and Intel `.dmg` builds at [dorabora.cc](https://dorabora.cc).
- **Linux**: `.deb` and `.AppImage` installers at [dorabora.cc](https://dorabora.cc) or [GitHub Releases](https://github.com/lakonguina/dorabora/releases/latest).
- **Uninstall**: Public step-by-step removal guide at [dorabora.cc/uninstall](https://dorabora.cc/uninstall).

## Run locally

### Prerequisites

- Rust (`cargo`, `rustfmt`, `clippy`)
- Node.js 22+ and `pnpm` 10+
- For Android builds: JDK 17+, Android SDK and NDK, `cargo-ndk`, Rust targets `aarch64-linux-android` and `x86_64-linux-android`

### Rust core and shared UI tests

```bash
pnpm -C ui install
cargo test
./scripts/build-ui.sh
```

### Linux PC (local dev sandbox with 30s max unlock delay)

```bash
pnpm -C ui install
./scripts/dev-chromium.sh
```

Build `.deb` and `.AppImage` packages locally:

```bash
./scripts/build-desktop-packages.sh
```

### Android

```bash
pnpm -C ui install
./scripts/build-android-core.sh
./gradlew test assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

Enable Device Owner on a fresh test device (no accounts signed in):

```bash
adb shell dpm set-device-owner com.dorabora/.AdminReceiver
```

Remove Device Owner in local testing:

```bash
adb shell dpm remove-active-admin com.dorabora/.AdminReceiver
```
