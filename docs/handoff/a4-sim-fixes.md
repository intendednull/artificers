# Handoff: A4 sim + map fixes from bot QA (branch `a4-sim-fixes`)

Author: A4 implementer (Opus). `SIM_VERSION = 5`.

## Fixes
1. **Duel spawns mirrored (data only, no sim change).** `Sim::new` hands out `level.spawns` in
   wizard order; the starter-map generator listed both left spawns first, so a duel put both
   wizards on the left half. `mirrored_spawns` now emits mirrored pairs `[L0, R0, L1, R1]`;
   both maps re-blessed. Gallows duel: (36,149) vs (476,149); Apothecary: (34,169) vs (478,169).
   - Chosen over a team round-robin in `Sim::new`: no behaviour change, no new rule for UGC
     maps; the ordering is the map's job. 2v2 with seats alternating teams also takes whole pairs.
   - Tests (`content/tests/starter_maps.rs`): each consecutive pair (2k, 2k+1) is a left/right
     mirror with the left first; a duel built through `local_start → resolve → Sim::new`
     starts one wizard per half at mirror-image spots.
2. **Burn stacking.** Standing in burning oil re-coated the wizard (Oil 10/tick, threshold 30)
   and every fresh coat burst into another Inferno. Now `status::ignite` gives no burst to a
   wizard already Burning (the coat still burns off), and `status::stain` keeps oil from coating a dry
   wizard on a tick it touches fire. Napalm Brush at own feet, 1 200 ticks:
   122 Burn / 5 bursts → 59 / 1. Tests: `a3_spells::napalm_at_own_feet_bursts_into_inferno_once`
   (≤ 1 burst, ≤ 24 + 2 × 12 HP/s), `status::tests::inferno_bursts_once…` (patchy burning oil).
3. **INV-6.** In `drowned_apothecary` the lava tide trapped a wizard in a 5 px pocket under the
   end of the metal drain pipe. Lava met water there and set a stone crust through its hitbox.
   Lifting straight up hit the pipe, so the wizard stayed stuck. `Sim::unstick`:
   1. Lift straight up ≤ 24 px (unchanged).
   2. If that fails and the wizard is inside solid terrain, step ≤ 24 px to either side, towards
      the map centre first, and as far up.
   3. If that fails too, rise 24 px a tick through the rock.

   Powder raining through a hitbox still only lifts straight up. Tests:
   `sim/tests/scenarios.rs::{buried_under_an_overhang_steps_out_sideways,
   encased_wizard_rises_out_of_the_rock}` (both fail on the old code). Seeds 1/10/17 on main's
   maps no longer trip INV-6. `harness/tests/bots.rs` fails on INV-6 again.
4. **`StatusApplied` repeats.** The emitter was already crossing-only. The repeats were real
   crossings from the burning-oil consume/re-coat cycle (Oiled announced 5×, 48× after the burst
   gate alone). Fix 2's burn-off stops them (1×). Test:
   `status::tests::burning_oil_does_not_coat_or_reannounce`.
5. Golden corpus re-recorded for `SIM_VERSION` 5.

## Bot sample before/after (`artificers-cli run`, seeds 0–19, 4 pairings × 2 maps = 160 per build; rustc 1.97.1 (8bab26f4f 2026-07-14))
`main` a2a14b3 vs this branch. W1 = seat 0. "Early RO" = matches with a ring-out on T1/T2.

| map, p1:p2 | before W1/W2/draw, early RO | after W1/W2/draw, early RO |
| :--- | :--- | :--- |
| apothecary easy:easy | 4/16/0, 0 | 5/13/2, 0 |
| apothecary easy:tactical | 4/16/0, 0 | 0/19/1, 0 |
| apothecary tactical:easy | 19/1/0, 0 | 18/0/2, 0 |
| apothecary tactical:tactical | 10/10/0, 0 | 0/1/19, 0 |
| gallows easy:easy | 7/13/0, 4 | 12/7/1, 0 |
| gallows easy:tactical | 0/20/0, 10 | 1/19/0, 0 |
| gallows tactical:easy | 14/5/1, 5 | 20/0/0, 0 |
| gallows tactical:tactical | 1/17/2, 10 | 14/5/1, 0 |
| **total** | **59/98/3, 29 (36 % of Gallows)** | **70/64/26, 0** |

## Open / backlog
- UGC maps: nothing checks that a user map's spawn order is fair. Consider making the editor
  place spawns as pairs, or warning when spawns 0 and 1 sit on the same half (contract: `LevelRule`).
- Fire contact damage is capped by the hottest touching cell (12 HP/s fire, 30 HP/s lava), not
  stacked per cell. Oiled doubles it only while a coat is on, which burning oil now prevents.
- Tactical mirrors: on Apothecary 19/20 now draw (perfectly mirrored starts → near-symmetric
  play until sudden death); on Gallows seat 0 wins 14/5 (first-mover edge, or the deliberately
  asymmetric gallows). Bot/balance question for E/Neon, not a sim bug.
- The unstick search costs up to 1 225 hitbox probes per tick for each wizard buried in solid
  terrain (bounded; only while buried).
