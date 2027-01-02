// Each import is a page of one browser: they share `localStorage` and Node's own Web Locks. A tab has its session.
import assert from 'node:assert/strict';
const SEAT = 'artificers.seat.v1';
const storage = (from = []) => {
  const m = new Map(from);
  return { m, getItem: (k) => m.get(k) ?? null, setItem: (k, v) => m.set(k, String(v)), removeItem: (k) => m.delete(k) };
};
globalThis.localStorage = storage();
const A = 'ab'.repeat(16), B = 'cd'.repeat(16);
const store = (token) => localStorage.setItem(SEAT, JSON.stringify({ room: 'ABC234', token, origin: 'x' }));
let n = 0;
async function page(session = storage()) {
  globalThis.sessionStorage = session;
  const lock = await import('../crates/client/src/seat_lock.js?page=' + ++n);
  const from = performance.now();
  while (lock.seat_lock_answer() === 2) await new Promise((r) => setTimeout(r, 5));
  // The functions read the global, which has to be this tab's whenever one of them runs.
  const as = (f) => (...a) => { globalThis.sessionStorage = session; return f(...a); };
  return { session, ms: performance.now() - from, answer: lock.seat_lock_answer(), hold: as(lock.seat_lock_hold), close: as(lock.seat_lock_release) };
}
const settle = () => new Promise((r) => setTimeout(r, 20));
const names = async () => (await navigator.locks.query()).held.map((l) => l.name);

const first = await page();
assert.equal(first.answer, 0, 'nothing is stored');
first.hold(A); store(A);
await settle();
assert(!(await names()).some((l) => l.includes(A)), 'the token is in no name');
const second = await page();
assert.equal(second.answer, 1, 'an idle tab leaves the seat alone');
assert(second.ms < 300, 'and need not wait');
const copy = await page(storage(first.session.m));
assert.equal(copy.answer, 1, 'nor does a copy of the tab take it');
assert(copy.ms > 900 && copy.ms < 2000, `it waited for ${copy.ms} ms`);

// A reload: the old page goes while the new one asks. Its note outlives it.
const noted = storage(first.session.m);
setTimeout(() => first.close(), 150);
const again = await page(noted);
assert.equal(again.answer, 0, 'the reloaded tab returns to its seat');
assert(again.ms < 600);
assert.equal((await page()).answer, 1, 'and holds it from the start');

// Another seat in the same tab, which is the one that is stored now. Only that one is taken.
again.hold(B);
await settle();
assert.equal((await page()).answer, 0, 'the old seat is free');
store(B);
assert.equal((await page()).answer, 1);
again.close();
await settle();
const reopened = await page();
assert.equal(reopened.answer, 0, 'a browser that was closed comes back to the seat');
reopened.close();

// Browsers without locks, or that forbid them, and storage that cannot be read: as before.
const real = globalThis.navigator;
const withNavigator = async (value) => {
  Object.defineProperty(globalThis, 'navigator', { value, configurable: true });
  const p = await page();
  p.hold(B); p.close();
  return p.answer;
};
assert.equal(await withNavigator({}), 0);
assert.equal(await withNavigator({ locks: { request: async () => { throw new DOMException('no', 'SecurityError'); } } }), 0);
Object.defineProperty(globalThis, 'navigator', { value: real, configurable: true });
localStorage.getItem = () => { throw Error('denied'); };
assert.equal((await page()).answer, 0);
console.log('One tab per seat: idle, copied, reloaded, reopened and lockless tabs');
