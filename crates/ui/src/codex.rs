//! The player's list of spellbooks: the ready-made ones and their own, in one order.
//!
//! A ready-made book that nobody has changed is only a reference, so it follows a change to its
//! recipes. The first edit turns it into a stored book that remembers where it came from. Reset
//! goes back to the reference.
//!
//! The list travels between the model and the profile store as one value ([`Wire`]). Books that the
//! store could not show here are never mentioned in it, and nothing is deleted unless it is listed
//! in [`Wire::deleted`].

use content::items::{ItemLooks, decode_looks_blob};
use content::profile::MAX_SPELLBOOKS;
use serde::{Deserialize, Serialize};
use sim::{SLOTS, Spellbook};

use crate::Catalog;

/// How many saved books the list takes. The profile format holds this many, and an older client
/// refuses a profile with more of them. Untouched ready-made books are not saved and don't count.
pub const CODEX_MAX: usize = MAX_SPELLBOOKS;

/// Shown in place of the number of books when no more can be saved.
pub const FULL: &str = "You have 128 saved books, and that is all the space there is. Remove one of them to make room.";

/// The number of books, in the same words wherever it is shown. Only saved books count against the
/// limit, so ready-made ones that nobody has changed are named apart.
pub fn count_line(saved: usize, ready: usize) -> String {
    let books = |n: usize| if n == 1 { "book" } else { "books" };
    match (saved, ready) {
        (_, 0) => format!("{saved} {}", books(saved)),
        (0, _) => format!("{ready} ready-made {}", books(ready)),
        (_, 1) => format!("{saved} {}, and 1 ready-made one unchanged", books(saved)),
        _ => format!(
            "{saved} {}, and {ready} ready-made ones unchanged",
            books(saved)
        ),
    }
}

/// Names in the order that a reader expects: without regard to case, and "(2)" before "(10)".
fn name_order(name: &str) -> Vec<NamePart> {
    let mut parts: Vec<NamePart> = Vec::new();
    for c in name.trim().to_lowercase().chars() {
        match (parts.last_mut(), c.to_digit(10)) {
            (Some(NamePart::Number(n)), Some(d)) => {
                *n = n.saturating_mul(10).saturating_add(d.into());
            }
            (_, Some(d)) => parts.push(NamePart::Number(d.into())),
            (Some(NamePart::Text(t)), None) => t.push(c),
            (_, None) => parts.push(NamePart::Text(c.into())),
        }
    }
    parts
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum NamePart {
    Number(u128),
    Text(String),
}

/// What the player reads about stored books that this version cannot open, wherever books are counted.
pub fn kept_note(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 book from another version is kept, but can't be opened.".into()),
        _ => Some(format!(
            "{n} books from another version are kept, but can't be opened."
        )),
    }
}

/// One book in the list.
#[derive(Clone, Debug)]
pub struct Entry {
    /// The stored book's label for this session. `None` is a ready-made book nobody has changed.
    pub handle: Option<u32>,
    /// Name of the ready-made book this is or was.
    pub origin: Option<String>,
    pub book: Spellbook,
    pub looks: ItemLooks,
    /// Icons made by a newer version, which this one can keep but not draw: a mask of shortcuts,
    /// and the custom inks that each of them uses.
    pub newer_art: u8,
    pub newer_inks: [u8; SLOTS],
    /// Name, spells or Swift changed since the book was loaded or last saved.
    pub changed: bool,
    /// The same for its icons. On its own it leaves the stored spells as they are.
    pub painted: bool,
}

/// What identifies an entry while the list around it changes.
pub(crate) type EntryId = (Option<u32>, Option<String>);

impl Entry {
    fn ready_made(book: &Spellbook) -> Self {
        Self {
            handle: None,
            origin: Some(book.name.clone()),
            book: book.clone(),
            looks: ItemLooks::default_templates(),
            newer_art: 0,
            newer_inks: [0; SLOTS],
            changed: false,
            painted: false,
        }
    }

    pub(crate) fn id(&self) -> EntryId {
        (self.handle, self.origin.clone())
    }

    /// Equal for the player, however it is stored.
    fn same(&self, other: &Entry) -> bool {
        self.origin == other.origin && self.book == other.book && self.looks == other.looks
    }
}

/// One entry between the model and the store.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEntry {
    pub handle: Option<u32>,
    pub origin: Option<String>,
    /// `proto::encode(&Spellbook)`; empty for an untouched ready-made book.
    pub book: Vec<u8>,
    /// Cosmetic looks blob; empty for the default icons.
    pub looks: Vec<u8>,
    pub newer_art: u8,
    pub newer_inks: [u8; SLOTS],
    /// Only what changed is written to the profile.
    pub changed: bool,
    pub painted: bool,
}

/// The whole list between the model and the store (storage key [`crate::model::keys::CODEX`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wire {
    pub entries: Vec<WireEntry>,
    /// Ready-made books that the player took out of the list.
    pub removed: Vec<String>,
    /// Handles of stored books to delete.
    pub deleted: Vec<u32>,
    /// Handle or ready-made name of the equipped book.
    pub chosen: EntryId,
    /// Stored books that are not in the list but count against the ceiling.
    pub hidden: u16,
}

/// The list, saved or as a draft.
#[derive(Clone, Debug)]
pub struct Codex {
    pub entries: Vec<Entry>,
    pub removed: Vec<String>,
    hidden: usize,
    next: u32,
}

impl Codex {
    /// What a new player finds.
    pub fn fresh(cat: &Catalog) -> Self {
        let mut entries: Vec<_> = cat.presets.iter().map(Entry::ready_made).collect();
        if entries.is_empty() {
            entries.push(Entry::ready_made(&cat.tables.default_spellbook));
        }
        Self {
            entries,
            removed: Vec::new(),
            hidden: 0,
            next: 0,
        }
    }

    /// Reads the store's list and returns it with the index of the equipped book.
    pub fn load(cat: &Catalog, bytes: &[u8]) -> Option<(Self, usize)> {
        let wire: Wire = proto::decode(bytes).ok()?;
        let mut list = Self {
            entries: Vec::with_capacity(wire.entries.len()),
            removed: wire.removed,
            hidden: usize::from(wire.hidden),
            next: wire
                .entries
                .iter()
                .filter_map(|e| e.handle)
                .max()
                .map_or(0, |h| h.saturating_add(1)),
        };
        for mut e in wire.entries {
            // One place for each ready-made book, whatever a damaged or edited profile says.
            let seen = e.origin.as_deref().is_some_and(|n| list.has_origin(n));
            if e.handle.is_none() {
                let made = e.origin.as_deref().and_then(|n| cat.ready_made(n));
                list.entries
                    .extend(made.filter(|_| !seen).map(Entry::ready_made));
                continue;
            }
            if seen {
                e.origin = None;
            }
            // An older recipe is converted for the editor only. The stored book keeps its own
            // until the player saves a change to it. One that cannot be converted stays stored.
            let book = proto::decode::<Spellbook>(&e.book).ok().and_then(|mut b| {
                content::upgrade_workshop_book(&cat.tables, &mut b).ok()?;
                Some(b)
            });
            let Some(book) = book else {
                list.hidden += 1;
                continue;
            };
            list.entries.push(Entry {
                handle: e.handle,
                origin: e.origin,
                book,
                looks: decode_looks_blob(&e.looks)
                    .unwrap_or_else(|_| ItemLooks::default_templates()),
                newer_art: e.newer_art,
                newer_inks: e.newer_inks,
                changed: false,
                painted: false,
            });
        }
        // Ready-made books that this list has never seen: all of them for a player from before the
        // list, and a new one after an update. They follow the ready-made books already there.
        for book in &cat.presets {
            if !list.has_origin(&book.name) && !list.removed.contains(&book.name) {
                let at = list
                    .entries
                    .iter()
                    .rposition(|e| e.origin.is_some())
                    .map_or(0, |i| i + 1);
                list.entries.insert(at, Entry::ready_made(book));
            }
        }
        if list.entries.is_empty() {
            list.entries = Self::fresh(cat).entries;
            list.removed.clear();
        }
        let chosen = list.find(&wire.chosen).unwrap_or(0);
        Some((list, chosen))
    }

    /// The list for the store. `before` is the last saved list: a book that was in it and is gone
    /// now has been removed by the player.
    pub fn wire(&self, before: &Codex, chosen: usize) -> Vec<u8> {
        let entries = self
            .entries
            .iter()
            .map(|e| WireEntry {
                handle: e.handle,
                origin: e.origin.clone(),
                book: e.handle.map_or_else(Vec::new, |_| proto::encode(&e.book)),
                looks: if e.looks.is_default() {
                    Vec::new()
                } else {
                    e.looks.to_blob().unwrap_or_default()
                },
                newer_art: e.newer_art,
                newer_inks: e.newer_inks,
                changed: e.changed,
                painted: e.painted,
            })
            .collect();
        proto::encode(&Wire {
            entries,
            removed: self.removed.clone(),
            deleted: before
                .entries
                .iter()
                .filter_map(|e| e.handle)
                .filter(|h| !self.entries.iter().any(|e| e.handle == Some(*h)))
                .collect(),
            chosen: self.entries.get(chosen).map(Entry::id).unwrap_or_default(),
            hidden: self.hidden as u16,
        })
    }

    pub(crate) fn find(&self, (handle, origin): &EntryId) -> Option<usize> {
        let at = |f: &dyn Fn(&Entry) -> bool| self.entries.iter().position(f);
        handle
            .and_then(|h| at(&|e| e.handle == Some(h)))
            .or_else(|| {
                let name = origin.as_ref()?;
                at(&|e| e.origin.as_ref() == Some(name))
            })
    }

    fn has_origin(&self, name: &str) -> bool {
        self.entries
            .iter()
            .any(|e| e.origin.as_deref() == Some(name))
    }

    /// Stored books that are not in the list, because this version cannot open them.
    pub fn kept(&self) -> usize {
        self.hidden
    }

    pub fn same(&self, other: &Codex) -> bool {
        self.removed == other.removed
            && self.entries.len() == other.entries.len()
            && self
                .entries
                .iter()
                .zip(&other.entries)
                .all(|(a, b)| a.same(b))
    }

    pub fn is_full(&self) -> bool {
        self.stored() >= CODEX_MAX
    }

    /// Books that a save would store.
    pub(crate) fn stored(&self) -> usize {
        self.hidden + self.entries.iter().filter(|e| e.handle.is_some()).count()
    }

    /// Untouched ready-made books in the list.
    pub(crate) fn untouched(&self) -> usize {
        self.entries.iter().filter(|e| e.handle.is_none()).count()
    }

    pub(crate) fn is_sorted(&self) -> bool {
        self.entries.is_sorted_by_key(|e| name_order(&e.book.name))
    }

    /// Puts the list in the order of its names, once. Equal names keep their order.
    pub(crate) fn sort(&mut self) {
        self.entries
            .sort_by_cached_key(|e| name_order(&e.book.name));
    }

    fn mint(&mut self) -> u32 {
        let handle = self.next;
        self.next = self.next.saturating_add(1);
        handle
    }

    /// The entry, ready to be changed.
    pub(crate) fn edit(&mut self, at: usize) -> &mut Entry {
        let at = at.min(self.entries.len() - 1);
        if self.entries[at].handle.is_none() {
            self.entries[at].handle = Some(self.mint());
        }
        self.entries[at].changed = true;
        &mut self.entries[at]
    }

    /// This list's version of an entry of a later draft: the same book, or the ready-made one it was made from.
    pub(crate) fn before(&self, draft: &Entry) -> Option<&Entry> {
        let same = |e: &&Entry| e.handle.is_some() && e.handle == draft.handle;
        let made =
            |e: &&Entry| e.handle.is_none() && e.origin.is_some() && e.origin == draft.origin;
        let mut all = self.entries.iter();
        all.clone().find(same).or_else(|| all.find(made))
    }

    /// The entry, ready for new icons.
    pub(crate) fn paint(&mut self, at: usize) -> &mut Entry {
        let at = at.min(self.entries.len() - 1);
        if self.entries[at].handle.is_none() {
            self.edit(at);
        }
        self.entries[at].painted = true;
        &mut self.entries[at]
    }

    /// Adds a book of the player's own. `None` when the list is full.
    pub(crate) fn add(&mut self, at: usize, book: Spellbook, looks: ItemLooks) -> Option<usize> {
        if self.is_full() {
            return None;
        }
        let at = at.min(self.entries.len());
        let handle = Some(self.mint());
        self.entries.insert(
            at,
            Entry {
                handle,
                origin: None,
                book,
                looks,
                newer_art: 0,
                newer_inks: [0; SLOTS],
                changed: true,
                painted: true,
            },
        );
        Some(at)
    }

    /// Takes a book out of the list. The last one stays, because the game needs one to cast.
    pub(crate) fn remove(&mut self, at: usize) -> Option<Entry> {
        if self.entries.len() < 2 || at >= self.entries.len() {
            return None;
        }
        let gone = self.entries.remove(at);
        if let Some(name) = &gone.origin {
            self.removed.push(name.clone());
        }
        Some(gone)
    }

    pub(crate) fn put_back(&mut self, at: usize, entry: Entry) {
        if let Some(name) = &entry.origin {
            self.removed.retain(|n| n != name);
        }
        self.entries.insert(at.min(self.entries.len()), entry);
    }

    pub(crate) fn can_reset(&self, cat: &Catalog, at: usize) -> bool {
        self.entries.get(at).is_some_and(|e| {
            e.handle.is_some()
                && e.origin
                    .as_deref()
                    .is_some_and(|n| cat.ready_made(n).is_some())
        })
    }

    /// Back to the ready-made recipes and icons.
    pub(crate) fn reset(&mut self, cat: &Catalog, at: usize) -> Option<Entry> {
        let entry = self.entries.get_mut(at)?;
        let book = cat.ready_made(entry.origin.as_deref()?)?;
        Some(std::mem::replace(entry, Entry::ready_made(book)))
    }

    /// Brings back a ready-made book that the player removed.
    pub(crate) fn restore(&mut self, cat: &Catalog, name: &str) -> Option<usize> {
        if !self.removed.iter().any(|n| n == name) {
            return None;
        }
        self.removed.retain(|n| n != name);
        self.entries.push(Entry::ready_made(cat.ready_made(name)?));
        Some(self.entries.len() - 1)
    }

    /// A ready-made book that the player has just brought back to its own recipes is a reference
    /// again. A saved one that only happens to equal a newer version's recipes stays the player's.
    pub(crate) fn settle(&mut self, cat: &Catalog) {
        for e in &mut self.entries {
            let made = e.origin.as_deref().and_then(|n| cat.ready_made(n));
            if e.handle.is_some()
                && (e.changed || e.painted)
                && e.newer_art == 0
                && e.looks.is_default()
                && let Some(made) = made
                && *made == e.book
            {
                *e = Entry::ready_made(made);
            }
        }
    }

    pub(crate) fn saved(&mut self) {
        for e in &mut self.entries {
            e.changed = false;
            e.painted = false;
        }
    }
}
