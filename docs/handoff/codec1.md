# Codec-1 Handoff: Reusable Indexed-Pixel Codec, Format 2 Skins & `rbs2.`/`rbl1.` Share Codes

Branch: `codec1-pixels` (branched from `sb0-contract`).
Scope: `crates/content` pure half only (zero edits outside `crates/content` and this handoff).

## Summary of Changes

1. **Reusable indexed-pixel codec (`crates/content/src/pixel.rs`, new):**
   - Pixel model (`profiles-spec.md` §1, `items-spec.md` §1–§2):
     - `0` (`TRANSPARENT`): transparent.
     - `1..=24`: frozen curated 24-colour palette (`CURATED_PALETTE` / `CURATED_PALETTE_HEX`), matching `crates/client/src/ui_view/theme.rs::wardrobe_palette()`.
     - `25..=31`: 7 custom RGB slots (`CustomPalette = [[u8; 3]; 7]`, starting at `CUSTOM_SLOT_START = 25`).
     - `32..=255`: invalid (`MAX_PIXEL_INDEX = 31`), rejected everywhere.
   - Helpers & types: `resolve_pixel`, `is_valid_pixel`, `full_palette`, `map_rgb_to_palette` (integer-only exact curated → custom slot allocation → nearest RGB snap), `validate_grid`, `count_opaque`, `count_opaque_rect`, `validate_min_opaque`, `validate_min_opaque_pct`, `PixelGrid`, `PixelError`.
   - Bounded wire helpers: `encode_postcard`, `decode_postcard_exact` (refuses oversized and trailing bytes), `encode_deflate` (level 9), `decode_inflate` (enforces both compressed and inflated limits against deflate bombs), `encode_hex_share_code`, `decode_hex_share_code` (whitespace-ignored, case-insensitive, refuses all legacy `bs*` codes with `ShareCodeError::OldCode`).
   - Ready for `Items-1`: `16×16` crafted item sprites can call `pixel::validate_min_opaque(16, 16, &px, 16)` (or `PixelGrid`) and share `CURATED_PALETTE`, `CustomPalette`, and `resolve_pixel` directly.

2. **Format 2 skins (`crates/content/src/skin.rs`):**
   - `SKIN_FORMAT = 2`, canonical bytes `[2] ++ postcard { layers: [Hat 16×10, Robe 12×12, Focus 10×4, Tombstone 12×14], custom: [[u8; 3]; 7], epitaph: String }` (`SKIN_BLOB_MAX = 1024`; worst-case valid skin is 671 bytes).
   - Preserves 40% core opacity validation (`CORE = (4, 6, 8, 12)`, `CORE_MIN_OPAQUE = 39` of 96 px), MSB-first `tombstone_mask()`, and strict epitaph validation (`<= 32` Unicode chars, no control characters; plus `sanitize_epitaph`).
   - Share code updated to `rbs2.<lowercase hex>` (`SKIN_CODE_PREFIX = "rbs2"`). Refuses legacy `bs*` codes (`bss1.`, `bss2.`, `bsl1.`, `bsb1.`, `bsp1-`) with `SkinCodecError::OldCode` and unprefixed/wrong-prefix codes with `SkinCodecError::Malformed`.
   - Thin API aliases added (`to_bytes`/`from_bytes`, `to_code`/`from_code`) alongside `to_canonical`/`from_canonical` and `to_share_code`/`from_share_code`.
   - 32×32 indexed PNG cartridge updated to `spSk` format 2 with 32-entry palette: lossless round-trip for Artificers exports, and custom-slot allocation + nearest-RGB snapping for external PNGs (`profiles-spec.md` §1).

3. **Level share codes (`crates/content/src/level.rs`):**
   - `to_share_code` / `from_share_code` updated to `rbl1.<lowercase hex of LevelData::to_blob()>` (`LEVEL_CODE_PREFIX = "rbl1"`).
   - Refuses legacy `bs*` codes (`bsl1.`, `bsl2.`, etc.) with `LevelCodecError::OldCode` and unprefixed base64url / wrong-prefix codes with `LevelCodecError::Malformed`.

4. **Exports & tests (`crates/content/src/lib.rs`, `crates/content/src/ugc_tests.rs`):**
   - Exported `pub mod pixel;` and core pixel types/constants from `content`.
   - Added unit tests in `pixel.rs` and integration tests in `ugc_tests.rs` covering round-trips, canonical layout, invalid pixel indices `32..=255`, dimension mismatches, 40% opacity boundary, epitaph length/control chars, deflate bombs, trailing postcard bytes, PNG foreign-palette snapping, `rbs2.`/`rbl1.` round-trips, `bs*` rejection, and a `16×16` item-grid smoke test.

## PM Merge & Follow-Up Notes

- **`PROTO_VERSION` bump (`profiles-spec.md` §1):** Skin blobs travel over rooms. If this merges and ships in the same wave as `SB-0`'s `PROTO_VERSION = 4` before a `v4` build is live, it rides that bump; if deployed after a `v4` build is live (once `ui`/`client` switch to Format 2 skins), bump `PROTO_VERSION` so stale tabs fail cleanly at `Hello`.
- **`ui` / `client` switchover follow-up (not touched here per ownership):**
  - Switch `crates/ui/src/docs.rs::SkinDoc` (`bss1.`, unversioned interim bytes, single RGBA custom colour, LSB-first `tombstone_mask`) and `LevelDoc` (`bsl1.`, interim bytes) to `content::Skin` (`rbs2.`, MSB-first `tombstone_mask` matching `sim::TombstoneMask`) and `content::LevelData` (`rbl1.`).
  - Point `crates/client/src/ui_view/theme.rs::wardrobe_palette()` at `content::CURATED_PALETTE` to keep a single source of truth.
  - Surface a clear legacy-code message when `SkinCodecError::OldCode` or `LevelCodecError::OldCode` is returned (both currently map `.ui_id()` to `err.wardrobe.import_failed` / `err.canvas.import_failed`).
  - Include `content::CURATED_PALETTE_HEX` in `content/frozen_ids.ron` when `Prof-1`'s frozen-id test lands (`profiles-spec.md` §2.5).
- **Merge hygiene:** `pixel.rs` calls `postcard` and `miniz_oxide` directly (no coupling to `share.rs`), so merging alongside parallel `SB-1` (`share.rs`) and `Prof-1-pure` (`profile/`) should be conflict-free.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (`nix develop .#headless`).

- `cargo fmt --check -p content` — exit 0
- `cargo nextest run -p content -j 2` — `103 tests run: 103 passed, 0 skipped` (11.583s)
- `cargo test --doc -p content -j 2` — `1 passed; 0 failed`
- `cargo clippy -p content --all-targets -j 2 -- -D warnings` — exit 0 (0 warnings)
- `cargo check -p proto -p net -p agent -p harness -p relay -p ui -j 2` — exit 0 (zero broken callers)
