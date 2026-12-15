# Handoff: TF-2-sim — Live-Match Terrain Painting (`Act::CastStroke`), Runes `52..=53`, `Geoclast` 4th Starter Book & Agent/Bot Support

Branch: `tf2-sim` (branched directly off `TF-1` `ec77e09`).  
Versions:
- `SIM_VERSION`: **`15`** (riding `TF-1`'s `14 → 15` bump when merged together — see PM note below if PM prefers `16`)
- `PROTO_VERSION`: **`4 → 5`** (`Act::CastStroke` added last in `Act`)
- `OBS_VERSION`: **`3 → 4`** (`SpellObs::paint: Option<PaintObs>` added for LLM/agent stroke discovery)

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

## Outcome

**Done and verified green.** Every `TF-2` sim, protocol, content, agent, and harness requirement in `docs/handoff/terrain-flux-spec.md` is implemented, deterministic, integer-only, and verified across formatting, dependency checks, clippy, full nextest, `--release` `1024×576` L-map Sand `world_brush` perf gate, 100-match 4-book headless soak, golden replay corpus, and INV-2 native vs `wasm32-wasip1` (`wasmtime`).

Zero edits were made to `crates/ui`, `crates/client`, `crates/audio`, `crates/relay`, `web`, `Cargo.toml`, or `Cargo.lock`.

### Verification Gates

| Gate | Command | Result |
| :--- | :--- | :--- |
| Formatting | `cargo fmt --check` | **pass** |
| Crate deps | `scripts/check-deps.sh` | **pass** (`check-deps: ok (10 crates)`) |
| Clippy | `cargo clippy -p sim -p proto -p content -p agent -p harness --all-targets -j 2 -- -D warnings` | **pass** (0 warnings) |
| Unit & integration tests | `cargo nextest run -p sim -p proto -p content -p agent -p harness -j 2` | **301/301 passed** (`1` ignored = `c4_100_match_bot_soak`); includes `tf2_paint_and_geoclast` (8/8) and `tf2_geoclast_bot` (2/2) |
| Perf gate (§3, `--release`) | `cargo test --release -j 2 -p content --test tf2_paint_and_geoclast tf2_perf_gate_sand_world_brush_l_map -- --nocapture` | **pass** — `cataclysm world_brush[Sand]` (`r=16`, `440 px` ink) on `1024×576` L map (`15,317` live sand cells over `140` ticks): **mean `1.953 ms`**, **p99 `2.587 ms`**, **max `2.655 ms`** (under 6 ms budget, including full-grid INV-4/5/6/8 assertions every tick) |
| 100-match 4-book soak | `cargo test -j 2 -p harness --test c4_soak -- --ignored --nocapture` | **100/100 passed** across `Ignis`, `Volta`, `Vial`, AND `Geoclast` (`247,420` ticks, **0 panics, 0 softlocks, 0 INV-1/4/5/6/7/8 violations**, mean `7.17` turns, `5,740` explosions, `17` one-turn KOs, `211.0s` wall) |
| Golden replays | `artificers-cli replay record-corpus tests/replays && artificers-cli replay verify tests/replays/*.json` | **3/3 pass** (`SIM_VERSION = 15`, `PROTO_VERSION = 5`) |
| INV-2 (`native` vs `wasm32-wasip1`) | `artificers-cli hash-trail` (seeds 1/7/42), `artificers-cli replay trail` (3/3), `tf2_paint_and_geoclast::inv2_tf2_geoclast_multistroke_combo_hash_trail` | **100% bit-identical** across all seeds, all 3 replays, and all 10/10 Geoclast multi-stroke combo trail samples + mid-stroke INV-3 snapshot round-trip |

## Summary of Changes

### 1. `Stroke`, `Act::CastStroke` & Pure Shared `plan_stroke` (`crates/sim`, `crates/proto`)
- **`crates/sim/src/input.rs`:** Added `STROKE_MAX_PTS = 16`, `STROKE_MAX_RADIUS = 16`, `STROKE_MAX_INK = 600`, `MAX_LIVE_STROKES = 32`, `Stroke { pub n: u8, pub pts: [(u16, u16); 16] }` (with `Stroke::from_slice`), and appended `Act::CastStroke { slot: u8, stroke: Stroke }` **LAST** in `Act` so old replay logs still decode for summary view.
- **`crates/sim/src/tables.rs`:** Appended `DeliveryKind::Paint`.
- **`crates/sim/src/sim/stroke.rs`:** Implemented ONE pure integer-only `plan_stroke` / `Sim::plan_stroke` shared by sim and future `TF-2-ui` live preview:
  - Clamps every waypoint to map bounds and radially to `range` from caster center using squared-integer checks + integer bisection (`clamp_point`, zero floats/sqrt).
  - Walks Bresenham segments counting half-steps (`2` per cardinal step, `3` per diagonal step; budget `ink_budget_half = ink * 2`) and truncates smoothly at `ink` budget.
  - Geometry is **never** rejected; only malformed inputs (`n == 0 || n > 16` → `BadTarget`, non-Paint slot → `BadSpell`) are rejected in `Sim::cast_stroke` (`crates/sim/src/sim/turn.rs`).
- **`crates/sim/src/sim/spell.rs`, `crates/sim/src/sim.rs`:**
  - **Plain `Act::Cast` fallback on a Paint slot:** generates a 2-point straight stroke along the aim vector (`straight_stroke_for_cast`, starting `12 px` clear of caster up to `range`), so keyboards, existing bots, and LLM agents can cast Paint spells without new input code.
  - **Tick-paced Pen body (`Mode::Pen { cursor, radius }` at `12 px/tick`):** backed by `State::strokes: Vec<LiveStroke>` (hard cap `MAX_LIVE_STROKES = 32`, hashed in `state_hash`, validated in `restore` and `check_actors` INV-8). Stamps circular discs (`brush_radius`, `CraterPct`-scaled, capped at `16`) along planned stroke steps via `TF-1`'s unified hole-free `Fill` + INV-6 guard (including `18 px` rival `keep_out` halo when stamping `Metal` while keeping `2 px` self/ally bunker margin), waking stamped powders/liquids.
  - **Spellcraft modifiers & triggers on Paint:**
    - `Copies` (`twin_fork`, `triple_cast`, `starburst_ring`): rotate the stroke around caster center (`rotate_stroke`).
    - Triggers (`on_impact`, `timed_fuse`, etc.): fire at the stroke end point along the last segment's direction (tested with `runic_painter[Gunpowder] → timed_fuse → spark_bolt` and `runic_painter[Metal] → on_impact → lightning_arc`).
    - `cryo`: chills at the stroke end point only.
    - `phase_step`: adds `48 px` to stroke `range` (without shifting origin); flight modifiers (`homing`, `gravity`, `boomerang`, `bouncy`, `wind`) are no-ops.
- **`crates/sim/src/sim/ca.rs`:** Fixed a pre-existing bounds check in `Sim::wake` where chunk-interior `(1..31)` coordinates could step past `w`/`h` on non-multiple-of-32 map sizes (discovered by the `360×220` INV-2 test).
- **`crates/proto/src/{lib,testkit}.rs`:** Bumped `PROTO_VERSION` `4 → 5`, handled `Act::CastStroke` in `FakeSim::tick`, updated `crates/proto/tests/netcode.rs`.

### 2. Runes `52..=53` & 4th Starter Book `Geoclast` (`content/`, `crates/content`)
- **`content/modules.ron`:** Appended exact indices `52` (`runic_painter`: Standard, 3 pts, `Stone | Sand | Wood | Dirt | Oil | Water | Gunpowder`, NO `Metal`, `speed: 12.0, cells: 160, range: 150, width: 5`) and `53` (`world_brush`: `ultimate_only: true`, 5 pts, includes `Metal` + `Ice` + `Acid`, `speed: 12.0, cells: 440, range: 340, width: 11`).
- **`content/spellbooks/geoclast.ron` & `crates/content/src/builtin.rs`:** Added the 4th built-in starter book `Geoclast` verbatim per spec §6 (`21/35` Standard pts: `runic_painter[Stone]`, `bastion_dome[Stone]`, `earth_pillar[BouncyShroom]`, `burrow_mole + crumble_wave`, `carving_lance + on_impact + petrify_wave[Metal]`; Ultimates: `cataclysm_charge + world_brush[Metal]` [9 pts], `obliteration_beam + on_impact + tectonic_quake` [12 pts]; swift `gust_wave`) and embedded it in `builtin.rs`.
- **`crates/content/src/compile.rs`:** Allowed `DeliveryKind::Paint` in `needs_material` validation.
- **`crates/content/tests/tf2_paint_and_geoclast.rs`:** Added 8 integration tests covering runes `52..=53`, `Geoclast` validation, `plan_stroke` pure clamping/truncation & fuzz, malformed rejection, tick-paced `runic_painter` + INV-6 + sand waking, Gunpowder fuse snake + `timed_fuse` + `spark_bolt`, Metal `world_brush` + `on_impact` + `lightning_arc`, `twin_fork` stroke rotation, `cryo` end-point only, flight modifier no-ops, plain `Act::Cast` fallback, `MAX_LIVE_STROKES = 32` cap, `world_brush[Metal]` `18 px` enemy keep-out vs `2 px` self-bunker, casting all 7 `Geoclast` slots, `--release` `1024×576` Sand `world_brush` perf gate, and INV-2 multi-stroke combo trail + mid-stroke INV-3 snapshot round-trip.

### 3. Agent & Bot Support (`crates/agent`, `crates/harness`)
- **`crates/agent/src/{obs,action,control,aim}.rs`:**
  - Bumped `OBS_VERSION` `3 → 4` and added `PaintObs { material, brush_radius, ink, range }` on `SpellObs::paint` so LLM agents see Paint slots clearly and know they can send either `cast` (straight-stroke fallback) or `cast_stroke` with `1..=16` waypoints.
  - Added `Step::CastStroke { slot, points }` + JSON `{"act":"cast_stroke","slot":0,"points":[[x,y],...]}` parsing, validation (`1..=16` waypoints, Paint slot check), and `Controller` execution.
- **`crates/agent/src/bot.rs`:**
  - Upgraded Tactical bot scoring for `DeliveryKind::Drill` (`carving_lance`, `obliteration_beam + tectonic_quake`) and expanded candidate shortlist to cover all 7 (`5+2`) slots.
  - Added `tactical_offensive_paint` and `tactical_paint_or_defense` so Tactical bots cast 2-point `Act::CastStroke` defensive/bridge/painter strokes (`runic_painter`, `world_brush`) and defensive `bastion_dome` domes.
- **`crates/harness/src/{play,matchdir}.rs` & `crates/harness/tests/{c4_soak,tf2_geoclast_bot}.rs`:**
  - Counted `Act::CastStroke` in `MatchStats::casts`; excluded `DeliveryKind::Paint` from off-map projectile alarms; added `"Geoclast"` to `c4_soak.rs` (4 starter books).
  - Verified in `tf2_geoclast_bot` (6 headless Tactical `Geoclast` matches): 0 rejected inputs, 0 failed steps, active use of `runic_painter` (12), `bastion_dome` (4), `burrow_mole + crumble_wave` (14), `carving_lance` (1), `world_brush` (7), and `obliteration_beam + tectonic_quake` (15).
- **Pre-existing stale 4-slot / pre-Juice-2 tests updated (`crates/agent/tests/agent.rs`, `crates/harness/tests/match_cli.rs`, `crates/content/tests/a3_spells.rs`):** Updated slot indices (`Brimstone Mortar` / `Thunderhead` moved to Ultimate slot 5 under 5+2 books), blast radius `r25`, brief CLI printout budget (`800 → 950`), retreat shot power, and `Construct(Pillar)` post-impact vertical rise in `a3_spells.rs`.

## INV-2 Hashes (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

All native vs `wasm32-wasip1` (`wasmtime`) trails are **100% bit-identical**:
- `artificers-cli hash-trail --ticks 1200 --every 60`:
  - `seed 1`: `1200 241a0ce6d457402c` (20/20 samples)
  - `seed 7`: `1200 478ed4a140e03142` (20/20 samples)
  - `seed 42`: `1200 c01f7d89e7f92f8d` (20/20 samples)
- Re-recorded golden corpus (`SIM_VERSION = 15`, `PROTO_VERSION = 5`):
  - `tests/replays/ignis_v_volta_apothecary.json`: `5400 b7c1916f909b3798` (90/90 samples)
  - `tests/replays/vial_v_ignis_gallows.json`: `4860 2300d36e8e197939` (81/81 samples)
  - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: `6000 42cede46d46a2e74` (100/100 samples)
- `tf2_paint_and_geoclast::inv2_tf2_geoclast_multistroke_combo_hash_trail` (Geoclast multi-stroke `CastStroke` + Gunpowder `timed_fuse` + Metal `on_impact` `lightning_arc` + mid-stroke INV-3 snapshot round-trip):
  - `tick=30`: `ecc367f5b70aaa69`
  - `tick=60`: `5bb91f1c0b9af472`
  - `tick=90`: `aac39b7c3690411e`
  - `tick=120`: `49d97963e52634c1`
  - `tick=150`: `b706e658c16a9b6a`
  - `tick=180`: `229708015c39591a`
  - `tick=210`: `75d72f7ddfb422e1`
  - `tick=240`: `19f4e5176236f114`
  - `tick=270` / `final`: `8c59f4716bab101c`

## PM & `TF-2-ui` Follow-Up Notes

1. **`SIM_VERSION = 15` vs `16`:** Kept at `15` to ride `TF-1`'s bump when `TF-1` + `TF-2-sim` merge together as one release. If PM merges `TF-1` to `main` and ships/tags before merging `TF-2-sim`, bump `SIM_VERSION` `15 → 16` and re-record `tests/replays/*.json` on merge.
2. **Non-owned `ui` / `client` hooks for `TF-2-ui` (untouched per file ownership):**
   - `crates/ui/src/shell.rs:618`: match `Act::CastStroke { slot, .. }` alongside `Act::Cast { slot, .. }` in `Shell::act`.
   - `crates/ui/src/catalog.rs:230` & `crates/ui/src/ids/registry.rs:247`: wire 4th built-in preset `"Geoclast"` into the spellbook selector and Forge catalog entries for `runic_painter` (52) and `world_brush` (53).
   - `crates/client/src/elements.rs:133-163`: add `DeliveryKind::Paint` element tint & pen-tip projectile shape, plus `Geoclast` spell element test coverage.
   - `crates/client/src/input.rs` & `crates/client/src/play.rs`: desktop drag / touch stroke capture emitting `Act::CastStroke { slot, stroke }`, calling `sim::plan_stroke` / `Sim::plan_stroke` for the reach ring, live stroke polyline preview, and ink gauge (`ink_used_half / ink_budget_half`).
