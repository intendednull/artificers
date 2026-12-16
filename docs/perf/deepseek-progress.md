# DeepSeek perf progress (living)

Branch: `perf/deepseek-sim` (PR #2, not merged). Last updated 2026-12-15.

## Phase 1 — complete (PR opened)
- Tooling: 7 scenarios, `--json`, `scripts/perf-bench.mjs` (run/compare/ab), `scripts/perf-client.mjs`,
  `docs/perf/benchmarking.md`, `docs/perf/2026-12-15-sim-client-optimization.md`.
- Sim optimizations: `3c13274` `5682e08` `dfbef67` `7fab079` `3d4a215` `606c03e` `2a1d557`; client
  pack `94537d1`. Final Machine matrix: native median −16.6% to −36.2%, wasm −3.0% to −21.4%,
  39/42 real improvements, 0 regressions; all 42 final hashes identical; full CI + UI walk green.
- Client pack: 1024×576 full 689→143 µs, 512×288 173→18 µs, chunk 1.35→0.15 µs.
- Cleaned up all Fly jobs/templates/Machines from phase 1.

## Phase 2 — in progress (operator: keep going, coverage + optimize more)
1. Coverage audit matrix → `docs/perf/coverage.md` (done; committed with benchmarking docs).
2. New deterministic scenarios added (commit `33eb4cf`, plus `alchemy`/net test in next commit):
   - `react`: all 28 materials/reaction families together.
   - `dig`: six-seat Geoclast/Volta digging/carving/shatter/fault/boulder/transmute casts.
   - `paint`: six-seat Geoclast `CastStroke` paint/pen strokes.
   - `runes`: crafted books covering every shipped module + all six swift utilities.
   - `live`: six-seat Live Trial with casts/movement/hover/swift.
   - `alchemy`: open Sandbox `Paint` (all 28 materials on spawns), `SpawnDummy`, casts.
   - net path: ignored harness `time_net_paths` (golden replay tick/state_hash/snapshot/restore),
     parsed by `perf-client --tests net`.
3. Optimizations in phase 2 so far:
   - `stamp`/`apply_stamp_cell` material-field reads + skip already-filled cells: paint S
     −9.2% median (−7.2% p95); callgrind paint 872M→765M Ir; all hashes identical.
   - `Sim::snapshot` borrowed `SnapshotRef` (no state clone): net snapshot ~1.51ms→~1.24ms
     (590,684 bytes, same bytes; unit test compares with owned Snapshot).
4. Final Machine matrix (all 13 scenarios, S/M/L, native+wasm, 5 runs) complete: results in
   `docs/perf/2026-12-15-coverage-pass.md`; 19 real improvements, 2 small wasm noise/regression
   classifications (dig L +2.5% with p95 −3.1%, live S +3.7%; no tick code path changed for live),
   all final hashes identical baseline vs candidate and native vs wasm.
5. Full CI (`scripts/ci.sh`) + UI walk on fresh 120G gate Sprite after the Air fix: all green
   (P0B passed, UI-2 655/655 visible, 516/516 actionable, 0 layout/console findings).
   The first UI walk caught a real bug in the Fill(Air) fast-path skip; fixed in `c02ce34` with
   regression test, all 13 benchmark hashes still match baseline.
6. Done: docs committed, PR #2 updated with coverage matrix + phase 2 table, branch pushed,
   Fly resources torn down, final report sent.

## Phase 3 — in progress (operator: keep squeezing, automate remaining gaps)
1. Close automatable gaps:
   - `tide` scenario: turn-based sudden-death LavaTide active in default warmup/ticks (short phase ticks,
     sudden_death start_round=1, scripted EndTurn/pass to advance rounds quickly).
   - lockstep rollback/resimulation timing in `time_net_paths` (real proto::Lockstep speculation
     mismatch → rollback replay).
   - `scripts/perf-render.mjs`: repeatable rendered frame timing using native headless client
     `--headless --bench` and browser `web-bench.mjs --query bench=1` (SwiftShader) / perf-chaos.
2. Fresh profiles on newly covered paths + revisit phase-1 hot paths; optimize measured wins,
   especially WASM and client frame (sim+upload+render submit).
3. Done: tide scenario, lockstep rollback timing, perf-render automation, explode halo
   optimization, web-profile sim opt-level 3 (~5-7% wasm p50; release brotli 5,484,218 B /
   5,500,000 budget), final same-host matrix (9 improvements, 3 noisy regression classifications,
   all hashes identical), full CI + ui-walk green on final code, docs updated, PR #2 updated,
   Fly resources torn down, final report sent.

## Phase 4 — in progress (structural pass)
1. Per-system tick breakdown: added non-default `profile` feature on `sim`/`harness` (harness
   clock callback, `Sim` phase totals; compiled out by default) and measured native + wasm for
   all 14 scenarios S in `docs/perf/breakdown.md`. CA 62–99% everywhere; effects up to 16%
   (alchemy/volley/runes), bodies/pen up to 37% paint / 21% runes / 15% alchemy.
2. Structural attempt: `stamp` Disc/HalfDisc/Ring row clipping with `isqrt` (exact same cell
   order) — callgrind paint total Ir 724.4M→673.1M (−7.1%), stamp 140.4M→89.1M (−36.5%);
   Sprite ab vs phase-2 baseline: paint −13.6%, dig −5.3%, runes −2.1% (6 runs/side).
   Rejected: ca_scan incremental-index loops (+10.7% flood Ir), update Air-first reorder (+0.1%),
   conduct rewrite (neutral).
3. Committed `62b4e4a`. Full CI + ui-walk green on fresh Fly Sprite (`perf-gate4`), all
   golden replays/INV-2 identical, ui-walk 10 suites + P0B/UI-2/UI-8/UI-10 green.
   Next: push, update PR #2, tear down Fly, final report.

## Phase 5 — in progress (client side)
1. Tooling: `scripts/perf-frame.mjs` (V8 profile + Chrome trace + rAF/GL counters + `/proc`
   renderer main CPU) on title/spellcraft/match/trial/chaos/bench-storm/bench-starter; bench-only
   `?bench_scene=<scene>`. Breakdown in `docs/perf/breakdown-client.md`: WASM Bevy/wgpu dominate,
   JS glue small, DOM paint/GC tiny, SwiftShader GPU excluded from client CPU numbers.
2. Kept: UI snapshot Arc cache + no-op Tick reuse + sync refresh skip + testbox override without
   per-frame clone; QaId `Arc<str>`; Coverage observe dedupe; post emit/post material and skyline
   image guards + row-major dirty skyline; QuadBatch linear colour once. Caught/fixed
   `zoom_canvas_at` missing view bump (World Canvas wheel zoom).
3. Measured (3 interleaved rounds × 4 s, Fly Sprite): renderer main CPU −4.6% title, −5.6%
   spellcraft, −11.5% match, −6.8% trial, −9.5% chaos, −3.4% storm, −6.1% starter; V8 WASM
   −16.2/−13.7/−15.1/−10.6/−11.0/−1.4/−0.5%. Release wasm brotli 5,493,633 / 5,500,000 B
   (6,367 B headroom). Full CI + ui-walk green (P0B transient flake passed on targeted rerun);
   nextest ui+client 461 passed. Next: commit/push/PR #2 update, teardown Fly, final report.

## Phase 6 — in progress (WASM size/load)
1. Baseline release (b44f1f9, Sprite): raw 29,896,197 B, brotli 5,492,293 B (7,707 B headroom).
   Sections final: code 22.49 MB (86.7%), data 3.15 MB (12.2%), elem 192 KB; embedded assets
   ~310 KB raw (fonts 198 KB, RON 78 KB, PNG 35 KB); `twiggy` top items in phase6 doc.
2. Kept: removed unused Bevy `ui_picking` (−127,696 B brotli local; release UI walk green, Mob-3
   parley panic did not reproduce with profile.web opt s); wasm-opt `-Oz --converge` (−18,759 B
   brotli / −2.79 MB raw local). Final Sprite: raw 25,935,589 B, brotli 5,349,646 B, headroom
   150,354 B. Cold-load `perf-load.mjs`: unthrottled ready 1089→1098 ms (noise), compile/instantiate
   133.7→134.6 ms, first frame 512→499 ms; 10 Mbps ready 7009→6898 ms, wasm_ci 5903.7→5817.5 ms,
   first frame 6410→6307 ms.
3. Operator decisions: keep sim opt-level 3 (150 KB headroom comfortable, ~50 KB cost; no budget
   raise needed); hash-changing sim candidates documented in `docs/perf/backlog.md`, not
   implemented. Release UI walk all green on Sprite; full CI (`scripts/ci.sh`) all green on
   final code on Fly Sprite. Next: commit/push/PR #2, backlog link, teardown, final report.

## QA fix + main merge (in progress)
- Neon QA found P1 stale rain-occlusion skyline from phase 5 guard (`feed.dirty` drained every
  frame; rain-off not latched) and P2 help/doc drift. Fixed `post.rs` with latched `skyline_dirty`
  + `prev_rain`, resize dirty, regression test; updated harness USAGE + benchmarking.md scenes.
  Audited other phase-5 change guards (material writes compare current values; skyline image
  compares full skyline; UI generation cache includes zoom bump) — no other stale pattern.
- Done: committed fix (`45c9c27`), merged origin/main `9eab89f` (`1cb470c`; resolved paint.rs
  taking main's early gate and web/index.html keeping assets copy + our wasm-opt flags), reran
  full CI + INV-2/goldens + ui-walk on merged result (all green, P0B passed), merged release
  size 25,940,648 B raw / 5,349,720 B brotli / 150,280 B headroom (check-wasm-size ok).
  Next: push, update PR #2, report to concierge and wait for QA re-check/go.

## Current tooling notes / gotchas
- Fly: `--json` must come before `--` on `compute exec`; long shell loops work via `compute exec`
  or a pushed script, not raw `compute run` commands.
- Full CI needs a git repo and `web/music/` (license-audit checks git ls-files); slim tar push is
  3 MB, full source+web/music tar is ~24 MB (split into 12 MB parts for `compute push`). On a
  Sprite, `git init && git add -A && git commit` makes license-audit pass without real history.
- Full shell (`nix develop`, not `.#headless`) is required for client/trunk; use a fresh 16 GB
  Sprite with `disk=120G` for full CI (99 GB default filled during client/trunk build).
- Baseline/candidate binaries are kept on the gate/perf Sprite only; rebuild from commits if gone.
- DeepInfra balance at start of phase 2: $12.02 (auto top-up on); track before reporting.
