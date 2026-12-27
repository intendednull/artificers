# First-turn lobby guides

The Attack card suggests a manual cast with shortcut 3 when the lobby
recognises the first four recipes of a starter and the selected duel
arena. It reads the arena by the level document hash. Renaming the book
is harmless. Naming a custom map after a starter arena cannot supply a
match. Other modes, custom terrain, changed physics or a third player
get general advice. The starting Apothecary has also been checked with
the initial Quick Duel wind. None of this changes aim, casts or AI.

## Four first-turn terrain interactions

Use shortcut 3 at full power without moving. Angles are relative to the
horizontal. Face the centre to shoot inward, or face the nearest edge
to shoot outward. Standing on the opposite ledge mirrors the shot.

| Arena | Book and spell | Aim | Visible result |
| --- | --- | --- | --- |
| Mossfall Vale | Geoclast · Drill Bit | Inward, 7° down | The pond drains through the thin floor. |
| Helix Laboratory | Ignis · Firebomb | Outward, 15° up | Acid pours out of the upper crystal vessel. |
| Cinder Rail | Ignis · Firebomb | Outward, 23° up | The powder wagon starts a chain of explosions. |
| Sunken Orchard | Ignis · Firebomb | Inward, 25° up | Wood burns on the far side of the gap. |

The `a_starter_can_trigger_each_landmark_from_either_side` test uses the
shipped maps and workshop books, both opening seats and the gravity of
each map. It checks the cells after two seconds, including acid and water
below their original containers and the consumption of gunpowder and wood.
The lobby leaves the shot up to the player.

## Attack tips for each arena

Stand still, face the opponent, aim above the horizontal and use the listed power, with shortcut 3 unless the table
names another. On **Step in**, walk a third of a second towards the middle and stop before casting. "Aim straight at
them" means the pointer on the rival. "advice" means that no shot was found that keeps the promise below, so the
card gives general advice without a number. Zephyr teaches Shock Fog, Updraft and Storm Dart. A duel suggests charging water only on Crystal Conduit,
the Drowned Apothecary, Mossfall Vale and Volcanic Forge, where a single Storm Dart can reach it from both ledges.
Elsewhere aim above the rival. In Live, cast Shock Fog and fire Storm Dart into the cloud before it drifts away.

| Arena | Ignis | Volta | Vial | Geoclast |
| --- | --- | --- | --- | --- |
| Acid Catacombs | 44° / 100% (shortcut 1) | 10° / 100% | 13° / 100% (shortcut 2) | 21° / 100% |
| Alchemist's Cistern | 32° / 100% | 17° / 100% | 17° / 100% | 17° / 100% |
| Belltower Foundry | Aim straight at them (shortcut 1) | advice | Step in / 18° full (shortcut 7) | advice |
| Cinder Rail | Ignite a wagon | 15° / 100% | 15° / 100% (shortcut 2) | 15° / 100% |
| Crystal Conduit | Aim straight at them (shortcut 1) | advice | advice | advice |
| Drowned Apothecary | Aim straight at them (shortcut 1) | advice | advice | advice |
| Frozen Reliquary | 26° / 100% | 13° / 100% | 11° / 100% (shortcut 2) | 18° / 100% |
| Gallows Bridges | 57° / 100% | 41° / 100% (shortcut 5) | 37° / 100% | 70° / 92% (shortcut 7) |
| Helix Laboratory | Break a vessel | 17° / 100% | 26° / 100% (shortcut 2) | 33° / 100% |
| Mossfall Vale | 28° / 100% | 17° / 100% | 11° / 100% (shortcut 2) | Drain the pond |
| Obsidian Spire | 24° / 100% | 17° / 90% | 9° / 100% (shortcut 2) | 13° / 100% (shortcut 7) |
| Powder Mill | Step in / 39° full | 36° / 100% (shortcut 5) | 30° / 100% (shortcut 7) | 27° / 92% (shortcut 6) |
| Skyforge Aqueducts | 24° / 100% (shortcut 5) | 23° / 100% | 24° / 100% (shortcut 6) | 24° / 100% |
| Sunken Orchard | Burn a branch | 25° / 100% (shortcut 5) | 23° / 100% (shortcut 2) | 25° / 100% (shortcut 7) |
| Volcanic Forge | Aim straight at them (shortcut 1) | advice | advice | advice |

Every number is measured from the starting places of today, on SIM 44, with rustc 1.97.1. It hits a rival who
stands still from both ledges and never hurts the caster, on seeds 7, 42, 500 and 501. The same holds up to 2° beside it, with
four points less or more power (at most 100%), and after a step of 14 or 26 ticks instead of 20. The straight shot holds for
0 to two thirds of a degree above level, at 76, 88 and 100% power: across the arena the rival is less than 2° tall. A cast
before, wind, a step or a moving target can still change where a shot lands.

The starting places of seven arenas moved on 2026-12-26 and 27. The tips from before then missed on four of them, 30 of 88
shots, and nobody noticed: the test that fires them was no part of CI. On the Drowned Apothecary the bomb went
off on a shelf's rope right in front of the player. CI fires them all now:

```sh
cargo nextest run -p ui --example opening_tips    # in scripts/ci.sh: every tip, from both ledges
cargo run -p ui --example opening_tips            # the same, prints every shot
cargo run -p ui --example opening_tips -- --search    # new tips, about six minutes on four cores; name an arena for just that one
```

After moving a starting place, or a change of recipes or rules that turns the test red, take new numbers from
`--search` into `attack` in `crates/ui/src/model/lobby.rs`.

## Earlier angle study

These measurements used the SIM 19 books. The current [workshop
recipes](../emitter-spellcraft.md) have different payloads and trajectories.

| Selected arena | Ignis | Volta | Vial | Geoclast |
| --- | --- | --- | --- | --- |
| The Drowned Apothecary | 45° / 100% | 25° / 55% | 45° / 100% | 45° / 100% |
| Gallows Bridges | 60° / 100% | 15° / 80% | 60° / 100% | 50° / 100% |
| The Powder Mill | 45° / 100% | 25° / 55% | 45° / 100% | 40° / 100% |
| Crystal Conduit | 20° / 100% | 5° / 100% | 20° / 100% | 25° / 100% |
| Alchemist's Cistern | 45° / 100% | 20° / 55% | 45° / 100% | 40° / 100% |
| Volcanic Forge | 45° / 100% | 10° / 80% | 45° / 100% | 25° / 100% |
| Frozen Reliquary | 25° / 100% | 5° / 100% | 20° / 100% | 30° / 100% |
| The Acid Catacombs | 45° / 100% | 25° / 55% | 45° / 100% | 45° / 100% |
| Skyforge Aqueducts | 45° / 100% | 25° / 55% | Step, 45° / 100% | Step, 25° / 100% |
| Obsidian Spire | 25° / 100% | 5° / 100% | 25° / 100% | 25° / 90% |
| The Belltower Foundry | 25° / 100% | 5° / 100% | 25° / 100% | 20° / 100% |

**Step** means walk a little toward the middle and stop before the box.
The test holds the matching direction for 20 ticks and rests for six.
Walking all the way into the obstacle failed in the Skyforge check.

## Method of the earlier study

These commands belong to the revision with the SIM 19 books; `opening_tips` has had other options since SIM 44.

Use `cargo run --locked -p ui --example opening_tips -- --smoke` to check a
single seed per numeric hint with the current roster. The example reports
non-numeric hints separately. For the historical results, use the SIM 19
revision with the pinned flake. These results used
rustc 1.97.1 (8bab26f4f 2026-07-14).

```sh
cargo run --locked -p content --example opening_study -- --lobby
cargo run --locked -p ui --example opening_tips
cargo run --locked -p ui --example opening_tips -- --nearby
```

The earlier [range study](starter-review-2026-12-14.md) fixed gravity
and wind across maps to compare recipes. Selecting an arena in the lobby
also sets its own gravity and wind. This pass uses those actual settings.

1. Scan 14 angles and six power levels on seeds 400–401, facing both
   directions, for each of the 44 map and book combinations. That is
   7,392 casts. Of these settings, 419 damaged the opponent from both
   sides without hurting the caster. Check those candidates with angles
   one degree either way and two points more or less power (bounded at
   100%), including combinations, on seeds 502–503. Prefer repeatable
   hits, then the familiar angle and full charge. Two Skyforge cases
   needed a separate movement trial on seeds 506–507.
2. Lock the suggestions. Select the actual map and book in a headless
   lobby, read the card, and fire both that shot and the original
   book-wide suggestion on each of 20 fresh seeds (620–639). Each pair
   shares the same opening. Count damage to the other player in the
   first 180 ticks after release, including terrain and statuses.
3. Also compare small aiming errors on seeds 500–501. Pair only trials
   with identical error offsets. Exclude positive offsets beyond full
   power when either setting is already at full power.

## Results

| Trial | Original tips | Arena tips |
| --- | ---: | ---: |
| All selected maps and books | 439 / 880 | 872 / 880 |
| Both casts stationary | 436 / 840 | 834 / 840 |
| Skyforge pairs using the step hint | 3 / 40 | 38 / 40 |
| Caster took damage on the exact opening | 41 / 880 | 0 / 880 |
| Paired single-axis offsets, including exact aim | 174 / 366 | 349 / 366 |

All eight misses in the new exact shots occurred on the Powder Mill
or Skyforge Aqueducts. The target stands still. A prior cast, real
pointer error, a moving player, different terrain and later turns can
all change the outcome. The game does not aim for the player.

On the Foundry a high shot is still worth trying. Ignis at 45° can
release the bell over the central pit even when the opponent is untouched.
See the [Foundry test](belltower-foundry.md).
