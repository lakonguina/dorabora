# Chrome Web Store, Edge Add-ons & Firefox AMO Listing: Dorabora

> Last Updated: 2026-12-27

## Store Listing

**Extension Name**
Dorabora

**Short Description**
Block distracting websites, feeds, and apps with an enforced unlock wait timer.

**Detailed Description**
Dorabora helps you break distracting habits by blocking websites, infinite feeds, and apps behind a wait timer you set in advance.

Key features:
Block entire distracting websites, social feeds, adult websites, or specific pages in one click.
Remove YouTube Shorts, homepage recommendations, comments, Instagram Reels, and sensitive search toggles while keeping search and direct messages working normally.
Set a custom unlock wait time (from 5 minutes to several days) so impulsive attempts to loosen or remove a rule start a countdown instead of unlocking immediately.
Create multiple rule lists with independent schedules, daily time limits, and wait timers.
Optionally sign in to sync your lists across your computer and Android phone or import community lists.

How to use it:
1. Install the Dorabora desktop companion app from https://dorabora.cc so system-level protection and app blocking stay active.
2. Click the Dorabora toolbar icon to open your blocking dashboard.
3. Add distracting sites, feeds, or blocklists and choose your wait timer.

Privacy and open source:
Dorabora is 100% free, ad-free, and open-source under GPL-3.0. All blocking rules stay on your device by default; signing in for cross-device sync is completely optional, and user data is never sold or shared with advertisers.

Support and source code:
https://github.com/lakonguina/dorabora

**Category**
Productivity

**Single Purpose**
Blocks user-selected distracting websites and hides addictive page feeds behind a user-configured unlock wait timer.

**Primary Language**
English

## Build Artifacts

Run `./scripts/build-extension.sh` to generate all store-ready archives in `desktop/release/`:

| Store | Archive | Manifest notes |
|---|---|---|
| Chrome Web Store | `desktop/release/dorabora-chrome-web-store.zip` | MV3, `key` and `update_url` stripped |
| Microsoft Edge Add-ons | `desktop/release/dorabora-chrome-web-store.zip` | Same clean MV3 archive |
| Firefox Add-ons (AMO) | `desktop/release/dorabora-firefox-amo.zip` | MV3, `gecko.id = dorabora@dorabora.cc`, module background script |
| Self-hosted Linux Enterprise | `desktop/release/dorabora.crx` + `updates.xml` | Signed CRX3 for direct Linux force-install |

### Post-Publish 1-Line Policy Switch
Once approved on the Chrome Web Store, replace the self-hosted update URL in `desktop/chromium/policy/dorabora.json`, `desktop/packaging/windows/dorabora.iss`, and `scripts/build-macos-packages.sh` with:

```text
<CHROME_WEB_STORE_EXTENSION_ID>;https://clients2.google.com/service/update2/crx
```

And add the new Chrome Web Store ID to `allowed_origins` in the Native Messaging Host manifests so Windows and macOS Chrome/Brave/Edge force-install it automatically on personal devices.

## Graphics & Assets

| Asset | Dimensions | Status | Filename |
|---|---|---|---|
| Store Icon | 128x128 PNG | Ready | `desktop/chromium/icons/icon-128.png` |
| Screenshot 1 | 1280x800 PNG | Capture from Dorabora Blocking dashboard | |
| Screenshot 2 | 1280x800 PNG | Capture clean YouTube (Shorts/feed hidden) | |
| Small Promo Tile | 440x280 PNG | Optional | |

## Permissions Justification

| Permission | Type | Justification |
|---|---|---|
| `tabs` | permissions | Reads active tab URLs to enforce user-configured daily website time quotas, redirect blocked navigations to the Dorabora block screen, and switch back to the user's previous browser tab from the Dorabora dashboard. |
| `storage` | permissions | Stores active cosmetic feed-hiding rules locally so pages load cleanly before first paint, and caches session state such as the active local proxy port and last viewed tab. |
| `alarms` | permissions | Runs a periodic check every 15 seconds to enforce daily time quotas and synchronize matured wait timers from the local Dorabora desktop companion daemon. |
| `declarativeNetRequest` | permissions | Compiles the user's blocked websites and URL rules into fast browser-level redirect rules without inspecting page contents. |
| `nativeMessaging` | permissions | Communicates exclusively with the local `com.dorabora.daemon` companion process on the user's machine to read and update blocking rules, wait timers, and installed desktop apps. |
| `idle` | permissions | Pauses website quota and focus-time counting automatically when the user steps away from the computer or locks the screen. |
| `proxy` | permissions | Routes controlled domains (such as YouTube when only Shorts are hidden) through the local loopback proxy in `dorabora_daemon` so feed-filtered sites remain accessible inside the protected browser while staying blocked in unprotected apps. |
| `webNavigation` | permissions | Checks top-level navigations against dynamic user quotas and blocklists before a blocked page renders. |
| `browsingData` | permissions | Allows the user to clear site cookies/storage for a specific domain when explicitly clicking the reset option in Dorabora settings. |
| `<all_urls>` | host_permissions | Required so users can block any custom domain or URL they choose and hide feeds across user-selected websites via declarative network rules and cosmetic stylesheets. |

## Privacy & Data Use

**Does the extension collect user data?** Optional (only if the user explicitly signs in and enables sync).

| Data Type | Collected? | Transmitted Off-Device? | Purpose | Shared with Third Parties? |
|---|---|---|---|---|
| Personally identifiable info | Optional (email on sign-in) | Only when signed in | Account authentication for optional cross-device list sync | No |
| Health info | No | No | None | No |
| Financial info | No | No | None | No |
| Authentication info | Optional OAuth token | Stored locally in IndexedDB, exchanged with Firebase Auth only on sign-in | Keep optional sync signed in | No |
| Personal communications | No | No | None | No |
| Location | No | No | None | No |
| Web history | Optional (domain-level active focus duration only when user opts in to Activity Sync) | Only when user explicitly accepts terms and enables sync | Cross-device Activity overview | No |
| User activity | Optional (active domain/app focus seconds only when opted in) | Only when opted in | Cross-device Activity overview | No |
| Website content | No | No | None | No |

### Data Use Certification
- [x] Data is NOT sold to third parties
- [x] Data is NOT used for purposes unrelated to the extension's core functionality
- [x] Data is NOT used for creditworthiness or lending purposes

## Privacy Policy

**Privacy Policy URL**
https://dorabora.cc/privacy

## Developer Info

**Publisher Name**
Dorabora

**Contact Email**
laury.akonguina@icloud.com

**Support URL**
https://github.com/lakonguina/dorabora/issues

**Homepage URL**
https://dorabora.cc

## Version History

| Version | Date | Changes | Status |
|---|---|---|---|
| 0.9.7 | 2026-12-27 | Initial standalone managed MV3 extension for Chrome Web Store, Edge Add-ons, and Firefox AMO | Ready to submit |
