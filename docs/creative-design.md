# Creative & Game Design Specification
**Game title** — **Artificers**
**Aesthetic Anchor:** **Post-Civilization Runic Artifice & The Runic Simulator** *(see [world-direction.md](./handoff/world-direction.md) and [ui-and-audio-spec.md](./ui-and-audio-spec.md))*  
**Owner:** Creative Lead & Game Designer (Neon)  
**Target Stack:** Browser-first & Native Desktop Rust / Bevy / WASM deterministic falling-sand simulation + LLM-playable QA harness  
**Status:** v2.0 Aligned Lock (Artificers / Artificer / 5+2 Spellcraft / Pure Cooldowns / ACE Music V1 Flash)

---

## 0. Vision, Backstory & Creative Pillars

### Canonical Backstory
> *On a post-civilization planet, a group of travelers uncover an ancient world of lost magic. They discover the language of the ancients. They call themselves **Artificers**. Through this language of mysterious **Runes** they learn to construct spells for all manner of work. However, the fun sorts of work involve testing the limits of their power. And so, through a difficult construction of runes, they invent a **Simulator**. Any may enter, and try their masterful creations.*

### Elevator Pitch
> **Post-Civilization Runic Artifice meets *Noita*'s reactive falling-sand physics and *Worms* / *Arcanists*' chaotic PvP party sandbox — where Artificers paint weathered ruin battlegrounds, customize salvaged-bronze travelers and painted crafted items, and snap ancient Runes into 5+2 Spellbooks inside the Runic Simulator.**

In most artillery games, terrain is static wallpaper you punch circles out of. In **Artificers**, **the world is a volatile, every-pixel elemental sandbox.** Every pixel you paint in the editor or spray mid-battle has mass, state, conductivity, flammability, and chemical reactions. You don't just shoot a rival — you melt the ice bridge beneath them into a conductive puddle, splash oil through the crack in their ruin ceiling, zap the copper girder they're hugging, or hex them into a grumpy swamp toad and launch them into a vat of virulent acid.

### Core Design Principles (`AGENTS.md` Rules 11 & 12)
0. **Core Identity (Terrain Manipulation First):** *"Artificers is first and foremost a terrain-manipulation game, and its chain reactions emerge from that manipulation. Direct damage is secondary."* Every starter spellbook and core loop centers on sculpting, fortifying, digging, shattering, flooding, and painting the physical pixel canvas; chain reactions and KOs flow out of how Artificers reshape the world rather than trading raw projectile hit-scan numbers.
1. **Wildly OP, Chaotic Party-Game Balance — "Big & Overpowered" (Rule 12):** Tune for spectacle, big swings, absurd chain reactions, and hilarious outcomes over tight competitive symmetry. **Default to the BIG end of every dial** — blast radius, terrain destruction, knockback/yeet, particle volume, screen impact, chain-reaction spread, and Legendary/Ultimate power; **when unsure, go bigger.** Keep reduced-motion (`shake`) and `reduced_flash` accessibility toggles strictly respected, but make the default experience loud and punchy. A dramatic one-turn KO or a runaway chain reaction is a feature — not a bug to nerf — as long as matches stay fun and readable. Playtest and soak rubrics judge crashes, softlocks, readability, and fun, never punishing burst KOs or seat skew as competitive-balance bugs.
2. **The Living, Churning Map — Equal-Footed Creation, Destruction & Material Toughness:** The battlefield is in **constant flux**: players continuously add, reshape, fortify, and demolish terrain every turn, and chain reactions fall out naturally from that churning terrain rather than from scripted combos alone. **Creation and defense are first-class playstyles** on the same "big and overpowered" footing as destruction — players can paint new terrain mid-match, erect fortresses, walls, overhangs, bridges, traps, shields, and reinforced/hardened cover that genuinely hold out against demolishers. **Material durability tiers & distinct failure modes** reward clever construction and weapon choice: loose sand/soil crumbles at a touch, brittle rock/wood/ice shatters into falling rubble, burns, or melts, sturdy stone/metal absorbs sustained punishment, and bedrock/runestone anchors hold the line. Building is juiced as deeply as blowing things up.
3. **"Generated Volume Is a BIG Dial":** Every element-spawning and terrain-shaping spell must deposit generous, immediately readable pixel mass — thick blob trails instead of 1-pixel specks, torrential flasks (`220` cells), brushes (`260`–`420` cells), and deluges (`640` cells), generous bridges (`56×7` swift, `120×10` runic), domes (`r=38`), boulders (`r=24`), monoliths (`40×176`), and deep live-paint ink (`220` / `560 px`) — so every cast visibly transforms the arena and feeds emergent physics reactions within the deterministic perf budget.
4. **Features First, Intuitive & Optional Depth (Rule 11):** Build full features first, then simplify presentation without cutting depth. A new player picks up a starter 5+2 Spellbook and has a blast on Turn 1; a tinkerer can go deep into Runic Spellcraft, 16×16 painted Crafted Items, World Canvas arenas, Pixel Wardrobe, and custom rules. Lore is felt through palette, rune glyphs, framing, and music — never wordy lore dumps.

### The Five Core Pillars
1. **Every Pixel Is a Weapon (and a Trap):** No decorative terrain. Wood burns and collapses into falling embers; metal chains lightning (`120 px` conduct radius); acid chews through bunkers and vents explosive toxic gas; water quenches lava into emergency stone bridges.
2. **Tactical Intent, Chaotic Consequence:** Movement, hovering, and aiming are crisp, deterministic, and skill-rewarding — *until* your spell hits the canvas, where cascading physics reactions turn smart plays (and tragic backfires) into unforgettable stories.
3. **30-Second Mastery, 300-Hour Artifice:** Jump in immediately with iconic pre-built **5+2 Terrain-Churn Spellbooks** (`Ignis`, `Volta`, `Vial`, `Geoclast`) that reshape the arena on Turn 1, then open **Spellcraft** to snap together ancient **Runes** (stored internally as `Module` in RON/Rust) and forge custom **Crafted Items** with zero mana bookkeeping.
4. **Snappy Pacing, Big Spectacle:** Tight turns with a heart-pounding 3-second **Retreat Window**, **4 Lives + Pick-Anywhere Respawn** so one wild early KO fuels a comeback instead of ending the fun, plus **Live Trial** (real-time) and **Simultaneous (`WeGo`)** modes for larger lobbies.
5. **Paint Your Arena, Paint Your Gear, Share Anywhere:** Browser and desktop pixel painting with automatic indie-pixel-art shading, shareable `arb2.` / `ars2.` / `arl1.` codes, portable `.artificers` profiles, `.artreplay` match archives, and strict silhouette readability guardrails.

---

## 1. Core Fun Loop, Play Styles, Lives & Uncapped Scale

### 1.1 Match Formats, Play Styles & Uncapped Players
*(Contracts: [`docs/handoff/seats-and-keys-spec.md`](./handoff/seats-and-keys-spec.md), [`docs/handoff/live-and-wego-spec.md`](./handoff/live-and-wego-spec.md), [`docs/handoff/lives-spec.md`](./handoff/lives-spec.md))*

| Format | Seats | Artificers / Seat | Base HP | Default Lives | Notes |
| :--- | :---: | :---: | :---: | :---: | :--- |
| **Quick Duel (1v1)** | 2 | 1 | 120 HP | 4 (lobby: 1/2/4/6) | Fastest jump-in mode; instant rematch & LLM QA duels. |
| **Squad Skirmish** | 2+ | 2 per seat (in 2-seat Squad) | 100 HP | 2 / Artificer (4 / seat) | Alternating team turns where cross-Artificer combos shine. |
| **Arcane Party (FFA)** | 3+ (uncapped) | 1 per seat | 100 HP | 4 | Peak party-game chaos; shifting alliances and accidental multi-kills. |
| **Trial Lab (Sandbox)** | 1–2 | 1+ (free spawn) | Infinite / Toggle | Ignored | Live Simulator testbed for custom spells, materials, and chain reactions. |

#### Uncapped Players & Map Size Suggestions (`docs/handoff/seats-and-keys-spec.md`)
- **No game-rule cap on player count.** The public Fly relay enforces a **safety ceiling of 32 seats per room** (a configurable relay/P2P-host DoS guard, not a game rule; 1-byte IDs set an absolute ceiling of 254). P2P star hosting is practical up to ~6–8 players (non-blocking warning above 6).
- **Arena Sizes & Suggested Player Ranges:** Both presets and arbitrary custom dimensions use one integer formula (`one player per 288×144 cells`, capped by width `w / 64`):
  - **Small (`S`, `512 × 288`):** canonical fast-duel arena — suggested **2–4 players**.
  - **Medium (`M`, `768 × 432`):** suggested **4–8 players**.
  - **Large (`L`, `1024 × 576`):** suggested **7–14 players**.
  - **Custom sizes** compute the same suggestion dynamically (`min = max(2, (max + 1) / 2)`).
- **Guidance, Never Blocking (`badge.lobby.guidance`):** Exceeding a map's suggested player range, taking `≥ 7` seats into Turn-Based, hosting P2P above 6 seats, or playing `≥ 10` seats on `CompactTouch` shows helpful lobby guidance without ever disabling `Start Match`. Seats beyond a level's authored spawn pedestals are placed automatically by the deterministic respawn scan, maximizing separation.

#### Three Play Styles (`select.lobby.play_style`, `docs/handoff/live-and-wego-spec.md`)
All three play styles share the exact same falling-sand physics, materials, reactions, 5+2 Spellbooks, renderer, audio, and profiles:
1. **Turn-Based (Classic):** The 5-phase turn loop (§1.3), preceded by `TurnPhase::Respawn` when an Artificer is down. Full support for local, Relay, P2P, bots, and LLM seats.
2. **Live Trial (Real-Time):** Continuous 60 Hz real-time combat with no turns, no retreat phase, and no settle pause.
   - **Netcode:** Input-delay lockstep timed by the sequencer (`BUNDLE_TICKS = 2`, adaptive 2–6 tick jitter buffer, no rollback).
   - **Performance Guardrails:** Deterministic `LIVE_CELL_BUDGET` awake-cell cap per tick (distant sand slows cleanly under overload instead of dropping frames) and per-seat live projectile share `max(16, 256 / seats)`.
   - **Real-Time Rules (at 60 Hz):** Global cast recovery `36` ticks (`0.6 s`); Standard cooldowns `0/1/2/3` map to `72 / 240 / 420 / 660` ticks (base 3 starts at `360`); Ultimate cooldowns `3/4/5` map to `900 / 1200 / 1500` ticks (all start at `900`); Swift cooldowns `1/2` map to `300 / 480` ticks; desktop click casts immediately with distance-to-power (`20%` at feet → `100%` at `≥ 180 px`); status ticks every `120` ticks; stepped Lava Tide sudden death starts at `90 / 120 / 150 s` on S / M / L (`8 / 12 / 16 px` every `180` ticks). Reactive bots play; LLM seats are excluded in v1.
3. **Simultaneous (`WeGo`):** Every seat plans simultaneously on a frozen local sim clone (`10 / 12 / 15 / 20 s`, default `12 s`) and locks a `≤ 240`-tick input slice. The sequencer seals all plans and reveals them together for a simultaneous `Execute` phase (`TurnIntro → Execute [240 ticks] → Chaos [480 cap] → TurnResolve`), preserving Turn-Based round cooldowns, wind, and sudden death. Supports Tactical bots and parallel LLM seats; P2P lobbies display a host-trust caveat (use Relay for sealed plans).

### 1.2 Spatial Scale & Artificer Physics
- **Artificer Dimensions:**
  - **Cosmetic Canvas:** `16 × 20` px (hoods, masks, traveler cloaks, salvaged-bronze Focus).
  - **Core Body Sprite:** `12 × 18` px.
  - **Deterministic Hitbox:** `8 × 14` px centered (headgear and cloaks never unfairly snag on pixel ledges or catch grazing shots).
- **Terrain Traversal & Feel:**
  - **Auto-Step:** Artificers automatically step over `1–3 px` vertical bumps while walking so blasted, uneven ruins traverse smoothly.
  - **Jump:** A new press of `W` / `Up` / `Space` on the ground jumps `35 px` and costs no fuel, so an empty gauge never strands anyone. A press of up to a quarter of a second is a plain jump. Kept held, it turns into hover as the rise slows, and a second press in the air hovers at once. A press still jumps up to `6` ticks after walking off a ledge, or up to `6` ticks before landing with an empty gauge. Holding through a landing does not jump again. In liquid every new press is a swim stroke. The rise of a jump does not count towards the fall.
  - **Runic Hover Boots (*Noita*-style Jetpack):** Holding `W` / `Up` / `Space` engages upward hover-thrust using a **100-unit Hover Gauge** (refills to `100` each turn in Turn-Based/Simultaneous; recharges at `65/s` grounded or `20/s` airborne after `24` ticks off hover in Live Trial). Thrust never slows a rise that is already faster than its own `2 px` a tick, whether from a jump or a blast.
  - **Knockback & Tumbling:** Explosions, Lightning, Gusts, and Bouncy Shrooms apply deterministic velocity impulses. Thrown Artificers tumble visually, as do those in a fall already deep enough to hurt. A jump and a harmless drop stay upright. They bounce off `BouncyShroom`, and take **Impact / Fall Damage** on every extreme drop (`> 70 px` vertical fall or high-speed wall slam: `8–20 HP`). Falling out the bottom abyss is an instant **Ring-Out KO** (left and right map edges are solid walls).

### 1.3 The 5-Phase Deterministic Turn Loop (Turn-Based)
```mermaid
flowchart LR
    R["0. RESPAWN<br/>(if down; 10s)"] --> A["1. TURN_INTRO<br/>(1.0s / 60 ticks)"]
    A --> B["2. ACTION_PHASE<br/>(20s default)"]
    B -->|"Spell Cast<br/>or Timer Expires"| C["3. RETREAT_PHASE<br/>(3.0s — live sim!)"]
    C --> D["4. CHAOS_RESOLUTION<br/>(1.5s min / 8.0s cap)"]
    D --> E["5. TURN_RESOLVE<br/>(1.0s + Sudden Death)"]
    E -->|"Next Artificer"| A
```

1. **`TURN_INTRO` (`1.0 s` / 60 ticks):**
   - Camera frames the active Artificer with a concentric seat-color pulse and `▼ YOU` marker.
   - **Wind Shift:** Wind updates subtly (`-1.0` to `+1.0`, shifting up to `±0.25` per round), affecting lobbed projectiles, falling powders (`Snow`/`Ash`), and drifting gases (`Smoke`/`ToxicGas`).
   - **Start-of-Turn Refresh & Status:** Refills **Hover Gauge to `100`** and starts the turn's clock. While somebody aims the world stands (§2.4): sand and water settle, nothing burns. Pure-cooldown casting means **no mana pool or Overcast**.
2. **`ACTION_PHASE` (Default `20 s`; lobby options: `15 s` / `20 s` / `30 s` / `Unlimited`):**
   - Active Artificer moves freely within Hover Gauge and aims.
   - **Action Budget per Turn:**
     - Up to **1 `Swift` Utility cast** (`Q`; does *not* end the turn; governed by its own cooldown).
     - **1 Spell cast** — choosing any ready **Standard Spell (`1–5`)** or **Ultimate Spell (`6/E`, `7/R`)**. Firing immediately ends `ACTION_PHASE` and enters `RETREAT_PHASE`.
   - Passing (`Enter`) or letting the timer expire skips directly to `TURN_RESOLVE`.
3. **`RETREAT_PHASE` (Default `3.0 s`; configurable `2 s–5 s`):**
   - **The signature *Worms* × *Noita* adrenaline window!** The cast spell is immediately live while the caster scrambles with **Panic Sprint (`+25%` walk speed)** and an emergency **`+30` Hover Fuel burst**.
4. **`CHAOS_RESOLUTION` (`1.5 s` min, `8.0 s` hard cap):**
   - Input locks; **Action Director** camera tracks live projectiles, chain reactions, and flying Artificers until **Quiescence** (no live projectiles/triggers/effects and all living Artificers grounded below rest velocity) or the `8.0 s` cap.
   - **Anti-Stall Rule:** Slow ambient processes (wood burning, puddles draining, smoke drifting) keep simmering across turns without holding `CHAOS_RESOLUTION` open.
5. **`TURN_RESOLVE` (`1.0 s`):**
   - Cumulative damage banners pop; Artificers at `≤ 0 HP` trigger their **Death Spectacle** (elemental burst + custom painted **Tombstone** dropping as physical terrain); cooldowns tick down by `1` for the active Artificer (except the spell just cast); Sudden Death steps fire; win/draw check runs.

### 1.4 4 Lives & Pick-Anywhere Respawn (`docs/handoff/lives-spec.md`)
- **Multi-Life Default:** Every Artificer starts with **`4` lives by default** (`MatchConfig.lives` `1..=9`; lobby selector `1 (Classic) / 2 / 4 (Default) / 6`). In a two-seat Squad (2 Artificers per seat), the lobby defaults to `2` per Artificer so each seat still totals `4` lives. Setting `lives = 1` reproduces classic single-life elimination with zero pips or respawn phase. `Trial Lab` (Sandbox) ignores lives.
- **Down vs. Eliminated:** An Artificer knocked out with lives remaining loses 1 life and becomes **down** (off-map, untargetable, still in turn order and counted as in play). Losing the final life eliminates that Artificer. Conceding or leaving removes all of a seat's Artificers regardless of remaining lives.
- **Pick-Anywhere Respawn (`Act::Respawn { x, y }`):**
  - *Turn-Based:* When turn rotation reaches a down Artificer, the turn opens with `TurnPhase::Respawn` (`10 s` timer), then flows straight into `TurnIntro` and a full normal turn — letting the player pick with current battlefield info and act immediately so respawns cannot be camped.
  - *Live Trial:* `2 s` (`120` ticks) knockout spectacle → `8 s` (`480` ticks) pick window → `2 s` (`120` ticks) invulnerability halo (ended early by casting any spell or Swift).
  - *A second way to play a Live Trial (`sim::LiveRules::Leader`), chosen by the host; the standard one stays the default.* Everybody has `3` lives. With three or more seats at the start, whoever is ahead wears a crown: they have the most lives, a rival has fewer, and at most half of the players still in are that far ahead. A rival with fewer lives who knocks out a crowned player takes one of theirs. The leader loses one life, as in any knockout. The credit goes to the last rival who hurt them within `5 s` (`300` ticks), whatever finished them off. Nobody gets more lives than they started with, and nobody comes back from elimination. Two players simply have three lives. ([Measurements](playtest/live-leader.md))
  - *Simultaneous:* Down Artificers include `Act::Respawn` in their plan; at tick `0` of `Execute`, all respawns resolve in rotating seat order via `respawn_snap`, separating colliding secret picks cleanly.
- **Deterministic Placement & Snap Rules:**
  - Valid points stay inside arena margins (`x ∈ 12..w−12`, `y ∈ 16..h−20`), at least `24 px` above the Lava Tide, with a `12×18` clearance box free of `Solid` and contact-damage hazard cells (harmless liquids/gases and **mid-air drops** with full Hover are legal; placement never carves terrain).
  - Minimum enemy distance is **`40 px`**, relaxing to `20 px` then `8 px` only when no scanned spot passes. Solid and hazard rules never relax.
  - The sim snaps clicks within `16 px` (`respawn_snap`); timer expiry or forfeit uses the top scanned fallback candidate (or top-center in an all-lava arena) so a respawn never fails.
  - Where the room chooses (SIM 44), it looks for ground as wide as the body, at least `3 px` thick, within `40 px` of the drop and with nothing harmful in it or within `16 px` beside it; then for the place farthest from any rival. Without such ground it takes the least bad place: a stump, then ground beside something harmful, and last a drop into it.
- **Cooldown Rule on Respawn:** HP and Hover refill to full, stains/statuses clear, and **Standard spell & Swift cooldowns reset to `0`**. **Ultimate cooldowns are kept** and continue counting down, so dying is never a shortcut to recharge an Ultimate.
- **Pacing, Cast Numbers & Replays:** Default Sudden Death scales with lives (`1 → Rd 8`, `2 → Rd 9`, `4 → Rd 10`, `6 → Rd 12`), Lava Tide rises `16 / 24 / 32 px` per round on S / M / L, and the round limit is `30` (`40` at 6 lives), tie-broken by remaining team lives → total standing HP → draw. Every accepted cast receives a monotonic per-match **cast number** carried onto projectiles, damage, chain explosions, and knockouts — powering the live **Cast Log**, in-match **Build Inspection** (with 1-click Save Spellbook / Artificer carrying `Provenance::Player`), and deterministic `.artreplay` (`ARRP`) archives ([`docs/handoff/replays-and-inspect-spec.md`](./handoff/replays-and-inspect-spec.md)).

### 1.5 Sudden Death & Environmental Escalation
Hosts can choose Rising Lava Tide, Alchemical Storm or Off under Match Rules. Ceiling Collapse and Runic Meltdown are planned. The tide keeps its warning on the chosen round. The Storm warns one round before the first rain.

| Calamity | Behavior | Tactical Shift |
| :--- | :--- | :--- |
| **1. Rising Lava Tide** *(Default)* | Bottom hazard plane rises `16 / 24 / 32 px` per round (S / M / L) of real simulated `Lava`. Boils water into steam, ignites lower wood, melts ice. | Forces vertical climbs; water-on-lava stone building becomes clutch! |
| **2. Alchemical Storm** | Acid rain, oil and lightning, then ember meteors. The second pass rains harder. After that the sky picks the highest. | Dodge between the striped edges. Get below a rival before the final barrage, even if that means diving into the mix. |
| **3. Ceiling Collapse** | Chunks of `Sand`/`Gravel`, loose `Gunpowder` kegs, and glowing `Embers` shear off the top border. | Punishes deep hideouts and drops volatile fuel into the arena. |
| **4. Runic Meltdown** | All spell damage `+50%`, knockback `+40%`, and spell cooldowns tick twice as fast! | Pure hyper-lethal finale where every turn is a highlight reel. |

---

#### Alchemical Storm

In turns, every band lasts a round. The forecast at each turn tells everyone what comes next.
Each cast or pass starts the same five seconds of weather. While aiming, loose material still
falls under the normal world rules. Waiting cannot summon another wave or bolt. Choosing the
Storm turns Unlimited into 30 seconds. For a custom start on round one the first round gives
the warning and rain starts on round two.

Live Trial gives three seconds of warning after 60, 75 or 80 seconds on Small, Medium or Large.
Crown Hunt uses 65, 90 or 90 seconds. Each band lasts seven seconds. Lightning and meteor
lanes are marked for 1.5 seconds. Solid shelves catch them. A continuous cave ceiling lets
weather start just beneath it.

After two cycles the highest standing Artificer takes a third of maximum health rounded up
and a meteor blast, even through a roof or spawn shield. Equal heights use a seeded order.
This happens once per turn or every second in Live. Crown Hunt continues to credit a recent
rival and transfer a leader’s life under the same rule as the tide.

The cast log totals hits by the Storm across both passes, with separate lines for acid,
oil and lightning, embers and the final barrage. A replay shows only damage and knockouts
through the current tick. Awards stay with players. A Storm knockout can have its own line
when the summary has no Crown Hunt finish to explain.
Materials created by a reaction, later status effects and falls use the usual attribution.
A spell can still earn a knockout in Live when the weather finishes the target.

## 2. Dangerous Pixel Sandbox (Materials, Reactions & Stains)

### 2.1 Core Material Roster (27 Active Materials + Air = 28 IDs)
Engineered to fit cleanly inside a `u8` (`0..=27`, append-only frozen indices in `content/frozen_ids.ron`) with **zero filler**: every material has an unmistakable silhouette/color and multiple emergent PvP interactions.

#### A. Solids (Static Structural Terrain)
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `0` | **Air** | Transparent (shows twilight ruins backdrop) | Empty space; conducts wind and projectile flight. |
| `1` | **Bedrock** | Deep carved basalt-obsidian monolith rock | Indestructible map anchors/borders (immune to acid, fire, and standard blasts). |
| `2` | **Stone** | Weathered slate ruin masonry | High blast resistance; blocks fire; eroded slowly by `Acid`. |
| `3` | **Dirt** | Warm earthy soil | Easily blasted or drilled; breaks into falling `Sand` at blast rims. |
| `4` | **Wood** | Warm salvaged timber planks | Load-bearing bridges/towers; **flammable** → burns into falling `Ember` + `Smoke` + `Ash`, collapsing footing! |
| `5` | **Metal** | Riveted salvaged bronze-steel sheen | Blast-resistant; **instant electrical conductor** (chains `Electricity` across connected structures up to `120 px`); rapidly corroded by `Acid` → vents `ToxicGas`! |
| `6` | **Ice** | Translucent pale cyan | **Low-friction slippery footing**; melts into `Water` near `Fire`/`Lava`/blasts (dousing flames OR flooding rooms for shock combos!). |
| `7` | **Crystal** | Iridescent magenta-white facets | Fragile; **reflects Bolt/Beam shots at mirror angles** for trickshots; shatters from shockwaves into short-range splinters! |
| `8` | **BouncyShroom** | Vibrant teal-magenta cavern fungus | **High restitution bounce pad** for both Artificers and projectiles! Ignites under sustained heat. |

#### B. Powders (Falling Granular Physics — pile up, pour through holes, bury hazards)
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `9` | **Sand** | Warm limestone-tan grains | Pours through blasted holes, smothers small fires, melts into `Crystal` if superheated by `Lava`! |
| `10` | **Gunpowder** | Speckled charcoal black | Falls like sand; **instant violent chain detonation** on contact with `Fire`, `Ember`, `Lava`, or `Electricity` (1-in-4 crater cells queue full secondary chain blasts!). |
| `11` | **Ember** | Glowing orange-red cinders | Shed by burning `Wood` & blast halos; falls downward igniting flammables below, cools into `Ash`. |
| `12` | **Snow** | Bright soft white | Piles gently (drifts in wind); slows walk speed slightly; melts into `Water` on heat. |
| `13` | **Brimstone** | Vivid sulfur yellow | Ignites into fierce, sticky flames AND emits rising **`ToxicGas`**; hisses violently on `Water` contact! |
| `14` | **Ash** | Pale cool grey | Inert burned byproduct; lightly smothers oil flames and dusts crater floors. |

#### C. Liquids (Flowing, Density-Stratified, Artificer-Staining Fluids)
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `15` | **Water** | Shimmering clear blue | Density `1.0`. Extinguishes `Fire`, washes off `Acid`/`Oil`/`Slime`, freezes to `Ice`, boils to `Steam` on `Lava` (forming `Stone` crust!), **conducts `Electricity`** across entire pools! |
| `16` | **Oil** | Iridescent slick obsidian-violet | Density `0.8` (**floats on `Water`!**). Stains Artificers `Oiled`; survives blast craters and ignites into roaring sustained `Fire` (non-dousable, burning down to the waterline) while venting `Smoke`! |
| `17` | **Acid** | Bubbling neon-lime green | Density `1.2`. **Corrodes downward** through `Stone`, `Dirt`, `Wood`, `Metal`, `Ice` (bounded corrosion budget so small drops don't drill infinitely while pools devour whole bunkers!). |
| `18` | **Lava** | Viscous glowing molten orange | Density `2.0`. Slow-flowing magma; ignites flammables, melts `Ice`/`Snow`, quenches into **`Stone` + `Steam`** on `Water` contact, deals `12 HP/sec` (see §2.4). |
| `19` | **Slime** | Thick glowing chartreuse-violet goo | Density `1.4`. Clings sluggishly; heavily slows Artificers & halves Hover lift. **Alchemical Combo:** Touching `ArcaneFlux` or `Electricity` triggers a **violet shockwave blast!** |
| `20` | **ArcaneFlux** | Shimmering cyan-magenta runic liquid | Density `0.9`. Inspired by *Noita*'s Teleportatium: dipping/splashing **warps an Artificer `45–85 px`** in a safe-checked arc (escaping traps OR warping straight into chaos!) and ignites into volatile sparks. |
| `21` | **HexOoze** | Bubbling hot-pink runic elixir | Density `1.1`. Inspired by *Noita*'s Polymorphine: splashing an Artificer transforms them into a **1-Turn Cursed Toad** *(see §2.3 — pure dark-comedy slapstick, fair in PvP!)*. |

#### D. Gases (Rising / Drifting Atmospheres — strongly pushed by Wind!)
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `22` | **Smoke** | Dark charcoal rising plumes | Emitted by `Fire`/`Wood`/burning `Oil`. Rises and pools against ceilings; inflicts `Choking` if dense; dissipates after lifetime. |
| `23` | **Steam** | Crisp white rising vapor | Emitted by `Water` + `Lava`/`Fire`. Rises quickly and **condenses back into falling `Water` droplets** upon touching cool ceilings or `Ice`! |
| `24` | **ToxicGas** | Sickly emerald drifting mist | Emitted by `Acid` + `Metal`, burning `Brimstone`, or Miasma spells. Hovers mid-air & drifts with **Wind**; deals poison ticks AND **flashes in a violent fuel-air explosion** if touched by `Fire` or `Electricity`! |
| `25` | **OilVapor** | Faint amber heat-shimmer mist | *(Phase 2)* Rises off indirectly heated unignited `Oil` or dedicated delivery. Highly volatile: ignites instantaneously in a sweeping chain blast! |

#### E. Energy / Transient States
| ID | Material | Visual Identity | Physical & PvP Role |
| :-: | :--- | :--- | :--- |
| `26` | **Fire** | Dancing yellow-orange-red licks | Short-lived upward-climbing flame cells; ignites `Wood`, `Oil`, `Gunpowder`, `Brimstone`, `ToxicGas`, `OilVapor`; extinguished by `Water`/`Snow`. |
| `27` | **Electricity** | Blinding cyan-white jagged arcs | High-speed transient pulse propagating through `Metal`, `Water`, and `Wet` Artificers (`120 px` radius); triggers Shock damage + knockback, detonates `Gunpowder`/`Slime`/`ToxicGas`. |

### 2.2 The Chemical Reaction Matrix (Key Emergent Combos)
| Reagent A | + Reagent B | Deterministic Outcome | Iconic PvP Moment |
| :--- | :--- | :--- | :--- |
| `Oil` | `Water` | `Oil` floats cleanly on top of `Water` | **"Napalm Pond":** Coat a water basin in oil, then flick 1 spark to light the surface ablaze. |
| `Water` / `Metal` | `Electricity` | Instant flood-fill shock propagation (capped radius `120 px`) | **"The Conductive Bath":** Melt an enemy's ice ledge into water, then zap the puddle. |
| `Acid` | `Stone`/`Wood`/`Dirt` | Consumes solid cell (`-1` acid budget); emits brief fizz sparks | **"Floor-Eater":** Drop acid on a bunker roof to drop a camper straight into the abyss. |
| `Acid` | `Metal` | Rapidly consumes `Metal` (`-1` budget) + spawns `ToxicGas` | **"Gas Chamber":** Melt steel catwalks while flooding the room below with explosive gas. |
| `ToxicGas` / `OilVapor` | `Fire` / `Electricity` | **Fuel-Air Flash Detonation** (medium impulse + flash burn across connected cloud!) | **"Bunker Buster":** Fill a tunnel with gas on Turn 1, toss a single spark on Turn 2. |
| `Lava` | `Water` | Hardens into **`Stone`** + bursts of rising **`Steam`** | **"Obsidian Bridge":** Hose down rising Sudden-Death lava to build emergency terrain! |
| `Wood` | `Fire` / `Lava` | Ignites slowly → spawns `Fire`, `Smoke`, falling `Ember`, then `Ash` | **"The Chimney":** Burn a bridge from underneath; smoke chokes while embers ignite traps below. |
| `Slime` | `ArcaneFlux` / `Electricity` | **Violet Alchemical Detonation** (high knockback + crater!) | **"Sticky Bomb":** Slow a rival in Slime so they can't retreat, then splash Flux to launch them. |
| `Ice` / `Snow` | `Fire` / `Lava` | Melts rapidly into **`Water`** (which then douses weak fire!) | **"Flash Flood":** Collapse an ice dam to drown a rival's inferno—then electrocute them! |
| `Sand` | `Lava` | Superheats slowly into **`Crystal`** | **"Glassblower":** Forge reflective crystal surfaces mid-battle. |
| `Gunpowder` | `Fire` / `Ember` / `Electricity` | **Chain Explosion** (high impulse, crater carve, 1-in-4 secondary blasts, flying embers!) | **"The Fuse":** Paint a thin gunpowder ribbon across the map and ignite it from safety. |

### 2.3 Artificer Stains & Status Effects (*Noita* Depth, PvP Clarity)
Artificers physically absorb stains (`0–100%` gauge) from touching liquids, gases, and fire. Only the **single dominant stain icon** displays beside the Artificer's HP bar (plus subtle pixel drips) so match state reads in a split second:

| Status / Stain | Trigger | Effect | Counterplay / Synergy |
| :--- | :--- | :--- | :--- |
| **Wet** | `Water` / melted `Ice` | Extinguishes `Burning`; `-50%` fire damage. **Vulnerability:** `2×` Electricity damage + extra shock knockback! | Wash off `Acid`/`Oil`, but watch out for Storm Artificers! |
| **Oiled** | `Oil` | `+15%` slide/momentum. **Vulnerability:** Any `Fire`/`Spark` ignites into **Inferno** (`2×` burn dmg & immediate `+12` burst!). | Wash off with `Water` before someone flicks a spark. |
| **Burning** | `Fire`, `Lava`, `Ember` | `1 HP` a tick through your own turn, for 2 turns (§2.4); sheds tiny sparks that ignite `Oil`/`Gunpowder` you walk over! | Dive into `Water`, cast `Cleanse Splash`, or melt `Ice`. |
| **Corroding** | `Acid` | `1 HP` a tick through your next turn if coated (§2.4). | Immediately wash off with `Water` or `Blink Step` clear. |
| **Slimed** | `Slime` | `-45%` walk speed & `-50%` Hover efficiency! **Vulnerability:** Explodes if hit by `ArcaneFlux` or `Electricity`. | Wash off with `Water` or use `Blink Step`. |
| **Choking** | Dense `Smoke` / `ToxicGas` | Breath meter drains in `2.5 s`; `1 HP` a tick through your next turn (§2.4). | Blow clear with `Gust Wave` or climb out of gas pockets. |
| **Chilled** | `Cryo` spells / prolonged `Ice` | `-25%` move speed through your next turn; takes `+25%` brittle shatter damage from blunt/explosive impacts. | Warm up near fire or take cover. |
| **Shocked** | `Electricity` | Instant burst + directional jolt knockback; disrupts hovering briefly (`0.5 s`). | Stay off conductive `Metal` and dry out! |
| **Polymorphed** | `HexOoze` | **1-Turn Cursed Toad!** Transforms into a `10×10` grumpy swamp toad with glowing sulfur eyes (`+25%` incoming knockback, bouncy hops, tiny croak-bump, cannot cast Spells this turn). Retains real HP; breaks early if hit for `≥ 10 HP` (`+8` bonus pop damage); grants 2-turn polymorph immunity afterward! | Hop furiously behind cover — pure party-game comedy, never an unfair permastun! |

A status fades at the **end** of its victim's own turn (every 2 s in a Live Trial). So "2 turns" are your next two, the icon is there for as long as it hurts, and Chilled, Wet and Oiled change how you play your own turn.

### 2.4 What the world does to you, and when (since SIM 43)

**One tick for all damage of the world.** Twice a second, in every mode (`sim::DAMAGE_TICK`), each kind of damage can hit you once. Of one kind only the strongest hit counts; different kinds add up in full. There is no limit on the total, so a chain that mixes kinds beats more of the same.

| Kind | Sources, `HP` a tick |
| :--- | :--- |
| Blast | Gunpowder, gas flashes and Slime reacting with Flux or Electricity share one flat `20` hit per player per damage tick. The strongest shove in the first 1/60 s step that reaches you sets the launch. The first reaction gets credit and wins ties. A keg throws you up and away through hot sparks for six steps. Then another powder wave can redirect you in flight, still sharing that damage allowance. The sparks still burn. A powder Ball that explodes and ignites its own payload in the same step keeps its combined shove and can leave you in a pool. A spawn shield blocks the damage and allows the shove. Direct spell blasts and impulses on spell bodies remain separate. |
| Burn | Lava `6`, flame cloud `5`, steam `4`, Fire `3`, Ember `2`, Burning `1`; the `+12` burst of an Oiled coat |
| Corrode | Acid `5`, acid mist `4`, Corroding `1` |
| Shock | Charged mist and its automatic last pulse `2`, charged cells `5`, a bolt through a cloud (including a later stage) `5`. On a Wet player that bolt raises the tick from `4` to `10` |
| Choke | Slime and Hex Ooze fog `4`, `ToxicGas` `2`, Choking `1` |

- Wet doubles Shock and halves Burn; Oiled doubles Burn. That applies to each hit, before the strongest is chosen.
- Damage lands at once and doesn't wait for the tick. A stronger hit in the same tick adds only what it is above the last one, credited to whoever caused it. The order of hits never changes the total.
- **Direct hits are no ticks:** what a shot hits, its own blast, every lightning bolt (also of a later stage), falls and slams.
- **One cloud, one kind**, the one its colour tells: charged mist shocks, acid mist corrodes, slime fog chokes. Acid mist doesn't make you wet, or it would wash its own acid off. Where two clouds meet you can take both. A mist stays what it is when steam or flame mixes in (SIM 44). Fire boils two thirds of it into plain steam, which only scalds, and the rest keeps its element.
- No single source takes a full `120 HP` from an uncoated player in one turn. Several kinds at once can.

**The world has its own time in turn-based matches.** It runs for `300` ticks (5 s) from each cast or pass, ten ticks of damage, however long the player thought.

- While somebody aims, powders and liquids fall and flow, and everything else stands: reactions, fire, decay, gas (its drift too), and the damage of all of it. A fuse at rest waits as well, on the ground or stuck to a player, and shows a pause sign; so does the pull of a black hole that lasts over turns. Flames and clouds keep moving on screen.
- What lies in wait keeps watching: a mine goes off under whoever comes near, with a direct hit, though powder it lights waits. What sticks to a player moves with them. A Gust Wave blows clouds away at once; the gas then runs for a second and hurts nobody who stands still.
- Whoever *moves* through a hazard while aiming is hurt by it on the usual tick. Standing still doesn't hurt.
- If the turn's own shot is still in flight after 300 ticks, the world goes on until 60 ticks after it lands, at most to the end of the settle phase. A late shot can still set off powder.
- Statuses hurt only in their victim's own turn. Otherwise the same Burning would take three times as much with six players as with two.
- **The full Lava Tide keeps its own clock** and burns while somebody aims, because it is there to end the match. Without a turn timer nothing else would. The rising tide takes `15` a tick like any other hazard.

### 2.5 What hangs can fall (since SIM 45)

On twelve maps chosen things hang from ropes, chains, posts or their own ends: flasks, shelves, baths, bridges, the great bell, the Orchard's fruit. **When the last support is cut or burnt through, they fall.**
**Rope means it can be cut, plain metal means it holds.** Metal withstands digging, explosions and fire; only acid and Transmute get through. So every piece has a softer place to cut or break: rope, wood, crystal or stone, on its own, between the links of a metal chain (since SIM 46), or where the piece joins it. Each of the 48 pieces comes down with at least two of the five ready-made books, from a place where a player can stand, in the map's own gravity and without wind, and a test holds every map to that.
What hangs from a plain metal chain stays up, such as the Apothecary's two lower shelves, where players can start.

- There is no delay. Dust, a creak and, for the bell, a ring go with the start of the fall. A player who sees it coming can walk or jump clear, and whoever stands on it rides along.
- Whoever is underneath takes one **Impact** for each falling piece: its weight times its speed, without a cap, so a bath or the bell can end a round. It is a direct hit and waits for no tick. Shields block it, and the simulation names nobody for it. In turns the summary and the cast log count it for the last cast, in a Live Trial for the last rival who hurt the victim within 5 s.
- What was inside spills and hurts by the table above.
- One connected part falls, once. Small chips and whatever hangs from nothing crumble.
- A fall goes on while somebody aims. A piece that falls after a turn's shot holds the turn up to the usual limit.
- Only chosen pieces fall. Everything else that seems to hang, and every map made by a player, stays as before.

The pieces, their limits, checks and cost are in [falling pieces](playtest/falling-pieces.md).

---

## 3. Modular Runic Spellcraft (`5+2`), Pure Cooldowns & Crafted Items

*(Contracts: [`docs/handoff/artificer-spec.md`](./handoff/artificer-spec.md), [`docs/handoff/items-spec.md`](./handoff/items-spec.md))*

> **Terminology Note:** **`Rune`** is the player-facing word for a spell building block across UI copy and `UiQaId`s (`card.craft.rune.*`, `slot.craft.rune.*`). Rust types, `content/modules.ron`, and `content/frozen_ids.ron` keep the internal name **`Module`**.

### 3.1 Seven equal spells

The [emitter workshop](emitter-spellcraft.md) uses seven equal shortcuts and one
shared 100-point budget. The two spell arrays remain for storage. Number keys 1–7
select recipes. E and R remain aliases for 6 and 7. Q is a separate Swift action.

Begin with Ball, Line, Gas, Liquid or Brush. Add modifiers to that emission,
connect the next emission with a trigger, or buy levels of an enhancement.
Unpaired and superseded runes show Idle and cost nothing. The [five starter
books](../content/workshop.json) use the same library as the workshop and bots.

### 3.2 Price and recovery

Under [SIM 31](spell-cooldowns.md), all seven shortcuts open ready. The wait
after casting includes the extra cost of emitters and rays. Cooldown levels
shorten it by up to five seconds each and never add to the base wait.
Live Trial counts seconds. Turn-Based rounds to the nearest five seconds,
with halves up. If a turn ends with everything cooling, the spell closest
to ready refreshes. Price never unlocks extra damage.

### 3.3 Archived modular rune catalogue (`content/modules.ron`)

Sections 3.3 and 3.4 record the original indices and books. Use the [current
roster](emitter-spellcraft.md#the-library) for new recipes.

All indices are append-only and frozen once shipped (`content/frozen_ids.ron`).

#### A. Standard Delivery Runes (`0..=8` — each spell needs at least one Delivery)
| Idx | Rune (`id`) | Pts | Direct Dmg | Behavior & Physics Role |
| :-: | :--- | :-: | :-: | :--- |
| `0` | **Spark Bolt** (`spark_bolt`) | 1 | 12 | Fast, low-gravity bolt (`speed 9.0`); ignites flammables & gases; reflects off `Crystal`! |
| `1` | **Canister** (`canister`) | 1 | 0 | Cheap inert lobbed carrier shell (gravity + wind); built purely to bank `Bouncy` / `Timed Fuse` / `Airburst` Trigger payloads around corners! |
| `2` | **Lobbed Bomb** (`lobbed_bomb`) | 3 | 24 | Classic artillery physics arc (`speed 7.6`, gravity + wind); carves `18 px` crater + strong knockback! |
| `3` | **Alchemical Flask `[Mat]`** (`flask`) | 2 | 6 | Fragile vessel filled with `Water`, `Oil`, `Acid`, `Slime`, `ArcaneFlux`, `HexOoze`, `Gunpowder`, or `Brimstone`. Shatters releasing `115` live pixels! |
| `4` | **Material Brush `[Mat]`** (`material_brush`) | 2 | 4 | Sprays a `0.7 s` steerable stream of `130` live pixels (`Wood`, `Ice`, `Crystal`, `Oil`, `Water`, `Gunpowder`, `Snow`, `ToxicGas`) — paint bridges, fuses, shields, or traps live in combat! |
| `5` | **Lightning Arc** (`lightning_arc`) | 3 | 20 | Instant crackling arc (`140 px` reach) that **chains** through connected `Water`, `Metal`, and `Wet` Artificers; high shock knockback! |
| `6` | **Ricochet Sawblade** (`ricochet_saw`) | 2 | 22 | Bounces up to `3` times off `Stone`/`Metal`, chews through `Wood`/`Dirt`, **CAN HIT THE CASTER** after bounce 1 (*Noita* comedy!). |
| `7` | **Tunnel Drill** (`tunnel_drill`) | 1 | 8 | Short-range piercing bore (`55 px`) carving a walkable `14 px`-wide tunnel through terrain with zero self-damage. |
| `8` | **Rune Mine** (`rune_mine`) | 2 | 22 | Lobbed proximity mine that sticks to terrain and arms at end of turn; detonates when *any* Artificer enters `22 px`! |

#### B. Trigger Runes (`9..=11` — Left-to-Right Chain-Builders)
| Idx | Rune (`id`) | Pts | Behavior |
| :-: | :--- | :-: | :--- |
| `9` | **On-Impact Trigger** (`on_impact`) | 2 | When the preceding Delivery hits terrain or an Artificer, immediately casts the next Rune chain outward along the surface normal! |
| `10` | **Timed Fuse** (`timed_fuse`) | 1 | Fires the payload `1.5 s` (`90` ticks) after launch — ideal with `Bouncy` + `Canister` bank-shots. |
| `11` | **Airburst / Apex** (`airburst`) | 2 | Fires the next Rune chain downward when the projectile reaches its apex or max flight time (`1.2 s`). |

#### C. Standard Modifier Runes (`12..=19` — Attach *before* a Delivery)
| Idx | Rune (`id`) | Pts | Effect |
| :-: | :--- | :-: | :--- |
| `12` | **Triple-Cast** (`triple_cast`) | 3 | Fires `3` copies in an `18°` fan (`DamagePct 50`, `CellsPct 60`). |
| `13` | **Bouncy** (`bouncy`) | 1 | Grants `+3` high-restitution bounces off solid terrain before triggering. |
| `14` | **Heavy Mortar** (`heavy_mortar`) | 2 | Steeper gravity arc (`125%`), `+35%` crater radius & `+35%` knockback impulse. |
| `15` | **Knockback Surge** (`knockback_surge`) | 2 | `70%` direct damage, **`185%` launch impulse** — built for Ring-Outs and Lava dunks! |
| `16` | **Material Trail `[Mat]`** (`material_trail`) | 2 | Streams a live ribbon of `Oil`, `Fire`, `Gunpowder`, `Water`, or `Acid` across the flight arc. |
| `17` | **Cryo / Freeze** (`cryo`) | 2 | Inflicts `Chilled`, freezes `Water` puddles into `Ice`, and cools `Lava`. |
| `18` | **Digging Aura** (`digging_aura`) | 2 | Tunnels through soft `Dirt`, `Wood`, `Snow`, and `Sand` without detonating until hitting `Stone`/`Metal` or an Artificer. |
| `19` | **Homing Drift** (`homing_drift`) | 2 | Gently curves mid-flight toward the nearest Artificer within `85 px` *(can lock onto YOU if careless!)*. |

#### D. Locked `SB-1` Apex Runes (`20..=25`, `ultimate_only: true`)
Unlocked exclusively in **Ultimate slots `6–7`** (`artificer-spec.md` §3):

| Idx | Apex Rune (`id`) | Kind | Pts | Definition & Spectacle |
| :-: | :--- | :--- | :-: | :--- |
| `20` | **Cluster Nova** (`cluster_nova`) | Modifier | 4 | `Copies(5), SpreadDeg(36), DamagePct(55), CellsPct(65)` — 5-way barrage flooding arenas with payloads! |
| `21` | **Cataclysm Charge** (`cataclysm_charge`) | Modifier | 4 | `CraterPct(175), ImpulsePct(185), DamagePct(130)` — colossal terrain-shattering shockwaves & map-crossing launches! |
| `22` | **Abyssal Homing** (`abyssal_homing`) | Modifier | 3 | `Bounces(5), DamagePct(115), Homing(radius: 170)` — relentless long-range ricochet predator! |
| `23` | **Brimstone Wake** (`brimstone_wake`) | Modifier | 3 | `Material([Lava, Acid, Gunpowder, Oil, Fire])`, `Trail + Dig` — bores through soft cover while leaving a burning/corrosive wake! |
| `24` | **Meteor Orb** (`meteor_orb`) | Delivery (`Lob`) | 4 | `damage 30, speed 7.0, gravity 110%, wind 40%`, `meteor` blast (`radius 15, power 95, dmg 28, impulse 6.0`) — apocalyptic impact orb! |
| `25` | **Alchemical Deluge** (`alchemical_deluge`) | Delivery (`Flask`) | 4 | `Material([Water, Oil, Acid, Lava, Brimstone, Gunpowder, ArcaneFlux, HexOoze])`, `damage 10, cells 240` — torrential flood vessel! |

#### E. Swift Utility Spells (`Q` Slot — Does Not End Turn!)
| Utility (`id`) | Cooldown | Effect |
| :--- | :-: | :--- |
| **Blink Step** (`blink_step`) | 2 turns | Instant line-of-sight warp up to `75 px` (cannot clip into solid rock; fizzles with a comical *bonk* if blocked). |
| **Painter's Bridge** (`painters_bridge`) | 2 turns | Paints a crisp `38 × 5 px` plank of `Wood` (flammable) or `Ice` (slippery) ahead of the Artificer. |
| **Vine Grapple** (`vine_grapple`) | 2 turns | Fires a grapple up to `105 px` onto ceilings/ledges, reeling straight toward the anchor. |
| **Gust Wave** (`gust_wave`) | 1 turn | Cone air-blast (`70 px`) that shoves enemies back, clears `ToxicGas`/`Smoke`, fans `Fire`, and pushes liquid pools off ledges! |
| **Cleanse Splash** (`cleanse_splash`) | 2 turns | Douses yourself in `30` pixels of `Water` (extinguishes `Burning`, washes off `Acid`/`Oil`/`Slime`, leaves you `Wet`). |

#### F. Rune Expansion Roadmap (`SB-4` Tier 1 & `SB-5` Tier 2, `artificer-spec.md` §14)
- **Tier 1 (`SB-4`, indices `26..=31`, data-only — zero sim code):**
  - `26` **`short_fuse`** (Trigger, `1 pt`: `Timer(30)` / `0.5 s` rapid air-pop)
  - `27` **`rail_lens`** (Modifier, `2 pts`: `GravityPct(10), DamagePct(120)` — flat high-velocity sniper shot)
  - `28` **`twin_fork`** (Modifier, `2 pts`: `Copies(2), SpreadDeg(44), DamagePct(75), CellsPct(75)` — wide pincer fork)
  - `29` **`float_rune`** (Modifier, `1 pt`: `GravityPct(0), Bounces(2)` — zero-G drifting ricochet)
  - `30` **`abyssal_drill`** (Delivery `Drill`, `ultimate_only`, `4 pts`: `damage 14, range 150` — deep bunker-piercing bore)
  - `31` **`starburst_ring`** (Modifier, `ultimate_only`, `4 pts`: `Copies(5), SpreadDeg(288), DamagePct(60), CellsPct(70)` — 360° omnidirectional airborne nova)
- **Tier 2 (`SB-5`, new deterministic sim primitives, single `SIM_VERSION` bump):**
  - **`PhaseStep`** (Modifier, `2 pts`): Scans aim line up to `48 px`, stops before indestructible rock or map edge, spawns at farthest free cell (never inside terrain; pure so preview & Tactical bot match).
  - **`Boomerang`** (Modifier, `2 pts`): Constant pull back along launch direction (no infinite-orbit turn stall).
  - **`Transmute`** (Delivery, `ultimate_only`, `4 pts`): On impact, converts convertible non-Air cells in a `~20 px` disc into the bound material (`[Gunpowder, Oil, Acid, Ice, Slime, HexOoze, Brimstone]`).
  - **`ShedEcho`** (Modifier, `ultimate_only`, `4 pts`): Every `15` ticks the middle copy drops a reduced delivery copy straight down (max `3` per body, no trigger/re-shed).
  - **`Vortex`** (Modifier, `ultimate_only`, `4 pts`): Pulls Artificers and other bodies within radius each tick from a single snapshot in ID order (pairs cleanly with `timed_fuse`; cells not pulled in v1).
  - **`OnBounce`** (Trigger, `2 pts`): Fires payload along the surface normal on each of the body's first `3` bounces (capped per body; never-bounced fires once on final impact; Drill/Arc/Brush act as `on_impact`). Also adds sky-exit culling for zero-G shots and two-prong aim preview for even fans.

### 3.4 Neon's Locked Terrain-Churn `5+2` Starter Spellbooks (`Ignis`, `Volta`, `Vial`, `Geoclast`)
Every starter book mixes terrain creation, reshaping, destruction, and elemental chain reactions while strictly satisfying `artificer-spec.md` §2–§3 (`5` Standard `≤ 35` pts total, `≥ 1` at `0 CD`; `2` Ultimates `≤ 20` pts each, opening on `cd: 1` outside Sandbox):

> **Starter Maintenance Habit:** After rune batches, review the 4 starter spellbooks (adopt a new rune only if it genuinely improves the build; "no change" is fine). Target well-rounded, big/OP, relatively easy-to-use spells (readable beats fiddly combos), verified with bot sanity matches and a Trial Lab check.

#### 1. **Ignis** *(Pyro Artificer — Swift: **Gust Wave** · Standard `25/35` pts)*
| Slot | Spell Name | Rune Chain | Pts → CD | Role |
| :-: | :--- | :--- | :-: | :--- |
| **1** | **Ember Dart** | `material_trail[Fire]`, `spark_bolt` | `3 → 0` | Spammable igniter dropping thick live-flame blobs across its flight arc. |
| **2** | **Slag Bastion** | `bastion_dome[Stone]` | `3 → 0` | Instant protective Stone dome shell (`r=38`, `11 px` thick) for on-demand cover. |
| **3** | **Brimstone Boulder** | `boulder_drop[Brimstone]`, `timed_fuse`, `spark_bolt` | `5 → 1` | Drops a massive `r=24` slow-burning Brimstone boulder that self-ignites `1.5 s` later into a raging inferno! |
| **4** | **Magma Lance** | `knockback_surge`, `carving_lance` | `5 → 1` | Long ember-trailing bore carving straight through Stone with massive knockback. |
| **5** | **Brimstone Mortar** | `heavy_mortar`, `lobbed_bomb`, `on_impact`, `flask[Oil]` | `9 → 3` *(starts `cd: 1`)* | Heavy `r=25` crater blast flooding the scorched pit with `220` cells of burning Oil. |
| **U1** | **Hellfire Deluge** | `cataclysm_charge`, `meteor_orb`, `on_impact`, `alchemical_deluge[Lava]` | `14 → 4` | Colossal meteor impact flooding the crater with `640` cells of molten Lava! |
| **U2** | **Volcanic Monolith** | `cataclysm_charge`, `worldforge_monolith[Gunpowder]`, `timed_fuse`, `lobbed_bomb` | `12 → 4` | Erupts a `40×176` Gunpowder tower that catapults riders before detonating in a chain apocalypse! |

#### 2. **Volta** *(Storm Artificer — Swift: **Blink Step** · Standard `29/35` pts)*
| Slot | Spell Name | Rune Chain | Pts → CD | Role |
| :-: | :--- | :--- | :-: | :--- |
| **1** | **Cryo Bridge** | `cryo`, `runic_bridge[Crystal]` | `4 → 0` | Spammable `120×10` reflective Crystal span that chills and freezes nearby pools. |
| **2** | **Storm Pillar** | `earth_pillar[Ice]` | `3 → 0` | Rising `22×92` Ice column launching Artificers skyward (`impulse 8.5`) and melting into conductive Water. |
| **3** | **Gale Saw** | `homing_drift`, `ricochet_saw` | `4 → 0` | Spammable curving ricochet sawblade hunting targets around stone corners. |
| **4** | **Thunder Cleaver** | `fault_cleaver`, `on_impact`, `lightning_arc` | `8 → 2` | Splits terrain straight down in a `140×14` shatter fissure and discharges conductive Lightning! |
| **5** | **Thunderhead** | `spark_bolt`, `airburst`, `flask[Water]`, `on_impact`, `lightning_arc` | `10 → 3` *(starts `cd: 1`)* | Arcs over cover, bursts `220` Water cells at apex, and immediately shocks the puddle! |
| **U1** | **Tempest Apocalypse** | `cataclysm_charge`, `alchemical_deluge[Water]`, `on_impact`, `cluster_nova`, `lightning_arc` | `17 → 5` | Tidal `640`-cell Water deluge instantly struck by a 5-way Lightning Nova! |
| **U2** | **Stormbreaker Beam** | `obliteration_beam`, `on_impact`, `cluster_nova`, `lightning_arc` | `14 → 4` | Metal-breaching `28×380` beam unleashing a 5-way Lightning Nova at the far end! |

#### 3. **Vial** *(Alkahest Artificer — Swift: **Cleanse Splash** · Standard `26/35` pts)*
| Slot | Spell Name | Rune Chain | Pts → CD | Role |
| :-: | :--- | :--- | :-: | :--- |
| **1** | **Spore Dome** | `bastion_dome[BouncyShroom]` | `3 → 0` | Spammable elastic BouncyShroom dome (`r=38`) for chaotic ricochet bunkers! |
| **2** | **Acid Geyser** | `acid_geyser[Acid]` | `3 → 0` | High-volume `420`-cell Acid hose devouring floors and venting Toxic Gas off Metal! |
| **3** | **Shroom Trampoline** | `knockback_surge`, `boulder_drop[BouncyShroom]` | `5 → 1` | Launches rivals with mega knockback while stamping an `r=24` BouncyShroom bounce pad! |
| **4** | **Volatile Gel** | `flask[Slime]`, `on_impact`, `flask[ArcaneFlux]` | `6 → 1` | Instant `220`-cell Slime + `220`-cell ArcaneFlux violet alchemical shockwave detonation! |
| **5** | **Mole Acid** | `burrow_mole`, `lobbed_bomb`, `on_impact`, `flask[Acid]` | `9 → 3` *(starts `cd: 1`)* | Burrows straight through Stone cover to detonate and flood hidden bunkers with `220` Acid! |
| **U1** | **Acid Monsoon** | `cluster_nova`, `alchemical_deluge[Acid]`, `on_impact`, `material_brush[ToxicGas]` | `12 → 4` | 5-way Acid flood venting massive `260`-cell clouds of explosive Toxic Gas on impact! |
| **U2** | **Alchemical Singularity** | `cataclysm_charge`, `singularity_collapse`, `short_fuse`, `alchemical_deluge[HexOoze]` | `14 → 4` | Metal-breaching vortex crater that pulls rivals in and douses survivors in `640` HexOoze! |

#### 4. **Geoclast** *(Runic Shaper — Swift: **Vine Grapple** · Standard `23/35` pts)*
| Slot | Spell Name | Rune Chain | Pts → CD | Role |
| :-: | :--- | :--- | :-: | :--- |
| **1** | **Runic Painter** | `runic_painter[Stone]` | `3 → 0` | Live-drawn Stone strokes (`180 px` reach, `220 px` ink, `r=6`) for walls, bridges, and roofs! |
| **2** | **Bastion Dome** | `bastion_dome[Stone]` | `3 → 0` | Instant protective Stone fortress shell (`r=38`, `11 px` thick). |
| **3** | **Avalanche Drop** | `heavy_mortar`, `boulder_drop[Sand]` | `5 → 1` | Heavy mortar lob burying foes under an `r=36` cascading Sand landslide! |
| **4** | **Mole Shatter** | `burrow_mole`, `crumble_wave` | `5 → 1` | Burrows deep under fortifications and shatters Stone into falling Sand rubble! |
| **5** | **Forge Lance** | `carving_lance`, `on_impact`, `petrify_wave[Metal]` | `7 → 2` | Carves a `14×210` corridor and petrifies the far end (`r=30`) into armoured Metal! |
| **U1** | **Worldforge Citadel** | `cataclysm_charge`, `world_brush[Metal]` | `9 → 3` | Massive armoured Metal freehand painting (`380 px` reach, `560 px` ink, `r=16` cap; `18 px` enemy keep-out)! |
| **U2** | **Tectonic Obliteration** | `obliteration_beam`, `on_impact`, `tectonic_quake` | `12 → 4` | Cuts straight through Metal (`28×380`) and unleashes an `r=64` Metal-shattering earthquake! |

*(Planned future additional preset archetypes — **Jinx** [Chaos Trickster] and **Glacier** [Cryo-Sniper] — will follow the exact same terrain-churn 5+2 pure-cooldown structure.)*

### 3.5 7 Paintable Crafted Items (5 Regular + 2 Legendary, Anvil & Magic Hammer)
*(Full contract: [`docs/handoff/items-spec.md`](./handoff/items-spec.md))*

Each Artificer crafts **7 salvaged jewelry & armor Items** (**5 Regular** in slots `1–5` + **2 Player-Anointed Legendary** in slots `6–7`) and socket ancient Runes into each item; the item casts the spell!

- **Player-Anointed Legendary Swap:** Slots `5` and `6` (UI `6`/`7`) are the two Legendary slots, keeping one consistent HUD dock and keybind layout (`1–5`, `6/E`, `7/R`). Any item template or painted sprite can sit in any slot. Clicking **`★ Make Legendary`** (`btn.craft.toggle_legendary`) swaps a Regular item — template, custom pixels, and Runes together — into the chosen Legendary slot. If a demoted item still carries `ultimate_only` Runes or `> 10` pts, nothing is silently deleted: normal validation errors show alongside a 1-tap **`Strip Apex Runes`** (`btn.craft.strip_apex`) helper.
- **12 Built-In Templates (`kind` `0..=11`, append-only):** Default slot assignments are `0` Signet Ring (S1), `1` Amulet (S2), `2` Gauntlet (S3), `3` Circlet (S4), `4` Pauldron (S5), `5` Mantle (L1/U1), `6` Talisman (L2/U2), plus `7` Brooch, `8` Bracer, `9` Buckler, `10` Lantern, `11` Mask.
- **16×16 Pixel Painter & Cosmetic Format (`SpellbookDoc`, Format 3 `arb3.`):** Players click `btn.craft.paint_item` in Spellcraft to pixel-paint any item at `16×16` using the shared `Codec-1` indexed pixel encoding (`0` transparent, `1..=24` frozen curated palette, `25..=31` seven book custom RGB colors, `≥ 16` opaque pixels). Item art is 100% cosmetic and lives outside `sim::Spellbook`: unpainted default books still write compact Format 2 (`arb2.`), and in online matches `ItemLooks` travels as a validated cosmetic blob referenced by hash.
- **Anvil & Magic Hammer Scene + Rune-Driven Visual Effects:** Inside `screen.spellcraft`, a `128×96` nearest-sampled scene shows the player's own Artificer skin swinging a magic hammer onto an anvil holding the current item — firing `anvil_strike`, bronze sparks, and a glowing rune ring whenever a Rune is socketed or the book is saved. Three zero-storage client-computed channels give every item living feedback derived purely from its Runes: (A) elemental surface aura, (B) `3–6` micro-particles (embers, acid drops, fumes, frost glints, sparks), and (C) modifier/trigger accents (orbiting rune dots, homing ticks, gravity pulse; subtly capped to `≤ 3` pixels in the HUD dock and paused on cooldown).

---

## 4. Painted Levels, Artificer Wardrobe & Portable Profiles

### 4.1 The World Canvas (Level Painter UX)
Making a level feels as playful as *Powder Toy* or *Mario Maker* — playable in 60 seconds, deeply expressive for pixel artists:
- **Tool Strip:** Pencil (`1 px`), Round/Square Brush (`3–32 px`), Straight Line / Plank, Flood Fill, Scatter / Dither Spray, **Mirror-X Symmetry Toggle**, and **Prefab Hazard Stamps** (*Gunpowder Keg*, *Hanging Oil Lantern*, *Acid Vat*, *Crystal Chandelier*, *Bouncy Shroom Cluster*).
- **Live "Test Physics" (`Space`) + `Reset Blueprint` (`Shift+R`):** Unpause falling sand right inside the editor to verify bridges hold and reactions chain, then snap cleanly back to your authored blueprint.
- **Automatic Pixel-Art Polish Layer:** Authors paint raw `MaterialId` pixels; the client renders deterministic 3-tone dither grain, `1 px` rim highlights, under-shadows, inner tunnel occlusion, and wet sheen automatically.

### 4.2 Map Validation & Spawn Rules
Before a custom map saves or shares for PvP, the client-side validator checks:
1. **Spawn Pedestals:** `2` to `6` authored spawns, each with an unobstructed `16 × 22 px` clearance box above `≥ 8 px` of safe solid footing (additional seats in uncapped lobbies place automatically via the respawn scan).
2. **Playable Density:** Solid + Powder coverage between **`12%` and `72%`** of arena area.
3. **Map Metadata:** Title, Author Tag, Background Theme, Gravity Preset (`Normal 1.0×`, `Low-G 0.65×`, `Heavy 1.35×`), Wind Profile (`Calm`, `Gusty`, `Gale`), Default Sudden Death mode, and computed suggested player range (`seats-and-keys-spec.md` §1.4).

### 4.3 Launch Arena Pool (6 Weathered Post-Civilization Ruin Arenas)
1. ***The Drowned Apothecary*** — Sunken stone-and-timber research shelves suspended over twin basins of `Oil` and `Water`, lined with breakable `Crystal` vessels of `Acid` and `HexOoze`.
2. ***Copper Foundry*** — Salvaged conductive `Metal` catwalks, overhead `Water` cooling tanks, and suspended `Gunpowder` hoppers in an ancient smelter hall.
3. ***Obsidian Reliquary*** — Sweeping reflective `Crystal` monolith arches above underground pools — trickshot heaven for mirror bolts and ice-melting floods.
4. ***Gallows Bridges*** — Classic *Worms* ruin spans linked by flammable `Wood` bridges and bioluminescent `BouncyShroom` pads above rising hazards.
5. ***Frozen Caldera*** — A thick `Ice` crust sealing a glowing `Lava` reservoir directly underneath — every blast threatens to turn the floor into a steamy pit!
6. ***Gaslamp Spires*** — Narrow weathered `Stone` obelisk towers, `Snow` caps, howling `Wind`, and high-altitude knockback / grapple comedy!

**Medium arena expansion.** [The Belltower Foundry](playtest/belltower-foundry.md)
adds six spawn points under a clock, with a molten bell above the central
shaft. The side galleries hold breakable cooling tanks. A low shot reaches
the other ledge. A higher arc can break the clapper and empty the bell.

### 4.4 Pixel Wardrobe (Artificer Skins & Focus Cosmetics)
Players pick from 4 **Post-Civilization Runic Artifice** starter archetypes (**Wayfarer**, **Scribe**, **Forger**, **Seer**) or paint their own `16 × 20 px` Artificer across 4 modular layers (`Codec-1` `ars2.` encoding: `0` transparent, `1..=24` frozen curated palette, `25..=31` seven custom RGB colors):
1. **Hat / Headgear (`16 × 10`):** Wide-brimmed nomad hoods, ceramic dust-masks, bronze-trimmed cowls, salvaged rune circlets.
2. **Robe / Cloak (`12 × 12`):** Weathered traveler cloaks with automated 2-frame walk shuffle and hover flutter.
3. **Focus (`10 × 4` held layer, formerly `Wand`):** Rotates toward aim and flares a glowing element-tinted rune tip (salvaged bronze lantern rod, reagent staff, rune-carved baton, relic astrolabe).
4. **Tombstone & Death Poof (`12 × 14` prop + 32-char epitaph):** Drops as a real physical pixel object onto terrain on KO, displaying your custom epitaph!

**Anti-Camouflage Guardrails:** Mandatory `1 px` crisp **Player Rim Outline** (12 hues × 4 pip shapes for uncapped rooms; colorblind-safe palettes available) plus `≥ 40%` core opacity inside the `8 × 12` body region.

### 4.5 Portable Profiles, Honor-System Feats & Sharing (`docs/handoff/profiles-spec.md`)
- **`.artificers` (`ARPF`) Portable Profiles:** Browser persistence (IndexedDB `artificers`) and native desktop files store Spellbooks, Skins, Maps, synced settings, lifetime stats, and honor-system **Runic Feats** (unlocking cosmetic titles & epitaph presets — zero mechanical gates, everything playable from Tick 0).
- **Optional Anonymous Cloud Sync (`Prof-2`):** Opt-in sync via a `160`-bit `ark1-` bearer key (no email/password, QR/link device pairing, deterministic 3-way merge with conflict copies).
- **Zero-Friction Sharing:** Compact share codes (`arb2.` / `ars2.` / `arl1.`), PNG Cartridges, 1-click `.artificers` Share Bundles (`#share=` / short links), Party Auto-Share in lobbies, and device-local `.artreplay` (`ARRP`) match archives with timestamp highlight links (`#r=<id>&t=<tick>`).

---

## 5. Aesthetic Direction, UI, Audio & Game Feel Summary

> **Full Canonical Spec:** See [world-direction.md](./handoff/world-direction.md) and [ui-and-audio-spec.md](./ui-and-audio-spec.md) for exact palette hexes, 28 material ramps, procedural pixel Rune glyphs, Pass B `UiQaId` contracts, `CompactTouch` mobile layout, Desktop Native UX, and audio synthesis/soundtrack details.

- **Visual Identity ("Post-Civilization Runic Artifice"):** Weathered basalt (`#14181F`), patinated iron (`#303C47`), salvaged bronze (`#C49A54`), solar rune-gold (`#F2D086`), sun-bleached limestone (`#EDE5D2`), and luminous ancient turquoise-cyan runes (`#3EEAD8`) against twilight-ruin parallax monoliths (`8–19%` luminance) framed by a subtle `2 px` **Runic Simulator** corner-bracket aperture border. Every Rune carries an original `7×7` (or `9×9` crown-framed Apex) carved pixel glyph, and `SimEvent::Cast` flares a crisp `16×16` / `24×24` rune ring at the Artificer's Focus tip.
- **5+2 Pure-Cooldown HUD & Multi-Platform UX:** Uncluttered perimeter HUD (`≥ 85%` open battlefield on Desktop; `≥ 65%` on phone landscape `CompactTouch`) with 5 Standard + 2 Ultimate spell dock (`1–5`, `6/E`, `7/R`), Swift (`Q`), Hover bar, Lives diamond pips, Wind Vane, Retreat countdown, explicit Fly Relay / P2P / Local transport indicator, non-modal Build Inspection & Cast Log, customizable device-local keybinds (`seats-and-keys-spec.md` §2), `CompactTouch` slingshot/pinch/hold controls (`mobile-spec.md`), and Desktop Native builds for Linux/Windows/macOS (`native-spec.md`).
- **Locked Soundtrack (`ACE Music V1 Flash`) + Procedural SFX:** **ACE Music V1 Flash** (locked by operator 2026-12-12) powers Artificers’ 7-slot warm synth-acoustic, playful-mysterious instrumental soundtrack (`menu`, `match`, `sudden_death`, `victory`, `defeat`, `crafting`, `exploration`, normalized to `-18 LUFS`), paired with the zero-bloat procedural SFX engine (`content/audio.ron`: aggregated fire/acid/blast/lightning foley, carved stone-and-crystal rune UI chimes, `ultimate_cast`, `anvil_strike`, and `respawn_beam`).

---

## 6. LLM-Playable Design Harmony (Multi-Model QA & AI Bots)

Artificers’ Turn-Based and Simultaneous (`WeGo`) modes are designed from the ground up to be played and stress-tested by LLMs and bots through a deterministic headless/online interface (`OBS v3`, [`docs/playtest/rules-primer.md`](./playtest/rules-primer.md)):
- **Structured Observation (`OBS v3`):** Delivers `artificers` (positions, HP, lives in `OBS v4`, stains, danger warnings, relations), `spells` (all 7 slots `1..=5` standard + `6..=7` Ultimates marked `"ult": true`, pure cooldowns `cooldown`/`cd`/`ready`, compact elision for not-ready spells at `brief` `≤ 800` tokens), `swift`, `wind`, `hazards`, `events`, and downsampled semantic material maps.
- **Discrete Turn Plans (`artificers-cli match act` / `artificers-cli join`):** `walk`, `hover`, `move_to`, `wait`, `swift`, and `cast {"slot": 1..=7, "aim_deg", "power", "retreat"}` (plus `{"respawn": [x, y]}` once `Lives` lands on `OBS v4`). `artificers-cli match preview --slot N` lets agents verify trajectories, triggers, and retreat safety deterministically.

---

## 7. Phased Scope & Roadmap

- **Shipped Core Foundation:** `512×288` deterministic falling-sand sim (`SIM_VERSION 13`), all 27+1 materials & chain-reaction overdrive, 5-phase Turn-Based loop, pure-cooldown 5+2 contract (`SB-0`), Fly Relay + H1 live drain handoff + WebRTC P2P fallback, `CompactTouch` Mobile Landscape (`Mob-1..3`), LLM seats (`artificers-cli join`), and automated Desktop + Mobile UI-walking suites.
- **Active Alignment & Feature Waves:**
  - **`SB-1..3`:** 6 Apex Runes (`20..=25`), Neon's locked 5+2 starter books (`Ignis`, `Volta`, `Vial`), `arb2.` unified codec, `OBS v3` + Tactical bot thinning, Pass B `UiQaId` / Runic Artifice UI & 7-slot dock, `Keys-0` binding registry.
  - **`ACE Music V1 Flash` Soundtrack:** 7-slot `-18 LUFS` instrumental soundtrack (`.m4a` web / `.ogg` native) alongside procedural SFX.
  - **`Prof-1` + `Codec-1` + `Nat-0..4`:** Portable `.artificers` (`ARPF`) profiles, `ars2.`/`arl1.` codecs, Runic Feats, and Linux/Windows/macOS Desktop Native builds.
  - **`Lives-1..3` + `Inspect-1` + `Replay-1..3` + `Seats-1` + Map Sizes:** 4 Lives + Pick-Anywhere Respawn, cast numbers, Build Inspection, Cast Log, `.artreplay` (`ARRP`) viewer/library, uncapped players (32-seat relay ceiling), S/M/L + custom map sizes.
  - **`SB-4` / `SB-5` + `Items-1..3`:** Tier 1 (`26..=31`) & Tier 2 (`PhaseStep`, `Boomerang`, `Transmute`, `ShedEcho`, `Vortex`, `OnBounce`) Rune expansions + 7 paintable Crafted Items (`arb3.`, Anvil & Magic Hammer scene, rune-driven item effects).
  - **`Live-1..4` + `WeGo-1..4` + `Prof-2` + Community Gallery:** Live Trial (real-time) & Simultaneous (`WeGo`) play styles, optional anonymous Cloud Sync (`ark1-`, security-reviewed), and Community Gallery.

---

## 8. Game title

**Artificers** is the game. An **Artificer** is a traveler who discovers how to combine ancient
runes into spells. Use the plural title for the game and the singular for one player character.
See the [naming guide](rename-artificers.md) for releases and technical identifiers.

---

## 9. Locked Creative Decisions Summary

1. **Artificers** — Post-Civilization Runic Artifice & The Runic Simulator.
2. **Identity & Loadout:** **Artificers** crafting **5+2 pure-cooldown Spellbooks** (5 Standard + 2 Ultimate + Swift) from ancient **Runes**, cast through **7 Paintable Crafted Items** (5 Regular + 2 Player-Anointed Legendary, forged on an Anvil with a Magic Hammer).
3. **Balance Philosophy (Rule 12):** Wildly OP, chaotic party-game balance celebrating dramatic chain reactions and funny outcomes.
4. **Lives & Modes:** **4 Lives + Pick-Anywhere Respawn** by default; **Uncapped Players** (32-seat relay ceiling) with S/M/L + custom map suggestions; **Turn-Based**, **Live Trial**, and **Simultaneous (`WeGo`)** play styles.
5. **Polymorph & Combat Painting:** **1-Turn Cursed Toad** (`HexOoze`) and dedicated painting Runes (`Material Brush`, `Material Trail`, `Painter's Bridge`) preserving distinct Spellbook identities.
6. **Soundtrack Model:** **`ACE Music V1 Flash`** (7 instrumental slots at `-18 LUFS`, warm synth-acoustic playful-mysterious Runic Artifice direction) paired with procedural SFX.
