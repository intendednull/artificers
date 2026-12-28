# Knock out the leader of a Live Trial: an experiment

2026-12-27, SIM 45 rules at `2ada4dbf`. Not decided and off by default (`sim::LEADER_RULE`). The question was why standing still wins and what would make taking part pay.

**The rule:** with three or more seats, whoever knocks out a player with the most lives takes one of them, if they have fewer themselves. The leader loses one life, as in any knockout. The credit goes to the last rival who hurt them in the five seconds before.

Bots play and don't know the rule. 360 trials for each figure, the same seeds, maps, books and seats for every variant, uncertainty about 5 points. The passive player avoids lava at most, and drops in after five seconds as the page does it.

| | Today | Rule, four lives | Rule, three lives |
| :--- | ---: | ---: | ---: |
| Passive among three wins (even: 33%) | 46% | 14% | 15% |
| Passive among four (25%) | 46% | 9% | 8% |
| Passive among six (17%) | 57% | 12% | 13% |
| Beginner stand-in among three (33%) | 68% | 46% | 42% |
| Beginner stand-in among four (25%) | 65% | 36% | 38% |
| Beginner stand-in among six (17%) | 60% | 39% | 38% |
| Six Tactical Bots, median length | 79 s | 125 s | 97 s |
| Lava starts to rise in | 11% | 89% | 49% |
| Knockouts a trial | 20.3 | 30.5 | 22.3 |
| Winner was once two lives behind | 9% | 52% | 34% |
| The one with the most knockouts wins | 22% | 49% | 57% |
| Three Tactical Bots, median length | 79 s | 127 s | 97 s |

**Duels** (288 trials): standing still wins 11% against a Tactical Bot, so there is nothing to mend. The rule would stretch them from 80 to 138 s and lower the beginner's share from 52% to 42%.

**Other rules, tried with 96 trials each:** a life back for every knockout doubles the length (111 to 205 s with six) and leaves a beginner 11%. A knockout that heals leaves the passive player 29%. Lava on whoever has the fewest knockouts leaves them 47%, because they step out of it. Counting knockouts instead of the last one standing leaves a beginner 5%.

**Seen in the pictures:** early on three of four players wear a crown, and "Stole a life" is small on a phone.

**Repeat:** branch `exp/live-knockouts` at `d9ef4190`, example `live_trials` in the Simulations workflow, `{from} {count} SEE TTTTTT rows=0,32,96` from seed 10000. 32 is the rule, 64 three lives. The walk `ui-walk.mjs --leader` needs a build with the rule on.
