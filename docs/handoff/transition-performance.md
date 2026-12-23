# Simulation performance: transition status · 21 December 2026

Status of the sim performance track at the handover to the new team. Every optimization so far is
behavior-identical: same state hashes, golden replays, hash trails and native vs WASI parity, with no
SIM_VERSION bump.

## Done (on main)

- **CA increments 1 and 2** (`crates/sim/src/sim/ca.rs`): skip-mask scan, branchless writes, inline
  fall and chunk-local wakes. See [docs/perf/2026-12-21-ca-scan.md](../perf/2026-12-21-ca-scan.md).
- **Gas (1) and (2)** (`crates/sim/src/sim/gas.rs`): incremental gas mask sync and back-trace cache,
  integrated in SIM 33/34.
- **Headline run** (`scripts/bench-headline.sh`, [benchmarking.md](../perf/benchmarking.md) §4), on a
  dedicated Fly Machine, `e55c25fc` → v0.34.0:
  - wasm L Flood control p50 22.49 → 14.88 ms, p99 31.52 → 22.49 ms.
  - All ten cases run 14.5–15.8 ms wasm p50.
  - Recorded in commit `8a149f84`, which also moves the Machine push root to `/tmp/bench-headline`.

## Unfinished (local only, branch `feat/sim-perf-headline`, worktree `../artificers-sim-perf`)

- **Gas (3), commit `7f99f485`.** It is `ed7d41bb` amended with the trace-length assertion Astra
  asked for.
  - Change: `GasField::advect_zero` skips the back-trace for all-zero vapor fields.
  - Effect: Live −5.9% WASI and −5.2% native instructions; Flood −0.7%.
  - Evidence: a new differential unit test (mutation-checked); `ca_bench --forms` per-tick trails on
    102 vapor-form cases (Sandbox and Live, native and WASI) identical to v0.34.0; full parity;
    nextest 561 passed.
  - Astra approved it in principle for **after v0.35.0**. Before merging: rebase onto the tag and redo
    parity, including the full-tide idle test and `harness::map_sizes_determinism`
    (`--run-ignored only`), which has not run on this commit.
- This status note is the next commit on the same branch. Nothing here is pushed.
- **2026-12-22: taken over by `feat/gas-step`**, which visits only the cells that can change in every
  pass (`crates/sim/src/sim/gas/rows.rs`) and so replaces `advect_zero`. `ca_bench --forms` came along.

## Deferred follow-up

- **Flood wasm p99 (21–24 ms in the headline) is CA-bound.**
  - The p99 ticks are the first ticks after a match starts, when every chunk is awake. Each makes
    about 220–280k cell updates at about 390 instructions each, with IPC about 2.4.
  - Gas is about 4% of a Flood tick and its grid is fixed-size, so gas work cannot close this gap.
  - The profile is flat (no line above 5%). Micro-tuning would likely give 5–10%, short of the ~26%
    one frame needs.
  - Structural options not started: spreading the start-of-match wake over ticks (a behavior change,
    needs a SIM bump) or a deeper CA layout change. Both need a design decision first.
- **The benchmark's build configuration differs from the shipped one.**
  - Shipped: `--profile web` plus `wasm-opt -Oz`, as in `web/index.html`.
  - Measured: `ca_bench` wasm in the default release profile.
  - The shipped configuration ran 21% fewer WASI instructions on Flood control (31.3G vs 39.9G, same
    hashes). In one partial, noisy wall-clock round in Wasmtime (load about 8) it was **not faster**
    (control p50 11.7 vs 10.5 ms).
  - Unresolved. Do not infer browser frame times from instruction counts or from Wasmtime. Measure
    the shipped configuration's median and tail in a browser before acting.
  - `bench-headline.sh` could build the shipped configuration (wasm-opt is only in the full dev
    shell).
- Gas `step` itself (vorticity, corner turning, owner/infusion advection) and `project` were profiled
  for Live. The remaining cost is spread thin, so expect only small gains there.
