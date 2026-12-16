#!/usr/bin/env node
// Local CLI controller for Artificers agent playtesters.
// Routes seats transparently across Fly Sprites (3 seats per 16 GB Sprite) or local dirs.
//
// Usage:
//   node scripts/playtest/seat-ctl.mjs status
//   node scripts/playtest/seat-ctl.mjs read <seat>
//   node scripts/playtest/seat-ctl.mjs do <seat> '<json-cmd>' ['<json-cmd2>' ...]
//   node scripts/playtest/seat-ctl.mjs feedback <seat> --kind <bug|idea|other> --persona <Name> --session <S1> --message "[agent playtest] ..."

import { execFile } from 'node:child_process';
import { appendFile, mkdir, readFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const REMOTE_ROOT = process.env.PLAYTEST_REMOTE_ROOT ?? '/home/sprite/playtest/seats';
const LOCAL_ROOT = process.env.PLAYTEST_LOCAL_ROOT ?? null;
const LOCAL_LEDGER = resolve(REPO, 'playtest-logs/feedback-ledger.jsonl');

const SEAT_JOBS = {
  sora: 'art-playtest-1',
  vex: 'art-playtest-1',
  pip: 'art-playtest-1',
  bram: 'art-playtest-2',
  jinx: 'art-playtest-2',
  sora2: 'art-playtest-2',
};
const ALL_JOBS = [...new Set(Object.values(SEAT_JOBS))];

function jobForSeat(seat) {
  if (process.env.PLAYTEST_SPRITE_JOB) return process.env.PLAYTEST_SPRITE_JOB;
  return SEAT_JOBS[seat] ?? 'art-playtest-1';
}

async function runOnJob(job, args, timeoutSec = 90) {
  if (LOCAL_ROOT) {
    const { stdout, stderr } = await execFileAsync(
      process.execPath,
      [join(REPO, 'scripts/playtest/remote-exec.mjs'), ...args],
      { maxBuffer: 8 * 1024 * 1024, timeout: timeoutSec * 1000 },
    );
    return { stdout, stderr };
  }
  const escaped = args.map((a) => `'${String(a).replace(/'/g, `'\\''`)}'`).join(' ');
  const remoteCmd = `. /home/sprite/playtest/env.sh && "$NODE_BIN" /home/sprite/playtest/scripts/playtest/remote-exec.mjs ${escaped}`;
  const { stdout } = await execFileAsync(
    'fly-dispatch',
    ['compute', 'exec', '--job', job, '--timeout', String(timeoutSec), '--json', '--', remoteCmd],
    { maxBuffer: 8 * 1024 * 1024, timeout: (timeoutSec + 15) * 1000 },
  );
  const env = JSON.parse(stdout);
  const hostKey = Object.keys(env.data?.hosts ?? {})[0];
  const h = env.data?.hosts?.[hostKey];
  if (!h) throw new Error(`no host result in fly-dispatch output (${job})`);
  let fullOut = h.stdout_tail ?? '';
  if (env.data?.results_dir && hostKey) {
    for (const fname of ['stdout.txt', 'stdout', 'cmd.log']) {
      const saved = await readFile(join(env.data.results_dir, hostKey, fname), 'utf8').catch(() => null);
      if (saved !== null) {
        fullOut = saved;
        break;
      }
    }
  }
  if (!h.ok || h.exit_code !== 0) {
    throw new Error(`remote command failed on ${job} (exit=${h.exit_code}): ${h.stderr_tail || h.error || fullOut}`);
  }
  return { stdout: fullOut, stderr: h.stderr_tail ?? '' };
}

async function main() {
  const [, , cmd, ...rest] = process.argv;
  const root = LOCAL_ROOT ?? REMOTE_ROOT;

  if (cmd === 'status') {
    if (LOCAL_ROOT) {
      const { stdout } = await runOnJob('local', ['status', root], 30);
      process.stdout.write(stdout);
      return;
    }
    const results = await Promise.all(
      ALL_JOBS.map((j) =>
        runOnJob(j, ['status', root], 30)
          .then(({ stdout }) => JSON.parse(stdout).map((r) => ({ ...r, host: j })))
          .catch((e) => [{ host: j, error: e.message }]),
      ),
    );
    const merged = results.flat().sort((a, b) => String(a.seat ?? '').localeCompare(String(b.seat ?? '')));
    console.log(JSON.stringify(merged, null, 2));
    return;
  }

  if (cmd === 'read') {
    const [seat] = rest;
    if (!seat) throw new Error('usage: seat-ctl.mjs read <seat>');
    const { stdout } = await runOnJob(jobForSeat(seat), ['read', root, seat], 30);
    process.stdout.write(stdout);
    return;
  }

  if (cmd === 'do') {
    const [seat, ...rawCmds] = rest;
    if (!seat || rawCmds.length === 0) throw new Error("usage: seat-ctl.mjs do <seat> '<json>' [...]");
    const parsed = rawCmds.map((s) => JSON.parse(s));
    const b64 = Buffer.from(JSON.stringify(parsed), 'utf8').toString('base64');
    const { stdout } = await runOnJob(jobForSeat(seat), ['do', root, seat, b64, '75000'], 95);
    process.stdout.write(stdout);
    return;
  }

  if (cmd === 'feedback') {
    const seat = rest[0];
    let kind = 'other';
    let persona = seat;
    let session = 'unknown';
    let message = '';
    let includeDetails = true;
    let openViaF8 = true;
    for (let i = 1; i < rest.length; i++) {
      const a = rest[i];
      if (a === '--kind') kind = rest[++i];
      else if (a === '--persona') persona = rest[++i];
      else if (a === '--session') session = rest[++i];
      else if (a === '--message') message = rest[++i];
      else if (a === '--no-details') includeDetails = false;
      else if (a === '--already-open') openViaF8 = false;
      else throw new Error(`unknown feedback flag: ${a}`);
    }
    if (!seat || !message) {
      throw new Error('usage: seat-ctl.mjs feedback <seat> --kind <bug|idea|other> --persona <Name> --session <S1> --message "[agent playtest] ..."');
    }
    const payload = [{
      op: 'submit_feedback',
      kind,
      persona,
      session,
      message,
      include_details: includeDetails,
      open_via_f8: openViaF8,
    }];
    const b64 = Buffer.from(JSON.stringify(payload), 'utf8').toString('base64');
    const { stdout } = await runOnJob(jobForSeat(seat), ['do', root, seat, b64, '45000'], 65);
    const ackLine = stdout.split('\n').find((l) => l.startsWith('{"seq":'));
    const ack = ackLine ? JSON.parse(ackLine) : { ok: false, error: 'missing ack' };
    await mkdir(dirname(LOCAL_LEDGER), { recursive: true });
    await appendFile(
      LOCAL_LEDGER,
      JSON.stringify({
        timestamp: new Date().toISOString(),
        seat,
        persona,
        session,
        kind,
        message,
        include_details: includeDetails,
        ok: ack.ok,
        error: ack.error ?? null,
      }) + '\n',
    );
    process.stdout.write(stdout);
    return;
  }

  throw new Error('usage: seat-ctl.mjs <status|read|do|feedback> ...');
}

main().catch((err) => {
  console.error(`seat-ctl error: ${err.message}`);
  process.exit(1);
});
