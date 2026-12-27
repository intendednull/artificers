# Library notes: Last Guest Standing (sonnet-04, round 4)

**Obvious pick.** `element:Gunpowder explosive` on a Ball. The checker measured about 100 damage for 8 points with `lob`, including 106 over the 60 px wall. Two `cooldown_up` (16 points) make it ready every turn. Five of my seven spells are versions of it, which is not very imaginative.

**Looked pointless.**
- `split` on Gunpowder: with two extra rays, three of four range targets took 0.
- `ball element:Gunpowder` without `explosive`: 14 damage.
- Trap jobs: `brush:Lava` cast at 100 px but not 220 px, and my two other trap recipes never cast.
- Walls: they stopped a straight ball on the range, but the lob goes over a wall and a turn spent building one is a turn not shooting.

**Jobs.** One: `ball warp` as "move" when my health is below 50. With four at a table, being far from the others seemed worth a turn once one more hit could finish me. I rejected an opening move, because the first turn is a chance to use a ready knockout spell. That is a guess; I played no matches.

**Wanted and couldn't.** A move that runs and shoots in the same turn. A job that only triggers when two rivals are close together. A way to aim at the weakest rival instead of the nearest.

**Confused by.**
- Whether `damage_that_turn` above 120 is a sure knockout in a match. I read it as one, on a target that stands still.
- A null move row at 220 px: I could not tell whether no move was possible or the job's condition did not apply.
- `aim` overrides: lift 22 and power 85 on the lob lowered its measured damage at 100 px from 99 to 72, so I removed my overrides.

**Checker showed:** prices, turns skipped, range damage, self-damage at my feet, where the warp took me.
**Guessed:** the `stand` band of 170–340 px, the health threshold of 50, the priority order, and everything about four-player play, wind and real terrain.
