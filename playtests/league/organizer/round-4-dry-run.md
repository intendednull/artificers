# Organizer notes: the dry run of round 4

**Round 4 has not been played.** On SIM 40 Gunpowder decides the early game, and the jobs don't clearly help. Entrants would mostly confirm both.
[A second run](#the-same-again-on-sim-41) with a limit on Gunpowder settles the first point, not the second.
[A third](#on-the-live-rules) on the rules that are live has no limit, and the early game is back to where it was.
[A fourth](#on-sim-43) on SIM 43 uses the single damage clock instead, and first-turn knockouts vanish on their own.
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

## The same again on SIM 41

The unreleased SIM 41, where Gunpowder blasts take at most 45 health from each player until the caster's turn ends. Same books, seeds and aim error,
runner at `18f95d05`, 2026-12-24 and 25. The scripts had one new rule as well: a job goes first when the best miss lands more than
three times as far off as would still hit. So the early game shows the limit, and the job counts show both changes together.

| | SIM 40 | SIM 41 |
| :--- | ---: | ---: |
| Duels over on turn 1, of 90 | 33 | 5 |
| Duels over by turn 2 | 46 | 9 |
| Median turns of a duel | 2 | 4 |
| Tables with someone out by turn 4, of 180 | 117 | 33 |
| Seats that never acted, of 720 | 83 | 14 |
| Median turns at a table | 21 | 23 |
| Winners who dealt less than 30 health | 17 of 174 | 16 of 176 |
| Turns spent on a job, by the five books with jobs | 12.1% | 12.9% |

**The limit gives players back their first turn, and long matches stay about as long.** The order of the books hardly moved: the same three win most duels
and the two built on big Splits still come last. Gunpowder stays worth taking.

**The jobs still make no clear difference.** Over the five books they come to 7.5 points less than with the jobs off (8 less on SIM 40), over 360 seats.

| Book | With jobs | Without | Difference over 72 matches | On SIM 40 |
| :--- | ---: | ---: | ---: | ---: |
| Dry Runaway (moves) | 1.58 | 1.39 | +14 | +7 |
| Dry Poacher (traps) | 1.75 | 1.69 | +4 | +15.5 |
| Dry Mason (walls) | 1.29 | 1.35 | -4 | -4 |
| Dry Caretaker (one of each) | 1.68 | 1.74 | -4.5 | -9 |
| Dry Bunker (a wall first) | 1.34 | 1.58 | -17 | -17.5 |

Moves gained and an opening wall lost in both runs. The books without jobs also moved by up to 9.5 points, so one book's difference
says little by itself. The rule for hopeless misses hardly raised the number of jobs.

## On the live rules

SIM 41 as released on 2026-12-26. It has **no limit on Gunpowder**. Same books, seeds and aim error, runner at `b361a137`. Four maps also have new
starting places for duels.

| | SIM 40 | With the limit | Live rules |
| :--- | ---: | ---: | ---: |
| Duels over on turn 1, of 90 | 33 | 5 | 29 |
| Duels over by turn 2 | 46 | 9 | 46 |
| Median turns of a duel | 2 | 4 | 2 |
| Tables with someone out by turn 4, of 180 | 117 | 33 | 124 |
| Seats that never acted, of 720 | 83 | 14 | 87 |
| Median turns at a table | 21 | 23 | 19.5 |
| Winners who dealt less than 30 health | 17 of 174 | 16 of 176 | 17 of 174 |
| Turns spent on a job, by the five books with jobs | 12.1% | 12.9% | 13.8% |

**Gunpowder decides the early game again.** The winner's last shot was a Gunpowder spell in all 46 duels that ended by turn 2, and in 29 of 89 decided
duels the loser never cast. At the tables, 167 of the 186 knockouts in the first four turns came from Gunpowder spells and the other 19 from the victim
or the arena. At 45 of the 180 tables someone was out on turn 1.

**The jobs still make no clear difference:** 7.5 points less than with the jobs off, over 360 seats.

| Book | Points with jobs | Without | Difference over 72 matches |
| :--- | ---: | ---: | ---: |
| Dry Runaway (moves) | 107.5 | 97.5 | +10 |
| Dry Poacher (traps) | 121 | 118 | +3 |
| Dry Mason (walls) | 103.5 | 103.5 | 0 |
| Dry Bunker (a wall first) | 114.5 | 119 | -4.5 |
| Dry Caretaker (one of each) | 120 | 136 | -16 |

The books without jobs moved by up to 17 points. 13 of 84 traps hurt a rival and 8 their owner. 32 of 63 walls stopped a shot, 80 in all.
Only moves gained in all three runs.

## On SIM 43

SIM 43 (`content` `88d2438eb3400ce5`, with `feat/sim-43` at `c47bd37d`, 2026-12-26). One damage clock twice a second, strongest hit per type per tick,
different types add up, 300 world ticks after a cast, and proximity mines watching while someone aims. Same ten books, rounds (duels round 4; tables
rounds 4, 5 and 6), seeds and aim error (`3,3`).

| | SIM 40 | With the limit | Live rules (SIM 41) | SIM 43 |
| :--- | ---: | ---: | ---: | ---: |
| Duels over on turn 1, of 90 | 33 | 5 | 29 | 0 |
| Duels over by turn 2 | 46 | 9 | 46 | 7 |
| Median turns of a duel | 2 | 4 | 2 | 5 |
| Opener wins in duels (of decided) | — | — | — | 58 of 89 (65.2%) |
| Loser never cast in duels (of decided) | 33 of 89 (37.1%) | — | 29 of 89 (32.6%) | 10 of 89 (11.2%) |
| Tables with someone out on turn 1, of 180 | — | — | 45 | 1 |
| Tables with someone out by turn 4, of 180 | 117 | 33 | 124 | 34 |
| Seats that never acted, of 720 | 83 (11.5%) | 14 (1.9%) | 87 (12.1%) | 4 (0.6%) |
| Median turns at a table | 21 | 23 | 19.5 | 24 |
| Opener (`order[0]`) wins at a table (of decided) | — | — | — | 49 of 175 (28.0%) |
| Winners who dealt less than 30 health | 17 of 174 (9.8%) | 16 of 176 (9.1%) | 17 of 174 (9.8%) | 12 of 175 (6.9%) |
| Turns spent on a job, by the five books with jobs | 12.1% | 12.9% | 13.8% | 11.6% |

**First-turn knockouts vanish without a special Gunpowder cap.** `ball element:Gunpowder on_impact ball explosive` now takes 90 health on turn 1 at
100 px and 100 at 220 px (down from 133 and 174 on SIM 40), because a powder chain pays its 30-HP reaction blast once per damage tick instead of once
per grain. Turn-1 duel knockouts are gone (0 of 90); of the 7 duels over by turn 2, 4 were the second player knocking themselves out with their own spell.
At the tables, the lone turn-1 fall out of 180 matches was a self-inflicted fall on `alchemists_cistern`, and only 4 of 720 seats never got a turn.
Every one of the 10 duels where the loser never cast had the loser get a turn and pass (`nothing` or `burning`). Yet the opener still wins 65.2% of
duels (58 of 89), while tables sit near parity (28.0%, 49 of 175).

**Damage by type** across all matches (all ten books come from the round-3 Gunpowder/Explosive/Split pool, with no Electricity, Slime or Acid spells):

| Type | Duels (90 matches) | Share | Tables (180 matches) | Share |
| :--- | ---: | ---: | ---: | ---: |
| Impact | 6,327 | 37.2% | 29,284 | 32.4% |
| Blast | 5,816 | 34.2% | 31,127 | 34.4% |
| Burn | 4,823 | 28.4% | 29,159 | 32.2% |
| Corrode | 35 | 0.2% | 846 | 0.9% |
| Shock | 0 | 0.0% | 0 | 0.0% |
| Choke | 0 | 0.0% | 0 | 0.0% |
| **Total** | **17,001** | **100.0%** | **90,416** | **100.0%** |

Even with no Fire or Lava books in the field, `Burn` accounts for 28.4% of duel damage and 32.2% of table damage (and 59 of 91 duel falls finished on
embers, fire or `Burning` status, versus 0 finishing on `Blast`), because explosions scatter embers that tick across the 300-tick turn and `LavaTide`
rose in 112 of 180 tables.

**The jobs still come to 7.5 points less than with the jobs off**, over 360 seats (identical to both SIM 41 runs):

| Book | Points with jobs | Without | Difference over 72 matches |
| :--- | ---: | ---: | ---: |
| Dry Runaway (moves) | 123 | 109.5 | +13.5 |
| Dry Poacher (traps) | 121 | 118.5 | +2.5 |
| Dry Bunker (a wall first) | 103.5 | 107 | -3.5 |
| Dry Caretaker (one of each) | 115 | 124 | -9 |
| Dry Mason (walls) | 86.5 | 97.5 | -11 |

The books without jobs moved by up to +14 / -12 points (`One Polite Spark` +14, `Knock Before Boom` -12). 15 of 76 traps hurt a rival and 9 their
owner. 42 of 66 walls stopped a shot, 81 in all. Moves and traps both gained in all four dry runs.
