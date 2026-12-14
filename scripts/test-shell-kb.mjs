#!/usr/bin/env node
// Unit test for crates/client/src/shell.js (#runebreak-kb-bar queue coalescing & closeKbBar flush, P1-2).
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
      if (sel === '#runebreak-kb-bar' && (id === 'runebreak-kb-bar' || id.startsWith('runebreak-kb-'))) {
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

const bar = makeElement('runebreak-kb-bar');
const label = makeElement('runebreak-kb-label');
const input = makeElement('runebreak-kb-input');
const paste = makeElement('runebreak-kb-paste');
const done = makeElement('runebreak-kb-done');
const canvas = makeElement('runebreak');
const byId = new Map([
  ['runebreak-kb-bar', bar],
  ['runebreak-kb-label', label],
  ['runebreak-kb-input', input],
  ['runebreak-kb-paste', paste],
  ['runebreak-kb-done', done],
  ['runebreak', canvas],
]);

const winListeners = new Map();
globalThis.window = {
  innerWidth: 844,
  innerHeight: 390,
  location: { search: '?layout=compact_touch' },
  addEventListener(type, fn) {
    if (!winListeners.has(type)) winListeners.set(type, []);
    winListeners.get(type).push(fn);
  },
  getComputedStyle() {
    return { paddingTop: '0px', paddingRight: '0px', paddingBottom: '0px', paddingLeft: '0px' };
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
  addEventListener() {},
};
let nowMs = 1000;
Object.defineProperty(globalThis, 'performance', {
  configurable: true,
  value: { now: () => nowMs },
});

const shell = await import('../crates/client/src/shell.js');
shell.shell_init('__runebreak_ui', () => {});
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
const longInvite = `#p2p=rbp1-invite-${'A1b2C3d4E5'.repeat(20)}XYZ`;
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
const directCode = `rbp1-answer-${'Z9y8X7w6V5'.repeat(21)}`;
assert.equal(directCode.length, 222);
input.value = `${directCode}\n`; // also verify single-line sanitisation
done.dispatch('click');

const events2 = JSON.parse(shell.shell_drain_events());
assert.deepEqual(events2, [
  { kind: 'focus', id: 'input.p2p.invite_code' },
  { kind: 'type', id: 'input.p2p.invite_code', text: directCode },
  { kind: 'blur' },
]);

console.log('PASS test-shell-kb.mjs: 220-char burst coalescing + closeKbBar final-value flush');
