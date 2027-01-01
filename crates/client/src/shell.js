// Browser shell for compact touch play (mobile spec §1, §4, §7).
// Dumb DOM executor: holds no game state. Owns:
// - safe-area inset measurement from CSS `env(safe-area-inset-*)` (`--sat/--sar/--sab/--sal`),
// - layout detection inputs (`(pointer: coarse)`, CSS viewport size, `?layout=` override),
// - `window.__artificers_ui` wrapper for `cmd({layout: ...})` and `view().layout` / `safe_area`,
// - `#artificers-kb-bar` virtual keyboard proxy focused synchronously inside touch `pointerup`,
// - Web Share API (`navigator.share`) shim with clipboard fallback for room links.

let initialized = false;
let bridgeGlobal = '__artificers_ui';
let bridgeWrapped = false;
let onLayoutCmd = null;

let layoutOverride = null; // 'compact_touch' | 'desktop' | null (auto)
let safeAreaOverride = null; // { top, right, bottom, left } | null (DOM env)
let computedLayout = 'desktop';
let coarseMq = null;
let safeProbe = null;
let safeArea = { top: 0, right: 0, bottom: 0, left: 0 };
const ENV_RECHECK_MS = 250;
let envCheckSoon = true;
let lastMeasureMs = -Infinity;
let lastEnv = null;
let kbOpen = false;

function effectiveSafeArea() {
  return safeAreaOverride ? { ...safeAreaOverride } : { ...safeArea };
}

let targets = { inputs: [], share: null, winW: 0, winH: 0 };
let activeInputId = null;
let lastTouchOpenMs = -1000;
let keyboardVisit = 0;
let lastShareMs = -1000;

const queue = [];
const MAX_QUEUE = 64;

function pushEvent(ev) {
  // Coalesce consecutive `type` updates for the same input so long code bursts
  // (e.g. 200+ char P2P invite/answer codes) never overflow MAX_QUEUE and truncate.
  if (
    ev &&
    ev.kind === 'type' &&
    queue.length > 0 &&
    queue[queue.length - 1].kind === 'type' &&
    queue[queue.length - 1].id === ev.id
  ) {
    queue[queue.length - 1] = ev;
    return;
  }
  if (queue.length < MAX_QUEUE) queue.push(ev);
}

function clampInset(v) {
  const n = Number.parseFloat(v);
  if (!Number.isFinite(n) || n < 0) return 0;
  return Math.min(64, Math.round(n * 100) / 100);
}

function ensureSafeProbe() {
  if (safeProbe || !document.body) return;
  safeProbe = document.createElement('div');
  safeProbe.setAttribute('aria-hidden', 'true');
  safeProbe.style.cssText =
    'position:fixed;top:0;left:0;width:0;height:0;visibility:hidden;pointer-events:none;' +
    'padding:var(--sat,0px) var(--sar,0px) var(--sab,0px) var(--sal,0px);';
  document.body.appendChild(safeProbe);
}

function measureSafeArea() {
  ensureSafeProbe();
  if (!safeProbe) return safeArea;
  const cs = window.getComputedStyle(safeProbe);
  safeArea = {
    top: clampInset(cs.paddingTop),
    right: clampInset(cs.paddingRight),
    bottom: clampInset(cs.paddingBottom),
    left: clampInset(cs.paddingLeft),
  };
  return safeArea;
}

function parseQueryLayout() {
  try {
    const v = new URLSearchParams(window.location.search).get('layout');
    if (v === 'compact_touch' || v === 'desktop') return v;
  } catch {}
  return null;
}

function isCoarsePointer() {
  if (!coarseMq && typeof window.matchMedia === 'function') {
    coarseMq = window.matchMedia('(pointer: coarse)');
  }
  return !!(coarseMq && coarseMq.matches);
}

function detectLayoutNow() {
  if (layoutOverride === 'compact_touch' || layoutOverride === 'desktop') {
    return layoutOverride;
  }
  const vw = window.innerWidth || 0;
  const vh = window.innerHeight || 0;
  if (isCoarsePointer() && Math.min(vw, vh) <= 520) return 'compact_touch';
  if (vw > 0 && vh > 0 && vw <= 960 && vh <= 480) return 'compact_touch';
  return 'desktop';
}

function sanitiseSingleLine(s) {
  return String(s ?? '').replace(/[\r\n]/g, '');
}

function kbElements() {
  return {
    bar: document.getElementById('artificers-kb-bar'),
    label: document.getElementById('artificers-kb-label'),
    input: document.getElementById('artificers-kb-input'),
    paste: document.getElementById('artificers-kb-paste'),
    done: document.getElementById('artificers-kb-done'),
  };
}

function positionKbBar() {
  const { bar } = kbElements();
  if (!bar || bar.dataset.open !== '1') return;
  const vv = window.visualViewport;
  const top = vv ? Math.max(6, Math.round(vv.offsetTop + 6)) : 6;
  bar.style.top = `${top}px`;
}

function openKbBar(target) {
  const { bar, label, input, paste } = kbElements();
  if (!bar || !input) return;
  keyboardVisit++;
  activeInputId = target.id;
  if (label) label.textContent = target.label || '';
  input.value = sanitiseSingleLine(target.value || '');
  if (target.code) {
    input.setAttribute('autocapitalize', target.id === 'input.import.code' ? 'off' : 'characters');
  } else {
    input.setAttribute('autocapitalize', 'sentences');
  }
  input.setAttribute('autocorrect', 'off');
  input.setAttribute('autocomplete', 'off');
  input.setAttribute('spellcheck', 'false');
  input.setAttribute('enterkeyhint', 'done');
  if (paste) paste.hidden = !target.code;
  bar.dataset.open = '1';
  kbOpen = true;
  positionKbBar();
  // Synchronous focus inside the touch gesture so iOS Safari raises the virtual keyboard (§7.4).
  try {
    input.focus({ preventScroll: true });
  } catch {
    try { input.focus(); } catch {}
  }
  try {
    const end = input.value.length;
    input.setSelectionRange(end, end);
  } catch {}
  pushEvent({ kind: 'focus', id: target.id });
}

function closeKbBar(emitBlur) {
  const { bar, input } = kbElements();
  const closingId = activeInputId;
  const wasOpen = closingId !== null || (bar && bar.dataset.open === '1');
  if (emitBlur && closingId && input) {
    const clean = sanitiseSingleLine(input.value);
    if (clean !== input.value) input.value = clean;
    pushEvent({ kind: 'type', id: closingId, text: clean });
  }
  activeInputId = null;
  kbOpen = false;
  if (bar) delete bar.dataset.open;
  if (input && document.activeElement === input) {
    try { input.blur(); } catch {}
  }
  if (emitBlur && wasOpen) {
    pushEvent({ kind: 'blur' });
  }
}

function inShellOverlay(node) {
  if (!node || typeof node.closest !== 'function') return false;
  return !!(
    node.closest('#artificers-kb-bar') ||
    node.closest('#artificers-portrait-gate') ||
    node.closest('[data-qa="overlay.shell.gpu_debug"]')
  );
}

function canvasPoint(clientX, clientY) {
  const canvas = document.getElementById('artificers');
  if (!canvas) return { x: clientX, y: clientY };
  const r = canvas.getBoundingClientRect();
  let x = clientX - r.left;
  let y = clientY - r.top;
  if (targets.winW > 1 && targets.winH > 1 && r.width > 1 && r.height > 1) {
    x = (x * targets.winW) / r.width;
    y = (y * targets.winH) / r.height;
  }
  return { x, y };
}

function rectContains(r, x, y) {
  return r && x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
}

function invokeWebShare(code, url) {
  const fallbackCopy = () => {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
      navigator.clipboard.writeText(url).catch(() => {});
    }
  };
  if (typeof navigator.share === 'function') {
    lastShareMs = performance.now();
    try {
      const p = navigator.share({
        title: 'Artificers Duel',
        text: `Join room ${code}`,
        url,
      });
      if (p && typeof p.catch === 'function') {
        p.catch(() => fallbackCopy());
      }
      return true;
    } catch {
      fallbackCopy();
      return false;
    }
  }
  fallbackCopy();
  return false;
}

function handleTouchUp(clientX, clientY, targetNode) {
  if (inShellOverlay(targetNode)) return;
  const now = performance.now();
  if (now - lastTouchOpenMs < 80) return;
  const { x, y } = canvasPoint(clientX, clientY);
  // Check published TextInput rects (highest/last painted wins).
  for (let i = targets.inputs.length - 1; i >= 0; i--) {
    const inp = targets.inputs[i];
    if (rectContains(inp, x, y)) {
      lastTouchOpenMs = now;
      openKbBar(inp);
      return;
    }
  }
  // Check published room share button so `navigator.share` fires synchronously inside the gesture.
  if (targets.share && typeof navigator.share === 'function' && rectContains(targets.share, x, y)) {
    lastTouchOpenMs = now;
    invokeWebShare(targets.share.code, targets.share.url);
  }
}

function installKbBarListeners() {
  const { bar, input, paste, done } = kbElements();
  if (!bar || !input) return;

  // Keep DOM events inside `#artificers-kb-bar` from leaking to canvas/winit or CLIP's window
  // paste listener (mobile spec §7.4).
  for (const evName of [
    'keydown', 'keyup', 'keypress', 'paste',
    'pointerdown', 'pointermove', 'pointerup',
    'touchstart', 'touchmove', 'touchend',
    'mousedown', 'mouseup', 'click',
  ]) {
    bar.addEventListener(evName, (ev) => ev.stopPropagation());
  }

  input.addEventListener('input', () => {
    if (!activeInputId) return;
    const clean = sanitiseSingleLine(input.value);
    if (clean !== input.value) input.value = clean;
    pushEvent({ kind: 'type', id: activeInputId, text: clean });
  });

  input.addEventListener('keydown', (ev) => {
    if (!activeInputId) return;
    if (ev.repeat && (ev.key === 'Enter' || ev.key === 'Escape')) {
      ev.preventDefault();
      return;
    }
    if (ev.key === 'Enter') {
      ev.preventDefault();
      const id = activeInputId;
      const text = sanitiseSingleLine(input.value);
      pushEvent({ kind: 'type', id, text });
      pushEvent({ kind: 'key', key: 'Enter' });
      closeKbBar(false);
    } else if (ev.key === 'Escape') {
      ev.preventDefault();
      pushEvent({ kind: 'key', key: 'Escape' });
      closeKbBar(false);
    }
  });

  input.addEventListener('blur', () => {
    if (activeInputId !== null) {
      closeKbBar(true);
    }
  });

  // Activate `#artificers-kb-bar` buttons reliably on real touch taps (`touchend` / `pointerup`),
  // CDP `Input.synthesizeTapGesture`, and mouse `click`, without input `blur` racing ahead.
  const bindKbButton = (btn, action) => {
    if (!btn) return;
    let lastFireMs = -1000;
    let lastVisit = 0;
    const fire = (ev) => {
      if (ev) {
        if (ev.type === 'touchend') {
          const t = ev.changedTouches && ev.changedTouches[0];
          if (t) {
            const r = btn.getBoundingClientRect();
            const slop = 16;
            if (
              t.clientX < r.left - slop ||
              t.clientX > r.right + slop ||
              t.clientY < r.top - slop ||
              t.clientY > r.bottom + slop
            ) {
              return;
            }
          }
        }
        ev.preventDefault();
        ev.stopPropagation();
      }
      const now = performance.now();
      // A touch can emit touchend, pointerup and click. Suppress those
      // duplicates within one visit, never the next field's Done button.
      if (lastVisit === keyboardVisit && now - lastFireMs < 250) return;
      lastVisit = keyboardVisit;
      lastFireMs = now;
      action();
    };
    const keepFocus = (ev) => {
      ev.preventDefault();
      ev.stopPropagation();
    };
    btn.addEventListener('touchstart', keepFocus, { passive: false });
    btn.addEventListener('pointerdown', keepFocus);
    btn.addEventListener('mousedown', keepFocus);
    btn.addEventListener('touchend', fire, { passive: false });
    btn.addEventListener('pointerup', (ev) => {
      if (ev.pointerType === 'touch') fire(ev);
    });
    btn.addEventListener('click', fire);
  };

  bindKbButton(paste, () => {
    if (!activeInputId) return;
    const id = activeInputId;
    if (!navigator.clipboard || typeof navigator.clipboard.readText !== 'function') {
      pushEvent({ kind: 'clipboard_failed' });
      return;
    }
    navigator.clipboard.readText().then(
      (raw) => {
        const text = sanitiseSingleLine(String(raw ?? '').trim());
        if (!text) {
          pushEvent({ kind: 'clipboard_failed' });
          return;
        }
        if (activeInputId === id) {
          input.value = text;
          try { input.focus(); } catch {}
        }
        pushEvent({ kind: 'type', id, text });
      },
      () => pushEvent({ kind: 'clipboard_failed' }),
    );
  });

  bindKbButton(done, () => closeKbBar(true));
}

function wrapBridge() {
  if (bridgeWrapped) return true;
  const b = window[bridgeGlobal];
  if (!b || typeof b.cmd !== 'function' || typeof b.view !== 'function') return false;
  bridgeWrapped = true;

  const origCmd = b.cmd.bind(b);
  const origView = b.view.bind(b);

  b.view = () => {
    const res = origView();
    if (res && typeof res === 'object') {
      res.layout = computedLayout;
      res.safe_area = effectiveSafeArea();
    }
    return res;
  };

  b.cmd = (x) => {
    if (x && typeof x === 'object' && Object.prototype.hasOwnProperty.call(x, 'safe_area')) {
      const val = x.safe_area;
      if (val === null) {
        safeAreaOverride = null;
      } else if (val && typeof val === 'object') {
        safeAreaOverride = {
          top: clampInset(val.top ?? 0),
          right: clampInset(val.right ?? 0),
          bottom: clampInset(val.bottom ?? 0),
          left: clampInset(val.left ?? 0),
        };
      }
      envCheckSoon = true;
      const next = { ...x, safe_area: effectiveSafeArea() };
      return origCmd(next);
    }
    if (x && typeof x === 'object' && Object.prototype.hasOwnProperty.call(x, 'layout')) {
      const val = x.layout;
      if (val !== 'compact_touch' && val !== 'desktop' && val !== null) {
        return { error: `unknown layout ${JSON.stringify(val)}` };
      }
      layoutOverride = val;
      computedLayout = detectLayoutNow();
      envCheckSoon = true;
      if (onLayoutCmd) onLayoutCmd(computedLayout);
      const rest = { ...x };
      delete rest.layout;
      if (Object.keys(rest).length === 0) {
        return true;
      }
      const out = origCmd(rest);
      if (onLayoutCmd) onLayoutCmd(computedLayout);
      return out;
    }
    const out = origCmd(x);
    if (x && typeof x === 'object' && (Object.prototype.hasOwnProperty.call(x, 'reset') || Object.prototype.hasOwnProperty.call(x, 'reload'))) {
      const rl = x.reset && typeof x.reset === 'object' ? x.reset.layout : null;
      if (rl === 'compact_touch' || rl === 'desktop') {
        layoutOverride = rl;
        computedLayout = rl;
      } else {
        computedLayout = detectLayoutNow();
      }
      envCheckSoon = true;
      if (onLayoutCmd) onLayoutCmd(computedLayout);
    }
    return out;
  };

  return true;
}

// A recipe travels only in the fragment. Read at boot or on a same-page
// paste. The UI validates each ingredient against the local catalog before
// exposing a practice cast. The DOM never renders the untrusted input.
function takeSpellFragment() {
  const fragment = window.location.hash;
  if (!fragment.startsWith('#spell=')) return;
  // Leave other invite handlers alone. Never pass an oversized value
  // through the DOM queue or allocate a second copy in WebAssembly.
  // Match the spell-link decoder and the Rust event queue.
  const bounded = fragment.length <= 4096;
  if (bounded && fragment.includes('&')) return;
  try {
    const url = new URL(window.location.href);
    url.hash = '';
    window.history.replaceState(window.history.state, '', url.href);
    if (['room', 'p2p', 'party', 'p'].some(k => url.searchParams.has(k))) return;
  } catch {
    // If the browser cannot scrub the fragment, leave the game as it was.
    return;
  }
  pushEvent({ kind: 'try_spell', fragment: bounded ? fragment : '' });
}

export function shell_init(globalName, layoutCb) {
  if (initialized) return;
  initialized = true;
  takeSpellFragment();
  window.addEventListener('hashchange', takeSpellFragment);
  bridgeGlobal = globalName || '__artificers_ui';
  onLayoutCmd = layoutCb;
  layoutOverride = parseQueryLayout();
  computedLayout = detectLayoutNow();
  envCheckSoon = true;
  lastMeasureMs = -Infinity;
  lastEnv = null;

  const markEnvSoon = () => {
    positionKbBar();
    envCheckSoon = true;
  };
  window.addEventListener('resize', markEnvSoon);
  window.addEventListener('orientationchange', markEnvSoon);
  window.addEventListener('pageshow', markEnvSoon);
  document.addEventListener('fullscreenchange', markEnvSoon);
  document.addEventListener('webkitfullscreenchange', markEnvSoon);
  if (window.visualViewport) {
    window.visualViewport.addEventListener('resize', markEnvSoon);
    window.visualViewport.addEventListener('scroll', positionKbBar);
  }
  if (typeof window.matchMedia === 'function') {
    coarseMq = window.matchMedia('(pointer: coarse)');
    if (typeof coarseMq.addEventListener === 'function') {
      coarseMq.addEventListener('change', markEnvSoon);
    }
  }

  // Capture-phase touch `pointerup` (+ `touchend` fallback) hit-tests published input rects and
  // focuses `#artificers-kb-input` synchronously inside the user gesture (mobile spec §7.4).
  window.addEventListener(
    'pointerup',
    (ev) => {
      if (ev.pointerType === 'touch') {
        handleTouchUp(ev.clientX, ev.clientY, ev.target);
      }
    },
    { capture: true },
  );
  window.addEventListener(
    'touchend',
    (ev) => {
      const t = ev.changedTouches && ev.changedTouches[0];
      if (t) {
        handleTouchUp(t.clientX, t.clientY, ev.target);
      }
    },
    { capture: true },
  );

  // Prevent browser Tab focus traversal away from the game canvas so Tab is cleanly bindable
  // (seats-and-keys-spec §2.2), while leaving DOM overlays (`#artificers-kb-bar`) untouched.
  window.addEventListener('keydown', (ev) => {
    if (ev.code === 'Tab' && !inShellOverlay(ev.target)) {
      ev.preventDefault();
    }
  });

  // Release held touch controls and cancel slingshot when tab blurs or hides (§7.1).
  // Mark env for re-check when the tab returns to visible.
  window.addEventListener('blur', () => pushEvent({ kind: 'window_blur' }));
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'visible') {
      pushEvent({ kind: 'window_blur' });
    } else {
      markEnvSoon();
    }
  });

  installKbBarListeners();
  wrapBridge();
}

export function shell_try_wrap_bridge() {
  return wrapBridge();
}

export function shell_env_dirty() {
  return envCheckSoon || performance.now() - lastMeasureMs >= ENV_RECHECK_MS;
}

export function shell_env_json() {
  envCheckSoon = false;
  lastMeasureMs = performance.now();
  measureSafeArea();
  const sa = effectiveSafeArea();
  const next = {
    coarse: isCoarsePointer(),
    vw: window.innerWidth || 0,
    vh: window.innerHeight || 0,
    layout_override: layoutOverride,
    safe_area: sa,
  };
  if (
    lastEnv !== null &&
    lastEnv.coarse === next.coarse &&
    lastEnv.vw === next.vw &&
    lastEnv.vh === next.vh &&
    lastEnv.layout_override === next.layout_override &&
    lastEnv.safe_area.top === sa.top &&
    lastEnv.safe_area.right === sa.right &&
    lastEnv.safe_area.bottom === sa.bottom &&
    lastEnv.safe_area.left === sa.left
  ) {
    return '';
  }
  lastEnv = next;
  return JSON.stringify({
    ...next,
    kb_open: kbOpen,
  });
}

export function shell_set_computed_layout(layout) {
  computedLayout = layout;
}

export function shell_publish_targets(json) {
  try {
    const parsed = JSON.parse(json);
    targets = {
      inputs: Array.isArray(parsed.inputs) ? parsed.inputs : [],
      share: parsed.share || null,
      winW: Number(parsed.win_w) || 0,
      winH: Number(parsed.win_h) || 0,
    };
  } catch {}
}

export function shell_close_kb_bar() {
  closeKbBar(false);
}

export function shell_kb_open() {
  return kbOpen;
}

export function shell_drain_events() {
  if (queue.length === 0) return '[]';
  const out = queue.splice(0, queue.length);
  return JSON.stringify(out);
}

export function shell_share_room_link(code, url) {
  // Skip duplicate share if `pointerup` already opened the native share sheet synchronously.
  if (performance.now() - lastShareMs < 350) return;
  invokeWebShare(code, url);
}
