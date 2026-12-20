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
    if (window.__tailremoteShowLocalToast) {
      window.__tailremoteShowLocalToast('원격 파일 다운로드 중...');
    }
    setTimeout(() => {
      try {
        actionBtn.click();
      } catch (_) {}
    }, 10);
  }

  let localToastTimer = null;
  window.__tailremoteShowLocalToast = function (message) {
    if (!document.body || !message) return;
    let el = document.getElementById('__tailremoteLocalToast');
    if (!el) {
      el = document.createElement('div');
      el.id = '__tailremoteLocalToast';
      Object.assign(el.style, {
        position: 'fixed',
        left: '50%',
        bottom: '22px',
        transform: 'translateX(-50%)',
        padding: '9px 16px',
        borderRadius: '10px',
        background: 'rgba(15, 23, 42, 0.92)',
        color: '#e2e8f0',
        border: '1px solid rgba(56, 189, 248, 0.45)',
        font: '500 13px/1.4 system-ui, -apple-system, sans-serif',
        boxShadow: '0 8px 24px rgba(0,0,0,0.4)',
        zIndex: '2147483647',
        pointerEvents: 'none',
        transition: 'opacity 0.2s ease',
      });
      document.body.appendChild(el);
    }
    el.textContent = String(message);
    el.style.opacity = '1';
    if (localToastTimer) clearTimeout(localToastTimer);
    localToastTimer = setTimeout(() => {
      el.style.opacity = '0';
    }, 3000);
  };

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
