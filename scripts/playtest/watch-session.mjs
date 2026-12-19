#!/usr/bin/env node
// Lightweight coordinator monitor for Artificers playtest sessions.
// Polls seat-ctl status, box-state, and feedback-ledger every --interval seconds for --duration seconds.
// Exits early with a clear status line if box-state is "gaming" or if --stop-on-title is met.

import { execFile } from 'node:child_process';
import { readFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function boxState() {
  try {
    const { stdout } = await execFileAsync('box-state', [], { timeout: 5000 });
    return stdout.trim();
  } catch (e) {
    return (e.stdout ?? '').trim() || 'unknown';
  }
}

async function seatStatus() {
  try {
    const { stdout } = await execFileAsync(
      process.execPath,
      [join(REPO, 'scripts/playtest/seat-ctl.mjs'), 'status'],
      { timeout: 35_000 },
    );
    return JSON.parse(stdout);
  } catch (e) {
    return [{ error: e.message }];
  }
}

async function ledgerCount() {
  const raw = await readFile(join(REPO, process.env.PLAYTEST_LEDGER ?? 'playtest-logs/round2/feedback-ledger.jsonl'), 'utf8').catch(() => '');
  return raw.split('\n').filter((l) => l.trim().length > 0).length;
}

async function main() {
  let durationSec = 120;
  let intervalSec = 30;
  for (let i = 2; i < process.argv.length; i++) {
    if (process.argv[i] === '--duration') durationSec = Number(process.argv[++i]);
    else if (process.argv[i] === '--interval') intervalSec = Number(process.argv[++i]);
  }
  const end = Date.now() + durationSec * 1000;
  let tick = 0;
  while (Date.now() < end) {
    tick++;
    const [bs, seats, fbCount] = await Promise.all([boxState(), seatStatus(), ledgerCount()]);
    const ts = new Date().toISOString().slice(11, 19);
    const summary = seats
      .filter((s) => s.seat && s.seat !== 'sora2')
      .map((s) => {
        const rec = s.recording ? `,REC=${s.recording.frames}f/${s.recording.elapsed_s}s` : '';
        return `${s.seat}:${s.screen.replace('screen.', '')}/${s.modals !== 'none' ? s.modals.replace('modal.', '') : s.phase}(${s.round},${s.whose_turn},e=${s.errors}${rec})`;
      })
      .join(' | ');
    console.log(`[${ts}] box=${bs} fb=${fbCount} | ${summary}`);
    if (bs.toLowerCase().includes('gaming')) {
      console.log('ALERT: box-state is gaming! Pausing immediately.');
      process.exit(2);
    }
    const remaining = end - Date.now();
    if (remaining <= 1000) break;
    await sleep(Math.min(intervalSec * 1000, remaining));
  }
}

main().catch((e) => {
  console.error(e.message);
  process.exit(1);
});
