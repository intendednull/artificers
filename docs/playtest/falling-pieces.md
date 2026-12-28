# Falling pieces, since SIM 45

## Where the rules come from

The level author draws a separate version 1 mask in `content/levels/<id>.pieces.json`. Each row uses the material glyphs from `materials.ron`. A dot leaves the cell alone. The origin is the top left, in pixels. Each support strip names the edge fixed to the rest of the level. The body names its allowed cargo, for example `oa` for oil and acid. Its other cells must be breakable solids. `inlays` allows solid decorations sealed inside, such as the bell's clapper. They are contents: they carry no load and no support can hold them. `bell` adds the ring.

The compiler checks the mask against the actual level. A solid frame must be connected by edges. Each strip needs a path from the fixed edge to the body. Masks cannot overlap or touch spawn clearances. Each map has room for up to eight pieces, 6,144 occupied body cells and 1,024 support positions (holes count only for supports). A mask fits a 128 by 128 box. Up to four strips can support one piece. Check the declarations with `cargo nextest run -p content declarations_reject`.

The compiled shapes and the canonical level blob hashes are part of the content hash. Every room checks the same simulation ID. The server sequences the level hash and inputs and does no physics. Playing, watching and replaying all go through the same level resolver. It verifies the blob, compares the entire decoded map including its spawn order and metadata with the shipped level, and checks the canonical blob hash. A single changed cell, a renamed copy or a new spawn order leaves the map without pieces. World Canvas gains no new feature or file format.

Open room snapshots also pin the level hash outside the compressed world. Restore checks the selected piece set against that level. The server and other clients can never send a mask definition. Only the set key, the state of each piece and the surviving bit rows and motion of falling pieces travel in the snapshot. These fields enter the state hash. Live Trial reloads play from the room's history.

## What happens in play

- Cutting a support or burning it through can release a piece. **Metal is the exception:** its hardness is 200, while Dig and Shatter reach 130 and an explosion 125. Only liquid acid and Transmute get through. So since SIM 46 almost every chain has a soft part. The two lower oil vials on Gallows Bridges are the exception: the one wooden cell in their chains doesn't carry them alone, and a player breaks the crystal where the vial joins the chain. The chains of the Forge, the Reliquary and the Spire have links of rope. The Foundry's four lamps hang from ropes 3 px wide with metal links between them, and its bell from a wooden neck that now stands free. Players can walk through and climb a rope of that width. A bridge held at both ends stays up after one cut. Cut across the middle and the two halves can still hang from opposite ends. Cut one end now and the free side falls. A piece gets one heavy fall.
- **What looks like hemp can be cut free.** The page draws the wooden cells of thin supports that hang from above as pale rope with loose fibres (`client/src/ropes.rs`): 32 of the 48 pieces. It follows the declared supports, so beams, posts, branches, metal, loose wood and what players build keep their look. A test cuts every row of every rope on the real maps and expects the piece to fall.
- The Apothecary's two upper shelves hang from ropes and can fall, which makes 48 pieces. The two lower ones, where players can start, hang from a metal chain and stay. An upper shelf lands on the lower one.
- At most one connected part of a piece falls: the largest that has come loose, if it has at least eight cells and a quarter of the original frame. It takes only its own contents along. Everything else that has come loose crumbles into rubble at once, and small parts don't use up the fall. So a chip off the bell's rim neither rings it nor saves it, and a bridge that loses both ends after a cut through the middle drops one half.
- The same goes when a falling piece is split in the air: the largest part falls on while it has eight cells, the rest crumbles. A bridge that is on fire all over frays into embers on the way down.
- What stays attached after the fall can still crumble when it loses its hold. It never falls or crushes a second time.
- A decoration inside crumbles once neither frame nor contents connect it to the held part. So does a cut-off end of a rope or post that hangs from nothing.
- The last cut sends up dust and plays a short creak. It comes from filtered noise, clicks and an oscillator in the game's synthesizer. Several supports going at once share a sound. There are no recordings or external samples.
- After spell effects and before cellular motion, a piece accelerates by 1/16 pixel per tick each tick up to 3 pixels per tick. Lower pieces move first, with ties in authored order. Each pixel is swept separately. Falling continues while someone aims. A fall during Chaos holds the turn up to the existing limit.
- Existing cells trade places from the bottom up. The material, shade, burning and charge travel with them. Liquid sensors follow their cells. The normal world clock still controls fire and corrosion. A hole stays open and liquid can leak out. A rider follows the supporting surface and can jump off. So does somebody who stands on the floor of a full bath. Swimming in the contents gives no shelter from a lid above.
- The first landing or collision ends the fall. Fragile pieces break, as do hard landings, crushes and contact with the rising tide or the bottom of the map. Only the rows that are left count for that. The usual rubble rules convert the frame. The contents spill. Water doesn't slow a piece down and doesn't shield anybody from it. The rubble afterwards, ash or sand, sinks through water and hurts nobody. A sturdy span can settle intact after a drop of at most ten pixels. A respawn checks the terrain as it is then, and a shield still prevents damage.
- A player underneath takes one immediate **Impact** from the piece, with cause `Crush`. Weight is two units per surviving crystal cell and one per other cell. Damage is weight times speed in pixels per tick divided by eight, rounded up. There is no health-bar cap. The event has no owner. The page counts it for the last cast in turns and by the five-second rule in Live Trials (`crates/client/src/play/credit.rs`). Known limit: a burning support can give way much later, even during somebody else's cast, and then counts for that cast. Spills do their own normal damage.
- Live bots look for the nearer clear walk out from under an approaching piece. A Tactical turn bot rehearses that step before aiming. Neither plans cuts deliberately.

## Checks

Run `cargo nextest run -p content --test falling_pieces` for the plateaus, hazards, simultaneous drops, cell counts, spawn changes, hash comparison and size limits. The all-supports test cuts the strips and compares events and hashes after a restore. `cargo nextest run -p sim sim::rig` checks motion bounds, the tide and respawn clearance. The agent's `falling_pieces` test covers both Live bots and Tactical in turns. The audio test `supports_lost_together_give_one_immediate_creak` uses a silent backend.

`cargo nextest run -p harness --example falling_rig` plays a deliberate cut, a fire and a ride on Gallows Bridges, the Foundry bell, the Catacombs baths and a falling Orchard fruit, and verifies each replay. To inspect one in the viewer, use `cargo run --release -p harness --example falling_rig -- ride ride.artreplay`, substituting `cut`, `burn`, `bell`, `baths` or `fruit` for the other shots.

## Every piece comes down with real spells

`cargo nextest run -p harness --test pieces_come_down` (about two and a half minutes, most of it for the Orchard) stands a player at up to six places, 30 to 300 px from a piece, and casts ready-made spells at its supports. Each piece must come down with at least **two of the five ready-made books**, in at most four casts of one spell.

- The places are on the ground right below where the game lets a player drop in after a knockout. Before every cast the player has both feet on the ground.
- The search runs in the map's own gravity and without wind. The wanted spell must really have been cast.
- A piece has come down when it has lost its hold and then sunk by 8 px. Without a cast it must hang on for the same time.
- The test searches afresh every time, so a new map or a changed recipe needs no new numbers.

On the maps of SIM 46 all 48 pieces pass. For 30 of them one cast is enough with either of the two books found, mostly Ignis's Fire Drill and Volta's Wire Cutter. The slowest are the Orchard's two inner fruits, with three casts of Geoclast's Drill Bit, and the Foundry's western oil lamp, with three of the Wire Cutter. The bell falls to one Geyser (Vial) or Firebomb (Ignis). On the maps of v0.45.0 the same test fails for the Foundry's lamps and the Forge's cooling tanks, which fall to one book only.

## What the checks don't show

The search casts without wind and cooldowns, and with nobody shooting back. The same search was run once by hand in the strongest wind (100) from either side: all 48 pieces still come down with two books. The closest was one of the Orchard's inner fruits, which needed four casts with either book. It shows that a piece can be brought down, not how often players do it in a match.

## What it costs

`scripts/piece-cost.mjs` compares two builds of the `piece_cost` example in Chromium at a quarter of the CPU speed: six seats in a Live Trial, standing still, every support of a map cut in the same tick, then 240 ticks, eight timed passes. It times the simulation only, not drawing or spells. The median over the passes for each tick, slowest tick of a map, range of three runs on 27 December 2026 on a busy desktop:

| Map | Slowest tick |
| :-- | --: |
| The Belltower Foundry, bell and four lamps | 5.9 to 7.0 ms |
| The Acid Catacombs, five baths | 5.2 to 5.3 ms |
| Volcanic Forge | 3.5 to 3.9 ms |
| the other nine | 0.6 to 2.5 ms |

Before the pieces, no map took more than 0.7 ms after the same cuts. In a single pass a tick can take much longer, up to 29 ms. In six measurements that happened most often in the Foundry and the Apothecary, but never twice at the same tick, and the same tick was short in the other passes. The computer was busy with other work. Two GitHub runners with nothing else to do measured all maps four times each: the slowest of 184,320 ticks took 7.6 ms, in the Foundry, whose typical slowest tick was 2.8 to 3.1 ms there. Their processors are about twice as fast as the desktop, so the table stays the more careful figure.

| Average per tick | Before | With pieces |
| :-- | --: | --: |
| everything hangs | 0.03 to 0.19 ms | 0.03 to 0.45 ms |
| every piece has a nick and leaks | 0.04 to 0.18 ms | 0.13 to 2.1 ms |
| everything has fallen, rope ends left | up to 0.17 ms | 0.03 to 1.6 ms |

The highest figures are the Foundry's. Loading takes about 0.1 to 0.2 s longer, once.
