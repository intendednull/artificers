# Handoff: `Fix-CanvasPhysics` (`MM-3` Real `Sim` Live Physics + `MM-5` Prefab Stamps)

- **Branch:** `fix-canvas-physics` (branched from `main` `13f3088`)
- **Author:** Gemini 4 Neon
- **Scope:** Surgical fix for QA MapMaker findings **`MM-3`** (P0 — World Canvas `Live Physics` static stub) and **`MM-5`** (P1 — World Canvas prefab stamps microscopic scale + `Crystal Chandelier` painting `Ice` instead of `Crystal`). No UI layout/palette overhaul (`UX-3` scope preserved), no `Cargo.*` or contract-type changes.

## Summary of Changes

### 1. `MM-3` (P0) — Real Falling-Sand `Sim` Live Physics in World Canvas
- **`crates/sim/src/sim.rs`:**
  - Added deterministic `Sim::preview_grid(tables, seed, w, h, mats, gravity, wind) -> Result<Sim, InitError>` to construct a zero-artificer `TurnPhase::Sandbox` `Sim` over a raw painted material grid using the bundled `Tables` (all 27 materials and reactions), honouring the map's gravity and wind presets without panicking on invalid input.
  - Added `Sim::set_preview_env(gravity, wind)` and `Sim::paint_cell(x, y, mat)` (preserving INV-4 between ticks while waking the 3×3 neighbourhood so ephemeral painting during `Live Physics` triggers immediate reactions).
  - Existing match simulation behaviour, state hashing, and snapshot format are untouched (`SIM_VERSION` unchanged; INV-1 / INV-2 golden replays verified identical).
- **`crates/client/src/play.rs`:**
  - Replaced the `ScriptedSim::level_physics` stub in `ClientSim` with a real `LevelPhysics` runner backed by `sim::Sim`, isolated per `ClientSim` instance inside a `Send + Clone` mutex slot.
  - Steps deterministically at `sim::TICKS_PER_SECOND` (60 Hz), bounded per frame (`MAX_TICKS_PER_CALL = 8`), drains its own private `SimEvent` buffer without touching the audio pipeline (respecting `P0A` audio silence on editors and screen exit), and drops cleanly on stop/toggle-OFF/reset/exit.
- **`crates/client/src/ui_view/core.rs`, `canvas.rs`, `mod.rs`:**
  - `Core::flush_effects()` now synchronizes `UiEffect::LevelPhysics { running }`, live ephemeral `UiEffect::Painted` strokes on `canvas.canvas.level`, and live gravity/wind preset changes into `ClientSim` across both native and `wasm32`.
  - `CanvasImages::update()` renders the live `Sim` cell buffer on every tick while `Live Physics` is active, and switches seamlessly back to the restored pre-physics `LevelDoc` when toggled OFF or reset.
- **`crates/ui/src/model/canvas.rs`, `mod.rs`:**
  - Toggling `btn.canvas.test_physics` OFF now restores the exact pre-physics `LevelDoc` snapshot (`pre_test`) and clears the physics tick readout, matching `btn.canvas.reset_blueprint` byte-for-byte.
  - Ephemeral strokes painted while `Live Physics` is running no longer pollute the author's pre-physics undo/redo stack or dirty flag.
  - Importing a map or exiting to Title cleanly stops `Live Physics` and clears `pre_test` with zero state leaks.

### 2. `MM-5` (P1) — World Canvas Prefab Stamps Material & Scale Fix
- **`crates/ui/src/model/canvas.rs` (`stamp_shape`):**
  - Replaced the 3–7 px placeholder rectangles with recognizable, full-scale (14–22 world px) ASCII-authored reactive structures using real materials from `content/materials.ron`:
    - **Gunpowder Keg (`16×16`):** iron-hooped `Wood` + `Metal` barrel packed with `Gunpowder`.
    - **Oil Lantern (`14×20`):** hanging `Metal` frame with a fragile `Crystal` glass globe filled with `Oil`.
    - **Acid Vat (`22×16`):** `Metal`-framed alchemical tank with an acid-proof 3-px `Crystal` liner holding `Acid` (physically stable when untouched; breaching the liner spills `Acid` onto the outer `Metal` frame to vent `ToxicGas`).
    - **Crystal Chandelier (`22×18`):** `Metal` ceiling chain/crossbar with tiered purple `Crystal` arms and hanging prism drops — **zero `Ice` cells**.
    - **Shroom Cluster (`20×14`):** triple `BouncyShroom` fungal domes on `Wood` stalks and `Dirt` base — **zero `Slime` cells**.

### 3. Permanent Automated Tests (Rule 13)
- `crates/sim/src/sim.rs` — `sim::tests::preview_grid_runs_ca_and_paint_cell_preserves_inv4`: verifies `Sim::preview_grid`, wind preset initialization, falling powder physics, and `paint_cell` INV-4 compliance.
- `crates/ui/src/model/canvas.rs` — `model::canvas::tests::prefab_stamps_have_impactful_scale_and_accurate_materials`: asserts exact bounding boxes, signature reactive material counts, zero `Ice` in `crystal_chandelier`, zero `Slime` in `shroom_cluster`, and strict 8-neighbour `Acid`/`Metal` separation in `acid_vat`.
- `crates/ui/src/model/canvas.rs` — `model::canvas::tests::live_physics_toggle_off_and_reset_restore_blueprint_byte_for_byte`: asserts both toggle-OFF and `Reset Blueprint` restore `LevelDoc::to_bytes()` identically.
- `crates/client/src/ui_view/core.rs` — `ui_view::core::tests::world_canvas_live_physics_moves_sand_water_and_ignites_gunpowder_and_restores_blueprint` (`Mode::Real` with bundled 27-material `Tables`): verifies suspended `Sand` and `Water` fall downward, `Fire + Gunpowder` detonates, toggle-OFF and `Reset Blueprint` restore the pre-physics blueprint byte-for-byte, and World Canvas exit stops the sim cleanly with zero leaks.
- `crates/client/src/ui_view/core.rs` — `ui_view::core::tests::world_canvas_prefab_stamps_real_materials_scale_and_stability` (`Mode::Real`): verifies all 5 stamps place their exact bundled materials (`Crystal`, zero `Ice`, `BouncyShroom`, zero `Slime`, `Gunpowder`, `Oil`, `Acid`) and remain physics-stable (zero self-corrosion / zero premature `ToxicGas`) under 30 ticks of `Live Physics`.

## Verification Evidence

All builds, tests, and browser walks were executed on a Fly Sprite compute host (`rustc 1.97.1 (8bab26f4f 2026-07-14)`):

- **Full CI (`./scripts/ci.sh`):** **ALL GREEN**
  - `cargo fmt --all --check`: pass
  - `scripts/check-deps.sh` & `scripts/check-wasm-bindgen.sh`: pass
  - `cargo clippy --workspace --all-targets -- -D warnings` + `net` on `wasm32-unknown-unknown`: pass (0 warnings)
  - Headless `nextest` (`sim`, `content`, `proto`, `net`, `agent`, `ui`, `harness`, `relay`, `audio`): **508 passed, 0 failed** (+ doctests, `net --features wss`: 40 passed, `harness join_e2e`: 3 passed)
  - Native `client` `nextest`: **91 passed, 0 failed** (including both new `Mode::Real` MM-3 & MM-5 tests)
  - `trunk build`: success (`dist/client-*_bg.wasm`)
  - `scripts/p2p-proof.sh`: all green (20 turns identical hash trail, 0 console errors)
  - `INV-2` native vs `wasm32-wasip1` (`wasmtime`): seeds 1/7/42 + all 3 golden replays identical
- **Desktop Browser UI Walk (`node scripts/ui-walk.mjs`, `1280×720`):**
  - Suites A, B, C, D (World Canvas), E, F, F (real), Music-1, Keys-1: **all PASS**
  - UI-2 coverage: visible 393/393 (100%), activated 288/288 (100%); UI-8 layout findings: 0; UI-10 console errors: 0
- **Mobile Browser UI Walk (`node scripts/ui-walk.mjs --mobile --size 844x390`):**
  - Suite G (`CompactTouch`), Music-1, Mobile DOM & Multi-Touch Real Checks: **all PASS**
  - UI-2 coverage: visible 272/272 (100%), activated 174/174 (100%); UI-8 layout findings: 0; UI-10 console errors: 0
- **Visual Browser Verification (Chromium CDP, `--mute-audio`, `Mode::Real`):**
  - Visually inspected before/during/after screenshots confirming: all 5 scaled prefab stamps (`Crystal Chandelier` in purple `Crystal`, `Acid Vat` sealed in `Crystal` liner, `Gunpowder Keg`, `Oil Lantern`, `Shroom Cluster` in teal `BouncyShroom`), real falling `Sand`/`Water`/`Lava`, real `Fire + Gunpowder` explosion + live ephemeral Fire detonating the `Gunpowder Keg`, and pixel-exact blueprint restoration on both `Live Physics` toggle OFF and `Reset Blueprint` (0 console errors).
