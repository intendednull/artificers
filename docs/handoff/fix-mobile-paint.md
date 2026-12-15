# Fix-MobilePaint Handoff

**Branch:** `fix-mobile-paint` (rebased / fast-forwarded onto `main` `0d1d065`)
**Scope:** Hotfix for `QA-SIM16-Mobile` Cycle 3 findings `P0-1`, `P1-1`, `P1-2`, and `P1-3` in `crates/client` (`paint.rs`, `pointer.rs`, plus a `#[cfg(test)]` constructor on `CameraRig` in `camera.rs`). Zero `Cargo.toml`, `Cargo.lock`, `flake.*`, or `crates/sim/**` edits (`SIM_VERSION` remains 16).

---

## 1. Root Causes & Fixes

### 1.1 `[P0-1]` Mobile Touch Freehand Paint (`Act::CastStroke`) Cancelled 100% of Strokes on Release
- **Root cause (`crates/client/src/paint.rs`, `crates/client/src/ui_view/input.rs`):**
  - `ui_view::input::pointer_and_keys` unconditionally sets `gate.pointer_captured = !in_match || modal || pointer.touch_active() || (under.is_some() && !world)`.
  - `paint::paint_input` inside `if pointer.touch_active()` checked `if aborted_by_pinch_or_cancel || gate.pointer_captured { paint.cancel(); }`, so every touch paint release unconditionally hit the cancel branch and dropped `Act::CastStroke`.
- **Fix (`crates/client/src/paint.rs`):**
  - Added pure helpers `hit_is_non_world_ui(hit)` and `should_commit_touch_paint(aborted_by_pinch_or_cancel, ui_in_match, ui_modal, release_over_ui, sample_count, drag_px)`.
  - Touch paint release no longer checks `gate.pointer_captured`. Instead it resolves the finger's release position in logical viewport coordinates (`touch_logical_pos` on wasm32, falling back to `touch_last_screen`), includes any final sample before commit, and commits `Act::CastStroke` on valid world-canvas strokes while cancelling cleanly when:
    - the gesture was aborted by two-finger pinch/pan (`TouchRole::PinchPan`), `× Cancel` (`TouchRole::Cancelled`), or OS touch cancel,
    - the release lands on non-world UI (`hit_is_non_world_ui`, e.g., `btn.hud.touch.cancel_cast`, spell dock slots, `Pause`, blockers, scrims),
    - a modal is open or the active screen is not `screen.match_hud`, or
    - the stroke does not meet the touch drag deadzone (`P1-3`).
  - Hardened `paint.cancel_requested` clearing so a delayed click-release `cancel_requested` from tapping `btn.hud.touch.cancel_cast` clears cleanly without poisoning a subsequent stroke started on the next frame.

### 1.2 `[P1-1]` Floating Joystick Left-40% Zone Stole Single-Finger Paint Around Left-Spawned Artificers
- **Root cause (`crates/client/src/pointer.rs`):**
  - `JOYSTICK_ZONE_WIDTH_FRAC = 0.40` covers left-side spawns (e.g. Seat 0 on `The Drowned Apothecary` around `~33%` width, `~45%` height), so starting a single-finger paint stroke over/left of Seat 0 was captured by `TouchRole::Joystick`.
- **Fix (`crates/client/src/pointer.rs`, `crates/client/src/paint.rs`):**
  - Added `paint_joystick_zone(viewport, safe_area)` narrowing joystick capture during `paint_mode` to the bottom-left corner (`PAINT_JOYSTICK_ZONE_WIDTH_FRAC = 0.22`, `PAINT_JOYSTICK_ZONE_HEIGHT_FRAC = 0.45`, bounded around `joystick_rest_center`).
  - Added `Pointer::reclassify_paint_joystick_touches(viewport, safe_area, is_just_pressed)` called in `paint_input` (before `input::read_input` and `joystick::update`): newly pressed `TouchRole::Joystick` touches outside `paint_joystick_zone` are reclassified to arena paint (`TouchRole::Slingshot`, or `TouchRole::PinchPan` if another arena finger is already painting), syncing `c.joystick_state = pointer.joystick`.
  - Already-engaged joystick fingers dragged outside the corner are never stolen, and simultaneous two-thumb bottom-left movement + arena painting continues to work.

### 1.3 `[P1-2]` World-Anchored `INK %` Paint Gauge Crowded `× Cancel` Pill on `800×360`
- **Root cause (`crates/client/src/paint.rs`):**
  - `render_paint_overlay` placed the `SCREEN_LAYER` `INK N% (<Material>)` label at `wiz_scr.y + max(44*ppc + 42, 86)` clamped only to `rig.view.y * 0.5 - 24`, crowding/overlapping `btn.hud.touch.cancel_cast` (`y = 50..94`) on compact mobile viewports.
- **Fix (`crates/client/src/paint.rs`):**
  - Extracted pure `paint_gauge_screen_pos(wiz_scr, ppc, view, compact_touch, safe_area, cancel_rect_css)`.
  - In `CompactTouch`, uses a tighter vertical offset (`(30*ppc + 24).clamp(48, 62)`), reads live `btn.hud.touch.cancel_cast` bounds from `HitList` (with `y = 94` fallback), clamps strictly below `cancel_bottom + 10 px` clearance and above the bottom spell dock (`72 px` + safe area), and clamps horizontally inside safe-area viewport bounds (`±96 px` half-width).

### 1.4 `[P1-3]` Accidental 0-px Touch Tap Could Burn Turn on Paint Slots
- **Root cause (`crates/client/src/paint.rs`):**
  - Touch paint recorded the initial `touchStart` cell immediately with no minimum drag threshold.
- **Fix (`crates/client/src/paint.rs`):**
  - Tracked cumulative logical CSS drag distance (`touch_drag_px`) across touch moves and release.
  - Added `TOUCH_PAINT_MIN_DRAG_PX = 8.0` and `touch_stroke_meets_deadzone(sample_count, drag_px)` requiring both `sample_count >= 2` and `drag_px >= 8.0`; shorter taps cancel cleanly without emitting `Act::CastStroke`.

---

## 2. Automated Regression Tests Added (Rule 13)

- `crates/client/src/paint.rs`:
  - `paint::tests::mobile_touch_paint_commits_despite_gate_pointer_captured`
  - `paint::tests::mobile_touch_zero_px_tap_cancels_without_committing`
  - `paint::tests::mobile_touch_pinch_and_cancel_abort_cleanly_without_poisoning_next_stroke`
  - `paint::tests::mobile_touch_release_over_ui_or_modal_cancels_while_world_canvas_commits`
  - `paint::tests::compact_touch_ink_gauge_clears_cancel_pill_and_viewport_on_800x360_and_844x390`
- `crates/client/src/pointer.rs`:
  - `pointer::tests::paint_joystick_zone_narrows_to_bottom_left_and_supports_two_thumb_paint`
- `crates/client/src/camera.rs`:
  - `#[cfg(test)] CameraRig::for_test` helper used by `paint_test_app()`.

---

## 3. Verification Gate Results

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from `flake.nix`, `CI_JOBS=4`, `ARTIFICERS_NO_AUDIO=1`).

1. **Full CI gate (`scripts/ci.sh`):**
   - Command: `CARGO_TARGET_DIR=$TARGET CI_JOBS=4 ARTIFICERS_NO_AUDIO=1 nice -n 10 nix develop -c scripts/ci.sh`
   - Result: **`=== ci: all green`**
   - Details: `fmt`, `check-deps` (10 crates), `license-audit` (643/643 crates, 0 drift, hygiene ok), `check-wasm-bindgen` (`0.2.126`), workspace + `harness`/`net --all-features` + `net wasm32` clippy `-D warnings`, headless nextest + doc-tests, native `client` nextest (`114/114 passed`, including `17/17` in `paint::tests` + `pointer::tests`), `trunk build` (`dist/client-b713819a06449bc6_bg.wasm`), `p2p-proof: all green`, INV-2 native vs `wasm32-wasip1` (seeds 1/7/42 + 3 golden replays identical).
2. **Desktop UI walk (`1280×720`):**
   - Command: `CARGO_TARGET_DIR=$TARGET nice -n 10 nix develop -c node scripts/ui-walk.mjs`
   - Result: **9/9 suites (A–F, K, real D, real F) + Music-1 + Keys-1 + P0B Trial Lab PASSED**
   - `UI-2`: `visible 448/448 (100%), activated 339/339 (100%), 29 exempt`
   - `UI-8`: `0` layout findings; `UI-10`: `0` console errors.
3. **Mobile UI walk (`844×390`):**
   - Command: `CARGO_TARGET_DIR=$TARGET nice -n 10 nix develop -c node scripts/ui-walk.mjs --mobile --size 844x390`
   - Result: **Suite G (462 steps) + Music-1 + Mobile DOM & Multi-Touch Real Checks PASSED**
   - `UI-2`: `visible 272/272 (100%), activated 174/174 (100%), 19 exempt`
   - `UI-8`: `0` layout findings; `UI-10`: `0` console errors.
4. **Mobile UI walk (`800×360`):**
   - Command: `CARGO_TARGET_DIR=$TARGET nice -n 10 nix develop -c node scripts/ui-walk.mjs --mobile --size 800x360`
   - Result: **Suite G (462 steps) + Music-1 + Mobile DOM & Multi-Touch Real Checks PASSED**
   - `UI-2`: `visible 272/272 (100%), activated 174/174 (100%), 19 exempt`
   - `UI-8`: `0` layout findings; `UI-10`: `0` console errors.
5. **Live Chromium CDP touch-paint verification (`Quick Duel`, `Geoclast` Slot 0 `Runic Painter`):**
   - Both `844×390` and `800×360`: verified `0 px` tap cancels (`P1-3`), drag-and-lift over `btn.hud.spell.2` cancels (`P0-1` release-over-UI safety), 2nd-finger `× Cancel` cancels without poisoning next stroke, and single-finger drag starting in Seat 0 left zone (`0.33*W, 0.45*H`) commits `Act::CastStroke` (`P0-1` + `P1-1`, `cast_seq` increments and turn transitions to `Retreat`).

---

## 4. Open Finding (Out of Scope — Logged for Follow-Up)

- **Trial Lab (`Sandbox`) `Net::step_sandbox` drops `human.stroke` (`crates/client/src/play.rs:1652-1664`):**
  - Unlike `Net::input_for` (`crates/client/src/play.rs:1691-1695`), `Net::step_sandbox` never consumes `human.stroke.take()` into `Act::CastStroke`, so freehand paint commits in Trial Lab (both desktop and mobile) are currently dropped in `play.rs` even after `paint.rs` commits them into `HumanFrame.stroke`.
  - Held out of scope for `Fix-MobilePaint` (matches the existing `fix-trial-paint` track slot).
