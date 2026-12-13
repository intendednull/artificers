//! `screen.spellforge` (UA §3.5): presets, custom slots, the cast-chain rail, the module
//! library, budget meters, the live testbox and share codes. Validation is `validate_spellbook`.

use sim::tables::ModuleKind;
use sim::{ModuleRef, SPELL_MAX_MODULES, SPELL_MAX_PTS, Spellbook, SpellbookError};

use super::{DocKind, Modal, NodeExt, Screen, UiModel, View, slug};
use crate::docs;
use crate::ids::{self, QaId};
use crate::{CanvasOp, Role, TestboxOp, UiEffect, UiNode};

/// Testbox size in pixels (UA §3.5).
pub const TESTBOX_W: i32 = 160;
pub const TESTBOX_H: i32 = 120;
const BOOK_NAME_MAX: usize = 20;
const FILTERS: &[&str] = &["all", "delivery", "trigger", "modifier"];

/// Which book the forge shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BookSel {
    Preset(u8),
    Custom(u8),
}

/// Spellforge state. Edits go to working copies of the custom slots; save commits them.
#[derive(Clone, Debug)]
pub struct ForgeState {
    pub sel: BookSel,
    pub wand: u8,
    util_open: bool,
    filter: u8,
    slot: Option<u8>,
    pub(super) testbox_readout: Option<String>,
    work: Option<[Spellbook; 3]>,
    dirty: [bool; 3],
    last_custom: u8,
}

impl Default for ForgeState {
    fn default() -> Self {
        ForgeState {
            sel: BookSel::Custom(0),
            wand: 0,
            util_open: false,
            filter: 0,
            slot: None,
            testbox_readout: None,
            work: None,
            dirty: [false; 3],
            last_custom: 0,
        }
    }
}

/// Derived per-spell numbers for the readout (`sim::spell_cooldown` turns `pts` into cooldown).
fn spell_numbers(m: &UiModel, book: &Spellbook, slot: u8) -> (u16, u8) {
    let mods = book.slot(slot).map_or(&[][..], |(x, _)| &x.0[..]);
    let mut pts = 0u16;
    let mut triggers = 0u8;
    for r in mods {
        if let Some(p) = m.cat.tables.modules.get(usize::from(r.module)) {
            pts = pts.saturating_add(u16::from(p.pts));
            if matches!(p.kind, ModuleKind::Trigger(_)) {
                triggers += 1;
            }
        }
    }
    (pts, triggers)
}

/// The `err.forge.*` id and message for one validation error, and the slot it belongs to
/// (`None` = whole book).
fn err_for(e: &SpellbookError) -> (Option<u8>, ids::FixedId, String) {
    use SpellbookError as E;
    match *e {
        E::SpellOverBudget { slot, pts } => {
            let cap = if usize::from(slot) >= sim::STANDARD_SLOTS {
                sim::ULTIMATE_MAX_PTS
            } else {
                SPELL_MAX_PTS
            };
            (
                Some(slot),
                ids::ERR_FORGE_WAND_OVER_BUDGET,
                format!("Wand {} is {pts} / {cap} points", slot + 1),
            )
        }
        E::BookOverBudget { pts } => (
            None,
            ids::ERR_FORGE_BOOK_OVER_BUDGET,
            format!("Spellbook is {pts} / {} points", sim::BOOK_MAX_PTS),
        ),
        E::MissingDelivery { slot } => (
            Some(slot),
            ids::ERR_FORGE_MISSING_DELIVERY,
            format!(
                "Wand {} needs a delivery module (Bolt, Lob, Flask …)",
                slot + 1
            ),
        ),
        E::ModuleCount { slot, count } => (
            Some(slot),
            ids::ERR_FORGE_MISSING_DELIVERY,
            format!(
                "Wand {} has {count} modules; it needs 1–5 with a delivery",
                slot + 1
            ),
        ),
        E::Grammar { slot, pos } => (
            Some(slot),
            ids::ERR_FORGE_BAD_ORDER,
            format!(
                "Wand {} slot {}: modifiers go before the delivery; only a trigger may follow it",
                slot + 1,
                pos + 1
            ),
        ),
        E::UnknownModule { slot, pos } | E::BadMaterial { slot, pos } => (
            Some(slot),
            ids::ERR_FORGE_BAD_ORDER,
            format!(
                "Wand {} slot {}: unknown module or material",
                slot + 1,
                pos + 1
            ),
        ),
        E::UltimateOnlyInStandardSlot { slot, pos } => (
            Some(slot),
            ids::ERR_FORGE_BAD_ORDER,
            format!(
                "Wand {} slot {}: Ultimate-only rune cannot be placed in a standard slot",
                slot + 1,
                pos + 1
            ),
        ),
        E::UnknownUtility => (
            None,
            ids::ERR_FORGE_BAD_ORDER,
            "Unknown swift utility".to_owned(),
        ),
        E::NoZeroCdSpell => (
            None,
            ids::ERR_FORGE_NO_ZERO_CD,
            "At least one wand must be 4 points or fewer (0-turn cooldown)".to_owned(),
        ),
    }
}

impl UiModel {
    pub(super) fn open_forge(&mut self, back: Screen) -> Vec<UiEffect> {
        self.screen = Screen::Spellforge;
        self.return_to = back;
        self.forge.work = Some(self.books.clone());
        self.forge.dirty = [false; 3];
        self.forge.slot = None;
        self.forge.util_open = false;
        self.forge.testbox_readout = None;
        Vec::new()
    }

    fn active_book(&self) -> Spellbook {
        match self.forge.sel {
            BookSel::Preset(i) => self
                .cat
                .presets
                .get(usize::from(i))
                .cloned()
                .unwrap_or_else(|| self.cat.tables.default_spellbook.clone()),
            BookSel::Custom(i) => self
                .forge
                .work
                .as_ref()
                .unwrap_or(&self.books)
                .get(usize::from(i))
                .cloned()
                .unwrap_or_else(|| self.cat.tables.default_spellbook.clone()),
        }
    }

    /// The book to edit, auto-cloning a preset into the last custom slot (UA §3.5).
    fn edit_book(&mut self) -> &mut Spellbook {
        if let BookSel::Preset(_) = self.forge.sel {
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
        (id.as_str() == "select.forge.mat_param").then(|| {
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
        let r = *book.slot(self.forge.wand)?.0.0.get(usize::from(s))?;
        Some((self.cat.tables.modules.get(usize::from(r.module))?, r))
    }

    pub(super) fn forge_rename(&mut self, text: String) {
        if let BookSel::Custom(_) = self.forge.sel {
            self.edit_book().name = text.chars().take(BOOK_NAME_MAX).collect();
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
        let (w, s) = (self.forge.wand, self.forge.slot.map(usize::from));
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
            "Digit1" | "Digit2" | "Digit3" | "Digit4" => {
                let i = u16::from(key.as_bytes()[5] - b'1');
                ids::TAB_FORGE_WAND.at(i)
            }
            "KeyQ" => Some(ids::TAB_FORGE_UTILITY.id()),
            "KeyR" => Some(ids::BTN_FORGE_TESTBOX_RESET.id()),
            _ => None,
        }
    }

    fn add_module(&mut self, module: u8, at: Option<usize>) {
        let material = self
            .cat
            .tables
            .modules
            .get(usize::from(module))
            .and_then(|m| m.materials.first().copied());
        let w = self.forge.wand;
        let Some((spell, _)) = self.edit_book().slot_mut(w) else {
            return;
        };
        let wand = &mut spell.0;
        let r = ModuleRef { module, material };
        let idx = match at {
            Some(i) if i < wand.len() && wand.len() >= SPELL_MAX_MODULES => {
                wand[i] = r;
                i
            }
            Some(i) if i <= wand.len() => {
                wand.insert(i, r);
                i
            }
            _ if wand.len() < SPELL_MAX_MODULES => {
                wand.push(r);
                wand.len() - 1
            }
            _ => return,
        };
        self.forge.slot = u8::try_from(idx).ok();
    }

    pub(super) fn forge_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        let idx = |p: &str| s.strip_prefix(p).and_then(|i| i.parse::<u8>().ok());
        if let Some(i) = idx("tab.forge.preset.") {
            self.forge.sel = BookSel::Preset(i);
            self.forge.slot = None;
        } else if let Some(i) = idx("tab.forge.custom.") {
            self.forge.sel = BookSel::Custom(i);
            self.forge.last_custom = i;
            self.forge.slot = None;
        } else if let Some(i) = idx("tab.forge.wand.") {
            self.forge.wand = i;
            self.forge.slot = None;
        } else if let Some(i) = s
            .strip_prefix("filter.forge.category.")
            .and_then(|n| FILTERS.iter().position(|f| *f == n))
        {
            let i = i as u8;
            self.forge.filter = i;
        } else if let Some(i) = idx("slot.forge.module.") {
            if self.forge.slot == Some(i) {
                let w = self.forge.wand;
                if let Some((spell, _)) = self.edit_book().slot_mut(w)
                    && usize::from(i) < spell.0.len()
                {
                    spell.0.remove(usize::from(i));
                }
                self.forge.slot = None;
            } else {
                self.forge.slot = Some(i);
            }
        } else if let Some(name) = s.strip_prefix("card.forge.module.") {
            if let Some(m) = self.module_by_slug(name) {
                self.add_module(m, None);
            }
        } else if let Some(name) = s.strip_prefix("btn.forge.util.") {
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
                "tab.forge.utility" => self.forge.util_open = !self.forge.util_open,
                "btn.forge.testbox_reset" => {
                    self.forge.testbox_readout = None;
                    return vec![UiEffect::Testbox(TestboxOp::Reset)];
                }
                "btn.forge.export" => {
                    let code = docs::book_code(&self.active_book());
                    self.open_share(code);
                }
                "btn.forge.import" => self.open_import(DocKind::Spellbook),
                "btn.forge.save_back" => return self.forge_save_back(),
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
            .strip_prefix("slot.forge.module.")
            .and_then(|i| i.parse::<usize>().ok())
        else {
            return Vec::new();
        };
        if let Some(name) = from.as_str().strip_prefix("card.forge.module.") {
            if let Some(m) = self.module_by_slug(name) {
                self.add_module(m, Some(dst));
            }
        } else if let Some(src) = from
            .as_str()
            .strip_prefix("slot.forge.module.")
            .and_then(|i| i.parse::<usize>().ok())
        {
            let w = self.forge.wand;
            if let Some((spell, _)) = self.edit_book().slot_mut(w) {
                let wand = &mut spell.0;
                if src < wand.len() && src != dst {
                    let r = wand.remove(src);
                    let dst = dst.min(wand.len());
                    wand.insert(dst, r);
                    self.forge.slot = u8::try_from(dst).ok();
                }
            }
        }
        Vec::new()
    }

    pub(super) fn forge_import(&mut self, text: &str) -> bool {
        match docs::parse_book_code(text) {
            Some(b) if sim::validate_spellbook(&self.cat.tables, &b).is_ok() => {
                *self.edit_book() = b;
                self.forge.slot = None;
                true
            }
            _ => false,
        }
    }

    pub(super) fn forge_discard(&mut self) {
        self.forge.work = None;
        self.forge.dirty = [false; 3];
    }

    fn forge_save_back(&mut self) -> Vec<UiEffect> {
        let work = self
            .forge
            .work
            .clone()
            .unwrap_or_else(|| self.books.clone());
        // Any edited custom slot that is invalid blocks the save.
        for (i, book) in work.iter().enumerate() {
            if !self.forge.dirty[i] {
                continue;
            }
            if let Err(errs) = sim::validate_spellbook(&self.cat.tables, book) {
                self.forge.sel = BookSel::Custom(i as u8);
                let first = errs.iter().map(err_for).next();
                if let Some((w, id, _)) = first {
                    if let Some(w) = w {
                        self.forge.wand = w;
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
            }
        }
        self.books = work;
        let chosen = self.active_book();
        self.forge_discard();
        if self.return_to == Screen::LobbyRoom
            && let Some(seat) = self.room.as_ref().and_then(|r| r.seat)
        {
            out.push(UiEffect::Lobby(proto::LobbyOp::SetSpellbook {
                seat,
                spellbook: chosen,
            }));
        }
        out.extend(self.leave_editor());
        out
    }

    pub(super) fn testbox_op(&mut self, op: CanvasOp) -> Vec<UiEffect> {
        let (x, y) = match op {
            CanvasOp::ClickAt { x, y } | CanvasOp::Paint { x, y } => (x, y),
            CanvasOp::DragPath(p) => match p.last() {
                Some(&xy) => xy,
                None => return Vec::new(),
            },
        };
        if !(0..TESTBOX_W).contains(&x) || !(0..TESTBOX_H).contains(&y) {
            return Vec::new();
        }
        self.forge.testbox_readout = Some(format!("fired wand {} at {x},{y}", self.forge.wand + 1));
        vec![UiEffect::Testbox(TestboxOp::Fire {
            spellbook: Box::new(self.active_book()),
            slot: self.forge.wand,
            x,
            y,
        })]
    }

    /// `err.forge.*` nodes for the active book and spell.
    pub(super) fn forge_errors(&self, v: &mut View) {
        let book = self.active_book();
        if let Err(errs) = sim::validate_spellbook(&self.cat.tables, &book) {
            for e in &errs {
                let (w, id, msg) = err_for(e);
                if (w.is_none() || w == Some(self.forge.wand)) && !v.nodes.contains_key(&id.id()) {
                    v.error(id, &msg);
                }
            }
        }
    }

    pub(super) fn view_forge(&self, v: &mut View) {
        let f = &self.forge;
        let book = self.active_book();
        let errs = sim::validate_spellbook(&self.cat.tables, &book)
            .err()
            .unwrap_or_default();
        let spell_bad = |w: u8| errs.iter().any(|e| err_for(e).0 == Some(w));
        for i in 0..self.cat.presets.len().min(6) {
            v.fam(
                ids::TAB_FORGE_PRESET,
                i,
                UiNode::new(Role::Tab, self.cat.presets[i].name.clone())
                    .sel(f.sel == BookSel::Preset(i as u8)),
            );
        }
        let customs = f.work.as_ref().unwrap_or(&self.books);
        for (i, b) in customs.iter().enumerate() {
            v.fam(
                ids::TAB_FORGE_CUSTOM,
                i,
                UiNode::new(Role::Tab, b.name.clone()).sel(f.sel == BookSel::Custom(i as u8)),
            );
        }
        let is_custom = matches!(f.sel, BookSel::Custom(_));
        v.put(
            ids::INPUT_FORGE_BOOK_NAME,
            UiNode::new(Role::TextInput, "Spellbook Name")
                .on(is_custom)
                .val(book.name.clone()),
        );
        for w in 0..4u8 {
            v.fam(
                ids::TAB_FORGE_WAND,
                usize::from(w),
                UiNode::new(Role::Tab, format!("Wand {}", w + 1))
                    .sel(f.wand == w)
                    .err(spell_bad(w).then(|| "invalid".to_owned())),
            );
        }
        let util_name = self
            .cat
            .tables
            .utilities
            .get(usize::from(book.swift.0))
            .map_or("—".to_owned(), |u| u.id.clone());
        v.put(
            ids::TAB_FORGE_UTILITY,
            UiNode::new(Role::Tab, "Swift Utility")
                .sel(f.util_open)
                .val(util_name),
        );
        if f.util_open {
            for (i, u) in self.cat.tables.utilities.iter().enumerate() {
                v.named(
                    ids::BTN_FORGE_UTIL,
                    &slug(&u.id),
                    UiNode::new(Role::Button, u.id.clone())
                        .sel(usize::from(book.swift.0) == i)
                        .val(format!("{} turn cooldown", u.cooldown_turns)),
                );
            }
        }
        let wand = book
            .slot(f.wand.min((sim::SLOTS - 1) as u8))
            .map_or(&[][..], |(s, _)| &s.0[..]);
        for s in 0..SPELL_MAX_MODULES {
            let r = wand.get(s);
            let label = r
                .and_then(|r| self.cat.tables.modules.get(usize::from(r.module)))
                .map_or("(empty)".to_owned(), |m| m.id.clone());
            let mat = r
                .and_then(|r| r.material)
                .and_then(|m| self.cat.tables.mat(m))
                .map(|p| p.name.clone());
            let bad_here = errs.iter().any(|e| {
                matches!(*e, SpellbookError::Grammar { slot, pos }
                    | SpellbookError::BadMaterial { slot, pos }
                    | SpellbookError::UnknownModule { slot, pos }
                    | SpellbookError::UltimateOnlyInStandardSlot { slot, pos }
                    if slot == f.wand && usize::from(pos) == s)
            });
            let mut n = UiNode::new(Role::Slot, label)
                .on(r.is_some())
                .sel(f.slot == Some(s as u8))
                .err(bad_here.then(|| "invalid placement".to_owned()));
            if let Some(mat) = mat {
                n = n.val(mat);
            }
            v.fam(ids::SLOT_FORGE_MODULE, s, n);
        }
        for (i, name) in FILTERS.iter().enumerate() {
            v.named(
                ids::FILTER_FORGE_CATEGORY,
                name,
                UiNode::new(Role::Tab, *name).sel(usize::from(f.filter) == i),
            );
        }
        let (wpts, _) = spell_numbers(self, &book, f.wand);
        let full = wand.len() >= SPELL_MAX_MODULES;
        for m in &self.cat.tables.modules {
            let cat_ok = matches!(
                (f.filter, m.kind),
                (0, _)
                    | (1, ModuleKind::Delivery(_))
                    | (2, ModuleKind::Trigger(_))
                    | (3, ModuleKind::Modifier)
            );
            if !cat_ok {
                continue;
            }
            let over = wpts + u16::from(m.pts) > SPELL_MAX_PTS;
            v.named(
                ids::CARD_FORGE_MODULE,
                &slug(&m.id),
                UiNode::new(Role::Card, m.id.clone()).on(!full).val(format!(
                    "{} pts{}",
                    m.pts,
                    if over { " (over budget)" } else { "" }
                )),
            );
        }
        if let Some((m, r)) = self.selected_module()
            && !m.materials.is_empty()
        {
            let cur = r
                .material
                .and_then(|x| self.cat.tables.mat(x))
                .map_or(String::new(), |p| p.name.clone());
            v.put(
                ids::SELECT_FORGE_MAT_PARAM,
                UiNode::new(Role::Select, "Bound Material").val(cur),
            );
        }
        let book_pts: u16 = (0..sim::STANDARD_SLOTS as u8)
            .map(|w| spell_numbers(self, &book, w).0)
            .sum();
        let (pts, triggers) = spell_numbers(self, &book, f.wand);
        let ultimate = usize::from(f.wand) >= sim::STANDARD_SLOTS;
        v.put(
            ids::METER_FORGE_WAND_BUDGET,
            UiNode::new(Role::Meter, "Wand Complexity")
                .val(format!("{pts} / {SPELL_MAX_PTS}"))
                .err((pts > SPELL_MAX_PTS).then(|| "over budget".to_owned())),
        );
        v.put(
            ids::METER_FORGE_BOOK_BUDGET,
            UiNode::new(Role::Meter, "Spellbook Complexity")
                .val(format!("{book_pts} / {}", sim::BOOK_MAX_PTS))
                .err((book_pts > sim::BOOK_MAX_PTS).then(|| "over budget".to_owned())),
        );
        v.put(
            ids::READOUT_FORGE_WAND_STATS,
            UiNode::new(Role::Readout, "Wand Stats").val(format!(
                "cooldown {} · trigger depth {triggers}",
                sim::spell_cooldown(pts, ultimate)
            )),
        );
        self.forge_errors(v);
        let mut tb = UiNode::new(Role::Canvas, "Testbox 160×120").on(!spell_bad(f.wand));
        if let Some(r) = &f.testbox_readout {
            tb = tb.val(r.clone());
        }
        v.put(ids::CANVAS_FORGE_TESTBOX, tb);
        v.put(
            ids::BTN_FORGE_TESTBOX_RESET,
            UiNode::new(Role::Button, "Reset Testbox"),
        );
        v.put(
            ids::BTN_FORGE_EXPORT,
            UiNode::new(Role::Button, "Export").on(errs.is_empty()),
        );
        v.put(ids::BTN_FORGE_IMPORT, UiNode::new(Role::Button, "Import"));
        v.put(
            ids::BTN_FORGE_SAVE_BACK,
            UiNode::new(
                Role::Button,
                if self.return_to == Screen::LobbyRoom {
                    "Save & Back to Lobby"
                } else {
                    "Save & Back"
                },
            ),
        );
    }
}
