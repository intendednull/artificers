# Library notes: Sonnet Floorplay (sonnet-09, round 2)

## What the checker showed
(Level range, one target that only passes, gaps of 100 and 220 px.)
- **Obvious pick:** lava. `brush:Lava` (3 points) did 172 damage in the first turn against 120 health, and lost
  0 own health in the at-your-feet test. `liquid:Lava` (3 points) did 159, but lost 164 at the caster's feet.
  `ball volcano` (8 points) did 178.
- **Second obvious pick:** `ball transmute:Gunpowder explosive` (9 points, 3 turns) did 145. With two
  `cooldown_up` (17 points) it waits 1 turn.
- All seven of my final slots did 135 or more at both gaps.

## What looked pointless
- `ball straight pulse explosive` measured 14 damage, with or without extra Range.
- `ball on_impact volcano` measured 14.
- `line trail element:Lava` draws a warning that Trail adds nothing.
- Paying for extra delivery parts on lava, when the 3-point version already kills in this test.

## What I wanted and couldn't make
- A defensive spell. The guided script only casts at opponents, so there is no way to answer a lethal opener.
- A way to test a spell on a real map with cover, wind or low gravity. All my measurements are on flat stone.

## What confused me
- A Brush whose listed reach is 272 px still made the script walk 128 px at a 220 px gap.
- `farthest_px` stayed at 192 for that Brush after I added more Range, although `stats.px` rose to 370.

## What I guessed (not measured)
- That `"stand": [240, 400]` keeps me out of short lava without spoiling my own shots.
- That different paths (fan, homing, flat, lob) will find a shot past different terrain.
- My `lift` and `power` preferences, `near: 150` and the list order.
- That Gunpowder transmutation works as well on real terrain as on level stone.
- That matches will mostly go to whoever lands the first lethal cast.

## What I most want to see
Lava and Gunpowder kills from full health reconsidered, so a duel lasts long enough for spell choice and
positioning to matter. After that, a checker option to run a spell on a named map.
