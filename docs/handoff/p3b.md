# P3b handoff: sim QA2 fixes (N2, N4/F6, N6, N7) and the danger flag

Branch `p3b-sim-maps` (from main 05abebe). SIM_VERSION 8 → **9**. Neon's P3b rulings.

## What changed, where

| Item | Where | Notes |
| :--- | :--- | :--- |
| **N2** turn-start KO | `crates/sim/src/sim/turn.rs` `begin_turn` / `end_turn` | Root cause (QA2 m3 T11→T12): W1 left Chaos at 8 HP; its **own turn-start Burning tick** (`status::turn_start` in `begin_turn`) took it to 0, but the turn was still handed over (`TurnIntro` → `Action` → `Needs::Input`). Now `begin_turn` returns `false` when the turn-start status damage knocks the wizard out: `Knockout` is emitted at once, no `TurnIntro`/`TurnBegan`; `end_turn` loops (bounded by the wizard count) through win check → next seat → `begin_turn`. A KO during Chaos was already resolved in `end_turn` before the next seat. |
| Fire tuning | `content/materials.ron` | Fire 12 → 6 HP/s, Ember 6 → 3 HP/s; Wood burn `flame` 0.06 → 0.04, `ticks` (150, 240) → (180, 255). Lava, Acid, Burning status, Oiled/Inferno unchanged. |
| Per-turn contact cap | contract: `ContactDamage.turn_cap: Option<u16>` (sim `tables.rs`, content `schema.rs`, `compile.rs`; serde default `None`). Logic: `crates/sim/src/sim/actors.rs` `contact_wizards`; reset in `begin_turn`. | Data-driven: Fire and Ember have `turn_cap: Some(20)` in RON. Every capped material shares one per-wizard counter (`Wizard.capped_contact`, hashed/snapshotted with the state) that resets at **every** turn start (any seat's), so in a duel a wizard can take up to 20 on the opponent's turn and 20 on its own. The cap counts damage dealt **after** status scaling (Wet halves, Oiled doubles). Burning cells touch as Fire (`flags.burning_as`), so burning Wood is capped too. A sandbox has no turns, so the cap is off there. Uncapped: Lava, Acid, Electricity, Burning status ticks, Inferno. New helper `status::deal` (damage already scaled). |
| Danger flag | `agent::world::danger()` / `Danger` / `DANGER_PX = 8` (Bevy-free); HUD `crates/client/src/play.rs` (`HudWizard.danger`); observation `WizardObs.danger` (`crates/agent/src/obs.rs`) | In danger = alive and (a burning cell or a material with `contact_damage` within 8 px of the hitbox, the feet row included, Chebyshev) or HP ≤ 25 %. "Hot" is data-driven (`contact_damage.is_some()`), so **Ember and Electricity count as well** as Fire, Lava and Acid. Obs text: `"burning Wood 0 px"`, `"Lava 7 px"`, `"low hp"`; the field is omitted when safe. The LLM rules primer mentions both the cap and `danger`. |
| N7 Drowned Apothecary | `crates/content/tests/starter_maps.rs` `drowned_apothecary()` | Neon's coordinates, with one change: the upper-shelf Acid flask is at **x 84, not 92**. At 92 its crystal body (x 88..97) cut the lower shelf's rope (x 94..96), leaving a floating rope segment. Duel pair 0 `[126, 127]`. |
| N6 Gallows Bridges | `gallows_bridges()` | Outer spire (i == 0) filled from x 0 to the spire's right flank for every row, Bedrock root from x 0, cairn `rect(4, 134, 12, 144)`, pair-1 spawn `[36, 143]`. Inner gorges unchanged. |
| Golden corpus | `tests/replays/*.json` | Re-recorded once for SIM 9. |

## Tests added

- `sim/tests/scenarios.rs::a_turn_start_status_ko_is_resolved_before_the_turn_is_handed_over`
  (overcast → Burning → seat 1 times out → seat 0's turn-start tick KOs it). It fails on the
  pre-fix `turn.rs` ("the KO'd wizard's seat was asked to act") and passes after.
- `sim/tests/scenarios.rs::capped_contact_damage_stops_at_the_cap_each_turn` (capped plate: 20
  per turn and reset next turn; an uncapped plate keeps going).
- `agent/tests/agent.rs::danger_flags_hot_terrain_within_eight_px` (Lava 7 px away: danger,
  `"Lava 7 px"`; 9 px away: none).
- `content/tests/starter_maps.rs::apothecary_mortar_reaches_the_opponent_on_turn_one` (the best
  full-power Brimstone Mortar between 40° and 50° lands 13 px from the foe, at 43°; limit 16).
- `content/tests/starter_maps.rs::gallows_outer_spires_leave_no_edge_pocket` (cells at
  x 9 / 503, y 159..172 are solid; edge columns solid from y 144).

## Gotchas

- The map generator is a test: `BLESS=1 PREVIEW=1 cargo nextest run -p content --test
  starter_maps` rewrites `content/levels/*.png` and writes previews to `target/level-previews/`.
- A skipped turn does not count: `TurnState.turn` is rolled back, so `turn` stays "turns
  begun" and the harness's one-hash-per-turn invariant holds. In a duel a skip always ends the
  match.
- `danger` scans a ~24×31 cell box per wizard per call; this is cheap, but don't call it per
  cell.

## P3c follow-up (SIM_VERSION 9 → 10)

Branch `p3c-contact-fixes` (from main 01e4888). Fable's two `contact_wizards` defects, plus
Neon's multi-wizard turn-start KO ruling.

| Item | Where | Notes |
| :--- | :--- | :--- |
| Spent cap hid an uncapped hazard | `crates/sim/src/sim/actors.rs` `contact_wizards` | The winner is now picked by **effective** rate: a capped material whose cap is spent (`capped_contact >= turn_cap`, outside Sandbox) counts as 0, so Ember-at-cap + Acid deals Acid. The cause/kind/cap are taken from the same winner. |
| Status scaling rounded contact Burn to 0 under Wet | same | Statuses scale the per-second rate before it goes into `contact_acc` (`scaled(hps)`), and the per-tick damage goes straight to `status::deal` in both branches. Wet Lava ≈ 15 HP/s (was 0), Oiled Lava ≈ 60 HP/s, Wet Electricity 120 HP/s (2 HP/tick). The cap still counts post-scaling damage. `status::hurt` is no longer used for contact. |
| Turn-start KO falls through to the seat's next wizard | `crates/sim/src/sim/turn.rs` `begin_turn` | If the rotation's wizard dies to its own turn-start status damage, the seat's next living wizard (rotation order) takes the turn, with its own mana/hover/turn-start damage; bounded by the seat's wizard count. The seat is skipped (`false`) only when none survive; `end_turn`'s win check is unchanged. Round/`done`, wind and the cap reset happen once per seat turn. Rotation advances past the wizard that actually plays. Relay `TurnHash.next_seat` comes from `Needs::Input(seat)` (`proto/src/lockstep.rs` `settle_hash`), so it reports this same seat: no change needed. |
| Golden corpus | `tests/replays/*.json` | Re-recorded once for SIM 10. |

Tests (all in `sim/tests/scenarios.rs`; each failed before its fix and passes after):
`a_spent_contact_cap_does_not_hide_an_uncapped_hazard` (was: 0 Corrode after the 20 Burn),
`wet_halves_and_oiled_doubles_contact_burn` (was: Wet lost 1 HP in 2 s),
`a_turn_start_ko_hands_the_turn_to_the_seats_next_wizard` (was: no `TurnBegan` for seat 0's
squadmate; the seat was skipped). `status::tests::wet_halves_burns_and_doubles_shocks` unchanged
and passing.
