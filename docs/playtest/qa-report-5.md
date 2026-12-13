# QA5 Live Rendered Browser Playtest Report (Visual, Mobile Touch & Creative-UI Audit)

Date: 2026-12-12.
Commit tested: `34a84e4` (`main`, `Mesh2d` world blit by default; `SIM_VERSION 12`, `PROTO_VERSION 3`).
Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` via flake `nix develop`, local `trunk build` (`dist/`) + local `relay` (`scripts/relay-local.sh`, `127.0.0.1:18080`).
Driver: `scripts/qa-seat.mjs` (real rendered headless Chromium with `--mute-audio`, SwiftShader WebGL2, real hit-tested CDP mouse/keyboard/touch input via `commands.jsonl`, visual inspection of `screen.png` + raw `ui.md` — zero semantic bridge shortcuts).
Auditor: Gemini 4 Neon (Visual, Mobile Touch & Creative-UI Auditor).

---

## Executive Verdict: **PASS-WITH-FINDINGS**

- **Core combat, rendering, and mobile touch gameplay: STRONG PASS.**
  - **`Mesh2d` world blit (`34a84e4`)** rendered crisply across every single frame on both Desktop (`1280×720`) and Mobile Landscape (`844×390` touch) — zero black-screen frames, zero visual glitches, and **0 console errors** across all 4 browser seats (2 desktop + 2 mobile).
  - **4-player Relay chaos (`Gallows Bridges`)** felt genuinely hilarious and electric under AGENTS Rule 12: our custom Spellforge wand (`Bouncy + Flask[Gunpowder] -> On-Impact -> Lobbed Bomb`) detonated the wooden suspension bridge in a shower of embers, `Volatile Gel` triggered `Floor Gone!` against `Tactical Bot`, and `Tactical Bot` answered with an `Alchemical Masterpiece!` ring-out KO on `Hecate`. Cooldown-only casting (`M1`), turn-1 heavy cooldown (`Q4-1`), and `YOU ▼` player markers (`U1`) made even 4-player chaos immediately readable.
  - **Mobile Landscape (`844×390`, `CompactTouch`)** passed every automated layout & touch-target audit (`0` clipped nodes, `0` targets `< 44×44 px`, `0` overlapping interactive controls across Title, Play-First Editor Gates, Lobby, Match HUD, Pause, and Post-Match). Multi-touch `Right + Hover`, slingshot `< 16 px` deadzone cancel, slingshot live cast, Retreat movement, 2-tap `Pass` → `Pass?` confirm, and `#brimstroke-kb-bar` text input all worked cleanly.
- **Why PASS-WITH-FINDINGS (5 P1 bugs to schedule next):**
  1. **Host forfeit/leave in a Relay match with bots (`Q5-1`):** departing host is silently kicked to Title without `modal.post_match`, and bots stop acting completely on remaining peers (1 s no-op turns until Sudden Death).
  2. **Post-match damage accounting (`Q5-2`):** confirms `known-issues.md` §2 — alchemical combos (`Volatile Gel` 65 HP), `Self-Own!` blasts, and Sudden Death Lava Tide (`-60`) all record as `dealt 0, env 0, self 0`.
  3. **Desktop Spellforge clipping & static Testbox (`Q5-3`):** bottom row of `All` module cards clips past `y = 720`, and `canvas.forge.testbox` renders a static mock image instead of a live pixel sim.
  4. **World Canvas 1-pixel Spawn Pedestal sweet spot (`Q5-4`):** placing a valid spawn requires hitting a 1-CSS-pixel vertical target (`y=356` fails `safe_footing`, `y=357` passes, `y=358` fails `spawn_clearance`) with no surface snap or clearance guide.
  5. **Pixel Wardrobe checkerboard presets, missing live preview, and no in-match skin propagation (`Q5-5`).**

---

## Environments & Sessions Tested

| Session | Viewport / Layout | Seats & Players | Map & Spellbooks | Flows Exercised | Console Errors |
| :--- | :--- | :--- | :--- | :--- | :---: |
| **Session A (Desktop)** | `1280×720` (`desktop`, mouse/keyboard) | 2 Chromium seats (`Morgana`, `Hecate`) + 2 Bots (`Easy Bot`, `Tactical Bot`) = **4-player Relay FFA** | `Gallows Bridges` (played to Round 18 / Sudden Death Lava Tide); `ChaosPyre` (custom Spellforge book), `Vial`, `Volta`, `Ignis` | Title → Spellforge (craft `ChaosPyre`, testbox, export) → World Canvas (Mirror-X paint, keg stamp, spawns, live physics, save) → Pixel Wardrobe (preset, paint, epitaph, preview toggle, save) → 4-player Relay Lobby → 18-round Match (custom wand cast, Swift utility, cooldown warning, `Napalm Brush` check, Pause + Controls, Host Forfeit, Rising Lava Tide, Post-Match) | **0** (host: 0, guest: 0) |
| **Session B (Mobile Touch)** | `844×390` (`compact_touch`, `hasTouch: true`) | 2 Chromium touch seats (`Morgana`, `Hecate`) = **2-player Relay Duel** | `The Drowned Apothecary`; `Ignis`, `Vial` | Title → World Canvas (Play-First Editor Gate) → Pixel Wardrobe (Play-First Editor Gate) → Mobile Spellforge (`All` & `Deliv` filter, `#brimstroke-kb-bar` rename) → Mobile Relay Lobby (`#brimstroke-kb-bar` name & room code) → Touch Match (multi-touch `Right+Hover`, `< 16 px` slingshot cancel, slingshot live cast, Touch Retreat, 2-tap `Pass` → `Pass?`, Swift utility, Pause, Forfeit → Post-Match convergence) | **0** (host: 0, guest: 0) |

### Commands Run

```bash
# 1. Build clean local WASM client (dist/) and relay binary from main 34a84e4
nix develop --command bash -c '
  set -euo pipefail
  rustc --version
  export CARGO_TARGET_DIR="$CARGO_TARGET_DIR"
  export CARGO_BUILD_JOBS=4
  nice -n 10 trunk build
  nice -n 10 cargo build -j 4 -p relay
'

# 2. Session A — Desktop 1280x720 (2 seats + 2 bots, auto-starts local relay on :18080, --mute-audio)
CARGO_TARGET_DIR="$CARGO_TARGET_DIR" nix develop --command node scripts/qa-seat.mjs \
  --seat host=<run-dir>/a/host@1280x720 \
  --seat guest=<run-dir>/a/guest@1280x720 \
  --turn-timer Unlimited --verbose

# 3. Session B — Mobile Landscape 844x390 touch (2 touch seats, auto-starts local relay, --mute-audio)
CARGO_TARGET_DIR="$CARGO_TARGET_DIR" nix develop --command node scripts/qa-seat.mjs \
  --seat host=<run-dir>/b/host@844x390 \
  --seat guest=<run-dir>/b/guest@844x390 \
  --turn-timer Unlimited --verbose
```

---

## Re-Verification of Prior Fixes (`known-issues.md` §1)

| Item | Status | QA5 Evidence |
| :--- | :--- | :--- |
| **`Mesh2d` world blit default (`34a84e4`)** | **VERIFIED PASS** | Rendered crisply on Title attract arena, `Gallows Bridges` (4p), and `The Drowned Apothecary` (mobile 2p) — zero black frames, sharp pixel art, bloomed flasks, shockwave rings, rain, and rising lava. |
| **U1 player identity (`YOU ▼` + `(You)`)** | **VERIFIED PASS** (mobile nit: `Q5-10`) | In-world `YOU ▼` marker makes your wizard instantly identifiable in 4-player chaos and underwater on mobile. On `844×390` the top-left roster clips `(You)` (`Q5-10`). |
| **M1 pure cooldowns** | **VERIFIED PASS** | Zero mana/overcast clutter; cooldown badges (`CD 1`–`CD 3`) and `cast_warn` read clearly and tick down per turn. |
| **Q4-1 turn-1 heavy wand `CD: 1`** | **VERIFIED PASS** | `Brimstone Mortar` started at `CD: 1` on Turn 1 in both sessions and became ready on Round 2. |
| **Q4-5 `Napalm Brush` self-burn** | **VERIFIED IMPROVED** | Casting `Napalm Brush` on Round 3 (`Gallows Bridges`) caused zero self-Oil / zero self-Inferno (13 HP close-ledge `Self-Own!` vs 54 HP pre-Q4F). |
| **Mobile Play-First Editor Gate (`mobile-spec.md` §2.6)** | **VERIFIED PASS** | Both `World Canvas` and `Pixel Wardrobe` at `844×390` show clean centered brass cards (`clipped=0, small_touch=0, overlaps=0`) with working `Back` CTAs. |

---

## Numbered Findings

| ID | Severity | Area | Repro Summary | Automated Regression Test to Add |
| :--- | :--- | :--- | :--- | :--- |
| **Q5-1** | **P1** | Relay / Bots / Forfeit | **Host forfeiting mid-match in a 4-player Relay room with bots freezes bots into 1 s no-op turns and silently kicks Host to Title.** In Session A (`Gallows Bridges`, 2 humans + 2 bots), after both humans were KO'd, Host confirmed `Pause -> Forfeit -> Confirm`. Host kept rendering bot turns for ~10 s (re-flashing stale `cast_warn`) then jumped `screen.match_hud -> screen.title` with no `modal.post_match` or toast. On Guest (`Hecate`), `Easy Bot` and `Tactical Bot` stopped acting completely (`turn_intro -> turn_resolve` in ~1 s per turn) until Rising Lava Tide killed `Tactical Bot` at Round 18. | Relay E2E test (`relay_e2e.rs` / `relay-e2e.mjs`): 3-seat Relay room (host + guest + bot); host forfeits mid-match → assert bot AI ownership migrates to the new admin peer (bot still casts) and departing host gets a clean transition/toast. |
| **Q5-2** | **P1** | Sim / Post-Match Stats | **Post-match `list.post.stats` zeroes alchemical, environmental, and self damage** (confirms `known-issues.md` §2). In Session A, `Hecate`'s `Volatile Gel` dealt `65 HP` to `Tactical Bot` (`120 -> 55`), `Morgana` took `13 HP` `Self-Own!`, and Lava Tide dealt `-60` lethal damage to `Tactical Bot`, yet `list.post.stats` reported `Morgana: dealt 0, env 0, self 0`, `Hecate: dealt 0, env 0, self 0`, and `env 0` for all 4 wizards. In Session B, `Morgana` took `1 HP` `Self-Own!` (`120 -> 119`), yet post-match reported `self 0` and `Cold Feet: nobody landed a blow`. | `crates/sim` + `crates/ui` post-match accounting test covering alchemical combos (`Volatile Gel`), status ticks (`Burning`/`Corroding`), `Self-Own!`, and Sudden Death Lava Tide damage updating `dealt`/`env`/`self`. |
| **Q5-3** | **P1** | Creative UI / Spellforge (Desktop) | **Desktop Spellforge (`1280×720`) clips the bottom module row past `y = 720`, and `canvas.forge.testbox` is visually static.** With `All` filter selected, row 5 (`spark_bolt`, `timed_fuse`, `triple_cast`, `tunnel_drill`) sits at `y = 681..686, h = 52..61` (`y2 = 733..742 > 720`), clipping card labels and `(over budget)` off-screen despite a ~130 px empty vertical gap below the cast-chain rail. Firing `ChaosPyre` Wand 2 inside `canvas.forge.testbox` updates caption `shots 1 · state 7fa99a37`, but the rendered `160×120` box never changes visually (no projectile, blast, crate, or water pool; contradicts `ui-and-audio-spec.md` §3.5). | Extend `ui-walk.mjs` Suite C `UI-8` check to assert `y + h <= viewport_h` for all visible `card.forge.module.*` in `All` view at `1280×720`, plus pixel-diff assertion on `canvas.forge.testbox` after test-firing a bomb wand. |
| **Q5-4** | **P1** | Creative UI / World Canvas (Desktop) | **World Canvas Spawn Pedestal placement requires a 1-CSS-pixel vertical bullseye.** On a mirrored Stone platform (`1280×720`, `760×427` canvas), clicking `y = 350, 354, 356` failed `err.canvas.safe_footing`, clicking `y = 358` failed `err.canvas.spawn_clearance (lacks 16×22 headroom)`, and only `y = 357` passed. Spawns draw as `4×4 px` yellow dots with no surface snap, no `16×22` headroom ghost, and no red error outline. | `crates/ui` World Canvas unit test verifying Spawn Pedestal clicks within ~16 px above solid footing auto-snap down to the exact valid footing pixel. |
| **Q5-5** | **P1** | Creative UI / Pixel Wardrobe (Desktop) | **Pixel Wardrobe presets render as `4×3` color-block checkerboards, `Preview Background` has no live animated wizard preview, and saved skin edits do not appear in matches.** Default Robe and `Plague Alchemist` fill `144/144 px` with flat `3×4` blocks rather than pixel-art wizard sprites; toggling `Preview Background` (`Dark Slate` → `Glowing Lava`) updates nothing visually because no preview strip renders on the right panel; painting an orange stripe + saving still rendered the stock detective-hat wizard in Session A's Relay match. | Suite E / `crates/client` test asserting presets have proper silhouettes (`< 100%` fill, `>= 40%` core fill), a rendered preview canvas updates on `toggle.wardrobe.preview_bg`, and saved wardrobe sprites bind to the local wizard in match. |
| **Q5-6** | **P2** | Sim / Physics | **A single 1×1 px floating debris pixel holds a wizard suspended in mid-air across turns.** In Session A (`Gallows Bridges` Rounds 3–4), after walking off pillar 2 into the blasted gap, `Morgana` hung motionless mid-chasm for two full bot turns until tapping `KeyA` dropped her straight into a ring-out (`68 -> 0`). | `crates/sim` grounding test verifying an isolated 1 px floating debris cell cannot indefinitely support an `8×14` wizard hitbox. |
| **Q5-7** | **P2** | HUD / Sudden Death | **Sudden Death (`Lava Tide Rd 8`) shows no HUD warning or active indicator, and stays invisible in `Gallows Bridges` chasms until ~Round 15–18.** At Round 11 and Round 18 in Session A, the top pill displayed only `Rd 11` / `Rd 18` with no `Lava Tide in 3!` or pulsing `LAVA TIDE ACTIVE!` warning (`ui-and-audio-spec.md` §3.8). | `crates/ui` HUD snapshot test asserting Sudden Death warning appears at `sd_round - 1` and active indicator appears at `round >= sd_round`. |
| **Q5-8** | **P2** | Creative UI / Spellforge (Desktop & Mobile) | **Spellforge discoverability & budget-label bugs:** (a) Desktop hovering a module card shows zero description/stats tooltip (`ui-and-audio-spec.md` §3.5); (b) at `27/28` book complexity and `8/10` wand complexity, only 3-pt cards show `(over budget)` while 2-pt cards (which also exceed the 28-pt book cap) do not; (c) `Swift Utility` displays raw snake_case `gust_wave`; (d) no custom wand name input (custom combo renders as `[2] Flask`); (e) on Mobile `844×390`, `All` view clips the last 5 cards behind the bottom hint bar with no scrollbar cue, and top-bar `btn.forge.testbox_reset` is labeled `Reset` right next to book name & `Export`/`Import` (looks like "Reset Spellbook"). | `crates/ui` Spellforge tests verifying `(over budget)` checks `min(10 - wand_pts, 28 - book_pts)`, utility labels are title-cased, and mobile testbox reset label is disambiguated (`Reset Box`). |
| **Q5-9** | **P2** | Creative UI / World Canvas (Desktop) | **World Canvas missing material labels, category tabs, Map Name input, and Mirror-X guideline.** All 27 material swatches render as unlabeled `26×26 px` squares with no active-material name readout or hover reaction hint (dark solids/powders/liquids are indistinguishable); `Mirror X` draws no center brass guideline at `x = 256`; no Map Name input exists (maps save as `Custom Map 1`); validator badge prints raw snake_case `fail: spawns, terrain_density` plus duplicate `map invalid`. | `crates/ui` World Canvas test asserting active material name readout, map name input, and human-readable validator badge text. |
| **Q5-10** | **P2** | Mobile HUD (`844×390`) | **Compact roster truncates `(You)` on local player** (confirms `known-issues.md` §2). Both `Morgana (You)` → `Morgana (...` and 6-char `Hecate (You)` → `Hecate (Y...` clip `(You)` despite spare width inside the `146 px` card. | `ui-walk.mjs --mobile` assertion that the local player's roster card keeps `(You)` or a dedicated `YOU` pill unclipped at `844×390` and `800×360`. |
| **Q5-11** | **P2** | Match HUD (Desktop & Mobile) | **`hud.timer.turn` flashes crimson `1s` during `turn_intro`/`turn_resolve` under `Unlimited` timer** (confirms `known-issues.md` §2), and `turn_resolve` keeps displaying `Your Turn` instead of `Resolving...`. | `crates/ui` HUD snapshot test asserting `hud.timer.turn` stays `∞` (or hidden) outside `action` when `turn_timer == Unlimited`. |
| **Q5-12** | **UX-polish** | Match HUD | **Cooldown wand stays selected into the next turn**, so clicking to fire immediately fails with `Cannot cast: Wand 4 is on cooldown for 2 turns` instead of auto-selecting a ready 0-CD wand. | `crates/client` / `crates/ui` turn-start test verifying auto-selection switches to the first ready wand if the current wand is on cooldown. |
| **Q5-13** | **UX-polish** | HUD / Lobby / Editors | **Minor visual polish:** (a) KO'd wizards keep active stain badges (`Hecate 0 Wet`) with no `KO` marker or row dimming; (b) mobile `844×390` wand dock & Swift pill truncate with `...` (`Brimstone ...`, `Napalm Bru...`, `Miasma Can...`, `Volatile G...`, `Cleanse ...` — spec §3.5/§3.6 calls for short names); (c) desktop Spellforge cards have jagged row heights (`52 px` vs `66 px`) when names wrap; (d) desktop 4-player lobby staggers the Spellbook column horizontally by player name width; (e) Pixel Wardrobe left-column preset cards sit half-width (`132 px` inside `247 px` column) with no Erase/Undo buttons. | Covered by visual review + optional `UI-8` row-alignment / short-label checks. |

---

## Creative-UI UX Audit Summary (`coverage-map.md` §3a)

### 1. Spellforge (`screen.spellforge`)
- **What works great:** Snap-to-chain assembly is fast and bug-free; selecting a material module cleanly reveals `select.forge.mat_param` (`Gunpowder`, `Oil`, etc.); custom book **`ChaosPyre`** saved, appeared immediately in Lobby (`Custom 1: ChaosPyre`), and fired our real `Bouncy + Flask[Gunpowder] -> On-Impact -> Lobbed Bomb` combo in a 4-player Relay match with zero errors! On mobile `844×390`, the 2-pane layout, element-colored wand stripes, tap-to-add / double-tap-to-remove hint, `#brimstroke-kb-bar` rename, and `Deliv`/`Mod`/`Trig` category tabs all pass `>= 44 px` touch-target checks.
- **Top UX friction:** Desktop bottom-row clipping & static Testbox (`Q5-3`); zero hover/tap module descriptions, book-budget omission in `(over budget)` tags, raw `gust_wave`, no custom wand names, and mobile `All` grid clipping + ambiguous `Reset` label (`Q5-8`); no section divider or "Clone to Custom" CTA separating presets from custom slots.

### 2. World Canvas (`screen.world_canvas`)
- **What works great:** Desktop painting (`Pencil`, `Brush Size`, `Mirror X`, `Gunpowder Keg` stamp, `Undo`, `Live Physics`, `Reset Blueprint`, `Save`) works smoothly with crisp live pixel rendering; saved custom maps appear immediately in `select.lobby.map` (`Custom 1: Custom Map 1`). On mobile `844×390`, the Play-First Editor Gate renders cleanly (`clipped=0, small_touch=0, overlaps=0`) and returns cleanly to Title.
- **Top UX friction:** 1-CSS-pixel vertical Spawn Pedestal sweet spot with no snap-to-surface or `16×22` headroom ghost (`Q5-4`); 27 unlabeled material swatches with no active-material readout or category tabs, missing Mirror-X brass center guideline, no Map Name input, and raw snake_case validator badge (`Q5-9`).

### 3. Pixel Wardrobe (`screen.pixel_wardrobe`)
- **What works great:** Desktop pixel painting (`12×12` Robe grid), 24-color palette selection, `Epitaph` text input, `Anti-Camouflage` validator badge, and `Save & Back` work with zero console errors. On mobile `844×390`, the Play-First Editor Gate is crisp, legible, and thumb-friendly.
- **Top UX friction:** Presets fill `144/144 px` with abstract `4×3` color blocks instead of recognizable wizard silhouettes, `Preview Background` has no live animated sprite preview to test readability against, and saved skin changes do not propagate to live matches (`Q5-5`); no visible Erase/Undo buttons or `8×14` hitbox guide overlay (`Q5-13`).
