# Spellcraft with emitters

Design for the workshop, practice cavern, matches and agents, agreed in December 2026. It supersedes the five-rune rail and unrestricted book weights in [the previous workshop design](rune-redesign.md). Examples below are recipes. A design goal here does not imply it has shipped.

## Building a spell

Start with how the spell enters the world. Drag a rune into the sequence, rearrange it and fire the result in the practice cavern. One click or tap inspects a card or selects a rail tile. A second on the same target within 450 ms adds the card or removes the tile, including its whole stack. Dragging remains a single gesture. With a keyboard, Tab to a rune and use Enter or Space to add or select it. Delete or Backspace removes the focused selection. Up to eight filled tiles fit beside the drop target on desktop and six on a phone. Longer recipes page in overlapping groups, with narrower tiles. Hold a dragged rune near an end of the rail or over an arrow to move the rail along, or turn the mouse wheel while dragging. A bright line shows where the rune will land. The Left and Right arrow keys and the two Move buttons step the selected rune by one place.

* **Emitters** define delivery. Ball launches one projectile, Line reaches instantly along the aim to a finite endpoint, Gas channels a rolling plume, Liquid projects a jet that falls and pools, and Brush follows a freehand stroke within reach of the caster.
* **Modifiers** change behavior. This includes elements, material selection, Trail, Dig, Bounce, Explode, Create Terrain, attraction and Split. Re-express distinctive behaviors from the existing library as single-purpose blocks, or cut them. Canister is a carrier recipe. Element is the only way to choose what a spell is made of, so there are no substance runes: Miasma Vent and Aether Plume are Gas with an Element, and Miasma is Gas with a flammable Element.
* **Triggers** connect actions. Support impact, bounce, timers and the top of an arc. Show which emission each rune affects and when the next one fires. Test each event on each emitter, explaining physically inapplicable combinations in context.
* **Enhancements** scale existing capabilities without changing what they do. Spend points directly on Range, Size, Duration, Force (knockback and field strength), Power (damage) and cooldown reduction. Power is the one dial for how hard a spell hits: direct hits, blasts and every ray. Each purchase is a level, and buying many levels is how a spell becomes enormous. This replaces Apex runes. Show the cost and the before and after values while adjusting, for example "Range ×3 · 105 → 168 px". Small and spectacular investments use the same controls.

A single book budget pays for every rune. Additional emitters are expensive. Players can spread points across many useful spells or concentrate them in a few enormous spells. Keep shortcuts equivalent. No reserved Ultimate slots, Apex privileges, separate cap per spell or fixed number of sockets. No hidden thresholds either: a spell's total price must not unlock a higher damage cap or any other tier. Start with positive prices and no extra socket fee. Leave room to experiment with empty shortcuts and ensure they cannot bypass cooldowns. Sim and transport limits must safely cover the most complicated affordable book.

## The library

Build the library from the ground up as good-quality building blocks that make sense on their own and combine intuitively. Covering every possible use is not the goal. Broaden the library before tuning balance.

* Each card answers one question a player asks: what the spell is made of, how it travels, what it does to terrain, what happens when it ends, how many there are, when the next emission fires, or how much. A choice that answers the same question lives inside one card, as Split, Fuse, Flight and Gravity Well do.
* Every rune on the rail either changes the spell or shows Idle with a reason and costs nothing. This covers runes that are physically inapplicable to their emitter and runes overridden by a higher-precedence rune on the same surface.
* Behavior choices carry no hidden damage, volume or cap changes. Potency comes from base stats and enhancements only.
* The workshop, presets, starter books, the league runner and bots all use one library. A rune outside it does not compile in a new book. The redesign need not keep old recipes working: convert old substance and stat runes on import where they map cleanly, and drop the rest.

### SIM 34 roster

The workshop groups 41 choices into 36 cards. There are five emitters, 18 modifiers, seven triggers and six enhancements. A material binding stays on its card. The simulator’s `workshop_rune` list defines current choices for the palette, the compiler used by [starter books](../content/workshop.json) and the automated draft checker. Archived module rows remain in the data for import and legacy replay fixtures. Changing a choice shows its effect on the total price, including any change to triggered payload cost.

| Player choice | Card or setting | Base points | What changes |
| --- | --- | --- | --- |
| Delivery | Ball | 2 | One moving projectile |
| Delivery | Line, Gas, Liquid, Brush | 3 each | A straight ray, flowing cloud, pouring jet or freehand stroke |
| Substance | Element | 2 | Pick one of 13 materials. On Gas this defines the cloud itself. |
| Motion | Flight | 1–2 | Lob adds gravity. Straight ignores wind and gravity. Weightless rises and drifts. |
| Motion | Bounce | 1 per rebound | Spend a rebound each time a Ball splits on a bounce. |
| Motion | Seek, Boomerang | 2 each | Steer toward a rival or curve back toward the caster. |
| Caster movement | Carry | 4 | Ride a Ball, Grapple along a Line, Lift inside Gas, Recoil from Liquid or Dash along a Brush stroke. |
| Caster movement | Warp | 3 | Move the caster to where the emission ends, even in mid-air. The preview shows the place or marks it blocked. |
| Origin | Blink | 2 | Shift the start forward up to 48 px per purchase, capped at 128 px. Brush gains reach. |
| Terrain | Dig, Shatter | 3 each | Cut a passage or leave falling rubble. |
| Terrain | Transmute, Create Terrain | 4, 6 | Convert existing cells or place new material. |
| Path | Trail | 2 | Apply ink as the emission travels. Brush keeps a separate core and edge. |
| Impact | Explode | 3 | Create a blast at contact or at the end of a stroke or stream. |
| Contact | Sticky | 2 | Attach a Ball to the first wall or player it touches. Fuse keeps counting while attached. |
| Persistent effects | Gravity Well, Volcano | 6 each | Choose Pull or Push, or raise an erupting vent. |
| Copies | Split | 1 per extra ray | Choose Fan or Ring. The points of the book are the only limit. The rays share the spell: each of N has 1/N of everything ([rule](#split-shares-the-spell)). |
| Timing | On Impact, On Bounce, At Peak | 2 each | Connect the next emission to contact, rebounds or the top of an arc. The editor describes endpoint substitutions. |
| Timing | Fuse | 1 | Short starts at 0.5 seconds and Long at 1.5 seconds. Each Duration level adds 5 seconds. |
| Timing | When Near | 2 | Release once when a player comes near the resting Ball, cloud, spill, painted stroke or field. |
| Timing | On Expire | 2 | Release once where a field ends or the cloud fades. |
| Timing | Pulse | 4 | Release every 40 px and at the endpoint. Start with up to three releases. Each Range level buys one more release. A shortened path can yield fewer. |
| Strength | Range, Size, Duration, Force, Power, Cooldown −1 | 1, 2, 2, 2, 2, 4 per level | Buy more of one property. A step shows its price and effect. |

The point budget is the only intended limit on enhancement purchases. A future match setting may let a room choose its book budget. Integer representation, deterministic work per tick, snapshots and transport still have finite capacity. Optimize the implementation to raise those limits when they bind. An engine limit must be visible as **max** and excess levels must be Idle and free.

### Moving the caster

Carry follows one actual path per caster. With simultaneous emitters, the first that has a movement rune controls the caster. A second movement carrier in the same stage is Idle and free. A trigger can hand movement to the next emission. A Split gives movement to the first emitted ray and every other ray still casts its effects. Ride follows the Ball to its first contact. Grapple pulls toward the end of the Line. Lift requires the caster to be inside the active plume. Recoil pushes back while the jet flows. Dash follows the drawn stroke from the caster. The rail names the motion next to Carry. Four movement lessons cover Ride or grapple, Catch the lift, Rocket jump and Dash or recoil. Force scales acceleration and Range scales reach.

Warp moves the caster to the first Ball impact, Line endpoint, last painted cell, stopped jet tip or front of the plume when the stream ends. If there is clean ground right beside that point, they stand on it. If not, they appear at the point itself, in the air, under a ceiling or in the lava, and then they fall, with fall damage from there. Burning, charged or harmful cells and gravity wells don’t stop a Warp. It is blocked only where the body doesn’t fit, off the map, or by a hit on a rival. A silhouette shows the place and a crossed rune marks a blocked one. The aim guide follows the first Warp, including through predictable trigger releases. Only the leading Brush follows a drawn stroke. Later Brushes use the direction of their own emission. The guide traces one ray against the current terrain with a shared 600-tick flight budget. After launch, the landing marker follows a Warp Ball’s actual velocity, including deflection by a new plume. Charging a new spell gives that aim priority. When Near and On Expire depend on future contact or field position, so a Warp beyond either trigger has no predicted marker. The game rechecks the landing against the current terrain and players when the spell arrives. A jet still hitting a rival cannot carry a Warp beside them. If the rival moves away, the jet can advance and the new tip is checked. An occupied or off-map destination must never displace a rival. Ball + Warp → On Impact → Gas + Carry should lift the caster inside the new cloud. Explosive + Force also supports a rocket jump without a new card.

Both actions belong only to the original Artificer for the current life. Release on hover, recast, knockout, seat loss or respawn. Sweep the whole body against terrain, stop short of a wall and never prolong Chaos, refill hover, refresh a cast or grant a shield.

### Casting on the move

A Ball takes its caster's speed along the aim, whatever gave it: running, a jump, a flight or a blast. Speed sideways or backwards adds nothing, so a shot goes where it points and running away never weakens it. In a Split or Fan each ray gains the speed along its own direction. Nobody runs into the back of their own shot. A shot that bounces, falls or bursts back on its caster still hurts.

Only the opening release gains. What a trigger releases later starts from the Ball. A Line is instant, a Brush is painted, and Liquid and Gas stream from where they were cast, so none of them has a launch speed to add to. Carry and Warp stop the caster as they move them, so repeated casts never add up. The aim guide uses the caster's speed too, and with Instant Movement the predicted one.

### Compare two casts

Choose **Try combos** and open the lesson title to jump to any of the 27 examples. The A and B buttons replay the selected recipe from the same launch. Browsing lessons preserves the draft and its Undo. **Use** copies the selected spell into the indicated shortcut. The selector stays out of personal comparisons and shared spell previews.

A link carries a recipe without an aim. If it matches a lesson, the preview starts both rows at that lesson’s angle and power. When two lessons use the same recipe, the first one supplies the launch. Other links keep the standard comparison aim. In the regular editor, a new Warp draft whose automatic shot would land on the dummy tries an arc and then a lower shot. It only changes the default if the actual guide finds clear footing. A player’s own aim always takes precedence.

* **Ball speed** compares a straight shot with a 60-level Range stack. At full throw strength the fast Ball reaches the target in one tick. The tracer keeps the swept path visible.
* **Range or Size** spends six points on either six Range levels or three Size levels. Compare the length and thickness of the two ice bridges.
* **Power or Force** spends ten points on damage or knockback. Compare the target’s health and where it comes to rest.

### Try three combinations

* **Fault Seeds** uses Ball + Bounce → Pulse → Ball + Shatter → When Near → Line + Shatter. A bouncing Ball drops seeds on its way. Each one breaks the ground it lands on, and cracks it open further when someone comes near.
* **Thunderhead** uses a Weightless Ball → Pulse → Lobbed Ball + Electricity. The rising carrier releases arcing projectiles below it.
* **Fuse Garden** uses Ball + Create Terrain (Acid) → Fuse (Short) → Liquid (Acid) + Explode. The Ball plants a bed of acid where it lands. Half a second after the cast the fuse goes off with a blast and a jet of more acid.

### Choosing the release

A trigger joins two emissions. An incompatible trigger and its whole downstream branch stay Idle and cost zero. For example, a plain Line ends immediately. Give it Gravity Well or Volcano to use When Near or On Expire. If an emitter also places a field, the field owns that trigger.

* **Sticky** holds a Ball for 0.3 seconds on a surface or a moving character. A Fuse keeps counting from launch. Losing the host drops the charge without restarting the timer. Sticky takes priority over Dig and Bounce. A link that releases immediately on contact leaves Sticky Idle.
* **Fuse** counts simulation seconds from launch in both modes. For 10.5 seconds, attach two Duration levels to the carrier before choosing Short. Ten levels give 50.5 seconds with Short or 51.5 seconds with Long. The countdown stays visible across turns. Waiting charges consume body capacity and allow Chaos to finish.
* **When Near** starts at 22 px. Range increases the radius by 20% of its base per level. A resting Ball arms on the next turn or after one second in real time. A charge on a player ignores that host. Other sensors give their owner one second of grace. Each sensor launches just once. A tripwire follows the entire stroke, and a pool follows the liquid that was actually poured. Both last two turns by default and gain one per Duration level.
* **On Expire** follows the cloud while it drifts or the field until its scheduled end. Evicting a field or removing its owner cancels the pending release. The game tracks at most 16 pending footprint triggers and 4,096 moving liquid pixels, sampling each spill under pressure.
* **On Impact** carries on along the Ball’s path when it hits a player, so the next emission goes into them. On terrain it still leaves the surface. On Bounce does the same if the Ball reaches a player before its first rebound.
* **Volcano** always stands on ground. Released in the air, its cone drops to the first ground straight below, and the guide draws the fall, also when a later stage releases it. Its lava reaches about 100 px along level ground, so the guide warns within that distance. If that column is open all the way out of the arena, it erupts where it was released. A Gravity Well on the same emission moves with it.
* **Explode** throws up embers. A Ball thrown by its caster flies through embers in the air, so the first ray of a Fan does not set off the others. What a trigger releases still goes off on them, right where its carrier exploded. Embers that rest on something stop every shot, like any ground.
* **At Peak** waits at least 0.13 seconds (8 ticks) after launch. An almost level throw peaks at once, so this keeps it clear of the caster. Steeper throws still open at the top of the arc. A level or falling throw opens after 1.2 seconds or on contact.
* **A Ball acts on the liquid it flies through** as its Element does on touch, and a plain Trail as Fire (SIM 41, #6b0d8879). Fire hisses in water, with a thin steam that comes out above the surface and doesn't scald, and lights Oil, Lava boils water, Ice and Snow freeze a track one cell wide, and Electricity charges the pool. A pair without an [entry](element-reactions.md) does nothing, nor does a Ball without Element or Trail. The liquid neither slows the Ball nor puts it out. One Ball freezes at most 96 cells of its path, or acts on every fourth cell of 384. Split rays share that.
* **Split** uses the same plus and minus controls as the enhancements. A Fan widens in front of the caster. A Ring starts along the aim and distributes its rays evenly around a circle. Every level counts, up to what 100 points buy: 99 rays of a plain Ball. A Fan opens to 44 degrees at two rays and 12 more with each further ray, up to 176 at thirteen. After that it fills up. The last paid shape sets the pattern. A Split after a terminal On Bounce spends rebounds independently of a Split at launch. For a trail of extra projectiles use Pulse followed by Ball.
* <a id="split-shares-the-spell"></a>**Split shares the spell** (SIM 40, operator 2026-12-23). Enhancements apply first. Then each of N rays has 1/N of the damage, reach, size, force, duration and material. Shares multiply through every stage of a chain, and each rebound divides the Ball again: after five the 32 children have 1/32 each.
  * **Exact totals:** damage and element material are whole numbers. What division leaves over is dealt evenly over the rays, so all of them together have exactly what the spell has without its Splits. With more rays than damage, some rays do 1 and the rest nothing. A trigger that releases several times (On Bounce, Pulse) deals the total again for each release.
  * **Reach:** a lobbed Ball flies as far as the square of its speed, so its speed and the clocks that end a flight are divided by the square root of N. That gives 1/N of the distance on level ground: 424 px alone, 210 for two rays, 41 for ten. A Fuse's own delay counts as flight time. The time that Duration adds to it is shared by N.
  * **Whole:** Bounces, the number of rays and Pulse releases. **At least one unit:** reach, width, ink, a field's turn, and the size and force percentages. Craters, frost and sparks have no minimum, because many tiny ones would add up.
  * **Not shared:** what hot material does. Lava and fire hurt by touch, however little there is.
  * **Movement:** a split carrier moves its caster 1/N as far. Short rays often land on the caster, which is fine.

## Same modifier, different delivery

| Emitter | Dig | Create Terrain | Range and Size |
| --- | --- | --- | --- |
| Ball | Pause on contact, spin and throw chips, bore at fixed speed, lose forward momentum on exit, fall and bounce slightly. | Place the authored structure at impact. | Bore distance and diameter are independent. |
| Line | Immediately cut a channel, with a visible traveling flash and debris. | Place the structure at the endpoint. | Reach and thickness. |
| Gas | Erode exposed terrain broadly and shallowly as the cloud spreads. | Deposit the chosen material on surfaces the gas touches. | Plume reach and width. |
| Liquid | Pressure-cut a channel through stone and pour into the opening. Metal or bedrock stops the jet. | Line the two sides of the jet with the chosen material. | Jet reach and thickness. |
| Brush | Excavate along the stroke. | Paint the selected material directly. | Caster-relative reach and brush diameter. Show the boundary and test stroke length separately. |

Abyssal Drill becomes a long Line with Dig. A moving Ball with Acid and Trail traces a curved Acid Geyser while a Line with Acid lays it down immediately. Preserve the rolling motion, combustion, buoyancy and conduction of the current gases. Include lightning in interaction tests.

For Ball and Line, configure Create Terrain inside the rune. Pick material and a preset such as a disc, wall, platform or hollow dome, or draw a reusable custom silhouette on a small grid. Show the anchor and scaled footprint. Consider charging by filled area if solid blocks dominate. Brush, Liquid and Gas need only the material picker. Bastion Dome becomes one recipe.

## Chains and duration

A Ball can release Gas on impact. A bouncing Ball with On Bounce followed by Split splits the existing ball into two children. Each inherits the remaining bounces, including the same split behavior, and half of everything else. With five bounces this can produce 32 final children. When Split leads into another emitter, it launches copies of that next emission. No Repeat button, recursion setting or generation slider. Finite inherited resources and deterministic work limits must prevent infinite loops, even with nested fans.

Duration can keep clouds and phenomena active across turns. Try a black hole pulling in nearby players and projectiles for a dozen turns or a volcano erupting periodically from the map. Repulsion reverses the pull on nearby players and projectiles while the carrier travels and after the field settles. Make remaining lifetime readable. Persistent effects must allow turns to finish.

### Fluid exchange

Bare Gas creates an inert white plume. It carries surface modifiers and follows currents, deals no damage, and cannot ignite. Element selects the vapor. Create Terrain separately chooses a coating for touched surfaces.

| Element | Plume |
| --- | --- |
| Acid | Heavy corrosive mist that attacks exposed corrodible cells |
| Water | Scalding steam |
| Oil, Gunpowder, Brimstone | Combustible vapor |
| Fire, Lava | Burning vapor that lights nearby fuel |
| Arcane Flux | Buoyant aether |
| Ice, Snow | Cold white vapor that freezes liquids at the tip |
| Electricity | Conductive mist that discharges at the end of the stream |
| Slime, Hex Ooze | Heavy choking fog |

The gas field carries the material with the moving cloud. Acid, Slime, Hex Ooze and Electricity share heavy flow, with distinct visuals and surface effects. Slime bubbles, Hex Ooze sparkles with diamonds and Electricity shows arcs. Gunpowder and Brimstone settle as dust. Slime and Hex Ooze leave thin films, Snow settles in flakes and Lava sheds embers. Create Terrain replaces that residue with an explicit coating.

A Ball can hit a wall and release a Liquid jet there. Liquid uses the ordinary cells, flow and reactions of its selected material. A cosmetic layer adds moving highlights, surface edges and material-specific texture in practice and matches. Range controls jet reach and Size controls stream thickness. A 100-point jet with 31 Size levels and 35 Range levels reaches 880 px in open space. Its 29 lanes share up to 25,344 cells. Partial lanes still add volume. The 4,096-cell watch budget affects tracking only. Thin cover inside the nozzle gap stops the stream. Trail changes the core of the jet or leaves material at the tip of a gas plume. A fire trail can ignite combustible vapor.

Both Liquid and Gas work on exposed surfaces. Transmute converts touched cells into the chosen material. Shatter breaks susceptible solids into debris. When several such modifiers apply to one surface, Transmute takes precedence over Shatter, then Dig.

Steam from Lava meeting Water looks and scalds like Gas with Water. Oil Vapor becomes the same cloud as Gas with Oil. Toxic Gas from [Acid corroding Metal](https://artificers.fly.dev/element-map.html#Acid/Metal) or wet Brimstone has the same yellow flecks, fuel behavior and settling grains as Gas with Brimstone. Ice can condense steam from either source into ordinary Water. Smoke and gas pixels placed directly on maps keep their cellular behavior. [Element reactions across phases](element-reactions.md) explains the shared table and the generated map.

### Current defaults for playtesting

* All seven shortcuts start ready. Recovery begins after casting. A workshop spell keeps the same rules after respawn regardless of price.
* [Spell cooldowns](spell-cooldowns.md) use the full active price including extra emitters and rays. Cooldown levels cost four points each but never increase the base wait. Each removes up to five seconds. A spell that already waits 1.2s cannot be shortened further. The additional level is Idle and free. Live Trial uses the resulting seconds and Turn-Based rounds once to the nearest five seconds, with halves rounding up.
* Share codes convert retired recipes before they enter a draft. Unsupported conversions fail without changing the open book. A raw match seat with retired components gets the same current Ignis book on each peer. A live snapshot containing an archived loadout is refused.
* Each damaging stream hits for 5 before Power. Each Power level adds 1 to that stream’s direct hit. Neutral and cold Gas have no direct hit. When all effects of a purchase have reached their limit, the additional level is Idle and costs zero.

* The whole book has 100 points. Empty shortcuts provide a basic Ball. At least one recipe must be authored. Each additional emitter within a spell costs five extra points, plus one per extra incoming ray. A dormant or overridden component is Idle and costs zero. The on-wire book fits 148 entries including stencil bytes. This holds even the most stencil-heavy 100-point purchase. The draft editor allows 192 entries in a sequence.
* Put a modifier or enhancement after its emitter. Modifiers between a trigger and the next emitter apply to that next emitter. A terminal On Bounce with Split divides the existing projectile. Up to 600 bodies and a launch budget for each cast bound work, thus everybody in a full match can fly every ray of the largest spell at once. The five visible rail positions scroll across a longer spell.
* Each Range level adds 20% for one point. Each Size, Power or Force level adds 20% of its respective base for two points. Each Duration level adds 100% for two points. The stepper previews the exact result on the selected emission.
* Duration adds one turn per purchase to a vortex or volcano, counting the cast turn. In real time, one turn is five seconds. A row of pips shows remaining life. The seventeenth simultaneous field replaces the oldest. Volcano vents erupt every 90 ticks.
* Duration sustains gas at the nozzle or burst while the original species survives there. The Live Trial readout shows the extra seconds of sustain. Drifting vapor can outlast its source. Currents carry its terrain effect around cover. Every six ticks, at most 32 exposed pixels across all clouds can change. A material stamp still respects protected space around players.
* The 64×36 fluid grid scales its nozzle to the map before applying Size. Enhanced plumes fan out across the grid until an edge or solid surface interrupts them. Fractional edges let the first Size purchase affect the practice cavern too.

### Engine limits

The [mechanical units](../crates/sim/src/enhancement.rs) derive from geometry, integer representation and the rail. The current 100 points apply to the whole book. There is no separate level cap for balance. The stepper shows **max** when another purchase has no effect. An excess level stays Idle and free. Improve performance by reducing redundant work while preserving reach, strength and duration.

| Property | Current limit | Why |
| --- | --- | --- |
| Straight reach, drilling distance, field and sensor radius | 1,175 px | The diagonal covers the largest allowed world, 1,024 × 576. |
| Ball velocity | 1,175 px per tick per axis | Bound one swept step to the largest world. The regular Artificer movement limit remains separate. |
| Line width, bore and stream width | Twice the diagonal | A centreline can cover either side of the map. The Brush and wire radius uses an 8-bit field, up to 255 px. |
| Liquid volume and damage per event | 65,535 | The stored cell and damage counters are unsigned 16-bit values. |
| Gas | 64 × 36 cells | Spreading beyond the fluid grid cannot reach new cells. |
| Time | Up to 193 five-second units including the two-unit base of a tripwire | A 192-entry rail leaves up to 191 purchases. Each live timer fits in 65,535 ticks. |
| Simultaneous effects | 600 bodies, 100 streams pouring in one tick, 16 fields, 16 pending footprint triggers, 4,096 tracked liquid points | Bound simulation work and non-grid snapshot storage. More streams than that take turns, the one with the most left to pour first, so a crowd’s jets last longer and lose nothing. |
| Cooldown and Split | 1.2–60 seconds, and up to 100 rays | The wait curve is a rule. The ray count is a technical ceiling for data from a file or the network: a book runs out of points first. |

A future 1,000-point room would first need compact enhancement counts. One level currently occupies one of 192 draft entries, and a book can transmit 148 entries. Revisit the 8-bit target indices and Pulse count, 16-bit clocks and liquid volume, Brush radius, shot velocity and snapshot validation when changing that encoding. Geometry can still make a level redundant before the budget runs out.

## Presentation and tuning

A Ball travelling at least 24 pixels per tick leaves its swept path for half a second. It has a launch ring, speed lines and a short impact flash. Reduced flash retains the trail and omits the impact burst. The guide samples along fast segments so a first-tick hit is still visible. Guide samples and traces are presentation data and never change the simulation clock.

Gravity Well shows its full radius while moving and after it lands. The edge arrows point toward the pull or away from a push. Amber dots mark When Near’s detection boundary, including the nib of a painted line and each separate part of a drifting cloud or spill. Sparse flecks mark the plume, with paired warm marks where gas can cause contact damage. Actors can touch gas with their head or feet too. The boundaries remain legible with reduced flash.

Layer visual contributions from every component. Start with a recognizable emitter silhouette. Show element color and particles, drill rotation, an elastic bounce shell, a volatile core, trigger marks and growing intensity with investment. Let extravagant spells look extravagant. Preserve reduced-flash settings and readability of the aiming guide. Use the same interpretation, price and consequences in preview and play.

Treat all prices, percentages and falloffs as tuning hypotheses. Show remaining book points, per-spell cost and cooldown during editing. Keep invalid drafts editable, with a clear reason before save. Show where each emission begins and ends on the rail, and mark each trigger as the joint between two emissions.

Have agents independently spend the same budget, fight across maps, sizes, seeds and seat orders, inspect results and revise builds. Record recipes, outcomes, match length, terrain loss, stalls and replay seeds. Reward absurd chain reactions and occasional one-turn knockouts. Investigate repeatable map wipes that consistently deny opponents a chance to play. Keep the behavior and art intact. Tune potency only through base stats and enhancement gains: Range, Size, Duration, Force, Power and cooldown. Defer balance judgments until the broader spell library is playable, and keep regular QA running while it grows. Check the results in rendered desktop and mobile playtests too.

### Workshop clarity (2026-12-21)

The Workshop names a spell from its active ingredients. **Acid Ball › Gas** signals a triggered release. **Line + Ball** launches both together. A starter keeps its authored title. Edit a shortcut’s title to override it, or clear the text to restore automatic naming. Each title can use up to 20 characters. A shared spell or book includes custom titles. Importing a book with a name already in use adds a number such as (2) to the book alone.

An amber dot on a tab means an ingredient is Idle and free. A red dot marks an invalid draft. Inspect the tab for the reason. The tab, dock and cast preview use the same price, turn wait, live seconds, peak hit and blast damage per ray, and main reach or radius. Peaks can come from different stages. A follow-up still has to trigger. A wave radius includes the shockwave beyond the crater.

Selecting an unavailable shortcut disarms the previous spell. Q arms Swift for an aimed free action. The aim guide shows where a shot goes and says nothing about who it may hurt. Hurting yourself is a core and funny part of the game.

## Acceptance checks

These checks cover the SIM 34 emitter library and the shared cooldown curve introduced in SIM 31. The [coverage map](playtest/coverage-map.md) lists the commands. Its [measurement owners](playtest/coverage-map.md#measurement-owners) track gaps in device and network automation.

| Behavior | Evidence |
| --- | --- |
| The workshop, presets and scripted books share one vocabulary. Codes convert or fail, and a seat cannot introduce retired runes. | `every_workshop_lesson_is_active_and_available_to_humans_and_bots`, `raw_retired_books_cannot_bypass_the_workshop_at_start_or_late_join`, `open_snapshots_refuse_retired_recipes_on_encode_and_restore` |
| Each purchase changes the compiled cast or its recovery. Idle choices are explained and free. | `every_binding_changes_the_cast_or_is_explained_and_free` and `ordered_modifiers_only_charge_for_effective_purchases` compare complete casts, charges and timers. |
| Every Element plume is distinct. Steam from Lava and Water and Gas with Water share the same field, tint and scald. | `spell_fx_render_composable_emitters_in_the_cavern`, `every_reaction_plume_uses_the_emitter_channel_color_and_motif` and `quenched_lava_and_water_gas_share_channel_tint_and_scald` |
| Both modes price the same recipe and ignore excess Cooldown levels. | `price_counts_active_split_rays_and_charges_only_useful_levels`, `a_cast_and_a_brush_use_the_same_rounded_wait_as_the_preview_after_restore` and `cooldown_limits_accept_the_new_ceiling_and_reject_the_next_tick_or_turn` |
| Power changes direct damage and blast damage on every ray. No price threshold grants a higher hit cap or locks a shortcut. | `power_reaches_every_ray_and_the_blast_without_a_second_line_hit`, `every_power_purchase_on_a_stream_increases_the_actual_hit`, `workshop_spells_open_ready_on_every_key_and_recover_after_casting` |
| Steppers show the actual change on the chosen stage and stop charging at the ceiling. | `a_triggered_emitter_previews_its_own_stats_and_stops_at_the_limit` and `enhancements_stop_charging_only_when_all_affected_stats_have_capped` |
| Pulse adds releases with Range. Opening and rebound Split purchases stay separate. | `a_pulse_follows_actual_distance_and_releases_more_as_range_grows`, `split_levels_follow_their_carrier_and_charge_each_released_ray`, `four_way_ring_starts_on_aim_and_the_live_rays_follow_preview` |
| Duration continues past ten turns and the seventeenth field replaces the oldest. Eviction cannot trigger expiry. | `sustained_fields_exceed_ten_turns_and_the_seventeenth_replaces_only_the_oldest` and `eviction_cancels_expiry_and_branching_rays_each_own_one_release` |
| On one surface Transmute beats Shatter and Shatter beats Dig. | `one_surface_prefers_transmute_then_shatter_then_dig_in_any_order` compares the cost, active runes, compiled spell and every cell against each winner alone in 32 cases. |
| Full-budget speed cannot tunnel through thin terrain. Extreme fields leave the next player an action and allow both modes to finish. | [Enhancement stress tests](../crates/content/tests/enhancement_extremes.rs) check the guide, actual collision, tracer, restore, respawn and Sudden Death. |
| Clouds, spills and tripwires use their actual footprints. A sensor fires once. | [Persistent trigger fixtures](../crates/content/tests/persistent_triggers.rs) cover moving material, owner grace, curved paths, removal and restoration. |
| Carry and Warp respect walls, the original life, the first Split ray and the retreat clock. | [Movement tests](../crates/content/tests/caster_movement.rs) cover five carriers, landings in the air, under a ceiling and in lava, delayed links, a remote updraft, an interrupted ride, snapshots, release and rocket jumps. |
| The rays of a Split share the spell, through every stage and rebound, and add up to exactly one. | [Share tests](../crates/content/tests/split_shares.rs) and `all_rays_of_a_stage_add_up_to_exactly_one_spell`, `more_rays_than_can_be_counted_only_lose`. `cargo run --release -p harness --example split_shares` prints damage, reach and cascades. |
| Split stops only at the budget. Six players who cast 98 rays on one tick all get them, and their jets take fair turns. | [Crowd tests](../crates/content/tests/split_crowd.rs), with the snapshot at the busiest moment. `cargo run --release -p harness --example split_cost -- crowd` times it. |
| A book from before SIM 39, when Split levels after the fourth were free, still opens. | `an_old_book_loses_its_free_split_levels_only_where_they_would_not_fit` |
| Sticky charges follow their host. Fuse survives turn changes without extending Chaos. | [Charge fixtures](../crates/content/tests/sticky_fuses.rs) also align two separate casts on the same release tick across a restore. |
| Practice keeps running while long effects are active. Both casts in each lesson produce visibly different results. | `long_effects_finish_in_practice_without_a_trigger` and `emitter_lessons_fire_two_distinct_casts_from_the_same_aim` check the cavern lifetime and compare sampled frames for all 27 pairs. The three enhancement examples also check time to impact, bridge width and length, and the target’s health and position. |
| Opening a shared updraft actually moves the player. Manually aiming at occupied ground still blocks a Warp. | `shared_warp_and_lift_lands_on_clear_ground_and_rises_on_first_play` and `a_warp_draft_offers_a_landing_without_overriding_manual_aim` use the actual cavern simulation. |

## Agent league and starter books

Each entrant is a model. The roster may mix providers or use several independent entries from one model. Models do inference during preparation and review only. They submit builds, local bot scripts and feedback, including bugs, UX observations and replay seeds. Gameplay runs scripts locally without inference.

Each season has three or four rounds of roughly 100 fast headless games. Before each round, agents read the archived matches, spell statistics, leaderboards, books and tactics, then submit their book and an executable strategy for it. Freeze entries for the round. Schedule reproducible seeds across several maps and swap seats. Start with duels. Team and free-for-all queues can have separate rankings. After a batch, let agents revise both purchases and tactics. Archive every revision so a later season can learn the meta. Publish the strongest playable entries as starter books with attribution to their round and build. Pin starters to a completed season, so a mid-season result cannot change a saved custom book.

New scripts are guided: they aim with the same preview players see, decline shots that could hit them, move, and retreat, while the entrant chooses the book, priorities, distances and preferred angles. Entrants get measured reach, fan width and damage from the simulator. Rounds are open again (operator, 2026-12-21) and inform the library design. See [the league records](../playtests/league/README.md). Regular builds keep Easy and Tactical bots playing the new starter books. For an explicit test build only, `ARTIFICERS_LEAGUE_BOTS=1` enables archived opponents using the exact integer aim shared with the headless runner. The first bot uses first place and subsequent bots cycle through the podium. Hosts can switch opponents by choosing a different podium book on that bot’s row. External harness seats remain independent.
