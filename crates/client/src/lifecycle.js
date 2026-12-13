// Page lifecycle & perf DOM executor (Fable mobile ruling §7.3, §7.6).
// Dumb executor: holds NO game state. Rust drives `wantWakeLock`, `overlayMode`, and perf numbers.
//
// - `webglcontextlost` on `#brimstroke`: shows `data-qa="overlay.shell.context_lost"` with one
//   reload button (`location.reload()`); CLIP's `brimstroke.seat.v1` rejoins relay rooms.
// - `visibilitychange -> visible`:
//   - If the WebGL context is already lost, auto-reloads at most once per 30 s (`sessionStorage`).
//   - Re-requests screen wake lock when active.
//   - Notifies Rust so relay `net::Session` retries at once with backoff reset.
// - Screen wake lock (`navigator.wakeLock.request('screen')`): feature-detected, silent failure.
// - `?perf=1` readout (`data-qa="overlay.shell.perf"`) + `window.__brimstroke_perf` +
//   `window.__brimstroke_lifecycle` read-only telemetry.

const CTX_RELOAD_KEY = 'brimstroke.ctx_reload_at.v1';
const CTX_RELOAD_COOLDOWN_MS = 30_000;
const QUALITY_KEY = 'brimstroke.quality.v1';

// Overlay mode pushed by Rust: 0 = menu/idle, 1 = relay room/match (auto-rejoin), 2 = local/P2P match.
let overlayMode = 0;
let wantWakeLock = false;
let wakeLockSentinel = null;
let wakeLockPending = false;
let contextLost = false;
let contextLostCount = 0;
let installed = false;
let overlayEl = null;
let perfEl = null;
let gpuDebugEl = null;
let gpuDebugPre = null;
let gpuDebugCollapsed = false;
let lastGpuDebugText = '';
let cachedGlInfo = null;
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

function canAutoReloadNow() {
  try {
    const raw = window.sessionStorage.getItem(CTX_RELOAD_KEY);
    if (!raw) return true;
    const prev = Number(raw);
    if (!Number.isFinite(prev)) return true;
    return Date.now() - prev >= CTX_RELOAD_COOLDOWN_MS;
  } catch {
    return true;
  }
}

function recordAutoReloadNow() {
  try {
    window.sessionStorage.setItem(CTX_RELOAD_KEY, String(Date.now()));
  } catch {
    // Ignore storage quota/privacy mode errors.
  }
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
    'background:rgba(9,10,15,0.94)',
    'font-family:"Pixelify Sans",system-ui,-apple-system,Segoe UI,sans-serif',
    'color:#E6DEC8',
    'box-sizing:border-box',
  ].join(';');

  const card = document.createElement('div');
  card.style.cssText = [
    'width:min(380px,calc(100vw - 32px))',
    'background:#12151E',
    'border:2px solid #B89352',
    'box-shadow:0 0 0 1px #2B3042 inset,0 14px 40px rgba(0,0,0,0.75)',
    'padding:22px 24px',
    'text-align:center',
    'box-sizing:border-box',
  ].join(';');

  const sigil = document.createElement('div');
  sigil.style.cssText = 'margin:0 auto 10px;width:28px;height:28px;display:flex;align-items:center;justify-content:center;';
  sigil.innerHTML =
    '<svg viewBox="0 0 28 28" width="28" height="28" aria-hidden="true">' +
    '<polygon points="14,2 26,14 14,26 2,14" fill="none" stroke="#B89352" stroke-width="2"/>' +
    '<polygon points="14,7 21,14 14,21 7,14" fill="#1A1E2B" stroke="#E4C07A" stroke-width="1.2"/>' +
    '<circle cx="14" cy="14" r="2.2" fill="#E4C07A"/>' +
    '</svg>';

  const title = document.createElement('div');
  title.className = 'bs-ctx-title';
  title.textContent = 'Graphics Context Lost';
  title.style.cssText = 'font-size:20px;font-weight:700;letter-spacing:0.03em;color:#E6DEC8;margin-bottom:8px;';

  const badge = document.createElement('div');
  badge.className = 'bs-ctx-badge';
  badge.style.cssText = [
    'display:none',
    'margin:0 auto 10px',
    'padding:3px 9px',
    'font-size:11px',
    'font-weight:700',
    'letter-spacing:0.08em',
    'color:#46E0D8',
    'background:#132129',
    'border:1px solid #2A5B63',
    'width:fit-content',
  ].join(';');
  badge.textContent = 'RELAY SEAT SAVED';

  const body = document.createElement('div');
  body.className = 'bs-ctx-body';
  body.style.cssText = 'font-size:14px;line-height:1.45;color:#9CA3B8;margin-bottom:14px;';

  const warn = document.createElement('div');
  warn.className = 'bs-ctx-warn';
  warn.style.cssText = [
    'display:none',
    'margin:0 0 16px',
    'padding:9px 12px',
    'font-size:13px',
    'line-height:1.4',
    'color:#F0A53A',
    'background:#231A10',
    'border:1px solid #B89352',
  ].join(';');
  warn.textContent = 'Local and P2P matches do not survive a reload.';

  const btn = document.createElement('button');
  btn.type = 'button';
  btn.className = 'bs-ctx-btn';
  btn.setAttribute('data-qa', 'btn.shell.context_lost.reload');
  btn.textContent = 'Reload';
  btn.style.cssText = [
    'min-width:184px',
    'min-height:48px',
    'padding:10px 24px',
    'background:#1D1810',
    'color:#E6DEC8',
    'border:2px solid #B89352',
    'font-family:inherit',
    'font-size:15px',
    'font-weight:700',
    'letter-spacing:0.04em',
    'cursor:pointer',
    'touch-action:manipulation',
  ].join(';');
  btn.addEventListener('mouseenter', () => {
    btn.style.borderColor = '#E4C07A';
    btn.style.background = '#2A2215';
  });
  btn.addEventListener('mouseleave', () => {
    btn.style.borderColor = '#B89352';
    btn.style.background = '#1D1810';
  });
  btn.addEventListener('click', () => {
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

function syncOverlayCopy() {
  if (!overlayEl) return;
  const badge = overlayEl.querySelector('.bs-ctx-badge');
  const body = overlayEl.querySelector('.bs-ctx-body');
  const warn = overlayEl.querySelector('.bs-ctx-warn');
  const btn = overlayEl.querySelector('.bs-ctx-btn');
  if (overlayMode === 1) {
    badge.style.display = 'block';
    body.textContent = 'Your relay match is preserved — reload to rejoin automatically.';
    warn.style.display = 'none';
    btn.textContent = 'Reload & Rejoin';
  } else if (overlayMode === 2) {
    badge.style.display = 'none';
    body.textContent = 'The browser reclaimed the graphics context.';
    warn.style.display = 'block';
    btn.textContent = 'Reload';
  } else {
    badge.style.display = 'none';
    body.textContent = 'The browser reclaimed the graphics context. Reload to continue.';
    warn.style.display = 'none';
    btn.textContent = 'Reload';
  }
}

function showContextLostOverlay() {
  const el = ensureOverlay();
  syncOverlayCopy();
  el.style.display = 'flex';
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
    'background:rgba(9,10,15,0.88)',
    'border:1px solid #B89352',
    'box-shadow:0 0 0 1px #2B3042 inset,0 4px 12px rgba(0,0,0,0.6)',
    'padding:6px 10px',
    'color:#E6DEC8',
    'font:600 11px/1.4 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace',
    'font-variant-numeric:tabular-nums',
    'white-space:pre',
    'user-select:none',
  ].join(';');
  el.textContent = 'PERF  warming up…';
  document.body.appendChild(el);
  perfEl = el;
  return el;
}

function ensureConsoleCapture() {
  if (Array.isArray(window.__brimstroke_gpu_logs)) return window.__brimstroke_gpu_logs;
  const MAX = 20;
  const logs = (window.__brimstroke_gpu_logs = []);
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
  const canvas = document.getElementById('brimstroke');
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

export function lifecycle_init(perfEnabled, gpuDebugEnabled, onVisible, onContextLost, onCopy) {
  window.__brimstroke_lifecycle = dbg;
  onVisibleFn = onVisible;
  onContextLostFn = onContextLost;
  onCopyFn = onCopy;
  if (perfEnabled) ensurePerfEl();
  if (gpuDebugEnabled) {
    ensureConsoleCapture();
    ensureGpuDebugEl();
  }
  if (installed) return;
  installed = true;

  const canvas = document.getElementById('brimstroke');
  const handleLost = (ev) => {
    if (ev && typeof ev.preventDefault === 'function') ev.preventDefault();
    contextLost = true;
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
  if (canvas) {
    canvas.addEventListener('webglcontextlost', handleLost, false);
  } else {
    window.addEventListener('webglcontextlost', handleLost, true);
  }

  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'visible') return;
    if (contextLost) {
      if (canAutoReloadNow()) {
        recordAutoReloadNow();
        dbg.auto_reloads += 1;
        window.location.reload();
        return;
      }
      showContextLostOverlay();
      return;
    }
    if (wantWakeLock) {
      requestWakeLock();
    }
    try {
      if (onVisibleFn) onVisibleFn();
    } catch {
      // Ignore errors from visibility callback.
    }
  });
}

export function lifecycle_set_state(wakeLock, mode) {
  wantWakeLock = !!wakeLock;
  overlayMode = mode | 0;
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
  window.__brimstroke_perf = perf;
  if (!showOverlay) return;
  const el = ensurePerfEl();
  const memMb = (wasmMemBytes / (1024 * 1024)).toFixed(1);
  const memBytesStr = Math.round(wasmMemBytes).toLocaleString('en-US');
  el.textContent =
    `FPS  ${fps.toFixed(1).padStart(5)}  (${frameDtMs.toFixed(1)} ms)\n` +
    `CPU  ${frameCpuMs.toFixed(2).padStart(5)} ms  TICK ${maxTickMs.toFixed(2)} ms\n` +
    `MEM  ${memMb.padStart(5)} MB (${memBytesStr} B)\n` +
    `QUAL light=${lightOn ? 1 : 0} ${qualitySrc}  DPR ${dpr.toFixed(2)} (${canvasW}x${canvasH})`;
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
  const canvas = document.getElementById('brimstroke');
  const cssW = canvas ? canvas.clientWidth | 0 : 0;
  const cssH = canvas ? canvas.clientHeight | 0 : 0;
  const logs = Array.isArray(window.__brimstroke_gpu_logs) ? window.__brimstroke_gpu_logs : [];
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
  window.__brimstroke_gpu_debug = {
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
          if (this.target && this.target.id === 'brimstroke' && appliedDprCap) {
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
  const c = document.getElementById('brimstroke');
  return c ? (c.width | 0) : 0;
}

export function lifecycle_canvas_h() {
  const c = document.getElementById('brimstroke');
  return c ? (c.height | 0) : 0;
}
