# Damage per tick in SIM 43

> The numbers of SIM 43. Since SIM 44 a chain explosion takes **20** per tick instead of 30 and shoves a player once in a tick:
> [Gunpowder in SIM 44](sim44-powder.md).

## Release decision

Use two ticks a second. A player in both pools for five seconds now loses **110 of 120 HP** to the pools themselves. A direct hit, fall or another kind can finish them off.

- Lava deals **6 per tick**, or 60 over a standard turn.
- Acid pools deal **5 per tick**, or 50 over a standard turn.
- Flame clouds deal **5**, steam **4**, Fire **3** and Ember **2** per tick.
- Acid and slime mists deal **4** per tick.
- Charged mist and its automatic pulse deal **2**, or **4 Wet**. A paid lightning discharge raises the tick to **5**, or **10 Wet**.
- A powder chain deals **30** per tick.

On the same 180 seed pairs (10401–10580) used in the opening study, A used Lava 8 and Acid 7. B used Lava 6 and Acid 5 with the previous clouds (flame 6, steam 5). The release also lowers flame and steam by one so Lava stays hottest. Aim error means 3° and 3 power points. Each cell counts 360 games. The last column excludes draws.

| Book, aim | A → B opening KOs | A → B opener wins | A → B mixed win share |
| --- | --- | --- | --- |
| Pools, exact | 136 → 24 | 304 → 299 | 57.5% → 58.9% |
| Pools, error | 45 → 6 | 237 → 249 | 61.0% → 58.4% |
| Burst, exact | 124 → 85 | 260 → 257 | 69.5% → 68.6% |
| Burst, error | 29 → 25 | 226 → 199 | 59.1% → 59.7% |
| Ready-made, exact | 8 → 0 | 241 → 243 | — |
| Ready-made, error | 2 → 0 | 193 → 184 | — |

With error the pool KO rate fell from 12.5% to 1.7%. All six happened when the mixed book opened, as did all 25 burst KOs. The conditional rates are 6/180 and 25/180. On the original aim grid the B pool mix at 100 px scored 128, 130 and 145 in Live and 123, 133 and 149 in turns against 84, 94 and 104. Across the 96 held-out shots, 84 reached 1.25×. The two lowest mean ratios were 129.75/104 Live and 129.875/104 turns at 100 points and 100 px.

A error runs used `fec3e636` (52065108474). B used `acf009cc` (52065119714, 52065122088 and 52065136400). Use `opening_advantage` with `{part} {parts} human` to repeat the three error rows.

### Final confirmation with flame 5 and steam 4

| Book | Opening KOs, exact | Opening KOs, 3° / 3 power | Mixed wins, exact | Mixed wins, 3° / 3 power | Mixed wins, Live |
| --- | --- | --- | --- | --- | --- |
| Pools | 24/360 | 6/360 (1.7%) | 205/349 (58.7%) | 204/347 (58.8%) | 105/180 (58.3%) |
| Burst | 85/360 | 25/360 (6.9%) | 244/353 (69.1%) | 207/347 (59.7%) | 145/179 (81.0%) |

The win denominators exclude draws. In the 360 ready-made games with aim error the opener won 180, with eight draws and no opening knockouts. Human-aim KO counts were unchanged from B, and mixed win shares with error moved less than half a percentage point. For a sense of uncertainty, the approximate 95% half-widths across maps on mixed win share with error were 5.0 percentage points for pools and 6.7 for burst.

The mixed shot beat the stronger single in all 96 comparisons and reached 1.25× in 84. All twelve mean pairs matched B. At 100 px, mixed / single means at 42, 64 and 100 points were 120.5/84, 124.25/94, 129.875/104 in turns and 123.25/84, 121.375/94, 129.75/104 in Live.

Reproduce on `d26597dd` using `opening_advantage` with `{part} {parts} human` (52067295085), `damage_types` with `confirm {part} {parts} 10401` (52067415839), and `holdout {part} {parts} 7301` (52067297055). The first and last used `938e94f4` with identical rules. The confirm rows end with the initial seat and a flag for a knockout during turn zero.

## Earlier calibration on A

The remaining tables document the earlier experiments and explain the choice to revisit the pools. Values below refer to A unless marked otherwise.
Keep **two world damage ticks per second**. The 42-, 64- and 100-point mixed pools beat their single-liquid controls by at least 25% in 90 of 96 held-out shots. Over complete mirrored matches with seven-slot books, that became 57.0% of decided games in turns and 58.7% in Live on the first 540 games.

- Acid pools deal **7 HP per tick**. Acid mist stays at 4.
- Charged mist and its automatic last pulse deal **2 dry, 4 Wet**.
- Lightning cast through a cloud, including a paid later stage, deals **5 dry, 10 Wet**. A direct bolt also lands immediately.
- Gunpowder chains deal **30 per tick**, regardless of grain count.
- Lava stays at **8 per tick**, so five seconds costs 80 of 120 health.

## 1. Equal price, same delivery

Start with `ball on_impact`. Use one row of the following table to make three spells. For the mixed shot, alternate `liquid:Acid` and `liquid:Lava`, Acid first. For the controls, use only Lava or only Acid. Each number is the count of `size_up` immediately after that Liquid.

| Price | Size levels in emission order | Live mixed vs best single | Turns mixed vs best single | Live world Burn + Corrode | Turns world Burn + Corrode |
| --- | --- | --- | --- | --- | --- |
| 42 | 6, 5 | 166 / 104 | 159 / 104 | 72 + 70 | 72 + 63 |
| 64 | 4, 4, 3, 3 | 164 / 114 | 169 / 114 | 72 + 58 | 72 + 63 |
| 100 | 4, 4, 4, 4, 4, 4 | 183 / 124 | 189 / 124 | 80 + 64 | 80 + 70 |

These are the tuning shots at 100 px, seed 11. The remaining damage comes from direct hits and motion. The two world kinds landed in the same tick. At 220 px, the mixed shot did 155, 146, 149 in Live and 161, 152, 164 in turns against 96, 106, 116.

### Fresh seeds

Mean damage on seeds 7301–7308, mixed / stronger single for each seed. Ranges show the mixed minimum and maximum. Each pair of columns uses exactly the same aims on both versions. The last column counts the times the mix reached 1.25×. It reached that ratio zero times in SIM 42.

| Mode | px | Points | SIM 42 | SIM 43 | SIM 43 range | ≥1.25× of 8 |
| --- | --- | --- | --- | --- | --- | --- |
| Live | 100 | 42 | 125.8 / 112 | 160.1 / 104 | 149–166 | 8 |
| Live | 100 | 64 | 136 / 122 | 153.3 / 114 | 144–163 | 8 |
| Live | 100 | 100 | 145 / 132 | 160.5 / 124 | 150–172 | 5 |
| Turns | 100 | 42 | 70.4 / 65 | 156 / 104 | 145–166 | 8 |
| Turns | 100 | 64 | 81 / 75 | 158.9 / 114 | 149–169 | 8 |
| Turns | 100 | 100 | 91 / 85 | 161.3 / 124 | 149–179 | 6 |
| Live | 220 | 42 | 121 / 105 | 153.8 / 91 | 135–161 | 8 |
| Live | 220 | 64 | 126 / 110 | 147.6 / 96 | 138–160 | 8 |
| Live | 220 | 100 | 128 / 115 | 144.1 / 101 | 133–171 | 8 |
| Turns | 220 | 42 | 65.9 / 58 | 144.4 / 91 | 119–161 | 8 |
| Turns | 220 | 64 | 71 / 63 | 145.3 / 96 | 119–159 | 7 |
| Turns | 220 | 100 | 76 / 68 | 143.4 / 101 | 136–150 | 8 |

The mix beat the better control in all 96 shots and reached the target in 90. The same eight seeds recur across the twelve rows. This comparison holds delivery constant and says nothing about the best possible powered direct shot. In particular, mists competing for the same heavy channel can displace each other, and On Expire can delay a cloud past the end of a turn. A single hit can launch a player out of a good combination.

### Complete matches

Both Tactical bots got one equipped slot. Mixed had Acid then Lava, single had two Lava jets using the same Size levels. The other six slots give the common fallback. The 15 shipped arenas each got a different seed (8401–8415), played both ways round, for 30 games per cell. A win belongs to the mixed seat. No timeouts.

| Mode | Price | SIM 42 W–L–D | SIM 43 W–L–D |
| --- | --- | --- | --- |
| Turns | 42 | 12–17–1 | 18–12–0 |
| Turns | 64 | 15–15–0 | 16–12–2 |
| Turns | 100 | 14–16–0 | 16–13–1 |
| Live | 42 | 19–11–0 | 17–13–0 |
| Live | 64 | 20–10–0 | 15–15–0 |
| Live | 100 | 15–15–0 | 15–15–0 |
| Both | All | 95–84–1 | 97–80–3 |

A whole duel tests a different claim from a shot on level ground. There is no clear improvement in overall wins in this sample. Turns went from 41 to 50 mixed wins in 90, Live from 54 to 47. Games on the same arena are related.

### What the bots can see

Turn Tactical first ranks trajectory previews by estimated hits, blast, terrain and proximity. The shortlisted plans run in a copy of the sim through the turn. [Verification](../../crates/agent/src/bot.rs) awards ten points per enemy HP lost plus a knockout bonus. It also rewards new Burning and Corroding. It can credit the second type through actual loss if the aim survives the shortlist. [Live Tactical](../../crates/agent/src/live.rs) tries the highest ready spell weight first with slot order breaking ties. It stops at the first acceptable landing and does not simulate the next few seconds of damage to rank the alternatives.

### Where the per-hit advantage goes

In the [full-book fixture](../../crates/harness/examples/damage_types/duels.rs), all seven slots mix Acid and Lava. The other seat replaces Acid with Lava at the same price and has identical Swift, delivery and recovery. The 100 points buy three elemental Ball-to-liquid combinations, one Ball with two Liquid payloads, and three uncarried double jets. Each pair swaps books across the same seats. Seeds start at 9401, twelve per map in turns and six per map in Live.

| Mode | One equipped spell, W–L–D | Seven equipped spells, W–L–D | Full book, mixed win share | Excluding draws |
| --- | --- | --- | --- | --- |
| Turns | 50–37–3 | 200–151–9 | 55.6% | 57.0% |
| Live | 47–43–0 | 105–74–1 | 58.3% | 58.7% |

The approximate 95% half-widths across 15 map averages are 7.6 and 8.4 percentage points respectively. The arenas are fixed, so these are descriptive. The full-book comparison changes recipes, prices per slot and seeds as well as fallback availability. It cannot isolate the causal effect of fallback.

For each equipped cast, count ticks in which the opponent actually takes both Burn and Corrode. Stop on the next cast by that seat, the end of the turn or match, or after ten damage ticks. Each kind can arrive on a different frame. The observation includes existing terrain, the opponent’s own hazards and previous spills. It measures what the victim experiences, without assigning all of it to the new spell. In Live the all-Lava seat also saw overlaps after 438 of 2,573 casts, so that background matters.

| Mixed seat | Equipped / all casts | Either kind | Both in a tick | Of those, only 1–2 ticks | Mean ticks together when present |
| --- | --- | --- | --- | --- | --- |
| Turns, one slot | 94 / 129 | 84 | 75 | 16 | 5.03 |
| Turns, seven slots | 492 / 492 | 394 | 300 | 53 | 5.24 |
| Live, one slot | 184 / 3,509 | 37 | 19 | 18 | 1.32 |
| Live, seven slots | 2,528 / 2,528 | 1,596 | 943 | 644 | 2.37 |

On the single-slot Lava side, the equipped spell was used 65/100 times in turns and 187/3,508 times in Live. The fallback dominates Live. In turns, when both types connect, the exposure often lasts long enough to matter.

A separate choice probe gives **each bot both 20-point options**, the same Ball releasing Acid + Lava or Lava + Lava. Swap the slot order and inspect each seat’s first cast. In turns 38/41 chose mixed with mixed first, 34/41 with mixed second, with 38 seats never casting. Live chose slot zero 120/120 times, 60 of each recipe. This is a result for these two equal-price options.

### Immediate hits and the first seat

Repeat the pool comparison and add a [second seven-slot book](../../crates/harness/examples/damage_types/books.rs) with exploding Balls, powder, acid, a charged plume and a Line. Its Lava control keeps the same explosions and all the same paid runes. It uses one element but can still inflict direct Blast. Both sides spend 100 points. These are new seeds 10401–10580, with the first 90 used for Live too.

| Book | Mixed W–L–D | Mixed win share, all games | Mixed opens, W–L–D | Mixed goes second, W–L–D | Opener wins |
| --- | --- | --- | --- | --- | --- |
| Two liquids, turns | 200–148–12 | 55.6% ± 7.4 pp | 168–12–0 | 32–136–12 | 304/360 (84.4%) |
| Immediate combinations, turns | 241–106–13 | 66.9% ± 6.4 pp | 167–13–0 | 74–93–13 | 260/360 (72.2%) |
| Immediate combinations, Live | 128–51–1 | 71.1% ± 11.6 pp | — | — | — |

Intervals use the same map grouping as the first full-book sample. The immediate book won **42 more games going second** and one fewer going first. On its casts the opponent experienced at least two world kinds at once 320/400 times in turns and 1,196/4,178 in Live. Among those exposures, 127 and 973 respectively lasted just one or two overlapping ticks. Here the counter includes any two world kinds, with the same observation window as before. These results support combinations that hit quickly, without increasing every hazard’s damage.

### Opening advantage on ready-made books

Each row uses 360 mirrored Tactical duels per version. There are 12 seeds per arena and two seat orders. Across the 15 maps each distinct pairing of the five lessons gets 18 seeds. Use the same turn noise and starting seat in both directions. The league’s normal bot path skips extra shake. This fixture explicitly applies its bell-shaped error to Act::Cast, with standard deviations in degrees and power points. Stroke inputs stay as drawn.

| Books, external error | SIM 42 opener wins | SIM 43 opener wins | Change in percentage points (approx. 95%) | Games with opening KO, 42 → 43 |
| --- | --- | --- | --- | --- |
| Ready-made, exact | 234 (65.0%) | 241 (66.9%) | +1.9 (−4.6 to +8.5) | 0 → 8 |
| Ready-made, 3° | 186 (51.7%) | 191 (53.1%) | +1.4 (−5.2 to +8.0) | 0 → 3 |
| Ready-made, 3° and 3 power | 188 (52.2%) | 193 (53.6%) | +1.4 (−3.6 to +6.4) | 0 → 2 |
| Two liquids, exact | 331 (91.9%) | 304 (84.4%) | −7.5 (−15.4 to +0.4) | 2 → 136 |
| Immediate combinations, exact | 244 (67.8%) | 260 (72.2%) | +4.4 (−4.6 to +13.5) | 161 → 124 |

Denominators include draws. Compute the paired change within each map and use the 15 map means with a t interval (14 degrees of freedom). There is no clear broad increase on ready-made books. In exact play the largest increases were on Belltower Foundry (11 to 18 opener wins out of 24) and Sunken Orchard (16 to 22). Each is a small sample selected after looking at all maps. The specialist fixtures already leaned toward the opener on SIM 42. A win for the starting seat can take many turns.

The [opening example](../../crates/harness/examples/opening_advantage.rs) uses `-f example=opening_advantage -f args='{part} {parts}' -f count=1800 -f jobs=2`. Supply the SIM 42 and SIM 43 downloads in that order to `scripts/damage-report.py` for paired changes.

### Five strongest different mixes per price

Seed 11, 100 px. Rank the 18 tested combinations by their lower damage across the two modes, then by their sum. Require at least two kinds of 8 HP each in both modes, counting the spell’s own blast or bolt. A powered bolt or blast can contribute even when the world types never coincide. These recipes use different deliveries from the controls above.

Read each cell as **Live / turns (rank)**. To build a recipe, put `on_impact` between the opening and payload. The Size lists below give one number per payload copy. Repeat the entire payload once per number and append that many `size_up` to the last emission of that copy. A zero still gives one copy. For instance the 42-point first row is `ball element:Gunpowder on_impact ball explosive liquid:Acid ball explosive liquid:Acid`.

| Opening | Payload | 42 | 64 | 100 |
| --- | --- | --- | --- | --- |
| `ball element:Gunpowder` | `ball explosive liquid:Acid` | 201 / 200 (1) | 221 / 217 (1) | 221 / 217 (2) |
| `ball create_terrain:Gunpowder` | `ball volcano gas element:Acid` | 195 / 194 (2) | 209 / 211 (2) | 243 / 242 (1) |
| `ball element:Gunpowder` | `ball explosive liquid:Lava` | 191 / 191 (3) | 221 / 205 (3) | 221 / 210 (3) |
| `ball` | `liquid:Acid liquid:Lava` | 169 / 162 (4) | 189 / 189 (4) | 189 / 189 (4) |
| `ball element:Gunpowder` | `ball explosive gas element:Electricity` | 136 / 145 (5) | 150 / 150 (5) | 183 / 169 (5) |

| Payload | Size at 42 | Size at 64 | Size at 100 |
| --- | --- | --- | --- |
| Exploding Ball and either liquid | 0, 0 | 1, 1, 0 | 7, 7, 6 |
| Volcano and acid mist | 4 | 2, 2 | 4, 3, 3 |
| Two liquids | 2, 1 | 2, 2, 2 | 8, 8, 8 |
| Exploding Ball and charged mist | 8 | 5, 4 | 6, 6, 5 |

For the Volcano at 42 and 100 only, add one `range_up` before the trigger. To try fire with a blast, replace Electricity in the fifth row with Fire for 120/112, 144/143 and 182/159. For a cloud over a pool without an explosion, try `ball` with `liquid:Acid gas element:Slime` and Size lists (1, 0), (1, 1, 1) or (7, 7, 7) for 132/132, 139/128 and 139/139. At 42, 64 and 100 the same recipe with charged mist scored 116/109, 132/118 and 121/125.

## 2. Standing in one type

| Source | SIM 42, Live / turns | SIM 43, Live / turns | World damage over ten ticks of continuous exposure in SIM 43 |
| --- | --- | --- | --- |
| Gas Electricity | 104 / 76 | 40 / 40 | 40 Wet |
| Ball → Liquid Acid | 51 / 35 | 89 / 89 | 70 |
| Ball → Liquid Lava | 105 / 58 | 91 / 91 | 80 |
| Charged cells | — | — | 50 dry, 100 Wet |
| A bolt discharging a cloud each tick | — | — | 50 dry, 100 Wet |

The measured totals include the carrier hit and any movement damage. The last column is rate arithmetic, independent of how long the shot actually holds the player in the hazard. Explosions require a new reaction. Direct bolts, the shot’s own blast and the endgame tide are outside this standing-exposure comparison.

The five-point cloud used to deal 52 Shock plus 52 Choke in Live. In the first SIM 43 experiment, 4 contact and 10 discharge produced 92 Shock. Leaving contact at 4 and dropping the discharge to 5 still gave 82. Separating the pulse from a paid discharge cut that to 40.

**Cast through charged mist for 10 instead of 4 on a Wet target.** The damage clock pays the extra 6 at once. The direct bolt is separate. On all eight Live seeds 11–18, aim the cloud at −15° and power 50, then fire a Line with Electricity on frame 65. At ±15° the line missed the body and raised the five-second total from 40 to 46. At 0° it hit for 24 directly and moved the victim out of the mist. The world did 18 for a total of 42. Even with a stronger tick, moving a victim out early can change the result.

## 3. Opening knockouts

Ten books from the shipped lessons. Eight replace the first spell with `ball element:Gunpowder on_impact ball explosive` and clear three other slots. Two keep the unmodified lesson. Tactical chooses the actual shot. Each block plays all 90 ordered pairs with map rotation and the ordinary seat draw. Seeds 43000–43089 were used for tuning and 43090–43269 reserved. A self-knockout or mutual knockout counts as one game with a knockout. The denominator includes casts of other spells and passes.

| Rules | Training KOs / 90 | Reserved KOs / 180 | Powder openers, training / reserved |
| --- | --- | --- | --- |
| SIM 42 | 55 | 118 | 61 / 125 |
| Initial SIM 43 flat 30 | 2 | 4 | 58 / 115 |
| Same, 15 plus 2 for each further grain reaching the player, up to 45 | 4 | 9 | 62 / 123 |
| Acid 7 and discharge 5, flat 40 | 4 | 7 | 57 / 110 |
| Acid 7 and discharge 5, flat 30 before the mist split | 2 | 5 | 53 / 108 |
| Final flat 30 | 2 | 5 | 53 / 108 |

For the reserved block, 95% Wilson intervals are 58.4–72.1% on SIM 42 and 1.2–6.3% on the final rules. These describe this rotation of public books. It uses neither league submissions nor league scripts.

Flat 40 put the 42-point Gunpowder Ball followed by an exploding Ball ahead of the single-element alternatives tested at 100 px (136 Live and 130 turns, including the direct hit, blast, falls and Burn). Flat 30 scored 126 and 120. The grain counter adds state for little separation on this fixture. The 14-point Gunpowder Volcano still deals more than a full health bar at flat 30 (155 Live and 151 turns, including Lava and movement). No cap was introduced.

## 4. Short spells

The Live search covered 145,654 active emitter-first pairs and triples costing up to 30 points, plus 25 lone emitters. No cast reached four or five kinds on either version, even counting 1 HP. In SIM 43, 148 recipes dealt three **world** kinds within a single tick. This covers every workshop material binding, default terrain stamps, and Brush’s straight-stroke fallback. Different terrain, custom shapes, ranges and aims can change the answer. Idle cards collapse to shorter recipes. Different orders are listed separately.

Use the better of two attempts at 100 px (0°/100 or 15°/75), separately for each metric. Rank pairs and triples by the exact fraction, then total damage and recipe text. The kinds column counts at least 8 HP of each kind except direct hits, falls and slams. This keeps shot Blast and bolt Shock in the historical comparison. The last two `short` columns on SIM 43 give peak simultaneous world kinds without a threshold and number of world kinds reaching 8 HP over the shot.

### Kinds per point

| Rank | SIM 42 | Ratio | SIM 43 | Ratio |
| --- | --- | --- | --- | --- |
| 1 | `brush:Acid explosive` | 3/6 | `brush:Acid explosive` | 3/6 |
| 2 | `liquid:Acid explosive` | 3/6 | `liquid:Acid element:Electricity` | 2/5 |
| 3 | `liquid:Acid explosive range_up` | 3/7 | `liquid:Acid element:Fire` | 2/5 |
| 4 | `liquid:Acid range_up explosive` | 3/7 | `liquid:Acid trail` | 2/5 |
| 5 | `brush:Gunpowder trail` | 2/5 | `liquid:Acid element:Gunpowder explosive` | 3/8 |
| 6 | `liquid:Acid element:Electricity` | 2/5 | `liquid:Acid explosive element:Gunpowder` | 3/8 |
| 7 | `liquid:Acid element:Fire` | 2/5 | `line element:Acid explosive` | 3/8 |
| 8 | `liquid:Acid trail` | 2/5 | `line explosive element:Acid` | 3/8 |
| 9 | `brush:Acid trail` | 2/5 | `brush:Acid explosive power_up` | 3/8 |
| 10 | `ball explosive` | 2/5 | `brush:Acid power_up explosive` | 3/8 |

### Damage per point

| Rank | SIM 42 | Ratio | SIM 43 | Ratio |
| --- | --- | --- | --- | --- |
| 1 | `ball create_terrain:Slime element:ArcaneFlux` | 1314/10 | `liquid:ArcaneFlux timed_fuse liquid:Slime` | 300/12 |
| 2 | `ball element:ArcaneFlux create_terrain:Slime` | 1314/10 | `ball create_terrain:Slime element:ArcaneFlux` | 234/10 |
| 3 | `liquid:ArcaneFlux timed_fuse liquid:Slime` | 1139/12 | `ball element:ArcaneFlux create_terrain:Slime` | 234/10 |
| 4 | `line create_terrain:Slime element:ArcaneFlux` | 1021/11 | `brush:Acid element:Lava trail` | 150/7 |
| 5 | `line element:ArcaneFlux create_terrain:Slime` | 1021/11 | `brush:Acid trail element:Lava` | 150/7 |
| 6 | `liquid:ArcaneFlux when_near brush:Slime` | 733/13 | `brush:Lava element:Acid trail` | 143/7 |
| 7 | `brush:Gunpowder volcano` | 493/9 | `brush:Lava trail element:Acid` | 143/7 |
| 8 | `brush:Gunpowder trail` | 248/5 | `brush:Lava range_up` | 80/4 |
| 9 | `brush:Gunpowder trail volcano` | 545/11 | `liquid:Acid element:Gunpowder explosive` | 157/8 |
| 10 | `brush:Gunpowder volcano trail` | 545/11 | `liquid:Acid explosive element:Gunpowder` | 157/8 |

Slime with Arcane Flux fell from 1,314 to 234 on the same search aims. The wider isolated-spell grid found 246 in Live, including 195 from hits and movement, 40 Blast and 11 Burn. In turns it found 108 (85, 20 and 3 respectively). A single Lava Brush reached 80 for 3, outside the pair/triple ranking.

## 5. Global rate

Hold damage per tick fixed. The 42-point columns compare mixed and Lava-only double jets at 100 px. KOs count games with at least one knockout in the opening turn.

| Hz | Five-point charged mist, Live | Live 42 | Turns 42 | Training KOs / 90 | Reserved KOs / 180 | Full five seconds in Lava |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 20 | 99 / 64 | 99 / 64 | 0 | 0 | 40 |
| 2 | 40 | 166 / 104 | 159 / 104 | 2 | 5 | 80 |
| 3 | 56 | 241 / 136 | 217 / 136 | 8 | 10 | 120 |
| 4 | 76 | 301 / 176 | 276 / 176 | 11 | 32 | 160 |

At 1 Hz the mixed example no longer takes a full bar. At 3 and 4 Hz Lava alone can. Raising the tick rate to raise overall damage would undo the time to escape.

## How to reproduce the measurements

The [damage_types example](../../crates/harness/examples/damage_types.rs) runs on the standard GitHub Simulations runners. Use the same arguments on both revisions. For example, to compare the same 270 openers and the fixed spell panel, run the following for each revision and give each download its own directory.

```sh
gh workflow run simulations.yml -f branch=REVISION -f example=damage_types -f args='panel {part} {parts} 11' -f count=270 -f jobs=4
gh run download RUN --name results --dir out
python3 scripts/damage-report.py out/all.txt
```

Use a branch or full commit ID for REVISION. Only the part numbers split the work. The workflow's count is a placeholder here. The last argument sets the shot seed. The example also runs directly with `cargo run --release -p harness --example damage_types -- panel 0 1 11`.

| Suite | What each complete run covers |
| --- | --- |
| `panel` | 270 openers, powder, elemental casts and the On Expire and When Near chains |
| `pairs` | Simultaneous clouds |
| `layers` | Two liquids or a liquid and a gas, plus simple casts |
| `final` | Panel and layers |
| `holdout` | Layers on eight seeds starting with 7301, using the short aim grid at both distances |
| `search` | Active short recipes on seed 11 |
| `rates` | Openers, simple casts, layers, powder and elemental casts |
| `duels` | Openers only |
| `blast` | Openers, Gunpowder and Slime, matched detonations and clouds |
| `stack` | A plume over two liquids |
| `mixes` | 18 combinations per price in both modes |
| `matches` | One-slot mirrored Tactical matches starting with seed 8401 |
| `audit` | Repeat those games with cast counts and run full books and choice probes starting at 9401 |
| `impact` | Immediate combinations and another double-jet sample starting at 10401 |
| `shock` | Follow a charged cloud with a bolt on eight seeds starting at 11 |
| `verify` | Search, shock and panel including layers |

The shot fixture is a flat, windless duel against a passive target with 5,000 HP. Knockback and falling still work. Count one actual turn after casting or 300 Live frames. An unusually long flight can extend a turn. Both versions count turns, so the opponent’s next action cannot extend the measurement. The aim grid runs from −30° to 85° in 5° steps at powers 35, 48, 61, 74, 87 and 100. Simple casts and isolated sources use 15° steps at 50, 75 and 100 power, at 100 px only. Holdout uses this smaller grid at both distances. Each recipe gets its own best aim, with the first maximum breaking ties. These are achievable hits on this grid, not expected damage against moving players.

Read `shot` rows as label, seed, mode, distance, price, damage in one and three turns, number of kinds reaching 8 HP, hits/falls/slams, five totals, angle, power and recipe. The arrays always use Blast, Burn, Corrode, Shock, Choke in that order. The last two fields on the tuned build give just the world's five totals and the maximum number of world kinds in the same damage tick. Only real match events count. The earlier builds lack that flag, so all-version rankings include bolts and the shot's explosion in Shock and Blast.

## Revisions and run ledger

Rust 1.97.1 from the repository pin on GitHub’s Linux runners. These are game outcomes. Wall time on a shared runner has no bearing on them. Use the corresponding example revision when replaying the old rules, because SIM 42 lacks the `ticked` event field. For the newer rules all suites are together at `d404e4a4`. The holdout and original matches predate the charged mist split. Those pool recipes have no electricity. The audit repeated the original matches after the split and returned the same six win/loss/draw counts.

| Experiment | Revision | GitHub Actions run |
| --- | --- | --- |
| SIM 42 panel, search, layers, holdout, matches | `821b88a5`, `28edfa10`, `3bae5b1d`, `3bae5b1d`, `c14d2591` | 52054117117, 52054812821, 52055646674, 52055860052, 52059308464 |
| Initial SIM 43 panel, growing powder | `0ef6da42`, `343f23aa` | 52054691250, 52054996795 |
| Flat 40 and 30 with stronger acid | `2573313a`, `7ede5c3c` | 52056730433, 52056758652 |
| Before the mist split, final panel, holdout, matches | `7ede5c3c`, `1b124232`, `baf4b450` | 52055557470, 52057436094, 52059296918 |
| Final SIM 43 verify and mixes | `81255687`, `cbe8583a` | 52059858443, 52060101234 |
| 1, 3 and 4 Hz experiments | `a22261a2`, `196497da`, `6d875070` | 52059932359, 52060176995, 52060377411 |
| Opening advantage on SIM 42 and 43 | `aa25c823`, `d404e4a4` | 52062737448, 52062726274 |
| Audit and immediate hits | `40e93efb`, `5bc53966` | 52060487184, 52061723926 |

Run `cargo nextest run -p harness --example opening_advantage --example damage_types` to check prices, attribution, the mist follow-up, clock overlap, mirrored book costs and the end of a partial exposure window. The paired runs print damage **taken** by each seat including its own mistakes, in Impact, Blast, Burn, Corrode, Shock, Choke order. The last column of the latest format is the initial active seat. Only use that seat in turns. The `window` rows give the actual seven cast counts, exposures, a histogram for zero through ten overlapping ticks, and the opening slot (255 if unused). In the choice test, true means mixed was in slot zero.
