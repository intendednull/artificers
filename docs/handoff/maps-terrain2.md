# Maps-Terrain-2 Handoff — 2 Iconic Reactive Terrain-Churn Bundled Arenas

**Branch:** `maps-terrain2` (branched off `maps-terrain1` `d509e1f`)  
**Track Scope:** 2 additional `512×288` reactive terrain-manipulation arenas appended at indices `5..=6` after the frozen starter and `Maps-Terrain-1` arenas (`0..=4`), keeping `SIM_VERSION 14`, all golden replays, and UI suites A–G untouched.

---

## Summary of Changes

### 1. Two New Reactive Bundled Arenas (`content/levels/`, `crates/content/tests/starter_maps.rs`)
Both arenas are mirror-symmetric (`x < 256` mirrored to `256..512`), ship **6 mirror-fair solid-footing spawns** (3 left/right pairs on non-flammable `Stone`/`Dirt` pedestals), pass every `LevelData::validate` check cleanly, settle with **0 changed cells over 600 idle ticks**, guarantee a **0-px Turn-1 duel shot**, keep volatile/corrosive/molten hazards safely separated from every spawn pedestal (**CT-9**, extended to forbid `Lava | Ember` near spawns), and expose wide non-Solid bottom channels (`y = 272..288`) so **Lava Tide Step 1** erupts visibly on its first rise (**CT-5**).

| Index | ID | Title | Theme | Gravity | Wind | Density | Spawns | Blob / PNG | Signature Terrain & Chain-Reaction Identity |
| :---: | :--- | :--- | :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| `0..=4` | *(existing)* | *Drowned Apothecary, Gallows Bridges, The Powder Mill, Crystal Conduit, Alchemist's Cistern* | *(various)* | *(various)* | *(various)* | 24–36% | 4 / 6 | *(unchanged)* | *Frozen — unchanged byte-for-byte* |
| `5` | `volcanic_forge` | **Volcanic Forge** | `CopperFoundry` | 100% | Calm | **30%** | **6** | 1142 B / 2231 B | Three Stone-and-Metal crucible basins holding molten **Lava** reservoirs beneath elevated **Water** quench tanks sealed by breakable **Dirt/Crystal quench-gates**, suspended over **Sand & Gunpowder** foundry floors, twin side quench chambers, and a deep open central Water quench sump (`y = 272..288` live Water for immediate Lava Tide steam/stone eruptions). Blasting a quench-gate pours Water onto Lava to forge brand-new Stone bridges + giant Steam clouds mid-match; cracking a crucible unleashes molten cascades into the Gunpowder beds below. |
| `6` | `frozen_reliquary` | **Frozen Reliquary** | `ObsidianReliquary` | **65% (Low-G)** | Gusty | **31%** | **6** | 1891 B / 2967 B | Dramatic **Ice** spires with riveted **Metal** lightning cores plunging into twin conductive **Water** lagoons, sweeping **Snow** drifts, and glowing **Crystal** arches & overhead chandelier suspended above sealed **Brimstone** vaults, molten **Lava** reliquary braziers, and a wide open central Water/ring-out abyss (`y = 272..288`). Fire/Lava melts entire Ice floors into flooding Water torrents that conduct Volta's lightning or quench flames, while blasts shatter Crystal walkways, drop overhead braziers, and avalanche Snowdrifts. |

#### Spec-Alignment Notes (`frozen_reliquary`)
- **Gravity (`65%` Low-G vs requested 85%):** `LevelMeta::gravity()` (`crates/content/src/level.rs`) and `GravityPreset` (`crates/sim/src/config.rs`) strictly permit only `{65, 100, 135}` (any other percentage fails `well_formed()` with `BadMetadata`, and both files are outside `Maps-Terrain-2` ownership). `frozen_reliquary` uses `65` (`GravityPreset::Low`), the closest legal low-gravity preset (matching `crystal_conduit`).
- **Permanent molten `Lava` braziers vs `Ember`:** In `content/materials.ron`, `Ember` carries `aux: Lifetime(90, 200, Ash)`, so static `Ember` cells decay to `Ash` within 200 ticks and violate the 0-idle-cell-change over 600 ticks invariant. Sealing permanent molten `Lava` (`aux: None`) inside Stone/Metal reliquary braziers with shatterable `Crystal` bottom lenses preserves 0 idle cell changes over 600 ticks while delivering the exact fiery-brazier-melts-ice-and-ignites-brimstone reaction chain.

### 2. Registry & Permanent Automated Tests (`crates/content/src/builtin.rs`, `crates/content/src/ugc_tests.rs`, `crates/content/tests/starter_maps.rs`)
- **`crates/content/src/builtin.rs`:** Appended `volcanic_forge` (index `5`) and `frozen_reliquary` (index `6`) to `LEVELS: [(&str, &[u8]); 7]`, leaving indices `0..=4` untouched. Automatically surfaces all 7 arenas in `select.lobby.map`, `?scene=<id>`, and the `artificers-cli` harness CLI without touching `crates/sim`, `crates/ui`, `crates/audio`, `crates/proto`, or `crates/relay`.
- **`crates/content/src/ugc_tests.rs` (`shipped_levels_decode_and_validate`):** Extended to assert all 7 bundled maps (`0..=6`) decode and pass `validate`, stay in exact order, carry 6 solid-footing spawns for `2..=6`, and deterministically round-trip `to_blob` / `blob_hash` / `to_png`.
- **`crates/content/tests/starter_maps.rs`:**
  - Added `volcanic_forge()` and `frozen_reliquary()` procedural generators matching the committed PNGs byte-for-byte.
  - Extended `maps()`, `maps_are_mirror_fair`, `maps_are_stable_for_ten_seconds` (now tracking `LAVA` and `SNOW` in addition to existing materials, and strictly asserting `changed_over_600 == 0` for all 5 terrain-churn arenas `2..=6`), `duels_have_a_turn_one_shot` (`volcanic_forge`: `Some((0, 0, 142, 40))`, `frozen_reliquary`: `Some((0, 1, 24, 100))`), and `terrain_arenas_meet_playability_and_ct_invariants` (extended **CT-9** to also forbid `LAVA | EMBER` near spawns across `2..=6`, plus **CT-5** Lava Tide bottom openings and 6-seat FFA grounded spawn settle stability).
  - Existing tests `a3_spells::ember_dart_never_burns_its_caster_on_the_starter_maps` and `a2_scenarios::starter_maps_spawn_artificers_on_their_feet` automatically run against all 7 bundled maps and pass cleanly.

---

## Verification

Recorded on pinned flake toolchain **`rustc 1.97.1 (8bab26f4f 2026-07-14)`** (`SIM_VERSION 14`, unchanged):

1. **Local Content & Formatting Checks:**
   - `cargo nextest run -p content --test starter_maps`: **7/7 passed** (`changed total: 0` over 600 ticks across all 7 maps)
   - `cargo nextest run -p content` + `cargo fmt --all --check`: **PASS**
2. **Full CI Gate (`scripts/ci.sh`):** **`=== ci: all green`**
   - `cargo fmt --all --check`, `scripts/check-deps.sh`, `scripts/check-wasm-bindgen.sh`: PASS
   - `cargo clippy --workspace --all-targets -- -D warnings`, `harness/net --all-features`, and `net --target wasm32-unknown-unknown`: PASS
   - Headless crates nextest: **511/511 passed** (2 skipped) · Doctests: PASS · `net --features wss`: **40/40 passed** (1 skipped) · `harness --features online` (`join_e2e`): **3/3 passed**
   - Native client suite (`cargo nextest run -p client`): **91/91 passed** (including `quick_duel_vs_easy_bot_on_each_map_reaches_a_result_and_rematches` across all 7 bundled arenas)
   - WASM client build (`trunk build`): PASS
   - Two-tab WebRTC P2P fallback (`scripts/p2p-proof.sh`): `p2p-proof: all green` (20 turns, trail `7ec283b344f86505`, 0 console errors)
   - **INV-2 native vs `wasm32-wasip1` (`wasmtime`)** + **all 3 golden replays byte-for-byte unchanged:**
     - `seed 1`: 20 samples identical (`1200 be055f0705d3ac09`)
     - `seed 7`: 20 samples identical (`1200 8fc2e7991e164ca0`)
     - `seed 42`: 20 samples identical (`1200 a6d3bf1ed45dd405`)
     - `tests/replays/ignis_v_volta_apothecary.json`: 90 samples identical (`5400 0a8e5d507cf91d9d`)
     - `tests/replays/vial_v_ignis_gallows.json`: 81 samples identical (`4860 24dbe5f1882ae3de`)
     - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: 100 samples identical (`6000 0339998e0afa4a56`)
3. **10-Match Tactical Bot Soak (`artificers-cli run --p1 bot:tactical --p2 bot:tactical`, 5 seeds × 2 new arenas, rotating `Ignis`/`Volta`/`Vial`):** **10/10 decisive completions, 0 panics, 0 softlocks, 0 stuck Artificers**
   - `volcanic_forge` (5/5): seed 1 (`Ignis,Volta`) Team A wins T28; seed 2 (`Volta,Vial`) Team B wins T20; seed 3 (`Vial,Ignis`) Team A wins T8; seed 4 (`Ignis,Vial`) Team B wins T12; seed 5 (`Volta,Ignis`) Team B wins T7 (including a 138-explosion Lava-into-Gunpowder chain detonation)
   - `frozen_reliquary` (5/5): seed 1 (`Ignis,Volta`) Team A wins T9; seed 2 (`Volta,Vial`) Team B wins T6; seed 3 (`Vial,Ignis`) Team B wins T3; seed 4 (`Ignis,Vial`) Team A wins T5; seed 5 (`Volta,Ignis`) Team B wins T5 (including Brimstone vault & molten brazier chain reactions)
4. **Desktop Browser UI Walk (`node scripts/ui-walk.mjs`, `1280×720`):**
   - All 7 suites (`A`–`F` + `real/suite_f_real_match.json`) + `Music-1 / Audio-Polish` + `Keys-1`: **PASS**
   - `UI-2` coverage: **393/393 visible (100%)**, **288/288 activated (100%)** (29 exempt)
   - `UI-8` layout findings: **0** · `UI-10` console errors: **0**
5. **Mobile Browser UI Walk (`node scripts/ui-walk.mjs --mobile tests/ui/mobile/suite_g_phone_play.json`, `844×390`):**
   - `Suite G` (455 steps) + `Music-1` + `Mobile DOM & Multi-Touch Real Checks`: **PASS**
   - `UI-2` coverage: **272/272 visible (100%)**, **174/174 activated (100%)** (19 exempt)
   - `UI-8` layout findings: **0** · `UI-10` console errors: **0**
6. **Chromium Visual Inspection (Lobby & Turn-1 Match HUD for both new arenas, `1280×720`):**
   - Verified `Volcanic Forge` and `Frozen Reliquary` appear selectable in `select.lobby.map` with crisp Lobby layout and zero overflow/clipping.
   - Verified `Volcanic Forge` Turn 1 renders vibrant emissive glow on all 3 molten Lava crucibles, shimmering violet Crystal quench-gates, animated Water ripples in all 3 overhead quench tanks and central sump, crisp Sand & Gunpowder foundry floor beds, and cleanly grounded Artificers with zero leaked liquids or HUD clipping.
   - Verified `Frozen Reliquary` Turn 1 renders obsidian-reliquary gothic atmosphere with falling mist, glowing Crystal arches and chandelier, frosty Ice spires with riveted Metal lightning cores plunging into twin Water lagoons, sweeping Snowdrifts over glowing Brimstone vaults and molten Lava braziers, open central ring-out abyss, and cleanly grounded Artificers with crisp HUD.

---

## Maps-Terrain-3 & SIM 16 Post-Merge Re-Gate (`main` `0d1d065`)

**Branch:** `maps-terrain3` (merged `main` `0d1d065`, including `Maps-Terrain-1`, `License-Audit-1`, and `SIM_VERSION 16` / `Terrain-Flux`)  
**Scope:** Appends 3 additional `512×288` reactive terrain-churn bundled arenas at indices `7..=9` (`acid_catacombs`, `skyforge_aqueducts`, `obsidian_spire`), bringing the shipped registry in `crates/content/src/builtin.rs` to **10 bundled arenas (`0..=9`)** without touching `Cargo.*`, `flake.*`, `crates/sim`, `crates/proto`, `crates/relay`, or `crates/ui`.

| Index | ID | Title | Theme | Gravity | Wind | Density | Spawns | Blob / PNG |
| :---: | :--- | :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| `7` | `acid_catacombs` | **Acid Catacombs** | `AlchemistsCrypt` | 100% | Calm | **29%** | **6** | 994 B / 2054 B |
| `8` | `skyforge_aqueducts` | **Skyforge Aqueducts** | `CopperFoundry` | 100% | Breezy | **26%** | **6** | 1516 B / 2591 B |
| `9` | `obsidian_spire` | **Obsidian Spire** | `ObsidianReliquary` | **65% (Low-G)** | Gusty | **30%** | **6** | 1339 B / 2345 B |

### SIM 16 Alignment Adjustment (`obsidian_spire`)
- Under `SIM_VERSION 16`, `Ignis`'s spell slot 1 changed from bouncy `Oil Pitcher` to `Slag Bastion`, causing `obsidian_spire`'s Turn-1 duel shot to clip the Upper Chasm `BouncyShroom` deflector pad (`y = 104..116`, landing 24 px short).
- Raised the mirrored Upper Chasm deflector pad by 12 px (`y = 92..104`, keeping clean clearance below Lantern 1) and regenerated `content/levels/obsidian_spire.png` (2345 B). All 10 maps now clear `duels_have_a_turn_one_shot` (`obsidian_spire`: `Some((12, 1, 144, 100))`, <= 16 px) with **0 idle cell changes over 600 ticks**, mirror fairness, **CT-5** Lava Tide bottom openings, and **CT-9** spawn hazard clearance.

### Post-Merge Verification (`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `SIM_VERSION 16`)
1. **`cargo nextest run --locked -p content`:** **201/201 passed** (2 slow, 1 skipped), including:
   - `starter_maps`: **7/7 passed** (all 10 maps `0..=9`, `changed total: 0` over 600 ticks)
   - `ugc_tests::shipped_levels_decode_and_validate`: **PASS** (all 10 maps decode, validate, and round-trip deterministically)
2. **`scripts/license-audit.sh --check`:** **`license-audit: ALL CHECKS PASSED`**
   - `crates ok (643/643 Cargo.lock crates: 641 permissive, 2 permissive-OR-copyleft, 0 missing, 0 forbidden)`
   - `assets ok (2 repo fonts + 1 embedded Bevy FiraMono, 19 music tracks)` · `THIRD_PARTY_NOTICES.md ok (0 drift)`
   - `hygiene ok (0 local paths, 0 unexpected PNGs, 0 private IPs, 0 runtime stale domains)`
3. **Headless CI Gate (`CI_HEADLESS=1 CI_JOBS=3 ARTIFICERS_NO_AUDIO=1 nix develop .#headless -c scripts/ci.sh`):** **`=== ci: all green`**
   - `cargo fmt --all --check`, `scripts/check-deps.sh` (`ok (10 crates)`), `scripts/license-audit.sh --check`: PASS
   - `clippy -D warnings` (headless crates, `harness`/`net --all-features`, `net --target wasm32-unknown-unknown`): PASS
   - Headless crates nextest: **604/604 passed** (7 slow, 6 skipped) · Doctests: PASS · `net --features wss`: **40/40 passed** (1 skipped) · `harness --features online` (`join_e2e`): **3/3 passed**
   - **INV-2 native vs `wasm32-wasip1` (`wasmtime`):** all 3 seeds (`1`, `7`, `42`) + all 3 golden replays (`ignis_v_volta_apothecary` 75 samples `4500 ccafd14325e132f0`, `vial_v_ignis_gallows` 54 samples `3240 4e1ed84e6e363ab7`, `volta_v_vial_v_ignis_apothecary` 100 samples `6000 c11cb762f08b1b70`) identical.
