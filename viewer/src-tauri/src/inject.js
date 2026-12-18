(() => {
  if (window.__tailremoteBridgeInstalled) return;
  window.__tailremoteBridgeInstalled = true;

  const injectedHeld = new Map(); // code -> { key }
  let badgeEl = null;
  let badgeTimer = null;

  function ensureBadge() {
    if (badgeEl || !document.body) return badgeEl;
    badgeEl = document.createElement('div');
    badgeEl.id = 'tailremote-capture-badge';
    badgeEl.style.cssText = [
      'position:fixed',
      'top:12px',
      'right:12px',
      'z-index:2147483647',
      'padding:6px 12px',
      'border-radius:999px',
      'font:600 12px/1.2 -apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif',
      'color:#fff',
      'background:rgba(15,23,42,0.82)',
      'border:1px solid rgba(255,255,255,0.16)',
      'backdrop-filter:blur(8px)',
      'pointer-events:none',
      'opacity:0',
      'transition:opacity 0.25s ease',
      'box-shadow:0 4px 16px rgba(0,0,0,0.35)',
    ].join(';');
    document.body.appendChild(badgeEl);
    return badgeEl;
  }

  function showToast(text, accent) {
    const el = ensureBadge();
    if (!el) return;
    el.textContent = text;
    el.style.borderColor = accent;
    el.style.opacity = '1';
    clearTimeout(badgeTimer);
    badgeTimer = setTimeout(() => {
      if (el) el.style.opacity = '0';
    }, 2400);
  }

  function dispatchSyntheticKey(type, code, key, mods) {
    const target = document.getElementById('stage') || document.activeElement || window;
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
      return;
    }

    if (evt.kind === 'capture_changed') {
      if (evt.enabled) {
        showToast('🔒 키 캡처 ON (Win/Super/Alt+Tab) · 해제: Right Ctrl ×2', '#22c55e');
      } else {
        showToast('🔓 키 캡처 OFF · 로컬 OS 입력 모드', '#f59e0b');
      }
    }
  };

  window.addEventListener('DOMContentLoaded', () => {
    showToast('🔒 TailRemote 네이티브 키 캡처 준비됨 (Right Ctrl ×2 토글)', '#38bdf8');
  });
})();
