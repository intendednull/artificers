# Handoff: TF-Sim-v15 — Generated Volume Overdrive, All 4 Terrain-Churn Starters & `main` Merge

Branch: `tf-sim-v15` (branched off `tf2-sim` `6107707`, merged `main` `b412208` incl. `Juice-2` `3c82504`, `Q5-1-client`, `hub-spec.md`, and `Docs-Align`).  
Versions:
- `SIM_VERSION`: **`15`** (single unified Terrain-Flux bump on top of `main`'s `SIM 14`)
- `PROTO_VERSION`: **`5`** (`Act::CastStroke` appended last in `Act`)
- `OBS_VERSION`: **`4`** (`SpellObs::paint: Option<PaintObs>` alongside `brief_elided`)

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

## Outcome

**Done and verified green.** All `TF-Sim-v15` deliverables — clean `main` merge, Neon's locked **"Generated Volume Is a BIG Dial"** overdrive across existing element-spawning and Terrain-Flux runes, all 4 default Terrain-Churn 5+2 starter spellbooks (`Ignis`, `Volta`, `Vial`, `Geoclast`), `docs/creative-design.md` Core Identity & Generated Volume design pillars, re-recorded golden replays, `--release` perf gates, 100-match 4-book soak, and INV-2 native vs `wasm32-wasip1` (`wasmtime`) cross-target determinism — are implemented, deterministic, integer-only, and verified green.

Zero edits were made to `Cargo.toml`, `Cargo.lock`, `crates/audio/**`, `crates/ui/**`, `crates/client/**`, `crates/relay/**`, `crates/net/**`, `crates/proto/src/party.rs`, `web/**`, or `tests/ui/**`.

### Verification Gates

All builds, tests, release benchmarks, 100-match soak, replay recording, and INV-2 checks ran inside `nix develop .#headless` on an isolated Fly Sprite (torn down and confirmed gone via `fly-dispatch compute ls --json` before handoff).

| Gate | Command | Result |
| :--- | :--- | :--- |
| Formatting | `cargo fmt --all --check` | **pass** |
| Crate deps | `scripts/check-deps.sh` | **pass** (`check-deps: ok (10 crates)`) |
| Clippy | `cargo clippy -p sim -p content -p proto -p agent -p harness --all-targets -- -D warnings` | **pass** (0 warnings) |
| Unit & integration tests | `cargo nextest run -p sim -p content -p proto -p agent -p harness` | **354/354 passed** (`1` skipped = ignored `c4_100_match_bot_soak`); includes `tf2_paint_and_geoclast` (9/9, incl. `tf15_thick_trail_blobs_and_overdrive_caps`) and `tf2_geoclast_bot` (2/2) |
| Perf gate 1 (`--release`) | `cargo test --release -p content --test tf2_paint_and_geoclast tf2_perf_gate_sand_world_brush_l_map -- --nocapture` | **pass** — `cataclysm world_brush[Sand]` (`r=16`, `560 px` ink) on `1024×576` L map (`19,277` live sand cells, `140` ticks): **mean `2.109 ms`**, **p99 `3.069 ms`**, **max `3.347 ms`** (`< 6 ms` budget, incl. full-grid INV-4/5/6/8 checks every tick) |
| Perf gate 2 (`--release`) | `cargo test --release -p content --test juice2_overdrive worst_case_64x64_gunpowder_block_tick_budget_under_cataclysm -- --nocapture` | **pass** — `64×64` Gunpowder cataclysm (`1,575` explosions, `max_queue = 1,380`, `99` ticks to drain): **mean `0.356 ms`**, **p95 `0.441 ms`**, **p99 `0.611 ms`**, **max `0.611 ms`** |
| Perf gate 3 (`--release`) | `cargo run --release -p harness --bin artificers-cli -- bench --scene flood` | **pass** — `600` ticks (`Flood`, seed `1`): **mean `2.685 ms`**, **p50 `2.098 ms`**, **p95 `5.166 ms`**, **p99 `5.785 ms`**, **max `6.521 ms`** (`6.2×` real-time at mean) |
| 100-match 4-book soak (`--release`) | `cargo test --release -p harness --test c4_soak -- --ignored --nocapture` | **100/100 passed** (`133.0 s` wall, `156,210` ticks, **0 panics, 0 softlocks, 0 INV-1/4/5/6/7/8 violations**) |
| Golden replays | `cargo run -p harness --bin artificers-cli -- replay record-corpus tests/replays && cargo run -p harness --bin artificers-cli -- replay verify tests/replays/*.json` | **3/3 pass** (`SIM_VERSION = 15`, `PROTO_VERSION = 5`; `75 / 54 / 100` samples) |
| INV-2 (`native` vs `wasm32-wasip1`) | `artificers-cli hash-trail` (seeds 1/7/42), `artificers-cli replay trail` (3/3), `tf2_paint_and_geoclast::inv2_tf2_geoclast_multistroke_combo_hash_trail` | **100% bit-identical** across all seeds, all 3 replays, and all 10/10 Geoclast multi-stroke combo samples + mid-stroke INV-3 snapshot round-trip |

## Summary of Changes

### 1. Clean `main` Merge (`b412208`) into `tf-sim-v15`
- Merged `main` (`b412208`, including `SIM 14` `Juice-2` `3c82504`, `Q5-1-client`, `hub-spec.md`, `Docs-Align`) into `tf-sim-v15` while keeping `SIM_VERSION = 15`, `PROTO_VERSION = 5`, and `OBS_VERSION = 4`.
- Preserved `Juice-2` `3c82504` agent/harness fixes alongside `TF-2-sim` `Act::CastStroke` and `Geoclast` bot logic.
- Updated `crates/proto/src/replay_player.rs` test fixture for `shatter` / `ModuleStats::default()`.

### 2. Neon's Locked "Generated Volume Is a BIG Dial" Overdrive
- **Sim mechanics & caps (`crates/sim/src/sim/spell.rs`, `crates/sim/src/sim/swift.rs`):**
  - Thick trail droplet blobs every 2 ticks (`TRAIL_CADENCE = 2`, `TRAIL_MAX = 48`): `material_trail` (`trail_radius = 1`, 5-cell disc `d² ≤ 1`) and `brimstone_wake` (`ultimate_only`, `trail_radius = 2`, 13-cell disc `d² ≤ 4`), with per-cell `clear_of_owner` grace protection (`TRAIL_GRACE_PX = 14`).
  - Overdrive caps: `BOULDER_RADIUS_CAP = 36`, `RELEASE_RADIUS = 28` (supports 640-cell `alchemical_deluge`), `TRANSMUTE_RADIUS_DEFAULT = 28`, `TRANSMUTE_RADIUS_CAP = 42` (`petrify_wave`), `TRANSMUTE_ULT_RADIUS_CAP = 40` (`transmute_orb`).
  - Fixed `ignite_cell` / `spark_burst` to treat `info(m).explosive` cells as ignitable directly so `spark_bolt` buried inside thick `r = 6` painted Gunpowder or `r = 24` Gunpowder boulders reliably triggers `Fire` detonation even without adjacent `Air`.
  - Swift utilities: `BRIDGE_THICK = 7` (`56×7` `bridge_wood` / `bridge_ice`); `cleanse()` deposits full `90` Water cells via `Sim::release`.
- **Module & utility data (`content/modules.ron`, `content/utilities.ron`, `content/blasts.ron`):**
  - Element-spawning & multicast overdrive: `flask` `115 → 220`, `material_brush` `130 → 260`, `alchemical_deluge` `360 → 640`, `transmute_orb` range `20 → 28`, `triple_cast` `CellsPct 60 → 75`, `twin_fork` `75 → 85`, `starburst_ring` `70 → 80`, `cluster_nova` `85 → 90`.
  - Terrain-Flux runes `38..=53`: `runic_bridge` `96×8 → 120×10`, `earth_pillar` `18×76 → 22×92` (`impulse 7.5 → 8.5`), `boulder_drop` `r 18 → 24` (added `Brimstone` & `BouncyShroom`), `worldforge_monolith` `34×150 → 40×176` (`impulse 11.0 → 12.0`, added `Gunpowder` & `Brimstone`), `acid_geyser` `240 → 420`, `bastion_dome` `r 34/9 → 38/11`, `petrify_wave` `r 24 → 30`, `runic_painter` `reach 150 → 180, ink 160 → 220, width 5 → 6` (added `Brimstone` & `Slime`; still NO `Metal`), `world_brush` `reach 340 → 380, ink 440 → 560, width 11 → 13` (added `Brimstone`, `Oil`, `HexOoze`).
  - Swift utilities (`content/utilities.ron`): `bridge_wood` & `bridge_ice` `38×5 → 56×7`, `cleanse_splash` `30 → 90` Water cells.
  - **Blast halo note (`content/blasts.ron`):** `main`'s `Juice-2` (`8af3c94`) already upgraded `bomb` and `meteor` `halo_spawn` from `(Ember, 6)` to `(Ember, 3)` (`1-in-3`, denser than `(Ember, 4)`), so `(Ember, 3)` was preserved.

### 3. All 4 Terrain-Churn Default Starter Spellbooks (`content/spellbooks/*.ron`)
Per-book changelog (what changed and why):
- **`Ignis`** (`default: true`, Swift `gust_wave`): Replaced older single-element lob/mine slots with `Slag Bastion` (`bastion_dome[Stone]`), `Brimstone Boulder` (`boulder_drop[Brimstone] + timed_fuse + spark_bolt` — swapped from `Gunpowder` after initial soak caught 26/26 Turn-1 Gunpowder boulder map-wipes while keeping `boulder_drop[Gunpowder]` unlocked for Spellcraft and `Volcanic Monolith` U2 as the Turn-1-locked Gunpowder mega-nuke), `Magma Lance` (`knockback_surge + carving_lance`), and `Volcanic Monolith` (`worldforge_monolith[Gunpowder]`) so Ignis builds, carves, and ignites massive terrain chains across every slot.
- **`Volta`** (Swift `blink_step`): Replaced passive bolt/mine fillers with `Cryo Bridge` (`cryo + runic_bridge[Crystal]`), `Storm Pillar` (`earth_pillar[Ice]`), `Thunder Cleaver` (`fault_cleaver + on_impact + lightning_arc`), and `Stormbreaker Beam` (`obliteration_beam + cluster_nova + lightning_arc`) so Volta bridges, launches, cleaves, and floods arenas with conductive Storm terrain.
- **`Vial`** (Swift `cleanse_splash`): Replaced low-churn filler with `Spore Dome` (`bastion_dome[BouncyShroom]`), `Acid Geyser` (`acid_geyser[Acid]`), `Shroom Trampoline` (`knockback_surge + boulder_drop[BouncyShroom]`), `Mole Acid` (`burrow_mole + lobbed_bomb + flask[Acid]`), and `Alchemical Singularity` (`singularity_collapse + alchemical_deluge[HexOoze]`) to pair elastic bounce-pad creation with corrosive tunneling and massive gas/ooze floods.
- **`Geoclast`** (Swift `vine_grapple`): Upgraded S3 to `Avalanche Drop` (`heavy_mortar + boulder_drop[Sand]`, `r=36` cascading landslide) and switched Swift to `vine_grapple` alongside `Runic Painter`, `Bastion Dome`, `Mole Shatter`, `Forge Lance`, `Worldforge Citadel`, and `Tectonic Obliteration` for maximum vertical mobility and live terrain sculpting.

### 4. Design Pillars & Agent/Harness Updates
- **`docs/creative-design.md`:** Added **Core Identity** (*"Artificers is first and foremost a terrain-manipulation game, and its chain reactions emerge from that manipulation. Direct damage is secondary."*), **"Generated Volume Is a BIG Dial"** to the standing Design Pillars, the operator's **Starter Maintenance Habit** beside §3.4, and updated §3.4 to all 4 Terrain-Churn 5+2 starter spellbooks (including `Brimstone Boulder`).
- **`crates/agent/src/{action,bot}.rs`:** Aligned `StepJson::CastStroke` field `slot` (with `#[serde(alias = "wand")]`), threaded `max_slots` through `tactical_offensive_paint` and `tactical_paint_or_defense`, and added `tactical_drill_escape` so Tactical bots boxed inside an enemy `Bastion Dome` carve a safe exit/skylight with a ready `Drill` spell instead of pacing without casting.
- **`crates/harness/tests/c4_soak.rs`:** Added per-book win-rate and terrain create/remove cast telemetry and assertions across all 4 starter books (`Ignis`, `Volta`, `Vial`, `Geoclast`).

## 100-Match 4-Book Bot Soak Telemetry (`--release`)

- **Matches:** `100/100` passed (`133.0 s` wall, `156,210` ticks, **0 panics, 0 softlocks, 0 INV-1/4/5/6/7/8 violations**)
- **Maps:** `drowned_apothecary` (50): wins `[36, 14]`, draws `0`, mean turns `3.60`; `gallows_bridges` (50): wins `[35, 15]`, draws `0`, mean turns `5.02`
- **Turns & chaos:** min `1`, p50 `2`, mean `4.31`, max `31`; `9,138` total explosions (`91` multi-explosion turns, max `285` explosions in 1 turn, max single-turn blast dmg `225`), `50` full-HP one-turn KOs (`50` instant-kill kegs), `61` high chain-blast turns

| Book | Played | Wins | Win Rate | Draws | Total Casts | Terrain Create Casts | Terrain Remove Casts | Slot Cast Breakdown `[S1, S2, S3, S4, S5, U1, U2]` |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| **Ignis** | 26 | 24 | 92.3% | 0 | 33 | 29 | 32 | `[1, 0, 26, 2, 1, 2, 1]` |
| **Volta** | 60 | 23 | 38.3% | 0 | 127 | 21 | 52 | `[0, 12, 46, 21, 8, 9, 31]` |
| **Vial** | 58 | 35 | 60.3% | 0 | 71 | 17 | 15 | `[8, 3, 8, 40, 7, 1, 4]` |
| **Geoclast** | 56 | 18 | 32.1% | 0 | 144 | 56 | 88 | `[21, 11, 13, 36, 22, 11, 30]` |

> **Soak result:** Swapping `Ignis` S3 from `Gunpowder` (`Powder Meteor`) to `Brimstone` (`Brimstone Boulder`) eliminated the 100% Turn-1 single-slot wipe: median match length rose from `1` to `2` turns, max single-turn explosions dropped from `812` to `285`, `Ignis` now casts 6 distinct slots (`S1, S3, S4, S5, U1, U2`) including both Ultimates, and all 4 books actively exercise both terrain creation and terrain removal with zero crashes or softlocks.

## INV-2 Cross-Target Hashes (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

All native vs `wasm32-wasip1` (`wasmtime`) trails are **100% bit-identical**:

- `artificers-cli hash-trail --ticks 1200 --every 60`:
  - `seed 1`: `1200 241a0ce6d457402c` (20/20 samples)
  - `seed 7`: `1200 478ed4a140e03142` (20/20 samples)
  - `seed 42`: `1200 c01f7d89e7f92f8d` (20/20 samples)
- Re-recorded golden corpus (`SIM_VERSION = 15`, `PROTO_VERSION = 5`):
  - `tests/replays/ignis_v_volta_apothecary.json`: `4500 ccafd14325e132f0` (75/75 samples)
  - `tests/replays/vial_v_ignis_gallows.json`: `3240 4e1ed84e6e363ab7` (54/54 samples)
  - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: `6000 c11cb762f08b1b70` (100/100 samples)
- `tf2_paint_and_geoclast::inv2_tf2_geoclast_multistroke_combo_hash_trail` (10/10 samples + mid-stroke INV-3 snapshot round-trip):
  - `tick=30`: `3166f94e3aae95cf`
  - `tick=60`: `1ebd6a73752a19ba`
  - `tick=90`: `2159941e0c4731ff`
  - `tick=120`: `048774a49bf0a9fc`
  - `tick=150`: `b149a83f373c578a`
  - `tick=180`: `5f9924c3de3b84ef`
  - `tick=210`: `6158c566268e94f9`
  - `tick=240`: `00ae655d1f76d1c9`
  - `tick=270` / `final`: `98ec49daf032401b`
