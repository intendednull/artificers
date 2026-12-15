#!/usr/bin/env node
// CI-style smoke test for QA-Driver (`scripts/qa-seat.mjs`).
//
// Runs two browser seats (host + guest) on a local relay playing a short match end-to-end
// exclusively through `commands.jsonl`, `acks.jsonl`, `ui.md`, and `screen.png`:
//   create room -> join by code -> ready -> start -> >= 2 real move+cast turns each -> post-match
//
// Exercises both desktop (1280x720) and mobile touch (844x390) viewports, verifying:
//   - monotonic, all-ok acks in acks.jsonl
//   - real-click --turn-timer Unlimited propagated into the lobby & match HUD (∞)
//   - valid screen.png and raw ui.md snapshots on both seats
//   - both seats reach modal.post_match with identical final winner & stats
//   - 0 console errors on both seats
//
// Usage:
//   node scripts/qa-seat-smoke.mjs
//   node scripts/qa-seat-smoke.mjs --viewport 1280x720
//   node scripts/qa-seat-smoke.mjs --viewport 844x390
//   node scripts/qa-seat-smoke.mjs --relay-origin http://127.0.0.1:18080 --keep-dir /tmp/qa-smoke

import { spawn } from 'node:child_process';
import { appendFile, mkdtemp, readFile, rm, stat } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const DEFAULT_RELAY = 'http://127.0.0.1:18080';
const PNG_MAGIC = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function parseUiMd(text) {
  const header = {};
  const nodes = {};
  for (const line of text.split('\n')) {
    const hm = line.match(/^- ([a-z_]+): (.*)$/);
    if (hm) {
      header[hm[1]] = hm[2].trim();
      continue;
    }
    const nm = line.match(/^\| `([^`]+)` \| ([^|]+) \| ([^|]+) \| ([^|]+) \| ([^|]+) \| ([^|]+) \|$/);
    if (nm) {
      const [, id, role, label, value, flags, bounds] = nm;
      const clean = (s) => (s.trim() === '—' ? '' : s.trim().replace(/\\\|/g, '|'));
      nodes[id] = {
        role: role.trim(),
        label: clean(label),
        value: clean(value),
        flags: flags.trim().split(',').map((f) => f.trim()).filter(Boolean),
        bounds: bounds.trim(),
      };
    }
  }
  return { header, nodes };
}

class FileSeatClient {
  constructor(name, dir) {
    this.name = name;
    this.dir = dir;
    this.commandsPath = join(dir, 'commands.jsonl');
    this.acksPath = join(dir, 'acks.jsonl');
    this.uiMdPath = join(dir, 'ui.md');
    this.screenPath = join(dir, 'screen.png');
    this.metaPath = join(dir, 'meta.json');
    this.expectedSeq = 0;
  }

  async waitReady(timeoutMs = 180_000) {
    const t0 = Date.now();
    while (Date.now() - t0 < timeoutMs) {
      try {
        const meta = JSON.parse(await readFile(this.metaPath, 'utf8'));
        if (meta.ready) return meta;
      } catch {}
      await sleep(200);
    }
    throw new Error(`${this.name}: seat never became ready in ${timeoutMs}ms`);
  }

  async send(cmd, timeoutMs = 45_000) {
    const seq = ++this.expectedSeq;
    await appendFile(this.commandsPath, JSON.stringify(cmd) + '\n');
    const t0 = Date.now();
    while (Date.now() - t0 < timeoutMs) {
      const raw = await readFile(this.acksPath, 'utf8').catch(() => '');
      const lines = raw.split('\n').filter((l) => l.trim().length > 0);
      if (lines.length >= seq) {
        const ack = JSON.parse(lines[seq - 1]);
        if (ack.seq !== seq) {
          throw new Error(`${this.name}: ack seq mismatch (expected ${seq}, got ${ack.seq})`);
        }
        if (!ack.ok) {
          throw new Error(`${this.name}: command #${seq} (${JSON.stringify(cmd)}) failed: ${ack.error}`);
        }
        return ack;
      }
      await sleep(40);
    }
    throw new Error(`${this.name}: timed out waiting for ack #${seq} (${JSON.stringify(cmd)})`);
  }

  async readUi() {
    const raw = await readFile(this.uiMdPath, 'utf8');
    return parseUiMd(raw);
  }

  async verifyEyes() {
    const png = await readFile(this.screenPath);
    if (png.length < 100 || !png.subarray(0, 8).equals(PNG_MAGIC)) {
      throw new Error(`${this.name}: screen.png is not a valid PNG (${png.length} bytes)`);
    }
    const uiRaw = await readFile(this.uiMdPath, 'utf8');
    if (!uiRaw.includes('# QA Seat UI Snapshot') || !uiRaw.includes('## Visible Nodes')) {
      throw new Error(`${this.name}: ui.md missing expected sections`);
    }
    return { pngBytes: png.length, ui: parseUiMd(uiRaw) };
  }

  async verifyAllAcks() {
    const raw = await readFile(this.acksPath, 'utf8');
    const lines = raw.split('\n').filter((l) => l.trim().length > 0);
    if (lines.length !== this.expectedSeq) {
      throw new Error(`${this.name}: expected ${this.expectedSeq} acks, found ${lines.length}`);
    }
    for (let i = 0; i < lines.length; i++) {
      const ack = JSON.parse(lines[i]);
      if (ack.seq !== i + 1 || ack.ok !== true || typeof ack.took_ms !== 'number') {
        throw new Error(`${this.name}: invalid ack at line ${i + 1}: ${lines[i]}`);
      }
    }
    return lines.length;
  }

  async readMeta() {
    return JSON.parse(await readFile(this.metaPath, 'utf8'));
  }
}

async function runScenario({ viewport, relayOrigin, keepDir, verbose }) {
  const [W, H] = viewport.split('x').map(Number);
  const isTouch = W <= 960 && H <= 480;
  const expectedLayout = isTouch ? 'compact_touch' : 'desktop';
  const workDir = keepDir
    ? join(resolve(keepDir), viewport)
    : await mkdtemp(join(tmpdir(), `qa-smoke-${viewport}-`));
  const hostDir = join(workDir, 'host');
  const guestDir = join(workDir, 'guest');

  const t0 = Date.now();
  const log = (m) => console.log(`[smoke ${viewport} ${((Date.now() - t0) / 1000).toFixed(1)}s] ${m}`);

  const seatArgs = [
    join(REPO, 'scripts/qa-seat.mjs'),
    '--seat', `host=${hostDir}`,
    '--seat', `guest=${guestDir}`,
    '--viewport', viewport,
    '--relay-origin', relayOrigin,
    '--turn-timer', 'Unlimited',
  ];
  if (verbose) seatArgs.push('--verbose');

  const child = spawn(process.execPath, seatArgs, {
    cwd: REPO,
    stdio: ['ignore', 'pipe', 'pipe'],
    detached: true,
  });
  let childLogs = '';
  child.stdout.on('data', (d) => {
    childLogs += d;
    if (verbose) process.stdout.write(d);
  });
  child.stderr.on('data', (d) => {
    childLogs += d;
    if (verbose) process.stderr.write(d);
  });

  const killChild = () => {
    if (child.exitCode === null) {
      try { process.kill(-child.pid, 'SIGTERM'); } catch {}
    }
  };
  const onSig = () => { killChild(); process.exit(130); };
  process.on('SIGINT', onSig);
  process.on('SIGTERM', onSig);

  try {
    const host = new FileSeatClient('host', hostDir);
    const guest = new FileSeatClient('guest', guestDir);

    await Promise.all([host.waitReady(), guest.waitReady()]);
    const [hEyes0, gEyes0] = await Promise.all([host.verifyEyes(), guest.verifyEyes()]);
    if (hEyes0.ui.header.screen !== 'screen.title' || gEyes0.ui.header.screen !== 'screen.title') {
      throw new Error(`expected screen.title on boot (host=${hEyes0.ui.header.screen}, guest=${gEyes0.ui.header.screen})`);
    }
    if (!hEyes0.ui.header.viewport.includes(`layout: ${expectedLayout}`)) {
      throw new Error(`host expected layout ${expectedLayout}, got ${hEyes0.ui.header.viewport}`);
    }
    log(`both seats ready (${expectedLayout}, host png=${hEyes0.pngBytes}B, guest png=${gEyes0.pngBytes}B)`);

    // 1. Host creates room via real input (first verify punctuation `.` / `#` / `-` survive typeChar intact).
    await host.send({ op: 'click', id: 'station.hub.simulator' });
    await host.send({ op: 'click', id: 'btn.title.create_room' });
    await host.send({ op: 'wait', until: { modal: 'modal.lobby_create' }, timeout_ms: 10_000 });
    await host.send({ op: 'type', id: 'input.create.player_name', text: 'Dr.Pyra#1-A' });
    const punctUi = await host.readUi();
    const typedPunct = punctUi.nodes['input.create.player_name']?.value ?? '';
    if (typedPunct !== 'Dr.Pyra#1-A') {
      throw new Error(`punctuation typing corrupted input (expected "Dr.Pyra#1-A", got ${JSON.stringify(typedPunct)})`);
    }
    await host.send({ op: 'type', id: 'input.create.player_name', text: 'Morgana' });
    await host.send({ op: 'click', id: 'btn.create.confirm' });
    await host.send({ op: 'wait', until: { screen: 'screen.lobby_room', node: 'badge.lobby.room_code' }, timeout_ms: 25_000 });

    const hLobby = await host.readUi();
    const roomCode = hLobby.nodes['badge.lobby.room_code']?.value ?? '';
    if (!/^[0-9A-Z]{6}$/.test(roomCode)) {
      throw new Error(`host lobby invalid room code: ${JSON.stringify(roomCode)}`);
    }
    const rulesVal = hLobby.nodes['btn.lobby.toggle_rules']?.value ?? '';
    if (!rulesVal.includes('Unlimited turn')) {
      throw new Error(`expected --turn-timer Unlimited in lobby rules summary, got ${JSON.stringify(rulesVal)}`);
    }
    log(`host created room ${roomCode} (rules: ${rulesVal})`);

    // 2. Guest joins by room code via real input.
    await guest.send({ op: 'click', id: 'station.hub.simulator' });
    await guest.send({ op: 'click', id: 'btn.title.join_room' });
    await guest.send({ op: 'wait', until: { modal: 'modal.lobby_join' }, timeout_ms: 10_000 });
    await guest.send({ op: 'type', id: 'input.join.player_name', text: 'Hecate' });
    await guest.send({ op: 'type', id: 'input.join.room_code', text: roomCode });
    await guest.send({ op: 'click', id: 'btn.join.confirm' });
    await guest.send({ op: 'wait', until: { screen: 'screen.lobby_room', node: 'btn.lobby.toggle_ready' }, timeout_ms: 25_000 });

    const gLobby = await guest.readUi();
    if (gLobby.nodes['badge.lobby.room_code']?.value !== roomCode) {
      throw new Error(`guest room code mismatch: ${gLobby.nodes['badge.lobby.room_code']?.value} vs ${roomCode}`);
    }
    log(`guest joined room ${roomCode}`);

    // 3. Ready up and start match via real input.
    await guest.send({ op: 'click', id: 'btn.lobby.toggle_ready' });
    await host.send({ op: 'click', id: 'btn.lobby.toggle_ready' });
    await host.send({ op: 'wait', until: { node_enabled: 'btn.lobby.start_match' }, timeout_ms: 15_000 });
    await host.send({ op: 'click', id: 'btn.lobby.start_match' });
    await Promise.all([
      host.send({ op: 'wait', until: { screen: 'screen.match_hud', phase: 'action' }, timeout_ms: 25_000 }),
      guest.send({ op: 'wait', until: { screen: 'screen.match_hud', phase: 'action' }, timeout_ms: 25_000 }),
    ]);

    const hHud0 = await host.readUi();
    if (!hHud0.header.timers.includes('turn=∞')) {
      throw new Error(`expected Unlimited timer (turn=∞) in action phase HUD, got ${hHud0.header.timers}`);
    }
    log('match started on both seats (action phase, timer=∞)');

    // 4. Play at least 2 turns each with a real move + real cast.
    const turns = { host: 0, guest: 0 };
    const matchDeadline = Date.now() + 180_000;
    let totalTurns = 0;

    while (turns.host < 2 || turns.guest < 2) {
      if (Date.now() > matchDeadline) {
        throw new Error(`match loop timed out (turns=${JSON.stringify(turns)})`);
      }
      await Promise.all([host.send({ op: 'look' }), guest.send({ op: 'look' })]);
      const [hUi, gUi] = await Promise.all([host.readUi(), guest.readUi()]);

      if (hUi.header.modals.includes('modal.post_match') || gUi.header.modals.includes('modal.post_match')) {
        log(`match ended naturally during play (turns=${JSON.stringify(turns)})`);
        break;
      }

      let active = null;
      if (hUi.header.turn_phase === 'action' && hUi.header.whose_turn === 'Your Turn') {
        active = host;
      } else if (gUi.header.turn_phase === 'action' && gUi.header.whose_turn === 'Your Turn') {
        active = guest;
      }

      if (!active) {
        await host.send({ op: 'wait', ms: 300 });
        continue;
      }

      totalTurns++;
      const turnIdx = turns[active.name];
      const goRight = turnIdx % 2 === 0;

      // Real move (classic hold pads when visible, otherwise default CompactTouch floating joystick).
      const activeUi = active === host ? hUi : gUi;
      if (isTouch) {
        const padId = goRight ? 'hold.hud.touch.right' : 'hold.hud.touch.left';
        if (activeUi.nodes[padId]) {
          await active.send({ op: 'hold', id: padId, ms: 420 });
        } else {
          const jx = Math.round(W * 0.16);
          const jy = Math.round(H * 0.64);
          await active.send({
            op: 'drag',
            from: [jx, jy],
            to: [jx + (goRight ? 36 : -36), jy],
            steps: 8,
            step_ms: 45,
          });
        }
      } else {
        const moveKey = goRight ? 'KeyD' : 'KeyA';
        await active.send({ op: 'hold', key: moveKey, ms: 420 });
      }

      // Re-check phase in case moving triggered a hazard/KO; cast if still in action.
      await active.send({ op: 'look' });
      const midUi = await active.readUi();
      if (midUi.header.turn_phase === 'action' && midUi.header.whose_turn === 'Your Turn') {
        if (isTouch) {
          // Real touch slingshot pull + release on open arena.
          const ax = Math.round(W * 0.56);
          const ay = Math.round(H * 0.44);
          const dx = goRight ? -68 : 68;
          const dy = 28;
          await active.send({ op: 'drag', from: [ax, ay], to: [ax + dx, ay + dy], steps: 6, step_ms: 24 });
        } else {
          // Real desktop mouse aim + charge-hold + release on open arena.
          const tx = Math.round(W * (goRight ? 0.64 : 0.36));
          const ty = Math.round(H * 0.36);
          await active.send({ op: 'click_at', x: tx, y: ty, hold_ms: 520 });
        }
        await active.send({ op: 'wait', until: { not_phase: 'action' }, timeout_ms: 12_000 });
      }

      turns[active.name]++;
      log(`${active.name} completed turn #${turns[active.name]} (total=${totalTurns}, real move + cast)`);

      // Wait briefly for retreat/chaos to resolve so we don't spam look commands.
      await active.send({ op: 'wait', ms: 400 });
    }

    if (turns.host < 2 || turns.guest < 2) {
      throw new Error(`expected >= 2 turns each, got ${JSON.stringify(turns)}`);
    }

    // 5. Wait for the last turn's retreat/chaos to settle (or natural post-match), then forfeit cleanly.
    const settleDeadline = Date.now() + 25_000;
    let gCheck = null;
    while (Date.now() < settleDeadline) {
      await Promise.all([host.send({ op: 'look' }), guest.send({ op: 'look' })]);
      const [hNow, gNow] = await Promise.all([host.readUi(), guest.readUi()]);
      gCheck = gNow;
      if (
        hNow.header.modals.includes('modal.post_match') ||
        gNow.header.modals.includes('modal.post_match') ||
        (hNow.header.turn_phase === 'action' && gNow.header.turn_phase === 'action')
      ) {
        break;
      }
      await guest.send({ op: 'wait', ms: 300 });
    }
    if (!gCheck?.header.modals.includes('modal.post_match')) {
      log('guest forfeits via real pause menu clicks to reach post-match');
      await guest.send({ op: 'click', id: 'btn.hud.pause' });
      await guest.send({ op: 'wait', until: { modal: 'modal.pause' }, timeout_ms: 8_000 });
      await guest.send({ op: 'click', id: 'btn.pause.forfeit' });
      await guest.send({ op: 'wait', until: { modal: 'modal.confirm_forfeit' }, timeout_ms: 8_000 });
      await guest.send({ op: 'click', id: 'btn.forfeit.confirm' });
    }

    await Promise.all([
      host.send({ op: 'wait', until: { modal: 'modal.post_match' }, timeout_ms: 25_000 }),
      guest.send({ op: 'wait', until: { modal: 'modal.post_match' }, timeout_ms: 25_000 }),
    ]);

    const [hEnd, gEnd] = await Promise.all([host.verifyEyes(), guest.verifyEyes()]);
    const hWinner = hEnd.ui.nodes['readout.post.winner']?.value ?? '';
    const gWinner = gEnd.ui.nodes['readout.post.winner']?.value ?? '';
    const hStats = hEnd.ui.nodes['list.post.stats']?.value ?? '';
    const gStats = gEnd.ui.nodes['list.post.stats']?.value ?? '';

    if (!hWinner || hWinner !== gWinner) {
      throw new Error(`final winner mismatch: host=${JSON.stringify(hWinner)} guest=${JSON.stringify(gWinner)}`);
    }
    if (!hStats || hStats !== gStats) {
      throw new Error(`final stats mismatch:\n  host:  ${hStats}\n  guest: ${gStats}`);
    }
    log(`post-match converged: winner="${hWinner}"`);

    // 6. Cleanly quit both seats and verify acks + 0 console errors.
    await Promise.all([host.send({ op: 'quit' }), guest.send({ op: 'quit' })]);
    const exitCode = await new Promise((res, rej) => {
      const t = setTimeout(() => rej(new Error('qa-seat process did not exit after quit')), 15_000);
      if (child.exitCode !== null) {
        clearTimeout(t);
        res(child.exitCode);
      } else {
        child.once('exit', (code) => {
          clearTimeout(t);
          res(code);
        });
      }
    });
    if (exitCode !== 0) {
      throw new Error(`qa-seat exited with code ${exitCode}:\n${childLogs}`);
    }

    const [hAckCount, gAckCount] = await Promise.all([host.verifyAllAcks(), guest.verifyAllAcks()]);
    const [hMeta, gMeta] = await Promise.all([host.readMeta(), guest.readMeta()]);
    const errs = [...(hMeta.console_errors ?? []), ...(gMeta.console_errors ?? [])];
    if (errs.length > 0) {
      throw new Error(`console errors detected (${errs.length}):\n  ${errs.join('\n  ')}`);
    }

    log(`PASS ${viewport}: turns=${JSON.stringify(turns)}, acks host=${hAckCount} guest=${gAckCount}, console_errors=0`);
    return { viewport, turns, hAckCount, gAckCount, winner: hWinner, consoleErrors: 0 };
  } catch (err) {
    killChild();
    if (childLogs.trim()) {
      console.error(`--- qa-seat (${viewport}) logs ---\n${childLogs.trim()}\n--- end logs ---`);
    }
    throw err;
  } finally {
    process.off('SIGINT', onSig);
    process.off('SIGTERM', onSig);
    killChild();
    if (!keepDir) {
      await rm(workDir, { recursive: true, force: true }).catch(() => {});
    }
  }
}

export async function runSmoke(argv = []) {
  const viewports = [];
  let relayOrigin = process.env.RELAY_ORIGIN ?? null;
  let keepDir = null;
  let verbose = false;

  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--viewport' || a === '--size') viewports.push(argv[++i]);
    else if (a === '--relay-origin') relayOrigin = argv[++i];
    else if (a === '--keep-dir') keepDir = argv[++i];
    else if (a === '--verbose') verbose = true;
    else throw new Error(`unknown smoke argument: ${a}`);
  }
  if (viewports.length === 0) viewports.push('1280x720', '844x390');

  const origin = (relayOrigin ?? DEFAULT_RELAY).replace(/\/+$/, '');
  const external = !!relayOrigin;
  const healthy = () => fetch(`${origin}/healthz`).then((r) => r.ok, () => false);
  let relayProc = null;

  if (!external && !(await healthy())) {
    const distExists = await stat(join(REPO, 'dist/index.html')).then(() => true, () => false);
    if (!distExists) {
      throw new Error('dist/index.html missing: run `trunk build` first');
    }
    relayProc = spawn(join(REPO, 'scripts/relay-local.sh'), [], {
      cwd: REPO,
      stdio: ['ignore', 'inherit', 'inherit'],
      detached: true,
    });
    const t0 = Date.now();
    while (!(await healthy())) {
      if (relayProc.exitCode !== null) throw new Error('relay-local.sh exited before becoming healthy');
      if (Date.now() - t0 > 600_000) throw new Error(`relay never became healthy at ${origin}`);
      await sleep(500);
    }
  }

  const stopRelay = () => {
    if (relayProc?.pid) {
      try { process.kill(-relayProc.pid, 'SIGTERM'); } catch {}
    }
  };
  process.on('exit', stopRelay);

  try {
    const results = [];
    for (const vp of viewports) {
      results.push(await runScenario({ viewport: vp, relayOrigin: origin, keepDir, verbose }));
    }
    console.log(
      `qa-seat-smoke: ALL PASS (${results.map((r) => `${r.viewport} [acks ${r.hAckCount}/${r.gAckCount}, 0 console errors]`).join(', ')})`,
    );
    return 0;
  } finally {
    stopRelay();
  }
}

const isEntry = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isEntry) {
  runSmoke(process.argv.slice(2))
    .then((code) => process.exit(code))
    .catch((err) => {
      console.error(`qa-seat-smoke FAIL: ${err.stack ?? err.message}`);
      process.exit(1);
    });
}
