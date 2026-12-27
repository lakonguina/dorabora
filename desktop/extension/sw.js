/**
 * Dorabora Pure Enforcement Manifest V3 Service Worker.
 *
 * Zero UI, zero New Tab override, zero browser theme, zero injected bars.
 * Responsibilities:
 * - Sync blocking rules, feed filters, and exempt loopback proxy from `dorabora_daemon`.
 * - Enforce active-tab URL blocks and daily time quotas.
 * - Open the dedicated Dorabora desktop app whenever the user clicks the extension icon.
 */

import {
  enforceTabUrlCheck,
  sampleTelemetryAndQuotaTick,
  syncAllFromDaemon,
} from './blocking_dnr.js';
import { sendDaemonRpc } from './daemon_rpc.js';

const TICK_ALARM = 'dorabora_tick_alarm';

async function bootstrap() {
  await chrome.alarms.create(TICK_ALARM, { periodInMinutes: 0.25 });
  await syncAllFromDaemon(true);
}

async function openDesktopApp() {
  await sendDaemonRpc({ nmh_op: 'nmh_open_desktop_app' });
}

chrome.runtime.onInstalled.addListener(async () => {
  await bootstrap();
});

chrome.runtime.onStartup.addListener(async () => {
  await bootstrap();
});

chrome.alarms.onAlarm.addListener(async (alarm) => {
  if (alarm.name === TICK_ALARM) {
    await sampleTelemetryAndQuotaTick();
    await syncAllFromDaemon(false);
  }
});

chrome.action.onClicked.addListener(async () => {
  await openDesktopApp();
});

chrome.webNavigation.onBeforeNavigate.addListener(async (details) => {
  if (details.frameId !== 0) return;
  await enforceTabUrlCheck(details.tabId, details.url);
});

chrome.tabs.onUpdated.addListener(async (tabId, changeInfo) => {
  if (changeInfo.url) {
    await enforceTabUrlCheck(tabId, changeInfo.url);
  }
});

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
  (async () => {
    if (!message || typeof message !== 'object' || sender?.id !== chrome.runtime.id) {
      sendResponse({ ok: false });
      return;
    }
    const blockedPrefix = chrome.runtime.getURL('blocked.html');
    if (
      message.type === 'open_desktop_app' &&
      typeof sender.url === 'string' &&
      sender.url.startsWith(blockedPrefix)
    ) {
      await openDesktopApp();
      sendResponse({ ok: true });
      return;
    }
    sendResponse({ ok: false });
  })();
  return true;
});
