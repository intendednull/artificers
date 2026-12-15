# SB-3 Handoff: 5+2 UI & Client, Pass B UI Rename, Runic Artifice Theme & Keys-0

**Branch:** `sb3-ui-client` (branched from `sb0-contract`, merged `main` through `4b44f32` including `SB-0`, P0 `sprite_fix.rs` + `Mesh2d` blit, `QA-Driver`, `Nat-0`, `Nat-2`, `Codec-1`, `Prof-1-pure`, `Music-1`, `Q5-1`, `Items-1-codec`, `Replay-1-core`, and `Audio-Polish`)
**Status:** Complete & verified post-merge (full `scripts/ci.sh` including all crates, `p2p-proof.sh`, and `INV-2`, plus Desktop `1280×720` Suites A–F + real + Music-1, and Mobile `844×390` & `800×360` Suite G + real multi-touch checks).

## 1. Delivered Scope

### 1.1 5+2 Match HUD & Input (`crates/ui`, `crates/client`)
- **Data-driven 5+2 spell dock** across Desktop (`1280×720`) and `CompactTouch` (`844×390` & `800×360` landscape):
  - 5 standard spells (`1`–`5`) + 2 Ultimate/Legendary slots (`6`/`E`, `7`/`R`) framed in salvaged bronze/solar gold with a procedural 7×7 pixel star icon (`rune_apex`, avoiding Pixelify Sans missing-glyph tofu boxes) + Swift (`Q`).
  - Pass B `UiQaId`s (`artificer-spec.md` §7 & §8) with zero aliases and a permanent regression test (`ids::tests::no_legacy_wand_wizard_forge_ids_in_registry`) proving zero ids containing `wand`, `wizard`, or `forge` remain.
  - Real-sim Turn 1 cooldown handling verified in `tests/ui/real/suite_f_real_match.json` (Ultimates open on CD 1).

### 1.2 7-Tab Spellcraft Workshop (`crates/ui`, `crates/client`)
- **7 spell tabs** (`tab.craft.spell.0..6`: 5 standard + 2 Legendary Ultimates) + live budget meters (`meter.craft.spell_budget` showing `/ 10` on standard and `/ 20` on Ultimates; `meter.craft.book_budget` reading `sim::BOOK_MAX_PTS` dynamically so SB-1's bump from 28 → 35 works with zero UI changes).
- **`Rune` player copy & `UiQaId`s** (`card.craft.rune.*`, `slot.craft.rune.*`) while preserving `Module` in Rust/RON identifiers (`items-spec.md` §1).
- **`Ultimate` / Apex filter & styling:** `filter.craft.category.ultimate`, gold framing + `ULT` badge on `ultimate_only` runes, dimmed with `"Ultimate slots (U1/U2) only"` when a standard slot is active, and 4 cached 7×7 procedural pixel rune glyphs (`rune_delivery`, `rune_trigger`, `rune_modifier`, `rune_apex`) + glowing 2 px circuit rail.
- **`★ Make Legendary` (`btn.craft.toggle_legendary`) & `Strip Apex Runes` (`btn.craft.strip_apex`)** (`items-spec.md` §3): cleanly swaps any spell between standard (`0..=4`) and Legendary (`5..=6`) slots; demoting an Ultimate carrying Apex runes preserves the runes, surfaces `err.craft.ultimate_only` / `err.craft.spell_over_budget`, and exposes a 1-click `Strip Apex Runes` fix.
- **SB-1 parallel compatibility:** `Catalog::stub()` includes synthetic `ultimate_only` runes (`apex_nova`, `apex_meteor`) for unit/suite coverage, and `forge.rs` unit tests cover both `0` and `N` `ultimate_only` runes gracefully.
- **Share code v2 (`rbb2.`):** `crates/ui/src/docs.rs` emits `[2u8] ++ proto::encode` as `rbb2.<hex>` and rejects legacy `bsb1.` codes with dedicated `err.import.old_spellbook`.

### 1.3 `Keys-0` Binding Registry & Default Table (`crates/ui/src/keys.rs`, `crates/client/src/{input,camera}.rs`)
- Implemented Bevy-free `KeyAction`, `KeyContext`, `ACTION_REGISTRY`, `KeyBinds`, `StoredBinds` (JSON override serialization/parsing, conflict resolution, reserved-key enforcement) in `crates/ui/src/keys.rs` per `seats-and-keys-spec.md` §2.
- Routed `crates/client/src/input.rs`, `crates/client/src/camera.rs`, and `crates/ui/src/model/hud.rs` through `KeyBinds` (zero per-frame allocations via `with_keybinds`). Default keys: `A`/`D` & `←`/`→`, `W`/`Space`, `S`/`↓`, `1`–`5`, `6`/`E`, `7`/`R`, `Q`, `Enter`, `F`, `M`/`Tab`, `L`/`I`, left/right mouse (`Keys-1` Settings → Controls UI comes in a follow-up unit).

### 1.4 Pass B UI Rename & Runic Artifice Theme
- Player-facing copy & branding updated across `crates/ui`, `crates/client`, and `web/index.html`: `Artificers`, `Artificer`, `Spell`, `Spellcraft`, `Trial Lab`, `Rune`, `Codex`, `Focus` (Wardrobe layer), `Artificer-XXXX`.
- DOM / bridge / storage / P2P prefixes updated in lockstep across `web/index.html`, `crates/client/src/{ui_view/core.rs,play.rs,camera.rs,clipboard.rs,seat_storage.rs,shell.rs,shell.js,lifecycle.rs,lifecycle.js,p2p_link.rs,relay_link.rs}`, `crates/net/src/signal.rs`, `scripts/{ui-walk.mjs,relay-e2e.mjs,p2p-e2e.mjs}`, and `tests/ui/**`:
  - `window.__artificers_ui`, `window.__artificers_game`, `window.__artificers_perf`, `window.__artificers_lifecycle`
  - `#artificers`, `#artificers-kb-bar`, `#artificers-kb-label`, `#artificers-kb-input`, `#artificers-kb-paste`, `#artificers-kb-done`, `#artificers-portrait-gate`
  - `artificers.seat.v1`, `artificers.quality.v1`, `artificers.ctx_reload_at.v1`
  - `rbp1-invite-` / `rbp1-answer-`
  - `ARTIFICERS_RELAY` (the earlier release also accepted a legacy environment variable)
- Applied the post-civilization **Runic Artifice** palette (`docs/handoff/world-direction.md`) to presentation-only `content/theme.ron`, `content/render.ron`, `crates/client/src/{ui_view/theme.rs,juice.rs,lifecycle.js}`, and `web/index.html` (Weathered Obsidian `#121114`, Carved Slate `#1D1B20`, Smoothed Basalt `#28252C`, Salvaged Bronze `#C89B54`, Glowing Cyan `#44D7D0`, Solar Amber `#F0A643`).

## 2. File Ownership & Parallel Merge Notes
- **Untouched (strict ownership respected):** `crates/sim/**`, `crates/agent/**`, `crates/harness/**`, `content/{modules,blasts,spellbooks/*}.ron`, `crates/content/**`, `web/audio.js`, `crates/client/src/audio.*`, `crates/relay/**`, `crates/client/src/sprites.rs`, `crates/client/src/world_render.rs`, `crates/client/src/sprite_fix.rs`, `Cargo.toml`, `Cargo.lock`.
- **Clean `main` merges (`1dd9e82`, `6ed2f34`, `4b44f32`):** Preserved P0 `sprite_fix.rs` and `Mesh2d` default blit untouched, kept `?debug=gpu` early capture, `<link data-trunk rel="copy-dir" href="music" />`, and `Audio-Polish` (`readout.settings.credits` in Settings modal + `web/index.html` boot music prefetch + `audio.js`/`audio.rs`/`audio.ron` untouched) alongside Pass B `#artificers*`/`__artificers_*`/`<title>Artificers</title>` ids, updated `crates/client/src/ui_view/mod.rs` and `scripts/ui-walk.mjs` Workshop music screen check to `"screen.spellcraft"`, synced `scripts/qa-seat.mjs` and `scripts/p2p-proof.mjs` to Pass B ids (`__artificers_ui`, `#artificers`, `rbp1-invite-`/`rbp1-answer-`), retained `noir.void: "#090A0F"` in `content/theme.ron` + `arc_color: "#E4C07A"` in `content/render.ron`/`crates/client/src/juice.rs` so `crates/content/src/tests.rs` passes without editing `crates/content/**`, and resolved the single `scripts/ui-walk.mjs` hunk to preserve Audio-Polish's pre-gesture boot audio check.
- `LocalInput::wand` Rust field name was intentionally retained in `crates/client/src/input.rs` so `sprites.rs` compiles untouched.
- `scripts/ui-walk.mjs` reads `(obs?.artificers ?? obs?.wizards)` so it remains compatible both before and after SB-2 renames the observation JSON field.
- `crates/client/src/audio.js` (`__artificers_audio`) was left untouched for Music-1.

## 3. Verification (Post-Merge on `sb3-ui-client`)

**Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from `flake.nix`).

| Check | Command | Result |
| :--- | :--- | :--- |
| Full Local CI | `CI_JOBS=3 ARTIFICERS_NO_AUDIO=1 nice -n 15 scripts/ci.sh` | **`ci: all green`** — `fmt` PASS, `check-deps` ok (10 crates), `check-wasm-bindgen` ok (`0.2.126` / `wasm-opt 129`), all 3 `clippy -D warnings` passes (workspace + native client, `harness`/`net` `--all-features`, `net` on `wasm32`), all headless crates `nextest` + doctests + `net --features wss` + `harness join_e2e`, native `client` `nextest`, `trunk build` (`✅ success`), `scripts/p2p-proof.sh` (`p2p-proof: all green`, 0 console errors), and `INV-2` (`native` vs `wasm32-wasip1` under `wasmtime`, seeds 1/7/42 + all 3 golden replays identical) |
| Desktop Browser Walk (`1280×720`) | `nice -n 15 nix develop --command node scripts/ui-walk.mjs --shots tests/out/sb3-desktop` | **7/7 suites PASS** (A, B, C, D, E, F, F real) + **Music-1 / Audio-Polish PASS** (`manifest=ready, bootResume=true, bootDecoded=1, decoded=24, immediateStarts=1, suppressedBeds=0, credits=565x31`), UI-2 **351/351 visible (100%)**, **247/247 activated (100%)**, **0 layout findings**, **0 console errors** |
| Mobile Browser Walk (`844×390`) | `nice -n 15 nix develop --command node scripts/ui-walk.mjs --mobile --size 844x390 --shots tests/out/sb3-mobile-844` | **Suite G (431 steps) + Music-1 / Audio-Polish (`credits=497x26`, `suppressedBeds=0`) + Mobile DOM & Multi-Touch Real Checks PASS**, UI-2 **269/269 visible (100%)**, **171/171 activated (100%)**, **0 layout findings**, **0 console errors** |
| Mobile Browser Walk (`800×360`) | `nice -n 15 nix develop --command node scripts/ui-walk.mjs --mobile --size 800x360 --shots tests/out/sb3-mobile-800` | **Suite G (430 steps) + Mobile DOM & Multi-Touch Real Checks PASS**, UI-2 **268/268 visible (100%)**, **171/171 activated (100%)**, **0 layout findings**, **0 console errors** |

## 4. Visual & UX Notes for PM & Neon
- **Pixel star rendering:** Pixelify Sans lacks Unicode `★` (`\u{2605}`). Snapshot labels retain `"★ Make Legendary"` / `"★ Ult 1"` per spec, while `view.rs` strips `★` from rendered text and displays the 7×7 golden procedural `rune_apex` pixel star `ImageNode` on Ultimate tabs, Legendary dock pills, `Ultimate` filter chip, and `Make Legendary` across both Desktop and `CompactTouch` (zero tofu boxes verified in rendered screenshots).
- **CompactTouch Spellcraft (`844×390` & `800×360`):** All 7 spell tabs (`S1`–`S5`, `U1`, `U2`) sit in one single row (`≥ 44×44` each) while `Q` (Swift), `Leg` (`btn.craft.toggle_legendary`), and contextual `Strip` (`btn.craft.strip_apex`) live in the spacious top bar, keeping generous vertical clearance for books, Testbox, and inline validation errors.
- **Desktop Spellcraft (`1280×720`):** Utility buttons render in a compact single-row strip inside `rail` (`y = 19.5%`) above `forge_extra` (`y = 35.5%`), and rune cards are `158 px` wide (4-column grid) so multi-word rune names (`Alchemical Flask`, `Heavy Payload`, `Material Trail`) render with zero clipping.
