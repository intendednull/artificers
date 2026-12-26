# Element reactions across phases

Open the [interactive reaction map](https://artificers.fly.dev/element-map.html) or save [the standalone HTML](element-map.html) to use it offline. Select a source and a neighbor, reverse the direction, filter by a verb, or browse a family. A link from each vapor opens that recipe in Spellcraft. The map accompanies [Spellcraft with emitters](emitter-spellcraft.md).

## What the map verifies

SIM 34 uses one compiled table for terrain and field contacts. The [family and verb data](../content/element-families.ron) generates 63 active ordered cell contacts. The other 721 are inert in the pair table. The old [pair list](../content/reactions.ron) is a test fixture. The generator checks every product, rate, flag, effect and sound class against it. The [vapor catalog](../content/vapor-forms.json) supplies uninfused Gas and 13 Element plumes. The remaining 47 active contacts involve vapor. Altogether the map covers 42 forms and 1,764 ordered pairs.

Try [Acid with Metal](https://artificers.fly.dev/element-map.html#Acid/Metal). The result links to Gas with Brimstone. Switch the two inputs to see why the order matters. [Brimstone with Water](https://artificers.fly.dev/element-map.html#Brimstone/Water) shows the chances of both by-products. A square marks a pixel material and a circle marks a flowing vapor. The address preserves the selected pair.

In the matrix, the row samples the column. A rate applies to one sample. Swapping the forms can change both the outcome and its likelihood. Inert means no specific contact rule in that direction. Gravity, direct hits, residual films, explosions, and electrical or freezing spell events still apply independently.

Run inside the repository's Nix environment.

```sh
cargo run -p harness --example reaction_map -- --write
cargo run -p harness --example reaction_map -- --check
cargo test -p content --lib elements
cargo test -p harness --example reaction_map
cargo test -p client --bin client gas_render::tests
node scripts/ui-walk.mjs --element-map
node scripts/ui-walk.mjs --element-map --mobile --size 800x360
```

Use `--json` for a machine-readable copy. Regenerate the HTML whenever the source data or simulation identity changes. The check rejects stale generated output, unknown references, duplicate claims, a mismatched plume or any changed replay trail.

## Why

A spell and a terrain reaction can produce the same substance. The compiled form supplies the flow channel, Element identity, contact rules and residue for both sources. The renderer uses the same Element identity to select tint and pattern. A reaction transfers a qualifying product into the field once. Smoke and gas pixels placed on a map keep their cellular behavior.

Ice, Snow and Water remain separate choices in Spellcraft. Steam joins the Water plume. Oil Vapor joins Oil. Toxic Gas from Acid corroding Metal or from wet Brimstone joins Brimstone. The latter two share fuel physics, but only Brimstone sheds yellow grains. Aether also burns. A chilled spell can turn Aether or Steam into Snow. Passive condensation beside Ice produces Water.

The goal is not to specify every interaction. It is a small model that produces consistent results, plus a map that shows every pair so designers can choose which gaps to fill.

## Model

### Phases

The simulator's phases stay as they are: Solid, Powder, Liquid, Gas and Energy (Fire, Electricity). The gas field is the Gas phase for anything that billows. Pixel gases are short-lived or decorative.

### Elements are families of forms

An element is a family. Each family lists its form in each phase it has, plus a few properties. A form is either an existing cell material or a gas field vapor. Forms marked *new* do not exist yet.

| Element | Solid | Powder | Liquid | Gas | Energy | Properties |
| --- | --- | --- | --- | --- | --- | --- |
| Water | Ice | Snow | Water | Steam | | Douses, Conductive |
| Oil | | | Oil | Oil vapor | | Flammable |
| Acid | | | Acid | Acid mist | | Corrosive |
| Lava | Stone (cooled) | | Lava | | | Hot |
| Fire | | Ember, then Ash | | Burning vapor, Smoke | Fire | Hot, Igniter |
| Electricity | | | | Charged mist | Electricity | Conductive |
| Arcane Flux | Crystal (*new link*) | | Arcane Flux | Aether | | Buoyant |
| Slime | | | Slime | Choking fog | | Heavy, Clinging |
| Hex Ooze | | | Hex Ooze | Choking fog | | Heavy, Clinging |
| Gunpowder | | Gunpowder | | Combustible dust | | Explosive |
| Brimstone | | Brimstone | | Sulphur fumes (Toxic Gas) | | Flammable |
| Sand | Crystal (glass) | Sand | | | | Soft |

Terrain materials without a family (Stone, Dirt, Wood, Metal, Bedrock, Crystal, Bouncy Shroom) keep their existing tags: Corrodible, Soft, Flammable, Conductive, Slippery, Meltable, Bouncy, Anchor.

### One identity per form

Every form has one name, one look and one behavior wherever it comes from. Steam made by Lava meeting Water is the same field vapor, tint and scald as Gas with Element Water. A pixel reaction that produces a gas form feeds the field through the existing bridge, extended to every gas form. The field may share physics channels between forms: Acid mist, Choking fog and Charged mist can share the heavy channel. Each form still carries its own tint, particle motif and surface effect.

### Reaction verbs

A handful of verbs keyed on properties replace most pair rules. A meeting can apply a verb to each side. Lava meeting Water chills the Lava and heats the Water at once.

| Verb | Applies when | Result | Rules it absorbs today |
| --- | --- | --- | --- |
| Heat | A Hot form touches a form with a hotter neighbor in its family ladder | Move one step up the ladder: Solid or Powder to Liquid to Gas. Flammable forms ignite instead. Explosive forms detonate instead | Ice and Snow melting, Water to Steam, Sand to glass |
| Chill | A cold form (Ice, Snow, cold vapor) or a Douses form touches a form with a cooler neighbor | Move one step down the ladder | Lava to Stone, Steam condensing on Ice, cold plume freezing Water |
| Douse | A Douses form touches Fire or a burning cell | Extinguish. The douser heats toward Steam | Water versus Fire, Ember to Ash, Fire meeting Snow |
| Corrode | A Corrosive form touches a Corrodible cell | Consume the target and spend the acid's budget. Metal releases fumes | All Acid bites |
| Conduct | Electricity touches a Conductive form | Flood the connected region within existing caps | Electricity with Water, Metal and Brine |
| Ignite | An Igniter touches a Flammable form | Set Burning. A flammable gas form flashes | Wood, Oil, Shroom and Brimstone ignition, fuel-air flashes |
| Detonate | An Igniter or Electricity touches an Explosive form | Blast | Gunpowder chains |
| Signature | An explicit pair | Its authored result | Slime with Flux or Electricity exploding, Brimstone hissing in Water |

Signature pairs are the exceptions that make the world characterful. Keep them short and named. Glass from Sand and Lava stops being a signature because Sand's ladder covers it.

A flying Ball counts as a touch too: each liquid cell that it crosses samples its Element once, at the rate of the pair. Only vapor appears of the Element's own side, because the Ball isn't used up. Ice and Snow freeze the cell as cold plumes do.

Each cell response has a per-sample rate. The field rules use density thresholds. Heat, ignition and boiling read those thresholds once per tick. Charged arcs, freezing pulses and explosions are events with separate work limits. A passive pair of cells does not automatically trigger a spell event.

A material used as a reaction product normally creates a pixel. The `products` entries in the vapor catalog identify the gas pixels that transfer into the field. Authors can also use `Vapor_Acid`, `Vapor_Ice` or any other vapor ID from the matrix as a direct product, even when there is no corresponding gas pixel. Ladder links stay within their family. The compiler rejects duplicate product destinations and unknown forms. A palette or caption edit leaves the simulation identity alone.

### New reactions the ladders give

These follow from the family table without new code paths. They are proposals to try in practice:

* Acid heated by Fire or Lava boils into Acid mist.
* Arcane Flux boils into Aether, and chilled Flux solidifies into Crystal.
* Slime and Hex Ooze boil into Choking fog.
* Oil heated without a spark becomes Oil vapor that a later spark flashes.
* Charged mist touching Water spreads the charge.

## The reaction map

A generated, never hand-edited map shows every form against every form. Each cell names its verb, a signature pair or "inert". Unaddressed pairs are inert by default, because covering every interaction is not the goal. The map makes the gaps visible so designers can pick interesting ones. Generate it from the data with a harness example and publish it beside this document. A test fails when two rules claim the same ordered pair, as tag rules already do, or when a family names a form that does not exist.

## Workshop

Ice, Snow and Water stay separate Element choices in the workshop (operator, 2026-12-20). The family table works either way, and separate choices are easier to read. Each choice maps to its family's form for the chosen emitter:

* Gas uses the family's vapor. Ice and Snow remain distinct cold plumes. Their tip freezes liquids during emission. The drifting mist does not continuously freeze its surroundings.
* Liquid uses the selected liquid or infuses its existing jet with the chosen material.
* Ball, Line, Brush and Trail use the chosen material itself.

## Rollout

1. **Data and map, complete.** The initial offline comparison preserved hashes and replays.
2. **Shared contacts, SIM 34.** The simulator consumes the family rules and vapor forms. Its content hash and snapshot format changed. Replays recorded with old versions remain available for inspection.
3. **New pairs, future work.** Try the proposed ladder reactions one at a time with a fixture and a rendered playtest.

Determinism rules apply throughout: integer rates, ordered tables rather than hash maps, and bounded per-tick work under the existing ignition, conduction and gas caps.

## Acceptance checks

* `independent_oracle_matches_every_compiled_cell_field` and `all_784_pairs_have_the_expected_verbs_and_map_rates` compare both directions of every cell contact, including the inert ones.
* `every_reaction_plume_uses_the_emitter_channel_color_and_motif` tests all 14 vapor products through actual contact, spell, snapshot and renderer paths. It varies a single reaction in memory for plumes without a natural source. `quenched_lava_and_water_gas_share_channel_tint_and_scald` also checks the damage event.
* `field_contact_thresholds_and_inert_rules_drive_the_solver` changes and removes each heating response. `fluid_exchange` and `gas_condensation` cover terrain, steam, cold surfaces, films and explicit coatings.
* `published_map_covers_every_cell_and_workshop_cloud` checks the complete generated file. `--element-map` checks the selected square, recipe links, directional swap and keyboard navigation.
* `flooded_field_bounds_ignition_conduction_and_snow_work` saturates the field and checks 32 surface ignitions per tick, 256 cells per discharge and 24 sites per freezing pulse. The original and restored states must agree through subsequent ticks.

## Open questions

* Should Heat and Chill become a simple per-cell temperature later, or stay contact verbs? Contact verbs are cheaper and sufficient for now.
* Which new ladder reactions are fun rather than noisy? Decide from playtests, not from the matrix.
