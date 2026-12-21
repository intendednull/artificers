# What slows a large flooded arena?

A 60 Hz frame has **16.7 ms** for simulation, rendering and input. The [cellular scan measurements](../perf/2026-12-21-ca-scan.md) identified the busiest part of Flood as the first hundred ticks while loose material falls. On a separate worker, changing how the simulation visits active terrain reduced the full-grid Wasm control from 17.93 / 25.52 ms to 13.97 / 20.92 ms at p50 / p99. That still leaves some ticks above a frame, even before drawing.

The [original comparison](#original-full-simulation-before-and-after-enhancement-changes) ran while the development machine shared a **three-CPU quota** across jobs. Waiting for scheduling counted toward wall time. In particular the 40–60 ms tails are poor estimates of the work a spell adds. The hashes, placements, raw byte sizes and transfer counts remain useful. Compare timings only within a run series.

Live Trial limits cellular work to 24,576 awake cells per tick and carries the cursor forward. In the original two-seat check its Wasm median was 2.51–2.56 ms. The worst spell p99 was 3.64 ms. A plain Line control still spiked to 24.19 ms at p99. This measures simulation in Wasmtime. A browser on a phone also has to render, handle input and keep up with the network.

## SIM 34 field contacts and gas updates

This comparison uses v0.33.0 and the simulator in `eff28cef` on the same shared host. The new build combines incremental obstacle sampling, reuse of the advection lookup, named books and the shared reaction table. It retains every enhancement purchase in the benchmark. The run used rustc 1.97.1 (8bab26f4f 2026-07-14) and Wasmtime 45.0.2 on 2026-12-21 UTC. The [reproduction steps](#reproduction-and-host-load) apply. Run the script with `--live` first and then without it. Each pass uses one pinned worker, the L Flood arena at 1024 × 576, seed 530106 and 300 simulated ticks per case.

The tables give **p50 / p99 ms per tick**, taking the median of three repetitions of each percentile. **16.7 ms** is the entire 60 Hz frame budget. This test measures simulation alone. The two 100-level tests use a special test price to exercise a larger recipe. They do not change the public book budget.

Across all 240 runs, final hashes matched between native and WASI and across repetitions within each version. All 120 Live Trial input replays caught up to the uninterrupted state. Stored game versions and the content hash changed, so comparisons between versions use the same purchases, positions and inputs. Each run checked eight snapshot restores.

### Two-seat Live Trial

Every WebAssembly median was lower. The two 100-level stress rows had slightly higher p99 times, by 0.06 ms. The largest sampled raw state grew from 2,458,895 to 2,461,782 bytes. Replaying five seconds of inputs from three log pages took a median of 405.5 → 366.9 ms natively and 660.8 → 601.5 ms on WASI. These numbers include decoding and simulation. Network and drawing time are outside this test.

| Cast | Native before | Native after | WASI before | WASI after | Peak raw B after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Line control | 1.36 / 2.10 | 1.22 / 1.75 | 2.21 / 2.85 | 2.00 / 2.45 | 2,461,004 |
| Water jet | 1.33 / 1.90 | 1.21 / 1.65 | 2.19 / 2.82 | 1.94 / 2.48 | 2,460,498 |
| Water Ball | 1.36 / 2.04 | 1.21 / 1.61 | 2.25 / 2.79 | 1.97 / 2.55 | 2,461,121 |
| Acid cloud | 1.40 / 2.07 | 1.23 / 1.64 | 2.28 / 2.91 | 1.98 / 2.64 | 2,461,088 |
| Explosive Ball | 1.37 / 2.03 | 1.22 / 1.71 | 2.19 / 2.71 | 2.00 / 2.65 | 2,461,782 |
| Stone Brush with Dig | 1.34 / 1.96 | 1.20 / 1.66 | 2.15 / 2.72 | 1.99 / 2.52 | 2,460,654 |
| Volcano with Duration | 1.34 / 1.73 | 1.22 / 1.63 | 2.17 / 2.67 | 1.97 / 2.48 | 2,461,303 |
| Gravity Well | 1.30 / 1.83 | 1.21 / 1.57 | 2.14 / 2.60 | 2.00 / 2.55 | 2,461,115 |
| Water Ball, 100 Size levels | 1.31 / 1.77 | 1.20 / 1.63 | 2.17 / 2.71 | 2.02 / 2.77 | 2,461,176 |
| Acid cloud, 100 Size levels | 1.35 / 1.88 | 1.21 / 1.58 | 2.17 / 2.72 | 2.04 / 2.78 | 2,461,213 |

### Full grid

The full-grid control and every large cast still have WebAssembly p99 times above the frame budget. The slowest p99 in this run was 20.98 ms on a 100-level Water Ball. Individual cases vary with other tasks. Separate cycle and instruction checks help distinguish the cost of scanning a busy arena from scheduling delays. The largest sampled raw snapshot grew from 2,459,460 to 2,461,719 bytes. Tracking the material identity of reaction products can allocate the same grid of contact data used by spell vapor.

To check whether the control's higher p99 reflected more work, we ran `perf stat -e instructions:u` on `ca_bench --no-trail control` with the same native profiles and a pinned CPU. The two alternating 300-tick samples counted 24.443227 and 24.443222 billion instructions on SIM 33 and 24.409728 and 24.409729 billion on SIM 34, down 0.14%. Native instructions include setup and cannot isolate WebAssembly scheduling or instruction cost. The simulation performance track will use the [dedicated benchmark](../perf/benchmarking.md) to isolate the slow full-grid ticks. No enhancement or cast was reduced.

| Cast | Native before | Native after | WASI before | WASI after | Peak raw B after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Line control | 6.15 / 9.44 | 6.34 / 10.20 | 11.48 / 16.89 | 11.50 / 18.19 | 2,461,561 |
| Water jet | 6.56 / 9.89 | 6.77 / 10.55 | 12.68 / 18.40 | 12.56 / 18.22 | 2,461,121 |
| Water Ball | 6.24 / 9.70 | 6.38 / 10.04 | 11.77 / 17.23 | 11.69 / 17.17 | 2,461,666 |
| Acid cloud | 6.35 / 9.78 | 6.55 / 10.14 | 11.68 / 17.02 | 12.00 / 16.88 | 2,461,597 |
| Explosive Ball | 6.20 / 9.35 | 6.45 / 11.04 | 11.47 / 16.89 | 11.91 / 17.39 | 2,461,657 |
| Stone Brush with Dig | 6.17 / 9.52 | 6.30 / 9.89 | 11.90 / 17.75 | 11.78 / 17.21 | 2,461,611 |
| Volcano with Duration | 6.40 / 9.40 | 6.31 / 9.87 | 11.70 / 17.20 | 11.65 / 16.87 | 2,461,605 |
| Gravity Well | 6.22 / 9.40 | 6.32 / 9.80 | 11.86 / 16.77 | 11.56 / 17.24 | 2,461,671 |
| Water Ball, 100 Size levels | 6.22 / 9.75 | 6.31 / 9.89 | 11.90 / 16.73 | 12.02 / 20.98 | 2,461,716 |
| Acid cloud, 100 Size levels | 6.24 / 9.83 | 6.29 / 9.87 | 14.29 / 21.30 | 11.92 / 17.49 | 2,461,719 |

The 1 / 5 / 15 minute load averages below were sampled just before each block of ten spells. The five CPU quota counters stayed unchanged. The order of the columns here is the actual order of measurement.

| Pass | Native before | Native after | WASI after | WASI before |
| --- | ---: | ---: | ---: | ---: |
| Live 1 | 8.65 / 6.38 / 5.39 | 8.91 / 6.52 / 5.44 | 8.70 / 6.55 / 5.47 | 8.78 / 6.67 / 5.52 |
| Live 2 | 9.18 / 6.89 / 5.62 | 9.37 / 7.01 / 5.67 | 9.02 / 6.98 / 5.67 | 7.83 / 6.81 / 5.64 |
| Live 3 | 6.76 / 6.63 / 5.59 | 6.26 / 6.52 / 5.57 | 6.08 / 6.48 / 5.56 | 7.15 / 6.69 / 5.64 |
| Full 1 | 7.24 / 6.73 / 5.68 | 6.42 / 6.58 / 5.64 | 5.64 / 6.38 / 5.60 | 5.16 / 6.14 / 5.55 |
| Full 2 | 3.89 / 5.66 / 5.42 | 3.43 / 5.44 / 5.35 | 3.10 / 5.23 / 5.28 | 2.81 / 4.86 / 5.15 |
| Full 3 | 3.22 / 4.70 / 5.09 | 4.30 / 4.85 / 5.13 | 4.04 / 4.76 / 5.09 | 3.93 / 4.61 / 5.02 |

## Final SIM 33 parity

We also checked the second terrain optimization and the gas classification table on top of
the Live Trial respawn merge. Using the same `ca_bench` source with rustc 1.97.1
(8bab26f4f 2026-07-14) and Wasmtime 45.0.2, we compared `9525eeca` with `42a522ec`.
The digest of the sequence of per-tick hashes and the final state hash agreed between
both revisions on both targets for all ten casts in full simulation and two-seat Live Trial.
Each target simulated 6,000 ticks per revision. The
[second scan measurements](../perf/2026-12-21-ca-scan.md#increment-2-inline-fast-paths-and-chunk-local-wakes)
on a separate worker put the full-grid Wasm control at 11.59 / 17.11 ms.
The 99th percentile still exceeds 16.7 ms before rendering.

## Same SIM 33 spells with the faster scan

On 2026-12-21 UTC we compared the Spellcraft branch before (`900572c8`) and after (`665c707c`) integration of the first cellular scan optimization. Both builds include Carry, Warp and enlarged enhancements. Neither includes the subsequent respawn merge. We used rustc 1.97.1 (8bab26f4f 2026-07-14), Cargo's optimized development profile, Wasmtime 45.0.2 and one pinned worker. The host was shared. No Linux CPU quota was in effect and all five observed throttling counters stayed constant throughout this series.

Each measurement below is the median of three 300-tick runs. Times are wall-clock **p50 / p99 ms per tick**. The two builds agreed on final state hashes, prices, emitted volumes and sampled snapshot sizes in all 240 runs. Every one of the 120 five-second Live Trial input replays also reached its uninterrupted hash. The largest snapshot was 2,459,460 B.

**Full grid.** All ten Wasm medians fell below 16.7 ms, with the control falling from 16.68 to 13.53 ms. Every p99 still exceeded 16.7 ms. The Acid cloud p99 was nearly flat, rising 0.09 ms. A fast simulation tick cannot guarantee a rendered frame in budget.

| Cast | Native before | Native after | Wasm before | Wasm after | Peak raw B |
| --- | ---: | ---: | ---: | ---: | ---: |
| Line control | 8.76 / 13.70 | 7.18 / 10.72 | 16.68 / 25.19 | 13.53 / 19.58 | 2,438,463 |
| Water jet | 9.43 / 13.33 | 9.37 / 11.27 | 17.51 / 27.66 | 14.75 / 21.11 | 2,438,165 |
| Water Ball | 8.95 / 13.57 | 6.96 / 11.89 | 16.62 / 24.89 | 13.47 / 19.53 | 2,438,568 |
| Acid cloud | 8.90 / 13.48 | 7.16 / 10.57 | 22.18 / 25.42 | 13.33 / 25.51 | 2,459,304 |
| Explosive Ball | 8.95 / 13.53 | 7.05 / 10.67 | 20.55 / 30.74 | 13.65 / 19.19 | 2,438,559 |
| Stone Brush with Dig | 8.88 / 13.52 | 8.23 / 10.64 | 22.68 / 31.30 | 13.62 / 20.11 | 2,438,491 |
| Volcano with Duration | 8.78 / 13.87 | 7.03 / 10.71 | 22.29 / 31.19 | 13.20 / 18.94 | 2,438,513 |
| Gravity Well | 8.98 / 14.45 | 6.96 / 10.99 | 22.24 / 30.41 | 16.13 / 23.48 | 2,438,573 |
| Water Ball, 100 Size levels | 8.78 / 13.93 | 6.97 / 10.69 | 19.30 / 31.98 | 14.54 / 24.22 | 2,438,628 |
| Acid cloud, 100 Size levels | 8.99 / 13.53 | 7.01 / 10.64 | 22.02 / 30.26 | 15.88 / 24.37 | 2,459,460 |

**Live Trial.** Wasm medians fell on every row. Some native medians rose, including Brush, the well and Volcano. Acid cloud p99 rose from 4.08 to 4.24 ms on Wasm. These are measurements under changing load, so use the [dedicated scan comparison](../perf/2026-12-21-ca-scan.md) to isolate the CPU cost. The replay columns include decoding and catching up on five seconds of input without rendering or network time. All powers and limits are unchanged between the two builds.

| Cast | Native before | Native after | Wasm before | Wasm after | Wasm replay ms before | Wasm replay ms after | Peak raw B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Line control | 1.75 / 2.28 | 1.89 / 2.49 | 3.50 / 4.35 | 3.16 / 3.79 | 1064.8 | 834.9 | 2,437,945 |
| Water jet | 1.97 / 2.73 | 1.62 / 2.32 | 3.09 / 4.55 | 2.58 / 4.04 | 927.9 | 816.1 | 2,437,664 |
| Water Ball | 1.90 / 2.70 | 1.55 / 2.07 | 3.45 / 4.04 | 2.54 / 3.64 | 1000.9 | 822.8 | 2,438,091 |
| Acid cloud | 1.86 / 2.34 | 1.69 / 2.51 | 2.66 / 4.08 | 2.59 / 4.24 | 916.7 | 793.8 | 2,458,798 |
| Explosive Ball | 2.02 / 2.80 | 1.80 / 2.51 | 2.87 / 4.18 | 2.64 / 3.88 | 817.5 | 728.6 | 2,438,488 |
| Stone Brush with Dig | 1.69 / 2.25 | 1.89 / 2.58 | 3.26 / 4.11 | 2.40 / 3.81 | 932.8 | 781.8 | 2,437,585 |
| Volcano with Duration | 1.68 / 2.36 | 1.91 / 2.44 | 3.73 / 4.49 | 2.59 / 3.52 | 1093.1 | 876.2 | 2,438,250 |
| Gravity Well | 1.60 / 2.76 | 1.92 / 2.42 | 2.81 / 4.51 | 2.47 / 4.15 | 938.5 | 796.0 | 2,438,056 |
| Water Ball, 100 Size levels | 1.97 / 2.83 | 1.64 / 2.46 | 3.34 / 3.96 | 2.79 / 3.68 | 938.1 | 881.1 | 2,438,151 |
| Acid cloud, 100 Size levels | 2.04 / 2.85 | 1.76 / 2.54 | 2.75 / 4.24 | 2.50 / 4.13 | 852.6 | 859.7 | 2,458,893 |

Build `enhancement_flood` for native and `wasm32-wasip1` on each revision as in [Reproduction and host load](#reproduction-and-host-load). Use separate targets and the current script for both modes.

```sh
scripts/bench-enhancement-flood.sh "$BASE_TARGET" "$NEW_TARGET"
scripts/bench-enhancement-flood.sh --live "$BASE_TARGET" "$NEW_TARGET"
```

The columns below follow execution order. Each load reading is the 1 / 5 / 15 minute average immediately before all ten cases. We discarded an incomplete start when the shared load rose above 12 and restarted at the first case.

| Pass | Native before | Native after | Wasm after | Wasm before |
| --- | ---: | ---: | ---: | ---: |
| full 1 | 4.45 / 7.02 / 6.25 | 4.36 / 6.77 / 6.19 | 4.40 / 6.58 / 6.14 | 4.15 / 6.23 / 6.04 |
| full 2 | 4.13 / 5.86 / 5.93 | 4.24 / 5.71 / 5.88 | 4.34 / 5.58 / 5.83 | 4.78 / 5.52 / 5.79 |
| full 3 | 5.88 / 5.65 / 5.82 | 6.46 / 5.81 / 5.87 | 6.56 / 5.89 / 5.89 | 6.39 / 5.96 / 5.92 |
| live 1 | 6.94 / 6.24 / 6.02 | 6.88 / 6.27 / 6.03 | 6.97 / 6.31 / 6.05 | 6.90 / 6.33 / 6.06 |
| live 2 | 6.92 / 6.38 / 6.09 | 6.85 / 6.38 / 6.09 | 6.66 / 6.36 / 6.09 | 6.61 / 6.37 / 6.10 |
| live 3 | 6.44 / 6.35 / 6.09 | 7.02 / 6.48 / 6.14 | 7.81 / 6.68 / 6.21 | 7.69 / 6.71 / 6.23 |

## Original full simulation before and after enhancement changes

On 2026-12-21 UTC we compared SIM 31 (`e55c25fc`) with the SIM 33 enhancement branch (`557e1b15`), before integrating the respawn picker and caster movement. The toolchain was rustc 1.97.1 (8bab26f4f 2026-07-14) and Wasmtime 45.0.2. Each cast uses L Flood at 1024 × 576, seed 530106, calm wind and the same cleared firing lane. A blocked nozzle would test the obstruction instead of the jet. Each build attempts the same purchases, including levels that used to be Idle.

The 100-point Water jet grew from 4,096 to 25,344 planned cells across 29 lanes and 880 px of reach. The last two rows use a test tariff for 100 Size levels. The Water Ball then places 1,344 cells where space permits. The cloud can reach the edges of the fluid grid. These stress cases leave the price in the shipped library unchanged.

Each pair below gives **p50 / p99 milliseconds per tick**, taking the median of three 300-tick runs. Only the simulation tick is timed. We took eight raw snapshots per run, checked the restored hashes and report the largest sampled size in bytes. Across the 120 full runs the final hash of each build and case matched on both targets and all three repetitions.

| Cast | Native before | Native after | Wasm before | Wasm after | Snapshot B before | Snapshot B after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Line control | 8.99 / 39.24 | 9.81 / 48.79 | 18.51 / 52.69 | 19.06 / 50.54 | 2,438,460 | 2,438,460 |
| Water jet | 9.00 / 38.50 | 10.16 / 40.84 | 20.52 / 61.16 | 20.36 / 50.82 | 2,438,537 | 2,438,162 |
| Water Ball | 9.05 / 39.54 | 9.69 / 52.32 | 20.51 / 62.66 | 21.00 / 50.86 | 2,438,590 | 2,438,565 |
| Acid cloud | 10.38 / 57.78 | 9.67 / 40.20 | 21.64 / 80.64 | 20.67 / 50.42 | 2,459,256 | 2,459,301 |
| Explosive Ball | 9.70 / 42.54 | 9.81 / 39.97 | 18.52 / 66.91 | 20.86 / 63.35 | 2,438,556 | 2,438,556 |
| Stone Brush with Dig | 9.66 / 39.04 | 9.76 / 46.08 | 18.87 / 55.77 | 21.50 / 62.89 | 2,438,620 | 2,438,488 |
| Volcano with Duration | 9.81 / 48.98 | 9.65 / 40.22 | 20.86 / 61.61 | 20.94 / 52.05 | 2,438,510 | 2,438,510 |
| Gravity Well | 9.65 / 39.92 | 9.65 / 40.19 | 20.41 / 56.58 | 19.59 / 49.46 | 2,438,569 | 2,438,570 |
| Water Ball, 100 Size levels | 9.66 / 38.58 | 8.93 / 40.30 | 15.95 / 48.72 | 20.99 / 51.37 | 2,438,696 | 2,438,625 |
| Acid cloud, 100 Size levels | 9.70 / 40.09 | 9.85 / 53.10 | 16.37 / 42.55 | 20.07 / 51.50 | 2,459,362 | 2,459,457 |

The Brush p99 on Wasm grew by 7.12 ms, consistent with an earlier series that went from 50.83 to 60.02 ms. The well changed direction between series. Its earlier 50.90 to 57.01 ms increase became a decrease here. The larger test cloud and payload also cost more at the median in this series. Load and occasional stalls vary on the shared worker. These timings alone cannot isolate the spell as the cause.

## Original Live Trial and reconnect measurements

The same terrain with two seats ran once on each target, with phase counters enabled on native. Each input log has 300 ticks, one cast and an otherwise quiet opponent. All ten native final hashes matched Wasm. Replaying each of the 20 streams also reproduced its uninterrupted final hash.

| Cast | Native p50 / p99 ms | Wasm p50 / p99 ms | Peak raw B | Native replay ms | Wasm replay ms | Log B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Line control | 1.47 / 1.87 | 2.54 / 24.19 | 2,437,939 | 440.9 | 778.4 | 2,516 |
| Water jet | 1.45 / 1.90 | 2.51 / 3.16 | 2,437,658 | 437.3 | 754.5 | 2,516 |
| Water Ball | 1.46 / 1.85 | 2.52 / 3.34 | 2,438,085 | 436.1 | 759.9 | 2,818 |
| Acid cloud | 1.48 / 3.12 | 2.56 / 3.12 | 2,458,792 | 444.5 | 762.8 | 2,516 |
| Explosive Ball | 1.45 / 2.05 | 2.51 / 3.35 | 2,438,482 | 602.5 | 757.7 | 2,818 |
| Stone Brush with Dig | 1.45 / 2.00 | 2.52 / 3.21 | 2,437,579 | 483.6 | 752.0 | 2,554 |
| Volcano with Duration | 1.47 / 1.90 | 2.54 / 3.08 | 2,438,244 | 438.2 | 758.6 | 2,818 |
| Gravity Well | 1.46 / 1.95 | 2.54 / 3.08 | 2,438,050 | 437.9 | 755.4 | 2,818 |
| Water Ball, 100 Size levels | 1.46 / 1.97 | 2.53 / 3.44 | 2,438,145 | 438.3 | 763.0 | 2,818 |
| Acid cloud, 100 Size levels | 1.49 / 2.03 | 2.56 / 3.64 | 2,458,887 | 448.3 | 765.6 | 2,516 |

A five-second interruption within Live Trial's history uses **150 two-tick bundles in three pages**, with at most 64 entries per page. The table includes decoding the actual encoded log, advancing both seats and computing scheduled hashes. The local cost was 436–602 ms on native and 752–778 ms on Wasm. Socket setup, page scheduling, framing, level transfer and rendering are additional. The room requests a wake within 10 ms to continue a pending replay. A client also has its own per-frame catch-up budget. Active player inputs can make these logs larger.

A separate loopback check on the SIM 33 movement build at `60f738c9` used two muted Chromium pages at 960 × 540 on Sunken Orchard, the 1024 × 576 starter map, and a bot. With `E2E_LIVE_AWAY_MS=5000` and `scripts/ui-walk.mjs --e2e --live --arena "Sunken Orchard"`, the guest socket closed at tick 620. After 5,119 ms offline it was 306 ticks behind. It reached the recorded host tick 962 and left catch-up within 2,350 ms of allowing the connection again, including reconnect backoff and rendering. The match ended at tick 14,891 with the same outcome, 125 confirmed hashes on each peer, equal final live hashes and zero console errors. This uses an actual large arena with different terrain from the synthetic Flood scene.

After the respawn merge we repeated the same outage with a stricter check. A successful
placement now requires a new click on the same seat and life and a non-fallback event no later
than the original deadline. One attempt hit the automatic fallback at tick 1,574 despite a
click. The guest was still showing a stale countdown. Time spent offline, waiting to retry,
catching up and waiting for mouse acknowledgements all comes out of the same ten seconds.

With the HUD and camera sampled together and mouse events sent in order without waiting a
frame between them, the socket closed at tick 990. The guest missed 292 ticks over 5,164 ms
and recovered through the sampled host tick in 3,274 ms after reconnects were allowed. The
click took effect at tick 1,551, nine ticks before automatic placement. All four clicks in
the match produced non-fallback placements. Both pages finished at tick 14,048 with 118
checkpoints apiece, the same final hash and no console errors. This run used ordinary
reconnect timers. A five-second outage leaves little margin for slow rendering or a second
network stall.

We also tested a browser reporting that connectivity had returned. With
`E2E_LIVE_AWAY_MS=5000 E2E_LIVE_ONLINE=1` the walker delivers an `online` event after
unblocking sockets. A visible tab asks the existing session to retry immediately. The
guest missed 304 ticks in 5,216 ms and recovered through the sampled host tick in 2,010 ms.
The simulation accepted the guest’s placement at tick 1,403 with the same three lives.
The deadline was tick 1,516. Both peers finished at tick 13,653 with 114 checkpoints, equal
final live hashes, four confirmed choices and zero console errors. These single runs exercise
different reconnect paths. The Live Trial builder owns the Android Chrome and synthetic mobile
network runs. The client lead owns hardware timing. Keep these loopback results separate from
both in the [measurement ledger](coverage-map.md#measurement-owners).

The largest raw snapshot in the full series was 2,459,457 B, leaving 161,983 B inside the 2,621,440 B raw envelope. A short Live Trial reconnect replays inputs from the retained history. It does **not** transfer the entire 2.46 MB sample. The default ring retains 10,800 ticks and the fast-forward threshold is 1,800. Shared Lab and open Practice use a separate snapshot path limited to Medium maps, 1 MiB compressed and 60 KiB chunks. The L measurement cannot establish a phone download time for that path.

## Where the original run spent time

The native profiler below reports average microseconds per tick. CA covers movement and reactions of material already in the world. Jet and plume count only new material injection. We subtract those from bodies and subtract phenomena from gas to avoid double counting. Other includes input, actors, contact and turn work. A zero is below 1 µs at this precision or no work. Hash is the average of eight separate state hash calls, outside the tick.

| Cast | Mode | CA | Gas | Jet | Plume | Bodies | Phenomena | Effects | Other | Hash |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Line control | full | 8837 | 522 | 0 | 0 | 0 | 0 | 68 | 2 | 916 |
| Line control | live | 736 | 636 | 0 | 0 | 0 | 0 | 84 | 6 | 783 |
| Water jet | full | 9324 | 495 | 2 | 0 | 0 | 0 | 68 | 2 | 928 |
| Water jet | live | 767 | 622 | 2 | 0 | 0 | 0 | 81 | 4 | 781 |
| Stone Brush with Dig | full | 9773 | 626 | 0 | 0 | 3 | 0 | 68 | 2 | 924 |
| Stone Brush with Dig | live | 717 | 669 | 0 | 0 | 3 | 0 | 82 | 5 | 1023 |
| Volcano with Duration | full | 9054 | 532 | 0 | 0 | 0 | 2 | 69 | 2 | 936 |
| Volcano with Duration | live | 725 | 635 | 0 | 0 | 0 | 2 | 85 | 7 | 809 |
| Gravity Well | full | 8826 | 518 | 0 | 0 | 0 | 0 | 68 | 0 | 906 |
| Gravity Well | live | 725 | 634 | 0 | 0 | 0 | 0 | 84 | 6 | 873 |
| Acid cloud, 100 Size levels | full | 8829 | 538 | 0 | 1 | 0 | 2 | 68 | 2 | 965 |
| Acid cloud, 100 Size levels | live | 724 | 659 | 0 | 1 | 0 | 2 | 84 | 8 | 867 |

At tick 230 in the full Brush trace, CA took 46,780 µs, gas 421, effects 72, contact 3, actors 2 and phenomena 1. Both jet and body work were below 1 µs. On the 100-level cloud's opening tick the plume itself took 237 µs against 16,370 µs for CA. Live Trial spreads CA over time, so the gas pass becomes comparably expensive. Its Brush trace had a 10,147 µs gas spike at tick 34.

The follow-up scan skips inactive cells while preserving visit order and random draws. Its parity checks include ordered hash trails on both targets. The gas pass still deserves separate measurement in Live Trial. Preserve all purchased levels and the exact stroke footprint when optimizing either path.

## What would a 1,000-point book change?

The book setting remains 100. A larger budget alone would leave the terrain grid unchanged. It could increase book, active stage and queued effect storage. Extrapolating the current wire formula gives 1,498 references per book instead of 148. At two to three bytes per reference that is up to 16,200–24,300 extra bytes across six seats, before headers, if all the extra space is used. Even a single full book with material parameters could outgrow the ordinary 4,096 B message limit.

Before enabling that setting, encode repeated levels compactly and review the 192-entry rail, byte-sized indices and Pulse counter. A 499-level Duration purchase would add 149,700 ticks, exceeding a 16-bit live timer. Wider timers and counters also change snapshots. Recheck the raw envelope, message and compressed transfer limits with six seats, full fields, bodies and pending chains. The measured headroom applies only to these fixtures. See the [engine limits](../emitter-spellcraft.md) for the other width and world bounds.

## Reproduction and host load

In the pinned development shell, build [the same example](../../crates/harness/examples/enhancement_flood.rs) in separate target directories on each revision. For the original full comparison, use the example from `e55c25fc` on both sides. The later profiling extension adds the live and replay measurements. Use the build with profiling support for the third directory, compiling only its native target with the feature. Point `BASE_TARGET`, `NEW_TARGET` and `PROFILE_TARGET` at the respective Cargo target directories.

```sh
rustc --version
wasmtime --version
cargo build -p harness --example enhancement_flood
cargo build -p harness --example enhancement_flood --target wasm32-wasip1
# In the profiling checkout
cargo build -p harness --features profile --example enhancement_flood
cargo build -p harness --example enhancement_flood --target wasm32-wasip1
scripts/bench-enhancement-flood.sh "$BASE_TARGET" "$NEW_TARGET" "$PROFILE_TARGET"
```

Each invocation runs the ten cases in table order on one worker. The script records the three load averages from `uptime` immediately before each invocation. It now also reports Linux CPU quotas and throttling counters when available. Check for a finite quota and changes in `nr_throttled` before interpreting a tail latency. The following are the load averages recorded during the original comparison.

| Run | Target and pass | 1 min | 5 min | 15 min |
| --- | --- | ---: | ---: | ---: |
| 1 | native before | 0.91 | 3.10 | 3.68 |
| 1 | native after | 0.87 | 2.55 | 3.44 |
| 1 | WASI after | 4.89 | 3.15 | 3.55 |
| 1 | WASI before | 5.97 | 4.35 | 3.95 |
| 2 | native before | 4.90 | 4.32 | 3.98 |
| 2 | native after | 4.46 | 4.28 | 3.98 |
| 2 | WASI after | 4.03 | 4.21 | 3.97 |
| 2 | WASI before | 2.03 | 3.62 | 3.79 |
| 3 | native before | 1.34 | 2.96 | 3.54 |
| 3 | native after | 2.56 | 3.08 | 3.56 |
| 3 | WASI after | 2.92 | 3.12 | 3.56 |
| 3 | WASI before | 3.10 | 3.13 | 3.53 |
| profile | native full | 3.61 | 3.27 | 3.56 |
| profile | native live | 3.44 | 3.26 | 3.54 |
| profile | WASI live | 3.60 | 3.30 | 3.56 |

The content test `one_hundred_size_levels_deposit_every_purchased_water_cell_beside_a_wall` checks actual material counts separately. It exposed a splash that silently dropped extra cells. The splash now continues through open neighbours until it places the batch or runs out of reachable space.
