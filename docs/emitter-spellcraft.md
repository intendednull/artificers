# Spellcraft with emitters

Design agreed for the next iteration, December 2026. This is the target for the workshop, practice cavern, matches and agents. It supersedes the five-rune rail and unrestricted book weights in [the previous workshop design](rune-redesign.md). Examples below are recipes. A design goal here does not imply it has shipped.

## Building a spell

Start with how the spell enters the world. Put runes directly in the sequence by dragging or tapping, rearrange them and fire the result in the practice cavern. Keep the first useful cast one tap away. The player should discover interesting interactions by trying combinations.

* **Emitters** define delivery. Ball launches one projectile, Line reaches instantly along the aim to a finite endpoint, Gas channels a rolling plume, and Brush follows a freehand stroke within reach of the caster.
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

## Presentation and tuning

Layer visual contributions from every component. Start with a recognizable emitter silhouette. Show element color and particles, drill rotation, an elastic bounce shell, a volatile core, trigger marks and growing intensity with investment. Let extravagant spells look extravagant. Preserve reduced-flash settings and readability of the aiming guide. Use the same interpretation, price and consequences in preview and play.

Treat all prices, percentages and falloffs as tuning hypotheses. Show remaining book points, per-spell cost and cooldown during editing. Keep invalid drafts editable, with a clear reason before save. Preserve working saved recipes where possible.

Have agents independently spend the same budget, fight across maps, sizes, seeds and seat orders, inspect results and revise builds. Record recipes, outcomes, match length, terrain loss, stalls and replay seeds. Reward absurd chain reactions and occasional one-turn knockouts. Investigate repeatable map wipes that consistently deny opponents a chance to play. Try adjusting prices or inheritance before removing combinations. Check the results in rendered desktop and mobile playtests too.
