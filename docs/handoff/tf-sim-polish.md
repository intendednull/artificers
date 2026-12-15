# TF-Sim-Polish Handoff — SIM 17 Starter & Sim Fixes (Ranks 1–8)

**Branch:** `tf-sim-polish` (merged cleanly with `main` `0d1d065`)  
**Sim Version:** `SIM_VERSION = 17` (bumped from `16` in `crates/sim/src/lib.rs`)  
**Scope:** Ranks 1–8 starter spellbook and deterministic integer-only simulation fixes (including thin background/rope movement pass-through and fuel-free vertical rope climb), `SIM_VERSION 17` golden replay corpus re-record, permanent regression suite (`crates/content/tests/tf_sim_polish.rs`), and test updates for pinned `SIM_VERSION`/starter-book expectations. No changes to `Cargo.toml`, `Cargo.lock`, `flake.*`, `crates/proto`, `crates/net`, `crates/relay`, or `crates/ui`.

---

## Summary of Changes (Ranks 1–8)

1. **Rank 1 (`CT-3` — Homing Self-Target & Team-Safety Fix):**
   - `crates/sim/src/sim/spell.rs` (`Sim::advance`): `homing_drift` and `abyssal_homing` now exclude the caster (`w.id != b.owner`) and allies (`caster_team.is_none_or(|t| w.team != t)`), preventing self-lock on launch while preserving geometric self-hits on bounced `ricochet_saw` projectiles via `b.bounced`.
   - Adjusted two existing `homing_drift` aim tests in `crates/content/tests/a3_spells.rs` (`volta_gale_saw_homes_onto_target` and `homing_drift_curves_onto_a_target`) whose previous aim angles had relied on the old self-pull deceleration before steering onto the dummy.
2. **Rank 2 (`DUD-1` — `cryo`, `Chilled`, `Choking`, and `ToxicGas`):**
   - `crates/sim/src/sim/spell.rs`: `node.cryo` now calls `self.freeze(..., CRYO_RADIUS, out)` along `Bridge` (4 span points: `len/4`, `len/2`, `3*len/4`, `len`), at `Arc` endpoint, and at `Drill` endpoint.
   - `content/statuses.ron`: added `Choking` (threshold `30`, `1` turn, `StartOfTurnDamage(8)`) and `Chilled` (threshold `40`, `1` turn, `MoveSpeedPct(-25)`).
   - `content/materials.ron`: `ToxicGas` now sets `stain: Some((kind: Choking, rate: 14))` and `contact_damage: Some((hp_per_second: 4, kind: Choke))`.
3. **Rank 3 (`DUD-2` & `HAB-1` — Vial S4/S5 Re-Pace & U2 Fix):**
   - `content/spellbooks/vial.ron`:
     - S4 `Mole Acid`: `burrow_mole + canister + on_impact + flask[Acid]` (`7 pt / 2 CD`, castable Turn 1).
     - S5 `Volatile Gel`: `triple_cast + flask[Slime] + on_impact + flask[ArcaneFlux]` (`9 pt / 3 CD`, starts on `cd: 1`).
     - U2 `Alchemical Singularity`: `cataclysm_charge + singularity_collapse + on_impact + alchemical_deluge[Acid]` (`15 pt / 4 CD`; replaces inert `HexOoze` and mid-air `short_fuse`).
   - Updated starter-slot assertions in `crates/client/src/elements.rs`, `crates/content/tests/a3_spells.rs`, and `crates/harness/tests/c4_soak.rs`.
4. **Rank 4 (`DUD-3` — `crater_pct` Scaling for Constructs & Fault):**
   - `crates/sim/src/sim/spell.rs`: raised `PILLAR_WIDTH_CAP` (`48 -> 56`) and `PILLAR_HEIGHT_CAP` (`180 -> 220`), and applied `crater_pct` scaling to `Pillar` (`width`, `height`), `Dome` (`r_outer`, `thickness`), `Bridge` (`width`), and `Fault` (`len`, `width`) so `cataclysm_charge` scales `worldforge_monolith`, `bastion_dome`, `runic_bridge`, and `fault_cleaver`.
5. **Rank 5 (`DUD-4` — `Drill + on_impact` at Map Edges & Direct-Hit `spark_bolt` Ignite):**
   - `crates/sim/src/sim/spell.rs`: `Drill` now deflects `child_dir` inward/downward when the bore terminates at a map edge (`!self.on_grid(next_p)` or `len == 0`) so `Geoclast` U2 (`obliteration_beam + on_impact + tectonic_quake`) never drops its `tectonic_quake` payload off-map.
   - Triggered `Bolt` payloads (`b.stage > 0`, e.g. `runic_painter[Gunpowder] + on_impact + spark_bolt`) now fire `spark_burst` even on direct artificer hits (`terrain == false`), while root cast bolts still require terrain contact and `clear_of_owner`.
6. **Rank 6 — Starter Book Ladders & Tuning (`content/spellbooks/{vial,volta,geoclast}.ron`):**
   - `Vial`: `27/35` std pts (ladder `0/0/1/2/3`), Ults `12 (4 CD)`, `15 (4 CD)`.
   - `Volta`: `29/35` std pts (ladder `0/0/0/2/3`), S5 `Thunderhead` switched to `canister + airburst + flask[Water] + on_impact + lightning_arc` so it airbursts cleanly over `512 px` S-maps; U1 `Tempest Apocalypse` switched to `cluster_nova + alchemical_deluge[Water] + on_impact + lightning_arc` (`13 pt / 4 CD`, 5× flood); U2 `14 (4 CD)`.
   - `Geoclast`: `28/35` std pts (ladder `0/0/1/2/3`), S3 `Avalanche Drop` (`triple_cast + boulder_drop[Sand]`, `6 pt / 1 CD`), S4 `Mole Shatter` (`burrow_mole + heavy_mortar + crumble_wave`, `7 pt / 2 CD`), S5 `Forge Lance` (`heavy_mortar + carving_lance + on_impact + petrify_wave[Metal]`, `9 pt / 3 CD`); Ults `9 (3 CD)`, `12 (4 CD)`.
   - `Ignis`: unchanged (`25/35` std pts, `0/0/1/1/3`, Ults `14 (4 CD)`, `12 (4 CD)`).
   - Updated pinned starter-book cost/slot expectations in `crates/content/src/tests.rs`, `crates/content/tests/tf2_paint_and_geoclast.rs`, `crates/content/tests/map_sizes.rs`, `crates/content/tests/live1_lab1.rs`, and `crates/harness/tests/match_cli.rs`.
7. **Rank 7 — `step_brush` Liquid Toe Guard & Overflow Ring:**
   - `crates/sim/src/sim/spell.rs`: root liquid brushes (`root && phase == Phase::Liquid`) pass `avoid_owner = Some((b.owner, 10))` into placement so downward `acid_geyser[Acid]` casts deal `0` self-damage.
   - Expanded `place_near` Chebyshev overflow search ring `0..=4 -> 0..=8` so `material_brush[Wood]` deposits `> 180` cells against nearby terrain without clipping into the caster.
8. **Rank 8 — Rope & Background Movement Pass-Through (`crates/sim/src/sim/actors.rs`):**
   - **Thin non-blocking solid rule (`Sim::is_thin_nonblocking_solid`):** bounded O(1) integer helper returning `true` for destructible `Phase::Solid` cells (`hardness < u8::MAX`, keeping indestructible `Bedrock` boundaries impenetrable) whose contiguous horizontal `Phase::Solid` run on row `y` has width `<= 3` px. Two structural exceptions stay 100% solid: (a) 1-px vessel walls separating `Liquid`/`Powder` from open space and 3-px flask caps sitting directly over an enclosed `Liquid`/`Powder` neck (keeping sealed Crystal flasks and Gunpowder kegs intact), and (b) walkable sloping/sagging 3-px-thick bridges whose 3-px row continues diagonally across `y - 1` and `y + 1`.
   - **`artificer_blocks`, `overlaps_solid`, and `unstick` updated (INV-6 consistent):** thin background/debris solids never block Artificers or trigger `unstick`. **`blocks(x, y)` is 100% unchanged**, so projectiles (`spark_bolt`, etc.), spells, `Fire`, `Electricity`, `Acid`, contact hazards, and CA physics still collide and react with ropes, chains, posts, and struts identically.
   - **Fuel-free vertical rope climb default (`Sim::overlapping_vertical_rope`):** when holding `buttons::HOVER` (`W`/`Up`/`Space`) while overlapping any `is_thin_nonblocking_solid` cell with a contiguous vertical thin-solid span `>= 10` px tall (and not Vine Grapple reeling), applies clean upward lift matching normal hover thrust (`HOVER_THRUST` / `-HOVER_MAX_UP`) with **0 Hover fuel spent** and without setting `w.hovering`. Walking or falling past a rope without `HOVER` is never passively snagged.
   - **Affected map objects across shipped arenas & live destruction:**
     - *The Drowned Apothecary*: lower shelf `2 px Wood` ropes (`x = 94..96`, mirrored), upper shelf `2 px Wood` ropes (`x = 50..52`, mirrored), and central chandelier `2 px Wood` rope (`x = 209..211`, mirrored).
     - *Gallows Bridges*: central `2 px Wood` gallows post (`x = 238..240`), `2 px Wood` diagonal gallows brace, `2 px Wood` Acid/Oil lantern ropes (`x = 91..93`, `249..251`, `260..262`), `2 px Metal` outer lantern chains (`x = 79..81`, mirrored), and `2 px Metal` trough-to-bridge iron rods (`x = 106..108`, mirrored). Sagging `3 px` Wood bridges (`c.plank(..., t = 3, WOOD)`) remain 100% solid walkable footing.
     - *The Powder Mill*: suspended outer & inner Oil vat `2 px Wood` ropes (`x = 62..64`, `74..76`, `152..154`, `164..166`, mirrored) and `2 px` diagonal Wood/Metal trestle & crane braces. Viaducts, piers, and `4 px` timber derrick/trestle stilts remain solid.
     - *Alchemist's Cistern*: perched Acid cistern `2 px Wood` hoist rope (`x = 102..104`, mirrored). `4 px` Stone Slime-vat struts, cistern walls, and walkways remain solid.
     - *Crystal Conduit*: `3 px` Crystal walkways/bridges, `4–5 px` Crystal prism mirrors, and `4 px` Metal conductor spine/antennas remain solid; thin `<= 3 px` shattered struts/splinters created during play pass through cleanly.
     - *All arenas (Q5-6)*: stray `1–3 px` floating blast debris specks left by craters no longer snag Artificer movement.

---

## Golden Replay Corpus (`SIM_VERSION 17`)

Re-recorded all 3 golden replays in `tests/replays/` via `artificers-cli replay record-corpus tests/replays`:
- `tests/replays/ignis_v_volta_apothecary.json` (96 samples)
- `tests/replays/vial_v_ignis_gallows.json` (96 samples)
- `tests/replays/volta_v_vial_v_ignis_apothecary.json` (100 samples)

---

## Verification

Recorded on pinned flake toolchain **`rustc 1.97.1 (8bab26f4f 2026-07-14)`** (`SIM_VERSION = 17`, executed on a Fly Sprite with Nix 2.28.3, `ARTIFICERS_NO_AUDIO=1`, `CI_JOBS=4`):

1. **Permanent Regression Suite (`cargo test --locked -p content --test tf_sim_polish`):**
   - **14/14 passed, 0 failed** (`0.04s`) covering `SIM_VERSION == 17` and all 8 ranks (including Rank 8 rope/chain/post/debris pass-through, fuel-free `HOVER` vertical rope climb + zero passive snag, solid sagging/horizontal bridges + 6-px cover + `bastion_dome` / `runic_painter` walls, and `spark_bolt` / `Fire` / `Electricity` interaction on 2-px ropes & chains).
2. **Headless CI Gate (`CI_HEADLESS=1 CI_JOBS=4 ARTIFICERS_NO_AUDIO=1 nix develop .#headless --command scripts/ci.sh`):** **`=== ci: all green`**
   - `cargo fmt --all --check`: PASS
   - `scripts/check-deps.sh`: `check-deps: ok (10 crates)`
   - `scripts/license-audit.sh --check`: `643/643 Cargo.lock crates`, `0 drift`, `0 local paths`, `ALL CHECKS PASSED`
   - `cargo clippy` (`-D warnings`, headless crates + `--all-features` + `net` on `wasm32-unknown-unknown`): PASS
   - Headless `cargo nextest run`: **618/618 passed** (6 skipped, 0 failed)
   - Headless doctests: PASS
   - `cargo nextest run -p net --features wss`: **40/40 passed** (1 skipped, 0 failed)
   - `cargo nextest run -p harness --features online -E 'binary(join_e2e)'`: **3/3 passed** (0 failed)
   - **INV-2 (`native` vs `wasm32-wasip1` under `wasmtime`):**
     - `seed 1`: 20 samples identical, final `1200 0e6f19dc32a622c0`
     - `seed 7`: 20 samples identical, final `1200 8441c391f1436ede`
     - `seed 42`: 20 samples identical, final `1200 203681abbff04b59`
     - `tests/replays/ignis_v_volta_apothecary.json`: 96 samples identical, final `5760 524b8f697ea4cfb1`
     - `tests/replays/vial_v_ignis_gallows.json`: 96 samples identical, final `5760 111dd3a5a3197fb9`
     - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: 100 samples identical, final `6000 940b221eda7ebd4f`
3. **Native Client Verification (`nix develop --command bash -c 'cargo clippy --locked -p client --all-targets -- -D warnings && cargo nextest run --locked -p client'`):**
   - `cargo clippy --locked -p client --all-targets -- -D warnings`: PASS (0 warnings)
   - `cargo nextest run --locked -p client`: **108/108 passed** (0 skipped, 0 failed, `6.652s`)
