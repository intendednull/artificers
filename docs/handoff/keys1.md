# Keys-1 Handoff: Settings → Controls Rebinding UI & Device-Local `artificers.keys.v1` Persistence

**Branch:** `keys1` (branched from `main` `f9add78`)
**Status:** Complete & verified (`scripts/ci.sh` all green, Desktop `1280×720` Suites A–F + Audio-Polish + Keys-1 Real Rebind/Persistence/Live Match Cast 100% UI-2 / 0 layout findings / 0 console errors, Mobile `844×390` Suite G + Audio-Polish + Mobile DOM & Multi-Touch/Joystick 100% UI-2 / 0 layout findings / 0 console errors).

## 1. Summary
Implements `Keys-1` per `docs/handoff/seats-and-keys-spec.md` §2:
- **Zero sim / wire changes:** `SIM_VERSION` and `PROTO_VERSION` are untouched (`TickInput` unchanged).
- **Device-local persistence (`artificers.keys.v1`):** overrides-only JSON (`{"v":1,"binds":{...}}`), capped at 8 KiB, never synced in profiles or wire payloads. Loading never fails: malformed JSON, oversized payloads, or wrong version fall back to defaults; unknown actions are dropped; unknown W3C keys or reserved inputs fall back to the slot's default; conflicts keep the earlier action in registry order, unbind the later one, and surface a notice on `err.controls.conflict`.
- **Headless model rebind flow (`crates/ui`):**
  - Wired `UiAction::{Rebind, CaptureInput, Unbind, ResetBinds}` in `crates/ui/src/lib.rs` and `crates/ui/src/model/mod.rs`.
  - Registered `btn.controls.bind.<action>.<0|1>` (`BTN_CONTROLS_BIND_0`, `BTN_CONTROLS_BIND_1`), `btn.controls.reset_defaults`, and `err.controls.conflict` in `crates/ui/src/ids/registry.rs` (`Scope::Desktop`, mirroring `btn.settings.touch_controls` being `Scope::CompactTouch`), and removed all three from `PLANNED` in `crates/ui/src/ids/mod.rs`.
  - Enforces context-pair conflict rules (`Match` ↔ `Camera & UI`, `Editors` ↔ `Camera & UI`; `Match` and `Editors` never conflict), reserved non-bindable inputs (`Escape` cancels capture without closing `modal.settings`; `Ctrl`/`Alt`/`Meta` + combos and `F1`–`F12` refused with `err.controls.conflict`; `Shift` alone and `Tab` bindable), and text-input focus suspension.
  - Updated Pause cheatsheet (`panel.pause.cheatsheet`) to reflect live keybind hints.
- **Settings → Controls UI (`crates/client`):**
  - Renders a grouped 2-column Runic Artifice Controls matrix (`Match`, `Camera & UI`, `Editors` when present) inside `modal.settings` → `tab.settings.controls` on Desktop, with primary/alt slots, click-to-capture `"Press a key…"` highlight, right-click unbind, inline `err.controls.conflict` banner, `Pause / Cancel` (`Esc · Reserved`) indicator, and `Reset to Defaults`.
  - Replaced Unicode arrow labels (`←`/`→`/`↑`/`↓`) in `short_input_label` with ASCII `Left`/`Right`/`Up`/`Down` so Pixelify Sans renders with zero missing-glyph boxes.
  - Keeps `CompactTouch` (`844×390`) clean and unclipped with `Mob-Joystick`'s `Touch Controls: Joystick | Buttons` toggle (touch controls are not rebindable).
- **Live input translation (`crates/client/src/input.rs`, `crates/client/src/ui_view/input.rs`, `crates/client/src/shell.{rs,js}`):**
  - Fixed prefixed `"key:<code>"` / `"mouse:<0..4>"` translation in `input_code_to_keycode` / `input_code_to_mouse` so `action_pressed` / `action_just_pressed` route all keyboard/mouse binds live in matches and camera controls.
  - Added reverse `keycode_to_input` / `mouse_to_input` for capture mode, routed `KeyAction::Cast` + mouse/Shift HUD rebinds live, and prevented browser focus traversal on `Tab` in `crates/client/src/shell.js`.

## 2. File Ownership
Strictly within assigned `Keys-1` scope:
- `crates/ui/src/{keys,lib,walk}.rs`, `crates/ui/src/ids/{mod,registry}.rs`, `crates/ui/src/model/{mod,hud}.rs`
- `crates/client/src/{input,shell}.rs`, `crates/client/src/shell.js`, `crates/client/src/ui_view/{core,input,view}.rs`
- `tests/ui/{README.md,suite_a_title_settings.json}`, `scripts/ui-walk.mjs`, `docs/handoff/keys1.md`
- **Untouched:** `crates/sim/**`, `crates/proto/**`, `crates/net/**`, `crates/agent/**`, `crates/harness/**`, `crates/content/**`, `crates/relay/**`, `crates/client/src/{juice,sprites,camera,post,audio}.*`, `crates/client/src/{post,light}.wesl`, `content/audio.ron`, `Cargo.toml`, `Cargo.lock`.

## 3. Verification

**Toolchain:** `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from `flake.nix`).

| Check | Command | Result |
| :--- | :--- | :--- |
| Full CI (fmt, deps, wasm-bindgen pin, workspace + wasm32 clippy `-D warnings`, headless + `wss` + `join_e2e` + native client nextest, `trunk build`, P2P two-tab Chromium proof, INV-2 native vs `wasm32-wasip1` wasmtime determinism) | `CARGO_TARGET_DIR="$HOME/.cache/artificers-target/keys1" CI_JOBS=4 ARTIFICERS_NO_AUDIO=1 nice -n 15 nix develop --command bash -c 'scripts/ci.sh'` | **PASS (`ci: all green`)**: `check-deps` ok (10 crates), `check-wasm-bindgen` ok, 0 clippy warnings, all workspace tests + headless UI suites (Desktop 391/391 visible & 286/286 activated; Mobile 270/270 visible & 172/172 activated; 4+4 crawler seeds 0 violations) pass, `trunk build` success, `p2p-proof: all green` (20 turns, trail `06b967cb4aa212f2`), INV-2 seeds 1/7/42 + 3 golden replays identical |
| Desktop Browser Walk (`1280×720`, `--mute-audio`) | `ARTIFICERS_NO_AUDIO=1 nice -n 15 nix develop --command node scripts/ui-walk.mjs` | **PASS**: 7/7 suites (A 129 steps, B 253, C 188, D 109, E 81, F 132, F real 57) + Music-1/Audio-Polish + Keys-1 Real Rebind + `localStorage['artificers.keys.v1']` Reload + Live `KeyV` Swift Cast + Reset Defaults; **UI-2 391/391 visible (100%), 286/286 activated (100%)**; **UI-8 0 layout findings**; **UI-10 0 console errors** |
| Mobile Browser Walk (`844×390`, `--mute-audio`) | `ARTIFICERS_NO_AUDIO=1 nice -n 15 nix develop --command node scripts/ui-walk.mjs --mobile` | **PASS**: Suite G (451 steps) + Music-1/Audio-Polish + Mobile DOM & Multi-Touch/Joystick Real Checks; **UI-2 270/270 visible (100%), 172/172 activated (100%)**; **UI-8 0 layout findings**; **UI-10 0 console errors** |

### Visual Inspection Notes
- Visually inspected rendered `1280×720` Settings → Controls captures (default & error banner states) and `844×390` CompactTouch Settings → Controls capture:
  - Desktop Controls tab renders all 19 rebindable actions + `Pause / Cancel (Esc · Reserved)` in a crisp 2-column matrix (`Match`, `Camera & UI`), centered `PRIMARY` / `ALT` headers, ASCII `Left`/`Right`/`Down` arrow labels (zero missing-glyph boxes), clear crimson inline conflict/reserved banner, and `Reset to Defaults`, with comfortable margins inside `1280×720`.
  - Mobile `CompactTouch` Controls tab preserves `Touch Controls: Joystick | Buttons` cleanly with zero overlap or clipping.
