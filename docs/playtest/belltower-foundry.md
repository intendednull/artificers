# The Belltower Foundry

A medium arena, 768 × 432 cells, with six spawn points. The clock hangs
over a bell full of lava. The central ledges offer a choice on the first
turn. Aim low across the shaft to reach the player opposite, or break the
bell above the gap. The side towers have cooling tanks and oil lanterns.
The lower walkways lead back up to the fight.

## How to try it

Choose The Belltower Foundry in the lobby. With Ignis on the left ledge,
try Brimstone Boulder at full power. In the sample duel on seed 42,
25° reached the opposite ledge. At 45° the shot hit the bell. In World
Canvas, open a copy, zoom to 2×, start Test and paint fire into the
clapper. Fit shows where the liquid lands. Reset restores the blueprint.

## Cartridge

The material geometry is original work by GPT-6.3 Astra, licensed under
MIT OR Apache-2.0. The game reads the indexed PNG with the existing
level codec. Rebuild to a fresh path and compare the bytes with the
checked-in cartridge.

```sh
cargo run --locked -p content --example belltower -- /tmp/belltower-check.png
cmp content/levels/belltower_foundry.png /tmp/belltower-check.png
cargo test --locked -p content --test belltower
cargo test --locked -p client foundry_replay
```

On rustc 1.97.1 (8bab26f4f 2026-07-14) the PNG was 11,524 bytes and the
canonical level was 9,170 bytes. The first ten levels kept their indices
and hashes. The new level occupies index 10. SIM 19 and the compiled
tables hash `87e708f73e7bc92a` were unchanged. A recording of a built-in
arena refers to it by hash, so a viewer predating this map needs to
update before playing that recording.

## Playtest

The original ledges were 361 cells apart. The revised pair is 197 cells
apart and 15 cells lower. We compared both layouts with the same 1,632
casts on each. Each of four starter books used its first four spells
from both sides (seeds 42 and 43), at 17 angles from 0° to 80° in 5°
steps and at 55%, 80% and 100% power. Each trial ran for 240 ticks.
The table counts trials where the other player took damage.

| Starter | Original ledges | Final ledges |
| --- | ---: | ---: |
| Ignis | 2 | 42 |
| Volta | 6 | 29 |
| Vial | 0 | 40 |
| Geoclast | 0 | 26 |

Independent idle runs on both seeds with all four books ran 600 ticks
each without an explosion or injury. The narrower gap still leaves room
for misses and for effects like falling debris, shelter and flooding.

An additional 180-tick comparison follows the [opening-shot study](starter-review-2026-12-14.md).
Run the following three passes for the new arena. The 20 confirmation
seeds use the same shot settings as the earlier ten arenas.

```sh
cargo run --locked -p content --example opening_study -- --arena belltower_foundry
cargo run --locked -p content --example opening_study -- --sweep --arena belltower_foundry
cargo run --locked -p content --example opening_study -- --confirm --arena belltower_foundry
```

The 45° full-power Ignis shot triggered between 137 and 174 blasts
across the confirmation seeds. No player took damage from that opening
in those runs. The 10° shot at 80% with Volta's Gale Saw reached the
opponent in all 20.
