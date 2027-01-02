// A browser may refuse a write while still allowing reads and removal.
// A subsequent reload must never recover the previous party after a switch.
import assert from 'node:assert/strict';
import { party_storage_load, party_storage_save, party_note_watch, party_was_watching, party_forget_watch, party_resume_watch } from '../crates/client/src/party.js';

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

// A watching tab notes the room, so that its reload watches again and leaves the shared seat alone.
// The note ends when the tab gets a seat of its own, and the same room can be noted again.
stored = null;
globalThis.sessionStorage = globalThis.window.sessionStorage;
party_note_watch('ABC234');
assert(party_was_watching());
party_forget_watch();
assert(!party_was_watching(), 'a tab with its own seat');
party_note_watch('ABC234');
assert(party_was_watching(), 'watching again');
assert.equal(party_resume_watch(), 'ABC234');
party_note_watch('DEF567');
assert(!party_was_watching(), 'asked only once, at the start of a page');
console.log('A watching tab is known after its reload');
