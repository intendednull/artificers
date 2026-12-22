# Library notes: Seven Warm Welcomes (sonnet-06, round 2)

**Obvious pick:** lava. In the checker, most ways of placing it did about 150-185 damage in one turn to a target that stands still, against 120 health. The six-turn wait matters little if the first cast ends the duel, and every shortcut starts ready. A book can hold many lava spells with different flight paths, so I took five (straight fan, digging, two arcs, phase step). `ball create_terrain:Lava` is only 8 points, and `brush:Lava` 3.

**Looked pointless:** points beyond what the five lava spells need. Extra rays and size barely changed the measured damage (about 180 either way). Cooldown Up cannot help lava. Electric and Acid gas burned the caster (102-114 health) for little damage to the target.

**Wanted and couldn't:** a long instant lava Line. With ten Range it did only 12 damage at 100 and 220 px, and I don't know why. I also wanted a way to get out of an opponent's lava by casting (Carry or Warp), but the guided script only casts at opponents.

**Confused me:** a test batch over 100 points came back without any `measured` block. Also, `own_health_lost_at_your_feet` for lava (about 165) says nothing about the distance at which the script will agree to cast it.

**Most want to see:** whether lava books simply win for whoever moves first, and whether digging or arcing lava gets past cover on maps where the straight one can't.

**Measured (checker):** prices, waits, damage at 100 and 220 px, self-damage at the feet. 91 of 100 points; no warnings. `Stoked Bellows` (fire gas with six Range) did 79 at 100 px and 121 at 220 px on a four-turn wait.

**Guessed:** everything about real matches. That includes aim preferences, the order of the lists, the `stand` band of 110-330 px, behaviour beyond 220 px, on uneven ground or in wind and low gravity, and that `Back Off, Friend` (explosive Line) is a good close-range answer. No match was played.
