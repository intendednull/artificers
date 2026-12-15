# Mob-Joystick Handoff: Floating Left-Thumb Virtual Analog Joystick (`CompactTouch`)

**Branch:** `mob-joystick` (branched from `SB-3` `863a238`)
**Status:** Complete & verified (Rust tests, clippy `-D warnings`, `cargo fmt`, WASM `trunk build`, Desktop `1280×720` Suites A–F + real, Mobile `844×390` & `800×360` Suite G + live multi-touch joystick/slingshot/pinch/Settings checks, and visual screenshot inspection).

## 1. Summary
Replaces the default separate `◀`, `▶`, and `Hover` touch buttons on `CompactTouch` phone landscape layouts (`844×390`, `800×360`) with a **floating left-thumb virtual analog joystick** that lets players move horizontally AND fire their hover jetpack simultaneously with a single thumb, while preserving a device-local **`Touch Controls: Joystick | Buttons`** toggle in Settings for players who prefer the classic pad.

- **Zero wire / sim changes:** `SIM_VERSION` and `PROTO_VERSION` are unchanged; the floating thumbstick maps cleanly onto the exact same digital `sim::buttons` bits (`LEFT`, `RIGHT`, `HOVER`) as keyboard input.
- **Zero desktop regressions:** `LayoutMode::Desktop` (`1280×720`) controls, layout, and Suites A–F are untouched.

## 2. Delivered Architecture

### 2.1 Floating Virtual Thumbstick Input & Math (`crates/client/src/pointer.rs`, `crates/client/src/ui_view/input.rs`, `crates/client/src/input.rs`)
- **Left thumb zone (`joystick_zone`):** spans the left `40%` of usable width below the top roster/pill (`safe_area.top + 64 px`) and inside safe-area bounds. HUD widgets on `LAYER_SCREEN` (spell dock, Pause, roster) always win hit-testing before open-arena joystick capture.
- **Anchor clamping (`clamp_joystick_anchor`):** touching anywhere in the left thumb zone anchors the joystick centered under the thumb, clamped cleanly inside `safe_area` + `JOYSTICK_RADIUS_PX + 8 px` so the outer ring never clips off-screen or into notch/home-indicator cutouts.
- **Deterministic digital mapping (`eval_joystick`, `R = 46 CSS px`):**
  - Deflection `(current - anchor)` is clamped to radius `R` and normalized to `axis` in `[-1, 1]`.
  - Horizontal deadzone `0.22 * R` (`~10.1 px`): `axis.x <= -0.22` → `buttons::LEFT`, `axis.x >= +0.22` → `buttons::RIGHT`.
  - Upward hover threshold `0.30 * R` (`~13.8 px` screen-up): `axis.y <= -0.30` → `buttons::HOVER`.
  - Evaluated independently so diagonal up-left / up-right engages **BOTH** `LEFT`/`RIGHT` AND `HOVER` simultaneously, while hard near-horizontal drags never accidentally burn hover fuel.
- **Multi-touch isolation:** `TouchRole::Joystick` owns its touch ID exclusively and does not increment `arena_finger_count()`, so right-side slingshot aim/cast, cancel deadzone, and 2-finger pinch-zoom/pan work simultaneously with zero interference.
- **Immediate release:** `touchend`, `touchcancel`, window blur (`shell.rs`), modal open, off-turn/Chaos phases, or switching to `Buttons` immediately clears `Pointer::joystick` and movement/hover bits.

### 2.2 Runic Artifice Joystick Overlay (`crates/client/src/ui_view/joystick.rs`)
- Lightweight persistent `bevy_ui` overlay at `GlobalZIndex(9)` (above the 2D arena, cleanly below `UiRoot`'s `GlobalZIndex(10)` HUD/modals/toasts) — updates in place every frame with zero `UiRoot` tree rebuilds, zero camera-shake jitter, exact 1:1 CSS pixel alignment at `UiScale(1.0)`, and zero interference with `UI-8` hit-testing.
- **Procedural nearest-sampled Runic Artifice pixel textures:**
  - `104×104` translucent obsidian & salvaged-bronze outer ring with 1 px ink rim, dotted deadzone compass, and etched `◀` / `▶` / `▲` chevrons.
  - Separate directional & hover glow arcs (`arc_left`, `arc_right` in local seat colour; `arc_hover` in Solar Amber) — pushing diagonally illuminates both the move arc and top hover arc simultaneously.
  - `40×40` carved slate & bronze inner thumb nub with active glowing rim and center rune diamond.
- **Resting & return feel:** displays a subtle low-contrast resting ring + nub in the bottom-left pocket (dimmed further off-turn), snaps instantaneously to the touch anchor on `touchstart`, and eases smoothly back to the resting ring on release while input clears immediately.

### 2.3 Device-Local `Buttons` Fallback (`crates/ui`, `crates/client/src/{shell.rs,ui_view/core.rs}`)
- Added `ui::TouchControlMode::{Joystick, Buttons}` (default `Joystick`), persisted device-locally in `localStorage` under `artificers.touch_controls.v1` on `wasm32` (never synced in profiles or wire protocol), and mirrored in `MemStorage` (`touch_controls`) for headless reload tests.
- Registered `btn.settings.touch_controls` (`Scope::CompactTouch`) in `crates/ui/src/ids/registry.rs`, exposed under Settings → Controls (`modal.settings` → `tab.settings.controls`) as `Touch Controls: Joystick | Buttons`.
- Selecting `Buttons` restores the classic `hold.hud.touch.left`, `hold.hud.touch.right`, and `hold.hud.touch.hover` pads immediately (including mid-match from Pause → Settings).

## 3. File Ownership
- **Untouched (strict ownership respected):** `crates/sim/**`, `crates/proto/**`, `crates/agent/**`, `crates/harness/**`, `crates/content/**`, `crates/relay/**`, `crates/client/src/audio.*`, `web/audio.js`, `Cargo.toml`, `Cargo.lock`.

## 4. Verification

**Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from `flake.nix`).

| Check | Command | Result |
| :--- | :--- | :--- |
| Format | `nix develop --command cargo fmt --check` | PASS (0 diffs) |
| Clippy | `nix develop --command cargo clippy -j 3 -p ui -p client --all-targets -- -D warnings` | PASS (0 warnings) |
| Unit + Headless Suites | `nix develop --command cargo test -j 3 -p ui -p client --quiet` | PASS: `client` 69/69, `ui` 34/34 + 4/4 walk/crawler — **107/107 passed** |
| WASM Build | `nix develop --command trunk build` | PASS (`✅ success`) |
| Desktop Browser Walk (`1280×720`) | `nix develop --command node scripts/ui-walk.mjs` | **7/7 suites PASS** (A, B, C, D, E, F, F real), UI-2 **350/350 visible (100%)**, **247/247 activated (100%)**, **0 layout findings**, **0 console errors** |
| Mobile Browser Walk (`844×390`, `--mute-audio`) | `nix develop --command node scripts/ui-walk.mjs --mobile --size 844x390 --shots tests/out/mob-joystick-844` | **Suite G (450 steps) + Mobile DOM & Multi-Touch Real Checks PASS**, UI-2 **269/269 visible (100%)**, **172/172 activated (100%)**, **0 layout findings**, **0 console errors** |
| Mobile Browser Walk (`800×360`, `--mute-audio`) | `nix develop --command node scripts/ui-walk.mjs --mobile --size 800x360 --shots tests/out/mob-joystick-800` | **Suite G (450 steps) + Mobile DOM & Multi-Touch Real Checks PASS**, UI-2 **269/269 visible (100%)**, **172/172 activated (100%)**, **0 layout findings**, **0 console errors** |

### Visual & Live Touch Notes
- Visually inspected rendered captures at both `844×390` and `800×360`:
  - At rest: subtle translucent Runic Artifice bronze ring + inner medallion nub in bottom-left pocket with clean clearance from the 5+2 spell dock.
  - Active diagonal drag (`up-left` / `up-right`): outer ring anchored cleanly under the thumb, inner nub deflected to rim, both directional Cyan arc and top Solar Amber `▲` hover arc illuminated simultaneously while the artificer visibly jetpacks diagonally in the live lockstep sim (hover bar draining).
  - Settings → Controls: crisp `Touch Controls: Joystick | Buttons` toggle (`≥ 44 px` touch target), joystick hidden while modal is open, `localStorage["artificers.touch_controls.v1"]` verified round-trip.
- **Note on `scripts/qa-seat.mjs`:** `scripts/qa-seat.mjs` is not present on this branch's base (`863a238`, `sb3-ui-client`). Live `844×390` & `800×360` touch visual verification and screenshot inspection were performed via `scripts/ui-walk.mjs --mobile` (`--mute-audio`, real CDP multi-touch against the live lockstep sim), with clean Chromium teardown confirmed.
