// Browser-only, local replay files. Never post a recording or put it in a URL.
// A selection is valid for one visit to the import dialog.
let ticket = 0;
let picker = null;
let pending = null;

export function cancel_replay_picker() {
  ticket++;
  pending = null;
  if (picker) picker.remove();
  picker = null;
}

export function choose_replay_file(limit) {
  cancel_replay_picker();
  const current = ticket;
  const input = document.createElement('input');
  picker = input;
  input.type = 'file';
  input.accept = '.artreplay';
  input.hidden = true;
  input.addEventListener('cancel', () => {
    if (current === ticket) cancel_replay_picker();
  }, { once: true });
  input.addEventListener('change', async () => {
    const file = input.files?.[0];
    input.remove();
    if (current !== ticket) return;
    picker = null;
    if (!file) return;
    if (!file.size || file.size > limit) {
      pending = 'Choose a nonempty .artreplay file up to 4 MiB.';
      return;
    }
    try {
      const data = await file.arrayBuffer();
      if (current === ticket) pending = new Uint8Array(data);
    } catch {
      if (current === ticket) pending = 'The browser could not read this recording.';
    }
  }, { once: true });
  document.body.appendChild(input);
  try {
    input.click();
  } catch {
    cancel_replay_picker();
    pending = 'File picker unavailable. Paste a replay code instead.';
  }
}

export function take_replay_file() {
  const result = pending;
  pending = null;
  return result;
}

export function download_replay(bytes) {
  let url = null;
  const a = document.createElement('a');
  try {
    url = URL.createObjectURL(new Blob([bytes.slice()], { type: 'application/octet-stream' }));
    a.href = url;
    a.download = 'match-' + new Date().toISOString().slice(0,19).replaceAll(':','-') + '.artreplay';
    a.hidden = true;
    document.body.appendChild(a);
    a.click();
    return true;
  } catch {
    return false;
  } finally {
    a.remove();
    if (url) setTimeout(() => URL.revokeObjectURL(url), 15000);
  }
}
