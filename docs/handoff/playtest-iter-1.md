# Playtest Iteration 1 — Creative & UX Specification

> Historical record. Preview hostnames use reserved example domains.

**Owner:** Creative Lead (Neon)
**Trigger:** First live human playtest on `https://preview-one.example` (operator + friend: *"the bones are there"*, *"pretty kewl"*)
**Status:** Creative lock — ready for PM commit & track dispatch *(Fable's M1/C4 contract rulings to be appended/linked by PM once received)*

## Design Principles & Sequencing (`AGENTS.md` Rule 11)

1. **Build features first, then work out how to present them simply.**
   - **Wave PI1-A** lands first: **`M1`** (Pure-Cooldown Cast System), **`C4`** (Chain Reaction Overdrive), and **`U1`** (Player Identity).
   - **Wave PI1-B** runs after Wave PI1-A lands: **`U2`** (UI Simplification Pass) simplifies presentation across Title, Lobby, and Match HUD **without cutting or holding back any features**.
2. **Depth is intuitive and optional.**
   - A new player can pick the game up and have fun immediately (zero dead turns, unmistakable `YOU` / `YOUR TURN`, clean defaults).
   - Creative players can still go deep whenever they want (full Spellforge, World Canvas, Pixel Wardrobe, Alchemy Lab, collapsible `Match Rules ▸` drawer, LLM Harness seats, P2P fallback).

---

## Headline Rulings

1. **Player Identity (Zero Confusion From Tick 0):** Carry each seat's `player_color` from the Lobby (`<Name> (You)` + `3 px` colour bar) into the Match HUD roster (real player names + `(You)`, never generic `"Wizard 1"`), add a persistent world-space bouncing **`▼ YOU`** pointer + match/turn-start concentric ring pulse on the local wizard, and style **`YOUR TURN`** with high-contrast `player_color` framing vs muted `<Enemy>'s Turn` + dimmed off-turn wand dock.
2. **Even More Chain Reactions:** Fix three chain-reaction suppressors in `Sim::explode` (`crates/sim/src/sim/ca.rs:943–959` — blasts currently erase liquids inside craters, overwrite `Gunpowder` with `Fire` without queueing secondary detonations, and skip igniting rim `Wood`), boost Acid / Wood / Brimstone / blast reactivity + `CONDUCT_RADIUS`, and add Rube-Goldberg overhead hazard rigs to both starter maps.
3. **Much Simpler UI:** Re-organize **Title** into a 2-tier Play-first hierarchy, tuck Lobby's 4 timer/calamity selects behind a collapsed-by-default **`Match Rules ▸`** toggle, and strip redundant prefixes (`Phase`, `Timer`, `Wind`, `Network`, `WANDS`, `HP`, `Stain`, mana numbers) from the **Match HUD** into one clean top pill + element-accented Wand dock.
4. **Mana Ruling — Drop Mana Completely:** Replace the dual mana + cooldown economy with **pure complexity-derived per-wand cooldowns** (`1–4 pts → 0 CD`, `5–6 → 1`, `7–8 → 2`, `9–10 → 3`) and require every valid spellbook to include **≥ 1 zero-CD wand** (`≤ 4 pts`, Slot 1 on all presets). Eliminates dead turns, Overcast math, and `hud.bar.mana` in one stroke.

---

## Wave PI1-A — Features & Core Feel

### Track M1 — Pure-Cooldown Cast System (`SIM_VERSION` bump)

**Goal:** Eliminate mana lockout / dead turns forever while preserving Spellforge depth through pure complexity-point cooldowns.

#### Exact Mechanics (`crates/sim`)
- **Drop Mana & Overcast from turn/cast flow (`crates/sim/src/sim/turn.rs`, `actors.rs`):**
  - Casting a Primary Wand or Swift Utility no longer checks or deducts `mana`; remove `+25` turn-start regen, `+10` consolation mana, and Overcast self-damage / `±15°` wobble.
  - `SandboxOp::InfiniteMana(bool)` (or renamed per Fable's contract ruling): when enabled in Sandbox, sets all wand & swift cooldowns to `0` (UI label: **`"No Cooldowns"`**).
- **Tighter Complexity → Cooldown Curve (`crates/sim/src/spellbook.rs:34` `wand_cooldown(pts)`):**

| Wand Complexity Points | Cooldown (Turns) | Role |
| :---: | :---: | :--- |
| `1–4 pts` | **`0`** | Always ready every turn (signature / setup / detonator) |
| `5–6 pts` | **`1`** | Every other turn (strong tactical combo) |
| `7–8 pts` | **`2`** | Heavy payload / multi-stage trap |
| `9–10 pts` | **`3`** | Signature finisher / nuke |

- **Anti-Dead-Turn Invariant (`validate_spellbook` in `crates/sim/src/spellbook.rs`):**
  - Add `SpellbookError::NoZeroCdWand`: a Spellbook is invalid unless **at least one of its 4 wands has `pts <= 4` (`0`-turn cooldown)**.
  - Maps in `crates/ui/src/model/forge.rs` to **`err.forge.no_zero_cd`** (`FixedId`, whole-book error, message: `"At least one wand must be 4 points or fewer (0-turn cooldown)"`).
- **Starter Spellbooks (`content/spellbooks/*.ron`):**
  - **Ignis** (`content/spellbooks/ignis.ron`, `19/28 pts` — unchanged order):
    - `[1] Ember Dart` (3 pt → **0 CD**)
    - `[2] Oil Pitcher` (3 pt → **0 CD**)
    - `[3] Brimstone Mortar` (9 pt → **3 CD**)
    - `[4] Napalm Brush` (4 pt → **0 CD**)
    - `[Q] Gust Wave` (**1 CD**)
  - **Volta** (`content/spellbooks/volta.ron`, `23/28 pts` — **swap Slots 1 & 3** so Slot 1 is a 0-CD bread-and-butter):
    - `[1] Frost Prism` (3 pt → **0 CD**)
    - `[2] Rainmaker` (5 pt → **1 CD**)
    - `[3] Chain Bolt` (5 pt → **1 CD**)
    - `[4] Thunderhead` (10 pt → **3 CD**)
    - `[Q] Blink Step` (**2 CD**)
  - **Vial** (`content/spellbooks/vial.ron`, `15/28 pts` — unchanged order):
    - `[1] Floor-Eater` (2 pt → **0 CD**)
    - `[2] Miasma Canister` (5 pt → **1 CD**)
    - `[3] Volatile Gel` (6 pt → **1 CD**)
    - `[4] Pilot Light` (2 pt → **0 CD**)
    - `[Q] Cleanse Splash` (**2 CD**)

#### UI, Agent & QA Contract Impacts (M1)
- **Removed `UiQaId`:** `hud.bar.mana`.
- **Added `UiQaId`:** `err.forge.no_zero_cd` (`FixedId`, `Role::Error`, exercised in `suite_c_spellforge.json` or unit test).
- **Retained / updated `UiQaId`s:**
  - `btn.hud.wand.<0..3>`: drop `{cost}m` from `value` — show `""` (or `"ready"`) when ready, `"CD: {cd}"` when on cooldown.
  - `readout.forge.wand_stats`: show `"cooldown {cd} · trigger depth {triggers}"` (no mana or overcast risk).
  - `toggle.sandbox.inf_mana`: keep ID (or rename per Fable); display label **`"No Cooldowns"`**.
  - `badge.hud.overcast_warn`: keep ID for cooldown-rejection feedback (`"Wand N is on cooldown for X turns"`) or rename to `badge.hud.cast_warn` per Fable's contract call.
- **Agent / Harness (`crates/agent/`):** remove mana gating and Overcast planning from bots & `Observation` (or freeze `mana: 100` for schema compatibility per Fable's ruling).
- **Suites & Replays:** update `tests/ui/suite_c_spellforge.json`, `tests/ui/suite_f_match_hud.json`, `tests/ui/real/*`, and re-record `tests/replays` after `SIM_VERSION` bump.

#### Acceptance Criteria (M1)
- Every starter spellbook and any valid custom spellbook always has at least one castable wand on every `Action` turn (zero dead turns across a 50-match bot soak).
- `validate_spellbook` rejects a 4-wand book where all 4 wands are `≥ 5 pts` and surfaces `err.forge.no_zero_cd` in Spellforge.
- `hud.bar.mana` is gone from `UiSnapshot` and screen; Wand cards and Spellforge readouts show zero mana text.
- Headless Suites A–F, `cargo nextest`, and INV-1/INV-2 cross-target determinism pass.

---

### Track C4 — Chain Reaction Overdrive (`SIM_VERSION` bump)

**Goal:** Make every shot threaten dramatic, readable *Noita*-style domino chains while staying 100% deterministic and within the `≤ 4 ms` worst-case CA tick budget (tech §2.9).

#### 1. Fix 3 Chain-Reaction Suppressors (`crates/sim/src/sim/ca.rs`)
Current `Sim::explode` (`ca.rs:915–968`) silently deletes liquids inside craters (`hardness: 0 <= b.power`), overwrites `Gunpowder` with `Fire` without detonating it, and leaves rim `Wood` unlit. Update `Sim::explode`:
1. **Secondary Gunpowder Detonations:** When an explosion touches a cell with `info.explosive` (`Gunpowder`), clear it to `Fire` (`t.flags.burning_as`) **and** when `(rr & 3) == 0` (1 in 4 explosive cells, deterministic via `cell_rng`), enqueue a secondary `Effect::Explode { x: xx, y: yy, blast: gunpowder_cell_idx, impulse_pct: 100, crater_pct: 100, by }` (bounded naturally by `EFFECT_QUEUE_CAP = 4096` and `EFFECTS_PER_TICK = 16`).
2. **Preserve & Ignite Liquids Inside Blasts:** Inside the crater loop, do **not** overwrite `Phase::Liquid` cells with `Air`:
   - If the liquid has a `burn` block (`Oil`), set `CellFlags::BURNING` (`apply_flag(t, &mut c, FlagOp::Set(CellFlags::BURNING), rr)`).
   - If non-flammable (`Acid`, `Water`, `Slime`, `ArcaneFlux`, `HexOoze`), leave intact (or optionally displace into nearby `Air` on the rim) so breaking a Crystal flask/vat pours its entire liquid payload downward instead of deleting it.
3. **Rim Ignition & Falling Embers:**
   - Extend an outer ignition pass over `rad < d <= rad + 2`: any cell with `info.burn.is_some()` (`Wood`, `BouncyShroom`, `Brimstone`, `Oil`) receives `CellFlags::BURNING` with `60%` deterministic probability (`(rr & 0xFFFF) < 39322`).
   - On crater-rim `Air`/cleared cells (`d2 > inner`), spawn falling **`Ember`** (instead of short-lived upward `Fire`) on 1 in 6 cells (`rr.is_multiple_of(6)`), raining igniters onto oil pools, bridges, and kegs below.
4. **Longer Electrical Chains:** Raise `CONDUCT_RADIUS` (`ca.rs:51`) from `90` → **`120 px`** (keep `FLOOD_CAP = 4096`).

#### 2. Reactivity, Blast & Payload Tuning (`content/*.ron`)
- **`content/reactions.ron`:**
  - Acid erosion: `Acid + Stone` `p: 0.01 → 0.04`; `Acid + Dirt` `0.06 → 0.14`; `Acid + Wood` `0.06 → 0.14`; `Acid + Metal` `0.20 → 0.30`.
  - Wood fire spread: `Wood + Igniter` `0.03 → 0.07`; `Fire + Wood` `0.30 → 0.45`; `Ember + Wood` `0.10 → 0.22`.
  - Brimstone: `Fire + Brimstone` `0.50 → 0.75`; add `Reaction(a: Mat(Ember), b: Mat(Brimstone), p: 0.40, b_flag: Set(BURNING), sfx: fire)`; update `Brimstone + Water` `spawn: [(Steam, Above, 0.50), (ToxicGas, Above, 0.25)]`.
- **`content/materials.ron`:**
  - `Acid.aux`: `Budget(4)` → **`Budget(6)`** (reliable floor-breaching holes).
  - `Wood.burn.ticks`: `(180, 255)` → **`(110, 180)`** (bridges & hanging ropes snap in ~2–3 s during `CHAOS_RESOLUTION`).
  - **Keep** `Fire` & `Ember` `contact_damage.turn_cap: Some(20)` so fire burns feel lethal via combos without cheap off-turn spikes.
- **`content/blasts.ron`:**
  - `gunpowder_cell`: `radius: 4 → 6`, `power: 60 → 80`, `damage: 6 → 8`, `impulse: 2.0 → 2.8`.
  - `gas_flash`: `radius: 4 → 7`, `power: 20 → 45` (breaks `Crystal` flasks `hardness: 30` & `Wood` `hardness: 40`), `damage: 10 → 14`, `impulse: 2.5 → 4.0`.
  - `bomb`: `radius: 9 → 11`, `impulse: 4.0 → 4.8`.
- **`content/modules.ron`:**
  - `flask.stats.cells`: `90 → 115`.
  - `material_brush.stats.cells`: `110 → 130`.
  - Keep `DIRECT_CAP = 45` in `spell.rs`.

#### 3. Rube-Goldberg Hazard Upgrades on Both Starter Maps (`content/levels/`)
All spawns MUST remain `LevelReport::ok()` (`16×22` Air clearance, `8 px` non-hazard/non-explosive footing, 12–72% density, mirrored spawn order):
- **`content/levels/drowned_apothecary.png`:**
  1. Add **2 central hanging Wood chandelier shelves** in the upper-center sky (`x ≈ 190..230` & `282..322`, `y ≈ 72`) suspended from the ceiling by thin `2 px` Wood ropes, each holding a **Gunpowder Keg (`6×6` Wood casing + Gunpowder core) + Crystal Acid Vat + Crystal Oil Flask** poised above the central pillar & lower shelves.
  2. Add **1 Gunpowder Keg** on the inner edge of each mid-tier wooden shelf (clear of spawn clearance boxes) so fire running along a shelf detonates the keg and drops anyone on it into the Oil-over-Water basin.
  3. Run thin **`Metal` conductive rails** down both sides of the central stone pillar into the twin Water/Oil basins so `Chain Bolt` / `Thunderhead` on the central deck electrifies both pools.
  4. Place a small **Brimstone powder mound** on the center stone deck between the two Wood blocks (igniting or dousing it vents explosive `ToxicGas` right into mid-map).
- **`content/levels/gallows_bridges.png`:**
  1. Upgrade the central gallows into a **triple-threat rig**: a `Wood`-rope **Oil Lantern + Acid Vat** hanging directly above a **Gunpowder Keg** perched on the center stone deck (clear of spawn footing).
  2. Relocate the buried inner-spire gunpowder crates up onto **visible, hittable ledges** at the bridge-to-spire junctions so errant shots trigger bridge collapses.
  3. Hang **2 Crystal Acid Vats** on thin `Wood` ropes above the outer rope bridges + link the hanging Water troughs to the spire caps with thin **`Metal` chains** for Volta shock traps.

#### Acceptance Criteria (C4)
- New CA scenario fixtures under `tests/ca/` prove: (a) a `bomb` hitting a Gunpowder keg triggers secondary explosions; (b) a `bomb` shattering a Crystal Oil flask leaves burning Oil (not empty Air); (c) a `bomb` shattering a Crystal Acid vat spills Acid downward; (d) a `bomb` hitting a Wood plank ignites the cut ends and sheds falling Embers.
- Both starter maps pass `LevelData::validate()` with zero warnings.
- 100-match headless bot soak completes with 0 invariant violations (`INV-1`..`INV-9`), worst-case tick time within tech §2.9 (`≤ 4 ms` target, `≤ 6 ms` hard cap), and `tests/replays` re-recorded cleanly.

---

### Track U1 — Player Identity (Canvas + Lobby + HUD, Presentation-Only)

**Goal:** A first-time player knows **which wizard is theirs and whether it's their turn** from tick 0 of Round 1 with zero guesswork.

#### 1. Lobby → Match Colour Bridge (`crates/ui/src/model/lobby.rs`, `crates/client/src/ui_view/view.rs`)
- Each seat row's `btn.lobby.team.<idx>` renders with a **`3 px` left accent bar** and team-label text in `render.ron` `player_colors[seat % 6]` (`#46E0D8` Cyan, `#F0A53A` Amber, `#E85D75` Rose, `#A6E854` Lime, `#C084FC` Violet, `#F8FAFC` Ivory).
- Append **`" (You)"`** to the local player's seat display name in the lobby row (e.g. `Morgana (You)`).

#### 2. World-Space Diegetic `YOU` Pointer & Turn Pulse (`crates/client/src/sprites.rs`, `crates/client/src/juice.rs`)
- Determine the local human seat(s) (`local_seat`, respecting hot-seat where the active human seat is local).
- **Persistent `YOU` Tag:** On each living local wizard, render a crisp pixel-outlined **`▼ YOU`** label (`Pixelify Sans 11 px`, face in `player_color`, `1 px #090A0F` outline, anchored `6 px` above the hat tip / diamond pip):
  - **Round 1 (all turns) AND whenever `is_local_turn` (`TurnIntro` / `Action`):** `100%` opacity, smooth vertical bounce `±2 px` at `2.5 Hz`.
  - **Enemy Turns (Round 2+):** compact **`YOU`** (no chevron), `55%` opacity, stationary — keeps your wizard trackable through explosions without stealing focus from the enemy.
- **Concentric Ring Pulse:** Spawn a `1.0 s` expanding `1 px` circle ring (`radius 10 → 28 px`, `player_color`, alpha `0.9 → 0.0`) centered on the local wizard at **match start (tick 0)** AND on every local **`TurnIntro`** entry.
- **Active Caster Footlight:** Subtle soft radial lantern glow (`player_color` at `25%` alpha, radius `14 px`) beneath the active wizard's boots while they are acting.

#### 3. Top-Left Match Roster (`crates/ui/src/lib.rs`, `crates/ui/src/model/hud.rs`, `crates/client/src/play.rs`, `crates/client/src/ui_view/view.rs`)
- Extend `HudWizard` (client/ui contract only, no sim change) with `name: String`, `seat: Option<SeatId>`, `is_local: bool`, `is_active: bool`.
- Render each wizard row in the top-left HUD with:
  - `3 px` left accent border in `player_color` (`2 px` brighter glow + leading `▸` when `is_active`).
  - Real name (`Morgana (You)`, `Hecate`), colored in `player_color` (never `"Wizard 1"` / `"Wizard 2"`).
  - Numeric HP (`120`) + slim micro HP bar (`48 × 4 px`, `player_color` shifting crimson `≤ 25%` HP) + single dominant stain pill (`Burning`, `Corroding`, etc., no `"HP"` or `"Stain"` prefix words).

#### 4. Unmistakable `YOUR TURN` vs Enemy Turn Contrast (`crates/ui/src/model/hud.rs`, `crates/client/src/ui_view/view.rs`)
- **Turn Banner (`hud.banner.turn`):**
  - **`YOUR TURN`:** `2 px` border in local `player_color`, panel fill tinted `player_color` at `14%` alpha, bright `player_color` / `#E4C07A` text (`"YOUR TURN"`), plus a brief `0.9 s` upper-center **`"YOUR TURN!"`** callout banner on local `TurnIntro` entry.
  - **Enemy Turn:** Always display **`"<EnemyName>'s Turn"`** (e.g. `"Hecate's Turn"` — keep `"Enemy Turn"` only as fallback when seat name is empty; check Suite F assertion below!), muted `#2B3042` border, subdued `#9CA3B8` ash text.
  - **Off-Turn Wand Dock Dimming:** When `!my_turn()`, dim the bottom wand dock to `40%` opacity so the player instantly knows they are watching, not aiming.
- *Suite F note:* `tests/ui/suite_f_match_hud.json:66` waits for `hud.banner.turn == "Enemy Turn"` — keep `UiNode.value` as `"Enemy Turn"` when `a.team != m.team` in headless `UiModel` (OR update line 66 to `value_contains: "Turn"`), while displaying `<EnemyName>'s Turn` in the UI view via `UiNode.label` or updated Suite F! Easiest zero-breakage path: update `suite_f_match_hud.json:66` to `{"wait": {"until": {"node": "hud.banner.turn", "value_contains": "Easy Bot"}}}` so real names appear cleanly everywhere!

#### Acceptance Criteria (U1)
- Before/after screenshots (`1280×720`, host + guest perspectives, Turn 0 when opponent moves first AND when local player moves first) prove an observer can identify the local wizard and whose turn it is in `< 0.5 s`.
- Zero sim changes; all existing UI suites pass.

---

## Wave PI1-B — UI Simplification Pass (After PI1-A Merges)

### Track U2 — Ruthless UI Declutter (Title, Lobby, Match HUD)

**Goal:** Strip visual noise and present every feature simply, keeping all advanced capabilities 1 click away (`AGENTS.md` Rule 11). Depends on **M1** (mana removal) and composes cleanly on top of **U1**.

#### 1. Title Screen (`screen.title`) — 2-Tier Play-First Hierarchy
**Files:** `crates/client/src/ui_view/{layout,view}.rs` — **zero `UiQaId` changes!**
- **Tier 1 — Play Block (left rail top, clean framed card):**
  1. **`btn.title.quick_duel`:** Full-width hero CTA (`2 px` `#E4C07A` brass border, larger `1.25×` label `"Quick Duel"` + muted caption `"vs Bot"`).
  2. **`btn.title.create_room`** + **`btn.title.join_room`:** Placed **side-by-side** in a 2-column row directly below `Quick Duel` (immediate "Online" pairing).
- **Tier 2 — Workshop (below a `1 px #2B3042` hairline divider, compact 2×2 grid):**
  - `btn.title.spellforge` (`"Spellforge"`), `btn.title.world_canvas` (`"World Canvas"`), `btn.title.wardrobe` (`"Wardrobe"`), `btn.title.sandbox` (`"Alchemy Lab"`). Smaller `0.9×` padding and muted slate border so they never compete with Play.
- **Top-Right Utility Pair:** Move `btn.title.settings` (`"Settings"`) into the `topright` region beside `btn.global.mute`.
- **Bottom-Right:** Keep `badge.title.profile_preview` compact (`Occultist-1234 · Ignis`).

#### 2. Lobby (`screen.lobby_room`) — Clean Defaults + Collapsible `Match Rules`
**Files:** `crates/ui/src/{ids/registry.rs,model/lobby.rs}`, `crates/client/src/ui_view/{layout,view}.rs`, `tests/ui/suite_b_lobby.json`
- **Slim Top Bar:**
  - `Lobby` | `Room SA3JQ2` + `Copy Link` | compact transport badge: **`Relay 24ms`** / **`Relay —`** (cyan), **`P2P 44ms`** / **`P2P —`** (amber), **`Local`** (slate) — drop verbose `(WebSocket)` and `(WebRTC)` parentheticals and `"Transport"` prefix! *(Keep `"Fly Relay"` / `"P2P"` in `UiNode.value` if Suite B asserts `value_contains`, or display shortened text in `view.rs` `value_text()` so Suite B passes untouched!)*
- **Cleaner Seat Rows (`players`):**
  - Strip `"Preset: "` prefix from displayed built-in book names (`Ignis`, `Volta`, `Vial` instead of `Preset: Ignis` — display-only transform in `view.rs` keeps Suite B option strings intact!).
- **Right Panel (`settings`) — Collapsible `Match Rules`:**
  - Always visible at top: **`select.lobby.map`** (`Map`) and (only when ≥1 `LlmHarness` seat is present) **`select.lobby.llm_think`** (`LLM Think Time`).
  - Add **`btn.lobby.toggle_rules`** (`FixedId`, `Role::Toggle`, default `false` / collapsed):
    - Collapsed label/value: **`"Match Rules ▸"`** + muted 1-line summary `"20s turn · 3s retreat · Lava Tide Rd 8"` (live-updated from `LobbyState.config`).
    - Expanded (`selected == true`): **`"Match Rules ▾"`**, revealing `select.lobby.turn_timer`, `select.lobby.retreat_timer`, `select.lobby.sudden_death`, and `select.lobby.sd_round` underneath.
  - Update `tests/ui/suite_b_lobby.json` to click `btn.lobby.toggle_rules` before selecting `turn_timer` / `retreat_timer` / `sudden_death` / `sd_round`.
- **Bottom Action Bar:**
  - Left side (subtle secondary): `Edit Spellbook`, `Edit Wizard`.
  - Right side (clear action hierarchy, `margin-left: auto`): prominent **`Ready`** toggle → hero brass **`Start Match`** CTA → muted `Leave`.

#### 3. Match HUD (`screen.match_hud`) — ≥ 90% Open Battlefield
**Files:** `crates/client/src/ui_view/{layout,view}.rs`, `crates/ui/src/model/hud.rs`
- **Top-Center Single Turn Pill (`top` region):**
  - Strip all literal field-name chrome (`"Phase"`, `"Timer"`, `"Wind"`, `"Network"`):
  - Normal (`Action`/`TurnIntro`/`Chaos`/`TurnResolve`): **`YOUR TURN`** · **`18s`** `|` **`Rd 2`** `|` **`← 0.4`** (or **`→ 0.4`** / **`· Calm`** for `0.00`).
  - During `Retreat`: pill border & text shift to **`noir.amber_warn` (`#F0A53A`)** → **`RETREAT! 2.4s`** (absorbs `hud.bar.retreat` cleanly into the top pill or keeps slim amber bar right under it without double-text).
- **Top-Right Corner (`pause` region):**
  - `Pause` button + subtle `10 px` ash `hud.net.transport` readout (`Relay 24ms` / `P2P 44ms`, hidden visually in `Local` while kept in `UiSnapshot`).
- **Bottom Dock (`dock` + `bars` regions):**
  - Add `hud.dock.wands` label to `QA_ONLY` (removes redundant `"WANDS"` word beside the cards).
  - `hud.bar.mana` is already removed by M1; only one sleek centered **`Hover`** bar (`160 × 6 px`, amber-brass `#E4C07A` fill) sits directly above the 4 Wand cards + `[Q]` Swift card.
  - **Wand Cards (`btn.hud.wand.0..3`) & Swift (`btn.hud.utility`):**
    - Clean 1-line compact cards: `[1] Ember Dart` (ready) / `[3] Brimstone Mortar · CD 2` (dimmed on cooldown).
    - **`3 px` left accent stripe** in each wand's resolved V1 element colour (`#FF8C24` Fire, `#A66BFF` Oil, `#F0A53A` Bomb, `#80FF33` Acid, `#7DF2FF` Electric, `#8CC2DC` Ice, etc.) so players recognize spells by colour + number without reading!

#### Acceptance Criteria (U2)
- Full headless + Playwright browser Suites A–F pass with 100% UI-2 coverage (zero unplaced nodes, zero layout overlaps/clipping at `1280×720` and `1920×1080`, zero console errors).
- Before/after screenshots of Title, Lobby (collapsed + expanded `Match Rules`), and Match HUD (`YOUR TURN`, `Retreat!`, `Enemy Turn`) delivered to Creative Lead (Neon) for visual GO.

---

## Summary of `UiQaId` & Contract Changes (For Fable & PM)

| Change | Track | Details |
| :--- | :---: | :--- |
| Remove `hud.bar.mana` | M1 | Mana system retired in favour of pure per-wand cooldowns |
| Add `err.forge.no_zero_cd` | M1 | Enforces ≥ 1 wand with `≤ 4 pts` (`0` CD) per spellbook |
| Keep / relabel `toggle.sandbox.inf_mana` | M1 | Label `"No Cooldowns"` (or rename ID if Fable prefers) |
| Keep / rename `badge.hud.overcast_warn` | M1 | Used for cooldown rejection notice (`badge.hud.cast_warn` optional) |
| Extend `HudWizard` | U1 | Add `name`, `seat`, `is_local`, `is_active` (UI crate only) |
| Add `btn.lobby.toggle_rules` | U2 | Collapsible `Match Rules ▸` drawer in Lobby (collapsed by default) |
| `SIM_VERSION` bump | M1 + C4 | Recommend single combined `10 → 11` bump across M1 + C4 if merged sequentially before re-recording `tests/replays` |

*(Fable's contract rulings for M1 & C4 — including `Act::Cast.overcast`, `HudFacts`/obs mana fields, and `Sim::explode` secondary-blast throttle caps — will be linked/appended here by PM prior to M1/C4 merge.)*

## Fable's rulings (2026-12-12) — binding for M1 and C4
See tech-architecture §3.2, §3.4, §3.5, §5 and the INV table (commit after b8bd5c2). In short:
- **M1:** delete mana everywhere (no deprecation): `Wizard.mana`, `WandCost.mana`, `ModuleProps.mana`, utility
  mana, `RejectReason::NotEnoughMana`, `SimEvent::Cast.overcast`, `ShotPreview.overcast`, Overcast damage
  variants, `MANA_*`, consolation mana. **Remove `overcast` from `Act::Cast` and bump PROTO_VERSION.**
  `SandboxOp::InfiniteMana` → `NoCooldowns` (same tag). Obs wand = `{…, "cooldown": n, "cd": left, "ready": bool}`.
  Test `NoZeroCdWand` as `wand_cooldown(pts) == 0`; new **INV-12**: in Action the active wizard has a cd-0 wand
  unless a status forbids casting. Every shipped book must pass (content test); the client re-validates stored
  books and falls back to the default. `content` rejects a utility with `cooldown_turns: 0`.
- **C4:** chains terminate structurally (`content` rejects a blast whose debris or halo is explosive); secondaries
  inherit `by` and run full-size; queue drops stay deterministic (an unqueued cell still becomes Fire). **Liquids
  stay in place (no scatter)**; set BURNING via `apply_flag`, only on materials with `burn` props. **No material
  names in the sim:** `Blast.ignite_pct`, `Blast.halo_spawn: Some((mat, one_in))`, `flags.chain_blast`, each
  decision from its own `rr` bits, integer percentages. Required fixture: a 64×64 gunpowder block detonated by a
  bomb, reporting max tick time, max queue length, ticks to drain and damage to a wizard 10 px away
  (+ `rustc --version`).
- **One SIM_VERSION bump 10 → 11** shared by M1 and C4 if they merge back to back with no deploy between; the
  corpus is re-recorded once, after the second merge.

## Neon decisions (2026-12-12) — binding for M1 and C4
1. **UI strings & ids (M1):**
   - **`SpellbookError::NoZeroCdWand`:** `err.forge.no_zero_cd` (`FixedId`, `Role::Error`), message: "At least one wand must be 4 points or fewer (0-turn cooldown)".
   - **Sandbox toggle:** rename `toggle.sandbox.inf_mana` → **`toggle.sandbox.no_cooldowns`** (`FixedId`, `Role::Toggle`), label **"No Cooldowns"**.
   - **`hud.bar.mana`:** removed outright.
   - **`badge.hud.overcast_warn`:** rename to **`badge.hud.cast_warn`** (keeps UI-3 "zero silent failures" for cooldown-locked cast rejections like "Wand N is on cooldown for X turns").
2. **Chain-blast damage cap (C4):** no cap up front. Evaluate with C4's 64×64 gunpowder fixture + 100-match bot soak; add a cap or tune `gunpowder_cell.damage` only if real map kegs (6×6) prove unfairly one-shot.
3. **Per-wizard cooldown ticking:** confirmed as-is (each wizard has its own wands and cadence).
4. **Passing a turn:** does nothing extra (cooldowns tick down by 1 as usual).
