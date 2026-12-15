# Fix-TooltipLP Handoff — Mobile Long-Press Click Suppression, Opaque Tooltips & Juice-2 Rune Copy

**Branch:** `fix-tooltip-lp` (branched off `main` `a7a526d`)  
**Origin:** Surgical P0/P1/P2 fixes from the `QA-UX0-Verify` live audit (`739bfeb`).  
**Scope:** 4 source files (`crates/client/src/ui_view/tooltip.rs`, `crates/client/src/ui_view/input.rs`, `crates/ui/src/keywords.rs`, `crates/ui/src/keys.rs`) + permanent unit tests + this handoff doc. Zero `Cargo.toml` / `Cargo.lock` / `flake.lock` edits.

---

## Summary of Changes

### 1. [P0] Suppress `UiAction::Click` on Mobile Long-Press Release
- **`crates/client/src/ui_view/tooltip.rs`:**
  - Added `suppressed_touch_fingers: BTreeSet<u64>` to `TooltipState` with `take_suppressed_touch`, `clear_suppressed_touch`, and (test-only) `is_touch_suppressed`.
  - When a `CompactTouch` hold reaches `MOBILE_LONG_PRESS_MS` (`350 ms`) and opens the inspect strip, the triggering finger ID is recorded in `suppressed_touch_fingers`.
  - Fixed frame-0 pre-touch `dt` double-count by advancing `touch_hold.elapsed_ms` only on frames after the initial `just_pressed` frame (`else if`), and used a nominal `16 ms` step under `manual_clock` so slow-FPS automated walker taps never trip the `350 ms` long-press threshold.
  - Switched both touch-down and touch-move hit-testing in `tooltip.rs` from raw `t.position()` to `super::input::touch_logical_pos(t.position(), &window)` so touch coordinates match `HitList` under DPR / CSS scaling.
- **`crates/client/src/ui_view/input.rs`:**
  - Made `touch_logical_pos` `pub(super)` so `tooltip.rs` shares the exact same coordinate conversion helper.
  - Added `mut tooltip: ResMut<super::tooltip::TooltipState>` to `pointer_and_keys`: clears any stale finger ID on `just_pressed`, clears on `just_canceled`, and calls `tooltip.take_suppressed_touch(tid)` on `just_released`, guarding `Some(TouchRole::UiWidget) if !long_press_consumed` so releasing a long-press emits **zero** `UiAction::Click` / `UiAction::Drag` / `UiAction::Select`.

### 2. [P2] Opaque Tooltip Card Background (Zero Linear-Space Bleed-Through)
- **`crates/client/src/ui_view/tooltip.rs`:**
  - Changed initial `TooltipRoot` background alpha (`setup`) from `248` to `255` and live card background (`update`) from `.with_alpha(0.97)` to `.with_alpha(1.0)` so bright underlying HUD / Spellcraft / World Canvas Validator labels cannot bleed through under sRGB gamma encoding.

### 3. [P1] Complete `Juice-2` Noita Rune Tooltips & Refresh 5 Stale Stat Numbers
- **`crates/ui/src/keywords.rs`:**
  - Added plain-English 1-line summaries and valid glossary keyword keys for all 12 `Juice-2` Noita runes (`26..=37`): `short_fuse`, `rail_lens`, `twin_fork`, `float_rune` (`float`), `abyssal_drill`, `starburst_ring`, `on_bounce`, `phase_step`, `boomerang`, `transmute_orb`, `vortex_core`, and `shed_echo`.
  - Refreshed the 5 stale pre-`Juice-2` rune summaries to match `content/modules.ron`:
    - `heavy_mortar`: `+50% crater radius and +75% knockback impulse` (`CraterPct(150), ImpulsePct(175)`).
    - `knockback_surge`: `+160% knockback` (`ImpulsePct(260)`).
    - `cataclysm_charge`: `+100% crater, +160% knockback, and +50% damage` (`CraterPct(200), ImpulsePct(260), DamagePct(150)`).
    - `abyssal_homing`: `+30% damage, and aggressive 190 px target tracking` (`DamagePct(130), Homing(radius: 190)`).
    - `alchemical_deluge`: `360-cell flood` (`cells: 360`).

### 4. [P2] Remaining UK Spelling Fix
- **`crates/ui/src/keys.rs`:**
  - Changed `KeyAction::CenterCamera` label from `"Centre Camera"` to `"Center Camera"`.

### 5. Permanent Automated Regression Tests (Rule 13)
- **`crates/client/src/ui_view/tooltip.rs` (`mobile_long_press_suppresses_release_click_while_short_tap_still_clicks`):**
  - Drives a real Bevy `App` (`InputPlugin`, `PreUpdate::pointer_and_keys`, `Update::tooltip::update`) in `CompactTouch` on Spellcraft: verifies a `>= 350 ms` touch hold opens the mobile inspect strip with opaque `alpha == 1.0`, marks the finger suppressed, emits **zero** `UiAction::Click` on release (keeping the next spell slot `(empty)` and clearing suppression), and verifies a subsequent `< 350 ms` short tap still emits `UiAction::Click` and adds `bouncy`.
- **`crates/ui/src/keywords.rs` (`every_builtin_module_has_bespoke_tooltip_summary`):**
  - Loads and compiles `content::builtin::files()` (`content/modules.ron`, `>= 38` modules) and asserts 100% of modules return a non-fallback summary (never `"Runic spell component."`), non-empty valid `GLOSSARY` keywords, and the refreshed `Juice-2` stat numbers.

---

## Verification

All heavy builds, CI gates, browser walks, and visual captures ran on a dedicated Fly Sprite (`fix-tooltiplp-gate`, torn down and verified absent):

- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)`
- **Full CI (`scripts/ci.sh`):** `=== ci: all green`
  - `cargo fmt --all --check`, `scripts/check-deps.sh`, `scripts/check-wasm-bindgen.sh`
  - `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy -p harness -p net --all-features --all-targets -- -D warnings`, `cargo clippy -p net --target wasm32-unknown-unknown --all-targets -- -D warnings`
  - Headless `nextest`: `511/511` passed (+ doctests + `40/40` `net --features wss` + `3/3` `harness::join_e2e`)
  - Native `client` `nextest`: `92/92` passed (including `ui_view::tooltip::tests::mobile_long_press_suppresses_release_click_while_short_tap_still_clicks`)
  - `trunk build`, `scripts/p2p-proof.sh`, and INV-2 native vs `wasm32-wasip1` determinism (`seed 1/7/42` + 3 golden replays) all passed.
- **Desktop Browser Walk (`node scripts/ui-walk.mjs`, `1280×720`):**
  - All 7 suites (`A`, `B`, `C`, `D`, `E`, `F`, `F real`) + `Music-1` + `Keys-1` passed.
  - UI-2 coverage: `393/393` visible (100%), `288/288` activated (100%), `0` UI-8 layout findings, `0` console errors.
- **Mobile Browser Walk (`node scripts/ui-walk.mjs --mobile tests/ui/mobile/suite_g_phone_play.json`, `844×390`):**
  - `Suite G` (455 steps) + `Music-1` + `Mobile DOM & Multi-Touch Real Checks` passed.
  - UI-2 coverage: `272/272` visible (100%), `174/174` activated (100%), `0` UI-8 layout findings, `0` console errors.
- **Real CDP Visual & Functional Verification (`1280×720` + `844×390` touch):**
  - Visually inspected rendered PNGs confirming:
    - Settings → Controls renders `"Center Camera"` (zero `"Centre"`).
    - `Short Fuse`, `Heavy Mortar` (`+50% crater`, `+75% knockback`), and `Vortex Core` (`88 px`) render crisp 2-tier tooltips with zero fallback copy.
    - World Canvas `Acid Vat` tooltip over red `Validator` badge and Spellcraft tooltips over rune cards are 100% opaque with zero bleed-through.
    - Mobile (`844×390`, touch) long-press on enabled `Bouncy` opens the bottom inspect strip cleanly without adding `Bouncy` to slot 3 (`(empty)` before and after release), while a subsequent short tap adds `bouncy` as expected. Zero console errors.

---

## Post-Merge Verification on `main` (`0d1d065`)

Merged `main` (`0d1d065`) into `fix-tooltip-lp` (`cf290aa`), resolving the `crates/ui/src/keywords.rs` conflict per hunk:
- Kept `TF-2-ui` / `TF-Sim-v15` rune tooltips (`alchemical_deluge` `640-cell flood`, `transmute_orb` `28 px`, `phase_step` Paint reach, `abyssal_drill` Metal stop, `on_bounce` burrow emerge, and Terrain-Flux runes `38..=53`) alongside the `"float"` alias and refreshed stat numbers for `heavy_mortar`, `knockback_surge`, `cataclysm_charge`, and `abyssal_homing`.
- Kept both `every_builtin_module_has_bespoke_tooltip_summary` (updated to `>= 54` modules and `640-cell flood`) and `all_juice2_and_terrain_flux_runes_have_rich_summaries`.

All post-merge CI and browser walk gates ran on a dedicated Fly Sprite (`tooltip-lp-gate`, torn down and verified absent):

- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)`
- **Full CI (`scripts/ci.sh`, `CI_JOBS=4`, `ARTIFICERS_NO_AUDIO=1`):** `=== ci: all green`
  - `cargo fmt --all --check`, `scripts/check-deps.sh` (`10 crates`), `scripts/license-audit.sh` (`643/643` crates, `0` drift, hygiene ok), `scripts/check-wasm-bindgen.sh`
  - `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy -p harness -p net --all-features --all-targets -- -D warnings`, `cargo clippy -p net --target wasm32-unknown-unknown --all-targets -- -D warnings`
  - Headless `nextest`: `605/605` passed (`6` skipped) + doctests (`2` passed) + `net --features wss` (`40/40` passed, `1` skipped) + `harness::join_e2e` (`3/3` passed)
  - Native `client` `nextest`: `109/109` passed (`0` skipped, including `ui_view::tooltip::tests::mobile_long_press_suppresses_release_click_while_short_tap_still_clicks`)
  - `trunk build`, `scripts/p2p-proof.sh` (`p2p-proof: all green`), and INV-2 native vs `wasm32-wasip1` determinism (`seed 1/7/42` + 3 golden replays) all passed.
- **Desktop Browser Walk (`node scripts/ui-walk.mjs`, `1280×720`):**
  - All 9 suites (`A`, `B`, `C`, `D`, `E`, `F`, `K`, `D real`, `F real`) + `Music-1` + `Keys-1` + `P0B Trial Lab` passed.
  - UI-2 coverage: `448/448` visible (100%), `339/339` activated (100%), `29` exempt.
  - UI-8 layout findings at `1280×720`: `0`; UI-10 console errors: `0`.
- **Mobile Browser Walk (`node scripts/ui-walk.mjs --mobile --size 844x390`, `844×390`):**
  - `Suite G` (462 steps) + `Music-1` + `Mobile DOM & Multi-Touch Real Checks` passed.
  - UI-2 coverage: `272/272` visible (100%), `174/174` activated (100%), `19` exempt.
  - UI-8 layout findings at `844×390`: `0`; UI-10 console errors: `0`.
