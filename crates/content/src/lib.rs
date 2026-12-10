//! Data schemas, RON loading, validation, compilation to [`Tables`], and UGC codecs (tech §3).
//!
//! The RON files under `content/` are the authoring form ([`schema`]): names instead of ids,
//! decimals instead of fixed point. [`compile`] validates them and produces the integer
//! [`Tables`] the sim runs on; decimals are converted to fixed point here, once, never inside the
//! sim. `content_hash` is the hash of the compiled tables.
//!
//! `Tables` itself is defined in `sim::tables` (the sim takes `Arc<Tables>` and may not depend on
//! this crate) and re-exported here.
//!
//! I/O is bytes in, bytes out: this crate never touches files, sockets or clocks.
//!
//! # Status (U0)
//!
//! Schema structs, the `Tables` shape and the signatures of [`compile`] and [`resolve`] are the
//! contract. [`validate_spellbook`] is real (defined in `sim` so `Sim::new` can use it too, and
//! re-exported here). The bodies of `compile`, `resolve` and the UGC codecs are track B's
//! (B1, B2).

mod resolve;
pub mod schema;

pub use resolve::{Blobs, LevelRule, ResolveError, resolve};
pub use sim::tables::{self, Tables};
pub use sim::{
    BOOK_MAX_PTS, MAX_TRIGGERS, SpellbookError, WAND_MAX_MODULES, WAND_MAX_PTS, WandCost,
    validate_spellbook,
};

use schema::ContentSet;

/// A content error, reported with enough context to fix the data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentError {
    /// RON did not parse: file label and the parser's message.
    Parse { file: String, message: String },
    /// A name that does not resolve (material, tag, blast, module …).
    UnknownName { kind: &'static str, name: String },
    /// Two rules for the same ordered reagent pair after tag expansion (tech §3.2).
    ReactionConflict { a: String, b: String },
    /// Any other validation failure.
    Invalid { what: String },
    /// U0 stub: compilation is track B1's.
    NotYetImplemented,
}

/// The RON options every content file is read with.
///
/// `implicit_some` lets the files write `b_becomes: Air` and `blast: "bomb"` for `Option` fields,
/// as in the examples of tech §3.
pub fn ron_options() -> ron::Options {
    ron::Options::default().with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
}

/// Validates the authored content and compiles it to integer [`Tables`] (tech §3).
///
/// U0 stub: always returns [`ContentError::NotYetImplemented`]. Track B1 implements it; until
/// then use [`Tables::minimal`].
pub fn compile(set: &ContentSet) -> Result<Tables, Vec<ContentError>> {
    let _ = set;
    Err(vec![ContentError::NotYetImplemented])
}
