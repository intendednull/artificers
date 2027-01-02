// Tabs of one browser share the stored seat, and one that loads must not take it from the one that plays. The playing
// page holds a Web Lock named after its seat. The browser lets go of it when the tab closes, reloads or crashes, and
// nobody has to ask a tab that is hidden or hangs. Without Web Locks every page may take the seat.
const NOTE = 'artificers.seat.tab';
const locks = globalThis.navigator?.locks;
let wanted = '', letGo = null;
/** 0 = may take the stored seat, 1 = another tab plays in it, 2 = not known yet. */
let answer = 0;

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
    locks.request(name, options, keep).catch((e) => done(!/^(Abort|Timeout)Error$/.test(e?.name)));
  });
}

export function seat_lock_hold(token) {
  const name = nameOf(token);
  if (!locks || wanted === name) return;
  seat_lock_release();
  wanted = name;
  try { sessionStorage.setItem(NOTE, name); } catch {}
  grab(name, {});
}

export function seat_lock_release() {
  try { if (wanted) sessionStorage.removeItem(NOTE); } catch {}
  wanted = '';
  letGo?.();
  letGo = null;
}

export const seat_lock_answer = () => answer;

// Asked as the scripts load, so that the answer is there before the game is.
async function ask() {
  let mine = false;
  try {
    wanted = nameOf(JSON.parse(localStorage.getItem('artificers.seat.v1')).token);
    mine = sessionStorage.getItem(NOTE) === wanted;
  } catch {}
  if (!wanted || !locks) return;
  answer = 2;
  let ours = await grab(wanted, { ifAvailable: true });
  // Before a reload this tab had it: the old page may take a moment to go. A duplicated tab waits in vain.
  if (!ours && mine) ours = await grab(wanted, { signal: AbortSignal.timeout(1000) });
  if (!ours) seat_lock_release();
  answer = ours ? 0 : 1;
}
ask();
