//! The list of books beside the editor, and `modal.codex` with everything that can be done to it.
//! All of it changes the draft. Save keeps it, Back offers to discard it.
use super::*;
use crate::Catalog;
use crate::codex::FULL;

/// How many books the phone's editor shows beside each other. The rest are in the list.
const PHONE_TABS: usize = 6;

pub(in crate::model) const IMPORT_FULL: &str = "You have 128 saved books, and that is all the space there is. Remove one of them, then import again. Your code stays here.";

/// From this many books on, the list has a search field and can be sorted.
const FIND_FROM: usize = 20;
const FIND_MAX: usize = 40;

/// The last change to the list that one press takes back.
#[derive(Clone, Debug)]
pub(super) enum Undo {
    /// The book that was removed, with its place.
    Remove(usize, Box<Entry>),
    /// The books in the order they had, and the open one.
    Sort(Vec<Entry>, usize),
}

fn button(label: &str) -> UiNode {
    UiNode::new(Role::Button, label)
}

/// Ready-made books that can come back, in their own order.
fn missing<'a>(cat: &'a Catalog, list: &'a Codex) -> impl Iterator<Item = &'a str> {
    cat.presets
        .iter()
        .map(|b| b.name.as_str())
        .filter(|n| list.removed.iter().any(|r| r == n))
}

/// "ready-made", "edited" or nothing for a book of the player's own.
fn tag(cat: &Catalog, list: &Codex, i: usize) -> &'static str {
    if list.entries[i].handle.is_none() {
        "ready-made"
    } else if list.can_reset(cat, i) {
        "edited"
    } else {
        ""
    }
}

impl UiModel {
    /// Place of the open book in the list, in Spellcraft.
    pub fn open_book(&self) -> Option<usize> {
        (self.screen == Screen::Spellcraft).then_some(self.forge.sel)
    }

    pub(super) fn show_book(&mut self, i: usize) {
        if i < self.books_on_desk().entries.len() {
            self.forge.sel = i;
            self.forge.slot = None;
            self.forge.start = 0;
        }
    }

    /// Whether the list has its search field.
    pub fn can_find_books(&self) -> bool {
        !self.forge.find.is_empty() || self.books_on_desk().entries.len() >= FIND_FROM
    }

    /// What the player searches for in the list.
    pub fn book_search(&self) -> &str {
        self.forge.find.trim()
    }

    pub(in crate::model) fn find_books(&mut self, text: &str) {
        self.forge.find = text.chars().take(FIND_MAX).collect();
    }

    /// Places of the books that the list shows, each with the spell that was found if it was not
    /// the book's own name.
    fn found(&self) -> Vec<(usize, Option<String>)> {
        let entries = self.books_on_desk().entries.iter().enumerate();
        let find = self.book_search().to_lowercase();
        if find.is_empty() {
            return entries.map(|(i, _)| (i, None)).collect();
        }
        let has = |name: &str| name.to_lowercase().contains(&find);
        entries
            .filter_map(|(i, e)| {
                if has(&e.book.name) {
                    return Some((i, None));
                }
                (0..SLOTS as u8)
                    .filter(|s| {
                        // An empty shortcut has a name only if the player gave it one.
                        !e.book.spell_names[usize::from(*s)].is_empty()
                            || e.book
                                .slot(*s)
                                .is_some_and(|(spell, _)| !spell.0.is_empty())
                    })
                    .map(|s| self.cat.display_spell_name(&e.book, s))
                    .find(|name| has(name))
                    .map(|name| (i, Some(name)))
            })
            .collect()
    }

    /// The row of the open book in the list, if the search has found it.
    pub fn open_row(&self) -> Option<usize> {
        self.found().iter().position(|(i, _)| *i == self.forge.sel)
    }

    /// The list itself is about to change: places in it no longer mean what they did.
    fn change_list(&mut self) -> &mut Codex {
        self.forge.undo_clear = None;
        self.forge.undo_list = None;
        self.draft()
    }

    pub(super) fn append_book(&mut self, book: Spellbook, looks: content::ItemLooks) {
        let end = self.books_on_desk().entries.len();
        self.insert_book(end, book, looks);
    }

    fn insert_book(&mut self, at: usize, book: Spellbook, looks: content::ItemLooks) {
        // Checked first: a refused book changes nothing, so Undo stays.
        if self.books_on_desk().is_full() {
            self.toast(ids::TOAST_PROFILE_NOTICE, FULL);
        } else if let Some(i) = self.change_list().add(at, book, looks) {
            // A new book must be in view.
            self.forge.find.clear();
            self.show_book(i);
        }
    }

    /// The book that Add book would put at the end of the list.
    fn next_book(&self) -> Spellbook {
        let mut book = self.cat.fresh_book();
        book.name = names::import_label(&book.name, &self.cat.presets, self.books_on_desk());
        book
    }

    pub(super) fn add_book(&mut self) {
        self.append_book(self.next_book(), content::ItemLooks::default_templates());
    }

    /// The book at this place. The place after the last one is a book that is still to be added.
    pub(super) fn book_or_new(&self, i: usize) -> Spellbook {
        let entry = self.books_on_desk().entries.get(i);
        entry.map_or_else(|| self.next_book(), |e| e.book.clone())
    }

    /// Where a spell from outside goes: into the open book, but a new one if that is ready-made and
    /// has no points left for it.
    pub(super) fn home_for(&self, spell: &sim::SpellRef, slot: u8) -> usize {
        let (list, open) = (self.books_on_desk(), self.forge.sel);
        let Some(e) = list.entries.get(open) else {
            return open;
        };
        if e.handle.is_some() || list.is_full() {
            return open;
        }
        let mut book = e.book.clone();
        if let Some((s, _)) = book.slot_mut(slot) {
            s.clone_from(spell);
        }
        if sim::validate_spellbook(&self.cat.tables, &book).is_ok() {
            open
        } else {
            list.entries.len()
        }
    }

    fn copy_book(&mut self) {
        let list = self.books_on_desk();
        let Some(e) = list.entries.get(self.forge.sel) else {
            return;
        };
        let mut book = e.book.clone();
        book.name = names::import_label(&book.name, &self.cat.presets, list);
        let looks = e.looks.clone();
        self.insert_book(self.forge.sel + 1, book, looks);
    }

    fn move_book(&mut self, to: Option<usize>) {
        let from = self.forge.sel;
        if let Some(to) = to.filter(|to| *to < self.books_on_desk().entries.len()) {
            self.change_list().entries.swap(from, to);
            self.show_book(to);
        }
    }

    fn remove_book(&mut self) {
        let at = self.forge.sel;
        if let Some(gone) = self.change_list().remove(at) {
            self.forge.undo_list = Some(Undo::Remove(at, Box::new(gone)));
            // The next one of those that the list shows.
            let rows = self.found();
            let next = rows.iter().find(|(i, _)| *i >= at).or(rows.last());
            let last = self.books_on_desk().entries.len() - 1;
            self.show_book(next.map_or(at.min(last), |(i, _)| *i));
        }
    }

    fn sort_books(&mut self) {
        let open = self.forge.sel;
        let before = self.books_on_desk().entries.clone();
        let Some(id) = before.get(open).map(Entry::id) else {
            return;
        };
        let list = self.change_list();
        list.sort();
        let at = list.find(&id).unwrap_or(open);
        self.forge.undo_list = Some(Undo::Sort(before, open));
        self.show_book(at);
    }

    fn undo_list(&mut self) {
        let at = match self.forge.undo_list.take() {
            Some(Undo::Remove(at, entry)) => {
                self.change_list().put_back(at, *entry);
                self.forge.find.clear();
                at
            }
            Some(Undo::Sort(entries, open)) => {
                let same = self.books_on_desk().entries.get(self.forge.sel);
                let same = same.map(Entry::id);
                // Another book may be open by now. It stays open.
                let at = entries.iter().position(|e| Some(e.id()) == same);
                self.change_list().entries = entries;
                at.unwrap_or(open)
            }
            None => return,
        };
        self.show_book(at);
    }

    pub(in crate::model) fn codex_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        let index = |p: &str| s.strip_prefix(p).and_then(|i| i.parse::<usize>().ok());
        if let Some(i) = index("tab.codex.book.") {
            self.show_book(i);
        } else if let Some(i) = index("btn.codex.again.") {
            let name = missing(&self.cat, self.books_on_desk())
                .nth(i)
                .map(str::to_owned);
            if let Some(name) = name {
                let cat = self.cat.clone();
                if let Some(i) = self.change_list().restore(&cat, &name) {
                    self.forge.find.clear();
                    self.show_book(i);
                }
            }
        } else {
            match s {
                "btn.codex.add" => self.add_book(),
                "btn.codex.copy" => self.copy_book(),
                "btn.codex.up" => self.move_book(self.forge.sel.checked_sub(1)),
                "btn.codex.down" => self.move_book(Some(self.forge.sel + 1)),
                "btn.codex.reset" => {
                    let (cat, at) = (self.cat.clone(), self.forge.sel);
                    self.change_list().reset(&cat, at);
                    self.show_book(at);
                }
                "btn.codex.remove" => self.remove_book(),
                "btn.codex.undo" => self.undo_list(),
                "btn.codex.sort" => self.sort_books(),
                "btn.codex.find_clear" => self.forge.find.clear(),
                "btn.codex.close" => self.close(Modal::Codex),
                _ => {}
            }
        }
        Vec::new()
    }

    /// What Enter does in a text field of the list. `None` in any other field.
    pub fn enter_in_books(&self, field: &QaId) -> Option<Option<QaId>> {
        if *field == ids::INPUT_CODEX_NAME.id() {
            // The new name can have left the results. That opens no other book.
            Some(Some(ids::BTN_CODEX_CLOSE.id()))
        } else if *field == ids::INPUT_CODEX_FIND.id() {
            let first = self.found().first().map(|(i, _)| *i);
            let first = first.filter(|_| !self.book_search().is_empty());
            Some(first.and_then(|i| ids::TAB_CODEX_BOOK.at(i as u16)))
        } else {
            None
        }
    }

    /// Up and Down walk through the list, Page Up and Page Down move the open book in it. During a
    /// search only the books it has found count, and Enter opens the first of them.
    pub(in crate::model) fn codex_key(&self, key: &str) -> Option<QaId> {
        let row = |i: Option<usize>| ids::TAB_CODEX_BOOK.at(u16::try_from(i?).ok()?);
        let open = self.forge.sel;
        let rows: Vec<_> = self.found().into_iter().map(|(i, _)| i).collect();
        if !rows.contains(&open) && matches!(key, "Enter" | "Delete" | "PageUp" | "PageDown") {
            return row(rows.first().copied().filter(|_| key == "Enter"));
        }
        match key {
            "ArrowUp" => row(rows.iter().rev().find(|i| **i < open).copied()),
            "ArrowDown" => row(rows.iter().find(|i| **i > open).copied()),
            "Home" => row(rows.first().copied()),
            "End" => row(rows.last().copied()),
            "PageUp" => Some(ids::BTN_CODEX_UP.id()),
            "PageDown" => Some(ids::BTN_CODEX_DOWN.id()),
            "Delete" => Some(ids::BTN_CODEX_REMOVE.id()),
            "Enter" => Some(ids::BTN_CODEX_CLOSE.id()),
            _ => None,
        }
    }

    fn view_kept(&self, v: &mut View) {
        if let Some(note) = crate::codex::kept_note(self.books_on_desk().kept()) {
            v.put(
                ids::READOUT_CODEX_KEPT,
                UiNode::new(Role::Readout, "Kept books").val(note),
            );
        }
    }

    /// Tabs beside the editor: every book on desktop, the ones around the open book on a phone.
    pub(super) fn view_books(&self, v: &mut View) {
        let list = self.books_on_desk();
        let n = list.entries.len();
        let (from, to) = if self.layout == crate::LayoutMode::CompactTouch && n > PHONE_TABS {
            let from = self.forge.sel.saturating_sub(PHONE_TABS / 2);
            let from = from.min(n - PHONE_TABS);
            (from, from + PHONE_TABS)
        } else {
            (0, n)
        };
        for i in from..to {
            v.fam(
                ids::TAB_CRAFT_BOOK,
                i,
                UiNode::new(Role::Tab, list.entries[i].book.name.clone())
                    .sel(self.forge.sel == i)
                    .val(tag(&self.cat, list, i)),
            );
        }
        // The phone's editor has no room for a sentence. Its full list says it.
        if self.layout == crate::LayoutMode::Desktop {
            self.view_kept(v);
        }
        v.put(
            ids::BTN_CRAFT_ADD_BOOK,
            button("Add book").tip("Start another book. It goes to the end of the list."),
        );
        v.put(
            ids::BTN_CRAFT_BOOKS,
            button("My books")
                .val(n.to_string())
                .tip("Rename, copy, move, reset or remove your books."),
        );
    }

    pub(in crate::model) fn view_codex(&self, v: &mut View) {
        let list = self.books_on_desk();
        let (n, sel) = (list.entries.len(), self.forge.sel);
        let rows = self.found();
        let shown = rows.len();
        // What throws work away acts only on a book that the list shows, like the Delete key.
        let open_shown = rows.iter().any(|(i, _)| *i == sel);
        for (i, spell) in rows {
            v.fam(
                ids::TAB_CODEX_BOOK,
                i,
                UiNode::new(Role::Tab, list.entries[i].book.name.clone())
                    .sel(sel == i)
                    .val(spell.unwrap_or_else(|| tag(&self.cat, list, i).to_owned())),
            );
        }
        let finding = !self.book_search().is_empty();
        if self.can_find_books() {
            v.put(
                ids::INPUT_CODEX_FIND,
                UiNode::new(Role::TextInput, "Search books and spells")
                    .val(self.forge.find.clone()),
            );
            if self.forge.find.is_empty() {
                v.put(
                    ids::BTN_CODEX_SORT,
                    button("Sort by name")
                        .on(!list.is_sorted())
                        .tip("Sorts the list once. Undo sort brings your order back."),
                );
            } else {
                v.put(ids::BTN_CODEX_FIND_CLEAR, button("Clear"));
            }
        }
        let name = list
            .entries
            .get(sel)
            .map_or_else(String::new, |e| e.book.name.clone());
        v.put(
            ids::INPUT_CODEX_NAME,
            UiNode::new(Role::TextInput, "Spellbook Name").val(name),
        );
        v.put(ids::BTN_CODEX_ADD, button("Add book"));
        v.put(ids::BTN_CODEX_COPY, button("Copy"));
        v.put(ids::BTN_CODEX_UP, button("Move up").on(sel > 0 && !finding));
        v.put(
            ids::BTN_CODEX_DOWN,
            button("Move down").on(sel + 1 < n && !finding),
        );
        v.put(
            ids::BTN_CODEX_RESET,
            button("Reset")
                .on(open_shown && list.can_reset(&self.cat, sel))
                .tip("Back to the ready-made spells and icons."),
        );
        v.put(
            ids::BTN_CODEX_REMOVE,
            button("Remove").on(n > 1 && open_shown),
        );
        let undo = self.forge.undo_list.as_ref().map(|undo| match undo {
            Undo::Remove(_, gone) => button("Undo remove").val(gone.book.name.clone()),
            Undo::Sort(..) => button("Undo sort"),
        });
        if let Some(undo) = undo {
            v.put(ids::BTN_CODEX_UNDO, undo);
        }
        for (i, name) in missing(&self.cat, list).enumerate() {
            v.fam(ids::BTN_CODEX_AGAIN, i, button("Add again").val(name));
        }
        v.put(
            ids::READOUT_CODEX_COUNT,
            UiNode::new(Role::Readout, "Books").val(if finding && shown == 0 {
                "No book or spell has this name.".to_owned()
            } else if finding {
                format!("{shown} of {n} books")
            } else if list.is_full() {
                FULL.to_owned()
            } else {
                crate::codex::count_line(list.stored(), list.untouched())
            }),
        );
        self.view_kept(v);
        v.put(ids::BTN_CODEX_CLOSE, button("Done"));
    }

    /// Whether a new icon is saved at once. Icons of a book that is only in the draft, or whose
    /// icons differ in the draft, wait for Save with the rest of it.
    pub(in crate::model) fn icon_saves_now(&self, i: usize) -> bool {
        let Some(e) = self.books_on_desk().entries.get(i) else {
            return false;
        };
        e.handle.is_some()
            && (self.codex.entries.iter())
                .any(|saved| saved.handle == e.handle && saved.looks == e.looks)
    }

    /// Puts painted icons on a book. The effect saves them when they don't have to wait.
    pub(in crate::model) fn set_icons(
        &mut self,
        i: usize,
        looks: content::ItemLooks,
        newer_art: u8,
    ) -> Vec<UiEffect> {
        let now = self.icon_saves_now(i);
        let paint = |e: &mut Entry| {
            e.looks = looks.clone();
            e.newer_art = newer_art;
        };
        let e = self.draft().paint(i);
        paint(e);
        let handle = e.handle;
        self.forge.undo_list = None;
        if !now {
            return Vec::new();
        }
        let mut saved = self.codex.clone();
        let Some(at) = saved.entries.iter().position(|e| e.handle == handle) else {
            return Vec::new();
        };
        paint(saved.paint(at));
        let effect = self.store_codex(&saved, self.forge.equipped());
        saved.saved();
        self.codex = saved;
        vec![effect]
    }
}

#[cfg(test)]
impl UiModel {
    /// Loads these as the player's saved books, the first of them equipped.
    pub(crate) fn load_books(&mut self, books: Vec<(Spellbook, content::ItemLooks)>) {
        let entries = (0..)
            .zip(books)
            .map(|(i, (book, looks))| crate::codex::WireEntry {
                handle: Some(i),
                book: proto::encode(&book),
                looks: looks.to_blob().unwrap(),
                ..Default::default()
            })
            .collect();
        self.update(crate::UiAction::Loaded {
            key: crate::model::keys::CODEX.into(),
            bytes: Some(proto::encode(&crate::codex::Wire {
                entries,
                chosen: (Some(0), None),
                ..Default::default()
            })),
        });
    }

    /// Icons of the equipped book.
    pub(crate) fn lab_looks(&self) -> &content::ItemLooks {
        &self.codex.entries[self.forge.equipped()].looks
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::CODEX_MAX;
    use crate::shell::HeadlessShell;
    use crate::{LayoutMode, UiAction};

    fn click(sh: &mut HeadlessShell, id: ids::FixedId) {
        sh.act(UiAction::Click(id.id()));
    }

    fn pick(sh: &mut HeadlessShell, i: usize) {
        sh.act(UiAction::Click(ids::TAB_CODEX_BOOK.at(i as u16).unwrap()));
    }

    /// The editor with the full list open.
    fn open() -> HeadlessShell {
        let mut sh = HeadlessShell::stub();
        click(&mut sh, ids::STATION_HUB_CRAFTING);
        click(&mut sh, ids::BTN_CRAFT_BOOKS);
        assert_eq!(sh.model.modals(), &[Modal::Codex]);
        sh
    }

    fn names(m: &UiModel) -> Vec<String> {
        let list = &m.books_on_desk().entries;
        list.iter().map(|e| e.book.name.clone()).collect()
    }

    fn rename(sh: &mut HeadlessShell, text: &str) {
        sh.act(UiAction::Type {
            id: ids::INPUT_CODEX_NAME.id(),
            text: text.into(),
        });
    }

    fn save_and_reload(sh: &mut HeadlessShell) -> UiModel {
        click(sh, ids::BTN_CODEX_CLOSE);
        click(sh, ids::BTN_CRAFT_SAVE_BACK);
        assert_eq!(sh.model.screen(), Screen::Title);
        let mut again = HeadlessShell::stub();
        again.storage = sh.storage.clone();
        again.boot();
        again.model
    }

    #[test]
    fn a_new_player_finds_only_ready_made_books() {
        let m = super::super::tests::workshop();
        let fresh = Codex::fresh(&m.cat);
        assert!(fresh.entries.iter().all(|e| e.handle.is_none()));
        assert_eq!(fresh.entries.len(), 5);
        assert!(
            ids::BTN_CODEX_AGAIN.all().len() >= m.cat.presets.len(),
            "each ready-made book needs a button to come back"
        );
        for e in &fresh.entries {
            assert_eq!(
                sim::book_points(&m.cat.tables, &e.book),
                100,
                "{}",
                e.book.name
            );
        }
    }

    #[test]
    fn every_change_to_the_list_survives_save_and_reload() {
        let mut sh = open();
        let made = names(&sh.model);
        pick(&mut sh, 1);
        rename(&mut sh, "Storm");
        click(&mut sh, ids::BTN_CODEX_UP);
        pick(&mut sh, 2);
        click(&mut sh, ids::BTN_CODEX_REMOVE);
        click(&mut sh, ids::BTN_CODEX_COPY);
        click(&mut sh, ids::BTN_CODEX_ADD);
        let want = names(&sh.model);
        assert_eq!(want[..2], ["Storm".to_owned(), made[0].clone()]);
        assert_eq!(want[2..4], [made[3].clone(), format!("{} (2)", made[3])]);
        assert_eq!(want.last().unwrap(), "New book");
        assert!(!want.contains(&made[2]));
        let m = save_and_reload(&mut sh);
        assert_eq!(names(&m), want);
        assert_eq!(m.lab_book().name, "New book", "the open book is equipped");
        assert_eq!(m.codex.removed, [made[2].clone()]);
        assert!(m.codex.can_reset(&m.cat, 0));
        assert!(m.codex.entries[1].handle.is_none());
    }

    #[test]
    fn back_throws_every_change_to_the_list_away() {
        let mut sh = open();
        let before = names(&sh.model);
        for id in [
            ids::BTN_CODEX_REMOVE,
            ids::BTN_CODEX_REMOVE,
            ids::BTN_CODEX_DOWN,
            ids::BTN_CODEX_CLOSE,
            ids::BTN_CRAFT_CANCEL,
            ids::BTN_DISCARD_CONFIRM,
        ] {
            click(&mut sh, id);
        }
        assert_eq!(sh.model.screen(), Screen::Title);
        assert_eq!(names(&sh.model), before);
        assert!(!sh.storage.0.contains_key("codex"));
    }

    #[test]
    fn a_ready_made_book_can_be_reset_and_come_back() {
        let mut sh = open();
        let made = sh.model.books_on_desk().entries[1].book.clone();
        pick(&mut sh, 1);
        let node = |sh: &HeadlessShell, id: ids::FixedId| sh.snapshot().nodes[&id.id()].enabled;
        assert!(!node(&sh, ids::BTN_CODEX_RESET));
        rename(&mut sh, "Mine");
        assert!(node(&sh, ids::BTN_CODEX_RESET));
        click(&mut sh, ids::BTN_CODEX_RESET);
        assert_eq!(sh.model.active_book(), made);
        assert!(sh.model.codex.same(sh.model.books_on_desk()));
        // A changed one that was removed comes back ready-made.
        rename(&mut sh, "Mine");
        click(&mut sh, ids::BTN_CODEX_REMOVE);
        sh.act(UiAction::Click(ids::BTN_CODEX_AGAIN.at(0).unwrap()));
        assert_eq!(sh.model.active_book(), made);
        assert!(sh.model.books_on_desk().removed.is_empty());
    }

    #[test]
    fn undo_puts_the_removed_book_back_in_its_place() {
        let mut sh = open();
        pick(&mut sh, 2);
        rename(&mut sh, "Mine");
        let before = names(&sh.model);
        click(&mut sh, ids::BTN_CODEX_REMOVE);
        assert_ne!(names(&sh.model), before);
        click(&mut sh, ids::BTN_CODEX_UNDO);
        assert_eq!(names(&sh.model), before);
        assert_eq!(sh.model.active_book().name, "Mine");
        assert!(!sh.snapshot().nodes.contains_key(&ids::BTN_CODEX_UNDO.id()));
    }

    /// Rows of the list, from top to bottom.
    fn rows(sh: &HeadlessShell) -> Vec<String> {
        let nodes = sh.snapshot().nodes;
        let ids = ids::TAB_CODEX_BOOK.all();
        ids.iter()
            .filter_map(|id| nodes.get(id))
            .map(|n| n.label.clone())
            .collect()
    }

    fn find(sh: &mut HeadlessShell, text: &str) {
        sh.act(UiAction::Type {
            id: ids::INPUT_CODEX_FIND.id(),
            text: text.into(),
        });
    }

    /// A list just long enough for the search, "New book (15)" to "New book" at its end.
    fn long() -> HeadlessShell {
        let mut sh = open();
        let has = |sh: &HeadlessShell, id: ids::FixedId| sh.snapshot().nodes.contains_key(&id.id());
        while names(&sh.model).len() < FIND_FROM {
            for id in [ids::INPUT_CODEX_FIND, ids::BTN_CODEX_SORT] {
                assert!(!has(&sh, id), "a short list has no {}", id.0);
            }
            click(&mut sh, ids::BTN_CODEX_ADD);
        }
        assert!(has(&sh, ids::INPUT_CODEX_FIND) && has(&sh, ids::BTN_CODEX_SORT));
        sh
    }

    #[test]
    fn the_number_of_books_names_saved_and_ready_made_ones() {
        use crate::codex::count_line;
        for (saved, ready, want) in [
            (60, 2, "60 books, and 2 ready-made ones unchanged"),
            (1, 1, "1 book, and 1 ready-made one unchanged"),
            (0, 5, "5 ready-made books"),
            (0, 1, "1 ready-made book"),
            (1, 0, "1 book"),
            (12, 0, "12 books"),
        ] {
            assert_eq!(count_line(saved, ready), want);
        }
        let mut sh = open();
        rename(&mut sh, "Mine");
        let count = sh.snapshot().nodes[&ids::READOUT_CODEX_COUNT.id()].clone();
        let rest = names(&sh.model).len() - 1;
        assert_eq!(count.value, Some(count_line(1, rest)));
    }

    #[test]
    fn the_search_finds_books_by_name_and_by_spell() {
        let mut sh = long();
        pick(&mut sh, 7);
        rename(&mut sh, "Nightbird");
        let before = names(&sh.model);
        find(&mut sh, " NIGHT ");
        assert_eq!(rows(&sh), ["Nightbird"]);
        let nodes = sh.snapshot().nodes;
        let count = nodes[&ids::READOUT_CODEX_COUNT.id()].value.clone();
        assert_eq!(count.as_deref(), Some("1 of 20 books"));
        assert!(!nodes[&ids::BTN_CODEX_UP.id()].enabled);

        // A ready-made spell's title, and the row says which spell it was.
        let made = sh.model.books_on_desk().entries[1].book.clone();
        let spell = sh.model.cat.display_spell_name(&made, 0);
        find(&mut sh, &spell);
        assert!(rows(&sh).contains(&made.name), "{spell}: {:?}", rows(&sh));
        let row = sh.snapshot().nodes[&ids::TAB_CODEX_BOOK.at(1).unwrap()].clone();
        assert_eq!(row.value.as_deref(), Some(spell.as_str()));

        find(&mut sh, "no such thing");
        assert!(rows(&sh).is_empty());
        assert_eq!(sh.model.open_book(), Some(7), "searching opens nothing");
        click(&mut sh, ids::BTN_CODEX_FIND_CLEAR);
        assert_eq!(rows(&sh), before);
        find(&mut sh, "night");
        for id in [ids::BTN_CODEX_CLOSE, ids::BTN_CRAFT_BOOKS] {
            click(&mut sh, id);
        }
        assert_eq!(rows(&sh), before, "the list opens without an old search");
    }

    #[test]
    fn keys_and_buttons_act_only_on_books_that_the_search_shows() {
        let mut sh = long();
        for (i, name) in [(6, "Owl"), (9, "Owl two"), (12, "Owl three")] {
            pick(&mut sh, i);
            rename(&mut sh, name);
        }
        pick(&mut sh, 0);
        let before = names(&sh.model);
        find(&mut sh, "owl");
        let key = |sh: &mut HeadlessShell, k: &str| sh.act(UiAction::Key(k.into()));
        for k in ["Delete", "PageDown", "PageUp"] {
            key(&mut sh, k);
            assert_eq!(names(&sh.model), before, "{k} on a book out of view");
        }
        key(&mut sh, "Enter");
        assert_eq!(sh.model.modals(), &[Modal::Codex]);
        assert_eq!(sh.model.open_book(), Some(6));
        for (k, at) in [("ArrowDown", 9), ("End", 12), ("ArrowUp", 9), ("Home", 6)] {
            key(&mut sh, k);
            assert_eq!(sh.model.open_book(), Some(at), "{k}");
        }
        // Removing goes on with the next book found.
        key(&mut sh, "Delete");
        assert_eq!(sh.model.active_book().name, "Owl two");
        assert_eq!(rows(&sh), ["Owl two", "Owl three"]);
        click(&mut sh, ids::BTN_CODEX_UNDO);
        assert_eq!(rows(&sh), before);
        // A new book is not hidden by the search.
        find(&mut sh, "owl");
        click(&mut sh, ids::BTN_CODEX_ADD);
        assert_eq!(rows(&sh).len(), before.len() + 1);
        find(&mut sh, "owl");
        key(&mut sh, "Enter");
        key(&mut sh, "Enter");
        assert!(sh.model.modals().is_empty());
    }

    #[test]
    fn enter_in_the_search_opens_the_first_result_and_in_the_name_none() {
        let mut sh = long();
        for i in [6, 9] {
            pick(&mut sh, i);
            rename(&mut sh, "Owl");
        }
        let (search, name) = (ids::INPUT_CODEX_FIND.id(), ids::INPUT_CODEX_NAME.id());
        assert_eq!(sh.model.enter_in_books(&search), Some(None), "no search");
        find(&mut sh, "owl");
        assert_eq!(sh.model.open_book(), Some(9), "a match, but not the first");
        let first = ids::TAB_CODEX_BOOK.at(6);
        assert_eq!(sh.model.enter_in_books(&search), Some(first));
        rename(&mut sh, "Fox");
        let done = Some(ids::BTN_CODEX_CLOSE.id());
        assert_eq!(sh.model.enter_in_books(&name), Some(done));
        find(&mut sh, "no such thing");
        assert_eq!(sh.model.enter_in_books(&search), Some(None));
        let other = ids::INPUT_CRAFT_BOOK_NAME.id();
        assert_eq!(sh.model.enter_in_books(&other), None);
    }

    #[test]
    fn a_named_but_empty_shortcut_is_found_and_an_unnamed_one_is_not() {
        let mut sh = long();
        let book = &mut sh.model.draft().edit(10).book;
        book.spells[2].0.clear();
        book.spell_names[2] = "Someday".into();
        book.spells[3].0.clear();
        book.spell_names[3].clear();
        find(&mut sh, "someday");
        assert_eq!(rows(&sh).len(), 1);
        find(&mut sh, "basic ball");
        assert!(rows(&sh).is_empty());
    }

    #[test]
    fn sorting_happens_once_and_undo_brings_the_order_back() {
        let mut sh = long();
        pick(&mut sh, 8);
        rename(&mut sh, "aurora");
        let before = names(&sh.model);
        click(&mut sh, ids::BTN_CODEX_SORT);
        let sorted = names(&sh.model);
        assert_eq!(sorted[0], "aurora");
        assert_eq!(sh.model.open_book(), Some(0), "the open book stays open");
        let at = |name: &str| sorted.iter().position(|n| n == name).unwrap();
        assert!(at("New book") < at("New book (2)"));
        assert!(at("New book (2)") < at("New book (10)"));
        let nodes = sh.snapshot().nodes;
        assert!(!nodes[&ids::BTN_CODEX_SORT.id()].enabled);
        assert_eq!(nodes[&ids::BTN_CODEX_UNDO.id()].label, "Undo sort");
        // Undo keeps the book open that is open by then.
        pick(&mut sh, at("Volta"));
        click(&mut sh, ids::BTN_CODEX_UNDO);
        assert_eq!(names(&sh.model), before);
        assert_eq!(sh.model.active_book().name, "Volta");

        // A new name does not move by itself, and the order survives a save.
        click(&mut sh, ids::BTN_CODEX_SORT);
        pick(&mut sh, 0);
        rename(&mut sh, "Zz");
        assert!(!sh.snapshot().nodes.contains_key(&ids::BTN_CODEX_UNDO.id()));
        let want = names(&sh.model);
        assert_eq!(want[0], "Zz");
        let m = save_and_reload(&mut sh);
        assert_eq!(names(&m), want);
    }

    #[test]
    fn the_last_book_stays() {
        let mut sh = open();
        for _ in 0..20 {
            click(&mut sh, ids::BTN_CODEX_REMOVE);
        }
        assert_eq!(names(&sh.model).len(), 1);
        assert!(!sh.snapshot().nodes[&ids::BTN_CODEX_REMOVE.id()].enabled);
    }

    #[test]
    fn the_keyboard_walks_and_reorders_the_list() {
        let mut sh = open();
        let made = names(&sh.model);
        let key = |sh: &mut HeadlessShell, k: &str| sh.act(UiAction::Key(k.into()));
        key(&mut sh, "ArrowUp");
        assert_eq!(sh.model.open_book(), Some(0));
        for k in ["ArrowDown", "ArrowDown", "PageUp"] {
            key(&mut sh, k);
        }
        assert_eq!(sh.model.open_book(), Some(1));
        assert_eq!(names(&sh.model)[1..3], [made[2].clone(), made[1].clone()]);
        key(&mut sh, "End");
        key(&mut sh, "Delete");
        assert_eq!(names(&sh.model).len(), made.len() - 1);
        key(&mut sh, "Escape");
        assert!(sh.model.modals().is_empty());
        assert_eq!(sh.model.screen(), Screen::Spellcraft);
    }

    #[test]
    fn a_full_list_says_so_and_keeps_the_imported_code() {
        let mut sh = open();
        while !sh.model.books_on_desk().is_full() {
            click(&mut sh, ids::BTN_CODEX_ADD);
        }
        let full = names(&sh.model).len();
        assert_eq!(full, CODEX_MAX + sh.model.cat.presets.len());
        click(&mut sh, ids::BTN_CODEX_ADD);
        assert_eq!(names(&sh.model).len(), full);
        let count = &sh.snapshot().nodes[&ids::READOUT_CODEX_COUNT.id()];
        assert_eq!(count.value.as_deref(), Some(FULL));
        click(&mut sh, ids::BTN_CODEX_CLOSE);

        let mut book = sh.model.active_book();
        book.name = "Late".into();
        let code = content::spellbook_code(&book);
        click(&mut sh, ids::BTN_CRAFT_IMPORT);
        sh.act(UiAction::Type {
            id: ids::INPUT_IMPORT_CODE.id(),
            text: code.clone(),
        });
        click(&mut sh, ids::BTN_IMPORT_CONFIRM);
        let nodes = sh.snapshot().nodes;
        assert_eq!(
            nodes[&ids::ERR_IMPORT_INVALID_SPELLBOOK.id()].label,
            IMPORT_FULL
        );
        click(&mut sh, ids::BTN_IMPORT_CANCEL);
        for id in [
            ids::BTN_CRAFT_BOOKS,
            ids::BTN_CODEX_REMOVE,
            ids::BTN_CODEX_CLOSE,
            ids::BTN_CRAFT_IMPORT,
        ] {
            click(&mut sh, id);
        }
        let nodes = sh.snapshot().nodes;
        assert_eq!(
            nodes[&ids::INPUT_IMPORT_CODE.id()].value.as_deref(),
            Some(code.as_str())
        );
        click(&mut sh, ids::BTN_IMPORT_CONFIRM);
        assert_eq!(sh.model.active_book().name, "Late");
        assert_eq!(names(&sh.model).len(), full);
    }

    #[test]
    fn importing_never_changes_the_open_book() {
        let mut sh = open();
        click(&mut sh, ids::BTN_CODEX_CLOSE);
        let before = names(&sh.model);
        let book = sh.model.active_book();
        for n in 2..5 {
            sh.model
                .forge_import(&content::spellbook_code(&book))
                .unwrap();
            assert_eq!(sh.model.active_book().name, format!("{} ({n})", book.name));
        }
        assert_eq!(names(&sh.model)[..before.len()], before);
        assert_eq!(sh.model.books_on_desk().entries[0].book, book);
    }

    #[test]
    fn a_phone_shows_the_books_around_the_open_one() {
        let mut sh = open();
        sh.set_layout(LayoutMode::CompactTouch);
        for _ in 0..50 {
            click(&mut sh, ids::BTN_CODEX_ADD);
        }
        let n = names(&sh.model).len();
        for i in [0, 3, 20, n - 1] {
            pick(&mut sh, i);
            let nodes = sh.model.view_screen_arc().nodes.clone();
            let tabs: Vec<_> = ids::TAB_CRAFT_BOOK
                .all()
                .into_iter()
                .filter_map(|id| nodes.get(&id))
                .collect();
            assert_eq!(tabs.len(), PHONE_TABS);
            assert_eq!(tabs.iter().filter(|t| t.selected).count(), 1);
        }
    }

    #[test]
    fn a_ready_made_book_follows_its_new_recipes_until_the_player_changes_it() {
        let mut sh = open();
        pick(&mut sh, 1);
        rename(&mut sh, "Mine");
        let m = save_and_reload(&mut sh);
        let mine = m.codex.entries[1].book.clone();
        // The next version of the game changes both, and has one more.
        let mut cat = Catalog::stub();
        for i in [0, 1] {
            cat.presets[i].spells.swap(0, 1);
        }
        let mut late = cat.presets[2].clone();
        late.name = "Latecomer".into();
        cat.presets.push(late);
        let wanted = cat.presets[0].clone();
        let (list, chosen) = Codex::load(&cat, &sh.storage.0["codex"]).unwrap();
        assert_eq!(list.entries[0].book, wanted);
        assert_eq!(list.entries[1].book, mine);
        assert_eq!(chosen, 1);
        assert_eq!(list.entries.last().unwrap().book.name, "Latecomer");
    }

    #[test]
    fn review_remove_undo_save_preserves_order_and_selection() {
        let mut sh = open();
        for _ in 0..55 {
            click(&mut sh, ids::BTN_CODEX_ADD);
        }
        pick(&mut sh, 32);
        rename(&mut sh, "Keepsake");
        let before = names(&sh.model);
        click(&mut sh, ids::BTN_CODEX_REMOVE);
        click(&mut sh, ids::BTN_CODEX_UNDO);
        let after = save_and_reload(&mut sh);
        assert_eq!(names(&after), before);
        assert_eq!(after.lab_book().name, "Keepsake");
    }

    #[test]
    fn review_a_stored_edit_matching_a_later_default_remains_owned() {
        let mut sh = open();
        pick(&mut sh, 1);
        rename(&mut sh, "Mine");
        let model = save_and_reload(&mut sh);
        let mine = model.codex.entries[1].book.clone();
        // A future release adopts the player's recipe, under its original name.
        let mut cat = Catalog::stub();
        let mut wire: crate::codex::Wire = proto::decode(&sh.storage.0["codex"]).unwrap();
        let mut custom = mine;
        custom.name = cat.presets[1].name.clone();
        custom.spells.swap(0, 1);
        wire.entries[1].book = proto::encode(&custom);
        cat.presets[1] = custom.clone();
        let (mut list, chosen) = Codex::load(&cat, &proto::encode(&wire)).unwrap();
        let before = list.clone();
        list.edit(0).book.name = "Another".into();
        list.settle(&cat);
        let saved = list.wire(&before, chosen);
        let outgoing: crate::codex::Wire = proto::decode(&saved).unwrap();
        cat.presets[1].spells.swap(0, 1);
        let (after, i) = Codex::load(&cat, &saved).unwrap();
        assert!(
            outgoing.deleted.is_empty(),
            "unrequested deletions {:?}",
            outgoing.deleted
        );
        assert_eq!(after.entries[i].book, custom);
    }

    #[test]
    fn review_reset_and_save_only_resets_the_open_default() {
        let mut sh = open();
        let old = names(&sh.model);
        rename(&mut sh, "One");
        pick(&mut sh, 1);
        rename(&mut sh, "Two");
        save_and_reload(&mut sh);
        click(&mut sh, ids::STATION_HUB_CRAFTING);
        click(&mut sh, ids::BTN_CRAFT_BOOKS);
        click(&mut sh, ids::BTN_CODEX_RESET);
        let model = save_and_reload(&mut sh);
        assert_eq!(names(&model)[0], "One");
        assert_eq!(model.lab_book().name, old[1]);
    }

    fn full_desk() -> HeadlessShell {
        let mut sh = HeadlessShell::stub();
        let book = sh.model.catalog().presets[0].clone();
        let books = (0..CODEX_MAX)
            .map(|i| {
                let mut b = book.clone();
                b.name = format!("Archive {}", CODEX_MAX - i);
                b.spell_names[6] = format!("Seventh {i}");
                (b, content::ItemLooks::default_templates())
            })
            .collect();
        sh.model.load_books(books);
        click(&mut sh, ids::STATION_HUB_CRAFTING);
        click(&mut sh, ids::BTN_CRAFT_BOOKS);
        assert_eq!(sh.model.books_on_desk().stored(), 128);
        sh
    }

    fn ordered_entries(
        sh: &HeadlessShell,
    ) -> Vec<(crate::codex::EntryId, Spellbook, content::ItemLooks)> {
        sh.model
            .books_on_desk()
            .entries
            .iter()
            .map(|e| (e.id(), e.book.clone(), e.looks.clone()))
            .collect()
    }

    #[test]
    fn find_review_remove_undo_at_128_preserves_the_exact_book_and_place() {
        let mut sh = full_desk();
        let before = ordered_entries(&sh);
        find(&mut sh, "Seventh 127");
        assert_eq!(rows(&sh), ["Archive 1"]);
        sh.act(UiAction::Key("Enter".into()));
        let chosen = sh.model.active_book();
        assert_eq!(chosen.spell_names[6], "Seventh 127");
        click(&mut sh, ids::BTN_CODEX_REMOVE);
        assert_eq!(sh.model.books_on_desk().stored(), 127);
        assert!(rows(&sh).is_empty());
        click(&mut sh, ids::BTN_CODEX_UNDO);
        assert_eq!(sh.model.books_on_desk().stored(), 128);
        assert_eq!(ordered_entries(&sh), before);
        assert_eq!(sh.model.active_book(), chosen);
        let again = save_and_reload(&mut sh);
        assert_eq!(again.lab_book(), &chosen);
        assert_eq!(again.codex.stored(), 128);
    }

    #[test]
    fn find_review_a_new_book_in_the_freed_slot_consumes_undo() {
        let mut sh = full_desk();
        click(&mut sh, ids::BTN_CODEX_REMOVE);
        click(&mut sh, ids::BTN_CODEX_ADD);
        assert_eq!(sh.model.books_on_desk().stored(), 128);
        assert!(!sh.snapshot().nodes.contains_key(&ids::BTN_CODEX_UNDO.id()));
        let again = save_and_reload(&mut sh);
        assert_eq!(again.codex.stored(), 128);
        assert!(!names(&again).contains(&"Archive 128".to_owned()));
    }

    #[test]
    fn find_review_full_add_or_copy_must_not_spend_undo_sort() {
        for id in [ids::BTN_CODEX_ADD, ids::BTN_CODEX_COPY] {
            let mut sh = full_desk();
            let before = ordered_entries(&sh);
            click(&mut sh, ids::BTN_CODEX_SORT);
            assert!(sh.snapshot().nodes.contains_key(&ids::BTN_CODEX_UNDO.id()));
            click(&mut sh, id);
            assert_eq!(sh.model.books_on_desk().stored(), 128);
            assert!(
                sh.snapshot().nodes.contains_key(&ids::BTN_CODEX_UNDO.id()),
                "{} was refused but discarded Undo sort",
                id.0
            );
            click(&mut sh, ids::BTN_CODEX_UNDO);
            assert_eq!(ordered_entries(&sh), before);
        }
    }

    #[test]
    fn find_review_one_match_cannot_remove_a_second_hidden_book() {
        let mut sh = long();
        rename(&mut sh, "Needle");
        find(&mut sh, "Needle");
        click(&mut sh, ids::BTN_CODEX_REMOVE);
        assert!(rows(&sh).is_empty());
        let after = names(&sh.model);
        click(&mut sh, ids::BTN_CODEX_REMOVE);
        assert_eq!(names(&sh.model), after);
        click(&mut sh, ids::BTN_CODEX_UNDO);
        assert_eq!(sh.model.active_book().name, "Needle");
    }

    #[test]
    fn find_review_rename_can_leave_the_results_without_retargeting_or_resetting() {
        let mut sh = long();
        pick(&mut sh, 0);
        rename(&mut sh, "Needle");
        let mut expected = names(&sh.model);
        find(&mut sh, "Needle");
        rename(&mut sh, "P");
        assert!(rows(&sh).is_empty());
        rename(&mut sh, "Pine");
        expected[0] = "Pine".into();
        assert_eq!(names(&sh.model), expected);
        click(&mut sh, ids::BTN_CODEX_RESET);
        assert_eq!(names(&sh.model), expected);
    }

    #[test]
    fn find_review_sort_then_select_a_twin_and_undo_keeps_the_selected_shortcut() {
        let mut sh = full_desk();
        for i in [6, 64, 99] {
            pick(&mut sh, i);
            rename(&mut sh, "Twin");
        }
        let before = ordered_entries(&sh);
        click(&mut sh, ids::BTN_CODEX_SORT);
        find(&mut sh, "Twin");
        assert_eq!(rows(&sh), ["Twin", "Twin", "Twin"]);
        sh.act(UiAction::Key("End".into()));
        let selected = sh.model.active_book();
        assert_eq!(selected, before[99].1);
        click(&mut sh, ids::BTN_CODEX_UNDO);
        assert_eq!(ordered_entries(&sh), before);
        assert_eq!(sh.model.active_book(), selected);
        assert_eq!(sh.model.open_book(), Some(99));
    }

    #[test]
    fn find_review_an_explicit_title_survives_clearing_its_runes_and_is_searchable() {
        let mut m = super::super::tests::workshop();
        for _ in 0..FIND_FROM {
            m.update(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        }
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(6).unwrap()));
        m.update(UiAction::Type {
            id: ids::INPUT_CRAFT_SPELL_NAME.id(),
            text: "Early Spring".into(),
        });
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        let at = m.open_book().unwrap();
        let book = m.forge_preview().0;
        assert!(book.slot(6).unwrap().0.0.is_empty());
        assert_eq!(m.cat.display_spell_name(book, 6), "Early Spring");
        m.update(UiAction::Click(ids::BTN_CRAFT_BOOKS.id()));
        m.update(UiAction::Type {
            id: ids::INPUT_CODEX_FIND.id(),
            text: "early spring".into(),
        });
        assert_eq!(m.found(), vec![(at, Some("Early Spring".to_owned()))]);
    }
}
