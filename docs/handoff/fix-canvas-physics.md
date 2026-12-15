# Handoff: `Fix-CanvasPhysics` (`MM-3` Real `Sim` Live Physics + `MM-5` Prefab Stamps + Live Continuous Drag-Paint)

- **Branch:** `fix-canvas-physics` (merged with `main` `36cd871`)
- **Author:** Gemini 4 Neon
- **Scope:**
  1. **`MM-3` (P0):** World Canvas `Live Physics` backed by real deterministic `sim::Sim` (replaces static stub).
  2. **`MM-5` (P1):** World Canvas prefab stamps scaled to impactful 14–22 px structures with accurate materials (`Crystal` in `Crystal Chandelier`, `BouncyShroom` in `Shroom Cluster`, sealed `Crystal` liner in `Acid Vat`).
  3. **Operator Live Drag-Paint Fix:** Continuous real-time drag-painting before mouse/touch release across **World Canvas** (`canvas.canvas.level`), **Pixel Wardrobe** (`canvas.wardrobe.grid`), and **Anvil Item Painter** (`canvas.anvil.grid`) with single-stroke Undo, while preserving full `CanvasOp::DragPath` compatibility.
  4. `SIM_VERSION` unchanged (`16` at `36cd871`); zero touches to `Cargo.*`, `flake.*`, `crates/proto`, `crates/net`, or `crates/relay`. Minimal localized edits in `crates/ui/src/model/wardrobe.rs` (zero edits to `view_wardrobe` layout/preview widgets).

## Summary of Changes

### 1. `MM-3` (P0) — Real Falling-Sand `Sim` Live Physics in World Canvas
- **`crates/sim/src/sim.rs`:**
  - Added deterministic `Sim::preview_grid(tables, seed, w, h, mats, gravity, wind) -> Result<Sim, InitError>` to construct a zero-artificer `TurnPhase::Sandbox` `Sim` over a raw painted material grid using the bundled `Tables` (all 27 materials and reactions), honouring the map's gravity and wind presets without panicking on invalid input.
  - Added `Sim::set_preview_env(gravity, wind)` and `Sim::paint_cell(x, y, mat)` (preserving INV-4 between ticks while waking the 3×3 neighbourhood so ephemeral painting during `Live Physics` triggers immediate reactions).
  - Existing match simulation behaviour, state hashing, and snapshot format are untouched (`SIM_VERSION` unchanged; INV-1 / INV-2 golden replays verified identical).
- **`crates/client/src/play.rs`:**
  - Replaced the `ScriptedSim::level_physics` stub in `ClientSim` with a real `LevelPhysics` runner backed by `sim::Sim`, isolated per `ClientSim` instance inside a `Send + Clone` mutex slot.
  - Steps deterministically at `sim::TICKS_PER_SECOND` (60 Hz), bounded per frame (`MAX_TICKS_PER_CALL = 8`), drains its own private `SimEvent` buffer without touching the audio pipeline (respecting `P0A` audio silence on editors and screen exit), and drops cleanly on stop/toggle-OFF/reset/exit.
  - Updated `play::tests::custom_world_canvas_map_loads_in_local_quick_duel_and_rematch` sample point `(256, 220)` → `(256, 216)` to sample the interior `Gunpowder` core of the scaled 16×16 `Gunpowder Keg` stamp (`y=220` is now its lower `Metal` barrel hoop).
- **`crates/client/src/ui_view/core.rs`, `canvas.rs`, `mod.rs`:**
  - `Core::flush_effects()` synchronizes `UiEffect::LevelPhysics { running }`, live ephemeral `UiEffect::Painted` strokes on `canvas.canvas.level`, and live gravity/wind preset changes into `ClientSim` across both native and `wasm32`.
  - `CanvasImages::update()` renders the live `Sim` cell buffer on every tick while `Live Physics` is active, overlays any in-progress `Line` rubber-band preview (`model.level_line_preview_cells()`), and switches seamlessly back to the restored pre-physics `LevelDoc` when toggled OFF or reset.
- **`crates/ui/src/model/canvas.rs`, `mod.rs`:**
  - Toggling `btn.canvas.test_physics` OFF restores the exact pre-physics `LevelDoc` snapshot (`pre_test`) and clears the physics tick readout, matching `btn.canvas.reset_blueprint` byte-for-byte.
  - Ephemeral strokes painted while `Live Physics` is running do not pollute the author's pre-physics undo/redo stack or dirty flag.
  - Importing a map or exiting to Title cleanly stops `Live Physics` and clears `pre_test` with zero state leaks.

### 2. `MM-5` (P1) — World Canvas Prefab Stamps Material & Scale Fix
- **`crates/ui/src/model/canvas.rs` (`stamp_shape`):**
  - Replaced the 3–7 px placeholder rectangles with recognizable, full-scale (14–22 world px) ASCII-authored reactive structures using real materials from `content/materials.ron`:
    - **Gunpowder Keg (`16×16`):** iron-hooped `Wood` + `Metal` barrel packed with `Gunpowder`.
    - **Oil Lantern (`14×20`):** hanging `Metal` frame with a fragile `Crystal` glass globe filled with `Oil`.
    - **Acid Vat (`22×16`):** `Metal`-framed alchemical tank with an acid-proof 3-px `Crystal` liner holding `Acid` (physically stable when untouched; breaching the liner spills `Acid` onto the outer `Metal` frame to vent `ToxicGas`).
    - **Crystal Chandelier (`22×18`):** `Metal` ceiling chain/crossbar with tiered purple `Crystal` arms and hanging prism drops — **zero `Ice` cells**.
    - **Shroom Cluster (`20×14`):** triple `BouncyShroom` fungal domes on `Wood` stalks and `Dirt` base — **zero `Slime` cells**.

### 3. Live Continuous Drag-Paint & Single-Stroke Undo Across All 3 Editors
- **Root cause:** `crates/client/src/ui_view/input.rs` previously accumulated pointer drag points into `press.path` while held and emitted nothing to `UiModel` until mouse/touch release fired `CanvasOp::DragPath(path)`.
- **`crates/ui/src/lib.rs`:** Added `CanvasOp::StrokeStart { x, y }`, `CanvasOp::StrokeMove { x, y }`, and `CanvasOp::StrokeEnd { x, y }` while preserving `Paint`, `ClickAt`, and `DragPath` unchanged for full backwards compatibility with all existing suites (`Suite D`, `Suite E`, `Suite K`, `Suite D real`).
- **`crates/client/src/ui_view/input.rs`:**
  - Marked editor paint canvases (`canvas.canvas.level`, `canvas.wardrobe.grid`, `canvas.anvil.grid`) as live-stroke canvases (`is_live_paint_canvas`).
  - Both desktop mouse and touch drags now emit `StrokeStart` on press, `StrokeMove` on every moved canvas pixel while held, and `StrokeEnd` on release, cancel, or focus loss (`finish_dangling_live_stroke`). Non-editor canvases (`canvas.hud.world`, `canvas.craft.testbox`) remain on their existing `release_action` path.
- **World Canvas (`crates/ui/src/model/canvas.rs` & `crates/client/src/ui_view/canvas.rs`):**
  - Freehand tools (`Pencil`, `Eraser`, `Spray`) paint interpolated segments continuously on `StrokeStart` and every `StrokeMove` at the exact same brush size/material they commit as, streaming `UiEffect::Painted` live into `Sim::paint_cell` when `Live Physics` is running, and pushing at most **1 Undo snapshot** for the entire drag (0 during `Live Physics` or no-op drags).
  - `Line` tool renders a live rubber-band line from the anchor to the current cursor without leaving intermediate trails (restoring from the stroke baseline in blueprint mode, and rendering via `LevelLinePreview` / `level_line_preview_cells()` overlay during `Live Physics` before committing on `StrokeEnd`), with **1 Undo snapshot** for the drag.
  - One-shot tools (`Fill`, `Spawn`, `Stamp`) apply immediately on `StrokeStart` (`OneShot`).
- **Pixel Wardrobe (`crates/ui/src/model/wardrobe.rs` & `crates/ui/src/model/mod.rs`):**
  - Added bounded `undo`/`redo` stacks (`WARDROBE_HISTORY = 30`), `ActiveWardrobeStroke`, and continuous Bresenham-interpolated `StrokeStart`/`StrokeMove`/`StrokeEnd` painting with **1 Undo snapshot** per drag, wired to `Ctrl+Z` (undo) and `Ctrl+Y` / `Ctrl+Shift+Z` (redo) on `Screen::PixelWardrobe`.
  - Kept edits strictly localized to `WardrobeState` / `wardrobe_canvas` (zero edits to `view_wardrobe`).
- **Anvil Item Painter (`crates/ui/src/model/anvil.rs`):**
  - Added `ActiveAnvilStroke` and `stroke_start()`/`stroke_move()`/`stroke_end()` supporting `Pencil`, `Eraser`, `Fill`, and `mirror_x`, bumping `rev` live on every changed pixel (so `AnvilTextures::update` repaints immediately while dragging) and pushing at most **1 Undo snapshot** per drag.
- **Browser Walk Harness (`scripts/ui-walk.mjs`):**
  - Added `Live Continuous Drag-Paint Before Release` desktop check exercising real CDP `mousePressed` + `mouseMoved` **without** `mouseReleased` across World Canvas (Pencil + Line), Pixel Wardrobe (`hat` slot + `Ctrl+Z`), and Anvil Item Painter (+ `btn.anvil.undo`), asserting visible cell/frame mutation before release and single-stroke Undo revert.
  - Fixed `press(combo)` modifier key timing in `scripts/ui-walk.mjs` (`await synced()` between modifier down, key down, and modifier up) so `ButtonInput<KeyCode>` observes held modifiers on `Ctrl+KeyZ` in `manual_clock` mode.

### 4. Permanent Automated Tests (Rule 13)
- `crates/sim/src/sim.rs` — `sim::tests::preview_grid_runs_ca_and_paint_cell_preserves_inv4`: verifies `Sim::preview_grid`, wind preset initialization, falling powder physics, and `paint_cell` INV-4 compliance.
- `crates/ui/src/model/canvas.rs` — `model::canvas::tests::prefab_stamps_have_impactful_scale_and_accurate_materials`: asserts exact bounding boxes, signature reactive material counts, zero `Ice` in `crystal_chandelier`, zero `Slime` in `shroom_cluster`, and strict 8-neighbour `Acid`/`Metal` separation in `acid_vat`.
- `crates/ui/src/model/canvas.rs` — `model::canvas::tests::live_physics_toggle_off_and_reset_restore_blueprint_byte_for_byte`: asserts both toggle-OFF and `Reset Blueprint` restore `LevelDoc::to_bytes()` identically.
- `crates/ui/src/model/canvas.rs` — `model::canvas::tests::live_drag_paint_mutates_world_canvas_before_release_with_single_undo`: proves continuous World Canvas drag mutates interpolated cells **before** `StrokeEnd` and pushes exactly 1 Undo entry that reverts the whole drag.
- `crates/ui/src/model/canvas.rs` — `model::canvas::tests::live_line_drag_previews_without_trails_and_single_undo_reverts`: proves live rubber-band `Line` updates cleanly without leaving trails from prior cursor positions, commits cleanly on `StrokeEnd`, and reverts in 1 Undo.
- `crates/ui/src/model/wardrobe.rs` — `model::wardrobe::tests::live_drag_paint_mutates_wardrobe_before_release_with_single_undo`: proves continuous Wardrobe drag mutates pixels **before** `StrokeEnd` and a single `Ctrl+Z` reverts the entire stroke.
- `crates/ui/src/model/anvil.rs` — `model::anvil::tests::live_drag_paint_mutates_anvil_before_release_with_single_undo`: proves continuous Anvil drag mutates pixels and bumps `rev` **before** `StrokeEnd` with 1 Undo entry reverting the stroke.
- `crates/client/src/ui_view/core.rs` — `ui_view::core::tests::world_canvas_live_drag_feeds_live_physics_sim_before_release` (`Mode::Real`): proves dragging on `canvas.canvas.level` during `Live Physics` streams cells into `Sim::paint_cell` before release without polluting the pre-physics Undo stack or blueprint.
- `crates/client/src/ui_view/core.rs` — `ui_view::core::tests::world_canvas_live_physics_moves_sand_water_and_ignites_gunpowder_and_restores_blueprint` (`Mode::Real`): verifies suspended `Sand` and `Water` fall downward, `Fire + Gunpowder` detonates, toggle-OFF and `Reset Blueprint` restore the pre-physics blueprint byte-for-byte, and World Canvas exit stops the sim cleanly.
- `crates/client/src/ui_view/core.rs` — `ui_view::core::tests::world_canvas_prefab_stamps_real_materials_scale_and_stability` (`Mode::Real`): verifies all 5 stamps place their exact bundled materials and remain physics-stable under 30 ticks of `Live Physics`.
- `scripts/ui-walk.mjs` — `Live Continuous Drag-Paint Before Release`: browser regression check verifying live continuous drag-paint **before** `mouseReleased` and single-stroke Undo across World Canvas (Pencil + Line), Pixel Wardrobe, and Anvil Item Painter.

## Post-Merge Verification Evidence

All builds, tests, and browser walks were executed on a Fly Sprite compute host (`CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`, `CI_JOBS=4`, `ARTIFICERS_NO_AUDIO=1`, `rustc 1.97.1 (8bab26f4f 2026-07-14)`):

- **Full CI (`nix develop --command scripts/ci.sh`):** **`=== ci: all green`**
  - `cargo fmt --all --check`: pass
  - `scripts/check-deps.sh` (10 crates), `scripts/license-audit.sh --check` (643/643 crates, 0 drift, hygiene ok), `scripts/check-wasm-bindgen.sh`: pass
  - `cargo clippy --workspace --all-targets -- -D warnings` + `net` on `wasm32-unknown-unknown`: pass (0 warnings)
  - Headless `nextest` (`sim`, `content`, `proto`, `net`, `agent`, `ui`, `harness`, `relay`, `audio`): **637 passed, 0 failed** (3 slow, 7 skipped) + doctests pass
  - `net --features wss` `nextest`: **40 passed, 0 failed** (1 skipped)
  - `harness join_e2e` `nextest`: **3 passed, 0 failed**
  - Native `client` `nextest`: **112 passed, 0 failed** (including all new MM-3, MM-5, live drag-paint, and custom-map tests)
  - `trunk build`: success
  - `scripts/p2p-proof.sh`: all green (34.3s, 20 turns, 0 console errors)
  - `INV-2` native vs `wasm32-wasip1` (`wasmtime`): seeds 1/7/42 + all 3 golden replays (`ignis_v_volta_apothecary`, `vial_v_ignis_gallows`, `volta_v_vial_v_ignis_apothecary`) identical
- **Desktop Browser UI Walk (`nix develop --command node scripts/ui-walk.mjs`, `1280×720`):** **ALL PASS**
  - Suites A, B, C, D, E, F, K, D (real), F (real), Music-1, Keys-1, P0B, **Live Continuous Drag-Paint Before Release** (20.7s): **all PASS**
  - UI-2 coverage: visible **448/448** registered ids (100%), activated **339/339** actionable (100%), 29 exempt
  - UI-8 layout findings at 1280×720: **0**
  - UI-10 console errors: **0**
- **Mobile Browser UI Walk (`nix develop --command node scripts/ui-walk.mjs --mobile --size 844x390`):** **ALL PASS**
  - Suite G (`CompactTouch`, 462 steps), Music-1, Mobile DOM & Multi-Touch Real Checks (25.7s): **all PASS**
  - UI-2 coverage: visible **272/272** registered ids (100%), activated **174/174** actionable (100%), 19 exempt
  - UI-8 layout findings at 844×390: **0**
  - UI-10 console errors: **0**
