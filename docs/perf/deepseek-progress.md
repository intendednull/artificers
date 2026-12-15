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
1. Coverage audit matrix → `docs/perf/coverage.md` (in progress).
2. New deterministic scenarios planned:
   - `react`: all 28 materials/reaction families together (acid corrosion, lava/water, ice/snow,
     toxic gas/oil vapor flash, slime+flux/electricity, brimstone/water, sand+lava, conduct,
     gunpowder chains).
   - `dig`: six-seat no-cooldown scripted dig/build/shatter/transmute/paint-adjacent casts aimed
     into terrain (durability tiers, stamps, shatter waves, carving).
   - `paint`: six-seat scripted `CastStroke` paint/brush strokes (pen/stroke side table).
   - `live`: six-seat Live Trial mode with scripted casts + movement/hover/swift (live timers,
     deaths, rotation, win check).
   - lockstep/net path: ignored harness benchmark for `proto::Lockstep` advance + state hash +
     snapshot/restore if cheap; otherwise document and measure via a new CLI mode.
3. Measure new scenarios (Sprite for iteration, Machine for final), profile with callgrind,
   optimize real wins only, update PR body with coverage + new before/after table.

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
