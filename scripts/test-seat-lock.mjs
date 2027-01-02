// Each import is a page of one browser with Node's own Web Locks.
import assert from 'node:assert/strict';
const A = 'ab'.repeat(16), B = 'cd'.repeat(16);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let n = 0;
const page = async () => {
  const lock = await import('../crates/client/src/seat_lock.js?page=' + ++n);
  return { ask: lock.seat_lock_ask, hold: lock.seat_lock_hold, steal: (token) => lock.seat_lock_hold(token, true), changed: lock.seat_changed, close: lock.seat_lock_release, locks: lock.seat_has_locks, stolen: lock.seat_stolen };
};
/** As the game does: on every frame, for the token in the storage at that moment. */
async function decide(p, token) {
  const from = performance.now();
  for (;;) {
    const answer = p.ask(typeof token === 'function' ? token() : token);
    if (answer !== 2) return { answer, ms: performance.now() - from };
    assert(performance.now() - from < 3000, 'no answer at all');
    await sleep(10);
  }
}
const names = async () => (await navigator.locks.query()).held.map((l) => l.name);

const player = await page();
player.hold(A);
await sleep(20);
assert((await names()).length === 1 && !(await names())[0].includes(A), 'one lock, without the token in its name');
const second = await page();
let d = await decide(second, A);
assert.equal(d.answer, 1, 'an idle tab leaves the seat alone');
assert(d.ms > 400 && d.ms < 1000, `after ${d.ms} ms`);
second.close();

// A page that loads asks for nothing. One that watches or has a direct invitation is never in the way of a reload.
await page();
const all = await navigator.locks.query();
assert.deepEqual([all.held.length, all.pending.length], [1, 0]);

// The player changes rooms while another tab asks for the old seat: the answer counts for the new one.
let stored = A;
const third = await page();
const asking = decide(third, () => stored);
await sleep(100);
player.close(); player.hold(B); stored = B;
d = await asking;
assert.equal(d.answer, 1, 'the seat of the room the player went to');
third.close();
await sleep(20);
assert.equal((await names()).length, 1, 'nothing is left of the first question');

// A reload, or a tab closed and opened again at once: the old page goes while the new one asks.
setTimeout(player.close, 200);
const again = await page();
d = await decide(again, B);
assert.equal(d.answer, 0, 'back in the seat');
assert(d.ms < 400, 'as soon as the old page has gone');
again.hold(B);
assert.equal((await decide(await page(), B)).answer, 1, 'and it holds the seat');
again.close(); again.hold(B); again.close(); again.hold(B);
await sleep(20);
assert.equal((await names()).length, 1, 'left and taken again in one frame');
again.close();
await sleep(20);
assert.equal((await names()).length, 0);
const reopened = await page();
d = await decide(reopened, B);
assert(d.answer === 0 && d.ms < 100, 'a browser that was closed is back at once');
reopened.close();
await sleep(20);

// The page freezes as the game starts. That must neither lose a free seat nor take one from another tab.
const freeze = (ms) => { for (const end = performance.now() + ms; performance.now() < end;); };
const frozen = await page();
assert.equal(frozen.ask(A), 2);
freeze(800);
assert.equal((await decide(frozen, A)).answer, 0, 'a free seat after a freeze');
const late = await page();
assert.equal(late.ask(A), 2);
freeze(800);
assert.equal((await decide(late, A)).answer, 1, 'a taken one after a freeze');
frozen.close();
await sleep(20);

// Frames far faster than the pauses between the questions: a tab that was told no must not count itself free.
await sleep(20);
const holder = await page();
holder.hold(A);
await sleep(20);
const fast = await page();
let asked = 0, said = fast.ask(A);
await sleep(20); // the first no has come
while ((said = fast.ask(A)) === 2) { asked++; await new Promise(setImmediate); }
assert.equal(said, 1, `free after ${asked} frames`);
assert(asked > 1000, `only ${asked} frames`);
fast.close(); holder.close();
await sleep(20);

// A player who wants to go on in another tab. The first one hears of it, and can take the seat back the same way.
const first = await page(), other = await page();
first.hold(A);
await sleep(20);
for (const [taker, loser] of [[other, first], [first, other]]) {
  taker.steal(A);
  await sleep(20);
  assert.deepEqual([taker.stolen(), loser.stolen()], [false, true]);
  // The room's answer to the one that lost arrives too late: it must neither forget that nor queue for the lock.
  loser.hold(A);
  await sleep(20);
  assert(loser.stolen(), 'still stolen');
  assert.equal((await navigator.locks.query()).pending.length, 0);
  taker.hold(A); // after Welcome
  loser.close();
  await sleep(20);
  assert.deepEqual([taker.stolen(), loser.stolen(), (await names()).length], [false, false, 1]);
  assert.equal((await decide(await page(), A)).answer, 1, 'and it holds the seat');
}
first.close();
other.steal(A); // nobody has it
await sleep(20);
other.hold(A);
assert.equal((await names()).length, 1);
other.close();
await sleep(20);
assert.deepEqual([first.stolen(), other.stolen(), (await names()).length], [false, false, 0], 'given up is not stolen');

// A page that slept for the back button missed what other tabs did.
const listeners = {};
globalThis.addEventListener = (type, f) => { listeners[type] = f; };
const sleeper = await page();
delete globalThis.addEventListener;
for (const [type, event, is] of [['storage', { key: 'else' }, false], ['storage', { key: 'artificers.seat.v1' }, true], ['storage', { key: null }, true],
  ['pageshow', { persisted: false }, false], ['pageshow', { persisted: true }, true]]) {
  listeners[type]?.(event);
  assert.equal(sleeper.changed(), is, `${type} ${JSON.stringify(event)}`);
  assert.equal(sleeper.changed(), false, 'told once');
}

// The browser never says whether the lock is free, so the page takes the seat. It still has to hold the lock.
const real = globalThis.navigator, ask = real.locks.request.bind(real.locks);
Object.defineProperty(globalThis, 'navigator', { configurable: true, value: { locks: {
  request: (name, options, f) => (options.ifAvailable ? new Promise(() => {}) : ask(name, options, f)) } } });
const unsure = await page();
assert.equal((await decide(unsure, A)).answer, 0);
unsure.hold(A);
Object.defineProperty(globalThis, 'navigator', { value: real, configurable: true });
await sleep(20);
assert.equal((await names()).length, 1, 'the seat is taken and its lock is held');
assert.equal((await decide(await page(), A)).answer, 1, 'so that the next tab leaves it alone');
unsure.close();

// Without locks, or with ones that refuse, throw or never answer, every page gets to its seat.
const requests = {
  none: undefined,
  refuse: async () => { throw new DOMException('no', 'SecurityError'); },
  throw: () => { throw new Error('at once'); },
  silent: () => new Promise(() => {}),
};
for (const [why, request] of Object.entries(requests)) {
  Object.defineProperty(globalThis, 'navigator', { value: request ? { locks: { request } } : {}, configurable: true });
  const p = await page();
  assert.equal((await decide(p, A)).answer, 0, why);
  assert.equal(p.locks(), why !== 'none');
  p.hold(B);
  p.steal(B);
  await sleep(5);
  assert.equal(p.stolen(), false, why);
  p.close();
}
// Stolen before the page was told that it had the lock.
Object.defineProperty(globalThis, 'navigator', { value: { locks: { request: async () => { throw new DOMException('', 'AbortError'); } } }, configurable: true });
const robbed = await page();
robbed.hold(A);
await sleep(5);
assert(robbed.stolen());
robbed.close();
assert.equal((await decide(robbed, A)).answer, 1, 'another tab has it');
Object.defineProperty(globalThis, 'navigator', { value: real, configurable: true });
console.log('One tab per seat: idle, changed, reloaded, reopened, frozen and lockless tabs');
process.exit(0);
