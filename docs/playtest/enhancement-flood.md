# Large Flood with enhanced spells

Measured on 2026-12-21 with rustc 1.97.1 (8bab26f4f 2026-07-14) and Wasmtime 45.0.2. The comparison uses SIM 31 and the SIM 33 enhancement branch before the separate Live Trial respawn changes. Each row uses the same terrain, seed, inputs and number of attempted purchases on both builds. Some levels were free and ineffective in the earlier build.

The 100-point jet grew from 4,096 to 25,344 planned cells. It can reach 880 px with 29 lanes. The last two rows change only the test tariff to allow 100 Size levels. The Water Ball then delivers 1,344 cells where space permits. The cloud has enough width to reach the fluid grid edges. The test deliberately leaves one casting lane open so the nozzle can emit into the flood. A full grid, walls or moving material can still obstruct a spell.

## Results

Times are **p50 / p99 in milliseconds per simulation tick**. Each entry is the median of three runs of 300 ticks. Snapshot columns give the largest raw sample in bytes, taken outside the timed section. Each run checks eight restores. Every final hash matched between native and Wasmtime and across repeats of that build.

| Cast | Native before | Native after | Wasm before | Wasm after | Snapshot before | Snapshot after |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Line control | 9.81 / 45.88 | 9.74 / 45.98 | 20.50 / 62.64 | 18.14 / 55.46 | 2,438,460 | 2,438,460 |
| Water jet | 9.82 / 39.96 | 10.16 / 40.75 | 20.57 / 55.94 | 21.68 / 52.58 | 2,438,537 | 2,438,162 |
| Water Ball | 9.74 / 39.23 | 9.91 / 51.49 | 20.95 / 56.33 | 21.33 / 59.88 | 2,438,590 | 2,438,565 |
| Acid cloud | 9.84 / 51.90 | 9.67 / 40.23 | 20.51 / 55.31 | 20.82 / 50.96 | 2,459,256 | 2,459,301 |
| Explosive Ball | 9.87 / 48.98 | 9.83 / 52.11 | 20.47 / 51.89 | 19.94 / 49.58 | 2,438,556 | 2,438,556 |
| Stone Brush with Dig | 9.87 / 48.00 | 9.86 / 39.85 | 20.60 / 50.83 | 21.27 / 60.02 | 2,438,620 | 2,438,488 |
| Volcano with Duration | 9.82 / 40.21 | 9.84 / 47.90 | 20.52 / 54.23 | 21.30 / 56.61 | 2,438,510 | 2,438,510 |
| Gravity Well | 9.67 / 39.50 | 9.61 / 40.21 | 20.27 / 50.90 | 21.26 / 57.01 | 2,438,569 | 2,438,570 |
| Water Ball, 100 Size levels | 9.82 / 39.92 | 9.71 / 40.39 | 20.89 / 59.95 | 20.95 / 54.32 | 2,438,696 | 2,438,625 |
| Acid cloud, 100 Size levels | 9.82 / 40.04 | 9.74 / 50.62 | 20.68 / 62.90 | 20.94 / 58.60 | 2,459,362 | 2,459,457 |

This measures the full L Flood simulation on a shared CPU. It excludes rendering, network time and snapshot serialization. Wasmtime results do not predict frame rates on a phone. Even the control exceeded the 16.7 ms frame interval at the median on Wasm. The largest observed snapshot was 2,459,457 bytes, within the 2,621,440-byte envelope.

The brush and well deserve follow-up. Brush p99 on Wasm increased from 50.83 to 60.02 ms, and well p99 from 50.90 to 57.01 ms. The control also varied between runs. Compare the cellular pass with body processing under the phase profiler before attributing a timing change to one spell. For a large brush, one exact union per tick already replaces twelve overlapping disc scans. Further work should reuse consecutive row spans and avoid waking unchanged cells. Keep the same stroke footprint and preserve every purchased level.

## Reproduction

Run these commands inside the pinned development shell on each version using the same [benchmark source](../../crates/harness/examples/enhancement_flood.rs). Run the two targets in opposite order on alternating builds and use an otherwise quiet worker. In the original comparison each repetition ran native before, native after, Wasm after, Wasm before.

```sh
rustc --version
wasmtime --version
cargo build -p harness --example enhancement_flood
cargo build -p harness --example enhancement_flood --target wasm32-wasip1
target/debug/examples/enhancement_flood
wasmtime run target/wasm32-wasip1/debug/examples/enhancement_flood.wasm
```

The absolute cell count is also checked independently on a small arena in `one_hundred_size_levels_deposit_every_purchased_water_cell_beside_a_wall`. This check caught a fixed splash pattern silently dropping excess material. The initial splash now expands through open neighbours until the batch has been placed or runs out of space.
