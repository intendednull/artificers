//! Share codes and the byte-level helpers every UGC codec uses (tech §3.6).
//!
//! A share code is `base64url(deflate(canonical form))`, unpadded, for skins and spellbooks; a
//! level's code is `base64url(LevelBlob)` (the blob is already deflated). Decoders are bounded:
//! input length, inflated length and postcard trailing bytes are all checked, so no input can
//! make them allocate without limit or panic.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Serialize, de::DeserializeOwned};

use crate::{SpellbookError, Tables, validate_spellbook};
use sim::Spellbook;

/// Format byte leading a spellbook share code's inflated bytes.
pub const SPELLBOOK_CODE_FORMAT: u8 = 1;
/// Longest accepted spellbook share code, in characters (real ones are ~60).
pub const SPELLBOOK_CODE_MAX: usize = 512;
/// Longest spellbook display name, in chars (UA `input.forge.book_name`).
pub const BOOK_NAME_MAX: usize = 20;

/// Deflate at the fixed level every encoder uses (canonical bytes depend on it).
pub(crate) fn deflate(bytes: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(bytes, 9)
}

/// Inflate, refusing output longer than `limit`.
pub(crate) fn inflate(bytes: &[u8], limit: usize) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(bytes, limit).ok()
}

pub(crate) fn b64_encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Decode unpadded base64url, refusing codes longer than `max_chars`. Surrounding whitespace
/// (a pasted newline) is ignored.
pub(crate) fn b64_decode(code: &str, max_chars: usize) -> Option<Vec<u8>> {
    let code = code.trim();
    if code.is_empty() || code.len() > max_chars {
        return None;
    }
    URL_SAFE_NO_PAD.decode(code).ok()
}

pub(crate) fn to_postcard<T: Serialize>(value: &T) -> Vec<u8> {
    // Serialising plain data into a Vec cannot fail (no maps, no unsized sequences).
    postcard::to_allocvec(value).unwrap_or_default()
}

/// Postcard decode that also refuses trailing bytes, so one value has one encoding.
pub(crate) fn from_postcard_exact<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((v, [])) => Some(v),
        _ => None,
    }
}

/// Why a spellbook share code was refused. Both map to `err.import.invalid_spellbook`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpellbookCodeError {
    /// Not base64url, not deflate, wrong format byte, not a spellbook, or a bad name.
    Malformed,
    /// Decodes, but breaks the budget or grammar rules (tech §3.4).
    Invalid(Vec<SpellbookError>),
}

impl SpellbookCodeError {
    /// The UI error id (UA §3.5 `btn.forge.import`).
    pub const fn ui_id(&self) -> &'static str {
        "err.import.invalid_spellbook"
    }
}

/// Encodes a spellbook as a share code. The book is not validated here; export validates first.
pub fn spellbook_code(book: &Spellbook) -> String {
    let mut bytes = vec![SPELLBOOK_CODE_FORMAT];
    bytes.extend(to_postcard(book));
    b64_encode(&deflate(&bytes))
}

/// Decodes a spellbook share code and validates it against `tables`.
pub fn decode_spellbook_code(code: &str, tables: &Tables) -> Result<Spellbook, SpellbookCodeError> {
    let book = decode_spellbook_bytes(code).ok_or(SpellbookCodeError::Malformed)?;
    validate_spellbook(tables, &book).map_err(SpellbookCodeError::Invalid)?;
    Ok(book)
}

fn decode_spellbook_bytes(code: &str) -> Option<Spellbook> {
    let packed = b64_decode(code, SPELLBOOK_CODE_MAX)?;
    let bytes = inflate(&packed, 4096)?;
    let (&format, body) = bytes.split_first()?;
    if format != SPELLBOOK_CODE_FORMAT {
        return None;
    }
    let book: Spellbook = from_postcard_exact(body)?;
    let n = book.name.chars().count();
    if n == 0 || n > BOOK_NAME_MAX {
        return None;
    }
    Some(book)
}
