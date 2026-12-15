# Items-1-codec Handoff: Crafted Jewelry & Armor Items, Spellbook Format 3 & 12 Curated Templates

Branch: `items1-codec` (branched from `Codec-1` `ff10d2b`).
Scope: `crates/content` pure data/codec half only (`crates/content/src/items.rs`, `pub mod items;` + re-exports in `crates/content/src/lib.rs`, and this handoff).

## Summary of Changes

1. **12 Append-Only Item Kinds & Built-In `16×16` Templates (`crates/content/src/items.rs`):**
   - Exact frozen `ItemKind` (`#[repr(u8)]`, `0..=11`) mapping and slot defaults matching `docs/handoff/items-spec.md` §2:
     - `0` `SignetRing` (`signet_ring`, default slot 1 / flat `0`)
     - `1` `Amulet` (`amulet`, default slot 2 / flat `1`)
     - `2` `Gauntlet` (`gauntlet`, default slot 3 / flat `2`)
     - `3` `Circlet` (`circlet`, default slot 4 / flat `3`)
     - `4` `Pauldron` (`pauldron`, default slot 5 / flat `4`)
     - `5` `Mantle` (`mantle`, default slot 6 / flat `5`, Legendary 1)
     - `6` `Talisman` (`talisman`, default slot 7 / flat `6`, Legendary 2)
     - `7` `Brooch` (`brooch`)
     - `8` `Bracer` (`bracer`)
     - `9` `Buckler` (`buckler`)
     - `10` `Lantern` (`lantern`)
     - `11` `Mask` (`mask`)
   - All 12 templates authored as `const` `16×16` indexed pixel grids (`TEMPLATES`) over `crate::pixel::CURATED_PALETTE` (`0` transparent, `1..=24` Runic Artifice palette — zero custom slots required, original artwork under the repo's MIT OR Apache-2.0 license per AGENTS rule 10).
   - Compile-time and test guards verify `16×16` dimensions, `0..=24` curated indices, `>= 16` opaque pixels, and pairwise distinct silhouettes across all 12 templates.

2. **`ItemLook`, `ItemLooks`, `SpellbookDoc` & Spellbook Format 3 (`items-spec.md` §2):**
   - Exact contract wire structs (`items-spec.md` §2):
     - `SpellbookDoc { pub book: sim::Spellbook, pub looks: Option<ItemLooks> }`
     - `ItemLooks { pub custom: CustomPalette, pub items: [ItemLook; SLOTS] }`
     - `ItemLook { pub kind: u8, pub pixels: Option<Vec<u8>> }` (`256` bytes when painted, `0..=31`, `>= 16` opaque; seamless `PixelGrid` interop via `from_pixel_grid` / `to_pixel_grid` and `resolve_pixel`).
   - Constants: `SPELLBOOK_FORMAT_V2 = 2`, `SPELLBOOK_FORMAT_ITEMS = 3`, `SPELLBOOK_DOC_MAX = 4096` (`4 KiB`), `ITEM_WIDTH = 16`, `ITEM_HEIGHT = 16`, `ITEM_MIN_OPAQUE = 16`, `ITEM_KIND_COUNT = 12`.
   - Canonical lowest-format encoder (`encode_spellbook_doc`):
     - Emits Format 2 (`[2] ++ postcard(book)`) when `looks` is `None` or all 7 slots hold their default unpainted template (`ItemLooks::is_default()`), preserving zero overhead and byte-for-byte compatibility with Format 2.
     - Emits Format 3 (`[3] ++ postcard(SpellbookDoc)`) otherwise, validating `looks` and enforcing the `4 KiB` cap.
   - Decoders:
     - `decode_spellbook_doc(bytes, tables)` — strict decoder accepting Format 2 (losslessly up-converted to `looks: None`) and Format 3, enforcing `<= 4 KiB`, zero trailing bytes, `book_name_ok` (`1..=20` chars, no control chars), `validate_spellbook`, and `validate_item_looks`.
     - `decode_spellbook_doc_lenient(bytes, tables) -> Result<SpellbookImportReport, ItemCodecError>` — implements `items-spec.md` §2's import rule: if `book` is valid but `looks` fails validation (e.g., unknown `kind >= 12` from a newer build or bad pixels), `looks` is dropped to `None`, the book is preserved, and `dropped_looks` records the `ItemLooksError`.
   - Share codes (`encode_spellbook_doc_code` / `decode_spellbook_doc_code` / `decode_spellbook_doc_code_lenient`):
     - `arb2.<lowercase hex>` for Format 2 docs and `arb3.<lowercase hex>` for Format 3 docs, enforcing prefix-vs-format-byte agreement, whitespace-insensitive and case-insensitive parsing, and refusing all retired `bs*` prefixes (`bsb1.`, `bss1.`, `bsl1.`, `bsp1-`, …) with `ItemCodecError::OldCode` (`err.import.old_spellbook`).
   - Legendary slot swap helper (`SpellbookDoc::swap_slots(a, b)`): exchanges runes, template `kind`, and painted pixels (`items-spec.md` §3), automatically collapsing back to `looks: None` (Format 2) if swapped back to defaults.

3. **Cosmetic Match Looks Blob (`items-spec.md` §4):**
   - `LOOKS_FORMAT = 1`, `LOOKS_BLOB_MAX = 2048` (`2 KiB`).
   - `encode_looks_blob(&ItemLooks)` and `decode_looks_blob(bytes)` (`[1] ++ postcard(ItemLooks)`), plus `ItemLooks::to_blob`, `ItemLooks::from_blob`, and `ItemLooks::blob_hash`.
   - Worst-case valid Format 1 looks blob with all 7 items painted is `1842` bytes (comfortably inside `2 KiB`).

4. **Unit & Mutation Fuzz Tests (`crates/content/src/items.rs`):**
   - All 12 templates validated (`16×16`, `0..=24`, `>= 16` opaque, distinct pixels and silhouettes, exact append-only ids and slot defaults).
   - Format 2 lossless up-convert and zero-overhead canonical re-encoding (`looks: None` and `Some(default_templates())`).
   - Format 3 round-trips for 0 (custom kind), 1, and all 7 painted items (asserting size stays well inside `4 KiB` and looks blob is `1842 B <= 2048 B`).
   - Rejection of `kind >= 12`, `< 16` opaque pixels (`0`, `15`; boundary `16` accepted), pixel `>= 32`, wrong dimensions/lengths, trailing bytes, oversized payloads, invalid book names, invalid spellbooks, mismatched `arb2.`/`arb3.` prefixes, and legacy `bs*` codes; plus lenient-import drop-and-keep verification.
   - Deterministic 10,000-iteration byte-mutation and adversarial-varint fuzz test (0 panics; every `Ok` output satisfies all validators).

## Integration Notes for Follow-Up Units

- **`SB-1` / `share.rs`:** `items.rs` is self-contained and does not touch `share.rs`, so merging alongside `SB-1` and `Prof-1-pure` is conflict-free. Once `SB-1` merges, `content::spellbook_bytes` (Format 2) produces byte-for-byte identical bytes to `encode_spellbook_doc` for unpainted default books.
- **`Items-2` (UI + Client):** Use `SpellbookDoc`, `ItemKind::ALL`, `ItemKind::template_pixels` / `template_grid`, `ItemLooks::resolve_pixel`, `SpellbookDoc::swap_slots`, and `decode_spellbook_doc_code_lenient` (surfacing `dropped_looks` as an import notice while keeping the book).
- **`Items-3` (Room / Protocol):** Carry `ItemLooks::blob_hash()` beside the seat's skin hash in match/lobby state (with its `PROTO_VERSION` bump) and transport blobs via `encode_looks_blob` / `decode_looks_blob`.
- **`content/frozen_ids.ron`:** Include `ItemKind::ALL.map(ItemKind::id)` (`0..=11`) when the frozen-id test lands (`items-spec.md` §2).

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` (`nix develop .#headless`).

- `cargo fmt --check -p content` — exit 0
- `cargo clippy -p content --all-targets -j 2 -- -D warnings` — exit 0 (0 warnings)
- `cargo nextest run -p content -j 2` — `111 tests run: 111 passed, 0 skipped` (`10.853s`, including 8 new `items::tests::*` tests and the 10,000-iteration byte-mutation fuzz test)
- `cargo test --doc -p content -j 2` — `2 passed; 0 failed` (`crates/content/src/items.rs` and `crates/content/src/lib.rs`)
