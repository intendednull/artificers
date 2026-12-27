//! The list of books beside the editor, and `modal.codex` with everything that can be done to it.
//! All of it changes the draft. Save keeps it, Back offers to discard it.
use super::*;
use crate::Catalog;

/// How many books the phone's editor shows beside each other. The rest are in the list.
const PHONE_TABS: usize = 6;

pub(in crate::model) const FULL: &str =
    "You have 128 books, and that is all the space there is. Remove one to make room.";
pub(in crate::model) const IMPORT_FULL: &str = "You have 128 books, and that is all the space there is. Remove one, then import again. Your code stays here.";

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

    /// The list itself is about to change: places in it no longer mean what they did.
    fn change_list(&mut self) -> &mut Codex {
        self.forge.undo_clear = None;
        self.forge.undo_remove = None;
        self.draft()
    }

    pub(super) fn append_book(&mut self, book: Spellbook, looks: content::ItemLooks) {
        let end = self.books_on_desk().entries.len();
        self.insert_book(end, book, looks);
    }

    fn insert_book(&mut self, at: usize, book: Spellbook, looks: content::ItemLooks) {
        match self.change_list().add(at, book, looks) {
            Some(i) => self.show_book(i),
            None => self.toast(ids::TOAST_PROFILE_NOTICE, FULL),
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
            self.forge.undo_remove = Some((at, gone));
            self.show_book(at.min(self.books_on_desk().entries.len() - 1));
        }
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
                match self.change_list().restore(&cat, &name) {
                    Some(i) => self.show_book(i),
                    None => self.toast(ids::TOAST_PROFILE_NOTICE, FULL),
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
                "btn.codex.undo" => {
                    if let Some((at, entry)) = self.forge.undo_remove.take() {
                        self.change_list().put_back(at, entry);
                        self.show_book(at);
                    }
                }
                "btn.codex.close" => self.close(Modal::Codex),
                _ => {}
            }
        }
        Vec::new()
    }

    /// Up and Down walk through the list, Page Up and Page Down move the open book in it.
    pub(in crate::model) fn codex_key(&self, key: &str) -> Option<QaId> {
        let row = |i: Option<usize>| ids::TAB_CODEX_BOOK.at(u16::try_from(i?).ok()?);
        match key {
            "ArrowUp" => row(self.forge.sel.checked_sub(1)),
            "ArrowDown" => row(Some(self.forge.sel + 1)),
            "Home" => row(Some(0)),
            "End" => row(self.books_on_desk().entries.len().checked_sub(1)),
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
        for (i, e) in list.entries.iter().enumerate() {
            v.fam(
                ids::TAB_CODEX_BOOK,
                i,
                UiNode::new(Role::Tab, e.book.name.clone())
                    .sel(sel == i)
                    .val(tag(&self.cat, list, i)),
            );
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
        v.put(ids::BTN_CODEX_UP, button("Move up").on(sel > 0));
        v.put(ids::BTN_CODEX_DOWN, button("Move down").on(sel + 1 < n));
        v.put(
            ids::BTN_CODEX_RESET,
            button("Reset")
                .on(list.can_reset(&self.cat, sel))
                .tip("Back to the ready-made spells and icons."),
        );
        v.put(ids::BTN_CODEX_REMOVE, button("Remove").on(n > 1));
        if let Some((_, gone)) = &self.forge.undo_remove {
            v.put(
                ids::BTN_CODEX_UNDO,
                button("Undo remove").val(gone.book.name.clone()),
            );
        }
        for (i, name) in missing(&self.cat, list).enumerate() {
            v.fam(ids::BTN_CODEX_AGAIN, i, button("Add again").val(name));
        }
        v.put(
            ids::READOUT_CODEX_COUNT,
            UiNode::new(Role::Readout, "Books").val(if list.is_full() {
                FULL.to_owned()
            } else {
                n.to_string()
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
        self.forge.undo_remove = None;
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
        assert_eq!(names(&sh.model).len(), CODEX_MAX);
        click(&mut sh, ids::BTN_CODEX_ADD);
        assert_eq!(names(&sh.model).len(), CODEX_MAX);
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
        assert_eq!(names(&sh.model).len(), CODEX_MAX);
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
}
