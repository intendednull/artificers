# Library notes: Retirement Fireworks (99 points)

All figures come from `./check.sh` (one scripted cast against a passive target). I played no match.

## Obvious pick
`ball element:Gunpowder explosive`: 7 points, 102 damage now and 122 over three turns at 100 px, against 120 health. Plain `ball explosive` gave 48. `transmute:Gunpowder` was also strong (about 90-105), but cost more. A second stage in Acid (`on_impact liquid:Acid` or `on_impact ball element:Acid explosive`) reached about 150 at once and up to 320 over three turns.

## What looked pointless
- Split: rays now share the spell. `ball explosive split split` measured 10 at 100 px against 48 without it.
- Most Ball elements (Slime, ArcaneFlux, Brimstone) measured the same 48 as no element.
- `ball element:Gunpowder` without Explosive did only 14.

## What I wanted and couldn't make
- A trap that bites someone who stands still. Every trap that cast on the range showed 0 damage to a standing rival.
- `gunpowder sticky`, `create_terrain:Brimstone` and `ball on_impact volcano` never did the trap job. The last was my recipe error (no emitter after the trigger).
- Both finishers plus a power-up on every shot: one point over budget.

## Jobs
- Shortcut 6, Stone brush, wall when there is no shot: it cost 4 points and stopped both test balls for all 8 turns watched.
- Shortcut 7, Ball Warp, move when below 50 health: it moved 285 px in the 40 px test.

## Confusing
- Move jobs returned a null cast at 220 px and behind a wall, with no reason given. I guess there was no place counted as better.
- I did not find how the range treats `stand` for move jobs.
- The points and cooldown tables needed the checker to verify. I did not work them out by hand.

## Guesses, not measured
- Standing 200-320 px away should make rivals shoot each other first, since each shoots the nearest.
- The lob and straight aim overrides should cover walls and long open shots. The straight shot did 0 against the wall target.
- At arm's length the finishers can cost me health (up to 35 on the range). `risk: normal` should filter the bad casts.
- Others will probably find Gunpowder too, so acting first may matter a lot.
