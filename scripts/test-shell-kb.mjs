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

// Test 4: env/safe-area measures in shell_env_json() (never in event handlers), emits JSON only
// when values change, reacts immediately to resize/orientation/fullscreen/pageshow/visibility
// events, and always re-checks within 250 ms so late or eventless inset updates never stick.
assert.equal(computedStyleCalls, 0, 'shell_init defers measurement to shell_env_json()');
assert.equal(shell.shell_env_dirty(), true, 'env starts due for initial sync');
const env0 = JSON.parse(shell.shell_env_json());
assert.deepEqual(env0.safe_area, { top: 0, right: 0, bottom: 0, left: 0 });
assert.equal(computedStyleCalls, 1);
assert.equal(shell.shell_env_dirty(), false, 'env_json clears due flag');

// Idle frames under 250 ms do not check or call getComputedStyle.
for (let i = 0; i < 10; i++) {
  nowMs += 20;
  assert.equal(shell.shell_env_dirty(), false);
}
assert.equal(computedStyleCalls, 1, 'idle frames under 250 ms must not call getComputedStyle');

// At >= 250 ms with unchanged insets: re-measures, but emits empty string (no JSON to Rust).
nowMs += 50; // total +250 ms since last measure
assert.equal(shell.shell_env_dirty(), true);
assert.equal(shell.shell_env_json(), '', 'unchanged env must not send JSON to Rust');
assert.equal(computedStyleCalls, 2);
assert.equal(shell.shell_env_dirty(), false);

// Event handlers mark due without calling getComputedStyle inside the handler.
mockSafePadding = { paddingTop: '0px', paddingRight: '44px', paddingBottom: '21px', paddingLeft: '44px' };
for (const fn of winListeners.get('resize') ?? []) fn();
assert.equal(computedStyleCalls, 2, 'resize handler must not call getComputedStyle directly');
assert.equal(shell.shell_env_dirty(), true);
assert.deepEqual(JSON.parse(shell.shell_env_json()).safe_area, { top: 0, right: 44, bottom: 21, left: 44 });
assert.equal(computedStyleCalls, 3);

// fullscreenchange, webkitfullscreenchange, pageshow, and visibilitychange (visible) all trigger re-check.
for (const [label, fire, pad, expected] of [
  [
    'fullscreenchange',
    () => (docListeners.get('fullscreenchange') ?? []).forEach((fn) => fn()),
    { paddingTop: '10px', paddingRight: '0px', paddingBottom: '0px', paddingLeft: '0px' },
    { top: 10, right: 0, bottom: 0, left: 0 },
  ],
  [
    'webkitfullscreenchange',
    () => (docListeners.get('webkitfullscreenchange') ?? []).forEach((fn) => fn()),
    { paddingTop: '0px', paddingRight: '20px', paddingBottom: '0px', paddingLeft: '20px' },
    { top: 0, right: 20, bottom: 0, left: 20 },
  ],
  [
    'pageshow',
    () => (winListeners.get('pageshow') ?? []).forEach((fn) => fn()),
    { paddingTop: '0px', paddingRight: '34px', paddingBottom: '0px', paddingLeft: '34px' },
    { top: 0, right: 34, bottom: 0, left: 34 },
  ],
]) {
  mockSafePadding = pad;
  const beforeCalls = computedStyleCalls;
  fire();
  assert.equal(computedStyleCalls, beforeCalls, `${label} handler must not call getComputedStyle`);
  assert.equal(shell.shell_env_dirty(), true, `${label} must mark env due`);
  assert.deepEqual(JSON.parse(shell.shell_env_json()).safe_area, expected, `${label} updates safe area`);
  assert.equal(computedStyleCalls, beforeCalls + 1);
}

// Hiding tab must not trigger env check; returning to visible does.
document.visibilityState = 'hidden';
for (const fn of docListeners.get('visibilitychange') ?? []) fn();
assert.equal(shell.shell_env_dirty(), false, 'hiding tab must not mark env due');
shell.shell_drain_events();
mockSafePadding = { paddingTop: '0px', paddingRight: '48px', paddingBottom: '0px', paddingLeft: '48px' };
document.visibilityState = 'visible';
for (const fn of docListeners.get('visibilitychange') ?? []) fn();
assert.equal(shell.shell_env_dirty(), true);
assert.deepEqual(JSON.parse(shell.shell_env_json()).safe_area, { top: 0, right: 48, bottom: 0, left: 48 });

// Late inset update after orientationchange: orientationchange fires before browser updates CSS
// insets; the immediate check sees old values (no JSON), then the browser updates insets 100 ms
// later with no second event -> arrives within 250 ms.
for (const fn of winListeners.get('orientationchange') ?? []) fn();
assert.equal(shell.shell_env_dirty(), true);
nowMs += 16;
assert.equal(shell.shell_env_json(), '', 'pre-update orientationchange check sends no JSON');
assert.equal(shell.shell_env_dirty(), false);
nowMs += 100;
mockSafePadding = { paddingTop: '0px', paddingRight: '59px', paddingBottom: '12px', paddingLeft: '59px' };
assert.equal(shell.shell_env_dirty(), false, 'still within 250 ms window');
nowMs += 150; // 250 ms after the last measurement (150 ms after the late inset change)
assert.equal(shell.shell_env_dirty(), true, 'periodic 250 ms recheck catches late orientationchange insets');
assert.deepEqual(
  JSON.parse(shell.shell_env_json()).safe_area,
  { top: 0, right: 59, bottom: 12, left: 59 },
  'late orientationchange insets arrive within 250 ms',
);

// Eventless inset change: insets change with no DOM event at all -> arrives within 250 ms.
nowMs += 50;
mockSafePadding = { paddingTop: '6px', paddingRight: '18px', paddingBottom: '6px', paddingLeft: '18px' };
assert.equal(shell.shell_env_dirty(), false);
nowMs += 200; // 250 ms since last measurement (200 ms after the eventless change)
assert.equal(shell.shell_env_dirty(), true, 'periodic 250 ms recheck catches eventless inset change');
assert.deepEqual(
  JSON.parse(shell.shell_env_json()).safe_area,
  { top: 6, right: 18, bottom: 6, left: 18 },
  'eventless inset change arrives within 250 ms',
);

console.log('PASS test-shell-kb.mjs: burst coalescing, final-value flush, spell links and env caching');
