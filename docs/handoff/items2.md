# Items-2 Handoff: 16×16 Anvil Item Icon Pixel Painter UI & Codec Integration

Branch: `items2-anvil`  
Specs: `docs/handoff/items-spec.md` (§0–§5), `docs/handoff/items1-codec.md`, `docs/handoff/artificer-spec.md` (§12), `docs/ui-and-audio-spec.md` (§3.5).

## Summary of Changes

1. **16×16 Anvil Pixel Painter UI Model (`crates/ui/src/model/anvil.rs`):**
   - Pure, deterministic, integer-only `AnvilState` and `AnvilTool` (`Pencil`, `Eraser`, `Fill`) built directly on `Items-1-codec` (`content::items::{ItemKind, ItemLook, ItemLooks, ITEM_WIDTH, ITEM_HEIGHT, ITEM_PIXEL_COUNT, ITEM_MIN_OPAQUE, validate_item_look, encode_looks_blob, decode_looks_blob}` and `content::pixel::{CURATED_PALETTE, CustomPalette, CUSTOM_SLOT_START, CUSTOM_SLOTS, validate_min_opaque, encode_hex_share_code, decode_hex_share_code}`).
   - Full painting toolset:
     - **Pencil**, **Eraser**, **Flood Fill** (iterative bounded 4-connected BFS/DFS), **Mirror X** (horizontal symmetry across center), **Undo / Redo** (64-step history, atomic per stroke/fill/preset/import), and **Clear**.
     - **Palette:** all 24 frozen Runic Artifice curated colors (`palette.anvil.color.0..23`, pixel indices `1..=24`), 7 per-book custom RGB slots (`palette.anvil.custom.0..6`, pixel indices `25..=31`), and `#RRGGBB` custom hex editor (`input.anvil.hex`).
     - **Templates & Starter Presets:** all 12 built-in `ItemKind` templates (`select.anvil.template`: Signet Ring, Amulet, Gauntlet, Circlet, Pauldron, Mantle, Talisman, Brooch, Bracer, Buckler, Lantern, Mask) plus 5 original `16×16` curated-palette starter presets (`list.anvil.preset.*`: Rune Flame, Storm Core, Acid Flask, Meteor Rock, Obsidian Pillar — authored over `0..=24`, MIT OR Apache-2.0 with the repository per AGENTS rule 10).
   - **Standalone Item Share Code (`rbi1.<lowercase hex>`):**
     - Follows `artificer-spec.md` §12 (`rb` + kind + format; `rbi1.` = `[ITEM_ART_FORMAT = 1] ++ postcard(ItemArt)`).
     - Strict validation (`kind ∈ 0..=11`, `16×16` pixels `0..=31`, `>= 16` opaque pixels, exact postcard with zero trailing bytes, bounded `<= 512 B` / `<= 2048` chars).
     - Refuses retired legacy `bs*` prefixes (including `bsi1.`, `bsb1.`, `bss1.`) cleanly with `ItemArtCodeError::OldCode` and zero panics on any untrusted input.
     - Import also accepts Format 3 `rbb3.` spellbook codes via `decode_spellbook_doc_code_lenient` to pull the matching slot's icon.
   - **Spellcraft Entry Point & Persistence:**
     - Registered `btn.craft.paint_item` (removed from `PLANNED` in `crates/ui/src/ids/mod.rs`) and `modal.anvil` + `*.anvil.*` QA IDs under `Scope::Desktop` (matching World Canvas & Pixel Wardrobe editor scoping so Mobile `CompactTouch` Suite G stays clean).
     - Per-custom-book `ItemLooks` persisted under `looks.0`..`looks.2` using `Items-1-codec` Format 1 cosmetic looks blobs (`encode_looks_blob` / `decode_looks_blob`) and restored on `UiModel::boot()`.
     - UI-4 modal depth safety: when opened from Trial Lab (`Screen::Match { sandbox: true }`), Export/Import closes `modal.anvil` before opening `modal.share_code` / `modal.import_code` (and re-opens `modal.anvil` on successful import) so `screen.title` remains reachable within 6 actions from every state.

2. **Client Texture Rasterizer & Modal Renderer (`crates/client/src/anvil.rs`, `crates/client/src/ui_view/anvil.rs`):**
   - `AnvilPlugin` + `AnvilTextures`: dirty-tracked `16×16` nearest-sampled (`ImageSampler::nearest()`) RGBA textures for the interactive `256×256` drafting grid (subtle slate checkerboard on transparent pixels) and alpha-transparent live **1× (`16×16`) / 2× (`32×32`) / 4× (`64×64`)** preview boxes.
   - 3-column bounded `modal.anvil` layout (`1020 px` wide, `~520 px` tall inside `1280×720`) with zero off-screen overflow and zero overlapping controls.
   - Visual bounding of long share codes (`> 240` chars) in `readout.share.code` display text (`view.rs`) so `modal.share_code` never overflows vertically while keeping full strings in the QA snapshot and clipboard copy.
   - Multi-column wrapping (`opts.len() > 8`, 2 columns) + height-aware placement on Desktop `dropdown(...)` in `crates/client/src/ui_view/view.rs` so the 12-item `select.anvil.template` menu never clips past the bottom of `1280×720`.

3. **Zero Unintended Scope Touch:**
   - Untouched: `crates/sim` (`SIM_VERSION` unchanged), `crates/audio`, `crates/content`, `Cargo.*`, `flake.*`, `hud.rs`, `forge.rs`, `canvas.rs`, `wardrobe.rs`, `lobby.rs`, and existing Suites A–G.

4. **Permanent Automated Tests (Rule 13):**
   - `crates/ui/src/model/anvil.rs` unit tests:
     - `starter_presets_are_valid_curated_16x16_and_distinct`
     - `pencil_eraser_fill_mirror_x_clear_and_undo_redo`
     - `rbi1_share_code_byte_identical_round_trip_and_corruption_rejection`
     - `anvil_modal_workflow_persists_looks_and_round_trips_spellbook_v3`
   - `crates/client/src/anvil.rs` unit test:
     - `rasterizer_maps_transparent_curated_and_custom_pixels`
   - New Desktop UI walk suite `tests/ui/suite_k_anvil.json` covering 100% of Anvil QA IDs (visible + activated) for UI-2, plus 4-seed headless Desktop & Mobile random crawlers (UI-3/4/5).

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (from `flake.nix`).

- **Local headless `ui` suite:**
  - `nix develop .#headless --command cargo test -p ui`
  - Result: 46/46 unit tests + 4/4 `tests/walk.rs` tests passed (`suites_pass_headless`, `mobile_suites_pass_headless`, 4-seed 1500-step Desktop & Mobile random crawlers with 0 invariant violations).
- **Full CI Gate (offloaded to Fly Sprite `items2-gate`):**
  - `scripts/ci.sh` → `=== ci: all green` (format check, dependency boundaries, wasm-bindgen pin, workspace + wasm32 clippy, 514 headless nextest + 40 net + 3 `join_e2e` + 92 native `client` tests, `trunk build`, `p2p-proof: all green`, INV-2 native vs `wasm32-wasip1` wasmtime & golden replays identical).
- **Desktop Browser Walk (`1280×720`, offloaded to Fly Sprite `items2-gate`):**
  - `ARTIFICERS_NO_AUDIO=1 node scripts/ui-walk.mjs --shots <shots-dir>/desktop`
  - All 8 suites passed: Suite A (134 steps), Suite B (253 steps), Suite C (188 steps), Suite D (109 steps), Suite E (81 steps), Suite F (132 steps), **Suite H — 16×16 Anvil Item Painter & rbi1 Share Code (113 steps)**, Suite F real (57 steps), plus Music-1 and Keys-1.
  - UI-2 coverage: `visible 448/448 registered ids (100%), activated 339/339 actionable (100%), 29 exempt` (0 unseen, 0 unactivated).
  - UI-8 layout findings at `1280×720`: `0`. UI-10 console errors: `0`.
- **Mobile Landscape Browser Walk (`844×390`, offloaded to Fly Sprite `items2-gate`):**
  - `ARTIFICERS_NO_AUDIO=1 node scripts/ui-walk.mjs --mobile --size 844x390 --shots <shots-dir>/mobile`
  - Suite G — Phone Landscape Play-First (455 steps), Music-1, and Mobile DOM & Multi-Touch Real Checks all passed.
  - UI-2 coverage: `visible 272/272 registered ids (100%), activated 174/174 actionable (100%), 19 exempt`.
  - UI-8 layout findings at `844×390`: `0`. UI-10 console errors: `0`.
- **Visual Inspection:**
  - Pulled and inspected Desktop `modal.anvil.png`, `modal.anvil--err.anvil.too_transparent.png`, `modal.share_code.png`, `modal.import_code--err.anvil.import_failed.png`, `screen.spellcraft.png`, and Mobile `screen.spellcraft.png`: clean 3-column bounded modal, crisp nearest-sampled `16×16` grid + `1× / 2× / 4×` previews, readable error states, and untouched Mobile Spellcraft.
- **Fly Sprite Cleanup:**
  - `fly-dispatch compute down --backend sprite --job items2-gate --json` → destroyed (`released: 1`, `keeper_cancelled: true`), verified absent via `fly-dispatch compute ls --json`.
