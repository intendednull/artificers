# Per-system tick breakdown (2026-12-15, phase 4)

Built with the non-default `profile` feature: `cargo build -p harness --bin artificers-cli
--features profile` (native) and `--target wasm32-wasip1` (wasm). The harness installs a
monotonic clock callback (`Instant::now` in harness; `sim` stays integer-only and free of
`std::time`) and `Sim` accumulates nanoseconds for 8 phases around the tick pipeline:
`input` (announce + input apply), `artificers`, `bodies` (projectiles, brushes, pens/constructs,
including pen stamp work), `effects` (explode/shatter/conduct/stamp effects), `ca` (cellular
automaton + reactions + movement), `contact` (artificer–cell statuses), `turn` (turn machine or
live timers/deaths/win), `other` (live hover). Profiling fields are outside `State`, never
serialized/hashed, and are compiled out unless the feature is enabled.

Run: `artificers-cli bench --scene <scene> --size S --seed 1 --warmup 60 --ticks 300 --json`;
values below are mean µs per tick over the 300 timed ticks on a Fly Sprite (shared vCPU;
`tick p50` from the same run). Native and wasm are separate builds of the same commit.

## Native (x86_64)

| scene | tick p50 (µs) | CA | effects | bodies | artificers | contact | turn | other |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| churn | 889 | 908.3 | 17.9 | 0.1 | 1.0 | 1.0 | 0.1 | 0.0 |
| flood | 2807 | 3074.0 | 120.5 | 0.1 | 0.5 | 0.3 | 0.1 | 0.0 |
| liquids | 1933 | 1903.0 | 50.6 | 0.1 | 0.8 | 0.8 | 0.0 | 0.0 |
| fire | 527 | 565.4 | 0.2 | 0.1 | 0.5 | 0.6 | 0.0 | 0.0 |
| blast | 1610 | 1459.9 | 133.4 | 0.1 | 0.7 | 1.1 | 0.1 | 0.0 |
| spells | 447 | 376.4 | 27.2 | 3.8 | 3.8 | 3.7 | 1.2 | 0.1 |
| volley | 913 | 668.2 | 141.0 | 85.0 | 8.4 | 6.2 | 10.6 | 0.1 |
| react | 2830 | 2766.0 | 206.5 | 0.1 | 0.0 | 0.1 | 0.0 | 0.0 |
| paint | 510 | 324.2 | 3.3 | 187.8 | 2.4 | 2.7 | 0.1 | 0.1 |
| dig | 692 | 541.9 | 58.1 | 65.1 | 6.8 | 4.1 | 16.4 | 0.1 |
| runes | 965 | 701.9 | 126.0 | 117.1 | 8.7 | 5.3 | 19.9 | 0.1 |
| live | 371 | 331.8 | 14.7 | 1.7 | 9.7 | 3.9 | 0.2 | 0.1 |
| alchemy | 818 | 579.4 | 130.3 | 52.9 | 13.9 | 13.0 | 9.1 | 0.1 |
| tide | 398 | 551.5 | 19.4 | 0.1 | 1.6 | 18.8 | 6.4 | 0.0 |

## WASM (`wasm32-wasip1` under wasmtime)

| scene | tick p50 (µs) | CA | effects | bodies | artificers | contact | turn | other |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| churn | 1914 | 1607.3 | 25.4 | 0.4 | 1.7 | 1.7 | 0.3 | 0.0 |
| flood | 5109 | 5463.0 | 155.3 | 0.3 | 0.9 | 0.6 | 0.3 | 0.0 |
| liquids | 3556 | 3554.8 | 69.6 | 0.3 | 1.6 | 1.4 | 0.3 | 0.0 |
| fire | 988 | 1010.4 | 0.5 | 0.3 | 1.1 | 1.2 | 0.3 | 0.0 |
| blast | 2945 | 2712.4 | 171.0 | 0.3 | 1.1 | 1.5 | 0.3 | 0.0 |
| spells | 868 | 752.9 | 39.6 | 8.0 | 7.5 | 6.9 | 2.6 | 0.3 |
| volley | 1584 | 1220.7 | 197.2 | 104.2 | 13.1 | 9.3 | 17.6 | 0.3 |
| react | 5024 | 4980.1 | 264.6 | 0.3 | 0.3 | 0.3 | 0.2 | 0.0 |
| paint | 920 | 602.2 | 4.7 | 320.1 | 4.1 | 4.4 | 0.4 | 0.3 |
| dig | 1226 | 1000.7 | 57.7 | 100.8 | 11.3 | 6.5 | 29.0 | 0.3 |
| runes | 1663 | 1280.3 | 181.6 | 188.3 | 13.9 | 8.2 | 35.1 | 0.3 |
| live | 715 | 644.9 | 22.8 | 3.6 | 16.2 | 6.5 | 0.7 | 0.2 |
| alchemy | 1402 | 1054.7 | 181.7 | 85.1 | 21.1 | 18.7 | 14.8 | 0.3 |
| tide | 741 | 926.5 | 23.2 | 0.2 | 2.4 | 27.2 | 8.8 | 0.0 |

## What the breakdown says

- **CA dominates everywhere**: 62–99% of tick time native, 64–99% wasm (churn/flood/liquids/fire/
  react/tide are 92–99% CA; spells/runes/alchemy/volley/paint 62–80% because bodies/effects are
  larger). CA already scans only dirty chunk spans (`State::awake`); settled chunks sleep.
- **Effects** are second on heavy reaction/spell scenes: alchemy 16% native / 13% wasm, volley 15% /
  12%, runes 13% / 10%, dig 8% / 5%, blast 8% / 6%, react 7% / 5%, flood 4% / 3%. Explode halo
  checks were optimized in phase 3 (callgrind −0.65% alchemy Ir).
- **Bodies** (`step_bodies`) matter for pen/brush/construct-heavy scenes: paint 37% native / 32%
  wasm, runes 21% / 20%, alchemy 15% / 13%, dig 9% / 8%; in paint/runes most of this is `step_pen`
  → `stamp` work, not projectile flight. Stamp `isqrt` row clipping (phase 4) cuts paint total
  callgrind Ir 724.4M→673.1M (−7.1%), stamp symbol 140.4M→89.1M (−36.5%).
- **Artificers, contact/statuses, turn, live hover** are small: ≤ ~3% except live (artificers
  2.6% native / 2.3% wasm, contact 1.1% / 0.9%) and tide contact 4.7% / 3.7% (tide rises into
  hitboxes; contact scan dominates that scene's non-CA work).
- **Browser `storm` bench**: SwiftShader browser frame CPU ~15.6 ms/frame, sim ~6.7 ms/frame,
  tick ~1.45 ms (~4–5 catch-up ticks/frame), so sim is ~40% of browser CPU and CA is ~94% of sim
  there; client pack/write are tens of µs (optimized phase 1).

## Structural options tried (phase 4)

- **Stamp Disc/HalfDisc/Ring row clipping via `isqrt`** (kept): visits only circle cells per row,
  exact same cell order; callgrind paint total Ir −7.1%, stamp −36.5%; runtime vs phase-2 baseline
  on Sprite S: paint −13.6%, dig −5.3%, runes −2.1% (perf-bench ab, 6 runs/side, improvements).
  All hashes unchanged (golden replays + benchmark hashes).
- **`ca_scan` incremental index / split ltr loops** (rejected): callgrind flood Ir 3.297B→3.651B
  (+10.7%) due to codegen/code-size; reverted.
- **`update` Air check before MatInfo/flags** (rejected): flood Ir 3.297B→3.301B (+0.1%); reverted.
- **Conduct direct-neighbour loop** (rejected earlier): neutral Ir; reverted.
- **Settled-chunk skipping / data layout**: CA already scans only dirty spans; changing awake/wake
  semantics or `Cell`/`State` layout would alter state hashes/snapshots/goldens, so not taken
  without a spec/contract change. No low-risk structural CA win beyond the stamp clipping was
  found in this pass; remaining CA time is the tight per-cell scan/move/reaction loop (callgrind:
  `ca_scan` + inlined update, `fall`, `rise`).
