# Handoff: TF-1 — Terrain-Flux Sim & Content (Unified Hole-Free Stamp Helper, Durability Tiers, Shatter Waves, Construct/Burrow/Beam & Runes `38..=51`)

Branch: `tf1-sim` (branched off `Juice-2` `8af3c94`, containing `SB-1` + `SB-4` + `SB-5` + `Juice-2`).  
`SIM_VERSION`: **14 → 15** (`PROTO_VERSION` unchanged — `TF-2` Paint/`Act::CastStroke` lands separately).  
Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

## Outcome

**Done and verified green.** Every `TF-1` requirement in `docs/handoff/terrain-flux-spec.md` is implemented, deterministic, integer-only, and verified across unit/integration tests, release perf gate, 100-match headless soak, golden replay corpus, and INV-2 native vs `wasm32-wasip1` (`wasmtime`).

### Verification Gates

| Gate | Command | Result |
| :--- | :--- | :--- |
| Formatting | `cargo fmt --check -p sim -p content` | **pass** |
| Clippy | `cargo clippy -j 2 -p sim -p content --all-targets -- -D warnings` | **pass** (0 warnings) |
| Workspace check | `cargo check -j 2 -p proto -p net -p agent -p harness` | **pass** (0 warnings) |
| Unit & integration tests | `cargo nextest run -j 2 -p sim -p content` | **203/203 passed** (`tf1_terrain_flux` 11/11, `juice2_overdrive` 6/6, `sb5_noita_runes` 11/11, `sb4_tier1` 7/7, `a3_spells` 34/34, `ca_fixtures` 20/20, `sb1_random_books` 10,000-book flood, etc.) |
| Perf gate (§7, `--release`) | `cargo test --release -j 2 -p content --test tf1_terrain_flux tf1_perf_gate_cataclysm_tectonic_quake_dense_l_map -- --nocapture` | **pass** — `r=88` on `1024×576` dense L map (`4,623` rubble cells over `140` ticks): **mean `1.641 ms`**, **p99 `3.655 ms`**, **max `5.115 ms`** (under 6 ms budget, including full-grid INV-4/5/6/8 assertions every tick) |
| 100-match soak | `cargo test -j 2 -p harness --test c4_soak -- --ignored --nocapture` | **100/100 passed** (`221,035` ticks, **0 panics, 0 softlocks, 0 INV-1/4/5/6/7/8 violations**, mean `5.70` turns, `7,957` explosions, `16` one-turn chain-keg KOs) |
| Golden replays | `artificers-cli replay record-corpus tests/replays && artificers-cli replay verify tests/replays/*.json` | **3/3 pass** (`SIM_VERSION = 15`) |
| INV-2 (`native` vs `wasm32-wasip1`) | `artificers-cli hash-trail` (seeds 1/7/42), `artificers-cli replay trail` (3/3), `tf1_terrain_flux::inv2_tf1_combo_match_hash_trail` | **100% bit-identical** across all seeds, all 3 replays, and all 10/10 TF-1 combo trail samples + INV-3 snapshot round-trip |

## Summary of Changes

### 1. Unified Hole-Free Stamp Helper (`crates/sim/src/sim/stamp.rs`)
- Exact integer bounding-box row scans over `StampShape::{Disc, HalfDisc, Ring, Corridor, Column, FaultColumn}` × `StampRule::{Fill, Erase, Shatter, Transmute}`.
- Corridor membership uses exact Q14 integer tests (`0 <= dot < len * Q14` and `|cross| <= width * Q14 / 2`), eliminating the 17% oblique-angle hole defect on both `Drill` and `swift` Painter's Bridge (verified with **0 holes across all 16 angles** in `hole_free_corridors_at_16_angles_zero_holes`).
- Unified INV-6 / `keep_out` guard (`Sim::solid_guarded`): Solid-phase `Fill` never writes inside any living Artificer's hitbox grown by `2 px` (or `keep_out` px = `18 px` for rival teams on `Metal`, preserving `2 px` for caster/teammates); `Transmute` applies the `2 px` INV-6 guard when solidifying non-solid cells without applying `keep_out` (§3.3).
- Added `StampKind` and `SimEvent::Stamp { kind, at, to, size, mat }` (§8), emitted once when each stamp begins.

### 2. Durability Tiers, Rubble & Graded Carving (`content/materials.ron`, `crates/sim/src/sim/ca.rs`, `crates/content/src/{schema,compile}.rs`)
- Data-driven `rubble: Option<Material>` validated as `Phase::Powder` at compile time (`Stone`/`Dirt`/`Metal` → `Sand`, `Ice`/`Crystal` → `Snow`, `Wood`/`BouncyShroom` → `Ash`); zero hardcoded material names in `sim`.
- Data-driven `keep_out: u8` on `MatProps` (`Metal: 18`, default `0`).
- `Stone` hardness raised `120 → 130`; `FlagRules::graded_band` (default `40`) drives stateless squared-integer graded carving/shattering in `explode()` / `shatter_ring()` (shortfall `1..39` scales radius by `(40 - shortfall) / 40`; shortfall `>= 40` untouched; `power == 0` skips terrain carving for impact-only blasts).
- Kept `Juice-2`'s big blast radii & ~2× yeet intact (`bomb` power `125` chips Stone 130 at 35/40 radius; `meteor` power `210` breaches Stone & Metal; `tunnel_drill`/`abyssal_drill` power `130`).

### 3. `TF-1` Sim Primitives (`crates/sim/src/sim/{spell,ca,swift}.rs`, `crates/sim/src/{tables,view,event}.rs`)
- **Data-driven `Beam` via `Drill` (§4.2):** reads `width` (`CraterPct`-scaled, cap `36`), `power`, `impulse`, and data-driven `edge_spawn: Option<(MatId, u8)>` (Embers in 1 of N Air cells within 2 px of corridor), stops at the first cell harder than `power` (never ignoring `Metal`), pushes damaged Artificers along the beam, and fires triggers at the far end.
- **`DeliveryKind::Construct(Bridge | Pillar | Boulder | Dome)` (§4.1):**
  - `Bridge`: instant hole-free `Fill` corridor (`range × width`), starting clear of caster (or along surface normal as a payload).
  - `Boulder`: lob with `power: 0` `"boulder_impact"` blast queued before its `Fill` disc (`CraterPct`, cap `32`), waking powders.
  - `Dome`: lob stamping a full hollow `Fill` ring (`r_outer`, `thickness`).
  - `Pillar`: bolt converting into `Mode::Pillar`, rooting each x-column down ≤ `16 px` to floor on tick 1, growing bottom-up `6 px/tick`, carrying riders cleanly without trapping, stopping on ceiling contact or Solid per-column obstruction, and applying upward `impulse` (plus direct/eruption `damage` on `worldforge_monolith`) at top.
- **`Behaviour::Burrow { distance, width, power }` (§4.3):** postpones terrain impact on flying bodies (`hardness <= power`, ignoring `bouncy`), tunnels straight at `4 px/tick` (no gravity/wind/homing/boomerang) erasing trailing half-discs so live sim and `preview_shot` stay 100% identical, sets `BodyView::burrowing`, ends on emerging to Air / hitting an Artificer / hitting a harder cell (`Metal`/`Bedrock`) / map edge / distance spent, sticks & arms `Mine`, and fires `OnBounce` once at the end.
- **Shatter Waves & `DeliveryKind::Fault` (§4.4):** `BlastProps::shatter` expands `8 px/tick` (deferred to next tick, radius cap `88`, damage/impulse applied once at start) turning solids with `rubble` into 30% Air cracks + 70% live falling rubble. `Fault` fires a bolt queuing `"fault_impact"` (`power: 0`) + a row-hash-jittered vertical `FaultColumn` shatter fissure.
- **Innate delivery behaviours (§4.5):** `compile` now allows and applies innate `behaviours` on `Delivery` modules (powering `singularity_collapse`'s innate `Vortex`).

### 4. Appended Runes `38..=51` (`content/modules.ron`, `content/blasts.ron`)
- Appended exact indices `38..=51` (`runic_bridge`, `earth_pillar`, `boulder_drop`, `worldforge_monolith` [Ult], `burrow_mole`, `carving_lance`, `acid_geyser`, `obliteration_beam` [Ult], `crumble_wave`, `fault_cleaver`, `tectonic_quake` [Ult], `singularity_collapse` [Ult], `bastion_dome`, `petrify_wave`) and blasts (`boulder_impact`, `crumble_shatter`, `fault_impact`, `tectonic_shatter`, `cataclysm_crater`). `52..=53` (`Paint`) intentionally omitted for `TF-2`.

## INV-2 Hashes (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

All native vs `wasm32-wasip1` (`wasmtime`) trails are **100% bit-identical**:
- `artificers-cli hash-trail --ticks 1200 --every 60`:
  - `seed 1`: `1200 be055f0705d3ac09` (20 samples)
  - `seed 7`: `1200 8fc2e7991e164ca0` (20 samples)
  - `seed 42`: `1200 a6d3bf1ed45dd405` (20 samples)
- Re-recorded golden corpus (`SIM_VERSION = 15`):
  - `tests/replays/ignis_v_volta_apothecary.json`: `5400 0a8e5d507cf91d9d` (90 samples)
  - `tests/replays/vial_v_ignis_gallows.json`: `4860 7484354c219defe8` (81 samples)
  - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: `6000 a14602725649d182` (100 samples)
- `tf1_terrain_flux::inv2_tf1_combo_match_hash_trail` (all 14 TF-1 runes + INV-3 snapshot round-trip):
  - `tick=30`: `ad1356655bc92c78` … `tick=300` / `final`: `cb194b61629a2d32` (10/10 samples)

## PM Merge Notes

1. **`crates/audio/src/lib.rs` (not touched per file ownership):** `SimEvent::Stamp` was added per `terrain-flux-spec.md` §8 (with the minimal 1-line arm added in `crates/agent/src/events.rs`). Add a 1-line `SimEvent::Stamp { .. }` arm (or Stamp SFX cue) in `crates/audio/src/lib.rs` on merge so `audio`/`client` compile against the new variant.
2. **Pre-TF-1 test assertions updated in `crates/content/tests/`:** updated `sb5_noita_runes.rs:186` (`modules.len() >= 38` instead of `== 38`, matching `sb4_tier1.rs`) and `juice2_overdrive.rs` (`lobbed_bomb` Stone-carved floors adjusted for TF-1's Stone `120 → 130` graded chipping at 35/40 radius) so `cargo nextest run -p sim -p content` passes 203/203 cleanly.
3. **`tests/replays/*.json`:** re-recorded cleanly for `SIM_VERSION = 15` and verified both natively and under `wasm32-wasip1`.
