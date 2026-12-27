// Browser adapter for the guest library. No network, account or device keys.
// Only the Rust codec reads the contents of profile.v1 and backup files.
const STORE = 'kv';
const PROFILE = 'profile.v1';
const REV = 'profile.rev';
const MAX = 4 * 1024 * 1024;
const valid = data => data instanceof Uint8Array && data.length > 0 && data.length <= MAX;

let db, rev, base;
let writing = false, waiting = false, dirty, timer, collision, attempts = 0;
let requested = false, signal = 0;
let picker, generation = 0, result = null;
let series = null, exporting = false;

function disable() {
  clearTimeout(timer);
  db?.close();
  db = dirty = collision = null;
  signal = 2;
}

// The version check and write share a single serializable transaction. No
// promise gap between reading a revision and issuing the matching puts.
function flush() {
  clearTimeout(timer);
  if (!db || !dirty || writing || collision) return;
  writing = true;
  const next = dirty;
  dirty = null;
  try {
    const tx = db.transaction(STORE, 'readwrite');
    const kv = tx.objectStore(STORE);
    const check = kv.get(REV);
    let other;
    check.onsuccess = () => {
      const current = check.result === undefined ? 0 : check.result;
      if (!Number.isSafeInteger(current) || current < rev || current >= Number.MAX_SAFE_INTEGER) {
        tx.abort();
      } else if (current !== rev) {
        const get = kv.get(PROFILE);
        get.onsuccess = () => {
          if (!valid(get.result)) tx.abort();
          else other = {rev: current, data: get.result};
        };
      } else {
        kv.put(next, PROFILE);
        kv.put(rev + 1, REV);
      }
    };
    tx.onabort = disable;
    tx.oncomplete = () => {
      writing = false;
      if (other) {
        if (++attempts > 4) { disable(); return; }
        collision = other;
        signal = 3;
        return;
      }
      rev++;
      base = next;
      attempts = 0;
      if (dirty) {
        if (document.hidden || waiting) flush();
      } else signal = 1;
    };
  } catch { disable(); }
}

function boot() {
  return new Promise(resolve => {
    let done = false;
    let connection;
    const finish = ok => {
      if (done) return;
      done = true;
      clearTimeout(timeout);
      if (!ok) connection?.close();
      else {
        db = connection;
        db.onversionchange = disable;
        db.onclose = disable;
      }
      resolve(ok ? base : null);
    };
    const timeout = setTimeout(() => finish(false), 2000);
    try {
      const open = indexedDB.open('artificers', 1);
      open.onerror = open.onblocked = () => finish(false);
      open.onupgradeneeded = () => {
        if (done) open.transaction.abort();
        else open.result.createObjectStore(STORE);
      };
      open.onsuccess = () => {
        connection = open.result;
        if (done) { connection.close(); return; }
        try {
          const tx = connection.transaction(STORE, 'readonly');
          const kv = tx.objectStore(STORE);
          const tag = kv.get(REV);
          const data = kv.get(PROFILE);
          tx.onabort = () => finish(false);
          tx.oncomplete = () => {
            if (done) return;
            if (data.result === undefined && tag.result === undefined) {
              rev = 0;
              base = new Uint8Array(0);
            } else if (Number.isSafeInteger(tag.result) && tag.result > 0 && valid(data.result)) {
              rev = tag.result;
              base = data.result;
            } else { finish(false); return; }
            finish(true);
          };
        } catch { finish(false); }
      };
    } catch { finish(false); }
  });
}

// Module evaluation precedes startup of the Bevy app. Never open an empty
// editable profile while a previous copy might still be arriving.
let initial = await boot();
export function take_boot() {
  const value = initial;
  initial = undefined;
  return value;
}

export function random_label(out) {
  const value = new Uint8Array(16);
  crypto.getRandomValues(value);
  out.set(value);
}

export function save_profile(bytes, isCreation) {
  if (!db || !valid(bytes)) { disable(); return; }
  if (signal === 1) signal = 0;
  dirty = bytes.slice(); // WASM memory may grow before the write fires.
  // Request persistent storage only while a creation gesture is active.
  // A delayed IDB completion, background flush or tab merge cannot prompt.
  if (isCreation && !requested && navigator.userActivation?.isActive) {
    requested = true;
    try { navigator.storage?.persist?.().catch(() => {}); } catch { /* optional */ }
  }
  clearTimeout(timer);
  waiting = false;
  if (document.hidden) { waiting = true; flush(); }
  else timer = setTimeout(() => { waiting = true; flush(); }, 500);
}
function finishSaving() { waiting = true; flush(); }
addEventListener('pagehide', finishSaving);
document.addEventListener('visibilitychange', () => { if (document.hidden) finishSaving(); });

// An explicit fresh start may replace only the unreadable bytes shown at
// boot. If another tab changed either key, leave them alone.
export function recover_profile(data) {
  if (!db || !valid(base) || !valid(data) || rev >= Number.MAX_SAFE_INTEGER ||
      writing || dirty || collision) return false;
  const next = data.slice();
  try {
    const tx = db.transaction(STORE, 'readwrite');
    const kv = tx.objectStore(STORE);
    const revision = kv.get(REV);
    const snapshot = kv.get(PROFILE);
    let changed = false;
    writing = true;
    snapshot.onsuccess = () => {
      const stored = snapshot.result;
      if (revision.result !== rev || !valid(stored) || stored.length !== base.length ||
          !stored.every((v, i) => v === base[i])) {
        changed = true;
        tx.abort();
        return;
      }
      kv.put(next, PROFILE);
      kv.put(rev + 1, REV);
    };
    tx.onabort = () => { writing = false; signal = changed ? 7 : 8; };
    tx.oncomplete = () => {
      writing = false;
      rev++;
      base = next;
      signal = 6;
    };
    return true;
  } catch { writing = false; return false; }
}

function download(file) {
  const url = URL.createObjectURL(file);
  const a = document.createElement('a');
  a.href = url;
  a.download = file.name;
  a.hidden = true;
  document.body.append(a);
  try { a.click(); }
  finally { a.remove(); setTimeout(() => URL.revokeObjectURL(url), 30000); }
}

// Never use the picker, share sheet or an imported filename for a raw record.
export function download_original() {
  if (!valid(base)) return false;
  try {
    const name = 'Workshop-original-' + new Date().toISOString().slice(0,10) + '.bin';
    download(new File([base.slice()], name, {type: 'application/octet-stream'}));
    return true;
  } catch { return false; }
}

export function previous_profile() { return base; }
export function newer_profile() { return collision.data; }
export function retry_profile(merged) {
  if (!collision || !valid(merged)) { disable(); return; }
  rev = collision.rev;
  base = collision.data;
  collision = null;
  dirty = merged.slice();
  finishSaving();
}

export function profile_signal() {
  if (signal) {
    const next = signal;
    signal = 0;
    return next;
  }
  return result === null ? 0 : 4;
}

function close_picker() {
  ++generation;
  picker?.remove();
  picker = null;
  result = null;
}

export function cancel_profile_picker() {
  close_picker();
  series = null;
}

export function take_profile_result() {
  const value = result;
  result = null;
  return value;
}

export function pick_profile(limit) {
  cancel_profile_picker();
  const id = generation;
  const input = document.createElement('input');
  input.type = 'file'; // Unknown accept types can grey out files on iOS.
  input.hidden = true;
  picker = input;
  input.oncancel = () => { if (generation === id) cancel_profile_picker(); };
  input.onchange = async () => {
    const file = input.files?.[0];
    input.remove();
    if (generation !== id || !file) return;
    picker = null;
    if (file.size > Math.min(MAX, limit)) { result = 'Choose a backup of 4 MiB or less.'; return; }
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      if (generation === id) result = bytes;
    } catch {
      if (generation === id) result = 'Could not read the selected backup.';
    }
  };
  document.body.append(input);
  try { input.click(); }
  catch { cancel_profile_picker(); result = 'This browser could not open the file picker.'; }
}

const same = (a, b) => a.length === b.length && a.every((v, i) => v === b[i]);

// Hands one file to the share sheet or downloads it. False if the player cancelled.
async function hand_out(file) {
  const files = [file];
  try {
    if (navigator.maxTouchPoints > 0 && navigator.canShare?.({files})) {
      await navigator.share({files});
      return 'sent to the share sheet';
    }
  } catch (err) {
    if (err.name === 'AbortError') return false;
  }
  download(file);
  return 'download started';
}

// A backup that needs several files takes one press for each of them. A browser may block a second
// download or share from the same press without a word, so every part has its own result, and the
// backup is complete only after the last one. A part that was cancelled comes again. If the profile
// has changed in between, the parts would not belong together: then it starts over.
export async function export_profile(parts, name, ext, note) {
  if (exporting) return;
  close_picker();
  const id = generation;
  const report = text => { if (id === generation) result = note ? text + ' ' + note : text; };
  const count = parts.length;
  if (!series || series.parts.length !== count || !parts.every((p, i) => same(p, series.parts[i])))
    series = {parts: parts.map(p => p.slice()), next: 0};
  const current = series;
  const n = current.next + 1;
  exporting = true;
  try {
    const safe = name.replace(/[^a-zA-Z0-9_-]/g, '').slice(0, 16) || 'Guest';
    const filename = 'Workshop-' + safe + '-' + new Date().toISOString().slice(0,10) +
      (count > 1 ? `-part-${n}-of-${count}` : '') + '.' + ext;
    const how = await hand_out(new File([current.parts[n - 1]], filename, {type: 'application/octet-stream'}));
    if (count === 1) {
      report(!how ? 'Save cancelled.' : how === 'download started' ? 'Backup download started.' : 'Backup sent to the share sheet.');
      series = null;
    } else if (!how) {
      report(`Part ${n} of ${count} was cancelled. Press Save backup to try it again.`);
    } else if (n < count) {
      current.next = n;
      report(`Part ${n} of ${count}: ${how}. Not complete yet: press Save backup again for part ${n + 1}.`);
    } else {
      report(`Part ${n} of ${count}: ${how}. That was the last one. Keep all ${count} parts.`);
      if (series === current) series = null;
    }
  } catch {
    report(count > 1 ? `Part ${n} of ${count} could not be saved. Press Save backup to try it again.`
      : 'Could not save the backup. Try another browser.');
  } finally { exporting = false; }
}
