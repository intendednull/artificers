#!/usr/bin/env node
// Local CLI controller for Artificers agent playtesters.
// Routes seats transparently across Fly Sprites (3 seats per 16 GB Sprite) or local dirs,
// automatically pulling full output whenever ui.md exceeds compute exec's 2000-char stdout_tail.

import { execFile } from 'node:child_process';
import { appendFile, mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const execFileAsync = promisify(execFile);
const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
// Remote mode paths come from the caller's environment (never hard-coded host paths):
// PLAYTEST_REMOTE_HOME is the playtest checkout root on the remote host.
const REMOTE_HOME = process.env.PLAYTEST_REMOTE_HOME ?? null;
const REMOTE_ROOT = process.env.PLAYTEST_REMOTE_ROOT ?? (REMOTE_HOME ? `${REMOTE_HOME}/seats` : null);
const REMOTE_REC_ROOT = process.env.PLAYTEST_REMOTE_REC_ROOT ?? (REMOTE_HOME ? `${REMOTE_HOME}/recordings` : null);
const LOCAL_ROOT = process.env.PLAYTEST_LOCAL_ROOT ?? null;
const LOCAL_LEDGER = resolve(REPO, process.env.PLAYTEST_LEDGER ?? 'playtest-logs/round2/feedback-ledger.jsonl');

const SEAT_JOBS = {
  sora: 'art-r2-1',
  pip: 'art-r2-1',
  vex: 'art-r2-2',
  bram: 'art-r2-2',
  jinx: 'art-r2-3',
  sora2: 'art-r2-3',
};
const ALL_JOBS = [...new Set(Object.values(SEAT_JOBS))];

function jobForSeat(seat) {
  if (process.env.PLAYTEST_SPRITE_JOB) return process.env.PLAYTEST_SPRITE_JOB;
  return SEAT_JOBS[seat] ?? 'art-playtest-1';
}

async function pullRemoteFile(job, hostKey, remotePath) {
  const dir = await mkdtemp(join(tmpdir(), 'seat-pull-'));
  try {
    await execFileAsync(
      'fly-dispatch',
      ['compute', 'pull', '--job', job, remotePath, dir, '--json'],
      { maxBuffer: 8 * 1024 * 1024, timeout: 45_000 },
    );
    return await readFile(join(dir, hostKey, basename(remotePath)), 'utf8');
  } finally {
    await rm(dir, { recursive: true, force: true }).catch(() => {});
  }
}

async function runOnJob(job, args, timeoutSec = 90) {
  if (LOCAL_ROOT) {
    const { stdout, stderr } = await execFileAsync(
      process.execPath,
      [join(REPO, 'scripts/playtest/remote-exec.mjs'), ...args],
      { maxBuffer: 8 * 1024 * 1024, timeout: timeoutSec * 1000 },
    );
    const pullMatch = stdout.match(/^@@PULL_FILE:([^:]+):(\d+)/m);
    if (pullMatch) {
      return { stdout: await readFile(pullMatch[1], 'utf8'), stderr };
    }
    return { stdout, stderr };
  }
  if (!REMOTE_HOME) {
    throw new Error(
      'remote mode needs PLAYTEST_REMOTE_HOME (the playtest checkout root on the remote host); set PLAYTEST_LOCAL_ROOT for local seats',
    );
  }
  const escaped = args.map((a) => `'${String(a).replace(/'/g, `'\\''`)}'`).join(' ');
  const home = `'${REMOTE_HOME.replace(/'/g, `'\\''`)}'`;
  const remoteCmd = `. ${home}/env.sh && "$NODE_BIN" ${home}/scripts/playtest/remote-exec.mjs ${escaped}`;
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
  if (!h.ok || h.exit_code !== 0) {
    throw new Error(`remote command failed on ${job} (exit=${h.exit_code}): ${h.stderr_tail || h.error || fullOut}`);
  }
  const pullMatch = fullOut.match(/@@PULL_FILE:([^:]+):(\d+)/);
  if (pullMatch) {
    fullOut = await pullRemoteFile(job, hostKey, pullMatch[1]);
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

  if (cmd === 'record-start') {
    const [seat, name, ...flags] = rest;
    if (!seat || !name) throw new Error('usage: seat-ctl.mjs record-start <seat> <name> [--quality 82]');
    let quality = 82;
    for (let i = 0; i < flags.length; i++) {
      if (flags[i] === '--quality') quality = Number(flags[++i]);
    }
    const payload = [{ op: 'record_start', name, quality }];
    const b64 = Buffer.from(JSON.stringify(payload), 'utf8').toString('base64');
    const { stdout } = await runOnJob(jobForSeat(seat), ['do', root, seat, b64, '30000'], 45);
    process.stdout.write(stdout);
    return;
  }

  if (cmd === 'record-stop') {
    const [seat] = rest;
    if (!seat) throw new Error('usage: seat-ctl.mjs record-stop <seat>');
    const payload = [{ op: 'record_stop' }];
    const b64 = Buffer.from(JSON.stringify(payload), 'utf8').toString('base64');
    const { stdout } = await runOnJob(jobForSeat(seat), ['do', root, seat, b64, '45000'], 60);
    process.stdout.write(stdout);
    return;
  }

  if (cmd === 'save-replay') {
    const [seat, name] = rest;
    if (!seat || !name) throw new Error('usage: seat-ctl.mjs save-replay <seat> <name>');
    const payload = [{ op: 'save_replay', name }];
    const b64 = Buffer.from(JSON.stringify(payload), 'utf8').toString('base64');
    const { stdout } = await runOnJob(jobForSeat(seat), ['do', root, seat, b64, '30000'], 45);
    process.stdout.write(stdout);
    return;
  }

  if (cmd === 'record-encode') {
    const [seat, name] = rest;
    if (!seat || !name) throw new Error('usage: seat-ctl.mjs record-encode <seat> <name>');
    if (!REMOTE_HOME || !REMOTE_REC_ROOT) {
      throw new Error('record-encode needs PLAYTEST_REMOTE_HOME (and optional PLAYTEST_REMOTE_REC_ROOT)');
    }
    const job = jobForSeat(seat);
    const recDir = `${REMOTE_REC_ROOT}/${name}`;
    const home = `'${REMOTE_HOME.replace(/'/g, `'\\''`)}'`;
    const remoteCmd = `. ${home}/env.sh && "$NODE_BIN" ${home}/scripts/playtest/encode-recording.mjs '${recDir}'`;
    const { stdout } = await execFileAsync(
      'fly-dispatch',
      ['compute', 'exec', '--job', job, '--timeout', '300', '--json', '--', remoteCmd],
      { maxBuffer: 8 * 1024 * 1024, timeout: 320_000 },
    );
    const env = JSON.parse(stdout);
    const hostKey = Object.keys(env.data?.hosts ?? {})[0];
    const h = env.data?.hosts?.[hostKey];
    if (!h || !h.ok || h.exit_code !== 0) {
      throw new Error(`encode failed on ${job}: ${h?.stderr_tail || h?.error || h?.stdout_tail || 'unknown'}`);
    }
    process.stdout.write(h.stdout_tail ?? '');
    return;
  }

  if (cmd === 'record-pull') {
    const [seat, name, destDir] = rest;
    if (!seat || !name || !destDir) throw new Error('usage: seat-ctl.mjs record-pull <seat> <name> <dest-dir>');
    if (!REMOTE_REC_ROOT) {
      throw new Error('record-pull needs PLAYTEST_REMOTE_HOME or PLAYTEST_REMOTE_REC_ROOT');
    }
    const job = jobForSeat(seat);
    const outRoot = resolve(destDir);
    await mkdir(outRoot, { recursive: true });
    const files = [
      `${name}.mp4`,
      `${name}.artreplay`,
      'replay-info.json',
      'encode-report.json',
      'summary.json',
      'meta.json',
      'events.jsonl',
      'replay-code.txt',
      'thumb_start.png',
      'thumb_mid.png',
      'thumb_end.png',
    ];
    for (const f of files) {
      const remotePath = `${REMOTE_REC_ROOT}/${name}/${f}`;
      await execFileAsync(
        'fly-dispatch',
        ['compute', 'pull', '--job', job, remotePath, outRoot, '--json'],
        { maxBuffer: 8 * 1024 * 1024, timeout: 180_000 },
      ).catch((e) => {
        if (f === `${name}.mp4`) throw e;
      });
    }
    console.log(`pulled ${name} into ${outRoot}`);
    console.log(`next: node scripts/playtest/replay-index.mjs ${outRoot}`);
    return;
  }

  throw new Error('usage: seat-ctl.mjs <status|read|do|feedback|record-start|record-stop|save-replay|record-encode|record-pull> ...');
}

main().catch((err) => {
  console.error(`seat-ctl error: ${err.message}`);
  process.exit(1);
});
