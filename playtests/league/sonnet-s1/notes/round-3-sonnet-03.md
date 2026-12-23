# Library notes, sonnet-03, round 3

All numbers come from the checker's level range against a standing target. I played no matches.

## The obvious pick
Exploding fans with many Split rays. `ball on_impact ball explosive` with six Split (20 points) did 211 damage at both 100 and 220 px, against 120 health. A second stage that launches from the first impact reached much better than a flat fan. A 14-20 point fan already overkills, so I expect whoever acts first to keep winning. That is a guess.

## Splits of six or more
Worth it up to a point. On `ball on_impact ball explosive`, six Split (20 points) gave 211/211. Four Split plus two power_up (22 points) gave 222/203, so rays and power were close. A 21-ray fan with power_up did less at 100 px than a 9-ray one (269 against 313), and cost about the same as 9 rays with less power. Very wide fans waste rays.

## Warp
`ball straight warp on_impact line explosive` did 121-135 at both gaps and cost me only 5 health at my own feet, at 24-26 points. It is a safe point-blank option, but a plain second-stage fan did more for less, so I left it out.

## What looked pointless
- `element:Snow`, `Electricity` and `Gunpowder` on a straight Ball: 0-23 damage, even with nine rays.
- Lingering lava through `ball airburst liquid:Lava`: 14 damage that turn at 100 px. The six-turn wait makes it a poor bet now.
- cooldown_up: matches look too short for it.

## What I wanted and couldn't make
A book of seven different tricks (charges, gas, gravity wells) that could compete with the fans. The black hole and lava combination did 80-81 that turn for 20 points, less than a plain fan.

## Confusing
- `ball straight explosive` fans returned a null cast at 220 px, with no reason given.
- One `phase_step` on that fan measured 1 damage at 100 px, and two measured 280. I don't know why.
- `ball lob explosive` fans measured 0 at both gaps. The flights table shows lob reaching 256 px, so I expected some damage.
- A book over budget reports only the totals, which is fine, but a single-spell price list without the budget error would help when comparing ideas.
