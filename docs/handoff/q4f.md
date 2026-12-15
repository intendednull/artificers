# Q4F handoff: round-4 playtest fixes (Q4-1–Q4-8)

Branch `q4f-fixes` (from `main` `20778fd`). Single `SIM_VERSION` bump **11 → 12** (`PROTO_VERSION` stays **3**); golden corpus under `tests/replays/` re-recorded once at the end.

## Commits

- `b93f946` — `sim, content: SIM_VERSION 12 for QA4 fixes (Q4-1, Q4-5, Q4-6, Q4-8) + golden corpus`
- `f383fe6` — `agent, harness: QA4 fixes (Q4-2, Q4-3, Q4-4, Q4-6, Q4-7, Q4-8) + tests`
- (this commit) — `docs: Q4F handoff (QA4 fixes Q4-1..Q4-8)`

## What changed, where

| Item | Status | Where | Notes |
| :--- | :--- | :--- | :--- |
| **Q4-1** (major) Turn-1 heavy alpha strike | **fixed** | `crates/sim/src/sim/turn.rs`, `docs/playtest/rules-primer.md` | In `start_turns()` for non-Sandbox matches, every wand with base `wand_cooldown(pts) >= 3` starts at `cd = 1` (all others `0`; Sandbox stays `0` everywhere). Existing `end_turn` decrements by 1 at the end of each wizard's own turn, so heavy wands (`Brimstone Mortar`, `Thunderhead`) show `1 turn left` on Turn 1 and are ready on Turn 2. |
| **Q4-2** `blink_step` reports pre-teleport coords & skips fall warning | **fixed** | `crates/agent/src/control.rs` | Added `pending_swift` to `Controller` (no signature change to `observe`, leaving `crates/client` untouched). On the post-tick `input()` call, updates the swift `StepReport`'s `ended_at` and `moved` with post-teleport `me.pos` (appending `" (blocked: did not move)"` if a blink did not move). Both `preview --plan` and `act` now show the real destination and trigger `preview_fall_risk()` when blinking airborne over a drop. |
| **Q4-3** `artificers-cli match preview` misreports `airburst` (`Thunderhead`) | **fixed** | `crates/harness/src/matchcmd.rs` | Added `wand_root_trigger()`. When `p.impact.is_none() && !p.instant` and the path ends early (or a +1 tick probe confirms termination at `p.path.len()`), `preview_text()` prints `airburst after {n} ticks at [x, y] (triggers {payload} downward)` (or `timed fuse fires after {n} ticks at [x, y] ...`) instead of `"no impact within {ticks} ticks ... flies on"`. Zero contract changes in `sim`. |
| **Q4-4** `--detail brief` `YOUR OPTIONS` `cd` collision | **fixed** | `crates/harness/src/matchcmd.rs`, `docs/playtest/rules-primer.md` | Unified wand & swift cooldown formatting across `brief`/`standard`/`full` as `cooldown <base> · READY` / `cooldown <base> · <N> turn(s) left` / `used this turn` (never abbreviating base cooldown to `cd`). Omitted the redundant 2-line worked `example` in `--detail brief` (matching the existing `steps:` skip) so dense brief observations stay comfortably under 800 tokens (~650 typical, <760 dense). |
| **Q4-5** Brush nozzle + Ignis Wand 4 (`Napalm Brush`) | **fixed** | `crates/sim/src/sim/spell.rs`, `crates/sim/src/sim.rs`, `content/spellbooks/ignis.ron`, `crates/content/src/tests.rs`, `docs/playtest/rules-primer.md` | Raised `BRUSH_START` 7 → **22** px and locked `(b.ox, b.oy)` / `(b.dx, b.dy)` at launch in `step_brush` (removing live-follow and the unused `aim` arg). Updated Ignis Wand 4 (keeping name `"Napalm Brush"` for Q4F; SB-1 renames to `"Powder Brush"`) to `[triple_cast, material_brush[Gunpowder], timed_fuse, spark_bolt]` (7 pts / 2 CD; Ignis total 22/28, ladder 0/0/3/2) per Neon's follow-up ruling after testing showed flat-ground `Oil` (`flow: 5`) backflowed onto a retreating caster faster than walk speed. Also changed `spark_burst()` to ring order (`ring 0..=2`, nearest first) so `spark_bolt` impacts on Gunpowder reliably place Fire adjacent to the pile rather than floating off from `dy = -2`. |
| **Q4-6** Non-active wizard KO during Intro / early Action | **fixed** | `crates/sim/src/sim/turn.rs`, `crates/harness/src/matchdir.rs` | Generalized `removal_decides()` → `match_decided()` (≤ 1 standing team in play). In `needs_now()` and `step_turn()`: `Action` immediately enters `TurnResolve` when decided; `TurnIntro` enters `TurnResolve` on `turn == 0` (emitting `TurnHash { turn: 0, next_seat: None }`) and on `turn > 0` rolls back `turn -= 1` and finishes directly (`resolve_deaths`, `clear_removed_seats`, `win_check`) so Turn `t-1`'s pending Lockstep hash settles cleanly with `next_seat: None` and `trail.len() == turns`. `matchdir.rs` uses `turn.max(turn_before)` for `settle_note` on aborted TurnIntro. |
| **Q4-7** Direct crater gunpowder secondaries ungrouped / attribution | **fixed** | `crates/agent/src/events.rs` | Preserved tech §3.2 `sim` attribution (`secondary_chain_blast_inherits_by_seat`). In `EventLog::push_one`, each `Impact` consumes at most one primary `Explosion` within Chebyshev ≤ 2 px; additional same-tick explosions (crater gunpowder secondaries) merge into the turn's `N chain explosions` summary alongside CA-ignited blasts and set `in_chain_blast = true` so damage labels print `Blast (chain reaction blast, by seat N)` consistently alongside `Blast (chain reaction blast)`. |
| **Q4-8** Silent 15-px upward shift & Intro Burn after `T1 settled` | **fixed** | `crates/sim/src/sim/actors.rs`, `crates/harness/src/matchdir.rs` | Root-caused via tick-by-tick replay of `playtests/r4-m1-neon-vs-tactical-apothecary` (ticks 388–450 on SIM 11): falling `Ember` (`Phase::Powder`) pixels from the burning wooden pillar overlapped W1's left column, and `unstick()` ran `(1..=UNSTICK_PX).find(...)` before checking `overlaps_solid()`, teleporting grounded W1 up to 9 px straight upward per grain (`[100, 110] → [100, 94]`, `grounded: false`). Fixed `unstick()` so powder-only overlap only steps up `1..=STEP_UP` when all overlapping powder cells are settled at the feet (`y >= py + H - STEP_UP` and supported below); loose/falling grains never levitate wizards. The 6 Burn during `T2 TurnIntro` is genuine 60 Hz contact damage from the adjacent burning pillar. Also widened `settle_note`'s airborne check from `vy > 0` to `vy != 0`. |
| **Bot N6** Tactical pocket repeats | **fixed** | `crates/agent/src/bot.rs` | In `tactical()`, require `v > baseline` instead of `v >= baseline` so a trapped Tactical bot with no safe reposition passes instead of firing identical 0-damage wall shots every turn (`bots::mirrors_and_passers_terminate` green). |

## Before / after lines per finding

- **Q4-1** (`gallows_bridges` seed 42, Ignis vs Volta, Turn 1):
  - Before: `wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone], cd 3, READY` (allowed 70 HP Turn-1 mortar alpha strike).
  - After: `wand 3: heavy_mortar + lobbed_bomb + on_impact + flask[Brimstone], cooldown 3 · 1 turn left` and attempting to cast it returns `REJECTED (nothing was applied; the match is unchanged): step 1: wand 3 is on cooldown for 1 more turn`.
- **Q4-2** (`gallows_bridges` Volta `blink_step` `preview --plan` & `act`):
  - Before: `2. swift ok: blink_step at 140.0° power 100% (ended at [372, 117], moved [+0, +0])` (no fall warning).
  - After (`preview` at `70°`): `1. swift ok: blink_step at 70.0° power 100% (ends at [167, 49])` followed by `WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss); your retreat will try to reach footing first`.
  - After (`act` at `45°`): `1. swift ok: blink_step at 45.0° power 100% (ended at [195, 66], moved [+53, -53])`.
- **Q4-3** (`gallows_bridges` Volta `Thunderhead` `artificers-cli match preview --wand 4 --aim 30 --power 0.60 --ticks 120`):
  - Before: `no impact within 120 ticks (2.0 s); the shot flies on from the last point`.
  - After: `airburst after 72 ticks at [474, 17] (triggers flask[Water] downward)`.
- **Q4-4** (`artificers-cli match observe --detail brief` `YOUR OPTIONS`):
  - Before: `swift: blink_step, cd 2, cd 2 left` / `wand 3: ..., cd 3, on cooldown 2 more turn(s)`.
  - After: `swift: blink_step, cooldown 2 · 2 turns left` / `wand 2: triple_cast + flask[Water], cooldown 1 · 1 turn left` / `wand 4: spark_bolt + airburst + flask[Water] + on_impact + lightning_arc, cooldown 3 · READY` (~650 tokens).
- **Q4-5** (`gallows_bridges` seed 1, Ignis Wand 4 `Napalm Brush` at `15°` with `retreat: "flee"`):
  - Before: `T1 W1 is now Oiled` → 54 self-damage (`24 Burn (Inferno)` + `20 Burn (touching Fire)` + `10 Burn (Burning)`).
  - After: `T2 impact [201, 129] on Gunpowder` → `T2 71 chain explosions r6 between [160, 119] and [201, 131] (explosive material set off by fire, sparks or a blast)` → `T2 W1 retreated [142, 119] -> [70, 138]` → `T2 settled: W1 at [70, 138] hp 120; W2 at [370, 119] hp 120` (0 self-damage).
- **Q4-6** (`crates/sim/tests/scenarios.rs::q4_6_non_active_ko_in_intro_or_action_ends_decided_match_promptly`):
  - Before: fatal world damage to non-active W1 during TurnIntro/Action let W2 enter and play a full dead Action turn before `TurnResolve`.
  - After: `TurnIntro` and `Action` terminate immediately upon non-active KO with `MatchEnded` (`Needs::Finished`), zero dead `Action` phase entered, and Lockstep `TurnHash` trail aligned.
- **Q4-7** (`gallows_bridges` seed 12, Round 2 Brimstone Mortar into `[168, 124]` gunpowder crate):
  - Before: 4+ separate `T3 explosion r6 at [...]` lines before a separate CA `chain explosions` summary.
  - After: `T3 impact [157, 126] on Dirt`, `T3 explosion r14 at [156, 125]`, `T3 11 chain explosions r6-7 between [148, 116] and [168, 134] (explosive material set off by fire, sparks or a blast)` (0 ungrouped `explosion r6/r7` lines).
- **Q4-8** (`crates/sim/tests/scenarios.rs::q4_8_falling_powder_does_not_levitate_grounded_wizard`):
  - Before: falling `Ember` grains crossing a grounded wizard's hitbox teleported the wizard upward up to 9 px/tick (`[100, 110] → [100, 94]`, `grounded: false`).
  - After: grounded wizard stays at its original `y` (`grounded: true`) while falling powder rains past, while settled powder at the feet still steps up cleanly (`1..=STEP_UP`).

## Tests added / updated

- `crates/sim/tests/scenarios.rs`:
  - `q4_1_heavy_wands_start_on_cd_1_in_matches_and_0_in_sandbox`
  - `q4_6_non_active_ko_in_intro_or_action_ends_decided_match_promptly`
  - `q4_8_falling_powder_does_not_levitate_grounded_wizard`
- `crates/content/src/tests.rs`: updated `every_shipped_spellbook_validates_with_cd_costs` for Ignis `22/28` (`0/0/3/2`).
- `crates/content/tests/a2_scenarios.rs`: updated `ignis_mortar_kills_and_wins` for Q4-1 Turn-1 `cd 1` on 3-CD mortar.
- `crates/content/tests/a3_spells.rs`:
  - `q4_5_napalm_brush_fans_three_streams_and_does_not_oil_or_burn_retreating_caster` (3-way Gunpowder fan + chain detonation + 0 self-damage on flat floor, plus launch-locked liquid Water brush from a ledge + retreat with 0 Wet)
  - Updated `ignis_napalm_brush_paints_oil_then_lights_it` (Gunpowder fan + explosions) and `napalm_at_own_feet_bursts_into_inferno_once` (uses explicit Oil brush wand so the A4 Inferno once-per-ignition invariant stays tested).
- `crates/agent/src/events.rs`: `q4_7_crater_gunpowder_secondaries_group_with_ca_chain_blasts_and_attribute_consistently`.
- `crates/agent/tests/agent.rs`: updated `illegal_casts_are_reported_not_sent` and `wand_blast_radius_matches_sim_explosion_radius` for Q4-1 Turn-1 `cd 1`.
- `crates/harness/tests/match_cli.rs`:
  - `q4_2_blink_step_reports_destination_and_airborne_fall_warning`
  - `q4_3_preview_reports_airburst_at_apex`
  - `q4_4_brief_options_cooldown_unambiguous_and_within_budget`
  - `q4_7_crater_gunpowder_secondaries_group_consistently`
  - Updated `r2_causal_status_damage_and_pre_landing_moved_on_m1_log` for Q4-5 `BRUSH_START = 22`.

## Verification

`rustc 1.97.1 (8bab26f4f 2026-07-14)`:

- Re-recorded golden corpus once:
  `CARGO_TARGET_DIR=$HOME/.cache/artificers-target/q4f $CARGO_TARGET_DIR/debug/artificers-cli replay record-corpus tests/replays`
  → recorded `tests/replays/ignis_v_volta_apothecary.json`, `tests/replays/vial_v_ignis_gallows.json`, `tests/replays/volta_v_vial_v_ignis_apothecary.json`.
- Full headless CI:
  `CARGO_TARGET_DIR=$HOME/.cache/artificers-target/q4f CI_HEADLESS=1 CI_JOBS=3 nice -n 10 scripts/ci.sh`
  → **`=== ci: all green`** (fmt, `check-deps: ok (10 crates)`, clippy `-D warnings` on all headless crates + `--all-features` + `net` on `wasm32`, all headless nextest + doctests + `net --features wss` + `join_e2e`, INV-2 native vs `wasm32-wasip1` identical on seeds 1/7/42 and all 3 golden replays:
  - `tests/replays/ignis_v_volta_apothecary.json`: `82 samples identical, final 4920 afa41856cf84fe52`
  - `tests/replays/vial_v_ignis_gallows.json`: `100 samples identical, final 6000 991fe820c90694ee`
  - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: `100 samples identical, final 6000 0a9592e34d39dab1`).

## Follow-up for PM on merge to `main`

- **`crates/client/src/elements.rs:343`** (out of Q4F scope — mobile tracks own `crates/client`): has `assert_eq!(wand_element(&t, ignis, 3), c_oil(), "Napalm Brush");` which will need updating for Ignis Wand 4's `Gunpowder` binding (e.g. `c_gunpowder()` or matching `wand_element` output for `[triple_cast, material_brush[Gunpowder], timed_fuse, spark_bolt]`) when merging `q4f-fixes` into `main` before full-workspace client CI.
