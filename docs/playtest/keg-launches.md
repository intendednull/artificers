# Keg launches

## Rules

The strongest reaction reaching a player on the first step still supplies the shove.
For a powder wave, the launch carries the player up at 4½–6 pixels per step and sideways at
most 4½, away from the winning grain. For six movement steps, only hot igniting powder
gives way. The grid keeps every ember. Normal contact, fire, liquids, hard walls and
self-damage still apply.

A later powder wave can turn a flying player around once those six steps have passed.
Each wave still competes for one shove in its step. Only the normal damage clock can
reopen the 20 HP reaction allowance. The flight countdown is one byte on each player,
included in snapshots and hashes. The change adds no new scan of the explosion or terrain.

A direct blast from a Ball carrying Gunpowder marks the players it reaches in the effects
step. Powder reaching one of them in that same step keeps the previous combined impulse
and collision rules. This preserves contact with the rest of a mixed spell. A shot carrying
Fire can light a keg and still throw the shooter. The distinction is per player and step.
It does not track individual grains once they join the terrain.

## Paired checks

All tests below used the SIM 46 content and the Rust toolchain pinned in this repository.
The baseline simulation was `45c87c8a`, the candidate `f4fe9cee`. The corresponding
measurement branches add only harness instrumentation. Repeat with GitHub Simulations,
example `league`, arguments `--kegs {part} {parts} all`, count 450, two jobs. The contact
and range cases run in addition to the matches.

| Simulation | Measurement commit | Run |
| --- | --- | --- |
| Before | `0b86bc89` | [52435518190](https://github.com/intendednull/artificers/actions/runs/52435518190) |
| After | `7691e351` | [52437231933](https://github.com/intendednull/artificers/actions/runs/52437231933) |

### Four kegs and a fuse

The [original Gallows test](sim44-powder.md) varies twelve marks and four ignition times
on each of two layouts. The same 16 keg and 20 fuse contacts occurred in both builds.
Every contact took 20 blast HP. All 36 now travelled 104–213 px to the right and rose
52–89 px. Median rise went from 24 to 52 px. The five previously blocked contacts were as follows.

| Layout | Delay in steps | Target x | Across before → after | Rise before → after | Burn before → after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Four kegs | 18 | 295 | 0 → 116 | 0 → 52 | 15 → 2 |
| Fuse | 0 | 295 | 3 → 201 | 6 → 52 | 16 → 2 |
| Fuse | 0 | 298 | 0 → 210 | 0 → 88 | 18 → 2 |
| Fuse | 12 | 295 | 0 → 213 | 0 → 89 | 18 → 3 |
| Fuse | 18 | 295 | 0 → 213 | 0 → 88 | 18 → 2 |

Escaping the fire costs less health. Mean Burn across the 36 contacts fell from 3.31 to
1.19 HP. Mean damage strictly after the blast frame, including collisions, fell from
3.64 to 0.36 HP. The throw leaves the fire for whoever lands in it.

### Mixed shots and ordinary blasts

All 216 range records matched exactly. Nine recipes at three distances and eight starts
each cover the attack turn, the defender's turn standing or walking, and five seconds of
Live with no movement, immediate movement or a half-second delay. The original seed's
attack-turn health losses at 40, 100 and 220 px stayed as follows.

| Recipe | 40 | 100 | 220 |
| --- | ---: | ---: | ---: |
| Ball explosive | 29 | 31 | 49 |
| Ball explosive Size Up | 42 | 49 | 52 |
| Powder Ball explosive | 74 | 77 | 80 |
| Same with On Impact Lava | 116 | 118 | 119 |
| Same with On Impact Acid | 124 | 122 | 125 |

### 450 paired bot matches on all fifteen maps

The frozen fourth round supplied 90 guided duels and 180 four-player tables. A further
180 Tactical duels used the five ready-made books in both seat orders. Each pair used
the same arena, seats, seed and 3°/3 power aim error. Length includes all simulated ticks.
KO counts exclude ring-outs. Self-damage is the league's sum of hits attributed to the
victim's own casts. Unowned hazard damage stays separate.

| Sample | Mean turns | KOs | Ring-outs | Self-damage |
| --- | ---: | ---: | ---: | ---: |
| Tactical | 6.73 → 6.77 | 180 → 181 | 6 → 6 | 226 → 230 |
| Guided | 4.52 → 4.70 | 89 → 85 | 5 → 6 | 297 → 309 |
| Tables | 20.33 → 20.18 | 530 → 530 | 12 → 11 | 12,598 → 12,717 |
| All | 11.73 → 11.72 | 799 → 796 | 23 → 23 | 13,121 → 13,256 |

Mean duration was 79.34 → 79.44 seconds. The winner or draw changed in 93 matches,
including 72 at four-player tables. Support losses went from 247 to 244.

### Timing

The two bot runs included 2,142,219 and 2,144,774 simulation ticks. Slowest wall time
around a single `sim.tick`, excluding bot planning, rose from 10.34 to 15.91 ms.
Across the 36 barrel contacts the slowest tick went from 1.113 to 1.352 ms.
These are release builds on shared GitHub runners, with four processes per runner.

The two slowest steps of the new bot run had no events. [Run 52439401781](https://github.com/intendednull/artificers/actions/runs/52439401781)
replayed each 61 times from a clone of its input state, timing only the tick. Every repeat
gave the same hash, event count and number of awake chunks as the other repeats.
At Sunken Orchard seed 45011 tick 1672, the median was 0.296 ms and the maximum 0.368 ms.
At Cinder Rail seed 55009 tick 28430, the median was 0.533 ms and the maximum 0.562 ms.
Repeat on `74497a0c` with group `slow` and one job. These timings include runner scheduling
and do not establish a frame budget on a phone.

### A short deterministic match

On the 768×432 Churn map, seed 7 ends on tick 223. A reaction throws the second player
from x=605. A wall slam, a 20-point fall, fire and acid follow. The three samples before
the knockout are the whole trail at 60-step intervals. [Run 52439592245](https://github.com/intendednull/artificers/actions/runs/52439592245)
traced the finish and checked seeds 7, 11 and 19 on all six map sizes. The test repeats
both 7 and 11, and uses 11 for the five-sample minimum and the medium cross-target case.
