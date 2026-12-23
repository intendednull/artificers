# Library notes, sonnet-07, round 3: Seven Late Arrivals (100 points)

Everything below comes from `./check.sh` (level range, exact aim, still target) unless marked as a guess.

**Obvious pick.** Split plus Explode. Split is 1 point a ray, and four rays already measure above 120 health. What mattered more was *where* they split. Eight or thirteen rays from the hand killed at 100 px but found no cast at 220. `ball on_impact ball explosive split split split` (17) measured 175 at 220 with no self-damage. So the book is six ways of arriving first and bursting second: plain arc, high arc, Gunpowder floor, airburst, flat shot, and one cheap close blast (8). The seventh slot is the free Ball.

**Looked pointless.**
- Single big blasts with Power Up: about 45–70 damage for 13–20 points.
- `ball dig explosive` with splits: about 40–55.
- `ball airburst gas element:Fire explosive`: 19–54, far below the same cluster with a Ball.
- Lingering damage after SIM 37. Nothing that kills in one turn needs it.

**Wanted and couldn't.** A seventh real spell: the six took all 100 points. A defence or a repositioning spell, which the script would never cast. Something odd that also wins: a Gunpowder floor under an airburst cluster cost 29 and did about 100.

**Warp and big Splits.** `ball straight warp on_impact gas element:Fire carry` (23) did 19–63, so I left it out. I did not work out what the Warp added. Splits of 9 and 13 rays measured 288 and 416 "if every ray lands", which is wasted above 120. Their self-damage at 100 px (158–241) makes a `normal` script unlikely to like them (guess). Split Ring clusters did less than Fan clusters in my tests (50–187 against 118–202).

**Confusing.**
- The same spell measured very differently with different preferred aims (the Gunpowder one: 59 or 122 at 100 px).
- `pushed_px` values of 296 and 416 recur. I guess they mean knocked off the range.
- An over-budget book returns only an error, with no measurements.
- `own_health_lost_at_your_feet` can exceed 120.

**Guesses, not tested.** That clusters still work on real terrain with roofs and ledges. That hand shake costs little, since a burst is wide. That whoever acts first will again usually win.
