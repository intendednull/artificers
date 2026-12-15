# Bot-Terrain-1: Terrain-First Tactical Bot AI

**Branch:** `bot-terrain1` (branched off `8c268bd` / `ffc5d60`, `SIM_VERSION 14` unchanged)  
**Scope:** Strictly `crates/agent/**` and `docs/handoff/bot-terrain1.md` (zero edits to `sim`, `ui`, `client`, `proto`, `relay`, `audio`, or `Cargo.*`; all `SIM 14` golden replays intact).

---

## Summary of Changes

### 1. Terrain & Elemental Tactical Intelligence ([`crates/agent/src/terrain.rs`](../../crates/agent/src/terrain.rs))
Integer-only, deterministic, data-driven analysis built directly from `sim::Tables` (zero hardcoded material IDs, zero floats, zero `HashMap`/`HashSet`):

- **`MaterialRoles`:** Precomputes per-material tactical flags (`flammable_solid`, `flammable_liquid`, `flammable_powder`, `explosive`, `flash_gas`, `conductive`, `corrosive`, `corrodible`, `meltable`, `igniter`, `lava`, `water`, `slime`, `flux`, `anchor`, `soft`) and hardness directly from compiled `Tables` tags, phases, stains, and reaction effects.
- **`SpellProfile` & `BookCapabilities`:** Classifies every ready spell across all stages (modifiers, deliveries, triggers, payloads) — blast power/radius, terrain carving, acid corrosion, fire ignition, electric conduction, knockback impulse, multi-stage self-combo detection, instant power-invariant deliveries (`Arc`/`Drill`/`Brush`), and setup material synergy against the artificer's full spellbook.
- **`FootingReport` (`analyze_footing`) & Ledge Exposure (`ledge_hazard`):** Scans underneath each enemy's feet to measure floor thickness, destructibility, active burning underfoot, and drop severity below (`Abyss`, `Lava`, `Acid`, `Fire`, `Oil`, `Water`, `DeepFall`, `Pit`) to compute `undercut_value`, plus nearby cliff/hazard exposure left and right for knockback dunks.
- **Reactive Cluster & Conduction Detection (`analyze_enemy`):** Detects `Oiled`, `Wet`, and `Slimed` stains, conductive contact (`Water` / `Metal`), and nearby `Gunpowder`, `Oil`, `ToxicGas`/`OilVapor`, `Brimstone`, and `Slime` clusters.
- **Full-360° Instant Sweeps & Targeted Downward/Terrain Bearings (`angles_for_slot`):**
  - Power-invariant instant deliveries (`Arc`, `Drill`, `Brush`) now sample a single power (`100%`) across a 5° 360° sweep (72 angles) plus exact targeted bearings — unlocking downward shots, narrow bunker/water-pool conduction windows, and `Drill` scoring while costing far fewer previews than 6-power ballistic slots.
  - Ballistic slots blend `tactical_angles(ready.len())` with targeted downward, bridge-undercut, and reactive-target bearings while strictly preserving the `TACTICAL_PREVIEW_BUDGET` (1 104 previews/position) and 4-slot vs 7-slot scaling parity.
- **Proximity-Scaled Terrain & Combo Heuristic (`candidate_terrain_bonus`):** Surfaces undercut carving/burning/melting/corroding, fuel/gas/gunpowder/slime ignition, conductive `Water`/`Metal` shock floods, knockback hazard-dunks, and multi-stage combo / setup deliveries into each slot's top shortlist candidate, scaled smoothly by closeness and line-of-sight to target.

### 2. Terrain-Aware Replay Verification, Self-Preservation & Swift Utilities ([`crates/agent/src/bot.rs`](../../crates/agent/src/bot.rs))
- **Enhanced `verify_plan`:** Evaluates full end-of-turn outcomes on a cloned sim combining direct HP/KO (`10 pts/HP`, `+650` enemy KO, `-20 pts/HP` / `-2 200` self KO) with verified post-turn tactical deltas: newly hot-endangered enemies, burning footing underfoot, bridge thinning/undercutting, vertical drops, newly applied statuses/stains (`Burning`, `Corroding`, `Polymorphed`, `Oiled`, `Wet`, `Slimed`, `Choking`, `Chilled`), new volatile hazards near enemies, self-preservation penalties (hot terrain, burning/corroding, thin overhangs, rising Lava Tide proximity), and a Rule 12 spectacle tie-breaker for ready Ultimates. Rejects any candidate plan with a failed step or sim rejection.
- **Smart Swift Utility Usage (`Q` slot):**
  - **`cleanse_splash`:** Immediately washes off `Burning`, `Corroding`, `Slimed`, or endangered `Oiled` before casting.
  - **`gust_wave`:** Evaluates `[Swift, Cast]` when an enemy is within cone reach (70 px) or caster is choking in gas, shoving cliff-edge foes into hazards/lava.
  - **`blink_step`, `vine_grapple`, `bridge_wood`/`bridge_ice`:** Pre-filtered and rehearsed for escaping danger (climbing onto higher ledges away from rising Lava Tide, blinking off burning wood/acid, bridging gaps) and escaping blocked pockets.
- **Proactive Self-Preservation (`escape_danger`) & Ledge-Safe Retreats (`choose_retreat`):** Escapes hot terrain, burning wood, razor overhangs, and rising Lava Tide before firing (even when already standing on hot cells where `walk_room` stops at the adjacent pixel), and avoids retreating off elevated ledges back down toward the rising Lava Tide.
- **Easy Bot:** Remains fun and approachable (random ready spell across all 5+2 slots, ±6° / ±12% aim/power noise, with mild downward angles when standing above its target).

### 3. Deterministic Unit Tests & 50-Match Soak ([`crates/agent/tests/bot_terrain.rs`](../../crates/agent/tests/bot_terrain.rs))
Added 7 synthetic deterministic scenario tests plus a 50-match headless arena soak (`bot_terrain1_50_match_soak`):
1. `tactical_undercuts_enemy_on_bridge_over_lava` (Vial + Ignis undercutting/burning Wood bridge over Lava)
2. `tactical_ignites_oil_and_gunpowder_near_enemy` (Ignis igniting Oil + Gunpowder chain reaction)
3. `tactical_shocks_wet_enemy_in_water_pool_below` (Volta aiming downward into a Water pool to conduct Lightning underneath a stone bunker wall)
4. `tactical_escapes_burning_wood_underfoot` (escaping active Ember/burning Wood onto safe Stone)
5. `tactical_uses_cleanse_splash_when_corroding` (Vial firing `cleanse_splash` to clear `Corroding` before casting)
6. `tactical_uses_gust_wave_to_shove_enemy_into_lava` (Ignis shoving a cliff-edge foe into Lava)
7. `tactical_climbs_away_from_rising_lava_tide` (climbing onto higher ground under active Lava Tide and holding the perch)

---

## Verification Evidence

Verified on an 8-vCPU / 32 GB Fly compute host (`rustc 1.97.1`, `nix develop .#headless`, `ARTIFICERS_NO_AUDIO=1`, Fly VM env vars unset for local `relay::e2e`; compute host torn down and confirmed absent via `compute ls`):

1. **`CI_HEADLESS=1 scripts/ci.sh`:** **ALL GREEN**
   - `cargo fmt --all --check`: pass
   - `scripts/check-deps.sh`: pass
   - `cargo clippy` (all headless crates + `--all-features` + `net` on `wasm32-unknown-unknown`, `-D warnings`): pass
   - Headless workspace `cargo nextest run`: **512/512 passed** (3 ignored/skipped), including `tactical_seven_slot_plan_time_stays_within_four_slot_baseline` and all 7 `bot_terrain` scenario tests
   - `cargo test --doc`: pass
   - `cargo nextest run -p net --features wss`: **40/40 passed**
   - `cargo nextest run -p harness --features online -E 'binary(join_e2e)'`: **3/3 passed** (0 regressions)
   - **INV-2 native vs `wasm32-wasip1` (`wasmtime`):** seeds `1`, `7`, `42` and all 3 golden replays (`ignis_v_volta_apothecary`, `vial_v_ignis_gallows`, `volta_v_vial_v_ignis_apothecary`) byte-identical!
2. **`cargo nextest run --locked -p agent -p harness`:** **65/65 passed**
   - `harness::bots`: `0` panics, `0` rejected inputs, `0` failed steps, **`0` N6 repeats** across all pairings, `tactical_plays_all_7_slots_and_uses_ultimates` passed (`[Ignis, Volta, Vial] = [5, 1, 5]` Ultimates), `easy_vs_tactical_drowned_apothecary` 17–3 Tactical, `easy_vs_tactical_gallows_bridges` 20–0 Tactical.
3. **`cargo nextest run --locked -p agent --test bot_terrain --run-ignored only --no-capture` (50-Match Soak, 62.6s wall):**
   - **Tactical vs Easy (25 matches, alternating seats, both launch maps, rotating `Ignis`/`Volta`/`Vial`):** **Tactical 23 — Easy 2 — Draw 0 (92% win rate)**, mean **5.12 turns**, `tac_slots=[15, 15, 0, 20, 6, 11, 5]`, `tac_swifts=7`
   - **Tactical vs Tactical (25 matches):** **seat0 14 — seat1 11 — Draw 0**, mean **4.64 turns**, `slots=[16, 30, 0, 32, 3, 15, 5]`, `swifts=11`
   - **Combined Tactical slot usage (1..=7):** `[31, 45, 0, 52, 9, 26, 10]` (**36 Ultimates**, **18 Swift utilities**, `0` panics, `0` rejected inputs, `0` invariant violations).
   *(Note: slot 3 across the starter books holds close-range `Powder Brush` [87 px], `Chain Bolt` [140 px], and delayed `Miasma Canister`; `Chain Bolt` and `Miasma Canister` trigger when enemies are in close/conductive range as verified in the synthetic conduction test and `Vial vs Ignis`.)*

---

## Post-Merge Verification (`main` `0d1d065`, `SIM_VERSION 16`)

Merged `main` (`0d1d065`, including `int-tf` / `SIM_VERSION 16` and `Maps-Terrain-1`) into `bot-terrain1` cleanly (zero conflicts) with two targeted bot fixes in `crates/agent/src/bot.rs`:
- **`effective_landing` & `estimate`:** Treat mid-air `Timer` / `Apex` trigger detonations (`short_fuse` on Vial's `Alchemical Singularity`, `airburst` on Volta's `Thunderhead`, `timed_fuse`) where `preview_shot` terminates before `HORIZON` with `impact = None` as landing at `path.last()`, so they are scored and shortlisted instead of discarded.
- **`tactical_paint_or_defense`:** Never override a verified effective Ultimate (`slot >= STANDARD_SLOTS`) with a standard wall/dome, and restrict non-builder books (e.g., Vial's 0-CD `Spore Dome`) to dropping defensive domes only when no effective offensive/setup shot exists.

Verified locally (`rustc 1.97.1 (8bab26f4f 2026-07-14)`, `nix develop .#headless`, `CI_HEADLESS=1`, `CI_JOBS=3`, `ARTIFICERS_NO_AUDIO=1`):

1. **`CI_HEADLESS=1 CI_JOBS=3 ARTIFICERS_NO_AUDIO=1 nice -n 10 nix develop .#headless -c scripts/ci.sh`:** **ALL GREEN**
   - `cargo fmt --all --check`: pass
   - `scripts/check-deps.sh`: ok (10 crates)
   - `scripts/license-audit.sh`: ALL CHECKS PASSED (643/643 crates, 0 local paths)
   - `cargo clippy -D warnings` (headless crates, `--all-features`, and `net` on `wasm32-unknown-unknown`): pass
   - Headless workspace `cargo nextest run`: **616/616 passed** (7 skipped)
   - `cargo test --doc`: pass
   - `cargo nextest run -p net --features wss`: **40/40 passed** (1 skipped)
   - `cargo nextest run -p harness --features online -E 'binary(join_e2e)'`: **3/3 passed**
   - **INV-2 native vs `wasm32-wasip1` (`wasmtime`):** seeds `1`, `7`, `42` and all 3 golden replays (`ignis_v_volta_apothecary`, `vial_v_ignis_gallows`, `volta_v_vial_v_ignis_apothecary`) byte-identical.
2. **`ARTIFICERS_NO_AUDIO=1 nice -n 10 nix develop .#headless -c cargo nextest run --locked -p agent -p harness`:** **80/80 passed** (3 skipped)
   - `agent`: 45/45 passed (all `bot_terrain` scenario tests + `tactical_seven_slot_plan_time_stays_within_four_slot_baseline` + `map_sizes_obs`)
   - `harness`: 35/35 passed, including `tactical_plays_all_7_slots_and_uses_ultimates` (`[Ignis, Volta, Vial, Geoclast] = [11, 17, 2, 17]` Ultimates) and `tactical_geoclast_bots_use_paint_dome_world_brush_beam_and_quake` (`slot0=2, slot1=5, slot3=11, slot4=5, slot5=2, slot6=13`).
