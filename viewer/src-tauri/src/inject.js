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
})();
