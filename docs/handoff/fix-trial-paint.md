# Fix-TrialPaint-QA Handoff — Trial Lab Live Paint, QA Harness Punctuation, Roster/Copy Polish & Edge-Recovery Guards

**Branch:** `fix-trial-paint` (branched off `d197f4e`, merged `main` `2c21b15`)  
**Scope:** 7 surgical fixes resolving `QA-Chaos-Spellbooks P1 #2`, `QA-Mobile-Editors ME-P1-2 / ME-P1-3 / ME-P2-2`, `QA-Edge-Recovery P2-1 / P2-2`, and Trial Lab freehand paint spell (`Act::CastStroke`) dispatch in `Net::step_sandbox`, plus permanent unit and browser regression coverage. Zero changes to `Cargo.*`, `flake.*`, `crates/sim`, `crates/proto`, `crates/net`, or `crates/relay`.

---

## Summary of Fixes

### 1. `QA-Chaos-Spellbooks P1 #2` — Trial Lab `Live Paint Material` Real Mouse Input
- **Files:** `crates/client/src/ui_view/input.rs`, `crates/client/src/play.rs`, `crates/client/src/camera.rs`, `crates/ui/src/model/hud.rs`
- **Root Cause:** `ui_view/input.rs` previously returned `None` for all `canvas.hud.world` pointer events whenever `crate::play::match_running()` was `true` (which includes real Trial Lab `Link::Sandbox`), causing `Shift+Click` and `Shift+Drag` to fall through to C2 cast input and fire the equipped spell instead of painting material cells.
- **Fix:**
  - In Trial Lab (`Screen::Match { sandbox: true }` / `TurnPhase::Sandbox`), when `Shift` is held on `canvas.hud.world`, `ui_view/input.rs` sets `gate.pointer_captured = true` (preventing C2 spell aim/charge/cast in `crates/client/src/input.rs`), maps the cursor to the exact visible sim cell via `CameraRig::screen_to_cell` (falling back to `canvas_px` in stub/headless mode), streams live `CanvasOp::Paint` on `Shift+Click` and `Shift+Drag` strokes (`>= 4` cell spacing), and allows `release_action` to emit `CanvasOp::Paint` / `CanvasOp::DragPath` without dropping them.
  - Optimized `Net::paint_world` in `crates/client/src/play.rs` to queue one centered `SandboxOp::Paint { radius: 4 }` stamp per single click and spatially subsampled stamps (`>= 4 px` apart) per drag stroke, and exposed `paint_ops` and `paint_mat_cells` in `window.__artificers_game.state()`.
  - Added a discoverable tooltip on `select.sandbox.paint_mat` documenting `Shift+Click / Shift+Drag`.
- **Tests:**
  - Unit test: `crates/client/src/ui_view/input.rs::trial_lab_shift_click_and_drag_paint_cells_without_casting`
  - Browser CI: `scripts/ui-walk.mjs` P0B Trial Lab section selects `Gunpowder`, sends real CDP `Shift+Click` and `Shift+Drag` on `canvas.hud.world`, and asserts `paint_ops` and `paint_mat_cells` increase while `cast_seq` remains unchanged.

### 2. `ME-P1-2` — `scripts/qa-seat.mjs` Punctuation VK Mapping & Legacy `hud.wizard` Regex
- **Files:** `scripts/qa-seat.mjs`, `scripts/qa-seat-smoke.mjs`
- **Root Cause:** `typeChar` passed `ch.toUpperCase().charCodeAt(0)` as `windowsVirtualKeyCode` for punctuation, turning `.` (ASCII 46) into `VK_DELETE` and `#` (ASCII 35) into `VK_END` inside `#artificers-kb-bar`, corrupting `arb2.`/`bss1.`/`#ff55aa` input. Line 475 also still matched `/^hud\.wizard\.\d+\.hp$/` instead of `hud.artificer.<n>.hp`.
- **Fix:**
  - Added explicit `CHAR_KEYS` / `charKeyInfo` mapping US keyboard punctuation to proper DOM codes and OEM virtual keycodes (e.g. `.` → `Period/190`, `#` → `Digit3/51`, `-` → `Minus/189`; unmapped/Unicode → `vk: 0`), ensuring punctuation never emits navigation/deletion keys.
  - Updated event-log HP diff regex from `hud.wizard.\d+.hp` to `hud.artificer.\d+.hp`.
- **Tests:**
  - Live CDP smoke test (`scripts/qa-seat-smoke.mjs`): verifies typing `"Dr.Pyra#1-A"` into `input.create.player_name` preserves `.`, `#`, and `-` verbatim on both desktop (`1280×720`) and mobile touch `#artificers-kb-bar` (`844×390`), supports default CompactTouch floating-joystick movement alongside classic hold pads, and waits for turn resolve to settle before forfeiting.

### 3. `ME-P1-3` — Trial Lab Roster Name
- **Files:** `crates/client/src/play.rs`, `crates/ui/src/model/hud.rs`
- **Root Cause:** `Net::open_sandbox` seeded the local seat name as `"Trial Lab"`, bypassing `UX-0`'s `"Sandbox"` → `"Artificer (You)"` normalization and displaying `"Trial Lab (You)"` (truncating to `"Trial..."` on mobile).
- **Fix:** Set Trial Lab's local seat name to `"Artificer"` in `Net::open_sandbox` and normalize both `"Sandbox"` and `"Trial Lab"` in `crates/ui/src/model/hud.rs` so the roster card consistently displays `"Artificer (You)"` (matching `UX-0` and keeping Suite F / Suite G green).
- **Tests:**
  - Unit tests: `crates/ui/src/model/hud.rs::trial_lab_roster_normalizes_trial_lab_name_and_material_display_spaces_pascal_case`, `crates/client/src/play.rs::trial_lab_realtime_7_slots_swift_respawn_reset_pause_and_exit`
  - Browser CI: `scripts/ui-walk.mjs` asserts `hud.artificer.0.hp.label === "Artificer (You)"` in Trial Lab.

### 4. `ME-P2-2` — Spaced Display Names for `PascalCase` Materials & Stamps
- **Files:** `crates/ui/src/keywords.rs`, `crates/ui/src/model/hud.rs`, `crates/ui/src/model/canvas.rs`, `crates/client/src/ui_view/view.rs`, `crates/client/src/ui_view/theme.rs`
- **Fix:**
  - Added `ui::keywords::material_display(&str) -> &str` mapping `BouncyShroom` → `Bouncy Shroom`, `ArcaneFlux` → `Arcane Flux`, `HexOoze` → `Hex Ooze`, `ToxicGas` → `Toxic Gas`, and `OilVapor` → `Oil Vapor`.
  - Applied `material_display` to `select.sandbox.paint_mat` and `select.craft.mat_param` closed value display (`value_text`) and open dropdown rows (both desktop and compact) while keeping canonical option keys in `Hit::Option` so existing suites and walkers stay intact (`sandbox_select` accepts both canonical and spaced forms).
  - Updated World Canvas material swatch labels (`palette.canvas.mat.*`) to use `material_display` and updated `Theme::material` to match both canonical and spaced names so swatch colors remain exact. Verified prefab stamps (`Shroom Cluster`, etc.) use spaced labels.
- **Tests:**
  - Unit tests: `crates/ui/src/model/canvas.rs::material_swatches_and_stamps_avoid_unspaced_pascal_case`, `crates/client/src/ui_view/theme.rs::theme_reads_shipped_tokens`, `crates/ui/src/model/hud.rs::trial_lab_roster_normalizes_trial_lab_name_and_material_display_spaces_pascal_case`.

### 5. `QA-Edge-Recovery P2-1` — Double-Click Bleed-Through Guard on Title → World Canvas
- **Files:** `crates/client/src/ui_view/input.rs`
- **Root Cause:** Rapidly double-clicking `btn.title.world_canvas` (e.g. 15 ms gap) opened `screen.world_canvas` on click 1 and landed click 2 on `canvas.canvas.level`, painting a stray pixel dot and triggering `modal.confirm_discard` on Exit.
- **Fix:** Added `EditorCanvasGuard` in `crates/client/src/ui_view/input.rs` that drops in-flight presses across screen transitions and ignores pointer-down strokes on editor canvases (`canvas.canvas.level`, `canvas.wardrobe.grid`) during the first 2 frames / 250 ms after entering `screen.world_canvas` or `screen.pixel_wardrobe` (disarming immediately if the player clicks any non-canvas editor widget). Bundled `Time<Real>`, `CameraRig`, `Actors`, `ScrollList`, and `Query<&mut ScrollPosition>` into a `#[derive(bevy::ecs::system::SystemParam)]` `WorldInputContext<'w, 's>` (all resources optional) so `pointer_and_keys` stays well under Bevy's 16-param system limit after merging `Fix-MobileTouch`, preserves desktop mouse-wheel / touch scroll / slider scrub, and keeps minimal headless Bevy unit-test apps (e.g. `ui_view::tooltip::tests`) running cleanly.
- **Tests:**
  - Unit test: `crates/client/src/ui_view/input.rs::editor_canvas_guard_blocks_double_click_bleed_through`
  - Browser CI: `scripts/ui-walk.mjs` sends a 15 ms double-click on `btn.title.world_canvas` and asserts `btn.canvas.undo` remains disabled and `btn.canvas.exit` returns directly to `screen.title` with zero open modals.

### 6. `QA-Edge-Recovery P2-2` — Clear Stale `err.join.not_found` in `modal.lobby_join`
- **Files:** `crates/ui/src/model/lobby.rs`
- **Root Cause:** Editing `input.join.room_code` only cleared `err.join.invalid_format`, and `btn.join.confirm` only cleared `err.join.*` on valid submissions, leaving a previous `err.join.not_found` stacked beneath `err.join.invalid_format`.
- **Fix:** Clear `err.join.not_found`, `err.join.room_full`, `err.join.in_progress`, and `err.join.invalid_format` on `input.join.room_code` edits, and call `self.clear_errs("err.join.")` at the start of `btn.join.confirm` and inside `join_failed`.
- **Tests:**
  - Unit test: `crates/ui/src/model/lobby.rs::join_modal_clears_stale_not_found_on_edit_and_invalid_submit`.

### 7. Trial Lab Freehand Paint Spells (`Act::CastStroke`) in `Net::step_sandbox`
- **Files:** `crates/client/src/play.rs`
- **Root Cause:** Unlike `Net::input_for`, `Net::step_sandbox` never consumed `human.stroke.take()` into `Act::CastStroke`, silently dropping freehand paint spells (e.g. `Geoclast` Slot 0 `Runic Painter`) in Trial Lab (`Link::Sandbox`) on both desktop and mobile.
- **Fix:** Mirror `Net::input_for`'s `if act.is_none() && let Some((slot, stroke)) = human.stroke.take()` → `Act::CastStroke { slot, stroke }` inside `Net::step_sandbox`.
- **Tests:**
  - Unit test: `crates/client/src/play.rs::trial_lab_freehand_cast_stroke_commits_in_sandbox` (equips `Geoclast`, enters real Trial Lab, queues `human.stroke` on Slot 0, verifies `human.stroke` is consumed, `SimEvent::Cast { slot: 0 }` fires, and painted `Stone` cells are placed into the live sim).

---

## Verification Gate Results (Post-Merge `2c21b15`)

Verified on a Fly Sprite (`CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CI_JOBS=4 ARTIFICERS_NO_AUDIO=1`) with **`rustc 1.97.1 (8bab26f4f 2026-07-14)`** and local `scripts/license-audit.sh --check`:

1. **`nix develop --command scripts/ci.sh`:** `=== ci: all green`
   - `fmt`, `dep-check`, `license-audit.sh --check` (`ALL CHECKS PASSED`), `wasm-bindgen` pin, `clippy -D warnings` (workspace native + wasm32 `net`)
   - Headless crates: `680 passed (3 slow), 7 skipped` (incl. `join_modal_clears_stale_not_found_on_edit_and_invalid_submit`, `p2p_guest_preserves_join_name_and_hides_copy_link`, `p2p_host_modal_auto_closes_with_toast_when_guest_joins`)
   - `net` session tests: `46 passed, 1 skipped`
   - `harness::join_e2e`: `3 passed, 0 skipped`
   - Native `client` tests: `136 passed, 0 skipped` (incl. `trial_lab_freehand_cast_stroke_commits_in_sandbox`, `trial_lab_shift_click_and_drag_paint_cells_without_casting`, `editor_canvas_guard_blocks_double_click_bleed_through`, `scroll_list_respects_layers_and_clamps_bounds`, `slider_scrub_maps_edges_and_segments_smoothly`, `mobile_long_press_suppresses_release_click_while_short_tap_still_clicks`)
   - `trunk build` wasm client + `p2p-proof: all green` + `INV-2` (`native` vs `wasm32-wasip1` `wasmtime`, seeds 1/7/42 identical)
2. **`nix develop --command node scripts/ui-walk.mjs` (`1280x720`):** ALL PASS
   - Suites A (134), B (248), C (188), D (109), E (87), F (133), H (91), K (113), D real (51), F real (53), Music-1, Keys-1, MM-2 Long Map Share Code Modal, Desktop MouseWheel ScrollView, P0B Trial Lab (incl. `Artificer (You)`, live `Shift+Click/Drag` Gunpowder paint without firing spell, 15 ms double-click Title → World Canvas bleed-through guard), Live Continuous Drag-Paint Before Release (World Canvas + Pixel Wardrobe + Anvil + single-stroke Undo)
   - **UI-2:** visible `523/523` (100%), activated `355/387` (91%), 44 exempt
   - **UI-8:** `0` layout findings at `1280x720`
   - **UI-10:** `0` console errors
3. **`nix develop --command node scripts/ui-walk.mjs --mobile --size 844x390`:** ALL PASS
   - Suite G (517 steps), Music-1, Mobile DOM & Multi-Touch Real Checks
   - **UI-2:** visible `299/299` (100%), activated `190/190` (100%), 34 exempt
   - **UI-8:** `0` layout findings at `844x390`
   - **UI-10:** `0` console errors
4. **`nix develop --command node scripts/qa-seat-smoke.mjs`:**
   - `qa-seat-smoke: ALL PASS (1280x720 [acks 55/50, 0 console errors], 844x390 [acks 52/47, 0 console errors])`
5. **`scripts/license-audit.sh --check` (local):** `ALL CHECKS PASSED` (0 local paths, 0 hygiene findings).

### Follow-Up Note (Logged Out of Scope)
- During `qa-seat-smoke.mjs` testing, forfeiting mid-retreat/chaos while fire DoT was ticking exposed a pre-existing client-side stats tracking divergence (`host env 14` vs `guest env 11` with identical `survived 43s`): `Net::step` records `apply_match_events` into `Match.stats` during active-seat speculative ticks (`ls.push_local`) without rolling back `Match.stats` if a remote concede rolls back speculative ticks. Worth tracking in `docs/status.md` Backlog separately.
