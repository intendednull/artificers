# Late-joiner snapshot size · 27 December 2026 (SIM 43)

Compressed state size sent by a donor to a late joiner under `MAX_SNAPSHOT_COMPRESSED_BYTES`
(`1 MiB` = `1,048,576` B, zlib level 1 with level-6 fallback in `crates/content/src/snapshot.rs`).

## Figures (SIM 42 vs SIM 43)

Six seats, 7,200 ticks, sampled every 240 ticks with active liquid, vapour and gas fields
(`crates/content/src/snapshot.rs`, `delivery_samples::sample_busy_worlds`).

| Scenario | Map size | SIM 42 peak | SIM 43 peak | Change | Headroom under 1 MiB |
| :--- | :---: | ---: | ---: | ---: | ---: |
| Open session (painting + casts) | `768×432` (M) | `458,671` B | `463,453` B | `+4,782` B (+1.0%) | `585,123` B (44.2% used) |
| Live Trial (liquids, vapour, gas) | `1024×576` (L) | `638,817` B | `653,909` B | `+15,092` B (+2.4%) | `394,667` B (62.4% used) |

- SIM 43 peaks occurred at tick `1,200` (`463,453` B, `93,783` liquid cells, `42,488` vapour cells,
  `gas=true`) for the medium open session and tick `960` (`653,909` B, `31,811` liquid cells,
  `11,101` vapour cells, `gas=true`) for the large Live Trial.
- Both peaks stay well under the `1,048,576` B limit at zlib level 1 (without invoking the level-6
  fallback).

## Reproduction

- Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (`nix develop .#headless`).
- Command:
  ```sh
  cargo test -p content delivery_samples::sample_busy_worlds -- --ignored --nocapture
  ```
