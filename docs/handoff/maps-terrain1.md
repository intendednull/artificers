# Maps-Terrain-1 Handoff — 3 Terrain-First Reactive Bundled Arenas

**Branch:** `maps-terrain1` (branched off `main` `a7a526d`)  
**Track Scope:** 3 brand-new `512×288` terrain-manipulation arenas appended after the frozen starter arenas (`The Drowned Apothecary` [index 0] and `Gallows Bridges` [index 1]) so existing golden replays (`SIM_VERSION 14`) and UI suites A–G never shift.

---

## Summary of Changes

### 1. Three New Reactive Bundled Arenas (`content/levels/`, `crates/content/tests/starter_maps.rs`)
All three arenas are mirror-symmetric (`x < 256` mirrored to `256..512`), ship **6 mirror-fair solid-footing spawns** (3 left/right pairs on non-flammable `Stone`/`Dirt` pedestals), pass every `LevelData::validate` check cleanly, settle with **0 changed cells over 600 idle ticks**, guarantee a **0-px Turn-1 duel shot**, keep volatile/corrosive hazards safely separated from every spawn pedestal (**CT-9**), and expose wide non-Solid bottom channels (`y = 272..288`) so **Lava Tide Step 1** erupts visibly on its first rise (**CT-5**).

| Index | ID | Title | Theme | Gravity | Wind | Density | Spawns | Blob / PNG | Signature Terrain & Chain-Reaction Identity |
| :---: | :--- | :--- | :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| `0` | `drowned_apothecary` | The Drowned Apothecary | `DrownedApothecary` | 100% | Calm | 24% | 4 | 745 B / 1689 B | *Frozen — unchanged byte-for-byte* |
| `1` | `gallows_bridges` | Gallows Bridges | `GallowsBridges` | 100% | Gusty | 36% | 4 | 1665 B / 2686 B | *Frozen — unchanged byte-for-byte* |
| `2` | `powder_mill` | **The Powder Mill** | `CopperFoundry` | 100% | Gusty | **29%** | **6** | 1673 B / 2550 B | Multi-tier salvaged-timber viaducts & dirt-capped quarry piers suspending Gunpowder silos and Crystal-windowed Oil vats over a deep central Oil-on-Water quench canal (thin 4 px Bedrock floor leaves `y = 272..284` live Water for immediate Lava Tide steam/stone eruptions). |
| `3` | `crystal_conduit` | **Crystal Conduit** | `ObsidianReliquary` | **65% (Low-G)** | Calm | **26%** | **6** | 1283 B / 2404 B | Shatterable Crystal chasm bridges, riveted Metal conductor towers plunging into conductive Water cooling basins, meltable Ice flood dams, and overhead angled Crystal prism mirrors framing a wide open Low-G chasm. |
| `4` | `alchemists_cistern` | **Alchemist's Cistern** | `DrownedApothecary` | 100% | Calm | **27%** | **6** | 889 B / 2004 B | Vaulted subterranean catacombs housing Crystal-lined Acid cisterns (inert until shattered) perched over corrodible Dirt/Wood walkways, pre-settled Sand dunes, dry Brimstone pockets, stacked ArcaneFlux-over-Slime central detonation vault, and teal-magenta BouncyShroom bounce-chutes over open Lava-Tide drains. |

### 2. Registry & Permanent Automated Tests (`crates/content/src/builtin.rs`, `crates/content/src/ugc_tests.rs`, `crates/content/tests/starter_maps.rs`)
- **`crates/content/src/builtin.rs`:** Appended `powder_mill`, `crystal_conduit`, and `alchemists_cistern` to `LEVELS` at indices `2`, `3`, and `4`, leaving indices `0` and `1` frozen. Automatically surfaces all 5 arenas in `select.lobby.map`, `?scene=<id>`, and the `artificers-cli` harness CLI without touching `crates/sim`, `crates/ui`, `crates/audio`, `crates/proto`, or `crates/relay`.
- **`crates/content/src/ugc_tests.rs` (`shipped_levels_decode_and_validate`):** Verifies all 5 bundled maps decode and pass `validate`, indices `0..=4` stay in exact order, indices `2..=4` each carry 6 solid-footing spawns, and `to_blob` / `blob_hash` / `to_png` round-trips are 100% deterministic.
- **`crates/content/tests/starter_maps.rs`:**
  - Extended `shipped_maps_match_their_generator`, `maps_are_mirror_fair`, `maps_are_stable_for_ten_seconds` (expanded to check `Ice`, `BouncyShroom`, `Slime`, `ArcaneFlux`, `Sand`, `Gunpowder`, `Brimstone`), and `duels_have_a_turn_one_shot` across all 5 bundled maps.
  - Added permanent test `terrain_arenas_meet_playability_and_ct_invariants` verifying `validate(&tables)`, `spawns.len() == 6`, `25..=55%` density, **CT-5** Lava Tide step-1 bottom openings (`>= 2000` non-Solid cells in `y = 272..288`), **CT-9** hazard clearance around all 6 spawns, and 6-seat FFA grounded spawn settle stability (0 damage, 0 `Landed` events).
  - Existing tests `a3_spells::ember_dart_never_burns_its_caster_on_the_starter_maps` and `a2_scenarios::starter_maps_spawn_artificers_on_their_feet` automatically run against all 5 bundled maps and pass cleanly.

---

## Verification

Recorded on pinned flake toolchain **`rustc 1.97.1 (8bab26f4f 2026-07-14)`** (`SIM_VERSION 14`, unchanged):

1. **Full CI Gate (`scripts/ci.sh`):** `=== ci: all green`
   - `cargo fmt --all --check`, `scripts/check-deps.sh`, `scripts/check-wasm-bindgen.sh`: PASS
   - `cargo clippy --workspace --all-targets -- -D warnings` + `net` on `wasm32-unknown-unknown`: PASS
   - Headless crates + doctests + `net --features wss` + `harness --features online` (`join_e2e`): PASS
   - Native client suite (`cargo nextest run -p client`): **91/91 passed** (including `quick_duel_vs_easy_bot_on_each_map_reaches_a_result_and_rematches` across all 5 bundled arenas)
   - WASM client build (`trunk build`): PASS
   - Two-tab WebRTC P2P fallback (`scripts/p2p-proof.sh`): `p2p-proof: all green`
   - **INV-2 native vs `wasm32-wasip1` (`wasmtime`)** + **all 3 golden replays unchanged:**
     - `seed 1`: 20 samples identical (`1200 be055f0705d3ac09`)
     - `seed 7`: 20 samples identical (`1200 8fc2e7991e164ca0`)
     - `seed 42`: 20 samples identical (`1200 a6d3bf1ed45dd405`)
     - `tests/replays/ignis_v_volta_apothecary.json`: 90 samples identical (`5400 0a8e5d507cf91d9d`)
     - `tests/replays/vial_v_ignis_gallows.json`: 81 samples identical (`4860 24dbe5f1882ae3de`)
     - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: 100 samples identical (`6000 0339998e0afa4a56`)
2. **15-Match Tactical Bot Soak (`artificers-cli run --p1 bot:tactical --p2 bot:tactical`, 5 seeds × 3 new arenas, rotating `Ignis`/`Volta`/`Vial`):** **15/15 decisive completions, 0 panics, 0 softlocks, 0 stuck Artificers**
   - `powder_mill` (5/5): Team A wins (14t, 11t, 7t), Team B wins (15t, 3t)
   - `crystal_conduit` (5/5): Team A wins (15t), Team B wins (5t, 3t, 2t, 3t)
   - `alchemists_cistern` (5/5): Team A wins (20t, 23t), Team B wins (11t, 6t, 8t)
3. **Desktop Browser UI Walk (`node scripts/ui-walk.mjs`, `1280×720`):**
   - All 7 suites (`A`–`F` + `real/suite_f_real_match.json`) + `Music-1 / Audio-Polish` + `Keys-1` PASS
   - `UI-2` coverage: **393/393 visible (100%)**, **288/288 activated (100%)**
   - `UI-8` layout findings: **0** · `UI-10` console errors: **0**
4. **Mobile Browser UI Walk (`node scripts/ui-walk.mjs --mobile`, `844×390`):**
   - `Suite G` (455 steps) + `Music-1` + `Mobile DOM & Multi-Touch Real Checks` PASS
   - `UI-2` coverage: **272/272 visible (100%)**, **174/174 activated (100%)**
   - `UI-8` layout findings: **0** · `UI-10` console errors: **0**
5. **Chromium Visual Inspection (Lobby & Turn-1 Match HUD for all 3 new arenas, `1280×720`):**
   - Verified `The Powder Mill`, `Crystal Conduit`, and `Alchemist's Cistern` selectable in `select.lobby.map` and rendered cleanly on Turn 1 with full terrain lighting, emissive glow, material textures, crisp Artificer silhouettes, and active Turn-1 terrain/elemental destruction (no embedded spawns, no clipped HUD, no leaked liquids).
