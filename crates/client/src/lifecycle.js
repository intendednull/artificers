// Page lifecycle & perf DOM executor (Fable mobile ruling §7.3, §7.6).
// Dumb executor: holds NO game state. Rust drives `wantWakeLock`, `overlayMode`, and perf numbers.
//
// - `webglcontextlost` on `#artificers`: shows `data-qa="overlay.shell.context_lost"` with one
//   reload button (`location.reload()`); CLIP's `artificers.seat.v1` rejoins relay rooms.
// - `visibilitychange -> visible`:
//   - If the WebGL context is already lost, auto-reloads in safe screens at most once per two minutes (`sessionStorage`).
//   - Re-requests screen wake lock when active.
//   - Notifies Rust so relay `net::Session` retries at once with backoff reset.
// - A visible tab can also regain network access without any change in visibility.
// - Screen wake lock (`navigator.wakeLock.request('screen')`): feature-detected, silent failure.
// - `?perf=1` / F9 playtest perf inspector (`data-qa="overlay.shell.perf"`, Copy / Save report)
//   + `window.__artificers_perf`, `window.__artificers_perf_report()` and
//   `window.__artificers_lifecycle` read-only telemetry.

const CTX_RELOAD_KEY = 'artificers.ctx_reload_at.v1';
const CTX_RELOAD_COOLDOWN_MS = 120_000;
const RESTORE_WINDOW_MS = 10_000;
let recoverable = false;
let waitingUntil = 0;
let reloading = false;
const QUALITY_KEY = 'artificers.quality.v1';

// Overlay mode pushed by Rust: 0 = menu/idle, 1 = relay room/match (auto-rejoin), 2 = local/P2P match.
// 3 = a stored seat that the relay hasn't confirmed yet.
let overlayMode = 0;
// Until when the relay lets this page back into its match (`Date.now()`). No limit but in a Live Trial.
let rejoinUntil = Infinity;
// A reload, the download of the game and the way back into the room take about this long.
const REJOIN_TAKES_MS = 15_000;
let wantWakeLock = false;
let wakeLockSentinel = null;
let wakeLockPending = false;
let contextLost = false;
let contextLostCount = 0;
let installed = false;
let overlayEl = null;
let copyTimer = null;
let perfEl = null;
let perfTextEl = null;
let perfNoteEl = null;
const PI_NOTE = 'F9 hides · report stays on this device until you copy or save it';
let gpuDebugEl = null;
let gpuDebugPre = null;
let gpuDebugCollapsed = false;
let lastGpuDebugText = '';
let cachedGlInfo = null;
let ownsSeatFn = null;
let onVisibleFn = null;
let onContextLostFn = null;
let onCopyFn = null;

const dbg = {
  context_lost: false,
  context_lost_count: 0,
  wake_lock_wanted: false,
  wake_lock_active: false,
  overlay_mode: 0,
  auto_reloads: 0,
  p2p_compact_warning:
    'P2P (Advanced): switching apps on mobile can pause the host connection. Use Relay rooms for phone play.',
};

// Decide before the renderer stops. A saved seat alone is insufficient:
// the player could be editing a book over a relay lobby.
function safeToReload() {
  try {
    // Feedback is a native dialog outside the game's modal stack.
    if (document.getElementById('artificers-loading') || document.querySelector('dialog[open]')) {
      return false;
    }
    const {active_screen: screen, open_modals: modals} = window.__artificers_ui.snapshot();
    if (screen === 'screen.title') {
      if (overlayMode !== 0 || modals.length) return false;
      // A reload would adopt another tab's seat, including after a replacement.
      try {
        return window.localStorage.getItem('artificers.seat.v1') === null;
      } catch {
        return true; // Storage is unavailable to the boot-time rejoin too.
      }
    }
    if (!ownsSeatFn?.()) return false;
    return (overlayMode === 1 || overlayMode === 3) && (screen === 'screen.match_hud' || screen === 'screen.lobby_room');
  } catch {
    return false;
  }
}

// Both the foreground and restored events may fire. Reserve the retry
// across documents before navigating, including in private browsing.
function retryAllowed(reserve) {
  try {
    const storage = window.sessionStorage;
    const now = Date.now();
    const raw = storage.getItem(CTX_RELOAD_KEY);
    if (raw !== null) {
      const previous = Number(raw);
      if (!Number.isFinite(previous) || now - previous < CTX_RELOAD_COOLDOWN_MS) return false;
    }
    if (!reserve) return true;
    storage.setItem(CTX_RELOAD_KEY, String(now));
    return storage.getItem(CTX_RELOAD_KEY) === String(now);
  } catch {
    return false;
  }
}

function recover() {
  if (!recoverable || reloading || document.visibilityState !== 'visible') return;
  recoverable = false;
  waitingUntil = 0;
  if (!safeToReload() || !retryAllowed(true)) {
    syncOverlayCopy();
    return;
  }
  dbg.auto_reloads += 1;
  reloading = true;
  window.location.reload();
}

function ensureOverlay() {
  if (overlayEl) return overlayEl;
  const el = document.createElement('div');
  el.setAttribute('data-qa', 'overlay.shell.context_lost');
  el.setAttribute('role', 'dialog');
  el.setAttribute('aria-modal', 'true');
  el.style.cssText = [
    'position:fixed',
    'inset:0',
    'z-index:9998',
    'display:none',
    'align-items:center',
    'justify-content:center',
    'padding:16px',
    'background:rgba(18,17,20,0.94)',
    'font-family:"Pixelify Sans",system-ui,-apple-system,Segoe UI,sans-serif',
    'color:#EAE3D2',
    'box-sizing:border-box',
  ].join(';');

  const card = document.createElement('div');
  card.style.cssText = [
    'width:min(380px,calc(100vw - 32px))',
    'max-height:100%',
    'overflow:auto',
    'background:#1D1B20',
    'border:2px solid #C89B54',
    'box-shadow:0 0 0 1px #3B3640 inset,0 14px 40px rgba(0,0,0,0.75)',
    'padding:22px 24px',
    'text-align:center',
    'box-sizing:border-box',
  ].join(';');

  const sigil = document.createElement('div');
  sigil.style.cssText = 'margin:0 auto 10px;width:28px;height:28px;display:flex;align-items:center;justify-content:center;';
  sigil.innerHTML =
    '<svg viewBox="0 0 28 28" width="28" height="28" aria-hidden="true">' +
    '<polygon points="14,2 26,14 14,26 2,14" fill="none" stroke="#C89B54" stroke-width="2"/>' +
    '<polygon points="14,7 21,14 14,21 7,14" fill="#28252C" stroke="#E8C27A" stroke-width="1.2"/>' +
    '<circle cx="14" cy="14" r="2.2" fill="#44D7D0"/>' +
    '</svg>';

  const title = document.createElement('div');
  title.className = 'ar-ctx-title';
  title.textContent = 'The Picture Went Dark';
  title.style.cssText = 'font-size:20px;font-weight:700;letter-spacing:0.03em;color:#EAE3D2;margin-bottom:8px;';

  const badge = document.createElement('div');
  badge.className = 'ar-ctx-badge';
  badge.style.cssText = [
    'display:none',
    'margin:0 auto 10px',
    'padding:3px 9px',
    'font-size:11px',
    'font-weight:700',
    'letter-spacing:0.08em',
    'color:#44D7D0',
    'background:#152529',
    'border:1px solid #2A5B63',
    'width:fit-content',
  ].join(';');
  badge.textContent = 'YOUR SEAT IS SAVED';

  const body = document.createElement('div');
  body.className = 'ar-ctx-body';
  body.style.cssText = 'font-size:14px;line-height:1.45;color:#9E9589;margin-bottom:14px;';

  const warn = document.createElement('div');
  warn.className = 'ar-ctx-warn';
  warn.style.cssText = [
    'display:none',
    'margin:0 0 16px',
    'padding:9px 12px',
    'font-size:13px',
    'line-height:1.4',
    'color:#F0A643',
    'background:#261D12',
    'border:1px solid #C89B54',
  ].join(';');
  warn.textContent = 'There is no way back into this match. Reloading ends it for you.';

  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'ar-ctx-btn';
  btn.setAttribute('data-qa', 'btn.shell.context_lost.reload');
  btn.textContent = 'Reload';
  btn.style.cssText = [
    'min-width:184px',
    'min-height:48px',
    'padding:10px 24px',
    'background:#261F15',
    'color:#EAE3D2',
    'border:2px solid #C89B54',
    'font-family:inherit',
    'font-size:15px',
    'font-weight:700',
    'letter-spacing:0.04em',
    'cursor:pointer',
    'touch-action:manipulation',
  ].join(';');
  btn.addEventListener('mouseenter', () => {
    btn.style.borderColor = '#E8C27A';
    btn.style.background = '#33291B';
  });
  btn.addEventListener('mouseleave', () => {
    btn.style.borderColor = '#C89B54';
    btn.style.background = '#261F15';
  });
  btn.addEventListener('click', () => {
    if (reloading) return;
    reloading = true;
    window.location.reload();
  });

  card.appendChild(sigil);
  card.appendChild(title);
  card.appendChild(badge);
  card.appendChild(body);
  card.appendChild(warn);
  card.appendChild(btn);
  el.appendChild(card);
  document.body.appendChild(el);
  overlayEl = el;
  syncOverlayCopy();
  return el;
}

// What a reload does now: while the dialog stands there, another tab can take the seat or forget it.
function modeNow() {
  if (overlayMode === 3) return 0; // The room hasn't answered: nothing to promise.
  if (overlayMode !== 1) return overlayMode;
  try {
    if (ownsSeatFn?.()) return 1;
    return window.__artificers_ui.snapshot().active_screen === 'screen.match_hud' ? 2 : 0;
  } catch {
    return 2; // Nobody can tell: promise nothing.
  }
}

function syncOverlayCopy() {
  if (!overlayEl) return;
  const mode = modeNow();
  const badge = overlayEl.querySelector('.ar-ctx-badge');
  const body = overlayEl.querySelector('.ar-ctx-body');
  const warn = overlayEl.querySelector('.ar-ctx-warn');
  const btn = overlayEl.querySelector('.ar-ctx-btn');
  const restoring = waitingUntil > Date.now();
  const left = rejoinUntil - Date.now();
  const late = mode === 1 && left <= 0;
  const close = mode === 1 && !late && left <= REJOIN_TAKES_MS;
  const sure = mode === 1 && !late && !close;
  badge.style.display = sure ? 'block' : 'none';
  warn.style.display = mode === 2 ? 'block' : 'none';
  btn.textContent = late ? 'Back to the Lab' : mode === 1 ? 'Reload & Rejoin' : 'Reload';
  const what = restoring ? 'Restoring the picture…' : 'Your browser lost the picture.';
  let then;
  if (late) then = 'This trial is past its third minute, too late to rejoin. You’ll return to the Lab.';
  else if (close) then = 'A Live Trial lets you back in for three minutes only. This will be close!';
  else if (sure) then = restoring ? 'You’ll rejoin by yourself.' : 'Reload to jump straight back in.';
  else then = restoring || mode === 2 ? '' : 'Reload to carry on.';
  body.textContent = then ? `${what} ${then}` : what;
  // The words change with the clock, also while the dialog just stands there.
  clearTimeout(copyTimer);
  const next = late || mode !== 1 ? Infinity : close ? left : left - REJOIN_TAKES_MS;
  if (overlayEl.style.display !== 'none' && next < 3_600_000) copyTimer = setTimeout(syncOverlayCopy, next + 50);
}

function showContextLostOverlay() {
  const el = ensureOverlay();
  el.style.display = 'flex';
  syncOverlayCopy();
}

function ensurePerfEl() {
  if (perfEl) return perfEl;
  const el = document.createElement('div');
  el.setAttribute('data-qa', 'overlay.shell.perf');
  el.style.cssText = [
    'position:fixed',
    'top:56px',
    'right:10px',
    'z-index:9500',
    'pointer-events:none',
    'background:rgba(18,17,20,0.88)',
    'border:1px solid #C89B54',
    'box-shadow:0 0 0 1px #3B3640 inset,0 4px 12px rgba(0,0,0,0.6)',
    'padding:6px 10px',
    'color:#EAE3D2',
    'font:600 11px/1.4 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace',
    'font-variant-numeric:tabular-nums',
    'white-space:pre',
    'user-select:none',
  ].join(';');
  perfTextEl = document.createElement('div');
  perfTextEl.setAttribute('data-qa', 'overlay.shell.perf.text');
  perfTextEl.textContent = 'PERF  warming up…';
  el.appendChild(perfTextEl);
  const row = document.createElement('div');
  row.style.cssText = 'display:flex;gap:6px;margin-top:6px;pointer-events:auto';
  for (const [label, qa, fn] of [
    ['Copy report', 'btn.shell.perf.copy', piCopy],
    ['Save report', 'btn.shell.perf.save', piSave],
  ]) {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = label;
    b.setAttribute('data-qa', qa);
    b.style.cssText =
      'font:600 11px ui-monospace,monospace;color:#EAE3D2;background:#2A2530;border:1px solid #C89B54;padding:3px 8px;cursor:pointer';
    stopButtonEvents(b);
    b.addEventListener('click', (ev) => {
      ev.preventDefault();
      fn();
    });
    row.appendChild(b);
  }
  el.appendChild(row);
  perfNoteEl = document.createElement('div');
  perfNoteEl.style.cssText = 'margin-top:4px;font-weight:400;font-size:10px;color:#A89F90;white-space:normal;max-width:300px';
  perfNoteEl.textContent = PI_NOTE;
  el.appendChild(perfNoteEl);
  document.body.appendChild(el);
  perfEl = el;
  return el;
}

function ensureConsoleCapture() {
  if (Array.isArray(window.__artificers_gpu_logs)) return window.__artificers_gpu_logs;
  const MAX = 20;
  const logs = (window.__artificers_gpu_logs = []);
  const fmt = (args) => {
    const out = [];
    for (let i = 0; i < args.length; i++) {
      const a = args[i];
      if (typeof a === 'string') out.push(a);
      else if (a instanceof Error) out.push(a.stack || a.message || String(a));
      else {
        try {
          out.push(JSON.stringify(a));
        } catch {
          out.push(String(a));
        }
      }
    }
    const s = out.join(' ').replace(/\s+/g, ' ').trim();
    return s.length > 400 ? `${s.slice(0, 397)}...` : s;
  };
  const push = (tag, args) => {
    logs.push(`${tag} ${fmt(args)}`);
    if (logs.length > MAX) logs.splice(0, logs.length - MAX);
  };
  const origErr = console.error;
  const origWarn = console.warn;
  console.error = function (...args) {
    try {
      push('[ERR]', args);
    } catch {}
    return origErr.apply(console, args);
  };
  console.warn = function (...args) {
    try {
      push('[WRN]', args);
    } catch {}
    return origWarn.apply(console, args);
  };
  return logs;
}

function safeGlParam(gl, pname) {
  try {
    const v = gl.getParameter(pname);
    return v == null ? 'null' : String(v);
  } catch (e) {
    return `err:${e && e.message ? e.message : String(e)}`;
  }
}

function probeWebGL2() {
  if (cachedGlInfo && cachedGlInfo.source === 'canvas') return cachedGlInfo;
  const canvas = document.getElementById('artificers');
  let gl = null;
  let source = 'unavailable';
  try {
    if (canvas) {
      gl = canvas.getContext('webgl2');
      if (gl) source = 'canvas';
    }
  } catch {}
  let offscreen = false;
  if (!gl) {
    try {
      const tmp = document.createElement('canvas');
      gl = tmp.getContext('webgl2');
      if (gl) {
        source = 'offscreen_probe';
        offscreen = true;
      }
    } catch {}
  }
  if (!gl) {
    const info = { source, available: false };
    cachedGlInfo = info;
    return info;
  }
  let unmaskedVendor = 'n/a (no WEBGL_debug_renderer_info)';
  let unmaskedRenderer = 'n/a (no WEBGL_debug_renderer_info)';
  try {
    const dbgExt = gl.getExtension('WEBGL_debug_renderer_info');
    if (dbgExt) {
      unmaskedVendor = safeGlParam(gl, dbgExt.UNMASKED_VENDOR_WEBGL);
      unmaskedRenderer = safeGlParam(gl, dbgExt.UNMASKED_RENDERER_WEBGL);
    }
  } catch {}
  let extensions = [];
  try {
    extensions = gl.getSupportedExtensions() || [];
  } catch {}
  const info = {
    source,
    available: true,
    vendor: safeGlParam(gl, gl.VENDOR),
    renderer: safeGlParam(gl, gl.RENDERER),
    unmasked_vendor: unmaskedVendor,
    unmasked_renderer: unmaskedRenderer,
    version: safeGlParam(gl, gl.VERSION),
    shading_language_version: safeGlParam(gl, gl.SHADING_LANGUAGE_VERSION),
    max_texture_size: safeGlParam(gl, gl.MAX_TEXTURE_SIZE),
    max_uniform_block_size: safeGlParam(gl, gl.MAX_UNIFORM_BLOCK_SIZE),
    uniform_buffer_offset_alignment: safeGlParam(gl, gl.UNIFORM_BUFFER_OFFSET_ALIGNMENT),
    max_fragment_uniform_blocks: safeGlParam(gl, gl.MAX_FRAGMENT_UNIFORM_BLOCKS),
    extensions,
  };
  if (offscreen) {
    try {
      const lose = gl.getExtension('WEBGL_lose_context');
      if (lose) lose.loseContext();
    } catch {}
  }
  cachedGlInfo = info;
  return info;
}

function stopButtonEvents(btn) {
  for (const evName of [
    'pointerdown',
    'pointerup',
    'touchstart',
    'touchend',
    'mousedown',
    'mouseup',
    'click',
  ]) {
    btn.addEventListener(evName, (ev) => ev.stopPropagation());
  }
}

function ensureGpuDebugEl() {
  if (gpuDebugEl) return gpuDebugEl;
  const el = document.createElement('div');
  el.setAttribute('data-qa', 'overlay.shell.gpu_debug');
  el.style.cssText = [
    'position:fixed',
    'top:8px',
    'left:8px',
    'z-index:9600',
    'pointer-events:none',
    'max-width:min(560px,calc(100vw - 16px))',
    'max-height:calc(100dvh - 16px)',
    'display:flex',
    'flex-direction:column',
    'background:rgba(9,10,15,0.88)',
    'border:1px solid #B89352',
    'box-shadow:0 0 0 1px #2B3042 inset,0 4px 14px rgba(0,0,0,0.7)',
    'color:#E6DEC8',
    'font:500 10px/1.3 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace',
    'font-variant-numeric:tabular-nums',
    'user-select:none',
    'overflow:hidden',
    'box-sizing:border-box',
  ].join(';');

  const hdr = document.createElement('div');
  hdr.style.cssText = [
    'display:flex',
    'align-items:center',
    'justify-content:space-between',
    'gap:8px',
    'padding:4px 8px',
    'border-bottom:1px solid #2B3042',
    'pointer-events:none',
  ].join(';');

  const title = document.createElement('span');
  title.textContent = 'GPU DEBUG';
  title.style.cssText = 'color:#E4C07A;font-weight:700;letter-spacing:0.06em;';

  const btns = document.createElement('div');
  btns.style.cssText = 'display:flex;gap:6px;pointer-events:none;';

  const btnStyle = [
    'pointer-events:auto',
    'min-height:30px',
    'padding:4px 10px',
    'background:#1D1810',
    'color:#E6DEC8',
    'border:1px solid #B89352',
    'font:700 11px/1 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace',
    'cursor:pointer',
    'touch-action:manipulation',
  ].join(';');

  const copyBtn = document.createElement('button');
  copyBtn.type = 'button';
  copyBtn.setAttribute('data-qa', 'btn.shell.gpu_debug.copy');
  copyBtn.textContent = 'Copy';
  copyBtn.style.cssText = btnStyle;
  stopButtonEvents(copyBtn);
  let copyTimer = null;
  copyBtn.addEventListener('click', () => {
    const text = lastGpuDebugText || (gpuDebugPre ? gpuDebugPre.textContent : '');
    try {
      if (onCopyFn) {
        onCopyFn(text);
      } else if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
        navigator.clipboard.writeText(text).catch(() => {});
      }
    } catch {}
    copyBtn.textContent = 'Copied';
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => {
      copyBtn.textContent = 'Copy';
      copyTimer = null;
    }, 1200);
  });

  const toggleBtn = document.createElement('button');
  toggleBtn.type = 'button';
  toggleBtn.setAttribute('data-qa', 'btn.shell.gpu_debug.toggle');
  toggleBtn.textContent = 'Hide';
  toggleBtn.style.cssText = btnStyle;
  stopButtonEvents(toggleBtn);
  toggleBtn.addEventListener('click', () => {
    gpuDebugCollapsed = !gpuDebugCollapsed;
    if (gpuDebugPre) gpuDebugPre.style.display = gpuDebugCollapsed ? 'none' : 'block';
    toggleBtn.textContent = gpuDebugCollapsed ? 'Show' : 'Hide';
  });

  const pre = document.createElement('pre');
  pre.setAttribute('data-qa', 'text.shell.gpu_debug');
  pre.style.cssText = [
    'margin:0',
    'padding:6px 8px',
    'white-space:pre-wrap',
    'word-break:break-word',
    'overflow:hidden',
    'pointer-events:none',
    'font:inherit',
    'color:#E6DEC8',
  ].join(';');
  pre.textContent = 'Collecting GPU diagnostics…';

  btns.appendChild(copyBtn);
  btns.appendChild(toggleBtn);
  hdr.appendChild(title);
  hdr.appendChild(btns);
  el.appendChild(hdr);
  el.appendChild(pre);
  document.body.appendChild(el);
  gpuDebugEl = el;
  gpuDebugPre = pre;
  return el;
}

async function requestWakeLock() {
  if (!wantWakeLock || wakeLockSentinel || wakeLockPending) return;
  if (document.visibilityState !== 'visible') return;
  const wl = navigator.wakeLock;
  if (!wl || typeof wl.request !== 'function') return;
  wakeLockPending = true;
  try {
    const sentinel = await wl.request('screen');
    if (!wantWakeLock) {
      sentinel.release().catch(() => {});
      return;
    }
    wakeLockSentinel = sentinel;
    dbg.wake_lock_active = true;
    sentinel.addEventListener('release', () => {
      if (wakeLockSentinel === sentinel) {
        wakeLockSentinel = null;
        dbg.wake_lock_active = false;
      }
    });
  } catch {
    // Silent failure (unsupported, low battery, headless browser, or policy denied).
  } finally {
    wakeLockPending = false;
  }
}

function releaseWakeLock() {
  const sentinel = wakeLockSentinel;
  wakeLockSentinel = null;
  dbg.wake_lock_active = false;
  if (sentinel && typeof sentinel.release === 'function') {
    sentinel.release().catch(() => {});
  }
}

export function lifecycle_init(perfEnabled, gpuDebugEnabled, onVisible, onContextLost, onCopy, ownsSeat) {
  ownsSeatFn = ownsSeat;
  window.__artificers_lifecycle = dbg;
  onVisibleFn = onVisible;
  onContextLostFn = onContextLost;
  onCopyFn = onCopy;
  piStart();
  if (perfEnabled) piSetOverlay(true);
  if (gpuDebugEnabled) {
    ensureConsoleCapture();
    ensureGpuDebugEl();
  }
  if (installed) return;
  installed = true;

  const canvas = document.getElementById('artificers');
  const handleLost = (ev) => {
    if (ev && typeof ev.preventDefault === 'function') ev.preventDefault();
    if (contextLost) return;
    contextLost = true;
    recoverable = safeToReload() && retryAllowed(false);
    if (recoverable) {
      waitingUntil = Date.now() + RESTORE_WINDOW_MS;
      setTimeout(() => {
        waitingUntil = 0;
        if (!reloading) syncOverlayCopy();
      }, RESTORE_WINDOW_MS);
    }
    contextLostCount += 1;
    dbg.context_lost = true;
    dbg.context_lost_count = contextLostCount;
    showContextLostOverlay();
    try {
      if (onContextLostFn) onContextLostFn();
    } catch {
      // Ignore if wasm cannot run after context loss.
    }
  };
  const target = canvas || window;
  target.addEventListener('webglcontextlost', handleLost, !canvas);
  target.addEventListener('webglcontextrestored', () => {
    if (waitingUntil > Date.now()) recover();
  }, !canvas);

  // A network switch can finish while Live Trial's placement clock is
  // running. Wake the existing relay retry, without reloading the page or
  // touching the wake lock. Only a visible tab can act on the new socket.
  const wakeRelay = () => {
    if (document.visibilityState !== 'visible' || contextLost) return;
    try {
      onVisibleFn?.();
    } catch {
      // The wasm instance can already be shutting down.
    }
  };
  window.addEventListener('online', wakeRelay);
  // Another tab changed what the browser stores.
  window.addEventListener('storage', () => {
    if (contextLost) syncOverlayCopy();
  });
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'visible') return;
    if (contextLost) {
      recover();
      if (reloading) return;
      showContextLostOverlay();
      return;
    }
    if (wantWakeLock) {
      requestWakeLock();
    }
    wakeRelay();
  });
}

// `rejoinMs`: how long the relay will still let this page back into its match; negative without a limit.
export function lifecycle_set_state(wakeLock, mode, rejoinMs = -1) {
  wantWakeLock = !!wakeLock;
  overlayMode = mode | 0;
  rejoinUntil = rejoinMs < 0 ? Infinity : Date.now() + rejoinMs;
  dbg.wake_lock_wanted = wantWakeLock;
  dbg.overlay_mode = overlayMode;
  if (wantWakeLock) {
    requestWakeLock();
  } else {
    releaseWakeLock();
  }
  if (contextLost) {
    syncOverlayCopy();
  }
}

export function lifecycle_update_perf(
  showOverlay,
  fps,
  frameCpuMs,
  frameDtMs,
  maxTickMs,
  wasmMemBytes,
  lightOn,
  qualitySrc,
  dpr,
  canvasW,
  canvasH,
) {
  const perf = {
    fps: Number(fps.toFixed(1)),
    frame_cpu_ms: Number(frameCpuMs.toFixed(2)),
    frame_dt_ms: Number(frameDtMs.toFixed(2)),
    max_tick_ms: Number(maxTickMs.toFixed(2)),
    wasm_mem_bytes: Math.round(wasmMemBytes),
    light: !!lightOn,
    quality_source: qualitySrc,
    dpr: Number(dpr.toFixed(2)),
    canvas_w: canvasW | 0,
    canvas_h: canvasH | 0,
  };
  window.__artificers_perf = perf;
  pi.lastPerf = perf;
  if (wasmMemBytes > pi.memPeak) pi.memPeak = wasmMemBytes;
  // `showOverlay` (`?perf=1`) opens the inspector at boot; F9 toggles it any time after.
  if (pi.overlay) piRenderOverlay();
}

export function lifecycle_update_gpu_debug(
  nativeDpr,
  appliedDpr,
  canvasW,
  canvasH,
  worldRtW,
  worldRtH,
  ppc,
  fxPost,
  fxLight,
  fxRain,
  fxVignette,
  fxGrain,
  showStage,
  blitMode,
  qualityTier,
) {
  ensureConsoleCapture();
  ensureGpuDebugEl();
  const gl = probeWebGL2();
  const canvas = document.getElementById('artificers');
  const cssW = canvas ? canvas.clientWidth | 0 : 0;
  const cssH = canvas ? canvas.clientHeight | 0 : 0;
  const logs = Array.isArray(window.__artificers_gpu_logs) ? window.__artificers_gpu_logs : [];
  const ua = navigator.userAgent || '';

  const lines = [
    `UA: ${ua}`,
    `GL_SRC: ${gl.source}`,
  ];
  if (gl.available) {
    lines.push(
      `VENDOR: ${gl.vendor}`,
      `RENDERER: ${gl.renderer}`,
      `UNMASKED_VENDOR: ${gl.unmasked_vendor}`,
      `UNMASKED_RENDERER: ${gl.unmasked_renderer}`,
      `VERSION: ${gl.version}`,
      `SL_VERSION: ${gl.shading_language_version}`,
      `LIMITS: MAX_TEX=${gl.max_texture_size} MAX_UBO=${gl.max_uniform_block_size} UBO_ALIGN=${gl.uniform_buffer_offset_alignment} MAX_FRAG_UBO=${gl.max_fragment_uniform_blocks}`,
    );
  } else {
    lines.push('WEBGL2: unavailable');
  }
  lines.push(
    `DPR: native=${Number(nativeDpr).toFixed(3)} applied=${Number(appliedDpr).toFixed(3)}`,
    `CANVAS: ${canvasW | 0}x${canvasH | 0} (css ${cssW}x${cssH})`,
    `WORLD_RT: ${worldRtW | 0}x${worldRtH | 0}  PPC=${Number(ppc).toFixed(2)}`,
    `FX: post=${fxPost ? 1 : 0} light=${fxLight ? 1 : 0} rain=${fxRain ? 1 : 0} vig=${fxVignette ? 1 : 0} grain=${fxGrain ? 1 : 0}  SHOW=${showStage}  BLIT=${blitMode}  TIER=${qualityTier}`,
    `CONTEXT_LOST: ${contextLostCount}`,
    `CONSOLE (${logs.length}/20):${logs.length === 0 ? ' none' : ''}`,
  );
  for (const line of logs) {
    lines.push(`  ${line}`);
  }
  if (gl.available) {
    lines.push(`EXTENSIONS (${gl.extensions.length}): ${gl.extensions.join(', ')}`);
  }

  const text = lines.join('\n');
  lastGpuDebugText = text;
  if (gpuDebugPre && gpuDebugPre.textContent !== text) {
    gpuDebugPre.textContent = text;
  }
  window.__artificers_gpu_debug = {
    ua,
    gl,
    native_dpr: Number(Number(nativeDpr).toFixed(3)),
    applied_dpr: Number(Number(appliedDpr).toFixed(3)),
    canvas_w: canvasW | 0,
    canvas_h: canvasH | 0,
    css_w: cssW,
    css_h: cssH,
    world_rt_w: worldRtW | 0,
    world_rt_h: worldRtH | 0,
    ppc: Number(Number(ppc).toFixed(2)),
    fx: {
      post: !!fxPost,
      light: !!fxLight,
      rain: !!fxRain,
      vignette: !!fxVignette,
      grain: !!fxGrain,
    },
    show: showStage,
    blit: blitMode,
    quality_tier: qualityTier,
    context_lost_count: contextLostCount,
    logs: logs.slice(),
    text,
  };
}

export function lifecycle_quality_load() {
  try {
    const raw = window.localStorage.getItem(QUALITY_KEY);
    if (!raw) return -1;
    if (raw === '0') return 0;
    if (raw === '1') return 1;
    const obj = JSON.parse(raw);
    if (obj && typeof obj.light === 'boolean') return obj.light ? 1 : 0;
  } catch {
    // Ignore malformed or inaccessible localStorage.
  }
  return -1;
}

export function lifecycle_quality_save(lightOn) {
  try {
    window.localStorage.setItem(QUALITY_KEY, JSON.stringify({ light: !!lightOn }));
  } catch {
    // Ignore quota or privacy mode errors.
  }
}

// Track native DPR before any cap is applied.
const NATIVE_DPR = (() => {
  const d = Number(window.devicePixelRatio);
  return Number.isFinite(d) && d > 0 ? d : 1.0;
})();
let appliedDprCap = null;

export function lifecycle_native_dpr() {
  return NATIVE_DPR;
}

// Caps/overrides the WebGL backing-store DPR before winit initialises so winit's ResizeObserver,
// pointer scaling, media query check, and wgpu's canvas backing store all agree on `targetDpr`
// while keeping CSS layout size (`window.innerWidth x innerHeight`) and touch coordinates exact.
export function lifecycle_apply_dpr_cap(targetDpr) {
  if (!Number.isFinite(targetDpr) || targetDpr <= 0) return;
  if (appliedDprCap === targetDpr) return;
  appliedDprCap = targetDpr;
  try {
    Object.defineProperty(window, 'devicePixelRatio', {
      configurable: true,
      get: () => appliedDprCap,
    });
  } catch {
    // Some embedded webviews disallow redefining devicePixelRatio.
  }
  try {
    const desc = Object.getOwnPropertyDescriptor(
      ResizeObserverEntry.prototype,
      'devicePixelContentBoxSize',
    );
    if (desc && typeof desc.get === 'function') {
      const origGet = desc.get;
      Object.defineProperty(ResizeObserverEntry.prototype, 'devicePixelContentBoxSize', {
        configurable: true,
        get() {
          if (this.target && this.target.id === 'artificers' && appliedDprCap) {
            const r = this.contentRect;
            const w = Math.max(1, Math.round(r.width * appliedDprCap));
            const h = Math.max(1, Math.round(r.height * appliedDprCap));
            return [{ inlineSize: w, blockSize: h }];
          }
          return origGet.call(this);
        },
      });
    }
  } catch {
    // Safari lacks devicePixelContentBoxSize and already uses window.devicePixelRatio.
  }
  try {
    const origMatchMedia = window.matchMedia.bind(window);
    window.matchMedia = (query) => {
      const mql = origMatchMedia(query);
      if (
        appliedDprCap &&
        typeof query === 'string' &&
        (query.includes('resolution:') || query.includes('-webkit-device-pixel-ratio:'))
      ) {
        try {
          Object.defineProperty(mql, 'matches', { configurable: true, get: () => true });
        } catch {
          // Ignore if non-configurable.
        }
      }
      return mql;
    };
  } catch {
    // Ignore if matchMedia is unavailable.
  }
}

export function lifecycle_is_compact_viewport() {
  try {
    const params = new URLSearchParams(window.location.search);
    const explicit = params.get('layout');
    if (explicit === 'compact_touch') return true;
    if (explicit === 'desktop') return false;
  } catch {
    // Ignore URL parsing errors.
  }
  const vw = window.innerWidth || 0;
  const vh = window.innerHeight || 0;
  const coarse = !!(window.matchMedia && window.matchMedia('(pointer: coarse)').matches);
  return (coarse && Math.min(vw, vh) <= 520) || (vw <= 960 && vh <= 480);
}

export function lifecycle_canvas_w() {
  const c = document.getElementById('artificers');
  return c ? (c.width | 0) : 0;
}

export function lifecycle_canvas_h() {
  const c = document.getElementById('artificers');
  return c ? (c.height | 0) : 0;
}

// ------------------------------------------------------------------- playtest perf inspector
// Always-on, cheap: one rAF callback writing a typed-array ring, plus the context/events Rust
// sends on change (lifecycle.rs `feed_perf_events`, 4 Hz `perf_context`). The overlay (F9 or
// `?perf=1`) and the report are built only on demand. Nothing is sent anywhere: the player copies
// or saves the report. See docs/perf/2026-12-14-playtest-perf.md.

const PI_FRAMES = 1800; // ~30 s of frame intervals at 60 Hz
const PI_SPIKE_MS = 50; // a frame this long is a visible hitch (3 frames at 60 Hz)...
const PI_SPIKE_REL = 2.5; // ...and this many times the device's usual frame, so a slow device's
// every frame doesn't count (its slowness shows in the percentiles instead).
const PI_PAUSE_MS = 2000; // longer gaps are a hidden/backgrounded tab, not a hitch
const PI_EVENTS = 300;
const PI_CTX = 240; // 60 s of 4 Hz context
const PI_SPIKES = 60;
const PI_REPORT_SCHEMA = 'artificers.perf.v1';
// URL flags that change rendering cost; only these are copied into a report.
const PI_FLAGS = ['perf', 'fx', 'light', 'juice', 'dpr', 'blit', 'show', 'shake', 'hitstop'];

const pi = {
  dt: new Float32Array(PI_FRAMES),
  at: new Float64Array(PI_FRAMES),
  head: 0,
  len: 0,
  total: 0,
  lastT: 0,
  started: false,
  t0: 0,
  events: [],
  ctx: [],
  lastCtx: null,
  spikes: [],
  spikeCount: 0,
  worst: 0,
  ema: 0,
  memPeak: 0,
  overlay: false,
  lastPerf: null,
};

function piNow() {
  return Math.round(performance.now() - pi.t0);
}

function piFrame(t) {
  if (pi.lastT) {
    const dt = t - pi.lastT;
    if (dt > 0 && dt < PI_PAUSE_MS && document.visibilityState === 'visible') {
      pi.dt[pi.head] = dt;
      pi.at[pi.head] = t - pi.t0;
      pi.head = (pi.head + 1) % PI_FRAMES;
      pi.len = Math.min(pi.len + 1, PI_FRAMES);
      pi.total += 1;
      if (dt > pi.worst) pi.worst = dt;
      if (dt >= PI_SPIKE_MS && dt >= PI_SPIKE_REL * pi.ema) piSpike(t - pi.t0, dt);
      // Running average frame time (~1 s memory at 60 Hz), the "usual frame" for hitch detection.
      pi.ema = pi.ema ? pi.ema * 0.95 + dt * 0.05 : dt;
    }
  }
  pi.lastT = t;
  requestAnimationFrame(piFrame);
}

function piSpike(at, ms) {
  pi.spikeCount += 1;
  // Events in the 1.5 s before the hitch are its likely cause.
  const recent = [];
  for (let i = pi.events.length - 1; i >= 0 && recent.length < 8; i--) {
    const e = pi.events[i];
    if (at - e.t > 1500) break;
    recent.unshift(e);
  }
  pi.spikes.push({ t: Math.round(at), ms: Math.round(ms), recent, ctx: pi.lastCtx });
  if (pi.spikes.length > PI_SPIKES) pi.spikes.shift();
}

function piStart() {
  if (pi.started) return;
  pi.started = true;
  pi.t0 = performance.now();
  requestAnimationFrame(piFrame);
  window.addEventListener('keydown', (ev) => {
    if (ev.code === 'F9' && !ev.repeat) {
      ev.preventDefault();
      piSetOverlay(!pi.overlay);
    }
  });
  window.__artificers_perf_report = () => piReport();
}

// Percentiles over the last `n` frames (sorted copy; only when the overlay or a report asks).
function piStats(n) {
  const k = Math.min(n, pi.len);
  if (!k) return null;
  const a = new Float32Array(k);
  for (let i = 0; i < k; i++) a[i] = pi.dt[(pi.head - 1 - i + PI_FRAMES) % PI_FRAMES];
  a.sort();
  const q = (p) => a[Math.min(k - 1, Math.floor(p * k))];
  let sum = 0;
  let over33 = 0;
  let over50 = 0;
  for (let i = 0; i < k; i++) {
    sum += a[i];
    if (a[i] > 33.4) over33++;
    if (a[i] >= PI_SPIKE_MS) over50++;
  }
  const r1 = (v) => Math.round(v * 10) / 10;
  return {
    frames: k,
    fps: r1(1000 / (sum / k)),
    p50_ms: r1(q(0.5)),
    p95_ms: r1(q(0.95)),
    p99_ms: r1(q(0.99)),
    max_ms: r1(a[k - 1]),
    over_33ms: over33,
    over_50ms: over50,
  };
}

export function lifecycle_perf_event(kind, detail) {
  piStart();
  pi.events.push({ t: piNow(), kind, detail });
  if (pi.events.length > PI_EVENTS) pi.events.shift();
}

export function lifecycle_perf_context(entities, particles, screen, inMatch, relay, cpuMs, tickMs) {
  piStart();
  const mem = pi.lastPerf ? pi.lastPerf.wasm_mem_bytes : 0;
  if (mem > pi.memPeak) pi.memPeak = mem;
  const c = {
    t: piNow(),
    screen,
    match: !!inMatch,
    net: relay ? 'relay' : inMatch ? 'local/p2p' : '-',
    entities: entities | 0,
    particles: particles | 0,
    cpu_ms: Math.round(cpuMs * 10) / 10,
    tick_ms: Math.round(tickMs * 10) / 10,
    mem_mib: Math.round((mem / 1048576) * 10) / 10,
  };
  pi.lastCtx = c;
  pi.ctx.push(c);
  if (pi.ctx.length > PI_CTX) pi.ctx.shift();
  if (pi.overlay) piRenderOverlay();
}

function piSetOverlay(on) {
  pi.overlay = on;
  const el = ensurePerfEl();
  el.style.display = on ? 'block' : 'none';
  if (on) piRenderOverlay();
}

function piRenderOverlay() {
  const el = ensurePerfEl();
  const s = piStats(600);
  const p = pi.lastPerf;
  const c = pi.lastCtx;
  const lines = [];
  if (s) {
    lines.push(`FPS  ${String(s.fps).padStart(5)}   worst ${Math.round(pi.worst)} ms`);
    lines.push(`FRAME p50 ${s.p50_ms}  p95 ${s.p95_ms}  p99 ${s.p99_ms}  max ${s.max_ms} ms`);
    lines.push(`SLOW  ${s.over_50ms} frames >${PI_SPIKE_MS} ms in 10 s · ${pi.spikeCount} hitches total`);
  } else {
    lines.push('FPS  warming up…');
  }
  if (p) {
    lines.push(`CPU  ${p.frame_cpu_ms.toFixed(2)} ms  TICK ${p.max_tick_ms.toFixed(2)} ms`);
    lines.push(`MEM  ${(p.wasm_mem_bytes / 1048576).toFixed(1)} MiB (peak ${(pi.memPeak / 1048576).toFixed(1)})`);
    lines.push(`QUAL light=${p.light ? 1 : 0} ${p.quality_source}  DPR ${p.dpr} (${p.canvas_w}x${p.canvas_h})`);
  }
  if (c) lines.push(`LOAD ${c.entities} ent · ${c.particles} fx · ${c.net}`);
  const last = pi.spikes[pi.spikes.length - 1];
  if (last) {
    const cause = last.recent.length ? last.recent[last.recent.length - 1] : null;
    lines.push(`LAST ${last.ms} ms @${(last.t / 1000).toFixed(1)}s${cause ? ` after ${cause.kind} ${cause.detail}` : ''}`);
  }
  perfTextEl.textContent = lines.join('\n');
}

function piBuildId() {
  try {
    const w = performance.getEntriesByType('resource').find((e) => /\.wasm(\?|$)/.test(e.name));
    if (w) return new URL(w.name).pathname.split('/').pop();
  } catch {}
  return 'unknown';
}

function piReport() {
  const nav = navigator;
  const gl = probeWebGL2();
  const params = new URLSearchParams(location.search);
  const flags = {};
  for (const k of PI_FLAGS) if (params.has(k)) flags[k] = params.get(k);
  let audio = null;
  try {
    const a = window.__artificers_audio && JSON.parse(window.__artificers_audio.snapshot());
    if (a) {
      audio = {
        ctx: a.ctx,
        js_max_us: a.cost ? Math.round(a.cost.js_max) : null,
        rust_max_us: a.cost ? Math.round(a.cost.rust_max) : null,
        music_decoded: a.musicDecoded ?? null,
        music_cache_mib: a.musicCacheBytes != null ? Math.round(a.musicCacheBytes / 1048576) : null,
      };
    }
  } catch {}
  return {
    schema: PI_REPORT_SCHEMA,
    created: new Date().toISOString(),
    build: piBuildId(),
    uptime_s: Math.round(piNow() / 1000),
    // What is in here: browser/OS (user agent), core count, rough device memory, screen size, GPU
    // name, quality settings, frame timings and game events. No names, room codes, seat tokens,
    // IP addresses or anything typed into the game.
    device: {
      ua: nav.userAgent,
      platform: nav.userAgentData ? nav.userAgentData.platform : nav.platform,
      mobile: nav.userAgentData ? nav.userAgentData.mobile : /Mobi|Android/i.test(nav.userAgent),
      cores: nav.hardwareConcurrency || null,
      memory_gb: nav.deviceMemory || null,
      screen: `${screen.width}x${screen.height}`,
      dpr: window.devicePixelRatio,
      touch: matchMedia('(pointer: coarse)').matches,
      gpu: gl.available ? (gl.unmasked_renderer || gl.renderer) : 'no webgl2',
      gpu_vendor: gl.available ? (gl.unmasked_vendor || gl.vendor) : null,
    },
    settings: { flags, quality: pi.lastPerf },
    frames: {
      last_10s: piStats(600),
      last_30s: piStats(PI_FRAMES),
      worst_ms: Math.round(pi.worst),
      total: pi.total,
      hitches: pi.spikeCount,
    },
    mem_peak_mib: Math.round((pi.memPeak / 1048576) * 10) / 10,
    audio,
    spikes: pi.spikes.slice(),
    events: pi.events.slice(-120),
    context: pi.ctx.slice(-120),
    context_lost: contextLostCount,
  };
}

function piCopy() {
  const text = JSON.stringify(piReport(), null, 1);
  try {
    if (onCopyFn) {
      onCopyFn(text);
    } else if (navigator.clipboard) {
      navigator.clipboard.writeText(text);
    }
    piFlash('Copied: paste it to the dev chat');
  } catch {
    piFlash('Copy failed: use Save');
  }
}

function piSave() {
  const text = JSON.stringify(piReport(), null, 1);
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  a.download = `artificers-perf-${new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19)}.json`;
  document.body.appendChild(a);
  a.click();
  setTimeout(() => {
    URL.revokeObjectURL(a.href);
    a.remove();
  }, 0);
  piFlash('Saved');
}

function piFlash(msg) {
  if (!perfNoteEl) return;
  perfNoteEl.textContent = msg;
  setTimeout(() => {
    if (perfNoteEl && perfNoteEl.textContent === msg) perfNoteEl.textContent = PI_NOTE;
  }, 2500);
}
