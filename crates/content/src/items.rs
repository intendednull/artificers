//! Crafted jewelry, armor and spellbook documents (formats 2 to 4), [`ItemLooks`],
//! cosmetic match looks blobs, and the 12 curated `16×16` item templates
//! (`docs/handoff/items-spec.md` §0–§4).
//!
//! Pure, deterministic, integer-only, I/O-free, panic-free on any untrusted input.
//!
//! - **Spellbook Format 2** (`artificer-spec.md` §4) wraps the unnamed, four-field book,
//!   share code `arb2.<lowercase hex>`. Used automatically by [`encode_spellbook_doc`] whenever
//!   all labels are automatic and all seven slots use unpainted default templates. These
//!   books stay small and byte-for-byte identical to Format 2.
//! - **Spellbook Format 3** (`items-spec.md` §2) adds optional paint to the unnamed layout,
//!   share code `arb3.<lowercase hex>`, capped at [`SPELLBOOK_DOC_MAX`] (`4 KiB`).
//! - **Spellbook Format 4** (`arb4`): a named spellbook and optional artwork. Empty
//!   names use the automatic display label and are never filled during migration.
//! - **Cosmetic match looks blob** (`items-spec.md` §4): `[LOOKS_FORMAT = 1] ++ postcard(ItemLooks)`,
//!   capped at [`LOOKS_BLOB_MAX`] (`2 KiB`), hashed into [`BlobHash`] for lobby/replay transport.
//! - **Pixels** (`crate::pixel`): `16×16` indexed bitmaps (`0` transparent, `1..=24` frozen
//!   [`CURATED_PALETTE`], `25..=31` the book's seven custom RGB colours), at least `16` opaque
//!   pixels when painted. Built-in templates use `0..=24` only.
//!
//! ```
//! let set = content::load(&content::builtin::files()).unwrap();
//! let tables = content::compile(&set).unwrap();
//! let book = content::spellbooks(&set, &tables).unwrap().remove(0);
//! let doc = content::SpellbookDoc::unpainted(book);
//! let bytes = content::encode_spellbook_doc(&doc).unwrap();
//! assert_eq!(bytes[0], content::items::SPELLBOOK_FORMAT_V2);
//! assert_eq!(content::decode_spellbook_doc(&bytes, &tables).unwrap(), doc);
//! ```

use serde::{Deserialize, Serialize};

use crate::pixel::{
    CURATED_PALETTE, CUSTOM_SLOTS, CustomPalette, PixelError, PixelGrid, ShareCodeError,
    decode_hex_share_code, decode_postcard_exact, encode_hex_share_code, encode_postcard,
    resolve_pixel, validate_min_opaque,
};
use crate::share::{self, UnnamedBook};
use crate::{SLOTS, SpellbookError, Tables, validate_spellbook};
use sim::{BlobHash, Spellbook};

/// Spellbook Format 2 wire tag (`[2] ++ postcard(sim::Spellbook)`).
pub const SPELLBOOK_FORMAT_V2: u8 = 2;
/// Spellbook Format 3 wire tag (`[3] ++ postcard(SpellbookDoc)`, `items-spec.md` §2).
pub const SPELLBOOK_FORMAT_ITEMS: u8 = 3;
/// Books with per-slot names use one format whether or not the icons are painted.
pub const SPELLBOOK_FORMAT_NAMED: u8 = 4;
pub const SPELLBOOK_CODE_PREFIX_V4: &str = "arb4";
/// Cosmetic match looks blob wire tag (`[1] ++ postcard(ItemLooks)`, `items-spec.md` §4).
pub const LOOKS_FORMAT: u8 = 1;

/// Share-code prefix for Format 2 (unpainted default-template) spellbooks (`artificer-spec.md` §12).
pub const SPELLBOOK_CODE_PREFIX_V2: &str = "arb2";
/// Share-code prefix for Format 3 (custom-template or painted) spellbooks (`items-spec.md` §2).
pub const SPELLBOOK_CODE_PREFIX_V3: &str = "arb3";

/// Per-book stored byte cap (`4 KiB`, `profiles-spec.md` §1, `items-spec.md` §2).
pub const SPELLBOOK_DOC_MAX: usize = 4096;
/// Maximum raw UTF-8 length of a spellbook share code (`arb2.` / `arb3.` + hex + whitespace).
pub const SPELLBOOK_DOC_CODE_MAX: usize = 16_384;
/// Maximum size of a cosmetic match looks blob (`2 KiB`, `items-spec.md` §4).
/// Worst-case valid Format 1 looks blob with all 7 items painted is 1842 bytes.
pub const LOOKS_BLOB_MAX: usize = 2048;

/// Crafted item sprite width in pixels (`items-spec.md` §0, §2).
pub const ITEM_WIDTH: usize = 16;
/// Crafted item sprite height in pixels (`items-spec.md` §0, §2).
pub const ITEM_HEIGHT: usize = 16;
/// Total pixels in a crafted item sprite (`16 × 16 = 256`).
pub const ITEM_PIXEL_COUNT: usize = ITEM_WIDTH * ITEM_HEIGHT;
/// Minimum non-transparent pixels required in a painted item (`items-spec.md` §0, §2).
pub const ITEM_MIN_OPAQUE: usize = 16;
/// Number of append-only built-in item templates (`items-spec.md` §2).
pub const ITEM_KIND_COUNT: usize = 12;

/// Append-only built-in crafted-item template ids (`items-spec.md` §2).
///
/// Numeric discriminants `0..=11` are frozen once shipped: new templates append at `12+`, never
/// reordered or removed.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ItemKind {
    /// Default for slot 0 (UI slot 1).
    SignetRing = 0,
    /// Default for slot 1 (UI slot 2).
    Amulet = 1,
    /// Default for slot 2 (UI slot 3).
    Gauntlet = 2,
    /// Default for slot 3 (UI slot 4).
    Circlet = 3,
    /// Default for slot 4 (UI slot 5).
    Pauldron = 4,
    /// Default for slot 5 (UI slot 6, Legendary 1).
    Mantle = 5,
    /// Default for slot 6 (UI slot 7, Legendary 2).
    Talisman = 6,
    Brooch = 7,
    Bracer = 8,
    Buckler = 9,
    Lantern = 10,
    Mask = 11,
}

impl ItemKind {
    /// All 12 built-in item kinds in frozen append-only index order (`0..=11`).
    pub const ALL: [ItemKind; ITEM_KIND_COUNT] = [
        ItemKind::SignetRing,
        ItemKind::Amulet,
        ItemKind::Gauntlet,
        ItemKind::Circlet,
        ItemKind::Pauldron,
        ItemKind::Mantle,
        ItemKind::Talisman,
        ItemKind::Brooch,
        ItemKind::Bracer,
        ItemKind::Buckler,
        ItemKind::Lantern,
        ItemKind::Mask,
    ];

    /// Default template kind for each flat spellbook slot `0..=6` (`items-spec.md` §2).
    pub const SLOT_DEFAULTS: [ItemKind; SLOTS] = [
        ItemKind::SignetRing,
        ItemKind::Amulet,
        ItemKind::Gauntlet,
        ItemKind::Circlet,
        ItemKind::Pauldron,
        ItemKind::Mantle,
        ItemKind::Talisman,
    ];

    /// Numeric wire id (`0..=11`).
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Converts a wire `kind` byte into a known [`ItemKind`], or `None` for unknown/future ids.
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::SignetRing),
            1 => Some(Self::Amulet),
            2 => Some(Self::Gauntlet),
            3 => Some(Self::Circlet),
            4 => Some(Self::Pauldron),
            5 => Some(Self::Mantle),
            6 => Some(Self::Talisman),
            7 => Some(Self::Brooch),
            8 => Some(Self::Bracer),
            9 => Some(Self::Buckler),
            10 => Some(Self::Lantern),
            11 => Some(Self::Mask),
            _ => None,
        }
    }

    /// Stable snake_case identifier (for `content/frozen_ids.ron`, `items-spec.md` §2).
    pub const fn id(self) -> &'static str {
        match self {
            Self::SignetRing => "signet_ring",
            Self::Amulet => "amulet",
            Self::Gauntlet => "gauntlet",
            Self::Circlet => "circlet",
            Self::Pauldron => "pauldron",
            Self::Mantle => "mantle",
            Self::Talisman => "talisman",
            Self::Brooch => "brooch",
            Self::Bracer => "bracer",
            Self::Buckler => "buckler",
            Self::Lantern => "lantern",
            Self::Mask => "mask",
        }
    }

    /// Player-facing template name (`items-spec.md` §2).
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::SignetRing => "Signet Ring",
            Self::Amulet => "Amulet",
            Self::Gauntlet => "Gauntlet",
            Self::Circlet => "Circlet",
            Self::Pauldron => "Pauldron",
            Self::Mantle => "Mantle",
            Self::Talisman => "Talisman",
            Self::Brooch => "Brooch",
            Self::Bracer => "Bracer",
            Self::Buckler => "Buckler",
            Self::Lantern => "Lantern",
            Self::Mask => "Mask",
        }
    }

    /// Default template kind for flat slot `0..=6` (`None` for out-of-range slots).
    pub const fn default_for_slot(slot: u8) -> Option<Self> {
        if (slot as usize) < SLOTS {
            Some(Self::SLOT_DEFAULTS[slot as usize])
        } else {
            None
        }
    }

    /// Built-in `16×16` indexed-pixel template (`0..=24` curated palette indices only).
    pub fn template_pixels(self) -> &'static [u8; ITEM_PIXEL_COUNT] {
        &TEMPLATES[self.as_u8() as usize]
    }

    /// Built-in `16×16` template wrapped as a [`PixelGrid`].
    pub fn template_grid(self) -> PixelGrid {
        PixelGrid {
            w: ITEM_WIDTH as u16,
            h: ITEM_HEIGHT as u16,
            pixels: self.template_pixels().to_vec(),
        }
    }
}

/// Visual appearance of a single crafted item slot (`items-spec.md` §2).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemLook {
    /// Built-in template id (`0..=11`, see [`ItemKind`]).
    pub kind: u8,
    /// Optional custom `16×16` indexed sprite (`256` bytes, each `0..=31`, `>= 16` opaque).
    /// `None` renders the built-in template for `kind`.
    pub pixels: Option<Vec<u8>>,
}

impl ItemLook {
    /// Unpainted item using a built-in template.
    pub const fn template(kind: ItemKind) -> Self {
        Self {
            kind: kind.as_u8(),
            pixels: None,
        }
    }

    /// Painted item constructed from raw `16×16` pixels after full validation.
    pub fn from_pixels(kind: ItemKind, pixels: Vec<u8>) -> Result<Self, ItemLooksError> {
        validate_min_opaque(
            ITEM_WIDTH as u16,
            ITEM_HEIGHT as u16,
            &pixels,
            ITEM_MIN_OPAQUE,
        )
        .map_err(|error| ItemLooksError::InvalidPixels { slot: 0, error })?;
        Ok(Self {
            kind: kind.as_u8(),
            pixels: Some(pixels),
        })
    }

    /// Painted item constructed from a `16×16` [`PixelGrid`] after full validation.
    pub fn from_pixel_grid(kind: ItemKind, grid: PixelGrid) -> Result<Self, ItemLooksError> {
        if usize::from(grid.w) != ITEM_WIDTH || usize::from(grid.h) != ITEM_HEIGHT {
            return Err(ItemLooksError::InvalidPixels {
                slot: 0,
                error: PixelError::BadDimensions {
                    w: grid.w,
                    h: grid.h,
                },
            });
        }
        Self::from_pixels(kind, grid.pixels)
    }

    /// Known [`ItemKind`] for this item, or `None` if `kind` is unknown.
    pub const fn item_kind(&self) -> Option<ItemKind> {
        ItemKind::from_u8(self.kind)
    }

    /// Validates `kind` (`0..=11`) and, if painted, `16×16` dimensions, `0..=31` indices, and
    /// `>= 16` opaque pixels.
    pub fn validate(&self, slot: u8) -> Result<(), ItemLooksError> {
        validate_item_look(slot, self)
    }

    /// Effective `16×16` pixel slice: painted pixels when present, else the built-in template.
    /// Returns `None` if `kind` is unknown or painted pixel length is not `256`.
    pub fn effective_pixels(&self) -> Option<&[u8]> {
        match self.pixels.as_deref() {
            Some(px) if px.len() == ITEM_PIXEL_COUNT => Some(px),
            Some(_) => None,
            None => Some(self.item_kind()?.template_pixels()),
        }
    }

    /// Materializes the effective `16×16` sprite (painted or built-in template) as a [`PixelGrid`].
    pub fn to_pixel_grid(&self) -> Option<PixelGrid> {
        let pixels = self.effective_pixels()?.to_vec();
        PixelGrid::new(ITEM_WIDTH as u16, ITEM_HEIGHT as u16, pixels).ok()
    }
}

/// Visual appearance of all seven crafted items in a 5+2 spellbook (`items-spec.md` §2).
///
/// `items` is indexed by flat slot `0..=6` (`0..=4` standard, `5..=6` Legendary).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemLooks {
    /// Seven custom RGB colours addressed by pixel indices `25..=31`.
    pub custom: CustomPalette,
    /// One item appearance per flat slot (`0..=6`).
    pub items: [ItemLook; SLOTS],
}

impl Default for ItemLooks {
    fn default() -> Self {
        Self::default_templates()
    }
}

impl ItemLooks {
    /// All seven slots set to their default unpainted templates and zeroed custom palette slots.
    pub fn default_templates() -> Self {
        Self {
            custom: [[0; 3]; CUSTOM_SLOTS],
            items: ItemKind::SLOT_DEFAULTS.map(ItemLook::template),
        }
    }

    /// Returns `true` when all seven items hold their default slot template with no custom paint
    /// (`items-spec.md` §2: such books serialize as Format 2 with zero looks overhead).
    pub fn is_default(&self) -> bool {
        self.items
            .iter()
            .enumerate()
            .all(|(slot, item)| item.kind == slot as u8 && item.pixels.is_none())
    }

    /// Validates all seven item looks.
    pub fn validate(&self) -> Result<(), ItemLooksError> {
        validate_item_looks(self)
    }

    /// Swaps the item appearances of flat slots `a` and `b` (`0..=6`). Returns `false` if either
    /// slot is out of range.
    pub fn swap_slots(&mut self, a: u8, b: u8) -> bool {
        let (ia, ib) = (usize::from(a), usize::from(b));
        if ia >= SLOTS || ib >= SLOTS {
            return false;
        }
        self.items.swap(ia, ib);
        true
    }

    /// Resolves pixel `(x, y)` of flat slot `slot` to RGB, falling back to the slot's template
    /// when unpainted. Returns `None` if transparent, out of bounds, or malformed.
    pub fn resolve_pixel(&self, slot: u8, x: u8, y: u8) -> Option<[u8; 3]> {
        if usize::from(x) >= ITEM_WIDTH || usize::from(y) >= ITEM_HEIGHT {
            return None;
        }
        let item = self.items.get(usize::from(slot))?;
        let px = item.effective_pixels()?;
        let idx = *px.get(usize::from(y) * ITEM_WIDTH + usize::from(x))?;
        resolve_pixel(idx, &self.custom)
    }

    /// Encodes as a cosmetic match blob (`[LOOKS_FORMAT = 1] ++ postcard(ItemLooks)`, `<= 2 KiB`).
    pub fn to_blob(&self) -> Result<Vec<u8>, ItemCodecError> {
        encode_looks_blob(self)
    }

    /// Decodes and validates a cosmetic match looks blob (`items-spec.md` §4).
    pub fn from_blob(bytes: &[u8]) -> Result<Self, ItemCodecError> {
        decode_looks_blob(bytes)
    }

    /// Content hash of the canonical cosmetic match blob.
    pub fn blob_hash(&self) -> Result<BlobHash, ItemCodecError> {
        Ok(BlobHash::of(&self.to_blob()?))
    }
}

/// A 5+2 spellbook paired with optional crafted-item visuals (`items-spec.md` §2).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SpellbookDoc {
    pub book: Spellbook,
    pub looks: Option<ItemLooks>,
}

impl SpellbookDoc {
    /// Wraps a spellbook with default unpainted item templates (`looks: None`).
    pub fn unpainted(book: Spellbook) -> Self {
        Self { book, looks: None }
    }

    /// Wraps a spellbook with explicit [`ItemLooks`].
    pub fn with_looks(book: Spellbook, looks: ItemLooks) -> Self {
        Self {
            book,
            looks: Some(looks),
        }
    }

    /// Returns `true` when this document requires Format 3 (non-default template kind or custom
    /// paint on at least one slot).
    pub fn has_custom_looks(&self) -> bool {
        self.looks.as_ref().is_some_and(|l| !l.is_default())
    }

    /// Returns the effective [`ItemLooks`] (default templates when `looks` is `None`).
    pub fn effective_looks(&self) -> ItemLooks {
        self.looks
            .clone()
            .unwrap_or_else(ItemLooks::default_templates)
    }

    /// Exchanges two flat slots `a` and `b` (`0..=6`) completely: runes, template `kind`, and
    /// painted pixels (`items-spec.md` §3 "★ Make Legendary").
    ///
    /// Returns `false` if either slot index is out of range.
    pub fn swap_slots(&mut self, a: u8, b: u8) -> bool {
        let (ia, ib) = (usize::from(a), usize::from(b));
        if ia >= SLOTS || ib >= SLOTS {
            return false;
        }
        if ia == ib {
            return true;
        }
        let spell_a = self.book.slot(a).expect("slot in bounds").0.clone();
        let spell_b = self.book.slot(b).expect("slot in bounds").0.clone();
        *self.book.slot_mut(a).expect("slot in bounds").0 = spell_b;
        *self.book.slot_mut(b).expect("slot in bounds").0 = spell_a;
        self.book.spell_names.swap(ia, ib);

        let looks = self.looks.get_or_insert_with(ItemLooks::default_templates);
        looks.items.swap(ia, ib);
        if looks.is_default() {
            self.looks = None;
        }
        true
    }

    /// Canonical bytes (up to 4 KiB). Custom spell titles always select Format 4.
    pub fn to_bytes(&self) -> Result<Vec<u8>, ItemCodecError> {
        encode_spellbook_doc(self)
    }

    /// Strict decode from Format 2, 3 or 4 bytes, validating both `book` and `looks`.
    pub fn from_bytes(bytes: &[u8], tables: &Tables) -> Result<Self, ItemCodecError> {
        decode_spellbook_doc(bytes, tables)
    }

    /// Canonical share code with the matching arb2, arb3 or arb4 prefix.
    pub fn to_share_code(&self) -> Result<String, ItemCodecError> {
        encode_spellbook_doc_code(self)
    }

    /// Strict decode from an arb2, arb3 or arb4 share code (refuses legacy `bs*`).
    pub fn from_share_code(code: &str, tables: &Tables) -> Result<Self, ItemCodecError> {
        decode_spellbook_doc_code(code, tables)
    }
}

/// Why an [`ItemLooks`] failed validation (`items-spec.md` §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemLooksError {
    /// Slot references a template `kind` unknown to this build (`>= 12`).
    UnknownKind { slot: u8, kind: u8 },
    /// Painted sprite failed `16×16` indexed-pixel (`0..=31`) or opacity (`>= 16`) validation.
    InvalidPixels { slot: u8, error: PixelError },
}

/// Why a spellbook document, share code, or cosmetic looks blob was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemCodecError {
    /// Wire framing, format tag, size cap, postcard decode, trailing bytes, or bad book name.
    Malformed,
    /// Retired legacy `bs*` share code (e.g. `bsb1.`); refused without conversion.
    OldCode,
    /// Spellbook decoded cleanly, but failed `validate_spellbook` rules.
    InvalidBook(Vec<SpellbookError>),
    /// `ItemLooks` decoded cleanly, but failed template-kind, pixel, or opacity validation.
    InvalidLooks(ItemLooksError),
}

impl ItemCodecError {
    /// The UI error id (`artificer-spec.md` §4, §7).
    pub const fn ui_id(&self) -> &'static str {
        match self {
            Self::OldCode => "err.import.old_spellbook",
            Self::Malformed | Self::InvalidBook(_) | Self::InvalidLooks(_) => {
                "err.import.invalid_spellbook"
            }
        }
    }
}

/// Result of lenient spellbook-document import (`items-spec.md` §2).
///
/// When a Format 3 spellbook is valid but its [`ItemLooks`] fails validation (for instance, an
/// unknown `kind` from a newer build or invalid pixel data), `doc.looks` is dropped to `None` and
/// the build itself is preserved with `dropped_looks` populated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellbookImportReport {
    pub doc: SpellbookDoc,
    pub dropped_looks: Option<ItemLooksError>,
}

// ------------------------------------------------------------------------------------ validation

/// Check the shared display text rules and the scalar limit for a book title.
pub fn book_name_ok(name: &str) -> bool {
    Spellbook::display_name_ok(name)
}

/// Validates a single [`ItemLook`] in flat slot `slot`.
pub fn validate_item_look(slot: u8, look: &ItemLook) -> Result<(), ItemLooksError> {
    if ItemKind::from_u8(look.kind).is_none() {
        return Err(ItemLooksError::UnknownKind {
            slot,
            kind: look.kind,
        });
    }
    if let Some(ref pixels) = look.pixels {
        validate_min_opaque(
            ITEM_WIDTH as u16,
            ITEM_HEIGHT as u16,
            pixels,
            ITEM_MIN_OPAQUE,
        )
        .map_err(|error| ItemLooksError::InvalidPixels { slot, error })?;
    }
    Ok(())
}

/// Validates all seven slots of [`ItemLooks`] (`items-spec.md` §2).
pub fn validate_item_looks(looks: &ItemLooks) -> Result<(), ItemLooksError> {
    for (slot, item) in looks.items.iter().enumerate() {
        validate_item_look(slot as u8, item)?;
    }
    Ok(())
}

/// Returns the built-in `16×16` pixel slice (`0..=24`) for `kind`.
pub fn template_pixels(kind: ItemKind) -> &'static [u8; ITEM_PIXEL_COUNT] {
    kind.template_pixels()
}

/// Returns the built-in `16×16` [`PixelGrid`] for `kind`.
pub fn template_grid(kind: ItemKind) -> PixelGrid {
    kind.template_grid()
}

// ---------------------------------------------------------------------- spellbook format 2 & 3

/// Keep unnamed books byte-for-byte compatible with the older formats.
pub fn encode_spellbook_doc(doc: &SpellbookDoc) -> Result<Vec<u8>, ItemCodecError> {
    if let Some(looks) = doc.looks.as_ref().filter(|l| !l.is_default()) {
        validate_item_looks(looks).map_err(ItemCodecError::InvalidLooks)?;
    }
    encode_stored_document(doc)
}

/// Profile storage has separately validated any future template kinds.
pub(crate) fn encode_stored_document(doc: &SpellbookDoc) -> Result<Vec<u8>, ItemCodecError> {
    let book = &doc.book;
    if !book_name_ok(&book.name) || !book.spell_names_ok() {
        return Err(ItemCodecError::Malformed);
    }
    let looks = doc.looks.as_ref().filter(|looks| !looks.is_default());
    let limit = SPELLBOOK_DOC_MAX - 1;
    let (format, body) = if book.has_spell_names() {
        (
            SPELLBOOK_FORMAT_NAMED,
            encode_postcard(&(book, looks), limit),
        )
    } else if looks.is_some() {
        (
            SPELLBOOK_FORMAT_ITEMS,
            encode_postcard(&(share::unnamed(book), looks), limit),
        )
    } else {
        (
            SPELLBOOK_FORMAT_V2,
            encode_postcard(&share::unnamed(book), limit),
        )
    };
    let body = body.map_err(|_| ItemCodecError::Malformed)?;
    let mut out = Vec::with_capacity(1 + body.len());
    out.push(format);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Validate size and all names before any artwork or recipe migration.
fn decode_spellbook_doc_raw(bytes: &[u8]) -> Result<SpellbookDoc, ItemCodecError> {
    read_stored_document(bytes, 0).map(|(doc, _)| doc)
}

/// Return whether the caller should replace the stored bytes after a legacy
/// name repair. Keep the original structural limits for both unnamed layouts.
pub(crate) fn read_stored_document(
    bytes: &[u8],
    slot: u8,
) -> Result<(SpellbookDoc, bool), ItemCodecError> {
    if bytes.is_empty() || bytes.len() > SPELLBOOK_DOC_MAX {
        return Err(ItemCodecError::Malformed);
    }
    let (&format, body) = bytes.split_first().ok_or(ItemCodecError::Malformed)?;
    let limit = SPELLBOOK_DOC_MAX - 1;
    let mut doc = match format {
        SPELLBOOK_FORMAT_V2 => {
            let old: UnnamedBook =
                decode_postcard_exact(body, limit).map_err(|_| ItemCodecError::Malformed)?;
            SpellbookDoc::unpainted(share::upgrade(old))
        }
        SPELLBOOK_FORMAT_ITEMS => {
            let (old, looks): (UnnamedBook, Option<ItemLooks>) =
                decode_postcard_exact(body, limit).map_err(|_| ItemCodecError::Malformed)?;
            SpellbookDoc {
                book: share::upgrade(old),
                looks,
            }
        }
        SPELLBOOK_FORMAT_NAMED => {
            let doc: SpellbookDoc =
                decode_postcard_exact(body, limit).map_err(|_| ItemCodecError::Malformed)?;
            if !doc.book.has_spell_names() {
                return Err(ItemCodecError::Malformed);
            }
            doc
        }
        _ => return Err(ItemCodecError::Malformed),
    };
    let repaired = format != SPELLBOOK_FORMAT_NAMED
        && !book_name_ok(&doc.book.name)
        && sim::init::repair_legacy_text(
            &mut doc.book.name,
            Spellbook::NAME_MAX,
            &format!("Codex {}", u16::from(slot) + 1),
        );
    if !book_name_ok(&doc.book.name) || !doc.book.spell_names_ok() {
        return Err(ItemCodecError::Malformed);
    }
    Ok((doc, repaired))
}

/// Strictly decodes a Format 2, 3 or 4 spellbook document and validates both `book` (via
/// `validate_spellbook`) and `looks` (valid `kind`, `16×16` pixels `0..=31`, `>= 16` opaque).
///
/// Format 2 bytes are losslessly up-converted to `SpellbookDoc { book, looks: None }`.
pub fn decode_spellbook_doc(bytes: &[u8], tables: &Tables) -> Result<SpellbookDoc, ItemCodecError> {
    let mut doc = decode_spellbook_doc_raw(bytes)?;
    crate::drop_free_splits(tables, &mut doc.book);
    validate_spellbook(tables, &doc.book).map_err(ItemCodecError::InvalidBook)?;
    if let Some(ref looks) = doc.looks {
        validate_item_looks(looks).map_err(ItemCodecError::InvalidLooks)?;
    }
    Ok(doc)
}

/// Decodes a Format 2 or Format 3 spellbook document under the `items-spec.md` §2 import rule:
/// if the spellbook is valid but `looks` fails validation (e.g. an unknown template `kind` from a
/// newer build or bad pixels), `looks` is dropped to `None`, the book is kept, and `dropped_looks`
/// records the reason.
pub fn decode_spellbook_doc_lenient(
    bytes: &[u8],
    tables: &Tables,
) -> Result<SpellbookImportReport, ItemCodecError> {
    let mut doc = decode_spellbook_doc_raw(bytes)?;
    crate::drop_free_splits(tables, &mut doc.book);
    validate_spellbook(tables, &doc.book).map_err(ItemCodecError::InvalidBook)?;
    let dropped_looks = match doc.looks.as_ref() {
        Some(looks) => match validate_item_looks(looks) {
            Ok(()) => None,
            Err(err) => {
                doc.looks = None;
                Some(err)
            }
        },
        None => None,
    };
    Ok(SpellbookImportReport { doc, dropped_looks })
}

// ----------------------------------------------------------------------------- share code helpers

/// Encodes a [`SpellbookDoc`] as a Artificers share code:
/// - `arb2.<lowercase hex>` when encoded as Format 2 (unpainted default templates).
/// - `arb3.<lowercase hex>` when encoded as Format 3 (custom templates or painted items).
pub fn encode_spellbook_doc_code(doc: &SpellbookDoc) -> Result<String, ItemCodecError> {
    let bytes = encode_spellbook_doc(doc)?;
    let prefix = match bytes.first().copied() {
        Some(SPELLBOOK_FORMAT_V2) => SPELLBOOK_CODE_PREFIX_V2,
        Some(SPELLBOOK_FORMAT_ITEMS) => SPELLBOOK_CODE_PREFIX_V3,
        Some(SPELLBOOK_FORMAT_NAMED) => SPELLBOOK_CODE_PREFIX_V4,
        _ => return Err(ItemCodecError::Malformed),
    };
    Ok(encode_hex_share_code(prefix, &bytes))
}

fn decode_spellbook_code_bytes(code: &str) -> Result<Vec<u8>, ItemCodecError> {
    if code.len() > SPELLBOOK_DOC_CODE_MAX {
        return Err(ItemCodecError::Malformed);
    }
    for (prefix, format) in [
        (SPELLBOOK_CODE_PREFIX_V2, SPELLBOOK_FORMAT_V2),
        (SPELLBOOK_CODE_PREFIX_V3, SPELLBOOK_FORMAT_ITEMS),
        (SPELLBOOK_CODE_PREFIX_V4, SPELLBOOK_FORMAT_NAMED),
    ] {
        match decode_hex_share_code(prefix, code, SPELLBOOK_DOC_MAX) {
            Ok(bytes) if bytes.first() == Some(&format) => return Ok(bytes),
            Ok(_) => return Err(ItemCodecError::Malformed),
            Err(ShareCodeError::OldCode) => return Err(ItemCodecError::OldCode),
            Err(ShareCodeError::Malformed) => {}
        }
    }
    Err(ItemCodecError::Malformed)
}

/// Strictly decodes an `arb2.` or `arb3.` share code (whitespace ignored, case-insensitive).
/// Refuses retired legacy `bs*` codes with [`ItemCodecError::OldCode`].
pub fn decode_spellbook_doc_code(
    code: &str,
    tables: &Tables,
) -> Result<SpellbookDoc, ItemCodecError> {
    let bytes = decode_spellbook_code_bytes(code)?;
    let mut doc = decode_spellbook_doc(&bytes, tables)?;
    crate::upgrade_workshop_book(tables, &mut doc.book).map_err(|_| ItemCodecError::OldCode)?;
    Ok(doc)
}

/// Leniently decodes an `arb2.` or `arb3.` share code: keeps the validated spellbook and drops
/// invalid `looks` into [`SpellbookImportReport::dropped_looks`] (`items-spec.md` §2).
/// Refuses retired legacy `bs*` codes with [`ItemCodecError::OldCode`].
pub fn decode_spellbook_doc_code_lenient(
    code: &str,
    tables: &Tables,
) -> Result<SpellbookImportReport, ItemCodecError> {
    import_spellbook_doc_code(code, tables).map(|(report, _)| report)
}

/// As above, also signal when the workshop should tell the author to
/// review converted recipes. Art belongs to the slot and stays attached.
pub fn import_spellbook_doc_code(
    code: &str,
    tables: &Tables,
) -> Result<(SpellbookImportReport, bool), ItemCodecError> {
    let bytes = decode_spellbook_code_bytes(code)?;
    let mut report = decode_spellbook_doc_lenient(&bytes, tables)?;
    let converted = crate::upgrade_workshop_book(tables, &mut report.doc.book)
        .map_err(|_| ItemCodecError::OldCode)?;
    Ok((report, converted))
}

// ------------------------------------------------------------------------- cosmetic match blob

/// Encodes [`ItemLooks`] as a bounded cosmetic match blob (`items-spec.md` §4):
/// `[LOOKS_FORMAT = 1] ++ postcard(ItemLooks)`, capped at [`LOOKS_BLOB_MAX`] (`2 KiB`).
pub fn encode_looks_blob(looks: &ItemLooks) -> Result<Vec<u8>, ItemCodecError> {
    validate_item_looks(looks).map_err(ItemCodecError::InvalidLooks)?;
    let body = encode_postcard(looks, LOOKS_BLOB_MAX - 1).map_err(|_| ItemCodecError::Malformed)?;
    let mut out = Vec::with_capacity(1 + body.len());
    out.push(LOOKS_FORMAT);
    out.extend_from_slice(&body);
    Ok(out)
}

/// Strictly decodes and validates a cosmetic match looks blob (`items-spec.md` §4).
/// Enforces `<= 2 KiB`, exact format byte (`1`), zero trailing bytes, valid kinds, and valid
/// `16×16` pixels (`0..=31`, `>= 16` opaque).
pub fn decode_looks_blob(bytes: &[u8]) -> Result<ItemLooks, ItemCodecError> {
    if bytes.is_empty() || bytes.len() > LOOKS_BLOB_MAX {
        return Err(ItemCodecError::Malformed);
    }
    let (&format, body) = bytes.split_first().ok_or(ItemCodecError::Malformed)?;
    if format != LOOKS_FORMAT {
        return Err(ItemCodecError::Malformed);
    }
    let looks: ItemLooks =
        decode_postcard_exact(body, LOOKS_BLOB_MAX - 1).map_err(|_| ItemCodecError::Malformed)?;
    validate_item_looks(&looks).map_err(ItemCodecError::InvalidLooks)?;
    Ok(looks)
}

// ------------------------------------------------------------- 12 curated 16×16 item templates
//
// Original Artificers pixel art authored directly as curated-palette index grids (0..=24,
// MIT OR Apache-2.0 with the repository; AGENTS rule 10).
//
// Palette legend (matches `crate::pixel::CURATED_PALETTE` indices 0..=24):
//   . =  0 transparent          k =  1 #090A0F obsidian ink   s =  2 #1A1E2B deep slate
//   i =  3 #2B3042 iron slate   m =  4 #52586E weathered steel h =  5 #8F95A8 silver mist
//   p =  6 #E6DEC8 parchment    w =  7 #F2F7FC starlight white b =  8 #B89352 salvaged bronze
//   g =  9 #E4C07A burnished    t = 10 #7A5C32 tarnished brnz  u = 11 #472D1C dark umber
//   l = 12 #634028 worn leather r = 13 #C93636 ember crimson   d = 14 #7A1F5C deep plum
//   a = 15 #C93898 arcane mag.  f = 16 #F06418 forge ember     y = 17 #FFD059 solar gold
//   e = 18 #84E84B verdant glow v = 19 #3B6B2E moss verdigris  c = 20 #46E0D8 runic cyan
//   z = 21 #285D8A deep azure   n = 22 #1A3B5C abyssal navy    x = 23 #BA8CE0 aether lavender
//   q = 24 #38284D twilight vio

const fn map_glyph(ch: u8) -> u8 {
    match ch {
        b'.' => 0,
        b'k' => 1,
        b's' => 2,
        b'i' => 3,
        b'm' => 4,
        b'h' => 5,
        b'p' => 6,
        b'w' => 7,
        b'b' => 8,
        b'g' => 9,
        b't' => 10,
        b'u' => 11,
        b'l' => 12,
        b'r' => 13,
        b'd' => 14,
        b'a' => 15,
        b'f' => 16,
        b'y' => 17,
        b'e' => 18,
        b'v' => 19,
        b'c' => 20,
        b'z' => 21,
        b'n' => 22,
        b'x' => 23,
        b'q' => 24,
        _ => panic!("invalid template palette glyph"),
    }
}

const fn parse_template(rows: [&[u8; ITEM_WIDTH]; ITEM_HEIGHT]) -> [u8; ITEM_PIXEL_COUNT] {
    let mut out = [0u8; ITEM_PIXEL_COUNT];
    let mut y = 0;
    while y < ITEM_HEIGHT {
        let mut x = 0;
        while x < ITEM_WIDTH {
            out[y * ITEM_WIDTH + x] = map_glyph(rows[y][x]);
            x += 1;
        }
        y += 1;
    }
    out
}

/// All 12 built-in `16×16` crafted-item templates in frozen [`ItemKind`] index order (`0..=11`).
///
/// Every pixel is in `0..=24` (transparent or [`CURATED_PALETTE`]) so templates never depend on
/// a book's custom RGB slots (`25..=31`).
pub const TEMPLATES: [[u8; ITEM_PIXEL_COUNT]; ITEM_KIND_COUNT] = [
    // 0: Signet Ring (default slot 1) — heavy bronze signet bezel with glowing runic-cyan gem
    parse_template([
        b"................",
        b".....kkkkkk.....",
        b"....kggwwggk....",
        b"...kgbccccbgk...",
        b"...kbcwcczcbk...",
        b"...kbtczzctbk...",
        b"..kkbbttttbbkk..",
        b"..kggbk..kbggk..",
        b".kgbbk....kbbgk.",
        b".kbtk......ktbk.",
        b".kbtk......ktbk.",
        b".kttk......kttk.",
        b"..kttk....kttk..",
        b"...ktttbbtttk...",
        b"....kkttttkk....",
        b"......kkkk......",
    ]),
    // 1: Amulet (default slot 2) — bronze pendant on a chain cradling an ember-crimson jewel
    parse_template([
        b"......kkkk......",
        b".....ktbbtk.....",
        b"....ktk..ktk....",
        b"...ktk....ktk...",
        b"....ktk..ktk....",
        b".....kggggk.....",
        b"....kgbttbgk....",
        b"...kgbrwwrbgk...",
        b"..kgbrrffrrbgk..",
        b"..kbtrryyrrtbk..",
        b"..kbttrrrrttbk..",
        b"...kbtrddrtbk...",
        b"....kbtddtbk....",
        b".....kbtbbk.....",
        b"......kttk......",
        b".......kk.......",
    ]),
    // 2: Gauntlet (default slot 3) — articulated steel & bronze gauntlet with runic hand-plate
    parse_template([
        b"................",
        b".....kk.kk.kk...",
        b"....khmkmhkmhk..",
        b"....kmikmikmik..",
        b"..kkkgbgbgbgbk..",
        b".khmkmhmhmhmik..",
        b".kmikmhcchmmik..",
        b"..kmimhczhmmik..",
        b"...kmmmmmmmmik..",
        b"...kmibbbbmik...",
        b"...kmiigggiik...",
        b"...kmmiiiiimk...",
        b"..kghmiiiiimhk..",
        b"..kbbmmmmmmbbk..",
        b"..kttiiiiiiitk..",
        b"...kkkkkkkkkk...",
    ]),
    // 3: Circlet (default slot 4) — winged bronze brow-crown with central cyan/gold spire
    parse_template([
        b"................",
        b".......kk.......",
        b"......kggk......",
        b".....kgywgk.....",
        b"....kgbwwbgk....",
        b"..kkkgbcybgkkk..",
        b".kggkbbccbbkggk.",
        b"kgbbggbccbggbbgk",
        b"kgbtbgbggbgbtbgk",
        b"kbtk.kggggk.ktbk",
        b"kbtk..kttk..ktbk",
        b"kttk........kttk",
        b".kttk......kttk.",
        b"..kkttkkkkttkk..",
        b"....kkkkkkkk....",
        b"................",
    ]),
    // 4: Pauldron (default slot 5) — domed layered steel/bronze shoulder guard with ember sigil
    parse_template([
        b"................",
        b"....kkkkkkk.....",
        b"..kkghhhhhgkk...",
        b".kghhmmmmmmhgk..",
        b".kghmmhmmmimbgk.",
        b"kghmmmfyfmimbbgk",
        b"kghmmmyffmmiibgk",
        b"kgbmmmmmmmiiiibk",
        b".kbbtttttttiibk.",
        b"..kkhmmmmmiiiik.",
        b"...kghmmmiiiitk.",
        b"....kbbtttttitk.",
        b".....kkhmmiiitk.",
        b".......kbbttttk.",
        b"........kkkkkk..",
        b"................",
    ]),
    // 5: Mantle (default slot 6, Legendary 1) — high-collared violet/navy cloak with aether crest
    parse_template([
        b".....kkkkkk.....",
        b"....kggggggk....",
        b"...kgqnnnnqgk...",
        b"..kgqnqqqqnqgk..",
        b"..kggbbwwbbggk..",
        b".kgbbnqqqqnbbgk.",
        b".knznnqqqqnnznk.",
        b"knzznnqxxqnnzznk",
        b"knzznnqcxqnnzznk",
        b"knznnnqqqqnnnznk",
        b"knznknqqqqnknznk",
        b"knznknqqqqnknznk",
        b"kggkknxqqxnkkggk",
        b".kk.knxxxxnk.kk.",
        b"....kggggggk....",
        b".....kkkkkk.....",
    ]),
    // 6: Talisman (default slot 7, Legendary 2) — hovering arcane diamond seal with ritual tassels
    parse_template([
        b".......kk.......",
        b"......kggk......",
        b".....kgbbgk.....",
        b"....kgbwwbgk....",
        b"...kgbaxxabgk...",
        b"..kgbaxwwxabgk..",
        b".kgbaaxwwxaabgk.",
        b"..kgbaxddxabgk..",
        b"...kgbaddabgk...",
        b"....kgbttbgk....",
        b".....kggggk.....",
        b"....ktkbbktk....",
        b"...kppkbbkppk...",
        b"...kppkggkppk...",
        b"....kk.kk.kk....",
        b"................",
    ]),
    // 7: Brooch — diagonal clasp-pin through an oval bronze & verdant-emerald medallion
    parse_template([
        b"................",
        b".kk.............",
        b"kggk............",
        b".kbtk..kkkk.....",
        b"..kbtkkggggkk...",
        b"...kggbvvbbggk..",
        b"...kgbveevbbgk..",
        b"..kgbvewwevbbgk.",
        b"..kgbveeeevbbgk.",
        b"...kgbvvvvbbgk..",
        b"...kggbbbbggtk..",
        b"....kkggggktbk..",
        b"......kkkk..ktk.",
        b".............khk",
        b"..............kk",
        b"................",
    ]),
    // 8: Bracer — diagonal leather-and-bronze forearm cuff with etched cyan rune strip
    parse_template([
        b"................",
        b"........kkkk....",
        b".......kggggk...",
        b"......kggbbggk..",
        b".....kgbllllbgk.",
        b"....kbbllcculbgk",
        b"...kggllczulllbk",
        b"..kggbllclllllbk",
        b".kgbllllulllggk.",
        b".kbtlllulllggk..",
        b".kbtllulllbbk...",
        b"..kgglllltbk....",
        b"...kggbbttk.....",
        b"....kttttk......",
        b".....kkkk.......",
        b"................",
    ]),
    // 9: Buckler — round bronze-rimmed iron parrying shield with glowing runic boss
    parse_template([
        b"................",
        b".....kkkkkk.....",
        b"...kkggggggkk...",
        b"..kgbbmmmmbbgk..",
        b".kgbmmiiiimmbgk.",
        b".kbmiimhhmiimbk.",
        b"kbbmihgccghimbbk",
        b"kbbmhgcwwcghmbbk",
        b"kbbmhgcwwcghmbbk",
        b"kbbmihgccghimbbk",
        b".ktmiimhhmiimtk.",
        b".kbtmmmiiiimtbk.",
        b"..kbtmmmmmmtbk..",
        b"...kkttttttkk...",
        b".....kkkkkk.....",
        b"................",
    ]),
    // 10: Lantern — salvaged bronze cage lantern housing a bright forge-ember flame
    parse_template([
        b".....kkkkkk.....",
        b"....kgg..ggk....",
        b".....kkggkk.....",
        b"....kggggggk....",
        b"...kggbbbbggk...",
        b"..kkttttttttkk..",
        b"...kbkfyffkbk...",
        b"...kbkywwykbk...",
        b"...kbkywwykbk...",
        b"...kbkfyyfkbk...",
        b"...kbkffffkbk...",
        b"..kkbbbbbbbbkk..",
        b"..kggbbbbbbggk..",
        b"...kttttttttk...",
        b"....kkkkkkkk....",
        b"................",
    ]),
    // 11: Mask — ancient ivory & bronze artificer visage with glowing cyan eye slits
    parse_template([
        b"................",
        b"....kkkkkkkk....",
        b"...kggppppggk...",
        b"..kgppbbgbppgk..",
        b"..kpppbbbbpppk..",
        b".kppkskppkskppk.",
        b".kppkcwppwckppk.",
        b".kppkskppkskppk.",
        b".kpmppppppppmpk.",
        b"..kpmppbbppmpk..",
        b"..kpmmppppmmtk..",
        b"...kpmmttmmpk...",
        b"....kppbbppk....",
        b".....kpttpk.....",
        b"......kkkk......",
        b"................",
    ]),
];

// Compile-time guard: `CURATED_PALETTE` covers indices 1..=24 and every template stays within it.
const _: () = {
    let mut k = 0;
    while k < ITEM_KIND_COUNT {
        let mut i = 0;
        let mut opaque = 0usize;
        while i < ITEM_PIXEL_COUNT {
            let p = TEMPLATES[k][i];
            assert!(p as usize <= CURATED_PALETTE.len());
            if p != 0 {
                opaque += 1;
            }
            i += 1;
        }
        assert!(opaque >= ITEM_MIN_OPAQUE);
        k += 1;
    }
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel::{CURATED_PALETTE_LEN, CUSTOM_SLOT_START, MAX_PIXEL_INDEX, count_opaque};
    use crate::{builtin, compile, load};
    use sim::SpellRef;

    fn load_tables_and_book() -> (Tables, Spellbook) {
        let set = load(&builtin::files()).expect("builtin files load");
        let tables = compile(&set).expect("builtin tables compile");
        let book = tables.default_spellbook.clone();
        (tables, book)
    }

    #[test]
    fn converting_a_painted_book_moves_no_icons_or_shortcuts() {
        let (tables, mut book) = load_tables_and_book();
        book.ultimates[1] = crate::starter::recipe(&tables, 6, "gas").unwrap();
        book.ultimates[1].0.push(sim::ModuleRef {
            module: tables.modules.iter().position(|m| m.id == "steam").unwrap() as u8,
            material: None,
        });
        let mut looks = ItemLooks::default_templates();
        looks.custom = sample_custom_palette();
        looks.items[6] = ItemLook::from_pixels(ItemKind::Brooch, painted_sprite(6)).unwrap();
        let doc = SpellbookDoc::with_looks(book, looks);
        let code = encode_spellbook_doc_code(&doc).unwrap();
        assert!(code.starts_with("arb3."));
        let (report, upgraded) = import_spellbook_doc_code(&code, &tables).unwrap();
        assert!(upgraded && report.dropped_looks.is_none());
        let mut expected = doc;
        expected.book.ultimates[1] =
            crate::starter::recipe(&tables, 6, "gas element:Water").unwrap();
        assert_eq!(report.doc, expected);
        assert_eq!(decode_spellbook_doc_code(&code, &tables).unwrap(), expected);
    }

    fn sample_custom_palette() -> CustomPalette {
        [
            [0x12, 0x34, 0x56],
            [0x78, 0x9A, 0xBC],
            [0xDE, 0xF0, 0x11],
            [0x22, 0x44, 0x66],
            [0x88, 0xAA, 0xCC],
            [0xEE, 0x55, 0x33],
            [0x99, 0x77, 0x00],
        ]
    }

    fn painted_sprite(seed_offset: u8) -> Vec<u8> {
        let mut px = TEMPLATES[(seed_offset as usize) % ITEM_KIND_COUNT].to_vec();
        // Sprinkle custom palette indices 25..=31 into opaque cells so all 32 values are exercised.
        let mut custom_slot = 0u8;
        for (i, cell) in px.iter_mut().enumerate() {
            if *cell != 0 && (i % 9 == usize::from(seed_offset % 7)) {
                *cell = CUSTOM_SLOT_START + (custom_slot % (CUSTOM_SLOTS as u8));
                custom_slot = custom_slot.wrapping_add(1);
            }
        }
        px
    }

    #[test]
    fn all_12_templates_are_valid_curated_and_visually_distinct() {
        assert_eq!(ItemKind::ALL.len(), ITEM_KIND_COUNT);
        assert_eq!(ItemKind::SLOT_DEFAULTS.len(), SLOTS);

        // Append-only numeric mapping and slot defaults match items-spec.md §2 verbatim.
        let expected: [(u8, ItemKind, &str, &str); ITEM_KIND_COUNT] = [
            (0, ItemKind::SignetRing, "signet_ring", "Signet Ring"),
            (1, ItemKind::Amulet, "amulet", "Amulet"),
            (2, ItemKind::Gauntlet, "gauntlet", "Gauntlet"),
            (3, ItemKind::Circlet, "circlet", "Circlet"),
            (4, ItemKind::Pauldron, "pauldron", "Pauldron"),
            (5, ItemKind::Mantle, "mantle", "Mantle"),
            (6, ItemKind::Talisman, "talisman", "Talisman"),
            (7, ItemKind::Brooch, "brooch", "Brooch"),
            (8, ItemKind::Bracer, "bracer", "Bracer"),
            (9, ItemKind::Buckler, "buckler", "Buckler"),
            (10, ItemKind::Lantern, "lantern", "Lantern"),
            (11, ItemKind::Mask, "mask", "Mask"),
        ];
        for (idx, kind, id, name) in expected {
            assert_eq!(kind.as_u8(), idx);
            assert_eq!(ItemKind::from_u8(idx), Some(kind));
            assert_eq!(kind.id(), id);
            assert_eq!(kind.display_name(), name);
        }
        for unknown in 12..=255u8 {
            assert_eq!(ItemKind::from_u8(unknown), None);
        }
        for slot in 0..7u8 {
            assert_eq!(
                ItemKind::default_for_slot(slot),
                Some(ItemKind::ALL[usize::from(slot)])
            );
        }
        assert_eq!(ItemKind::default_for_slot(7), None);

        // Validate every 16×16 template: length, curated indices 0..=24, >= 16 opaque pixels.
        let mut silhouettes: Vec<[bool; ITEM_PIXEL_COUNT]> = Vec::with_capacity(ITEM_KIND_COUNT);
        for kind in ItemKind::ALL {
            let px = template_pixels(kind);
            assert_eq!(px.len(), ITEM_PIXEL_COUNT);
            let opaque = validate_min_opaque(16, 16, px, ITEM_MIN_OPAQUE)
                .expect("template passes pixel/opacity validation");
            assert!(
                opaque >= 64,
                "{:?} should have a rich silhouette, got {opaque} opaque pixels",
                kind
            );
            assert!(
                px.iter().all(|&p| usize::from(p) <= CURATED_PALETTE_LEN),
                "{:?} uses non-curated pixel index",
                kind
            );
            let grid = template_grid(kind);
            assert_eq!(grid.w, 16);
            assert_eq!(grid.h, 16);
            assert_eq!(grid.validate_min_opaque(ITEM_MIN_OPAQUE), Ok(opaque));

            let mut mask = [false; ITEM_PIXEL_COUNT];
            for (dst, &src) in mask.iter_mut().zip(px.iter()) {
                *dst = src != 0;
            }
            silhouettes.push(mask);
        }

        // Every pair of templates has distinct silhouettes and distinct pixels.
        for i in 0..ITEM_KIND_COUNT {
            for j in (i + 1)..ITEM_KIND_COUNT {
                assert_ne!(
                    TEMPLATES[i], TEMPLATES[j],
                    "templates {i} and {j} must differ"
                );
                assert_ne!(
                    silhouettes[i], silhouettes[j],
                    "silhouettes {i} and {j} must be distinct"
                );
            }
        }
    }

    #[test]
    fn format2_lossless_upconvert_and_zero_overhead_encoding() {
        let (tables, book) = load_tables_and_book();

        // Raw Format 2 wire bytes (`[2] ++ postcard(book)`).
        let mut raw_v2 = vec![SPELLBOOK_FORMAT_V2];
        raw_v2.extend(
            postcard::to_allocvec(&(&book.name, &book.spells, &book.ultimates, book.swift))
                .unwrap(),
        );

        // Decoding Format 2 losslessly up-converts to `SpellbookDoc { book, looks: None }`.
        let decoded = decode_spellbook_doc(&raw_v2, &tables).unwrap();
        assert_eq!(decoded, SpellbookDoc::unpainted(book.clone()));
        assert!(!decoded.has_custom_looks());

        // Encoding `looks: None` writes Format 2 byte-for-byte.
        let encoded_none = encode_spellbook_doc(&decoded).unwrap();
        assert_eq!(encoded_none, raw_v2);
        assert_eq!(encoded_none[0], SPELLBOOK_FORMAT_V2);

        // Encoding `looks: Some(default_templates())` ALSO collapses to Format 2 byte-for-byte
        // (items-spec.md §2: encoder writes the lowest format that can hold the document).
        let with_default_looks = SpellbookDoc::with_looks(book.clone(), ItemLooks::default());
        assert!(!with_default_looks.has_custom_looks());
        let encoded_default = encode_spellbook_doc(&with_default_looks).unwrap();
        assert_eq!(encoded_default, raw_v2);

        // Share code for unpainted default book uses `arb2.` prefix and round-trips.
        let code_v2 = encode_spellbook_doc_code(&decoded).unwrap();
        assert!(code_v2.starts_with("arb2."), "got {code_v2}");
        assert_eq!(
            decode_spellbook_doc_code(&code_v2, &tables).unwrap(),
            decoded
        );

        // Whitespace and uppercase hex/prefix are accepted.
        let wrapped = format!("  {}\n\t{}  ", code_v2[..12].to_uppercase(), &code_v2[12..]);
        assert_eq!(
            decode_spellbook_doc_code(&wrapped, &tables).unwrap(),
            decoded
        );
    }

    #[test]
    fn format3_roundtrip_0_1_and_7_painted_items_within_size_caps() {
        let (tables, book) = load_tables_and_book();

        // Case 0: 0 painted items, but slot 0 swapped to Brooch template -> Format 3 (tiny).
        let mut looks0 = ItemLooks::default_templates();
        looks0.items[0].kind = ItemKind::Brooch.as_u8();
        let doc0 = SpellbookDoc::with_looks(book.clone(), looks0);
        assert!(doc0.has_custom_looks());
        let bytes0 = encode_spellbook_doc(&doc0).unwrap();
        assert_eq!(bytes0[0], SPELLBOOK_FORMAT_ITEMS);
        assert!(
            bytes0.len() < 300,
            "0 painted items should be tiny: {} B",
            bytes0.len()
        );
        assert_eq!(decode_spellbook_doc(&bytes0, &tables).unwrap(), doc0);
        let code0 = encode_spellbook_doc_code(&doc0).unwrap();
        assert!(code0.starts_with("arb3."));
        assert_eq!(decode_spellbook_doc_code(&code0, &tables).unwrap(), doc0);

        // Case 1: 1 painted item (slot 5 Legendary Mantle painted with custom palette colours).
        let mut looks1 = ItemLooks::default_templates();
        looks1.custom = sample_custom_palette();
        looks1.items[5] = ItemLook::from_pixels(ItemKind::Mantle, painted_sprite(5)).unwrap();
        let doc1 = SpellbookDoc::with_looks(book.clone(), looks1);
        let bytes1 = encode_spellbook_doc(&doc1).unwrap();
        assert_eq!(bytes1[0], SPELLBOOK_FORMAT_ITEMS);
        assert!(
            bytes1.len() < 600,
            "1 painted item should be compact: {} B",
            bytes1.len()
        );
        assert_eq!(decode_spellbook_doc(&bytes1, &tables).unwrap(), doc1);
        let code1 = encode_spellbook_doc_code(&doc1).unwrap();
        assert!(code1.starts_with("arb3."));
        assert_eq!(decode_spellbook_doc_code(&code1, &tables).unwrap(), doc1);

        // Case 7: all 7 items painted (5 standard + 2 Legendary) + all 7 custom RGB slots.
        let mut looks7 = ItemLooks::default_templates();
        looks7.custom = sample_custom_palette();
        let chosen_kinds = [
            ItemKind::SignetRing,
            ItemKind::Brooch,
            ItemKind::Bracer,
            ItemKind::Buckler,
            ItemKind::Lantern,
            ItemKind::Mantle,
            ItemKind::Mask,
        ];
        for (slot, &kind) in chosen_kinds.iter().enumerate() {
            looks7.items[slot] =
                ItemLook::from_pixels(kind, painted_sprite(slot as u8 + 3)).unwrap();
        }
        let doc7 = SpellbookDoc::with_looks(book.clone(), looks7.clone());
        let bytes7 = encode_spellbook_doc(&doc7).unwrap();
        assert_eq!(bytes7[0], SPELLBOOK_FORMAT_ITEMS);
        assert!(
            bytes7.len() <= SPELLBOOK_DOC_MAX,
            "7 painted items must fit 4 KiB cap, got {} B",
            bytes7.len()
        );
        // Verify realistic size (~1.9–2.1 KB well under 4 KiB).
        assert!(
            (1850..=2200).contains(&bytes7.len()),
            "expected ~1.9–2.1 KiB for 7 painted items, got {} B",
            bytes7.len()
        );
        assert_eq!(decode_spellbook_doc(&bytes7, &tables).unwrap(), doc7);
        let code7 = encode_spellbook_doc_code(&doc7).unwrap();
        assert!(code7.starts_with("arb3."));
        assert_eq!(decode_spellbook_doc_code(&code7, &tables).unwrap(), doc7);

        // Cosmetic match blob for all 7 painted items stays <= 2 KiB (exact 1842 B).
        let blob = encode_looks_blob(&looks7).unwrap();
        assert_eq!(blob[0], LOOKS_FORMAT);
        assert_eq!(blob.len(), 1842);
        assert!(blob.len() <= LOOKS_BLOB_MAX);
        assert_eq!(decode_looks_blob(&blob).unwrap(), looks7);
        assert_eq!(looks7.blob_hash().unwrap(), BlobHash::of(&blob));
    }

    #[test]
    fn swap_slots_exchanges_runes_kind_and_pixels_and_restores_format2_when_undone() {
        let (_, book) = load_tables_and_book();
        let mut doc = SpellbookDoc::unpainted(book.clone());
        assert!(doc.swap_slots(0, 5));
        assert_eq!(doc.book.spells[0], book.ultimates[0]);
        assert_eq!(doc.book.ultimates[0], book.spells[0]);
        let looks = doc.looks.as_ref().expect("swap materializes looks");
        assert_eq!(looks.items[0].kind, ItemKind::Mantle.as_u8());
        assert_eq!(looks.items[5].kind, ItemKind::SignetRing.as_u8());
        assert_eq!(
            encode_spellbook_doc(&doc).unwrap()[0],
            SPELLBOOK_FORMAT_ITEMS
        );

        // Swapping back restores default templates and collapses back to Format 2.
        assert!(doc.swap_slots(0, 5));
        assert_eq!(doc.book, book);
        assert_eq!(doc.looks, None);
        assert_eq!(encode_spellbook_doc(&doc).unwrap()[0], SPELLBOOK_FORMAT_V2);
        assert!(!doc.swap_slots(0, 7));
    }

    #[test]
    fn pixel_grid_interop_and_resolve_pixel() {
        let mut grid = template_grid(ItemKind::Lantern);
        grid.set(0, 0, CUSTOM_SLOT_START).unwrap();
        let look = ItemLook::from_pixel_grid(ItemKind::Lantern, grid.clone()).unwrap();
        assert_eq!(look.to_pixel_grid().unwrap(), grid);

        let mut looks = ItemLooks::default_templates();
        looks.custom[0] = [0xAA, 0xBB, 0xCC];
        looks.items[2] = look;
        assert_eq!(looks.resolve_pixel(2, 0, 0), Some([0xAA, 0xBB, 0xCC]));
        // Unpainted slot 0 resolves from SignetRing template.
        assert_eq!(looks.resolve_pixel(0, 0, 0), None);
        assert_eq!(
            looks.resolve_pixel(0, 5, 1),
            Some(CURATED_PALETTE[0]) // 'k' -> index 1 -> CURATED_PALETTE[0]
        );
        // Out-of-bounds returns None.
        assert_eq!(looks.resolve_pixel(7, 0, 0), None);
        assert_eq!(looks.resolve_pixel(0, 16, 0), None);
        assert_eq!(looks.resolve_pixel(0, 0, 16), None);

        // Wrong grid dimensions rejected cleanly.
        let wrong_grid = PixelGrid::blank(8, 16).unwrap();
        assert_eq!(
            ItemLook::from_pixel_grid(ItemKind::Lantern, wrong_grid),
            Err(ItemLooksError::InvalidPixels {
                slot: 0,
                error: PixelError::BadDimensions { w: 8, h: 16 },
            })
        );
    }

    #[test]
    fn rejects_invalid_kinds_pixels_opacity_dimensions_trailing_bytes_and_oversized() {
        let (tables, book) = load_tables_and_book();

        let wrap_v3 = |looks: ItemLooks| -> Vec<u8> {
            let doc = SpellbookDoc::with_looks(book.clone(), looks);
            let mut out = vec![SPELLBOOK_FORMAT_ITEMS];
            out.extend(postcard::to_allocvec(&(share::unnamed(&doc.book), &doc.looks)).unwrap());
            out
        };
        let wrap_blob = |looks: &ItemLooks| -> Vec<u8> {
            let mut out = vec![LOOKS_FORMAT];
            out.extend(postcard::to_allocvec(looks).unwrap());
            out
        };

        // 1. Unknown kind >= 12 (test 12 and 255).
        for bad_kind in [12u8, 13, 255] {
            let mut looks = ItemLooks::default_templates();
            looks.items[3].kind = bad_kind;
            let expected = ItemLooksError::UnknownKind {
                slot: 3,
                kind: bad_kind,
            };
            assert_eq!(validate_item_looks(&looks), Err(expected));
            assert_eq!(
                encode_spellbook_doc(&SpellbookDoc::with_looks(book.clone(), looks.clone())),
                Err(ItemCodecError::InvalidLooks(expected))
            );
            assert_eq!(
                encode_looks_blob(&looks),
                Err(ItemCodecError::InvalidLooks(expected))
            );
            let wire3 = wrap_v3(looks.clone());
            assert_eq!(
                decode_spellbook_doc(&wire3, &tables),
                Err(ItemCodecError::InvalidLooks(expected))
            );
            assert_eq!(
                decode_looks_blob(&wrap_blob(&looks)),
                Err(ItemCodecError::InvalidLooks(expected))
            );
            // Lenient import drops bad looks and preserves the spellbook (items-spec.md §2).
            let report = decode_spellbook_doc_lenient(&wire3, &tables).unwrap();
            assert_eq!(report.doc, SpellbookDoc::unpainted(book.clone()));
            assert_eq!(report.dropped_looks, Some(expected));
        }

        // 2. Fewer than 16 opaque pixels (0 and 15 rejected, 16 accepted).
        for opaque_n in [0usize, 15] {
            let mut px = vec![0u8; ITEM_PIXEL_COUNT];
            px[..opaque_n].fill(8);
            let mut looks = ItemLooks::default_templates();
            looks.items[1].pixels = Some(px);
            let expected = ItemLooksError::InvalidPixels {
                slot: 1,
                error: PixelError::TooTransparent {
                    opaque: opaque_n,
                    min_opaque: ITEM_MIN_OPAQUE,
                },
            };
            assert_eq!(
                decode_spellbook_doc(&wrap_v3(looks.clone()), &tables),
                Err(ItemCodecError::InvalidLooks(expected))
            );
            assert_eq!(
                decode_looks_blob(&wrap_blob(&looks)),
                Err(ItemCodecError::InvalidLooks(expected))
            );
            let report = decode_spellbook_doc_lenient(&wrap_v3(looks), &tables).unwrap();
            assert_eq!(report.doc.looks, None);
            assert_eq!(report.dropped_looks, Some(expected));
        }
        // Exactly 16 opaque pixels is valid.
        let mut min_ok = vec![0u8; ITEM_PIXEL_COUNT];
        min_ok[..16].fill(MAX_PIXEL_INDEX);
        assert_eq!(count_opaque(&min_ok), 16);
        let mut looks_ok = ItemLooks::default_templates();
        looks_ok.items[1].pixels = Some(min_ok);
        assert!(validate_item_looks(&looks_ok).is_ok());

        // 3. Invalid pixel indices 32..=255.
        for bad_px in [32u8, 33, 128, 255] {
            let mut px = TEMPLATES[0].to_vec();
            px[42] = bad_px;
            let mut looks = ItemLooks::default_templates();
            looks.items[6].pixels = Some(px);
            let expected = ItemLooksError::InvalidPixels {
                slot: 6,
                error: PixelError::InvalidIndex {
                    offset: 42,
                    value: bad_px,
                },
            };
            assert_eq!(
                decode_spellbook_doc(&wrap_v3(looks.clone()), &tables),
                Err(ItemCodecError::InvalidLooks(expected))
            );
            assert_eq!(
                decode_looks_blob(&wrap_blob(&looks)),
                Err(ItemCodecError::InvalidLooks(expected))
            );
        }

        // 4. Wrong pixel buffer lengths (0, 255, 257).
        for bad_len in [0usize, 255, 257] {
            let mut looks = ItemLooks::default_templates();
            looks.items[4].pixels = Some(vec![8; bad_len]);
            let expected = ItemLooksError::InvalidPixels {
                slot: 4,
                error: PixelError::LengthMismatch {
                    expected: ITEM_PIXEL_COUNT,
                    actual: bad_len,
                },
            };
            assert_eq!(
                decode_spellbook_doc(&wrap_v3(looks.clone()), &tables),
                Err(ItemCodecError::InvalidLooks(expected))
            );
            assert_eq!(
                decode_looks_blob(&wrap_blob(&looks)),
                Err(ItemCodecError::InvalidLooks(expected))
            );
        }

        // 5. Trailing bytes rejected on Format 2, Format 3, and Looks Blob.
        let mut v2 = encode_spellbook_doc(&SpellbookDoc::unpainted(book.clone())).unwrap();
        v2.push(0);
        assert_eq!(
            decode_spellbook_doc(&v2, &tables),
            Err(ItemCodecError::Malformed)
        );

        let mut v3 =
            encode_spellbook_doc(&SpellbookDoc::with_looks(book.clone(), looks_ok.clone()))
                .unwrap();
        v3.push(0);
        assert_eq!(
            decode_spellbook_doc(&v3, &tables),
            Err(ItemCodecError::Malformed)
        );

        let mut blob = encode_looks_blob(&looks_ok).unwrap();
        blob.push(0);
        assert_eq!(decode_looks_blob(&blob), Err(ItemCodecError::Malformed));

        // 6. Wrong format tags, empty bytes, oversized payloads / bombs.
        assert_eq!(
            decode_spellbook_doc(&[], &tables),
            Err(ItemCodecError::Malformed)
        );
        assert_eq!(
            decode_spellbook_doc(&[1, 0], &tables),
            Err(ItemCodecError::Malformed)
        );
        assert_eq!(
            decode_spellbook_doc(&[4, 0], &tables),
            Err(ItemCodecError::Malformed)
        );
        assert_eq!(
            decode_spellbook_doc(
                &vec![SPELLBOOK_FORMAT_ITEMS; SPELLBOOK_DOC_MAX + 1],
                &tables
            ),
            Err(ItemCodecError::Malformed)
        );
        assert_eq!(decode_looks_blob(&[]), Err(ItemCodecError::Malformed));
        assert_eq!(decode_looks_blob(&[2, 0]), Err(ItemCodecError::Malformed));
        assert_eq!(
            decode_looks_blob(&vec![LOOKS_FORMAT; LOOKS_BLOB_MAX + 1]),
            Err(ItemCodecError::Malformed)
        );

        // 7. Bad book name (empty, > 20 chars, control char) and invalid spellbook rules.
        for bad_name in ["", "123456789012345678901", "Ignis\nEvil", "Tab\tName"] {
            let mut b = book.clone();
            b.name = bad_name.into();
            assert_eq!(
                encode_spellbook_doc(&SpellbookDoc::unpainted(b.clone())),
                Err(ItemCodecError::Malformed)
            );
            let mut raw = vec![SPELLBOOK_FORMAT_V2];
            raw.extend(postcard::to_allocvec(&share::unnamed(&b)).unwrap());
            assert_eq!(
                decode_spellbook_doc(&raw, &tables),
                Err(ItemCodecError::Malformed)
            );
        }
        let mut invalid_book = book.clone();
        invalid_book.spells[0] = SpellRef(vec![sim::ModuleRef {
            module: u8::MAX,
            material: None,
        }]);
        let raw_bad_book = encode_spellbook_doc(&SpellbookDoc::unpainted(invalid_book)).unwrap();
        assert!(matches!(
            decode_spellbook_doc(&raw_bad_book, &tables),
            Err(ItemCodecError::InvalidBook(_))
        ));
    }

    #[test]
    fn named_spells_round_trip_across_slots_profiles_and_painted_books() {
        let (t, mut book) = load_tables_and_book();
        let plain = crate::spellbook_code(&book);
        assert!(plain.starts_with("arb2."));
        assert!(
            !crate::decode_spellbook_code(&plain, &t)
                .unwrap()
                .has_spell_names()
        );
        book.spell_names[0] = "Copper Rain".into();
        book.spell_names[6] = "🌋".repeat(20);
        let mut doc = SpellbookDoc::unpainted(book.clone());
        let code = doc.to_share_code().unwrap();
        assert!(code.starts_with("arb4.04"));
        assert_eq!(code, crate::spellbook_code(&book));
        assert_eq!(crate::decode_spellbook_code(&code, &t).unwrap(), book);
        for with_art in [false, true] {
            if with_art {
                let mut art = ItemLooks::default_templates();
                art.items[0].pixels = Some(vec![1; ITEM_PIXEL_COUNT]);
                doc.looks = Some(art);
            }
            let stored = crate::profile::encode_stored_book(&doc).unwrap();
            let code = doc.to_share_code().unwrap();
            assert_eq!(
                crate::profile::decode_stored_book(&stored, &t).unwrap(),
                doc
            );
            assert_eq!(decode_spellbook_doc_code(&code, &t).unwrap(), doc);
            assert_eq!(import_spellbook_doc_code(&code, &t).unwrap().0.doc, doc);
            assert!(decode_spellbook_doc_code(&code.replace("arb4.", "arb3."), &t).is_err());
        }
        assert!(doc.swap_slots(0, 6));
        assert_eq!(doc.book.spell_names[6], "Copper Rain");
        assert!(doc.looks.unwrap().items[6].pixels.is_some());
    }

    #[test]
    fn malformed_spell_labels_do_not_cross_import_boundaries() {
        let (t, b) = load_tables_and_book();
        for bad in [
            "\u{202e}name",
            "a\nb",
            "a\u{2066}b",
            "\0",
            "   ",
            "123456789012345678901",
        ] {
            let mut doc = SpellbookDoc::unpainted(b.clone());
            doc.book.spell_names[6] = bad.into();
            assert_eq!(doc.to_bytes(), Err(ItemCodecError::Malformed));
            let bytes = crate::spellbook_bytes(&doc.book);
            assert_eq!(
                decode_spellbook_doc(&bytes, &t),
                Err(ItemCodecError::Malformed)
            );
            assert!(crate::profile::decode_stored_book(&bytes, &t).is_err());
            assert!(crate::decode_spellbook_code(&crate::spellbook_code(&doc.book), &t).is_err());
        }
    }

    #[test]
    fn share_codes_refuse_legacy_bs_mismatched_prefix_and_garbage() {
        let (tables, book) = load_tables_and_book();
        let doc_v2 = SpellbookDoc::unpainted(book.clone());
        let bytes_v2 = encode_spellbook_doc(&doc_v2).unwrap();

        let mut looks = ItemLooks::default_templates();
        looks.items[0].kind = ItemKind::Mask.as_u8();
        let doc_v3 = SpellbookDoc::with_looks(book, looks);
        let bytes_v3 = encode_spellbook_doc(&doc_v3).unwrap();

        // Legacy bs* codes refused with OldCode.
        for old in [
            "bsb1.01020304",
            "BSB1.deadbeef",
            "bsb2.0200",
            "bss1.0011",
            "bsl1.0011",
            "bsp1-invite-abcdef",
        ] {
            assert_eq!(
                decode_spellbook_doc_code(old, &tables),
                Err(ItemCodecError::OldCode),
                "{old}"
            );
            assert_eq!(
                decode_spellbook_doc_code_lenient(old, &tables),
                Err(ItemCodecError::OldCode),
                "{old}"
            );
        }
        assert_eq!(ItemCodecError::OldCode.ui_id(), "err.import.old_spellbook");
        assert_eq!(
            ItemCodecError::Malformed.ui_id(),
            "err.import.invalid_spellbook"
        );

        // Mismatched prefix vs wire format byte must be refused.
        let v2_with_arb3 = encode_hex_share_code(SPELLBOOK_CODE_PREFIX_V3, &bytes_v2);
        let v3_with_arb2 = encode_hex_share_code(SPELLBOOK_CODE_PREFIX_V2, &bytes_v3);
        assert_eq!(
            decode_spellbook_doc_code(&v2_with_arb3, &tables),
            Err(ItemCodecError::Malformed)
        );
        assert_eq!(
            decode_spellbook_doc_code(&v3_with_arb2, &tables),
            Err(ItemCodecError::Malformed)
        );

        // Wrong rb prefixes, empty, odd hex, non-hex, oversized string.
        let huge = format!("arb3.{}", "00".repeat(SPELLBOOK_DOC_CODE_MAX));
        for bad in [
            "",
            "   ",
            "arb1.0100",
            "arb4.0400",
            "ars2.0200",
            "arl1.0100",
            "arb3.",
            "arb3.0",
            "arb3.zzzz",
            "eJwLAAAA",
            huge.as_str(),
        ] {
            assert_eq!(
                decode_spellbook_doc_code(bad, &tables),
                Err(ItemCodecError::Malformed),
                "case len={}",
                bad.len()
            );
        }
    }

    #[test]
    fn deterministic_10000_iteration_byte_mutation_fuzz_never_panics() {
        let (tables, book) = load_tables_and_book();
        let mut looks = ItemLooks::default_templates();
        looks.custom = sample_custom_palette();
        for slot in 0..SLOTS {
            looks.items[slot] = ItemLook::from_pixels(
                ItemKind::ALL[(slot + 4) % ITEM_KIND_COUNT],
                painted_sprite(slot as u8),
            )
            .unwrap();
        }
        let doc_v2 = SpellbookDoc::unpainted(book.clone());
        let doc_v3 = SpellbookDoc::with_looks(book, looks.clone());

        let seed_v2 = encode_spellbook_doc(&doc_v2).unwrap();
        let seed_v3 = encode_spellbook_doc(&doc_v3).unwrap();
        let seed_blob = encode_looks_blob(&looks).unwrap();

        // Deterministic xorshift64* PRNG (no `rand` dependency).
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next_u64 = || -> u64 {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            state.wrapping_mul(0x2545_F491_4F6C_DD1D)
        };

        let mut buf = Vec::with_capacity(4200);
        for iter in 0..10_000usize {
            buf.clear();
            let base: &[u8] = match iter % 4 {
                0 => &seed_v2,
                1 => &seed_v3,
                2 => &seed_blob,
                _ => {
                    // Pure random / adversarial varint bomb buffer.
                    let len = (next_u64() as usize) % 256;
                    let tag = match iter % 3 {
                        0 => SPELLBOOK_FORMAT_V2,
                        1 => SPELLBOOK_FORMAT_ITEMS,
                        _ => LOOKS_FORMAT,
                    };
                    buf.push(tag);
                    for _ in 0..len {
                        let r = next_u64();
                        // Bias toward 0xFF bytes to hammer postcard varint length decoding.
                        buf.push(if r & 3 == 0 { 0xFF } else { (r >> 8) as u8 });
                    }
                    &[]
                }
            };
            if !base.is_empty() {
                buf.extend_from_slice(base);
                let mutations = 1 + ((next_u64() as usize) % 6);
                for _ in 0..mutations {
                    match (next_u64() as usize) % 5 {
                        0 if !buf.is_empty() => {
                            let pos = (next_u64() as usize) % buf.len();
                            buf[pos] ^= (next_u64() as u8).max(1);
                        }
                        1 if !buf.is_empty() => {
                            let new_len = (next_u64() as usize) % buf.len();
                            buf.truncate(new_len);
                        }
                        2 if buf.len() < 4150 => {
                            let extra = 1 + ((next_u64() as usize) % 16);
                            for _ in 0..extra {
                                buf.push(next_u64() as u8);
                            }
                        }
                        3 if !buf.is_empty() => {
                            // Inject adversarial varint length prefix at a random offset.
                            let pos = (next_u64() as usize) % buf.len();
                            let end = (pos + 5).min(buf.len());
                            for b in &mut buf[pos..end] {
                                *b = 0xFF;
                            }
                        }
                        _ if buf.len() > 2 => {
                            let pos = (next_u64() as usize) % buf.len();
                            buf.remove(pos);
                        }
                        _ => {}
                    }
                }
            }

            // Exercise all decoders — must never panic, and any Ok result must re-validate!
            if let Ok(d) = decode_spellbook_doc(&buf, &tables) {
                assert!(book_name_ok(&d.book.name));
                assert!(validate_spellbook(&tables, &d.book).is_ok());
                if let Some(ref l) = d.looks {
                    assert!(validate_item_looks(l).is_ok());
                }
            }
            if let Ok(r) = decode_spellbook_doc_lenient(&buf, &tables) {
                assert!(book_name_ok(&r.doc.book.name));
                assert!(validate_spellbook(&tables, &r.doc.book).is_ok());
                if let Some(ref l) = r.doc.looks {
                    assert!(validate_item_looks(l).is_ok());
                    assert!(r.dropped_looks.is_none());
                }
            }
            if let Ok(l) = decode_looks_blob(&buf) {
                assert!(validate_item_looks(&l).is_ok());
            }
            if iter % 20 == 0 {
                let code = encode_hex_share_code(
                    if iter % 40 == 0 {
                        SPELLBOOK_CODE_PREFIX_V3
                    } else {
                        SPELLBOOK_CODE_PREFIX_V2
                    },
                    &buf,
                );
                let _ = decode_spellbook_doc_code(&code, &tables);
                let _ = decode_spellbook_doc_code_lenient(&code, &tables);
            }
        }
    }
}
