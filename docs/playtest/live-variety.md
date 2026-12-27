# Live spell choice

Both bots used to start an equal-weight search at the first ready shortcut. They still try at most 48 previews. Their priority now starts at eight units per point of effective spell weight. A deterministic roll adds 0–39. Repeating a slot within ten seconds subtracts 26. The second distinct damage kind adds 18, and a paid bolt at an opponent in conducting mist adds 40 if the caster is clear. These are sorting hints. A nearer, separate cloud can intercept a bolt. The bot does not model the whole flood. It retains the leading ray’s preview across aim attempts and caches the book’s properties until the book or content changes.

Tactical keeps the roll until a cast so its existing rotation can reach every slot. Easy rolls each search. On respawn both forget the repeat penalty. The tests swap the equally priced spells across the two slots. Easy chose mixed liquids 45 of 48 times and Tactical 40. Both chose lightning 24 of 48 times with no mist or both seats inside, and 48 of 48 with only the opponent inside. These tests concern workshop spells. Archived modules are outside this comparison.

## Results

The comparison used 300 seeds starting at 5000 per bot and book set. Each plays both assignments of old and new in a duel. Score is wins plus half draws. The interval is a 95% normal approximation across the seed pairs. Minutes are complete non-overlapping 60-second windows. Different spells means different cast slots in these fixed books.

| Book | Bot | Distinct per match, old → new | Per minute | Repeat share | New score |
| --- | --- | --- | --- | --- | --- |
| Seven equal Balls | Easy | 2.34 → 7.00 | 2.23 → 6.77 | 5.36 → 1.19% | 61.83% ± 3.73 |
| Seven equal Balls | Tactical | 5.78 → 7.00 | 5.26 → 6.78 | 3.03 → 2.09% | 64.17% ± 3.78 |
| Ready-made | Easy | 6.20 → 6.20 | 6.04 → 6.02 | 22.48 → 20.38% | 50.58% ± 3.51 |
| Ready-made | Tactical | 6.20 → 6.19 | 5.84 → 5.83 | 25.10 → 24.99% | 49.00% ± 3.00 |

The first fixture puts Water, Fire, Acid, Ice, Snow, Oil and Electricity on seven four-point Balls in that order. The old order favors the first two. This is a strength gain for the tied book. Both ready-made point estimates lie within three percentage points of even. The intervals are too wide to establish equivalence within three points.

In separate three-bot trials on seeds 5000–5239, the beginner won 147 → 141 of 240 in BEE (61.3 → 58.8%) and 488 → 491 of 720 rotating BEE, EBE and EEB. In EEE the most used slot's share fell from 48.63% to 47.18%, repeats from 21.50% to 19.50%, and distinct spells in the first five casts of a life stayed at 3.73. TTT moved from 53.46% to 52.91%, 25.70% to 25.10%, and 3.53 to 3.52. Count only lives with five casts. The ready-made books already use almost all 6.2 aimable slots. There is little change in variety there.

## Work and reproducibility

The paired native timing probe alternates order and takes the best of three on the same 36,000 puppet ticks (Rust 1.97.1, states `0f87ae1ee79b06f5`). On the shared runner the mean in microseconds fell from 38.0 to 36.1 Easy and 68.3 to 64.1 Tactical. The p95 moved from 177 to 173 and 327 to 307. With gas present (23,932 ticks), p95 moved from 158 to 148 and 309 to 295. The median stayed near one microsecond. These are within-run comparisons only. In the Tactical starter duels, enemy Shock from fog discharges totaled 3903 → 3770, with 368 → 400 on a cast tick. There is no clear damage gain.

Use Simulations with `bot_compare` on measurement commit `759de62a`, arguments `{from} {count} 5000`, from 5000, count 300 (run 52076720323). Only that comparison branch includes the former bot. For `live_trials` use `{from} {count} BEE EBE EEB EEE TTT`, from 5000, count 240, on `f3a2fdcc` and `1fba5fad` (52076628423 and 52076626464). Run `python3 scripts/live-variety.py DIR` on each results download. The final revision `6e0370cf` kept Tactical’s shuffle tick after a knockout. The paired table predates that detail. Easy’s behavior is identical. The final agent tests (52076987835) include the choice, replay and rotation checks. The rotation test fails against the fresh-roll-per-retry implementation (52076928647).
