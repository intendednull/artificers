# Spellcraft with emitters

Design agreed for the next iteration, December 2026. This is the target for the workshop, practice cavern, matches and agents. It supersedes the five-rune rail and unrestricted book weights in [the previous workshop design](rune-redesign.md). Examples below are recipes. A design goal here does not imply it has shipped.

## Building a spell

Start with how the spell enters the world. Put runes directly in the sequence by dragging or tapping, rearrange them and fire the result in the practice cavern. Keep the first useful cast one tap away. The player should discover interesting interactions by trying combinations.

* **Emitters** define delivery. Ball launches one projectile, Line reaches instantly along the aim to a finite endpoint, Gas channels a rolling plume, Liquid projects a jet that falls and pools, and Brush follows a freehand stroke within reach of the caster.
* **Modifiers** change behavior. This includes elements, material selection, Trail, Dig, Bounce, Explode, Create Terrain, attraction and forks. Fold the Fork tab into Modifiers. Preserve distinctive behaviors from the existing library. Canister is a carrier recipe. Miasma Vent and Aether Plume are Gas with different contents.
* **Triggers** connect actions. Support impact, bounce, timers and the top of an arc. Show which emission each rune affects and when the next one fires. Test each event on each emitter, explaining physically inapplicable combinations in context.
* **Enhancements** scale existing capabilities. Spend points directly on Range, Size, Duration and cooldown reduction. Show the cost and resulting value while adjusting. Small and spectacular investments use the same controls.

A single book budget pays for every rune. Additional emitters are expensive. Players can spread points across many useful spells or concentrate them in a few enormous spells. Keep shortcuts equivalent. No reserved Ultimate slots, Apex privileges, separate cap per spell or fixed number of sockets. Start with positive prices and no extra socket fee. Leave room to experiment with empty shortcuts and ensure they cannot bypass cooldowns. Sim and transport limits must safely cover the most complicated affordable book.

## Same modifier, different delivery

| Emitter | Dig | Create Terrain | Range and Size |
| --- | --- | --- | --- |
| Ball | Pause on contact, spin and throw chips, bore at fixed speed, lose forward momentum on exit, fall and bounce slightly. | Place the authored structure at impact. | Bore distance and diameter are independent. |
| Line | Immediately cut a channel, with a visible traveling flash and debris. | Place the structure at the endpoint. | Reach and thickness. |
| Gas | Erode exposed terrain broadly and shallowly as the cloud spreads. | Deposit the chosen material on surfaces the gas touches. | Plume reach and width. |
| Brush | Excavate along the stroke. | Paint the selected material directly. | Caster-relative reach and brush diameter. Show the boundary and test stroke length separately. |

Abyssal Drill becomes a long Line with Dig. A moving Ball with Acid and Trail traces a curved Acid Geyser while a Line with Acid lays it down immediately. Preserve the rolling motion, combustion, buoyancy and conduction of the current gases. Include lightning in interaction tests.

For Ball and Line, configure Create Terrain inside the rune. Pick material and a preset such as a disc, wall, platform or hollow dome, or draw a reusable custom silhouette on a small grid. Show the anchor and scaled footprint. Consider charging by filled area if solid blocks dominate. Brush and Gas need only the material picker. Bastion Dome becomes one recipe.

## Chains and duration

A Ball can release Gas on impact. A bouncing Ball with On Bounce followed by Twin Fork splits the existing ball into two children. Each inherits the remaining bounces, including the same split behavior. With five bounces this can produce 32 final children. When the fork instead leads into another emitter, it launches copies of that next emission. No Repeat button, recursion setting or generation slider. Finite inherited resources and deterministic work limits must prevent infinite loops, even with nested fans.

Duration can keep clouds and phenomena active across turns. Try a black hole pulling in nearby players and projectiles for up to ten turns or a volcano erupting periodically from the map. Make remaining lifetime readable. Persistent effects must allow turns to finish.

### Fluid exchange

A Ball can hit a wall and release a Liquid jet there. Liquid uses the ordinary cells, flow and reactions of its selected material. A cosmetic layer adds moving highlights, surface edges and material-specific texture in practice and matches. Range controls jet reach and Size controls stream thickness. Further combinations, including what a drilling jet might do, are open.

Reactions that produce steam enter the same fluid field as a Steam rune. Newly produced Toxic Gas and Oil Vapor enter it as combustible Miasma. Ice can condense steam from either source into ordinary Water. Inert smoke and gas pixels authored into older maps still have their existing cellular behavior. This is the start of a shared vocabulary for changes of state. A complete reaction matrix remains future work.

### Current defaults for playtesting

* The whole book has 100 points. Empty shortcuts provide a basic Ball. At least one recipe must be authored. Each additional emitter within a spell costs five extra points, plus one per extra incoming fork ray. All purchased runes count, including idle ones. Technical limits allow 192 encoded entries including the eight rows of each saved stencil. No legal purchase reaches that ceiling.
* Put a modifier or enhancement after its emitter. Modifiers between a trigger and the next emitter apply to that next emitter. A terminal On Bounce and fork split the existing projectile. Up to 256 bodies and a per-tick launch budget bound work. The five visible rail positions scroll across a longer spell.
* Each Range level adds 20% for one point. Each Size level adds 20% for two points. Each Duration level adds 100% for two points. Four points buy one turn of cooldown reduction. Caps differ by mechanic. These are initial settings for experimentation.


* Duration adds one turn per purchase to a vortex or volcano, counting the cast turn. The limit is ten turns. In real time, one turn is five seconds. A row of pips shows remaining life. The seventeenth simultaneous field replaces the oldest. Volcano vents erupt every 90 ticks.
* Duration sustains gas at the nozzle or burst while the original species survives there. Currents carry its terrain effect around cover. Every six ticks, at most 32 exposed pixels across all clouds can change. A material stamp still respects protected space around players.
* Size reaches a limit on Gas. The fluid grid is 64×36 at all map sizes. A channel can extend four coarse cells to either side, and the 160×120 practice cavern already reaches that width at the base setting. Check width in a full arena. Revisit the cap and size feedback between seasons.

## Presentation and tuning

Layer visual contributions from every component. Start with a recognizable emitter silhouette. Show element color and particles, drill rotation, an elastic bounce shell, a volatile core, trigger marks and growing intensity with investment. Let extravagant spells look extravagant. Preserve reduced-flash settings and readability of the aiming guide. Use the same interpretation, price and consequences in preview and play.

Treat all prices, percentages and falloffs as tuning hypotheses. Show remaining book points, per-spell cost and cooldown during editing. Keep invalid drafts editable, with a clear reason before save. Preserve working saved recipes where possible.

Have agents independently spend the same budget, fight across maps, sizes, seeds and seat orders, inspect results and revise builds. Record recipes, outcomes, match length, terrain loss, stalls and replay seeds. Reward absurd chain reactions and occasional one-turn knockouts. Investigate repeatable map wipes that consistently deny opponents a chance to play. Keep the behavior and art intact. Tune potency primarily through base stats and enhancement gains such as range, duration and size. Defer balance judgments until the broader spell library is playable. Check the results in rendered desktop and mobile playtests too.

## Agent league and starter books

Each entrant is a model. The roster may mix providers or use several independent entries from one model. Models do inference during preparation and review only. They submit builds, local bot scripts and feedback, including bugs, UX observations and replay seeds. Gameplay runs scripts locally without inference.

Each season has three or four rounds of roughly 100 fast headless games. Before each round, agents read the archived matches, spell statistics, leaderboards, books and tactics, then submit their book and an executable strategy for it. Freeze entries for the round. Schedule reproducible seeds across several maps and swap seats. Start with duels. Team and free-for-all queues can have separate rankings. After a batch, let agents revise both purchases and tactics. Archive every revision so a later season can learn the meta. Publish the strongest playable entries as starter books with attribution to their round and build. Pin starters to a completed season, so a mid-season result cannot change a saved custom book.

Competition is deferred while the spell system settles. Regular builds keep Easy and Tactical bots playing the new starter books. For an explicit test build only, `ARTIFICERS_LEAGUE_BOTS=1` enables archived opponents using the exact integer aim shared with the headless runner. The first bot uses first place and subsequent bots cycle through the podium. Hosts can switch opponents by choosing a different podium book on that bot’s row. External harness seats remain independent.
