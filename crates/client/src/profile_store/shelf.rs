//! Merges two versions of the player's list of books: its order, the ready-made books in it and the
//! equipped one.
//!
//! `file::merge` decides which books exist afterwards, and may give one of two competing versions a
//! new id. The list follows each book by the merge's report, so that a place in it and the equipped book
//! keep meaning what they meant in the tab or the file they come from.
use super::{Id, book_order};
use content::profile::{
    self as file, CodexLayout, CodexPlace, Item, ItemKind, MergeReport, Profile,
};
use std::collections::{BTreeMap, BTreeSet};

/// What makes two places the same book: the ready-made book it is or was, or else its id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Made(String),
    Own(Id),
}

fn key(place: &CodexPlace) -> Option<Key> {
    let made = place.origin.clone().map(Key::Made);
    made.or(place.item.map(Key::Own))
}

fn live(doc: &Profile) -> impl Iterator<Item = &Item> {
    doc.items
        .iter()
        .filter(|i| i.kind == ItemKind::Spellbook && !i.deleted)
}

fn deleted(doc: &Profile, id: &Id) -> bool {
    doc.items.iter().any(|i| i.id == *id && i.deleted)
}

/// The list without places of books that this profile has never had.
pub(super) fn without_missing(layout: &CodexLayout, doc: &Profile) -> CodexLayout {
    let here = |p: &CodexPlace| p.item.is_none_or(|id| live(doc).any(|i| i.id == id));
    CodexLayout {
        places: layout.places.iter().filter(|p| here(p)).cloned().collect(),
        ..layout.clone()
    }
}

/// The list with changes that wait for room: each stands behind the version it was made from, and
/// is the equipped one if the player has equipped it.
pub(super) fn with_waiting(
    mut layout: CodexLayout,
    waiting: &[(Id, Option<Id>, bool)],
) -> CodexLayout {
    for (id, from, equipped) in waiting {
        let at = from.and_then(|f| layout.places.iter().position(|p| p.item == Some(f)));
        let at = at.map_or(layout.places.len(), |i| i + 1);
        layout.places.insert(at, own(*id));
        if *equipped {
            layout.chosen = own(*id);
        }
    }
    layout
}

/// `true` if the order was written by a newer version. Then it must stay as it is.
pub(super) fn unreadable(doc: &Profile) -> bool {
    doc.field(file::FIELD_CODEX).is_some() && doc.codex_layout().is_none()
}

/// One side's list, with its places pointing at the books in the merged profile.
struct Side {
    places: Vec<CodexPlace>,
    removed: BTreeSet<String>,
    chosen: Option<CodexPlace>,
    /// The equipped book as this side stored it.
    chose: Option<Key>,
    updated: u64,
}

impl Side {
    fn read(doc: &Profile, merged: &Profile, report: &MergeReport) -> Self {
        let updated = doc.field(file::FIELD_CODEX).map_or(0, |f| f.updated);
        Self::new(
            doc.codex_layout(),
            updated,
            doc,
            &follow(doc, merged, report),
            merged,
        )
    }

    /// `now` says where each live book of `doc` is in the merged profile. Without a saved list
    /// the books stand as an older client ordered them.
    fn new(
        layout: Option<CodexLayout>,
        updated: u64,
        doc: &Profile,
        now: &BTreeMap<Id, Id>,
        merged: &Profile,
    ) -> Self {
        let layout = layout.unwrap_or_else(|| {
            let places: Vec<_> = book_order(doc, &BTreeSet::new())
                .into_iter()
                .map(own)
                .collect();
            CodexLayout {
                chosen: places.first().cloned().unwrap_or_default(),
                removed: Vec::new(),
                places,
            }
        });
        // A book that the merged profile has never had keeps its place: it may still come with
        // another part of a backup. One that was deleted does not.
        let find = |id: Id| {
            let there = now.get(&id).copied();
            there.or_else(|| (!deleted(merged, &id)).then_some(id))
        };
        let moved = |p: &CodexPlace| CodexPlace {
            item: p.item.and_then(find),
            origin: p.origin.clone(),
        };
        Self {
            places: layout
                .places
                .iter()
                .map(moved)
                .filter(|p| key(p).is_some())
                .collect(),
            removed: layout.removed.iter().cloned().collect(),
            chosen: key(&layout.chosen).map(|_| moved(&layout.chosen)),
            chose: key(&layout.chosen),
            updated,
        }
    }

    fn keys(&self) -> Vec<Key> {
        self.places.iter().filter_map(key).collect()
    }
}

fn own(id: Id) -> CodexPlace {
    CodexPlace {
        item: Some(id),
        origin: None,
    }
}

/// Where each live book of `doc` is in `merged`. Only the merge itself can say that a book has a new
/// id: another book with the same content may be somebody else's.
pub(super) fn follow(doc: &Profile, merged: &Profile, report: &MergeReport) -> BTreeMap<Id, Id> {
    let same = |a: &Item, b: &Item| a.bytes == b.bytes && a.provenance == b.provenance;
    let by_id: BTreeMap<Id, &Item> = live(merged).map(|i| (i.id, i)).collect();
    let stays = |id: Id| {
        let kept = report.collapsed.iter().find(|(gone, _)| *gone == id);
        kept.map_or(id, |(_, stays)| *stays)
    };
    live(doc)
        .filter_map(|i| {
            let here = stays(i.id);
            let mine = |id: &Id| by_id.get(id).is_some_and(|m| same(m, i));
            let copy = (report.copies.iter())
                .filter(|c| c.original_id == i.id)
                .map(|c| stays(c.copy_id))
                .find(mine);
            let id = if mine(&here) {
                here
            } else {
                copy.unwrap_or(here)
            };
            by_id.contains_key(&id).then_some((i.id, id))
        })
        .collect()
}

/// Whether the books that both lists have stand in another order.
fn reordered(a: &[Key], b: &[Key]) -> bool {
    let (sa, sb): (BTreeSet<_>, BTreeSet<_>) = (a.iter().collect(), b.iter().collect());
    let common = |list: &[Key], other: &BTreeSet<&Key>| -> Vec<Key> {
        list.iter().filter(|k| other.contains(k)).cloned().collect()
    };
    common(a, &sb) != common(b, &sa)
}

/// Builds the merged list: `first` decides the order, books of `second` go beside their
/// neighbours there, and any others go to the end.
fn weave(
    first: &[CodexPlace],
    second: &[CodexPlace],
    removed: &BTreeSet<String>,
    merged: &Profile,
) -> Vec<CodexPlace> {
    // An edited ready-made book wins over the untouched one in the other list.
    let mut edited: BTreeMap<String, Id> = BTreeMap::new();
    for p in first.iter().chain(second) {
        if let (Some(name), Some(id)) = (&p.origin, p.item) {
            edited.entry(name.clone()).or_insert(id);
        }
    }
    let settle = |p: &CodexPlace| -> Option<CodexPlace> {
        match &p.origin {
            Some(name) => {
                let item = edited.get(name).copied();
                (item.is_some() || !removed.contains(name)).then(|| CodexPlace {
                    item,
                    origin: Some(name.clone()),
                })
            }
            None => p.item.map(own),
        }
    };
    let mut out: Vec<CodexPlace> = Vec::new();
    let has = |out: &[CodexPlace], p: &CodexPlace| {
        out.iter().any(|o| {
            (p.item.is_some() && o.item == p.item) || (p.origin.is_some() && o.origin == p.origin)
        })
    };
    for p in first.iter().filter_map(settle) {
        if !has(&out, &p) {
            out.push(p);
        }
    }
    let mut other = Vec::new();
    for raw in second {
        let Some(mut p) = settle(raw) else { continue };
        // Two edited versions of one ready-made book: the second is an ordinary book.
        if raw.item.is_some() && p.item != raw.item {
            p = CodexPlace {
                item: raw.item,
                origin: None,
            };
        }
        other.push(p);
    }
    let place = |out: &[CodexPlace], p: &CodexPlace| {
        out.iter().position(|o| {
            (p.item.is_some() && o.item == p.item) || (p.item.is_none() && o.origin == p.origin)
        })
    };
    let mut after: Option<usize> = None;
    for (n, p) in other.iter().enumerate() {
        after = Some(place(&out, p).unwrap_or_else(|| {
            // Behind the book it followed there, or else before the next one that both have.
            let at = after.map(|i| i + 1);
            let next = || other[n..].iter().find_map(|q| place(&out, q));
            let at = at.or_else(next).unwrap_or(out.len());
            out.insert(at, p.clone());
            at
        }));
    }
    let mut rest = Vec::new();
    for id in book_order(merged, &BTreeSet::new()) {
        if !out.iter().any(|p| p.item == Some(id)) {
            rest.push(own(id));
        }
    }
    out.extend(rest);
    out
}

fn alive(place: &CodexPlace, places: &[CodexPlace]) -> Option<CodexPlace> {
    let by_item = places
        .iter()
        .find(|p| p.item.is_some() && p.item == place.item);
    let by_name = || {
        places
            .iter()
            .find(|p| p.origin.is_some() && p.origin == place.origin)
    };
    by_item.or_else(by_name).cloned()
}

/// The list after two tabs or devices were merged. `None` leaves the merged profile's as it is.
#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn synced(
    mine: &Profile,
    theirs: &Profile,
    base: Option<&Profile>,
    merged: &Profile,
    report: &MergeReport,
) -> Option<CodexLayout> {
    if [mine, theirs].into_iter().any(unreadable) {
        return None;
    }
    if mine.codex_layout().is_none() && theirs.codex_layout().is_none() {
        return None;
    }
    let base = base
        .filter(|b| !unreadable(b))
        .map(|b| (Side::read(b, merged, report), b.codex_layout().is_some()));
    let (m, t) = (
        Side::read(mine, merged, report),
        Side::read(theirs, merged, report),
    );
    Some(three_way(&m, &t, base.as_ref(), merged))
}

/// The list when the editor saves `mine` after it was shown `shown`, while another tab may have
/// changed the list in `doc`. Books that the editor doesn't know about keep their place.
pub(super) fn resaved(
    mine: CodexLayout,
    shown: Option<CodexLayout>,
    doc: &Profile,
    at: u64,
) -> CodexLayout {
    let here = live(doc).map(|i| (i.id, i.id)).collect();
    let known = shown.is_some();
    let m = Side::new(Some(mine), at, doc, &here, doc);
    let t = Side::new(doc.codex_layout(), 0, doc, &here, doc);
    let b = Side::new(shown, 0, doc, &here, doc);
    three_way(&m, &t, Some(&(b, known)), doc)
}

fn three_way(m: &Side, t: &Side, base: Option<&(Side, bool)>, merged: &Profile) -> CodexLayout {
    let newer = m.updated >= t.updated;
    let pick = |mine: bool, theirs: bool| match (mine, theirs) {
        (true, false) => true,
        (false, true) => false,
        _ => newer,
    };
    let (order, chose, removed) = match base {
        Some((b, known)) => (
            pick(
                reordered(&m.keys(), &b.keys()),
                reordered(&t.keys(), &b.keys()),
            ),
            // Before the list there was no choice to compare with.
            pick(!known || m.chose != b.chose, !known || t.chose != b.chose),
            m.removed
                .union(&t.removed)
                .filter(|n| {
                    let both = m.removed.contains(*n) && t.removed.contains(*n);
                    both || !b.removed.contains(*n)
                })
                .cloned()
                .collect(),
        ),
        None => (newer, newer, m.removed.union(&t.removed).cloned().collect()),
    };
    let (first, second) = if order { (m, t) } else { (t, m) };
    let places = weave(&first.places, &second.places, &removed, merged);
    let (choice, other) = if chose { (m, t) } else { (t, m) };
    let chosen = [&choice.chosen, &other.chosen]
        .into_iter()
        .flatten()
        .find_map(|c| alive(c, &places));
    finish(places, removed, chosen)
}

/// The list after a backup was merged into this profile. The player's own list stays as it is, even
/// one with only ready-made books, and new books go to its end. Only a profile with neither a list
/// nor books takes the list of the backup.
pub(super) fn imported(
    mine: &Profile,
    incoming: &Profile,
    merged: &Profile,
    report: &MergeReport,
) -> Option<CodexLayout> {
    if [mine, incoming].into_iter().any(unreadable) {
        return None;
    }
    let lists = [mine, incoming].map(|p| p.codex_layout().is_some());
    let lead = match lists {
        [false, false] => return None,
        [false, true] if live(mine).next().is_none() => incoming,
        _ => mine,
    };
    let side = Side::read(lead, merged, report);
    let places = weave(&side.places, &[], &side.removed, merged);
    let chosen = side.chosen.as_ref().and_then(|c| alive(c, &places));
    Some(finish(places, side.removed, chosen))
}

fn finish(
    places: Vec<CodexPlace>,
    removed: BTreeSet<String>,
    chosen: Option<CodexPlace>,
) -> CodexLayout {
    let there = |n: &String| places.iter().any(|p| p.origin.as_ref() == Some(n));
    let removed = removed.into_iter().filter(|n| !there(n)).collect();
    CodexLayout {
        chosen: chosen.unwrap_or_default(),
        removed,
        places,
    }
}
