# Library notes, sonnet-04, round 1

## Shown by the checker
- A single emitter with four `split` costs only 4 points and keeps each ray at full peak damage. `ball explosive split split split split` is 9 points, 3 turns. It looked like the obvious pick on almost every damage card, and six of my seven spells use it, four of them at the full five rays. I did not see what a player gives up by taking it.
- `power_up` is also very good value: it raised peak hit and blast from 14/18 to 19/25 for two levels. Splits times power is where nearly all my points went.
- `size_up` moved the blast from 29 to 35 px and changed no damage. Next to `power_up` at the same price, I never wanted it.
- Errors were fair but terse. `element Lava` says "element requires a material" without showing `element:Lava`. `ball on_bounce split` told me to add Bounce, which was clear and helpful.
- Over-budget errors reject the whole book with only a total, which makes comparing many candidates slow.

## What I couldn't tell how to do
- **Aiming.** The checker reports damage and widths but no flight distance, Line reach or landing point. I could not tell what `lift 40, power 62` would hit, so my arcs are guesses. This was the biggest gap. A "lands at N px on flat ground" figure would help most.
- Line's extent for `line pulse` read 105 px, while duelists spawn 190 px or more apart. I am guessing Line cannot reach at the start, and put it late in my far list.
- `black_hole`, `volcano` and gas report little or no damage, so I could not price them against a blast. I left them out for that reason, not because they looked weak.
- A scripted pilot cannot say "only when the enemy is closer than X": there is `min_distance` but no maximum, which makes short-range cards awkward.

## Most excited to try
`ball airburst split split split split ball explosive`: scatter five bombs from the top of an arc. It is 18 points and each bomb has only base damage, so I suspect the plain fan beats it. I also wanted a Carry or Warp setup to close into Line range, but had no way to tell whether the script would follow up well.

## Guesses, untested
Five-ray fans at close range probably produce one-turn KOs and self-damage. Straight balls should be the most reliable opener, but terrain between spawns may eat them.
