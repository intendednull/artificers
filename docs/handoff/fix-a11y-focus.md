# Fix-A11yFocus Handoff — Visuals/A11y Runtime Wiring, Keyboard Focus Nav, Keybind Swap & Slider Polish

**Branch:** `fix-a11y-focus` (merged `main` `2c21b15` and `int-b3p` `e1cbeb4`)  
**Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from flake)  
**Scope:** Surgical fixes for `P1-1`, `P1-2`, `P1-3`, `P2-1`, `P2-2`, and `P2-3` from the keyboard/audio QA burn. Zero edits to `lobby.rs`, `canvas.rs`, `wardrobe.rs`, `forge.rs`, `hud.rs`, `crates/sim`, `crates/proto`, `crates/net`, `crates/relay`, `crates/audio`, `Cargo.*`, or `flake.*`.
- **Post-merge conflict integration (`main` `2c21b15` + `int-b3p` `e1cbeb4`):**
  - `crates/client/src/ui_view/input.rs`: unified slider scrubbing (`slider_option_at_x` + `Press.slider`) across desktop mouse and touch, preserving `Fix-MobileTouch` vertical touch scroll, `Fix-TooltipLP` long-press click suppression, `Fix-CanvasPhysics` live drag-paint (`push_canvas_px` / `StrokeMove`), and `Fix-A11yFocus` keyboard focus nav (`Tab`/`Shift+Tab`, arrows, `Enter`/`Space`) plus dropdown scroll reset.
  - `crates/client/src/ui_view/view.rs`: preserved all unit tests from both `main` (`share_code_preview_bounds_long_map_codes`, `unlimited_and_post_match_timer_never_crimson`, `sudden_death_display_marks_unimplemented_coming_soon`) and `Fix-A11yFocus` (`slider_zero_lights_zero_segments`, `controls_swap_notice_uses_gold_info_not_error`).
  - `crates/client/src/juice.rs` & `crates/client/src/sprites.rs`: preserved `int-b3p`'s batched `Mesh2d` (`quad_batch.rs`) / `FxLoad` perf path and sprite change-detection guards while keeping `Fix-A11yFocus`'s reduced-flash `CoreFlash` alpha/whiteness cap (`0.30` alpha + `0.55` hot-to-cool mix), screen shake `0%`, `2 px` outline width, and color-blind palette/pip sync.

---

## Summary of Changes

### 1. Wire All 8 Settings -> Visuals & Accessibility Controls into Live Runtime + Persistence (`P1-1`, `P1-2`)
- **`crates/ui/src/docs.rs` & `crates/ui/src/model/mod.rs`:**
  - Added `VISUALS_STORAGE_KEY = "artificers.visuals.v1"`, `MAX_VISUALS_STORAGE_BYTES = 2048`, `Settings::shake_scale()`, `Settings::int_scale()`, `Settings::visuals_to_json()`, and `Settings::apply_visuals_json()`.
  - Loaded `artificers.visuals.v1` during boot hydration and emitted `StorageOp::Save` on every Visuals/Accessibility toggle/select/slider change and Settings close.
- **`crates/client/src/shell.rs` & `crates/client/src/ui_view/core.rs`:**
  - Added wasm32 `localStorage` read/write helpers (`load_visuals_json`, `save_visuals_json`) with graceful fallback on native/tests.
  - Added `RuntimeVisuals` mirror exposed via `window.__artificers_ui.view().visuals` for automated verification.
- **`crates/client/src/ui_view/mod.rs`:**
  - Added `apply_visual_settings_to_config` syncing all 8 settings live into `Config` (`fx.light`, `fx.rain`, `fx.grain`, `fx.reduced_flash`, `fx.outline_width`, `fx.colorblind`, `shake`, `int_scale`) and `Theme` (preserving `?fx=0` / `?light=0` URL overrides only on initial startup).
- **Live runtime consumers:**
  - **Screen Shake (`0%` / `50%` / `100%`)** — `crates/client/src/juice.rs`: extracted `compute_shake_offset_px`, strictly zeroing camera shake & directional kick at `0%`.
  - **Reduced Flash (`On`/`Off`)** — `crates/client/src/post.rs` & `crates/client/src/juice.rs`: added `sanitize_post_impact` (zeros white screen `flash_rgb`, caps `bloom_boost <= 0.15` and `exposure_boost <= 0.05`) and capped `CoreFlash` alpha/whiteness.
  - **Emissive Glow (`On`/`Off`)** — `crates/client/src/post.rs`: always spawn light pass cameras (`EMIT_LAYER`, `BLUR_H_LAYER`, `BLUR_V_LAYER`) with `is_active: fx.light` and keep `PostPlugin` active so toggling glow at runtime takes immediate effect even if started off.
  - **Atmospheric Mist (`On`/`Off`) & Film Grain (`On`/`Off`)** — `crates/client/src/post.rs` & `crates/client/src/post.wesl`: synced `F_RAIN` and `F_GRAIN` feature bits live every frame.
  - **Pixel Scale (`Integer Crisp` / `Smooth Fit`)** — `crates/client/src/camera.rs` & `crates/client/src/post.rs`: switched `world_rt` and `post.out` image samplers live between `ImageSampler::nearest()` and `ImageSampler::linear()`, plus viewport fit scaling.
  - **Outline Width (`1` / `2` px)** — `crates/client/src/config.rs` & `crates/client/src/sprites.rs`: expanded `artificer_image` to `20x24` centered with a full 2 px silhouette rim at `outline_width == 2` (never clipping) and rebuilt sprite frames live on change.
  - **Color-blind Mode (`Off` / `Deuteranopia` / `Protanopia` / `Tritanopia`)** — `crates/client/src/palette.rs`, `crates/client/src/post.wesl`, `crates/client/src/sprites.rs`, `crates/client/src/juice.rs`: added Okabe-Ito/Tol high-contrast team palettes, live `TeamPip` & `seat_colors` sync, and LMS daltonization remap in `post.wesl` (`apply_colorblind`).

### 2. Keyboard-Only Menu/Modal Navigation & Visible Focus Ring (`P1-3`)
- **`crates/client/src/ui_view/input.rs`:**
  - Added deterministic `Tab` / `Shift+Tab` traversal (`focusable_order`, `step_focus`) across visible enabled interactive controls in the active modal (or active screen when no modal is open).
  - Wired `Enter` / `Space` activation (including opening/selecting `Role::Select` dropdowns) and `ArrowLeft` / `ArrowRight` stepping (`step_option`) on focused sliders & selects.
  - Strictly guarded against stealing keys when a `Role::TextInput` is focused, while capturing keybinds, or during live match combat when no modal is open.
- **`crates/client/src/ui_view/mod.rs` & `crates/client/src/ui_view/view.rs`:**
  - Rendered a crisp 2 px cyan `Outline` + bright gold border highlight on focused controls with zero layout shift (including sliders and selects).

### 3. Keybind Two-Way Swap & Slider Polish (`P2-1`, `P2-2`, `P2-3`)
- **True Two-Way Keybind Swap (`P2-1`)** — `crates/ui/src/keys.rs`, `crates/ui/src/model/mod.rs`, `crates/client/src/ui_view/view.rs`, `tests/ui/suite_a_title_settings.json`:
  - `KeyBinds::rebind` now swaps the edited slot's previous key into the displaced slot (both same-action and cross-action when conflict-free) so single-slot actions are never cleared to `-`.
  - Swap notices (`"Swapped <new> (<action>) with <old> (<displaced>)"`, pure ASCII for `PixelifySans`) render in neutral gold/amber info styling (`is_controls_info_notice`) instead of red error banners.
- **Desktop & Touch Mouse-Drag Slider Scrubbing (`P2-2`)** — `crates/client/src/ui_view/input.rs`:
  - Added `slider_option_at_x` so holding LMB (or touch) and dragging horizontally across any slider smoothly scrubs its value without latching on mousedown.
- **Slider Value `0` Visual Fix (`P2-3`)** — `crates/client/src/ui_view/view.rs`:
  - Added `slider_segment_style` so a slider at `"0"` renders **0 lit gold segments** instead of 1 bright bar.

---

## Verification

### Automated Unit Tests Added (Rule 13)
- `crates/ui`:
  - `docs::tests::visuals_prefs_json_round_trips_and_loads_tolerantly`
  - `keys::tests::rebind_swaps_conflicts_rejects_reserved_and_resets`
  - `keys::tests::two_way_swap_preserves_single_slot_actions_and_handles_unbound_source`
  - `model::tests::keybinds_rebind_conflict_swap_escape_unbind_reset_and_corrupt_load`
- `crates/client`:
  - `juice::tests::screen_shake_zero_percent_strictly_zeros_shake_and_kick`
  - `post::tests::reduced_flash_suppresses_screen_flash_and_caps_bloom_spike`
  - `sprites::tests::outline_width_two_expands_silhouette_rim_without_clipping`
  - `shell::tests::touch_controls_storage_round_trips` (extended with `visuals` storage round-trip)
  - `ui_view::tests::visual_settings_sync_all_eight_controls_into_config`
  - `ui_view::input::tests::tab_and_shift_tab_cycle_focus_deterministically`
  - `ui_view::input::tests::slider_scrubbing_and_keyboard_stepping_clamp_cleanly`
  - `ui_view::view::tests::slider_zero_lights_zero_segments`
  - `ui_view::view::tests::controls_swap_notice_uses_gold_info_not_error`

### Post-Merge Full CI & Browser Gate Results (`main 2c21b15` + `int-b3p e1cbeb4`, Run on Fly Sprite)
- **Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from flake)
- **`scripts/ci.sh` (`CI_JOBS=4`, `CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`, `ARTIFICERS_NO_AUDIO=1`):** `=== ci: all green` (exit 0)
  - `cargo fmt --all --check`, `scripts/check-deps.sh`, `scripts/check-wasm-bindgen.sh`: ok
  - `cargo clippy --workspace --all-targets -- -D warnings`, `--all-features`, and `-p net --target wasm32-unknown-unknown`: 0 warnings
  - Headless nextest: `679/679 passed` (`7 skipped`), doctests passed
  - `net --features wss`: `46/46 passed` (`1 skipped`)
  - `harness::join_e2e`: `3/3 passed`
  - Native `client` nextest: `146/146 passed` (`0 skipped`)
  - `trunk build`: succeeded (`dist/client-*_bg.wasm`)
  - `scripts/p2p-proof.sh`: `p2p-proof: all green`
  - INV-2 cross-target determinism (native vs `wasm32-wasip1` under `wasmtime`): seeds `1`, `7`, `42` and all 3 corpus replays identical (`0e6f19dc32a622c0`, `8441c391f1436ede`, `203681abbff04b59`, `524b8f697ea4cfb1`, `111dd3a5a3197fb9`, `940b221eda7ebd4f`)
- **Desktop Browser Walk (`node scripts/ui-walk.mjs`, `1280x720`):** exit 0
  - All 10 suites (`A`, `B`, `C`, `D`, `E`, `F`, `H`, `K`, `D (real)`, `F (real)`) + `Music-1 / Audio-Polish` + `Keys-1` + `MM-2` + `Desktop MouseWheel ScrollView` + `P0B Trial Lab` + `Live Continuous Drag-Paint Before Release` passed
  - UI-2 coverage: `523/523` visible (100%), `355/387` activated (91%), `44` exempt
  - UI-8 layout findings at `1280x720`: `0`; UI-10 console errors: `0`
- **Mobile Browser Walk (`node scripts/ui-walk.mjs --mobile --size 844x390`):** exit 0
  - `Suite G` (517 steps) + `Music-1 / Audio-Polish` + `Mobile DOM & Multi-Touch Real Checks` passed
  - UI-2 coverage: `299/299` visible (100%), `190/190` activated (100%), `34` exempt
  - UI-8 layout findings at `844x390`: `0`; UI-10 console errors: `0`
- **Local Hygiene Gate (`scripts/license-audit.sh --check`):** `ALL CHECKS PASSED` (0 local paths, 0 unexpected PNGs, 0 private IPs, 0 drift)
- **Visual & Live CDP Verification (7 screenshots captured & visually inspected on initial branch):**
  - Title & Settings `Tab` / `Shift+Tab` + `Enter` focus traversal: crisp cyan/gold focus ring confirmed on Title (`Sound: On`) and Settings (`Master` slider).
  - Slider `ArrowLeft` stepping (`80 -> 60`), mouse-drag scrubbing (`Ambience -> 0`, `Music -> 100`), and `0`-value visual: confirmed strictly 0 lit gold segments on `Ambience = 0`.
  - Two-way keybind swap (`Swift Utility = E`, `Ultimate 1 Alt = Q`): confirmed neutral gold/amber notice (`Swapped E (Swift Utility) with Q (Ultimate 1)`) with zero missing glyphs.
  - All 8 Visuals & Accessibility controls (`Glow Off`, `Mist Off`, `Shake 0%`, `Grain Off`, `Smooth Fit`, `Deuteranopia`, `Outline 2 px`, `Reduced Flash On`): confirmed live visual delta on Title canvas and identical state after full `Page.reload` via `artificers.visuals.v1`.
  - Note: after visual inspection caught a missing Unicode arrow glyph in `PixelifySans`, the swap notice separator was updated to `" with "` and re-verified with full incremental `scripts/ci.sh`, Desktop `Suite A`, and fresh screenshot capture.
- **Fly Sprite Teardown:** Compute Sprite (`a11y-focus-gate`) torn down via `fly-dispatch compute down` and verified `hosts_up: 0` via `fly-dispatch compute ls`.
