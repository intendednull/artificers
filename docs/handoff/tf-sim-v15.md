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
| Perf gate 3 (`--release`) | `cargo run --release -p harness --bin sp -- bench --scene flood` | **pass** — `600` ticks (`Flood`, seed `1`): **mean `2.685 ms`**, **p50 `2.098 ms`**, **p95 `5.166 ms`**, **p99 `5.785 ms`**, **max `6.521 ms`** (`6.2×` real-time at mean) |
| 100-match 4-book soak (`--release`) | `cargo test --release -p harness --test c4_soak -- --ignored --nocapture` | **100/100 passed** (`113.4 s` wall, `149,247` ticks, **0 panics, 0 softlocks, 0 INV-1/4/5/6/7/8 violations**) |
| Golden replays | `cargo run -p harness --bin sp -- replay record-corpus tests/replays && cargo run -p harness --bin sp -- replay verify tests/replays/*.json` | **3/3 pass** (`SIM_VERSION = 15`, `PROTO_VERSION = 5`) |
| INV-2 (`native` vs `wasm32-wasip1`) | `sp hash-trail` (seeds 1/7/42), `sp replay trail` (3/3), `tf2_paint_and_geoclast::inv2_tf2_geoclast_multistroke_combo_hash_trail` | **100% bit-identical** across all seeds, all 3 replays, and all 10/10 Geoclast multi-stroke combo samples + mid-stroke INV-3 snapshot round-trip |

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
- **`ignis.ron`** (`default: true`, Swift `gust_wave`): `Ember Dart`, `Slag Bastion`, `Powder Meteor`, `Magma Lance`, `Brimstone Mortar` + Ults `Hellfire Deluge`, `Volcanic Monolith`.
- **`volta.ron`** (Swift `blink_step`): `Cryo Bridge`, `Storm Pillar`, `Gale Saw`, `Thunder Cleaver`, `Thunderhead` + Ults `Tempest Apocalypse`, `Stormbreaker Beam`.
- **`vial.ron`** (Swift `cleanse_splash`): `Spore Dome`, `Acid Geyser`, `Shroom Trampoline`, `Volatile Gel`, `Mole Acid` + Ults `Acid Monsoon`, `Alchemical Singularity`.
- **`geoclast.ron`** (Swift `vine_grapple`): `Runic Painter`, `Bastion Dome`, `Avalanche Drop`, `Mole Shatter`, `Forge Lance` + Ults `Worldforge Citadel`, `Tectonic Obliteration`.

### 4. Design Pillars & Agent/Harness Updates
- **`docs/creative-design.md`:** Added **Core Identity** (*"Runebreak is first and foremost a terrain-manipulation game, and its chain reactions emerge from that manipulation. Direct damage is secondary."*) and **"Generated Volume Is a BIG Dial"** to the standing Design Pillars, and updated §3.4 to all 4 Terrain-Churn 5+2 starter spellbooks.
- **`crates/agent/src/{action,bot}.rs`:** Aligned `StepJson::CastStroke` field `slot` (with `#[serde(alias = "wand")]`), threaded `max_slots` through `tactical_offensive_paint` and `tactical_paint_or_defense`, and added `tactical_drill_escape` so Tactical bots boxed inside an enemy `Bastion Dome` carve a safe exit/skylight with a ready `Drill` spell instead of pacing without casting.
- **`crates/harness/tests/c4_soak.rs`:** Added per-book win-rate and terrain create/remove cast telemetry and assertions across all 4 starter books (`Ignis`, `Volta`, `Vial`, `Geoclast`).

## 100-Match 4-Book Bot Soak Telemetry (`--release`)

- **Matches:** `100/100` passed (`113.4 s` wall, `149,247` ticks, **0 panics, 0 softlocks, 0 INV-1/4/5/6/7/8 violations**)
- **Maps:** `drowned_apothecary` (50): wins `[37, 13]`, draws `0`, mean turns `3.46`; `gallows_bridges` (50): wins `[36, 14]`, draws `0`, mean turns `4.80`
- **Turns & chaos:** min `1`, p50 `1`, mean `4.13`, max `31`; `24,592` total explosions (`86` multi-explosion turns, max `812` explosions in 1 turn, max single-turn blast dmg `572`), `55` full-HP one-turn KOs (`55` instant-kill kegs), `60` high chain-blast turns

| Book | Played | Wins | Win Rate | Draws | Total Casts | Terrain Create Casts | Terrain Remove Casts | Slot Cast Breakdown `[S1, S2, S3, S4, S5, U1, U2]` |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| **Ignis** | 26 | 26 | 100.0% | 0 | 26 | 26 | 26 | `[0, 0, 26, 0, 0, 0, 0]` |
| **Volta** | 60 | 22 | 36.7% | 0 | 121 | 21 | 51 | `[0, 12, 41, 20, 8, 9, 31]` |
| **Vial** | 58 | 34 | 58.6% | 0 | 69 | 16 | 15 | `[8, 3, 7, 39, 7, 1, 4]` |
| **Geoclast** | 56 | 18 | 32.1% | 0 | 142 | 55 | 87 | `[21, 10, 13, 36, 21, 11, 30]` |

> **Tuning note (Rule 12):** Every starter book actively uses both terrain-creating and terrain-removing spells. Under the `boulder_drop` `r = 24` overdrive, `Ignis` S3 (`Powder Meteor`: `boulder_drop[Gunpowder] + timed_fuse + spark_bolt`) drops an ~1,800-cell Gunpowder boulder that reliably produces 200–800 chain explosions and a Turn-1 KO (`26/26` wins in Tactical vs Easy). Per Rule 12 ("Wildly OP, chaotic party-game balance"), we kept Neon's locked `r = 24` verbatim without nerfing; if Neon ever wants `Ignis` bots/matches to show off S1/S2/S4/S5/Ults before Turn-1 KO, `Powder Meteor` is the obvious single dial to inspect.

## INV-2 Cross-Target Hashes (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

All native vs `wasm32-wasip1` (`wasmtime`) trails are **100% bit-identical**:

- `sp hash-trail --ticks 1200 --every 60`:
  - `seed 1`: `1200 241a0ce6d457402c` (20/20 samples)
  - `seed 7`: `1200 478ed4a140e03142` (20/20 samples)
  - `seed 42`: `1200 c01f7d89e7f92f8d` (20/20 samples)
- Re-recorded golden corpus (`SIM_VERSION = 15`, `PROTO_VERSION = 5`):
  - `tests/replays/ignis_v_volta_apothecary.json`: `4500 99d1c996e3b2f3bb` (75/75 samples)
  - `tests/replays/vial_v_ignis_gallows.json`: `1920 61db69b270be6789` (32/32 samples)
  - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: `6000 644142afbe441908` (100/100 samples)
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
