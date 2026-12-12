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
  converter (lead).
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
| Ignis (`gust_wave`) | 28: Ember Dart 3, Oil Pitcher 3, Napalm Brush 7, Cinder Mine 6, Brimstone Mortar 9 | **Hellfire Deluge** 14 → 4: `cataclysm_charge, meteor_orb, on_impact, alchemical_deluge[Lava]` | **Powder Keg Barrage** 11 → 4: `cluster_nova, flask[Gunpowder], on_impact, lobbed_bomb` |
| Volta (`blink_step`) | 27: Frost Prism 3, Rainmaker 5, Chain Bolt 5, Gale Saw 4, Thunderhead 10 | **Tempest Apocalypse** 17 → 5: `cataclysm_charge, alchemical_deluge[Water], on_impact, cluster_nova, lightning_arc` | **Maelstrom Sawstorm** 14 → 4: `cluster_nova, abyssal_homing, ricochet_saw, on_impact, lightning_arc` |
| Vial (`cleanse_splash`) | 24: Floor-Eater 2, Pilot Light 2, Miasma Canister 5, Volatile Gel 6, Burrow Acid 9 | **Acid Monsoon** 12 → 4: `cluster_nova, alchemical_deluge[Acid], on_impact, material_brush[ToxicGas]` | **Hex Cataclysm** 14 → 4: `cataclysm_charge, meteor_orb, on_impact, alchemical_deluge[HexOoze]` |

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
  the full row. The budget test in `crates/agent/tests/agent.rs` gains a worst case: seven ready
  spells, the maximum number of Artificers, 12 events, 5 hazards.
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
| (new) | `err.craft.ultimate_only`, `err.import.old_spellbook` |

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
| **SB-4** creative docs and tuning | Neon | `creative-design.md` and `ui-and-audio-spec.md` updates, tuning review of the built Ultimates | parallel; may continue after `Prof-1` starts |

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
  (`bsb1.`, `bss1.`, `bsl1.`, `bsp1-`) is refused with the old-code message; none is converted.
- **The origin changes with the title.** Browser storage belongs to the origin, so `Prof-1` ships
  only on `runebreak.fly.dev`, after the old origin redirects (profiles-spec §0, decision 3). The
  only thing lost at the switch is a stored seat for rejoining a match in progress.
- These names land in SB-0 (Rust identifiers and constants) and SB-3 (storage keys, bridge, DOM
  ids, copy).
