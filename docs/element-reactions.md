# Element reactions across phases

Direction agreed with the operator, December 2026. This is a design proposal. Nothing here has shipped. It extends the Fluid exchange section of [Spellcraft with emitters](emitter-spellcraft.md).

## Why

The game needs one coherent way to decide what happens when two things meet, in every phase. Today reactions live in two places that do not know about each other:

* `content/reactions.ron` holds about 45 ordered pair rules between the 28 cell materials, some expanded through tags such as Igniter, Flammable and Conductive. Most of the 784 ordered pairs are unaddressed, and nothing shows which pairs are inert on purpose.
* The fluid gas field hard-codes its own reactions in `crates/sim/src/sim/gas.rs` and `gas/reactions.rs`: Miasma ignites, Brine boils and conducts, Steam condenses. A one-way bridge moves Steam, Toxic Gas and Oil Vapor cells into the field.

No data records that Ice, Snow, Water and Steam are the same substance in different phases. "The gas a reaction makes is the gas a spell emits" therefore holds only where someone wired it by hand.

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

Each verb carries a per-form rate, so the tuned probabilities in `reactions.ron` survive the move unchanged. A pair rule may still override a verb's rate or result. That keeps today's feel while the structure changes.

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

* Gas uses the family's Gas form. Ice and Snow keep today's cold white vapor, which is a Chill source.
* Liquid uses the Liquid form.
* Ball, Line, Brush and Trail use the chosen material itself.

## Rollout

1. **Data and map, no behavior change.** Add the family table and verb data. Generate the map. Derive the existing pair rules from verbs plus overrides and prove they match today's table exactly. Golden replays and state hashes stay identical.
2. **Switch the simulator to verbs.** Route pixel and field reactions through the same verb table. Extend the gas bridge to every gas form. Bump `SIM_VERSION`.
3. **Fill gaps from the map.** Add the new ladder reactions one at a time, each with a fixture, and check them in rendered playtests.

Determinism rules apply throughout: integer rates, ordered tables rather than hash maps, and bounded per-tick work under the existing ignition, conduction and gas caps.

## Acceptance checks

* Step 1 reproduces every current reaction. Replays and hashes are unchanged.
* Every gas form produced by a reaction matches the same form emitted by Gas with that Element in field channel, tint and effect.
* Each verb has a fixture test on at least one pair from each phase it touches.
* The generated map covers every form pair, and the conflict test passes.
* Per-tick reaction work stays within the existing caps under a flood scene.

## Open questions

* Should Heat and Chill become a simple per-cell temperature later, or stay contact verbs? Contact verbs are cheaper and sufficient for now.
* Which new ladder reactions are fun rather than noisy? Decide from playtests, not from the matrix.
