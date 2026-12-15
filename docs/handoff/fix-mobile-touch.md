# Handoff: Fix-MobileTouch

Surgical P0/P1/P2 fixes for mobile touch usability, desktop scroll views, long share-code overflow, and HUD ergonomics on branch `fix-mobile-touch`.

## Fixed Issues

| ID | Severity | Issue | Fix |
| :--- | :--- | :--- | :--- |
| `MF-P0-1` + `QA-Spellcrafter P0-1` | P0 | `Overflow::scroll_y()` containers (`ScrollClip`) had no touch-drag or desktop `MouseWheel` handler, trapping runes behind the Spellcraft footer on mobile (`844×390`, `800×360`) and desktop (`1280×720`); compact Trial Lab paint dropdown (27 materials) overflowed `y=360`. | Added `ScrollList` / `ScrollTarget` measurement (`max_scroll_y`, `inv_scale_factor`, `layer`, `rect`), vertical touch-drag scrolling (`> 8 px` vertical deadzone that suppresses accidental child clicks on release), and `MouseWheel` scrolling on hovered `ScrollPosition` containers. Persisted scroll offsets across UI rebuilds in `Core::scroll_offsets` (reset on screen/modal/filter transitions). Clamped compact dropdown popups to viewport height (`(usable.y - top - 4.0).max(48.0)`) with `AlignContent::FlexStart` and 4 columns when `> 16` items fit (`usable.x >= 560.0`). |
| `MF-P1-1` | P1 | UI sliders only reacted on `touchStart` inside a segment and froze or snapped back on `touchMove`. | Added `slider_option_at_x()` and continuous `Started → Moved → Ended/Canceled` touch-drag and mouse-drag scrubbing (`0%`–`100%`) across both inner `Hit::Segment` and outer slider `Hit::Node` tracks (`Master`, `Music`, `Effects`, `Ambience`, `UI`, `Brush`, `Shake`, etc.). |
| `MF-P1-2` | P1 | `#artificers-kb-done` and `#artificers-kb-paste` ignored real mobile touch taps because `pointerdown.preventDefault()` suppressed `click` without a touch release activation path. | Added `bindKbButton()` in `crates/client/src/shell.js` with `touchstart`/`pointerdown`/`mousedown` `preventDefault()` + `stopPropagation()` (preventing input blur races) and deduplicated activation (250 ms window) on `touchend` (with 16 px release slop), `pointerup` (`pointerType === 'touch'`), and `click`. |
| `MM-2` | P0 | Exporting a multi-kilobyte `bsl1.` World Canvas map expanded `readout.share.code` vertically and pushed `btn.share.copy` and `btn.share.close` off-screen. | Added `preview_share_code(v, 220)` visual truncation (`<prefix>… (<len> chars)`) and `max_height` (`140px` desktop / `100px` compact) + `Overflow::clip()` on `readout.share.code`, while `btn.share.copy` continues to copy the full intact share code from `UiModel`. |
| `MF-P2-1` | P2 | Starting a turn with the previously selected spell slot on cooldown left that disabled slot selected. | Tracked `prev_my_action` in `crates/ui/src/model/hud.rs` and auto-selected the first ready slot (`0..7`) on turn start if the selected slot is on cooldown. Kept desktop hotkey cooldown feedback (`badge.hud.cast_warn`) via `disabled_hud_key_feedback()`. |
| `MF-P2-2` | P2 | `Pause → Exit Trial Lab` popped `"Forfeit the Match?"`; denied clipboard paste on `CompactTouch` told mobile users `"press Ctrl+V"`. | Made `btn.pause.forfeit` return directly to `screen.title` via `self.go_title()` when `self.hud.sandbox` is true. Updated `CompactTouch` clipboard paste failure text in `crates/ui/src/model/mod.rs` to `"Paste failed — tap Paste or long-press to paste"`. |

## Files Changed

- `crates/client/src/ui_view/core.rs` — `Core::scroll_offsets` persistence and lifecycle resets.
- `crates/client/src/ui_view/view.rs` — `ScrollClip` layer & initial `ScrollPosition`, compact dropdown clamping (4-column grid for `> 16` items), `preview_share_code()` + `max_height` clip on `readout.share.code`, unit test `share_code_preview_bounds_long_map_codes`.
- `crates/client/src/ui_view/mod.rs` — `ScrollList` resource initialization and per-frame `ScrollTarget` measurement.
- `crates/client/src/ui_view/input.rs` — Touch-drag & `MouseWheel` scrolling, continuous touch/mouse slider scrubbing (`slider_option_at_x`), unit tests `slider_scrub_maps_edges_and_segments_smoothly` and `scroll_list_respects_layers_and_clamps_bounds`.
- `crates/client/src/ui_view/layout.rs` — Updated 3-click BFS state floor (`seen.len() >= 15`) in `every_reachable_node_is_placed` after removing `Modal::ConfirmForfeit` from Trial Lab exit.
- `crates/client/src/shell.js` — `bindKbButton()` touch-tap handling for `#artificers-kb-done` and `#artificers-kb-paste`.
- `crates/ui/src/model/hud.rs` — Turn-start ready-slot auto-select, cooldown hotkey warning helper, direct Trial Lab exit, unit tests `turn_start_auto_selects_first_ready_spell_when_selected_on_cooldown`, `exit_trial_lab_returns_directly_without_forfeit_modal`, and `compact_touch_paste_failure_omits_ctrl_v`.
- `crates/ui/src/model/mod.rs` — Mobile-appropriate clipboard fallback message and cooldown hotkey hook.
- `crates/ui/src/walk.rs` — Added `badge.hud.cast_warn` to `EXEMPT` (unreachable via touch-only walks now that turn start auto-selects a ready slot).
- `tests/ui/suite_f_match_hud.json` & `tests/ui/mobile/suite_g_phone_play.json` — Updated Turn 2 auto-select and direct Trial Lab exit expectations.
- `scripts/ui-walk.mjs` — Removed DOM `.click()` fallback on `#artificers-kb-done`; added permanent Desktop checks (`MM-2 Long Map Share Code Modal`, `Desktop MouseWheel ScrollView`) and Mobile checks (`MF-P1-2` tap gesture on `#artificers-kb-done`, `MF-P2-2` paste hint, `MF-P0-1` Spellcraft touch-drag scroll + Trial Lab 27-material dropdown containment + clean exit, `MF-P1-1` Audio `Master` slider `touchMove` scrub, and mobile `MM-2`).

Zero `Cargo.toml`, `Cargo.lock`, or `flake.lock` changes.

## Verification

Executed on a Fly Sprite (`nix develop`, `rustc 1.97.1 (8bab26f4f 2026-07-14)`):

1. **`CI_JOBS=4 ./scripts/ci.sh`** — `ci: all green`:
   - `fmt`, `check-deps` (10 crates), `check-wasm-bindgen`, `clippy -D warnings` (workspace + `wasm32-unknown-unknown`).
   - `508/508` headless nextest + doctests (including new `ui` unit tests, `suites_pass_headless`, `mobile_suites_pass_headless`, and both crawlers).
   - `40/40` `net --features wss`, `3/3` `harness::join_e2e`, `92/92` native `client` nextest (including new `ui_view` unit tests).
   - `trunk build`, `p2p-proof: all green`, `INV-2` determinism identical across seeds `1, 7, 42` and all 3 golden replays.
2. **Desktop browser walk (`1280×720`)**:
   - Full run (`Suites A–F`, `Suite F (real)`, `Music-1`, `Keys-1`): `392/392` visible (100%), `288/288` activated (100%), `0` UI-8 layout findings, `0` console errors.
   - Re-run covering `Suite C`, `Suite D`, `MM-2 Long Map Share Code Modal` (129,323-char `bsl1.` map code stays inside viewport with intact copy), and `Desktop MouseWheel ScrollView` (`All` & `Mod` tabs reveal `triple_cast` and `twin_fork`): all pass, `0` layout findings, `0` console errors.
3. **Mobile browser walk (`--mobile --size 844x390` and `--mobile --size 800x360`)**:
   - Both viewports pass `Suite G` (454 steps), `Music-1`, and `Mobile DOM & Multi-Touch Real Checks` (including all new `MF-P0-1`, `MF-P1-1`, `MF-P1-2`, `MF-P2-2`, and `MM-2` assertions).
   - Coverage on both viewports: `271/271` visible (100%), `174/174` activated (100%), `20` exempt, `0` UI-8 layout findings, `0` console errors.
4. **Visual screenshot inspection**:
   - Verified rendered screenshots for desktop + mobile `MM-2` long share-code modals (`1280×720`, `844×390`, `800×360`), desktop `MouseWheel` scrolled Spellcraft `All` grid, mobile touch-dragged Spellcraft `Mod` grid (`844×390`, `800×360`), and mobile `touchMove`-scrubbed Audio `Master` slider (`844×390`, `800×360`).
5. **Compute cleanup**:
   - Tore down the Fly Sprite (`fly-dispatch compute down`) and confirmed zero hosts remaining (`hosts_up: 0`).

## Post-Merge Verification (`main` `33c7a69`)

Merged `main` (`33c7a69`, including `Party-2`, `TF-Sim-Polish` SIM 17, `Fix-MobilePaint`, `Fix-TooltipLP`, `Fix-ReconnectCatchup`, and `fix-perf-cache`) into `fix-mobile-touch` (`3a26d0a`). Resolved per-hunk conflicts in `crates/client/src/ui_view/{input,mod,view}.rs`, `crates/ui/src/model/hud.rs`, and `tests/ui/mobile/suite_g_phone_play.json`; updated `Modal::Party` clipboard paste fallback in `crates/ui/src/model/mod.rs` to use `paste_err`; bundled the 4 `Local`s in `pointer_and_keys` into `InputLocals` (staying under Bevy's 16-param system limit alongside `TooltipState`) and made `scrolls: Option<Res<ScrollList>>` so minimal unit-test apps pass without extra resource setup.

Executed on a `debug=0` Fly Sprite (`nix develop`, `rustc 1.97.1 (8bab26f4f 2026-07-14)`, `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CI_JOBS=4 ARTIFICERS_NO_AUDIO=1`):

1. **`nix develop --command scripts/ci.sh`** — `=== ci: all green`:
   - `fmt`, `check-deps`, `license-audit`, `check-wasm-bindgen`, `clippy -D warnings` (workspace + `wasm32-unknown-unknown`).
   - `674/674` headless nextest + doctests (`7` skipped), `46/46` `net --features wss` (`1` skipped), `3/3` `harness::join_e2e`, `133/133` native `client` nextest.
   - `trunk build`, `p2p-proof: all green`, `INV-2` determinism identical across seeds `1, 7, 42` and all 3 SIM 17 golden replays.
2. **Desktop browser walk (`1280×720`)** — `nix develop --command node scripts/ui-walk.mjs`:
   - All 10 suites + real checks passed: Suites `A`, `B`, `C`, `D`, `E`, `F`, `H` (Party-2), `K` (Anvil), `Suite D (real)`, `Suite F (real)`, `Music-1`, `Keys-1`, `MM-2 Long Map Share Code Modal`, `Desktop MouseWheel ScrollView`, and `Live Continuous Drag-Paint Before Release`.
   - `UI-2`: `522/522` visible (`100%`), `355/387` activated (`91%`), `44` exempt; `UI-8`: `0` layout findings; `UI-10`: `0` console errors.
3. **Mobile browser walk (`--mobile --size 844x390` and `--mobile --size 800x360`)**:
   - Both viewports passed `Suite G` (516 steps, incl. CompactTouch Party-2 section 7), `Music-1`, and `Mobile DOM & Multi-Touch Real Checks` (incl. `MF-P0-1`, `MF-P1-1`, `MF-P1-2`, `MF-P2-2`, and `MM-2`).
   - `UI-2` on both `844×390` and `800×360`: `298/298` visible (`100%`), `190/190` activated (`100%`), `34` exempt; `UI-8`: `0` layout findings; `UI-10`: `0` console errors.
4. **Local hygiene & compute cleanup**:
   - `scripts/license-audit.sh --check`: `ALL CHECKS PASSED`.
   - Tore down Fly Sprite `mobile-touch-gate` (`fly-dispatch compute down`) and verified `hosts_up: 0`.
