# Seven Short Tempers: library notes (sonnet-04, round 2)

**Price:** 93 of 100 points, no checker errors or warnings. No match has been played with this book.

**The idea:** every shortcut should be able to knock out a full-health opponent alone, each by a different route: three
gunpowder clouds lit by a second Ball (homing arc, high lob, flat tunnel), two arcing lava placements (Volcano and
Liquid), a short Lava Brush and a tunnelling Volcano. All wait 6 or 7 turns, so one a turn nearly covers the rotation.

**Obvious pick:** five-ray explosive Fans, my round 1 habit. The checker changed my mind: a straight Fan did 52 to 62
on a standing target, gunpowder plus an igniter did 157 to 227 in the final book, and lava about 100 to 175.

**Looked pointless:** `split` on the gunpowder igniter (more points, no more damage in my probes), Power Up,
`gas element:Gunpowder` (5 to 15 damage), and Cooldown on anything that places lava.

**Wanted and couldn't:** a setup across two turns, such as laying a cloud now and lighting it later. The guided script
casts only at opponents, so I have no way to plan one.

**Confusing:** `damage_if_every_ray_lands` shows 46 for spells that measured over 200. `ball element:Gunpowder ...` and
the straight version differ a lot between 100 and 220 px, and I don't know why.

**Measured by the checker:** prices, waits, damage and self-damage on a level range at 100 and 220 px, and how far a plain flight lands.

**Guessed:** the lift, power and minimum and maximum distances; that lava kills before the target can walk out (from
30 health a second against 120); and that terrain, wind and 230 to 296 px spawn gaps won't spoil the aim. The checker
also reports high self-damage for several of these cast at my own feet, so a chain reaction or lingering lava could
knock me out.

**Most want to see:** how many duels are decided by whoever casts first, and whether these cheap one-cast knockouts
hold up on maps with cover.
