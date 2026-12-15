# Handoff: Mob-1 — Touch & Shell (branch `mob1`)

Author: Mob-1 implementer (Gemini 4 Neon), 2026-12-12. Base: `13af5c6` (Mobile contract). Scope: mobile web shell (`web/index.html`), layout detection & safe-area insets (`crates/client/src/shell.rs`, `crates/client/src/shell.js`), `#artificers-kb-bar` virtual keyboard DOM proxy, unified `Pointer` + multi-touch dispatch (`crates/client/src/pointer.rs`, `crates/client/src/ui_view/input.rs`, `crates/client/src/input.rs`), two-finger pinch-zoom/pan (`crates/client/src/camera.rs`), slingshot visual feedback (`crates/client/src/juice.rs`), iOS audio unlock (`crates/client/src/audio.js`), and `?room=` deep-link / Web Share (`crates/client/src/p2p_link.rs`, `crates/client/src/shell.rs`).

## What exists

### 1. Mobile web shell & portrait gate (`web/index.html`)
- Updated viewport meta with `viewport-fit=cover, interactive-widget=overlays-content` (without `user-scalable=no`).
- Styled `html, body` with `height: 100%; height: 100dvh; overflow: hidden; touch-action: none; overscroll-behavior: none; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none` and CSS safe-area custom properties (`--sat/--sar/--sab/--sal` via `env(safe-area-inset-*)`) read from `#artificers-safe-probe`.
- Added pure-CSS portrait orientation gate (`#artificers-portrait-gate`) visible under `@media (orientation: portrait) and (pointer: coarse)` (plus `html[data-force-portrait="1"]` test hook): dimmed live backdrop with an occult-noir slate/brass card, inline SVG rotate-phone icon, `"Rotate to Landscape"` title, and `"Artificers plays wide — turn your device sideways"` subtitle. Preserves the active session underneath.
- Added `#artificers-kb-bar` (hidden by default): top-pinned `visualViewport`-tracked occult-noir bar with a `16px` `<input>` (prevents iOS auto-zoom), `Paste`, and `Done` buttons.

### 2. Layout detection, safe-area insets, `?room=` deep-link, Web Share & keyboard bar (`crates/client/src/shell.rs`, `crates/client/src/shell.js`, `crates/client/src/clipboard.rs`, `crates/client/src/p2p_link.rs`)
- **Layout detection (`detect_layout`):**
  - Precedence: bridge `cmd({"layout": "compact_touch"|"desktop"|null})` override → `?layout=compact_touch|desktop` URL override → auto rule `(pointer: coarse) && min(vw, vh) <= 520` or `vw <= 960 && vh <= 480`.
  - Calls `UiModel::set_layout` on boot and on resize / orientation / media-query changes.
  - Extends `window.__artificers_ui` so `cmd({layout})` updates the runtime override and `view()` reports `layout` (`"desktop"` | `"compact_touch"`) and `safe_area` (`{top, right, bottom, left}` clamped to `0..=64` CSS px, matching `SafeAreaInsets`).
- **Virtual keyboard bar (`#artificers-kb-bar`, mobile spec §7 settlement 1):**
  - Each frame `shell::sync_shell` publishes all visible `Role::TextInput` rects (with `id`, `value`, `placeholder`, `max_len`, `uppercase`) to `shell.js`.
  - On **touch pointers in either layout**, `shell.js` hit-tests the published rects on `pointerup` (with `touchend` fallback) and focuses `#artificers-kb-input` **synchronously inside the user gesture** (iOS Safari keyboard requirement).
  - Mirrors live text edits as `UiAction::Type` (and `Backspace`/replace diffs), `Enter` as `UiAction::Key("Enter")`, and `Done`/blur as focus clear via a JS queue drained into `UiModel` every frame (same pattern as CLIP's `ClipboardReply`). Skips Bevy `KeyboardInput` forwarding while the bar is active so desktop/hybrid devices never double-type.
  - Added a 14-line `is_in_kb_bar(&ev)` guard in `crates/client/src/clipboard.rs` so CLIP's global `paste` and `Ctrl/Cmd+V` listeners ignore events targeting `#artificers-kb-bar`.
- **`?room=` deep-link & Web Share (`crates/client/src/p2p_link.rs`, `crates/client/src/shell.rs`, `crates/client/src/shell.js`):**
  - Added `extract_room_param`, `room_link` (`{origin}/?room={code}`), and `url_room_code`. On wasm32 startup (when no `#p2p=` hash is present), `?room=CODE` opens `modal.lobby_join` pre-filled with the sanitised room code and strips `?room=` from the URL via `history.replaceState`.
  - On `Mode::Real`, activating `btn.lobby.copy_link` uses `navigator.share({ title: "Artificers", url })` (invoked synchronously inside touch `pointerup` when `navigator.share` is available, with async Rust fallback), falling back cleanly to `clipboard.writeText` on unsupported browsers or non-`AbortError` failures, while keeping `c.shell.clipboard` intact for stub Suite B.

### 3. Unified `Pointer`, multi-touch, slingshot & pinch-zoom (`crates/client/src/pointer.rs`, `crates/client/src/ui_view/input.rs`, `crates/client/src/input.rs`, `crates/client/src/camera.rs`, `crates/client/src/juice.rs`)
- **Unified `Pointer` resource:** Routes desktop mouse state (`MousePointer`: position, world position, left/right down/just-pressed/just-released, right-drag delta) through `Pointer`, keeping Suites A–F desktop mouse/keyboard behaviour identical.
- **Per-finger touch roles (`TouchRole`):**
  - `HoldPad`: touch starting on a `Role::Hold` node sends `UiAction::Hold { id, pressed }` with per-frame set-diff reconciliation, slide-to-steer across adjacent movement pads, and simultaneous diagonal `hover` + `left/right` (left+right mutually exclusive, newest wins). `crates/client/src/input.rs` ORs `UiModel::held()` into `LocalInput.buttons`.
  - `UiWidget`: touch on a clickable/focusable UI widget dispatches click/press cleanly without leaking to the world canvas.
  - `Slingshot`: first world-canvas touch during `Action` / `Retreat` enters pull-back slingshot (opposite-vector aim, `16 px` cancel deadzone, `16..=120 px` linear power curve `0..=255`). Second finger entering `canvas.hud.world` aborts slingshot with zero cast and transitions into 2-finger `PinchPan`; tapping `btn.hud.touch.cancel_cast` or releasing inside the `16 px` deadzone also cancels without casting.
  - `PinchPan`: two-finger pinch-zoom & pan on `canvas.hud.world` produces `PinchDelta` consumed by `camera.rs` (clamped `1.0..=3.0` zoom, `follow = false`, auto-refollows on `TurnIntro`, `Chaos`, `Action -> Retreat`, or roster-card tap).
  - Rescales Bevy touch coordinates against canvas CSS rect vs `Window` logical size so hit-testing stays pixel-exact even under DPR overrides or Mob-3's DPR cap.
- **Slingshot visual feedback (`crates/client/src/juice.rs`):**
  - Procedural `36×36` `16 px` radius ash ring + `"Cancel"` caption at the touch anchor inside the deadzone (arc hidden).
  - Outside the deadzone: forward `#FFF07A`/element-tinted dotted parabolic arc from the Artificer and a brass power readout (`NN%`) positioned cleanly above the wizard and `▼ YOU` marker (zero finger occlusion).

### 4. iOS audio unlock (`crates/client/src/audio.js`)
- Extended unlock gesture listeners to `['pointerdown', 'pointerup', 'keydown', 'touchstart', 'touchend', 'mousedown', 'click']` and added a `document` `visibilitychange` (`visible`) handler to resume a suspended `AudioContext`.

### 5. Scope & parallel track notes
- Zero edits to `crates/ui/**`, `crates/client/src/ui_view/{core,layout,view,theme,mod}.rs`, `crates/client/src/play.rs`, `crates/client/src/lifecycle.rs`, `Cargo.toml`, `Cargo.lock`, or `flake.lock`. No `SIM_VERSION` or `PROTO_VERSION` bump.
- Minimal 14-line guard added to `crates/client/src/clipboard.rs` (per mobile spec §7.4, does not overlap Mob-2 or Mob-3).
- Mob-2 creates the `hold.hud.touch.*` nodes and implements `UiModel::held()` bitmask storage (currently stubbed returning `0` on `13af5c6`); Mob-1's hold adapter (`ui_view/input.rs` + `pointer.rs` + `input.rs`) is verified end-to-end against a real `sim::Sim` via native unit tests (`held_touch_buttons_move_active_wizard_in_sim`, `hold_pads_support_slide_to_steer_and_diagonal_hover`, `hold_pad_and_slingshot_coexist_independently`).

## Verification (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

All commands ran with `CARGO_TARGET_DIR=$HOME/.cache/artificers-target/mob1` (no `target/` in worktree).

### 1. Full CI (`scripts/ci.sh`)
- **Command:** `RUST_MIN_STACK=16777216 CARGO_TARGET_DIR=$HOME/.cache/artificers-target/mob1 CI_JOBS=3 nice -n 10 scripts/ci.sh`
- **Result:** `=== ci: all green` (exit 0):
  - `cargo fmt --all --check`, `scripts/check-deps.sh` (`ok (10 crates)`), `scripts/check-wasm-bindgen.sh` (`ok`, pin `0.2.126`, `wasm-opt 129`).
  - Workspace clippy `-D warnings` (native `client` included), `harness`+`net` `--all-features`, and `net` on `wasm32-unknown-unknown`: 0 warnings.
  - Headless nextest + doctests, `net --features wss`, `harness --features online` (`join_e2e`), and native `client` nextest (including all new Mob-1 tests in `pointer`, `shell`, `input`, `camera`, `juice`, `p2p_link`): all passed.
  - `trunk build`: `dist/client-47ea2a00a22ec1df_bg.wasm`.
  - `scripts/p2p-proof.sh`: `p2p-proof: all green` (17.5s, 0 console errors).
  - INV-2 native vs `wasm32-wasip1` (`wasmtime`): seeds 1 (`fb7c0953503db5ca`), 7 (`c9020135f20aaf9a`), 42 (`c28cb9a1cf0c9182`) and all 3 golden replays identical.

### 2. Browser UI walk Suites A–F + Real Suite F (1280×720 desktop regression check)
- **Command:** `CARGO_TARGET_DIR=$HOME/.cache/artificers-target/mob1 nice -n 10 nix develop --command node scripts/ui-walk.mjs`
- **Result:** 7/7 suites passed:
  - `Suite A — Main Menu & Settings Round-Trip (49 steps, 39.3s)`
  - `Suite B — Lobby Creation, Relay / P2P Fallback Badges & Error Recovery (253 steps, 199.6s)`
  - `Suite C — Spellforge Assembly, Validation & Live Testbox (160 steps, 113.2s)`
  - `Suite D — World Canvas Painter & Map Validator (109 steps, 77.3s)`
  - `Suite E — Pixel Wardrobe & Anti-Camouflage Check (81 steps, 74.4s)`
  - `Suite F — Match HUD 5-Phase Walk, Pause, Forfeit, Post-Match & Alchemy Lab (126 steps, 48.6s)`
  - `Suite F (real) — Quick Duel vs Easy Bot on the real lockstep sim (56 steps, 20.8s)`
  - `UI-2 coverage (browser, real input): visible 337/337 registered ids (100%), activated 236/236 actionable (100%), 29 exempt`
  - `UI-8 layout findings at 1280x720: 0`
  - `UI-10 console errors: 0`

### 3. Real-relay UI walk (`--relay`)
- **Command:** `CARGO_TARGET_DIR=$HOME/.cache/artificers-target/mob1 nice -n 10 nix develop --command node scripts/ui-walk.mjs --relay`
- **Result:**
  - `pass Suite B (real relay): Relay Lobby, Seats & Match over scripts/relay-local.sh (78 steps, 61.1s)`
  - `UI-8 layout findings at 1280x720: 0`
  - `UI-10 console errors: 0`

### 4. Real-touch Chromium CDP mobile verification (844×390 & 390×844)
- Verified with Chromium CDP touch emulation (`Emulation.setTouchEmulationEnabled`, `Input.dispatchTouchEvent`, `pointer: coarse`, `hasTouch: true`):
  - **Portrait orientation gate (`390×844` → `844×390`):** `#artificers-portrait-gate` visible in portrait and hides cleanly on rotate to landscape (`tests/out/mob1/01-portrait-gate-390x844.png`).
  - **Layout detection & safe-area:** Auto-selects `compact_touch` at `844×390`; `cmd({layout: "desktop"|"compact_touch"|null})` toggles cleanly and reports via `view().layout`; `safe_area` reports clamped `0..=64` px values.
  - **`?room=TEST99` deep-link + `#artificers-kb-bar`:** Opens `modal.lobby_join` pre-filled with `TEST99` (`02-deeplink-join-844x390.png`); real touch tap on `input.join.room_code` synchronously focuses `#artificers-kb-input` (`fontSize >= 16px`, `Paste` + `Done` visible), live-mirrors typing `ABC234` into `UiModel` (`03-keyboard-bar-844x390.png`), blurs cleanly on `Done`, and also triggers on touch in `desktop` layout.
  - **Touch slingshot, deadzone cancel, 2-finger pinch-zoom & Web Share:**
    - iOS audio context unlocks to `running` on touch gesture.
    - `<16 px` pull shows 16 px ash ring + `Cancel` caption and aborts with zero cast (`04-slingshot-cancel-deadzone-844x390.png`).
    - Second finger entering `canvas.hud.world` aborts active slingshot with zero cast and zooms the camera (`05-pinch-zoom-844x390.png`).
    - `88 px` pull-back slingshot renders brass `69%` readout above `▼ YOU` + forward `#FFF07A`/amber dotted arc (`06-slingshot-aim-844x390.png`) and casts on release (`Action -> Retreat`, Ember Dart in flight, camera re-followed, `07-after-slingshot-cast-844x390.png`).
    - Touch tap on `btn.lobby.copy_link` invokes `navigator.share` synchronously with `{origin}/?room=ABC234`.
  - **Console errors:** `0`.

### 5. Creative Lead Visual Review (Neon)
- Inspected all 7 screenshots under `tests/out/mob1/` (`01-portrait-gate-390x844.png` through `07-after-slingshot-cast-844x390.png`).
- **Verdict:** **STRONG VISUAL GO** — zero must-fixes. Confirmed crisp portrait gate card over live session, clean top-pinned `16 px` `#artificers-kb-bar` with matching brass/slate styling, `<16 px` cancel deadzone ring + `Cancel` caption, clean 2-finger pinch-zoom slingshot abort, brass `69%` readout cleanly above `▼ YOU` + forward dotted parabolic arc, and post-release Ember Dart flying straight along the preview into `Retreat!`.
