# Starter spellbooks under SIM 19 · 14 December 2026

All four books have a useful first action, a repeatable build, a turn-one breach and at least two ways to attack. **Teach S4 as the common breach slot.** The clearest opportunities are showing how to aim Vial's Mole Acid and making Geoclast's first attack easier to find. Keep the large payloads and chain reactions.

## First turn

S1–S4 start ready in Duel. S5–S7 all earn Ultimate status by weight and warm up for one turn. In Live those three now open at 900 ticks, including S5, which used to open at 360. The weights below count active runes. The waits are Duel turns after use. Each row gives one simple shot at a stationary target 80 px away, full power, level aim. Tick 1 includes launch.

| Book | S1–S7 weights | S1–S7 waits | First useful shot | Second attack mode |
| --- | --- | --- | --- | --- |
| Ignis | 3 3 5 5 9 14 12 | 0 0 1 1 3 4 4 | S1 Ember Dart hit for 12 on tick 8 | S4 Magma Lance hit on tick 1 and caused a later slam. S3 delayed its blast until tick 90. |
| Volta | 4 3 4 8 10 13 14 | 0 0 0 2 3 4 4 | S3 Gale Saw hit for 28 on tick 9 | S4 Thunder Cleaver hit and blasted on tick 8. S2 Storm Pillar launched the target into a damaging fall. |
| Vial | 3 3 5 7 9 12 15 | 0 0 1 2 3 4 4 | S2 Acid Geyser hit for 6 on tick 11, then acid contact hurt on tick 25 | S3 Shroom Trampoline blasted the target while adding a bouncing surface. |
| Geoclast | 3 3 6 7 9 9 12 | 0 0 1 2 3 3 4 | S4 Mole Shatter dealt 10 blast damage on tick 7 | S3 Avalanche Drop buried the approach in sand. Raising aim 10° added blast damage. S5 Forge Lance offers a straight hit from turn two. |

## What changes the route

A fresh target lane measured construction. Separate shots at solid Stone measured the largest continuous opening after 120 ticks, excluding solid and powder cells. The wall was 12 px thick. Thunder Cleaver cuts down, so its target was a 20 px thick shelf above a void. These are clear lines through the obstacle. Walking through a wall also needs 14 px of headroom and safe footing.

| Book | Repeatable construction | S4 aim and result |
| --- | --- | --- |
| Ignis | S2 Slag Bastion left 1,114 Stone cells | Level. Magma Lance removed 168 Stone cells, leaving **12 px** clear after debris settled. |
| Volta | S1 Cryo Bridge left 1,188 Crystal cells, S2 added a tall Ice column in its own trial | Level into the shelf. Thunder Cleaver opened an **8 px** vertical shaft. |
| Vial | S1 Spore Dome left 1,114 BouncyShroom cells | 15° up. Mole Acid opened a **9 px** slit and released acid. Level aim landed at x143, short of the wall at x160. |
| Geoclast | S1 Runic Painter left 2,141 Stone cells on a straight cast. A separate freehand wall with a lip covered every planned pixel. S2 also built a dome. | Level. Mole Shatter converted Stone into falling Sand and left **29 px** clear above the pile. |

## Recommendations and preview limits

- **Ignis** — Keep the order. Show the resting point and remaining fuse on S3. The preview stops at the floor on tick 8, 82 ticks before the blast. On the next turn S5 follows its blast with oil, S6 with lava. S7 raised a gunpowder column after the delay.
- **Volta** — Keep the bridge first and point players to S3 for immediate damage. Show a downward cut at S4's impact. S5 and S6 both produced water and electrical contact damage. S7 hit instantly with the beam. The lead preview alone cannot explain the lightning that follows.
- **Vial** — Demonstrate S2 followed by a shallow lob with S4. The S2 preview uses an instant ray even though the stream takes time to reach the target. S5 delivered ArcaneFlux, S6 produced acid and toxic gas, S7 blasted and released acid. In a temporary in-memory S4 comparison, replacing only Canister with Spark Bolt kept 7 points and cooldown 2. Level aim then cut the wall and hit the unobstructed dummy for 12 on tick 8 in separate trials. At +15° the bolt flew off the map in the dummy lane. Keep the lob if teaching the arc works. Try the bolt if new players repeatedly hit the ground short.
- **Geoclast** — Keep freehand S1. Try swapping S2 and S3 to expose a damaging fan earlier while keeping S4 consistent across books. Show a slightly raised aim. At +5° the centre preview reached the dummy but the live fan dealt no damage. A frozen lead path cannot account for sand placed by earlier impacts. Teach S5 with two walls. The lance bored the near one and its payload turned the far one to Metal. It cannot refill empty air. S6 drew Metal and S7 hit immediately with the beam.

## Scope and reproduction

The recorded shots, damage and terrain measurements come from SIM 18 at `0e3b626` with rustc 1.97.1 (8bab26f4f 2026-07-14). The SIM 19 rules above use the same shipped recipes at `52f0d96`. Run the role checks from the repo root.

```sh
env CARGO_BUILD_JOBS=1 CARGO_PROFILE_TEST_DEBUG=0 nice -n 15 nix develop .#headless -c cargo test --offline -p content --test starter_roles -- --nocapture --test-threads=1
```

The test loads the shipped books, checks rune targets and Duel and Live readiness, then uses fresh calm 512×288 Sandbox lanes, seed 42, caster x100, floor y220. Angles use 182 aim units per degree. All 28 slots get a preview and live cast. Moving projectiles are checked against the first preview point. Role checks sample damage events and surviving material. Exact timings, alternative angles and the carrier comparison are exploratory observations. The suite does not pin every number or follow every trigger. Readability here means what a player can infer from preview paths and event order. Rendered cues, touch, human play, other maps, wind, online play and replay gates remain untested in this pass.
