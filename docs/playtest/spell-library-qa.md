# Spell library QA, December 2026

**Status:** Both parts are complete. Part 1 covers the simulator, compiler and Workshop text. Part 2 covers how
effects look, judged on the live v0.35.0 build. In Part 1, "visible" means that cells, vapor, bodies or players changed.

**Build (Part 1):** SIM 35 candidate at `1452ee3b`, rustc 1.97.1 (8bab26f4f 2026-07-14), release profile.
Judged as a player would, under rule 12: wildly strong is fine, confusing or invisible is not.
No behaviour was changed.

## Short version

Most of the library works: every Element does something on every emitter in open ground, and Idle
reasons are nearly always correct. The problems cluster in four places.

1. **Liquid vanishes when aimed at nearby ground or cover.** You pay, wait and see nothing.
2. **Anything released inside terrain you just made is lost**, which includes the Fuse Garden starter.
3. **A few cards charge points for no change**, mainly Force on Liquid and Shatter or solid Transmute on Liquid.
4. **The Workshop hides what players need to choose well:** triggers read "0 pts", and lava, clouds and
   fields show no damage.

## How it was checked

`crates/harness/examples/spell_qa.rs` casts real recipes through the Workshop model and simulator,
then compares each cast with the same recipe without the card.

| Mode | Coverage | Rows |
| --- | --- | ---: |
| `singles` | Every choice on 5 emitters, in the open and behind a stone slab | 780 |
| `pairs` | Pairs of choices on each emitter | 5,916 |
| `chains` | 8 first emissions × 8 triggers × 6 payloads × 2 stages | 768 |
| `starters`, `lessons` | 35 starters in both stages, 27 lessons at their own aim | 97 |
| `palette` | 36 cards after nothing and after each emitter | 216 |
| `wall` | Liquid and Gas at several wall distances | 135 |
| `value` | 54 recipes at 60, 120, 200 and 280 px | 216 |
| `batch` | Targeted follow-ups to the leads | about 180 |

```sh
nix develop .#headless -c cargo build --release -p harness --example spell_qa
target/release/examples/spell_qa singles liquid
echo 'open|-20|92|150|liquid:Water' | target/release/examples/spell_qa batch
```

A `batch` line is `stage|degrees|power|dummy x|recipe`. A dash uses the default. The practice
stage is 160 × 120, with the caster at x 24 and floor at y 92. `wall` adds a slab at x 44 to 54.
Pixel counts are peak changed cells. Acid, Fire and Explode vary by tens to hundreds of cells
between seeds, so small differences on those are not treated as findings.

## Findings, by how much a player would notice

### Clear bugs

**B1. Liquid aimed at nearby ground or cover produces nothing.**
- Recipe: `liquid:Water` standing on level ground and aiming −20° or steeper, or with a wall 16 px away or closer. Zero cells appear.
  Lava and Acid do the same. A wall 20 px away gets 41 cells and one 80 px away gets 200.
- Range ×4 and Size ×4 do not help. The Flood and High Tide starters do nothing behind the slab.
  Brush (Water) leaves 133 cells at the same −20° aim and Line + Element (Water) leaves 134.
- Cause: `step_liquid` pours only after the jet's head passes the 12 px nozzle gap. A jet stopped
  inside the gap never pours.
- Fix: when the jet is stopped early, pour from the last clear cell outside the caster. Gas already
  shortens its nozzle this way.

**B2. A payload released inside terrain the spell just made is lost.**
- Recipes: `brush:Stone on_impact liquid:Water` (13p), `brush:Stone short_fuse gas element:Fire`,
  `ball create_terrain:Stone on_impact liquid:Water` (18p), `line create_terrain:Stone on_impact gas element:Fire` (21p).
  Zero change from the payload.
- Ball and Line payloads vanish too. Brush and exploding Ball payloads work. Water and other soft
  material is fine for Gas. Adding Dig to the payload was not tested.
- Pulse and When Near still release something in the open cavern, probably from the end of the stroke that is clear.
- Fix: move the release point back to the nearest open cell beside the new terrain.

**B3. The Fuse Garden starter never lights its fuse.**
- Recipe: `line transmute:Gunpowder short_fuse gas element:Fire` (18p, 31 s). At seven angles through the
  slab and into the floor, all the Gunpowder was still there after 8 s. Swapping in On Impact did not help.
- Cause: the fire is released at the far end of the Line. That is either open air beyond the powder or
  inside the powder, where B2 removes it.
- Working alternatives: `ball transmute:Gunpowder on_impact gas element:Fire` (18p) set off 52 blasts and
  `line transmute:Gunpowder trail` (9p) set off 26. Fixing B2 alone may not fix the slab case.

**B4. Force on Liquid charges 2 points a level and does nothing.**
- Recipe: `liquid:Water force_up*5` (13p) matches `liquid:Water` (3p) at 60, 100 and 130 px. The jet has
  no push of its own. Force does work here with Carry, Explode or Gravity Well.
- Decision: mark it Idle and free on a plain jet. Keep it active with Carry (recoil), Explode and Gravity Well,
  which use it today: five levels with Explode threw the dummy 76 px instead of 32.

**B5. Line + Trail describes the wrong thing.** The hint says "Lay down your chosen element", but with no
Element it lays Fire. Results match Line + Element (Fire) at the same 5p. The same is true on Liquid.

### Regression recipes for B1 to B5

**Fixed in SIM 36.** `crates/content/tests/spell_library_regressions.rs` casts every row below and checks the
resulting world. The "Now" column describes SIM 35.

- **B1.** A choked jet pours at the point where it stops, about as much as a clear throw lands.
- **B2.** The payload steps out to the nearest open cell across the spell's own material. Payloads that already
  worked inside it, such as blasts and fire in powder, stay where they were.
- **B3.** B2 did not light the powder, because the flame leaves at the far end of the Line. The starter now adds
  Trail and costs 20 points instead of 18. The three aims below set off 26, 45 and 82 blasts.
- **B4.** Force is Idle on every Liquid without Carry, Explode or Gravity Well. No Element, Volcano or Dig used it.
- **B5.** The hint now reads "Lay fire along the whole Line."

SIM 36 also settles three questions from the rendered pass, checked in the same file and in
`crates/content/tests/aim_warnings.rs`. On Impact against a player carries on into them, a Volcano released in the
air drops to the first ground below, and At Peak waits at least 8 ticks. To see which casts a change alters, run
`cargo run --release -p harness --example cast_census -- <entries.json>` on both builds and compare the lines.

The Caldera starter is now `ball lob bounce bounce on_impact line volcano`, still 21 points and 32.5 seconds. The old
recipe put its cone within 80 px on a low throw, which knocked out a caster who stood still on 18 of 44 ordinary
casts. Two skips carry it clear. `crates/content/tests/starter_self_harm.rs` keeps every starter from knocking out a
caster who walks away, and Caldera from knocking out one who stands still.

Each `batch` line below reproduces the result on `1452ee3b`. Expected results describe the outcome, since exact
counts depend on the fix. Measurements run for 480 ticks.

| Bug | `batch` line | Now | Expected after the fix |
| --- | --- | --- | --- |
| B1 | `open\|-20\|92\|150\|liquid:Water`, also with Lava and Acid | 0 cells | The chosen liquid lands in front of the caster |
| B1 | `open\|-90\|60\|150\|liquid:Water` | 0 Water | Water lands at the caster's feet |
| B1 | `wall` mode, `liquid:Water`, gaps 6, 12 and 16 | 0 Water at each | Water lands on the near side and none beyond the slab |
| B2 | `open\|0\|88\|150\|brush:Stone on_impact liquid:Water` | Stone 1,129, Water 0 | Same stroke, Water above 0 |
| B2 | `open\|0\|88\|150\|brush:Stone short_fuse gas element:Fire` | Stone 1,129, no gas | Same stroke, flame gas above 0 |
| B2 | `open\|0\|92\|60\|ball create_terrain:Stone on_impact liquid:Water` | Stone 420, Water 0 | Water above 0 |
| B2 | `open\|0\|92\|150\|line create_terrain:Stone on_impact gas element:Fire` | Stone 550, no gas | Flame gas above 0 |
| B3 | `wall\|0\|92\|118\|line transmute:Gunpowder short_fuse gas element:Fire` | 99 Gunpowder left, 0 blasts | Powder explodes, at least 1 blast |
| B3 | `wall\|-5\|92\|118\|` with the same recipe | 308 left, 0 blasts | As above |
| B3 | `open\|-30\|92\|118\|` with the same recipe | 385 left, 0 blasts | As above |
| B4 | `open\|0\|92\|100\|liquid:Water force_up*5` | 13p, all active, same cast as 3p | 3p, all five levels Idle with a reason |
| B4 | `open\|180\|60\|150\|liquid:Water carry force_up*3` | 13p, active, slam 11 against 8 without Force | Unchanged |
| B4 | `open\|0\|92\|100\|liquid:Water explosive force_up*5` | 16p, active, dummy moves 76 px against 32 | Unchanged |
| B5 | Hint for Trail on `line`, and `open\|0\|92\|130\|line trail` | "your chosen element", lays Fire | With no Element, the hint says it lays Fire. The cast is unchanged |

- In a `batch` line the backslashes above are only table escapes. Type a plain `|`.
- `wall` gaps are measured from the caster's side, 4 px from its centre, at 0° and power 92.
- If B3 is fixed by changing the starter instead, test the new starter with the same aims.
- `workshop_matrix` cannot catch B4. It compares compiled spells, so a test needs to compare the resulting world.

### Weak or invisible for the price

These stay as design findings. No tuning until league round 2.


**W1. Ball + Electricity barely discharges.** The card says "Electricity delivers a shock". On a Ball it adds
about 28 to 53 spark cells for 6 ticks and 1 damage. Line adds a 12-damage arc, Gas 62 and Liquid
40 to 75. Power does not raise the spark. This weakens Arc, Chain Fork and Thunderhead (20p for 1 to 2 shock damage).
Fix: give the Ball the same contact arc as Line.

**W2. Liquid + Transmute into a solid, and Liquid + Shatter, are nearly invisible.** Transmute (Ice) changes 4 cells for 4p,
Transmute (Sand) 13 to 51, Shatter 13 to 35. Dig cuts 44 or more and lets the water through. Gas + Transmute also changes only a thin skin
(19 cells for Ice at the slab). Fix: soak several cells deep.

**W3. Ball + Fire is a brief flicker.** 64 cells for 24 ticks, 0 to 1 damage and no Burning.
The Ember Dart starter leaves about 40 fire cells and missed the practice dummy at the default aim.

**W4. Fire or Trail on the default Water jet fizzles.** 21 to 23 fire cells and a puff of steam for 2p.
The same card on Oil gives 267 fire cells and an Inferno. Fix: warn on Water, or make the steam worth seeing.

**W5. Gas + Trail drops only 5 to 21 cells** along the plume, much less than Trail on a Ball or Line.

**W6. Brush + Dig + Electricity** adds 6 spark cells for 2p. Ice there chills but shows no cells.

### Wording and Workshop presentation

**T1. Triggers always read "0 pts" in the palette**, though a joined trigger costs 1 to 4 points and needs another
emitter. With an empty rail all modifiers, triggers and enhancements read 0. Show the real step price, such as "from 6 pts with Ball".

**T2. Idle cards read "0 pts" plus "No effect".** Zero looks like a bargain. Lead with "Needs a Ball" and drop the price.

**T3. The stats line omits damage over time.** It shows the carrier Ball or a hit of 5 for Lava, Volcano and Gas.
League notes call these cards impossible to value. Suggested: "Lava: burns while touching".

**T4. Nothing states a Ball's landing distance or a Fan's width**, which league pilots asked for. Players cannot tell that a Fan spreads past a distant target.

**T5. When Near turns a Ball into a mine.** It flew past dummies 36 to 76 px away that a plain Ball hits, and strikes
only once it has landed and gone off. Suggested: "Lands as a trap. It does not hit on the way."

**T6. On Impact, At Peak and On Bounce are the same card on Gas and Liquid,** and nearly so on Line and Brush. Two carry a note, but only after placement.

**T7. "Place this rune after an emitter"** did not help pilots who wrote `on_impact volcano`. Name the missing piece: "Add Ball, Line, Gas, Liquid or Brush after On Impact."

**T8. Small text problems.** Ball + Size says to select an emitter to see its width, but the readout shows only speed
and bounces. Blink always mentions Brush. Element hints say "Select Element" on Element itself.

### Lessons and starters that do not show their claim

| Item | What happens | Suggested fix |
| --- | --- | --- |
| Sticky charge | A and B both blast at tick 29 with equal damage. Only the extra Gas differs. | Aim at 20°, power 80: tick 38 against 29. Or use the long fuse. |
| Gravity Well | Pull drags the caster 101 px and the dummy 15. "Draw players in" reads as a self-pull. | Aim farther from the caster. |
| Rocket jump | Both versions move the caster 129 px, probably stopped by the ceiling. | Lower the blast or raise the ceiling. |
| Pick a flight | Paths differ, but neither shot touches anything. | Aim so one hits and one clears. |
| Chase the spark | Version B left no fire cells within the capture. | See Part 2: no visible payoff in either version. |
| Fault Seeds | Works in the open. Behind the slab it only hits the caster. | None needed. |

### Design questions

- **Q1 (idea, not planned).** Let Liquid push players, like a hose. It would give Force a job there.
- **Q2.** Liquid delivers less liquid than its rivals: `liquid:Water` 215 cells for 3p, `brush:Water` about 1,000 for 3p,
  Line + Element (Water) 945 for 5p. Should the jet carry more?
- **Q3.** Acid, Slime, Hex and Electricity clouds hurt a stationary caster about as much as the target (roughly 220 to 250 over 15 s). Intended comedy, or should the aim guide warn?
- **Q4.** An even Split straddles the aim. `ball split` and `line split` miss a target that the single version hits. Should one ray follow the aim?
- **Q5 (operator, naming).** Volcano and Gravity Well read like emitters to league pilots. The lead's decision is to keep the names and explain them better. The operator will be asked about naming.

## Matrix

**Good** works and is noticeable. **Weak** is charged but easy to miss. **None** is charged with no change.
**Idle** is free with a correct reason. Letters refer to findings. These are simulator verdicts, not visual ones.
Every Liquid cell also carries B1.

### Modifiers and enhancements

| Card | Ball | Line | Gas | Liquid | Brush |
| --- | --- | --- | --- | --- | --- |
| Explode | Good | Good | Good | Good | Good |
| Dig | Good | Good | Good | Good | Good |
| Shatter | Good | Good | Good | Weak W2 | Good |
| Volcano | Good | Good | Good | Good | Good |
| Gravity Well, Pull | Good | Good | Good | Good | Weak: moved the dummy 2 px |
| Gravity Well, Push | Good | Good | Good | Good | Weak: moved the dummy 1 to 2 px |
| Trail | Good | Good B5 | Weak W5 | Weak W4 | Good |
| Split, Fan | Good Q4 | Good Q4 | Good | Good | Good |
| Split, Ring | Good | Good | Good | Good | Good |
| Blink | Good | Good | Good | Good | Good |
| Carry | Good | Good | Good | Good, 17 px | Good |
| Warp | Good | Good | Good | Good | Good |
| Bounce | Good | Idle | Idle | Idle | Idle |
| Straight, Lob, Weightless | Good | Idle | Idle | Idle | Idle |
| Seek, Boomerang | Good | Idle | Idle | Idle | Idle |
| Sticky | Good | Idle | Idle | Idle | Idle |
| Range | Good | Good | Weak: no change in the small cavern | Good | Good |
| Size | Good | Good | Good | Good | Good |
| Power | Good | Good | Idle | Good | Idle |
| Force | Weak at one level | Good | Idle | **None B4** | Idle |
| Duration | Idle | Idle | Good | Idle | Idle |
| Cooldown −1 | Idle at 1.2 s | Idle at 1.2 s | Idle at 1.2 s | Idle at 1.2 s | Idle at 1.2 s |

Power and Force become active on Gas or Brush when Explode or another source of push or damage is added.
Force also becomes active with a Gas element, but five levels moved the dummy no farther with Water, Fire or
Slime. Lava was mixed. The cavern edge limits this test, so it is a lead and not a finding.

### Element

| Element | Ball | Line | Gas | Liquid (over Water) | Brush (over Stone) |
| --- | --- | --- | --- | --- | --- |
| Fire | Weak W3 | Good | Good | Weak W4 | Good |
| Lava | Good | Good | Good | Good | Good |
| Water | Good | Good | Good, steam | Idle, already Water | Good |
| Ice | Good | Good | Good | Good, same as Snow | Good |
| Snow | Good | Good | Good | Good, same as Ice | Good |
| Electricity | Weak W1 | Good | Good | Good | Good |
| Acid | Good | Good | Good | Good | Good |
| Oil, Slime, Hex Ooze | Good | Good | Good | Good | Good |
| Arcane Flux | Good | Good | Good, strong lift | Good | Good |
| Gunpowder, Brimstone | Good | Good | Good, same numbers | Good | Good |

A Ball + Element splash is a small 64-cell puddle. Lava and Acid are the only ones that change the fight by themselves.

### Create Terrain and Transmute

| Card | Ball | Line | Gas | Liquid | Brush |
| --- | --- | --- | --- | --- | --- |
| Create Terrain, solid | Good | Good | Good | Good | Good, Stone Idle on a Stone Brush |
| Create Terrain, powder | Good | Good | Good | Good | Good |
| Create Terrain, liquid | Good | Good | Good | Good | Good |
| Transmute, solid | Good | Good | Weak W2 | Weak W2 | Good |
| Transmute, powder | Good | Good | Good | Weak W2 | Good |
| Transmute, liquid | Good | Good | Good | Good | Good |

Transmute into Stone cannot show anything on a stone slab. In open air Transmute correctly does nothing on a Line or Liquid.

### Triggers

Payloads tried: Ball, exploding Ball, Line, Gas + Fire, Liquid (Water) and Brush (Ice).

| Trigger | Ball | Line | Gas | Liquid | Brush (Stone) |
| --- | --- | --- | --- | --- | --- |
| On Impact | Good | Good | Good | Good | **None B2** except Brush and exploding Ball |
| At Peak | Good | Same as endpoint T6 | Same as On Impact | Same as On Impact | **None B2**, same exceptions |
| On Bounce | Same as On Impact without Bounce | Same as On Impact | Same | Same | **None B2**, same exceptions |
| Fuse, Short and Long | Good | Good | Good | Good | **None B2**, same exceptions |
| Pulse | Good | Good | Good | Good | Good |
| When Near | Good T5 | Idle, works with a field | Good | Good | Good |
| On Expire | Idle, works with a field | Idle, works with a field | Good | Idle, works with a field | Idle, works with a field |

Beside the slab, Ball or Line payloads often hit the same wall and add nothing visible. That is expected.
Only `ball`, `ball bounce`, `ball straight` and `line black_hole` were tried beyond the plain emitters.

### Starters and lessons

All 35 starters and 27 lesson pairs cast without rejection. Fuse Garden is broken (B3). Arc, Chain Fork,
Thunderhead (W1) and Ember Dart (W3) are weak. Flood and High Tide fail beside cover (B1). Windbreak and
Drill Bit need a target or wall to show their purpose. The other 26 did something matching their description in at least one stage.

## Part 2: how the spells look

### Short version

Line is the clearest emitter. Gas is the most dramatic, but its colours mislead. Liquid is the hardest to read.

1. **Clouds change into another Element's colour.** Slime, Hex and Electricity turn acid green in places.
2. **On Liquid, Ice, Snow, Electricity, Fire and Gunpowder look like plain Water.**
3. **The same Element has different colours on different emitters.** Steam is sandy brown, and Oil is purple as a liquid but orange as a cloud.
4. **Gunpowder and Oil are very hard to see** on the dark maps.
5. **Fire and Lava Balls are the same Ball** until they land.
6. **Volcano can hang in mid-air** as a floating cone.

None of these are fixed by the SIM 36 batch. That batch does change the Fuse Garden starter (B3) and payloads
released inside new terrain (B2), so those two should be looked at again after it.

### How it was checked

I looked at every frame counted here.

| View | What was filmed | Casts |
| --- | --- | ---: |
| Practice cavern | Every emitter with every modifier and Element, 150 chains and the 35 starters, 6 moments each | 368 |
| Practice cavern, reduced flash | Every emitter with every Element, one moment each beside full flash | 65 |
| Practice cavern | Two elements meeting (below) | 16 |
| Practice cavern | Both versions of the 27 lessons, 6 moments each | 54 |
| Match renderer, desktop 1280 × 720 | Every emitter plain and with every Element, 4 moments each | 70 |
| Match renderer, desktop 1280 × 720 | 21 modifiers and chains, 4 or 5 moments each | 21 |
| Match renderer, phone 800 × 360, touch | Seven casts that showed problems on desktop | 7 |

The cavern and the match draw spells with separate code, so findings name where they were seen. Match frames come from
the deployed v0.35.0 web build in the practice arena, stepped to exact ticks. No console errors appeared.

```sh
SPELL_SHEET=$PWD/sheet.txt SPELL_SHEET_FRAMES=$PWD/frames cargo test -p client -- --ignored --exact \
  ui_view::testbox::tests::spell_sheet_films_a_recipe_list_in_the_cavern
target/release/examples/spell_qa book < seven-recipes.txt   # import code for the browser
```

A `sheet.txt` line is `name|recipe|degrees|power|full or reduced|ticks`. Unless noted, cavern aim is 0° at power 92.

### Findings, worst first

**Status in v0.36.2.** Seen in the practice cavern and in a match, on desktop and at phone size. Gases that mix show as patches in each gas's own look.
Against v0.36.0 at phone size, the patches cost 1.48% more drawing instructions per frame with five clouds and lighting on,
1.41% with five clouds and lighting off, and 0.26% with one cloud and lighting on. Controls were within 0.06% of zero.
Measured with `scripts/perf-side-by-side.mjs`, 12 swaps each.

| Finding | Status |
| --- | --- |
| V1 | Fixed. A cloud keeps its Element's look to the edge, in the air and in the light it throws on stone. |
| V2 | Fixed. The stream is dyed with the added Element, each with its own pattern. |
| V3 | Fixed. Steam is pale blue-white, Flux cyan and violet, Oil violet, Slime green and Electricity blue with white bolts. |
| V4 | Fixed on terrain. Brush contrast went from 11 to 29 for Gunpowder and from 18 to 41 for Oil. |
| V5 | Fixed. Each Ball has its own outline as well as its own colour. |
| V6, V7, V9 | Behaviour, being changed in SIM 36. |
| V8 | Partly fixed. At Peak and On Bounce have different marks. The matching timing on Gas and Liquid is behaviour. |
| V10 | Open. Needs new mechanics or card wording. |
| V11 | Partly fixed. The outline goes when the cloud can no longer be seen. The splash shape is simulated cells. Gravity Well stacking and the Line cues are open. |

**V1. Clouds change into another Element's colour (clear bug, cavern, match and phone).**
- Recipes: `gas element:Slime`, `HexOoze` or `Electricity` turn acid green at the edges and around the caster.
  `gas element:Ice` or `Snow` get a white cap. `gas element:Gunpowder` or `Brimstone` get an orange, oil-like cap.
  In a match the change is a hard straight edge. Visible from about tick 20.
- Cause: `Flavor::field` in `gas_render/flavor.rs` carries the Element's look only one cell past its label, and does not
  carry Ice or Snow at all. Farther out the cloud uses its channel's default: Acid, Oil or plain white.
- Fix: spread the nearest Element's look through all connected vapor of the same family, including Ice and Snow.

**V2. Liquid hides its Element (visual polish, cavern and match).**
- Recipes: `liquid:Water element:Ice` and `element:Snow` give the same picture as each other, and both look like plain Water apart from a small
  crystal at the end of the stream. `element:Electricity`, `element:Fire` and `element:Gunpowder` are also a blue stream in a match, with a brief
  spark, puff or flecks. `liquid:Lava`, `Acid`, `Slime`, `HexOoze` and `ArcaneFlux` read well.
- Fix: tint the stream and its glow with the added Element, and give Ice and Snow different results.

**V3. Colours do not carry over between emitters (visual polish, cavern and match).**

| Element | As a Ball, Line, Liquid or Brush | As a cloud | Reads as |
| --- | --- | --- | --- |
| Water | Blue | Sandy brown | Dust. Arcane Flux takes the blue |
| Arcane Flux | Cyan with violet | Plain blue | Water |
| Oil | Dark purple | Orange | Fire or Brimstone |
| Slime | Green with violet | Teal | A new Element |
| Electricity | Bright cyan | Indigo with yellow | A new Element |

- Fix: make steam pale blue-white and Flux cyan-violet, give Oil one colour everywhere, then pull Slime and Electricity closer to their other forms.
  The colours are in `content/vapor-forms.json` and the cloud shaders.

**V4. Gunpowder and Oil are nearly invisible (visual polish, cavern, match and phone).**
- Recipes: `brush:Gunpowder`, `line element:Gunpowder`, `ball element:Gunpowder`, and the same with Oil. On Brush in the cavern, the median
  colour difference from the backdrop is 11 for Gunpowder and 18 for Oil. Water is 36 and the other lasting Elements are 67 to 108.
- Gunpowder matters most, because a player needs to see the powder to light it. Fuse Garden depends on it.
- Fix: lift both palettes in `content/materials.ron`, or add a warm speck to Gunpowder and a bright sheen to Oil.

**V5. Several Balls look alike in flight (visual polish, cavern, match and phone).**
- `ball element:Fire` and `ball element:Lava` are identical until they land. Gunpowder is close to the plain gold Ball.
  Water, Ice and Snow are three pale blues, and the spikes on Ice are lost in a match.
- Fix: give each Element a small shape as well as a colour, such as a flame tail for Fire, drips for Lava and black specks for Gunpowder.

**V6. Volcano can float (clear bug or design choice, cavern, match and phone).**
- Recipe: `gas volcano` aimed level builds a cone in mid-air, with lava falling from underneath. The Caldera starter
  (`ball lob on_impact line volcano duration_up`) does the same high above its target. `ball volcano` landing on the ground looks right.
- Fix: drop the cone to the first ground below, or draw a floating rock under it so it looks intended.

**V7. On Impact fires away from the player it hit (design question, cavern).**
- Recipes: `ball on_impact line element:Electricity`, `on_impact gas element:Fire`, `on_impact liquid:Water` and `on_impact brush:Ice`. The Ball hits the
  dummy, then the payload shoots straight up. The Line and the fire miss the target they just touched.
- Question: when the hit is a player, should the payload continue along the Ball's path?

**V8. Some triggers cannot be told apart (wording and design, cavern).** On Impact, At Peak and On Bounce gave the same frames on Gas and on Liquid.
On Impact and On Bounce matched on Ball without Bounce, and on Line and Brush. Only the tiny marker differs. This is the visual side of T6.

**V9. At Peak goes off in your face on a level throw (design question, match).** `ball airburst liquid:Water` aimed almost level burst beside the caster
within 10 ticks, because the Ball peaks at once. Fix: wait a minimum time, or say "aim up" on the card.

**V10. Paid cards with no visible effect.** `gas trail` and `gas transmute:Ice` look like plain Gas in open air, and `liquid:Water shatter` looks like plain Water unless it meets a wall.
Ball + Electricity shows nothing when it lands. These are W1, W2 and W5 as a player sees them.

**V11. Smaller polish.**
- A Ball's splash is a hard plus sign. With Ice it can stay frozen in mid-air as a cross.
- The dotted outline around a cloud stays after the cloud can no longer be seen, from about tick 120. If it still marks danger, the cloud should stay visible too.
- Gravity Well's core, countdown and the players it pulls in are drawn on top of each other.
- Range and Size on a Line give no visible cue when a wall stops it.

### Lessons on screen

| Lesson | What the pictures show |
| --- | --- |
| Chase the spark | Neither version shows a payoff: a short fire trail and one small ring. |
| Pick a flight | Neither shot appears to touch the dummy. |
| Rocket jump | A and B look the same. |
| Sticky charge | The blasts look the same. Only the later white cloud differs. |
| Hold the vortex | Clear once filmed for longer: one well has ended by tick 360 while the other shows 10 seconds left. |

The other lessons show a visible difference.

### Two elements meeting

- **Read clearly:** Fire on Gunpowder, Brimstone or Oil, Electricity on Water, Snow cloud on Lava, Fire cloud on Acid cloud, and Acid eating stone.
- **Hard to notice:** Water on Lava and Lava on Water make a few dark cells and a puff. Fire under Ice melts only the bottom edge.
- **No visible change:** Fire on Slime or Hex Ooze goes out. Arcane Flux on Fire disappears into the flames.

### What looks good

Line with every Element except Gunpowder and Oil. Fire, Lava and Acid clouds. Explode, Dig, Pulse, Fuse with its countdown, When Near with its ring,
and all Ball flight cards. Brush with bright Elements. Reduced flash keeps the same colours and shapes, and removes the bright pulses without hiding anything.

### Look by emitter and Element

| Element | Ball | Line | Gas | Liquid | Brush |
| --- | --- | --- | --- | --- | --- |
| Fire | Same as Lava V5 | Good | Good | Like Water V2 | Good |
| Lava | Same as Fire V5 | Good | Good | Good | Good |
| Water | Like Snow V5 | Good | Brown V3 | Good | Good |
| Ice | Like Snow V5 | Good | White cap V1 | Like Water V2 | Good |
| Snow | Like Ice V5 | Good | White cap V1 | Like Water V2 | Good |
| Electricity | No landing V10 | Good, brief | Green patches V1 | Like Water V2 | Good, brief |
| Acid | Good | Good | Good | Good | Good |
| Oil | Faint puddle V4 | Faint V4 | Orange V3 | Faint V4 | Faint V4 |
| Slime | Good | Good | Green patches V1 | Good | Good |
| Hex Ooze | Good | Good | Green patches V1 | Good | Good |
| Arcane Flux | Good | Good | Like Water V3 | Good | Good |
| Gunpowder | Like plain Ball V5, V4 | Faint V4 | Orange cap V1 | Like Water V2 | Faint V4 |
| Brimstone | Good | Good | Orange cap V1 | Weak yellow | Good |

## What the unused cards deliver

League pilots chose Split with Explode and skipped Gas, Volcano and Gravity Well. These casts used a flat
512 px arena, no wind and a **target that never moves**, taking the best aim of a sweep and 15 s of damage.

### Does a five-ray Fan land?

| Spell | Cost | 60 px | 120 px | 200 px | 280 px |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ball + Explode | 5 | 62 | 61 | 55 | 51 |
| Ball + Explode + Power ×2 | 9 | 72 | 71 | 65 | 61 |
| Ball + Explode + Fan ×4 | 9 | 85 | 94 | 55 | 51 |
| Ball + Explode + Ring ×4 | 9 | 26 | 0 | 0 | 0 |

- **Fan:** at 60 px two rays hit and three blasts reach. At 120 px it is two and three. From 200 px one ray
  lands, so it equals the 5p Ball. It is more forgiving up close: 60% of aims hit something against 35% for Power, and 14% against 10% at 280 px.
- **Ring** thrown from the hand mostly hits its caster (71 to 75 self-damage). Released On Impact (18p) it deals
  124 to 127 at every distance.
- Seek + Fan (11p) keeps two blasts on target at range: 87, 94, 75 and 72.

### Damage from hazards on the same target

| Spell | Cost | 15 s damage | Notes |
| --- | ---: | ---: | --- |
| Liquid (Lava) | 3 | 420 to 460 | Within about 120 px only |
| Ball + Element (Lava) | 4 | 420 to 460 | |
| Ball + Transmute (Lava) | 6 | 420 to 460 | |
| Ball + Volcano | 8 | 420 to 460 | |
| Gas + Electricity | 5 | 200 to 280 | 26 to 70 in the first second |
| Gas + Hex Ooze | 5 | 168 to 234 | |
| Gas + Slime | 5 | 168 to 215 | |
| Gas + Acid | 5 | 95 to 174 | |
| Gas + Water (steam) | 5 | 12 to 17 | |

These are ceilings. In the first second Lava deals about 5 to 40 and most clouds 0 to 18, so a player who
walks away takes little. Their real value is denying ground. Line, Brush and Liquid Lava also deal about 375 to 450 to a stationary caster.

- **Gravity Well, Pull** adds no damage and moved this target about 14 px. **Push** threw it 148 to 180 px.
- **Boomerang** misses from 200 px. Weightless loses reach past 120 px. Sticky and Bounce ×2 match plain Explode.

## Evidence from the league scripts

Reported by the league scripting work, not re-measured here except where noted. **Range** is one cast on level stone
with no wind at an opponent who only passes. Players have 120 health. **Duel** is the average extra health a cast cost
the opponent over 90 replayed duels against scripts that aim and move. Samples are small.
Reproduce with the harness example `league`, `league --check BOOK.json`, on branch `playtest/sonnet-season` (`8ac59504`).
These are inputs for round 2. No tuning is planned before then.

| Spell | Cost | Range | Duel |
| --- | ---: | --- | --- |
| `liquid:Lava` | 3 | 161 in one turn at 100 px, reach about 110 px | Never cast |
| `ball straight volcano` | 10 | 179 at 100 px, 171 at 220 px | 40 with one Duration (n=8) |
| `ball split*4 transmute:Lava` | 10 | 188 and 161 with Size ×2 (14p) | 49, caster lost 11 (n=8) |
| `ball homing_drift airburst split*4 ball explosive power_up` | | | 112 (n=5) |
| `ball straight transmute:Gunpowder on_impact ball explosive split_ring*2` | 22 | 166 | 81 (n=15) |
| `ball homing_drift on_impact ball explosive split_ring*4` | | | 75 (n=11) |
| Most plain five-ray explosive Fans | | | 10 to 30 |

- **Lava and Volcano do matter against moving players.** The volcano and lava fan carried a 33-point book to 16 wins in 20 duels against
  the ten 100-point Sonnet books. This tempers the "walks away" caveat above. Rule 12 allows the damage. The
  problem is that the stats line does not show it (T3).
- **Fans hurt their caster.** Five rays open 80°. Fired level, the low rays explode beside the caster:
  `ball straight explosive split*4 power_up` at your own feet costs 83. No safe aim put its centre ray on the target. Tilting it about 40° lands
  56 of a possible 185. `ball straight explosive split_ring*4` had no safe aim. This supports T4 and the Ring result above.
- **Warning gap (T9, wording).** "May hit you" covers only the opening volley. Payloads from On Impact, At Peak and similar
  are not checked, and the HUD looks 36 ticks ahead.
- **Plain Gas** dealt 0 damage at both distances, even after three turns. That matches its neutral description. **Pull** moved the target 10 px, against 14 px here.

Two oddities were checked here with `batch`:

- **Gunpowder with one exploding follow-up** (`ball straight transmute:Gunpowder on_impact ball explosive`, 20p) does light the powder,
  but about a second late. The follow-up leaves the impact and comes back down, so blasts start at tick 63 to 74. With
  `split_ring*2` they start at tick 4 to 13. Damage then depends on where the target is: 14 to 200 in the six of nine
  casts that touched it. A player would read the delay as a miss. Design question: should a payload released on impact also set off the material there?
- **Line + Electricity throws its target** (267 px on the league range). The arc has strong built-in knockback that also lifts
  the target off the ground, and plain Line has none: 93 px against 0 at 60 px here, where the cavern wall stops it. It is intended in
  code, but the card mentions only a shock. Suggested text: "shocks and throws the target".

## Not checked

- Plain Line's beam in a match. It lasts a quarter of a second of real time, and stepped captures missed it. In the cavern it is thin.
- Only 21 modifiers and chains in the match renderer. The other modifiers, chains, starters and element contacts were seen only in the cavern.
- One dark practice arena in rain. Brighter maps and calamities may change contrast. Reduced flash was not filmed in the match renderer.
- Phone captures cover seven casts at one size in an emulated browser, not a real phone.
- Ice Rampart and Bastion were filmed without their custom masks. Motion was judged from stills, not video.
- Moving targets, wind, uneven terrain, Turn-Based field lifetimes and more than two players.
- Three or more modifiers together, apart from starters, lessons and the value recipes.
