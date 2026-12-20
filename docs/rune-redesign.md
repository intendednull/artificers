# Spellcraft · the seven-spell workshop

Historical design, superseded by [Spellcraft with emitters](emitter-spellcraft.md).

Design direction for SIM 19, following the SIM 18 phone, desktop and starter trials.

**Put any rune anywhere. Read the result from left to right. Fire it immediately.** Keep seven shortcuts, five physical spaces per spell and one Swift action. Remove the distinction between standard and Ultimate slots. A spell earns its power from its contents. The physical limit keeps the entire expression visible at 800×360 and caps the number of triggered groups at three.

## What you build

- A **shot** does something in the world. Adjacent shots fire together. Every equipped spell needs at least one shot.
- A **modifier** changes the next shot. A **fork** takes the next shots into its fan, stopping at a trigger or another fan. One shot fills every ray. Two shots in a three-ray fan give A, B, A.
- A **trigger** on a shot carries the next group to the impact, bounce, fuse or apex. The first link between shots wins. Unpaired runes stay visible as Idle, cost nothing and never block a cast that has a shot.
- Tap for the usual placement. Drag for exact order. The practice cavern and the match execute the same compiler. Keep automatic firing optional through Reduced Flash. Reset for a clean, repeatable shot.

| Rune order | Result |
| --- | --- |
| Twin Fork · Spark Bolt · Bomb | A bolt and a bomb share a V. |
| Spark Bolt · Twin Fork · Bomb | A straight bolt plus two bombs. |
| Canister · Short Fuse · Twin Fork · Oil Flask · Spark Bolt | One carrier releases oil and ignition together after half a second. |
| Twin Fork · Canister · Short Fuse · Oil Flask · Spark Bolt | Two carriers each release a pair. |
| Bouncy · Spark Bolt · On Impact · Bomb | The bolt bounces. Move Bouncy to the right of On Impact to bounce the bomb instead. |

## Read the result

The workshop and dock count the opening shots. Each later number is for one activation of its trigger. For example **Triple Cast · Bolt · Bomb** gives two bolts and one bomb, while **Bolt · Triple Cast · Bomb** gives one bolt and three bombs. **Triple Cast · Bolt · On Impact · Bomb** instead starts three bolts, each carrying a bomb.

Large dots track the lead shot. Small cyan dashes show companions. White corners mark the first predicted contact and orange chevrons mark a predicted exit. Guides stop at the short preview horizon. The prediction holds the world still, so a blast, a moving player or newly falling sand can change the landing. It never claims the payload has already fired.

A timed shot carries a wick in both the cavern and the arena. Its orange length and ivory tip follow the ticks remaining. The wick keeps burning after landing, stops while paused and disappears on release. Proximity mines have no fixed countdown.

## Try the same runes in two orders

**Try combos** opens a practice page inside Spellcraft. Select A or B to fire
on fresh ground. Both rows use the same ingredients, angle and power. The
regular practice cavern handles the flight, trigger and terrain changes.
Tap inside it to choose another aim point. Reduced Flash waits for an
explicit cast. Back or Escape leaves the original draft untouched.

| Pair | What to watch |
| --- | --- |
| Split the shot | Triple Cast before Bolt and Bomb gives two bolts and one bomb. Moving it after Bolt gives one bolt and three bombs. |
| Move the fork | Before the carrier, the fork makes three bolts that each carry a bomb. After On Impact, one bolt carries the three bombs. |
| Raise the ruins | Earth Pillar can launch a bomb from the top of rising crystal, or grow from a bomb crater. |
| Light the fuse | Move Brimstone Wake across a short fuse to paint lava with the canister or the delayed bomb. |

**Use** names the destination book and spell. Taking a recipe from an
example changes only that shortcut in the editable book. It preserves the
other six spells and the Swift choice, even if a preset was selected.
**Undo combo** restores the prior draft. **Save** commits the edit.

The **Fork** tab groups all multi-shot fans by ray count and shows the spread angle. The ordinary modifier tab
uses the open-corner mark. A fork shows three prongs.

### Try a spell from your own book

Choose **Combos → My spell**. Row A holds the selected spell, including
edits you have not saved. Row B offers the same runes in another order.
Use Previous or Next to cycle B. A five-rune spell has at most 119 other
orders. Equal runes with the same material count once. Changing a material
makes them distinct.

Active arrangements come first, with changes in the number or timing of
shots preferred. A dim glyph marked Idle shows which rune lost its partner.
The cast count for a trigger applies each time that trigger fires. Try aiming
inside the cavern once, then tap either row to replay that aim from fresh
ground. A mixed drill pair keeps its target in the same place.

**Examples** returns to the lesson you left. **Back** restores your draft.
**Use** changes one shortcut in the named custom book. You can still undo
that choice before your next edit.

### Inside the practice cavern

The Artificer wears the saved Wardrobe layers. The Focus tracks the same
upward angle as the flight. A dark observation window sits behind the caster,
separate from the simulation. The bright stone and crystal edges follow the
actual cells, including newly exposed surfaces. Bolts, canisters, bombs,
flasks, constructs and saws have distinct silhouettes. Only one impact
lights the surroundings at a time. Reduced Flash suppresses that light,
the impact rings and the target flash.

The cavern artwork in `crates/client/src/ui_view/testbox/stage.rs` is
original work by GPT-6.3 Astra under MIT OR Apache-2.0.

### Comparing a frame

Set `SPELL_PAIR_FRAMES` to an empty directory and run
`cargo test -p client pair_courses_fire_the_same_ingredients_in_two_distinct_orders`.
The test writes eight files named `pair-N-S.rgba`, where N is the zero-based
pair number and S is 0 for A or 1 for B. Each contains 141 frames of 160 × 120
RGBA8 pixels. Frame 0 is the launch tick. Subsequent frames are one simulation
tick apart. Existing files are never overwritten.

## What it costs

No book budget. No per-spell budget. No mandatory cheap spell. No locked rune palette, promotion, demotion or stripping. Adding a rune changes only this spell. Show the actual wait next to the result, with the arithmetic available on inspection.

| Active weight | 1–4 | 5–6 | 7–8 | 9–10 | 11–15 | 16+ |
| --- | --- | --- | --- | --- | --- | --- |
| Turns to wait | 0 | 1 | 2 | 3 | 4 | 5 |

Apex runes are high-energy ingredients anyone can use. An active Apex rune raises the spell's weight to at least nine. Weight nine or higher earns the gold Ultimate presentation and larger direct-hit ceiling wherever the spell sits. Terrain, environmental damage and chain reactions stay spectacular.

Heavy spells warm up for one turn. If all seven would start locked, the lightest opens ready, with ties going left. At the end of a turn, if every spell would be cooling, the one nearest ready returns immediately, again breaking ties left. Live play keeps real-time recovery and starts with at least one available spell. Trial Lab stays free to experiment.

## Release and review

Keep the existing five-plus-two serialized arrays as storage for indices 0–6. Slot numbers carry no power rules. Keep the existing hotkeys and starter ordering so S4 still teaches breaching. Reassess all 28 starter casts. Verify any-slot Apex, idle costs, full heavy loadouts, preview and actual grouped shots, an old-tab refusal, and native/WASM replay parity. Update version gates when semantics change. No migration requirement.

## Send one spell

In Spellcraft, select a shortcut and choose **Export → Link spell**. From
the practice page you can also **Copy A link** or **Copy B link** without
putting either spell in your book. The
link includes rune IDs and bound materials in order. For example,
`#spell=1.lobbed_bomb.on_impact.earth_pillar-Crystal` means a bomb that
raises crystal at the point of impact. The browser builds the URL from
the current origin. **Copy book** remains available for the whole book,
including its name and any painted icons.

Open the link at the title or paste it through **Import** in Spellcraft.
Practice puts the shared spell in A. B shows one of your own shortcuts.
Use **Next book**, **Prev** and **Next** to compare it with each local spell
before choosing which to replace. **Use A** moves just the recipe to a draft.
**Undo** restores the old recipe. **Back** and Escape leave without
equipping or saving a book, asking before discarding changes. Only
**Save** or **Save + Duel** commits the book. An icon explicitly saved
at the Anvil has its own save action.

The parser accepts at most 256 bytes of fragment and at most five
ingredients. It resolves IDs and allowed material names in the running
catalog and validates the cast. An invalid ingredient rejects the entire
recipe. The link contains no user text, art, player ID, settings, room
or credentials. The app consumes it locally, never follows a pasted
address, and never opens a connection for a recipe. A pending join,
reconnect, party or existing document takes precedence.

## Painted items

A player can paint an icon for any shortcut at the Anvil. The local editor
shows that item beside its number. In the match dock the item and the lead
rune both remain visible. Returning to the editor or handing off the keyboard
changes the visible set. This pass never sends item artwork to a room.

Export from Spellcraft for a complete book. Unpainted defaults use `arb2`.
Painted or non-default items use `arb3`. These explicit codes carry only
palette colours referenced by painted item pixels. The import is a draft
until saved. A damaged item design can be skipped while the valid spells
still open. Plain recipe imports leave existing artwork in place. Starter
art edits live for the session and travel with an explicit export or a copy
of that preset into a custom book.

## Reading a glyph

Each original 16×16 sign has three layers. A frame tells you how to read the rune. An ivory drawing tells you what it does. A five-pixel stamp identifies the material, including distinct marks for oil, water, lava, acid, crystal and stone. The frame and stamp remain different in monochrome.

| Role | Frame | Example |
| --- | --- | --- |
| Shot | Pointed right edge | A Flask has a neck and a liquid line. A Bomb has a fuse. |
| Modifier | Four open corners | Bouncy traces a rebound. Cryo draws a snowflake. |
| Fork | Two open prongs and a shared foot | Twin Fork splits in two. Triple Cast adds a centre ray. |
| Trigger | Hourglass waist | On Impact hits a wall. Timed Fuse shows an hourglass. |

The same drawings appear on cards, the recipe strip, spell shortcuts and the inspection panel. The shortcut takes the first shot as its silhouette. A gold treatment belongs to the whole recipe and does not replace the action drawing. Share codes stay plain text so the clipboard remains portable.

Artwork and rasterizer in `crates/client/src/ui_view/glyph.rs` are original work by GPT-6.3 Astra under MIT OR Apache-2.0. No external art or font glyphs are used.
