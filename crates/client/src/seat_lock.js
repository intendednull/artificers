// Tabs of one browser share the stored seat, and one that loads must not take it from the one that plays. The playing
// page holds a Web Lock named after its seat. The browser lets go of it when the tab closes, reloads or crashes, and
// nobody has to ask a tab that is hidden or hangs. Without Web Locks every page may take the seat.
const locks = globalThis.navigator?.locks;
let wanted = '', letGo = null;
/** 0 = this page has the seat, 1 = another tab plays in it, 2 = the browser has not said yet. */
let answer = 0, frames = 0;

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
    const keep = (lock) => {
      done(!!lock);
      // Nobody may want it any more by the time it comes.
      if (lock && wanted === name) return new Promise((release) => { letGo = release; });
    };
    // A browser that forbids locks here is as good as one without.
    try { locks.request(name, options, keep).catch(() => done(true)); } catch { done(true); }
  });
}

// The page of a tab that was just closed or reloaded may take a moment more to go. No time limit decides here: this
// page can freeze for seconds as the game starts, and a limit would be up before a free lock could arrive.
async function question(name) {
  for (let k = 0; k < 5 && wanted === name; k++) {
    if (k) await new Promise((next) => setTimeout(next, 100));
    if (await grab(name, { ifAvailable: true })) return 0;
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
    frames = 0;
    question(name).then((a) => { if (wanted === name && answer === 2) answer = a; });
  } else if (answer === 2 && ++frames > 150) answer = 0; // a browser that never says
  return answer;
}

export function seat_lock_hold(token) {
  const name = nameOf(token);
  if (!locks || wanted === name) return;
  seat_lock_release();
  wanted = name;
  grab(name, {});
}

export function seat_lock_release() {
  wanted = '';
  letGo?.();
  letGo = null;
}

// A page that was left can sleep on for the back button, and would keep the seat from the one that replaces it.
globalThis.addEventListener?.('pagehide', () => {
  letGo?.();
  letGo = null;
});
globalThis.addEventListener?.('pageshow', (e) => { if (e.persisted && wanted) grab(wanted, {}); });
