// A backup in several files takes one press for each. Every press has its own result, and no result
// claims a complete backup before the last part.
import assert from 'node:assert/strict';

let downloads = [], shares = [], share = null, block = null;
globalThis.addEventListener = () => {};
globalThis.document = {
  hidden: false,
  addEventListener: () => {},
  body: {append: () => {}},
  createElement: () => ({remove() {}, click() { if (block) throw Error(block); downloads.push(this.download); }}),
};
URL.createObjectURL = () => 'blob:test';
URL.revokeObjectURL = () => {};
const {export_profile, take_profile_result, cancel_profile_picker} = await import('../crates/client/src/profile_store.js');
const device = (touch, handler) => {
  cancel_profile_picker();
  downloads = []; shares = []; share = handler; block = null;
  Object.defineProperty(globalThis, 'navigator', {configurable: true, value: {
    maxTouchPoints: touch ? 5 : 0,
    canShare: ({files}) => !!share && files.length === 1,
    share: async ({files}) => { shares.push(files[0].name); await share(); },
  }});
};
const make = (n, seed = 0) => Array.from({length: n}, (_, i) => new Uint8Array([i + 1, 2, seed]));
const press = async (parts, note = '') => {
  await export_profile(parts, 'Vesper', 'artificers', note);
  const text = take_profile_result();
  assert.equal(take_profile_result(), null, 'one result for each press');
  return text;
};
const refuse = name => () => { throw Object.assign(Error(name), {name}); };

// Downloads: one for each press.
device(false, null);
assert.equal(await press(make(2)), 'Part 1 of 2: download started. Not complete yet: press Save backup again for part 2.');
assert.equal(downloads.length, 1);
assert.equal(await press(make(2)), 'Part 2 of 2: download started. That was the last one. Keep all 2 parts.');
assert.match(downloads[0], /^Workshop-Vesper-\d{4}-\d\d-\d\d-part-1-of-2\.artificers$/);
assert.match(downloads[1], /-part-2-of-2\.artificers$/);
assert.match(await press(make(2)), /^Part 1 of 2/, 'the next backup starts at the beginning');

// A cancelled share is never hidden by a later part, and comes again.
device(true, refuse('AbortError'));
assert.equal(await press(make(2)), 'Part 1 of 2 was cancelled. Press Save backup to try it again.');
share = () => {};
assert.match(await press(make(2)), /^Part 1 of 2: sent to the share sheet\. Not complete yet/);
share = refuse('AbortError');
assert.equal(await press(make(2)), 'Part 2 of 2 was cancelled. Press Save backup to try it again.');
share = () => {};
assert.match(await press(make(2)), /^Part 2 of 2: sent to the share sheet\. That was the last one/);
assert.deepEqual(shares.map(n => n.match(/part-\d/)[0]), ['part-1', 'part-1', 'part-2', 'part-2']);
assert.deepEqual(downloads, [], 'nothing is downloaded behind a cancelled share');

// A share that the browser refuses becomes a download. One that fails comes again.
device(true, refuse('NotAllowedError'));
assert.match(await press(make(2)), /^Part 1 of 2: download started/);
block = 'blocked';
assert.equal(await press(make(2)), 'Part 2 of 2 could not be saved. Press Save backup to try it again.');
block = null;
assert.match(await press(make(2)), /^Part 2 of 2: download started/);

// Parts of two different states never make one backup.
device(false, null);
await press(make(2));
assert.match(await press(make(2, 9)), /^Part 1 of 2/, 'a changed profile starts over');
await press(make(2, 9));
await press(make(2));
cancel_profile_picker();
assert.match(await press(make(2)), /^Part 1 of 2/, 'leaving the page starts over');

// A second press while the share sheet is open does nothing.
let finish;
device(true, () => new Promise(done => { finish = done; }));
const first = export_profile(make(2), 'Vesper', 'artificers', '');
await export_profile(make(2), 'Vesper', 'artificers', '');
finish(); await first;
assert.equal(shares.length, 1);
assert.match(take_profile_result(), /^Part 1 of 2: sent/);

// One file is as before, and damaged entries are never kept quiet.
device(false, null);
assert.equal(await press(make(1)), 'Backup download started.');
assert.match(downloads[0], /^Workshop-Vesper-\d{4}-\d\d-\d\d\.artificers$/);
assert.equal(await press(make(1), '1 damaged entry could not be saved.'), 'Backup download started. 1 damaged entry could not be saved.');
device(true, refuse('AbortError'));
assert.equal(await press(make(1)), 'Save cancelled.');
console.log('Backup export passed: one press and one result for each part, cancel, refusal, change and a single file');
// The page frees its download links after 30 seconds. Nothing here waits for that.
process.exit(0);
