const params = new URLSearchParams(window.location.search);
const rawUrl = params.get('url') || '';
const targetEl = document.getElementById('target');
if (targetEl && rawUrl) {
  targetEl.textContent = rawUrl;
  targetEl.hidden = false;
}

const openBtn = document.getElementById('open-app');
if (openBtn) {
  openBtn.addEventListener('click', () => {
    const ext = globalThis.browser ?? globalThis.chrome;
    ext?.runtime?.sendMessage?.({ type: 'open_desktop_app' }).catch?.(() => {});
  });
}
