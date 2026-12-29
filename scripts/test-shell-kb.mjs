#!/usr/bin/env node
// Unit test for crates/client/src/shell.js (#artificers-kb-bar queue coalescing & closeKbBar flush, P1-2).
import assert from 'node:assert/strict';

function makeElement(id) {
  const listeners = new Map();
  const attrs = new Map();
  return {
    id,
    dataset: {},
    style: {},
    value: '',
    hidden: false,
    textContent: '',
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
    },
    dispatch(type, ev = {}) {
      ev.preventDefault ??= () => {};
      ev.stopPropagation ??= () => {};
      for (const fn of listeners.get(type) ?? []) fn(ev);
    },
    setAttribute(k, v) { attrs.set(k, String(v)); },
    getAttribute(k) { return attrs.get(k) ?? null; },
    closest(sel) {
      if (sel === '#artificers-kb-bar' && (id === 'artificers-kb-bar' || id.startsWith('artificers-kb-'))) {
        return this;
      }
      return null;
    },
    focus() { globalThis.document.activeElement = this; },
    blur() {
      if (globalThis.document.activeElement === this) {
        globalThis.document.activeElement = null;
        this.dispatch('blur');
      }
    },
    setSelectionRange() {},
    getBoundingClientRect() { return { left: 0, top: 0, width: 844, height: 390 }; },
  };
}

const bar = makeElement('artificers-kb-bar');
const label = makeElement('artificers-kb-label');
const input = makeElement('artificers-kb-input');
const paste = makeElement('artificers-kb-paste');
const done = makeElement('artificers-kb-done');
const canvas = makeElement('artificers');
const byId = new Map([
  ['artificers-kb-bar', bar],
  ['artificers-kb-label', label],
  ['artificers-kb-input', input],
  ['artificers-kb-paste', paste],
  ['artificers-kb-done', done],
  ['artificers', canvas],
]);

const winListeners = new Map();
const docListeners = new Map();
let computedStyleCalls = 0;
let mockSafePadding = { paddingTop: '0px', paddingRight: '0px', paddingBottom: '0px', paddingLeft: '0px' };
globalThis.window = {
  innerWidth: 844,
  innerHeight: 390,
  location: { search: '?layout=compact_touch', hash: '' },
  addEventListener(type, fn) {
    if (!winListeners.has(type)) winListeners.set(type, []);
    winListeners.get(type).push(fn);
  },
  getComputedStyle() {
    computedStyleCalls++;
    return mockSafePadding;
  },
  matchMedia() {
    return { matches: true, addEventListener() {} };
  },
};
globalThis.document = {
  body: { appendChild() {} },
  activeElement: null,
  visibilityState: 'visible',
  getElementById(id) { return byId.get(id) ?? null; },
  createElement(tag) { return makeElement(tag); },
  addEventListener(type, fn) {
    if (!docListeners.has(type)) docListeners.set(type, []);
    docListeners.get(type).push(fn);
  },
};
let nowMs = 1000;
Object.defineProperty(globalThis, 'performance', {
  configurable: true,
  value: { now: () => nowMs },
});

const shell = await import('../crates/client/src/shell.js');
shell.shell_init('__artificers_ui', () => {});
shell.shell_publish_targets(JSON.stringify({
  win_w: 844,
  win_h: 390,
  inputs: [{ id: 'input.p2p.invite_code', label: 'Invite Code', value: '', code: true, x: 10, y: 10, w: 300, h: 40 }],
  share: null,
}));

function tapInput() {
  nowMs += 200;
  for (const fn of winListeners.get('pointerup') ?? []) {
    fn({ pointerType: 'touch', clientX: 50, clientY: 25, target: canvas });
  }
}

// Test 1: 220-character rapid input burst before Bevy drains the queue must coalesce with 0 truncation.
tapInput();
assert.equal(bar.dataset.open, '1');
const longInvite = `#p2p=arp1-invite-${'A1b2C3d4E5'.repeat(20)}XYZ`;
assert.equal(longInvite.length, 220);

for (let i = 1; i <= longInvite.length; i++) {
  input.value = longInvite.slice(0, i);
  input.dispatch('input');
}
done.dispatch('click');

const events1 = JSON.parse(shell.shell_drain_events());
assert.equal(events1.length, 3, `expected coalesced [focus, type, blur], got ${events1.length} events`);
assert.deepEqual(events1[0], { kind: 'focus', id: 'input.p2p.invite_code' });
assert.deepEqual(events1[1], { kind: 'type', id: 'input.p2p.invite_code', text: longInvite });
assert.deepEqual(events1[2], { kind: 'blur' });
assert.equal(bar.dataset.open, undefined);

// Test 2: closeKbBar (Done button) must explicitly flush final input.value before blur even without an `input` event.
tapInput();
assert.equal(bar.dataset.open, '1');
const directCode = `arp1-answer-${'Z9y8X7w6V5'.repeat(21)}`;
assert.equal(directCode.length, 222);
input.value = `${directCode}\n`; // also verify single-line sanitisation
done.dispatch('click');

const events2 = JSON.parse(shell.shell_drain_events());
assert.deepEqual(events2, [
  { kind: 'focus', id: 'input.p2p.invite_code' },
  { kind: 'type', id: 'input.p2p.invite_code', text: directCode },
  { kind: 'blur' },
]);

// Test 3: single-spell links accept long emitter sequences up to the UI's
// fragment cap. Oversized input only forwards an empty rejection marker.
window.history = {
  replaceState(state, title, href) {
    window.location = new URL(href);
  },
};
for (const fragment of [
  '#spell=1.ball.dig' + '.range_up'.repeat(30),
  '#spell=1.ball'.padEnd(4096, 'x'),
  '#spell=1.ball'.padEnd(4097, 'x'),
]) {
  window.location = new URL('https://example.org/' + fragment);
  for (const listener of winListeners.get('hashchange')) listener();
  assert.equal(window.location.hash, '');
  assert.deepEqual(JSON.parse(shell.shell_drain_events()), [
    {kind: 'try_spell', fragment: fragment.length <= 4096 ? fragment : ''},
  ]);
}

// Test 4: env/safe-area only re-measures on resize, orientationchange, or returning to visible,
// never on idle frames.
assert.equal(computedStyleCalls, 1, 'shell_init measures safe area once');
assert.equal(shell.shell_env_dirty(), true, 'env starts dirty for initial sync');
const env0 = JSON.parse(shell.shell_env_json());
assert.deepEqual(env0.safe_area, { top: 0, right: 0, bottom: 0, left: 0 });
assert.equal(shell.shell_env_dirty(), false, 'env_json clears dirty flag');
for (let i = 0; i < 10; i++) {
  assert.equal(shell.shell_env_dirty(), false);
}
assert.equal(computedStyleCalls, 1, 'idle frames must not call getComputedStyle');

mockSafePadding = { paddingTop: '0px', paddingRight: '44px', paddingBottom: '21px', paddingLeft: '44px' };
for (const fn of winListeners.get('resize') ?? []) fn();
assert.equal(shell.shell_env_dirty(), true);
assert.equal(computedStyleCalls, 2);
assert.deepEqual(JSON.parse(shell.shell_env_json()).safe_area, { top: 0, right: 44, bottom: 21, left: 44 });
assert.equal(shell.shell_env_dirty(), false);

mockSafePadding = { paddingTop: '12px', paddingRight: '0px', paddingBottom: '0px', paddingLeft: '0px' };
for (const fn of winListeners.get('orientationchange') ?? []) fn();
assert.equal(shell.shell_env_dirty(), true);
assert.equal(computedStyleCalls, 3);
assert.deepEqual(JSON.parse(shell.shell_env_json()).safe_area, { top: 12, right: 0, bottom: 0, left: 0 });

document.visibilityState = 'hidden';
for (const fn of docListeners.get('visibilitychange') ?? []) fn();
assert.equal(shell.shell_env_dirty(), false, 'hiding tab must not re-measure safe area');
assert.equal(computedStyleCalls, 3);
shell.shell_drain_events();

mockSafePadding = { paddingTop: '0px', paddingRight: '59px', paddingBottom: '0px', paddingLeft: '59px' };
document.visibilityState = 'visible';
for (const fn of docListeners.get('visibilitychange') ?? []) fn();
assert.equal(shell.shell_env_dirty(), true, 'returning to visible re-measures safe area');
assert.equal(computedStyleCalls, 4);
assert.deepEqual(JSON.parse(shell.shell_env_json()).safe_area, { top: 0, right: 59, bottom: 0, left: 59 });

console.log('PASS test-shell-kb.mjs: burst coalescing, final-value flush, spell links and env caching');
