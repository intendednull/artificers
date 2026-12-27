# What changed when mist kept its element in SIM 44?

**Leave cloud damage alone.** No mean fell by 15%. The weak books were below 45% on SIM 43 too. The trial increased damage from charged clouds alone by 33–35% and acid clouds by 17–25%, yet the starter books gained at most one percentage point. Even the improved cloud book still lost most games against the immediate mix. All measurements here precede the proposed powder change.

## Match results

Each row has 360 duels in turns and 180 in Live, per build. Figures are percentages of decided games won by the first book. The third column isolates the mist change on SIM 43. The last column tests charged contact and plume pulse at 3 and acid mist at 5 on the requested SIM 44 build. It leaves the paid discharge at 5 and Slime at 4.

| Book and rival | SIM 43 | 43 + mist fix | SIM 44 | Trial |
| --- | ---: | ---: | ---: | ---: |
| Turns, clouds vs Lava | 38.8 | 38.4 | 41.6 | 42.6 |
| Turns, clouds vs immediate mix | 31.7 | 33.9 | 33.5 | 35.5 |
| Turns, Volta vs peers | 41.8 | 42.0 | 41.1 | 41.2 |
| Turns, Zephyr vs peers | 37.8 | 37.1 | 35.3 | 35.8 |
| Live, clouds vs Lava | 64.6 | 59.9 | 64.2 | 61.1 |
| Live, clouds vs immediate mix | 20.6 | 20.6 | 22.4 | 26.1 |
| Live, Volta vs peers | 78.2 | 79.9 | 73.9 | 73.9 |
| Live, Zephyr vs peers | 25.6 | 30.0 | 34.6 | 35.6 |

The requested builds also differ in starts, Live bot decisions and respawns. With just the mist fix, every shift is inside an approximate paired 95% interval around zero. The largest decline is clouds vs Lava in Live, −4.7 ± 7.7 percentage points. The uncertainty uses the 15 maps as clusters, with both seat orders in each. It cannot rule out small effects.

Tactical plays both seats, swapped on every seed. Seeds 46800–46979 rotate over 15 levels with default duel physics. The first 90 seeds also play in Live. In turns the league's 3° and 3 power error applies to each cast. Live uses the Live bot's own aim. Volta and Zephyr each rotate against the other four ready-made books. Every book costs 100. The cloud book has four Ball-delivered clouds, two combinations and an electric Line. The Lava book replaces Acid with Lava in the pool book. The immediate mix includes explosive powder, acid, lava and electricity. See `crates/harness/examples/damage_types/{clouds,books}.rs` for the full recipes.

## Trial checks

- Opening knockouts in 360 turns duels per pairing rose from 1 to 5 against Lava and from 24 to 28 against the immediate mix. Neither starter comparison had an opening knockout in either build.
- Against matched Lava replacements the immediate mix won 224 of 351 decided games (63.8%) before and 227 of 351 (64.7%) in the trial. The pool mix won 184 of 346 (53.2%) both times, below the 55% target in this sample. Pooled, the two mixes won 58.5% and 59.0%. Opening knockouts held at 23 for immediate and 8 for pools.
- Ten ticks give 40 → 60 Shock from charged contact on a wet target and 40 → 50 Corrode from acid mist. A paid bolt still replaces contact up to 10 Shock per wet tick (100 per full turn). Direct hits, falls and different kinds add separately.

## Damage per point

Each number is mean health taken divided by points. An arrow gives SIM 43 → SIM 44 where they differ. The largest loss was the 64-point charged cloud with a bolt in Live, 64 → 58 health. It lost 26 Choke and gained 20 Shock. In turns it lost 24.5 Choke and gained 20.5 Shock. A single charged cloud recipe held steady at all three prices. The losses on acid alone were at most 2.5%. Slime and flame were unchanged.

A stationary target with 5,000 health stands 100 px away on flat Stone in calm air. Each seed from 46800 to 46807 uses the best of the same nine aim and power pairs per build. This measures what a delivered spell can do, including impacts and falls. It counts a single turn or 300 ticks in Live. The higher prices change the recipe, so slower stages sometimes miss this window.

“Alone” chains clouds of one kind. “Bolt” pays for a delayed electric Line during the plume. “Pool” delivers clouds and Lava together. “Steam” and “flame” interleave Water or Fire with the named cloud. The templates include Size upgrades to hit the exact prices. The test checks price and active runes. A template can fire a Line without the Line reaching the target cloud.

| Mode | Cloud | Delivery | 42 pts | 64 pts | 100 pts |
| --- | --- | --- | ---: | ---: | ---: |
| turns | Acid | alone | 1.440 → 1.405 | 0.938 → 0.922 | 0.270 → 0.265 |
| turns | Acid | bolt | 1.405 | 0.902 → 0.857 | 0.958 |
| turns | Acid | pool | 2.607 | 1.422 | 0.856 |
| turns | Acid | steam | 1.857 | 1.375 → 1.336 | 0.955 → 0.915 |
| turns | Acid | flame | 1.905 → 1.810 | 1.344 → 1.312 | 0.911 → 0.871 |
| turns | Electricity | alone | 1.357 | 0.891 | 0.490 |
| turns | Electricity | bolt | 1.405 | 0.977 → 0.914 | 1.244 |
| turns | Electricity | pool | 1.952 | 1.367 → 1.352 | 1.038 → 1.022 |
| turns | Electricity | steam | 1.714 | 1.312 | 0.940 → 0.900 |
| turns | Electricity | flame | 1.833 → 1.738 | 1.312 → 1.250 | 0.890 → 0.850 |
| turns | Slime | alone | 1.405 | 0.922 | 0.280 |
| turns | Slime | bolt | 1.464 | 1.031 | 1.411 |
| turns | Slime | pool | 2.074 | 1.414 | 0.751 |
| turns | Slime | steam | 1.762 | 1.375 | 0.900 |
| turns | Slime | flame | 1.810 | 1.312 | 0.870 |
| turns | Fire | alone | 2.071 | 0.922 | 0.410 |
| turns | Fire | bolt | 1.810 | 1.203 | 0.930 |
| turns | Fire | pool | 1.976 | 1.062 | 0.730 |
| turns | Fire | steam | 1.357 | 0.891 | 0.720 |
| turns | Fire | flame | 1.738 | 1.219 | 0.880 |
| live | Acid | alone | 1.429 → 1.405 | 0.938 → 0.922 | 0.268 |
| live | Acid | bolt | 1.387 | 1.012 → 0.934 | 1.035 |
| live | Acid | pool | 2.792 | 1.375 | 0.885 |
| live | Acid | steam | 1.884 → 1.860 | 1.334 → 1.311 | 0.976 → 0.931 |
| live | Acid | flame | 2.048 → 1.952 | 1.438 → 1.406 | 0.955 → 0.915 |
| live | Electricity | alone | 1.357 | 0.922 | 0.490 |
| live | Electricity | bolt | 1.363 | 1.000 → 0.906 | 1.250 |
| live | Electricity | pool | 2.048 → 2.000 | 1.168 | 1.074 → 1.058 |
| live | Electricity | steam | 1.738 | 1.312 | 0.940 → 0.900 |
| live | Electricity | flame | 1.976 → 1.881 | 1.406 → 1.344 | 0.940 → 0.900 |
| live | Slime | alone | 1.405 | 0.922 | 0.280 |
| live | Slime | bolt | 1.530 | 1.074 | 1.465 |
| live | Slime | pool | 2.048 | 1.383 | 0.765 |
| live | Slime | steam | 1.786 | 1.375 | 0.910 |
| live | Slime | flame | 1.952 | 1.406 | 0.920 |
| live | Fire | alone | 2.238 | 1.016 | 0.460 |
| live | Fire | bolt | 1.929 | 1.297 | 0.990 |
| live | Fire | pool | 1.887 | 1.057 | 0.790 |
| live | Fire | steam | 1.429 | 0.922 | 0.760 |
| live | Fire | flame | 1.786 | 1.312 | 0.940 |

## Reproduction

Use the GitHub Simulations workflow, example `damage_types`, arguments `clouds {part} {parts} 46800 GROUP`, count 2160. The group determines the sample. The count only allocates worker processes. Use two jobs for shots and gates, four for games, five for all. For example,

```sh
gh workflow run simulations.yml --ref ci/release-checks -f branch=0c6ac7f399f7993e1bd7a5026e1412dc3d273ea8 -f example=damage_types -f args='clouds {part} {parts} 46800 games' -f count=2160 -f jobs=4
python3 scripts/paired-clouds.py --table shots43/all.txt shots44/all.txt
python3 scripts/paired-clouds.py games43/all.txt games44/all.txt isolated/all.txt
cat games44/all.txt gates44/all.txt > control.txt
python3 scripts/paired-clouds.py control.txt trial/all.txt
```

| Build | Shots | Games | Other |
| --- | --- | --- | --- |
| 43, 04188b57 with probe 78ecc68c | 52093661759 | 52093658704 | |
| 43 with only the mist fix, 33b68ae9 | | 52093720224 | |
| 44, 5e73e04c with probe 0c6ac7f3 | 52093643899 | 52093641734 | gates 52094330741 |
| 44 trial, f8853982 | 52095295515 | | all (games and gates) 52095292962 |

The Tests workflow ran `-p harness --example damage_types clouds` in 52093722480. Two tests passed. The trial is a measurement branch only.
