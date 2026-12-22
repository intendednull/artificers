# Molten Calligraphy: library notes (sonnet-05, round 2)

98 points, no checker errors or warnings. I played no match.

**Obvious pick.** Lava. A bare `brush:Lava` costs 3 points, and it, `line volcano`, `ball volcano` and
`on_impact liquid:Lava` all showed far more than 120 damage on a standing target. All wait six turns up to 16 points,
so the spare points go to reach and size.

**The book.** Two long lava strokes, a cheap Fire gas for close work (one-turn wait), two Volcanoes for range, and two
Gunpowder conversions as a second damage type where lava may fail.

**Looked pointless.** `line transmute:Lava` (12 damage), `ball black_hole` (14), `ball straight liquid:Lava` (14,
while the bare `liquid:Lava` showed 160), and long-reach Line gunpowder (12).

**Wanted and couldn't.** A safe lava spell for close range, and a way to have the script use spells defensively.

**Confusing.** Brush `stats.px` grows to 242–264 with Range Up, but `farthest_px` stays 192. Bare `brush:Lava` lost 0
health at my own feet, while longer or wider strokes lost 113–165.

**Measured (checker, level range only).** Damage at 100 and 220 px, self-damage, prices and waits. The Fire gas does
almost nothing at 220 px, so it has a maximum distance of 150.

**Guessed.** That lava still works on uneven ground, over gaps and near water; that walking plus brush reach covers
most duel spawns; that the script's "may hit you" check keeps me out of my own lava; every lift, power, distance and
the order of the lists. I don't know how the gunpowder spells do on thin or missing ground.

**Want to see.** Whether the first player in lava range simply wins, and whether any book survives it.
