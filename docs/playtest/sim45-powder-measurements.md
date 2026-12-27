# SIM 45 powder experiment

**Keep SIM 44 powder.** The final trial threw 24 of 24 flat shots in turns, 22 of 24 in Live, 15 of 16 keg hits and every trail hit into the 60–150 px band. But the targets landed outside the pools. Against a walking target in Live the two mixes dealt the same mean damage as the seven-point Ball. Attack-turn damage per point fell to 0.82 times the best other recipe. The league still rewarded the mixed shots, which have different setups and priorities. Those matches alone would have missed the problem.

## What changed

Starting at `4d084891`, the first four trials kept the strongest shove in the first simulation step of contact and the 20-damage reaction hit. They skipped new blast embers inside living players' exact 8×14 hitboxes and varied the player impulse from 1.25× to 2×. No change to the price, audio, direct damage, craters, spell bodies or the rest of the halo. The runner uses a different experimental version ID at each setting. These builds are for comparison only.

A dry victim at 40 px took just 49 health on the checker's original seed when the throw cleared the pool. One 2× trial also applied the existing Burning status from powder, respecting Wet. It could not help that opening hit. Status damage in turns starts on the victim's own turn. The extra Burn added 1.6 HP on average against a moving target in Live and brought both mix ratios down slightly.

The final trial used the 2× setting without extra Burning. It let a recently thrown player pass through igniting powder until the current damage tick ended. This uses the player's existing Blast slot. It does not track each spark's origin, so it includes nearby embers from other sources in that interval. Embers still burn by contact. Ash, solid ground and ordinary powder retain collision. There is no extra snapshot state. For a winning powder impulse only, the total of absolute horizontal and vertical speeds after the shot and reaction is limited to 6 pixels per frame, preserving direction to integer rounding. Higher arcs therefore get less horizontal speed. A level slide at that speed loses 0.1875 px/frame each step and travels roughly 93 px before stopping.

## Why the factors alone failed

Across all four settings, the same 19 of 24 flat shots in turns moved their target at most two pixels. The other five moved it 329–476 px. At 2× all 24 hitboxes were clear at impact, 23 shots put the target at the 12 px/frame horizontal cap and all 19 short throws slammed on the next step. At 100 and 220 px on seed 2 the first pixel of movement would have put the player into five and four blocking Ember cells respectively. A multiplier can do little once the victim is either at the speed cap or running into an obstacle.

## How to read the measurements

- The range replays a guided-3 launch against a 5,000 HP target on level Stone. The same pilot input is used in turns and Live. Eight seeds (2 through 16 by twos, the caster opens) at 40, 100 and 220 px give 24 observations per recipe and mode. These are paired samples of one setup. A long throw can run into a side wall of the 640 px range.
- Distance is peak absolute horizontal displacement with no target input during the attack turn or the first 300 Live frames. No walking distance counts as throw. The original mark is seed 2. The modified Gallows bridge repeats the four-keg and powder-trail placements at 12 distances and four ignition times each. All builds have the same 16 keg and 20 trail contacts among those 96 setups.
- Attack turn means the first turn alone. Both targets must take the same damage in that window. The two longer turn columns include the defender's next turn too. At the first allowed input after a half-second reaction to damage, the moving defender holds Right, away from the caster, for 60 frames, then passes. The still defender waits the same 60 frames and passes. Walking can fail against obstacles or go through a pool. It does not teleport the target out.
- Live results cover five seconds from the cast. The defender either stays put, reacts after 30 frames or reacts on the first frame after damage. A seven-point Lava jet at 100 px on seed 2 took 65, 22 and 5 HP respectively in the control. The corresponding turn targets both took 59 in the attack turn.
- The plain five-point comparison is `ball explosive`. The seven-point powder Ball adds `element:Gunpowder`. The 17-point mixes append `on_impact liquid:Lava` or `on_impact liquid:Acid`. Mix ratios divide mean HP taken by mean HP from powder alone, at the same distances. The goal is at least 1.30 for each mix. Ratios use unrounded samples.
- “Best” is the highest HP per point in the other six recipes tested, recalculated in each window. These are plain explosive Ball, its Size Up, Lava and Acid versions, and Lava and Acid jets with two Size Ups. The jets can require approaching before casting. They win the attack-turn comparison. Plain explosive Ball leads the moving Live comparison. No claim about every possible recipe.
- Each build faces the frozen round-four schedule with the entrants' own scripts and 3°/3 power aim error. The 90 duels and 180 four-player matches (schedules 4–6) use the same maps and seats. The league counts a knockout credited to another player by the recipe that produced it, including mixed recipes in the powder share. Table damage per shot includes misses and excludes utility jobs. Entrants chose their own priorities and spell costs, so table averages also reflect when they cast each spell.

## Throws between 60 and 150 px

| Version | Flat px, seed 2 | Flat, turns | Flat, Live | Kegs (median px) | Trail (median px) | Keg or trail under 10 px |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SIM 44 | 0 / 0 / 0 | 0/24 | 0/24 | 12/16 (100) | 8/20 (113) | 5 |
| 1.25× | 369 / 0 / 0 | 0/24 | 0/24 | 2/16 (39.5) | 10/20 (63.5) | 0 |
| 1.50× | 446 / 0 / 0 | 0/24 | 0/24 | 8/16 (57.5) | 11/20 (93) | 0 |
| 1.75× | 472 / 0 / 0 | 0/24 | 0/24 | 11/16 (80) | 12/20 (100) | 0 |
| 2.00× | 476 / 0 / 0 | 0/24 | 0/24 | 14/16 (96) | 12/20 (138) | 0 |
| 2× + Burning | 476 / 0 / 0 | 0/24 | 0/24 | 14/16 (96) | 12/20 (138) | 0 |
| 2× + loose sparks | 92 / 114 / 115 | 24/24 | 22/24 | 15/16 (101.5) | 20/20 (100) | 0 |

## Mix damage divided by powder damage, Lava / Acid

| Version | Attack turn | Turns still | Turns walk | Live still | Live 0.5 s | Live immediate |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SIM 44 | 1.351 / 1.461 | 1.699 / 1.845 | 1.650 / 1.806 | 1.353 / 1.488 | 1.317 / 1.451 | 1.318 / 1.445 |
| 1.25× | 1.281 / 1.384 | 1.573 / 1.714 | 1.470 / 1.617 | 1.272 / 1.404 | 1.206 / 1.299 | 1.207 / 1.292 |
| 1.50× | 1.260 / 1.398 | 1.532 / 1.754 | 1.431 / 1.621 | 1.252 / 1.418 | 1.183 / 1.279 | 1.207 / 1.292 |
| 1.75× | 1.282 / 1.382 | 1.575 / 1.714 | 1.452 / 1.601 | 1.271 / 1.401 | 1.183 / 1.279 | 1.184 / 1.266 |
| 2.00× | 1.282 / 1.379 | 1.575 / 1.711 | 1.452 / 1.598 | 1.270 / 1.398 | 1.183 / 1.275 | 1.183 / 1.266 |
| 2× + Burning | 1.282 / 1.379 | 1.572 / 1.707 | 1.450 / 1.595 | 1.267 / 1.393 | 1.179 / 1.269 | 1.179 / 1.260 |
| 2× + loose sparks | 1.000 / 1.021 | 1.000 / 1.039 | 1.000 / 1.049 | 1.000 / 1.025 | 1.000 / 1.000 | 1.000 / 1.008 |

## Health per point

| Version | Powder, attack turn | ÷ best | ÷ plain | Turns still ÷ best | Turns walk ÷ best | Live still ÷ best | Live 0.5 s ÷ best | Live immediate ÷ best |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| SIM 44 | 10.79 | 1.24 | 1.38 | 0.71 | 0.69 | 1.18 | 1.40 | 1.40 |
| 1.25× | 10.46 | 1.20 | 1.33 | 0.69 | 0.67 | 1.15 | 1.35 | 1.35 |
| 1.50× | 10.47 | 1.20 | 1.34 | 0.68 | 0.67 | 1.16 | 1.34 | 1.35 |
| 1.75× | 10.52 | 1.21 | 1.34 | 0.69 | 0.67 | 1.16 | 1.34 | 1.34 |
| 2.00× | 10.52 | 1.21 | 1.34 | 0.69 | 0.67 | 1.16 | 1.34 | 1.34 |
| 2× + Burning | 10.52 | 1.21 | 1.34 | 0.69 | 0.68 | 1.18 | 1.37 | 1.37 |
| 2× + loose sparks | 7.18 | 0.82 | 0.92 | 0.50 | 0.50 | 0.83 | 1.00 | 1.00 |

## Original range mark, attack turn HP at 40 / 100 / 220 px

| Version | Powder | With Lava | With Acid |
| --- | ---: | ---: | ---: |
| SIM 44 | 74 / 77 / 80 | 116 / 118 / 119 | 124 / 122 / 125 |
| 1.25× | 49 / 77 / 80 | 49 / 118 / 80 | 49 / 122 / 80 |
| 1.50× | 49 / 73 / 80 | 49 / 118 / 80 | 49 / 118 / 80 |
| 1.75× | 49 / 73 / 80 | 49 / 118 / 80 | 49 / 118 / 80 |
| 2.00× | 49 / 73 / 80 | 49 / 118 / 80 | 49 / 118 / 80 |
| 2× + Burning | 49 / 73 / 80 | 49 / 118 / 80 | 49 / 118 / 80 |
| 2× + loose sparks | 49 / 51 / 51 | 49 / 51 / 51 | 49 / 51 / 51 |

## League outcomes and table damage per shot

| Version | First turn / 90 | Powder KOs | Powder | With Lava | With Acid | Lava or Volcano |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SIM 44 | 7 | 335/406 (82.5%) | 22.0 | 31.9 (1.45×) | 30.6 (1.39×) | 24.7 |
| 1.25× | 5 | 329/415 (79.3%) | 20.5 | 29.3 (1.43×) | 34.9 (1.71×) | 24.9 |
| 1.50× | 6 | 346/431 (80.3%) | 21.2 | 29.0 (1.37×) | 34.7 (1.64×) | 27.4 |
| 1.75× | 6 | 344/424 (81.1%) | 22.0 | 31.0 (1.41×) | 35.8 (1.62×) | 29.8 |
| 2.00× | 6 | 349/429 (81.4%) | 20.9 | 29.2 (1.40×) | 35.7 (1.71×) | 28.1 |
| 2× + Burning | 6 | 352/430 (81.9%) | 22.0 | 31.7 (1.44×) | 33.1 (1.50×) | 28.4 |
| 2× + loose sparks | 1 | 358/426 (84.0%) | 19.8 | 32.7 (1.65×) | 27.4 (1.38×) | 24.7 |

## Health taken at each distance, means over eight starts

| Version | Window | Powder | With Lava | With Acid |
| --- | ---: | ---: | ---: | ---: |
| SIM 44 | Attack turn | 71.0 / 76.0 / 79.6 | 97.1 / 105.6 / 103.4 | 107.9 / 115.4 / 107.8 |
| SIM 44 | Through defender, still | 81.0 / 86.0 / 89.6 | 138.4 / 153.1 / 144.6 | 155.4 / 169.1 / 149.0 |
| SIM 44 | Through defender, walking | 81.1 / 86.0 / 90.9 | 138.5 / 153.1 / 134.0 | 155.5 / 169.1 / 141.2 |
| SIM 44 | Live still | 74.9 / 79.2 / 83.9 | 101.9 / 111.0 / 109.2 | 116.1 / 123.0 / 115.1 |
| SIM 44 | Live 0.5 s | 74.9 / 79.2 / 79.4 | 101.9 / 111.0 / 94.8 | 116.1 / 123.0 / 99.6 |
| SIM 44 | Live immediate | 74.9 / 79.2 / 79.0 | 101.9 / 111.0 / 94.4 | 116.1 / 123.0 / 97.8 |
| 2× + loose sparks | Attack turn | 48.8 / 51.0 / 51.0 | 48.8 / 51.0 / 51.0 | 48.8 / 54.1 / 51.0 |
| 2× + loose sparks | Through defender, still | 58.8 / 61.0 / 61.0 | 58.8 / 61.0 / 61.0 | 58.8 / 68.1 / 61.0 |
| 2× + loose sparks | Through defender, walking | 60.8 / 63.0 / 63.0 | 60.8 / 63.0 / 63.0 | 60.8 / 72.1 / 63.0 |
| 2× + loose sparks | Live still | 51.8 / 55.0 / 61.0 | 51.8 / 55.0 / 61.0 | 52.4 / 58.6 / 61.0 |
| 2× + loose sparks | Live 0.5 s | 51.8 / 55.0 / 59.5 | 51.8 / 55.0 / 59.5 | 51.8 / 55.0 / 59.5 |
| 2× + loose sparks | Live immediate | 51.8 / 55.0 / 59.2 | 51.8 / 55.0 / 59.2 | 51.8 / 56.4 / 59.2 |

## Reproduction

Use GitHub Simulations with the `league` example on the listed revisions. The workflow count of 270 allocates worker processes. The example uses shard numbers to divide the actual cases. The original SIM 44 match results come from the same round panel recorded during its release. No simulation rule or round-four entry changed between that measurement and the control.

| Build | Revision | Run | Group |
| --- | --- | ---: | --- |
| SIM 44 range and barrels | `90bf42fe` | 52113931489 | shots |
| SIM 44 matches | `abc20087` | 52099995628 | earlier league panel |
| Clear 1.25× | `ad660660` | 52114480544 | all |
| Clear 1.50× | `1912ed5c` | 52114482880 | all |
| Clear 1.75× | `7838a7bb` | 52114485607 | all |
| Clear 2.00× | `12d8aa0b` | 52114488160 | all |
| Same 2× with collision trace | `a32dcea9` | 52115728390 | shots |
| 2× plus Burning | `2211fe40` | 52115730828 | all |
| 2× with loose embers and lower speed | `8bf27639` | 52116509627 | all |

For the final trial, use

```sh
gh workflow run simulations.yml --ref ci/release-checks -f branch=8bf2763974a751583ad9cc173fc2a4e1e3aa6e3c -f example=league -f args='--powder45 {part} {parts} all' -f count=270 -f jobs=4
```

For the older control matches, use the same workflow at `abc20087` with `--powder {part} {parts} round 20`. Pass groups of downloaded files to the checker from the repository root. Separate builds with a literal plus. To measure custom shots in the current checkout, give the walker one recipe per line. It prints JSON for each distance on seed 2.

```sh
python3 scripts/powder45-results.py control-shots/all.txt control-round/all.txt + trial/all.txt
cargo run --release -p harness --example league -- --range-walk recipes.txt
```

The walker regression checks that the defending seat waits for its own turn, that the two Live delays begin on the intended frames and that a real target moves out of Lava. The reaction regressions check speed limiting, solid ground and Ember contact damage. The trace records the ordinary grid collision mask before the thrown player's exception. It does not change the motion.
