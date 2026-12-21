# Powderwright: notes from building the book

I played no matches. "The checker showed" below means prices, cooldowns, warnings and stats. Anything about how shots behave is a guess.

## What I couldn't do or couldn't tell
- **Aim a lob.** Airburst looked great for a bombing run over the central terrain, but nothing tells me how far a given power and lift carries, how far the apex is, or whether lift is measured from the horizontal or from the line to the enemy. I gave up and went all flat `straight` shots. A range table, or a predicted landing point in check.sh, would open up airburst, lob and weightless.
- **Judge Split.** There is no fan angle or ring speed, so I can't tell whether five rays mean five hits or one.
- **Reach volcano and black hole at a distance.** I expected `on_impact volcano`. The checker says triggers sit between two emitters and volcano must follow an emitter, so it becomes `ball on_impact ball volcano` (21 points against 12 for `ball volcano`). The card says "Erupt periodically at the target", which reads like a payload. I dropped both.
- **Price a combo.** Stats are per ray and show nothing for terrain or liquid effects. `liquid:Lava` shows blast 0 and hit 14, which is just the carrier Ball.

## Obvious picks and pointless-looking cards
- **Split looked like the obvious pick**: 1 point per ray at "full Power", while Power Up is 2 points for +20%. Five of my seven spells use it.
- **`ball straight explosive`** looks like the default base: it ignores wind and gravity, so it is the only shot I could trust blind.
- **Cooldown Up** looked poor value: on a five-ray Split Ball it cost 4 points to go from 4 turns to 3 (checker). My guess is that seven slots rarely run dry, so I skipped it.
- **`trail`, `pulse`**: pulse needs a payload, which the card doesn't say ("Release every 40 px" reads as standalone). The checker's error fixed that.
- `airburst`, `lob`, `homing_drift`: hard to value without trajectory information. I took homing as insurance on one slot.
- The `when_near` and `on_expire` traps sounded fun, but I couldn't tell how long a turn-based opponent would stay near them.

## Most excited to try
**Powder Keg** (`ball straight transmute:Gunpowder on_impact ball explosive split_ring split_ring`): turn the ground under the target into gunpowder, then burst a ring into it. I'm guessing the blast lights the powder and chains. It is my most expensive spell (22, 7 turns), and the checker can't say whether it works.

Second was Oil gas, then a Fire blast, but the two-trigger version priced at 32, too much for one of seven slots.
