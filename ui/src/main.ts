/**
 * @fileoverview Entry point for the unified Chrome Material 3 WebUI (`@dorabora/ui`).
 * Renders the UI immediately without blocking on observability SDK parsing, and lazy-loads
 * Sentry post-paint only when `VITE_SENTRY_DSN` is configured.
 */

import './theme/chrome.css';
import './components/dorabora-app.ts';

const sentryDsn = (
  (import.meta as unknown as {readonly env?: Record<string, string | undefined>})
    .env?.VITE_SENTRY_DSN ?? ''
).trim();
if (sentryDsn) {
  const isDevUi =
    (import.meta as unknown as {readonly env?: Record<string, unknown>}).env
      ?.DEV === true;
  const defer =
    typeof window.requestIdleCallback === 'function'
      ? window.requestIdleCallback.bind(window)
      : (cb: () => void) => window.setTimeout(cb, 120);
  defer(() => {
    void import('@sentry/browser')
      .then((Sentry) => {
        Sentry.init({
          dsn: sentryDsn,
          environment: isDevUi ? 'dev' : 'production',
          tracesSampleRate: isDevUi ? 1.0 : 0.1,
          beforeSend(event) {
            if (event.user) delete event.user.ip_address;
            return event;
          },
          ignoreErrors: [
            /Failed to fetch/i,
            /fetch failed/i,
            /NetworkError/i,
            /Load failed/i,
            /AbortError/i,
          ],
        });
      })
      .catch(() => {});
  });
}
