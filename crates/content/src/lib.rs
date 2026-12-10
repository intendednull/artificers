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
//! ```ignore
//! let files = content::builtin::files();
//! let set = content::load(&files).unwrap();
//! let tables = content::compile(&set).unwrap();
//! let books = content::spellbooks(&set, &tables).unwrap();
//! assert!(books.iter().all(|b| content::validate_spellbook(&tables, b).is_ok()));
//! ```

pub mod present;
mod resolve;
pub mod schema;

use schema::ContentSet;
use sim::Spellbook;

/// Content files by path relative to `content/` (`"materials.ron"`, `"spellbooks/ignis.ron"`).
pub type Files = std::collections::BTreeMap<String, String>;

/// Parses every sim-facing file (B1 body pending).
pub fn load(files: &Files) -> Result<ContentSet, Vec<ContentError>> {
    let _ = files;
    Err(Vec::new())
}

/// Parses `render.ron`, `theme.ron` and the `patches` of `audio.ron` (B1 body pending).
pub fn load_presentation(
    files: &Files,
    set: &ContentSet,
) -> Result<present::Presentation, Vec<ContentError>> {
    let _ = (files, set);
    Err(Vec::new())
}

/// Validates the authored content and compiles it to integer [`Tables`] (B1 body pending).
pub fn compile(set: &ContentSet) -> Result<Tables, Vec<ContentError>> {
    let _ = set;
    Err(Vec::new())
}

/// Compiles the pre-built spellbooks to their wire form (B1 body pending).
pub fn spellbooks(set: &ContentSet, tables: &Tables) -> Result<Vec<Spellbook>, Vec<ContentError>> {
    let _ = (set, tables);
    Err(Vec::new())
}
pub use resolve::{Blobs, LevelRule, ResolveError, resolve};
pub use sim::tables::{self, Tables};
pub use sim::{
    BOOK_MAX_PTS, MAX_TRIGGERS, SpellbookError, WAND_MAX_MODULES, WAND_MAX_PTS, WandCost,
    validate_spellbook,
};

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
    /// Two rules for the same ordered material pair after tag expansion (tech §3.2).
    /// `first` and `second` are 0-based rule indices in `reactions.ron`.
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
                "reactions.ron: rules #{first} and #{second} both cover ({a}, {b})"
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
