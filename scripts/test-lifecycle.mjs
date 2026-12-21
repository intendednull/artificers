// The online event and tab return share one callback. Both must leave a
// hidden tab alone and use the latest callback after a shell reset.
import assert from 'node:assert/strict';

globalThis.window = new EventTarget();
globalThis.document = Object.assign(new EventTarget(), {
  visibilityState: 'visible',
  getElementById: () => null,
});
globalThis.requestAnimationFrame = () => 1;
const {lifecycle_init} = await import('../crates/client/src/lifecycle.js');

let old = 0;
let current = 0;
lifecycle_init(false, false, () => old++);
assert.equal(old, 0, 'no connection on launch');
window.dispatchEvent(new Event('online'));
assert.equal(old, 1);
lifecycle_init(false, false, () => current++);
document.visibilityState = 'hidden';
window.dispatchEvent(new Event('online'));
document.dispatchEvent(new Event('visibilitychange'));
assert.equal(current, 0);
document.visibilityState = 'visible';
document.dispatchEvent(new Event('visibilitychange'));
window.dispatchEvent(new Event('online'));
assert.equal(current, 2);
assert.equal(old, 1, 'no stale handler after reset');
console.log('Visible network and foreground retry checks passed');
