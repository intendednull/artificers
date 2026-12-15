# SB-0 handoff: 5+2 spellbook contract and Pass A Rust rename

Branch `sb0-contract` (from `main` `1f9a83e`). Implements **SB-0** per `docs/handoff/artificer-spec.md` (§0, §1, §5, §8 Pass A, §9, §10, §12 Rust identifiers) across all 10 workspace crates.

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

## Commits

1. `db8d6f8` — `SB-0 Pass A: behaviour-neutral Artificer/Spell Rust identifier rename` (81 files, +1688/-1556)
2. `36e6b53` — `SB-0: 5+2 spellbook types, flat slot 0..=6, ultimate_only, spell_cooldown` (48 files, +788/-466)
3. `bd5c1ea` — `SB-0: bump SIM 13 / PROTO 4 / OBS 3 / SPELLBOOK_FORMAT 2, pad starter books, re-record corpus` (18 files, +90/-80)
4. (this commit) — `docs: SB-0 handoff`

## What changed

### 1. Pass A — Behaviour-neutral Rust identifier rename (`db8d6f8`)

- Renamed Rust identifiers, struct/enum/field/fn/const names, and comments across `crates/`:
  - `Wand*` → `Spell*` (`WandRef` → `SpellRef`, `WandCost` → `SpellCost`, `wand_cooldown` → `spell_cooldown`, `WAND_MAX_*` → `SPELL_MAX_*`, `WandOverBudget` → `SpellOverBudget`, `NoZeroCdWand` → `NoZeroCdSpell`, etc.).
  - `Wizard*` / `MAX_WIZARDS` / `wizards_per_seat` / `active_wizard` → `Artificer*` / `MAX_ARTIFICERS` / `artificers_per_seat` / `active_artificer`.
  - `content::skin`: `Slot::Wand` → `Slot::Focus`, `Skin::wand` → `Skin::focus` (kept RON field `wand` via `#[serde(rename = "wand")]` for Pass B).
  - `content::share`: `SPELLBOOK_CODE_FORMAT` → `SPELLBOOK_FORMAT`.
- **Untouched in Pass A (deferred to Pass B / SB-2 / SB-3):** RON schemas/content keys, `Observation` JSON keys (`wizards`/`wands`), CLI flags, `UiQaId` strings and registry constant names, player-facing copy, storage/DOM/bridge keys (`artificers.*`, `bsb1.`/`bsl1.`/`bss1.`, `bsp1-`), and wire bytes.
- Verified with the mandatory before/after hash-trail and replay-verify gate (empty `diff -u`, recorded below and in `db8d6f8`).

### 2. §1 Types and 5+2 contract (`36e6b53`)

- **`crates/sim`:**
  - Added `STANDARD_SLOTS = 5`, `ULTIMATE_SLOTS = 2`, `SLOTS = 7` (`STANDARD_SLOTS + ULTIMATE_SLOTS`), `ULTIMATE_MAX_PTS = 20`, `MAX_COOLDOWN = 5`. Kept `BOOK_MAX_PTS = 28` and `SPELL_MAX_PTS = 10` for SB-0 (SB-1 sets Neon's final numbers).
  - Updated `Spellbook` to `{ name: String, spells: [SpellRef; 5], ultimates: [SpellRef; 2], swift: ModuleId }` with `Spellbook::slot(&self, slot: u8) -> Option<&SpellRef>` and `Spellbook::slot_mut(&mut self, slot: u8) -> Option<&mut SpellRef>` (`0..=4` standard, `5..=6` Ultimate).
  - Switched all spell indexing to flat `slot: u8` (`0..=6`): `Act::Cast { slot, power }`, `SimEvent::Cast { by, slot, aim, power }`, `Artificer::cooldowns: [u8; 7]`, `ArtificerView::cooldowns: [u8; 7]`, `Sim::preview_shot(..., slot, ...)`.
  - Added `ModuleProps.ultimate_only: bool` (`#[serde(default)]` in RON).
  - Updated `spell_cooldown(pts: u16, ultimate: bool) -> u8`:
    - Standard (`0..=4`): `0..=4 → 0`, `5..=6 → 1`, `7..=8 → 2`, `9..=10 → 3`.
    - Ultimate (`5..=6`): `0..=10 → 3`, `11..=15 → 4`, `16..=20 → 5`.
  - Updated `SpellbookError` fields to `slot` (`0..=6`) and `pos` (`0..=4`), renamed `SpellOverBudget { slot, pts }` and `NoZeroCdSpell`, and added `UltimateOnlyInStandardSlot { slot, pos }`.
  - Updated `validate_spellbook` to return `Result<[SpellCost; SLOTS], Vec<SpellbookError>>`: checks all 7 slots, counts only standard slots (`0..5`) toward `BOOK_MAX_PTS` and `NoZeroCdSpell`, caps standard slots at `SPELL_MAX_PTS` and Ultimates at `ULTIMATE_MAX_PTS`, and rejects `ultimate_only` modules in standard slots.
  - Updated `start_turns` opening lockout (non-Sandbox): every slot with base `spell_cooldown(pts, slot >= 5) >= 3` starts at `cd = 1` (covers all Ultimates and heavy 9–10 pt standard spells; Sandbox starts at `0`).
  - Updated INV-5 (`cd <= MAX_COOLDOWN`) and INV-12 (`cooldowns[..STANDARD_SLOTS]` has at least one 0-CD spell).
- **Downstream crates (`content`, `proto`, `audio`, `net`, `relay`, `agent`, `ui`, `harness`, `client`):**
  - Updated all callers, codecs, tests, and fixtures for 7 slots so nothing panics with 5+2 books.
  - Client HUD dock and Spellforge tabs continue showing 4 slots (indices `0..4`) until SB-3 builds the 7-slot dock and Spellcraft UI; all 7 slots resolve cleanly through the sim, bot, harness, and preview paths.

### 3. Version bumps, padded starter books, and golden corpus (`bd5c1ea`)

- Bumped contract versions (§5):
  - `SIM_VERSION`: `12` → **`13`** (`crates/sim/src/lib.rs`)
  - `PROTO_VERSION`: `3` → **`4`** (`crates/proto/src/lib.rs`)
  - `OBS_VERSION`: `2` → **`3`** (`crates/agent/src/obs.rs`)
  - `SPELLBOOK_FORMAT`: `1` → **`2`** (`crates/content/src/share.rs`; codec stays functional until SB-1 lands `arb2.`)
- Removed temporary Pass A serde renames on `SeatStart::artificers` (`crates/proto/src/lib.rs`) and `SandboxOp::Control` (`crates/sim/src/lib.rs`).
- Migrated `content/spellbooks/{ignis,volta,vial}.ron` to the 5+2 schema (`spells: [...]`, `ultimates: [...]`, `Spell(...)`) padded with concise 1-module existing spells so every shipped book validates under `BOOK_MAX_PTS = 28` and passes flight preview checks:
  - `ignis.ron`: +S5 `Cinder Bolt` (`spark_bolt`), U1 `Pyre Bomb` (`lobbed_bomb`), U2 `Cinder Saw` (`ricochet_saw`) — standard total `23 / 28`.
  - `volta.ron`: +S5 `Spark Lance` (`spark_bolt`), U1 `Storm Arc` (`lightning_arc`), U2 `Gale Saw` (`ricochet_saw`) — standard total `25 / 28`.
  - `vial.ron`: +S5 `Caustic Dart` (`spark_bolt`), U1 `Acid Bomb` (`lobbed_bomb`), U2 `Alchemical Saw` (`ricochet_saw`) — standard total `17 / 28`.
- Compacted `Detail::Brief` ready-spell lines in `crates/harness/src/matchcmd.rs` so 7-slot `artificers-cli match observe --detail brief` stays within the 800-token budget while keeping cooldown wording unambiguous.
- Re-recorded the golden corpus **once** on SIM 13:
  `artificers-cli replay record-corpus tests/replays`
  - `tests/replays/ignis_v_volta_apothecary.json` (94 samples)
  - `tests/replays/vial_v_ignis_gallows.json` (34 samples)
  - `tests/replays/volta_v_vial_v_ignis_apothecary.json` (100 samples)

## Verification

### Pass A determinism gate (`1f9a83e` vs `db8d6f8`)

Commands run before and after `db8d6f8`:
- `artificers-cli hash-trail --seed 1 --ticks 1200 --every 60` → final `1200 d62788236c8989b5`
- `artificers-cli hash-trail --seed 7 --ticks 1200 --every 60` → final `1200 5e7d46d96f2f7f1d`
- `artificers-cli hash-trail --seed 42 --ticks 1200 --every 60` → final `1200 c9eacecb6cd83e26`
- `artificers-cli replay verify tests/replays/ignis_v_volta_apothecary.json` → `pass (82 samples)`
- `artificers-cli replay verify tests/replays/vial_v_ignis_gallows.json` → `pass (100 samples)`
- `artificers-cli replay verify tests/replays/volta_v_vial_v_ignis_apothecary.json` → `pass (100 samples)`
- `diff -u before.txt after.txt` → **empty (0 lines, exit 0)**.

### Full CI (`bd5c1ea`)

Command: `CI_JOBS=4 nice -n 10 scripts/ci.sh` (with `CARGO_TARGET_DIR` outside the worktree):
- Outcome: **`=== ci: all green`** (exit 0).
- `fmt`, `check-deps` (10 crates), `check-wasm-bindgen` (`0.2.126`, `wasm-opt 129`): pass.
- `clippy -D warnings` (workspace + native client, `harness`/`net` `--all-features`, `net` `wasm32-unknown-unknown`): pass.
- Tests: headless `nextest` (348 tests / 32 binaries), doctests, `net --features wss`, `harness --features online join_e2e`, native `client` `nextest`: all pass.
- `trunk build`: pass.
- `scripts/p2p-proof.sh`: **`p2p-proof: all green`** (20 turns, trail `c64548f80887112f`, Draw, 0 console errors).
- INV-2 native vs `wasm32-wasip1` (`wasmtime`):
  - seed 1: 20 samples identical, final `1200 cb7caddf6f5d02e7`
  - seed 7: 20 samples identical, final `1200 6b512b76c0e245b8`
  - seed 42: 20 samples identical, final `1200 7588f19832801630`
  - `tests/replays/ignis_v_volta_apothecary.json`: 94 samples identical, final `5640 8b4c71c87580813b`
  - `tests/replays/vial_v_ignis_gallows.json`: 34 samples identical, final `2040 1cf01c56b697ebc2`
  - `tests/replays/volta_v_vial_v_ignis_apothecary.json`: 100 samples identical, final `6000 d2136f0e3a86ed1e`

### UI walks (`bd5c1ea`)

- Desktop (`nice -n 10 nix develop --command node scripts/ui-walk.mjs`, 1280×720):
  - Suites A (49 steps), B (253 steps), C (160 steps), D (109 steps), E (81 steps), F (126 steps), F real (56 steps): all **pass**.
  - UI-2 coverage: visible **337/337 (100%)**, activated **236/236 (100%)**, 29 exempt.
  - UI-8 layout findings: **0**; UI-10 console errors: **0**.
- Mobile (`nice -n 10 nix develop --command node scripts/ui-walk.mjs --mobile`, 844×390 `CompactTouch`):
  - Suite G (409 steps) + Mobile DOM & Multi-Touch Real Checks: all **pass**.
  - UI-2 coverage: visible **255/255 (100%)**, activated **160/160 (100%)**, 19 exempt.
  - UI-8 layout findings: **0**; UI-10 console errors: **0**.

## Notes for downstream units

### For SB-1 (Ultimate modules, budget, starter books, `arb2.` codec)
- **Budget & clamps:** `BOOK_MAX_PTS` is still `28` in `crates/sim/src/spellbook.rs` (raise to `35`). `Copies` clamp (`3` → `5`) and direct-damage caps (`45` / `65` for Ultimates) are untouched and ready for SB-1.
- **Starter books:** `content/spellbooks/{ignis,volta,vial}.ron` are padded with temporary 1-module S5/U1/U2 spells; replace them with Neon's 5+2 books and 6 new modules (`meteor_orb`, `chain_lightning`, `alchemical_deluge`, `cluster_nova`, `seismic_lance`, `volatile_surge`, marking `ultimate_only: true` on the 5 Ultimate-only ones).
- **Preview vs multi-copy blast caveat:** `crates/content/tests/a3_spells.rs::preview_matches_real_flight_for_every_shipped_spell` compares `Sim::preview_shot` (single lead copy) against a real cast. If a shipped spell puts `triple_cast` + `lobbed_bomb` at root, sibling copies detonating mid-flight can impart blast impulse onto the lead copy and diverge from single-copy preview. Neon's planned Ultimates avoid explosive multi-copy roots, so keep that test in mind if tuning root modifiers.
- **Codec unification:** `crates/content/src/share.rs` has `SPELLBOOK_FORMAT = 2` (still using the legacy base64url+deflate helpers), and `crates/ui/src/docs.rs` still has `BOOK_CODE = "bsb1"` (raw postcard hex). SB-1 should unify both onto `arb2.` (`spellbook_bytes` / `spellbook_from_bytes`), delete the dead base64 helpers, and update `tests/ui/suite_c_spellforge.json` line 112 (currently a 5+2 `bsb1.` hex vector).

### For SB-2 (Agent observation, CLI, Tactical bot)
- **Temporary serde renames:** `crates/agent/src/obs.rs::Observation` currently carries `#[serde(rename = "wizards")] pub artificers` and `#[serde(rename = "wands")] pub spells`, and `crates/agent/src/action.rs::StepJson::Cast` still accepts `"wand"` (`1..=7`). Remove those renames when switching the agent/CLI JSON contract to `artificers`, `spells`, `slot` (`1..=7`), and `"ult": true` on slots 5..=6.
- **Brief token budget:** `crates/harness/src/matchcmd.rs` compacts ready spells onto one line in `Detail::Brief` so 7-slot observations stay under the 800-token cap (`crates/harness/tests/match_cli.rs::observations_stay_within_token_targets`). Adding SB-2's JSON `brief` elision for not-ready spells will create extra headroom for longer Ultimate module chains.
- **Tactical bot:** `crates/agent/src/bot.rs` iterates all `0..SLOTS` without angle thinning yet; add the SB-2 angle thinning / slot shortlisting pass when Neon's full 7-slot books land.

### For SB-3 (Client 7-slot HUD/Spellcraft, Pass B renames, copy)
- **Pass B surfaces preserved untouched:** `crates/ui/src/ids/registry.rs` constants and `UiQaId` strings (`btn.hud.wand.*`, `tab.forge.wand.*`, `hud.wizard.*`, `*.forge.*`), `content/render.ron::wand_tip`, `content/skins/*.ron` `wand` field (`#[serde(rename = "wand")]` in `crates/content/src/skin.rs`), `artificers.*` storage/DOM/bridge keys, and player-facing copy.
- **Temporary `Catalog::stub()` slot-4 setup:** In `crates/ui/src/catalog.rs`, `Catalog::stub()` populates `default_spellbook.spells[4]` with a 5-pt (1-CD) spell (`[triple_cast, spark_bolt]`) so the existing 4-tab Suites C and G still trigger `err.forge.no_zero_cd` when raising tabs `0..3` above 4 pts. Restore/update `Catalog::stub()` and Suites C/G when adding tabs `4..6` (`S1..S5` + `U1..U2`) and keys `1..5`, `Q`/`E`.
- **7-slot HUD & Spellcraft:** `crates/ui/src/model/forge.rs`, `crates/ui/src/model/hud.rs`, and `crates/client/src/ui_view/` currently expose slots `0..4` in the dock/editor while sizing underlying state for `SLOTS = 7`. Expand them to the 5+2 dock and Spellcraft tabs in SB-3.
