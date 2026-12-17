#!/usr/bin/env node
// Runs on the browser host (Sprite or local): sends one or more JSON commands to a playtest-seat
// directory, waits for monotonic acks, writes full output to last_out.txt, and prints output.

import { appendFile, readdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function countLines(path) {
  const raw = await readFile(path, 'utf8').catch(() => '');
  return raw.split('\n').filter((l) => l.trim().length > 0).length;
}

async function readAcks(path) {
  const raw = await readFile(path, 'utf8').catch(() => '');
  return raw
    .split('\n')
    .filter((l) => l.trim().length > 0)
    .map((l) => JSON.parse(l));
}

async function sendBatch(seatDir, cmds, timeoutMs = 60_000) {
  const commandsPath = join(seatDir, 'commands.jsonl');
  const acksPath = join(seatDir, 'acks.jsonl');
  const uiPath = join(seatDir, 'ui.md');

  const before = await countLines(commandsPath);
  const expectedFinal = before + cmds.length;

  const payload = cmds.map((c) => JSON.stringify(c)).join('\n') + '\n';
  await appendFile(commandsPath, payload);

  const t0 = Date.now();
  while (Date.now() - t0 < timeoutMs) {
    const acks = await readAcks(acksPath).catch(() => []);
    if (acks.length >= expectedFinal) {
      const batchAcks = acks.slice(before, expectedFinal);
      const ui = await readFile(uiPath, 'utf8').catch(() => '(ui.md unavailable)');
      return { acks: batchAcks, ui };
    }
    await sleep(50);
  }
  const acks = await readAcks(acksPath).catch(() => []);
  throw new Error(`timed out waiting for ack #${expectedFinal} (got ${acks.length}) in ${seatDir}`);
}

async function statusAll(rootDir) {
  const entries = (await readdir(rootDir, { withFileTypes: true }).catch(() => []))
    .filter((e) => e.isDirectory())
    .map((e) => e.name)
    .sort();
  const rows = [];
  for (const name of entries) {
    const d = join(rootDir, name);
    const meta = await readFile(join(d, 'meta.json'), 'utf8')
      .then((s) => JSON.parse(s))
      .catch(() => null);
    const ui = await readFile(join(d, 'ui.md'), 'utf8').catch(() => '');
    const get = (k) => ui.match(new RegExp(`^- ${k}: (.*)$`, 'm'))?.[1]?.trim() ?? '?';
    rows.push({
      seat: name,
      ready: meta?.ready ?? false,
      closed: meta?.closed ?? false,
      viewport: meta?.viewport ?? '?',
      screen: get('screen'),
      modals: get('modals'),
      phase: get('turn_phase'),
      whose_turn: get('whose_turn'),
      round: get('round'),
      errors: meta?.console_errors?.length ?? 0,
      recording: meta?.recording ?? null,
    });
  }
  console.log(JSON.stringify(rows, null, 2));
}

async function emitWithOverflow(seatDir, fullText) {
  if (fullText.length <= 1850) {
    process.stdout.write(fullText);
    return;
  }
  const outPath = join(seatDir, 'last_out.txt');
  await writeFile(outPath, fullText, 'utf8');
  console.log(`@@PULL_FILE:${outPath}:${fullText.length}`);
}

async function main() {
  const [, , mode, rootDir, seatName, b64Payload, timeoutArg] = process.argv;
  if (mode === 'status') {
    await statusAll(rootDir);
    return;
  }
  const seatDir = join(rootDir, seatName);
  if (mode === 'read') {
    const ui = await readFile(join(seatDir, 'ui.md'), 'utf8');
    await emitWithOverflow(seatDir, ui);
    return;
  }
  if (mode === 'do') {
    const cmds = JSON.parse(Buffer.from(b64Payload, 'base64').toString('utf8'));
    const timeoutMs = Number(timeoutArg ?? 75_000);
    const { acks, ui } = await sendBatch(seatDir, cmds, timeoutMs);
    const out = ['=== ACKS ===', ...acks.map((a) => JSON.stringify(a)), '=== UI ===', ui].join('\n');
    await emitWithOverflow(seatDir, out);
    return;
  }
  throw new Error(`unknown mode: ${mode}`);
}

main().catch((err) => {
  console.error(`remote-exec error: ${err.message}`);
  process.exit(1);
});
