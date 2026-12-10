# Creative & Game Design Specification
**Provisional Game Title:** **`Brimstroke`** *(working repo: `/storage/projects/spellpaint`; see Section 8)*  
**Aesthetic Anchor:** **Occult Noir *Noita*** *(see full Art, Audio & UI-Walking QA spec in [ui-and-audio-spec.md](./ui-and-audio-spec.md))*  
**Owner:** Creative Lead & Game Designer (Neon)  
**Target Stack:** Browser-first Rust / Bevy / WASM deterministic falling-sand simulation + LLM-playable QA harness  
**Status:** v1.1 Provisional Lock (Full Creative Autonomy — Ready for Playable Prototype Build)

---

## 0. Vision & Creative Pillars

### Elevator Pitch
> **Occult Noir *Noita* meets *Worms* & *Arcanists*' turn-based PvP comedy — in a free browser sandbox where rival occultists paint rain-slicked battlegrounds, paint their own shadowy wizards, and snap together chaotic modular wands.**

In most artillery games, terrain is static wallpaper you punch circles out of. Here, **the world is an active, hostile occult alchemy engine.** Bathing *Noita*'s merciless every-pixel physics in rain-lashed, gaslamp-lit 1930s occult noir, every pixel you paint in the editor or spray mid-battle has mass, state, conductivity, flammability, and chemical reactions. You don't just shoot a rival — you melt the ice bridge beneath them into a conductive puddle, splash oil through the crack in their cathedral ceiling, zap the copper girder they're hugging, or curse them into a grumpy swamp toad and punt them into a vat of virulent acid.

### The Five Core Pillars
1. **Every Pixel Is a Weapon (and a Trap):** No decorative terrain. Wood burns and collapses into falling embers; copper chains lightning; acid chews through bunkers and vents explosive toxic gas; water quenches lava into emergency stone bridges.
2. **Tactical Intent, Chaotic Consequence:** Movement, hovering, and aiming are crisp, deterministic, and skill-rewarding — *until* your spell hits the canvas, where cascading physics reactions turn smart plays (and tragic miscalculations) into unforgettable stories.
3. **30-Second Mastery, 300-Hour Alchemy:** Jump in immediately with 6 iconic pre-built Spellbooks that feel great on Turn 1, then dive into the **Spellforge** to snap together Noita-style modular wands and invent broken-feeling (yet mathematically bounded) elemental contraptions.
4. **Snappy Turns, Big Spectacle:** Tight 20-second turns, a heart-pounding 3-second **Retreat Window** while your own blast erupts behind you, and a capped **Chaos Resolution** phase so giant chain reactions shine without stalling match pacing.
5. **Paint Your Arena, Wear Your Drip:** Zero-friction browser pixel painting with automatic indie-pixel-art shading, shareable map/skin/spellbook codes, and strict readability guardrails so player-made wizards stay crisp at tiny pixel scale.

---

## 1. Core Fun Loop & Turn Dynamics

### 1.1 Match Modes & Scale
| Mode | Players | Wizards / Side | Base HP | Target Match Length | Notes |
| :--- | :---: | :---: | :---: | :---: | :--- |
| **Quick Duel (1v1)** | 2 | 1 | 120 HP | 3–5 min | Fastest jump-in mode; great for 1v1 ranked/rematch & LLM QA duels. |
| **Squad Skirmish (1v1 / 2v2)** | 2–4 | 2 per team (4 total) | 100 HP | 6–9 min | Classic *Worms* alternating squad turns; combos across teammates shine. |
| **Arcane Party (FFA)** | 3–6 | 1 per player | 100 HP | 5–8 min | Peak browser party chaos; shifting alliances and accidental multi-kills. |
| **Alchemy Lab (Sandbox)** | 1–2 | 1+ (free spawn) | Infinite / Toggle | Unlimited | Live testbed for painting maps, testing custom wands, and triggering reactions. |

### 1.2 Spatial Scale & Wizard Physics
- **Canonical Arena Resolution:** **`512 × 288`** simulation pixels (16:9, 147,456 cells — chunky, iconic pixel readability and blazing fast at 60Hz in WASM). Optional **Large Arena (`640 × 360`)** for 4–6 wizard FFA if sim budget permits.
- **Wizard Dimensions:**
  - **Cosmetic Canvas:** `16 × 20` px (allows tall wizard hats, flowing robes, and held staffs).
  - **Core Body Sprite:** `12 × 18` px.
  - **Deterministic Hitbox:** `8 × 14` px centered (so hats/capes never unfairly snag on pixel ledges or catch stray grazing shots).
- **Terrain Traversal & Feel:**
  - **Auto-Step:** Wizards automatically climb 1–3 px vertical pixel bumps while walking so cratered, jagged terrain feels smooth instead of snagging on single stray pixels.
  - **Arcane Hover Boots (Noita-style Jetpack):** Holding `W` / `Up` / `Space` engages upward hover-thrust using a **100-unit per-turn Hover Gauge** (refreshes every turn). Hovering leaves tiny cosmetic arcane sparks, lets players flutter across acid pools, scale ledges, and dodge down shafts, while the per-turn fuel cap prevents stalling.
  - **Knockback & Tumbling:** Explosions, Lightning, Gusts, and Bouncy Shrooms apply deterministic velocity impulses. Airborne/knocked-back wizards tumble visually, bounce off `BouncyShroom`, and take minor **Impact / Fall Damage** only on extreme drops (`> 70 px` vertical fall or high-velocity wall slam: `8–20 HP`). Falling out the bottom abyss is an instant **Ring-Out KO**.

### 1.3 The 5-Phase Deterministic Turn Loop
```mermaid
flowchart LR
    A["1. TURN_INTRO<br/>(1.0s / 60 ticks)"] --> B["2. ACTION_PHASE<br/>(20s default)"]
    B -->|"Primary Wand Cast<br/>or Timer Expires"| C["3. RETREAT_PHASE<br/>(3.0s — live sim!)"]
    C --> D["4. CHAOS_RESOLUTION<br/>(1.5s min / 8.0s cap)"]
    D --> E["5. TURN_RESOLVE<br/>(1.0s + Sudden Death)"]
    E -->|"Next Wizard"| A
```

1. **`TURN_INTRO` (1.0s / 60 ticks; runs live at 60 Hz — unthrottled in headless/LLM mode):**
   - Camera smoothly frames the active wizard.
   - **Wind Shift:** Wind updates subtly (`-1.0` to `+1.0`, shifting smoothly by up to `±0.25` per round so players can read and adapt to gusts). Wind affects **lobbed projectiles, falling powders (Snow/Ash), and drifting Gases (Smoke/Toxic Gas)**.
   - **Start-of-Turn Economy & Status:** Active wizard regenerates **`+25 Mana`** (up to `100`), ticks down Wand Cooldowns by `1`, refills **Hover Gauge to `100`**, and takes any start-of-turn status ticks (`Burning`, `Corroding`, `Choking`).
2. **`ACTION_PHASE` (Default 20s; lobby options: 15s / 20s / 30s / Unlimited):**
   - Active wizard moves freely (Walk + Hover Boots) and aims with mouse/vector.
   - **Action Budget per Turn:**
     - Free movement within Hover Gauge.
     - Up to **1 `Swift` Utility cast** (does *not* end the turn; costs Mana & triggers its own cooldown — e.g., *Blink Step*, *Painter's Bridge*, *Cleanse Splash*).
     - **1 Primary Wand cast** (selecting Wand `1`–`4`, aiming, and releasing). Firing a Primary Wand immediately ends `ACTION_PHASE` and starts `RETREAT_PHASE`.
   - If the timer expires without firing, the wizard skips directly to `TURN_RESOLVE` (no penalty beyond lost offense, plus `+10` consolation Mana so passive turns still build pressure).
3. **`RETREAT_PHASE` (Default 3.0s; configurable 2s–5s):**
   - **The signature *Worms* × *Noita* adrenaline window!**
   - The fired spell is **immediately live** in the pixel world — bombs arc, flasks shatter, oil spreads, and triggers detonate in real time while the caster scrambles.
   - The active wizard receives **Panic Sprint (`+25%` walk speed)** and an emergency **`+30` Hover Fuel burst** (even if they drained their gauge during `ACTION_PHASE`!) so they always have a fighting chance to dive behind a lip, hop off a burning plank, or flee their own sawblade.
4. **`CHAOS_RESOLUTION` (Dynamic: `1.5s` min, `8.0s` hard cap):**
   - Wizard input locks; the camera switches to **Action Director** framing.
   - The simulation ticks at full rate until **Quiescence** is reached:
     - All active projectiles & trigger chains have finished.
     - All explosions/shockwaves have finished.
     - All living wizards are grounded and below rest velocity (`|v| < threshold`).
   - **Anti-Stall Rule:** Slow ambient environmental processes (fire chewing across a distant wooden bridge, a puddle of acid slowly draining, smoke drifting upward) do **not** keep `CHAOS_RESOLUTION` open — they keep simmering organically across future turns! And the `8.0s` hard cap guarantees turns never hang even during a massive gunpowder chain reaction.
5. **`TURN_RESOLVE` (1.0s):**
   - Cumulative turn damage banners pop per wizard (e.g., `-42 BLAST + BURN!`, `ALCHEMICAL COMBO!`).
   - Wizards at `≤ 0 HP` trigger their **Death Spectacle** (elemental poof + their custom painted **Tombstone** drops as a physical pixel object onto the terrain!).
   - If **Sudden Death** is active, the round's environmental escalation step triggers here.
   - Win/Draw check runs; turn passes in round-robin order.

### 1.4 Sudden Death & Environmental Escalation
Matches **never** stall into defensive stalemates. At **Round 8** (configurable: 6 / 8 / 10 / Off), a 1-round warning rumble plays, then one of **4 Sudden Death Calamities** escalates every turn end:

| Calamity | Behavior | Tactical Shift |
| :--- | :--- | :--- |
| **1. Rising Lava Tide** *(Default)* | Bottom hazard plane rises **14 px** per round of real simulated `Lava` (or `Acid` on Ice/Metal maps). Boils water into steam, ignites lower wood, melts ice. | Forces vertical climbs; water-on-lava stone building becomes clutch! |
| **2. Alchemical Storm** | Each round drops a dramatic weather band across the sky: alternating **Acid Rain**, **Oil Downpour + Lightning Strikes**, and **Falling Ember Meteors**. | Shatters roof campers and turns open ground into a shifting chemical minefield. |
| **3. Ceiling Collapse** | Chunks of `Sand`/`Gravel`, loose `Gunpowder` kegs, and glowing `Embers` periodically shear off the top border. | Punishes deep hideouts and adds sudden explosive loot to the arena. |
| **4. Arcane Meltdown** | All spell damage `+50%`, knockback `+40%`, Mana costs halved, and Overcast wobble doubled! | Pure hyper-lethal finale where every turn is a highlight reel. |

---

## 2. Dangerous Pixel Sandbox (Materials, Reactions & Stains)

### 2.1 Core Material Roster (27 Active Materials + Air = 28 IDs)
Engineered to fit cleanly inside a `u8` (5 bits, `0..=27`) with **zero filler**: every material has an unmistakable silhouette/color and at least two emergent PvP interactions.

#### A. Solids (Static Structural Terrain)
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `0` | **Air** | Transparent (shows parallax cavern) | Empty space; conducts wind and projectile flight. |
| `1` | **Bedrock** | Deep violet-obsidian veined rock | Indestructible map anchors/borders (immune to acid, fire, and standard blasts). |
| `2` | **Stone** | Slate grey dungeon rock | High blast resistance; blocks fire; eroded slowly by `Acid`. |
| `3` | **Dirt** | Warm earthy brown | Easily blasted or drilled; breaks into falling `Sand` at blast rims. |
| `4` | **Wood** | Warm amber timber planks | Load-bearing bridges/towers; **flammable** → burns into falling `Ember` + `Smoke` + `Ash`, collapsing footing! |
| `5` | **Metal** | Riveted copper-steel sheen | Blast-resistant; **instant electrical conductor** (chains `Electricity` across entire connected structures); rapidly corroded by `Acid` → vents `ToxicGas`! |
| `6` | **Ice** | Translucent pale cyan | **Low-friction slippery footing**; melts into `Water` near `Fire`/`Lava`/blasts (dousing flames OR flooding rooms for shock combos!). |
| `7` | **Crystal** | Iridescent magenta-white facets | Fragile; **reflects Beam/Laser bolts at mirror angles** for trickshots; shatters from shockwaves into short-range damaging splinters! |
| `8` | **BouncyShroom** | Vibrant neon-teal/magenta fungus | **High restitution bounce pad** for both wizards and projectiles! Ignites under sustained heat. |

#### B. Powders (Falling Granular Physics — pile up, pour through holes, bury hazards)
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `9` | **Sand** | Warm golden-tan grains | Pours through blasted holes, smothers small fires, melts into `Crystal` if superheated by `Lava`! |
| `10` | **Gunpowder** | Speckled charcoal black | Falls like sand; **instant violent chain detonation** on contact with `Fire`, `Ember`, `Lava`, or `Electricity`. |
| `11` | **Ember** | Glowing orange-red cinders | Shed by burning `Wood` & blasts; falls downward igniting flammables below, cools into `Ash`. |
| `12` | **Snow** | Bright soft white | Piles gently (drifts slightly in wind); slows walk speed slightly; melts into `Water` on heat. |
| `13` | **Brimstone** | Vivid sulfur yellow | Ignites into fierce, sticky flames AND emits rising **`ToxicGas`**; hisses violently on `Water` contact! |
| `14` | **Ash** | Pale cool grey | Inert burned byproduct; lightly smothers oil flames and dusts crater floors. |

#### C. Liquids (Flowing, Density-Stratified, Wizard-Staining Fluids)
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `15` | **Water** | Shimmering clear blue | Density `1.0`. Extinguishes `Fire`, washes off `Acid`/`Oil`/`Slime`, freezes to `Ice`, boils to `Steam` on `Lava` (forming `Stone` crust!), **conducts `Electricity`** across entire pools! |
| `16` | **Oil** | Iridescent slick obsidian-purple | Density `0.8` (**floats on `Water`!**). Stains wizards `Oiled`; ignites into roaring sustained `Fire` (non-dousable, burning down to the waterline) and vents `Smoke`! *(Unignited `Oil` indirectly heated into `OilVapor` is reserved for Phase 2.)* |
| `17` | **Acid** | Bubbling neon-lime green | Density `1.2`. **Corrodes downward** through `Stone`, `Dirt`, `Wood`, `Metal`, `Ice` (bounded corrosion budget of ~3–4 solid cells per acid cell so small drops can't drill infinitely to void, while pools devour whole floors!). |
| `18` | **Lava** | Viscous glowing molten orange | Density `2.0`. Slow-flowing magma; ignites flammables, melts `Ice`/`Snow`, quenches into **`Stone` + `Steam`** on `Water` contact, deals heavy burn damage. |
| `19` | **Slime** | Thick glowing chartreuse-violet goo | Density `1.4`. Clings sluggishly; heavily slows wizards & halves Hover lift. **Alchemical Combo:** Touching `ArcaneFlux` or `Electricity` triggers a **violet shockwave blast!** |
| `20` | **ArcaneFlux** | Shimmering cyan-magenta liquid | Density `0.9`. Inspired by *Noita*'s Teleportatium: dipping/splashing **warps a wizard `45–85 px`** in a safe-checked arc (escaping traps OR warping into chaos!) and restores `+15 Mana`. Ignites into volatile sparks. |
| `21` | **HexOoze** | Bubbling hot-pink witch-brew elixir | Density `1.1`. Inspired by *Noita*'s Polymorphine: splashing a wizard transforms them into a **1-Turn Cursed Toad** *(see Section 2.3 — dark-comedy occult noir, balanced for competitive PvP!)*. |

#### D. Gases (Rising / Drifting Atmospheres — strongly pushed by Wind!)
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `22` | **Smoke** | Dark charcoal rising plumes | Emitted by `Fire`/`Wood`/burning `Oil`. Rises and pools against ceilings; inflicts `Choking` if dense; dissipates after lifetime. |
| `23` | **Steam** | Crisp white rising vapor | Emitted by `Water` + `Lava`/`Fire`. Rises quickly and **condenses back into falling `Water` droplets** upon touching cool ceilings or `Ice`! |
| `24` | **ToxicGas** | Sickly emerald drifting mist | Emitted by `Acid` + `Metal`, burning `Brimstone`, or Miasma spells. Hovers mid-air & drifts with **Wind**; deals poison ticks AND **flashes in a violent fuel-air explosion** if touched by `Fire` or `Electricity`! |
| `25` | **OilVapor** | Faint amber heat-shimmer mist | *(Phase 2)* Rises off indirectly heated (unignited) `Oil` or dedicated delivery — not emitted directly by open oil flames. Highly volatile: ignites instantaneously in a sweeping chain blast! |

#### E. Energy / Transient States
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `26` | **Fire** | Dancing yellow-orange-red licks | Short-lived upward-climbing flame cells; ignites `Wood`, `Oil`, `Gunpowder`, `Brimstone`, `ToxicGas`, `OilVapor`; extinguished by `Water`/`Snow`. |
| `27` | **Electricity** | Blinding cyan-white jagged arcs | High-speed transient pulse propagating through `Metal`, `Water`, and `Wet` wizards; triggers Shock damage + knockback, detonates `Gunpowder`/`Slime`/`ToxicGas`. |

### 2.2 The Chemical Reaction Matrix (Key Emergent Combos)
| Reagent A | + Reagent B | Deterministic Outcome | Iconic PvP Moment |
| :--- | :--- | :--- | :--- |
| `Oil` | `Water` | `Oil` floats cleanly on top of `Water` | **"Napalm Pond":** Coat a water basin in oil, then flick 1 spark to light the surface ablaze. |
| `Water` / `Metal` | `Electricity` | Instant flood-fill shock propagation (capped radius `90 px`) | **"The Conductive Bath":** Melt an enemy's ice ledge into water, then zap the puddle. |
| `Acid` | `Stone`/`Wood`/`Dirt` | Consumes solid cell (`-1` acid budget); emits brief fizz sparks | **"Floor-Eater":** Drop acid on a bunker roof to drop a camper straight into the abyss. |
| `Acid` | `Metal` | Rapidly consumes `Metal` (`-1` budget) + spawns `ToxicGas` | **"Gas Chamber":** Melt steel catwalks while flooding the room below with explosive gas. |
| `ToxicGas` / `OilVapor` | `Fire` / `Electricity` | **Fuel-Air Flash Detonation** (medium impulse + flash burn across connected cloud!) | **"Bunker Buster":** Fill a tunnel with gas on Turn 1, toss a single spark on Turn 2. |
| `Lava` | `Water` | Hardens into **`Stone`** + bursts of rising **`Steam`** | **"Obsidian Bridge":** Hose down rising Sudden-Death lava to build emergency terrain! |
| `Wood` | `Fire` / `Lava` | Ignites slowly → spawns `Fire`, `Smoke`, falling `Ember`, then `Ash` | **"The Chimney":** Burn a bridge from underneath; smoke chokes while embers ignite traps below. |
| `Slime` | `ArcaneFlux` / `Electricity` | **Violet Alchemical Detonation** (high knockback + crater!) | **"Sticky Bomb":** Slow a rival in Slime so they can't retreat, then splash Flux to launch them. |
| `Ice` / `Snow` | `Fire` / `Lava` | Melts rapidly into **`Water`** (which then douses weak fire!) | **"Flash Flood":** Collapse an ice dam to drown a Pyromancer's inferno—then electrocute them! |
| `Sand` | `Lava` | Superheats slowly into **`Crystal`** | **"Glassblower":** Forge reflective crystal surfaces mid-battle. |
| `Gunpowder` | `Fire` / `Ember` / `Electricity` | **Chain Explosion** (high impulse, crater carve, flying sparks!) | **"The Fuse":** Paint a thin gunpowder line across the map and ignite it from safety. |

### 2.3 Wizard Stains & Status Effects (Noita Depth, PvP Clarity)
Wizards physically absorb stains (`0–100%` gauge) from touching liquids/gases/fire. Only the **single dominant stain icon** displays next to the wizard's HP bar (plus subtle pixel tint/drips) so match state is readable in a split second:

| Status / Stain | Trigger | Effect | Counterplay / Synergy |
| :--- | :--- | :--- | :--- |
| **Wet** | `Water` / melted `Ice` | Extinguishes `Burning`; `-50%` fire damage. **Vulnerability:** `2×` Electricity damage + extra shock knockback! | Use to wash off `Acid`/`Oil`, but watch out for Stormcallers! |
| **Oiled** | `Oil` | `+15%` slide/momentum. **Vulnerability:** Any `Fire`/`Spark` ignites into **Inferno** (`2×` burn dmg & immediate `+12` burst!). | Wash off with `Water` before someone flicks a spark. |
| **Burning** | `Fire`, `Lava`, `Ember` | `10 HP` damage at turn start (lasts 2 turns); sheds tiny sparks that ignite `Oil`/`Gunpowder` you walk over! | Dive into `Water`, cast `Cleanse Splash`, or melt `Ice`. |
| **Corroding** | `Acid` | `4 HP/sec` while immersed + `8 HP` residual DoT at turn start if coated. | Immediately wash off with `Water` or blink clear. |
| **Slimed** | `Slime` | `-45%` walk speed & `-50%` Hover efficiency! **Vulnerability:** Explodes if hit by `ArcaneFlux` or `Electricity`. | Wash off with `Water` or use `Blink Step`. |
| **Choking** | Dense `Smoke` / `ToxicGas` | Breath meter drains in 2.5s; deals `6 HP/sec` while trapped in cloud (`ToxicGas` also applies brief mild aim jitter). | Blow clear with `Gust Wave` or climb out of gas pockets. |
| **Chilled** | `Cryo` spells / prolonged `Ice` | `-25%` move speed for 1 turn; takes `+25%` brittle shatter damage from blunt/explosive impacts. | Warm up near fire or take cover. |
| **Shocked** | `Electricity` | Instant burst + directional jolt knockback; disrupts hovering briefly (`0.5s`). | Stay off conductive `Metal` and dry out! |
| **Polymorphed** | `HexOoze` | **1-Turn Cursed Toad!** Transforms into a `10×10` grumpy ink-black occult swamp toad with glowing sulfur eyes (`+25%` incoming knockback, bouncy hops, tiny croak-bump, cannot cast Wands this turn). Retains real HP; breaks early if hit for `≥ 10 HP` (`+8` bonus pop damage); grants 2-turn polymorph immunity afterward! | Hop furiously behind cover — dark occult comedy, never an unfair 1-shot or permastun! |

---

## 3. Modular Spellcrafting, Economy & Iconic Spellbooks

### 3.1 Loadout Architecture
Every wizard brings a **Spellbook** into battle:
- **4 Primary Wands** (Hotkeys `1`–`4`) — each built from **1 to 5 snapped Modules** following the strict left-to-right grammar `Cast := Modifier* Delivery (Trigger Cast)?`.
- **1 Swift Utility Spell** (Hotkey `Q`) — usable *once per turn without ending your turn* (costs Mana + 2–3 turn cooldown).

New players click **1 of 6 Iconic Pre-Built Spellbooks** and play instantly. Tinkerers open the **Spellforge** to customize any Wand, test-fire it live into a mini sandbox preview box right inside the editor, and export/import Spellbooks via compact share codes!

### 3.2 Anti-Nuke-Spam Guardrails (Why Players Build Combos, Not 1-Button Delete Wands)
1. **Arcane Complexity Budget:**
   - Each Wand has **`1–5` module slots** and a hard cap of **`10` Complexity Points**.
   - A full 4-Wand Spellbook has a total cap of **`28` Complexity Points** (average `7` pts/wand — so if you build one glorious `10`-pt monster combo wand, your other wands must be lean, clever `5–6`-pt setups!).
2. **Dual Economy: Mana + Per-Wand Cooldown:**
   - **Mana Pool:** Start at `100` Mana (cap `100`), regenerate **`+25` Mana** at the start of every turn.
   - A Wand's **Mana Cost** = sum of its module Mana costs (`5` to `85` Mana).
   - A Wand's **Cooldown** scales cleanly with its Complexity Points:
     - `1–4` pts → **0 turns** (spammable bread-and-butter!)
     - `5–7` pts → **1 turn** cooldown (every other turn)
     - `8–10` pts → **2–3 turns** cooldown (big signature finisher!)
3. **Overcast / Arcane Backfire (High-Risk Clutch Mechanic):**
   - Short on Mana by up to `20` points? You *may* force-cast anyway (**Overcast**) — your Mana drops to `0`, you suffer **`10` self-damage + `Burning`**, and your shot suffers a **`±15°` chaotic aim wobble**! Pure party-game legend material.
4. **Direct-Hit Soft Cap vs. Uncapped Physics Chaos:**
   - Individual direct projectile damage is tuned so **no single Wand deletes a 100 HP wizard with raw impact numbers alone** (soft ceiling `~40–45 HP` direct damage per cast; multi-cast modifiers scale per-projectile direct damage down).
   - **Environmental chain reactions have NO damage cap.** Blast a rival for 20 HP through a burning wooden roof into an oil-soaked gunpowder cellar for 95 total damage? Legal, lethal, and celebrated with an on-screen **`ALCHEMICAL MASTERPIECE!`** callout!
5. **Deterministic Trigger Recursion Cap:**
   - Max **2 Trigger links** per Wand (`Modifier* Delivery → Trigger → Modifier* Delivery → Trigger → Modifier* Delivery` max) so browser frame budgets stay rock-solid and players can read every combo cleanly.

### 3.3 Modular Spell Catalogue (Snap-Together Building Blocks)

#### A. Delivery Modules (Core Payload — every Cast requires 1 Delivery)
| Module | Pts | Mana | Direct Dmg | Behavior & Physics Role |
| :--- | :-: | :-: | :-: | :--- |
| **Spark Bolt** | 1 | 10 | 12 | Fast, low-gravity arcane bolt; crisp aim; ignites flammables & gases; reflects off `Crystal`! |
| **Canister (Inert Shell)** | 1 | 5 | 0 | Cheap lobbed brass-and-glass carrier shell (gravity + wind); deals no direct damage on its own, built purely to carry `Bouncy`/`Timed Fuse`/`Airburst` Trigger payloads cleanly around corners! |
| **Lobbed Bomb** | 3 | 25 | 24 | Classic *Worms* physics arc (gravity + wind); carves `18 px` crater + strong knockback! |
| **Alchemical Flask `[Mat]`** | 2 | 15 | 6 | Fragile glass bottle filled with chosen material (`Water`, `Oil`, `Acid`, `Slime`, `ArcaneFlux`, `HexOoze`, `Gunpowder`, `Brimstone`). Shatters on impact releasing `90` live pixels! |
| **Material Brush `[Mat]`** *(Element Painter!)* | 2 | 18 | 4 | Sprays a `0.7s` steerable/aimed stream of `110` real pixels (`Wood`, `Ice`, `Crystal`, `Oil`, `Water`, `Gunpowder`, `Snow`, `ToxicGas`) — **paint bridges, fuses, shields, or traps live in combat!** |
| **Lightning Arc** | 3 | 30 | 20 | Instant crackling bolt (`140 px` reach) that **chains** through connected `Water`, `Metal`, and `Wet` wizards; high shock knockback! |
| **Ricochet Sawblade** | 2 | 20 | 22 | Bounces up to 3 times off `Stone`/`Metal`, chews straight through `Wood`/`Dirt`, **CAN HIT THE CASTER** after bounce 1 (classic *Noita* hazard!). |
| **Tunnel Drill** | 1 | 12 | 8 | Short-range piercing bore (`55 px`) that cleanly carves a walkable `14 px`-wide tunnel through `Stone`/`Dirt`/`Ice`/`Wood` with zero self-damage. |
| **Rune Mine** | 2 | 20 | 22 | Lobbed proximity mine that sticks to terrain and arms at end of turn; detonates when *any* wizard enters `22 px`! |

#### B. Trigger Links (The *Noita* Chain-Builder!)
| Module | Pts | Mana | Behavior |
| :--- | :-: | :-: | :--- |
| **On-Impact Trigger** | 2 | +10 | When the preceding Delivery hits terrain or a wizard, immediately casts the next Module outward from the impact point! *(e.g. `Alchemical Flask [Oil]` → `On-Impact` → `Spark Bolt` = Instant Molotov!)* |
| **Timed Fuse (`1.5s`)** | 1 | +5 | Holds detonation/payload for `1.5s` after launch (pairs amazingly with `Bouncy` + `Canister` for bank-shots around corners!). |
| **Airburst / Apex Trigger** | 2 | +10 | Fires the next Module downward in a fan when the projectile reaches its apex or max flight time (`1.2s`) — rains flasks, embers, or lightning from above! |

#### C. Modifiers (Attach *before* a Delivery Module to mutate it)
| Module | Pts | Mana | Effect |
| :--- | :-: | :-: | :--- |
| **Triple-Cast (Scatter)** | 3 | +20 | Fires 3 copies in a `18°` fan; direct damage per copy scaled to `50%`, pixel volume scaled to `60%` (area-denial monster, not a 3× nuke). |
| **Bouncy** | 1 | +5 | Grants `+3` high-restitution bounces off solid terrain before triggering. |
| **Heavy Mortar** | 2 | +15 | Steeper gravity arc, `+35%` crater radius & knockback impulse. |
| **Knockback Surge** | 2 | +10 | `-30%` direct damage, **`+85%` physics launch impulse** — built for Ring-Outs and Lava dunks! |
| **Material Trail `[Mat]`** *(Painter Mod)* | 2 | +12 | Projectile streams a live ribbon of `Oil`, `Fire`, `Gunpowder`, `Water`, or `Acid` across its entire flight arc! |
| **Cryo / Freeze** | 2 | +12 | Chills hit wizards (`Chilled`), freezes `Water` puddles along impact radius into `Ice`, and cools `Lava`! |
| **Digging Aura** | 2 | +12 | Projectile tunnels through soft `Dirt`, `Wood`, `Snow`, and `Sand` without detonating until it hits `Stone`/`Metal` or a wizard! |
| **Homing Drift** | 2 | +15 | Gently curves mid-flight toward the nearest wizard within `85 px` *(warning: "nearest" can be YOU if fired carelessly!)*. |

#### D. Swift Utility Spells (Dedicated `Q` Slot — Does Not End Turn!)
| Utility | Mana | Cooldown | Effect |
| :--- | :-: | :-: | :--- |
| **Blink Step** | 20 | 2 turns | Instant line-of-sight warp up to `75 px` (cannot clip into solid rock; fizzles with a comical *bonk* if blocked). |
| **Painter's Bridge** | 15 | 2 turns | Paints a crisp `38 × 5 px` plank of `Wood` (flammable!) or `Ice` (slippery!) at target angle ahead of the wizard. |
| **Vine Grapple** | 15 | 2 turns | Fires a grapple up to `105 px` onto ceilings/ledges, reeling you straight toward the anchor *(v1 straight reel-in; optional pendulum swing later)*. |
| **Gust Wave** | 10 | 1 turn | Cone air-blast (`70 px`) that shoves enemies back, clears `ToxicGas`/`Smoke`, fans `Fire`, and pushes liquid pools off ledges! |
| **Cleanse Splash** | 10 | 2 turns | Douses yourself in `30` pixels of `Water` (extinguishes `Burning`, washes off `Acid`/`Oil`/`Slime`, briefly makes you `Wet`). |

### 3.4 Six Iconic Pre-Built Spellbooks (Zero-Friction Jump-In)
*(Every wand below strictly satisfies `Cast := Modifier* Delivery (Trigger Cast)?`, `1..=5` slots, `≤ 10` pts/wand, `≤ 28` pts/book, and `≤ 2` triggers.)*

| Spellbook | Archetype & Skill | 4 Wands (with Complexity / Mana) | Swift Utility | Signature Play |
| :--- | :--- | :--- | :--- | :--- |
| **1. Ignis** *(Pyromancer)* *(19/28 pt)* | Explosive Crowd-Pleaser (`Easy`) | **1. Ember Dart:** `Material Trail [Fire]` + `Spark Bolt` *(3pt/22m)*<br>**2. Oil Pitcher:** `Bouncy` + `Alchemical Flask [Oil]` *(3pt/20m)*<br>**3. Brimstone Mortar:** `Heavy Mortar` + `Lobbed Bomb` → `On-Impact` → `Flask [Brimstone]` *(9pt/65m)*<br>**4. Napalm Brush:** `Material Brush [Oil]` → `Timed Fuse` → `Spark Bolt` *(4pt/33m)* | **Gust Wave** | Bank an Oil Pitcher into a cave, then fan flames across it with Gust Wave! |
| **2. Volta** *(Stormcaller)* *(23/28 pt)* | Precision & Shock AoE (`Medium`) | **1. Rainmaker:** `Triple-Cast` + `Alchemical Flask [Water]` *(5pt/35m)*<br>**2. Chain Bolt:** `Knockback Surge` + `Lightning Arc` *(5pt/40m)*<br>**3. Frost Prism:** `Cryo` + `Spark Bolt` *(3pt/22m)*<br>**4. Thunderhead:** `Spark Bolt` → `Airburst` → `Flask [Water]` → `On-Impact` → `Lightning Arc` *(10pt/75m)* | **Blink Step** | Arc Thunderhead over cover to rain Water at apex and instantly shock the puddle on impact! |
| **3. Vial** *(Mad Alchemist)* *(15/28 pt)* | Terrain Melter & Gas Traps (`Medium`) | **1. Floor-Eater:** `Alchemical Flask [Acid]` *(2pt/15m)*<br>**2. Miasma Canister:** `Bouncy` + `Canister` → `Timed Fuse` → `Material Brush [ToxicGas]` *(5pt/33m)*<br>**3. Volatile Gel:** `Flask [Slime]` → `On-Impact` → `Flask [ArcaneFlux]` *(6pt/40m)*<br>**4. Pilot Light:** `Bouncy` + `Spark Bolt` *(2pt/15m)* | **Cleanse Splash** | Bank a Miasma Canister into a bunker to flood it with Toxic Gas, then bounce a Pilot Light inside! |
| **4. Terra** *(Geomancer)* *(18/28 pt)* | Combat Painter & Yeeter (`Medium`) | **1. Mole Bore:** `Tunnel Drill` *(1pt/12m)*<br>**2. Yeet Boulder:** `Heavy Mortar` + `Knockback Surge` + `Lobbed Bomb` *(7pt/50m)*<br>**3. Fuse Painter:** `Material Brush [Gunpowder]` *(2pt/18m)*<br>**4. Bunker Crusher:** `Digging Aura` + `Lobbed Bomb` → `On-Impact` → `Spark Bolt` *(8pt/57m)* | **Painter's Bridge** | Paint a Gunpowder fuse along a wooden span, tunnel underneath, and detonate! |
| **5. Jinx** *(Chaos Trickster)* *(18/28 pt)* | High-Comedy *Noita* Gremlin (`Hard`) | **1. Boomerang Saw:** `Bouncy` + `Ricochet Sawblade` *(3pt/25m)*<br>**2. Toad Hex:** `Alchemical Flask [HexOoze]` *(2pt/15m)*<br>**3. Warp Rain:** `Triple-Cast` + `Alchemical Flask [ArcaneFlux]` *(5pt/35m)*<br>**4. Spring Trap:** `Knockback Surge` + `Rune Mine` → `On-Impact` → `Flask [Slime]` *(8pt/55m)* | **Vine Grapple** | Curse a rival into a Cursed Toad, then Yeet them straight onto a Spring Trap! |
| **6. Glacier** *(Cryo-Sniper)* *(18/28 pt)* | Trickshots & Control (`Hard`) | **1. Mirror Beam:** `Bouncy` + `Spark Bolt` *(2pt/15m)*<br>**2. Prism Wall:** `Material Brush [Crystal]` *(2pt/18m)*<br>**3. Flash Freeze:** `Cryo` + `Triple-Cast` + `Material Brush [Snow]` *(7pt/50m)*<br>**4. Shatter Lance:** `Homing Drift` + `Cryo` + `Lobbed Bomb` *(7pt/52m)* | **Blink Step** | Paint an angled `Crystal` mirror overhead, then bank a Mirror Beam around cover! |

---

## 4. Painted Levels, Characters & Cosmetics (Pixel-Art UGC)

### 4.1 The World Canvas (Level Painter UX)
Making a level should feel as joyful as playing *Powder Toy* or *Mario Maker* — playable in 60 seconds, deeply expressive for pixel artists:

- **Tool Strip:**
  - **Pencil (`1 px`)**, **Round / Square Brush (`3–32 px`)**, **Straight Line / Plank** (snaps clean bridges!), **Flood Fill**, **Scatter / Dither Spray** (paints organic stone veins, snowdrifts, and mossy soil!).
  - **Mirror-X Symmetry Toggle:** Paint one side of an arena and instantly generate a tournament-fair mirrored duel map!
  - **Prefab Hazard Stamps:** Drop ready-made physical props built out of real pixels — *Gunpowder Keg* (wood casing + gunpowder core), *Hanging Oil Lantern* (metal chain + crystal + oil + fire), *Acid Vat* (crystal flask filled with acid), *Crystal Chandelier*, *Bouncy Shroom Cluster*.
  - **Live "Test Physics" Button (`Space`):** Unpauses the falling-sand engine right inside the editor so you can watch water fill pools, verify bridges hold, or blow up your own map with a test wand — then hit **`Reset Blueprint`** to snap right back to your clean authored canvas!
- **Secret Sauce — Automatic Pixel-Art Polish Layer:**
  - Authors paint raw physical **Material IDs** (`Stone`, `Wood`, `Dirt`, `Metal`).
  - At render time, the client applies a lightweight **deterministic edge-highlight, inner shadow, and procedural grain shader/autotile pass**! A 30-second doodle of a stone cavern and wooden bridge instantly looks like handcrafted indie pixel art with crisp bevels and cozy texture, while remaining 100% faithful to the underlying physical pixel grid.

### 4.2 Map Validation & Spawn Rules (Guaranteed Playable UGC)
Before a custom map can be saved/shared for PvP matches, an instant client-side validator checks:
1. **Spawn Markers:** `2` to `6` placed Spawn Pedestals. Each spawn must have an unobstructed **`16 × 22 px` clearance box** above at least `8 px` of solid footing (not `Lava`, `Acid`, `Fire`, or `Gunpowder` at Frame 0).
2. **Playable Density:** Solid + Powder coverage between **`12%` and `72%`** of arena area (prevents empty voids or solid claustrophobic bricks).
3. **Map Metadata:** Title, Author Tag, Background Theme (*Drowned Apothecary*, *Copper Foundry*, *Obsidian Reliquary*, *Gallows Bridges*, *Frozen Caldera*, *Gaslamp Spires*), Gravity Preset (`Normal 1.0×`, `Low-G 0.65×`, `Heavy 1.35×`), Wind Profile (`Calm`, `Gusty`, `Gale`), and Default Sudden Death mode.

### 4.3 Launch Arena Pool (6 Occult Noir Starter Maps)
1. ***The Drowned Apothecary*** — Rain-lashed stone-and-timber lab shelves suspended over twin basins of `Oil` and `Water`, lined with breakable `Crystal` flasks of `Acid` and `HexOoze`.
2. ***Copper Foundry*** — Gaslamp-lit conductive `Metal` catwalks, overhead `Water` cooling tanks, and suspended `Gunpowder` hoppers.
3. ***Obsidian Reliquary*** — Sweeping reflective `Crystal` cathedral arches above dark underground ponds — trickshot heaven for mirror beams and ice-melting floods.
4. ***Gallows Bridges*** — Classic *Worms* island spans linked by damp, flammable `Wood` bridges and bioluminescent `BouncyShroom` pads over rising hazards.
5. ***Frozen Caldera*** — A thick `Ice` crust sealing a glowing `Lava` reservoir directly underneath — every blast threatens to turn the floor into a steamy death pit!
6. ***Gaslamp Spires*** — Narrow rain-slicked `Stone` clocktowers, `Snow` caps, howling `Wind`, and massive knockback / grapple comedy!

### 4.4 Pixel Wardrobe (Occult Noir Wizard Skins & Cosmetics)
Players customize their wizard using curated Occult Noir presets (*The Lamplighter*, *The Plague Alchemist*, *The Cinder Friar*, *The Wax-Seal Medium*) OR a **16 × 20 px Pixel Painter** with 4 modular slots:
1. **Hat / Headgear (`16 × 10` top region):** Silhouette is king at pixel scale! Presets include *Wide-Brim Detective Witch Hat*, *Porcelain Plague Beak*, *Tattered Cinder Hood*, *Brass Alchemist Monocle*, *Wax-Sealed Crown*, *Flaming Halo*, *Mushroom Cap*.
2. **Robe / Cloak (`12 × 12` core body):** Trench-cut occult cloaks + trim colors; engine automatically animates a subtle 2-frame walk shuffle and hover-boot coat flutter!
3. **Wand / Staff (`10 × 4` held sprite):** Rotates smoothly toward aim vector and emits a tiny tip glow tinted to the currently selected Wand's primary element (e.g., brass lantern rod, glass alembic staff, iron censer, chalk-sigil wand).
4. **Tombstone & Death Poof (`12 × 14` prop + 32-char epitaph):** When knocked out, your custom pixel gravestone (e.g., iron cemetery marker, spilled apothecary vial, charred skull, cracked obelisk) drops as a real falling object into the terrain, with a brief floating epitaph!

**Anti-Camouflage & Pixel Readability Guardrails:**
- Every wizard renders with a crisp **1px Team/Player Rim Outline** (toggleable thickness/colorblind palette) plus a subtle floating **Team Pip / Nameplate** so dark noir robes never blend unfairly into obsidian stone terrain.
- Custom Robe/Hat sprites must keep **≥ 40% opaque pixel fill** within the core `8 × 12` torso/head region and stay strictly inside the `16 × 20` bounds (no invisible wizards, no screen-filling troll sprites!).
- **Zero-Friction Sharing:** Maps, Wizard Skins, and Spellbooks serialize into compact compressed URL/Base64 share codes (and optional **PNG Cartridge exports** with embedded JSON/RLE payload — drag-and-drop a PNG right into the browser to import!).

---

## 5. Aesthetic Direction, UI Map, Audio & Game Feel

> **Full Canonical Spec:** See [ui-and-audio-spec.md](./ui-and-audio-spec.md) for exact hex palettes for all 28 materials, pixel auto-shading & 2D emissive bloom rules, procedural WebAudio synthesis recipes, and the complete screen-by-screen **Automated UI-Walking QA Map** with semantic `UiQaId` contracts!

### 5.1 Visual Identity: **"Occult Noir *Noita*"**
- **High-Contrast Chiaroscuro:** Backgrounds use deep, desaturated midnight-slate/rain-veiled gothic parallax (`10–22%` luminance) with diagonal noir rain (masked beneath solid roofs) so **every foreground physical pixel pops unmistakably**.
- **Automatic Occult Shading:** Players paint raw `MaterialId` pixels; the client adds deterministic 3-tone dither grain, `1px` top gaslamp rim highlights, `1px` ink under-shadows, inner tunnel occlusion, and wet sheen next to `Water`/`Oil`.
- **Emissive Lighting Pass:** Active alchemy (`Fire`, `Lava`, `Acid`, `Electricity`, `ArcaneFlux`, `HexOoze`, `Brimstone`) and spell projectiles act as flickering dynamic light sources casting soft additive bloom across dark stone!

### 5.2 HUD, Camera & Audio Summary
- **Perimeter Brass & Slate HUD:** Uncluttered aged-parchment / burnished-brass framing keeping `≥ 85%` viewport open for combat. Includes Top Turn Ribbon + animated Wind Vane + Round/Sudden Death countdown, Bottom 4-Wand Action Dock (`1–4`) + Swift Utility (`Q`) + Mana/Hover bars, `0.6s` wind-aware Aim Arc (turning crimson on Overcast), pulsing **`RETREAT! 3.0s`** bar, and explicit **Fly Relay (primary) vs. P2P fallback transport indicator**.
- **Action-Director Camera Framing:** Spring-follow + look-ahead in `ACTION_PHASE` (with right-click pan & scroll zoom), dual-subject zoom-out in `RETREAT_PHASE`, and smart projectile/chain-reaction/knockback tracking during `CHAOS_RESOLUTION`.
- **Occult Noir WebAudio Engine:** Zero-bloat procedural synthesizer + cellar convolution reverb (`< 200 KB` budget) with aggregated voice-capped material foley (hearth fire crackle, acid sizzle, Tesla-coil crack, apothecary glass shatter, grumpy Cursed Toad croak), tactile chalk/brass/wax-seal UI clicks, noir rain bed, and minimalist D-Dorian contrabass/Rhodes noir stings.
- **Impact Juice:** `25–45 ms` **hitstop**, directional trauma-based **screen shake**, pure-cosmetic sparks, chunky damage popups, and noir callout badges (`"SELF-OWN!"`, `"CONDUCTED!"`, `"FLOOR GONE!"`, `"TOAD DUNK!"`, `"ALCHEMICAL MASTERPIECE!"`).

---

## 6. LLM-Playable Design Harmony (Multi-Model QA & AI Bots)

Because the game will be played and stress-tested by LLMs (and fun AI bots!) via a deterministic headless/browser interface, every core creative rule is structured to be **100% intelligible without 60Hz twitch inputs**:

- **Structured Turn Decision Contract:**
  - During `ACTION_PHASE`, an LLM player receives:
    1. Rendered arena snapshot (optional image) + compact structured state summary (wizard positions, HP, Mana, active Stains, Wind, Round/Sudden Death status, Wand cooldowns & module chains, plus a downsampled coarse semantic material map / hazard summary around each wizard).
  2. Clean, discrete high-level turn command:
     - `move_plan`: optional short movement sequence (e.g., walk left/right + hover burst duration, or target nearby foothold).
     - `swift_utility`: optional (`use: bool`, `aim_angle`, `power`).
     - `primary_cast`: `wand_slot (1..4)`, `aim_angle_deg`, `power (0.1..1.0)`, `allow_overcast (bool)`.
     - `retreat_intent`: simple directional escape policy executed deterministically during the `3.0s` `RETREAT_PHASE` (`flee_away_from_shot`, `left`, `right`, `hover_left`, `hover_right`, `stay`).
- **Why This Makes LLM Playtesting Genuinely Awesome:** Models can actually read the battlefield ("Opponent is `Wet` on a `Wood` bridge above `Lava`; I'll use `Stormcaller` Wand 2 `Chain Bolt` at `38°` and retreat left!") and execute real tactical turns without struggling with continuous real-time WASD timing, while remaining 100% deterministic and replayable!

---

## 7. Phased Scope: MVP Vertical Slice vs. Full Vision

To keep engineering velocity high and ship a **hands-on playable browser prototype** fast:

### Phase 1 — Playable Browser Prototype (Vertical Slice + Full UI Walk)
- `512 × 288` deterministic pixel sim with **17 Phase-1 Materials** (`Air` + 13 core materials: `Bedrock`, `Stone`, `Dirt`, `Wood`, `Metal`, `Ice`, `Gunpowder`, `Water`, `Oil`, `Acid`, `Lava`, `Fire`, `Electricity` + 3 reaction byproducts: `Ember`, `Smoke`, `Steam`) rendered with Occult Noir auto-shading & basic emissive glow.
- Complete **5-Phase Turn Loop** (`TURN_INTRO` → `ACTION` → `RETREAT` → `CHAOS_RESOLUTION` → `TURN_RESOLVE`) + **Rising Lava Tide** Sudden Death.
- **2–4 Wizards**, Walk + Auto-Step + Hover Boots + Knockback + core Stains (`Wet`, `Oiled`, `Burning`, `Corroding`).
- **3 Pre-Built Spellbooks** (*Ignis*, *Volta*, *Vial*) using the real underlying modular Wand evaluator!
- **2 Starter Maps** (*The Drowned Apothecary*, *Gallows Bridges*) + Basic LLM Action Interface.
- **Complete UI Skeleton & QA Hooks** across all 6 screens defined in [ui-and-audio-spec.md](./ui-and-audio-spec.md) so Automated UI-Walking QA (Suites A–F) passes end-to-end on the prototype!

### Phase 2 — Full Alchemy, Full Editors & Rich Audio/Visual Polish
- Remaining materials (`Crystal`, `BouncyShroom`, `Sand`, `Snow`, `Brimstone`, `Ash`, `Slime`, `ArcaneFlux`, `HexOoze`, `ToxicGas`, `OilVapor`) + **1-Turn Cursed Toad** + all 4 Sudden Death modes.
- Full **6 Pre-Built Spellbooks** + interactive **Spellforge** custom Wand builder with live testbox & share codes.
- Full **World Canvas Level Painter** (brushes, symmetry, prefab stamps, validator, PNG carts) + **Pixel Wardrobe** (4 cosmetic slots + epitaphs).
- Full **Occult Noir WebAudio foley & generative score**, noir rain pass, Action-Director camera polish, and browser multiplayer lobbies (Fly Relay primary + WebRTC P2P fallback).

---

## 8. Game Title Candidates (Re-Evaluated for Occult Noir *Noita*)

| # | Title | Occult Noir Fit & Pitch | Strengths |
| :-: | :--- | :--- | :--- |
| **1** | **`Brimstroke`** *(Provisional Lock)* | *Brimstone + Brushstroke* | Unbeatable **Occult Noir *Noita*** resonance: evokes sulfur alchemy, dark ink brushwork, cursed grimoires, and pixel painting in two razor-sharp syllables! |
| **2** | **Hexbrush** | *Hex (occult curse) + Brush* | Punchy, arcade-clean 2-syllable alternative; immediately clear and memorable. |
| **3** | **Nocturne Ink** | *Noir midnight + living ink/paint* | Dripping with moody detective-occult style (slightly less overtly chaotic/explosive than `Brimstroke`). |
| **4** | **Wandspill** | *Wands + spilled potions/ink* | Best leans into *Noita* slapstick chemical disasters, slightly lighter tone than noir. |
| **5** | **Pixomancer** | *Pixel + Pyromancer/Occultist* | Strong genre clarity, leans slightly brighter/retro-arcade than occult noir. |
| **6** | **Spellpaint** *(Working Repo Name)* | *Literal & approachable* | Crystal clear, though far less evocative of the Occult Noir *Noita* mood. |

---

## 9. Provisional Creative Locks (Autonomous Prototype Defaults)

Per the Operator's full creative autonomy mandate, all four strategic forks are **provisionally locked** to keep prototype velocity unblocked (easily revisit-able after hands-on playtesting!):

1. **Provisional Title:** **`Brimstroke`** (Occult Noir *Noita* champion).
2. **Default Quick-Play Format:** **1v1 Single-Wizard Duel (`120 HP`, 3–5 min)** — fastest browser rematch loop and cleanest signal for LLM QA duels (with 2v2 Squads & 3–6p FFA supported in Lobby).
3. **Hex-Ooze Polymorph Flavor:** **1-Turn Cursed Toad** — grumpy ink-black occult swamp toad with glowing sulfur eyes; hits the exact *Noita* dark-comedy contrast while staying strictly fair in PvP.
4. **Mid-Combat Element Painting:** **Dedicated Spell Modules** (`Material Brush`, `Material Trail`, `Painter's Bridge`) alongside blasts — preserves meaningful Spellbook identity and tactical Mana tradeoffs rather than giving every wizard an identical universal brush.
