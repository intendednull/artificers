# Sim and client performance pass (2026-12-15)

Pure mechanical performance pass on branch `perf/deepseek-sim` (from `main` `2ca1062`). No
gameplay, balance, content or visual changes; `SIM_VERSION`/`PROTO_VERSION`/`OBS` unchanged; no
golden replay re-recorded.

## Tooling and process

See [benchmarking.md](./benchmarking.md) for the living process and commands. This pass added:

- `artificers-cli bench --json` with seven deterministic scenarios (`churn`, `flood`, `liquids`,
  `fire`, `blast`, `spells`, `volley`), S/M/L sizes, shipped content tables, six-seat open
  Sandbox spell loads, raw per-tick samples, body/effect counters, `content_hash` and final
  `state_hash`.
- `scripts/perf-bench.mjs`: multi-run native + `wasm32-wasip1` (wasmtime) matrix runner,
  median/p95/p99/variance aggregation, cross-target hash check, and `compare`/`ab` with bootstrap
  95% CI, exact/Monte-Carlo permutation p-value and improvement/regression/noise verdicts.
- `scripts/perf-client.mjs`: repeats the ignored client pack/sync benchmarks and emits the same
  `artificers.perf.v1` schema for `compare`.
- Harness scenario invariant/determinism test; client `pack` layout test.
- `docs/perf/benchmarking.md`: process, scenarios, statistics, Fly Sprite/Machine workflow,
  profiling, gates, limitations.

## Final before/after (dedicated Fly Machine)

Machine: Fly `performance-16x` dedicated-vCPU Machine (AMD EPYC, 16 vCPU, 62.8 GiB, Linux
6.12.119-fly), loadavg 0.99/1.06/0.91 during the run, `rustc 1.97.1 (8bab26f4f 2026-07-14)`,
`wasmtime 45.0.2`. Baseline = binary built from the tooling commit with original sim
(`8c62c86`); candidate = `5169b4a` (last code commit `94537d1`). Each cell is 5 independent
process runs × 300 ticks after 60 warmup ticks, seed 1, `CARGO_PROFILE_DEV_DEBUG=0`; numbers are
median of run medians in microseconds, p95 is median of run p95s. Verdict from
`perf-bench.mjs compare` (min-effect 2%, alpha 0.05). All 42 cells had identical final state
hashes baseline vs candidate and native vs wasm.

| target | scene | size | median before (µs) | median after (µs) | Δ median | p95 before | p95 after | Δ p95 | verdict |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| native | churn | S | 1191 | 896 | -24.8% | 1851 | 1401 | -24.3% | improvement |
| native | churn | M | 2486 | 1833 | -26.3% | 3566 | 2342 | -34.3% | improvement |
| native | churn | L | 4805 | 3257 | -32.2% | 6565 | 4068 | -38.0% | improvement |
| native | flood | S | 4078 | 2600 | -36.2% | 5869 | 4102 | -30.1% | improvement |
| native | flood | M | 9191 | 6397 | -30.4% | 12107 | 8671 | -28.4% | improvement |
| native | flood | L | 15571 | 11552 | -25.8% | 21140 | 16621 | -21.4% | improvement |
| native | liquids | S | 2387 | 1809 | -24.2% | 3818 | 2606 | -31.7% | improvement |
| native | liquids | M | 5199 | 3697 | -28.9% | 7277 | 4929 | -32.3% | improvement |
| native | liquids | L | 8358 | 6408 | -23.3% | 10760 | 7848 | -27.1% | improvement |
| native | fire | S | 631 | 526 | -16.6% | 883 | 794 | -10.1% | improvement |
| native | fire | M | 1277 | 978 | -23.4% | 1899 | 1415 | -25.5% | improvement |
| native | fire | L | 1891 | 1450 | -23.3% | 2709 | 2077 | -23.3% | improvement |
| native | blast | S | 2139 | 1508 | -29.5% | 3207 | 1952 | -39.1% | improvement |
| native | blast | M | 4042 | 2841 | -29.7% | 5379 | 3831 | -28.8% | improvement |
| native | blast | L | 6082 | 4471 | -26.5% | 7580 | 5926 | -21.8% | improvement |
| native | spells | S | 528 | 411 | -22.2% | 757 | 583 | -23.0% | improvement |
| native | spells | M | 526 | 430 | -18.2% | 776 | 622 | -19.9% | noise (not significant) |
| native | spells | L | 639 | 515 | -19.4% | 847 | 729 | -13.9% | improvement |
| native | volley | S | 1148 | 825 | -28.1% | 1667 | 1172 | -29.7% | improvement |
| native | volley | M | 1004 | 736 | -26.7% | 1494 | 1139 | -23.8% | improvement |
| native | volley | L | 1068 | 811 | -24.1% | 1928 | 1524 | -20.9% | improvement |
| wasm | churn | S | 1926 | 1629 | -15.4% | 2669 | 2259 | -15.4% | noise (not significant) |
| wasm | churn | M | 3874 | 3250 | -16.1% | 5145 | 4279 | -16.8% | improvement |
| wasm | churn | L | 7166 | 6242 | -12.9% | 9607 | 7962 | -17.1% | improvement |
| wasm | flood | S | 5649 | 4863 | -13.9% | 8306 | 7241 | -12.8% | improvement |
| wasm | flood | M | 13442 | 11889 | -11.6% | 17272 | 16087 | -6.9% | improvement |
| wasm | flood | L | 23260 | 19589 | -15.8% | 32421 | 27700 | -14.6% | improvement |
| wasm | liquids | S | 3827 | 3317 | -13.3% | 5628 | 5206 | -7.5% | improvement |
| wasm | liquids | M | 7711 | 7002 | -9.2% | 11096 | 9120 | -17.8% | improvement |
| wasm | liquids | L | 13373 | 12161 | -9.1% | 16926 | 15543 | -8.2% | improvement |
| wasm | fire | S | 967 | 873 | -9.7% | 1416 | 1198 | -15.4% | improvement |
| wasm | fire | M | 1889 | 1713 | -9.3% | 2974 | 2545 | -14.4% | improvement |
| wasm | fire | L | 2902 | 2815 | -3.0% | 4321 | 4004 | -7.3% | noise (not significant) |
| wasm | blast | S | 3435 | 2751 | -19.9% | 4420 | 3439 | -22.2% | improvement |
| wasm | blast | M | 6842 | 5379 | -21.4% | 8719 | 7087 | -18.7% | improvement |
| wasm | blast | L | 10246 | 8385 | -18.2% | 12920 | 10140 | -21.5% | improvement |
| wasm | spells | S | 833 | 740 | -11.2% | 1193 | 1049 | -12.1% | improvement |
| wasm | spells | M | 875 | 734 | -16.1% | 1252 | 1010 | -19.3% | improvement |
| wasm | spells | L | 1053 | 903 | -14.2% | 1362 | 1233 | -9.5% | improvement |
| wasm | volley | S | 1734 | 1454 | -16.1% | 2557 | 2064 | -19.3% | improvement |
| wasm | volley | M | 1539 | 1310 | -14.9% | 2277 | 1954 | -14.2% | improvement |
| wasm | volley | L | 1596 | 1315 | -17.6% | 2875 | 2317 | -19.4% | improvement |

Summary: 39/42 cells classified as real improvements (native median −16.6% to −36.2%, wasm
median −3.0% to −21.4%), 3 cells noisy but all still lower (native spells M, wasm churn S,
wasm fire L), 0 regressions.

## Commits and per-commit evidence

All optimizations are behavior-preserving: every benchmark scenario's final hash matched the
baseline binary for S/L at every commit, and the full matrix matched for all 42 keys at the end.

| Commit | Change | Evidence (S, native, same-host interleaved ab vs previous) |
| --- | --- | --- |
| `3c13274` | CA hot path: fast single-chunk wake_rect/keep_awake/set_here; inline ahead/idx; direct-neighbor reactive_neighbour; skip reaction lookups for row-0 unflagged cells; pass density into fall/displaces | vs baseline: churn −27.2%, flood −20.3%, liquids −14.9%, fire −21.8%, blast −22.4%, spells −10.1%, volley −7.3% (4 runs/side; CI excluded 0, exact p 0.057 with 4 runs) |
| `5682e08` | Inline put_quiet into swap; split wake_rect fast/multi; flat-index fall/rise/displaces | vs previous: liquids −3.0% (improvement), blast −3.3% (improvement), volley −2.1% (improvement); churn/flood/fire/spells −1.7 to −3.1% |
| `dfbef67` | Span::include coverage fast path; force-inline wake_rect fast path/swap; pass flat index into set_here/react/fall/rise/reactive_neighbour; direct react neighbor sampling | vs previous: 6/7 improvements: flood −6.6%, liquids −7.2%, fire −4.1%, blast −6.2%, spells −4.9%, volley −5.6%, churn −2.2% |
| `7fab079` | `Arc<[MatInfo; 256]>` fixed table by reference; no per-call MatInfo copies in CA | Callgrind Flood S (20+80 ticks): ~3.66B → ~3.51B Ir (−4.2%); wall churn −2.0%, liquids −1.1% |
| `3d4a215` | Local cell across timers/react (react returns untouched/rewritten/material-changed); flat index from ca_scan; unrolled rise probes | Combined with `7fab079`: Callgrind Flood S ~3.51B → ~3.36B Ir (−4.25%); wall churn −3.9%, blast −1.6%, spells −1.3%, volley −1.1%, liquids −1.1% |
| `606c03e` | Specialized swap_down/swap_up/swap_diag_down; shared swap_write | Callgrind Flood S ~3.36B → ~3.30B Ir (−1.7%); wall −0.6 to −1.1% on most scenes, volley −0.7% |
| `2a1d557` | release/place_near walk only the perimeter in the same order; open_for reads phase fields directly | Volley S median −4.7%, p95 −9.4% (6 runs/side, improvement); spells S −0.6% |
| `94537d1` | Client `pack`: one memcpy per dirty row into a reserved buffer instead of flat_map per cell (repr(C) 4-byte Cell; new layout test) | Client pack median ns/call: 512×288 full 172,675 → 18,210; 768×432 full 387,422 → 80,764; 1024×576 full 689,077 → 143,520; 32×32 chunk 1,346 → 153 / 1,329 → 110 / 1,330 → 159. `MatchView::sync` already ~0.1–0.65 µs/call idle/edit (measured by perf-client). |

### Rejected experiments (reverted, not kept)

- `#[inline]` on `fall`/`rise`: regressed 4.5–10.7% on every S scenario (code bloat); reverted.
- Generic `swap_cells` rewrite and liquid flow-loop rewrite: neutral/noisy; reverted.
- Safe `pack` variants (`extend_from_slice` per cell 5× slower; four `push`es 2.4× slower than
  the compiler-optimized flat_map); kept the row memcpy instead.
- Explode/contact loop reorder + direct `new_cell` lookup: neutral/slight regression; reverted.

## Client frame costs

`scripts/perf-client.mjs` (5 runs, full flake, native):

| Metric | 512×288 | 768×432 | 1024×576 |
| --- | ---: | ---: | ---: |
| `pack-full` before (µs) | 172.7 | 387.4 | 689.1 |
| `pack-full` after (µs) | 18.2 | 80.8 | 143.5 |
| `pack-chunk` before (µs) | 1.35 | 1.33 | 1.33 |
| `pack-chunk` after (µs) | 0.15 | 0.11 | 0.16 |
| `sync-idle` (µs) | 0.11 | 0.20 | 0.30 |
| `sync-edit` (µs) | 0.39 | 0.46 | 0.65 |

Rendered browser/native frame costs were not changed by this pass (no renderer/GPU code
touched); the existing `scripts/web-bench.mjs`, `scripts/perf-chaos.mjs` and F9 inspector remain
the tools for those, and the new tools cover the sim and client CPU copies they drive.

## Validation

- Full `scripts/ci.sh` on a 16 GB Fly Sprite (rustc 1.97.1, `CARGO_PROFILE_DEV_DEBUG=0`,
  `CI_JOBS=4`): **all green** — fmt, dependency table, license audit, wasm-bindgen pin, browser
  storage/keyboard/audio-cache checks, workspace clippy `-D warnings` (incl. native client),
  net wasm32 clippy, 851/851 headless nextest, doctests, net wss tests, 58/58 harness join_e2e,
  289/289 native client tests, trunk wasm build, P2P two-tab browser proof (`all green`),
  INV-2 seeds 1/7/42 and all three golden replays identical native vs wasm32-wasip1.
- `node scripts/ui-walk.mjs` on the CI-built dist: all 10 suites passed, UI-2 coverage 655/655
  visible and 516/516 actionable, UI-8 layout findings 0, UI-10 console errors 0.
- Golden replays verified unchanged (`artificers-cli replay verify tests/replays/*.json` in CI).
- All 42 benchmark cells: baseline vs candidate and native vs wasm final hashes identical.
- Client `pack_matches_cell_to_bytes_layout` test covers full/partial rects.
- No `SIM_VERSION`/`PROTO_VERSION`/`OBS` bump; no golden replay changes; no renderer/shader
  changes (only the CPU cell-pack copy in `world_render.rs`).
