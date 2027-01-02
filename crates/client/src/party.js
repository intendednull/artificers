// Browser Party-2 runtime bridge (hub-spec §4, Fable security requirements):
// - Early & dynamic URL invite extraction (`#p=<code>`, `?party=<code>`) with immediate
//   `history.replaceState` scrubbing (absolute same-origin `url.href`), defensively stripping any
//   stray `secret` parameter without ever accepting it from links.
// - Device-local `sessionStorage` (`artificers.party.v1`) persistence (tab-scoped; survives reloads,
//   never persists across days, never logs tokens or secrets).
// - `POST /api/parties` fetch with 8 s AbortController timeout (never logs response body).
// - Mandatory 5-minute hidden-tab idle disconnect driven by `visibilitychange` + `pageshow`
//   (bfcache) + wall-clock `Date.now()` + inline Blob Web Worker heartbeat (with `setInterval`
//   fallback) so hidden tabs reliably disconnect even when browsers pause `requestAnimationFrame`
//   / Bevy `Update`, and silently auto-rejoin on visibility return.
// - A separate visible timer measures local user inactivity. Animation, network traffic,
//   generated DOM events and party presence updates cannot extend the deadline.

const STORAGE_KEY = 'artificers.party.v1';
const MAX_IDLE_MS = 5 * 60 * 1000; // 5 minutes (hard ceiling; never extendable)
const MIN_IDLE_MS = 200;

let installed = false;
let onHiddenFn = null;
let onVisibleFn = null;
let onTimerTickFn = null;
let onPageHideFn = null;

let createdResult = '';
let createSeq = 0;
let worker = null;
let workerUrl = null;
let fallbackInterval = null;
let workerPeriodMs = 1500;
let idleOverrideMs = MAX_IDLE_MS;
let visibleIdleMs = MAX_IDLE_MS;
let watching = false;
let resumed = false;
let storedWatch = '';
const watchSlot = 'artificers.watch.room';
const creatorSlot = 'artificers.created.room';
export function party_store_room(party, room) {
  try { sessionStorage.setItem(creatorSlot, JSON.stringify({ party, room })); } catch {}
}
export function party_creator_room(party) {
  try {
    const saved = JSON.parse(sessionStorage.getItem(creatorSlot));
    if (saved?.party === party && typeof saved.room === 'string') return saved.room;
  } catch {}
  return '';
}
export function party_resume_watch() {
  if (resumed) return '';
  resumed = true;
  try {
    const code = sessionStorage.getItem(watchSlot);
    sessionStorage.removeItem(watchSlot);
    return code || '';
  } catch { return ''; }
}
// Before the party is back: did this tab watch a match when it was reloaded?
export function party_was_watching() {
  try { return !resumed && !!sessionStorage.getItem(watchSlot); } catch { return false; }
}
// This tab plays now. What it watched once must not keep it from its own seat after a reload.
export function party_forget_watch() {
  storedWatch = '';
  try { sessionStorage.removeItem(watchSlot); } catch {}
}
// The match this tab looks at without a seat. Players who are out look on as well, but return to their seat.
export function party_note_watch(room) {
  if (room === storedWatch) return;
  storedWatch = room;
  try {
    if (room) sessionStorage.setItem(watchSlot, room);
    else sessionStorage.removeItem(watchSlot);
  } catch {}
}
// Whoever looks on, with a seat or without, may sit still.
export function party_watching(looksOn) {
  if (watching && !looksOn && hiddenSince === null && !afk) visibleDeadline = Date.now() + visibleIdleMs;
  watching = looksOn;
}
let visibleTimer = null;
let visibleDeadline = 0;
let inSession = false;
let hiddenSince = null;
let afk = false;

// Safe read-only telemetry (NEVER stores tokens, secrets, or clear invite codes).
const dbg = {
  state: 'disconnected',
  in_party: false,
  member_count: 0,
  hidden_since_ms: null,
  hidden_idle_ms: MAX_IDLE_MS,
  visible_idle_ms: MAX_IDLE_MS,
  afk: false,
  idle_disconnects: 0,
  rejoins: 0,
  worker_active: false,
  visibility: typeof document !== 'undefined' ? document.visibilityState : 'visible',
};

function computeIdleOverrideMs(key) {
  try {
    const raw = new URLSearchParams(window.location.search).get(key);
    if (!raw) return MAX_IDLE_MS;
    const parsed = Number(raw);
    if (!Number.isFinite(parsed)) return MAX_IDLE_MS;
    // Independent test overrides can only shorten either five-minute timer.
    return Math.max(MIN_IDLE_MS, Math.min(MAX_IDLE_MS, Math.floor(parsed)));
  } catch {
    return MAX_IDLE_MS;
  }
}

function stopVisibleTimer() {
  clearTimeout(visibleTimer);
  visibleTimer = null;
}

// Don't reallocate a timer on every mouse movement. Check the latest deadline
// when the old one fires, and reschedule only for the remaining time.
function armVisibleTimer() {
  if (visibleTimer !== null || !inSession || afk || hiddenSince !== null) return;
  visibleTimer = setTimeout(() => {
    visibleTimer = null;
    if (!inSession || hiddenSince !== null || afk) return;
    if (watching) visibleDeadline = Date.now() + visibleIdleMs;
    if (Date.now() < visibleDeadline) return armVisibleTimer();
    afk = dbg.afk = true;
    fireHeartbeatTick();
  }, Math.max(0, visibleDeadline - Date.now()));
}

function trustedActivity(event) {
  if (!event.isTrusted || !inSession || hiddenSince !== null || document.visibilityState !== 'visible') return;
  const now = Date.now();
  const resume = afk || (!watching && now >= visibleDeadline);
  if (resume && !afk) {
    // A frozen tab can deliver the first input before the overdue timer.
    afk = dbg.afk = true;
    fireHeartbeatTick();
  }
  visibleDeadline = now + visibleIdleMs;
  if (resume) {
    afk = dbg.afk = false;
    armVisibleTimer();
    onVisibleFn?.(now);
  }
}

function returnedToTab(now) {
  if (hiddenSince === null || document.visibilityState !== 'visible') return;
  hiddenSince = dbg.hidden_since_ms = null;
  afk = dbg.afk = false;
  visibleDeadline = now + visibleIdleMs;
  stopHiddenHeartbeat();
  armVisibleTimer();
  onVisibleFn?.(now);
}

function stopHiddenHeartbeat() {
  if (worker) {
    try {
      worker.postMessage({ cmd: 'stop' });
      worker.terminate();
    } catch {}
    worker = null;
  }
  if (workerUrl) {
    try {
      URL.revokeObjectURL(workerUrl);
    } catch {}
    workerUrl = null;
  }
  if (fallbackInterval !== null) {
    clearInterval(fallbackInterval);
    fallbackInterval = null;
  }
  dbg.worker_active = false;
}

function fireHeartbeatTick() {
  if (!onTimerTickFn) return;
  try {
    const shouldStop = !!onTimerTickFn(Date.now());
    if (shouldStop) {
      stopHiddenHeartbeat();
    }
  } catch {
    // Never leak exceptions from background timer.
  }
}

function startHiddenHeartbeat() {
  if (dbg.worker_active) return;
  // Open rooms run at 60 Hz during the first 30 seconds of hidden
  // time. Fifteen ticks per wake fit the bounded catch-up slice.
  const period = Math.min(250, Math.max(100, Math.floor(idleOverrideMs / 4)));
  workerPeriodMs = period;

  // Prefer a dedicated inline Blob Web Worker so background-tab rAF suspension and main-thread
  // timer throttling cannot stall the 5-minute idle disconnect.
  if (typeof Worker === 'function' && typeof Blob === 'function' && typeof URL !== 'undefined') {
    try {
      const src =
        'let t=null;' +
        'self.onmessage=function(e){' +
        'if(e.data&&e.data.cmd==="start"){if(t)clearInterval(t);t=setInterval(function(){self.postMessage(1);},e.data.ms||1500);}' +
        'else if(e.data&&e.data.cmd==="stop"){if(t){clearInterval(t);t=null;}}' +
        '};';
      workerUrl = URL.createObjectURL(new Blob([src], { type: 'application/javascript' }));
      worker = new Worker(workerUrl);
      worker.onmessage = () => fireHeartbeatTick();
      worker.onerror = () => {
        // Fallback to setInterval if worker fails under strict CSP.
        stopHiddenHeartbeat();
        fallbackInterval = setInterval(fireHeartbeatTick, workerPeriodMs);
        dbg.worker_active = true;
      };
      worker.postMessage({ cmd: 'start', ms: workerPeriodMs });
      dbg.worker_active = true;
      return;
    } catch {
      stopHiddenHeartbeat();
    }
  }

  fallbackInterval = setInterval(fireHeartbeatTick, workerPeriodMs);
  dbg.worker_active = true;
}

export function party_init(onHidden, onVisible, onTimerTick, onPageHide) {
  idleOverrideMs = computeIdleOverrideMs('party_idle_ms');
  visibleIdleMs = computeIdleOverrideMs('party_visible_idle_ms');
  dbg.hidden_idle_ms = idleOverrideMs;
  dbg.visible_idle_ms = visibleIdleMs;
  window.__artificers_party = dbg;
  onHiddenFn = onHidden;
  onVisibleFn = onVisible;
  onTimerTickFn = onTimerTick;
  onPageHideFn = onPageHide;
  if (installed) return;
  installed = true;
  if (party_is_hidden()) hiddenSince = dbg.hidden_since_ms = Date.now();
  for (const type of ['keydown', 'keyup', 'pointerdown', 'pointermove', 'pointerup',
      'touchstart', 'touchmove', 'touchend', 'wheel', 'input', 'paste']) {
    window.addEventListener(type, trustedActivity, { capture: true, passive: true });
  }

  document.addEventListener('visibilitychange', () => {
    const vis = document.visibilityState;
    dbg.visibility = vis;
    const now = Date.now();
    if (vis === 'hidden') {
      stopVisibleTimer();
      if (hiddenSince === null) hiddenSince = dbg.hidden_since_ms = now;
      try {
        if (onHiddenFn) {
          const needWorker = !!onHiddenFn(now);
          if (needWorker) {
            startHiddenHeartbeat();
          }
        }
      } catch {}
    } else if (vis === 'visible') {
      returnedToTab(now);
    }
  });

  window.addEventListener('pagehide', (e) => {
    if (!e.isTrusted) return;
    stopVisibleTimer();
    if (hiddenSince === null) hiddenSince = dbg.hidden_since_ms = Date.now();
    stopHiddenHeartbeat();
    try {
      if (onPageHideFn) onPageHideFn(Date.now());
    } catch {}
  });

  window.addEventListener('pageshow', (e) => {
    if (e.isTrusted && e.persisted) {
      dbg.visibility = document.visibilityState;
      returnedToTab(Date.now());
    }
  });
}

export function party_set_worker_active(active) {
  if (active && document.visibilityState === 'hidden') {
    startHiddenHeartbeat();
  } else if (!active) {
    stopHiddenHeartbeat();
  }
}

export function party_update_telemetry(state, inParty, memberCount, idleDisconnects, rejoins) {
  // Start once upon membership. A presence update, a heartbeat or an
  // automatic reconnect in the same session never counts as local input.
  if (!!inParty !== inSession) {
    inSession = !!inParty;
    afk = dbg.afk = false;
    if (inSession) {
      visibleDeadline = Date.now() + visibleIdleMs;
      armVisibleTimer();
    } else {
      stopVisibleTimer();
    }
  }
  // A foreground pump can reach the idle transition before the worker's
  // own tick. Release its timer in this same transition in both cases.
  if ((state === 'idle_hidden' || !inParty) && dbg.worker_active) stopHiddenHeartbeat();
  dbg.state = state;
  dbg.in_party = !!inParty;
  dbg.member_count = memberCount | 0;
  dbg.idle_disconnects = idleDisconnects | 0;
  dbg.rejoins = rejoins | 0;
}

export function party_now_ms() {
  return Date.now();
}

export function party_idle_ms() {
  return idleOverrideMs;
}

export function party_visible_idle_ms() {
  return visibleIdleMs;
}

export function party_is_suspended() {
  if (!inSession) return false;
  if (afk) return true;
  const now = Date.now();
  return hiddenSince === null ? !watching && now >= visibleDeadline : now - hiddenSince >= idleOverrideMs;
}

export function party_is_hidden() {
  return typeof document !== 'undefined' && document.visibilityState === 'hidden';
}

export function party_origin() {
  try {
    const o = window.location.origin;
    return o && o !== 'null' ? o : '';
  } catch {
    return '';
  }
}

// Consumes any staged invite from `web/index.html` or reads & immediately scrubs the current URL.
// Invite links carry `#p=<code>` (or `?party=<code>`) only (hub-spec §4.3); any stray `secret`
// query/fragment parameter is defensively scrubbed from the URL bar and never accepted.
export function party_take_url_invite() {
  try {
    if (typeof window.__artificers_take_party_invite === 'function') {
      const staged = window.__artificers_take_party_invite();
      if (staged) return staged;
    }
    const url = new URL(window.location.href);
    const sp = url.searchParams;
    const hp = new URLSearchParams((url.hash || '').replace(/^#/, ''));
    const code = sp.get('party') || sp.get('p') || hp.get('party') || hp.get('p') || '';
    let touched = false;
    for (const k of ['party', 'p', 'secret']) {
      if (sp.has(k)) {
        sp.delete(k);
        touched = true;
      }
      if (hp.has(k)) {
        hp.delete(k);
        touched = true;
      }
    }
    if (touched && window.history && typeof window.history.replaceState === 'function') {
      const nextSearch = sp.toString();
      const nextHash = hp.toString();
      url.search = nextSearch ? `?${nextSearch}` : '';
      url.hash = nextHash ? `#${nextHash}` : '';
      window.history.replaceState(null, '', url.href);
    }
    if (!code) return '';
    return JSON.stringify({ party: code });
  } catch {
    return '';
  }
}

export function party_storage_save(raw) {
  try {
    window.sessionStorage.setItem(STORAGE_KEY, raw);
  } catch {
    // A readable but non-writable store must not silently resume an old
    // invitation with a new display name when the page reloads.
    party_storage_clear();
  }
}

export function party_storage_load() {
  try {
    return window.sessionStorage.getItem(STORAGE_KEY) || '';
  } catch {
    return '';
  }
}

export function party_storage_clear() {
  try {
    window.sessionStorage.removeItem(STORAGE_KEY);
  } catch {}
}

// A relay that stops because nobody plays can miss a request that arrives in that moment, and the
// proxy then answers for it or drops it. The next request starts a relay, so ask once more.
async function postTwice(url, init) {
  const first = await fetch(url, init).catch((e) => { if (init.signal.aborted) throw e; });
  if (first && ![502, 503, 504].includes(first.status)) return first;
  await new Promise((r) => setTimeout(r, 1000));
  return fetch(url, init);
}

export function party_create_fetch(url) {
  createdResult = '';
  const seq = ++createSeq;
  const ctl = new AbortController();
  const timer = setTimeout(() => ctl.abort(), 8000);
  postTwice(url, { method: 'POST', cache: 'no-store', credentials: 'omit', signal: ctl.signal })
    .then(async (r) => {
      const t = await r.text();
      if (seq !== createSeq) return;
      createdResult = r.status === 201 ? `ok:${t}` : `http ${r.status}`;
    })
    .catch((e) => {
      if (seq !== createSeq) return;
      createdResult = `fetch failed: ${e && e.name ? e.name : 'network'}`;
    })
    .finally(() => clearTimeout(timer));
}

export function party_take_create() {
  const r = createdResult;
  createdResult = '';
  return r;
}
