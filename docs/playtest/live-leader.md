# Usurp: knock out the leader, the second way to play a Live Trial

2026-12-27, `sim::LiveRules::Leader`, chosen by the host. The standard rules stay the default and play exactly as before (120 of 120 trials identical). The question was why standing still wins and what would make taking part pay.

**The rule.** Everybody has three lives. With three or more seats at the start, whoever is ahead wears a crown: nobody has more lives, a rival has fewer, and at most half of the players still in are that far ahead. A rival with fewer lives who knocks out a crowned player takes one of theirs. The leader loses one life, as in any knockout. The credit goes to the last rival who hurt them in the five seconds before.

Bots play and don't know the rule. 360 trials for each figure, the same seeds, maps, books and seats for every variant, uncertainty about 5 points. The passive player avoids lava at most, and drops in after five seconds as the page does it.

| | Standard, four lives | **The rule** | Without "at most half" | The same, four lives |
| :--- | ---: | ---: | ---: | ---: |
| Passive among three wins (even: 33%) | 46% | **17%** | 15% | 14% |
| Passive among four (25%) | 46% | **11%** | 8% | 9% |
| Passive among six (17%) | 57% | **15%** | 13% | 12% |
| Beginner stand-in among three (33%) | 68% | **53%** | 42% | 46% |
| Beginner stand-in among four (25%) | 65% | **40%** | 38% | 36% |
| Beginner stand-in among six (17%) | 60% | **38%** | 38% | 39% |
| Six Tactical Bots, median length | 79 s | **96 s** | 97 s | 125 s |
| Three Tactical Bots, median length | 79 s | **84 s** | 97 s | 127 s |
| Lava starts to rise, six Tactical Bots | 11% | **46%** | 49% | 89% |
| Winner was once two lives behind, six Tactical Bots | 9% | **31%** | 34% | 52% |
| The one with the most knockouts wins, six Tactical Bots | 22% | **58%** | 57% | 49% |

**Why at most half.** Without it more than half of the players wore a crown for 11 to 23% of a trial, mostly early on. A lead of two lives would hide it for 76 to 91% of the time. If only the picture changed, 14 to 33% of the lives would be taken from somebody without a crown. So the crown and the rule are the same thing.

**Bots.** They already go further for whoever has most lives. While a crown is worn, 56% of the knockouts among six Tactical Bots hit a crowned player, against 38% by chance. An extra pull towards the crown was tried and dropped: such bots won 49, 50 and 46% against the same bots without it, and took no more lives.

**Two players** have three lives and nothing else changes. With four lives and the rule, duels between Tactical Bots took 138 s instead of 80 and a beginner won 42% instead of 52%.

**Other rules, tried with 96 trials each:** a life back for every knockout doubles the length (111 to 205 s with six) and leaves a beginner 11%. A knockout that heals leaves the passive player 29%. Lava on whoever has the fewest knockouts leaves them 47%, because they step out of it. Counting knockouts instead of the last one standing leaves a beginner 5%.

**Repeat:** example `live_trials` in the Simulations workflow, `{from} {count} SEE TTTTTT rows=standard,leader` from seed 10000. The other variants are on `exp/live-knockouts`. `ui-walk.mjs --leader` checks crowns and taken lives in the browser.
