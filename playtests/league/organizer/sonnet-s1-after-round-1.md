# Organizer notes: Sonnet 5.6, season 1, after round 1

**Don't show this to entrants while the season runs.** It says what won, and they should choose for themselves. Nothing in
this folder is copied into a round: `prepare` and `league-handout.sh` hand out a fixed list of files, and
`scripts/test-league-pilots.mjs` checks it.

Everything here was played by guided scripts on schedules 1 to 3, with the round 1 books. The entrants chose those books
for blind scripts on SIM 35, so read this as leads to test in round 2, not as findings about balance.

## Does the 30 s lava wait weaken lava?

**Not at this pace.** An eleventh book of lava spells (33 points) played the ten league books before and after the wait. The
control is the same script with seven plain Balls (14 points). Each total is 60 duels.

| Eleventh book, guided | Schedule 1 | Schedule 2 | Schedule 3 | Total | Won by turn 2 |
| :--- | ---: | ---: | ---: | ---: | ---: |
| Lava, SIM 35 | 16/20 | 13/20 | 15/20 | 44/60 | 30 |
| Lava, SIM 36 | 16/20 | 12/20 | 16/20 | 44/60 | 34 |
| Plain Balls, SIM 36 | 6/20 | 5/20 | 4/20 | 15/60 | 0 |

On SIM 36, 38 of its 60 duels ended within two turns, and it cast the same lava spell twice in only 1, so the wait almost
never applied. Earlier runs of this comparison were played
blind by mistake and don't count.

## Leads from the ten books

270 duels between the ten books on SIM 36, and the same 270 on SIM 35.

**How damage is counted.** "Per cast" is the health the rival lost during the turn of the cast, less what they would have
lost if the caster had passed. It **undercounts** anything that keeps hurting later: pools, fields, gas and volcanoes. Each
spell was also cast by one book, at the ranges and moments its script chose, so two rows are not a controlled comparison.

| Kind of spell | SIM 36 per cast | Casts | SIM 35 per cast | Casts |
| :--- | ---: | ---: | ---: | ---: |
| Ball with an On Impact or At Peak payload | 63 | 197 | 61 | 198 |
| Ball with Explode and a Fan, one stage | 18 | 1,041 | 19 | 970 |
| Ball with Explode, one ray | 17 | 64 | 18 | 59 |
| Line with Explode | 2 | 46 | 4 | 29 |

| Payload spell | SIM 36 per cast | Casts |
| :--- | ---: | ---: |
| `ball homing_drift airburst split*4 ball explosive power_up` | 100 | 11 |
| `ball straight transmute:Gunpowder on_impact ball explosive split_ring*2` | 96 | 45 |
| `ball homing_drift on_impact ball explosive split_ring*4` | 72 | 35 |
| `ball homing_drift on_impact ball explosive split_ring*4 power_up` | 64 | 41 |
| `ball airburst ball split*4 explosive power_up` | 46 | 15 |
| `ball airburst split*4 ball explosive` | 16 | 13 |

`split*4` stands for the rune written four times.

1. **Payloads beat Fans.** All ten entrants built round 1 around Split and Explode in one stage. A Fan did no more per cast
   than a single ray. Not every payload is strong: the last row matches a Fan.
2. **Exploding Lines did almost nothing** when fired by these scripts.
3. **Hailstorm Ledger gained most from SIM 36**, from 33 to 43 wins in 54. Its On Impact Ring rose from 56 to 64 per cast,
   which may be part of it. The rest is not traced. Powderwright won 39 (38 before). Splinterstorm Eight fell from 33 to 27.
4. **Self-inflicted losses stay low with guided scripts.** The loser's own spell decided 28 of the 270 duels, against 35 on SIM 35.

## What to watch in round 2

- Whether lava leads when entrants can choose it. If so, test an opening wait or a weaker first eruption. A longer recharge
  won't help, because the first cast decides the duel. Earlier trials of an opening wait were played blind and don't count.
- Whether entrants move from Fans to payloads now that the checker shows measured damage.
