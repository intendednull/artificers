#!/usr/bin/env node
// Summarises playtest perf reports (`artificers.perf.v1` JSON from the in-game F9 / `?perf=1`
// inspector's Copy / Save buttons) so a "it's laggy" message turns into numbers.
//
//   node scripts/perf-summary.mjs reports/*.json            # one table row per report + causes
//   node scripts/perf-summary.mjs --spikes reports/a.json   # also list every hitch with its events
//
// A report pasted into chat can be saved as-is to a .json file. Zero npm dependencies.
import { readFile } from 'node:fs/promises';
import { basename } from 'node:path';

const args = process.argv.slice(2);
const showSpikes = args.includes('--spikes');
const files = args.filter((a) => !a.startsWith('--'));
if (!files.length) {
  console.error('usage: node scripts/perf-summary.mjs [--spikes] report.json [...]');
  process.exit(2);
}

const shortGpu = (g) =>
  String(g || '?')
    .replace(/^ANGLE \((.*)\)$/, '$1')
    .replace(/Direct3D11 vs_5_0 ps_5_0, D3D11/, 'D3D11')
    .replace(/\s+/g, ' ')
    .slice(0, 38);
const shortUa = (ua) => {
  const s = String(ua || '');
  const os = /Android [\d.]+/.exec(s)?.[0] || /iPhone OS [\d_]+/.exec(s)?.[0]?.replace(/_/g, '.') ||
    /Mac OS X [\d_]+/.exec(s)?.[0]?.replace(/_/g, '.') || /Windows NT [\d.]+/.exec(s)?.[0] ||
    (/Linux/.test(s) ? 'Linux' : '?');
  const br = /Firefox\/\d+/.exec(s)?.[0] || /Edg\/\d+/.exec(s)?.[0] || /Chrome\/\d+/.exec(s)?.[0] ||
    /Version\/[\d.]+ .*Safari/.exec(s)?.[0]?.replace(/ .*Safari/, ' Safari') || '?';
  return `${br} · ${os}`;
};
const pad = (v, n) => String(v ?? '-').padEnd(n).slice(0, n);
const num = (v, n) => String(v ?? '-').padStart(n);

const rows = [];
const causes = new Map();
for (const f of files) {
  let r;
  try {
    r = JSON.parse(await readFile(f, 'utf8'));
  } catch (e) {
    console.error(`skip ${f}: ${e.message}`);
    continue;
  }
  if (r.schema !== 'artificers.perf.v1') {
    console.error(`skip ${f}: schema ${r.schema}`);
    continue;
  }
  rows.push({ f: basename(f), r });
  for (const s of r.spikes || []) {
    const e = s.recent?.[s.recent.length - 1];
    const key = e ? `${e.kind}${e.kind === 'screen' ? ` → ${e.detail}` : ''}` : '(no event nearby)';
    const c = causes.get(key) || { n: 0, worst: 0 };
    c.n += 1;
    c.worst = Math.max(c.worst, s.ms);
    causes.set(key, c);
  }
}

console.log(
  `${pad('report', 26)} ${pad('browser · os', 24)} ${pad('gpu', 38)} ${num('fps', 5)} ${num('p50', 5)} ${num('p95', 5)} ${num('p99', 5)} ${num('worst', 6)} ${num('hitch', 6)} ${num('memMiB', 7)}`,
);
for (const { f, r } of rows) {
  const s = r.frames?.last_30s || {};
  console.log(
    `${pad(f, 26)} ${pad(shortUa(r.device?.ua), 24)} ${pad(shortGpu(r.device?.gpu), 38)} ${num(s.fps, 5)} ${num(s.p50_ms, 5)} ${num(s.p95_ms, 5)} ${num(s.p99_ms, 5)} ${num(r.frames?.worst_ms, 6)} ${num(r.frames?.hitches, 6)} ${num(r.mem_peak_mib, 7)}`,
  );
}

if (causes.size) {
  console.log('\nHitches (>=50 ms) by the last game event before them (1.5 s window):');
  for (const [k, c] of [...causes].sort((a, b) => b[1].n - a[1].n)) {
    console.log(`  ${num(c.n, 4)} × ${pad(k, 40)} worst ${c.worst} ms`);
  }
}

if (showSpikes) {
  for (const { f, r } of rows) {
    console.log(`\n${f}: ${r.spikes?.length || 0} hitches`);
    for (const s of r.spikes || []) {
      const ev = (s.recent || []).map((e) => `${e.kind}:${e.detail}`).join(' | ');
      const c = s.ctx ? `${s.ctx.screen} ${s.ctx.particles}fx ${s.ctx.entities}ent ${s.ctx.mem_mib}MiB` : '';
      console.log(`  @${(s.t / 1000).toFixed(1)}s ${num(s.ms, 5)} ms  ${c}  ${ev}`);
    }
  }
}
