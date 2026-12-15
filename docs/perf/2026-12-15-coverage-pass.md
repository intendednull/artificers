# Coverage pass and further optimization (2026-12-15, phase 2)

Continues [2026-12-15-sim-client-optimization.md](./2026-12-15-sim-client-optimization.md) on
branch `perf/deepseek-sim` (PR #2). No gameplay/visual changes; `SIM_VERSION`/`PROTO_VERSION`/`OBS`
unchanged; golden replays unchanged; all benchmark final hashes identical baseline vs candidate
and native vs wasm.

## Coverage audit

`docs/perf/coverage.md` maps every shipped material (28), reaction family (20), module (54),
delivery/trigger/behaviour, utility (6), status, effect, match mode, calamity, net/lockstep path
and client upload/render path against the scenarios and gates that exercise it, and lists the
remaining gaps. Phase 2 added six deterministic scenarios to close the main gaps:

| Scenario | New coverage |
| :--- | :--- |
| `react` | all 26 non-air materials and all 20 reaction rules in one arena |
| `paint` | `CastStroke` pen/brush path, overlapping Fill discs (Runic Painter, Worldforge Citadel) |
| `dig` | digging/carving/shatter-wave/fault/boulder/transmute casts into terrain, durability tiers |
| `runes` | crafted six-seat books covering every shipped module (all 54) + all six swift utilities |
| `live` | Live Trial mode: live timers, rotation, statuses, movement/hover/swift, win/death paths |
| `alchemy` | Sandbox `Paint` of all 28 materials (hazards on spawns), `SpawnDummy`, casts |

Measurement quality additions:

- `time_net_paths` ignored harness benchmark + `perf-client --tests net`: golden-replay tick,
  periodic `state_hash`, `snapshot` and `restore` (lockstep/net hot operations).
- `perf-client.mjs` now runs pack/sync/net through the same `artificers.perf.v1` schema so
  `perf-bench compare` covers client and net paths too.
- Harness determinism/invariant test covers all 13 scenarios; `perf-bench ALL_SCENES` updated.

## Optimizations (phase 2)

- **Stamp application** (`crates/sim/src/sim/stamp.rs`): `apply_stamp_cell`, `fill_cell_open` and
  `apply_shatter_cell` read material fields directly from the fixed 256-entry table instead of
  copying `MatInfo` several times per cell; Fill checks the current phase only when the target
  is not Air; `stamp` shapes call `stamp_cell`, which skips Fill calls when the cell already has
  the same **non-Air** fill material (a no-op in `apply_stamp_cell`). Heavily overlapping
  paint/pen discs avoid most per-cell work. The UI walk P0B Trial Lab caught that skipping
  `Fill(Air)` on Air changes cell rewrites (`new_cell`/`put`); `stamp_cell` now never skips Air
  and a regression test compares a `Fill(Air)` disc against direct `apply_stamp_cell` calls.
  - Callgrind paint S (20+80 ticks): apply_stamp_cell 233.5M→37.3M Ir, stamp 123.3M→64.6M Ir,
    total 887M→765M Ir (−13.7%).
  - Final Machine matrix: native paint median **−14.1% / −19.4% / −19.9%** (S/M/L), p95
    −11.9% / −15.5% / −19.8%; wasm paint −11.0% / −12.0% / −8.7%; native runes
    −2.5% / −5.9% / −9.4% with p95 −9.0 to −9.7%; native volley −6.5 to −9.5%; all final
    hashes identical.
- **Snapshot serialization** (`Sim::snapshot`): serialize a borrowed `SnapshotRef` with
  identical postcard bytes instead of cloning the grid/non-grid state (unit test compares
  against the owned `Snapshot`). `time_net_paths` snapshot median ~1.51 ms→~1.24 ms for the
  590,684-byte golden-replay snapshot (−18%); bytes unchanged, restore works.
- Rejected/neutral in phase 2: none kept without measurement; the earlier phase-1 rejected
  list still applies (inline fall/rise, generic swap, flow-loop rewrite, explode reorder, safe
  pack variants).

## Final before/after matrix (dedicated Fly Machine)

Machine: Fly `performance-16x` dedicated-vCPU (AMD EPYC, 16 vCPU, 62.8 GiB, Linux 6.12.119-fly),
loadavg 1.10/1.27/1.01, `rustc 1.97.1 (8bab26f4f 2026-07-14)`, `wasmtime 45.0.2`,
`CARGO_PROFILE_DEV_DEBUG=0`. Baseline = binary at `33eb4cf` (phase-1 sim + all scenarios except
`alchemy`); candidate = `33eb4cf` + phase-2 stamp/snapshot changes. 5 independent runs × 300
ticks after 60 warmup, seed 1; median of run medians / median of run p95s in µs. `alchemy` is
new in phase 2 (no prior baseline). All final hashes identical baseline vs candidate and native
vs wasm; 19 cells classified real improvements, 2 small wasm cells classified regression by the
strict test (wasm dig L +2.5% with p95 −3.1%; wasm live S +3.7%) and the rest noise (all 13
scenarios run sequentially; no code path changed in `live`, so the live shift is treated as
measurement/codegen noise, see notes below).

| target | scene | size | median before (µs) | median after (µs) | Δ median | p95 before | p95 after | Δ p95 | verdict |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| native | churn | S | 1043 | 926 | -11.2% | 1368 | 1250 | -8.6% | noise (not significant) |
| native | churn | M | 2089 | 2050 | -1.9% | 2490 | 2348 | -5.7% | noise (below min effect) |
| native | churn | L | 3855 | 3783 | -1.9% | 5243 | 4424 | -15.6% | noise (below min effect) |
| native | flood | S | 3016 | 3017 | +0.0% | 4534 | 4690 | +3.4% | noise (below min effect) |
| native | flood | M | 7166 | 7534 | +5.1% | 9840 | 10317 | +4.8% | noise (not significant) |
| native | flood | L | 12443 | 12798 | +2.9% | 17353 | 17689 | +1.9% | noise (not significant) |
| native | liquids | S | 2047 | 2102 | +2.7% | 2966 | 3033 | +2.3% | noise (not significant) |
| native | liquids | M | 4155 | 4085 | -1.7% | 5076 | 4993 | -1.6% | noise (below min effect) |
| native | liquids | L | 7094 | 7039 | -0.8% | 8549 | 8612 | +0.7% | noise (below min effect) |
| native | fire | S | 564 | 547 | -3.0% | 754 | 732 | -2.9% | noise (not significant) |
| native | fire | M | 1111 | 1107 | -0.4% | 1586 | 1573 | -0.8% | noise (below min effect) |
| native | fire | L | 1675 | 1630 | -2.7% | 2291 | 2326 | +1.5% | noise (not significant) |
| native | blast | S | 1738 | 1737 | -0.1% | 2150 | 2030 | -5.6% | noise (below min effect) |
| native | blast | M | 3279 | 3273 | -0.2% | 3833 | 3752 | -2.1% | noise (below min effect) |
| native | blast | L | 5172 | 5143 | -0.6% | 6270 | 5866 | -6.4% | noise (below min effect) |
| native | spells | S | 478 | 478 | +0.0% | 652 | 662 | +1.5% | noise (below min effect) |
| native | spells | M | 491 | 475 | -3.3% | 674 | 632 | -6.2% | improvement |
| native | spells | L | 606 | 589 | -2.8% | 789 | 707 | -10.4% | improvement |
| native | volley | S | 1005 | 940 | -6.5% | 1411 | 1303 | -7.7% | improvement |
| native | volley | M | 918 | 844 | -8.1% | 1464 | 1288 | -12.0% | noise (not significant) |
| native | volley | L | 948 | 858 | -9.5% | 1697 | 1541 | -9.2% | improvement |
| native | react | S | 3123 | 3132 | +0.3% | 4363 | 4136 | -5.2% | noise (below min effect) |
| native | react | M | 6576 | 6418 | -2.4% | 8707 | 8456 | -2.9% | noise (not significant) |
| native | react | L | 11641 | 11538 | -0.9% | 14745 | 14516 | -1.6% | noise (below min effect) |
| native | paint | S | 653 | 561 | -14.1% | 925 | 815 | -11.9% | improvement |
| native | paint | M | 836 | 674 | -19.4% | 1088 | 919 | -15.5% | improvement |
| native | paint | L | 1058 | 848 | -19.9% | 1366 | 1095 | -19.8% | improvement |
| native | dig | S | 756 | 726 | -4.0% | 1128 | 1081 | -4.2% | noise (not significant) |
| native | dig | M | 769 | 741 | -3.6% | 1289 | 1278 | -0.8% | noise (not significant) |
| native | dig | L | 731 | 700 | -4.2% | 1409 | 1379 | -2.1% | noise (not significant) |
| native | runes | S | 1024 | 998 | -2.5% | 1556 | 1405 | -9.7% | improvement |
| native | runes | M | 977 | 919 | -5.9% | 1555 | 1412 | -9.2% | improvement |
| native | runes | L | 964 | 873 | -9.4% | 1719 | 1564 | -9.0% | improvement |
| native | live | S | 416 | 406 | -2.4% | 656 | 627 | -4.4% | noise (not significant) |
| native | live | M | 451 | 448 | -0.7% | 617 | 616 | -0.2% | noise (below min effect) |
| native | live | L | 583 | 582 | -0.2% | 735 | 789 | +7.3% | noise (below min effect) |
| wasm | churn | S | 1800 | 1730 | -3.9% | 2431 | 2269 | -6.7% | noise (not significant) |
| wasm | churn | M | 3761 | 3725 | -1.0% | 4570 | 4195 | -8.2% | noise (below min effect) |
| wasm | churn | L | 6969 | 6892 | -1.1% | 8065 | 7665 | -5.0% | noise (below min effect) |
| wasm | flood | S | 5399 | 5414 | +0.3% | 7917 | 7767 | -1.9% | noise (below min effect) |
| wasm | flood | M | 12959 | 13058 | +0.8% | 17000 | 17239 | +1.4% | noise (below min effect) |
| wasm | flood | L | 22550 | 23097 | +2.4% | 31795 | 31845 | +0.2% | noise (not significant) |
| wasm | liquids | S | 3797 | 3694 | -2.7% | 5429 | 5318 | -2.0% | improvement |
| wasm | liquids | M | 7899 | 7777 | -1.5% | 9878 | 9690 | -1.9% | noise (below min effect) |
| wasm | liquids | L | 13777 | 13545 | -1.7% | 16995 | 15851 | -6.7% | noise (below min effect) |
| wasm | fire | S | 1136 | 995 | -12.4% | 1513 | 1381 | -8.7% | improvement |
| wasm | fire | M | 2074 | 2017 | -2.8% | 2975 | 2958 | -0.6% | improvement |
| wasm | fire | L | 3069 | 2914 | -5.0% | 4383 | 4129 | -5.8% | improvement |
| wasm | blast | S | 3230 | 3128 | -3.2% | 4334 | 3824 | -11.8% | noise (not significant) |
| wasm | blast | M | 6205 | 6130 | -1.2% | 7260 | 7146 | -1.6% | noise (below min effect) |
| wasm | blast | L | 10007 | 9519 | -4.9% | 12181 | 11128 | -8.6% | improvement |
| wasm | spells | S | 849 | 852 | +0.3% | 1110 | 1151 | +3.7% | noise (below min effect) |
| wasm | spells | M | 877 | 868 | -1.0% | 1145 | 1164 | +1.7% | noise (below min effect) |
| wasm | spells | L | 1038 | 1043 | +0.5% | 1287 | 1300 | +1.0% | noise (below min effect) |
| wasm | volley | S | 1619 | 1667 | +3.0% | 2212 | 2574 | +16.4% | noise (not significant) |
| wasm | volley | M | 1466 | 1419 | -3.2% | 2265 | 2065 | -8.8% | improvement |
| wasm | volley | L | 1531 | 1443 | -5.8% | 2870 | 2568 | -10.5% | noise (not significant) |
| wasm | react | S | 5297 | 5381 | +1.6% | 6845 | 6773 | -1.1% | noise (below min effect) |
| wasm | react | M | 11207 | 10994 | -1.9% | 14582 | 14237 | -2.4% | noise (below min effect) |
| wasm | react | L | 19613 | 19861 | +1.3% | 24728 | 24244 | -2.0% | noise (below min effect) |
| wasm | paint | S | 1141 | 1016 | -11.0% | 1627 | 1457 | -10.4% | improvement |
| wasm | paint | M | 1438 | 1266 | -12.0% | 1861 | 1664 | -10.6% | improvement |
| wasm | paint | L | 1791 | 1636 | -8.7% | 2285 | 2278 | -0.3% | improvement |
| wasm | dig | S | 1294 | 1353 | +4.6% | 1913 | 1956 | +2.2% | noise (not significant) |
| wasm | dig | M | 1284 | 1292 | +0.6% | 2162 | 2136 | -1.2% | noise (below min effect) |
| wasm | dig | L | 1215 | 1245 | +2.5% | 2477 | 2399 | -3.1% | regression |
| wasm | runes | S | 1704 | 1712 | +0.5% | 2444 | 2516 | +3.0% | noise (below min effect) |
| wasm | runes | M | 1639 | 1657 | +1.1% | 2430 | 2503 | +3.0% | noise (below min effect) |
| wasm | runes | L | 1555 | 1511 | -2.8% | 2754 | 2826 | +2.6% | noise (not significant) |
| wasm | live | S | 710 | 736 | +3.7% | 1033 | 1079 | +4.5% | regression |
| wasm | live | M | 805 | 860 | +6.8% | 1092 | 1179 | +8.0% | noise (not significant) |
| wasm | live | L | 993 | 1040 | +4.7% | 1275 | 1361 | +6.8% | noise (not significant) |
| native | alchemy | S | — (new) | 868 | — | — | 1192 | — | new scenario |
| native | alchemy | M | — (new) | 837 | — | — | 1241 | — | new scenario |
| native | alchemy | L | — (new) | 796 | — | — | 1364 | — | new scenario |
| wasm | alchemy | S | — (new) | 1490 | — | — | 1923 | — | new scenario |
| wasm | alchemy | M | — (new) | 1434 | — | — | 2077 | — | new scenario |
| wasm | alchemy | L | — (new) | 1366 | — | — | 2402 | — | new scenario |

Note: the 12 phase-2 baseline/candidate pairs ran sequentially (not interleaved) on the same
Machine; the old scenarios also show small mixed deltas from binary layout/drift. Phase-1
before/after numbers vs original main (`8c62c86`) remain in the phase-1 report: native
−16.6% to −36.2%, wasm −3.0% to −21.4% across the original 7 scenarios.

## Validation

- Full `scripts/ci.sh` + `node scripts/ui-walk.mjs` on a fresh 16 GB/140 GB Fly Sprite after the
  Air fix: `=== ci: all green` (fmt, deps, license audit, workspace + wasm32 clippy, 853/853
  headless nextest, doctests, net wss, harness join_e2e, 289/289 native client tests, trunk wasm
  build, P2P proof, INV-2 seeds 1/7/42 and all 3 golden replays identical native vs wasm); UI
  walk all suites passed, P0B passed, UI-2 655/655 visible and 516/516 actionable, UI-8 0
  findings, UI-10 0 console errors.
- `snapshot_ref_bytes_match_owned_snapshot` and `fill_air_on_air_matches_apply_stamp_cell` unit
  tests; all-scenario invariant/determinism test covers all 13 scenarios; golden replays and
  INV-2 unchanged; no version bumps.
- Same-host comparison note: the phase-2 baseline/candidate matrix above was run back-to-back on
  one Machine (`perf-final2`). A later rebuild on a different Machine showed ~20% uniform host
  speed difference across all scenarios (including untouched churn/flood), which is why final
  comparisons must always run baseline and candidate on the same host.
