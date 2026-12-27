//! Data schemas, RON loading, validation, compilation to [`Tables`], and UGC codecs (tech §3).
//!
//! The RON files under `content/` are the authoring form ([`schema`]): names instead of ids,
//! decimals instead of fixed point. [`load`] parses them; [`compile`] validates them and produces
//! the integer [`Tables`] the sim runs on. Decimals are converted to fixed point here, once, never
//! inside the sim. `content_hash` is the hash of the compiled tables
//! ([`Tables::compute_content_hash`]). Presentation files ([`present`]) load separately and never
//! reach the hash.
//!
//! `Tables` itself is defined in `sim::tables` (the sim takes `Arc<Tables>` and may not depend on
//! this crate) and re-exported here.
//!
//! I/O is bytes in, bytes out: this crate never touches files, sockets or clocks. The shipped
//! files are embedded ([`builtin`]).
//!
//! ```
//! let files = content::builtin::files();
//! let set = content::load(&files).unwrap();
//! let tables = content::compile(&set).unwrap();
//! let books = content::spellbooks(&set, &tables).unwrap();
//! assert!(books.iter().all(|b| content::validate_spellbook(&tables, b).is_ok()));
//! ```

pub mod builtin;
mod compile;
pub mod elements;
pub mod items;
pub mod level;
mod pieces;
mod load;
pub mod pixel;
mod pngx;
pub mod present;
pub mod profile;
mod resolve;
pub mod schema;
pub mod share;
pub mod skin;
pub mod snapshot;
pub mod starter;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ugc_tests;
mod workshop;
pub use workshop::{WorkshopUpgradeError, drop_free_splits, upgrade_workshop_book};

pub use compile::{compile, spellbooks};
pub use items::{
    ITEM_HEIGHT, ITEM_KIND_COUNT, ITEM_MIN_OPAQUE, ITEM_WIDTH, ItemCodecError, ItemKind, ItemLook,
    ItemLooks, ItemLooksError, LOOKS_BLOB_MAX, LOOKS_FORMAT, SPELLBOOK_DOC_MAX,
    SPELLBOOK_FORMAT_ITEMS, SpellbookDoc, SpellbookImportReport, decode_looks_blob,
    decode_spellbook_doc, decode_spellbook_doc_code, decode_spellbook_doc_code_lenient,
    decode_spellbook_doc_lenient, encode_looks_blob, encode_spellbook_doc,
    encode_spellbook_doc_code, import_spellbook_doc_code, validate_item_looks,
};
pub use level::{
    LEVEL_ALIGN, LEVEL_MAX_H, LEVEL_MAX_W, LEVEL_MIN_H, LEVEL_MIN_W, LevelCodecError, LevelData,
    LevelMeta, LevelReport, LevelRule, MAP_SIZE_LARGE, MAP_SIZE_MEDIUM, MAP_SIZE_SMALL,
    MAP_TIER_MEDIUM_MAX_CELLS, MAP_TIER_SMALL_MAX_CELLS, MOBILE_SOFT_ADVISORY_THRESHOLD_CELLS,
    MapSizeError, MapSizePreset, MapSizeTier, MobileMapAdvisory, OPEN_SESSION_MAX_CELLS,
    fits_open_session, is_aligned_map_size, is_valid_map_aspect, level_palette, map_cells,
    validate_map_dimensions,
};
pub use load::{Files, PRESENTATION_FILES, SIM_FILES, SPELLBOOK_DIR, load, load_presentation};
pub use pixel::{
    CURATED_PALETTE, CURATED_PALETTE_LEN, CUSTOM_SLOT_START, CUSTOM_SLOTS, CustomPalette,
    MAX_PIXEL_INDEX, PALETTE_TOTAL, PixelError, PixelGrid, TRANSPARENT, resolve_pixel,
};
pub use resolve::{
    Blobs, LocalSeat, LocalStartError, ResolveError, local_start, resolve, resolve_open_sandbox,
};
pub use share::{
    SPELLBOOK_FORMAT, SPELLBOOK_PREFIX, SpellbookCodeError, decode_spellbook_code, spellbook_bytes,
    spellbook_code, spellbook_from_bytes,
};
pub use sim::tables::{self, Tables};
pub use sim::{
    BOOK_MAX_PTS, MAX_COOLDOWN, MAX_TRIGGERS, SLOTS, SPELL_MAX_MODULES, SPELL_MAX_PTS,
    STANDARD_SLOTS, SpellCost, SpellbookError, ULTIMATE_MAX_PTS, ULTIMATE_SLOTS, is_ultimate,
    spell_cooldown, spell_weight, validate_spellbook,
};
pub use skin::Skin;

/// A content error, reported with the file and item to fix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentError {
    /// A required file is absent from the [`Files`] map.
    MissingFile { file: String },
    /// RON did not parse: file and the parser's message (with line and column).
    Parse { file: String, message: String },
    /// A name that does not resolve (material, tag, blast, module, sfx class …).
    UnknownName {
        file: String,
        item: String,
        kind: &'static str,
        name: String,
    },
    /// Two rules for the same ordered material pair (tech §3.2).
    /// `first` and `second` are zero-based indices in the expansion.
    ReactionConflict {
        a: String,
        b: String,
        first: u16,
        second: u16,
    },
    /// Any other validation failure.
    Invalid {
        file: String,
        item: String,
        message: String,
    },
}

impl core::fmt::Display for ContentError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ContentError::MissingFile { file } => write!(f, "{file}: file missing"),
            ContentError::Parse { file, message } => write!(f, "{file}: {message}"),
            ContentError::UnknownName {
                file,
                item,
                kind,
                name,
            } => write!(f, "{file}: {item}: unknown {kind} {name:?}"),
            ContentError::ReactionConflict {
                a,
                b,
                first,
                second,
            } => write!(
                f,
                "element-families.ron: rules #{first} and #{second} both cover ({a}, {b})"
            ),
            ContentError::Invalid {
                file,
                item,
                message,
            } => write!(f, "{file}: {item}: {message}"),
        }
    }
}

/// The RON options every content file is read with.
///
/// `implicit_some` lets the files write `b_becomes: Air` and `blast: "bomb"` for `Option` fields,
/// as in the examples of tech §3.
pub fn ron_options() -> ron::Options {
    ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
}

/// Published builds from the last completed local season. Scripts and books
/// travel together. A stale code is rejected by the ordinary share decoder.
pub const LEAGUE: &str = include_str!("../../../content/league.json");

pub fn league_books(t: &Tables) -> Vec<sim::Spellbook> {
    let entries: Vec<serde_json::Value> = serde_json::from_str(LEAGUE).expect("bundled league");
    entries
        .iter()
        .filter_map(|e| decode_spellbook_code(e["code"].as_str()?, t).ok())
        .collect()
}
