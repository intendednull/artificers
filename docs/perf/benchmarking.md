# Performance benchmarking and optimization process

Living guide for measuring Artificers performance and for making performance changes that are
provably behavior-preserving. Earlier dated reports in this directory (`2026-12-14-*.md`) are
historical; this file is the current workflow.

## 1. What we measure

Player-visible performance has two layers:

1. **Simulation step time** — the deterministic integer simulation (`Sim::tick` /
   `Sim::tick_multi`): cellular automaton, reactions, explosions, spells, projectiles, six-seat
   live play. The target is 16,667 µs per tick at 60 Hz, but a real match has catch-up frames and
   runs on slower phones, so lower is always better. Benchmarks measure per-tick wall time with
   `std::time::Instant` in the harness (never inside `sim`).
2. **Client frame costs driven by the sim** — copying sim dirty rectangles into the renderer
   (`MatchView::sync`), packing the 4-byte cells into the GPU upload buffer
   (`world_render::pack`), and the rendered frame itself (upload, Bevy schedules, draw calls,
   audio, UI). Rendered frame costs are measured with the existing browser/native tools below;
   CPU-only client costs have ignored benchmarks runnable without a GPU.

Rules for all benchmarks:

- Fixed deterministic scenario, seed, warmup and tick count. Report all of them.
- Multiple independent runs/processes. Report median, p95, p99, variance (stdev/CV) and run count.
- Record the machine, CPU model, load, toolchain (`rustc --version`), commit and dirty state.
- Compare only measurements taken on the same host close together, preferably interleaved
  A/B/B/A. Never compare numbers from different hosts or different days as if they were one
  experiment.
- A change is kept only if the tooling says it is a real win (or, for sub-2% changes, if both
  wall time and deterministic instruction count agree). Record before/after numbers per commit.

## 2. Existing tools surveyed

| Tool | What it measures | Notes |
| :--- | :--- | :--- |
| `artificers-cli bench` | Sim tick time for synthetic arenas | Now supports `churn`, `flood`, `liquids`, `fire`, `blast`, `spells`, `volley`, `react`, `paint`, `dig`, `runes`, `live`, `alchemy`, `tide`, sizes `S`/`M`/`L`/`XS`/`WIDE`/`TALL`/`WxH`, and `--json`. |
| `scripts/perf-bench.mjs` | Multi-run native + WASM sim benchmarking, statistics, A/B comparison | New; wraps the CLI above. |
| `scripts/perf-client.mjs` | Client CPU costs (choosing the upload, MatchView sync) and lockstep/net paths (`--tests net`) | Wraps the ignored tests below; emits the same schema as `perf-bench`. |
| `crates/client` ignored tests | `time_cell_rects` (choosing the upload), `time_match_sync` (sim → client copy) | Run with `cargo test -p client --locked <name> -- --ignored --nocapture` in the full flake. |
| `crates/harness` ignored `time_net_paths` | Golden-replay tick, periodic `state_hash`, `snapshot`, `restore` | `cargo test -p harness --locked --lib time_net_paths -- --ignored --nocapture`; `perf-client --tests net`. |
| `docs/perf/coverage.md` | Coverage matrix: what scenarios/gates exercise vs gaps | Update it when adding scenarios/features. |
| Native headless client `--bench` | Frame time, sim/ticks, pack/write/upload stats per scene | `cargo run -p client -- --headless --bench --secs 3 --no-audio`; uses the offscreen renderer. |
| `scripts/web-bench.mjs --query 'bench=1'` | Browser frame benchmark (`BENCH` lines, `BENCH DONE`) | Trunk `dist/` build, headless Chromium + SwiftShader; see script header. |
| `scripts/perf-chaos.mjs` | Browser chaos profile: frame percentiles, draw counts, uniform uploads, WASM heap, F9 inspector report | Most realistic end-to-end browser load; SwiftShader deltas only. |
| `scripts/perf-summary.mjs` | Summarizes inspector reports captured by the device runner | `node scripts/perf-summary.mjs reports/*.json`. |
| F9 perf inspector | In-game 10 s frame p50/p95/p99/max, hitches with cause attribution, device/GPU, WASM heap | Always-on cheap ring; report schema `artificers.perf.v1`; `window.__artificers_perf_report()`. |

## 3. Sim benchmark scenarios

`artificers-cli bench` runs on the shipped content tables (`play::content()`), so materials,
reactions, blasts and spellbooks are the real ones. Pure automaton scenarios run in a solo
Sandbox (one seat, no turn machine transitions and no early match end); spell scenarios run a
six-seat open Sandbox (respawns, no win condition) with scripted deterministic casts.

| Scene | Load | What it exercises |
| :--- | :--- | :--- |
| `churn` | Terrain, lakes, platforms, sparse reactive rain | Typical busy turn; baseline mix. |
| `flood` | ~60–65% of the air full of mixed loose matter | Worst-case CA: every chunk awake, falling/rising, reactions and gunpowder chains. |
| `liquids` | Four tall water/oil/acid/lava columns with stone dividers | Heavy liquid flow, displacement, acid/lava/water reactions. |
| `fire` | Wooden lattice, oil, scattered fire/ember | Burning, flame/smoke emission, ignition spread, wood → ember. |
| `blast` | Powder-keg blocks on wood shelves, scattered igniters | Gunpowder chain explosions, crater carving, halo ignition. |
| `spells` | Six seats, shipped spellbooks, scripted casts on normal live cooldowns | Projectiles, spell chains and reactive terrain. |
| `volley` | Six seats, `NoCooldowns(true)`, one scripted cast per tick cycling all 7 slots | Many simultaneous projectiles and large effects approaching the body cap. Track queue pressure. |
| `react` | Every shipped material/reaction family mixed above the terrain | Acid corrosion, lava/water, ice/snow, gas flash, slime+flux/electricity, brimstone/water, sand/lava, conduction, gunpowder chains. |
| `paint` | Six Geoclast seats sending scripted `CastStroke` polylines | Stone and enhanced Ice strokes on the first and sixth shortcuts. |
| `dig` | Six Geoclast and Volta seats aiming their seven spells at the terrain | Durability tiers, stamps, shatter waves, carving. |
| `runes` | Five starters and a sixth book exercising the remaining active workshop choices and six Swift utilities | All five emitters, modifiers, triggers, enhancements and Swift actions. |
| `live` | Six-seat Live Trial (`MatchMode::Live`) with casts, movement/hover and swifts | Live timers, rotation, statuses, win/death paths, normal cooldowns. |
| `alchemy` | Six-seat open Sandbox using `SandboxOp::Paint` (all 28 materials on spawns), `SpawnDummy`, casts | Alchemy Lab paint/erase, up to 16 artificers, contact statuses, effects chains. |
| `tide` | Turn-based duel, short phases, `start_round=1` LavaTide, high HP | Rising Lava Tide row writes + turn machine over a default 60/300 run. |

Default run: seed `1`, warmup `60`, ticks `300`. Map sizes: `S` 512×288, `M` 768×432, `L`
1024×576. `--json` emits `artificers.bench.v1` with per-tick samples, pooled stats, awake chunks,
live body/effect counts, `sim_version`, `content_hash` and the final `state_hash` after the
measured ticks (outside the timed loop). The final hash is a cheap determinism check: a
behavior-preserving optimization must leave it identical for the same scene/size/seed.

Build and run directly (inside `nix develop .#headless`):

```sh
cargo build -p harness --bin artificers-cli --locked
./target/debug/artificers-cli bench --scene flood --size S --seed 1 --warmup 60 --ticks 300
./target/debug/artificers-cli bench --scene volley --size L --seed 1 --warmup 60 --ticks 300 --json
```

Per-system tick breakdown (input, artificers, bodies, effects, ca, contact, turn, other) is
available in the JSON `profile` field when built with the non-default `profile` feature:

```sh
cargo build -p harness --bin artificers-cli --features profile --locked
./target/debug/artificers-cli bench --scene flood --size S --seed 1 --warmup 60 --ticks 300 --json
# same with --target wasm32-wasip1 under wasmtime; see docs/perf/breakdown.md
```

The profiler uses a harness-supplied clock callback; `sim` remains integer-only and has no
`std::time`. Without the feature the JSON `profile` field is null and there is no overhead.

WASM (`wasm32-wasip1` under `wasmtime`) uses the same CLI and scenarios:

```sh
cargo build -p harness --bin artificers-cli --target wasm32-wasip1 --locked
wasmtime run target/wasm32-wasip1/debug/artificers-cli.wasm bench --scene churn --size S --seed 1 --warmup 60 --ticks 300 --json
```

## 4. Running a repeatable benchmark matrix

`scripts/perf-bench.mjs` spawns one process per run, aggregates per-run medians/p95/p99 and
variance, and checks that all runs (and native vs wasm) produce the same final hash.

```sh
# 5 independent runs per scene/size, native and wasm, write JSON
node scripts/perf-bench.mjs run \
  --scenes churn,flood,liquids,fire,blast,spells,volley \
  --sizes S,M,L --targets native,wasm \
  --runs 5 --seed 1 --warmup 60 --ticks 300 \
  --label baseline --out tests/out/perf-baseline.json

# Compare two result files: prints median/p95 deltas, bootstrap CI, permutation p, verdict
node scripts/perf-bench.mjs compare tests/out/perf-baseline.json tests/out/perf-candidate.json

# Or run two binaries interleaved A,B,B,A on the same host and compare directly
node scripts/perf-bench.mjs ab \
  --a-cli target/debug/artificers-cli.baseline --b-cli target/debug/artificers-cli \
  --scenes churn,flood,liquids,fire,blast,spells,volley --sizes S \
  --rounds 3 --seed 1 --warmup 60 --ticks 300
```

Output JSON (`artificers.perf.v1`) stores, per `target|scene|size`:

- `pooled`: mean, p50, p95, p99, min, max, stdev over all tick samples.
- `run_medians_us`, `run_p95_us`, `run_p99_us`, `run_means_us`: one value per independent run.
- `median_of_run_medians_us`, `stdev_of_run_medians_us`, `cv_of_run_medians_pct`.
- `runs_detail` (awake chunks, bodies, effects per run), `final_hash`, `hashes_consistent`,
  `loadavg_before/after`.
- Top-level host (platform, arch, CPU model, ncpu, memory, load), toolchain (`rustc`, `node`,
  `wasmtime`), git commit/branch/dirty, and `cross_target` final-hash equality.

### How `compare` decides improvement vs noise

For each matching key it takes the per-run medians (independent samples; within-run tick samples
are autocorrelated, so they are not treated as independent):

1. `delta% = (candidate_median - baseline_median) / baseline_median * 100` (negative is faster).
2. Bootstrap 95% CI (5,000 resamples, deterministic PRNG) for the difference of medians.
3. Two-sided permutation test for the difference of medians (exact enumeration for small run
   counts, deterministic Monte-Carlo otherwise) → `permutation_p`.
4. Verdict:
   - **improvement** — CI entirely below 0, `p <= alpha` (default 0.05), `delta <= -min-effect`
     (default 2%).
   - **regression** — CI entirely above 0, `p <= alpha`, `delta >= min-effect`.
   - **noise (below min effect)** — effect smaller than `--min-effect`.
   - **noise (not significant)** — CI crosses 0 or `p > alpha`.
   The p95 columns are compared the same way (medians of per-run p95s, delta%, permutation p) but
   the verdict uses the median.

With 5 runs per side the exact permutation p can reach about 0.008; with 3 runs per side it cannot
reach 0.05. Use `--runs 5` or more, or `ab --rounds 3` (6 runs per side, p can reach ~0.002) for
final claims. `--min-effect` is tunable; `--fail-on-regression` exits nonzero on any regression.
For changes below 2% (where Sprite wall-clock noise can hide a real win), use deterministic
instruction counts with callgrind (below) alongside wall time.

### Multi-sprite runs and forks

Sprites share vCPUs with other tenants; a single Sprite can show run-to-run drift across minutes
(observed 5–20% on the shared box when other jobs were active). For correctness/build matrices
use Sprites freely. For a timing experiment, either run both builds interleaved on the same
Sprite (`ab`) or fork many Sprites and shard the matrix:

- `--shard I/N` splits the `scenes × sizes` matrix round-robin; run the same command on each host
  with `{index}/{count}` (e.g. `node scripts/perf-bench.mjs run --shard {index}/{count} ...`).
- Prepare one Sprite template with the repo and compiled binaries, then fork N Sprites from it
  (`fly-dispatch compute template create NAME --needs nix,cpu=8,mem=16G --with nix --seed
  repo.tar.gz --setup '...'` and `compute up --from NAME --count N`). Forks start in seconds and
  get independent hosts.
- Measured on 10 forked Sprites from one template, each running 5 × 300-tick runs of six S
  scenarios: host-median spread was 1–3% (max/min ratio 1.01–1.03×, across-host CV 0.3–0.9%) and
  within-host run CV was 0.4–1.4% (`churn` 869–878 µs, `flood` 2802–2888 µs, `liquids`
  1936–1973 µs, `blast` 1579–1617 µs, `spells` 444–450 µs, `volley` 908–919 µs). So a 10-Sprite
  matrix **is usable** for timing when the Sprites are forked and run together; it is still
  shared vCPU, so run baseline and candidate in the same batch and keep final headline numbers on
  a dedicated Machine.
- Put `--json` before `--` on `compute exec`/`compute run`; flags after the command are appended
  to the remote command (a long quoted command then fails with `not found`). Long remote shell
  loops work best through `compute exec` or a script file, not a raw `compute run` command.
- Sprites are shared-vCPU; for final before/after numbers use a dedicated Machine (below), not a
  Sprite. Record every host/job and tear down when done.

### Where to run

- **Local** (operator's machine): check `box-state --json`; do not take timings if state is
  `gaming` or 1-minute load is above ~12. Use local only for correctness/builds when busy.
- **Fly Sprites**: preferred for builds, correctness gates and iterative A/B comparisons.
  Build a slim tarball first: the repo is ~41 MB mostly `web/music/`; push a tarball excluding
  `.git`, `target`, `web/music` (~3 MB), extract on the host, and run inside
  `nix develop .#headless` with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
  CI_JOBS=4 ARTIFICERS_NO_AUDIO=1`. `compute push`/`exec` (or a template) avoids the `compute run`
  raw-shell quoting pitfall seen with long compound commands.
- **Fly Machines (final timing only)**: dedicated vCPUs, much lower jitter. Use
  `fly-dispatch compute up --backend machine --profile heavy --job <job> --ttl 1h --yes`, run the
  final matrix (native + wasm, S/M/L, 5+ runs), then immediately
  `fly-dispatch --json compute down --backend machine --job <job>` and verify `compute ls` has 0
  hosts for the job. Do not keep a Machine around for exploration or builds; use Sprites for
  those.

### Headline run (one command, no human in the loop)

`scripts/bench-headline.sh` turns the Machine recipe above into a single repeatable command.
Any agent can re-measure with it (AGENTS.md rule 14):

```sh
scripts/bench-headline.sh BASE_REF NEW_REF       # defaults: origin/main HEAD
BACKEND=sprite REPS=1 ROUNDS=1 CASES="control brush" scripts/bench-headline.sh e55c25fc HEAD  # cheap rehearsal
DRY_RUN=1 scripts/bench-headline.sh              # build and stage only, print the fly-dispatch plan
```

It re-enters `nix develop .#headless` if needed and takes these steps:

1. It builds `ca_bench` (native release and `wasm32-wasip1` release) at both refs. Each ref gets a
   detached worktree and its own target dir under `target/headline/`. The **same** bench source
   (this checkout's `crates/harness/examples/ca_bench.rs`) is used for both refs, so both sides run
   identical measurement code. The builds use `JOBS=2` by default for the shared host.
2. It stages a payload: the binaries, their glibc loader and shared libraries from the Nix
   closure (so the host image's glibc does not matter), a manifest with both SHAs, rustc and
   Wasmtime versions, and a generated `run.sh`.
3. One `fly-dispatch compute run` brings up one host. By default that is a dedicated-CPU
   Machine, `--profile heavy` (16 vCPU). The run pushes the payload and executes `run.sh`. On the
   host it downloads the upstream Wasmtime release matching the local version. It runs `ROUNDS`
   interleaved native rounds (base, new), then Wasm, then two-seat Live Trial on native and Wasm,
   each `ca_bench --reps REPS` with wall-clock timing. The run then pulls the results and tears
   the host down.
4. It checks `compute ls --job <job>` for 0 hosts. If a host is left, it runs `compute down` and
   fails.
5. It writes `target/headline/<job>/summary.md`. The summary holds the host spec, the list-price
   cost, and the p50 / p99 per case and mode for base and new. It also says whether the final
   hashes of base and new match per case: "yes" is expected for behaviour-identical work, and
   "no" is informational for a deliberate SIM change. The raw `result.txt`, `run.json` and the
   payload stay beside it.

The script exits 0 only when the host run succeeded and no host is left up. Headline numbers come
from `BACKEND=machine`. A Sprite run is a rehearsal of the pipeline: it uses shared vCPU and is
good only for direction. For behaviour-identical work, run the parity checks in §6 separately;
the headline run measures only.

## 5. Client benchmarks

```sh
# Full flake shell (client needs Wayland/X11 pkg-config; .#headless does not include them)
nix develop
# 5 runs of the ignored native client tests; writes artificers.perf.v1
node scripts/perf-client.mjs run --runs 5 --out tests/out/perf-client.json
node scripts/perf-bench.mjs compare tests/out/client-base.json tests/out/client-new.json
# Add --tests rects,sync,net to also measure the harness lockstep/net paths
# (golden-replay tick, state_hash, snapshot, restore) in the same result schema.
```

`time_cell_rects` measures choosing which rects of the `Rgba8Uint` cell texture to send, with a tenth, half
and all of the chunks dirty, at 512×288, 768×432 and 1024×576. `time_match_sync`
measures `MatchView::sync` (dirty-rect copy from sim to client shadow plus actor refresh) idle and
with one painted cell per frame. Both print medians of seven batches of 200 calls; `perf-client`
repeats the process for variance and emits the same schema as `perf-bench` so `compare` works.

Rendered frame costs (GPU/compositor/UI/audio) are automated by `scripts/perf-render.mjs`:

```sh
# Full flake; build the native client and/or dist/ first
cargo build -p client && trunk build
node scripts/perf-render.mjs run --modes native,browser --runs 3 --secs 2 \
     --native-bin target/debug/client --dist dist --out tests/out/perf-render.json
node scripts/perf-bench.mjs compare tests/out/render-base.json tests/out/render-new.json
```

It parses the client's `BENCH scene=... upload=... dt_ms=... dt_p95=... cpu_ms=...
cpu_p95=... sim_us=... tick_us=... pack_us=... write_us=...` lines from native headless
(`--headless --bench`) and browser `web-bench.mjs --query bench=1` (headless Chromium,
SwiftShader by default), repeats them, and emits `artificers.perf.v1` timing metrics in µs.
Browser client frame breakdown (outside the sim) uses `scripts/perf-frame.mjs` (raw CDP over the
Playwright Chromium plumbing): V8 sampling profile, Chrome trace, rAF/WebGL/WASM-heap counters
and Linux `/proc` renderer main-thread CPU (excluding SwiftShader GPU-process CPU) over isolated
pages:

```sh
# full flake; dist/ from trunk build
nix develop --command node scripts/perf-frame.mjs --dist dist \
  --out tests/out/frame.json --secs 4 \
  --scenarios title,spellcraft,match,trial,chaos,bench-storm,bench-starter
```

`?bench=1&bench_scene=<scene>` runs one benchmark scene in isolation (e.g. `storm`). See
`docs/perf/breakdown-client.md` for the scenario list, columns and which numbers are trustworthy
under SwiftShader. `scripts/perf-chaos.mjs` drives the game over CDP and reads
`window.__artificers_perf_report()`. Use the same hook for unattended device runs and
`node scripts/perf-summary.mjs reports/*.json` for the captured inspector reports. Keep raw
reports local. The client lead owns hardware captures, the Live Trial builder owns Android
emulation, and the [measurement ledger](../playtest/coverage-map.md#measurement-owners)
tracks which combinations still lack a runner.

Cold-load timeline and WASM size: `scripts/perf-load.mjs` measures fresh-context download,
`WebAssembly.instantiateStreaming` duration, first rAF and title-ready time (serves `.br` siblings
when present; `--throttle-kbps 10000` emulates a link):

```sh
nix develop --command node scripts/perf-load.mjs --dist dist --runs 5 --out tests/out/load.json
nix develop --command node scripts/perf-load.mjs --dist dist --runs 3 --throttle-kbps 10000 --out tests/out/load-10m.json
```

What a player waits for, up to the Lab, a link's place and the first turn: `scripts/perf-wait.mjs` (phone and desktop, compressed files, real links).

Release size gate: `trunk build --release --cargo-profile web && scripts/check-wasm-size.sh
dist/*.wasm` (budget 5.5 MB brotli; operator decision 2026-12-16: keep sim opt-level 3, never
trade runtime speed for bytes, raise budget with a PR note if a speed win needs it). Size/load
history and hash-changing sim backlog: `docs/perf/2026-12-16-phase6.md`,
`docs/perf/backlog.md`.

## 6. Optimization loop (what to do for each change)

1. **Pick a workload and a hypothesis.** Use the scenario table; profile before guessing.
2. **Profile.** On a Sprite, install/run callgrind through Nix:
   ```sh
   nix shell nixpkgs#valgrind -c bash -c \
     'valgrind --tool=callgrind --callgrind-out-file=/tmp/cg.out ./target/debug/artificers-cli bench --scene flood --size S --seed 1 --warmup 20 --ticks 80 >/dev/null 2>&1; callgrind_annotate /tmp/cg.out | grep -A20 file:function'
   ```
   Callgrind instruction counts (`Ir`) are deterministic for a fixed scenario/seed and reveal hot
   functions even when wall-clock is noisy. Use wall time for the verdict; use `Ir` to confirm
   sub-2% changes and to catch code-size/inlining regressions. Remember startup/level loading
   (`miniz_oxide`, `level_data_sized`) is included in callgrind totals but not in the timed ticks.
3. **Capture a baseline binary** (`cp target/debug/artificers-cli target/debug/artificers-cli.base`)
   and a baseline JSON for the scenes/sizes you will touch.
4. **Make one behavior-preserving change.** Keep it mechanical: same operations in the same
   order, same random draws, same writes/wakes/MOVED bits/dirty chunks. No gameplay, balance,
   content or render look changes. Do not bump `SIM_VERSION`/`PROTO_VERSION`/`OBS`; do not
   re-bless goldens.
5. **Prove determinism first.** Compare `final_hash` from `--json` for every scene/size against
   the baseline binary (or stored hashes), then run the correctness gates (below).
6. **Measure.** Use `perf-bench.mjs ab` interleaved on the same Sprite for iteration, with enough
   runs to be meaningful; if a change looks neutral or regresses, revert it (examples from this
   pass: inlining `fall`/`rise` regressed ~5–10%; a flow-loop rewrite and a `swap_cells` variant
   were neutral; all were dropped).
7. **Keep only real wins.** Commit each kept optimization with its before/after numbers and why
   it is behavior-preserving. A commit that changes output even by one bit must be dropped (or
   escalated to the concierge/spec owner before going further).
8. **Final numbers** on a dedicated Machine for the full matrix (native + wasm, S/M/L, 5+ runs)
   and tear the Machine down immediately. Record the machine/CPU/load and `rustc --version`.
9. **Full gate** (`scripts/ci.sh`; on a Sprite for client/trunk if needed) and visual parity
   (existing snapshot/UI tests unchanged). Open/update the PR; never merge it.

### Correctness gates (run before opening/updating the PR)

```sh
# Full project gate (client + trunk + P2P + INV-2 + golden replays); use CI_HEADLESS=1 for
# headless-only checks. On a Sprite, use the full shell for client/trunk.
scripts/ci.sh

# Targeted determinism checks while iterating (headless shell):
cargo nextest run -p sim -p harness -p content
cargo build -p harness --bin artificers-cli --locked
cargo build -p harness --bin artificers-cli --target wasm32-wasip1 --locked
./target/debug/artificers-cli replay verify tests/replays/*.json
for seed in 1 7 42; do
  diff <(./target/debug/artificers-cli hash-trail --seed $seed --ticks 1200 --every 60) \
       <(wasmtime run target/wasm32-wasip1/debug/artificers-cli.wasm hash-trail --seed $seed --ticks 1200 --every 60)
done
```

The golden replay corpus is unchanged; never re-record it for a performance change. The new
benchmark scenarios are not golden replays, but their `final_hash` across native/wasm and across
before/after is checked too.

For automaton or gas work, `ca_bench` also prints a **per-tick trail digest**: the state hashes
after every tick, folded together. Two builds with the same `trail` agree on every intermediate
state, not just the last. Diff these lines between the two builds, on both targets:

```sh
ca_bench                                                 # ten L Flood casts, 300 ticks
ca_bench --live                                          # the same casts, two-seat Live Trial
ca_bench --ticks 120 --scenes churn,liquids,fire,blast,react,paint
wasmtime run ca_bench.wasm [the same arguments]
```

Strip the timing columns first, e.g. `sed -E 's/p50_us=.* hash=/hash=/'`.

## 7. Adding a scenario or benchmark

- Add the variant to `crates/harness/src/arena.rs` (`Scene`, `parse`, `name`, level generator).
  Keep generation deterministic in `(w, h, seed, scene)` and integer-only.
- For pure CA scenes use a solo Sandbox (`ca_bench_sim`); for scripted spell scenes add the input
  policy in `crates/harness/src/lib.rs` `bench_inputs` and six spawns in `level_data_sized` when
  `scene.is_spell_scene()`. Ensure the level validates (terrain density 12–72%, spawn clearance
  and footing).
- Add the name to `ALL_SCENES` in `scripts/perf-bench.mjs`.
- Add a regression test if the scenario should stay buildable/runnable (see harness tests).
- Record its baseline in `docs/perf/` with the exact command.

## 8. Profiling notes and limitations

- `Callgrind` on a Sprite is the fastest reliable way to see hot functions. `perf` may not have
  kernel permission in the Sprite sandbox; valgrind works. Keep `--warmup`/`--ticks` small (e.g.
  20/80) for profiling; callgrind is ~50× slower.
- Sprite shared vCPU noise is real: single-host runs can drift 5–20% across minutes. Interleave
  A/B/B/A (`ab`) and/or fork multiple Sprites; use Machines only for final numbers. A 10-Sprite
  spread experiment is the way to quantify host variance when planning a big matrix.
- Tick timing uses microsecond resolution; on very fast scenes prefer `--ticks 300+` and report
  medians of run medians, not single ticks.
- SwiftShader browser numbers are useful for deltas only, never absolute frame rates.
- The current scenarios cover the main CA materials, chains, spells and six-seat live load, but
  not every rune/module pair or reaction combination yet. When looking for more headroom, add
  matrix-style scenarios (all reaction pairs, each starter spellbook in isolation, all Ultimates
  simultaneously, large maps with many projectiles) before micro-optimizing a narrow path.
- Results JSON and screenshots belong under `tests/out/` (gitignored), never tracked; keep docs
  free of absolute local paths, hostnames, org slugs and secrets.

## 9. Dogfooding and feedback

When a benchmark or profiling run reveals a bug (crash, determinism mismatch, misleading metric,
tooling failure), file it through the normal issue/feedback loop rather than silently working
around it, and keep the fix/repro in the tooling or tests.
