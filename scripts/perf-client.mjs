#!/usr/bin/env node
// Client-side CPU cost benchmarks driven by the sim: grid upload packing and MatchView sync.
//
//   node scripts/perf-client.mjs run --runs 5 --out tests/out/perf-client.json
//   node scripts/perf-bench.mjs compare baseline-client.json candidate-client.json
//
// Runs the ignored native client benchmarks (no graphics context needed):
//   time_cell_rects — choose which rects of the Rgba8Uint cell texture to send (a tenth, half, all of the chunks dirty)
//   time_match_sync — MatchView::sync copy from sim cells into the client shadow + dirty rects
// Each benchmark reports its own median of seven batches of 200 calls; this script repeats the
// process `--runs` times, aggregates median/p95/stdev, and writes the same artificers.perf.v1
// schema as scripts/perf-bench.mjs so its compare command works on client results too.
//
// For rendered frame costs use the existing browser/native paths:
//   node scripts/web-bench.mjs --query 'bench=1' --until 'BENCH DONE' --timeout 240
//   node scripts/perf-chaos.mjs   (perf inspector, draw counts, frame percentiles, WASM heap)
//   cargo run -p client -- --headless --bench --secs 3 --no-audio   (native offscreen frame costs)

import { spawnSync } from 'node:child_process';
import { writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const SCHEMA = 'artificers.perf.v1';

function parseArgs(argv) {
  const [cmd, ...rest] = argv;
  const opts = {};
  for (let i = 0; i < rest.length; i++) {
    if (rest[i].startsWith('--')) {
      const k = rest[i].slice(2);
      const v = rest[i + 1] && !rest[i + 1].startsWith('--') ? rest[++i] : '1';
      opts[k] = v;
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

function runTest(name) {
  const net = name === 'time_net_paths';
  const args = net
    ? ['test', '-p', 'harness', '--locked', '--lib', name, '--', '--ignored', '--nocapture']
    : ['test', '-p', 'client', '--locked', name, '--', '--ignored', '--nocapture'];
  const r = spawnSync('cargo', args, { cwd: ROOT, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
  if (r.status !== 0) {
    throw new Error(`cargo ${args.join(' ')} failed (${r.status}):\n${r.stderr ?? ''}${r.stdout ?? ''}`);
  }
  const out = `${r.stdout ?? ''}\n${r.stderr ?? ''}`;
  const rows = [];
  if (name === 'time_cell_rects') {
    for (const line of out.split('\n')) {
      const m = /^rects (\d+)x(\d+) (\S+) median (\d+) ns bytes (\d+)/.exec(line.trim());
      if (m) rows.push({ w: Number(m[1]), h: Number(m[2]), metric: `rects-${m[3]}`, ns: Number(m[4]), bytes: Number(m[5]) });
    }
  } else if (name === 'time_match_sync') {
    for (const line of out.split('\n')) {
      const m = /^sync (\d+)x(\d+) edited=(true|false) median (\d+) ns/.exec(line.trim());
      if (m) rows.push({ w: Number(m[1]), h: Number(m[2]), metric: `sync-${m[3] === 'true' ? 'edit' : 'idle'}`, ns: Number(m[4]) });
    }
  } else if (name === 'time_net_paths') {
    for (const line of out.split('\n')) {
      const m = /^net (\S+) median (\d+) ns(?: bytes (\d+))?/.exec(line.trim());
      if (m) rows.push({ w: 512, h: 288, metric: `net-${m[1]}`, ns: Number(m[2]), bytes: m[3] ? Number(m[3]) : undefined });
    }
  }
  if (!rows.length) throw new Error(`no benchmark lines found in ${name} output:\n${out.slice(-2000)}`);
  return rows;
}

function main() {
  const { cmd, opts } = parseArgs(process.argv.slice(2));
  if (cmd !== 'run') {
    console.error('usage: perf-client.mjs run [--runs N] [--out FILE] [--tests rects,sync] [--sizes 512x288,768x432,1024x576] [--label TEXT]');
    process.exitCode = 2;
    return;
  }
  const runs = Number(opts.runs ?? 5);
  const tests = String(opts.tests ?? 'rects,sync').split(',').map((s) => s.trim());
  const sizes = new Set(String(opts.sizes ?? '512x288,768x432,1024x576').split(',').map((s) => s.trim()));
  const outPath = resolve(ROOT, opts.out ?? 'tests/out/perf-client.json');
  const collected = new Map();
  for (let run = 0; run < runs; run++) {
    for (const t of tests) {
      const testName =
        t === 'rects'
          ? 'time_cell_rects'
          : t === 'sync'
            ? 'time_match_sync'
            : t === 'net'
              ? 'time_net_paths'
              : t;
      const rows = runTest(testName);
      for (const row of rows) {
        const size = `${row.w}x${row.h}`;
        if (!sizes.has(size)) continue;
        const key = `${row.metric}|${size}`;
        if (!collected.has(key)) collected.set(key, { metric: row.metric, w: row.w, h: row.h, values: [], bytes: row.bytes });
        collected.get(key).values.push(row.ns / 1000); // ns -> us
      }
    }
    process.stderr.write(`[perf-client] run ${run + 1}/${runs} done\n`);
  }
  const results = {};
  for (const [key, { metric, w, h, values, bytes }] of collected) {
    const sorted = [...values].sort((a, b) => a - b);
    const med = median(values);
    const sd = stdev(values);
    const scene = metric;
    const size = `${w}x${h}`;
    const fullKey = `native|${scene}|${size}`;
    results[fullKey] = {
      key: fullKey,
      target: 'native',
      scene,
      size,
      width: w,
      height: h,
      runs: values.length,
      pooled: {
        n: values.length,
        mean_us: round(values.reduce((a, b) => a + b, 0) / values.length, 3),
        p50_us: round(quantile(sorted, 0.5), 3),
        p95_us: round(quantile(sorted, 0.95), 3),
        p99_us: round(quantile(sorted, 0.99), 3),
        min_us: round(sorted[0], 3),
        max_us: round(sorted[sorted.length - 1], 3),
        stdev_us: round(sd, 3),
      },
      median_of_run_medians_us: round(med, 3),
      mean_of_run_means_us: round(values.reduce((a, b) => a + b, 0) / values.length, 3),
      stdev_of_run_medians_us: round(sd, 3),
      cv_of_run_medians_pct: round((sd / Math.max(1e-9, med)) * 100, 3),
      run_medians_us: values.map((v) => round(v, 3)),
      run_p95_us: values.map((v) => round(v, 3)),
      run_p99_us: values.map((v) => round(v, 3)),
      run_means_us: values.map((v) => round(v, 3)),
      bytes: bytes ?? null,
    };
  }
  const report = {
    schema: SCHEMA,
    label: opts.label ?? null,
    created_at: new Date().toISOString(),
    toolchain: { node: process.version },
    config: { runs, tests, sizes: [...sizes], targets: ['native'] },
    results,
  };
  writeFileSync(outPath, JSON.stringify(report, null, 2) + '\n');
  console.log('metric           size      runs  median_us   cv%    bytes');
  for (const r of Object.values(results)) {
    console.log(
      `${r.scene.padEnd(16)} ${r.size.padEnd(9)} ${String(r.runs).padStart(4)}  ` +
        `${r.median_of_run_medians_us.toFixed(3).padStart(9)}  ${r.cv_of_run_medians_pct.toFixed(1).padStart(5)}  ` +
        `${r.bytes ?? ''}`,
    );
  }
  console.log(`[perf-client] wrote ${outPath}`);
}

try {
  main();
} catch (e) {
  console.error(`perf-client: ${e.message}`);
  process.exitCode = 1;
}
