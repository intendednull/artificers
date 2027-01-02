// Each import is a page of one browser: they share `localStorage` and Node's own Web Locks.
import assert from 'node:assert/strict';
const SEAT = 'artificers.seat.v1';
const stored = new Map();
globalThis.localStorage = { getItem: (k) => stored.get(k) ?? null, setItem: (k, v) => stored.set(k, v) };
const A = 'ab'.repeat(16), B = 'cd'.repeat(16);
const store = (token) => localStorage.setItem(SEAT, JSON.stringify({ room: 'ABC234', token, origin: 'x' }));
let n = 0;
async function page() {
  const lock = await import('../crates/client/src/seat_lock.js?page=' + ++n);
  const from = performance.now();
  while (lock.seat_lock_answer() === 2) await new Promise((r) => setTimeout(r, 5));
  return { ms: performance.now() - from, answer: lock.seat_lock_answer(), hold: lock.seat_lock_hold, close: lock.seat_lock_release };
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
assert(second.ms > 900 && second.ms < 2000, `it gave the lock a second: ${second.ms} ms`);

// A reload, or a tab closed and opened again at once: the old page goes while the new one asks.
setTimeout(first.close, 150);
const again = await page();
assert.equal(again.answer, 0, 'back in the seat');
assert(again.ms < 600, 'as soon as the old page has gone');
assert.equal((await page()).answer, 1, 'and it holds the seat from the start');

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
assert(reopened.ms < 100, 'at once');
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
const limit = AbortSignal.timeout;
AbortSignal.timeout = undefined;
assert.equal((await page()).answer, 0, 'locks without a limit to the wait');
AbortSignal.timeout = limit;
localStorage.getItem = () => { throw Error('denied'); };
assert.equal((await page()).answer, 0);
console.log('One tab per seat: idle, reloaded, reopened and lockless tabs');
