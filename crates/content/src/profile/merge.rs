//! Deterministic profile merge and share-bundle import (`profiles-spec.md` §4, §10.1).
//!
//! Pure and deterministic apart from the caller-supplied `new_id` generator.

use std::collections::{BTreeMap, BTreeSet};

use crate::share::to_postcard;

use super::validate::{EntryKind, ImportReport, SkipReason, SkippedEntry};
use super::xxh3::xxh3_64;
use super::{
    FieldEntry, ITEM_NAME_MAX, Item, ItemKind, Profile, ProfileBody, Provenance, StatKind,
    stat_kind,
};

const CONFLICT_COPY_SUFFIX: &str = " (copy)";

/// What both sides agreed on at the last successful sync with a remote (`profiles-spec.md` §4).
///
/// `None` for a file import or a first sync link.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Base {
    /// Item id → [`item_content_hash`].
    pub items: BTreeMap<[u8; 16], u64>,
    /// Field key → [`field_content_hash`].
    pub fields: BTreeMap<u16, u64>,
    /// Stat id → value at last sync (used for additive `Sum` stat arithmetic).
    pub stats: BTreeMap<u16, u64>,
}

impl Base {
    /// Builds a merge [`Base`] snapshot from `profile`.
    pub fn from_profile(profile: &Profile) -> Base {
        let items = profile
            .items
            .iter()
            .map(|i| (i.id, item_content_hash(i)))
            .collect();
        let fields = profile
            .fields
            .iter()
            .map(|f| (f.key, field_content_hash(f)))
            .collect();
        let stats = profile.stats.iter().copied().collect();
        Base {
            items,
            fields,
            stats,
        }
    }
}

/// Controls field precedence and cap handling during [`merge_with_mode`] (§4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeMode {
    /// Multi-tab or cloud sync: later `updated` wins fields (recording conflicts); live items
    /// are never dropped (profile may go over quota).
    Sync,
    /// Local `.artificers` file import: local fields always win (file only fills unset fields);
    /// incoming live items that would exceed a §1 cap are skipped and reported.
    FileImport,
}

/// One conflict copy created when both sides edited the same item id (§4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictCopy {
    /// Original item id that conflicted.
    pub original_id: [u8; 16],
    /// Newly minted id for the preserved copy.
    pub copy_id: [u8; 16],
    pub kind: ItemKind,
    pub name: String,
}

/// One single-value field whose value diverged on both sides in [`MergeMode::Sync`] (§4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldConflict {
    pub key: u16,
    pub local: FieldEntry,
    pub remote: FieldEntry,
}

/// Summary returned by [`merge`] and [`merge_with_mode`] (§4).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeReport {
    /// Conflict copies preserved under new ids with `" (copy)"` suffix.
    pub copies: Vec<ConflictCopy>,
    /// Fields that diverged on both sides (populated in [`MergeMode::Sync`]).
    pub field_conflicts: Vec<FieldConflict>,
    /// Incoming items skipped because adding them would exceed a §1 cap (populated in
    /// [`MergeMode::FileImport`]).
    pub skipped_over_cap: Vec<SkippedEntry>,
    /// Equal creations that became one: `(id that is gone, id that stays)`.
    pub collapsed: Vec<([u8; 16], [u8; 16])>,
}

/// Content hash for an [`Item`]: `xxh3_64` over `(kind, name, deleted, provenance, bytes)` (§4).
///
/// Excludes `id`, `slot`, `updated`, and `stamp` so identical creations have the same content
/// hash across devices and slots.
pub fn item_content_hash(item: &Item) -> u64 {
    let encoded = to_postcard(&(
        item.kind,
        item.name.as_str(),
        item.deleted,
        &item.provenance,
        item.bytes.as_slice(),
    ));
    xxh3_64(&encoded)
}

/// Content hash for a [`FieldEntry`]: `xxh3_64` over its raw value bytes (§4).
pub fn field_content_hash(entry: &FieldEntry) -> u64 {
    xxh3_64(&entry.bytes)
}

fn same_item_content(a: &Item, b: &Item) -> bool {
    a.kind == b.kind
        && a.name == b.name
        && a.deleted == b.deleted
        && a.provenance == b.provenance
        && a.bytes == b.bytes
}

/// Formats a conflict-copy item name (`"{name} (copy)"`), clamping to [`ITEM_NAME_MAX`] (32
/// Unicode scalar values) so the copy is always valid to encode.
fn conflict_copy_name(name: &str) -> String {
    let max_prefix = ITEM_NAME_MAX - CONFLICT_COPY_SUFFIX.chars().count();
    let count = name.chars().count();
    if count <= max_prefix {
        format!("{name}{CONFLICT_COPY_SUFFIX}")
    } else {
        let prefix: String = name.chars().take(max_prefix).collect();
        let trimmed = prefix.trim_end();
        format!("{trimmed}{CONFLICT_COPY_SUFFIX}")
    }
}

/// Merges `local` and `remote` in [`MergeMode::Sync`] per `profiles-spec.md` §4.
///
/// Pure and deterministic apart from `new_id`. Never drops a live item to fit a cap.
pub fn merge(
    local: &Profile,
    remote: &Profile,
    base: Option<&Base>,
    now_ms: u64,
    new_id: &mut dyn FnMut() -> [u8; 16],
) -> (Profile, MergeReport) {
    merge_with_mode(local, remote, base, MergeMode::Sync, now_ms, new_id)
}

/// Merges `local` and `remote` with explicit [`MergeMode`] (`Sync` vs `FileImport`; §4).
pub fn merge_with_mode(
    local: &Profile,
    remote: &Profile,
    base: Option<&Base>,
    mode: MergeMode,
    now_ms: u64,
    new_id: &mut dyn FnMut() -> [u8; 16],
) -> (Profile, MergeReport) {
    let mut report = MergeReport::default();

    // 1. Index items by id.
    let local_items: BTreeMap<[u8; 16], &Item> = local.items.iter().map(|i| (i.id, i)).collect();
    let remote_items: BTreeMap<[u8; 16], &Item> = remote.items.iter().map(|i| (i.id, i)).collect();

    let mut all_ids: BTreeSet<[u8; 16]> = BTreeSet::new();
    all_ids.extend(local_items.keys().copied());
    all_ids.extend(remote_items.keys().copied());

    let mut used_ids = all_ids.clone();
    let mut mint_unique_id = |id_gen: &mut dyn FnMut() -> [u8; 16]| -> [u8; 16] {
        loop {
            let candidate = id_gen();
            if used_ids.insert(candidate) {
                return candidate;
            }
        }
    };

    // Track `(item, from_local_live)` so FileImport never drops local live items.
    let mut merged_items: Vec<(Item, bool)> = Vec::with_capacity(all_ids.len());

    for id in all_ids {
        match (
            local_items.get(&id).copied(),
            remote_items.get(&id).copied(),
        ) {
            (Some(l), None) => {
                merged_items.push((l.clone(), !l.deleted));
            }
            (None, Some(r)) => {
                merged_items.push((r.clone(), false));
            }
            (Some(l), Some(r)) => {
                if same_item_content(l, r) {
                    // Row 3: identical content -> keep one, updated = later; symmetric winner for
                    // slot/stamp.
                    let mut winner = if item_same_content_rank(l) >= item_same_content_rank(r) {
                        l.clone()
                    } else {
                        r.clone()
                    };
                    winner.updated = l.updated.max(r.updated);
                    merged_items.push((winner, !l.deleted));
                    continue;
                }

                let l_hash = item_content_hash(l);
                let r_hash = item_content_hash(r);
                let b_hash = base.and_then(|b| b.items.get(&id).copied());
                let l_changed = b_hash.is_none_or(|bh| l_hash != bh);
                let r_changed = b_hash.is_none_or(|bh| r_hash != bh);

                if l_changed && !r_changed {
                    // Row 4: only local changed since base.
                    merged_items.push((l.clone(), !l.deleted));
                } else if !l_changed && r_changed {
                    // Row 5: only remote changed since base.
                    merged_items.push((r.clone(), false));
                } else if l.deleted != r.deleted {
                    // Row 6: tombstone vs edit (both changed or no base) -> edit wins, no copy.
                    if !l.deleted {
                        merged_items.push((l.clone(), true));
                    } else {
                        merged_items.push((r.clone(), false));
                    }
                } else if l.deleted && r.deleted {
                    // Both tombstones with differing metadata -> keep symmetrically higher rank.
                    let mut winner =
                        if item_conflict_rank(l, l_hash) >= item_conflict_rank(r, r_hash) {
                            l.clone()
                        } else {
                            r.clone()
                        };
                    winner.updated = l.updated.max(r.updated);
                    winner.bytes.clear();
                    winner.provenance = None;
                    winner.slot = None;
                    merged_items.push((winner, false));
                } else {
                    // Row 7: both live, both changed (or no base) and they differ -> conflict copy.
                    // Later `updated` keeps id and slot (tie: larger content hash).
                    let local_wins = item_conflict_rank(l, l_hash) >= item_conflict_rank(r, r_hash);
                    let (winner, loser, winner_from_local, loser_from_local) = if local_wins {
                        (l, r, true, false)
                    } else {
                        (r, l, false, true)
                    };

                    let copy_id = mint_unique_id(new_id);
                    let copy_name = conflict_copy_name(&loser.name);
                    let mut copy = loser.clone();
                    copy.id = copy_id;
                    copy.slot = None;
                    copy.name = copy_name.clone();

                    report.copies.push(ConflictCopy {
                        original_id: id,
                        copy_id,
                        kind: copy.kind,
                        name: copy_name,
                    });

                    merged_items.push((winner.clone(), winner_from_local));
                    merged_items.push((copy, loser_from_local));
                }
            }
            (None, None) => {}
        }
    }

    // 2. Duplicate collapse (§4): live items of the same kind with identical bytes, name, and
    //    provenance collapse; smallest id survives and the others become tombstones.
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    struct DupKey {
        kind: ItemKind,
        name: String,
        provenance: Option<Provenance>,
        bytes: Vec<u8>,
    }

    let mut dup_groups: BTreeMap<DupKey, Vec<usize>> = BTreeMap::new();
    for (idx, (item, _)) in merged_items.iter().enumerate() {
        if !item.deleted {
            let key = DupKey {
                kind: item.kind,
                name: item.name.clone(),
                provenance: item.provenance.clone(),
                bytes: item.bytes.clone(),
            };
            dup_groups.entry(key).or_default().push(idx);
        }
    }

    // Two equal creations that one side holds together were made on purpose. Only copies that the
    // sides made apart, such as the same conflict copy on two devices, are one creation.
    let together = |a: &[u8; 16], b: &[u8; 16]| {
        [&local_items, &remote_items].into_iter().any(|side| {
            [a, b]
                .into_iter()
                .all(|id| side.get(id).is_some_and(|i| !i.deleted))
        })
    };
    let mut same: Vec<Vec<usize>> = Vec::new();
    for mut indices in dup_groups.into_values() {
        indices.sort_by_key(|&idx| merged_items[idx].0.id);
        let first = same.len();
        for idx in indices {
            let id = merged_items[idx].0.id;
            let home = same[first..]
                .iter()
                .position(|g| g.iter().all(|&o| !together(&merged_items[o].0.id, &id)));
            match home {
                Some(g) => same[first + g].push(idx),
                None => same.push(vec![idx]),
            }
        }
    }

    for indices in same {
        if indices.len() <= 1 {
            continue;
        }
        let survivor = indices[0];
        let max_updated = indices
            .iter()
            .map(|&idx| merged_items[idx].0.updated)
            .max()
            .unwrap_or(0);
        let any_from_local = indices.iter().any(|&idx| merged_items[idx].1);
        let best_slot = if merged_items[survivor].0.slot.is_some() {
            merged_items[survivor].0.slot
        } else {
            indices
                .iter()
                .filter_map(|&idx| {
                    merged_items[idx]
                        .0
                        .slot
                        .map(|s| (merged_items[idx].0.updated, merged_items[idx].0.id, s))
                })
                .max()
                .map(|(_, _, s)| s)
        };

        merged_items[survivor].0.updated = max_updated;
        merged_items[survivor].0.slot = best_slot;
        merged_items[survivor].1 = any_from_local;

        for &loser in &indices[1..] {
            report
                .collapsed
                .push((merged_items[loser].0.id, merged_items[survivor].0.id));
            let item = &mut merged_items[loser].0;
            item.deleted = true;
            item.bytes.clear();
            item.provenance = None;
            item.slot = None;
            item.updated = item.updated.max(now_ms);
            merged_items[loser].1 = false;
        }
    }

    // 3. Slot collisions (§4): if several live items of one kind claim the same slot, the latest
    //    `updated` keeps it (symmetric tie-breaker) and others become `slot: None`.
    let mut slot_groups: BTreeMap<(ItemKind, u8), Vec<usize>> = BTreeMap::new();
    for (idx, (item, _)) in merged_items.iter().enumerate() {
        if !item.deleted
            && let Some(slot) = item.slot
        {
            slot_groups.entry((item.kind, slot)).or_default().push(idx);
        }
    }
    for indices in slot_groups.into_values() {
        if indices.len() <= 1 {
            continue;
        }
        let winner = *indices
            .iter()
            .max_by_key(|&&idx| {
                let it = &merged_items[idx].0;
                (it.updated, item_content_hash(it), it.id)
            })
            .expect("non-empty slot group");
        for idx in indices {
            if idx != winner {
                merged_items[idx].0.slot = None;
            }
        }
    }

    // 4. Cap enforcement in FileImport mode (§4): local live items are never dropped; incoming
    //    live items exceeding a kind's §1 cap are skipped and reported.
    merged_items.sort_by_key(|(item, _)| item.id);
    let final_items: Vec<Item> = match mode {
        MergeMode::Sync => merged_items.into_iter().map(|(item, _)| item).collect(),
        MergeMode::FileImport => {
            let mut local_live_counts = [0usize; 3];
            for (item, from_local) in &merged_items {
                if !item.deleted && *from_local {
                    local_live_counts[item.kind as usize] += 1;
                }
            }
            let mut counts = local_live_counts;
            let mut kept = Vec::with_capacity(merged_items.len());
            // If not everything fits, creations that this profile never had come before those that
            // the player deleted here.
            let deleted_here = |item: &Item| {
                local_items
                    .get(&item.id)
                    .is_some_and(|l| l.deleted && !item.deleted)
            };
            merged_items.sort_by_key(|(item, _)| (deleted_here(item), item.id));
            for (item, from_local) in merged_items {
                if item.deleted || from_local {
                    kept.push(item);
                } else {
                    let kind_idx = item.kind as usize;
                    if counts[kind_idx] < item.kind.max_live() {
                        counts[kind_idx] += 1;
                        kept.push(item);
                    } else {
                        report.skipped_over_cap.push(SkippedEntry {
                            kind: EntryKind::Item(item.kind),
                            name: item.name,
                            reason: SkipReason::OverCap,
                        });
                        // It stays deleted.
                        if let Some(l) = local_items.get(&item.id).filter(|l| l.deleted) {
                            kept.push((*l).clone());
                        }
                    }
                }
            }
            kept.sort_by_key(|i| i.id);
            kept
        }
    };

    // 5. Merge fields (§4).
    let local_fields: BTreeMap<u16, &FieldEntry> =
        local.fields.iter().map(|f| (f.key, f)).collect();
    let remote_fields: BTreeMap<u16, &FieldEntry> =
        remote.fields.iter().map(|f| (f.key, f)).collect();
    let mut field_keys: BTreeSet<u16> = BTreeSet::new();
    field_keys.extend(local_fields.keys().copied());
    field_keys.extend(remote_fields.keys().copied());

    let mut merged_fields = Vec::with_capacity(field_keys.len());
    for key in field_keys {
        match (
            local_fields.get(&key).copied(),
            remote_fields.get(&key).copied(),
        ) {
            (Some(l), None) => merged_fields.push(l.clone()),
            (None, Some(r)) => merged_fields.push(r.clone()),
            (Some(l), Some(r)) => {
                if l.bytes == r.bytes {
                    let mut entry = l.clone();
                    entry.updated = l.updated.max(r.updated);
                    merged_fields.push(entry);
                    continue;
                }
                match mode {
                    MergeMode::FileImport => {
                        // §4: in a file import local fields always win.
                        merged_fields.push(l.clone());
                    }
                    MergeMode::Sync => {
                        let l_hash = field_content_hash(l);
                        let r_hash = field_content_hash(r);
                        let b_hash = base.and_then(|b| b.fields.get(&key).copied());
                        let l_changed = b_hash.is_none_or(|bh| l_hash != bh);
                        let r_changed = b_hash.is_none_or(|bh| r_hash != bh);

                        if l_changed && !r_changed {
                            merged_fields.push(l.clone());
                        } else if !l_changed && r_changed {
                            merged_fields.push(r.clone());
                        } else {
                            let winner = if (l.updated, l_hash, l.bytes.as_slice())
                                >= (r.updated, r_hash, r.bytes.as_slice())
                            {
                                l.clone()
                            } else {
                                r.clone()
                            };
                            report.field_conflicts.push(FieldConflict {
                                key,
                                local: l.clone(),
                                remote: r.clone(),
                            });
                            merged_fields.push(winner);
                        }
                    }
                }
            }
            (None, None) => {}
        }
    }

    // 6. Merge stats (§4): Sum stats use `base + (local - base).max(0) + (remote - base).max(0)`
    //    when a base is present, else max; Max & unknown stats always use max.
    let local_stats: BTreeMap<u16, u64> = local.stats.iter().copied().collect();
    let remote_stats: BTreeMap<u16, u64> = remote.stats.iter().copied().collect();
    let mut stat_ids: BTreeSet<u16> = BTreeSet::new();
    stat_ids.extend(local_stats.keys().copied());
    stat_ids.extend(remote_stats.keys().copied());

    let mut merged_stats = Vec::with_capacity(stat_ids.len());
    for id in stat_ids {
        let l = local_stats.get(&id).copied().unwrap_or(0);
        let r = remote_stats.get(&id).copied().unwrap_or(0);
        let merged_val = match (stat_kind(id), base) {
            (StatKind::Sum, Some(b)) => {
                let base_val = b.stats.get(&id).copied().unwrap_or(0);
                base_val
                    .saturating_add(l.saturating_sub(base_val))
                    .saturating_add(r.saturating_sub(base_val))
            }
            _ => l.max(r),
        };
        merged_stats.push((id, merged_val));
    }

    // 7. Merge feats (§4): set union, earliest `earned_ms` wins.
    let mut merged_feats_map: BTreeMap<u16, u64> = BTreeMap::new();
    for &(id, earned_ms) in local.feats.iter().chain(remote.feats.iter()) {
        merged_feats_map
            .entry(id)
            .and_modify(|cur| *cur = (*cur).min(earned_ms))
            .or_insert(earned_ms);
    }
    let merged_feats: Vec<(u16, u64)> = merged_feats_map.into_iter().collect();

    let profile_id = if local.profile_id != [0u8; 16] {
        local.profile_id
    } else {
        remote.profile_id
    };
    let stamp = local.stamp.max(remote.stamp);
    let written_ms = now_ms.max(local.written_ms).max(remote.written_ms);

    let merged = ProfileBody {
        profile_id,
        stamp,
        written_ms,
        fields: merged_fields,
        items: final_items,
        stats: merged_stats,
        feats: merged_feats,
    };

    (merged, report)
}

fn item_same_content_rank(
    item: &Item,
) -> (
    u64,
    bool,
    Option<core::cmp::Reverse<u8>>,
    super::ContentStamp,
) {
    (
        item.updated,
        item.slot.is_some(),
        item.slot.map(core::cmp::Reverse),
        item.stamp,
    )
}

fn item_conflict_rank(
    item: &Item,
    content_hash: u64,
) -> (u64, u64, ItemKind, &str, &Option<Provenance>, &[u8]) {
    (
        item.updated,
        content_hash,
        item.kind,
        item.name.as_str(),
        &item.provenance,
        item.bytes.as_slice(),
    )
}

/// Imports validated items from a `FLAG_BUNDLE` share bundle into `local` (`profiles-spec.md`
/// §10.1).
///
/// - Never touches `profile_id`, `fields` (settings / display name / selections), `stats`, or
///   `feats`.
/// - Assigns every imported item a fresh `new_id()`, `slot: None`, and `updated: now_ms`.
/// - Skips items identical to an existing live local item (kind, bytes, name, provenance) with
///   [`SkipReason::Duplicate`].
/// - Skips items that would exceed the §1 collection cap with [`SkipReason::OverCap`]; never
///   evicts local items.
pub fn import_bundle(
    local: &Profile,
    bundle: &[Item],
    now_ms: u64,
    new_id: &mut dyn FnMut() -> [u8; 16],
) -> (Profile, ImportReport) {
    let mut out = local.clone();
    let mut report = ImportReport::default();

    let mut used_ids: BTreeSet<[u8; 16]> = out.items.iter().map(|i| i.id).collect();
    let mut counts = out.item_counts();

    for incoming in bundle {
        if incoming.deleted {
            report.skipped.push(SkippedEntry {
                kind: EntryKind::Item(incoming.kind),
                name: incoming.name.clone(),
                reason: SkipReason::InvalidTombstone,
            });
            continue;
        }

        // Duplicate check (§10.1 & §4): same kind, bytes, name, and provenance.
        let is_dup = out.items.iter().any(|existing| {
            !existing.deleted
                && existing.kind == incoming.kind
                && existing.name == incoming.name
                && existing.provenance == incoming.provenance
                && existing.bytes == incoming.bytes
        });
        if is_dup {
            report.skipped.push(SkippedEntry {
                kind: EntryKind::Item(incoming.kind),
                name: incoming.name.clone(),
                reason: SkipReason::Duplicate,
            });
            continue;
        }

        // Cap check (§10.1): never evict local items.
        if counts.live_for(incoming.kind) >= incoming.kind.max_live() {
            report.skipped.push(SkippedEntry {
                kind: EntryKind::Item(incoming.kind),
                name: incoming.name.clone(),
                reason: SkipReason::OverCap,
            });
            continue;
        }

        let id = loop {
            let candidate = new_id();
            if used_ids.insert(candidate) {
                break candidate;
            }
        };

        let mut added = incoming.clone();
        added.id = id;
        added.slot = None;
        added.updated = now_ms;
        added.deleted = false;
        out.items.push(added);

        match incoming.kind {
            ItemKind::Spellbook => counts.spellbooks += 1,
            ItemKind::Skin => counts.skins += 1,
            ItemKind::Map => counts.maps += 1,
        }
        report.kept += 1;
    }

    out.items.sort_by_key(|i| i.id);
    out.written_ms = out.written_ms.max(now_ms);
    (out, report)
}
