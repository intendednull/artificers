# UX-0 (Foundation) Handoff — Universal Tooltips, Typography & Copy Scrub

**Branch:** `ux0-foundation` (branched off `main` `ec5a0ae`)  
**Philosophy:** *"Balance, Not Minimalism — Deep But Intuitive"* (`AGENTS.md` Rule 11). Zero mechanics or capabilities removed; existing depth is now discoverable, legible, and consistently named so parallel tracks `UX-1` (Match HUD/Mobile), `UX-2` (Spellcraft), and `UX-3` (Rooms/Editors/Settings) can build directly on the universal tooltip and keyword channel.

---

## Summary of Changes

### 1. Universal Lightweight Tooltip & Inspect Channel
- **`crates/ui/src/lib.rs`:**
  - Added `pub struct Tooltip { pub title: String, pub summary: String, pub chips: Vec<String>, pub keywords: Vec<String> }`.
  - Added optional `#[serde(default, skip_serializing_if = "Option::is_none")] pub tooltip: Option<Tooltip>` on `UiNode` (backward-compatible JSON serialization; omitted when `None`).
  - Added ergonomic builders `UiNode::tip(summary)` and `UiNode::tip_full(title, summary, chips, keywords)` plus `fmt_pts(u16)` (`"1 pt"` / `"3 pts"`) and `human_id(&str)` (`"gust_wave"` → `"Gust Wave"`, `"painters_bridge"` → `"Painter's Bridge"`).
- **`crates/ui/src/keywords.rs` (NEW):**
  - Canonical glossary (`GLOSSARY` + case-insensitive `lookup(&str)`) covering all core Artificers keywords: `Wet`, `Oiled`, `Burning`, `Frozen`, `Acid`, `Shocked`, `Apex`, `Delivery`, `Modifier`, `Trigger`, `Swift`, `Lava Tide`, `Legendary`, `Solid`, `Powder`, `Liquid`, `Gas` (plus `Corroding`, `Chilled`, `Slimed`, `Choking`, `Polymorphed`, `Energy`).
  - Plain-English helper summaries for all 27 materials (`material_summary`, `material_title`), all Spellcraft runes (`module_summary`), all Swift utilities (`utility_summary`), and artificer stains (`stain_summary`).
- **`crates/client/src/ui_view/tooltip.rs` (NEW) + `mod.rs` + `core.rs`:**
  - Persistent single `TooltipRoot` entity (`GlobalZIndex(25)`, `Pickable::IGNORE`, outside `UiRoot`) updated in-place with **zero UI tree rebuilds on hover**.
  - `TooltipTargets` measured in `PostUpdate::measure()` in paint order across all visible `QaTag` nodes carrying `tooltip: Some(...)`, including disabled buttons/cards and `Role::Hud` pills (stains, danger pips, locked spells/Apex runes).
  - **Desktop (`LayoutMode::Desktop`):** opens after `55 ms` hover (`<= 60 ms`), instant while warm-scrubbing (`180 ms` grace), viewport-clamped (`clamp_desktop_pos`, `UI-8` safe), ASCII-safe `FiraMono` separator sanitization (`mono_ascii`).
  - **Mobile (`LayoutMode::CompactTouch`):** long-press (`>= 350 ms` within `14 px` slop) opens a compact non-blocking top/bottom inspect strip respecting `SafeAreaInsets` (`clamp_mobile_strip_pos`), auto-dismissing on the next tap or after `4 s`.
  - Active tooltip mirrored in `window.__artificers_ui.view().tooltip` for inspection/testing.
- **Baseline 2-tier tooltips wired live across screens:**
  - **Match HUD (`crates/ui/src/model/hud.rs`):** all 7 spell buttons (`btn.hud.spell.0..6` — full name, rune chain summary, point cost, cooldown / `"Locked Round 1 — heavy spell"`), Swift button (`btn.hud.utility`), stain pills (`hud.artificer.<id>.stain`), and `!` danger pip (`hud.artificer.<id>.danger`).
  - **World Canvas (`crates/ui/src/model/canvas.rs`):** all 27 material swatches (`palette.canvas.mat.1..27` — name, phase, tags, 1-line reaction/property summary), plus canvas tools, prefab stamps, and validator badge.
  - **Spellcraft (`crates/ui/src/model/forge.rs`):** all rune cards (`card.craft.rune.<id>` — full name, role badge `DELIVERY`/`MODIFIER`/`TRIGGER`/`APEX`, point cost, plain-English effect & hazard notes), placed rune slots, Swift utilities, and Legendary toggle.
  - **Title & Lobby (`crates/ui/src/model/{mod,lobby}.rs`):** global audio mute toggle, lobby room code readout, and Sudden Death selector.

### 2. Typography & Room-Code Legibility
- **`crates/client/src/ui_view/theme.rs`:**
  - Disabled OpenType ligatures (`liga`, `clig`, `dlig`, `calt` set to `0` via `FontFeatures::builder()`) on `PixelifySans` and `Jacquard12`, eliminating the `fi`/`ff`/`fl` glyph-collapse bug (`Artificer-1234`, `Confirm`, `Effects` render crisply).
  - Added `Theme::mono` (`Handle::default()` — Bevy's built-in `FiraMono-subset.ttf`, zero new font assets) and `Theme::mono_font(px)` used for Room Codes, Share Codes, P2P codes, hex inputs, and tooltip body/chip/glossary copy.
- **`crates/relay/src/rooms.rs`:**
  - Added `ROOM_CODE_GEN = b"346789ABCDEFGHJKMNPQRTVWXY"` (26 unambiguous characters, excluding `0/1/2/5/I/L/O/S/U/Z`; 308M 6-char codes) with unbiased rejection sampling in `Entropy::room_code()`.
  - Preserved full Crockford base32 compatibility in `normalize_code()`.

### 3. Global Terminology & `snake_case` Copy Scrub
- `"wizard looks"` → `"Artificer looks"` (`crates/client/src/ui_view/view.rs`)
- `"Wizard {}"` → `"Artificer {}"` (`crates/client/src/ui_view/view.rs`)
- `"Arcane Meltdown"` → `"Runic Meltdown"` (`crates/ui/src/model/lobby.rs`, `tests/ui/suite_b_lobby.json`)
- Raw `snake_case` utility/stamp labels (`"Swift gust_wave"`, `btn.craft.util.*`, `stamp.canvas.prefab.*`) → human title case (`"Swift: Gust Wave"`, `"Blink Step"`, `"Painter's Bridge"`, etc.; updated `tests/ui/suite_c_spellforge.json`)
- `"1 pts"` → `"1 pt"` via `fmt_pts` (`crates/ui/src/model/forge.rs`)
- `"[ ] unmuted"` / `"muted"` → `"Sound: On"` / `"Sound: Muted"` (`crates/ui/src/model/mod.rs`, `tests/ui/suite_a_title_settings.json`, `tests/ui/mobile/suite_g_phone_play.json`)
- `"Sandbox (You)"` in Trial Lab → `"Artificer (You)"` (`crates/ui/src/model/hud.rs`)
- UK spellings normalized to US English: `"Colour-blind Mode"` → `"Color-blind Mode"`, `"Colour N"` → `"Color N"`, `"Centre Camera"` → `"Center Camera"`
- World Canvas validator badge raw codes (`fail: spawns, terrain_density`, `fail: safe_footing`) → plain-English guidance (`"Needs 2+ spawns & terrain"`, `"Place spawns on solid footing"`; updated `tests/ui/suite_d_world_canvas.json`)
- Removed raw `★` glyphs from Spellcraft error text and testbox readouts (`"(U1/U2)"` / `"Ultimate 1"` instead of `"★U1"` / `"★ Ult 1"`) to prevent tofu boxes in `PixelifySans`.

---

## Guidance for Downstream Tracks (`UX-1`, `UX-2`, `UX-3`)
- Attach tooltips to any `UiNode` via `.tip("...")` (Tier 1) or `.tip_full(title, summary, chips, keywords)` (Tier 1 + Tier 2 + glossary expansion).
- Add any new shared keywords directly to `crates/ui/src/keywords.rs` (`GLOSSARY`).
- Keep tooltip strings ASCII-friendly or rely on `tooltip.rs`'s `mono_ascii` mapping (`·` → `|`, `—`/`–` → `-`, `→` → `->`) when using `Theme::mono_font`.
- Never add `QaTag` to tooltip overlay entities; tooltips intentionally stay `Pickable::IGNORE` on `GlobalZIndex(25)` so `UI-8` overlap checks remain clean.

---

## Verification
- Unit tests:
  - `crates/ui`: `tooltip_round_trips_and_builders_work`, `fmt_pts_and_human_id_format_cleanly`, `core_keywords_present_and_case_insensitive`, `ux0_copy_scrub_and_baseline_tooltips_across_screens`.
  - `crates/relay`: `generated_codes_exclude_ambiguous_characters` (1000 generated codes checked against `0/1/2/5/I/L/O/S/U/Z`).
  - `crates/client`: `desktop_tooltip_clamps_inside_viewport_on_all_edges`, `mobile_strip_avoids_pressed_half_and_respects_safe_area`, `theme_reads_shipped_tokens` (verifies `no_ligatures()` and `mono_font`).
- Full CI gate (`scripts/ci.sh` on `rustc 1.97.1`): `=== ci: all green` (fmt, check-deps, check-wasm-bindgen, workspace clippy `-D warnings`, net wasm32 clippy, all headless + native client tests, `trunk build`, `p2p-proof`, INV-2 determinism).
- Desktop browser walk (`node scripts/ui-walk.mjs`, `1280×720`): all 7 suites + Music-1 + Keys-1 passed; UI-2 `391/391` visible (100%), `286/286` activated (100%), `0` UI-8 layout findings, `0` UI-10 console errors.
- Mobile browser walk (`node scripts/ui-walk.mjs --mobile tests/ui/mobile/suite_g_phone_play.json`, `844×390`): Suite G + Music-1 + Mobile DOM/Multi-Touch checks passed; UI-2 `270/270` visible (100%), `172/172` activated (100%), `0` UI-8 layout findings, `0` UI-10 console errors.
- Visual proof captured and visually inspected across Title, Settings, Create Room, Lobby Room Code, Spellcraft Rune Card hover, World Canvas Material Swatch hover, Match HUD Spell Button hover, and Match HUD Swift Button hover.
