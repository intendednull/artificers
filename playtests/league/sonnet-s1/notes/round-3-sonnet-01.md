# Library notes: sonnet-01, round 3

Everything "measured" below is from `check.sh` on a level stone range. No match was played. Terrain, wind and aim shake are untested.

## Obvious pick
- Big unlimited Split with Explosive. Measured: 13 rays add up to 416, but one-stage fans cost the caster 90–230 health in most casts, and at 220 px most found no shot.
- What worked instead was a second emitter: send one Ball, then burst where it lands. `ball on_impact ball explosive split split split` (17) did 137–170 with no self-damage.

## Stronger than expected
- Gunpowder as a first stage. `brush:Gunpowder on_impact gas element:Fire` (15) measured 254/250. `ball element:Gunpowder on_impact ball explosive` (16) measured about 170–220. My guess is that this is underpriced next to direct blasts.

## Looked pointless
- Lingering damage as a main attack: after SIM 37, Volcano and lava measured about 100–155 over three turns, which misses or barely makes a one-turn kill.
- `sticky short_fuse explosive` without a second emitter did 14. The checker warns correctly that the runes are idle.
- `line` as a second stage after Gunpowder did 0–44.
- Cooldown Up: with seven ready slots and matches ending early, I saw no reason to buy it.

## Wanted and couldn't
- `liquid:Gunpowder` (invalid binding).
- Seven killers: they average over 14 points, so slot 7 is a free Ball.

## Warp and six-ray Split
- I priced one Warp recipe in an early batch that went over budget, so it was never measured. I can't judge it.
- Six or more rays: worth it in a second stage (8 rays, 24 points, 246/261), but more than a kill needs.

## Confusing
- A null cast gives no reason (no shot, unsafe, or out of reach).
- Brush results swing widely with preferred lift and power, sometimes from 250 to 0.
- Some brush casts walk 128 px and aim at lift 173.5.
- Checker bug, reproduced: a seven-spell book whose spells cost 11, 13, 15, 17, 17, 16 and 18 when priced alone or in smaller books (the six-spell prefix totals 89) is reported as 79 points once the seventh is added, priced 11, 9, 11, 13, 9, 12, 14, with no error or warning. It should cost 107. Every spell with 8 or more Splits lost the value of 4 or more of them. A book at 146 points was correctly refused.

## Guesses
That these spells hold up on real maps, under shake, and at gaps other than 100 and 220. The order puts the Ball deliveries first because I expect them to depend less on nearby terrain than the brush ones.
