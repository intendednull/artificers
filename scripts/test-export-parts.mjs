// A backup in several files is one export: one share sheet or one series of downloads, and one
// result that never claims more than what happened.
import assert from 'node:assert/strict';

let downloads = [], shares = [], share = null;
globalThis.addEventListener = () => {};
globalThis.document = {
  hidden: false,
  addEventListener: () => {},
  body: {append: () => {}},
  createElement: () => ({remove() {}, click() { downloads.push(this.download); }}),
};
URL.createObjectURL = () => 'blob:test';
URL.revokeObjectURL = () => {};
const phone = (touch, handler) => {
  downloads = []; shares = []; share = handler;
  Object.defineProperty(globalThis, 'navigator', {configurable: true, value: {
    maxTouchPoints: touch ? 5 : 0,
    canShare: ({files}) => !!share && files.length > 0,
    share: async ({files}) => { shares.push(files.map(f => f.name)); await share(); },
  }});
};
const {export_profile, take_profile_result} = await import('../crates/client/src/profile_store.js');
const parts = n => Array.from({length: n}, (_, i) => new Uint8Array([i + 1, 2, 3]));
const NOTE = 'The backup has 3 files. Keep them all, and restore file 1 first.';
const refuse = name => () => { throw Object.assign(Error(name), {name}); };

phone(true, () => {});
await export_profile(parts(3), 'Vesper', 'artificers', NOTE);
assert.equal(shares.length, 1, 'all files in one share sheet');
assert.equal(shares[0].length, 3);
assert.equal(new Set(shares[0]).size, 3, 'each file has its own name');
assert.match(shares[0][1], /^Workshop-Vesper-\d{4}-\d\d-\d\d-2-of-3\.artificers$/);
assert.deepEqual(downloads, []);
assert.equal(take_profile_result(), 'Backup sent to the share sheet. ' + NOTE);

phone(true, refuse('AbortError'));
await export_profile(parts(3), 'Vesper', 'artificers', NOTE);
assert.deepEqual(downloads, [], 'nothing is downloaded behind a cancelled share');
assert.equal(take_profile_result(), 'Save cancelled.');

for (const start of [() => phone(true, refuse('NotAllowedError')), () => phone(false, null), () => phone(true, null)]) {
  start();
  await export_profile(parts(3), 'Vesper', 'artificers', NOTE);
  assert.equal(downloads.length, 3, 'every part is downloaded');
  assert.equal(new Set(downloads).size, 3);
  assert.equal(take_profile_result(), '3 backup downloads started. Allow them all if the browser asks. ' + NOTE);
  assert.equal(take_profile_result(), null, 'one result for the whole export');
}

phone(false, null);
await export_profile(parts(1), 'Vesper', 'artificers', '');
assert.match(downloads[0], /^Workshop-Vesper-\d{4}-\d\d-\d\d\.artificers$/);
assert.equal(take_profile_result(), 'Backup download started.');
console.log('Backup export passed: one share sheet, cancel, refused share, downloads and a single file');
// The page frees its download links after 30 seconds. Nothing here waits for that.
process.exit(0);
