// Tabs of one browser share the stored seat, and one that loads must not take it from the one that plays. The playing
// page holds a Web Lock named after its seat. The browser lets go of it when the tab closes, reloads or crashes, and
// nobody has to ask a tab that is hidden or hangs. Without Web Locks every page may take the seat.
// The first browsers with locks could not limit the wait for one.
const locks = globalThis.AbortSignal?.timeout && globalThis.navigator?.locks;
// The page of a tab that was just closed or reloaded has had the time in which this one loaded, and this much more.
const WAIT_MS = 500;
let wanted = '', letGo = null;
/** 0 = this page has the seat, 1 = another tab plays in it, 2 = the browser has not said yet. */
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
function grab(name, limited) {
  return new Promise((done) => {
    const keep = (lock) => {
      done(!!lock);
      // Nobody may want it any more by the time it comes.
      if (lock && wanted === name) return new Promise((release) => { letGo = release; });
    };
    // A browser that forbids locks here, or never answers, is as good as one without.
    try {
      const options = limited ? { signal: AbortSignal.timeout(WAIT_MS) } : {};
      locks.request(name, options, keep).catch((e) => done(!/^(Abort|Timeout)Error$/.test(e?.name)));
      if (limited) setTimeout(done, 2 * WAIT_MS, true);
    } catch { done(true); }
  });
}

/** For the very token that is about to be used, again on every frame until there is an answer. */
export function seat_lock_ask(token) {
  const name = nameOf(token);
  if (!locks) return 0;
  if (wanted !== name) {
    seat_lock_release();
    wanted = name;
    answer = 2;
    grab(name, true).then((ours) => { if (wanted === name) answer = ours ? 0 : 1; });
  }
  return answer;
}

export function seat_lock_hold(token) {
  const name = nameOf(token);
  if (!locks || wanted === name) return;
  seat_lock_release();
  wanted = name;
  grab(name, false);
}

export function seat_lock_release() {
  wanted = '';
  letGo?.();
  letGo = null;
}
