//! Spellcraft presets, seven equal spell tabs, the rune rail, live testbox and share codes.
//! The simulator determines active runes, weight, cooldown and validity.

mod combos;
pub use combos::{Combo, Ingredient};

use sim::tables::ModuleKind;
use sim::{ModuleRef, SLOTS, SPELL_MAX_MODULES, Spellbook, SpellbookError};

use super::{DocKind, Modal, NodeExt, Screen, UiModel, View, slug};
use crate::docs::BookCodeError;
use crate::ids::{self, QaId};
use crate::{CanvasOp, Role, TestboxOp, UiEffect, UiNode};

/// Testbox size in pixels (UA §3.5).
pub const TESTBOX_W: i32 = 160;
pub const TESTBOX_H: i32 = 120;
const BOOK_NAME_MAX: usize = 20;
const FILTERS: &[&str] = &["all", "delivery", "trigger", "modifier", "ultimate", "fork"];

/// Which book Spellcraft shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookSel {
    Preset(u8),
    Custom(u8),
}

/// Spellcraft state. Edits go to working copies of the custom slots; save commits them.
#[derive(Clone, Debug)]
pub struct ForgeState {
    pub sel: BookSel,
    pub spell: u8,
    undo_clear: Option<ClearSnapshot>,
    trial: Option<combos::Trial>,
    util_open: bool,
    filter: u8,
    slot: Option<u8>,
    pub(super) testbox_readout: Option<String>,
    work: Option<[Spellbook; 3]>,
    /// Artwork arriving with an imported or copied book belongs to the
    /// draft until Save. A discarded draft never changes the stored icons.
    pub(super) staged_looks: [Option<content::ItemLooks>; 3],
    dirty: [bool; 3],
    /// A cancelled draft cannot change the active book or shortcut.
    on_entry: (BookSel, u8, u8),
    last_custom: u8,
    /// The chosen book for a pending Save + Duel lobby, kept apart from the Hub loadout.
    pub(super) duel_book: Option<Spellbook>,
}

impl ForgeState {
    /// Until Save commits the draft, even a different *saved* tab is
    /// private to this editor. A reconnect must keep the original loadout.
    pub(super) fn equipped(&self) -> BookSel {
        if self.work.is_some() {
            self.on_entry.0
        } else {
            self.sel
        }
    }
}

impl Default for ForgeState {
    fn default() -> Self {
        ForgeState {
            sel: BookSel::Custom(0),
            spell: 0,
            undo_clear: None,
            trial: None,
            util_open: false,
            filter: 0,
            slot: None,
            testbox_readout: None,
            work: None,
            staged_looks: Default::default(),
            dirty: [false; 3],
            on_entry: (BookSel::Custom(0), 0, 0),
            last_custom: 0,
            duel_book: None,
        }
    }
}

/// Clearing a preset also auto-clones it. Undo restores the overwritten custom book too.
#[derive(Clone, Debug)]
struct ClearSnapshot {
    selection: BookSel,
    custom: u8,
    spell: u8,
    book: Spellbook,
    art: Option<content::ItemLooks>,
    dirty: bool,
    combo: bool,
}

impl ForgeState {
    pub(super) fn item_changed(&mut self) {
        self.undo_clear = None;
    }

    fn can_undo_clear(&self) -> bool {
        self.undo_clear.as_ref().is_some_and(|undo| {
            self.sel == BookSel::Custom(undo.custom) && self.spell == undo.spell
        })
    }
}

/// Only painted pixels select palette entries. A colour typed into a
/// swatch and then erased stays on the originating device.
fn public_looks(looks: &content::ItemLooks) -> content::ItemLooks {
    let mut copy = looks.clone();
    let used = copy
        .items
        .iter()
        .filter_map(|i| i.pixels.as_deref())
        .fold(0, |mask, px| mask | super::anvil::used_inks(px));
    copy.custom = super::anvil::used_palette(looks.custom, used);
    copy
}

fn spell_label(slot: u8) -> String {
    format!("Spell {}", slot + 1)
}

fn wait_label(weight: u16) -> String {
    match sim::spell_cooldown(weight) {
        0 => "Ready every turn".into(),
        1 => "Wait 1 turn".into(),
        turns => format!("Wait {turns} turns"),
    }
}

fn is_fork(m: &sim::tables::ModuleProps) -> bool {
    m.mods
        .iter()
        .any(|stat| matches!(stat, sim::tables::StatMod::Copies(n) if *n > 1))
}

/// Count one activation at a time. A timer may never fire, a bounce can
/// fire several times, and a split carrier can release several payloads.
pub(super) fn cast_summary(t: &sim::Tables, rail: &[ModuleRef], targets: &[Option<u8>]) -> String {
    let counts = sim::spell_shot_counts(t, rail);
    let group = |start: usize| {
        let mut total = 0;
        let mut distinct = 0;
        for (i, r) in rail
            .iter()
            .enumerate()
            .skip(start)
            .take_while(|(i, _)| *i < counts.len())
        {
            let Some(m) = t.modules.get(usize::from(r.module)) else {
                continue;
            };
            if matches!(m.kind, ModuleKind::Trigger(_)) && targets[i].is_some() {
                break;
            }
            if counts[i] > 0 {
                total += counts[i];
                distinct += 1;
            }
        }
        if distinct > 1 {
            format!("{total} shots · ")
        } else {
            String::new()
        }
    };
    let mut parts = Vec::new();
    let mut idle = None;
    let mut prefix = group(0);
    if prefix.is_empty() {
        prefix.push_str("Cast ");
    }
    for (i, r) in rail.iter().enumerate() {
        let Some(m) = t.modules.get(usize::from(r.module)) else {
            continue;
        };
        let name = crate::human_id(&m.id);
        if targets.get(i).is_none_or(Option::is_none) {
            idle.get_or_insert_with(|| match m.kind {
                ModuleKind::Trigger(_) => format!("{name} is idle. Put it between two shots."),
                _ => format!("{name} is idle. Move it before a shot."),
            });
            continue;
        }
        match m.kind {
            ModuleKind::Trigger(kind) => {
                use sim::tables::TriggerKind;
                let each = targets[i].is_some_and(|shot| counts[usize::from(shot)] > 1);
                let when = match kind {
                    TriggerKind::Timer { ticks: 30 } => "After 0.5s".into(),
                    TriggerKind::Timer { ticks: 90 } => "After 1.5s".into(),
                    TriggerKind::Apex => "At the peak".into(),
                    TriggerKind::OnImpact => "On impact".into(),
                    TriggerKind::OnBounce => "On bounce".into(),
                    TriggerKind::Timer { ticks } => format!("After {ticks} ticks"),
                };
                let verb = if each { "each casts" } else { "cast" };
                prefix = format!(". {when}, {verb} {}", group(i + 1));
            }
            ModuleKind::Delivery(_) => {
                let mut shot = prefix;
                if counts[i] > 1 {
                    shot.push_str(&format!("{}x ", counts[i]));
                }
                let mut trail = None;
                for (j, modifier) in rail.iter().enumerate().take(i) {
                    if targets.get(j) == Some(&Some(i as u8))
                        && let Some(p) = t.modules.get(usize::from(modifier.module))
                        && p.kind == ModuleKind::Modifier
                    {
                        // The shot quantities already describe the fan. Its name
                        // stays on the rune itself and in the inspection card.
                        if is_fork(p) {
                            continue;
                        }
                        if p.id == "material_trail" {
                            trail = modifier.material.and_then(|id| t.mat(id));
                            continue;
                        }
                        if let Some(mat) = modifier.material.and_then(|id| t.mat(id)) {
                            shot.push_str(crate::keywords::material_display(&mat.name));
                            shot.push(' ');
                        }
                        shot.push_str(&crate::human_id(&p.id));
                        shot.push(' ');
                    }
                }
                if let Some(mat) = r.material.and_then(|id| t.mat(id)) {
                    let material = crate::keywords::material_display(&mat.name);
                    // e.g. Acid + "Acid Geyser" must not become "Acid Acid Geyser".
                    let already_prefixed = name.strip_prefix(material).is_some_and(|rest| {
                        rest.chars().next().is_none_or(|c| !c.is_alphanumeric())
                    });
                    if !already_prefixed {
                        shot.push_str(material);
                        shot.push(' ');
                    }
                }
                shot.push_str(&name);
                if let Some(mat) = trail {
                    let material = crate::keywords::material_display(&mat.name);
                    let article = if material.starts_with(['A', 'E', 'I', 'O', 'U']) {
                        "an"
                    } else {
                        "a"
                    };
                    shot.push_str(&format!(" with {article} {material} trail"));
                }
                parts.push(shot);
                prefix = " + ".into();
            }
            ModuleKind::Modifier => {}
        }
    }
    match (parts.is_empty(), idle) {
        (true, None) => "Choose a shot to start".into(),
        (true, Some(hint)) => hint,
        (false, None) => parts.concat(),
        (false, Some(hint)) => format!("{}. {hint}", parts.concat()),
    }
}

/// The `err.craft.*` id and message for one validation error, and the slot it belongs to
/// (`None` = whole book).
fn err_for(e: &SpellbookError) -> Option<(Option<u8>, ids::FixedId, String)> {
    use SpellbookError as E;
    Some(match *e {
        // Retained for old validation results only.
        E::SpellOverBudget { .. }
        | E::BookOverBudget { .. }
        | E::UltimateOnlyInStandardSlot { .. }
        | E::NoZeroCdSpell => return None,
        E::MissingDelivery { slot } | E::ModuleCount { slot, count: 0 } => (
            Some(slot),
            ids::ERR_CRAFT_MISSING_DELIVERY,
            format!("{} needs a shot (Bolt, Bomb, Flask …)", spell_label(slot)),
        ),
        E::ModuleCount { slot, count } => (
            Some(slot),
            ids::ERR_CRAFT_MISSING_DELIVERY,
            format!(
                "{} has {count} runes. Use up to {SPELL_MAX_MODULES}.",
                spell_label(slot)
            ),
        ),
        E::Grammar { slot, pos } => (
            Some(slot),
            ids::ERR_CRAFT_BAD_ORDER,
            format!(
                "{} slot {}: check this rune and its target",
                spell_label(slot),
                pos + 1
            ),
        ),
        E::UnknownModule { slot, pos } | E::BadMaterial { slot, pos } => (
            Some(slot),
            ids::ERR_CRAFT_BAD_ORDER,
            format!(
                "{} slot {}: unknown rune or material",
                spell_label(slot),
                pos + 1
            ),
        ),
        E::UnknownUtility => (
            None,
            ids::ERR_CRAFT_BAD_ORDER,
            "Unknown swift utility".to_owned(),
        ),
    })
}

impl UiModel {
    pub(super) fn open_forge(&mut self, back: Screen) -> Vec<UiEffect> {
        let hub_selection = (self.forge.sel, self.forge.last_custom, self.forge.spell);
        // Lobby selections are authoritative. A player can pick another
        // book there without ever opening the editor. Match the complete
        // recipe (including Swift), not just a possibly duplicated label.
        if back == Screen::LobbyRoom
            && let Some(equipped) = self.lobby_book()
        {
            let selection = self
                .cat
                .presets
                .iter()
                .position(|b| b == equipped)
                .map(|i| BookSel::Preset(i as u8))
                .or_else(|| {
                    self.books
                        .iter()
                        .position(|b| b == equipped)
                        .map(|i| BookSel::Custom(i as u8))
                });
            if let Some(selection) = selection {
                if self.forge.sel != selection {
                    self.forge.spell = 0;
                    self.forge.filter = 0;
                }
                self.forge.sel = selection;
                if let BookSel::Custom(index) = selection {
                    self.forge.last_custom = index;
                }
            } else {
                self.toast(
                    ids::TOAST_PROFILE_NOTICE,
                    "This room book is not in your library. Back keeps it equipped.",
                );
            }
        }
        self.screen = Screen::Spellcraft;
        self.return_to = back;
        self.forge.trial = None;
        self.forge.work = Some(self.books.clone());
        self.forge.staged_looks = Default::default();
        self.forge.dirty = [false; 3];
        // A lobby edit is temporary for the room; returning to the Lab keeps
        // the book that was equipped on the Hub.
        self.forge.on_entry = if back == Screen::LobbyRoom {
            hub_selection
        } else {
            (self.forge.sel, self.forge.last_custom, self.forge.spell)
        };
        self.forge.slot = None;
        self.forge.undo_clear = None;
        self.forge.util_open = false;
        self.forge.testbox_readout = None;
        Vec::new()
    }

    /// The unsaved book and slot currently shown on the Spellcraft rail.
    pub fn forge_preview(&self) -> (&Spellbook, u8) {
        if let Some(trial) = &self.forge.trial {
            return (trial.book(), self.forge.spell);
        }
        (self.book_on_rail(), self.forge.spell)
    }

    /// The draft below a temporary comparison, including unsaved edits.
    fn book_on_rail(&self) -> &Spellbook {
        match self.forge.sel {
            BookSel::Preset(i) => self.cat.presets.get(usize::from(i)),
            BookSel::Custom(i) => self
                .forge
                .work
                .as_ref()
                .unwrap_or(&self.books)
                .get(usize::from(i)),
        }
        .unwrap_or(&self.cat.tables.default_spellbook)
    }

    pub(super) fn active_book(&self) -> Spellbook {
        self.forge_preview().0.clone()
    }

    /// The book to edit, auto-cloning a preset into the last custom slot (UA §3.5).
    fn edit_book(&mut self) -> &mut Spellbook {
        self.forge.undo_clear = None;
        if let BookSel::Preset(preset) = self.forge.sel {
            let mut b = self.active_book();
            b.name = format!("{} (Custom)", b.name)
                .chars()
                .take(BOOK_NAME_MAX)
                .collect();
            let i = self.forge.last_custom;
            if let Some(w) = self
                .forge
                .work
                .as_mut()
                .and_then(|w| w.get_mut(usize::from(i)))
            {
                *w = b;
            }
            if let Some(art) = self
                .preset_looks
                .get(usize::from(preset))
                .filter(|x| !x.is_default())
            {
                self.stage_item_art(usize::from(i), art.clone());
            }
            self.forge.sel = BookSel::Custom(i);
        }
        let i = match self.forge.sel {
            BookSel::Custom(i) => usize::from(i).min(2),
            BookSel::Preset(_) => usize::from(self.forge.last_custom).min(2),
        };
        self.forge.dirty[i] = true;
        let work = self.forge.work.get_or_insert_with(|| self.books.clone());
        &mut work[i]
    }

    pub(super) fn forge_options(&self, id: &QaId) -> Option<Vec<(String, bool)>> {
        (id.as_str() == "select.craft.mat_param").then(|| {
            self.selected_module()
                .map(|(m, _)| {
                    m.materials
                        .iter()
                        .filter_map(|mat| self.cat.tables.mat(*mat))
                        .map(|p| (p.name.clone(), true))
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    fn selected_module(&self) -> Option<(&sim::tables::ModuleProps, ModuleRef)> {
        let s = self.forge.slot?;
        let book = self.active_book();
        let r = *book.slot(self.forge.spell)?.0.0.get(usize::from(s))?;
        Some((self.cat.tables.modules.get(usize::from(r.module))?, r))
    }

    pub(super) fn forge_rename(&mut self, text: String) {
        if let BookSel::Custom(_) = self.forge.sel {
            self.edit_book().name = text
                .chars()
                .filter(|c| !c.is_control())
                .take(BOOK_NAME_MAX)
                .collect();
        }
    }

    pub(super) fn forge_select(&mut self, option: &str) -> Vec<UiEffect> {
        let Some((m, _)) = self.selected_module() else {
            return Vec::new();
        };
        let mat = m
            .materials
            .iter()
            .copied()
            .find(|mat| self.cat.tables.mat(*mat).is_some_and(|p| p.name == option));
        let (w, s) = (self.forge.spell, self.forge.slot.map(usize::from));
        if let (Some(mat), Some(s)) = (mat, s)
            && let Some((spell, _)) = self.edit_book().slot_mut(w)
            && let Some(r) = spell.0.get_mut(s)
        {
            r.material = Some(mat);
        }
        Vec::new()
    }

    pub(super) fn forge_key(&self, key: &str) -> Option<QaId> {
        match key {
            "Digit1" | "Digit2" | "Digit3" | "Digit4" | "Digit5" | "Digit6" | "Digit7" => {
                let i = u16::from(key.as_bytes()[5] - b'1');
                ids::TAB_CRAFT_SPELL.at(i)
            }
            "KeyQ" => Some(ids::TAB_CRAFT_UTILITY.id()),
            "KeyR" => Some(ids::BTN_CRAFT_TESTBOX_RESET.id()),
            _ => None,
        }
    }

    /// Fit a library tap into the last cast. Dragging always uses the exact drop point.
    /// Preserve the relative order of existing runes.
    fn tap_position(&self, kind: ModuleKind) -> Option<usize> {
        let book = self.active_book();
        let (spell, _) = book.slot(self.forge.spell)?;
        let rail = &spell.0;
        let delivery = |r: &ModuleRef| {
            self.cat
                .tables
                .modules
                .get(usize::from(r.module))
                .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
        };
        match kind {
            ModuleKind::Modifier if delivery(rail.last()?) => Some(rail.len() - 1),
            ModuleKind::Trigger(_) => rail
                .windows(2)
                .rposition(|pair| pair.iter().all(delivery))
                .map(|i| i + 1),
            _ => None,
        }
    }

    fn add_module(&mut self, module: u8, at: Option<usize>) {
        let Some(props) = self.cat.tables.modules.get(usize::from(module)) else {
            return;
        };
        let w = self.forge.spell;
        let material = props.materials.first().copied();
        let at = at.or_else(|| self.tap_position(props.kind));
        let Some((spell, _)) = self.edit_book().slot_mut(w) else {
            return;
        };
        let rail = &mut spell.0;
        let r = ModuleRef { module, material };
        let idx = match at {
            Some(i) if i < rail.len() && rail.len() >= SPELL_MAX_MODULES => {
                rail[i] = r;
                i
            }
            Some(i) if i <= rail.len() => {
                rail.insert(i, r);
                i
            }
            _ if rail.len() < SPELL_MAX_MODULES => {
                rail.push(r);
                rail.len() - 1
            }
            _ => return,
        };
        self.forge.slot = u8::try_from(idx).ok();
    }

    fn clear_or_restore_spell(&mut self) {
        self.forge.slot = None;
        if self.forge.can_undo_clear() {
            if let Some(undo) = self.forge.undo_clear.take() {
                *self.edit_book() = undo.book;
                self.forge.dirty[usize::from(undo.custom)] = undo.dirty;
                self.forge.staged_looks[usize::from(undo.custom)] = undo.art;
                self.forge.sel = undo.selection;
            }
            return;
        }

        let custom = match self.forge.sel {
            BookSel::Preset(_) => self.forge.last_custom,
            BookSel::Custom(i) => i,
        };
        let i = usize::from(custom);
        let Some(book) = self.forge.work.as_ref().and_then(|work| work.get(i)) else {
            return;
        };
        let undo = ClearSnapshot {
            selection: self.forge.sel,
            custom,
            spell: self.forge.spell,
            book: book.clone(),
            dirty: self.forge.dirty[i],
            art: self.forge.staged_looks[i].clone(),
            combo: false,
        };
        if let Some((spell, _)) = self.edit_book().slot_mut(undo.spell) {
            spell.0.clear();
            self.forge.undo_clear = Some(undo);
        }
    }

    pub(super) fn forge_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        if s == "btn.craft.combos" || self.forge.trial.is_some() {
            return self.combo_click(s);
        }
        let idx = |p: &str| s.strip_prefix(p).and_then(|i| i.parse::<u8>().ok());
        if let Some(i) = idx("tab.craft.preset.") {
            self.forge.sel = BookSel::Preset(i);
            self.forge.slot = None;
        } else if let Some(i) = idx("tab.craft.custom.") {
            self.forge.sel = BookSel::Custom(i);
            self.forge.last_custom = i;
            self.forge.slot = None;
        } else if let Some(i) = idx("tab.craft.spell.") {
            self.forge.spell = i.min((SLOTS - 1) as u8);
            self.forge.slot = None;
        } else if let Some(i) = s
            .strip_prefix("filter.craft.category.")
            .and_then(|n| FILTERS.iter().position(|f| *f == n))
        {
            self.forge.filter = i as u8;
        } else if let Some(i) = idx("slot.craft.rune.") {
            if self.forge.slot == Some(i) {
                let w = self.forge.spell;
                if let Some((spell, _)) = self.edit_book().slot_mut(w)
                    && usize::from(i) < spell.0.len()
                {
                    spell.0.remove(usize::from(i));
                }
                self.forge.slot = None;
            } else {
                self.forge.slot = Some(i);
            }
        } else if let Some(name) = s.strip_prefix("card.craft.rune.") {
            if let Some(m) = self.module_by_slug(name) {
                self.add_module(m, None);
            }
        } else if let Some(name) = s.strip_prefix("btn.craft.util.") {
            let u = self
                .cat
                .tables
                .utilities
                .iter()
                .position(|u| slug(&u.id) == name)
                .and_then(|p| u8::try_from(p).ok());
            if let Some(u) = u {
                self.edit_book().swift = sim::UtilityId(u);
                self.forge.util_open = false;
            }
        } else {
            match s {
                "btn.craft.clear_spell" => self.clear_or_restore_spell(),
                "tab.craft.utility" => self.forge.util_open = !self.forge.util_open,
                "btn.craft.testbox_reset" => {
                    self.forge.testbox_readout = None;
                    return vec![UiEffect::Testbox(TestboxOp::Reset)];
                }
                "btn.craft.export" => {
                    let mut book = self.active_book();
                    if book.name.trim().is_empty() {
                        book.name = format!("Codex {}", self.forge.last_custom + 1);
                    }
                    let looks = self.looks_for_book(self.forge.sel);
                    let doc = content::SpellbookDoc::with_looks(book, public_looks(looks));
                    if let Ok(code) = content::encode_spellbook_doc_code(&doc) {
                        self.open_share(code);
                    } else {
                        self.toast(
                            ids::TOAST_PROFILE_NOTICE,
                            "Could not export this book. Check its name and icons.",
                        );
                    }
                }
                "btn.craft.import" => self.open_import(DocKind::Spellbook),
                "btn.craft.duel" if self.return_to == Screen::Title && self.room.is_none() => {
                    let chosen = self.active_book();
                    let hub_selection = self.forge.on_entry;
                    let mut effects = self.forge_save_back();
                    // A failed save selects its incomplete slot and stays in
                    // Spellcraft. Never open a room over the recovery dialog.
                    if self.screen == Screen::Title && self.modals.is_empty() {
                        // The duel lobby equips the chosen book, but ordinary
                        // rooms keep the Hub loadout that was equipped before.
                        self.forge.duel_book = Some(chosen);
                        (self.forge.sel, self.forge.last_custom, self.forge.spell) = hub_selection;
                        effects.extend(self.local_duel(super::Pending::CraftDuel));
                    }
                    return effects;
                }
                "btn.craft.cancel" => {
                    if self
                        .forge
                        .work
                        .as_ref()
                        .is_some_and(|work| work != &self.books)
                        || self
                            .forge
                            .staged_looks
                            .iter()
                            .zip(&self.item_looks)
                            .any(|(draft, stored)| draft.as_ref().is_some_and(|d| d != stored))
                    {
                        self.open(Modal::ConfirmDiscard);
                        return Vec::new();
                    }
                    self.cancel_forge();
                    return self.leave_editor();
                }
                "btn.craft.save_back" => return self.forge_save_back(),
                _ => {}
            }
        }
        Vec::new()
    }

    fn module_by_slug(&self, name: &str) -> Option<u8> {
        self.cat
            .tables
            .modules
            .iter()
            .position(|m| slug(&m.id) == name)
            .and_then(|p| u8::try_from(p).ok())
    }

    pub(super) fn forge_drag(&mut self, from: &QaId, to: &QaId) -> Vec<UiEffect> {
        let Some(dst) = to
            .as_str()
            .strip_prefix("slot.craft.rune.")
            .and_then(|i| i.parse::<usize>().ok())
        else {
            return Vec::new();
        };
        if let Some(name) = from.as_str().strip_prefix("card.craft.rune.") {
            if let Some(m) = self.module_by_slug(name) {
                self.add_module(m, Some(dst));
            }
        } else if let Some(src) = from
            .as_str()
            .strip_prefix("slot.craft.rune.")
            .and_then(|i| i.parse::<usize>().ok())
        {
            let w = self.forge.spell;
            if let Some((spell, _)) = self.edit_book().slot_mut(w) {
                let rail = &mut spell.0;
                if src < rail.len() && src != dst {
                    let r = rail.remove(src);
                    let dst = dst.min(rail.len());
                    rail.insert(dst, r);
                    self.forge.slot = u8::try_from(dst).ok();
                }
            }
        }
        Vec::new()
    }

    pub(super) fn forge_import(&mut self, text: &str) -> Result<(), BookCodeError> {
        if text.len() <= 2048 && text.contains("#spell=") {
            return self
                .preview_pasted_spell(text)
                .then_some(())
                .ok_or(BookCodeError::Invalid);
        }
        let report = content::decode_spellbook_doc_code_lenient(text, &self.cat.tables).map_err(
            |e| match e {
                content::ItemCodecError::OldCode => BookCodeError::OldFormat,
                _ => BookCodeError::Invalid,
            },
        )?;
        *self.edit_book() = report.doc.book;
        // A plain second import cancels an earlier staged icon set but
        // preserves art already saved in the destination book. Strip any
        // colours a third-party code included without using on an item.
        let index = usize::from(self.forge.last_custom);
        if let Some(looks) = report.doc.looks.as_ref() {
            self.stage_item_art(index, public_looks(looks));
        } else {
            self.forge.staged_looks[index] = None;
        }
        if report.dropped_looks.is_some() {
            self.toast(
                ids::TOAST_PROFILE_NOTICE,
                "Imported the spells. Invalid icons were skipped.",
            );
        }
        self.forge.slot = None;
        Ok(())
    }

    pub(super) fn cancel_forge(&mut self) {
        (self.forge.sel, self.forge.last_custom, self.forge.spell) = self.forge.on_entry;
        self.forge_discard();
    }

    pub(super) fn forge_discard(&mut self) {
        self.forge.trial = None;
        self.forge.work = None;
        self.forge.staged_looks = Default::default();
        self.forge.dirty = [false; 3];
        self.forge.undo_clear = None;
    }

    fn forge_save_back(&mut self) -> Vec<UiEffect> {
        let mut work = self
            .forge
            .work
            .clone()
            .unwrap_or_else(|| self.books.clone());
        // A blank label is convenient while typing but cannot round-trip in
        // a portable book. Give it the same name as a fresh slot on save.
        for (i, book) in work.iter_mut().enumerate() {
            if !self.forge.dirty[i] {
                continue;
            }
            if book.name.trim().is_empty() {
                book.name = format!("Codex {}", i + 1);
            }
            if let Err(errs) = sim::validate_spellbook(&self.cat.tables, book) {
                self.forge.sel = BookSel::Custom(i as u8);
                let first = errs.iter().find_map(|e| self.visible_error(book, e));
                if let Some((w, id, _)) = first {
                    if let Some(w) = w {
                        self.forge.spell = w;
                    }
                    self.reject_derived(id.id());
                }
                self.open(Modal::ConfirmDiscard);
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        for (i, book) in work.iter().enumerate() {
            if self.forge.dirty[i] {
                out.push(UiEffect::Storage(crate::StorageOp::Save {
                    key: format!("{}{i}", super::keys::BOOK_PREFIX),
                    bytes: proto::encode(book),
                }));
                if let Some(looks) = self.forge.staged_looks[i].take()
                    && let Ok(bytes) = looks.to_blob()
                {
                    for (slot, look) in looks.items.iter().enumerate() {
                        if *look
                            != content::ItemLook::template(content::ItemKind::SLOT_DEFAULTS[slot])
                        {
                            self.newer_art[i] &= !(1 << slot);
                        }
                    }
                    self.item_looks[i] = looks;
                    out.push(UiEffect::Storage(crate::StorageOp::Save {
                        key: format!("{}{i}", super::keys::LOOKS_PREFIX),
                        bytes,
                    }));
                }
            }
        }
        self.books = work;
        self.forge_discard();
        let chosen = self.active_book();
        if self.return_to == Screen::LobbyRoom
            && let Some(seat) = self.room.as_ref().and_then(|r| r.seat)
        {
            out.push(UiEffect::Lobby(proto::LobbyOp::SetSpellbook {
                seat,
                spellbook: chosen,
            }));
            (self.forge.sel, self.forge.last_custom, self.forge.spell) = self.forge.on_entry;
        } else if matches!(self.return_to, Screen::Match { sandbox: true }) {
            out.extend(self.refresh_sandbox_book(self.lab_book().clone()));
        }
        out.extend(self.leave_editor());
        out
    }

    pub(super) fn testbox_op(&mut self, op: CanvasOp) -> Vec<UiEffect> {
        let (x, y) = match op {
            CanvasOp::ClickAt { x, y }
            | CanvasOp::Paint { x, y }
            | CanvasOp::StrokeEnd { x, y } => (x, y),
            CanvasOp::StrokeStart { .. } | CanvasOp::StrokeMove { .. } => return Vec::new(),
            CanvasOp::DragPath(p) => match p.last() {
                Some(&xy) => xy,
                None => return Vec::new(),
            },
        };
        if !(0..TESTBOX_W).contains(&x) || !(0..TESTBOX_H).contains(&y) {
            return Vec::new();
        }
        self.forge.testbox_readout = Some(format!(
            "fired {} at {x},{y}",
            spell_label(self.forge.spell)
        ));
        vec![UiEffect::Testbox(TestboxOp::Fire {
            spellbook: Box::new(self.active_book()),
            slot: self.forge.spell,
            x,
            y,
        })]
    }

    /// Validation and Save must point to the same visible error, even when
    /// the invalid book or spell was not selected before Save.
    fn visible_error(
        &self,
        book: &Spellbook,
        e: &SpellbookError,
    ) -> Option<(Option<u8>, ids::FixedId, String)> {
        let (w, mut id, mut msg) = err_for(e)?;
        if let SpellbookError::MissingDelivery { slot } = *e
            && let Some((spell, _)) = book.slot(slot)
            && spell.0.iter().any(|r| {
                self.cat
                    .tables
                    .modules
                    .get(usize::from(r.module))
                    .is_some_and(|m| matches!(m.kind, ModuleKind::Trigger(_)))
            })
        {
            id = ids::ERR_CRAFT_BAD_ORDER;
            msg = "Add a shot. A trigger connects two shots.".into();
        }
        Some((w, id, msg))
    }

    /// `err.craft.*` nodes for the active book and spell.
    pub(super) fn forge_errors(&self, v: &mut View) {
        let book = self.active_book();
        if let Err(errs) = sim::validate_spellbook(&self.cat.tables, &book) {
            let mut showed_any = false;
            for e in &errs {
                let Some((w, id, msg)) = self.visible_error(&book, e) else {
                    continue;
                };
                if (w.is_none() || w == Some(self.forge.spell)) && !v.nodes.contains_key(&id.id()) {
                    v.error(id, &msg);
                    showed_any = true;
                }
            }
            // Even when browsing a valid spell tab, surface the first blocking error from another
            // slot so the player sees why Save & Back / Save + Duel / Export are disabled.
            if !showed_any
                && let Some((w, id, msg)) = errs.iter().find_map(|e| self.visible_error(&book, e))
                && !v.nodes.contains_key(&id.id())
            {
                let msg = match w {
                    Some(slot) if !msg.starts_with(&spell_label(slot)) => {
                        format!("{}: {msg}", spell_label(slot))
                    }
                    _ => msg,
                };
                v.error(id, &msg);
            }
        }
    }

    pub(super) fn view_forge(&self, v: &mut View) {
        let f = &self.forge;
        let book = self.active_book();
        let errs = sim::validate_spellbook(&self.cat.tables, &book)
            .err()
            .unwrap_or_default();
        let spell_bad = |w: u8| {
            errs.iter()
                .filter_map(err_for)
                .any(|(slot, _, _)| slot == Some(w))
        };
        for i in 0..self.cat.presets.len().min(6) {
            v.fam(
                ids::TAB_CRAFT_PRESET,
                i,
                UiNode::new(Role::Tab, self.cat.presets[i].name.clone())
                    .sel(f.sel == BookSel::Preset(i as u8)),
            );
        }
        let customs = f.work.as_ref().unwrap_or(&self.books);
        for (i, b) in customs.iter().enumerate() {
            v.fam(
                ids::TAB_CRAFT_CUSTOM,
                i,
                UiNode::new(Role::Tab, b.name.clone()).sel(f.sel == BookSel::Custom(i as u8)),
            );
        }
        let is_custom = matches!(f.sel, BookSel::Custom(_));
        v.put(
            ids::INPUT_CRAFT_BOOK_NAME,
            UiNode::new(Role::TextInput, "Spellbook Name")
                .on(is_custom)
                .val(book.name.clone()),
        );
        for w in 0..SLOTS as u8 {
            let Some((spell, _)) = book.slot(w) else {
                continue;
            };
            let weight = sim::spell_weight(&self.cat.tables, &spell.0);
            let label = spell_label(w);
            let name = self.cat.spell_name_at(&book, w).unwrap_or(&label);
            let hint = crate::keywords::breach_hint(name);
            let mut chips = Vec::new();
            if sim::is_ultimate(weight) {
                chips.push("Ultimate".to_owned());
            }
            chips.push(format!("Weight {weight}"));
            chips.push(wait_label(weight));
            if hint.is_some() {
                chips.push("Break terrain".to_owned());
            }
            let node = UiNode::new(Role::Tab, &label)
                .sel(f.spell == w)
                .err(spell_bad(w).then(|| "invalid".to_owned()))
                .tip_full(
                    name,
                    hint.unwrap_or("Weight 9 or more makes a spell Ultimate."),
                    chips,
                    hint.map(|_| "Delivery"),
                );
            v.fam(ids::TAB_CRAFT_SPELL, usize::from(w), node);
        }
        let active_util = self.cat.tables.utilities.get(usize::from(book.swift.0));
        let util_name = active_util.map_or("—".to_owned(), |u| crate::human_id(&u.id));
        let (util_desc, util_kws) = active_util.map_or(
            (
                "Instant free utility cast that does not end your turn.",
                &["Swift"][..],
            ),
            |u| crate::keywords::utility_summary(&u.id),
        );
        v.put(
            ids::TAB_CRAFT_UTILITY,
            UiNode::new(Role::Tab, "Swift Utility")
                .sel(f.util_open)
                .val(util_name.clone())
                .tip_full(
                    format!("Swift: {util_name}"),
                    util_desc,
                    ["Swift", "Instant · Doesn't end turn"],
                    util_kws.iter().copied(),
                ),
        );
        if f.util_open {
            for (i, u) in self.cat.tables.utilities.iter().enumerate() {
                let u_title = crate::human_id(&u.id);
                let (u_desc, u_kws) = crate::keywords::utility_summary(&u.id);
                let cd_label = if u.cooldown_turns == 1 {
                    "1 turn cooldown".to_owned()
                } else {
                    format!("{} turns cooldown", u.cooldown_turns)
                };
                v.named(
                    ids::BTN_CRAFT_UTIL,
                    &slug(&u.id),
                    UiNode::new(Role::Button, u_title.clone())
                        .sel(usize::from(book.swift.0) == i)
                        .val(cd_label.clone())
                        .tip_full(
                            format!("Swift: {u_title}"),
                            u_desc,
                            ["Swift".to_owned(), cd_label],
                            u_kws.iter().copied(),
                        ),
                );
            }
        }
        let rail = book
            .slot(f.spell.min((SLOTS - 1) as u8))
            .map_or(&[][..], |(s, _)| &s.0[..]);
        let undo = f.can_undo_clear();
        let undo_example = undo && f.undo_clear.as_ref().is_some_and(|x| x.combo);
        v.put(
            ids::BTN_CRAFT_COMBOS,
            UiNode::new(Role::Button, "Try combos").tip(
                "Try the examples or compare orders of your own spell. Back keeps your draft.",
            ),
        );
        v.put(
            ids::BTN_CRAFT_CLEAR_SPELL,
            UiNode::new(
                Role::Button,
                if undo_example {
                    "Undo combo"
                } else if undo {
                    "Undo clear"
                } else {
                    "Clear spell"
                },
            )
            .on(undo || !rail.is_empty())
            .tip(if undo_example {
                "Restore your spell from before the comparison."
            } else if undo {
                "Restore the spell you cleared."
            } else {
                "Remove all runes from this spell. Undo before the next edit."
            }),
        );
        let targets = sim::rune_targets(&self.cat.tables, rail);
        for (s, target) in targets.iter().enumerate() {
            let r = rail.get(s);
            let mod_props = r.and_then(|r| self.cat.tables.modules.get(usize::from(r.module)));
            let label = mod_props.map_or("(empty)".to_owned(), |m| crate::human_id(&m.id));
            let mat = r
                .and_then(|r| r.material)
                .and_then(|m| self.cat.tables.mat(m))
                .map(|p| p.name.clone());
            let bad_here = errs.iter().any(|e| {
                matches!(*e, SpellbookError::Grammar { slot, pos }
                    | SpellbookError::BadMaterial { slot, pos }
                    | SpellbookError::UnknownModule { slot, pos }
                    if slot == f.spell && usize::from(pos) == s)
            });
            let mut n = UiNode::new(Role::Slot, label)
                .on(r.is_some())
                .sel(f.slot == Some(s as u8))
                .err(bad_here.then(|| "invalid placement".to_owned()));
            if r.is_some() && target.is_none() {
                n = n.val("Idle");
            } else if let Some(mat) = mat {
                n = n.val(mat);
            }
            if let Some(m) = mod_props {
                n.tooltip = Some(rune_tooltip(m, target.is_none()));
            }
            v.fam(ids::SLOT_CRAFT_RUNE, s, n);
        }
        for (i, name) in FILTERS.iter().enumerate() {
            v.named(
                ids::FILTER_CRAFT_CATEGORY,
                name,
                UiNode::new(
                    Role::Tab,
                    if *name == "ultimate" {
                        "Apex".to_owned()
                    } else {
                        crate::human_id(name)
                    },
                )
                .sel(usize::from(f.filter) == i),
            );
        }
        let show_fans = FILTERS.get(usize::from(f.filter)) == Some(&"fork");
        let full = rail.len() >= SPELL_MAX_MODULES;
        for m in &self.cat.tables.modules {
            let cat_ok = match f.filter {
                0 => true,
                1 => matches!(m.kind, ModuleKind::Delivery(_)),
                2 => matches!(m.kind, ModuleKind::Trigger(_)),
                3 => matches!(m.kind, ModuleKind::Modifier) && !is_fork(m),
                4 => m.ultimate_only,
                5 => is_fork(m),
                _ => true,
            };
            if !cat_ok {
                continue;
            }
            let mut card = UiNode::new(Role::Card, crate::human_id(&m.id))
                .on(!full)
                .val(m.pts.to_string());
            if show_fans && let Some(fan) = fan_label(m) {
                card = card.val(fan);
            }
            card.tooltip = Some(rune_tooltip(m, false));
            v.named(ids::CARD_CRAFT_RUNE, &slug(&m.id), card);
        }
        if let Some((m, r)) = self.selected_module()
            && !m.materials.is_empty()
        {
            let cur = r
                .material
                .and_then(|x| self.cat.tables.mat(x))
                .map_or(String::new(), |p| p.name.clone());
            v.put(
                ids::SELECT_CRAFT_MAT_PARAM,
                UiNode::new(Role::Select, "Bound Material").val(cur),
            );
        }
        let weight = sim::spell_weight(&self.cat.tables, rail);
        let terms = rail
            .iter()
            .zip(targets)
            .filter_map(|(r, target)| {
                let m = self.cat.tables.modules.get(usize::from(r.module))?;
                Some(if target.is_some() {
                    m.pts.to_string()
                } else {
                    "0".to_owned()
                })
            })
            .collect::<Vec<_>>();
        let sum = if terms.is_empty() {
            "0".into()
        } else {
            terms.join(" + ")
        };
        v.put(
            ids::METER_CRAFT_SPELL_BUDGET,
            UiNode::new(Role::Meter, "Weight").val(weight.to_string())
                .tip(format!("{sum}. Idle runes add 0. Active Apex runes set a minimum of 9. Weight 9 or more earns Ultimate.")),
        );
        v.put(
            ids::METER_CRAFT_BOOK_BUDGET,
            UiNode::new(Role::Meter, "Slots").val(format!("{} / {SPELL_MAX_MODULES}", rail.len())),
        );
        v.put(
            ids::READOUT_CRAFT_SPELL_STATS,
            UiNode::new(
                Role::Readout,
                cast_summary(&self.cat.tables, rail, &targets),
            )
            .val(wait_label(weight)),
        );
        self.forge_errors(v);
        let mut tb = UiNode::new(Role::Canvas, "Testbox 160×120").on(!spell_bad(f.spell));
        if let Some(r) = &f.testbox_readout {
            tb = tb.val(r.clone());
        }
        v.put(ids::CANVAS_CRAFT_TESTBOX, tb);
        v.put(
            ids::BTN_CRAFT_TESTBOX_RESET,
            UiNode::new(Role::Button, "Reset Testbox"),
        );
        let block_reason = (!errs.is_empty()).then(|| {
            errs.iter()
                .find_map(|e| {
                    let (w, _, msg) = self.visible_error(&book, e)?;
                    Some(match w {
                        Some(slot) if !msg.starts_with(&spell_label(slot)) => {
                            format!("{}: {msg}", spell_label(slot))
                        }
                        _ => msg,
                    })
                })
                .unwrap_or_else(|| "Fill empty slot(s) or fix errors.".to_owned())
        });
        v.put(
            ids::BTN_CRAFT_EXPORT,
            UiNode::new(Role::Button, "Export")
                .on(errs.is_empty())
                .tip(match &block_reason {
                    Some(msg) => format!("Finish before exporting: {msg}"),
                    None => "Export this spellbook as a share code.".to_owned(),
                }),
        );
        v.put(ids::BTN_CRAFT_IMPORT, UiNode::new(Role::Button, "Import"));
        if self.return_to == Screen::Title && self.room.is_none() {
            v.put(
                ids::BTN_CRAFT_DUEL,
                UiNode::new(Role::Button, "Save + Duel")
                    .on(errs.is_empty())
                    .tip(match &block_reason {
                        Some(msg) => format!("Finish before starting a duel: {msg}"),
                        None => "Save and equip this book for a local duel against a bot. Choose a map before starting.".to_owned(),
                    }),
            );
        }
        v.put(
            ids::BTN_CRAFT_CANCEL,
            UiNode::new(Role::Button, "Back")
                .tip("Leave without saving changes to your spellbook. Esc"),
        );
        v.put(
            ids::BTN_CRAFT_SAVE_BACK,
            UiNode::new(
                Role::Button,
                if self.return_to == Screen::LobbyRoom {
                    "Save & Back to Lobby"
                } else {
                    "Save & Back"
                },
            )
            .on(errs.is_empty())
            .tip(match &block_reason {
                Some(msg) => format!("Finish before saving: {msg}"),
                None => "Save changes to your spellbook and go back.".to_owned(),
            }),
        );
    }
}

fn fan_label(m: &sim::tables::ModuleProps) -> Option<String> {
    use sim::tables::StatMod;
    let rays = m.mods.iter().find_map(|x| match x {
        StatMod::Copies(n) if *n > 1 => Some(n),
        _ => None,
    })?;
    let arc = m
        .mods
        .iter()
        .find_map(|x| match x {
            StatMod::Spread(n) => Some(n),
            _ => None,
        })
        .copied()
        .unwrap_or(0);
    let degrees = (u32::from(arc) * 360 + 32768) / 65536;
    Some(format!("{rays} rays · {degrees} deg"))
}

/// Builds a rich two-tier tooltip for a Spellcraft rune card or placed rune slot.
fn rune_tooltip(m: &sim::tables::ModuleProps, idle: bool) -> crate::Tooltip {
    let role_badge = match m.kind {
        ModuleKind::Delivery(_) => "DELIVERY",
        ModuleKind::Trigger(_) => "TRIGGER",
        ModuleKind::Modifier if is_fork(m) => "FORK",
        ModuleKind::Modifier => "MODIFIER",
    };
    let (summary, kws) = crate::keywords::module_summary(&m.id);
    let weight = if idle { 0 } else { m.pts };
    let mut chips = vec![role_badge.to_owned(), format!("Weight {weight}")];
    if let Some(fan) = fan_label(m) {
        chips.push(fan);
    }
    if m.ultimate_only {
        chips.push("Apex".to_owned());
        if !idle {
            chips.push("Minimum 9".to_owned());
        }
    }
    if !m.materials.is_empty() {
        chips.push("Binds material".to_owned());
    }
    let mut keywords: Vec<String> = kws.iter().map(|s| (*s).to_owned()).collect();
    if m.ultimate_only && !keywords.iter().any(|k| k == "Apex") {
        keywords.push("Apex".to_owned());
    }
    crate::Tooltip {
        title: crate::human_id(&m.id),
        summary: summary.to_owned(),
        chips,
        keywords,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::model::{Modal, Screen};
    use crate::{Catalog, UiAction, UiEffect, UiModel, ids};

    #[test]
    fn cast_text_counts_mixed_shots_per_trigger_and_changes_on_reorder() {
        let mut cat = Catalog::stub();
        let t = Arc::make_mut(&mut cat.tables);
        let fork = t
            .modules
            .iter_mut()
            .find(|m| m.id == "triple_cast")
            .unwrap();
        fork.mods = vec![sim::tables::StatMod::Copies(3)];
        let describe = |names: &[&str]| {
            let rail: Vec<_> = names
                .iter()
                .map(|name| sim::ModuleRef {
                    module: t.modules.iter().position(|m| m.id == *name).unwrap() as u8,
                    material: None,
                })
                .collect();
            super::cast_summary(t, &rail, &sim::rune_targets(t, &rail))
        };
        let (bolt, bomb, split, hit) = ("spark_bolt", "lobbed_bomb", "triple_cast", "on_impact");
        assert_eq!(
            describe(&[split, bolt, bomb]),
            "3 shots · 2x Spark Bolt + Lobbed Bomb"
        );
        assert_eq!(
            describe(&[bolt, split, bomb]),
            "4 shots · Spark Bolt + 3x Lobbed Bomb"
        );
        assert_eq!(
            describe(&[split, bolt, hit, bomb]),
            "Cast 3x Spark Bolt. On impact, each casts Lobbed Bomb"
        );
        assert_eq!(
            describe(&[bolt, hit, split, bomb]),
            "Cast Spark Bolt. On impact, cast 3x Lobbed Bomb"
        );
        assert_eq!(
            describe(&[bolt, hit, split, bolt, bomb]),
            "Cast Spark Bolt. On impact, cast 3 shots · 2x Spark Bolt + Lobbed Bomb"
        );
    }

    #[test]
    fn cast_summary_does_not_repeat_a_material_already_in_the_rune_name() {
        let mut cat = Catalog::stub();
        let t = Arc::make_mut(&mut cat.tables);
        let acid = sim::MatId(
            t.materials
                .iter()
                .position(|m| m.name == "Acid")
                .unwrap()
                .try_into()
                .unwrap(),
        );
        let lava = sim::MatId(
            t.materials
                .iter()
                .position(|m| m.name == "Lava")
                .unwrap()
                .try_into()
                .unwrap(),
        );
        let idx = t
            .modules
            .iter()
            .position(|m| m.id == "lobbed_bomb")
            .unwrap();
        t.modules[idx].id = "acid_geyser".into();
        let tables: &sim::Tables = t;
        let describe = |mat| {
            let rail = vec![sim::ModuleRef {
                module: idx as u8,
                material: Some(mat),
            }];
            super::cast_summary(tables, &rail, &sim::rune_targets(tables, &rail))
        };
        assert_eq!(describe(acid), "Cast Acid Geyser");
        assert_eq!(describe(lava), "Cast Lava Acid Geyser");
    }

    #[test]
    fn rune_labels_and_filter_tabs_are_title_case() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let view = m.view();
        for (key, label) in [
            ("all", "All"),
            ("delivery", "Delivery"),
            ("trigger", "Trigger"),
            ("modifier", "Modifier"),
            ("ultimate", "Apex"),
            ("fork", "Fork"),
        ] {
            assert_eq!(
                view.nodes[&ids::FILTER_CRAFT_CATEGORY.named(key).unwrap()].label,
                label
            );
        }
        assert_eq!(
            view.nodes[&ids::CARD_CRAFT_RUNE.named("spark_bolt").unwrap()].label,
            "Spark Bolt"
        );
        assert_eq!(
            view.nodes[&ids::CARD_CRAFT_RUNE.named("lobbed_bomb").unwrap()].label,
            "Lobbed Bomb"
        );
        assert_eq!(
            view.nodes[&ids::SLOT_CRAFT_RUNE.at(0).unwrap()].label,
            "Spark Bolt"
        );
    }

    #[test]
    fn taps_fit_modifiers_and_connect_shots_but_drag_is_literal() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let card = |name| ids::CARD_CRAFT_RUNE.named(name).unwrap();
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        let bad = ids::ERR_CRAFT_BAD_ORDER.id();
        m.update(UiAction::Click(card("lobbed_bomb")));
        assert!(!m.view().nodes.contains_key(&bad));
        assert!(
            m.view().nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()]
                .label
                .contains("Spark Bolt + Lobbed Bomb")
        );
        m.update(UiAction::Click(card("on_impact")));
        m.update(UiAction::Click(card("bouncy")));
        let view = m.view();
        assert!(!view.nodes.contains_key(&bad));
        for (i, name) in ["Spark Bolt", "On Impact", "Bouncy", "Lobbed Bomb"]
            .iter()
            .enumerate()
        {
            assert_eq!(view.nodes[&slot(i as u16)].label, *name);
        }
        assert!(view.nodes[&slot(2)].selected);
        assert_eq!(
            view.nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()].label,
            "Cast Spark Bolt. On impact, cast Bouncy Lobbed Bomb"
        );
        m.forge_drag(&card("bouncy"), &slot(4));
        assert_eq!(m.view().nodes[&slot(4)].label, "Bouncy");
        assert!(!m.view().nodes.contains_key(&bad));
        assert_eq!(m.view().nodes[&slot(4)].value.as_deref(), Some("Idle"));
        assert_eq!(
            m.view().nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()].label,
            "Cast Spark Bolt. On impact, cast Bouncy Lobbed Bomb. Bouncy is idle. Move it before a shot."
        );
    }

    fn has_ultimate_chip(node: &crate::UiNode) -> bool {
        node.tooltip
            .as_ref()
            .unwrap()
            .chips
            .iter()
            .any(|chip| chip == "Ultimate")
    }

    #[test]
    fn every_slot_earns_ultimate_from_active_runes_only() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let apex = ids::CARD_CRAFT_RUNE.named("apex_nova").unwrap();
        let filter = ids::FILTER_CRAFT_CATEGORY.named("ultimate").unwrap();
        let weight = ids::METER_CRAFT_SPELL_BUDGET.id();
        let stats = ids::READOUT_CRAFT_SPELL_STATS.id();
        let first = ids::SLOT_CRAFT_RUNE.at(0).unwrap();
        let last = ids::SLOT_CRAFT_RUNE.at(4).unwrap();
        m.update(UiAction::Click(filter.clone()));
        let view = m.view();
        assert_eq!(view.nodes[&filter].label, "Apex");
        assert!(
            !view
                .nodes
                .contains_key(&ids::CARD_CRAFT_RUNE.named("bouncy").unwrap())
        );
        for i in 0..7 {
            let tab = ids::TAB_CRAFT_SPELL.at(i).unwrap();
            m.update(UiAction::Click(tab.clone()));
            let view = m.view();
            assert_eq!(view.nodes[&tab].label, format!("Spell {}", i + 1));
            assert!(view.nodes[&apex].enabled);
            assert!(!has_ultimate_chip(&view.nodes[&tab]));
            let before = &view.nodes[&weight].value;
            let (spell, _) = m.forge_preview().0.slot(i as u8).unwrap();
            let idle = ids::SLOT_CRAFT_RUNE.at(spell.0.len() as u16).unwrap();
            m.update(UiAction::Drag {
                from: apex.clone(),
                to: last.clone(),
            });
            let view = m.view();
            assert_eq!(&view.nodes[&weight].value, before);
            assert!(!has_ultimate_chip(&view.nodes[&tab]));
            assert_eq!(view.nodes[&idle].value.as_deref(), Some("Idle"));
            assert!(
                view.nodes[&idle]
                    .tooltip
                    .as_ref()
                    .unwrap()
                    .chips
                    .iter()
                    .any(|chip| chip == "Weight 0")
            );
            m.update(UiAction::Drag {
                from: idle,
                to: first.clone(),
            });
            let view = m.view();
            assert_eq!(view.nodes[&weight].value.as_deref(), Some("9"));
            assert_eq!(view.nodes[&stats].value.as_deref(), Some("Wait 3 turns"));
            assert!(has_ultimate_chip(&view.nodes[&tab]));
        }
        assert!(m.view().nodes[&ids::BTN_CRAFT_EXPORT.id()].enabled);
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());
        let book = &m.custom_books()[0];
        for i in 0..7 {
            assert_eq!(
                sim::spell_weight(&m.cat.tables, &book.slot(i).unwrap().0.0),
                9
            );
        }
    }

    #[test]
    fn ordinary_runes_can_earn_and_lose_ultimate_in_spell_one() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let tab = ids::TAB_CRAFT_SPELL.at(0).unwrap();
        let weight = ids::METER_CRAFT_SPELL_BUDGET.id();
        for (rune, expected, gold) in [
            ("triple_cast", "5", false),
            ("heavy_payload", "8", false),
            ("bouncy", "9", true),
        ] {
            m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(rune).unwrap()));
            let view = m.view();
            assert_eq!(view.nodes[&weight].value.as_deref(), Some(expected));
            assert_eq!(has_ultimate_chip(&view.nodes[&tab]), gold);
        }
        m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(2).unwrap()));
        let view = m.view();
        assert_eq!(view.nodes[&weight].value.as_deref(), Some("8"));
        assert!(!has_ultimate_chip(&view.nodes[&tab]));
    }

    #[test]
    fn painted_codes_keep_visible_inks_stage_reversibly_and_restore_from_storage() {
        use crate::shell::{HeadlessShell, Storage};
        let mut source = HeadlessShell::stub();
        let mut looks = content::ItemLooks::default_templates();
        looks.custom[1] = [0x46, 0xfb, 0xce];
        looks.custom[4] = [0xf3, 0x47, 0x70];
        looks.items[6] = content::ItemLook::from_pixels(
            content::ItemKind::Mask,
            vec![content::CUSTOM_SLOT_START + 1; 256],
        )
        .unwrap();
        source.act(UiAction::Loaded {
            key: "looks.0".into(),
            bytes: Some(looks.to_blob().unwrap()),
        });
        source.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        source.act(UiAction::Click(ids::BTN_CRAFT_EXPORT.id()));
        let snap = source.snapshot();
        let code = snap.nodes[&ids::READOUT_SHARE_CODE.id()]
            .value
            .as_deref()
            .unwrap();
        assert!(code.starts_with("arb3."));
        assert!(
            snap.nodes[&ids::READOUT_SHARE_CODE.id()]
                .label
                .contains("artwork")
        );
        let decoded =
            content::decode_spellbook_doc_code(code, &source.model.catalog().tables).unwrap();
        let painted = decoded.effective_looks();
        assert_eq!(painted.custom[1], looks.custom[1]);
        assert_eq!(painted.custom[4], [0; 3]);
        assert_eq!(source.model.custom_item_looks()[0], looks);

        let mut sh = HeadlessShell::stub();
        let previous = sh.model.custom_books()[1].clone();
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        sh.act(UiAction::Click(ids::TAB_CRAFT_CUSTOM.at(1).unwrap()));
        sh.model.forge_import(code).unwrap();
        assert_eq!(sh.model.visible_item_art(), Some(&painted));
        assert!(sh.storage.load("looks.1").is_none());
        let plain =
            content::encode_spellbook_doc_code(&content::SpellbookDoc::unpainted(previous.clone()))
                .unwrap();
        sh.model.forge_import(&plain).unwrap();
        assert!(sh.model.forge.staged_looks[1].is_none());
        sh.model.forge_discard();
        assert_eq!(sh.model.custom_books()[1], previous);
        assert!(sh.model.custom_item_looks()[1].is_default());
        sh.model.open_forge(Screen::Title);
        sh.model.forge_import(code).unwrap();
        sh.act(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        let stored = sh.storage.load("looks.1").unwrap();
        assert_eq!(content::decode_looks_blob(&stored).unwrap(), painted);
        assert_eq!(sh.model.custom_books()[1], decoded.book);
        let mut reloaded = HeadlessShell::stub();
        reloaded.storage = sh.storage.clone();
        reloaded.boot();
        assert_eq!(reloaded.model.custom_books()[1], decoded.book);
        assert_eq!(reloaded.model.custom_item_looks()[1], painted);
    }

    #[test]
    fn copying_a_painted_preset_keeps_its_art_and_undo_restores_the_previous_draft() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
        m.open_forge(Screen::Title);
        let mut original = content::ItemLooks::default_templates();
        original.items[0] = content::ItemLook::template(content::ItemKind::Lantern);
        m.item_looks[0] = original.clone();
        m.update(UiAction::Click(ids::TAB_CRAFT_PRESET.at(1).unwrap()));
        m.update(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        assert!(
            m.view().nodes[&ids::MODAL_ANVIL.id()]
                .label
                .contains("Export")
        );
        m.update(UiAction::Select {
            id: ids::SELECT_ANVIL_TEMPLATE.id(),
            option: "Mask".into(),
        });
        m.update(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        let painted = m.visible_item_art().unwrap().clone();
        assert_eq!(painted.items[0].item_kind(), Some(content::ItemKind::Mask));
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.visible_item_art(), Some(&painted));
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        m.update(UiAction::Click(ids::TAB_CRAFT_CUSTOM.at(0).unwrap()));
        assert_eq!(m.visible_item_art(), Some(&original));
    }

    #[test]
    fn unknown_share_template_reports_ignored_art_but_imports_valid_spells() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 11);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let mut book = m.active_book();
        book.name = "Thunderhead".into();
        let mut art = content::ItemLooks::default_templates();
        art.items[0].kind = 253;
        let raw = content::profile::encode_stored_book(&content::SpellbookDoc::with_looks(
            book.clone(),
            art,
        ))
        .unwrap();
        let code = crate::docs::share_code("arb3", &raw);
        m.forge_import(&code).unwrap();
        assert_eq!(m.active_book(), book);
        assert!(m.visible_item_art().is_none());
        assert!(m.view().nodes.contains_key(&ids::TOAST_PROFILE_NOTICE.id()));
        for bad in ["arb3.03ff", "arb3.020000", "arb2.0300", &"0".repeat(20_000)] {
            assert!(m.forge_import(bad).is_err());
            assert_eq!(m.active_book(), book);
        }
    }

    #[test]
    fn save_and_duel_never_launches_over_an_invalid_draft_or_over_trial() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let duel = ids::BTN_CRAFT_DUEL.id();
        let save_back = ids::BTN_CRAFT_SAVE_BACK.id();
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert!(!m.view().nodes[&duel].enabled);
        assert!(!m.view().nodes[&save_back].enabled);
        assert!(
            m.view().nodes[&save_back]
                .tooltip
                .as_ref()
                .is_some_and(|tip| tip.summary.contains("Finish"))
        );
        assert!(m.update(UiAction::Click(save_back.clone())).is_empty());
        assert_eq!(m.screen(), Screen::Spellcraft);
        assert!(m.update(UiAction::Click(duel.clone())).is_empty());
        m.update(UiAction::Click(ids::TAB_CRAFT_PRESET.at(1).unwrap()));
        let out = m.update(UiAction::Click(duel.clone()));
        assert!(!out.iter().any(|e| matches!(e, UiEffect::CreateRoom { .. })));
        assert!(m.room().is_none());
        assert_eq!(m.modals(), &[Modal::ConfirmDiscard]);
        m.update(UiAction::Click(ids::BTN_DISCARD_CONFIRM.id()));
        m.open_forge(Screen::Match { sandbox: true });
        assert!(!m.view().nodes.contains_key(&duel));
    }

    #[test]
    fn blank_name_gets_a_portable_default_only_on_save() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(ids::TAB_CRAFT_CUSTOM.at(1).unwrap()));
        m.forge_rename(" \r\n".to_owned());
        assert_eq!(m.active_book().name, " ");
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        assert_eq!(m.custom_books()[1].name, "Codex 2");
    }

    #[test]
    fn undo_clear_on_preset_restores_previous_custom_edits() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(
            ids::CARD_CRAFT_RUNE.named("bouncy").unwrap(),
        ));
        let edited = m.active_book();
        let preset = ids::TAB_CRAFT_PRESET.at(1).unwrap();
        m.update(UiAction::Click(preset.clone()));
        let clear = ids::BTN_CRAFT_CLEAR_SPELL.id();
        m.update(UiAction::Click(clear.clone()));
        assert!(m.active_book().spells[0].0.is_empty());
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(6).unwrap()));
        assert_eq!(m.view().nodes[&clear].label, "Clear spell");
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(0).unwrap()));
        assert_eq!(m.view().nodes[&clear].label, "Undo clear");
        m.update(UiAction::Click(clear));
        assert!(m.view().nodes[&preset].selected);
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        assert_eq!(m.custom_books()[0], edited);
    }

    #[test]
    fn zero_ultimate_only_runes_handled_gracefully() {
        let mut cat = Catalog::stub();
        let mut tables = (*cat.tables).clone();
        tables.modules.retain(|m| !m.ultimate_only);
        cat.tables = Arc::new(tables);
        let mut m = UiModel::new(Arc::new(cat), 9);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(
            ids::FILTER_CRAFT_CATEGORY.named("ultimate").unwrap(),
        ));
        let s = m.view();
        assert!(s.nodes[&ids::FILTER_CRAFT_CATEGORY.named("ultimate").unwrap()].selected);
        assert!(
            !s.nodes
                .keys()
                .any(|k| k.as_str().starts_with("card.craft.rune.")),
            "no rune cards should appear when 0 ultimate_only runes exist"
        );
    }

    #[test]
    fn old_bsb1_code_shows_dedicated_error() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 3);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(ids::BTN_CRAFT_IMPORT.id()));
        m.update(UiAction::Type {
            id: ids::INPUT_IMPORT_CODE.id(),
            text: "bsb1.deadbeef".into(),
        });
        m.update(UiAction::Click(ids::BTN_IMPORT_CONFIRM.id()));
        let s = m.view();
        assert!(s.nodes.contains_key(&ids::ERR_IMPORT_OLD_SPELLBOOK.id()));
        assert!(
            !s.nodes
                .contains_key(&ids::ERR_IMPORT_INVALID_SPELLBOOK.id())
        );
    }

    #[test]
    fn disabled_save_and_duel_explain_first_blocking_error_across_tabs() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        // Clear Spell 1 so the spellbook cannot be saved, exported, or duelled.
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        // Switch to a valid Spell 2 tab: buttons remain disabled AND still explain why!
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(1).unwrap()));
        let s = m.view();
        for id in [
            ids::BTN_CRAFT_SAVE_BACK.id(),
            ids::BTN_CRAFT_DUEL.id(),
            ids::BTN_CRAFT_EXPORT.id(),
        ] {
            let node = &s.nodes[&id];
            assert!(
                !node.enabled,
                "{id} must be disabled while Spell 1 is empty"
            );
            let tip = node
                .tooltip
                .as_ref()
                .unwrap_or_else(|| panic!("missing disabled tooltip on {id}"));
            assert!(
                tip.summary.contains("Spell 1 needs a shot"),
                "expected blocking error reason in {id} tooltip, got: {:?}",
                tip.summary
            );
        }
        let err = &s.nodes[&ids::ERR_CRAFT_MISSING_DELIVERY.id()];
        assert!(
            err.label.contains("Spell 1 needs a shot"),
            "expected inline error for Spell 1 while viewing Spell 2, got: {:?}",
            err.label
        );
    }
}
