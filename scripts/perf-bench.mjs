#!/usr/bin/env node
// Repeatable sim-step benchmark runner and before/after comparator.
//
//   node scripts/perf-bench.mjs run --out baseline.json --runs 5 --ticks 300 \
//        --scenes churn,flood,liquids,fire,blast,spells,volley --sizes S,M,L \
//        --targets native,wasm
//   node scripts/perf-bench.mjs compare baseline.json candidate.json
//   node scripts/perf-bench.mjs ab --a-cli old/artificers-cli --b-cli new/artificers-cli \
//        --scenes churn,flood --sizes S
//
// `run` executes `artificers-cli bench --json` in separate processes (native and/or
// wasm32-wasip1 under wasmtime) with a fixed seed, warmup and tick count, aggregates per-run
// medians/p95/p99 and variance, and records hashes, toolchain, machine and load.
// `compare` reports the before/after delta with a bootstrap 95% CI and an exact/Monte-Carlo
// permutation p-value, and says whether a change is a real improvement or noise.
// `ab` runs two binaries interleaved (A,B,B,A per round) on the same host and compares them.
//
// No npm dependencies. Node 20+ (global WebSocket not needed here).

import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const SCHEMA = 'artificers.perf.v1';
const ALL_SCENES = [
  'churn',
  'flood',
  'liquids',
  'fire',
  'blast',
  'spells',
  'volley',
  'react',
  'paint',
  'dig',
  'runes',
  'live',
  'alchemy',
  'tide',
];
const ALL_SIZES = ['S', 'M', 'L'];

function parseArgs(argv) {
  const [cmd, ...rest] = argv;
  const opts = {};
  const positional = [];
  const booleans = new Set(['json', 'quiet', 'verbose', 'fail-on-regression']);
  for (let i = 0; i < rest.length; i++) {
    const a = rest[i];
    if (a.startsWith('--')) {
      const key = a.slice(2);
      const next = rest[i + 1];
      if (booleans.has(key) || next === undefined || next.startsWith('--')) opts[key] = '1';
      else {
        opts[key] = next;
        i++;
      }
    } else positional.push(a);
  }
  return { cmd, opts, positional };
}

const list = (s, all) =>
  s === undefined ? all : String(s).split(',').map((x) => x.trim()).filter(Boolean);
const num = (v, d) => (v === undefined ? d : Number(v));

function quantile(sorted, p) {
  if (!sorted.length) return 0;
  if (sorted.length === 1) return sorted[0];
  const pos = (sorted.length - 1) * p;
  const lo = Math.floor(pos);
  const hi = Math.ceil(pos);
  if (lo === hi) return sorted[lo];
  return sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo);
}

function summarize(samples) {
  const sorted = [...samples].sort((a, b) => a - b);
  const n = sorted.length;
  const mean = sorted.reduce((a, b) => a + b, 0) / Math.max(1, n);
  const variance = n > 1 ? sorted.reduce((a, b) => a + (b - mean) ** 2, 0) / (n - 1) : 0;
  return {
    n,
    mean_us: round(mean, 3),
    p50_us: round(quantile(sorted, 0.5), 3),
    p95_us: round(quantile(sorted, 0.95), 3),
    p99_us: round(quantile(sorted, 0.99), 3),
    min_us: round(sorted[0] ?? 0, 3),
    max_us: round(sorted[n - 1] ?? 0, 3),
    stdev_us: round(Math.sqrt(variance), 3),
  };
}

const round = (x, d = 3) => {
  const f = 10 ** d;
  return Math.round(x * f) / f;
};
const median = (a) => quantile([...a].sort((x, y) => x - y), 0.5);
const stdev = (a) => {
  if (a.length < 2) return 0;
  const m = a.reduce((x, y) => x + y, 0) / a.length;
  return Math.sqrt(a.reduce((x, y) => x + (y - m) ** 2, 0) / (a.length - 1));
};

function commandVersion(cmd, args) {
  const r = spawnSync(cmd, args, { encoding: 'utf8' });
  return r.status === 0 ? r.stdout.trim().split('\n')[0] : null;
}

function gitInfo() {
  const run = (args) => {
    const r = spawnSync('git', args, { cwd: ROOT, encoding: 'utf8' });
    return r.status === 0 ? r.stdout.trim() : null;
  };
  return {
    commit: run(['rev-parse', 'HEAD']),
    branch: run(['rev-parse', '--abbrev-ref', 'HEAD']),
    dirty: (run(['status', '--porcelain']) ?? '') !== '',
  };
}

function hostInfo() {
  let loadavg = null;
  try {
    loadavg = readFileSync('/proc/loadavg', 'utf8').trim().split(/\s+/).slice(0, 3).map(Number);
  } catch {}
  const cpus = os.cpus();
  return {
    platform: `${os.platform()} ${os.release()}`,
    arch: os.arch(),
    ncpu: cpus.length,
    cpu_model: cpus[0]?.model?.trim() ?? 'unknown',
    loadavg,
    mem_gib: round(os.totalmem() / 2 ** 30, 1),
    host_label: process.env.PERF_HOST_LABEL ?? null,
  };
}

function benchArgs(o, scene, size) {
  return [
    'bench',
    '--scene',
    scene,
    '--size',
    size,
    '--seed',
    String(num(o.seed, 1)),
    '--warmup',
    String(num(o.warmup, 60)),
    '--ticks',
    String(num(o.ticks, 300)),
    '--json',
  ];
}

function targetCommand(o, target) {
  if (target === 'native') {
    return { bin: resolve(ROOT, o.cli ?? 'target/debug/artificers-cli'), pre: [] };
  }
  if (target === 'wasm') {
    return {
      bin: o.wasmtime ?? 'wasmtime',
      pre: ['run', resolve(ROOT, o.wasm ?? 'target/wasm32-wasip1/debug/artificers-cli.wasm')],
    };
  }
  throw new Error(`unknown target ${target} (use native or wasm)`);
}

function runOne(o, target, scene, size, label = '') {
  const { bin, pre } = targetCommand(o, target);
  if (target === 'native' && !existsSync(bin)) {
    throw new Error(`missing native binary ${bin}; build with: cargo build -p harness --bin artificers-cli`);
  }
  const args = [...pre, ...benchArgs(o, scene, size)];
  const loadBefore = hostInfo().loadavg;
  const r = spawnSync(bin, args, { encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 });
  const loadAfter = hostInfo().loadavg;
  if (r.status !== 0) {
    throw new Error(`${bin} ${args.join(' ')} failed (${r.status}):\n${r.stderr ?? ''}${r.stdout ?? ''}`);
  }
  let data;
  try {
    data = JSON.parse(r.stdout.trim().split('\n').pop());
  } catch (e) {
    throw new Error(`bad JSON from ${bin} ${args.join(' ')}: ${e}\n${r.stdout}`);
  }
  if (o.verbose) {
    process.stderr.write(
      `[perf] ${label}${target} ${scene} ${size}: mean=${data.tick_us.mean}us p50=${data.tick_us.p50}us p95=${data.tick_us.p95}us hash=${data.final_hash}\n`,
    );
  }
  return { data, loadBefore, loadAfter };
}

function aggregate(key, target, scene, size, runs) {
  const first = runs[0].data;
  const hashes = new Set(runs.map((r) => r.data.final_hash));
  const perRun = runs.map(({ data }) => ({
    mean_us: data.tick_us.mean,
    p50_us: data.tick_us.p50,
    p95_us: data.tick_us.p95,
    p99_us: data.tick_us.p99,
    max_us: data.tick_us.max,
    min_us: data.tick_us.min,
    awake_chunks: data.awake_chunks,
    bodies: data.bodies,
    effects_queued: data.effects_queued,
    final_hash: data.final_hash,
  }));
  const allSamples = runs.flatMap((r) => r.data.tick_us.samples);
  const runMedians = perRun.map((r) => r.p50_us);
  const runP95 = perRun.map((r) => r.p95_us);
  const runP99 = perRun.map((r) => r.p99_us);
  const runMeans = perRun.map((r) => r.mean_us);
  const medOfMed = median(runMedians);
  const sdMed = stdev(runMedians);
  return {
    key,
    target,
    scene,
    size,
    width: first.width,
    height: first.height,
    seed: first.seed,
    warmup: first.warmup,
    ticks: first.ticks,
    runs: runs.length,
    sim_version: first.sim_version,
    content_hash: first.content_hash,
    final_hash: first.final_hash,
    hashes_consistent: hashes.size === 1,
    pooled: summarize(allSamples),
    median_of_run_medians_us: round(medOfMed, 3),
    mean_of_run_means_us: round(runMeans.reduce((a, b) => a + b, 0) / runMeans.length, 3),
    stdev_of_run_medians_us: round(sdMed, 3),
    cv_of_run_medians_pct: round((sdMed / Math.max(1e-9, medOfMed)) * 100, 3),
    run_medians_us: runMedians,
    run_p95_us: runP95,
    run_p99_us: runP99,
    run_means_us: runMeans,
    runs_detail: perRun,
    loadavg_before: runs[0].loadBefore,
    loadavg_after: runs[runs.length - 1].loadAfter,
  };
}

function matrix(o) {
  const scenes = list(o.scenes, ALL_SCENES);
  const sizes = list(o.sizes, ALL_SIZES);
  const targets = list(o.targets, ['native']);
  let pairs = [];
  for (const scene of scenes) for (const size of sizes) pairs.push({ scene, size });
  if (o.shard) {
    const [i, n] = String(o.shard).split('/').map(Number);
    if (!Number.isInteger(i) || !Number.isInteger(n) || n < 1 || i < 0 || i >= n) {
      throw new Error(`bad --shard ${o.shard} (use I/N with 0 <= I < N)`);
    }
    pairs = pairs.filter((_, idx) => idx % n === i);
  }
  return { scenes, sizes, targets, pairs };
}

function cmdRun(o) {
  const { scenes, sizes, targets, pairs } = matrix(o);
  const runs = num(o.runs, 5);
  const outPath = resolve(ROOT, o.out ?? 'tests/out/perf-bench.json');
  const results = {};
  const progress = (msg) => {
    if (!o.quiet) process.stderr.write(`${msg}\n`);
  };
  progress(
    `[perf] ${runs} runs x ${pairs.length} scenario/size pairs x ${targets.length} target(s); ` +
      `warmup=${num(o.warmup, 60)} ticks=${num(o.ticks, 300)} seed=${num(o.seed, 1)}`,
  );
  for (const target of targets) {
    for (const { scene, size } of pairs) {
      const key = `${target}|${scene}|${size}`;
      const collected = [];
      for (let r = 0; r < runs; r++) {
        collected.push(runOne(o, target, scene, size));
        const d = collected[collected.length - 1].data;
        progress(
          `[perf] ${key} run ${r + 1}/${runs}: p50=${d.tick_us.p50}us p95=${d.tick_us.p95}us ` +
            `mean=${d.tick_us.mean}us`,
        );
      }
      results[key] = aggregate(key, target, scene, size, collected);
    }
  }
  // Cross-target determinism check for the same scenario/size/seed.
  const crossTarget = {};
  for (const { scene, size } of pairs) {
    const entries = targets.map((t) => results[`${t}|${scene}|${size}`]).filter(Boolean);
    if (entries.length < 2) continue;
    const hashes = new Set(entries.map((e) => e.final_hash));
    crossTarget[`${scene}|${size}`] = {
      final_hashes: Object.fromEntries(entries.map((e) => [e.target, e.final_hash])),
      identical: hashes.size === 1,
    };
  }
  const report = {
    schema: SCHEMA,
    label: o.label ?? null,
    created_at: new Date().toISOString(),
    host: hostInfo(),
    toolchain: {
      rustc: commandVersion('rustc', ['--version']),
      node: process.version,
      wasmtime: commandVersion(o.wasmtime ?? 'wasmtime', ['--version']),
    },
    git: gitInfo(),
    config: {
      scenes,
      sizes,
      targets,
      runs,
      seed: num(o.seed, 1),
      warmup: num(o.warmup, 60),
      ticks: num(o.ticks, 300),
      shard: o.shard ?? null,
    },
    results,
    cross_target: crossTarget,
  };
  writeFileSync(outPath, JSON.stringify(report, null, 2) + '\n');
  printRunTable(report);
  const badHashes = Object.values(results).filter((r) => !r.hashes_consistent);
  if (badHashes.length) {
    console.error(`[perf] ERROR: runs for ${badHashes.map((r) => r.key).join(', ')} produced different final hashes`);
    process.exitCode = 1;
  }
  console.log(`[perf] wrote ${outPath}`);
}

function printRunTable(report) {
  console.log(
    'target  scene    size  runs  median_us  p95_us  p99_us  cv%    bodies  effects  hash',
  );
  for (const r of Object.values(report.results)) {
    const p95 = summarize(r.run_p95_us);
    const p99 = summarize(r.run_p99_us);
    console.log(
      `${r.target.padEnd(7)} ${r.scene.padEnd(8)} ${r.size.padEnd(4)} ${String(r.runs).padStart(4)}  ` +
        `${r.median_of_run_medians_us.toFixed(1).padStart(9)}  ${median(r.run_p95_us).toFixed(1).padStart(7)}  ` +
        `${median(r.run_p99_us).toFixed(1).padStart(7)}  ${r.cv_of_run_medians_pct.toFixed(1).padStart(5)}  ` +
        `${median(r.runs_detail.map((x) => x.bodies.mean)).toFixed(0).padStart(6)}  ` +
        `${median(r.runs_detail.map((x) => x.effects_queued.mean)).toFixed(0).padStart(7)}  ${r.final_hash.slice(0, 12)}`,
    );
    void p95;
    void p99;
  }
}

// Deterministic PRNG for bootstrap resampling.
function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function bootstrapCI(a, b, iters = 5000, seed = 0x5eed1234) {
  const rnd = mulberry32(seed);
  const diffs = new Array(iters);
  for (let i = 0; i < iters; i++) {
    const sa = Array.from({ length: a.length }, () => a[Math.floor(rnd() * a.length)]);
    const sb = Array.from({ length: b.length }, () => b[Math.floor(rnd() * b.length)]);
    diffs[i] = median(sb) - median(sa);
  }
  diffs.sort((x, y) => x - y);
  return [quantile(diffs, 0.025), quantile(diffs, 0.975)];
}

// Two-sided permutation test for the difference of medians. Exact for small n.
function permutationP(a, b, maxExact = 20000) {
  const n = a.length + b.length;
  const obs = Math.abs(median(b) - median(a));
  const choose = (n, k) => {
    let c = 1;
    for (let i = 0; i < k; i++) c = (c * (n - i)) / (i + 1);
    return Math.round(c);
  };
  const total = choose(n, a.length);
  const eps = 1e-9;
  if (total <= maxExact) {
    const pool = [...a, ...b];
    const pick = new Array(a.length);
    let extreme = 0;
    let count = 0;
    const rec = (start, depth) => {
      if (depth === a.length) {
        const rest = [];
        let p = 0;
        for (let i = 0; i < pool.length; i++) {
          if (p < a.length && pick[p] === i) p++;
          else rest.push(pool[i]);
        }
        const ga = pick.map((i) => pool[i]);
        const diff = Math.abs(median(rest) - median(ga));
        if (diff >= obs - eps) extreme++;
        count++;
        return;
      }
      for (let i = start; i <= pool.length - (a.length - depth); i++) {
        pick[depth] = i;
        rec(i + 1, depth + 1);
      }
    };
    rec(0, 0);
    return extreme / Math.max(1, count);
  }
  const rnd = mulberry32(0xbeefcafe);
  const pool = [...a, ...b];
  let extreme = 0;
  const iters = 20000;
  for (let it = 0; it < iters; it++) {
    // Fisher-Yates shuffle of the pooled values.
    for (let i = pool.length - 1; i > 0; i--) {
      const j = Math.floor(rnd() * (i + 1));
      [pool[i], pool[j]] = [pool[j], pool[i]];
    }
    const ga = pool.slice(0, a.length);
    const gb = pool.slice(a.length);
    if (Math.abs(median(gb) - median(ga)) >= obs - eps) extreme++;
  }
  return (extreme + 1) / (iters + 1);
}

function compareSeries(base, cand, minEffect, alpha) {
  const baseMed = median(base.run_medians_us);
  const candMed = median(cand.run_medians_us);
  const diff = candMed - baseMed;
  const diffPct = (diff / Math.max(1e-9, baseMed)) * 100;
  const ci = bootstrapCI(base.run_medians_us, cand.run_medians_us);
  const ciPct = [(ci[0] / Math.max(1e-9, baseMed)) * 100, (ci[1] / Math.max(1e-9, baseMed)) * 100];
  const p = permutationP(base.run_medians_us, cand.run_medians_us);
  const significant = p <= alpha && (ci[1] < 0 || ci[0] > 0);
  let verdict;
  if (significant && diffPct <= -minEffect) verdict = 'improvement';
  else if (significant && diffPct >= minEffect) verdict = 'regression';
  else if (Math.abs(diffPct) < minEffect) verdict = 'noise (below min effect)';
  else verdict = 'noise (not significant)';

  // p95 comparison uses each run's p95.
  const baseP95 = median(base.run_p95_us);
  const candP95 = median(cand.run_p95_us);
  const p95Pct = ((candP95 - baseP95) / Math.max(1e-9, baseP95)) * 100;
  const p95P = permutationP(base.run_p95_us, cand.run_p95_us);
  return {
    base_median_us: round(baseMed, 2),
    cand_median_us: round(candMed, 2),
    delta_us: round(diff, 2),
    delta_pct: round(diffPct, 2),
    ci95_us: [round(ci[0], 2), round(ci[1], 2)],
    ci95_pct: [round(ciPct[0], 2), round(ciPct[1], 2)],
    permutation_p: round(p, 5),
    verdict,
    base_p95_us: round(baseP95, 2),
    cand_p95_us: round(candP95, 2),
    delta_p95_pct: round(p95Pct, 2),
    p95_permutation_p: round(p95P, 5),
    base_runs: base.run_medians_us,
    cand_runs: cand.run_medians_us,
    base_n: base.runs,
    cand_n: cand.runs,
  };
}

function compareReports(baseReport, candReport, opts) {
  const minEffect = num(opts['min-effect'], 2.0);
  const alpha = num(opts.alpha, 0.05);
  const keys = Object.keys(baseReport.results).filter((k) => candReport.results[k]);
  const onlyBase = Object.keys(baseReport.results).filter((k) => !candReport.results[k]);
  const onlyCand = Object.keys(candReport.results).filter((k) => !baseReport.results[k]);
  const rows = [];
  for (const key of keys) {
    const base = baseReport.results[key];
    const cand = candReport.results[key];
    if (base.target !== cand.target || base.scene !== cand.scene || base.size !== cand.size) {
      throw new Error(`mismatched entry ${key}`);
    }
    rows.push({ key, scene: base.scene, size: base.size, target: base.target, ...compareSeries(base, cand, minEffect, alpha) });
  }
  return { rows, onlyBase, onlyCand, minEffect, alpha };
}

function printCompare(res, opts) {
  console.log(
    `target  scene    size  base_med  cand_med  delta%  ci95%            p       base_p95  cand_p95  p95%    verdict`,
  );
  for (const r of res.rows) {
    console.log(
      `${r.target.padEnd(7)} ${r.scene.padEnd(8)} ${r.size.padEnd(4)} ` +
        `${String(r.base_median_us).padStart(8)}  ${String(r.cand_median_us).padStart(8)}  ` +
        `${(r.delta_pct >= 0 ? '+' : '') + r.delta_pct.toFixed(1)}%  ` +
        `[${r.ci95_pct[0].toFixed(1)}%, ${r.ci95_pct[1].toFixed(1)}%]`.padEnd(16) +
        ` ${r.permutation_p.toFixed(4).padStart(6)}  ` +
        `${String(r.base_p95_us).padStart(8)}  ${String(r.cand_p95_us).padStart(8)}  ` +
        `${(r.delta_p95_pct >= 0 ? '+' : '') + r.delta_p95_pct.toFixed(1)}%`.padEnd(7) +
        ` ${r.verdict}`,
    );
  }
  if (res.onlyBase.length) console.log(`only in baseline: ${res.onlyBase.join(', ')}`);
  if (res.onlyCand.length) console.log(`only in candidate: ${res.onlyCand.join(', ')}`);
  const real = res.rows.filter((r) => r.verdict === 'improvement' || r.verdict === 'regression');
  console.log(
    `\n${real.length}/${res.rows.length} comparisons are real changes at min-effect ${res.minEffect}% alpha ${res.alpha}; ` +
      `improvements=${res.rows.filter((r) => r.verdict === 'improvement').length} ` +
      `regressions=${res.rows.filter((r) => r.verdict === 'regression').length}`,
  );
}

function loadReport(path) {
  const r = JSON.parse(readFileSync(resolve(ROOT, path), 'utf8'));
  if (r.schema !== SCHEMA) throw new Error(`${path}: schema ${r.schema} != ${SCHEMA}`);
  return r;
}

function cmdCompare(o, positional) {
  if (positional.length < 2) throw new Error('usage: perf-bench.mjs compare BASELINE.json CANDIDATE.json [--min-effect PCT] [--alpha A] [--json]');
  const base = loadReport(positional[0]);
  const cand = loadReport(positional[1]);
  const res = compareReports(base, cand, o);
  if (o.json) console.log(JSON.stringify(res, null, 2));
  else {
    console.log(`baseline: ${positional[0]} (${base.label ?? base.git?.commit?.slice(0, 8) ?? '?'})`);
    console.log(`candidate: ${positional[1]} (${cand.label ?? cand.git?.commit?.slice(0, 8) ?? '?'})`);
    printCompare(res, o);
  }
  if (o['fail-on-regression'] && res.rows.some((r) => r.verdict === 'regression')) process.exitCode = 1;
}

function cmdAb(o) {
  if (!o['a-cli'] || !o['b-cli']) throw new Error('ab needs --a-cli PATH and --b-cli PATH');
  const { scenes, sizes, pairs } = matrix({ ...o, targets: 'native' });
  const rounds = num(o.rounds, 3);
  const target = 'native';
  const resultsA = {};
  const resultsB = {};
  const progress = (msg) => {
    if (!o.quiet) process.stderr.write(`${msg}\n`);
  };
  for (const { scene, size } of pairs) {
    const aRuns = [];
    const bRuns = [];
    for (let r = 0; r < rounds; r++) {
      // A, B, B, A per round cancels linear drift.
      for (const who of ['A', 'B', 'B', 'A']) {
        const cli = who === 'A' ? o['a-cli'] : o['b-cli'];
        const res = runOne({ ...o, cli }, target, scene, size, `${who} `);
        if (who === 'A') aRuns.push(res);
        else bRuns.push(res);
      }
      progress(`[perf] ab ${scene} ${size} round ${r + 1}/${rounds} done`);
    }
    const key = `${target}|${scene}|${size}`;
    resultsA[key] = aggregate(key, target, scene, size, aRuns);
    resultsB[key] = aggregate(key, target, scene, size, bRuns);
  }
  const base = {
    schema: SCHEMA,
    label: o['a-label'] ?? o['a-cli'],
    host: hostInfo(),
    git: gitInfo(),
    config: { scenes, sizes, targets: [target], runs: rounds * 2 },
    results: resultsA,
  };
  const cand = { ...base, label: o['b-label'] ?? o['b-cli'], results: resultsB };
  if (o.out) {
    const out = resolve(ROOT, o.out);
    writeFileSync(out, JSON.stringify({ schema: SCHEMA, a: base, b: cand }, null, 2) + '\n');
    progress(`[perf] wrote ${out}`);
  }
  const res = compareReports(base, cand, o);
  console.log(`A: ${base.label}`);
  console.log(`B: ${cand.label}`);
  printCompare(res, o);
  if (o['fail-on-regression'] && res.rows.some((r) => r.verdict === 'regression')) process.exitCode = 1;
}

function usage() {
  console.error(`usage:
  perf-bench.mjs run [--out FILE] [--runs N] [--warmup N] [--ticks N] [--seed N]
                     [--scenes a,b,...] [--sizes S,M,L] [--targets native,wasm]
                     [--cli PATH] [--wasm PATH] [--wasmtime PATH] [--shard I/N]
                     [--label TEXT] [--quiet] [--verbose]
  perf-bench.mjs compare BASELINE.json CANDIDATE.json [--min-effect PCT] [--alpha A]
                        [--json] [--fail-on-regression]
  perf-bench.mjs ab --a-cli PATH --b-cli PATH [--rounds N] [--min-effect PCT]
                    [--alpha A] [--scenes ...] [--sizes ...] [--out FILE]`);
}

const { cmd, opts, positional } = parseArgs(process.argv.slice(2));
try {
  if (cmd === 'run') cmdRun(opts);
  else if (cmd === 'compare') cmdCompare(opts, positional);
  else if (cmd === 'ab') cmdAb(opts);
  else {
    usage();
    process.exitCode = 2;
  }
} catch (e) {
  console.error(`perf-bench: ${e.message}`);
  process.exitCode = 1;
}
