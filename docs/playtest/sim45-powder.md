# SIM 45 trial — why we kept SIM 44 Gunpowder

**Keep the existing rule.** We could throw players 60–150 px reliably, but that carried them clear of the Lava or Acid delivered by the same spell. The seven-point explosive powder Ball and both 17-point mixes then took the same 49, 51 and 51 health at 40, 100 and 220 px on the original range seed.

We left new blast embers out of living players' hitboxes and varied the powder shove. In every such trial, 19 of 24 flat shots moved the target at most two pixels. The other five sent them 329–476 px. At 2×, embers still blocked the way just outside the body. Adding Burning did no extra damage during the attacker's turn.

The last trial let recently blasted players pass through hot embers for the rest of the damage tick. The embers still burned them. Horizontal and vertical launch speeds together could reach 6 px per frame. It got the throw right and lost the payoff for mixing.

| Trial | Flat throws in band, turns | Kegs in band | HP/point vs best other shot | Turns walking, Lava / Acid | Live walking, Lava / Acid | First-turn finishes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SIM 44 | 0/24 | 12/16 | 1.24× | 1.65 / 1.81 | 1.32 / 1.45 | 7/90 |
| Clear body, 1.25× | 0/24 | 2/16 | 1.20× | 1.47 / 1.62 | 1.21 / 1.30 | 5/90 |
| Clear body, 1.5× | 0/24 | 8/16 | 1.20× | 1.43 / 1.62 | 1.18 / 1.28 | 6/90 |
| Clear body, 1.75× | 0/24 | 11/16 | 1.21× | 1.45 / 1.60 | 1.18 / 1.28 | 6/90 |
| Clear body, 2× | 0/24 | 14/16 | 1.21× | 1.45 / 1.60 | 1.18 / 1.28 | 6/90 |
| 2× plus Burning | 0/24 | 14/16 | 1.21× | 1.45 / 1.60 | 1.18 / 1.27 | 6/90 |
| 2× with loose embers and speed limit | 24/24 | 15/16 | 0.82× | 1.00 / 1.05 | 1.00 / 1.00 | 1/90 |

The range used eight paired starts at each distance. HP per point compares the attack turn against the best of six alternatives. Mix columns divide damage by powder alone, aiming for at least 1.30 each. The target walks right for a second after a half-second reaction, as soon as its own turn allows. Turns include the defender's response. Live covers five seconds. Even against a still target the last trial gave only 1.00 / 1.04 in turns and 1.00 / 1.03 in Live.

Round-four duels used the original ten books and 3°/3 power error. At 180 four-player tables the final mixes averaged 1.65 / 1.38 per shot relative to powder alone. Spell choice, cost and firing order differ there, so keep the paired range check too. [Full measurements, recipes and reproduction commands](https://github.com/intendednull/artificers/blob/7b475d88273297505871688e3d3287a411787c64/docs/playtest/sim45-powder-measurements.md)
