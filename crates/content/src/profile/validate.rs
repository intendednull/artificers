//! Untrusted entry-level validation for `.artificers` profiles and share bundles
//! (`profiles-spec.md` §2.2, §2.3, §2.5, §3 steps 4–5, §10.1).

use sim::{Spellbook, Tables, validate_spellbook};

use crate::items::{
    ITEM_HEIGHT, ITEM_MIN_OPAQUE, ITEM_WIDTH, ItemCodecError, ItemLooks, ItemLooksError,
    SpellbookDoc, encode_spellbook_doc, validate_item_look,
};
use crate::level::LevelData;
use crate::pixel::validate_min_opaque;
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
    /// §2: bad art must not cost the player the build). Invalid means broken pixels in any slot,
    /// or, in a share bundle only, an unknown template `kind`; a stored profile keeps an unknown
    /// `kind` untouched.
    pub cleared_looks: Vec<[u8; 16]>,
    /// Ids of spellbooks with repaired legacy names, items kept despite a `content_hash` stamp mismatch
    /// (§2.5), and of stored Format 3 spellbooks kept byte for byte whose only looks problem is a
    /// template `kind` from a newer build (`items-spec.md` §2), which the strict
    /// `decode_spellbook_doc` refuses. Each id appears at most once.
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
    sim::init::display_text_ok(name, DISPLAY_NAME_MAX)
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
    crate::spellbook_bytes(book)
}

/// Validates one live item's payload bytes against `tables` (§3 step 5).
///
/// A spellbook item may be Format 2 or Format 3 (§1). The verdict judges the book: a Format 3
/// item whose `looks` have broken pixels or an unknown template `kind`, or are absent or default,
/// still gets the book's verdict. [`decode`](super::decode) keeps such a book. It rewrites the
/// bytes to canonical Format 2 for broken pixels (listing the item in
/// [`ImportReport::cleared_looks`]) and for absent or default looks, but a stored profile keeps
/// an unknown `kind` byte for byte (`items-spec.md` §2: a newer build made it).
///
/// A kept item with an unknown `kind` does not pass the strict [`SpellbookDoc::from_bytes`]
/// (nor keep its looks through `decode_spellbook_doc_lenient`, which drops them). Read and write
/// stored items with [`decode_stored_book`] and [`encode_stored_book`], which keep such a slot's
/// raw `kind` and pixels.
///
/// Pure and panic-free on arbitrary untrusted byte slices.
pub fn validate_item_content(kind: ItemKind, bytes: &[u8], tables: &Tables) -> ItemContentVerdict {
    if bytes.len() > kind.max_bytes() {
        return ItemContentVerdict::Malformed;
    }
    match kind {
        // The verdict judges the book only, so the looks mode does not matter here.
        ItemKind::Spellbook => check_spellbook_bytes(bytes, tables, LooksMode::Stored, 0).verdict,
        ItemKind::Skin => validate_skin_bytes(bytes),
        ItemKind::Map => validate_map_bytes(bytes, tables),
    }
}

/// Result of checking one spellbook item's bytes.
struct SpellbookCheck {
    verdict: ItemContentVerdict,
    /// Canonical replacement bytes after an art or display-name migration.
    rewrite: Option<Vec<u8>>,
    /// `true` when `rewrite` drops `looks` that failed validation.
    looks_cleared: bool,
    /// `true` for a stored item kept byte for byte whose only looks problem is an unknown
    /// template `kind` (listed in [`ImportReport::needs_attention`]).
    future_kind: bool,
    name_repaired: bool,
}

impl SpellbookCheck {
    const fn verdict(verdict: ItemContentVerdict) -> Self {
        Self {
            verdict,
            rewrite: None,
            looks_cleared: false,
            future_kind: false,
            name_repaired: false,
        }
    }
}

/// Which reader is checking a Format 3 item's `looks` (`items-spec.md` §2).
#[derive(Clone, Copy, PartialEq, Eq)]
enum LooksMode {
    /// A stored profile: an unknown template `kind` comes from a newer build and is kept as is.
    Stored,
    /// A share bundle or share code, a one-time import: an unknown `kind` drops the `looks`.
    Import,
}

/// Per-slot classification of a Format 3 item's `looks`, shared by profile validation and
/// [`decode_stored_book`] / [`encode_stored_book`] so they cannot drift.
#[derive(Clone, Copy, PartialEq, Eq)]
enum LooksClass {
    /// Every slot passes `validate_item_looks`.
    Valid,
    /// Every failing slot fails only on an unknown template `kind`; all pixels are sound.
    UnknownKindOnly,
    /// At least one slot has broken pixels (`!= 256` values, a value above 31, or fewer than 16
    /// opaque); carries the first such slot's error.
    BrokenPixels(ItemLooksError),
}

/// Classifies every slot by the rules of `validate_item_looks`, which stops at the first error.
/// A slot with an unknown `kind` still has its pixels checked, since those rules do not depend on
/// the template.
fn classify_looks(looks: &ItemLooks) -> LooksClass {
    let mut class = LooksClass::Valid;
    for (slot, look) in looks.items.iter().enumerate() {
        match validate_item_look(slot as u8, look) {
            Ok(()) => {}
            Err(err @ ItemLooksError::InvalidPixels { .. }) => {
                return LooksClass::BrokenPixels(err);
            }
            Err(ItemLooksError::UnknownKind { slot, .. }) => {
                if let Some(ref pixels) = look.pixels
                    && let Err(error) = validate_min_opaque(
                        ITEM_WIDTH as u16,
                        ITEM_HEIGHT as u16,
                        pixels,
                        ITEM_MIN_OPAQUE,
                    )
                {
                    return LooksClass::BrokenPixels(ItemLooksError::InvalidPixels { slot, error });
                }
                class = LooksClass::UnknownKindOnly;
            }
        }
    }
    class
}

fn book_verdict(book: &Spellbook, tables: &Tables) -> ItemContentVerdict {
    match validate_spellbook(tables, book) {
        Ok(_) => ItemContentVerdict::Valid,
        Err(_) => ItemContentVerdict::InvalidRules,
    }
}

/// Stored and imported books use the same bounds and exact decoder.
fn parse_spellbook_item(bytes: &[u8], slot: u8) -> Option<(SpellbookDoc, bool)> {
    if bytes.len() > MAX_SPELLBOOK_BYTES {
        return None;
    }
    crate::items::read_stored_document(bytes, slot).ok()
}

fn check_spellbook_bytes(
    bytes: &[u8],
    tables: &Tables,
    mode: LooksMode,
    slot: u8,
) -> SpellbookCheck {
    let Some((mut doc, name_repaired)) = parse_spellbook_item(bytes, slot) else {
        return SpellbookCheck::verdict(ItemContentVerdict::Malformed);
    };
    let trimmed = crate::drop_free_splits(tables, &mut doc.book);
    let mut check = SpellbookCheck::verdict(book_verdict(&doc.book, tables));
    check.name_repaired = name_repaired;
    let mut rewrite = name_repaired || trimmed;
    if let Some(looks) = doc.looks.as_ref() {
        match classify_looks(looks) {
            LooksClass::UnknownKindOnly if mode == LooksMode::Stored => {
                // Preserve all art, including template ids a newer build added.
                check.future_kind = true;
            }
            LooksClass::UnknownKindOnly | LooksClass::BrokenPixels(_) => {
                check.looks_cleared = true;
                doc.looks = None;
                rewrite = true;
            }
            LooksClass::Valid => rewrite |= looks.is_default(),
        }
    } else {
        rewrite |= bytes[0] == crate::items::SPELLBOOK_FORMAT_ITEMS;
    }
    if rewrite {
        let Ok(canonical) = crate::items::encode_stored_document(&doc) else {
            return SpellbookCheck::verdict(ItemContentVerdict::Malformed);
        };
        check.rewrite = Some(canonical);
    }
    check
}

/// Decodes a stored profile spellbook item (Format 2 or 3) for opening and drawing, keeping art
/// made by a newer build (`items-spec.md` §2).
///
/// Unlike [`SpellbookDoc::from_bytes`], a slot whose template `kind` is unknown to this build is
/// accepted and returned with its raw `kind` and pixels, so [`encode_stored_book`] can write it
/// back unchanged. Detect one with `usize::from(look.kind) >= content::ITEM_KIND_COUNT` (or
/// `content::ItemKind::from_u8(look.kind).is_none()`) and draw that slot's default template in
/// its place.
///
/// Same strict checks as [`decode`](super::decode): the 4 KiB cap, format byte 2 or 3, exact
/// postcard, the book-name rule ([`ItemCodecError::Malformed`]) and `validate_spellbook`
/// ([`ItemCodecError::InvalidBook`]). Broken pixels in any slot, the case `decode` clears, give
/// [`ItemCodecError::InvalidLooks`]. An item that went through `decode` never has them.
/// Format 2 bytes decode to `looks: None`.
pub fn decode_stored_book(bytes: &[u8], tables: &Tables) -> Result<SpellbookDoc, ItemCodecError> {
    let (mut doc, _) = parse_spellbook_item(bytes, 0).ok_or(ItemCodecError::Malformed)?;
    crate::drop_free_splits(tables, &mut doc.book);
    validate_spellbook(tables, &doc.book).map_err(ItemCodecError::InvalidBook)?;
    if let Some(ref looks) = doc.looks
        && let LooksClass::BrokenPixels(err) = classify_looks(looks)
    {
        return Err(ItemCodecError::InvalidLooks(err));
    }
    Ok(doc)
}

/// Encodes a spellbook for storage as a profile item, in the lowest format that holds it, like
/// [`encode_spellbook_doc`] (same book-name rule and 4 KiB cap), except that a slot with a
/// template `kind` unknown to this build is allowed and written back as is (`items-spec.md` §2).
/// `encode_spellbook_doc` still refuses such a slot.
///
/// Broken pixels in any slot give [`ItemCodecError::InvalidLooks`]; a bad name or an over-cap
/// document gives [`ItemCodecError::Malformed`]. Bytes from [`decode_stored_book`] re-encode to
/// the same bytes.
pub fn encode_stored_book(doc: &SpellbookDoc) -> Result<Vec<u8>, ItemCodecError> {
    let Some(ref looks) = doc.looks else {
        return encode_spellbook_doc(doc);
    };
    match classify_looks(looks) {
        LooksClass::Valid => encode_spellbook_doc(doc),
        LooksClass::BrokenPixels(err) => Err(ItemCodecError::InvalidLooks(err)),
        LooksClass::UnknownKindOnly => crate::items::encode_stored_document(doc),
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
        if field.key == FIELD_DISPLAY_NAME
            && field.bytes.len() <= DISPLAY_NAME_MAX * 4
            && let Ok(raw) = core::str::from_utf8(&field.bytes)
        {
            let mut name = raw.to_owned();
            if sim::init::repair_legacy_text(&mut name, DISPLAY_NAME_MAX, "Guest") {
                field.bytes = name.into_bytes();
            }
        }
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
        let slot = item.slot.unwrap_or(0);
        let mut repaired_title = false;
        if item.kind == ItemKind::Spellbook
            && matches!(item.bytes.first(), Some(2 | 3))
            && !sim::init::display_text_ok(&item.name, ITEM_NAME_MAX)
        {
            repaired_title = sim::init::repair_legacy_text(
                &mut item.name,
                ITEM_NAME_MAX,
                &format!("Codex {}", u16::from(slot) + 1),
            );
        }
        let check = match item.kind {
            ItemKind::Spellbook => {
                let mode = if is_bundle {
                    LooksMode::Import
                } else {
                    LooksMode::Stored
                };
                check_spellbook_bytes(&item.bytes, tables, mode, slot)
            }
            ItemKind::Skin | ItemKind::Map => {
                SpellbookCheck::verdict(validate_item_content(item.kind, &item.bytes, tables))
            }
        };
        let SpellbookCheck {
            verdict,
            rewrite,
            looks_cleared,
            future_kind,
            name_repaired,
        } = check;
        match verdict {
            ItemContentVerdict::Valid => {
                apply_rewrite(&mut item, rewrite, looks_cleared, &mut report);
                if future_kind || name_repaired || repaired_title {
                    report.needs_attention.push(item.id);
                }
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
                    // Pushed once here, whether or not the looks also hold a future `kind`.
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
