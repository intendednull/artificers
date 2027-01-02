// Tabs of one browser share the stored seat, and one that loads must not take it from the one that plays. The playing
// page holds a Web Lock named after its seat. The browser lets go of it when the tab closes, reloads or crashes, and
// nobody has to ask a tab that is hidden or hangs. Without Web Locks every page may take the seat.
const locks = globalThis.navigator?.locks;
let wanted = '', letGo = null;
/** 0 = this page has the seat, 1 = another tab plays in it, 2 = the browser has not said yet. */
let answer = 0;
/** Frames for which the browser has not answered at all. It counts no more once it has. */
let silent = 0;
/** Another tab took the seat from this page on purpose. */
let stolen = false;
/** Another tab took, changed or forgot the stored seat. */
let changed = false;
globalThis.addEventListener?.('storage', (e) => { changed ||= !e.key || e.key === 'artificers.seat.v1'; });
// A page that slept for the back button heard nothing of it.
globalThis.addEventListener?.('pageshow', (e) => { changed ||= e.persisted; });

export function seat_changed() {
  const was = changed;
  changed = false;
  return was;
}

// The names of locks can be listed, so the token stays out of them.
function nameOf(token) {
  let a = 0xdeadbeef, b = 0x41c6ce57;
  for (const c of token) {
    a = Math.imul(a ^ c.charCodeAt(0), 2654435761);
    b = Math.imul(b ^ c.charCodeAt(0), 1597334677);
  }
  return 'artificers.seat.' + (a >>> 0).toString(36) + '.' + (b >>> 0).toString(36);
}

/** Whether the lock is ours, as soon as that is clear. Kept until `letGo`. */
function grab(name, options) {
  return new Promise((done) => {
    let held = false;
    const keep = (lock) => {
      held = !!lock;
      done(!!lock);
      // Nobody may want it any more by the time it comes.
      if (lock && wanted === name) return new Promise((release) => { letGo = release; });
    };
    // A browser that forbids locks here is as good as one without.
    const fail = (e) => {
      const taken = held || e?.name === 'AbortError';
      done(!taken);
      if (taken && wanted === name) { stolen = true; letGo = null; }
    };
    try { locks.request(name, options, keep).catch(fail); } catch (e) { fail(e); }
  });
}

// The page of a tab that was just closed or reloaded may take a moment more to go. No time limit decides here: this
// page can freeze for seconds as the game starts, and a limit would be up before a free lock could arrive.
async function question(name) {
  for (let k = 0; k < 5 && wanted === name; k++) {
    if (k) await new Promise((next) => setTimeout(next, 100));
    const ours = await grab(name, { ifAvailable: true });
    if (wanted === name) silent = null;
    if (ours) return 0;
  }
  return 1;
}

/** For the very token that is about to be used, again on every frame until there is an answer. */
export function seat_lock_ask(token) {
  const name = nameOf(token);
  if (!locks) return 0;
  if (wanted !== name) {
    seat_lock_release();
    wanted = name;
    answer = 2;
    silent = 0;
    question(name).then((a) => { if (wanted === name && answer === 2) answer = a; });
  } else if (answer === 2 && silent !== null && ++silent > 150) answer = 0; // a browser that never says
  return answer;
}

/**
 * The room has let this page in. `take`: the player asked for it, also from a tab that plays; that one loses the lock
 * and hears of it that way. Not before: if the room can't be reached, the other tab plays on and must keep its lock.
 */
export function seat_lock_hold(token, take) {
  const name = nameOf(token);
  // Wanted is not held: a page that got no answer took the seat without the lock. One that lost it to another tab
  // must not ask again before it has given up the seat.
  if (!locks || (wanted === name && (letGo || stolen))) return;
  seat_lock_release();
  wanted = name;
  grab(name, take ? { steal: true } : {});
}

export function seat_has_locks() {
  return !!locks;
}

export function seat_stolen() {
  return stolen;
}

export function seat_lock_release() {
  wanted = '';
  stolen = false;
  letGo?.();
  letGo = null;
}
