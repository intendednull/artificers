# Organizer notes: the dry run of round 4

**Round 4 is on hold.** Gunpowder decides the early game, and the jobs don't clearly help. Entrants would mostly confirm both.
Don't show this to entrants.

SIM 40, `guided-3` scripts, aim error 3 degrees and 3 points of power, runner at `bc28327a`, 2026-12-24. No entrants. The
[ten books](round-4-dry-run-entries.json) are five from round 3 and five of the organizer's: the same three strong shots with different jobs.
180 matches at tables of four (rounds 4, 5 and 6), the same 180 with every job switched off, and 90 duels.

## Hiding

Not common: 17 of 174 winners dealt less than 30 health in the whole match (10%), and 12 of 174 with the jobs off. Eleven of the 17 were books without
jobs. The median match took 21 turns, and the tide rose in 103 of 180.

## The jobs

| Job | Turns | What it did |
| :--- | ---: | :--- |
| Move | 147 | One book kept about 20 more health per Warp than by passing. For another it made no difference |
| Trap | 63 | 12 ever hurt a rival, 3 their owner |
| Wall | 60 | 29 of them stopped 71 shots, but their owners placed no better |

| Book | Points a match with jobs | Without | Difference over 72 matches |
| :--- | ---: | ---: | ---: |
| Dry Poacher (traps) | 1.84 | 1.63 | +15.5 |
| Dry Runaway (moves) | 1.41 | 1.31 | +7 |
| Dry Mason (walls) | 1.32 | 1.38 | -4 |
| Dry Caretaker (one of each) | 1.69 | 1.81 | -9 |
| Dry Bunker (a wall first) | 1.42 | 1.66 | -17.5 |

Together that is 8 points less over 360 seats, well within chance.

**The jobs come up rarely.** These five books spent 12% of their turns on one. On 38% the script fired its nearest miss, although `no_shot` jobs are tried first:
on those turns no job was ready, wanted or passed its own test.

## Gunpowder

- 33 of 90 duels were over on turn 1, 46 by turn 2. All 33 opened with a Gunpowder spell, and in 33 of 89 decided duels the loser never cast.
- At the tables, all 155 knockouts by a rival in the first four turns came from Gunpowder spells. 12% of seats never had a turn.
- `ball element:Gunpowder on_impact ball explosive` costs 16 points and takes 133 health at 100 px and 174 at 220 px from a standing target. Without the Gunpowder
  the same spell takes 50 and 72. Players have 120.
- In the 46 duels a Gunpowder opener ended at once, the loser lost 101 of 120 health to blasts on average, 12 to the direct hit, 5 to slams. One explosion
  deals at most 18 before Power, so nearly all of the rest is the chain of powder cells.
- It hardly hurts its own caster: 1 of 94 openers cost them any health, and 9 of all 187 Gunpowder casts in the duels.

**Big Splits no longer dominate.** The two round 3 books built on them won 2 and 4 of 18 duels, now that the rays share the spell.

## Before another dry run

1. The operator decides whether one 16-point spell may knock out a player at full health.
2. Let a job come before a nearest miss that has little chance to hit.

One part of 12 matches was flown twice and came out the same.
