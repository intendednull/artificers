//! Share codes and the byte-level helpers UGC codecs use (`artificer-spec.md` §4 & §12,
//! `items-spec.md` §1).
//!
//! Spellbooks have one canonical byte form: `[SPELLBOOK_FORMAT] ++ postcard(Spellbook)`, shared by
//! share codes (`arb2.<lowercase hex>`), profile items, and share bundles. Decoders are bounded:
//! input length, byte length, format byte, and postcard trailing bytes are all checked, so no
//! input can allocate without limit or panic.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Serialize, de::DeserializeOwned};

use crate::{SpellbookError, Tables, validate_spellbook};
use sim::Spellbook;

/// Format byte leading canonical spellbook bytes (`artificer-spec.md` §4).
pub const SPELLBOOK_FORMAT: u8 = 2;
/// Share code prefix for format-2 spellbooks (`artificer-spec.md` §4 & §12).
pub const SPELLBOOK_PREFIX: &str = "arb2";
/// Maximum accepted spellbook byte payload (4 KiB, `items-spec.md` §2).
pub const SPELLBOOK_BYTES_MAX: usize = 4096;
/// Maximum accepted spellbook share-code text length (8 KiB, checked before hex-decoding).
pub const SPELLBOOK_CODE_MAX: usize = 8192;
/// Longest spellbook display name, in chars (1–20 chars).
pub const BOOK_NAME_MAX: usize = Spellbook::NAME_MAX;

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

/// Why a spellbook byte payload or share code was refused (`artificer-spec.md` §4 & §7).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpellbookCodeError {
    /// Legacy spellbook share code (`bsb<digits>.`); refused without conversion.
    OldFormat,
    /// Wrong prefix, bad hex, over size cap, unknown format byte, bad postcard, trailing bytes,
    /// or invalid name (not 1–20 chars).
    Malformed,
    /// Decodes, but fails spellbook validation (e.g. a slot without a shot).
    Invalid(Vec<SpellbookError>),
}

impl SpellbookCodeError {
    /// The UI error id (`artificer-spec.md` §4 & §7).
    pub const fn ui_id(&self) -> &'static str {
        match self {
            SpellbookCodeError::OldFormat => "err.import.old_spellbook",
            SpellbookCodeError::Malformed | SpellbookCodeError::Invalid(_) => {
                "err.import.invalid_spellbook"
            }
        }
    }
}

// Formats 2 and 3 predate per-slot labels. The nested tuple has the exact
// original postcard order, without an accidentally appended empty array.
pub(crate) type UnnamedBook = (
    String,
    [sim::SpellRef; sim::STANDARD_SLOTS],
    [sim::SpellRef; sim::ULTIMATE_SLOTS],
    sim::UtilityId,
);

pub(crate) fn unnamed(book: &Spellbook) -> impl Serialize + '_ {
    (&book.name, &book.spells, &book.ultimates, book.swift)
}

pub(crate) fn upgrade((name, spells, ultimates, swift): UnnamedBook) -> Spellbook {
    Spellbook {
        name,
        spells,
        ultimates,
        swift,
        spell_names: Default::default(),
    }
}

/// Produce the same unpainted bytes as the profile and full book codecs.
pub fn spellbook_bytes(book: &Spellbook) -> Vec<u8> {
    let mut bytes = Vec::new();
    if book.has_spell_names() {
        bytes.push(crate::items::SPELLBOOK_FORMAT_NAMED);
        bytes.extend_from_slice(&to_postcard(&(book, Option::<&crate::ItemLooks>::None)));
    } else {
        bytes.push(SPELLBOOK_FORMAT);
        bytes.extend_from_slice(&to_postcard(&unnamed(book)));
    }
    bytes
}

/// Decodes canonical spellbook bytes and validates against `tables`: bounded length, exact
/// postcard (no trailing bytes), name 1–20 chars, then `validate_spellbook`.
///
/// Format-byte dispatch lives in [`decode_format_body`] so future spellbook formats can accept
/// earlier formats that up-convert without loss (`items-spec.md` §1).
pub fn spellbook_from_bytes(
    bytes: &[u8],
    tables: &Tables,
) -> Result<Spellbook, SpellbookCodeError> {
    if bytes.is_empty() || bytes.len() > SPELLBOOK_BYTES_MAX {
        return Err(SpellbookCodeError::Malformed);
    }
    let (&format, body) = bytes.split_first().ok_or(SpellbookCodeError::Malformed)?;
    let book = decode_format_body(format, body).ok_or(SpellbookCodeError::Malformed)?;
    if !Spellbook::display_name_ok(&book.name) || !book.spell_names_ok() {
        return Err(SpellbookCodeError::Malformed);
    }
    validate_spellbook(tables, &book).map_err(SpellbookCodeError::Invalid)?;
    Ok(book)
}

/// The plain-book API must never silently throw away a painted document.
fn decode_format_body(format: u8, body: &[u8]) -> Option<Spellbook> {
    match format {
        SPELLBOOK_FORMAT => {
            let mut book = upgrade(from_postcard_exact(body)?);
            sim::init::repair_legacy_text(&mut book.name, Spellbook::NAME_MAX, "Codex 1");
            Some(book)
        }
        crate::items::SPELLBOOK_FORMAT_NAMED => {
            let doc = from_postcard_exact::<crate::SpellbookDoc>(body)?;
            (doc.looks.is_none() && doc.book.has_spell_names()).then_some(doc.book)
        }
        _ => None,
    }
}

/// Encodes a spellbook as a `arb2.<lowercase hex>` share code. The book is not validated here;
/// export validates first.
pub fn spellbook_code(book: &Spellbook) -> String {
    let bytes = spellbook_bytes(book);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(SPELLBOOK_PREFIX.len() + 1 + bytes.len() * 2);
    s.push_str(if book.has_spell_names() {
        crate::items::SPELLBOOK_CODE_PREFIX_V4
    } else {
        SPELLBOOK_PREFIX
    });
    s.push('.');
    for b in bytes {
        s.push(char::from(HEX[usize::from(b >> 4)]));
        s.push(char::from(HEX[usize::from(b & 0x0F)]));
    }
    s
}

/// Decodes a `arb2.<hex>` spellbook share code (whitespace ignored, hex and prefix
/// case-insensitive) into a playable workshop book. Unsupported legacy
/// recipes and `bsb<digits>.` codes return [`SpellbookCodeError::OldFormat`].
pub fn decode_spellbook_code(code: &str, tables: &Tables) -> Result<Spellbook, SpellbookCodeError> {
    if code.len() > SPELLBOOK_CODE_MAX {
        return Err(SpellbookCodeError::Malformed);
    }
    let cleaned: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let Some((prefix, hex)) = cleaned.split_once('.') else {
        return Err(SpellbookCodeError::Malformed);
    };
    if is_old_spellbook_prefix(prefix) {
        return Err(SpellbookCodeError::OldFormat);
    }
    let bytes = checked_code_bytes(prefix, hex)?;
    let mut book = spellbook_from_bytes(&bytes, tables)?;
    crate::upgrade_workshop_book(tables, &mut book).map_err(|_| SpellbookCodeError::OldFormat)?;
    Ok(book)
}

fn checked_code_bytes(prefix: &str, hex: &str) -> Result<Vec<u8>, SpellbookCodeError> {
    let format = if prefix.eq_ignore_ascii_case(SPELLBOOK_PREFIX) {
        SPELLBOOK_FORMAT
    } else if prefix.eq_ignore_ascii_case(crate::items::SPELLBOOK_CODE_PREFIX_V4) {
        crate::items::SPELLBOOK_FORMAT_NAMED
    } else {
        return Err(SpellbookCodeError::Malformed);
    };
    let bytes = decode_hex(hex).ok_or(SpellbookCodeError::Malformed)?;
    if bytes.first() != Some(&format) {
        return Err(SpellbookCodeError::Malformed);
    }
    Ok(bytes)
}

/// Structural decoder for editor previews. The caller separately checks the
/// recipes against its catalog before accepting a draft.
pub fn parse_book_code(code: &str) -> Option<Spellbook> {
    if code.len() > SPELLBOOK_CODE_MAX {
        return None;
    }
    let trimmed: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let (prefix, hex) = trimmed.split_once('.')?;
    let bytes = checked_code_bytes(prefix, hex).ok()?;
    let (&format, body) = bytes.split_first()?;
    let book = decode_format_body(format, body)?;
    (Spellbook::display_name_ok(&book.name) && book.spell_names_ok()).then_some(book)
}

fn is_old_spellbook_prefix(prefix: &str) -> bool {
    let b = prefix.as_bytes();
    b.len() >= 4 && b[..3].eq_ignore_ascii_case(b"bsb") && b[3..].iter().all(u8::is_ascii_digit)
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    let raw = hex.as_bytes();
    if raw.is_empty() || !raw.len().is_multiple_of(2) || raw.len() / 2 > SPELLBOOK_BYTES_MAX {
        return None;
    }
    let nib = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    let mut out = Vec::with_capacity(raw.len() / 2);
    for pair in raw.chunks_exact(2) {
        out.push((nib(pair[0])? << 4) | nib(pair[1])?);
    }
    Some(out)
}
