# Map-0 Handoff: S/M/L & Custom Map Sizes, Observation Scaling, and INV-2 Determinism (`SIM 16`)

## Toolchain & Baseline

- **Sim / Proto / Obs:** `SIM_VERSION = 16`, `PROTO_VERSION = 5`, `OBS_VERSION = 5` (bumped `4 → 5`)
- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)`, `cargo 1.97.1 (c980f4866 2026-06-30)`, `wasmtime 45.0.2`
- **Base commit:** `5d2da49` (`int-tf`, `SIM 16`)

## 1. Map Size Bounds, Presets, Tiers & Codec Validation (`crates/content`)

Implemented in `crates/content/src/level.rs` (re-exported from `crates/content/src/lib.rs`) and `crates/content/src/pngx.rs`:

| Rule | Constant / Function | Locked Value |
| :--- | :--- | :--- |
| Quick presets | `MapSizePreset::{Small, Medium, Large}` | `S 512×288` (`147,456`), `M 768×432` (`331,776`), `L 1024×576` (`589,824`) |
| Custom bounds | `LEVEL_MIN_W × LEVEL_MIN_H` .. `LEVEL_MAX_W × LEVEL_MAX_H` | `256×160` .. `1024×576` |
| Alignment | `is_aligned_map_size(w, h)` | `w % 32 == 0 && (h % 32 == 0 || (w == 768 && h == 432))` |
| Aspect ratio | `is_valid_map_aspect(w, h)` | Exact integer `1:2`..=`4:1`: `w * 2 >= h && w <= h * 4` |
| Open-session cap | `OPEN_SESSION_MAX_CELLS`, `fits_open_session(w, h)` | `768 × 432 = 331,776` cells (keeps open sessions safely under `Live-2`'s `1 MiB` snapshot cap) |

### Cell-Count Tiers & Mobile Performance Advisory

| Tier (`MapSizeTier`) | Cells (`w × h`) | Mobile Advisory (`MobileMapAdvisory`) | Examples |
| :--- | :---: | :--- | :--- |
| `Small` (`S`) | `≤ 200,000` | `None` (`≤ 250,000`, no warning) | `XS 256×160` (41k), `Tall 256×512` (131k), `S 512×288` (147k) |
| `Medium` (`M`) | `200,001..=400,000` | `None` (`≤ 250,000`) / `Soft` (`> 250,000`, non-blocking) | `640×352` (225k, no warning), `Wide 1024×256` (262k, soft), `M 768×432` (332k, soft) |
| `Large` (`L`) | `> 400,000` (max `589,824`) | `Strong` (non-blocking phone warning) | `L 1024×576` (590k) |

### Crisp Codec Error Variants (`LevelCodecError` / `MapSizeError`)

All encode/decode paths (`to_blob`, `from_blob`, `to_share_code`, `from_share_code`, `to_png`, `from_png`, and `content::resolve`) enforce `validate_map_dimensions`:

- `LevelCodecError::OutOfBounds { w: u32, h: u32 }` — outside `256..=1024 × 160..=576` (checked in PNG header before allocating pixel buffers via `pngx::decode_checked`).
- `LevelCodecError::BadAlignment { w: u16, h: u16 }` — fails 32-px chunk alignment (and not whitelisted `768×432`).
- `LevelCodecError::BadAspect { w: u16, h: u16 }` — fails `1:2`..=`4:1`.
- Legacy `bsl1.` share codes remain refused with `LevelCodecError::OldCode`.
- All `LevelCodecError` variants continue to map `ui_id()` to `"err.canvas.import_failed"`.

## 2. Observation Scaling & `OBS_VERSION 4 → 5` (`crates/agent/src/obs.rs`)

Removed hardcoded `64×36 @ 8` and `128×72 @ 4` assumptions from `agent::obs::observe`:

- **Schema changes (`OBS_VERSION` `4 → 5`):**
  - Added `arena: [u16; 2]` to `Observation` (present at all detail levels: `brief`, `standard`, `full`).
  - Added `skyline_step: Option<u16>` to `Observation` (present at `standard`/`full`, matches `map.scale`).
- **Dynamic square-pixel scaling (`agent::obs::map_scales(w, h)`):**
  - Chooses the smallest multiple of `4` (`>= 8`) keeping `ceil(w / s) × ceil(h / s) <= COARSE_MAP_CELL_BUDGET` (`64 × 36 = 2,304`), with `fine_scale = coarse_scale / 2`.
  - `skyline` uses `step = coarse_scale` so columns align 1:1 with `map`.
  - `local` clamps `48×32 @ 2×` cleanly inside the grid for all valid and tiny synthetic grids.
  - `glyph_map` computes solid-cover fractions over on-grid pixels on partial edge blocks and guards zero/negative arguments.

| Map Size | `W×H` | `coarse_scale` | `map` Grid | `fine_scale` | `map_fine` Grid | `skyline` Len |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **XS** | `256×160` | 8 | `32×20` | 4 | `64×40` | 32 |
| **Tall (1:2)** | `256×512` | 8 | `32×64` | 4 | `64×128` | 32 |
| **Small (S)** | `512×288` | 8 | `64×36` | 4 | `128×72` | 64 |
| **Wide (4:1)** | `1024×256` | 12 | `86×22` | 6 | `171×43` | 86 |
| **Medium (M)** | `768×432` | 12 | `64×36` | 6 | `128×72` | 64 |
| **Large (L)** | `1024×576` | 16 | `64×36` | 8 | `128×72` | 64 |

All 6 sizes pass `Detail::Brief` (≤ 800), `Detail::Standard` (≤ 3,500), and `Detail::Full` (≤ 8,000) token targets with zero truncation of far-corner artificers or hazards.

## 3. Harness & Permanent Test Suites

- `crates/content/tests/map_sizes.rs`: preset/tier/advisory/open-session boundaries, XS/S/M/L/Wide/Tall round-trips (blob, `arl1.`, `bsl1.`, PNG, `resolve`), crisp error assertions for out-of-bounds/misaligned/bad-aspect across all codecs, and 6-size combat INV-3/4/5/6/8 suite.
- `crates/agent/tests/map_sizes_obs.rs`: exhaustive `map_scales` verification over every valid `(w, h)` pair, 6-size observation coverage + determinism + token budgets, and tiny synthetic grid safety.
- `crates/harness/src/{arena.rs,lib.rs,main.rs}`: added `arena::parse_size`, `arena::level_data_sized`, `arena::level_sized`, `sized_content_sim`, `hash_trail_sized`, `bench_sized`, and optional `--size S|M|L|XS|WIDE|TALL|WxH` on `artificers-cli hash-trail` and `artificers-cli bench` (default no-`--size` paths unchanged).
- `crates/harness/tests/map_sizes_determinism.rs`: `parse_size` coverage, 6-size INV-1 reproducibility & seed sensitivity, M/L Churn + Flood INV-3/4/5/6/8 suites, and `#[ignore]` `inv2_native_vs_wasm_sml_and_extremes` live `wasmtime` comparison.

## 4. Verification & INV-2 Cross-Target Hashes (`x86_64` Native vs `wasm32-wasip1`)

Verified on Nix `.#headless` (`rustc 1.97.1`, `wasmtime 45.0.2`):

- `cargo fmt --all --check`: PASS
- `scripts/check-deps.sh`: PASS (`10 crates`)
- `cargo clippy -p sim -p content -p proto -p net -p agent -p ui -p harness -p relay -p audio --all-targets -- -D warnings`: PASS
- `cargo clippy -p harness -p net --all-features --all-targets -- -D warnings`: PASS
- `cargo clippy -p net --target wasm32-unknown-unknown --all-targets -- -D warnings`: PASS
- `cargo nextest run -p sim -p content -p proto -p net -p agent -p ui -p harness -p relay -p audio`: **566 passed, 0 failed**
- `cargo test --doc` (all 9 headless crates): PASS
- `cargo nextest run -p harness --test map_sizes_determinism --run-ignored all`: **4 passed, 0 failed**

### INV-2 Native vs `wasm32-wasip1` Hash Trails (100% Bit-Identical)

**Map-0 Shipped-Content Sized Trails** (`artificers-cli hash-trail --size <sz> --seed 7 --ticks 600 --every 60`):

| Size | Dimensions | Samples | Final Tick | Bit-Identical Hash (Native == `wasm32-wasip1`) |
| :--- | :---: | :---: | :---: | :--- |
| `xs` | `256×160` | 8 | 480 | `134cd460fdac875d` |
| `tall` | `256×512` | 10 | 600 | `1ed6f00b2eaff1de` |
| `s` | `512×288` | 10 | 600 | `e2ba5f6281ed7298` |
| `wide` | `1024×256` | 10 | 600 | `cc510aab916db6e2` |
| `m` | `768×432` | 10 | 600 | `52e422e70d7c98b8` |
| `l` | `1024×576` | 10 | 600 | `f570370e7817b058` |

**Legacy Small Trails (`512×288`, `ticks = 1200`, `every = 60`):**
- `seed 1`: 20 samples identical, final `1200 241a0ce6d457402c`
- `seed 7`: 20 samples identical, final `1200 478ed4a140e03142`
- `seed 42`: 20 samples identical, final `1200 c01f7d89e7f92f8d`

**Golden Replay Corpus (`tests/replays/*.json`):**
- `ignis_v_volta_apothecary.json`: 75 samples identical, final `4500 ccafd14325e132f0`
- `vial_v_ignis_gallows.json`: 54 samples identical, final `3240 4e1ed84e6e363ab7`
- `volta_v_vial_v_ignis_apothecary.json`: 100 samples identical, final `6000 c11cb762f08b1b70`
