#!/usr/bin/env node
// Rendered-frame benchmark automation: native headless client `--headless --bench` and/or
// browser `scripts/web-bench.mjs --query bench=1` (headless Chromium, SwiftShader by default).
//
//   node scripts/perf-render.mjs run --modes native,browser --runs 3 --secs 2 \
//        --native-bin target/debug/client --dist dist --out tests/out/perf-render.json
//
// Parses the client's `BENCH scene=... upload=... frames=... fps=... dt_ms=... cpu_ms=...` lines
// (real match Starter scene, Storm busy sim, Synthetic Low/Max), repeats the run, and writes the
// same artificers.perf.v1 schema as scripts/perf-bench.mjs so `perf-bench compare` works on
// rendered-frame results too. Browser runs need the full flake (`nix develop`) and a built dist/;
// native runs need a native client binary (`cargo build -p client` in the full flake).
//
// For chaos/Ultimate/browser inspector runs, scripts/perf-chaos.mjs and the F9 report remain the
// complementary tools (they need a served origin and produce a prof.json + screenshots).

import { spawnSync } from 'node:child_process';
import { existsSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const SCHEMA = 'artificers.perf.v1';

function parseArgs(argv) {
  const [cmd, ...rest] = argv;
  const opts = {};
  const booleans = new Set(['quiet']);
  for (let i = 0; i < rest.length; i++) {
    if (rest[i].startsWith('--')) {
      const k = rest[i].slice(2);
      const v = rest[i + 1];
      if (booleans.has(k) || v === undefined || v.startsWith('--')) opts[k] = '1';
      else {
        opts[k] = v;
        i++;
      }
    }
  }
  return { cmd, opts };
}

const round = (x, d = 3) => {
  const f = 10 ** d;
  return Math.round(x * f) / f;
};
function quantile(sorted, p) {
  if (!sorted.length) return 0;
  if (sorted.length === 1) return sorted[0];
  const pos = (sorted.length - 1) * p;
  const lo = Math.floor(pos);
  const hi = Math.ceil(pos);
  return lo === hi ? sorted[lo] : sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo);
}
const median = (a) => quantile([...a].sort((x, y) => x - y), 0.5);
const stdev = (a) => {
  if (a.length < 2) return 0;
  const m = a.reduce((x, y) => x + y, 0) / a.length;
  return Math.sqrt(a.reduce((x, y) => x + (y - m) ** 2, 0) / (a.length - 1));
};

// Parse `BENCH key=value ...` lines into {scene, upload, fields}.
function parseBenchLines(out) {
  const rows = [];
  for (const raw of out.split('\n')) {
    const line = raw.replace(/\x1b\[[0-9;]*m/g, '');
    const idx = line.indexOf('BENCH ');
    if (idx < 0) continue;
    const body = line.slice(idx + 6).trim();
    if (body.startsWith('DONE')) continue;
    const kv = {};
    for (const tok of body.split(/\s+/)) {
      const eq = tok.indexOf('=');
      if (eq > 0) kv[tok.slice(0, eq)] = tok.slice(eq + 1);
    }
    if (!kv.scene) continue;
    rows.push(kv);
  }
  return rows;
}

// Convert one BENCH kv record into timing metrics in microseconds (timing only).
function benchMetrics(kv) {
  const num = (k) => (kv[k] === undefined ? NaN : Number(kv[k]));
  const out = {
    dt_us: num('dt_ms') * 1000,
    dt_p95_us: num('dt_p95') * 1000,
    cpu_us: num('cpu_ms') * 1000,
    cpu_p95_us: num('cpu_p95') * 1000,
    sim_us: num('sim_us'),
    tick_us: num('tick_us'),
    pack_us: num('pack_us'),
    write_us: num('write_us'),
  };
  for (const k of Object.keys(out)) if (!Number.isFinite(out[k])) delete out[k];
  return out;
}

function runNative(o, size) {
  const bin = resolve(ROOT, o['native-bin'] ?? 'target/debug/client');
  if (!existsSync(bin)) {
    throw new Error(`missing native client binary ${bin}; build with: cargo build -p client (full flake)`);
  }
  const secs = String(o.secs ?? '2');
  const r = spawnSync(
    bin,
    ['--headless', '--bench', '--secs', secs, '--no-audio'],
    { cwd: ROOT, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, env: { ...process.env, ARTIFICERS_NO_AUDIO: '1' } },
  );
  if (r.status !== 0) {
    throw new Error(`native client bench failed (${r.status}):\n${r.stderr ?? ''}${r.stdout ?? ''}`);
  }
  const rows = parseBenchLines(`${r.stdout ?? ''}\n${r.stderr ?? ''}`);
  if (!rows.length) throw new Error(`no BENCH lines in native client output:\n${r.stdout ?? ''}\n${r.stderr ?? ''}`);
  return rows.map((kv) => ({ scene: kv.scene, upload: kv.upload ?? 'auto', metrics: benchMetrics(kv) }));
}

function runBrowser(o, size) {
  const dist = resolve(ROOT, o.dist ?? 'dist');
  if (!existsSync(resolve(dist, 'index.html'))) {
    throw new Error(`missing dist/index.html in ${dist}; build with: trunk build (full flake)`);
  }
  const secs = String(o.secs ?? '2');
  const timeout = String(o.timeout ?? '300');
  const args = [
    resolve(ROOT, 'scripts/web-bench.mjs'),
    '--dist', dist,
    '--query', `bench=1&secs=${secs}`,
    '--until', 'BENCH DONE',
    '--timeout', timeout,
    '--size', size,
  ];
  const r = spawnSync('node', args, { cwd: ROOT, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (r.status !== 0) {
    throw new Error(`browser bench failed (${r.status}):\n${r.stderr ?? ''}${r.stdout ?? ''}`);
  }
  const rows = parseBenchLines(`${r.stdout ?? ''}\n${r.stderr ?? ''}`);
  if (!rows.length) throw new Error(`no BENCH lines in browser output:\n${r.stdout ?? ''}\n${r.stderr ?? ''}`);
  return rows.map((kv) => ({ scene: kv.scene, upload: kv.upload ?? 'auto', metrics: benchMetrics(kv) }));
}

function main() {
  const { cmd, opts } = parseArgs(process.argv.slice(2));
  if (cmd !== 'run') {
    console.error('usage: perf-render.mjs run [--modes native,browser] [--runs N] [--secs S] [--size WxH] [--out FILE] [--native-bin PATH] [--dist DIR] [--timeout S] [--label TEXT]');
    process.exitCode = 2;
    return;
  }
  const modes = String(opts.modes ?? 'native,browser').split(',').map((s) => s.trim()).filter(Boolean);
  const runs = Number(opts.runs ?? 3);
  const size = opts.size ?? '1536x864';
  const outPath = resolve(ROOT, opts.out ?? 'tests/out/perf-render.json');
  const collected = new Map();
  const push = (mode, row) => {
    for (const [metric, value] of Object.entries(row.metrics)) {
      const key = `${mode}|${row.scene}-${metric}|${mode === 'native' ? 'native' : size}`;
      if (!collected.has(key)) {
        collected.set(key, {
          key,
          target: `${mode}-render`,
          scene: `${row.scene}-${metric}`,
          size: mode === 'native' ? 'native' : size,
          width: 0,
          height: 0,
          runs: 0,
          values: [],
        });
      }
      collected.get(key).values.push(value);
    }
  };
  for (let run = 0; run < runs; run++) {
    for (const mode of modes) {
      if (!opts.quiet) process.stderr.write(`[perf-render] ${mode} run ${run + 1}/${runs}\n`);
      const rows = mode === 'native' ? runNative(opts, size) : mode === 'browser' ? runBrowser(opts, size) : null;
      if (!rows) throw new Error(`unknown mode ${mode} (use native,browser)`);
      for (const row of rows) push(mode, row);
    }
  }
  const results = {};
  for (const [key, e] of collected) {
    const sorted = [...e.values].sort((a, b) => a - b);
    const med = median(e.values);
    const sd = stdev(e.values);
    results[key] = {
      key,
      target: e.target,
      scene: e.scene,
      size: e.size,
      width: 0,
      height: 0,
      runs: e.values.length,
      pooled: {
        n: e.values.length,
        mean_us: round(e.values.reduce((a, b) => a + b, 0) / e.values.length, 3),
        p50_us: round(quantile(sorted, 0.5), 3),
        p95_us: round(quantile(sorted, 0.95), 3),
        p99_us: round(quantile(sorted, 0.99), 3),
        min_us: round(sorted[0], 3),
        max_us: round(sorted[sorted.length - 1], 3),
        stdev_us: round(sd, 3),
      },
      median_of_run_medians_us: round(med, 3),
      mean_of_run_means_us: round(e.values.reduce((a, b) => a + b, 0) / e.values.length, 3),
      stdev_of_run_medians_us: round(sd, 3),
      cv_of_run_medians_pct: round((sd / Math.max(1e-9, med)) * 100, 3),
      run_medians_us: e.values.map((v) => round(v, 3)),
      run_p95_us: e.values.map((v) => round(v, 3)),
      run_p99_us: e.values.map((v) => round(v, 3)),
      run_means_us: e.values.map((v) => round(v, 3)),
    };
  }
  const report = {
    schema: SCHEMA,
    label: opts.label ?? null,
    created_at: new Date().toISOString(),
    toolchain: { node: process.version },
    config: { modes, runs, secs: Number(opts.secs ?? 2), size, native_bin: opts['native-bin'] ?? 'target/debug/client', dist: opts.dist ?? 'dist' },
    results,
  };
  writeFileSync(outPath, JSON.stringify(report, null, 2) + '\n');
  console.log('target         scene                         size        runs  median_us');
  for (const r of Object.values(results)) {
    console.log(
      `${r.target.padEnd(14)} ${r.scene.padEnd(29)} ${r.size.padEnd(11)} ${String(r.runs).padStart(4)}  ${r.median_of_run_medians_us.toFixed(2).padStart(9)}`,
    );
  }
  console.log(`[perf-render] wrote ${outPath}`);
}

try {
  main();
} catch (e) {
  console.error(`perf-render: ${e.message}`);
  process.exitCode = 1;
}
