//! Local saves and portable backups. The document never goes through the
//! relay. Only the versioned profile codec may cross the file boundary.
use content::profile::{self as file, ContentStamp, FieldEntry, Item, ItemKind, Profile};
use std::collections::{BTreeMap, BTreeSet};
use ui::docs::{LevelDoc, Settings, SkinDoc};
use ui::model::keys;
use ui::shell::{MemStorage, Storage};
use ui::{ProfileEvent as Event, ProfileOp as Op};

type Id = [u8; 16];
type Slot = (ItemKind, u8);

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

fn describe(doc: &Profile) -> String {
    let c = doc.item_counts();
    let part = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    format!(
        "{} · {} · {}",
        part(c.spellbooks, "book"),
        part(c.skins, "outfit"),
        part(c.maps, "map")
    )
}

fn set_field(doc: &mut Profile, key: u16, bytes: Vec<u8>, at: u64) -> bool {
    if let Some(field) = doc.fields.iter_mut().find(|v| v.key == key) {
        if field.bytes == bytes {
            return false;
        }
        field.bytes = bytes;
        field.updated = at;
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
    for (prefix, kind, max) in [
        (keys::BOOK_PREFIX, ItemKind::Spellbook, 3),
        (keys::LOOKS_PREFIX, ItemKind::Spellbook, 3),
        (keys::MAP_PREFIX, ItemKind::Map, 8),
    ] {
        if let Some(n) = key
            .strip_prefix(prefix)
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|i| *i < max)
        {
            return Some((kind, n));
        }
    }
    None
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

/// Index the small editable subset of a library. Invalidated content stays
/// archived, never silently replaces an editable entry. Saved maps in the
/// current UI are a dense list. Spellbook slots are independently addressable.
fn assign(doc: &mut Profile, attention: &BTreeSet<Id>) {
    let equipped = doc.equipped_skin();
    let mut order: Vec<_> = doc.items.iter_mut().filter(|item| !item.deleted).collect();
    order.sort_by_key(|i| {
        (
            i.slot.unwrap_or(u8::MAX),
            std::cmp::Reverse(i.updated),
            i.id,
        )
    });
    let mut used = [false; 3];
    let mut maps = 0;
    for item in &mut order {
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
            ItemKind::Spellbook => item
                .slot
                .filter(|&slot| slot < 3 && !std::mem::replace(&mut used[usize::from(slot)], true)),
        };
    }
    for item in order {
        if item.kind == ItemKind::Spellbook
            && item.slot.is_none()
            && !attention.contains(&item.id)
            && let Some(empty) = used.iter().position(|u| !*u)
        {
            item.slot = Some(empty as u8);
            used[empty] = true;
        }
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

    fn retain_unknown(&self, looks: &mut Option<content::ItemLooks>) {
        for (index, raw) in &self.future {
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

impl Workshop {
    fn fresh() -> Self {
        Self {
            doc: Profile {
                profile_id: mint(),
                stamp: ContentStamp::current(&tables()),
                ..Profile::default()
            },
            bindings: BTreeMap::new(),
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
            slot_of(key).is_none() && key != keys::DISPLAY_NAME && key != keys::PORTABLE_SETTINGS
        });
        if let Some(name) = self.doc.display_name() {
            store.save(keys::DISPLAY_NAME, name.as_bytes());
        }
        if let Some(s) = self.doc.synced_settings() {
            store.save(keys::PORTABLE_SETTINGS, &s.to_bytes());
        }
        self.bindings.clear();
        for i in &self.doc.items {
            let Some(n) = i.slot.filter(|_| !i.deleted) else {
                continue;
            };
            match i.kind {
                ItemKind::Spellbook => {
                    if let Ok(doc) = file::decode_stored_book(&i.bytes, &tables()) {
                        store.save(
                            &format!("{}{n}", keys::BOOK_PREFIX),
                            &proto::encode(&doc.book),
                        );
                        if let Some(mut looks) = doc.looks {
                            for (look, default) in
                                looks.items.iter_mut().zip(content::ItemKind::SLOT_DEFAULTS)
                            {
                                if look.item_kind().is_none() {
                                    *look = content::ItemLook::template(default);
                                }
                            }
                            if let Ok(blob) = looks.to_blob() {
                                store.save(&format!("{}{n}", keys::LOOKS_PREFIX), &blob);
                            }
                        }
                    }
                }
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
        self.mark_newer_art(store);
    }

    fn mark_newer_art(&self, store: &mut MemStorage) {
        let mut marks = [0u8; 3];
        let mut inks = [0u8; 3 * sim::SLOTS];
        for (index, mask) in marks.iter_mut().enumerate() {
            if let Some(source) = self.bindings.get(&(ItemKind::Spellbook, index as u8)) {
                for (slot, raw) in &source.future {
                    *mask |= 1 << slot;
                    if let Some(pixels) = raw.pixels.as_deref() {
                        inks[index * sim::SLOTS + slot] = ui::model::anvil::used_inks(pixels);
                    }
                }
            }
        }
        store.save(keys::NEWER_ART, &marks);
        store.save(keys::NEWER_INKS, &inks);
    }

    fn make_item(&self, store: &MemStorage, (kind, n): Slot) -> Option<(String, Vec<u8>)> {
        match kind {
            ItemKind::Spellbook => {
                let book = if let Some(raw) = store.load(&format!("{}{n}", keys::BOOK_PREFIX)) {
                    let mut book = proto::decode::<sim::Spellbook>(&raw).ok()?;
                    content::drop_free_splits(&tables(), &mut book);
                    sim::validate_spellbook(&tables(), &book).ok()?;
                    book
                } else {
                    // Anvil can be saved before the first edit to this book.
                    let mut book = tables().default_spellbook.clone();
                    book.name = format!("Codex {}", n + 1);
                    book
                };
                let mut looks = store
                    .load(&format!("{}{n}", keys::LOOKS_PREFIX))
                    .map(|raw| content::decode_looks_blob(&raw))
                    .transpose()
                    .ok()?;
                if let Some(binding) = self.bindings.get(&(kind, n)) {
                    binding.retain_unknown(&mut looks);
                }
                let name = book.name.clone();
                Some((
                    name,
                    file::encode_stored_book(&content::SpellbookDoc { book, looks }).ok()?,
                ))
            }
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
        let changed = if let Some(slot) = slot {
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
            if matches!(slot, Some((ItemKind::Spellbook, _))) {
                self.mark_newer_art(store);
            }
            self.queue(at, slot.is_some());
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

    fn extras(&self) -> impl Iterator<Item = &Item> {
        self.doc
            .items
            .iter()
            .filter(|i| !i.deleted && i.slot.is_none() && !self.attention.contains(&i.id))
    }

    fn status(&self) -> Event {
        let mut counts = describe(&self.doc);
        if self.bindings.values().any(|b| !b.future.is_empty()) {
            counts.push_str(" · newer art preserved");
        }
        if !self.attention.is_empty() {
            counts.push_str(&format!(" · {} inactive", self.attention.len()));
        }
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
            ItemKind::Spellbook => "Swap into Book 1",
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
        let mut summary = format!("{} · {} skipped", describe(&doc), report.skipped.len());
        if !report.needs_attention.is_empty() {
            summary.push_str(&format!(" · {} inactive", report.needs_attention.len()));
        }
        if !report.cleared_looks.is_empty() {
            summary.push_str(&format!(" · {} art reset", report.cleared_looks.len()));
        }
        if !report.cleared_provenance.is_empty() {
            summary.push_str(&format!(
                " · {} credits removed",
                report.cleared_provenance.len()
            ));
        }
        self.import = Some((doc, report.needs_attention.into_iter().collect()));
        Ok(Event::Preview(summary))
    }

    fn apply(&mut self, replace: bool, at: u64) -> Result<String, String> {
        let (incoming, attention) = self.import.as_ref().ok_or("Choose a backup again.")?;
        let (mut result, skipped) = if replace {
            (incoming.clone(), 0)
        } else {
            let (merged, report) = file::merge_with_mode(
                &self.doc,
                incoming,
                None,
                file::MergeMode::FileImport,
                at,
                &mut mint,
            );
            (merged, report.skipped_over_cap.len())
        };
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
        Ok(if skipped > 0 {
            format!("Merged · {skipped} over the library limit.")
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
                #[cfg(target_arch = "wasm32")]
                {
                    let bytes = file::encode(&self.doc, at)
                        .map_err(|_| "Profile exceeds the 4 MiB backup limit.")?;
                    web::export_profile(
                        &bytes,
                        self.doc.display_name().unwrap_or("Guest"),
                        file::PROFILE_FILE_EXT,
                    );
                }
                vec![]
            }
            Op::Pick => {
                self.import = None;
                #[cfg(target_arch = "wasm32")]
                web::pick_profile(file::PROFILE_MAX_BYTES as u32);
                vec![]
            }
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
        let (mut merged, _) = file::merge(
            &self.doc,
            &other,
            Some(&file::Base::from_profile(&base)),
            at,
            &mut mint,
        );
        // Initial saves from two brand-new tabs must converge on one id.
        merged.profile_id = other.profile_id;
        merged.stamp = ContentStamp::current(&tables());
        merged.written_ms = at;
        let data = file::encode(&merged, at).map_err(|_| MISSING)?;
        let (_, invalid) = strict(&data, at)?;
        assign(&mut merged, &invalid);
        let bytes = file::encode(&merged, at).map_err(|_| MISSING)?;
        self.attention = invalid;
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
            self.state = if merged {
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
        pub fn export_profile(data: &[u8], name: &str, ext: &str);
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

    fn save(w: &mut Workshop, s: &mut MemStorage, key: &str, value: &[u8]) {
        s.save(key, value);
        w.record(s, key, value);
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
        save(&mut w, &mut s, "book.2", &book("Tempest"));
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
            "book.3",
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
        assert_eq!(reloaded.load("book.2"), Some(book("Tempest")));
        assert_eq!(reloaded.load("book.0"), None);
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
        assert!(mem.load("book.1").is_some());
        let (mut stale, mut old) = load(&result);
        save(&mut three, &mut mem, "book.0", &book("Foreground"));
        save(&mut stale, &mut old, keys::DISPLAY_NAME, b"Reed");
        stale.reconcile(&result, &backup(&three), now()).unwrap();
        // That other tab has updated the profile but our editor still holds
        // the old book. Saving it may not destroy the intervening edit.
        save(&mut stale, &mut old, "book.0", &book("Old draft"));
        let (merged, again) = load(&backup(&stale));
        assert_eq!(merged.doc.display_name(), Some("Reed"));
        assert_eq!(again.load("book.0"), Some(book("Old draft")));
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
        assert_eq!(s.load("book.0"), Some(book("Ignition")));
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
            assert_eq!(mem.load("book.0"), Some(book("Phoenix")));
            assert!(w.handle(Op::Recover).is_err());
            let original = w.doc.items.clone();
            assert_ne!(w.doc.stamp, ContentStamp::current(&tables()));
            save(&mut w, &mut mem, keys::DISPLAY_NAME, b"Indigo");
            let (reopened, stored) = load(&backup(&w));
            assert_eq!(reopened.doc.items, original);
            assert_eq!(reopened.doc.stamp, ContentStamp::current(&tables()));
            assert_eq!(reopened.doc.display_name(), Some("Indigo"));
            assert_eq!(stored.load("book.0"), Some(book("Phoenix")));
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
            save(&mut current, &mut mem, "book.2", &book("Cinder"));
            if file_import {
                current.preview(&prior, now()).unwrap();
                current.apply(false, now()).unwrap();
            } else {
                current.reconcile(&[], &prior, now()).unwrap();
            }
            let (reopened, stored) = load(&backup(&current));
            assert_eq!(reopened.doc.stamp, ContentStamp::current(&tables()));
            for (i, name) in ["Ocean", "Aurora", "Cinder"].iter().enumerate() {
                assert_eq!(stored.load(&format!("book.{i}")), Some(book(name)));
            }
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
        save(&mut w, &mut store, "book.1", &book("Tide"));
        let mut old = tables().default_spellbook.clone();
        old.name = " \u{200b} ".into();
        w.doc.items[0].bytes = content::spellbook_bytes(&old);
        let (loaded, fresh) = load(&backup(&w));
        assert!(loaded.writable && loaded.attention.is_empty());
        assert_eq!(fresh.load("book.1"), Some(book("Codex 2")));
        let (_, next) = load(&backup(&loaded));
        assert_eq!(next.load("book.1"), Some(book("Codex 2")));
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
            assert_eq!(mem.load("book.0"), Some(proto::encode(&b)));
            assert!(!failed.writable);
        }
    }

    #[test]
    fn malformed_storage_is_never_replaced_and_preview_is_reversible() {
        assert!(!Workshop::load(None).writable);
        assert!(!Workshop::load(Some(b"broken")).writable);
        let (mut local, mut s) = load(&[]);
        save(&mut local, &mut s, "book.1", &book("Existing"));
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
        assert_eq!(s.load("book.0"), Some(book("Backup")));
        assert!(s.load("book.1").is_none());
    }

    #[test]
    fn art_survives_a_conflict_copy_and_swapping_with_a_full_bookcase() {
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
        let (mut w, mut mem) = load(&data);
        assert_eq!(w.extras().count(), 1);
        let original = mem.load("book.0");
        for n in 0..2 {
            assert_eq!(
                mem.load("looks.0") == Some(paint.clone()),
                mem.load("book.0") == Some(book("Book 0"))
            );
            assert!(matches!(w.browse(n), Event::Library { .. }));
            w.restore(now()).unwrap();
            w.populate(&mut mem);
            assert_eq!(w.extras().count(), 1);
        }
        assert_eq!(mem.load("book.0"), original);
        assert_eq!(w.doc.item_counts().spellbooks, 4);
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
        assert_eq!(mem.load(keys::NEWER_ART), Some(vec![2, 0, 0]));
        let mut pins = vec![0; 3 * sim::SLOTS];
        pins[1] = 0b10;
        assert_eq!(mem.load(keys::NEWER_INKS), Some(pins));
        let mut shown = content::decode_looks_blob(&mem.load("looks.0").unwrap()).unwrap();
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
        assert_eq!(mem.load(keys::NEWER_ART), Some(vec![0; 3]));
        assert_eq!(mem.load(keys::NEWER_INKS), Some(vec![0; 3 * sim::SLOTS]));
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
}
