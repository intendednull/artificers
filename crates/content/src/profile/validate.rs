//! Untrusted entry-level validation for `.runebreak` profiles and share bundles
//! (`profiles-spec.md` §2.2, §2.3, §2.5, §3 steps 4–5, §10.1).

use sim::{Spellbook, Tables, validate_spellbook};

use crate::items::{
    SPELLBOOK_FORMAT_ITEMS, SpellbookDoc, encode_spellbook_doc, validate_item_looks,
};
use crate::level::LevelData;
use crate::share::{BOOK_NAME_MAX, SPELLBOOK_FORMAT, from_postcard_exact, to_postcard};
use crate::skin::Skin;

use super::{
    DISPLAY_NAME_MAX, FIELD_ACTIVE_TITLE, FIELD_DEFAULT_SPELLBOOK, FIELD_DISPLAY_NAME,
    FIELD_EQUIPPED_SKIN, FIELD_SYNCED_SETTINGS, FUTURE_CLOCK_SKEW_MS, FieldEntry, ITEM_NAME_MAX,
    Item, ItemKind, MAX_FIELD_BYTES, MAX_SPELLBOOK_BYTES, PROVENANCE_NAME_MAX, ProfileBody,
    Provenance, SyncedSettings,
};

/// Whether a skipped entry in [`ImportReport`] was a creation item or a profile field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntryKind {
    Item(ItemKind),
    Field(u16),
}

/// Why an individual entry was skipped during decode or bundle/file import (§3, §4, §10.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SkipReason {
    /// Entry bytes exceed the §1 per-entry byte cap.
    TooLarge,
    /// Item name or display name is empty, too long, or contains control characters.
    InvalidName,
    /// Tombstone carried non-empty bytes or non-`None` provenance.
    InvalidTombstone,
    /// Item or known field bytes failed structural decoding.
    MalformedBytes,
    /// Live item decoded structurally but failed content validation rules.
    InvalidContent,
    /// Identical item already exists in the local library (`import_bundle`, §10.1).
    Duplicate,
    /// Adding the item would exceed the §1 collection cap (`import_bundle` / file import).
    OverCap,
}

/// One entry skipped during decode or import (§3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedEntry {
    pub kind: EntryKind,
    pub name: String,
    pub reason: SkipReason,
}

/// Summary of per-entry outcomes when decoding untrusted bytes or importing a share bundle (§3,
/// §2.2, §2.5, §10.1).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    /// Number of live items kept.
    pub kept: usize,
    /// Entries dropped during decode or import.
    pub skipped: Vec<SkippedEntry>,
    /// Ids of live items whose invalid `provenance` was cleared to `None` while keeping the item
    /// (§2.2).
    pub cleared_provenance: Vec<[u8; 16]>,
    /// Ids of live Format 3 spellbook items whose invalid `looks` were dropped while keeping the
    /// book; the item's bytes were rewritten to the canonical Format 2 form (§1, `items-spec.md`
    /// §2: bad art must not cost the player the build).
    pub cleared_looks: Vec<[u8; 16]>,
    /// Ids of live items kept despite failing content rules due to a `content_hash` stamp mismatch
    /// (§2.5).
    pub needs_attention: Vec<[u8; 16]>,
}

/// Verdict of validating one live item's payload bytes against `tables`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemContentVerdict {
    /// Payload decoded and satisfied all content rules.
    Valid,
    /// Payload could not be structurally decoded (corrupt framing, bad postcard/deflate, wrong
    /// format byte, invalid name/grid).
    Malformed,
    /// Payload decoded cleanly, but violated content rules (`validate_spellbook`, `Skin::validate`,
    /// `LevelData::validate`, or a material id not present in `tables`).
    InvalidRules,
}

/// Validates a player display name or provenance credit text: 1–16 Unicode scalar values, no
/// control characters (matches `proto` seat names; §2.2, §2.3, §6.4).
pub fn valid_display_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=DISPLAY_NAME_MAX).contains(&n) && !name.chars().any(char::is_control)
}

/// Validates a live item name: 1–32 Unicode scalar values, no control characters (§2.2).
pub fn valid_item_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=ITEM_NAME_MAX).contains(&n) && !name.chars().any(char::is_control)
}

/// Validates a tombstone name: 0–32 Unicode scalar values, no control characters.
pub(crate) fn valid_tombstone_name(name: &str) -> bool {
    let n = name.chars().count();
    n <= ITEM_NAME_MAX && !name.chars().any(char::is_control)
}

/// Validates optional item provenance text (1–16 chars, no control characters; §2.2).
pub fn valid_provenance(p: &Provenance) -> bool {
    let text = match p {
        Provenance::Gallery { author, .. } => author.as_str(),
        Provenance::Player { name } => name.as_str(),
    };
    let n = text.chars().count();
    (1..=PROVENANCE_NAME_MAX).contains(&n) && !text.chars().any(char::is_control)
}

/// Encodes a [`Spellbook`] into the canonical profile item byte form:
/// `[SPELLBOOK_FORMAT] ++ postcard(Spellbook)` (`artificer-spec.md` §4, `profiles-spec.md` §1).
pub fn spellbook_item_bytes(book: &Spellbook) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 64);
    out.push(SPELLBOOK_FORMAT);
    out.extend_from_slice(&to_postcard(book));
    out
}

/// Validates one live item's payload bytes against `tables` (§3 step 5).
///
/// A spellbook item may be Format 2 or Format 3 (§1). The verdict judges the book: a Format 3
/// item whose `looks` fail validation, or are absent or default, still gets the book's verdict,
/// because [`decode`](super::decode) keeps such a book and rewrites its bytes to canonical
/// Format 2 (listing dropped looks in [`ImportReport::cleared_looks`]).
///
/// Pure and panic-free on arbitrary untrusted byte slices.
pub fn validate_item_content(kind: ItemKind, bytes: &[u8], tables: &Tables) -> ItemContentVerdict {
    if bytes.len() > kind.max_bytes() {
        return ItemContentVerdict::Malformed;
    }
    match kind {
        ItemKind::Spellbook => check_spellbook_bytes(bytes, tables).verdict,
        ItemKind::Skin => validate_skin_bytes(bytes),
        ItemKind::Map => validate_map_bytes(bytes, tables),
    }
}

/// Result of checking one spellbook item's bytes.
struct SpellbookCheck {
    verdict: ItemContentVerdict,
    /// Canonical Format 2 bytes that replace a Format 3 item's bytes when it is kept: set when
    /// its `looks` failed validation (dropped) or were absent or default (normalised, so the §4
    /// duplicate rule still matches a Format 2 copy of the same book).
    rewrite: Option<Vec<u8>>,
    /// `true` when `rewrite` drops `looks` that failed validation.
    looks_cleared: bool,
}

impl SpellbookCheck {
    const fn verdict(verdict: ItemContentVerdict) -> Self {
        Self {
            verdict,
            rewrite: None,
            looks_cleared: false,
        }
    }
}

fn book_verdict(book: &Spellbook, tables: &Tables) -> ItemContentVerdict {
    match validate_spellbook(tables, book) {
        Ok(_) => ItemContentVerdict::Valid,
        Err(_) => ItemContentVerdict::InvalidRules,
    }
}

fn book_name_valid(book: &Spellbook) -> bool {
    let name_len = book.name.chars().count();
    (1..=BOOK_NAME_MAX).contains(&name_len) && !book.name.chars().any(char::is_control)
}

fn check_spellbook_bytes(bytes: &[u8], tables: &Tables) -> SpellbookCheck {
    if bytes.len() > MAX_SPELLBOOK_BYTES {
        return SpellbookCheck::verdict(ItemContentVerdict::Malformed);
    }
    let Some((&format, body)) = bytes.split_first() else {
        return SpellbookCheck::verdict(ItemContentVerdict::Malformed);
    };
    if format == SPELLBOOK_FORMAT {
        // Format 2: `[2] ++ postcard(Spellbook)`, unchanged.
        let Some(book) = from_postcard_exact::<Spellbook>(body) else {
            return SpellbookCheck::verdict(ItemContentVerdict::Malformed);
        };
        if !book_name_valid(&book) {
            return SpellbookCheck::verdict(ItemContentVerdict::Malformed);
        }
        return SpellbookCheck::verdict(book_verdict(&book, tables));
    }
    if format != SPELLBOOK_FORMAT_ITEMS {
        return SpellbookCheck::verdict(ItemContentVerdict::Malformed);
    }
    // Format 3: `[3] ++ postcard(SpellbookDoc)` (`items-spec.md` §2). The whole document must
    // decode with no trailing bytes; a structurally broken `looks` makes the item malformed.
    let Some(doc) = from_postcard_exact::<SpellbookDoc>(body) else {
        return SpellbookCheck::verdict(ItemContentVerdict::Malformed);
    };
    if !book_name_valid(&doc.book) {
        return SpellbookCheck::verdict(ItemContentVerdict::Malformed);
    }
    let verdict = book_verdict(&doc.book, tables);
    let (needs_rewrite, looks_cleared) = match doc.looks.as_ref() {
        None => (true, false),
        Some(looks) if validate_item_looks(looks).is_err() => (true, true),
        Some(looks) => (looks.is_default(), false),
    };
    if !needs_rewrite {
        return SpellbookCheck::verdict(verdict);
    }
    // The book alone always fits the cap its document fitted; refuse rather than panic if not.
    match encode_spellbook_doc(&SpellbookDoc::unpainted(doc.book)) {
        Ok(canonical) => SpellbookCheck {
            verdict,
            rewrite: Some(canonical),
            looks_cleared,
        },
        Err(_) => SpellbookCheck::verdict(ItemContentVerdict::Malformed),
    }
}

fn validate_skin_bytes(bytes: &[u8]) -> ItemContentVerdict {
    let Ok(skin) = Skin::from_canonical(bytes) else {
        return ItemContentVerdict::Malformed;
    };
    match skin.validate() {
        Ok(()) => ItemContentVerdict::Valid,
        Err(_) => ItemContentVerdict::InvalidRules,
    }
}

fn validate_map_bytes(bytes: &[u8], tables: &Tables) -> ItemContentVerdict {
    let Ok(level) = LevelData::from_blob(bytes) else {
        return ItemContentVerdict::Malformed;
    };
    if level.cells.iter().any(|m| tables.mat(*m).is_none()) {
        return ItemContentVerdict::InvalidRules;
    }
    if level.validate(tables).ok() {
        ItemContentVerdict::Valid
    } else {
        ItemContentVerdict::InvalidRules
    }
}

pub(crate) fn validate_field(entry: &FieldEntry) -> Result<(), SkipReason> {
    if entry.bytes.len() > MAX_FIELD_BYTES {
        return Err(SkipReason::TooLarge);
    }
    match entry.key {
        FIELD_DISPLAY_NAME => {
            let Ok(s) = core::str::from_utf8(&entry.bytes) else {
                return Err(SkipReason::InvalidName);
            };
            if !valid_display_name(s) {
                return Err(SkipReason::InvalidName);
            }
            Ok(())
        }
        FIELD_SYNCED_SETTINGS => {
            if SyncedSettings::from_bytes(&entry.bytes).is_none() {
                return Err(SkipReason::MalformedBytes);
            }
            Ok(())
        }
        FIELD_ACTIVE_TITLE => {
            if entry.bytes.len() != 2 {
                return Err(SkipReason::MalformedBytes);
            }
            Ok(())
        }
        FIELD_DEFAULT_SPELLBOOK | FIELD_EQUIPPED_SKIN => {
            if entry.bytes.len() != 16 {
                return Err(SkipReason::MalformedBytes);
            }
            Ok(())
        }
        // Unknown future field keys are preserved unchanged (§2.2).
        _ => Ok(()),
    }
}

fn field_label(key: u16) -> String {
    match key {
        FIELD_DISPLAY_NAME => "display_name".into(),
        FIELD_SYNCED_SETTINGS => "synced_settings".into(),
        FIELD_ACTIVE_TITLE => "active_title".into(),
        FIELD_DEFAULT_SPELLBOOK => "default_spellbook".into(),
        FIELD_EQUIPPED_SKIN => "equipped_skin".into(),
        k => format!("field#{k}"),
    }
}

fn clamp_updated(updated: u64, now_ms: u64) -> u64 {
    if updated > now_ms.saturating_add(FUTURE_CLOCK_SKEW_MS) {
        now_ms
    } else {
        updated
    }
}

/// Runs §3 steps 4 & 5 over an already-framed, structurally-checked [`ProfileBody`], filtering
/// out invalid entries and populating [`ImportReport`].
pub(crate) fn validate_body_entries(
    body: &mut ProfileBody,
    is_bundle: bool,
    tables: &Tables,
    now_ms: u64,
) -> ImportReport {
    let mut report = ImportReport::default();

    // Validate fields (always empty in bundles after step 3).
    let mut kept_fields = Vec::with_capacity(body.fields.len());
    for mut field in core::mem::take(&mut body.fields) {
        field.updated = clamp_updated(field.updated, now_ms);
        match validate_field(&field) {
            Ok(()) => kept_fields.push(field),
            Err(reason) => report.skipped.push(SkippedEntry {
                kind: EntryKind::Field(field.key),
                name: field_label(field.key),
                reason,
            }),
        }
    }
    body.fields = kept_fields;

    // Validate items.
    let mut kept_items = Vec::with_capacity(body.items.len());
    for mut item in core::mem::take(&mut body.items) {
        item.updated = clamp_updated(item.updated, now_ms);

        if item.deleted {
            if !item.bytes.is_empty() || item.provenance.is_some() {
                report.skipped.push(SkippedEntry {
                    kind: EntryKind::Item(item.kind),
                    name: item.name,
                    reason: SkipReason::InvalidTombstone,
                });
                continue;
            }
            if !valid_tombstone_name(&item.name) {
                report.skipped.push(SkippedEntry {
                    kind: EntryKind::Item(item.kind),
                    name: sanitize_for_report(&item.name),
                    reason: SkipReason::InvalidName,
                });
                continue;
            }
            kept_items.push(item);
            continue;
        }

        // Live item checks (step 4).
        if !valid_item_name(&item.name) {
            report.skipped.push(SkippedEntry {
                kind: EntryKind::Item(item.kind),
                name: sanitize_for_report(&item.name),
                reason: SkipReason::InvalidName,
            });
            continue;
        }
        if item.bytes.len() > item.kind.max_bytes() {
            report.skipped.push(SkippedEntry {
                kind: EntryKind::Item(item.kind),
                name: item.name,
                reason: SkipReason::TooLarge,
            });
            continue;
        }
        if let Some(ref prov) = item.provenance
            && !valid_provenance(prov)
        {
            // §2.2: a bad credit string must not cost the player the creation.
            item.provenance = None;
            report.cleared_provenance.push(item.id);
        }

        // Content validation (step 5).
        let check = match item.kind {
            ItemKind::Spellbook => check_spellbook_bytes(&item.bytes, tables),
            ItemKind::Skin | ItemKind::Map => {
                SpellbookCheck::verdict(validate_item_content(item.kind, &item.bytes, tables))
            }
        };
        let SpellbookCheck {
            verdict,
            rewrite,
            looks_cleared,
        } = check;
        match verdict {
            ItemContentVerdict::Valid => {
                apply_rewrite(&mut item, rewrite, looks_cleared, &mut report);
                report.kept += 1;
                kept_items.push(item);
            }
            ItemContentVerdict::Malformed => {
                report.skipped.push(SkippedEntry {
                    kind: EntryKind::Item(item.kind),
                    name: item.name,
                    reason: SkipReason::MalformedBytes,
                });
            }
            ItemContentVerdict::InvalidRules => {
                // §2.5 & §3: keep stored profile items on a content_hash stamp mismatch and flag
                // them "needs attention". Bundles (§10.1) never keep invalid items.
                if !is_bundle && item.stamp.content_hash != tables.content_hash {
                    apply_rewrite(&mut item, rewrite, looks_cleared, &mut report);
                    report.needs_attention.push(item.id);
                    report.kept += 1;
                    kept_items.push(item);
                } else {
                    report.skipped.push(SkippedEntry {
                        kind: EntryKind::Item(item.kind),
                        name: item.name,
                        reason: SkipReason::InvalidContent,
                    });
                }
            }
        }
    }
    body.items = kept_items;

    report
}

/// Stores a kept Format 3 book with bad, absent or default `looks` as canonical Format 2 (§1,
/// `items-spec.md` §2), so every copy of the item converges on the same bytes across a sync.
fn apply_rewrite(
    item: &mut Item,
    rewrite: Option<Vec<u8>>,
    looks_cleared: bool,
    report: &mut ImportReport,
) {
    if let Some(canonical) = rewrite {
        item.bytes = canonical;
        if looks_cleared {
            report.cleared_looks.push(item.id);
        }
    }
}

fn sanitize_for_report(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control())
        .take(ITEM_NAME_MAX)
        .collect()
}
