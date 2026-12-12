# Handoff: Mob-2 — `compact_touch` Layout & Touch HUD (`mob2`)

Author: Mob-2 implementer (Gemini 4 Neon), 2026-12-12.  
Branch: `mob2` (based on `main` `13af5c6`, mobile contract merged).  
Creative sign-off: **STRONG VISUAL GO** from Neon across all 10 captured `CompactTouch` screenshots (`tests/out/mobile/02-title-844x390.png` through `11-editor-gate-844x390.png`, zero must-fixes).

**Sim, netcode, and Mob-1/Mob-3 tracks untouched.** Zero changes to `crates/sim`, `crates/proto`, `crates/net`, `crates/relay`, `web/`, `Cargo.toml`, or `Cargo.lock` (Rules 2, 6). No new crates added.

**Rule 10 (publishability):** New touch-pad directional glyphs (`touch_left`, `touch_right`, `touch_up`) are 100% original 1-bit procedural pixel bitmaps generated at runtime in `crates/client/src/ui_view/theme.rs`. Zero third-party assets or dependencies added.

---

## Commits

1. **`be6b779` (Contract commit — standalone, pickable onto `main` alone)** — `Contract (Mob-2): add mobile ids, Scope table and per-layout coverage`
   - `crates/ui/src/ids/registry.rs`, `docs/ui-and-audio-spec.md`: registers `hold.hud.touch.{left,right,hover}`, `btn.hud.touch.{pass,cancel_cast}`, and `panel.mobile.editor_gate` in `FIXED` and UA Part III (`registry_covers_the_ui_spec` green).
   - `crates/ui/src/ids/mod.rs`, `crates/ui/src/lib.rs`: adds per-id `Scope` table (`CompactTouch` for mobile-only ids; `Desktop` for World Canvas & Pixel Wardrobe interiors; `Both` for everything else including Spellforge and editor screens/exit buttons) with `Scope::includes(LayoutMode)` and `QaId::scope()`.
   - `crates/ui/src/walk.rs`: updates `Coverage` with `report_for(LayoutMode)`, `Role::Hold` actionability and crawler support, and `Setup::layout` application in `run_suite`.
   - Verified standalone with `cargo nextest run -p ui` (100% UI-2 coverage).

2. **`84be35f`** — `ui: implement CompactTouch holds, 2-tap Pass, Cancel Cast, editor gate and Suite G`
   - `crates/ui/src/model/{mod,hud,canvas,wardrobe}.rs`:
     - `UiModel::set_layout`: visibility-only switch that immediately releases all active holds.
     - `UiModel::held`: exposes `sim::buttons` bits for `hold.hud.touch.{left,right,hover}`; auto-releases on screen change, modal open, layout change, or disabled/off-turn pad.
     - 2-tap Pass confirm (`btn.hud.touch.pass` with 1800 ms window driven by `Tick`, resetting on other actions/timeout).
     - `btn.hud.touch.cancel_cast` shown when `HudFacts` reports `charging`.
     - Play-First editor gate (`panel.mobile.editor_gate` + Back CTA) on World Canvas and Pixel Wardrobe in `CompactTouch`; `badge.title.profile_preview` rendered non-interactive in `CompactTouch` (mobile spec §2.2).
   - `crates/ui/src/shell.rs`, `crates/ui/src/walk.rs`, `crates/ui/tests/walk.rs`: preserves `relay_up` across `HeadlessShell::reload`, adds `crawl_layout`, and adds headless mobile suite + crawler tests (`mobile_suites_pass_headless`, `crawler_finds_no_violations_compact_touch`).
   - `tests/ui/mobile/suite_g_phone_play.json`: 409-step mobile landscape suite covering `Both + CompactTouch` (`255/255` visible, `160/160` actionable, `19` exempt — 100%).

3. **`92cc327`** — `client, scripts: CompactTouch layout, touch HUD, safe-area and --mobile walker`
   - `crates/client/src/ui_view/{core,layout,view,theme,mod}.rs`: full `CompactTouch` Bevy view, safe-area padding, `UiScale(1.0)`, layout query/bridge overrides, `SafeAreaInsets` & `TextInputRects` resources for Mob-1, data-driven compact HUD wand strip, and procedural 1-bit touch arrows.
   - `scripts/ui-walk.mjs`: `--mobile`, `--safe-area t,r,b,l`, `?layout=compact_touch`, `hold` step dispatch, UI-8 safe-area + `MIN_TOUCH_TARGET` (`44 px` / `48 px` for `hold.hud.touch.*`) validation, and explicit `PENDING (Mob-1)` output line.

---

## Mob-1 Integration Contract (Published Resources & Bridge Surface)

Mob-2 registers and maintains the following Bevy resources in `crate::ui_view` (re-exported from `crates/client/src/ui_view/mod.rs`) so Mob-1's DOM shell and keyboard proxy plug in cleanly without changing Mob-2's files:

- **`SafeAreaInsets`** (`crates/client/src/ui_view/core.rs`):
  ```rust
  #[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
  pub struct SafeAreaInsets {
      pub top: f32,
      pub right: f32,
      pub bottom: f32,
      pub left: f32,
  }
  ```
  - Clamped to `0.0..=64.0` CSS px and applied as inner padding on `UiRoot` in `CompactTouch`.
  - Mob-1 writes `SafeAreaInsets` from CSS `env(safe-area-inset-*)` on wasm; QA can override it via `window.__brimstroke_ui.cmd({ safe_area: { top, right, bottom, left } })`.
  - Exposed in `window.__brimstroke_ui.view().safe_area`.

- **`TextInputRect` / `TextInputRects`** (`crates/client/src/ui_view/core.rs`):
  ```rust
  #[derive(Clone, Debug, PartialEq, Eq)]
  pub struct TextInputRect {
      pub id: ui::QaId,
      pub label: String,
      pub value: String,
      pub is_code: bool,
      pub rect: ui::Rect,
  }

  #[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
  pub struct TextInputRects(pub Vec<TextInputRect>);
  ```
  - Populated every frame in `PostUpdate` (`measure`) with all visible, enabled `Role::TextInput` rectangles in viewport CSS px, clipped to scroll containers (`ScrollClip`).
  - Also exposed in `window.__brimstroke_ui.view().text_inputs` so Mob-1's JS capture-phase `pointerup` listener can hit-test and focus `#brimstroke-kb-input` synchronously inside the user gesture (mobile spec §7.4).

- **`?layout=` query param & layout detection** (`crates/client/src/ui_view/mod.rs`):
  - `parse_layout_query` accepts `?layout=compact_touch` and `?layout=desktop`.
  - `detect_layout` implements mobile spec §1.1 (`coarse` pointer & `min(w, h) <= 500`, or `w <= 960 && h <= 500`).
  - `UiScale(1.0)` is enforced against the real CSS viewport in `CompactTouch` (mobile spec §7 settlement 4).

- **`btn.hud.touch.cancel_cast` bridge**:
  - Activating `btn.hud.touch.cancel_cast` sets `cancel_cast_pending` in `UiCore`, which `ui_view::mod` drains to clear `LocalInput.charging` in `play.rs` without touching Mob-1's `input.rs`.

---

## Layout & Forward-Looking Notes

- **Data-driven compact HUD wand strip (PM forward-looking note):** `spawn_hud_dock_compact` iterates over the wand cards supplied by `UiSnapshot` (`n.id.as_str().starts_with("btn.hud.wand.")` / future `btn.hud.spell.0..6`) with no hardcoded 4-wide geometry — flex-shrinks slot widths gracefully from 4 up to 7+ slots while respecting `MIN_TOUCH_TARGET` (`44 px`).
- **Lobby 5–6 seat scaling:** `spawn_lobby_players_compact` keeps `btn.lobby.add_bot` in the top bar, renders spacious single-column rows (`min_width: 116 px` readable seat names & team pills) for `<= 4` seats, and automatically switches to a 2-column × 3-row grid for 5–6 seats so all 6 seats fit inside `800×360` with `44 px` safe-area insets.
- **Spellforge 2-pane (`FORGE_COMPACT`):** Left pane uses a 5+4 two-row book switcher beside a `104×78` live Testbox and compact metrics; right pane pairs a single-row Swift utility strip (`Blink`/`Gust`/`Wall`/`Bridge`/`Cleanse`/`Grapple`) with the module bank and tap-to-inspect strip.
- **Compact modals & dropdowns:** Code readouts/inputs are paired inline with their action button (`paired_action_buttons_for`) to fit comfortably inside `360 px` height; dropdowns flow into multi-column grids clamped within safe-area bounds.

---

## Screenshots (`tests/out/mobile/`, git-ignored) & Neon Review

Captured on the final polished build (`02`–`11` reviewed by Neon):
- `02-title-844x390.png`
- `03-title-800x360.png`
- `04-lobby-844x390.png`
- `05-lobby-rules-expanded-844x390.png`
- `06-hud-your-turn-844x390.png`
- `07-hud-slingshot-pull-844x390.png`
- `08-hud-retreat-800x360.png`
- `09-hud-enemy-turn-844x390.png`
- `10-spellforge-844x390.png`
- `11-editor-gate-844x390.png`

**Neon visual verdict:** **STRONG VISUAL GO** across all 10 shots, zero must-fixes.

**Pending Mob-1 (marked `PENDING (Mob-1)` in `scripts/ui-walk.mjs`, not faked):**
- `01-portrait-gate` (`#brimstroke-portrait-gate` DOM overlay)
- `12-dom-keyboard-proxy` (`#brimstroke-kb-bar` DOM keyboard bar)
- Real multi-touch `Input.dispatchTouchEvent` slingshot aim, pinch-zoom, and touch-hold dispatch through `ui_view/input.rs`

---

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from flake).

1. **Contract commit standalone (`be6b779`):**
   - `cargo nextest run -p ui` — all passed, `registry_covers_the_ui_spec` green, per-layout `Scope` coverage green.
2. **Full CI (`nix develop --command scripts/ci.sh`):**
   - Ended **`=== ci: all green`** (`fmt`, `check-deps: ok (10 crates)`, `check-wasm-bindgen: ok`, workspace + wasm32 `clippy -D warnings`, `335` headless tests including `suites_pass_headless`, `mobile_suites_pass_headless`, `crawler_finds_no_violations`, `crawler_finds_no_violations_compact_touch`, `31` `net --features wss` tests, `3` `harness join_e2e` tests, `49` native `client` tests including `bridge_layout_and_safe_area_commands`, `layout_query_param_parses`, `layout_detection_matches_mobile_spec`, and dual-layout `every_reachable_node_is_placed`, `trunk build` `dist/client-2d474ad555790164_bg.wasm` 116 606 604 bytes, `p2p-proof: all green` 20 turns trail `0a5eec77fdf095ab`, INV-2 native vs `wasm32-wasip1` identical on seeds 1/7/42 and all 3 golden replays).
3. **Browser UI walker — Mobile `844×390` (`nix develop --command node scripts/ui-walk.mjs --mobile`):**
   - `pass Suite G — Phone Landscape Play-First (CompactTouch) (409 steps, 221.2s)`
   - `UI-2 coverage (browser, real input): visible 255/255 registered ids (100%), activated 160/160 actionable (100%), 19 exempt`
   - `UI-8 layout findings at 844x390: 0` · `UI-10 console errors: 0`
4. **Browser UI walker — Mobile `800×360` (`nix develop --command node scripts/ui-walk.mjs --mobile --size 800x360`):**
   - `pass Suite G — Phone Landscape Play-First (CompactTouch) (409 steps, 207.3s)`
   - `UI-2 coverage (browser, real input): visible 255/255 registered ids (100%), activated 160/160 actionable (100%), 19 exempt`
   - `UI-8 layout findings at 800x360: 0` · `UI-10 console errors: 0`
5. **Browser UI walker — Mobile `800×360` with notch safe-area (`nix develop --command node scripts/ui-walk.mjs --mobile --size 800x360 --safe-area 0,44,0,44`):**
   - `pass Suite G — Phone Landscape Play-First (CompactTouch) (409 steps, 205.1s)`
   - `UI-2 coverage (browser, real input): visible 255/255 registered ids (100%), activated 160/160 actionable (100%), 19 exempt`
   - `UI-8 layout findings at 800x360: 0` · `UI-10 console errors: 0`
6. **Browser UI walker — Desktop `1280×720` (`nix develop --command node scripts/ui-walk.mjs`):**
   - Suites A–F + F (real): all 7 pass (`49 + 253 + 160 + 109 + 81 + 126 + 56` steps)
   - `UI-2 coverage (browser, real input): visible 337/337 registered ids (100%), activated 236/236 actionable (100%), 29 exempt`
   - `UI-8 layout findings at 1280x720: 0` · `UI-10 console errors: 0`
7. **Browser UI walker — Real Relay (`nix develop --command node scripts/ui-walk.mjs --relay`):**
   - `pass Suite B (real relay): Relay Lobby, Seats & Match over scripts/relay-local.sh (78 steps, 41.3s)`
   - `UI-8 layout findings at 1280x720: 0` · `UI-10 console errors: 0`
8. **Browser UI walker — Desktop `1920×1080` (`nix develop --command node scripts/ui-walk.mjs --size 1920x1080`):**
   - Suites A–F + F (real): all 7 pass
   - `UI-2 coverage (browser, real input): visible 337/337 registered ids (100%), activated 236/236 actionable (100%), 29 exempt`
   - `UI-8 layout findings at 1920x1080: 0` · `UI-10 console errors: 0`

## Integration with Mob-1 and Mob-3 (Mob-2b, merged as 1a77c67)
- **One safe-area source:** `SafeAreaInsets` lives in `crates/client/src/shell.rs` (fed by Mob-1's DOM probe) and is
  re-exported by `ui_view`; the duplicate `TextInputRects` is gone. `shell::web::publish_targets` reads `ui_view`
  bounds filtered through `HitList::at` (topmost hit). `shell.js` accepts a `cmd({ safe_area })` override.
- **Mob-3's Host-P2P warning** (`lifecycle::p2p_compact_warning(layout)`) shows in compact `modal.lobby_create`,
  `modal.p2p_host` and `modal.p2p_join`.
- **Mob-1 checks un-pended** in `scripts/ui-walk.mjs --mobile`: real `Input.dispatchTouchEvent`, portrait gate
  (390×844 → landscape), `#brimstroke-kb-bar` code-input sync, live Quick Duel hold-move, slingshot cancel/cast,
  2-finger pinch ("Mobile DOM & Multi-Touch Real Checks").
- **Gate on the merged tree (local):** CI all green; walk A–F 337/337; `--mobile` 844×390 and 800×360 255/255 with
  the real checks; `--relay`; `--e2e` (WS drop + 60 s away + context-loss reload, identical hash); `--p2p` (real
  clipboard, identical hash). 0 layout findings and 0 console errors everywhere. Neon STRONG VISUAL GO on the 5
  integration frames.
