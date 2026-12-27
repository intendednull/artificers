# When the support goes

**Prototype only, SIM 43001.** Watch the two cuts in Gallows Bridges. The left vial drops onto a wooden bridge. Cutting the upright instead brings the crossbar, both flasks and their contents down together. The victim is deliberately placed under the right flask for that shot. The second view of each cut is slowed down.

**Recommendation for a first playtest:** mark small, deliberately suspended objects in the level. Give each a body, its contents and one or more narrow support strips. A shot, corrosion or fire can sever a strip. Let the object fall when it loses its last support. Start with Gallows’ two-flask crossbar, then a shelf or a bridge with two load paths. Protect spawn decks and major silhouettes. Leave unmarked terrain alone. The operator can judge whether the extra stage between cutting the rope and the spill is fun enough for a rules revision.

## What already exists

SIM 43 parses and compiles `collapses` into the material table. No material sets it and no update step reads it. It costs **zero cell visits and zero tests per tick**, even on Sunken Orchard. The flood fill described in [architecture §2.3](../tech-architecture.md) is a design for conversion to rubble. It does not move a connected object. The existing Shatter action uses `rubble` directly.

A literal flood from Bedrock and the four edges found **94 disconnected groups, 34,160 solid cells on 13 of 15 maps before the first cast**. Counting diagonal connections left 34,108. Four seats would start on unsupported footing. Detaching everything on load would damage the arenas.

## Which supports matter

An offline pass counted edge-connected solids, ignoring liquids, powder and vapor as structural supports. The cut removes only Dirt, Wood, Ice, Crystal and BouncyShroom in a 13×13 square centered at (x,y). Centers start at (4,4), spaced eight pixels apart. Of 9,641 cuts touching supported material, 504 separated additional solids. Each cut starts on a fresh map. Columns show the **largest single newly unsupported group** found for one cut. The last column describes terrain at risk or a separate destructive stress test deleting every solid of a named material. Those deletions are upper-bound scenarios. None of these numbers predicts the likelihood of an actual spell hitting the joint.

| Map | Initially unsupported cells | Cut center → cells | Interpretation |
| --- | ---: | --- | --- |
| Drowned Apothecary | 532 | (92,12) → 1,198 | Sever the high wooden suspension and a shelf assembly can go. Preserve the two floating vault details. |
| Gallows Bridges | 178 | (236,124) → 298 | Cut the post footing to free the gallows. Both high acid flasks already float with their stone caps. Give the caps local anchors. |
| Powder Mill | 328 | (420,60) → 252 | The hanging upper works have exposed joints. Keep small disconnected trim fixed. |
| Crystal Conduit | 1,188 | (52,180) → 286 | A cut by the icy ledge releases its overhang. Losing all crystal strands a 2,174-cell central group. |
| Alchemist’s Cistern | 7,880 | None | The central vault and two duel platforms are already disconnected. Preserve those footings. Breaking all glass disconnects another 216 cells. |
| Volcanic Forge | 0 | (164,180) → 120 | A tap or brace can release a small piece. Removing metal disconnects 2,352 cells in eight groups. |
| Frozen Reliquary | 1,000 | (452,84) → 836 | Break a high ice support to free the suspended brazier. Melting all ice can also free a 2,176-cell lower group. |
| Acid Catacombs | 0 | (60,148) → 126 | Break the walkway below a narrow strut. Burning out all wood disconnects 3,544 cells in six groups. |
| Skyforge Aqueducts | 80 | (84,148) → 2 | Single cuts rarely release structure. Losing all timber strands 3,340 cells including a central piling. |
| Obsidian Spire | 1,616 | (428,68) → 192 | The upper arch has a vulnerable lip. Removing wood frees four groups including hanging lantern hardware. |
| Belltower Foundry | 2,398 | (540,252) → 1,506 | The lower bridge and tank can come off together. Keep the clockwork anchored. Removing wood strands an 8,276-cell upper group. |
| Mossfall Vale | 4,990 | (180,252) → 29 | Four isolated groups are already part of the skyline. Single cuts mostly shed small fragments. |
| Helix Laboratory | 7,046 | (100,172) → 1 | Protect both unsupported spawn shelves and the floating reactor. Removing metal frees 6,804 more cells. |
| Cinder Rail | 5,364 | None | Two 2,682-cell islands already float. Destroying metal across the map would strand 7,422 additional cells. |
| Sunken Orchard | 1,560 | (284,484) → 364 | Cutting out the base of a spring pad frees it. Removing all wood disconnects 66,010 cells, including a 15,808-cell crown. Do not drop whole trees by default. |

## What the prototype actually does

- The private [rig](../../crates/sim/src/sim/rig.rs) recognizes the Gallows fixture by size, material setting and cell landmarks. It has five groups in a fixed order, a crossbar and four outer flasks. The crossbar watches its joint to the post. Each flask checks both columns of its rope or chain. The offline survey itself never runs inside a match.
- After spell effects and before the cellular automaton, the sim captures a small mask of surviving wood, crystal, oil and acid on release. It steps downward bottom row first, exchanging cells, preserving their shade and contents. The piece stays in the ordinary grid. Shots, hazards, bots, rendering and hashes use that grid. Intact objects accelerate by 1/16 px per tick per tick, capped at 3 px per tick. Every pixel of travel is checked. No rotation or sideways impulse.
- Contact with solid ground, powder, the bottom boundary or a standing player ends the fall. In this glass-heavy scene the solid cells turn to their existing rubble and liquids spill. Plain timber becomes Ash and Crystal becomes Snow. A production version should decide between landing intact and breaking based on the prop, material and landing speed. Neither angular physics nor a general stacking solver is needed for a first trial.
- A struck seat takes one direct Impact (existing Slam cause) per falling piece. The example uses the ceiling of mass times speed in px/tick divided by eight, with crystal weighing two units and each other surviving pixel one. This is a demo value. It is not a Blast and does not consume a world tick. The subsequent acid, burning and other reactions use the ordinary damage rules. The prototype credits the environment.
- Gravity is settlement. It continues while aiming even if the world has paused reactions. A direct impact can land while aiming. A piece that comes down after the reaction window spills into a paused field until the next cast or pass. The demo cuts one rope during aim to exercise this. For a release, check the consequences of a KO during prolonged aiming, riding a descending platform, spawn protection and a late impact during resolve.
- The five boxes total 1,042 positions. In a swept row step there are two bounded passes over the participating boxes. At the speed limit that is at most 6,252 position iterations per tick plus player tests at exposed bottom edges, cell writes and wakeups. The usual idle path checks only a few attachment columns. Released pieces retire permanently. The moving mask is independent of render dirtiness and scan scheduling.

## Measurements

**Paired inputs.** On the Gallows fixture the real Brush + Dig stroke begins at tick 120. The rack hit on tick 137, taking 51 HP directly. The spill cost a further 20 and the target finished at 229/300. With identical inputs and the assembly disabled it stayed at 300. Turns and Live agreed on these totals. Without a victim, the rack broke against the deck on tick 143. In the outer scene the acid vial fell for 39 ticks, broke at 159 and set off a second drop at 187. The lower oil flask broke at 233. The aiming test starts a cut on tick 90, during the pause, and the moving mask advances before the next cast.

**Bots.** Sixty matched ready-made Tactical duels on the standard Gallows starts with the prototype versus the same build with the setting off. Every enabled duel released something, 130 groups in total. Zero opening casts changed. Winners or draw outcomes changed in 14 games, cast counts in 24 and game lengths in 42. Across the sample the total number of casts went from 310 to 329 and duration from 135,310 to 139,132 ticks. Environmental damage includes ordinary falls and slams, so the aggregate Slam label cannot tell how many actual beam strikes occurred. Existing trajectory previews see only the grid as it is. Turn Tactical can benefit indirectly when it rehearses a plan. Live bots have no concept of losing footing to a collapsing platform or escaping a moving shadow. A next trial should expose the projected bottom edge and likely arrival tick to footwork, and offer the visible support as one extra candidate target. The planner must still obey its preview budget.

**State and late joining.** Positions are implicit in the existing cells. A fixed-order list holds Held, Falling or Spent per group. Each active group records a top row, integer speed, fractional displacement and nineteen bit rows. No per-cell ownership grid or second copy of each material goes on the wire. Postcard uses one byte for an absent list, six total when armed but still, and at most 246 bytes for the list with all five masks in flight (including the option and enum tags). In-memory scratch and serialization overhead elsewhere are separate. The list participates in the state hash and the validated snapshot. Tiny maps, out-of-range positions, excess speed and out-of-shape bits are rejected. Every moving tick in the fixture was restored and hash-checked. A peer restored six moving ticks in also reproduced events and hashes through the end.

During the direct-hit test the peak moving snapshot was 590,441 bytes in turns and 590,683 in Live (66,317 and 66,356 with the harness deflate estimate). In the double drop, reactions including the gas field raised the moving peak to 656,628 raw and 70,599 deflated. These estimates use `content::pixel::encode_deflate`, not a measured relay payload. On the Large stress scene, post-spill raw sizes were 2,361,275 off and 2,362,448 on, below the 2,621,440 raw snapshot ceiling. No network or mobile late-join latency was measured. A production change needs a new rules version, worst-case compressed snapshot checks against the 1 MiB limit and authoritative validation of the map’s support declarations.

### Live tick cost on a slower browser

A full offline anchor search on the 1024×576 Sunken Orchard took about **6.9 ms per pass** on one native runner (16 searches). It has 589,824 cells and 224,582 solids. This includes the harness allocating its visited bitmap and walking the grid. It is an indication of scale, not a phone benchmark. Doing that after every pixel loss would be especially costly.

The [paired Live fixture](../../crates/harness/examples/rig_cost.rs) times the same WebAssembly on Chromium with an 800×360 mobile viewport and CDP CPU slowdown 4. Measured median batch averages in milliseconds per tick, 12 samples after four warm-ups, alternating which version goes first. The smaller fixture uses Gallows and four seats. The larger one copies the Gallows rig area into part of the 1024×576 Orchard for six-seat stress only. It is not the shipped Orchard. Players send neutral inputs. Breaking all five joints at once measures the subsequent work of the whole simulation, including the CA. It excludes rendering, uploads, sound, networking and AI. No physical phone was used.

| Fixture at quarter CPU speed | Held, off → on | First 32 ticks after cuts | Next 100 ticks including spills |
| --- | --- | --- | --- |
| Gallows | 0.015 → 0.017 | 0.020 → 0.153 | 0.015 → 0.415 |
| Large | 0.150 → 0.151 | 0.162 → 0.279 | 0.150 → 0.634 |

On Large the additional average was roughly 0.12 ms in descent and 0.48 ms in the tail, about 3% of one 16.67 ms frame for the latter. Without throttling, the same Large phases were 0.037 → 0.037, 0.038 → 0.065 and 0.036 → 0.154 ms. End-of-phase hashes matched across both CPU settings. These are shared-runner measurements of a scripted scene and cannot establish device FPS or a worst tick. Watch spill volume, gas creation, hash-dirty chunks and texture uploads before increasing the piece count.

## Limits and next steps if the film is convincing

1. **Authoring first.** Replace the prototype’s coordinate and material-ID recognition with versioned, validated level data. Store masks for authored regions, local attachment paths and permitted cargo. Reject overlapping regions and reserve a total moving-cell budget. Reuse existing rule-free maps unchanged. A map that happens to have the same landmarks could currently opt in by accident.
2. **Support semantics.** This fixture checks particular joints, not arbitrary connectivity. A cut below the watched part of the post, a broken crossbar between the two flasks or disconnected diagonal remnants in a rope can fool it. For more complex props, flood only their bounded local mask from the surviving support cells after a local change. If both ends are supported, cutting just one should leave the bridge hanging. Initially leave large unsupported backgrounds and player-built structures alone.
3. **Interaction risks.** In flight, moving cells still take part in CA reactions. The mask follows surviving material at an offset, without tracking the identity of replacement cells. It can exchange places with liquids or vapor. A production implementation needs rules for flasks that leak, burning fragments, passing projectiles, fluid watches, riders, simultaneous moving groups, the tide, respawns and crush attribution. The present mask is consumed on first contact, so there is no repeated Impact from a stationary heap.
4. **Readability and scope.** Make the last support visible. Test a short creak or dust cue before adding any delay. Compare a light shelf that lands intact with a brittle lantern that bursts. Keep direct weight damage provisional. Test coincident hits and crowds before treating these numbers as a balance recommendation.

## Reproduction and evidence

`rustc 1.97.1 (8bab26f4f 2026-07-14)` from the project flake. No new crates or bundled art. Game images come from the existing renderer and maps. All work in this branch is experimental. Do not merge the filming workflow.

| Check | Reproduction | GitHub Actions run |
| --- | --- | --- |
| All-map inventory on original rules | `support_survey {part} {parts}` at `55050a29`, 2 jobs | 52080173626 |
| Actual paired drops, replay and join proof | `cargo nextest run -p harness --example falling_rig --success-output final` at `dc8a7e6d` | 52082039050 |
| Invalid state / hash test | `cargo nextest run -p sim --lib moving_bits` | 52081704651 |
| Tactical with identical seeds and books | `rig_duels {from} {count}`, from 0, count 60 at `b96e5fd5` | 52081322045 |
| Muted replay viewer and 4× slowdown | Film-only branch `wip/astra-gallows-film`, `0d26fa52`, artifacts `gallows-film`, `duel` and `gallows-timing` | 52081495148 |

To record the two replay files, run `cargo run --release -p harness --example falling_rig -- 4 4 vat.artreplay` and repeat with `0 4 rack.artreplay`. Play them in this prototype’s viewer. The film-only branch uses the same moving-piece rules. The slow views replay the central part of the same capture. The web build uses the prototype’s SIM 43001. The rules decision is open.

The broader sim and harness run 52081324382 passed 136 tests, with one failure and one skipped. The failure was `corpus_matches_its_trails`, which checks the **release** SIM 43 hash trails. They do not match the prototype version and were intentionally left untouched. No production compatibility or release check is implied.
