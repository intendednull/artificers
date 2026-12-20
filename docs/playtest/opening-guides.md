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

## Workshop attack hints

Stand still and face the opponent. Aim above the horizontal and use the
listed power. On **Step**, walk briefly towards the middle and stop
before casting. The test walks for 20 ticks and waits another six.
Zephyr teaches gas placement with its first two shortcuts.

| Arena | Ignis | Volta | Vial | Geoclast |
| --- | --- | --- | --- | --- |
| The Drowned Apothecary | 42° / 100% | 27° / 100% | 20° / 100% | 21° / 100% |
| Gallows Bridges | 56° / 100% | 55° / 75% | 50° / 75% | 42° / 74% |
| The Powder Mill | Step, 44° / 100% | 25° / 95% | 25° / 95% | 25° / 95% |
| Crystal Conduit | 20° / 100% | 50° / 100% | 10° / 100% | 10° / 100% |
| Alchemist's Cistern | 44° / 100% | 20° / 100% | 20° / 100% | 20° / 100% |
| Volcanic Forge | 44° / 100% | 20° / 100% | 23° / 100% | 23° / 100% |
| Frozen Reliquary | 23° / 100% | 13° / 100% | 13° / 100% | 13° / 100% |
| The Acid Catacombs | 44° / 100% | 20° / 100% | 22° / 100% | 22° / 100% |
| Skyforge Aqueducts | Step, 44° / 100% | 24° / 100% | 23° / 100% | 23° / 100% |
| Obsidian Spire | 27° / 100% | 14° / 100% | 14° / 100% | 14° / 100% |
| The Belltower Foundry | 30° / 100% | 15° / 100% | 15° / 100% | 15° / 100% |

These are practice suggestions. A prior cast, wind, a step or a moving
target can change where a ball lands. The tests run the actual workshop
books from `content/workshop.json` and inspect the same tips shown in the
room. Run `cargo test -p ui --example opening_tips` to check the numeric
hints against a stationary target on seeds 7 and 42. Run
`cargo test -p content --test starter_maps a_starter_can_trigger`
to check the four landmarks.

### Results with the current books

The SIM 30 opening study used rustc 1.97.1 (8bab26f4f 2026-07-14). The
`opening_tips` example with the new lobby settings reached the stationary
target in 880 of 880 casts across seeds 620–639. The `--nearby` run on
seeds 500 and 501 tested 88 exact settings and 276 single-axis deviations.
All 364 hit. The deviations change the angle by one degree or the power
by two points. Power cannot exceed 100%.

Vial leaves real Acid along the flight path. On eight of the 880 exact
shots the caster also took 1–5 HP of damage. Four were in the Drowned
Apothecary, one in Crystal Conduit and three in Volcanic Forge. Stepping
back during Retreat did not consistently avoid the drops. One of the 364
nearby samples also splashed the caster. Check the ground after casting.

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

## Method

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
