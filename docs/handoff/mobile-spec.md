# Mobile Landscape Play-First — Creative & UX Specification

**Owner:** Creative Lead (Neon)
**Base:** `main` (`a774d75` — post-`U2` UI Simplification + `CLIP` real clipboard/paste/`localStorage` seat rejoin)
**Status:** Creative lock — ready for PM commit & Fable technical rulings *(Fable's `LayoutMode`, background-tab grace, context-loss reload-rejoin, and quality/perf rulings to be appended in §7)*

---

## Scope & Design Principles (`AGENTS.md` Rule 11)

1. **Landscape-Only, Play-First Scope (Mobile Phase 1):**
   - Full mobile support for **Title**, **Quick Duel**, **Relay/P2P Lobby**, **Match HUD**, **Spellforge**, **Settings**, and **Post-Match** on phone landscape viewports (`~844×390` iOS, `~800×360` Android).
   - **Editors** open with a preview. World Canvas and Wardrobe both wait for an explicit choice before painting.
2. **Depth stays intuitive and optional (zero features cut):**
   - Built directly on merged `U2` (Play-first Title, collapsed `Match Rules ▸`, minimal HUD pill, pure-cooldown wand dock with zero mana/overcast).
   - Every deep feature (Spellforge, Alchemy Lab, `Match Rules ▸`, LLM slots, P2P) stays reachable; **tap-to-inspect replaces hover** everywhere.
3. **Desktop untouched:** `LayoutMode::Desktop` keeps the existing `1280×720` quarter-step `UiScale` and desktop mouse/keyboard controls 100% unchanged.

---

## 1. Viewport, Orientation Gate, Safe Areas & `compact_touch` Trigger

### 1.1 `web/index.html` Mobile Shell & Portrait Gate
Update `web/index.html`:
- **Meta tags:**
  - `<meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no, viewport-fit=cover" />`
  - `<meta name="mobile-web-app-capable" content="yes" />`
  - `<meta name="apple-mobile-web-app-capable" content="yes" />`
  - `<meta name="theme-color" content="#0A0C12" />`
- **Root & canvas styles (kill iOS pull-to-refresh, double-tap zoom, rubber-band bounce, callout selection):**
  - `html, body`: `margin: 0; width: 100vw; height: 100dvh; background: #0A0C12; overflow: hidden; overscroll-behavior: none; touch-action: none; -webkit-user-select: none; user-select: none; -webkit-touch-callout: none;`
  - `canvas#artificers`: `display: block; width: 100%; height: 100%; touch-action: none; outline: none;`
- **Safe-area insets (`env(safe-area-inset-*)`):**
  - Expose `--sat: env(safe-area-inset-top, 0px); --sar: env(safe-area-inset-right, 0px); --sab: env(safe-area-inset-bottom, 0px); --sal: env(safe-area-inset-left, 0px);` on `:root`.
  - Read computed pixel values on wasm startup and `resize` / `orientationchange` into a Bevy `SafeAreaInsets { top, right, bottom, left }` resource (each clamped to `0.0..=64.0` CSS px), applied as inner padding on `UiRoot` when in `CompactTouch` so notches, Dynamic Islands, and home indicators never occlude interactive controls.
- **Portrait Orientation Gate (pure HTML/CSS overlay — `#artificers-portrait-gate`):**
  - Shown via `@media (orientation: portrait) and (pointer: coarse)` (and also when `document.documentElement.dataset.forcePortrait === "1"` for automated QA).
  - Full-viewport `#0A0C12F2` backdrop (`z-index: 9999; pointer-events: auto`), centered occult-noir card (`#0D0E14` fill, `2 px solid #C9A45C`, `max-width: 320px`, `padding: 24px`):
    - Minimal inline CSS/SVG phone-rotate glyph in `#C9A45C`
    - Heading: **`Rotate to Landscape`** (`#E6E2D8`)
    - Subcopy: **`Turn your device sideways to aim and cast in Artificers.`** (`#9CA3B8`). After a party, room or spell link it says what waits instead, such as `A friend invited you to their party. Turn your phone sideways to join.`
    - Below it: `Nothing happens? Turn off your phone's rotation lock.`
  - Does **not** tear down WASM, WebGL, or live Relay/P2P sockets — rotating back to landscape hides the overlay instantaneously.

### 1.2 iOS Safari Audio Unlock (`crates/client/src/audio.js`)
- Extend the autoplay gesture listener list from `['pointerdown', 'keydown', 'touchstart', 'mousedown']` to include **`'touchend'`** (iOS Safari occasionally requires `touchend` to unlock `AudioContext`).
- Also attempt an idempotent `ctx.resume()` on `visibilitychange` when returning to `document.visibilityState === 'visible'` after an app switch.

### 1.3 Exact `compact_touch` Trigger Rule & `UiScale` Fix
Define `LayoutMode::{Desktop, CompactTouch}` (evaluated on startup and `WindowResized`, exposed on `window.__artificers_ui` snapshot/debug):
1. **Explicit override wins:**
   - `?mobile=1` (URL query or CLI `--mobile=1`) or bridge `cmd({ layout_mode: "compact_touch" })` → **`CompactTouch`** (enables deterministic desktop Chromium Playwright testing).
   - `?mobile=0` or bridge `cmd({ layout_mode: "desktop" })` → **`Desktop`**.
2. **Auto-detect (when no override is set):**
   - **`CompactTouch`** if:
     - `window.matchMedia('(pointer: coarse)').matches` **and** `min(vw, vh) <= 520` CSS px (phones and compact handhelds, leaving large iPads/tablets on Desktop if desired); **OR**
     - `vw <= 960.0 && vh <= 480.0` CSS px (compact landscape viewports including mobile browser emulators).
   - Otherwise **`Desktop`**.
3. **Critical `UiScale` fix (`crates/client/src/ui_view/mod.rs:143–151`):**
   - Currently `scale_to_window` scales `DESIGN = 1280×720` down to `0.5`, shrinking `32 px` desktop buttons to **`16 CSS px`** on `800×360` (un-tappable).
   - **Rule:** When `LayoutMode::CompactTouch` is active, set **`UiScale(1.0)`** (1 UI logical px = 1 CSS px) and lay out directly against the actual viewport CSS dimensions (`844×390`, `800×360`) minus `SafeAreaInsets`, using the `compact_touch` layout tables below so every interactive hit target is genuinely **`≥ 44×44 CSS px`**.

---

## 2. `compact_touch` Screen Layouts (`844×390` iOS & `800×360` Android)

### 2.1 Global `compact_touch` Visual & Sizing Tokens (`theme.rs`, `view.rs`)
- **Minimum touch target:** `min_width >= 44.0`, `min_height >= 44.0` CSS px for every clickable button, tab, select, toggle, checkbox, and modal action (`≥ 48×48` for primary combat touch pads). Minimum **`6 px`** gap between adjacent actionable hits (`UI-8` zero overlap).
- **Type scale at `UiScale(1.0)`:**
  - Jacquard 12 display titles: `32 px` (Title brand), `24 px` (Lobby/Modal/HUD Turn).
  - Pixelify Sans body / buttons: `14 px`.
  - Secondary captions / pills / cooldowns: `11–12 px` (never below `11 px`).
- **Tap-to-inspect replaces hover everywhere:** no critical mechanic, cooldown, or module stat may depend on pointer hover.
- **Modals (`place_modal` / `modal_width`):**
  - Width: `min(580.0, viewport_w - safe_h - 32.0)` CSS px.
  - Max height: `viewport_h - safe_v - 20.0` CSS px, with scrollable body (`Overflow::scroll_y()`) and pinned header + `44 px` footer row so `modal.settings`, `modal.p2p_host`, `modal.p2p_join`, `modal.lobby_join`, and `modal.post_match` never clip on `360 px` height.

### 2.2 Walkable Lab (`screen.title`)

The 512×288 room fits in one view. The four stations sit above a fixed
44-pixel dock and have at least 56×56 CSS pixels of tap area. Walk by
dragging on open ground or sky at the left and cast with a pull gesture
on the right. Touching a station or another UI control takes precedence.
A tap across the room needs no travel. Quick Duel remains a single tap.
The Simulator also offers Practice and the create and join flows. More
opens the same fallback shortcuts as Escape. Party, Replays, Settings,
sound and guest storage status remain visible.

### 2.3 Lobby (`screen.lobby_room`) + `?room=CODE` Deep-Link & Web Share API
- **Top bar (`height: 46 px`, single horizontal row, `6 px` gaps):**
  - `Lobby` (`24 px`) | `Room ABCDEF` | **`Share Link`** (on `btn.lobby.copy_link` when `navigator.share` exists, else `Copy Link`, `height: 44 px`) | transport badge (`Local` / cyan `Relay 24ms`).
- **Share & Deep-Link Flow (`p2p_link.rs`, `clipboard.rs`, `ui_view/mod.rs`):**
  - **`Copy Link` / `Share Link` URL format for Relay rooms:** `{origin}/?room={CODE}`.
  - **Web Share API:** On `CompactTouch` (wasm32), clicking `btn.lobby.copy_link` calls `navigator.share({ title: 'Artificers Duel', text: 'Join room ' + code, url })` when available; if unsupported or dismissed without sharing, falls back cleanly to `navigator.clipboard.writeText(url)` + `toast.lobby.copied` (`"Link copied"`).
  - **Auto-fill `?room=CODE` on page boot:** Extend `ui_view::setup` alongside `url_p2p_invite()` to read `?room=<CODE>` (and `#room=<CODE>`), auto-open `modal.lobby_join`, and prefill `input.join.code` so a friend clicking a chat link joins in **1 tap** with zero typing.
- **Middle 2-column split (`top: 56 px`, `bottom: 60 px` — `~244–274 px` vertical space, both columns `Overflow::scroll_y()`):**
  - **Left column (`58%` width):** Player seat rows (`min_height: 44 px` each: `3 px` seat-colour left bar + `<Name> (You)`, book select `height: 44 px`, Ready pill, Kick `44×44 px`) + `Add Local Player` / `Add Bot` (`height: 44 px`).
  - **Right column (`40%` width):** `Map` select (`height: 44 px`) + collapsed **`Match Rules ▸`** toggle (`min_height: 44 px` with live 1-line summary `20s · 3s · Lava Rd 8`). Tapping expands the 4 rule selects (`44 px` each) cleanly inside the scrollable right column.
- **Bottom action bar (`height: 50 px`, single row):**
  - Left: `Spellbook` (`btn.lobby.open_forge`, `height: 44 px`) + `Wizard` (`btn.lobby.open_wardrobe`, `height: 44 px`).
  - Right: `Ready` (`height: 44 px`) + hero brass `Start Match` (`height: 44 px`) + muted `Leave` (`height: 44 px`).

### 2.4 Match HUD (`screen.match_hud`)
Goal: keep **≥ 65% of the `800×360` viewport** open, unobstructed arena while putting all controls under natural left/right thumbs:
- **Top-center compact pill (`top: 6 px`, `height: 32 px`):**
  - Reuses U2's pill: `Your Turn · 19s | Rd 1 | → 0.25` (player-colour border/tint); shifts to amber `Retreat! 2.9s | Rd 1 | → 0.25` + `3 px` live countdown bar during Retreat; muted `<Enemy>'s Turn` off-turn.
- **Top-left ultra-compact roster (`left: safe_left + 6 px`, `top: 6 px`, `width: 146 px`):**
  - Shows up to 2 compact cards (`3 px` colour bar + name truncated to `≤ 10 chars` + `36×4 px` micro HP bar + HP number + bright crimson `!` danger pip).
  - For 3–6 player matches, display the active wizard + local wizard with a `+N` counter pill (tapping the roster card toggles full list overlay).
- **Top-right (`right: safe_right + 6 px`, `top: 6 px`):**
  - `Pause` (`btn.hud.pause`, `min 44×44 px`, compact `||` or `Pause` label). Online latency badge sits compactly to its left (`11 px`, non-blocking).
- **Upper-center callout (`top: 44 px`):** `Your Turn!` (`0.9 s` fade) and tap-triggered cooldown alerts (`badge.hud.cast_warn`, `1.8 s` auto-dismiss).
- **Bottom edge:** Touch movement pad (left), Hover micro-bar + 4-wand tap strip (center), `Swift` + `Pass` cluster (right) — exact geometry in §3.

### 2.5 Spellcraft (`screen.spellcraft`)

The landscape editor fits the 800×360 viewport. The top bar provides
book naming, Swift, Clear, practice controls, sharing, Party and save actions.
Seven spell shortcuts sit above the five recipe spaces. The draft shows
active weight, occupied slots and recovery time. Below them are four
starters, three editable books, the Anvil entry and the live practice
cavern. A recipe with a material binding has a selector below the cavern.

The right pane groups runes by role. Tap a card to fit it into the recipe
and inspect it, or drag it to a specific space. Combos keeps a separate
practice draft. Trying a different order never changes a saved book.

**Anvil.** Choose Paint icon for the selected spell. Cancel discards the
icon draft. The top bar also has Undo, Redo, Clear, Import, Export and the
action for the current destination. The grid draws 16×16 cells at integer scale and
receives brush input only inside its frame. Below 700 px of usable width
or 336 px of usable height, the grid and three previews share the left
column. Pencil, Eraser, Fill and Mirror sit below them. Feedback sits
in the toolbar and the pixel count beside the spell number. On larger
phones the tools, previews and count sit to the left of the grid. On the right, Colours shows all 24 standard swatches,
Custom offers the seven book inks and hex field, and Shapes offers
12 templates and five illustrated presets. All controls have at least
44×44 CSS pixels. The same draft and history survive a layout switch.
The editor warns before replacing art made with a newer template.

### 2.6 Landscape editors

**Pixel Wardrobe.** Tap the assembled portrait to turn. Back leaves an unchanged
preview without saving or equipping artwork. Edit outfit opens a three-column
workspace with the portrait and layers on the left, a whole-pixel grid in the
middle, and Colours, Custom and Outfits tabs on the right. The same colour,
undo, import, save and core-coverage rules apply to both layouts. The tabs
stay in place when switching between palette and custom inks. The top row
contains Cancel, Undo, Redo, Eraser, Party, Import, Export and Save.
A changed draft requires explicit discard. An invalid save leaves the draft
open with its correction dots. A valid save makes the appearance available
in rooms and replays, as stated on both preview and edit screens.

**World Canvas.** Entry to `screen.world_canvas` shows a centred card
(`panel.mobile.editor_gate`) with Back, Maps and Paint. When a draft
exists, Continue returns to it. Back never saves a draft. Maps offers
a blank canvas, a copy of any starter or saved map and explicit editing
of a saved slot. New map and Resize open a size picker. The three preset
buttons, custom pixel counts, terrain preview and phone guidance fit the
landscape safe area. The size picker can be cancelled without changing
the map. Cancelling Maps returns to the previous view.

The landscape editor uses the same model as desktop. The top bar holds
Exit, Maps, history, physics test and reset, Party, import, export and
Save. The full arena fits on the left at its real aspect ratio. Input
targets its pixel rectangle. The right side has four tabs, with controls
at least 44 CSS pixels wide and tall. Tools holds the six paint tools,
brush size, mirror and the map viewport controls. Tap + or − to zoom,
Pan to drag without painting and Fit to see the whole blueprint. Matter has the 27 labelled swatches and Erase.
Stamps places prefabs. World holds the title, theme, gravity and wind.
A blocked save opens the map checks beside the arena. Choosing a tab
returns to editing. Reset after a live test restores the blueprint.

---

## 3. Touch Controls (Match HUD)

### 3.1 Multi-Touch Ownership (`crates/client/src/input.rs`, `ui_view/input.rs`)
Track active fingers by Bevy `touch.id()` (`u64`) into explicit per-finger roles:
- `TouchRole::UiWidget(Hit)` — taps on HUD/modal widgets.
- `TouchRole::MovePad` — left-thumb movement cluster (supports sliding across `◀` / `▶` / `Hover ▲` without lifting).
- `TouchRole::Slingshot { anchor: Vec2, current: Vec2 }` — single open-arena finger during local `Action` phase.
- `TouchRole::PinchPan` — two open-arena fingers driving camera zoom & pan.

**Key rule:** Holding `TouchRole::MovePad` with the left thumb NEVER blocks `TouchRole::Slingshot` or wand taps with the right thumb.

### 3.2 Left-Thumb Movement Pad (Bottom-Left)
- Anchored at `left: safe_left + 10 px`, `bottom: safe_bottom + 10 px` (total footprint `110×104 CSS px`).
- Visual style: translucent slate `#0D0E14CC`, `1 px #2B3042` border (`2 px` local `player_color` + `#C9A45C` icon highlight when pressed), nearest-sampled procedural pixel arrows (`theme.rs`):
  - Top centered: **`Hover ▲`** (`btn.hud.touch.hover`, `56×46 CSS px`) → `buttons::HOVER`.
  - Bottom row (`6 px` gap): **`◀`** (`btn.hud.touch.left`, `52×52 CSS px`) → `buttons::LEFT`, **`▶`** (`btn.hud.touch.right`, `52×52 CSS px`) → `buttons::RIGHT`.
- **Slide-to-steer:** While a finger is owned by `TouchRole::MovePad`, moving it into an adjacent pad rect transitions the active button smoothly without releasing (rolling thumb up-right engages `HOVER | RIGHT` cleanly during the 3 s `Retreat` window).
- **Off-turn state:** During enemy turns / `ChaosResolution`, dim pad to `25%` opacity and disable input capture so open-canvas pan works across the whole screen.

### 3.3 Open-Arena Pull-Back Slingshot Aim & Power
Works for **100% of combat spells** (including `material_brush` directional streams and `material_trail`, which all resolve from `TickInput { aim, act }` in `content/modules.ron`):
1. **Start:** Single finger touches open `canvas.hud.world` during local `Action` phase → enters `TouchRole::Slingshot { anchor, current }`.
2. **Pull vector:** `pull = anchor - current` (pull back-left to aim forward-right, classic artillery slingshot).
3. **Cancel deadzone (`|pull| < 16 CSS px`):**
   - Renders a subtle `16 px` ash ring around `anchor` with caption `Cancel`.
   - Releasing inside the deadzone **aborts without casting** (`charging = None`, zero wasted turn).
4. **Active aim & power (`16..=120 CSS px`):**
   - `aim_dir = pull.normalize()`, `input.aim = angle_of(aim_dir)`.
   - `power_frac = ((|pull| - 16.0) / 104.0).clamp(0.05, 1.0)` → `power = (power_frac * 100.0).round().clamp(1.0, 100.0) as u8` (instant distance-to-power mapping; no 1.2 s wait timer).
   - Sets `buttons::CHARGE` while pulling so the wizard enters its charge pose and staff tip flares.
5. **Zero-Finger-Occlusion Preview (`crates/client/src/juice.rs`):**
   - Draw a crisp **dotted parabolic trajectory arc** starting from the active wizard's wand tip *forward* along `aim_dir` & `power_frac` (element-tinted with `#FFF07A` / wand accent colour) so the player's finger never covers the aim arc or target.
   - Show elevation and power (`35° · 68%`) near the Artificer and away from the pull point. Positive angles aim above the horizon from either side. The same readout appears while charging with the mouse.
   - Display a `48×44 px` crimson-bordered **`× Cancel`** pill (`btn.hud.touch.cancel_cast`) near top-center while pulling as an explicit second abort path.
6. **Release:** Outside deadzone → emits `Act::Cast { wand: input.wand, power }` immediately.
7. **2nd-finger safety:** If a second finger touches the arena while `Slingshot` is active, **abort the slingshot cleanly without firing** and transition both fingers into `TouchRole::PinchPan`.

### 3.4 Two-Finger Pinch-Zoom & Pan (`crates/client/src/camera.rs`)
- Two simultaneous fingers on `canvas.hud.world` scale `CameraRig::zoom` (`1.0..=3.0`) by finger-distance ratio and pan `CameraRig::center` by midpoint delta (`follow = false`).
- `CameraRig::follow` automatically re-engages (`true`) on `TurnIntro`, projectile launch (`ChaosResolution`), or tapping the local wizard's roster card.

### 3.5 Bottom-Center 4-Wand Tap Strip & Hover Bar
- Centered horizontally between the left pad (`~124 px`) and right cluster (`~124 px`) — leaves `~552–596 CSS px` on `800–844 px` screens (`~470+ px` even with 44 px notch insets).
- **Hover gauge (`hud.bar.hover`):** over your own Artificer, at least `30×6 px`, not in the dock (`ui-and-audio-spec.md`).
- **Wand pills (`btn.hud.wand.0..3`):** 4 equal-width buttons (`height: 46 CSS px`, `min_width: 72 CSS px`, `4 px` gap):
  - `3 px` left V1 element colour stripe (`#FF8C24`, `#A66BFF`, `#F0A53A`, `#80FF33`, `#7DF2FF`, `#8CC2DC`).
  - Short wand name without desktop `[1]`–`[4]` key prefixes (e.g. `Ember Dart`, `Oil Pitcher`, `Brimstone`, `Napalm`).
  - Selected wand: `2 px #C9A45C` brass border; a cooling spell dims and shows an amber hourglass beside the turns left or the Live seconds (`2s`).
  - Off-turn: entire strip dims to `40%` opacity.

### 3.6 Bottom-Right `Swift` & `Pass` Action Cluster
- Anchored at `right: safe_right + 10 px`, `bottom: safe_bottom + 10 px` (footprint `88×100 CSS px`):
  - **Bottom (primary right-thumb reach):** **`Swift`** (`btn.hud.utility`, `84×50 CSS px`) — shows short utility name (`Gust`, `Blink`, `Cleanse`) + the same hourglass and remaining wait when cooling; `2 px` cyan/brass accent when ready. Single tap fires `Act::Swift { power: 100 }` along current `aim_dir`.
  - **Top (above `Swift`, `6 px` gap):** **`Pass`** (`btn.hud.touch.pass`, `84×44 CSS px`, subdued slate `#2B3042` border, enabled only on local `Action` turn). Uses a **2-tap safety confirm** (first tap switches label to **`Pass?`** with amber border for `1.8 s`; second tap emits `Act::EndTurn`) so players never fat-finger End Turn.

### 3.7 `UiQaId` Summary (Mobile)
- **Reused unchanged:** `btn.hud.wand.0..3`, `btn.hud.utility`, `btn.hud.pause`, `canvas.hud.world`, `btn.lobby.copy_link`, `btn.canvas.exit`, `btn.wardrobe.save_back`.
- **New mobile-only IDs** *(placement in `crates/ui` registry vs view-only to be confirmed by Fable in §7)*:
  - `btn.hud.touch.left`, `btn.hud.touch.right`, `btn.hud.touch.hover`
  - `btn.hud.touch.pass`
  - `btn.hud.touch.cancel_cast`
  - `panel.mobile.editor_gate`

---

## 4. DOM `<input>` Virtual Keyboard Proxy & Mobile P2P UX

### 4.1 DOM `<input>` Proxy (`crates/client/src/mobile_input.rs` + `web/index.html`)
Because `crates/client/src/ui_view/input.rs` reads Bevy `KeyboardInput` on `<canvas>`, mobile browsers never open the software keyboard when tapping a `bevy_ui` `TextInput`.
- **Overlay element (`#artificers-kb-bar` in `web/index.html`, hidden by default):**
  - Styled to match occult-noir theme (`#0D0E14`, `2 px solid #C9A45C`, `height: 52px`, `padding: 6px 10px`, `z-index: 9000`).
  - Contains: short field label (`#9CA3B8`) + real `<input id="artificers-kb-input" type="text">` (**`font-size: 16px` mandatory** to prevent iOS Safari viewport auto-zoom!) + inline `Paste` button (shown for code fields) + brass `Done` button (`44 px` tall).
  - For code fields (`input.join.code`, `input.p2p.*`, `input.import.code`): set `autocapitalize="characters" autocorrect="off" autocomplete="off" spellcheck="false" enterkeyhint="done"`.
- **Lifecycle:**
  1. When a touch tap focuses any `Role::TextInput` in `CompactTouch`, **synchronously inside the `touchend` / `pointerup` browser gesture** show `#artificers-kb-bar`, copy the current field value into `<input>`, and call `.focus()` (required by iOS Safari to raise the virtual keyboard).
  2. Live `input` / `paste` events queue `UiAction::Type { id, text }` on the next frame (reusing `clipboard::sanitise_single_line`).
  3. `Enter` key, `Done` button, or blur hides `#artificers-kb-bar` and clears `core.focus`.
  4. Listen to `window.visualViewport` (`resize` / `scroll`) to keep `#artificers-kb-bar` pinned at `top: visualViewport.offsetTop + 6px`, guaranteeing the virtual keyboard never buries the active field on `360 px` height screens.
- **Desktop unaffected:** On `LayoutMode::Desktop` with mouse/keyboard, `#artificers-kb-bar` remains `display: none` and existing `CLIP` + Bevy `KeyboardInput` handling runs unchanged.

### 4.2 Mobile Multiplayer & P2P UX
- **Relay + Share Link is the hero mobile online flow:** `Create Room` defaults to Relay; `Share Link` invokes `navigator.share` with `/?room={CODE}` so friends join in 1 tap.
- **P2P clearly labeled advanced on mobile:** Keep `Join a P2P Host` and P2P Host/Join modals intact (Rule 11), and display a compact amber/ash hint when `LayoutMode::CompactTouch` is active:
  - **`P2P (Advanced): switching apps on mobile can pause the host connection. Use Relay rooms for phone play.`**

---

## 5. Acceptance Criteria & Mobile Browser Walk Suite

### 5.1 Playwright / CDP Mobile Suite (`scripts/ui-walk.mjs --mobile`)
Add `--mobile` flag to `scripts/ui-walk.mjs` (loads `?mobile=1`, supports CDP `Input.dispatchTouchEvent`, runs at **both `844×390` and `800×360`**):
1. **Portrait Gate (`390×844`):** `#artificers-portrait-gate` is visible and covers the viewport; resizing to `844×390` hides it immediately with zero console errors.
2. **Layout (`UI-8`) & Touch-Target Audit (`≥ 44×44 CSS px`):** Across Title, Lobby (collapsed & expanded `Match Rules`), Join Room / P2P modals, Match HUD (active turn, slingshot pull, retreat, enemy turn), Spellforge, Settings, Post-Match, and World Canvas notice, Wardrobe preview and all three Wardrobe tabs at both `844×390` and `800×360` (plus simulated `44 px` horizontal safe-area insets):
   - **0** off-screen / clipped nodes, **0** overlapping actionable nodes, **0** console errors (`UI-10`).
   - **100%** of visible actionable controls satisfy `bounds.w >= 44 && bounds.h >= 44` CSS px (combat touch pads `>= 48`).
3. **Playable Touch Match E2E (`tests/ui/mobile/`):**
   - Tap `Quick Duel` → verify `YOUR TURN`, `▼ YOU`, left-thumb `◀`/`▶`/`Hover ▲`, 4-wand strip, `Swift`, `Pass`.
   - Touch-hold `btn.hud.touch.right` + `btn.hud.touch.hover` → verify wizard position changes in sim.
   - Touch-drag on `canvas.hud.world` `10 px` (inside deadzone) and release → verify abort (still `Action`, no cast).
   - Touch-drag `80 px` back-left and release → verify `Act::Cast` fires and phase transitions to `Retreat`.
   - 2-finger pinch on `canvas.hud.world` → verify `CameraRig::zoom` changes with **zero** accidental cast.
4. **Deep-Link & DOM Keyboard Proxy E2E:**
   - Open `/?room=TEST99&mobile=1` → `modal.lobby_join` opens with `input.join.code == "TEST99"`.
   - Tap `input.join.name` → `#artificers-kb-bar` visible (`font-size >= 16px`), typing updates `UiSnapshot`, `Done` dismisses cleanly.
5. **Desktop Regression Zero:** Standard `1280×720` and `1920×1080` Suites A–F, `--relay`, `--p2p`, and `scripts/ci.sh` remain 100% green and visually unchanged.

### 5.2 Visual Review Artifacts (Required for Neon GO)
Capture under `tests/out/mobile/`:
- `01-portrait-gate-390x844.png`
- `02-title-844x390.png` and `03-title-800x360.png`
- `04-lobby-844x390.png` and `05-lobby-rules-expanded-844x390.png`
- `06-hud-your-turn-844x390.png` and `07-hud-slingshot-pull-844x390.png`
- `08-hud-retreat-800x360.png` and `09-hud-enemy-turn-844x390.png`
- `10-spellforge-844x390.png`
- `11-editor-gate-844x390.png`
- `12-dom-keyboard-proxy-844x390.png`

---

## 6. Recommended Track Split

- **Mob-1 (Foundation — Viewport, Multi-Touch, Slingshot, Pinch-Zoom, DOM Keyboard & Share Proxy):**
  - `web/index.html` (viewport, safe areas, portrait gate, `#artificers-kb-bar`), `crates/client/src/audio.js` (`touchend` + `visibilitychange` resume), `p2p_link.rs` (`?room=` deep-link), `mobile_input.rs` (DOM `<input>` proxy + `navigator.share`), `input.rs` (`Touches` multi-touch + slingshot aim/power), `camera.rs` (2-finger pinch-zoom/pan), `juice.rs` (forward dotted trajectory arc + deadzone ring + power readout).
- **Mob-2 (`compact_touch` Layout Tier, Touch HUD & Play-First Editor Gate):**
  - `crates/client/src/ui_view/{mod,layout,view,theme,input}.rs` (`LayoutMode`, `SafeAreaInsets`, `UiScale(1.0)` in `CompactTouch`, Title / Lobby / Match HUD / Spellforge / Modals / Editor Gate layouts, touch-pad rendering, 2-tap `Pass?`, tap-to-inspect), plus any `crates/ui` IDs approved by Fable.
- **Mob-3 (Mobile Playwright Suite, Touch-Target Audit & Visual/Perf Gate):**
  - `scripts/ui-walk.mjs --mobile` (CDP touch dispatch, `844×390` + `800×360` + `390×844` portrait gate, `≥44 px` target audit, playable touch E2E, `tests/out/mobile/` screenshots for Neon visual GO).

---

## 7. Technical & Contract Rulings (Fable)

Ruled by Fable (`b08eb958`) on 2026-12-12, with the PM's decisions where this section and §1–§6
differed. **Where this section disagrees with an earlier one, this section wins**; the differences
are listed in §7.7. Nothing here changes `SIM_VERSION`, `PROTO_VERSION`, `TickInput`, the log or the
room handoff format. The long-form version is in `docs/tech-architecture.md` §4.3 and §10.

### 7.1 `LayoutMode` and ids (`crates/ui`)

```rust
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode { #[default] Desktop, CompactTouch }

pub struct UiSnapshot { /* … */ #[serde(default)] pub layout: LayoutMode }
pub enum Role { /* … */ Hold }                         // held, not clicked
pub enum UiAction { /* … */ Hold { id: QaId, down: bool } }
pub enum Scope { Both, Desktop, CompactTouch }         // per registered id; default Both
pub const MIN_TOUCH_TARGET: u32 = 44;                  // CSS px, checked by UI-8 in CompactTouch
impl HeadlessShell { pub fn set_layout(&mut self, m: LayoutMode); pub fn held(&self) -> u8; } // sim::buttons bits
pub struct Setup { /* … */ #[serde(default)] pub layout: LayoutMode, #[serde(default)] pub viewport: Option<(u32, u32)> }
```

- **The model owns the mode; the client only sets it.** `set_layout` is legal at any time, changes
  visibility only, and releases every hold. It is a shell setter, not a `UiAction`.
- **Trigger.** Override first: URL `?layout=compact_touch|desktop`, bridge
  `cmd({"layout": "compact_touch" | "desktop" | null})` (null = auto). Otherwise auto-detect with
  §1.3's thresholds: `(pointer: coarse) && min(vw, vh) <= 520`, or `vw <= 960 && vh <= 480`, CSS px.
  `view_state` reports `layout`.
- **All mobile ids are registered** in `crates/ui/src/ids/registry.rs`; none is view-only.

| Id | Role | Scope |
| :--- | :--- | :--- |
| `hold.hud.touch.left`, `hold.hud.touch.right`, `hold.hud.touch.hover` | `Hold` | `CompactTouch` |
| `btn.hud.touch.pass`, `btn.hud.touch.cancel_cast` | `Button` | `CompactTouch` |
| `panel.mobile.editor_gate` | panel | `CompactTouch` |
| World Canvas painting, gallery, file controls and validation | as on desktop | `Both` |
| `btn.canvas.edit`, `tab.canvas.tools`, `tab.canvas.matter`, `tab.canvas.stamps`, `tab.canvas.world` | Button and tabs | `CompactTouch` |
| Wardrobe painting, layers, presets, colour, history, `btn.wardrobe.cancel` and file controls | as today | `Both` |
| `btn.wardrobe.edit`, `tab.wardrobe.palette`, `tab.wardrobe.inks`, `tab.wardrobe.outfits` | Buttons and tabs | `CompactTouch` |
| Anvil painter, templates, presets, colour, history, import and export | as on desktop | `Both` |
| `tab.anvil.palette`, `tab.anvil.inks`, `tab.anvil.shapes` | Tabs | `CompactTouch` |
| everything else, including Spellcraft | as today | `Both` |

- **Holds.** `Hold{down: true}` marks the node `selected` and sets its bit in `held()`; the client
  ORs `held()` into `LocalInput.buttons`. Holds release on a screen change, an opened modal, blur,
  and when the pad is disabled off-turn (§3.2). Slide-to-steer is the client sending `down: false`
  for the pad it left and `down: true` for the one it entered; one finger may hold two pads.
  There is no `down` hold.
- **Taps.** `btn.hud.touch.pass` (the two-tap confirm and its 1.8 s timer are model state, driven
  by `Tick`) and `btn.hud.touch.cancel_cast` (visible while `HudFacts` reports charging) are
  ordinary `Click` buttons.
- **Aim** (§3.3 slingshot, §3.4 pinch) is client input on `canvas.hud.world` through `LocalInput`.
- **UI-2 coverage is per layout against `Scope`:** the desktop run owes `Both + Desktop`, the
  compact run owes `Both + CompactTouch`. **UI-8** in compact also checks `MIN_TOUCH_TARGET` and the
  safe-area insets the view reports. **UI-7** (headless equals browser) holds per layout.
- **Suites.** A–F carry no `layout`, so they run `Desktop` at 1280×720 unchanged. Phone suites live
  in `tests/ui/mobile/` with `"layout": "compact_touch"`, run at 844×390 and 800×360, and gain a
  `{"do": "hold", "id": …, "down": true}` step. `scripts/ui-walk.mjs --mobile` loads
  `?layout=compact_touch`. Real touch gestures (slingshot, pinch, slide-to-steer) are Playwright
  only; the headless walker covers holds, taps and screens.

### 7.2 Away grace (`proto::RoomCore` policy; no wire change)

- `leave_grace_ms` = 10 s, as today: a connection silent that long is closed and its seats become
  ownerless.
- New `RoomConfig.away_grace_ms` = 120 s: only then is an ownerless seat logged as `Ctl::SeatLeft`.
- If the **active** seat is ownerless and has been gone 10 s, log `Ctl::Forfeit(seat)` for that turn.
  A seat already away when its turn starts forfeits on the next room tick.
- Result: at most 10 s of stall per turn for an absent player; they lose turns, then the seat after
  120 s; back within 120 s, they resume. "Away" is shown from the existing `LobbySeat.owner == None`.
- **Client half, required:** a relay `net::Session` gives up after 130 s (not 30 s; a frozen tab
  wakes with that already spent) and, on `visibilitychange → visible`, retries at once with its
  backoff reset.
- P2P links cannot reconnect: a phone guest away more than 10 s is out, and a phone host that is
  backgrounded ends the room. §4.2's hint stands.

### 7.3 Context loss, wake lock, audio

- **Context loss.** Listen for `webglcontextlost` on `#artificers`. Show a DOM overlay
  (`data-qa="overlay.shell.context_lost"`) with one button that calls `location.reload()`; CLIP's
  `artificers.seat.v1` path rejoins. If the page becomes visible with the context already lost,
  reload automatically, at most once per 30 s (timestamp in `sessionStorage`). Nothing is saved at
  loss time: the token is stored at `Welcome`. Local and P2P matches do not survive a reload, and
  the overlay says so when not on relay.
- **Test:** Playwright loses the context mid relay match
  (`canvas.getContext('webgl2').getExtension('WEBGL_lose_context').loseContext()`), taps the
  overlay, and the match ends with an identical hash trail (extends CLIP's reload e2e).
- **Wake lock.** `navigator.wakeLock.request('screen')` in a lobby room and in a match; re-request on
  `visible`; release on leaving. Feature-detect; fail silently.
- **Audio.** §1.2, plus `pointerup` and `click` in the gesture list.

### 7.4 Keyboard bar (§4.1)

§4.1's visible `#artificers-kb-bar` is the design. Technical requirements on top of it:

- The view publishes the rectangles of visible `Role::TextInput` nodes each layout. A capture-phase
  `pointerup` listener hit-tests them **in JS** and focuses the `<input>` inside the gesture. Bevy
  sees the touch a frame later, which is too late for iOS.
- **It triggers on touch pointers in either layout**, not only in `CompactTouch`: an iPad is
  `Desktop` by §1.3 and still has no physical keyboard.
- DOM `input` events queue `{id, text}`; Rust drains the queue each frame into `UiAction::Type`.
  CLIP's `paste` listener ignores events whose target is the bar.
- Viewport meta gets `interactive-widget=overlays-content` so the canvas does not resize under the
  keyboard on Android.
- JS holds no game state. These shell elements (portrait gate, keyboard bar, context-lost overlay)
  stay out of the `UiQaId` registry and are asserted by DOM selector.

### 7.5 Track boundaries (replaces §6)

The PM lands one contract commit first: the `ui` items in §7.1 as stubs, an empty
`client::pointer::Pointer` resource, `shell` and `lifecycle` plugin stubs in `main.rs`, `web-sys`
features, `RoomConfig.away_grace_ms`. After it the tracks share no file.

| Track | Owns | Must not touch |
| :--- | :--- | :--- |
| **Mob-1** Touch & Shell | `web/index.html`; new `client/src/{pointer.rs, shell.rs, shell.js}` (keyboard bar, portrait gate, layout detection, safe area, `navigator.share`); `client/src/{input.rs, camera.rs, juice.rs, p2p_link.rs}` and `ui_view/input.rs` (mouse → `Pointer`, touch roles, slingshot, pinch, sending `Hold`, OR-ing `held()`); `audio.js` gesture list | `crates/ui`, `ui_view/{core,layout,view,theme,mod}.rs` |
| **Mob-2** Layout & Controls | `crates/ui/**`; `ui_view/{core,layout,view,theme,mod}.rs`; `tests/ui/mobile/**`; `scripts/ui-walk.mjs`; UA spec ids; the §5.2 screenshots | `client/src/input.rs`, `ui_view/input.rs`, `web/` |
| **Mob-3** Lifecycle & Perf | `proto/src/room.rs` and its tests; `net/src/session.rs`; `relay` config; new `client/src/{lifecycle.rs, lifecycle.js}` (context loss, wake lock, visibility, quality tier, perf readout); `client/src/{play.rs, seat_storage.rs, post.rs, config.rs}` | everything above |

Mob-1 and Mob-3 start at once. Mob-2's model work starts at once; its Playwright steps that need
Mob-1's DOM (portrait gate, keyboard bar, real touch) run after Mob-1 merges.

**Touch ownership (§3.1) in contract terms:** each touch is hit-tested on its own. A touch on a
`Hold` node is a hold; a touch on a button is a click; the first touch on open `canvas.hud.world`
is the aim pointer; a second one there turns both into pinch.

### 7.6 Perf and size (Mob-3)

The phone targets below remain open. The Live Trial builder owns the Android Chrome emulator
and synthetic network runs. The client lead owns [hardware runs](../playtest/coverage-map.md#measurement-owners)
for power, timing and GPU fidelity.

1. **`?perf=1` readout.** Collect fps, frame CPU ms, max tick ms and Wasm memory bytes from
   `window.__artificers_perf_report()` in the browser driver. Record the renderer and device class.
2. **Frame time:** aim for 60 fps, accept 30. Start at full quality; if the average frame time over
   the first seconds of a match is above 20 ms, switch to `light=0` and remember it in
   `localStorage`. `?fx=` and `?light=` still override. A Settings toggle is a follow-up (it needs
   a `UiQaId`).
3. **Backing store:** cap the device-pixel scale at 2 in `CompactTouch` (`?dpr=` overrides); measure
   before and after with item 1.
4. **Memory:** no ceiling is set until item 1 has produced numbers on an iPhone and an Android
   phone. Mob-3 records them in its handoff with the device and browser versions.
5. **Size:** CI fails if the brotli wasm exceeds a budget set just above the current build. Try a
   build without Bevy's `ui_picking` (the view hit-tests its own rects); whether anything needs it
   is unverified. One `twiggy top` in the handoff.
   **The budget is a ratchet, not a feature gate** (Fable ruling, 2026-12-13). Its job is to make
   growth visible, so nobody ships an accidental megabyte. The PM may raise it in
   `scripts/check-wasm-size.sh` when the growth is explained by named features, and records the
   old size, the new size and the cause in the script comment. A deploy never waits on it for
   that kind of growth (AGENTS.md rule 11). Limits on raising it: up to 6,000,000 B without asking;
   above that, a size-reduction unit reports first; 8 MB (tech §2.9) is the hard limit. The 5 MB
   figure in tech §2.9 stays as the target, and a build over it keeps a size unit on the backlog.
   Change the committed number rather than setting `WASM_BR_BUDGET_BYTES` for one deploy, so CI
   and the deploy check agree.

### 7.7 Where this section overrides §1–§6

| Earlier text | Now |
| :--- | :--- |
| §1.3, §5.1: `?mobile=1`, `?mobile=0`, `cmd({layout_mode: …})` | `?layout=compact_touch\|desktop`, `cmd({"layout": …})` |
| §3.2, §3.7, §5.1: `btn.hud.touch.left\|right\|hover` | `hold.hud.touch.left\|right\|hover`, `Role::Hold`, driven by `Hold` |
| §4.1: file `mobile_input.rs`; bar shown only in `CompactTouch` | `shell.rs` + `shell.js`; shown for touch pointers in either layout |
| §6 track split | §7.5 |
