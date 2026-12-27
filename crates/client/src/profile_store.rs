//! Local saves and portable backups. The document never goes through the
//! relay. Only the versioned profile codec may cross the file boundary.
use content::profile::{self as file, ContentStamp, FieldEntry, Item, ItemKind, Profile};
mod shelf;
use std::collections::{BTreeMap, BTreeSet};
use ui::codex::{Wire, WireEntry};
use ui::docs::{LevelDoc, Settings, SkinDoc};
use ui::model::keys;
use ui::shell::{MemStorage, Storage};
use ui::{ProfileEvent as Event, ProfileOp as Op};

type Id = [u8; 16];
type Slot = (ItemKind, u8);
/// A book's label between this store and the model. It means nothing after the session.
type Handle = u32;

fn now() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }
}

// These ids are labels for merging copies, never credentials.
fn mint() -> Id {
    #[cfg(target_arch = "wasm32")]
    {
        let mut id = [0; 16];
        web::random_label(&mut id);
        id
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        ((u128::from(now()) << 64) | u128::from(NEXT.fetch_add(1, Ordering::Relaxed))).to_be_bytes()
    }
}

/// Whether the Workshop can show this stored book.
fn opens(item: &Item, attention: &BTreeSet<Id>) -> bool {
    !attention.contains(&item.id)
        && file::decode_stored_book(&item.bytes, &tables())
            .is_ok_and(|d| content::upgrade_workshop_book(&tables(), &mut d.book.clone()).is_ok())
}

/// Ready-made books that this profile's list shows as they are.
fn untouched(doc: &Profile, attention: &BTreeSet<Id>) -> usize {
    let layout = doc.codex_layout().unwrap_or_default();
    let shown = |place: &file::CodexPlace| {
        place.item.is_none_or(|id| {
            let mut items = doc.items.iter();
            items.any(|i| i.id == id && !i.deleted && opens(i, attention))
        })
    };
    let made = |name: &str| {
        let mut places = layout.places.iter();
        match places.find(|p| p.origin.as_deref() == Some(name) && shown(p)) {
            Some(place) => place.item.is_none(),
            None => !layout.removed.iter().any(|r| r == name),
        }
    };
    let presets = &crate::play::real_catalog().presets;
    presets.iter().filter(|b| made(&b.name)).count()
}

/// What a profile holds, with the number of books in the words that the list of books uses.
fn describe(doc: &Profile, attention: &BTreeSet<Id>) -> String {
    let c = doc.item_counts();
    let part = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    format!(
        "{} · {} · {}",
        ui::codex::count_line(c.spellbooks, untouched(doc, attention)),
        part(c.skins, "outfit"),
        part(c.maps, "map")
    )
}

/// Creations that are kept but that the player will not find: maps and outfits that fail the current
/// rules, and books that fail them or that today's editor cannot convert.
fn left_out(doc: &Profile, attention: &BTreeSet<Id>) -> String {
    let live = || doc.items.iter().filter(|i| !i.deleted);
    let books = live()
        .filter(|i| i.kind == ItemKind::Spellbook)
        .filter(|i| !opens(i, attention))
        .count();
    let others = live()
        .filter(|i| i.kind != ItemKind::Spellbook && attention.contains(&i.id))
        .count();
    let mut out = String::new();
    if others > 0 {
        out.push_str(&format!(" · {others} inactive"));
    }
    if let Some(note) = ui::codex::kept_note(books) {
        out.push_str(&format!("\n{note}"));
    }
    out
}

fn set_field(doc: &mut Profile, key: u16, bytes: Vec<u8>, at: u64) -> bool {
    if let Some(field) = doc.fields.iter_mut().find(|v| v.key == key) {
        if field.bytes == bytes {
            return false;
        }
        field.bytes = bytes;
        field.updated = at;
    } else if doc.fields.len() >= file::MAX_FIELDS {
        // One more would make the whole profile impossible to save.
        return false;
    } else {
        doc.fields.push(FieldEntry {
            key,
            bytes,
            updated: at,
        });
    }
    true
}

fn slot_of(key: &str) -> Option<Slot> {
    if key == keys::SKIN {
        return Some((ItemKind::Skin, 0));
    }
    let n = key.strip_prefix(keys::MAP_PREFIX)?.parse::<u8>().ok()?;
    (n < 8).then_some((ItemKind::Map, n))
}

fn settings_field(s: &Settings) -> Vec<u8> {
    file::SyncedSettings {
        master: s.master,
        sfx: s.sfx,
        ambience: s.ambience,
        muted: s.muted,
        colorblind: s.colorblind,
        outline: s.outline,
        reduced_flash: s.reduced_flash,
    }
    .to_bytes()
}

/// Give every usable creation its place. Invalidated content stays
/// archived, never silently replaces an editable entry. Saved maps in the
/// current UI are a dense list. Books are listed in [`book_order`]; an older
/// build, which has three places for books, shows the first three of them.
fn assign(doc: &mut Profile, attention: &BTreeSet<Id>) {
    place_books(doc, attention);
    let equipped = doc.equipped_skin();
    let mut order: Vec<_> = doc.items.iter_mut().filter(|item| !item.deleted).collect();
    order.sort_by_key(|i| {
        (
            i.slot.unwrap_or(u8::MAX),
            std::cmp::Reverse(i.updated),
            i.id,
        )
    });
    let mut maps = 0;
    for item in order {
        if attention.contains(&item.id) {
            item.slot = None;
            continue;
        }
        item.slot = match item.kind {
            ItemKind::Skin => (Some(item.id) == equipped).then_some(0),
            ItemKind::Map if maps < 8 => {
                maps += 1;
                Some(maps - 1)
            }
            ItemKind::Map => None,
            ItemKind::Spellbook => item.slot,
        };
    }
}

fn place_books(doc: &mut Profile, attention: &BTreeSet<Id>) {
    let order = book_order(doc, attention);
    number_books(doc, attention, &order);
}

/// Numbers the books by their place in the list. `true` if that changed anything.
fn number_books(doc: &mut Profile, attention: &BTreeSet<Id>, order: &[Id]) -> bool {
    let mut changed = false;
    let mut next = 0u8;
    let mut slots = BTreeMap::new();
    let here: BTreeSet<Id> = doc.items.iter().map(|i| i.id).collect();
    for id in (order.iter()).filter(|id| here.contains(*id) && !attention.contains(*id)) {
        slots.insert(*id, next);
        next = next.saturating_add(1);
    }
    for item in &mut doc.items {
        if item.kind == ItemKind::Spellbook && !item.deleted {
            let slot = slots.get(&item.id).copied();
            changed |= item.slot != slot;
            item.slot = slot;
        }
    }
    changed
}

/// Stored books in the player's order. Those that the saved order doesn't
/// mention follow: first by the slots of an older build, then the newest.
fn book_order(doc: &Profile, attention: &BTreeSet<Id>) -> Vec<Id> {
    let mut rest: Vec<&Item> = doc
        .items
        .iter()
        .filter(|i| i.kind == ItemKind::Spellbook && !i.deleted && !attention.contains(&i.id))
        .collect();
    rest.sort_by_key(|i| {
        (
            i.slot.unwrap_or(u8::MAX),
            std::cmp::Reverse(i.updated),
            i.id,
        )
    });
    let mut out = Vec::with_capacity(rest.len());
    for id in doc
        .codex_layout()
        .into_iter()
        .flat_map(|l| l.places)
        .filter_map(|p| p.item)
    {
        if let Some(at) = rest.iter().position(|i| i.id == id) {
            out.push(rest.remove(at).id);
        }
    }
    out.extend(rest.iter().map(|i| i.id));
    out
}

/// Saves the list. `true` if that changed anything. If it is too long for its field, places of books
/// that this profile has never had go first.
fn write_layout(doc: &mut Profile, layout: &file::CodexLayout, at: u64) -> bool {
    let bytes = layout
        .to_bytes()
        .or_else(|| shelf::without_missing(layout, doc).to_bytes());
    bytes.is_some_and(|b| set_field(doc, file::FIELD_CODEX, b, at))
}

/// A backup of everything, in as many files as it takes. It is the player's way out, so it must
/// work whatever state the profile is in. The number counts entries that no file can hold.
fn backup_files(doc: &Profile, at: u64) -> (Vec<Vec<u8>>, usize) {
    if let Ok(bytes) = file::encode(doc, at) {
        return (vec![bytes], 0);
    }
    let fits = |p: &Profile| file::encode(p, at).is_ok();
    let bare = Profile {
        profile_id: doc.profile_id,
        stamp: doc.stamp,
        written_ms: doc.written_ms,
        ..Profile::default()
    };
    // Every part has the list of books, so that it doesn't matter which one is restored first.
    let listed = Profile {
        fields: doc.field(file::FIELD_CODEX).cloned().into_iter().collect(),
        ..bare.clone()
    };
    let start = if fits(&listed) { listed } else { bare };
    let empty = || start.clone();
    let mut parts = vec![empty()];
    let mut lost = 0;
    // `put` adds one entry to a part. It goes into the last part, or else into a new one.
    let mut add = |put: &dyn Fn(&mut Profile)| {
        let mut alone = empty();
        put(&mut alone);
        if !fits(&alone) {
            lost += 1;
            return;
        }
        if let Some(last) = parts.last_mut() {
            let mut more = last.clone();
            put(&mut more);
            if fits(&more) {
                *last = more;
                return;
            }
        }
        parts.push(alone);
    };
    for f in doc.fields.iter().filter(|f| start.field(f.key).is_none()) {
        add(&|p| p.fields.push(f.clone()));
    }
    for s in &doc.stats {
        add(&|p| p.stats.push(*s));
    }
    for t in &doc.feats {
        add(&|p| p.feats.push(*t));
    }
    // Deleted entries hold nothing of the player's.
    for i in doc.items.iter().filter(|i| !i.deleted) {
        add(&|p| p.items.push(i.clone()));
    }
    let files = parts.iter().filter_map(|p| file::encode(p, at).ok());
    (files.collect(), lost)
}

/// Deleted entries only help to merge with an older copy of the profile. The
/// file takes 512 of them, so a player who throws away many books never fills it.
fn drop_old_tombstones(doc: &mut Profile) {
    let mut gone: Vec<_> = doc
        .items
        .iter()
        .filter(|i| i.deleted)
        .map(|i| (i.updated, i.id))
        .collect();
    let extra = gone.len().saturating_sub(file::MAX_TOMBSTONES - 128);
    if extra > 0 {
        gone.sort_unstable();
        let old: BTreeSet<_> = gone[..extra].iter().map(|(_, id)| *id).collect();
        doc.items.retain(|i| !old.contains(&i.id));
    }
}

/// Identity and credit of what the editor actually loaded. The editor
/// only knows current templates. Keep raw future templates out of its
/// paint tools but splice them back into the same slots on unrelated edits.
#[derive(Clone, Debug)]
struct Binding {
    id: Id,
    hash: u64,
    credit: Option<file::Provenance>,
    future: Vec<(usize, content::ItemLook)>,
}

impl Binding {
    fn read(item: &Item) -> Self {
        let mut future = Vec::new();
        if item.kind == ItemKind::Spellbook
            && let Ok(doc) = file::decode_stored_book(&item.bytes, &tables())
            && let Some(looks) = doc.looks
        {
            for (index, look) in looks.items.into_iter().enumerate() {
                if look.item_kind().is_none() {
                    future.push((index, look));
                }
            }
        }
        Self {
            id: item.id,
            hash: file::item_content_hash(item),
            credit: item.provenance.clone(),
            future,
        }
    }

    /// Icons that the player has not painted over, which `newer` still marks.
    fn retain_unknown(&self, looks: &mut Option<content::ItemLooks>, newer: u8) {
        for (index, raw) in &self.future {
            if newer & (1 << index) == 0 {
                continue;
            }
            let next = &mut looks
                .get_or_insert_with(content::ItemLooks::default_templates)
                .items[*index];
            if *next == content::ItemLook::template(content::ItemKind::SLOT_DEFAULTS[*index]) {
                *next = raw.clone();
            }
        }
    }
}

/// A three-way merge may change which id backs a visible slot while a player
/// is painting. Remember exactly which item was shown. A later edit made
/// against that stale view must keep the intervening version as an extra.
#[derive(Clone, Debug)]
pub struct Workshop {
    doc: Profile,
    attention: BTreeSet<Id>,
    bindings: BTreeMap<Slot, Binding>,
    books: BTreeMap<Handle, Binding>,
    /// The list as the editor last got or saved it. `None` before the first saved list.
    shown: Option<file::CodexLayout>,
    /// Changes that could not be stored, tried again with every save of the list. One that only
    /// found no room is a whole book, which an export includes.
    unsaved: BTreeMap<Handle, Option<Item>>,
    /// The equipped book of the last save, unless it is an untouched ready-made one.
    equipped: Option<Handle>,
    import: Option<(Profile, BTreeSet<Id>)>,
    browsing: Option<Id>,
    state: &'static str,
    writable: bool,
    // Available only when the initial read succeeded but the full record
    // cannot be opened losslessly. A blocked or timed-out read never qualifies.
    recoverable: bool,
    // A different writer may understand the record. Never offer a stale
    // reader the destructive path, even when no individual entry was lost.
    download_only: bool,
    #[cfg(target_arch = "wasm32")]
    replacing: bool,
    #[cfg(target_arch = "wasm32")]
    edited_during_recovery: bool,
    #[cfg(target_arch = "wasm32")]
    notice: Option<&'static str>,
    #[cfg(target_arch = "wasm32")]
    session_warned: bool,
    #[cfg(target_arch = "wasm32")]
    merged: bool,
}

fn tables() -> std::sync::Arc<sim::Tables> {
    crate::play::real_catalog().tables.clone()
}

fn read_backup(bytes: &[u8], at: u64) -> Result<(Profile, file::ImportReport), file::ProfileError> {
    let (file::Decoded::Profile(doc), mut report) = file::decode(bytes, &tables(), at)? else {
        return Err(file::ProfileError::NotAProfile);
    };
    // Repaired legacy titles and newer art are advisory. Only books
    // which still fail the current rules must stay out of editable slots.
    if !report.needs_attention.is_empty() {
        let items: BTreeMap<_, _> = doc.items.iter().map(|item| (item.id, item)).collect();
        let tables = tables();
        report.needs_attention.retain(|id| {
            !items.get(id).is_some_and(|item| {
                item.kind == ItemKind::Spellbook
                    && file::decode_stored_book(&item.bytes, &tables).is_ok()
            })
        });
    }
    Ok((doc, report))
}

#[derive(Debug, PartialEq, Eq)]
enum Unreadable {
    Damaged,
    DifferentBuild,
}

impl From<Unreadable> for String {
    fn from(value: Unreadable) -> Self {
        match value {
            Unreadable::Damaged => "Some stored entries could not be read.",
            Unreadable::DifferentBuild => "Reload to update. Your save is still here.",
        }
        .into()
    }
}

fn strict(bytes: &[u8], at: u64) -> Result<(Profile, BTreeSet<Id>), Unreadable> {
    let (doc, report) = read_backup(bytes, at).map_err(|error| match error {
        file::ProfileError::NewerFormat(_) => Unreadable::DifferentBuild,
        _ => Unreadable::Damaged,
    })?;
    // A clean, validated record is safe to use after an update. The
    // stamp only decides whether to allow recovery from a lossy read.
    if !report.skipped.is_empty()
        || !report.cleared_provenance.is_empty()
        || !report.cleared_looks.is_empty()
    {
        return Err(if doc.stamp == ContentStamp::current(&tables()) {
            Unreadable::Damaged
        } else {
            Unreadable::DifferentBuild
        });
    }
    Ok((doc, report.needs_attention.into_iter().collect()))
}

const MEMORY: &str = if cfg!(target_arch = "wasm32") {
    "Session only · save a backup"
} else {
    "Session only · edits last until you quit"
};
const BLOCKED: &str = "Stored copy unreadable · session only";
const SAVED: &str = "Saved in this browser";
const MISSING: &str = "Storage full · save a backup";
const NO_ROOM: &str = "128 books are saved, but not this change. Remove a book, then save again.";

impl Workshop {
    fn fresh() -> Self {
        Self {
            doc: Profile {
                profile_id: mint(),
                stamp: ContentStamp::current(&tables()),
                ..Profile::default()
            },
            bindings: BTreeMap::new(),
            books: BTreeMap::new(),
            shown: None,
            unsaved: BTreeMap::new(),
            equipped: None,
            attention: BTreeSet::new(),
            import: None,
            browsing: None,
            state: MEMORY,
            writable: false,
            recoverable: false,
            download_only: false,
            #[cfg(target_arch = "wasm32")]
            replacing: false,
            #[cfg(target_arch = "wasm32")]
            edited_during_recovery: false,
            #[cfg(target_arch = "wasm32")]
            notice: None,
            #[cfg(target_arch = "wasm32")]
            session_warned: false,
            #[cfg(target_arch = "wasm32")]
            merged: false,
        }
    }

    fn load(bytes: Option<&[u8]>) -> Self {
        let mut w = Self::fresh();
        if let Some(bytes) = bytes {
            if !bytes.is_empty() {
                let (doc, attention) = match strict(bytes, now()) {
                    Ok(v) => v,
                    Err(problem) => {
                        w.download_only = problem == Unreadable::DifferentBuild;
                        w.state = if w.download_only {
                            "Reload to update · your save is still here"
                        } else {
                            BLOCKED
                        };
                        w.recoverable = bytes.len() <= file::PROFILE_MAX_BYTES;
                        return w;
                    }
                };
                w.doc = doc;
                w.attention = attention;
                assign(&mut w.doc, &w.attention);
                w.state = SAVED;
            } else {
                w.state = "On this browser"
            }
            w.writable = true;
        }
        w
    }

    /// A fresh QA reset deliberately gets a temporary store. Only the first
    /// real boot in this page can acquire the browser save.
    pub fn start() -> Self {
        #[cfg(target_arch = "wasm32")]
        {
            let raw = web::take_boot();
            let bytes = if raw.is_null() || raw.is_undefined() {
                None
            } else {
                Some(js_sys::Uint8Array::new(&raw).to_vec())
            };
            let mut doc = Self::load(bytes.as_deref());
            // Test resets are intentionally temporary. Ordinary browser
            // failures signal null and should warn on the first creation.
            doc.session_warned = raw.is_undefined();
            doc
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::load(None)
        }
    }

    /// Never imply that changes will survive a reload after a refused
    /// read, a quota error or a failed write. The browser can still export a backup.
    pub(crate) fn session_only(&self) -> bool {
        !self.writable || self.state == MISSING
    }

    pub(crate) fn needs_update(&self) -> bool {
        self.download_only
    }

    pub fn guest_seed(&self) -> u32 {
        let [a, b, c, d, ..] = self.doc.profile_id;
        u32::from_le_bytes([a, b, c, d])
    }

    pub fn populate(&mut self, store: &mut MemStorage) {
        store.0.retain(|key, _| {
            slot_of(key).is_none()
                && key != keys::CODEX
                && key != keys::DISPLAY_NAME
                && key != keys::PORTABLE_SETTINGS
        });
        if let Some(name) = self.doc.display_name() {
            store.save(keys::DISPLAY_NAME, name.as_bytes());
        }
        if let Some(s) = self.doc.synced_settings() {
            store.save(keys::PORTABLE_SETTINGS, &s.to_bytes());
        }
        self.bindings.clear();
        self.show_books(store);
        for i in &self.doc.items {
            let Some(n) = i.slot.filter(|_| !i.deleted) else {
                continue;
            };
            match i.kind {
                ItemKind::Spellbook => continue,
                ItemKind::Map => {
                    if let Ok(level) = content::LevelData::from_blob(&i.bytes) {
                        store.save(
                            &format!("{}{n}", keys::MAP_PREFIX),
                            &LevelDoc::from_level_data(&level).to_bytes(),
                        );
                    }
                }
                ItemKind::Skin => store.save(keys::SKIN, &i.bytes),
            }
            self.bindings.insert((i.kind, n), Binding::read(i));
        }
    }

    /// Hands the whole list of books to the model.
    fn show_books(&mut self, store: &mut MemStorage) {
        self.books.clear();
        self.unsaved.clear();
        self.equipped = None;
        let layout = self.doc.codex_layout();
        self.shown.clone_from(&layout);
        let order = book_order(&self.doc, &self.attention);
        let mut list = Wire {
            removed: layout.as_ref().map_or_else(Vec::new, |l| l.removed.clone()),
            hidden: (self.doc.item_counts().spellbooks - order.len()) as u16,
            ..Wire::default()
        };
        let mut handles = BTreeMap::new();
        let show = |id: &Id, origin: Option<String>, list: &mut Wire| {
            let item = self.doc.items.iter().find(|i| i.id == *id)?;
            let doc = file::decode_stored_book(&item.bytes, &tables()).ok()?;
            let handle = list.entries.len() as Handle;
            let binding = Binding::read(item);
            let mut entry = WireEntry {
                handle: Some(handle),
                origin,
                book: proto::encode(&doc.book),
                ..WireEntry::default()
            };
            if let Some(mut looks) = doc.looks {
                for (look, default) in looks.items.iter_mut().zip(content::ItemKind::SLOT_DEFAULTS)
                {
                    if look.item_kind().is_none() {
                        *look = content::ItemLook::template(default);
                    }
                }
                entry.looks = looks.to_blob().unwrap_or_default();
            }
            for (slot, raw) in &binding.future {
                entry.newer_art |= 1 << slot;
                if let Some(pixels) = raw.pixels.as_deref() {
                    entry.newer_inks[*slot] = ui::model::anvil::used_inks(pixels);
                }
            }
            list.entries.push(entry);
            Some((handle, binding))
        };
        let mut shown = Vec::new();
        for place in layout.iter().flat_map(|l| &l.places) {
            match place.item {
                None => list.entries.push(WireEntry {
                    origin: place.origin.clone(),
                    ..WireEntry::default()
                }),
                Some(id) if order.contains(&id) && !handles.contains_key(&id) => {
                    if let Some((handle, binding)) = show(&id, place.origin.clone(), &mut list) {
                        handles.insert(id, handle);
                        shown.push((handle, binding));
                    }
                }
                Some(_) => {}
            }
        }
        for id in &order {
            if !handles.contains_key(id)
                && let Some((handle, binding)) = show(id, None, &mut list)
            {
                handles.insert(*id, handle);
                shown.push((handle, binding));
            }
        }
        self.books.extend(shown);
        list.chosen = match layout {
            Some(l) => (
                l.chosen.item.and_then(|id| handles.get(&id).copied()),
                l.chosen.origin,
            ),
            // Before the list, the game opened with the first saved book.
            None => (order.first().and_then(|id| handles.get(id).copied()), None),
        };
        store.save(keys::CODEX, &proto::encode(&list));
    }

    /// Writes the changed books of the list and its order.
    fn keep_books(&mut self, bytes: &[u8], at: u64) -> Result<bool, ()> {
        let list: Wire = proto::decode(bytes).map_err(|_| ())?;
        self.equipped = list.chosen.0;
        let mut changed = false;
        let mut failed = false;
        for handle in &list.deleted {
            self.unsaved.remove(handle);
            if let Some(binding) = self.books.remove(handle)
                && let Some(item) = self.doc.items.iter_mut().find(|i| i.id == binding.id)
                // Another tab has changed this book since. Its version stays.
                && !item.deleted
                && file::item_content_hash(item) == binding.hash
            {
                item.deleted = true;
                item.slot = None;
                item.bytes.clear();
                item.provenance = None;
                item.updated = at;
                changed = true;
            }
        }
        drop_old_tombstones(&mut self.doc);
        let mut places = Vec::with_capacity(list.entries.len());
        for entry in &list.entries {
            if let Some(handle) = entry.handle {
                match self.keep_book(handle, entry, at) {
                    Some(wrote) => changed |= wrote,
                    None => failed = true,
                }
            }
            let item = entry.handle.and_then(|h| self.books.get(&h)).map(|b| b.id);
            if item.is_some() || entry.handle.is_none() {
                places.push(file::CodexPlace {
                    item,
                    origin: entry.origin.clone(),
                });
            }
        }
        let mine = file::CodexLayout {
            places,
            removed: list.removed,
            chosen: file::CodexPlace {
                item: list.chosen.0.and_then(|h| self.books.get(&h)).map(|b| b.id),
                origin: list.chosen.1,
            },
        };
        // Also places the books that the editor does not know: some fail the current rules, and
        // some came from another tab.
        let layout = shelf::resaved(mine.clone(), self.shown.replace(mine), &self.doc, at);
        // The slots carry the order for an older client, and for a profile whose order field was
        // written by a newer version or has no room.
        let order: Vec<Id> = layout.places.iter().filter_map(|p| p.item).collect();
        changed |= number_books(&mut self.doc, &self.attention, &order);
        if !shelf::unreadable(&self.doc) {
            changed |= write_layout(&mut self.doc, &layout, at);
        }
        if failed { Err(()) } else { Ok(changed) }
    }

    /// `None` when the book cannot be stored. Nothing about it changes then.
    fn keep_book(&mut self, handle: Handle, entry: &WireEntry, at: u64) -> Option<bool> {
        let binding = self.books.get(&handle);
        let changed = entry.changed || self.unsaved.contains_key(&handle);
        if binding.is_some() && !changed && !entry.painted {
            return Some(false);
        }
        // Until it is stored, the change is tried again with every save of the list.
        self.unsaved.insert(handle, None);
        let old = binding.and_then(|b| {
            self.doc
                .items
                .iter()
                .find(|i| i.id == b.id && !i.deleted)
                .map(|i| (i, file::item_content_hash(i) == b.hash))
        });
        let book = match old {
            // New icons on a book with older recipes leave those as they are.
            Some((item, true)) if !changed => {
                file::decode_stored_book(&item.bytes, &tables()).ok()?.book
            }
            _ => {
                let mut book = proto::decode::<sim::Spellbook>(&entry.book).ok()?;
                content::drop_free_splits(&tables(), &mut book);
                sim::validate_spellbook(&tables(), &book).ok()?;
                book
            }
        };
        let mut looks = if entry.looks.is_empty() {
            None
        } else {
            Some(content::decode_looks_blob(&entry.looks).ok()?)
        };
        if let Some(binding) = binding {
            binding.retain_unknown(&mut looks, entry.newer_art);
        }
        let name = book.name.clone();
        let bytes = file::encode_stored_book(&content::SpellbookDoc { book, looks }).ok()?;
        if let Some((item, true)) = old
            && item.bytes == bytes
        {
            self.unsaved.remove(&handle);
            return Some(false);
        }
        // A version from another tab stays beside this one.
        let (id, new) = match old {
            Some((item, true)) => (item.id, false),
            _ => (mint(), true),
        };
        let item = Item {
            id,
            kind: ItemKind::Spellbook,
            slot: None,
            name,
            updated: at,
            deleted: false,
            stamp: ContentStamp::current(&tables()),
            provenance: binding.and_then(|b| b.credit.clone()),
            bytes,
        };
        // One book too many and nothing could be saved any more.
        if new && self.doc.item_counts().spellbooks >= file::MAX_SPELLBOOKS {
            self.unsaved.insert(handle, Some(item));
            return None;
        }
        self.books.insert(handle, Binding::read(&item));
        self.unsaved.remove(&handle);
        self.doc.items.retain(|i| i.id != id);
        self.doc.items.push(item);
        Some(true)
    }

    fn make_item(&self, store: &MemStorage, (kind, n): Slot) -> Option<(String, Vec<u8>)> {
        match kind {
            ItemKind::Spellbook => None,
            ItemKind::Map => {
                let doc = LevelDoc::from_bytes(&store.load(&format!("{}{n}", keys::MAP_PREFIX))?)?;
                let arena = doc.to_level_data();
                Some((
                    arena.meta.title.chars().take(file::ITEM_NAME_MAX).collect(),
                    arena.to_blob().ok()?,
                ))
            }
            ItemKind::Skin => {
                let skin = SkinDoc::from_bytes(&store.load(keys::SKIN)?)?;
                Some(("Outfit".into(), skin.match_skin()?.to_canonical().ok()?))
            }
        }
    }

    fn put(&mut self, slot: Slot, name: String, bytes: Vec<u8>, at: u64) -> bool {
        let (kind, n) = slot;
        let active = self
            .doc
            .items
            .iter_mut()
            .find(|i| i.kind == kind && !i.deleted && i.slot == Some(n));
        let mut id = None;
        if let Some(old) = active {
            if old.bytes == bytes {
                return false;
            }
            if self.bindings.get(&slot).is_some_and(|binding| {
                binding.id == old.id && binding.hash == file::item_content_hash(old)
            }) {
                id = Some(old.id);
            } else {
                old.slot = None;
            }
        }
        let id = id.unwrap_or_else(mint);
        self.doc.items.retain(|i| i.id != id);
        let item = Item {
            id,
            kind,
            slot: Some(n),
            name,
            updated: at,
            deleted: false,
            stamp: ContentStamp::current(&tables()),
            provenance: self.bindings.get(&slot).and_then(|b| b.credit.clone()),
            bytes,
        };
        self.bindings.insert(slot, Binding::read(&item));
        self.doc.items.push(item);
        if kind == ItemKind::Skin {
            set_field(&mut self.doc, file::FIELD_EQUIPPED_SKIN, id.to_vec(), at);
        }
        true
    }

    pub fn record(&mut self, store: &mut MemStorage, key: &str, bytes: &[u8]) {
        let at = now();
        let slot = slot_of(key);
        let creation = slot.is_some() || key == keys::CODEX;
        let changed = if key == keys::CODEX {
            match self.keep_books(bytes, at) {
                Ok(changed) => changed,
                Err(()) => {
                    self.state = self.trouble();
                    #[cfg(target_arch = "wasm32")]
                    {
                        self.notice = Some(self.state);
                    }
                    // The other books of the list are fine and still get saved.
                    let problem = self.state;
                    self.queue(at, true);
                    self.state = problem;
                    return;
                }
            }
        } else if let Some(slot) = slot {
            let Some((name, raw)) = self.make_item(store, slot) else {
                self.state = "Creation could not be saved";
                #[cfg(target_arch = "wasm32")]
                {
                    self.notice = Some(self.state);
                }
                return;
            };
            self.put(slot, name, raw, at)
        } else if key == keys::DISPLAY_NAME {
            core::str::from_utf8(bytes).is_ok_and(file::valid_display_name)
                && set_field(&mut self.doc, file::FIELD_DISPLAY_NAME, bytes.to_vec(), at)
        } else if key == keys::SETTINGS {
            let Some(settings) = Settings::from_bytes(bytes) else {
                return;
            };
            let value = settings_field(&settings);
            store.save(keys::PORTABLE_SETTINGS, &value);
            set_field(&mut self.doc, file::FIELD_SYNCED_SETTINGS, value, at)
        } else {
            false
        };
        if changed {
            self.queue(at, creation);
        }
    }

    fn queue(&mut self, at: u64, creation: bool) {
        self.doc.written_ms = at;
        self.doc.stamp = ContentStamp::current(&tables());
        #[cfg(target_arch = "wasm32")]
        if self.replacing {
            self.edited_during_recovery = true;
            return;
        }
        if !self.writable {
            #[cfg(target_arch = "wasm32")]
            if creation && !self.session_warned {
                self.session_warned = true;
                self.notice = Some(if self.needs_update() {
                    "Export edits first. Reload to update."
                } else {
                    "Session only · back up in Settings / Profile"
                });
            }
            return;
        }
        let Ok(bytes) = file::encode(&self.doc, at) else {
            self.state = MISSING;
            #[cfg(target_arch = "wasm32")]
            {
                self.notice = Some("Profile full · new edits are temporary");
            }
            return;
        };
        self.state = "Saving…";
        #[cfg(target_arch = "wasm32")]
        web::save_profile(&bytes, creation);
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (bytes, creation);
    }

    /// Why the changes in `unsaved` are not stored.
    fn trouble(&self) -> &'static str {
        if self.unsaved.values().any(Option::is_some) {
            NO_ROOM
        } else {
            "Creation could not be saved"
        }
    }

    /// Everything the player has here: the profile, and changes that wait for room in it.
    fn export(&self, at: u64) -> (Vec<Vec<u8>>, usize) {
        let mut doc = self.doc.clone();
        let waiting: Vec<_> = self
            .unsaved
            .iter()
            .filter_map(|(handle, item)| {
                let item = item.as_ref()?;
                let from = self.books.get(handle).map(|b| b.id);
                Some((item.id, from, self.equipped == Some(*handle)))
            })
            .collect();
        if !waiting.is_empty()
            && let Some(layout) = doc.codex_layout()
        {
            let layout = shelf::with_waiting(layout, &waiting);
            // Without a change, every press must give the same files: a backup in several parts
            // goes on only while they are equal. So this list keeps the time of the stored one.
            let saved = doc.field(file::FIELD_CODEX).map_or(0, |f| f.updated);
            write_layout(&mut doc, &layout, saved);
        }
        doc.items.extend(self.unsaved.values().flatten().cloned());
        backup_files(&doc, at)
    }

    fn extras(&self) -> impl Iterator<Item = &Item> {
        self.doc
            .items
            .iter()
            .filter(|i| !i.deleted && i.slot.is_none() && !self.attention.contains(&i.id))
    }

    fn status(&self) -> Event {
        let mut counts = describe(&self.doc, &self.attention);
        let mut shown = self.bindings.values().chain(self.books.values());
        if shown.any(|b| !b.future.is_empty()) {
            counts.push_str(" · newer art preserved");
        }
        counts.push_str(&left_out(&self.doc, &self.attention));
        Event::Status {
            state: self.state.into(),
            counts,
            spare: self.extras().next().is_some(),
            recoverable: self.recoverable,
            allow_fresh: self.recoverable && !self.download_only,
            files: cfg!(target_arch = "wasm32"),
        }
    }

    fn browse(&mut self, delta: i8) -> Event {
        let mut ids = self.extras().collect::<Vec<_>>();
        ids.sort_by_key(|i| (i.kind, i.id));
        if ids.is_empty() {
            return Event::Message("No extra copies.".into());
        }
        let old = ids
            .iter()
            .position(|i| Some(i.id) == self.browsing)
            .unwrap_or(0);
        let index = (old as isize + isize::from(delta)).rem_euclid(ids.len() as isize) as usize;
        let item = ids[index];
        let action = match item.kind {
            ItemKind::Spellbook => "Add to my books",
            ItemKind::Skin => "Equip outfit",
            ItemKind::Map => "Swap into Map 1",
        };
        let entry = format!("{} / {}  ·  {}", index + 1, ids.len(), item.name);
        let id = item.id;
        drop(ids);
        self.browsing = Some(id);
        Event::Library {
            entry,
            action: action.into(),
        }
    }

    fn restore(&mut self, at: u64) -> Result<(), String> {
        let id = self.browsing.take().ok_or("Choose a copy first.")?;
        let kind = self
            .extras()
            .find(|i| i.id == id)
            .ok_or("Choose a copy again.")?
            .kind;
        for i in self
            .doc
            .items
            .iter_mut()
            .filter(|i| i.kind == kind && !i.deleted)
        {
            if i.id == id {
                i.slot = Some(0);
                i.updated = at;
            } else if i.slot == Some(0) {
                i.slot = None;
                i.updated = at;
            }
        }
        if kind == ItemKind::Skin {
            set_field(&mut self.doc, file::FIELD_EQUIPPED_SKIN, id.to_vec(), at);
        }
        Ok(())
    }

    #[cfg(any(target_arch = "wasm32", test))]
    fn preview(&mut self, bytes: &[u8], at: u64) -> Result<Event, String> {
        self.import = None;
        let (doc, report) = read_backup(bytes, at).map_err(|e| match e {
            file::ProfileError::NotAProfile => "Choose a full profile backup.".to_string(),
            _ => e.to_string(),
        })?;
        let attention = report.needs_attention.iter().copied().collect();
        let mut summary = format!(
            "{} · {} skipped",
            describe(&doc, &attention),
            report.skipped.len()
        );
        if !report.cleared_looks.is_empty() {
            summary.push_str(&format!(" · {} art reset", report.cleared_looks.len()));
        }
        if !report.cleared_provenance.is_empty() {
            summary.push_str(&format!(
                " · {} credits removed",
                report.cleared_provenance.len()
            ));
        }
        summary.push_str(&left_out(&doc, &attention));
        self.import = Some((doc, attention));
        Ok(Event::Preview(summary))
    }

    fn apply(&mut self, replace: bool, at: u64) -> Result<String, String> {
        let (incoming, attention) = self.import.as_ref().ok_or("Choose a backup again.")?;
        let (mut result, skipped) = if replace {
            (incoming.clone(), Vec::new())
        } else {
            let (mut merged, report) = file::merge_with_mode(
                &self.doc,
                incoming,
                None,
                file::MergeMode::FileImport,
                at,
                &mut mint,
            );
            if let Some(layout) = shelf::imported(&self.doc, incoming, &merged, &report) {
                write_layout(&mut merged, &layout, at);
            }
            let names = report.skipped_over_cap.into_iter().map(|e| e.name);
            (merged, names.collect::<Vec<_>>())
        };
        drop_old_tombstones(&mut result);
        // The explicit import is authored here. Keep per-item stamps so a
        // creation from another build still gets its own validation.
        result.stamp = ContentStamp::current(&tables());
        // Check the *merged* size and all entries before replacing any local
        // state. Re-decoding also follows inactive items across conflict copies.
        let bytes = file::encode(&result, at)
            .map_err(|_| "Combined profile exceeds the limit. No changes made.")?;
        let (_, invalid) = strict(&bytes, at)?;
        self.attention = if replace { attention.clone() } else { invalid };
        assign(&mut result, &self.attention);
        self.doc = result;
        self.import = None;
        Ok(if !skipped.is_empty() {
            let mut names = skipped[..skipped.len().min(3)].join(", ");
            if skipped.len() > 3 {
                names.push_str(&format!(" and {} more", skipped.len() - 3));
            }
            let n = skipped.len();
            format!(
                "Merged · {n} over the library limit: {names}. Make room, then merge this file again."
            )
        } else if replace {
            "Backup restored.".into()
        } else {
            "Merged. Both versions of conflicting creations are kept.".into()
        })
    }

    fn handle(&mut self, op: Op) -> Result<Vec<Event>, String> {
        let at = now();
        Ok(match op {
            Op::Inspect => vec![self.status()],
            Op::DownloadOriginal | Op::Recover if !self.recoverable => {
                return Err("Recovery is unavailable for this session.".into());
            }
            Op::Recover if self.download_only => return Err(Unreadable::DifferentBuild.into()),
            Op::DownloadOriginal => {
                #[cfg(target_arch = "wasm32")]
                if web::download_original() {
                    return Ok(vec![Event::Message(
                        "Original download started. Keep the file private.".into(),
                    )]);
                }
                return Err("The original could not be downloaded.".into());
            }
            Op::Recover => {
                #[cfg(target_arch = "wasm32")]
                {
                    let bytes = file::encode(&self.doc, at)
                        .map_err(|_| "The current session is too large.")?;
                    // This operation is only reachable from the explicit
                    // second confirmation, and cannot run on a failed read.
                    strict(&bytes, at)?;
                    if !web::recover_profile(&bytes) {
                        return Err("Could not save. The original is unchanged.".into());
                    }
                    self.recoverable = false;
                    self.replacing = true;
                    self.edited_during_recovery = false;
                    self.state = "Saving this session…";
                    vec![self.status()]
                }
                #[cfg(not(target_arch = "wasm32"))]
                return Err("Browser storage is unavailable.".into());
            }
            Op::Cancel => {
                self.import = None;
                self.browsing = None;
                #[cfg(target_arch = "wasm32")]
                web::cancel_profile_picker();
                vec![]
            }
            Op::Browse(delta) => vec![self.browse(delta)],
            Op::Export => {
                let (files, lost) = self.export(at);
                let note = match lost {
                    0 => String::new(),
                    1 => "1 damaged entry could not be saved.".into(),
                    n => format!("{n} damaged entries could not be saved."),
                };
                // One file for each press. The browser reports each result, with this note.
                #[cfg(target_arch = "wasm32")]
                {
                    let parts: js_sys::Array = files
                        .iter()
                        .map(|f| js_sys::Uint8Array::from(f.as_slice()))
                        .collect();
                    let name = self.doc.display_name().unwrap_or("Guest");
                    web::export_profile(&parts, name, file::PROFILE_FILE_EXT, &note);
                    vec![]
                }
                #[cfg(not(target_arch = "wasm32"))]
                if files.len() < 2 && note.is_empty() {
                    vec![]
                } else {
                    vec![Event::Message(format!("{} files. {note}", files.len()))]
                }
            }
            Op::Pick => {
                self.import = None;
                #[cfg(target_arch = "wasm32")]
                web::pick_profile(file::PROFILE_MAX_BYTES as u32);
                vec![]
            }
            Op::Merge if !self.unsaved.is_empty() => return Err(NO_ROOM.into()),
            Op::Merge | Op::Replace | Op::Restore => {
                let text = if op == Op::Restore {
                    self.restore(at)?;
                    "Equipped. The previous copy is in the library.".into()
                } else {
                    self.apply(op == Op::Replace, at)?
                };
                self.queue(at, true);
                vec![Event::Reload, Event::Message(text)]
            }
        })
    }

    pub fn operate(&mut self, op: Op) -> Vec<Event> {
        self.handle(op).unwrap_or_else(|e| vec![Event::Message(e)])
    }

    /// The JS writer has paused on a revision mismatch. Never retry with
    /// undecoded data or a partial document from a newer client.
    #[cfg(any(target_arch = "wasm32", test))]
    fn reconcile(&mut self, base: &[u8], remote: &[u8], at: u64) -> Result<Vec<u8>, String> {
        let base = if base.is_empty() {
            Profile::default()
        } else {
            strict(base, at)?.0
        };
        let (other, _) = strict(remote, at)?;
        let (mut merged, report) = file::merge(
            &self.doc,
            &other,
            Some(&file::Base::from_profile(&base)),
            at,
            &mut mint,
        );
        if let Some(layout) = shelf::synced(&self.doc, &other, Some(&base), &merged, &report) {
            write_layout(&mut merged, &layout, at);
        }
        drop_old_tombstones(&mut merged);
        // Initial saves from two brand-new tabs must converge on one id.
        merged.profile_id = other.profile_id;
        merged.stamp = ContentStamp::current(&tables());
        merged.written_ms = at;
        let data = file::encode(&merged, at).map_err(|_| MISSING)?;
        let (_, invalid) = strict(&data, at)?;
        assign(&mut merged, &invalid);
        let bytes = file::encode(&merged, at).map_err(|_| MISSING)?;
        self.attention = invalid;
        // The editor still shows this tab's books. One of them may have a new id now.
        let moved = shelf::follow(&self.doc, &merged, &report);
        let there = |id: &Id| moved.get(id).copied().unwrap_or(*id);
        for binding in self.books.values_mut() {
            let id = there(&binding.id);
            if id != binding.id
                && let Some(item) = merged.items.iter().find(|i| i.id == id)
            {
                (binding.id, binding.hash) = (id, file::item_content_hash(item));
            }
        }
        if let Some(shown) = &mut self.shown {
            for p in shown.places.iter_mut().chain([&mut shown.chosen]) {
                p.item = p.item.as_ref().map(there);
            }
        }
        self.doc = merged;
        #[cfg(target_arch = "wasm32")]
        {
            self.merged = true;
        }
        Ok(bytes)
    }

    /// The browser may finish an earlier write after a newer local edit
    /// failed encoding. Only a fresh, encodable edit can resume saving.
    #[cfg(any(target_arch = "wasm32", test))]
    fn acknowledge_write(&mut self, merged: bool) {
        if self.writable && self.state != MISSING {
            // The rest is saved, but a change is still waiting.
            self.state = if !self.unsaved.is_empty() {
                self.trouble()
            } else if merged {
                "Tabs merged · reload to refresh"
            } else {
                SAVED
            };
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn poll(&mut self) -> Option<Event> {
        use wasm_bindgen::JsCast;
        if let Some(text) = self.notice.take() {
            return Some(Event::Notice(text.into()));
        }
        match web::profile_signal() {
            0 => return None,
            1 => self.acknowledge_write(self.merged),
            2 => {
                self.replacing = false;
                self.recoverable = false;
                self.writable = false;
                self.state = "Save failed · download a backup";
                self.notice = Some("Save failed · back up in Settings / Profile");
            }
            3 => {
                let base = web::previous_profile();
                let remote = web::newer_profile();
                match self.reconcile(&base, &remote, now()) {
                    Ok(bytes) => web::retry_profile(&bytes),
                    Err(_) => {
                        self.writable = false;
                        self.state = "Tab conflict · save a backup";
                        self.notice = Some(self.state);
                    }
                }
            }
            6 if self.replacing => {
                self.replacing = false;
                self.writable = true;
                self.state = SAVED;
                if self.edited_during_recovery {
                    self.queue(now(), false);
                }
            }
            7 | 8 if self.replacing => {
                self.replacing = false;
                self.state = "Could not replace · reload before retrying";
                self.notice = Some("Stored copy unchanged · save a backup");
            }
            _ => {
                let value = web::take_profile_result();
                if let Some(bytes) = value.dyn_ref::<js_sys::Uint8Array>() {
                    return Some(
                        self.preview(&bytes.to_vec(), now())
                            .unwrap_or_else(Event::Message),
                    );
                }
                return value.as_string().map(Event::Message);
            }
        }
        Some(self.status())
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(module = "/src/profile_store.js")]
    extern "C" {
        pub fn random_label(dst: &mut [u8]);
        pub fn take_boot() -> JsValue;
        pub fn save_profile(data: &[u8], creation: bool);
        pub fn export_profile(parts: &js_sys::Array, name: &str, ext: &str, note: &str);
        pub fn pick_profile(limit: u32);
        pub fn cancel_profile_picker();
        pub fn profile_signal() -> u8;
        pub fn take_profile_result() -> JsValue;
        pub fn previous_profile() -> Vec<u8>;
        pub fn download_original() -> bool;
        pub fn recover_profile(data: &[u8]) -> bool;
        pub fn newer_profile() -> Vec<u8>;
        pub fn retry_profile(data: &[u8]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Saves a value the way the model does. `book.N` and `looks.N` stand for the player's N-th own
    /// book and its icons, in the one value that carries the list.
    fn save(w: &mut Workshop, s: &mut MemStorage, key: &str, value: &[u8]) {
        let place = |p: &str| key.strip_prefix(p).and_then(|n| n.parse::<usize>().ok());
        let (book, looks) = (place("book."), place("looks."));
        let Some(n) = book.or(looks) else {
            s.save(key, value);
            return w.record(s, key, value);
        };
        let mut list = wire(s);
        while own_places(&list).len() <= n {
            let handle = list.entries.iter().filter_map(|e| e.handle).max();
            list.entries.push(WireEntry {
                handle: Some(handle.map_or(0, |h| h + 1)),
                book: super::tests::book("New book"),
                changed: true,
                ..WireEntry::default()
            });
        }
        let at = own_places(&list)[n];
        let e = &mut list.entries[at];
        if book.is_some() {
            e.book = value.to_vec();
            e.changed = true;
        } else {
            e.looks = value.to_vec();
            e.painted = true;
            for (slot, look) in content::decode_looks_blob(value)
                .unwrap()
                .items
                .iter()
                .enumerate()
            {
                if *look != content::ItemLook::template(content::ItemKind::SLOT_DEFAULTS[slot]) {
                    e.newer_art &= !(1 << slot);
                }
            }
        }
        keep(w, s, list);
    }

    fn name_of(e: &WireEntry) -> String {
        if e.handle.is_none() {
            return e.origin.clone().unwrap();
        }
        proto::decode::<sim::Spellbook>(&e.book).unwrap().name
    }

    fn keep(w: &mut Workshop, s: &mut MemStorage, mut list: Wire) {
        let bytes = proto::encode(&list);
        w.record(s, keys::CODEX, &bytes);
        list.deleted.clear();
        for e in &mut list.entries {
            (e.changed, e.painted) = (false, false);
        }
        s.save(keys::CODEX, &proto::encode(&list));
    }

    fn wire(s: &MemStorage) -> Wire {
        s.load(keys::CODEX)
            .map(|b| proto::decode(&b).unwrap())
            .unwrap_or_default()
    }

    fn own_places(list: &Wire) -> Vec<usize> {
        (0..list.entries.len())
            .filter(|&i| list.entries[i].handle.is_some())
            .collect()
    }

    fn own_entry(s: &MemStorage, n: usize) -> Option<WireEntry> {
        let list = wire(s);
        own_places(&list).get(n).map(|&i| list.entries[i].clone())
    }

    fn own(s: &MemStorage, n: usize) -> Option<Vec<u8>> {
        own_entry(s, n).map(|e| e.book)
    }

    fn icons(s: &MemStorage, n: usize) -> Option<Vec<u8>> {
        own_entry(s, n).map(|e| e.looks).filter(|l| !l.is_empty())
    }

    fn book(name: &str) -> Vec<u8> {
        let mut book = tables().default_spellbook.clone();
        book.name = name.to_string();
        proto::encode(&book)
    }

    fn backup(w: &Workshop) -> Vec<u8> {
        file::encode(&w.doc, now()).unwrap()
    }

    fn load(bytes: &[u8]) -> (Workshop, MemStorage) {
        let mut w = Workshop::load(Some(bytes));
        assert!(w.writable, "saved profile unreadable: {}", w.state);
        let mut mem = MemStorage::default();
        w.populate(&mut mem);
        (w, mem)
    }

    #[test]
    fn session_warning_follows_real_storage_availability_and_not_library_size() {
        let mut new = Workshop::load(Some(&[]));
        assert!(!new.session_only());
        assert!(!new.needs_update());
        assert!(!Workshop::load(Some(&backup(&new))).session_only());
        assert!(Workshop::load(None).session_only());
        assert!(Workshop::load(Some(b"unreadable")).session_only());
        new.state = MISSING;
        for merged in [false, true] {
            new.acknowledge_write(merged);
            assert!(new.session_only());
            assert_eq!(new.state, MISSING);
        }
        new.queue(now(), false);
        new.acknowledge_write(false);
        assert_eq!(new.state, SAVED);
        assert!(!new.session_only());
    }

    #[test]
    fn custom_canvas_sizes_survive_profile_save_and_reload() {
        let (mut w, mut s) = load(&[]);
        let cat = crate::play::real_catalog();
        let stone = cat.mat("Stone").unwrap().0;
        let mut maps = Vec::new();
        for (index, (width, height)) in [
            (1024u16, 576u16),
            (1024, 256),
            (256, 512),
            (768, 432),
            (512, 288),
            (256, 160),
        ]
        .into_iter()
        .enumerate()
        {
            let mut doc = LevelDoc::empty();
            doc.w = width;
            doc.h = height;
            doc.name = format!("Island {index}");
            let mut cells = vec![0; usize::from(width) * usize::from(height)];
            let top = height * 3 / 4;
            cells[usize::from(width) * usize::from(top)..].fill(stone);
            doc.cells = std::sync::Arc::new(cells);
            doc.spawns = vec![(width / 4, top - 1), (width - width / 4 - 1, top - 1)];
            assert!(doc.validate_tables(&cat.tables).is_empty());
            let key = format!("map.{index}");
            let bytes = doc.to_bytes();
            save(&mut w, &mut s, &key, &bytes);
            maps.push((key, bytes));
        }
        let (_, restored) = load(&backup(&w));
        for (key, bytes) in maps {
            assert!(
                restored.load(&key).as_ref() == Some(&bytes),
                "{key} lost during profile round trip"
            );
        }
    }

    #[test]
    fn portable_data_round_trip_excludes_device_keys_and_reconnect_state() {
        let (mut w, mut s) = load(&[]);
        let look = crate::play::real_catalog().skins[1].1.clone();
        let mut outfit = look;
        outfit.epitaph = "My own note".into();
        let map = crate::play::real_catalog().arenas[0].1.clone();
        assert!(map.validate_tables(&tables()).is_empty());
        save(&mut w, &mut s, "map.0", &map.to_bytes());
        save(&mut w, &mut s, "book.0", &book("Tempest"));
        save(&mut w, &mut s, keys::SKIN, &outfit.to_bytes());
        save(&mut w, &mut s, keys::DISPLAY_NAME, b"Vesper");
        let config = Settings {
            ui: 42,
            master: 32,
            music: 73,
            muted: true,
            rain: false,
            colorblind: 2,
            reduced_flash: true,
            ..Settings::default()
        };
        save(&mut w, &mut s, keys::SETTINGS, &config.to_bytes());
        let complete = backup(&w);
        for key in [
            keys::TOUCH_CONTROLS,
            keys::KEYBINDS,
            keys::AUDIO,
            keys::VISUALS,
            "seat",
            "device",
            "room",
            "map.8",
        ] {
            save(&mut w, &mut s, key, b"local fixture");
        }
        assert_eq!(complete, backup(&w));
        let (w, reloaded) = load(&complete);
        assert_eq!(w.doc.synced_settings().unwrap().master, 32);
        assert_eq!(w.doc.synced_settings().unwrap().colorblind, 2);
        assert_eq!(reloaded.load(keys::DISPLAY_NAME), Some(b"Vesper".to_vec()));
        assert_eq!(reloaded.load(keys::SKIN), Some(outfit.to_bytes()));
        assert_eq!(own(&reloaded, 0), Some(book("Tempest")));
        assert_eq!(own(&reloaded, 1), None);
        let restored = LevelDoc::from_bytes(&reloaded.load("map.0").unwrap()).unwrap();
        assert_eq!(restored.to_level_blob(), map.to_level_blob());
        for key in [
            keys::AUDIO,
            keys::SETTINGS,
            keys::VISUALS,
            keys::TOUCH_CONTROLS,
            keys::KEYBINDS,
            "seat",
        ] {
            assert!(reloaded.load(key).is_none());
        }
    }

    #[test]
    fn separate_tabs_do_not_lose_the_same_recipe_or_an_in_flight_edit() {
        let (mut one, mut a) = load(&[]);
        save(&mut one, &mut a, "book.0", &book("First"));
        let base = backup(&one);
        let (mut two, mut b) = load(&base);
        save(&mut one, &mut a, "book.0", &book("Tide"));
        save(&mut two, &mut b, "book.0", &book("Cinder"));
        let result = two.reconcile(&base, &backup(&one), now()).unwrap();
        let (mut three, mut mem) = load(&result);
        let names = three
            .doc
            .items
            .iter()
            .filter(|i| !i.deleted)
            .map(|i| {
                content::decode_spellbook_doc(&i.bytes, &tables())
                    .unwrap()
                    .book
                    .name
            })
            .collect::<BTreeSet<_>>();
        assert_eq!(
            names,
            BTreeSet::from(["Cinder".to_owned(), "Tide".to_owned()])
        );
        assert_eq!(
            three
                .doc
                .items
                .iter()
                .filter(|i| i.name.ends_with(" (copy)"))
                .count(),
            1
        );
        assert!(own(&mem, 1).is_some());
        let (mut stale, mut old) = load(&result);
        save(&mut three, &mut mem, "book.0", &book("Foreground"));
        save(&mut stale, &mut old, keys::DISPLAY_NAME, b"Reed");
        stale.reconcile(&result, &backup(&three), now()).unwrap();
        // That other tab has updated the profile but our editor still holds
        // the old book. Saving it may not destroy the intervening edit.
        save(&mut stale, &mut old, "book.0", &book("Old draft"));
        let (merged, again) = load(&backup(&stale));
        assert_eq!(merged.doc.display_name(), Some("Reed"));
        assert_eq!(own(&again, 0), Some(book("Old draft")));
        assert_eq!(merged.doc.item_counts().spellbooks, 3);
        assert!(
            merged
                .doc
                .items
                .iter()
                .any(|i| !i.deleted && i.name == "Foreground")
        );
    }

    #[test]
    fn first_two_tabs_with_no_base_preserve_unrelated_creations() {
        let (mut tab1, mut first) = load(&[]);
        let (mut tab2, mut second) = load(&[]);
        save(&mut tab1, &mut first, "book.0", &book("Ignition"));
        save(
            &mut tab2,
            &mut second,
            keys::SKIN,
            &SkinDoc::preset(0).to_bytes(),
        );
        let bytes = tab2.reconcile(&[], &backup(&tab1), now()).unwrap();
        let (doc, s) = load(&bytes);
        assert_eq!(doc.doc.profile_id, tab1.doc.profile_id);
        assert!(s.load(keys::SKIN).is_some());
        assert_eq!(own(&s, 0), Some(book("Ignition")));
    }

    fn check_recovery_policy(bytes: Vec<u8>, allow: bool) {
        use ui::{UiAction, ids};
        let original = bytes.clone();
        let mut w = Workshop::load(Some(&bytes));
        assert!(!w.writable && w.recoverable);
        let before = w.doc.clone();
        let mut ui = ui::UiModel::new(crate::play::real_catalog(), 123);
        ui.update(UiAction::Key("Comma".into()));
        ui.update(UiAction::Click(ids::TAB_SETTINGS_PROFILE.id()));
        ui.update(UiAction::Profile(w.status()));
        ui.update(UiAction::Click(ids::BTN_PROFILE_RECOVERY.id()));
        let nodes = ui.view().nodes;
        assert!(nodes[&ids::BTN_PROFILE_DOWNLOAD_ORIGINAL.id()].enabled);
        assert_eq!(
            nodes.contains_key(&ids::BTN_PROFILE_START_FRESH.id()),
            allow
        );
        // Native tests have no IDB. An allowed operation reaches the
        // platform boundary, a protected record is refused before it.
        let refused = w.handle(Op::Recover).unwrap_err();
        if allow {
            assert_eq!(refused, "Browser storage is unavailable.");
        } else {
            let header = &nodes[&ids::READOUT_PROFILE_SUMMARY.id()];
            assert!(header.label.contains("Reload to update"));
            assert!(header.value.as_deref().unwrap().contains("still here"));
            assert!(refused.contains("Reload to update"));
            assert!(
                ui.update(UiAction::Click(ids::BTN_PROFILE_START_FRESH.id()))
                    .is_empty()
            );
            assert!(
                !ui.view()
                    .nodes
                    .contains_key(&ids::BTN_PROFILE_CONFIRM_FRESH.id())
            );
        }
        assert_eq!(before, w.doc);
        assert!(!w.writable);
        assert_eq!(bytes, original);
    }

    fn mixed_stamp(change_version: bool, change_content: bool, partial: bool) -> Vec<u8> {
        let (mut w, mut mem) = load(&[]);
        save(&mut w, &mut mem, "book.0", &book("Phoenix"));
        if change_version {
            w.doc.stamp.sim_version += 1;
        }
        if change_content {
            w.doc.stamp.content_hash ^= 1;
        }
        if partial {
            w.doc.items[0].bytes = vec![0, 1, 2];
        }
        let bytes = backup(&w);
        let (_, report) = read_backup(&bytes, now()).unwrap();
        assert_eq!(!report.skipped.is_empty(), partial);
        bytes
    }

    #[test]
    fn newer_container_can_be_downloaded_but_not_reset() {
        let mut bytes = mixed_stamp(false, false, false);
        bytes[4..6].copy_from_slice(&(file::PROFILE_FORMAT + 1).to_le_bytes());
        let end = bytes.len() - file::PROFILE_CHECKSUM_LEN;
        let sum = file::xxh3_64(&bytes[..end]).to_le_bytes();
        bytes[end..].copy_from_slice(&sum);
        check_recovery_policy(bytes, false);
    }

    #[test]
    fn clean_other_build_is_writable_and_keeps_every_item_after_an_edit() {
        for (sim_change, content_change) in [(true, false), (false, true), (true, true)] {
            let bytes = mixed_stamp(sim_change, content_change, false);
            let (mut w, mut mem) = load(&bytes);
            assert!(w.writable && !w.recoverable);
            assert!(matches!(
                w.status(),
                Event::Status {
                    recoverable: false,
                    allow_fresh: false,
                    ..
                }
            ));
            assert_eq!(own(&mem, 0), Some(book("Phoenix")));
            assert!(w.handle(Op::Recover).is_err());
            let original = w.doc.items.clone();
            assert_ne!(w.doc.stamp, ContentStamp::current(&tables()));
            save(&mut w, &mut mem, keys::DISPLAY_NAME, b"Indigo");
            let (reopened, stored) = load(&backup(&w));
            assert_eq!(reopened.doc.items, original);
            assert_eq!(reopened.doc.stamp, ContentStamp::current(&tables()));
            assert_eq!(reopened.doc.display_name(), Some("Indigo"));
            assert_eq!(own(&stored, 0), Some(book("Phoenix")));
        }
    }

    #[test]
    fn clean_older_build_merges_through_file_and_second_tab_paths() {
        let (mut old, mut src) = load(&[]);
        save(&mut old, &mut src, "book.0", &book("Ocean"));
        save(&mut old, &mut src, "book.1", &book("Aurora"));
        old.doc.stamp.sim_version -= 1;
        old.doc.stamp.content_hash ^= 1;
        for item in &mut old.doc.items {
            item.stamp = old.doc.stamp;
        }
        let prior = backup(&old);
        for file_import in [true, false] {
            let (mut current, mut mem) = load(&[]);
            save(&mut current, &mut mem, "book.0", &book("Cinder"));
            if file_import {
                current.preview(&prior, now()).unwrap();
                current.apply(false, now()).unwrap();
            } else {
                current.reconcile(&[], &prior, now()).unwrap();
            }
            let (reopened, stored) = load(&backup(&current));
            assert_eq!(reopened.doc.stamp, ContentStamp::current(&tables()));
            // The list of this tab first, then what came from the other one, newest first.
            let names: Vec<_> = wire(&stored).entries.iter().map(name_of).collect();
            assert_eq!(names[0], "Cinder");
            assert_eq!(names.len(), 3);
            assert!(names.contains(&"Ocean".to_owned()) && names.contains(&"Aurora".to_owned()));
        }
    }

    #[test]
    fn partial_other_writer_is_not_mistaken_for_a_corrupt_local_file() {
        check_recovery_policy(mixed_stamp(true, false, true), false);
        check_recovery_policy(mixed_stamp(false, true, true), false);
    }

    #[test]
    fn partial_read_from_this_build_can_be_replaced_explicitly() {
        check_recovery_policy(mixed_stamp(false, false, true), true);
    }

    #[test]
    fn checksum_damage_allows_confirmed_recovery() {
        let mut bytes = mixed_stamp(false, false, false);
        *bytes.last_mut().unwrap() ^= 1;
        check_recovery_policy(bytes, true);
    }

    #[test]
    fn truncated_file_allows_confirmed_recovery() {
        let mut bytes = mixed_stamp(false, false, false);
        bytes.truncate(12);
        check_recovery_policy(bytes, true);
    }

    #[test]
    fn foreign_garbage_and_bundles_allow_confirmed_recovery() {
        check_recovery_policy(b"no known format".to_vec(), true);
        let bundle = file::encode_bundle(&[], ContentStamp::current(&tables()), now()).unwrap();
        check_recovery_policy(bundle, true);
    }

    #[test]
    fn only_an_actual_unreadable_record_offers_recovery() {
        for bytes in [None, Some(&[][..])] {
            let mut w = Workshop::load(bytes);
            assert!(!w.recoverable);
            assert!(w.handle(Op::DownloadOriginal).is_err());
            assert!(w.handle(Op::Recover).is_err());
        }
        let mut bad = Workshop::load(Some(b"broken"));
        assert!(!bad.writable && bad.recoverable);
        let mut mem = MemStorage::default();
        save(&mut bad, &mut mem, "book.0", &book("Temporary"));
        assert!(!bad.writable && bad.recoverable);
        assert!(strict(&backup(&bad), now()).is_ok());
        let clean = Workshop::load(Some(&backup(&bad)));
        assert!(clean.writable && !clean.recoverable);
    }

    #[test]
    fn a_repaired_legacy_title_stays_editable_in_its_original_slot() {
        let (mut w, mut store) = load(&[]);
        save(&mut w, &mut store, "book.0", &book("Tide"));
        w.doc.items[0].slot = Some(1);
        let mut old = tables().default_spellbook.clone();
        old.name = " \u{200b} ".into();
        w.doc.items[0].bytes = content::spellbook_bytes(&old);
        let (loaded, fresh) = load(&backup(&w));
        assert!(loaded.writable && loaded.attention.is_empty());
        assert_eq!(own(&fresh, 0), Some(book("Codex 2")));
        let (_, next) = load(&backup(&loaded));
        assert_eq!(own(&next, 0), Some(book("Codex 2")));
    }

    #[test]
    fn a_stored_book_that_would_lose_pixels_requires_recovery_but_manual_import_keeps_the_book() {
        let mut looks = content::ItemLooks::default_templates();
        looks.items[0].pixels = Some(vec![0; 256]);
        let mut b: sim::Spellbook = proto::decode(&book("Ember")).unwrap();
        for named in [false, true] {
            if named {
                b.spell_names[0] = "Kindling".to_owned();
            }
            let (mut saved, mut mem) = load(&[]);
            save(&mut saved, &mut mem, "book.0", &proto::encode(&b));
            // Bypass the encoder's pixel checks, but use the actual document
            // layout. In particular Format 3 predates shortcut labels.
            let raw = if named {
                let mut raw = vec![content::items::SPELLBOOK_FORMAT_NAMED];
                raw.extend_from_slice(&proto::encode(&(&b, Some(&looks))));
                raw
            } else {
                let mut raw = content::spellbook_bytes(&b);
                raw[0] = content::SPELLBOOK_FORMAT_ITEMS;
                raw.extend_from_slice(&proto::encode(&Some(&looks)));
                raw
            };
            saved.doc.items[0].bytes = raw;
            let bytes = backup(&saved);
            let mut failed = Workshop::load(Some(&bytes));
            assert!(!failed.writable && failed.recoverable);
            let Event::Preview(summary) = failed.preview(&bytes, now()).unwrap() else {
                panic!()
            };
            assert!(summary.contains("1 art reset"));
            failed.apply(false, now()).unwrap();
            failed.populate(&mut mem);
            assert_eq!(own(&mem, 0), Some(proto::encode(&b)));
            assert!(!failed.writable);
        }
    }

    #[test]
    fn malformed_storage_is_never_replaced_and_preview_is_reversible() {
        assert!(!Workshop::load(None).writable);
        assert!(!Workshop::load(Some(b"broken")).writable);
        let (mut local, mut s) = load(&[]);
        save(&mut local, &mut s, "book.0", &book("Existing"));
        let original = backup(&local);
        let (mut other, mut t) = load(&[]);
        save(&mut other, &mut t, "book.0", &book("Backup"));
        let file = backup(&other);
        assert!(matches!(
            local.preview(&file, now()).unwrap(),
            Event::Preview(_)
        ));
        assert_eq!(backup(&local), original);
        local.operate(Op::Cancel);
        assert!(local.apply(true, now()).is_err());
        assert_eq!(backup(&local), original);
        local.preview(&file, now()).unwrap();
        let mut broken = file.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(local.preview(&broken, now()).is_err());
        assert!(local.apply(true, now()).is_err());
        assert!(local.reconcile(&[], &broken, now()).is_err());
        assert_eq!(backup(&local), original);
        local.preview(&file, now()).unwrap();
        local.apply(false, now()).unwrap();
        assert_eq!(local.doc.item_counts().spellbooks, 2);
        local.preview(&file, now()).unwrap();
        local.apply(true, now()).unwrap();
        local.populate(&mut s);
        assert_eq!(own(&s, 0), Some(book("Backup")));
        assert!(own(&s, 1).is_none());
    }

    #[test]
    fn art_survives_a_conflict_copy_and_both_books_are_in_the_list() {
        let (mut a, mut s) = load(&[]);
        for n in 0..3 {
            save(
                &mut a,
                &mut s,
                &format!("book.{n}"),
                &book(&format!("Book {n}")),
            );
        }
        let base = backup(&a);
        let (mut b, mut t) = load(&base);
        let mut looks = content::ItemLooks::default_templates();
        looks.items[0] = content::ItemLook::template(content::ItemKind::Brooch);
        let paint = looks.to_blob().unwrap();
        save(&mut b, &mut t, "looks.0", &paint);
        save(&mut a, &mut s, "book.0", &book("A new name"));
        let data = b.reconcile(&base, &backup(&a), now()).unwrap();
        let (w, mem) = load(&data);
        assert_eq!(w.extras().count(), 0);
        let list = wire(&mem).entries;
        assert_eq!(list.len(), 4);
        let painted: Vec<_> = list.iter().filter(|e| e.looks == paint).collect();
        assert_eq!(painted.len(), 1);
        assert_eq!(name_of(painted[0]), "Book 0");
        assert!(list.iter().any(|e| name_of(e) == "A new name"));
    }

    #[test]
    fn future_templates_render_as_defaults_and_survive_edits_until_explicitly_repainted() {
        let (mut authored, mut s) = load(&[]);
        save(&mut authored, &mut s, "book.0", &book("Legacy"));
        let mut looks = content::ItemLooks::default_templates();
        looks.items[1].kind = 240;
        looks.items[1].pixels = Some(vec![26; 256]);
        looks.custom[1] = [47, 112, 35];
        looks.items[3] = content::ItemLook::template(content::ItemKind::Brooch);
        let raw = looks.items[1].clone();
        let credit = Some(file::Provenance::Player {
            name: "Reed".into(),
        });
        let item = &mut authored.doc.items[0];
        item.provenance = credit.clone();
        item.bytes = file::encode_stored_book(&content::SpellbookDoc::with_looks(
            proto::decode(&book("Legacy")).unwrap(),
            looks,
        ))
        .unwrap();
        let original = item.bytes.clone();
        let (mut w, mut mem) = load(&backup(&authored));
        assert_eq!(w.doc.items[0].bytes, original);
        let shelf = own_entry(&mem, 0).unwrap();
        assert_eq!(shelf.newer_art, 2);
        assert_eq!(shelf.newer_inks, [0, 0b10, 0, 0, 0, 0, 0]);
        let mut shown = content::decode_looks_blob(&icons(&mem, 0).unwrap()).unwrap();
        assert_eq!(
            shown.items[1],
            content::ItemLook::template(content::ItemKind::Amulet)
        );
        assert_eq!(
            shown.items[3],
            content::ItemLook::template(content::ItemKind::Brooch)
        );
        let stored = |w: &Workshop| {
            file::decode_stored_book(&w.doc.items[0].bytes, &tables())
                .unwrap()
                .effective_looks()
        };
        save(&mut w, &mut mem, "book.0", &book("New title"));
        assert_eq!(stored(&w).items[1], raw);
        shown.items[5] = content::ItemLook::template(content::ItemKind::Bracer);
        save(&mut w, &mut mem, "looks.0", &shown.to_blob().unwrap());
        assert_eq!(stored(&w).items[1], raw);
        assert_eq!(stored(&w).items[5], shown.items[5]);
        assert_eq!(w.doc.items[0].provenance, credit);
        shown.items[1] = content::ItemLook::template(content::ItemKind::Brooch);
        save(&mut w, &mut mem, "looks.0", &shown.to_blob().unwrap());
        assert_eq!(stored(&w), shown);
        assert_eq!(own_entry(&mem, 0).unwrap().newer_art, 0);
        shown.items[1] = content::ItemLook::template(content::ItemKind::Amulet);
        save(&mut w, &mut mem, "looks.0", &shown.to_blob().unwrap());
        assert_eq!(stored(&w), shown);
    }

    #[test]
    fn extra_outfit_changes_equipped_art_and_survives_reload() {
        let (mut w, mut s) = load(&[]);
        let (mut o, mut t) = load(&[]);
        let outfits = &crate::play::real_catalog().skins;
        save(&mut w, &mut s, keys::SKIN, &outfits[0].1.to_bytes());
        save(&mut o, &mut t, keys::SKIN, &outfits[1].1.to_bytes());
        w.preview(&backup(&o), now()).unwrap();
        w.apply(false, now()).unwrap();
        w.populate(&mut s);
        assert_eq!(s.load(keys::SKIN), Some(outfits[0].1.to_bytes()));
        w.browse(0);
        w.restore(now()).unwrap();
        let (restored, mem) = load(&backup(&w));
        assert_eq!(restored.extras().count(), 1);
        assert_eq!(mem.load(keys::SKIN), Some(outfits[1].1.to_bytes()));
    }

    fn names(s: &MemStorage) -> Vec<String> {
        wire(s).entries.iter().map(name_of).collect()
    }

    /// The list as the model shows it, and the name of the equipped book.
    fn shown(s: &MemStorage) -> (ui::UiModel, Vec<String>, String) {
        let mut m = ui::UiModel::new(crate::play::real_catalog(), 1);
        m.update(ui::UiAction::Loaded {
            key: keys::CODEX.into(),
            bytes: s.load(keys::CODEX),
        });
        let names = m.codex().entries.iter().map(|e| e.book.name.clone());
        let (names, equipped) = (names.collect(), m.lab_book().name.clone());
        (m, names, equipped)
    }

    const READY: [&str; 5] = ["Ignis", "Volta", "Vial", "Geoclast", "Zephyr"];

    fn after_ready(own: &[&str]) -> Vec<String> {
        READY.iter().chain(own).map(|n| (*n).to_owned()).collect()
    }

    /// Written by the client before the list (three slots). See `tests/profiles/README.md`.
    macro_rules! old_profile {
        ($name:literal) => {
            include_bytes!(concat!("../../../tests/profiles/", $name, ".artificers"))
        };
    }

    #[test]
    fn every_book_of_an_old_profile_is_in_the_list_in_its_old_order() {
        for (bytes, own, equipped) in [
            (&old_profile!("empty-profile")[..], &[][..], "Ignis"),
            (
                &old_profile!("three-slots")[..],
                &["Nightbird", "Kelpsong", "Rustgate"][..],
                "Nightbird",
            ),
            (
                &old_profile!("only-third-slot")[..],
                &["Lonely"][..],
                "Lonely",
            ),
        ] {
            let (mut w, mut s) = load(bytes);
            let before = w.doc.items.clone();
            let (_, list, chosen) = shown(&s);
            assert_eq!(list, after_ready(own));
            assert_eq!(chosen, equipped);
            // Any later save keeps every byte of them.
            save(&mut w, &mut s, keys::DISPLAY_NAME, b"Reed");
            let (again, s) = load(&backup(&w));
            for old in &before {
                let new = again.doc.items.iter().find(|i| i.id == old.id).unwrap();
                assert_eq!((&new.bytes, &new.name), (&old.bytes, &old.name));
            }
            assert_eq!(shown(&s).1, after_ready(own));
        }
    }

    #[test]
    fn old_books_keep_their_shortcuts_titles_and_icons() {
        let (_, s) = load(old_profile!("three-slots"));
        let presets = &crate::play::real_catalog().presets;
        for (n, (made, title)) in [(1, "Lull"), (2, ""), (3, "Hinge")].into_iter().enumerate() {
            let book: sim::Spellbook = proto::decode(&own(&s, n).unwrap()).unwrap();
            // Ready-made recipes may change later. Then only the shape can be compared.
            assert_eq!(book.spells.len(), presets[made].spells.len());
            assert_eq!(book.spell_names[6], title);
            assert_eq!(icons(&s, n).is_some(), n == 1);
        }
    }

    #[test]
    fn further_copies_of_an_old_profile_follow_its_slots() {
        let (_, s) = load(old_profile!("three-slots-and-extras"));
        let list = shown(&s).1;
        // Merging that backup had put its two books into the first slots.
        assert_eq!(list[..8], after_ready(&["Lantern", "Gravel", "Rustgate"]));
        let mut extras = list[8..].to_vec();
        extras.sort();
        assert_eq!(extras, ["Kelpsong", "Nightbird"]);
    }

    #[test]
    fn books_from_before_emitters_stay_stored_as_they_are() {
        let (mut w, mut s) = load(old_profile!("before-emitters"));
        let before: BTreeMap<_, _> = w
            .doc
            .items
            .iter()
            .map(|i| (i.id, i.bytes.clone()))
            .collect();
        assert_eq!(before.len(), 3);
        // Save something else in the list, as the model would.
        let mut list = wire(&s);
        list.entries.reverse();
        keep(&mut w, &mut s, list);
        let (again, _) = load(&backup(&w));
        for (id, bytes) in before {
            let now = again.doc.items.iter().find(|i| i.id == id).unwrap();
            assert!(!now.deleted);
            assert_eq!(now.bytes, bytes);
        }
    }

    #[test]
    fn a_player_is_told_about_books_that_cannot_be_opened() {
        const NOTE: &str = "3 books from another version are kept, but can't be opened.";
        let bytes = old_profile!("before-emitters");
        // Before restoring a backup, ...
        let (mut w, _) = load(&[]);
        let Event::Preview(summary) = w.preview(bytes, now()).unwrap() else {
            panic!()
        };
        assert!(summary.starts_with("3 books"), "{summary}");
        assert!(summary.contains(NOTE), "{summary}");
        // ... on the profile page of somebody who already has them, ...
        let (mut w, mut s) = load(bytes);
        for item in &w.doc.items {
            let mut doc = file::decode_stored_book(&item.bytes, &tables()).unwrap();
            assert!(content::upgrade_workshop_book(&tables(), &mut doc.book).is_err());
        }
        let told = |w: &Workshop| match w.status() {
            Event::Status { counts, .. } => counts.contains(NOTE),
            _ => false,
        };
        assert!(told(&w));
        // ... and in the list, on desktop and phone, also after a save of another book.
        for _ in 0..2 {
            for layout in [ui::LayoutMode::Desktop, ui::LayoutMode::CompactTouch] {
                use ui::{UiAction, ids};
                let (mut m, list, _) = shown(&s);
                assert_eq!(list, after_ready(&[]));
                m.set_layout(layout);
                let note = |m: &ui::UiModel| {
                    let nodes = m.view().nodes;
                    let kept = nodes.get(&ids::READOUT_CODEX_KEPT.id())?;
                    kept.value.clone()
                };
                m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
                let beside = layout == ui::LayoutMode::Desktop;
                assert_eq!(note(&m).as_deref(), beside.then_some(NOTE));
                m.update(UiAction::Click(ids::BTN_CRAFT_BOOKS.id()));
                assert_eq!(note(&m).as_deref(), Some(NOTE));
            }
            let (mut m, _, _) = shown(&s);
            for id in [ui::ids::STATION_HUB_CRAFTING, ui::ids::BTN_CRAFT_SAVE_BACK] {
                m.update(ui::UiAction::Click(id.id()));
            }
            let bytes = m.codex().wire(m.codex(), 0);
            keep(&mut w, &mut s, proto::decode(&bytes).unwrap());
            (w, s) = load(&backup(&w));
            assert!(told(&w));
        }
        let (w, s) = load(old_profile!("three-slots"));
        assert_eq!(shown(&s).0.codex().kept(), 0);
        assert!(!told(&w));
    }

    #[test]
    fn the_number_of_books_is_the_same_in_the_list_the_profile_and_a_backup() {
        let agree = |w: &mut Workshop, s: &MemStorage| {
            let (mut m, _, _) = shown(s);
            for id in [ui::ids::STATION_HUB_CRAFTING, ui::ids::BTN_CRAFT_BOOKS] {
                m.update(ui::UiAction::Click(id.id()));
            }
            let count = m.view().nodes[&ui::ids::READOUT_CODEX_COUNT.id()].clone();
            let list = count.value.unwrap();
            let Event::Status { counts, .. } = w.status() else {
                panic!()
            };
            assert!(
                counts.starts_with(&format!("{list} · ")),
                "{list}: {counts}"
            );
            let Event::Preview(file) = w.preview(&backup(w), now()).unwrap() else {
                panic!()
            };
            assert!(file.starts_with(&format!("{list} · ")), "{list}: {file}");
            list
        };
        let (mut w, s) = load(&[]);
        assert_eq!(agree(&mut w, &s), "5 ready-made books");
        let (mut w, s) = load(old_profile!("before-emitters"));
        let told = "3 books, and 5 ready-made ones unchanged";
        assert_eq!(agree(&mut w, &s), told);
        let (mut w, mut s) = load(old_profile!("three-slots"));
        assert_eq!(agree(&mut w, &s), told);
        // One ready-made book changed, one removed, one of the player's own removed.
        let mut list = wire(&s);
        let mine = std::mem::take(&mut list.entries);
        let made = |n: &str| WireEntry {
            origin: Some(n.into()),
            ..WireEntry::default()
        };
        let mut volta = made("Volta");
        volta.handle = Some(9);
        volta.book = book("Volta");
        volta.changed = true;
        list.entries = vec![mine[0].clone(), volta, made("Ignis"), mine[1].clone()];
        list.deleted = vec![mine[2].handle.unwrap()];
        list.removed = vec!["Vial".into()];
        keep(&mut w, &mut s, list);
        let (mut w, s) = load(&backup(&w));
        // Zephyr and Geoclast were never mentioned, so the list adds them to Ignis.
        assert_eq!(
            agree(&mut w, &s),
            "3 books, and 3 ready-made ones unchanged"
        );
    }

    #[test]
    fn order_edits_removals_and_the_equipped_book_survive_a_reload() {
        let (mut w, mut s) = load(old_profile!("three-slots"));
        let mut list = wire(&s);
        let made = |n: &str| WireEntry {
            origin: Some(n.into()),
            ..WireEntry::default()
        };
        let mine = std::mem::take(&mut list.entries);
        let mut volta = made("Volta");
        volta.handle = Some(9);
        volta.book = book("Volta");
        volta.changed = true;
        list.entries = vec![
            mine[2].clone(),
            volta,
            made("Zephyr"),
            mine[0].clone(),
            made("Ignis"),
        ];
        list.deleted = vec![mine[1].handle.unwrap()];
        list.removed = vec!["Vial".into(), "Geoclast".into()];
        list.chosen = (None, Some("Zephyr".into()));
        keep(&mut w, &mut s, list);
        let (again, s) = load(&backup(&w));
        let want = ["Rustgate", "Volta", "Zephyr", "Nightbird", "Ignis"];
        let (_, list, equipped) = shown(&s);
        assert_eq!(list, want);
        assert_eq!(equipped, "Zephyr");
        assert_eq!(wire(&s).entries[1].origin.as_deref(), Some("Volta"));
        assert_eq!(again.doc.item_counts().spellbooks, 3);
        assert_eq!(again.doc.item_counts().tombstones, 1);
    }

    #[test]
    fn a_book_that_the_list_leaves_out_is_kept() {
        let (mut w, mut s) = load(old_profile!("three-slots"));
        let mut list = wire(&s);
        list.entries.remove(1);
        keep(&mut w, &mut s, list);
        let (_, s) = load(&backup(&w));
        assert_eq!(names(&s), ["Nightbird", "Kelpsong", "Rustgate"]);
    }

    #[test]
    fn books_of_two_tabs_all_stay() {
        let (mut one, mut a) = load(old_profile!("three-slots"));
        let base = backup(&one);
        let (mut two, mut b) = load(&base);
        save(&mut one, &mut a, "book.3", &book("From one"));
        save(&mut two, &mut b, "book.3", &book("From two"));
        // This tab removes a book that the other one is changing.
        save(&mut one, &mut a, "book.0", &book("Changed"));
        let mut list = wire(&b);
        list.deleted = vec![list.entries.remove(0).handle.unwrap()];
        keep(&mut two, &mut b, list);
        let bytes = two.reconcile(&base, &backup(&one), now()).unwrap();
        let mut list = names(&load(&bytes).1);
        list.sort();
        assert_eq!(
            list,
            ["Changed", "From one", "From two", "Kelpsong", "Rustgate"]
        );
    }

    #[test]
    fn a_full_list_and_many_removals_still_save() {
        let (mut w, mut s) = load(&[]);
        let mut list = wire(&s);
        list.entries = (0..file::MAX_SPELLBOOKS as u32)
            .map(|h| WireEntry {
                handle: Some(h),
                origin: (h < 5).then(|| READY[h as usize].into()),
                book: book(&format!("Book {h}")),
                changed: true,
                ..WireEntry::default()
            })
            .collect();
        keep(&mut w, &mut s, list);
        let (mut w, mut s) = load(&backup(&w));
        assert_eq!(names(&s).len(), file::MAX_SPELLBOOKS);
        assert_eq!(names(&s)[127], "Book 127");
        // More books thrown away than the profile has room to remember.
        for h in 1000..1000 + 2 * file::MAX_TOMBSTONES as u32 {
            let mut list = wire(&s);
            list.deleted = vec![list.entries.pop().unwrap().handle.unwrap()];
            list.entries.push(WireEntry {
                handle: Some(h),
                book: book(&format!("Try {h}")),
                changed: true,
                ..WireEntry::default()
            });
            keep(&mut w, &mut s, list);
        }
        let (_, s) = load(&backup(&w));
        assert_eq!(names(&s).len(), file::MAX_SPELLBOOKS);
        assert_eq!(names(&s)[126], "Book 126");
    }

    /// This file was a list of 62 books from the new client. The old client then opened it, renamed
    /// the first book and saved.
    #[test]
    fn a_list_that_went_through_the_old_client_keeps_every_book_and_the_order() {
        let (w, s) = load(old_profile!("back-from-old"));
        let mut want: Vec<String> = [
            "Edited by old",
            "Zephyr",
            "Volta",
            "Nightbird",
            "Rustgate",
            "Gravel",
            "Lantern",
            "Ignis",
        ]
        .map(str::to_owned)
        .into();
        want.extend((100..154).map(|n| format!("Book {n}")));
        let (_, list, equipped) = shown(&s);
        assert_eq!(list, want);
        assert_eq!(equipped, "Zephyr");
        assert_eq!(wire(&s).entries[2].origin.as_deref(), Some("Volta"));
        assert_eq!(wire(&s).removed, ["Vial", "Geoclast"]);
        assert_eq!(w.doc.item_counts().spellbooks, 60);
    }

    #[test]
    fn an_older_client_finds_the_first_three_books_in_its_slots() {
        let (mut w, mut s) = load(old_profile!("three-slots-and-extras"));
        let mut list = wire(&s);
        list.entries.reverse();
        let want: Vec<_> = list.entries.iter().map(name_of).collect();
        keep(&mut w, &mut s, list);
        let mut slots: Vec<_> = w
            .doc
            .items
            .iter()
            .filter_map(|i| Some((i.slot?, i)))
            .collect();
        slots.sort_by_key(|(n, _)| *n);
        let found: Vec<_> = slots.iter().map(|(_, i)| i.name.clone()).collect();
        assert_eq!(found, want);
        assert_eq!(slots[0].0, 0);
        // It empties the slots it has no room for. The order comes back all the same.
        for i in &mut w.doc.items {
            i.slot = i.slot.filter(|n| *n < 3);
        }
        let (_, s) = load(&backup(&w));
        assert_eq!(names(&s), want);
    }
    fn review_list(n: usize) -> (Workshop, MemStorage) {
        let (mut w, mut s) = load(&[]);
        let mut list = wire(&s);
        list.entries = (0..n as u32)
            .map(|h| WireEntry {
                handle: Some(h),
                book: book(&format!("Test {h}")),
                changed: true,
                ..Default::default()
            })
            .collect();
        list.chosen = (Some(0), None);
        keep(&mut w, &mut s, list);
        load(&backup(&w))
    }

    #[test]
    fn review_other_tab_selecting_a_book_keeps_my_reorder() {
        let (mut a, sa) = review_list(3);
        let base = backup(&a);
        let (mut b, sb) = load(&base);
        let mut ma = wire(&sa);
        let mut mb = wire(&sb);
        ma.entries.swap(1, 2);
        mb.chosen = (mb.entries[1].handle, None);
        let at = now();
        a.keep_books(&proto::encode(&ma), at).unwrap();
        b.keep_books(&proto::encode(&mb), at + 1).unwrap();
        let merged = b.reconcile(&base, &backup(&a), at + 2).unwrap();
        let (_, out) = load(&merged);
        assert_eq!(shown(&out).2, "Test 1");
        assert_eq!(names(&out), ["Test 0", "Test 2", "Test 1"]);
    }

    #[test]
    fn review_conflicting_edits_keep_the_chosen_recipe() {
        let (mut a, sa) = review_list(2);
        let base = backup(&a);
        let (mut b, sb) = load(&base);
        let mut ma = wire(&sa);
        let mut mb = wire(&sb);
        ma.entries[1].book = book("Chosen");
        ma.entries[1].changed = true;
        ma.chosen = (ma.entries[1].handle, None);
        mb.entries[1].book = book("Other");
        mb.entries[1].changed = true;
        let at = now();
        a.keep_books(&proto::encode(&ma), at).unwrap();
        b.keep_books(&proto::encode(&mb), at + 1).unwrap();
        let merged = b.reconcile(&base, &backup(&a), at + 2).unwrap();
        let (_, out) = load(&merged);
        let (_, list, chosen) = shown(&out);
        assert!(list.contains(&"Chosen".to_string()) && list.contains(&"Other".to_string()));
        assert_eq!(chosen, "Chosen", "{list:?}");
    }

    #[test]
    fn review_two_intentional_identical_books_survive_unrelated_tab_updates() {
        let (mut a, mut sa) = review_list(2);
        save(&mut a, &mut sa, "book.1", &book("Test 0"));
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        assert_eq!(names(&sb), ["Test 0", "Test 0"]);
        save(&mut a, &mut sa, keys::DISPLAY_NAME, b"Left");
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Right");
        let merged = b.reconcile(&base, &backup(&a), now()).unwrap();
        assert_eq!(names(&load(&merged).1), ["Test 0", "Test 0"]);
    }

    #[test]
    fn review_a_full_legacy_profile_only_needs_one_removal_to_add_one() {
        for n in [124, 128] {
            let (mut w, _) = review_list(n);
            w.doc.fields.retain(|f| f.key != file::FIELD_CODEX);
            let (_, s) = load(&backup(&w));
            let (model, list, chosen) = shown(&s);
            assert_eq!(chosen, "Test 0");
            assert_eq!(list.len(), n + READY.len());
            assert_eq!(list.last().unwrap(), &format!("Test {}", n - 1));
            let mut codex = model.codex().clone();
            codex.entries.pop();
            assert!(
                !codex.is_full(),
                "after a removal from {n}, still full with {} rows",
                codex.entries.len()
            );
        }
    }

    #[test]
    fn review_full_import_preserves_order_and_equipment_on_conflict() {
        let (mut local, s) = review_list(128);
        let (mut incoming, mut other) = load(&backup(&local));
        save(&mut incoming, &mut other, "book.0", &book("Incoming"));
        for i in &mut local.doc.items {
            i.updated = now().saturating_sub(100);
        }
        let before = names(&s);
        local.preview(&backup(&incoming), now()).unwrap();
        local.apply(false, now()).unwrap();
        let (_, out) = load(&backup(&local));
        let after = names(&out);
        assert_eq!(after.len(), 128);
        assert!(after.contains(&before[0]));
        assert_eq!(
            shown(&out).2,
            before[0],
            "first={:?} last={:?}",
            after.first(),
            after.last()
        );
        assert_eq!(after, before);
    }

    #[test]
    fn review_unknown_order_field_survives_a_book_edit() {
        let (mut w, _) = review_list(2);
        let future = vec![2, 5, 4, 3];
        set_field(&mut w.doc, file::FIELD_CODEX, future.clone(), now());
        let (mut reopened, mut s) = load(&backup(&w));
        save(&mut reopened, &mut s, "book.0", &book("Changed"));
        assert_eq!(reopened.doc.field(file::FIELD_CODEX).unwrap().bytes, future);
    }

    #[test]
    fn review_hand_edited_layout_does_not_duplicate_the_defaults() {
        let (mut w, _) = review_list(1);
        let mut layout = w.doc.codex_layout().unwrap();
        let ready = file::CodexPlace {
            item: None,
            origin: Some("Ignis".into()),
        };
        layout.places.extend(vec![ready; 170]);
        set_field(
            &mut w.doc,
            file::FIELD_CODEX,
            layout.to_bytes().unwrap(),
            now(),
        );
        let (_, s) = load(&backup(&w));
        let (_, names, _) = shown(&s);
        assert_eq!(names.iter().filter(|n| *n == "Ignis").count(), 1);
    }

    #[test]
    fn review_native_session_retains_changes_without_claiming_persistence() {
        let mut w = Workshop::start();
        let mut mem = MemStorage::default();
        w.populate(&mut mem);
        save(&mut w, &mut mem, "book.0", &book("Temporary"));
        assert!(w.session_only());
        assert_eq!(names(&mem), ["Temporary"]);
        assert_eq!(names(&load(&backup(&w)).1), ["Temporary"]);
    }

    #[test]
    fn review_full_stale_tab_can_backup_a_conflicting_edit() {
        let (mut a, mut sa) = review_list(128);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.1", &book("Other tab"));
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Changed");
        b.reconcile(&base, &backup(&a), now()).unwrap();
        save(&mut b, &mut sb, "book.1", &book("Stale tab"));
        assert!(
            file::encode(&b.doc, now()).is_ok(),
            "{} items, {}",
            b.doc.item_counts().spellbooks,
            b.state
        );
    }

    #[test]
    fn review_legacy_128_books_all_survive_a_rename_and_reload() {
        let (mut w, _) = review_list(128);
        w.doc.fields.retain(|f| f.key != file::FIELD_CODEX);
        let (mut w, mut s) = load(&backup(&w));
        let mut before = names(&s);
        assert_eq!(before.len(), 128);
        save(&mut w, &mut s, "book.127", &book("Still here"));
        before[127] = "Still here".into();
        let (_, after) = load(&backup(&w));
        assert_eq!(names(&after), before);
        assert_eq!(shown(&after).2, "Test 0");
    }

    #[test]
    fn review_independent_removals_in_two_tabs_stay_removed() {
        let (mut a, _) = load(&[]);
        let (mut b, _) = load(&[]);
        let defaults = ui::codex::Codex::fresh(&crate::play::real_catalog());
        let mut ma: Wire = proto::decode(&defaults.wire(&defaults, 0)).unwrap();
        let mut mb = ma.clone();
        ma.removed.push(ma.entries.remove(2).origin.unwrap());
        mb.removed.push(mb.entries.remove(4).origin.unwrap());
        let at = now();
        a.keep_books(&proto::encode(&ma), at).unwrap();
        b.keep_books(&proto::encode(&mb), at + 1).unwrap();
        let result = b.reconcile(&[], &backup(&a), at + 2).unwrap();
        let (_, list, _) = shown(&load(&result).1);
        assert_eq!(list, ["Ignis", "Volta", "Geoclast"]);
    }

    #[test]
    fn review_file_full_without_field_space_can_still_export_the_session() {
        let (mut w, _) = review_list(2);
        w.doc.fields.clear();
        for key in 100..100 + file::MAX_FIELDS as u16 {
            set_field(&mut w.doc, key, vec![1], now());
        }
        let (mut w, mut s) = load(&backup(&w));
        save(&mut w, &mut s, "book.1", &book("Changed"));
        assert!(
            file::encode(&w.doc, now()).is_ok(),
            "{} fields, {}",
            w.doc.fields.len(),
            w.state
        );
    }

    #[test]
    fn a_save_after_a_merge_does_not_undo_what_the_other_tab_did() {
        let (mut a, sa) = review_list(4);
        let base = backup(&a);
        let (mut b, sb) = load(&base);
        let mut ma = wire(&sa);
        ma.entries.swap(2, 3);
        ma.deleted = vec![ma.entries.remove(0).handle.unwrap()];
        ma.chosen = (ma.entries[1].handle, None);
        let at = now();
        a.keep_books(&proto::encode(&ma), at).unwrap();
        // This tab only changes a player name, so that its list is as it was.
        let mut mem = MemStorage::default();
        save(&mut b, &mut mem, keys::DISPLAY_NAME, b"Reed");
        b.reconcile(&base, &backup(&a), at + 1).unwrap();
        // Its editor still shows the old list, and now saves a change to one book.
        let mut mb = wire(&sb);
        mb.entries[1].book = book("Mine");
        mb.entries[1].changed = true;
        b.keep_books(&proto::encode(&mb), at + 2).unwrap();
        let (_, s) = load(&backup(&b));
        assert_eq!(names(&s), ["Mine", "Test 3", "Test 2"]);
        assert_eq!(shown(&s).2, "Test 3");
    }

    #[test]
    fn after_a_conflict_each_tab_goes_on_with_its_own_version() {
        let (mut a, mut sa) = review_list(2);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.0", &book("From a"));
        save(&mut b, &mut sb, "book.0", &book("From b"));
        b.reconcile(&base, &backup(&a), now()).unwrap();
        save(&mut b, &mut sb, "book.0", &book("From b again"));
        let mut list = names(&load(&backup(&b)).1);
        list.sort();
        assert_eq!(list, ["From a", "From b again", "Test 1"]);
    }

    #[test]
    fn a_change_without_room_is_saved_as_soon_as_there_is_some() {
        let (mut a, mut sa) = review_list(128);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.1", &book("Other tab"));
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Reed");
        b.reconcile(&base, &backup(&a), now()).unwrap();
        save(&mut b, &mut sb, "book.1", &book("Stale tab"));
        // Saving the rest does not hide that, and a backup has both versions.
        b.acknowledge_write(false);
        assert_eq!(b.state, NO_ROOM);
        let (files, lost) = b.export(now());
        assert_eq!((files.len(), lost), (2, 0));
        let exported: Vec<String> = files.iter().flat_map(|f| names(&load(f).1)).collect();
        assert_eq!(exported.len(), 129);
        for name in ["Stale tab", "Other tab"] {
            assert!(exported.iter().any(|n| n == name), "{name}");
        }
        assert!(!names(&load(&backup(&b)).1).contains(&"Stale tab".into()));
        // Nothing may throw the waiting change away.
        assert!(b.handle(Op::Merge).unwrap_err().contains("Remove a book"));
        let mut list = wire(&sb);
        list.deleted = vec![list.entries.remove(5).handle.unwrap()];
        keep(&mut b, &mut sb, list);
        let list = names(&load(&backup(&b)).1);
        assert_eq!(list.len(), 128);
        assert!(list.contains(&"Stale tab".into()) && list.contains(&"Other tab".into()));
        assert!(!list.contains(&"Test 5".into()));
        assert!(b.unsaved.is_empty());
        b.acknowledge_write(false);
        assert_eq!(b.state, SAVED);
        assert_eq!(b.export(now()).0.len(), 1);
    }

    #[test]
    fn export_works_from_every_broken_state_and_loses_nothing() {
        let (whole, _) = review_list(128);
        let extra = |w: &mut Workshop, n: usize| {
            for i in 0..n {
                let mut item = w.doc.items[0].clone();
                item.id = mint();
                item.bytes = content::spellbook_bytes(
                    &proto::decode::<sim::Spellbook>(&book(&format!("Extra {i}"))).unwrap(),
                );
                w.doc.items.push(item);
            }
        };
        let field = |key: u16| FieldEntry {
            key,
            updated: 1,
            bytes: vec![7; 4000],
        };
        let mut cases = vec![(whole.clone(), 1)];
        let mut many = whole.clone();
        extra(&mut many, 150);
        cases.push((many, 3));
        let mut fields = whole.clone();
        fields.doc.fields.extend((100..140).map(field));
        cases.push((fields, 2));
        let mut gone = whole.clone();
        for _ in 0..600 {
            let mut item = gone.doc.items[0].clone();
            (item.id, item.deleted, item.slot) = (mint(), true, None);
            item.bytes.clear();
            item.updated = now();
            gone.doc.items.push(item);
        }
        cases.push((gone, 1));
        for (w, parts) in cases {
            let live = w.doc.item_counts().spellbooks;
            let (files, lost) = backup_files(&w.doc, now());
            assert_eq!((files.len(), lost), (parts, 0));
            let read: Vec<_> = files
                .iter()
                .map(|b| read_backup(b, now()).unwrap().0)
                .collect();
            let books: usize = read.iter().map(|d| d.item_counts().spellbooks).sum();
            assert_eq!(books, live);
            let keys = |d: &Profile| d.fields.iter().map(|f| f.key).collect::<BTreeSet<_>>();
            let fields: BTreeSet<_> = read.iter().flat_map(keys).collect();
            assert_eq!(fields, keys(&w.doc));
            for part in &read {
                assert_eq!(part.codex_layout(), w.doc.codex_layout());
            }
        }
        // One entry that no file can hold does not block the others.
        let mut broken = whole;
        broken.doc.items[3].bytes = vec![2; file::MAX_SPELLBOOK_BYTES + 1];
        let (files, lost) = backup_files(&broken.doc, now());
        assert_eq!((files.len(), lost), (1, 1));
        assert_eq!(
            read_backup(&files[0], now())
                .unwrap()
                .0
                .item_counts()
                .spellbooks,
            127
        );
    }

    #[test]
    fn a_stale_tab_cannot_remove_an_equal_book_that_it_never_showed() {
        let (mut a, mut sa) = review_list(2);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        // The other tab changes a book and adds another one like the original.
        save(&mut a, &mut sa, "book.0", &book("Changed"));
        save(&mut a, &mut sa, "book.2", &book("Test 0"));
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Reed");
        b.reconcile(&base, &backup(&a), now()).unwrap();
        let mut list = wire(&sb);
        list.deleted = vec![list.entries.remove(0).handle.unwrap()];
        keep(&mut b, &mut sb, list);
        let mut list = names(&load(&backup(&b)).1);
        list.sort();
        assert_eq!(list, ["Changed", "Test 0", "Test 1"]);
    }

    #[test]
    fn a_backup_never_replaces_a_list_of_only_ready_made_books() {
        let (mut mine, mut s) = load(&[]);
        let made = |n: &str| WireEntry {
            origin: Some(n.into()),
            ..WireEntry::default()
        };
        let list = Wire {
            entries: ["Volta", "Ignis", "Vial", "Geoclast"].map(made).into(),
            removed: vec!["Zephyr".into()],
            chosen: (None, Some("Vial".into())),
            ..Wire::default()
        };
        keep(&mut mine, &mut s, list);
        let (other, _) = load(old_profile!("back-from-old"));
        mine.preview(&backup(&other), now()).unwrap();
        mine.apply(false, now()).unwrap();
        let (_, list, equipped) = shown(&load(&backup(&mine)).1);
        assert_eq!(list[..4], ["Volta", "Ignis", "Vial", "Geoclast"]);
        assert_eq!(list.len(), 4 + 60);
        assert!(!list.contains(&"Zephyr".into()));
        assert_eq!(equipped, "Vial");
        // A profile that never had a list or a book takes the backup's.
        let (mut fresh, _) = load(&[]);
        fresh.preview(&backup(&other), now()).unwrap();
        fresh.apply(false, now()).unwrap();
        let (_, list, equipped) = shown(&load(&backup(&fresh)).1);
        assert_eq!(list[..2], ["Edited by old", "Zephyr"]);
        assert_eq!(equipped, "Zephyr");
    }

    // A new book of the same name and recipe is not a conflict copy.
    // A stale tab never saw it, so its Remove must not delete it.
    #[test]
    fn review_stale_remove_does_not_delete_a_new_identical_replacement() {
        let (mut a, mut sa) = review_list(2);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.0", &book("Updated"));
        save(&mut a, &mut sa, "book.2", &book("Test 0"));
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Reed");
        let merged = b.reconcile(&base, &backup(&a), now()).unwrap();
        assert_eq!(names(&load(&merged).1).len(), 3);
        let mut stale = wire(&sb);
        stale.deleted = vec![stale.entries.remove(0).handle.unwrap()];
        stale.chosen = (stale.entries[0].handle, None);
        keep(&mut b, &mut sb, stale);
        let mut after = names(&load(&backup(&b)).1);
        after.sort();
        assert_eq!(after, ["Test 0", "Test 1", "Updated"]);
    }

    #[test]
    fn review_import_keeps_a_list_of_only_ready_made_books() {
        let (mut w, mut s) = load(&[]);
        let fresh = ui::codex::Codex::fresh(&crate::play::real_catalog());
        let mut local: Wire = proto::decode(&fresh.wire(&fresh, 2)).unwrap();
        local.entries.swap(0, 1);
        local
            .removed
            .push(local.entries.pop().unwrap().origin.unwrap());
        keep(&mut w, &mut s, local);
        let before = shown(&load(&backup(&w)).1);
        assert_eq!(before.2, "Vial");
        assert_eq!(before.1, ["Volta", "Ignis", "Vial", "Geoclast"]);
        let (incoming, _) = review_list(1);
        w.preview(&backup(&incoming), now()).unwrap();
        w.apply(false, now()).unwrap();
        let (_, list, chosen) = shown(&load(&backup(&w)).1);
        assert_eq!(chosen, "Vial", "{list:?}");
        assert_eq!(list, ["Volta", "Ignis", "Vial", "Geoclast", "Test 0"]);
    }

    #[test]
    fn review_save_acknowledgement_cannot_claim_a_waiting_book_was_saved() {
        let (mut a, mut sa) = review_list(128);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.1", &book("Other tab"));
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Reed");
        b.reconcile(&base, &backup(&a), now()).unwrap();
        save(&mut b, &mut sb, "book.1", &book("Local tab"));
        b.acknowledge_write(true);
        let stored = names(&load(&backup(&b)).1);
        assert!(
            stored.contains(&"Local tab".to_string()) || b.state.contains("128"),
            "{}",
            b.state
        );
    }

    #[test]
    fn review_edited_twins_keep_both_new_versions_and_both_original_ids() {
        let (mut a, mut sa) = review_list(2);
        save(&mut a, &mut sa, "book.1", &book("Test 0"));
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.0", &book("Left"));
        save(&mut b, &mut sb, "book.1", &book("Right"));
        let merged = b.reconcile(&base, &backup(&a), now()).unwrap();
        assert_eq!(names(&load(&merged).1), ["Left", "Right"]);
        save(&mut b, &mut sb, "book.1", &book("Right again"));
        assert_eq!(names(&load(&backup(&b)).1), ["Left", "Right again"]);
    }

    #[test]
    fn review_stale_tab_edit_does_not_move_a_copy_to_the_originals_place() {
        let (mut a, mut sa) = review_list(3);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.0", &book("Updated"));
        save(&mut a, &mut sa, "book.3", &book("Test 0"));
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Reed");
        b.reconcile(&base, &backup(&a), now()).unwrap();
        save(&mut b, &mut sb, "book.0", &book("My edit"));
        let mut after = names(&load(&backup(&b)).1);
        after.sort();
        assert_eq!(after, ["My edit", "Test 0", "Test 1", "Test 2", "Updated"]);
    }

    fn review_waiting_case() -> (Workshop, MemStorage) {
        let (mut a, mut sa) = review_list(128);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.1", &book("Other tab"));
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Reed");
        b.reconcile(&base, &backup(&a), now()).unwrap();
        let mut local: sim::Spellbook = proto::decode(&book("Waiting")).unwrap();
        local.spell_names[6] = "Seventh".into();
        local.spells.swap(0, 1);
        let mut list = wire(&sb);
        list.chosen = (list.entries[1].handle, None);
        list.entries[1].book = proto::encode(&local);
        list.entries[1].changed = true;
        keep(&mut b, &mut sb, list);
        assert_eq!(b.unsaved.len(), 1);
        (b, sb)
    }

    fn review_payloads(doc: &Profile) -> Vec<Vec<u8>> {
        let mut payloads: Vec<_> = doc
            .items
            .iter()
            .filter(|i| !i.deleted)
            .map(|i| i.bytes.clone())
            .collect();
        payloads.sort();
        payloads
    }

    #[test]
    fn review_backup_restore_split_in_both_orders_and_retry() {
        let (b, _) = review_waiting_case();
        let (parts, lost) = b.export(now());
        assert_eq!((parts.len(), lost), (2, 0));
        let mut all = review_payloads(&b.doc);
        let extra = b.unsaved.values().flatten().next().unwrap().bytes.clone();
        all.push(extra.clone());
        all.sort();
        let mut decoded: Vec<_> = parts
            .iter()
            .flat_map(|p| review_payloads(&load(p).0.doc))
            .collect();
        decoded.sort();
        assert_eq!(decoded.len(), 129);
        assert_eq!(decoded, all);
        for first in [0, 1] {
            let mut restored = load(&[]).0;
            restored.preview(&parts[first], now()).unwrap();
            restored.apply(true, now()).unwrap();
            let before = review_payloads(&restored.doc);
            let other = &parts[1 - first];
            restored.preview(other, now()).unwrap();
            let note = restored.apply(false, now()).unwrap();
            assert!(note.contains("1 over"), "{note}");
            let (mut restored, mut mem) = load(&backup(&restored));
            let after = review_payloads(&restored.doc);
            assert_eq!(after.len(), 128);
            assert!(before.iter().all(|x| after.contains(x)));
            let mut list = wire(&mem);
            let drop_at = list
                .entries
                .iter()
                .position(|x| name_of(x) == "Test 5")
                .unwrap();
            let removed = list.entries.remove(drop_at);
            list.deleted = vec![removed.handle.unwrap()];
            keep(&mut restored, &mut mem, list);
            restored.preview(other, now()).unwrap();
            restored.apply(false, now()).unwrap();
            let after = review_payloads(&restored.doc);
            assert_eq!(after.len(), 128);
            assert!(after.contains(&extra));
            let mut want = all.clone();
            want.retain(|p| file::decode_stored_book(p, &tables()).unwrap().book.name != "Test 5");
            assert_eq!(after, want, "missing or doubled after retry, first={first}");
        }
    }

    #[test]
    fn review_waiting_edit_after_freeing_room_reloads_equipped_once() {
        let (mut w, mut mem) = review_waiting_case();
        let mut list = wire(&mem);
        list.deleted = vec![list.entries.remove(7).handle.unwrap()];
        keep(&mut w, &mut mem, list);
        let (files, lost) = w.export(now());
        assert_eq!((files.len(), lost), (1, 0));
        let (_, s) = load(&files[0]);
        let names = names(&s);
        assert_eq!(names.len(), 128);
        for title in ["Other tab", "Waiting"] {
            assert_eq!(names.iter().filter(|n| *n == title).count(), 1);
        }
        let (m, _, equipped) = shown(&s);
        assert_eq!(equipped, "Waiting");
        assert_eq!(m.lab_book().spell_names[6], "Seventh");
    }

    #[test]
    fn review_over_limit_tab_merge_refuses_without_changing_either_export() {
        let (mut a, mut sa) = review_list(127);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.127", &book("Left"));
        save(&mut b, &mut sb, "book.127", &book("Right"));
        let (left, right) = (backup(&a), backup(&b));
        assert!(b.reconcile(&base, &left, now()).is_err());
        assert_eq!(backup(&a), left);
        assert_eq!(backup(&b), right);
        assert_eq!(b.export(now()).0, vec![right]);
    }

    #[test]
    fn review_three_tabs_all_edit_the_same_book_and_one_edits_again() {
        let (mut a, mut sa) = review_list(3);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        let (mut c, mut sc) = load(&base);
        save(&mut a, &mut sa, "book.1", &book("Left"));
        save(&mut b, &mut sb, "book.1", &book("Middle"));
        save(&mut c, &mut sc, "book.1", &book("Right"));
        let two = b.reconcile(&base, &backup(&a), now()).unwrap();
        let three = c.reconcile(&base, &two, now()).unwrap();
        let mut titles = names(&load(&three).1);
        titles.sort();
        assert_eq!(titles, ["Left", "Middle", "Right", "Test 0", "Test 2"]);
        save(&mut c, &mut sc, "book.1", &book("Right again"));
        let mut after = names(&load(&backup(&c)).1);
        after.sort();
        assert_eq!(after, ["Left", "Middle", "Right again", "Test 0", "Test 2"]);
    }

    #[test]
    fn review_three_tabs_reorder_choose_and_rename_independently() {
        let (mut a, mut sa) = review_list(4);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        let (mut c, mut sc) = load(&base);
        let mut one = wire(&sa);
        one.entries.swap(2, 3);
        keep(&mut a, &mut sa, one);
        let mut two = wire(&sb);
        two.chosen = (two.entries[2].handle, None);
        keep(&mut b, &mut sb, two);
        save(&mut c, &mut sc, "book.2", &book("Updated"));
        let two = b.reconcile(&base, &backup(&a), now()).unwrap();
        let three = c.reconcile(&base, &two, now()).unwrap();
        let (_, s) = load(&three);
        assert_eq!(names(&s), ["Test 0", "Test 1", "Test 3", "Updated"]);
        assert_eq!(shown(&s).2, "Updated");
        save(&mut c, &mut sc, "book.0", &book("Followup"));
        let (_, s) = load(&backup(&c));
        assert_eq!(names(&s), ["Followup", "Test 1", "Test 3", "Updated"]);
        assert_eq!(shown(&s).2, "Updated");
    }

    #[test]
    fn a_merge_without_room_names_what_did_not_fit() {
        let (mut w, _) = review_list(127);
        let (mut other, mut s) = load(&[]);
        for n in 0..5 {
            save(
                &mut other,
                &mut s,
                &format!("book.{n}"),
                &book(&format!("Late {n}")),
            );
        }
        w.preview(&backup(&other), now()).unwrap();
        let note = w.apply(false, now()).unwrap();
        assert!(note.contains("4 over the library limit: Late "), "{note}");
        assert!(
            note.contains(" and 1 more. Make room, then merge"),
            "{note}"
        );
        assert_eq!(names(&load(&backup(&w)).1).len(), 128);
    }

    #[test]
    fn review_split_restore_keeps_the_saved_list_in_either_order() {
        let (mut a, mut sa) = review_list(128);
        let mut original = wire(&sa);
        original.entries.swap(0, 3);
        original.chosen = (original.entries[4].handle, None);
        original.removed.push("Zephyr".into());
        keep(&mut a, &mut sa, original);
        let base = backup(&a);
        let (mut b, mut sb) = load(&base);
        save(&mut a, &mut sa, "book.1", &book("Other tab"));
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Reed");
        b.reconcile(&base, &backup(&a), now()).unwrap();
        save(&mut b, &mut sb, "book.1", &book("Waiting"));
        let (files, lost) = b.export(now());
        assert_eq!((files.len(), lost), (2, 0));
        let (_, mut expected, selected) = shown(&load(&backup(&b)).1);
        assert_eq!(selected, "Test 4");
        assert!(!expected.iter().any(|s| s == "Zephyr"));
        expected.retain(|name| name != "Test 5");
        for first in [0, 1] {
            let mut w = load(&[]).0;
            w.preview(&files[first], now()).unwrap();
            w.apply(true, now()).unwrap();
            let other = &files[1 - first];
            w.preview(other, now()).unwrap();
            let note = w.apply(false, now()).unwrap();
            assert!(note.contains("1 over"), "{note}");
            let (mut w, mut m) = load(&backup(&w));
            let mut list = wire(&m);
            let at = list
                .entries
                .iter()
                .position(|e| name_of(e) == "Test 5")
                .unwrap();
            list.deleted = vec![list.entries.remove(at).handle.unwrap()];
            keep(&mut w, &mut m, list);
            w.preview(other, now()).unwrap();
            w.apply(false, now()).unwrap();
            let (_, mut actual, equipped) = shown(&load(&backup(&w)).1);
            assert_eq!(actual.iter().filter(|n| *n == "Waiting").count(), 1);
            actual.retain(|n| n != "Waiting");
            println!(
                "first part {}: equipped {equipped}, Zephyr present {}, first seven {:?}",
                first + 1,
                actual.iter().any(|s| s == "Zephyr"),
                &actual[..7]
            );
            assert_eq!(equipped, selected, "first part {}", first + 1);
            assert_eq!(actual, expected, "first part {}", first + 1);
        }
    }

    #[test]
    fn a_waiting_equipped_change_comes_back_in_its_place_whichever_part_is_first() {
        let (b, _) = review_waiting_case();
        let (files, _) = b.export(now());
        for first in [0, 1] {
            let (mut w, _) = load(&[]);
            w.preview(&files[first], now()).unwrap();
            w.apply(true, now()).unwrap();
            w.preview(&files[1 - first], now()).unwrap();
            w.apply(false, now()).unwrap();
            let (mut w, mut s) = load(&backup(&w));
            let mut list = wire(&s);
            let at = list.entries.iter().position(|e| name_of(e) == "Test 9");
            list.deleted = vec![list.entries.remove(at.unwrap()).handle.unwrap()];
            keep(&mut w, &mut s, list);
            w.preview(&files[1 - first], now()).unwrap();
            w.apply(false, now()).unwrap();
            let (_, s) = load(&backup(&w));
            let names = names(&s);
            assert_eq!(names.len(), 128, "first part {}", first + 1);
            assert_eq!(names[..4], ["Test 0", "Other tab", "Waiting", "Test 2"]);
            assert_eq!(names[127], "Test 127");
            if first == 1 {
                // The other way round it did not fit at first, and another book was equipped.
                assert_eq!(shown(&s).2, "Waiting");
            }
        }
    }

    #[test]
    fn every_press_gives_the_same_parts_until_something_changes() {
        let (mut b, mut s) = review_waiting_case();
        let first = b.export(now());
        assert_eq!(first.0.len(), 2);
        for later in [1, 500, 60_000, 24 * 60 * 60 * 1000] {
            assert!(b.export(now() + later) == first, "{later} ms later");
        }
        save(&mut b, &mut s, "book.3", &book("Changed since"));
        let second = b.export(now());
        assert!(second != first);
        assert!(b.export(now() + 60_000) == second);
        // The same without a waiting change.
        let (w, _) = review_list(3);
        assert!(w.export(now()) == w.export(now() + 60_000));
    }

    #[test]
    fn places_of_missing_books_never_push_the_list_out_of_its_field() {
        let (mut w, _) = review_list(128);
        let mut layout = w.doc.codex_layout().unwrap();
        layout.places.extend((0..70).map(|_| file::CodexPlace {
            item: Some(mint()),
            origin: None,
        }));
        set_field(&mut w.doc, file::FIELD_CODEX, layout.to_bytes().unwrap(), 1);
        let (mut w, mut s) = load(&backup(&w));
        let mut list = wire(&s);
        list.entries.reverse();
        let want: Vec<_> = list.entries.iter().map(name_of).collect();
        list.removed = (0..60)
            .map(|n| format!("A long name of a book {n}"))
            .collect();
        keep(&mut w, &mut s, list);
        assert_eq!(names(&load(&backup(&w)).1), want);
        assert_eq!(w.doc.codex_layout().unwrap().places.len(), 128);
    }

    #[test]
    fn review_presses_for_unchanged_parts_use_identical_bytes() {
        let (mut w, mut mem) = review_waiting_case();
        let at = now();
        let first = w.export(at);
        assert_eq!((first.0.len(), first.1), (2, 0));
        let retry = w.export(at + 1200);
        let changed = first.0.iter().zip(&retry.0).filter(|(a, b)| a != b).count();
        assert_eq!(changed, 0, "Unchanged parts look new to the share sheet");
        save(&mut w, &mut mem, "book.1", &book("Revised"));
        let next = w.export(at + 2000);
        assert!(first.0 != next.0, "A real edit must start a new series");
        assert!(next == w.export(at + 6000));
    }

    fn find_draft(s: &MemStorage, sort: bool, undo: bool, rename: bool) -> (Wire, Vec<String>) {
        use ui::{UiAction, ids};
        let mut model = shown(s).0;
        for id in [ids::STATION_HUB_CRAFTING, ids::BTN_CRAFT_BOOKS] {
            model.update(UiAction::Click(id.id()));
        }
        if sort {
            model.update(UiAction::Click(ids::BTN_CODEX_SORT.id()));
        }
        model.update(UiAction::Type {
            id: ids::INPUT_CODEX_FIND.id(),
            text: "Test 17".into(),
        });
        model.update(UiAction::Key("Enter".into()));
        assert_eq!(model.forge_preview().0.name, "Test 17");
        if undo {
            model.update(UiAction::Click(ids::BTN_CODEX_UNDO.id()));
        }
        if rename {
            for text in ["Z", "Zo", "Zola"] {
                model.update(UiAction::Type {
                    id: ids::INPUT_CODEX_NAME.id(),
                    text: text.into(),
                });
            }
        }
        model.update(UiAction::Click(ids::BTN_CODEX_CLOSE.id()));
        let effects = model.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        let outgoing = effects
            .into_iter()
            .find_map(|e| match e {
                ui::UiEffect::Storage(ui::StorageOp::Save { key, bytes }) if key == keys::CODEX => {
                    Some(proto::decode::<Wire>(&bytes).unwrap())
                }
                _ => None,
            })
            .unwrap();
        let order = model
            .codex()
            .entries
            .iter()
            .map(|e| e.book.name.clone())
            .collect();
        (outgoing, order)
    }

    #[test]
    fn find_review_sort_and_filtered_rename_in_separate_tabs_preserve_order_and_selection() {
        for count in [24, 128] {
            let (mut a, mut sa) = review_list(count);
            let mut initial = wire(&sa);
            initial.entries.reverse();
            keep(&mut a, &mut sa, initial);
            let base = backup(&a);
            let (mut a, mut sa) = load(&base);
            let (mut b, mut sb) = load(&base);
            let (sorted, mut expected) = find_draft(&sa, true, false, false);
            let (edited, _) = find_draft(&sb, false, false, true);
            assert!(sorted.deleted.is_empty() && edited.deleted.is_empty());
            *expected.iter_mut().find(|n| *n == "Test 17").unwrap() = "Zola".into();
            keep(&mut a, &mut sa, sorted);
            keep(&mut b, &mut sb, edited);
            for (mut local, remote) in [(a.clone(), backup(&b)), (b, backup(&a))] {
                let merged = local.reconcile(&base, &remote, now()).unwrap();
                let (stored, s) = load(&merged);
                let (_, actual, chosen) = shown(&s);
                assert_eq!(stored.doc.item_counts().spellbooks, count);
                assert_eq!(actual, expected, "{count} saved books");
                assert_eq!(chosen, "Zola");
            }
        }
    }

    #[test]
    fn find_review_undo_then_rename_after_a_remote_sort_preserves_remote_order() {
        let (mut a, mut sa) = review_list(24);
        let mut initial = wire(&sa);
        initial.entries.reverse();
        keep(&mut a, &mut sa, initial);
        let base = backup(&a);
        let (mut a, mut sa) = load(&base);
        let (mut b, mut sb) = load(&base);
        let (sorted, mut expected) = find_draft(&sa, true, false, false);
        let (draft, _) = find_draft(&sb, true, true, true);
        keep(&mut a, &mut sa, sorted);
        save(&mut b, &mut sb, keys::DISPLAY_NAME, b"Reed");
        b.reconcile(&base, &backup(&a), now()).unwrap();
        keep(&mut b, &mut sb, draft);
        *expected.iter_mut().find(|n| *n == "Test 17").unwrap() = "Zola".into();
        let (_, actual, chosen) = shown(&load(&backup(&b)).1);
        assert_eq!(chosen, "Zola");
        assert_eq!(actual, expected);
    }
}
