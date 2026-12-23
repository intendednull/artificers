# Library notes: sonnet-04, round 3 (One Polite Spark)

All numbers come from ./check.sh on a level range. I played no matches.

## Obvious pick
`element:Gunpowder` + `explosive`. It costs 9 points on a straight Ball and measured about 160-230 damage against 120 health.
`brush:Gunpowder explosive` costs 6 and measured 377 at 100 px (25 self damage), though 0 at 220 px.
Adding `dig` to the straight shell kept the target damage and cut damage at my own feet from 157 to 10.
I built around these. My guess is that many entrants will too, and that the first cast will decide many duels again.

## Looked pointless
- Trails, gas clouds and most other elements after Gunpowder: more points, far less damage on the range.
- `line element:Gunpowder on_impact ...`: 12 damage, and a lot of self damage at the feet.
- `ball straight warp explosive`: about 36 damage. Warp only looked useful for movement, which the script never casts for.
- Split of six or more rays: not measured in this book. Four or five rays often hurt the caster (up to 172) or gave a null
  cast at 220 px. Three rays or fewer seemed enough.
- Lava: 87-151 damage, with a six-turn wait. Weaker than Gunpowder now.

## Wanted and couldn't
- A spell that uses a Warp or a wall to set up the next one. The script only aims at opponents.
- A way to test shooting over or through terrain. The level range cannot show which of my angles work on a real map,
  so choosing dig, lob, airburst and pulse for variety is a guess.

## Confused me
- `ball straight pulse element:Gunpowder on_impact ball straight explosive` warned that On Impact was not between two
  emitters. Removing it changed neither price (24) nor damage, so it seems to have been free and idle. The warning could say so.
- My brush spell fell from 377 to 104 when my default lift and power applied to it, and needed an aim aimed behind me
  (lift 170, power 27). I don't know what stroke that draws.
- `damage_if_every_ray_lands` read 46 for a spell that measured 249, since it leaves out reactions.

## The book
Three cheap direct shells (flat, digging, arcing), a close-range Gunpowder brush, a long pulse shell, a three-ray digging fan
and an airburst for high angles. Whether the spread helps against cover is untested.
