# SIM 44 powder and chain reactions

The first reaction blast in reach takes 20 health. At the end of that simulation step the player gets the strongest reaction shove in that step. The first wins ties. To keep barrels throwing people the powder impulse on a player is multiplied by 2.5. This allowance refreshes twice a second. It covers powder, Slime with Flux or Electricity, and gas flashes. A shot's own blast still has its own impulse and damage. Bodies keep every impulse. No price or audio parameter changed.

## Frozen fourth round

Ten guided-3 books, round 4 duels, rounds 4–6 tables of four, 3° and 3 power error. The control is SIM 44 with 30 damage and every grain pushing. It reproduced the original 18 early finishes and 380 powder knockouts. Each row uses the same 90 duels and 180 tables. Powder counts any recipe containing it, including mixes. Table attribution uses the league's last damaging shortcut credited to another player.

| Reaction damage and push | Duel over on turn 1 | By turn 2 | Opener wins | Median turns | Table elimination on turn 1 | Rival KOs from powder spells | Powder-free book wins at tables |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 30, every grain | 18 | 39 | 64/88 | 3 | 10 | 380/440 | 16/72 |
| 25, every grain | 12 | 36 | 64/87 | 3 | 8 | 376/438 | 17/72 |
| 20, every grain | 10 | 31 | 65/87 | 3 | 5 | 360/422 | 18/72 |
| 15, every grain | 9 | 27 | 66/87 | 3 | 5 | 349/421 | 17/72 |
| 20, first push only (discarded) | 5 | 28 | 61/88 | 4 | 1 | 352/418 | 23/72 |
| 20, strongest push at 2.5× | 7 | 28 | 57/86 | 3 | 1 | 335/406 | 20/72 |

With one push at 20, 21 of 86 duel losers never cast, down from 27. At tables the opener won 59 of 178, down from 60 of 179. Median length rose from 14 to 16 turns. Floor Is Optional, the only book without powder, rose from 1.42 to 1.49 points per table and won 10 of 18 duels, up from 9. This is just one alternative. Nine frozen powder books cannot tell us what the next entrants will choose. Powder still accounts for 82.5% of credited knockouts, down from 86.4%.

| Table shots | Old HP per cast | One push at 20 | Casts at 20 |
| --- | ---: | ---: | ---: |
| Powder alone | 25.2 | 22.0 | 1,852 |
| Powder with Lava | 41.8 | 31.9 | 186 |
| Powder with Acid | 36.3 | 30.6 | 136 |
| Lava or Volcano | 24.8 | 24.7 | 257 |

These are the actual casts, including misses. The mixes tend to be dearer and to be chosen first.

## Standing target

A guided-3 shot on flat stone against a high-health target, normal risk and no aim error. Health taken that turn includes impacts and falls. The range uses the checker's fixed seed. These are measurements of one delivery under fixed conditions.

| Spell | Price | 40 px | 100 px | 220 px | Mean HP per point |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ball explosive | 5 | 29 | 31 | 49 | 7.27 |
| Ball explosive Size Up | 7 | 42 | 49 | 52 | 6.81 |
| Acid Ball explosive | 7 | 34 | 36 | 54 | 5.90 |
| Powder Ball explosive, old | 7 | 97 | 100 | 104 | 14.33 |
| Powder Ball explosive, one push at 20 | 7 | 74 | 77 | 80 | 11.00 |
| Same with On Impact liquid Lava | 17 | 116 | 118 | 119 | 6.92 |
| Same with On Impact liquid Acid | 17 | 124 | 122 | 125 | 7.27 |

Each old shot hit for 14 Impact. Two slams added 26, 26 and 28. One push leaves one slam averaging 13.3. The direct Blast still averages 13.3 and Fire and Ember together average 16.3. At 220 px the powder Ball gives 1.17 times the plain Ball's damage per point. Across all distances it still gives 1.51 times, above the 1.25 guide. The result depends on the comparison spell and distance. A three-point Lava jet, for example, took 65, 59 and 59 on the same course.

## Mirrored Tactical checks

All five starters rotate in pairs on the fifteen maps, 18 repetitions per pair, both seats. For the specialists each mixed book faces the same shots with elements replaced by Lava, 180 pairs, both seats. These duels use the map's gravity and wind and the league's 3° and 3 power error. Win shares exclude draws.

| Outcome | Old rules | One shove at 20 | First-turn knockouts per 360, old → new |
| --- | ---: | ---: | ---: |
| Starter opener wins | 206/352 (58.5%) | 203/352 (57.7%) | 0 → 0 |
| Pool mix wins | 195/352 (55.4%) | 194/351 (55.3%) | 3 → 2 |
| Immediate mix wins | 219/347 (63.1%) | 205/350 (58.6%) | 27 → 13 |


## Why the strongest shove?

A weak grain on the edge reached the target first. In the four-keg test, old rules moved the target 115 pixels across and 142 up. Taking the first grain gave just one pixel each way. At 1× the strongest shove in that step moved targets 1, 1, 25 and 15 pixels across at four marks spaced 3 px apart. At 2.25× the distances were 4, 98, 103 and 88. At 2.5× they were 201, 106, 99 and 100. The first cleared a ledge on a higher arc. This is the first scale tested that reliably launched at every mark. The impulse on bodies and the impulses of other reactions are unchanged.

There is a tradeoff. A later step in the same half second can have a stronger grain. On four ignition times and twelve distances per layout this happened for 7 of 16 keg contacts and 8 of 20 long fuse contacts. The median and worst ratios of later strength to chosen strength were 1.19 and 1.55 for kegs, 1.41 and 2.17 for the fuse. There is no second shove until the next damage tick. All four stationary cases got a substantial velocity and met settled embers immediately. The exceptional 2.17 case moved 3 pixels across and 6 up and was also stopped by embers. The shot that cleared the ledge had 12% more impulse available a frame later. The scratch array lives only in the effects loop, with no extra state for replays or joins.

Trajectory runs were 52098662395, 52099214089, 52099672941 and 52100390405. The last records collision masks and velocities using the final rules. The staged replay in 52100072407 compares one input and one seed on the modified Gallows bridge. Each replay is checked against its final hash before filming.

## Ember experiment

The halo can place embers inside a player. A separate experiment suppressed just those newly spawned cells after the random draw. All five short throws then travelled 100–201 px across. For the 36 contacts the mean Burn taken fell from 3.3 to 0.4. But the seven-point Ball fell to 49/73/80 and both mixes to 49/118/80. The plain explosive Ball stayed at 29/31/49. The 40 px loss and losing the advantage from combining types at two distances ruled out this change. The trial ended 7 of 90 duels on turn one and powder spells accounted for 343 of 430 rival knockouts at tables.

The experiment used 70fbcce1 for the same 36 contacts (52101131646), range (52101134048) and round (52101136518). Release commit 4c1cc298 retains the original halo.

## Repeating the measurements

Use GitHub Simulations with the league example. Each run plays all its settings on a copy of the compiled tables. The original content hash is retained for the measurement process. Do not use its tables for replays. The final probe uses the same gameplay as release commit 4c1cc298. The release follow-up named the factor and added a test. The release branch has no overlay.

| Panel | Count | Jobs before / after | Before, d0faf2ba | Strongest, abc20087 |
| --- | ---: | ---: | ---: | ---: |
| range | 60 | 1 / 1 | 52096342744 | 52099992999 |
| round | 270 | 5 / 4 | 52096345127 | 52099995628 |
| books | 1080 | 6 / 5 | 52096347486 | 52099998145 |

For example, from GitHub's CLI with the measured commit,

```sh
gh workflow run simulations.yml --ref ci/release-checks -f branch=abc20087a9bd45c3cbf6d0fd754d1d7d222edd8d -f example=league -f args='--powder {part} {parts} round 20' -f count=270 -f jobs=4
python3 scripts/paired-powder.py before/all.txt after/all.txt
```

The original rule ran 30, 25, 20 and 15. The range also sampled 10 and 5. Use just 20 on the final branch. The discarded first-push trial at 255ffc98 used 52096909610, 52096912108 and 52097410739. The script requires the final round-four entries from the measurement branch.
