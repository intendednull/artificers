// A browser may refuse a write while still allowing reads and removal.
// A subsequent reload must never recover the previous party after a switch.
import assert from 'node:assert/strict';
import { party_storage_load, party_storage_save } from '../crates/client/src/party.js';

let stored = 'old record';
let writable = false;
globalThis.window = {
  sessionStorage: {
    getItem: () => stored,
    setItem: (_, value) => {
      if (!writable) throw Error('Storage quota');
      stored = value;
    },
    removeItem: () => { stored = null; },
  },
};
assert.equal(party_storage_load(), 'old record');
party_storage_save('new record');
assert.equal(party_storage_load(), '');
writable = true;
party_storage_save('current record');
assert.equal(party_storage_load(), 'current record');
console.log('Party storage passed the failed replacement and recovery checks');
