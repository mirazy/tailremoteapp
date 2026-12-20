(() => {
  if (window.__tailremoteBridgeInstalled) return;
  window.__tailremoteBridgeInstalled = true;

  const injectedHeld = new Map(); // code -> { key }

  function dispatchSyntheticKey(type, code, key, mods) {
    const stage = document.getElementById('stage');
    if (stage && type === 'keydown' && document.activeElement !== stage) {
      stage.focus({ preventScroll: true });
    }
    const target = stage || document.activeElement || window;
    const evt = new KeyboardEvent(type, {
      code,
      key,
      bubbles: true,
      cancelable: true,
      composed: true,
      ctrlKey: Boolean(mods.ctrl),
      altKey: Boolean(mods.alt),
      shiftKey: Boolean(mods.shift),
      metaKey: Boolean(mods.meta),
    });
    target.dispatchEvent(evt);
  }

  window.__tailremoteNativeEvent = function (evt) {
    if (!evt || !evt.kind) return;

    if (evt.kind === 'key') {
      if (evt.action === 'keydown') {
        injectedHeld.set(evt.code, { key: evt.key });
      } else {
        injectedHeld.delete(evt.code);
      }
      dispatchSyntheticKey(evt.action, evt.code, evt.key, evt);
      return;
    }

    if (evt.kind === 'release_all') {
      for (const [code, info] of injectedHeld.entries()) {
        dispatchSyntheticKey('keyup', code, info.key, {
          ctrl: false,
          alt: false,
          shift: false,
          meta: false,
        });
      }
      injectedHeld.clear();
    }
  };

  // Auto-trigger remote clipboard-file downloads so TailRemote Desktop can
  // immediately place the downloaded file on the local OS clipboard for Ctrl+V.
  const DOWNLOAD_LABELS = new Set([
    'download',
    '다운로드',
    'laden',
    'descargar',
    'télécharger',
    'ダウンロード',
    '下载',
    '下載',
    'baixar',
  ]);
  let lastAutoToastKey = '';
  let lastAutoToastAt = 0;

  function maybeAutoDownloadToast() {
    const toast = document.getElementById('transferToast');
    const actionBtn = document.getElementById('transferToastAction');
    if (!toast || !actionBtn) return;

    const toastVisible =
      !toast.hidden &&
      toast.classList.contains('visible') &&
      !toast.classList.contains('hidden') &&
      getComputedStyle(toast).display !== 'none';
    const actionVisible =
      !actionBtn.hidden &&
      !actionBtn.classList.contains('hidden') &&
      getComputedStyle(actionBtn).display !== 'none';
    if (!toastVisible || !actionVisible) {
      lastAutoToastKey = '';
      return;
    }

    const label = (actionBtn.textContent || '').trim().toLowerCase();
    if (!DOWNLOAD_LABELS.has(label)) return;

    const textEl = document.getElementById('transferToastText');
    const key = ((textEl && textEl.textContent) || '').trim() + '|' + label;
    const now = Date.now();
    if (key === lastAutoToastKey && now - lastAutoToastAt < 4000) return;

    lastAutoToastKey = key;
    lastAutoToastAt = now;
    setTimeout(() => {
      try {
        actionBtn.click();
      } catch (_) {}
    }, 50);
  }

  function installToastObserver() {
    if (!document.body) return;
    const observer = new MutationObserver(() => maybeAutoDownloadToast());
    observer.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ['class', 'style', 'hidden'],
      characterData: true,
    });
    maybeAutoDownloadToast();
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', installToastObserver, { once: true });
  } else {
    installToastObserver();
  }
})();
