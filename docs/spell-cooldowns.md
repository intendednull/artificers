# Spell cooldowns

In SIM 31, the spell price you see in [Spellcraft](emitter-spellcraft.md) sets the time between casts. Live Trial shows seconds. Turn-Based shows how many of your following turns skip that spell. All seven shortcuts start ready.

## How the price works

1. Count every active purchase, including the charges for additional emitters and incoming rays. Exclude the points spent on Cooldown. Idle runes cost nothing.
2. Find the base wait in the table. Keep it in ticks until the last step. The simulation runs at 60 ticks per second.
3. Subtract 300 ticks per active Cooldown level, stopping at 72 ticks. A level which shortens the wait down to 1.2s costs four points. Any extra level shows Idle and costs zero.
4. Live Trial uses those ticks. Turn-Based rounds the result to the nearest five seconds, rounding a half up. In integers this is `(ticks + 150) / 300`. The maximum wait is 60 seconds or 12 turns.

| Points before Cooldown | Base wait in ticks |
| ---: | ---: |
| 0–4 | 72 |
| 5–16 | 150 × (points − 4) |
| 17–40 | 1800 + 30 × (points − 16) |
| 41 and up | 2520 + 15 × (points − 40), capped at 3600 |

**[A Ball that releases a jet of Acid](https://artificers.fly.dev/#spell=1.ball.on_impact.liquid-Acid)** spends 2 on Ball, 2 on On Impact and 3 on Liquid. Adding another emitter costs 5, bringing the total to 12. Its wait is 20 seconds or four turns. Adding [one Cooldown level](https://artificers.fly.dev/#spell=1.ball.on_impact.liquid-Acid.cooldown_up) makes it cost 16 and shortens the wait to 15 seconds or three turns.

**Ember Dart** costs 10 points. Four pay for a Cooldown level. Its other six points set a five-second wait. The level reduces that to 1.2 seconds, so the spell is ready again on your next turn.

**An idle level can become active again.** Ball with two levels of Range costs four points. Cooldown is free at that price because the wait is already 1.2s. Leave it on the rail and buy another Range level. The extra point of Range takes the base wait to 2.5s, so the Cooldown level activates and spends four points. The card shows five points in total and explains the charge. Removing that Range level refunds all five.

**A small reduction can still matter in Live Trial.** At 19 points before Cooldown, six levels leave 1.5 seconds. A seventh level cuts that to 1.2 seconds. Both results round to zero turns. The eighth level is free and idle.

**Lava waits longer.** Since SIM 36 any spell that places lava waits at least 30 seconds or six turns. This covers Liquid, Brush, Element, Transmute and Create Terrain set to Lava, and Volcano. Lava burns for as long as you stand in it, so a three-point jet can hit as hard as a 20-point spell, and it waits like one. The wait follows the `LongWait` tag on Lava in `content/materials.ron`, never its damage, so SIM 37 halved the burn without changing a single wait. Small lava spells are no exception. With the best aim at 100 px, every way of placing it deals 90 to 117 damage to a standing player within five seconds, and Ball with Element (Lava), at 4 points, deals 98 (SIM 37; 120 to 182 and 163 before). `cargo run --release -p harness --example lava_damage` repeats the measurement. Points do not change. Cooldown levels cannot go below 30 seconds here, so the ones that no longer help are Idle and free. A saved book or shared link can therefore only get cheaper. Lava spells still start the match ready, and spells that already waited longer, such as Caldera, are unchanged.

The game still recovers briefly after a primary cast in Live Trial. Swift has its own timer. Turn-Based keeps its safeguard when all seven shortcuts are cooling down at the end of a turn, making the one with the shortest wait available. These rules do not change the price or damage of the spell.

## Starter spellbooks

These are the current results for [the five starter books](../content/workshop.json). Each book costs exactly 100, with nothing Idle. The input column excludes Cooldown purchases. The last column counts skipped turns.

| Book | Spell | Total points | Input | Cooldown levels | Live Trial | Turns |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Ignis | Ember Dart | 10 | 6 | 1 | 1.2s | 0 |
| Ignis | Stone Screen | 4 | 4 | 0 | 1.2s | 0 |
| Ignis | Firebomb | 12 | 12 | 0 | 20s | 4 |
| Ignis | Fire Drill | 14 | 14 | 0 | 25s | 5 |
| Ignis | Burning Veil | 10 | 10 | 0 | 15s | 3 |
| Ignis | Crater Fan | 23 | 23 | 0 | 33.5s | 7 |
| Ignis | Caldera | 27 | 27 | 0 | 35.5s | 7 |
| Volta | Ice Pen | 4 | 4 | 0 | 1.2s | 0 |
| Volta | Flood | 4 | 4 | 0 | 1.2s | 0 |
| Volta | Arc | 12 | 8 | 1 | 5s | 1 |
| Volta | Wire Cutter | 10 | 10 | 0 | 15s | 3 |
| Volta | Shock Flask | 18 | 18 | 0 | 31s | 6 |
| Volta | Chain Fork | 27 | 27 | 0 | 35.5s | 7 |
| Volta | Thunderhead | 25 | 25 | 0 | 34.5s | 7 |
| Vial | Springboard | 4 | 4 | 0 | 1.2s | 0 |
| Vial | Acid Drop | 4 | 4 | 0 | 1.2s | 0 |
| Vial | Acid Trail | 10 | 6 | 1 | 1.2s | 0 |
| Vial | Solvent | 9 | 9 | 0 | 12.5s | 3 |
| Vial | Geyser | 19 | 19 | 0 | 31.5s | 6 |
| Vial | Cavern Mist | 25 | 25 | 0 | 34.5s | 7 |
| Vial | Fuse Garden | 29 | 29 | 0 | 36.5s | 7 |
| Geoclast | Stone Brush | 4 | 4 | 0 | 1.2s | 0 |
| Geoclast | Ice Rampart | 11 | 11 | 0 | 17.5s | 4 |
| Geoclast | Drill Bit | 12 | 8 | 1 | 5s | 1 |
| Geoclast | Breach | 10 | 10 | 0 | 15s | 3 |
| Geoclast | Sandfall | 13 | 13 | 0 | 22.5s | 5 |
| Geoclast | Fault Seeds | 34 | 34 | 0 | 39s | 8 |
| Geoclast | Bastion | 16 | 16 | 0 | 30s | 6 |
| Zephyr | Shock Fog | 9 | 5 | 1 | 1.2s | 0 |
| Zephyr | Updraft | 9 | 9 | 0 | 12.5s | 3 |
| Zephyr | High Tide | 4 | 4 | 0 | 1.2s | 0 |
| Zephyr | Scouring Mist | 9 | 9 | 0 | 12.5s | 3 |
| Zephyr | Windbreak | 15 | 15 | 0 | 27.5s | 6 |
| Zephyr | Steam Engine | 19 | 19 | 0 | 31.5s | 6 |
| Zephyr | Eye of the Storm | 35 | 35 | 0 | 39.5s | 8 |

The test `every_starter_cast_matches_both_waits_in_the_guide` casts each spell in both modes and verifies every row above. The [simulation curve](../crates/sim/src/cooldown.rs) and [recipe tests](../crates/content/tests/cooldown_curve.rs) use the same values. To inspect a changed roster from the project's Nix shell, run `cargo test -p content --test cooldown_curve starter_spells_wait_by_their_full_shown_price -- --nocapture`. The test prints the waits in ticks.
