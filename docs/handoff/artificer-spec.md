# Artificer, Spells and 5+2 Spellbooks: contract spec

Author: Fable (technical designer, `b08eb958`), 2026-12-12, with Neon's (`ae3cb452`) numbers,
modules and starter books. Status: **locked for `SB-0`; nothing built.**

## 0. Decisions this spec implements

Operator (via the Concierge and the lead, 2026-12-12):

1. **No "wand".** The character is an **Artificer** (was "wizard"). A **spellbook** is the set of
   spells a player brings; players **craft** spells. The editor screen is **Spellcraft** (was
   Spellforge).
2. **Five standard spell slots and two Ultimate slots** (was four wands), plus the Swift utility.
3. **Ultimate slots get improved modifiers and exclusive effects** that standard slots cannot use.
4. **This lands before `Prof-1`**, so saved spellbooks and `.runebreak` files are born 5+2.

5. **The title is Runebreak** (`runebreak.fly.dev`). The rename from Brimstroke lands with
   SB-0..SB-3; the names are in §12.

Settled between Fable, Neon and the PM:

- Neon's numbers (§2) are final. Cooldowns and costs are tuned for AGENTS rule 12.
- Old `bsb1.` share codes, and every other `bs*` code, are refused with a message. There is no
  converter (lead). One exception, `bsl1.` map codes, is read but never written (§12).
- `UiQaId`s are renamed with no aliases, and the `forge` namespace becomes `craft` (PM).

What has to be frozen before `Prof-1` is only the **shape**: 5+2 slots, one versioned spellbook
byte form (§4) and append-only ids. The Ultimate catalogue and every number in §2 can change later
without a migration.

| Old word | New word | Where the old word may remain |
| :--- | :--- | :--- |
| wand | spell (the chain of modules), slot (its index) | finished handoffs, QA reports, status history |
| wizard | Artificer | same |
| Spellforge | Spellcraft | same |
| Wardrobe "wand" layer | Focus | the skin byte layout is unchanged (§7) |

## 1. Data shape (`sim`)

```rust
pub const STANDARD_SLOTS: usize = 5;
pub const ULTIMATE_SLOTS: usize = 2;
pub const SLOTS: usize = 7;                 // slot 0..=4 standard, 5..=6 Ultimate

pub struct Spellbook {
    pub name: String,                       // 1–20 chars, not used by the sim
    pub spells: [SpellRef; 5],
    pub ultimates: [SpellRef; 2],
    pub swift: UtilityId,
}
pub struct SpellRef(pub Vec<ModuleRef>);    // was WandRef; ModuleRef is unchanged
impl Spellbook {
    /// The spell in flat slot 0..=6 and whether that slot is an Ultimate.
    pub fn slot(&self, slot: u8) -> Option<(&SpellRef, bool)>;
}
pub struct ModuleProps { /* … */ pub ultimate_only: bool }   // RON: `ultimate_only: true`, default false
pub const fn spell_cooldown(pts: u16, ultimate: bool) -> u8;
```

- **Two fields, one index space.** `spells` and `ultimates` make 5+2 a fact of the type. Everything
  that indexes a spell (`Act`, cooldowns, events, observations, the HUD) uses the flat `slot`
  0..=6. The postcard bytes equal those of a `[SpellRef; 7]`.
- **One meaning for `slot`.** In errors, events and inputs `slot` is the spell index. A module's
  position inside a spell is `pos` (the field called `slot` today).
- **No per-spell name in the format.** Spell names are derived (catalog match, else an automatic
  name), as today. This keeps seven more free-text strings out of lobbies and the gallery. If it is
  wanted later, a new spellbook format adds it without loss (§4).
- **Swift** is unchanged: one `UtilityId`.

## 2. Rules (`validate_spellbook`, Neon's final numbers)

`validate_spellbook(tables, book) -> Result<[SpellCost; 7], Vec<SpellbookError>>`.

| Rule | Standard slot 0..=4 | Ultimate slot 5..=6 |
| :--- | :--- | :--- |
| Modules | 1–5 | 1–5 |
| Grammar | `Cast := Modifier* Delivery (Trigger Cast)?`, so ≤ 2 triggers | same |
| Points per spell | ≤ 10 | ≤ 20 |
| Shared budget | the five standard spells total ≤ 35 | not counted |
| `ultimate_only` module | rejected | allowed, not required |
| Cooldown (turns) | 1–4 → 0, 5–6 → 1, 7–8 → 2, 9–10 → 3 | ≤ 10 → 3, 11–15 → 4, 16–20 → 5 |
| Direct damage cap per cast | 45 | 65 |

- **Every slot is filled.** An empty spell is `ModuleCount`, as today.
- **There is no whole-book cap.** The most a book can hold is 35 + 2 × 20 = 75 points.
- **Zero-cooldown guarantee:** at least one *standard* spell has `spell_cooldown(pts, false) == 0`
  (≤ 4 points). Ultimates never reach 0. INV-12 reads: the active Artificer always has a standard
  slot at cooldown 0. INV-5's cooldown bound becomes `MAX_COOLDOWN = 5`.
- **Opening lockout** (Q4F's rule, unchanged): outside Sandbox, every spell whose base cooldown is
  3 or more starts the match on cooldown 1. Every Ultimate therefore opens on cooldown 1 and is
  available from that Artificer's second turn.
- **Copies:** the clamp in `sim/spell.rs` rises from 3 to 5. Copies do not multiply inside one
  cast: a later `Copies` modifier replaces an earlier one. The direct cap is split across copies,
  so a five-copy Ultimate deals at most 13 direct damage per copy (Neon: intended; the chain
  reactions carry the rest).
- A payload cast after a trigger uses the caps of the slot it was cast from.

Constants: `SPELL_MAX_MODULES = 5`, `SPELL_MAX_PTS = 10`, `ULTIMATE_MAX_PTS = 20`,
`BOOK_MAX_PTS = 35` (standard spells only), `MAX_TRIGGERS = 2` (still pinned by the compile-time
assertion, because the module cap did not move), `MAX_COOLDOWN = 5`.

Errors:

| `SpellbookError` | UI id |
| :--- | :--- |
| `ModuleCount { slot, count }`, `UnknownModule { slot, pos }`, `BadMaterial { slot, pos }` | as today, under `err.craft.*` |
| `SpellOverBudget { slot, pts }` (was `WandOverBudget`; also an Ultimate over 20) | `err.craft.spell_over_budget` |
| `BookOverBudget { pts }` (standard total over 35) | `err.craft.book_over_budget` |
| `MissingDelivery { slot }`, `Grammar { slot, pos }` | `err.craft.missing_delivery`, `err.craft.bad_order` |
| `NoZeroCdSpell` (was `NoZeroCdWand`) | `err.craft.no_zero_cd` |
| `UltimateOnlyInStandardSlot { slot, pos }` (new) | `err.craft.ultimate_only` |
| `UnknownUtility` | as today |

## 3. Ultimate modules and starter books (Neon)

**Ultimates are data, not hidden scaling.** An improved modifier is an ordinary modifier module
marked `ultimate_only`, with bigger numbers in the existing `mods` vocabulary. An exclusive effect
is an `ultimate_only` delivery, behaviour or blast. Standard modules are not scaled by slot: the
player would not see that in the crafting palette, and preview, bot and observation would each
need a special case.

Six modules, appended to `content/modules.ron` at indices 20..=25 (the file holds 20 today). All
are `ultimate_only: true`.

| Index | Id | Kind | Pts | Definition |
| :--- | :--- | :--- | :--- | :--- |
| 20 | `cluster_nova` | Modifier | 4 | `mods: [Copies(5), SpreadDeg(36), DamagePct(55), CellsPct(65)]` |
| 21 | `cataclysm_charge` | Modifier | 4 | `mods: [CraterPct(175), ImpulsePct(185), DamagePct(130)]` |
| 22 | `abyssal_homing` | Modifier | 3 | `mods: [Bounces(5), DamagePct(115)], behaviours: [Homing(radius: 170)]` |
| 23 | `brimstone_wake` | Modifier | 3 | `param: Material([Lava, Acid, Gunpowder, Oil, Fire]), behaviours: [Trail, Dig]` |
| 24 | `meteor_orb` | Delivery(Lob) | 4 | `stats: (damage: 30, speed: 7.0, gravity_pct: 110, wind_pct: 40, blast: "meteor", bounces: 0)`; new `blasts.ron` row `meteor`: radius 15, power 95, damage 28, impulse 6.0 |
| 25 | `alchemical_deluge` | Delivery(Flask) | 4 | `param: Material([Water, Oil, Acid, Lava, Brimstone, Gunpowder, ArcaneFlux, HexOoze])`, `stats: (damage: 10, speed: 6.5, gravity_pct: 110, wind_pct: 80, cells: 240)` |

Every primitive named here exists in `content::schema` today except `Copies` above 3 (§2). Not
checked: that `content` compile accepts Lava as a flask material, `Trail` together with `Dig` on
one module, and `Copies` on an Arc delivery. `SB-1` settles these when it compiles the books.

Starter books (standard total / 35; Ultimate points → cooldown). Neon's full slot lists for the
standard spells go into `docs/creative-design.md`; the Ultimates are:

| Book | Standard | U1 | U2 |
| :--- | :--- | :--- | :--- |
| Ignis (`gust_wave`) | 28: Ember Dart 3, Oil Pitcher 3, Powder Brush 7, Cinder Mine 6, Brimstone Mortar 9 | **Hellfire Deluge** 14 → 4: `cataclysm_charge, meteor_orb, on_impact, alchemical_deluge[Lava]` | **Powder Keg Barrage** 11 → 4: `cluster_nova, flask[Gunpowder], on_impact, lobbed_bomb` |
| Volta (`blink_step`) | 27: Frost Prism 3, Rainmaker 5, Chain Bolt 5, Gale Saw 4, Thunderhead 10 | **Tempest Apocalypse** 17 → 5: `cataclysm_charge, alchemical_deluge[Water], on_impact, cluster_nova, lightning_arc` | **Maelstrom Sawstorm** 14 → 4: `cluster_nova, abyssal_homing, ricochet_saw, on_impact, lightning_arc` |
| Vial (`cleanse_splash`) | 24: Floor-Eater 2, Pilot Light 2, Miasma Canister 5, Volatile Gel 6, Burrow Acid 9 | **Acid Monsoon** 12 → 4: `cluster_nova, alchemical_deluge[Acid], on_impact, material_brush[ToxicGas]` | **Hex Cataclysm** 14 → 4: `cataclysm_charge, meteor_orb, on_impact, alchemical_deluge[HexOoze]` |

Slot order is the order in the table. Existing standard spells keep their chains from
`content/spellbooks/*.ron`. The Ignis 7-point spell is renamed **Powder Brush** (it has painted
Gunpowder since Q4F; chain unchanged: `triple_cast, material_brush[Gunpowder], timed_fuse,
spark_bolt`). The three new standard spells (Neon):

| Spell | Book | Chain | Pts → cooldown |
| :--- | :--- | :--- | :--- |
| Cinder Mine | Ignis | `bouncy, rune_mine, on_impact, spark_bolt` | 6 → 1 |
| Gale Saw | Volta | `homing_drift, ricochet_saw` | 4 → 0 |
| Burrow Acid | Vial | `digging_aura, lobbed_bomb, on_impact, flask[Acid]` | 9 → 3 |

**Append-only ids are intact.** `ultimate_only` is a property, not an index. New modules and
utilities are added at the end of their RON file whatever section they belong to.
`content/frozen_ids.ron` (profiles-spec §2.5) is generated after `SB-1` lands; modules added later
append to it.

## 4. One spellbook byte form (`content`)

Today there are two spellbook codecs: the UI ships `bsb1.<hex of proto::encode(book)>`, and
`content::share::spellbook_code` (base64url + deflate, the form tech §3.6 describes) is used only
by its own tests. They become one:

```rust
pub const SPELLBOOK_FORMAT: u8 = 2;
/// `[SPELLBOOK_FORMAT] ++ postcard(Spellbook)`.
pub fn spellbook_bytes(book: &Spellbook) -> Vec<u8>;
/// Bounded, no trailing bytes, name 1–20 chars, then `validate_spellbook`.
pub fn spellbook_from_bytes(bytes: &[u8], tables: &Tables) -> Result<Spellbook, SpellbookCodeError>;
```

- **Share code:** `rbb2.` + lowercase hex of those bytes (about 150 characters), parsed as today
  (whitespace ignored, hex case-insensitive). A `bsb1.` code returns `err.import.old_spellbook`.
  The unused base64 spellbook functions are deleted, and tech §3.6 is corrected to match.
- **Everything stored uses the same bytes:** a profile `Item` of kind Spellbook (profiles-spec §1),
  a share bundle, and later a gallery blob. Because the format byte is in every stored form, a
  later change of shape is a lossless up-convert instead of a migration.
- No data is migrated now: the browser store is `MemStorage` until `Prof-1`, so nothing persisted
  holds a four-wand book.

## 5. Sim and protocol

- `Act::Cast { slot: u8, power: u8 }`, slot 0..=6. `cooldowns` on the Artificer and on its view
  become `[u8; 7]`. `SimEvent`, `RejectReason` and `Sim::preview_shot` take `slot`.
- **Versions:** `SIM_VERSION` → the next after Q4F (13). `PROTO_VERSION` 3 → 4, because
  `Spellbook` is in `SetSpellbook`, the lobby state and `MatchStart`. `OBS_VERSION` 2 → 3.
  Spellbook format 1 → 2. `HANDOFF_VERSION` is unchanged: its header already carries
  `PROTO_VERSION`, so the deploy that ships this cannot hand live rooms across, as with any
  protocol bump. All replays and goldens are re-recorded.
- **Required test** (`SB-1`), because Ultimates stack large multipliers: 10 000 seeded random legal
  books, every slot cast in the flood scene. No panic, no overflow (all stacked `*Pct` arithmetic
  saturates), every invariant holds. Report the worst tick and the peak body count against
  `MAX_BODIES` (256).

## 6. Agents (`agent`, `harness`)

- **Observation v3:** `wands` → `spells`, seven rows; `"ult": true` on the two Ultimates;
  `wizards` → `artificers`; the action is `cast {slot, aim_deg, power, retreat}`. Slot numbering in
  the JSON keeps today's base.
- **`brief` budget (≤ 800 tokens).** Measured with `sp observe --detail brief` on a duel (existing
  debug binary): 455–567 tokens, of which the four spell rows are 190 (about 48 each) and each
  Artificer row about 77. Seven full rows would add about 143. Rule: at `brief`, a spell that is
  not ready this turn is sent as `{slot, delivery, cd}` only (about 12 tokens); ready spells send
  the full row, `modules` included (it is the only place the payload is described).
- **The cap is hard and does not scale with the room.** SB-2 measured 710–717 tokens in a duel
  and 868 with six Artificers. So the builder starts at level 0 and, while the result is over 800
  tokens (`chars / 4`), applies the next level and rebuilds:

  | Level | Change |
  | :--- | :--- |
  | 0 | as above (a duel never leaves this level) |
  | 1 | `you` and the 2 nearest living others keep full rows; every other Artificer is `{id, team, pos, hp}` |
  | 2 | events: last 6 |
  | 3 | hazards: nearest 3 |
  | 4 | only the 1 nearest other keeps a full row |
  | 5 | events: last 3 |

  "Nearest" is by distance to `you`, ties by id, so the output is a pure function of the state.
  `standard` and `full` are unchanged.
- **Budget tests** in `crates/agent/tests/agent.rs`: a duel is byte-identical to level 0; and the
  worst case is at most 800: the maximum number of Artificers with blocked line of sight, 12
  events, 5 hazards, and a synthetic book of seven ready spells with five modules each.
- **Tactical bot: think time must not grow with the slot count.** Today it runs 276 previews per
  ready slot (46 angles × 6 powers), at most 1 104 per position, then at most 6 full replays of up
  to 2 400 ticks.
  1. The preview budget stays 1 104 per position. With more than four ready slots the angle grid
     is thinned evenly (seven ready → 26 angles).
  2. The replay shortlist stays 6: each ready slot's best shot ranked by score, a ready Ultimate's
     best always kept, then the next best overall.
  3. Accepted when Tactical plan time with seven ready slots is at most 1.1× the four-slot
     baseline on the same seeds. Report the numbers with `rustc --version`.
- **Easy bot:** a random ready slot, as today.

## 7. UI, ids and input (`ui`, `client`)

- **Ids are renamed, with no aliases.** An alias layer would double the registry and let a suite
  pass on either name.

| Today | Becomes |
| :--- | :--- |
| `screen.spellforge`, `btn.title.spellforge`, every `*.forge.*` id, `btn.lobby.open_forge`, `btn.sandbox.forge` | `screen.spellcraft`, `btn.title.spellcraft`, `*.craft.*`, `btn.lobby.open_craft`, `btn.sandbox.craft` |
| `hud.dock.wands`, `btn.hud.wand.N`, `hud.selected_wand` | `hud.dock.spells`, `btn.hud.spell.0..6`, `hud.selected_spell` |
| `tab.forge.wand.N`, `slot.forge.wand.N` | `tab.craft.spell.N`, `slot.craft.spell.N` |
| `meter.forge.wand_budget`, `readout.forge.wand_stats`, `err.forge.wand_over_budget` | `meter.craft.spell_budget`, `readout.craft.spell_stats`, `err.craft.spell_over_budget` |
| `hud.wizard.N.*` | `hud.artificer.N.*` |
| `card.forge.module.*`, `slot.forge.module.*` | `card.craft.rune.*`, `slot.craft.rune.*` |
| (new) | `err.craft.ultimate_only`, `err.import.old_spellbook` |

- **"Rune" is the player-facing word for a module** (Neon): all copy and the ids above. The Rust
  types, `content/modules.ron` and the frozen id list keep `Module`; renaming them changes
  nothing a player sees.
- **Keys (Neon):** `1`–`5` standard, `6`/`7` Ultimates with `E`/`R` as aliases, `Q` Swift. The
  client track checks `E` and `R` against existing bindings before adding them.
- **`CompactTouch` (Neon):** all seven pills on one bottom bar (5 × 64 + 2 × 68 = 486 px), every
  target at least 44 × 44 px (UI-8); on a narrow phone the two Ultimates stack above Swift.
- **Spellcraft (Neon):** an `Ultimate` filter chip; `ultimate_only` modules carry a gold border
  and `ULT` badge, and are dimmed with "Ultimate slots (U1/U2) only" while a standard slot is
  selected. The module rail stays five cells wide for every slot.
- **Wardrobe:** the `wand` layer is labelled **Focus** and its identifiers are renamed. This
  rename changes no skin bytes. (The skin byte form changes separately, in unit `Codec-1`:
  profiles-spec §1.)

## 8. Rename, in two passes

1. **Pass A: Rust identifiers and comments only.** `Wand*` → `Spell*`, `wand_cooldown` →
   `spell_cooldown`, `WAND_MAX_*` → `SPELL_MAX_*`, `Wizard`, `WizardId`, `WizardView`,
   `MAX_WIZARDS`, `wizards_per_seat`, `active_wizard` → `Artificer…`. About 2 400 occurrences in
   `crates/`. **Gate:** `sp hash-trail` output and `sp replay verify` over the whole corpus are
   identical before and after. Postcard is positional, so a rename cannot change bytes; the gate
   proves nothing else changed.
2. **Pass B: surfaces where a name is data,** done with the version bumps: RON (`Wand(` →
   `Spell(`, `wands:` → `spells:` and `ultimates:`), observation and action JSON, `sp` flags and
   output, the ids of §7, UI suites, all UI copy, audio and sfx keys containing the old words.
3. **Docs:** `AGENTS.md` and `docs/status.md` (PM); `docs/tech-architecture.md` and
   `docs/handoff/profiles-spec.md` (Fable); `docs/creative-design.md`,
   `docs/ui-and-audio-spec.md`, `docs/handoff/mobile-spec.md` (Neon).

**Not renamed:** finished handoffs, QA and playtest reports and status history (the table in §0 is
the glossary); crate, folder, branch and file names.

## 9. Units and sequencing

| Unit | Who | Content | Starts |
| :--- | :--- | :--- | :--- |
| **SB-0** contract | PM on `main` | Pass A behind its gate; then the types of §1, the version bumps of §5 and starter books padded to seven slots with existing modules so the tree stays green | after `Mob-1/2/3` and Q4F merge, with no worktree open |
| **SB-1** sim + content | one implementer | §2 validation and cooldowns, `Copies` clamp, direct caps, the six modules, the three books, §4 codec, the random-book test, goldens | after SB-0 |
| **SB-2** agent + harness | one implementer | §6 | after SB-0, parallel |
| **SB-3** ui + client | one implementer | §7: seven-slot dock and keys, 5+2 Spellcraft, both layouts, ids, suites, copy | after SB-0, parallel |
| **SB-4** creative docs and tuning | Neon | `creative-design.md` and `ui-and-audio-spec.md` updates, tuning review of the built Ultimates, and the six Tier 1 runes of §14 (data only) | parallel; may continue after `Prof-1` starts |
| **SB-5** rune expansion, sim | one implementer | the Tier 2 primitives of §14, one `SIM_VERSION` bump | after SB-1; before `Replay-1`, with the other sim-shape units |

Then `content/frozen_ids.ron` (the contract commit of `Prof-1`'s pure part), then `Prof-1`.
`Prof-1` depends on SB-0 and on SB-1's codec, not on SB-4.

## 10. Done when

- `scripts/ci.sh` green on every crate, including the random-book test and the `brief` budget test.
- `sp replay verify` passes on the re-recorded corpus; a headless Tactical vs Tactical match per
  starter book pair completes with every invariant holding and at least one Ultimate cast per seat.
- Each starter book validates with the totals of §3, and its Ultimates open on cooldown 1.
- A `rbb2.` code round-trips; a `bsb1.` code and a code with an `ultimate_only` module in a
  standard slot are refused with their ids.
- Desktop and `CompactTouch` suites pass with the new ids, and no id containing `wand`, `wizard`
  or `forge` remains in the registry.
- The bot timing of §6 is reported.

## 11. Unverified

- Bot timing and the seven-row observation size are projected from four-slot measurements.
- The three content points listed under the module table in §3.
- Peak body count for the worst legal Ultimate. The random-book test measures it.

## 12. Runebreak names

Operator, 2026-12-12: the title is **Runebreak**. One rule: a name that reaches a player's disk,
clipboard or a stored object is fixed before it first persists and never changes afterwards.
Crate, folder and repo-internal names stay title-neutral, as do `SIM_VERSION`, `PROTO_VERSION`,
replays (`.sprp`), the handoff header (`SPHO`) and the skin PNG chunk (`spSk`).

| Thing | Name | Fixed before |
| :--- | :--- | :--- |
| Spellbook share code | `rbb2.` + hex (digit = `SPELLBOOK_FORMAT`) | SB-1 |
| Skin share code | `rbs2.` + hex (digit = `SKIN_FORMAT`) | `Codec-1` |
| Map share code | `rbl1.` + hex (digit = `LEVEL_FORMAT`) | `Codec-1` |
| P2P invite and answer codes | `rbp1-invite-…`, `rbp1-answer-…` | SB-3 (they are ephemeral) |
| Profile and bundle container magic | `RBPF` | `Prof-1` |
| Profile and bundle file extension | `.runebreak` | `Prof-1` |
| Browser storage | `localStorage` keys `runebreak.seat.v1`, `runebreak.device.v1`, `runebreak.sync.v1`; IndexedDB database `runebreak` | `Prof-1` |
| Sync key prefix | `rbk1-` | `Prof-2` |
| Cloud object id hash domain | `"runebreak-profile-v1"` | `Prof-2` |
| Test bridge and DOM ids | `window.__runebreak_ui`, `#runebreak-kb-bar` | Pass B (not player data) |

- **The prefix family** is `rb` + a kind letter + the codec's format number. Every `bs*` code
  (`bsb1.`, `bss1.`, `bsp1-`) is refused with the old-code message; none is converted.
- **`bsl1.` map codes are the one exception: read, never written** (Fable, 2026-12-14). The live
  game exported `bsl1.` until World Canvas moved to `rbl1.`, so players hold codes that a refusal
  would turn away. A `bsl1.` payload holds the same things as a level (name, grid, spawns, theme,
  gravity, wind), so it converts without loss, which a `bsb1.` spellbook cannot. Rules:
  - Every export writes `rbl1.`. No build writes `bsl1.` again.
  - An import accepts either prefix. Both must pass the same check **before the draft changes**:
    the text is within a length cap, the map size is one the game loads (`validate_map_dimensions`),
    every material exists in this build's tables, and there are at most 6 spawns, all inside the
    map. A `bsl1.` run of length 0, or two runs in a row of one material, is refused. The play
    rules (spawn count, clearance, footing, density) are not checked at import, because a draft
    may be unfinished; Save checks them.
  - The imported name is cleaned like a typed one, never a reason to refuse: control characters
    are removed, the first 32 characters are kept, and an empty result becomes "Untitled Map".
  - A map that World Canvas reports as saved is one the profile store can encode. Save refuses,
    with a message, a draft that `LevelData::to_blob` rejects.
- **The origin changes with the title.** Browser storage belongs to the origin, so `Prof-1` ships
  only on `runebreak.fly.dev`, after the old origin redirects (profiles-spec §0, decision 3). The
  only thing lost at the switch is a stored seat for rejoining a match in progress.
- These names land in SB-0 (Rust identifiers and constants) and SB-3 (storage keys, bridge, DOM
  ids, copy).

## 13. Crafted items (direction; ships later as an additive unit)

The full contract is `docs/handoff/items-spec.md`; this section is the summary.

Operator, 2026-12-12: an Artificer crafts **items** (jewelry and armor) and sets runes into them;
the item casts the spell. There are **seven items: five regular and two Legendary**, one per
slot. Items can be pixel-painted, and carry subtle effects derived from their runes. In
Spellcraft the Artificer hammers the current item on an anvil.

**This changes nothing in `SB-0`, in `Prof-1` or in the sim.** What is decided:

- **Slots 5 and 6 are the Legendary slots; the item type and sprite are free in every slot**
  (Fable, Neon). "Which two of my seven items are Legendary" is the player's choice:
  `btn.craft.toggle_legendary` ("★ Make Legendary") swaps the chosen item, with its type, sprite
  and runes, into slot 5 or 6 and moves the item that was there down. The book is stored in that
  order, so the keys stay `1`–`5` and `6`/`7` and there is one dock layout.
  - The alternative, a mask in `Spellbook` marking any two slots, was rejected: it changes the
    contract type, makes the control layout differ per book and adds 21 layouts to test, for no
    difference in play.
  - An item moved down may hold runes a regular slot cannot (`ultimate_only`, or more than 10
    points). They are not removed silently: the ordinary validation errors show, with a one-tap
    helper (`btn.craft.strip_apex`, Neon).
- **The pixels are cosmetic and live outside `sim::Spellbook`**, in a wrapper around the stored
  spellbook, as a later spellbook format:
  ```rust
  pub struct SpellbookDoc { pub book: sim::Spellbook, pub looks: Option<ItemLooks> }
  pub struct ItemLooks    { pub custom: [[u8; 3]; 7], pub items: [ItemLook; 7] }   // index = slot
  pub struct ItemLook     { pub kind: u8, pub pixels: Option<Vec<u8>> }
  ```
  - `kind` is a built-in template with append-only ids (defaults by slot: Ring, Amulet, Gauntlet,
    Circlet, Pauldron, Mantle, Talisman; twelve templates in all, Neon). `pixels: None` draws the
    template; `looks: None` means all seven are templates, and such a book is as small as today.
  - A sprite is 16×16 in the skin's pixel encoding (0 transparent, 1..=24 curated, 25..=31 the
    book's seven custom colours; profiles-spec §1), with at least 16 opaque pixels. `Codec-1`
    builds that indexed-pixel codec and validator as a reusable piece.
  - A fully painted book is about 1.2–1.9 KB, inside the 4 KiB cap of a profile spellbook item.
    A book with more than one or two painted items does not fit an inline `#share=` link and
    goes by short link or file.
  - If items ever get a player-typed name, it goes in this wrapper too, never in `Spellbook`.
- **In a match the looks travel as a cosmetic blob referenced by hash,** like the skin: clients
  validate it, the sim never reads it, and the lobby state grows by a hash per seat only. Adding
  that reference is a `PROTO_VERSION` bump in the unit that builds it.
- **Rune effects and the anvil scene store nothing.** They are computed on the client from the
  slot's runes.
- **One decoder rule, to state in `SB-1`:** `spellbook_from_bytes` accepts every earlier format
  it can up-convert without loss, so `rbb2.` codes keep working when painted books arrive.

Unit (later): the wrapper format, template sprites, the painter and anvil scene, dock icons, the
looks blob in a room, gallery thumbnails.

## 14. Rune expansion (`SB-4` Tier 1, `SB-5` Tier 2)

Proposed by Neon, vetted by Fable against `crates/sim/src/sim/spell.rs`, locked by the lead
(2026-12-12). Indices 0..=25 and units `SB-0` to `SB-3` are untouched. Module indices are
append-only and frozen once shipped.

### 14.1 Tier 1: six runes, data only (`SB-4`)

Appended to `content/modules.ron` at 26..=31. No sim code; needs only the `Copies` clamp of 5
from `SB-1`.

| Index | Id | Kind | Pts | Definition |
| :--- | :--- | :--- | :--- | :--- |
| 26 | `short_fuse` | Trigger | 1 | `Timer(ticks: 30)` |
| 27 | `rail_lens` | Modifier | 2 | `mods: [GravityPct(10), DamagePct(120)]` |
| 28 | `twin_fork` | Modifier | 2 | `mods: [Copies(2), SpreadDeg(44), DamagePct(75), CellsPct(75)]` |
| 29 | `float_rune` | Modifier | 1 | `mods: [GravityPct(0), Bounces(2)]` |
| 30 | `abyssal_drill` | Delivery(Drill), `ultimate_only` | 4 | `stats: (damage: 14, range: 150)` |
| 31 | `starburst_ring` | Modifier, `ultimate_only` | 4 | `mods: [Copies(5), SpreadDeg(288), DamagePct(60), CellsPct(70)]` |

Facts from the sim that the copy and tooltips rely on:

- **`SpreadDeg` is the total fan span, endpoints included.** Five copies over 288° sit at −144°,
  −72°, 0°, +72° and +144°: an even ring in the air. On a ground impact the fan centres on the
  surface normal, so the two outer copies go off at the impact point and three fly.
- The direct-hit cap is split across copies (§2), so a ring's damage comes from blasts and cells.
- `abyssal_drill` is longer than `tunnel_drill`, not wider or stronger: bore width and power are
  code constants.
- **Known until `SB-5`:** a `rail_lens` or `float_rune` shot fired at the sky does not return, so
  the turn waits for the settle cap; and the aim arc draws one prong of `twin_fork`.

### 14.2 Tier 2: sim primitives (`SB-5`)

One unit, one `SIM_VERSION` bump, about 2.5–3 weeks (rough) with tests, previews, bots and
goldens. Ids, points and tuning numbers are Neon's; the names below are working names. The new
modules take the next free indices when the unit lands.

| Primitive | Kind | Rule |
| :--- | :--- | :--- |
| `Behaviour::PhaseStep { distance }` | Modifier, 2 pts | Scan the aim line up to `distance` (48 px); stop at the first indestructible cell or the map edge; spawn at the farthest free cell before that. Never spawns inside terrain. All copies fan from the shifted point. Pure, so the preview and the Tactical bot use the same code |
| `Behaviour::Boomerang` | Modifier, 2 pts | A constant pull back along the launch direction. Not a pull toward the launch point, which can orbit until the body's lifetime and stall the turn |
| `DeliveryKind::Transmute` | Delivery, `ultimate_only`, 4 pts | On impact, one pass over a disc of about 20 px radius turns convertible cells into the bound material. Convertible is decided by data (not indestructible; solid, powder or liquid); never fills Air; no material names in `sim`. `param: Material([Gunpowder, Oil, Acid, Ice, Slime, HexOoze, Brimstone])` |
| `Behaviour::ShedEcho` | Modifier, `ultimate_only`, 4 pts | Every 15 ticks the body drops a reduced copy of its delivery straight down, at most 3 per body. **Only the middle copy sheds.** An echo has no trigger and does not shed |
| `Behaviour::Vortex { radius, strength }` | Modifier, `ultimate_only`, 4 pts | Every tick the carrier is alive it pulls Artificers and other bodies in reach. Pulls are computed from one snapshot in id order. A `timed_fuse` gives the lingering pull with no extra state. **Cells are not pulled** in this version |
| `TriggerKind::OnBounce` | Trigger, 2 pts | Below |

**`OnBounce`:**

1. Fires the payload on each of the body's first 3 bounces. A per-body counter enforces the cap,
   because bounces off bouncy surfaces are free and unlimited.
2. A body that never bounced fires once on its final impact, like `on_impact`. A body that
   already fired only detonates.
3. The payload leaves along the surface normal at trigger power, the `on_impact` direction rule.
4. On Drill, Arc and Brush it behaves as `on_impact`.
5. Every copy fires. Worst case in five modules: 5 × 3 × 5 = 75 payload bodies and 5 carriers,
   under the 256 limit and only reachable in an Ultimate; a standard slot reaches 27. No extra
   `Copies` rule (Neon, locked).

**Also in `SB-5`:**

- **Sky exit:** a low-gravity body well above the top edge and still rising is removed.
- **Preview of even fans:** the aim arc draws both prongs of a two-copy fan.

**Dropped:** an `OnExpire` trigger. `on_impact` already fires at the end of a Drill, Arc or
Brush, when a bouncing body's bounces are spent, and at the body's lifetime.

**Deferred:** cell pull for Vortex; always-cast slots; passive talismans.

**Rejected for this game (Neon):** mana, cast delay and recharge, deck wrapping, shuffle,
unbounded recursion, hidden stats.

Each new primitive needs: the random-book fuzz and INV-12 extended to it, an observation name,
a preview that matches the cast, and a fixture.
