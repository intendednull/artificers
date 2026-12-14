//! `screen.spellcraft` (UA §3.5, `artificer-spec.md` §7, `items-spec.md` §1 & §3):
//! presets, custom slots, 5+2 spell tabs (5 standard + 2 Legendary/Ultimate), the cast-chain rail,
//! the rune library, budget meters, `★ Make Legendary` swap & `Strip Apex Runes` helper, the live
//! testbox, and `rbb2.` share codes. Validation is `sim::validate_spellbook`.

use sim::tables::ModuleKind;
use sim::{
    ModuleRef, SLOTS, SPELL_MAX_MODULES, SPELL_MAX_PTS, STANDARD_SLOTS, Spellbook, SpellbookError,
    ULTIMATE_MAX_PTS,
};

use super::{DocKind, Modal, NodeExt, Screen, UiModel, View, slug};
use crate::docs::{self, BookCodeError};
use crate::ids::{self, QaId};
use crate::{CanvasOp, Role, TestboxOp, UiEffect, UiNode};

/// Testbox size in pixels (UA §3.5).
pub const TESTBOX_W: i32 = 160;
pub const TESTBOX_H: i32 = 120;
const BOOK_NAME_MAX: usize = 20;
const FILTERS: &[&str] = &["all", "delivery", "trigger", "modifier", "ultimate"];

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
    /// Active spell tab index (`0..=4` standard, `5..=6` Ultimate/Legendary).
    pub spell: u8,
    /// Most recently viewed standard slot (`0..=4`), used as the destination when demoting an
    /// Ultimate slot via `Move to Standard`.
    last_standard: u8,
    /// True after clicking `★ Make Legendary` on a standard slot, waiting for the player to click
    /// `★ Ult 1` (`tab.craft.spell.5`) or `★ Ult 2` (`tab.craft.spell.6`) to swap.
    swap_legendary: bool,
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
            spell: 0,
            last_standard: 0,
            swap_legendary: false,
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

fn is_ultimate_slot(slot: u8) -> bool {
    usize::from(slot) >= STANDARD_SLOTS
}

fn spell_tab_label(slot: u8) -> String {
    if is_ultimate_slot(slot) {
        format!("★ Ult {}", usize::from(slot) - STANDARD_SLOTS + 1)
    } else {
        format!("Spell {}", slot + 1)
    }
}

/// Plain-ASCII spell label (no `★` glyph, which renders as tofu in PixelifySans error copy).
fn spell_error_label(slot: u8) -> String {
    if is_ultimate_slot(slot) {
        format!("Ultimate {}", usize::from(slot) - STANDARD_SLOTS + 1)
    } else {
        format!("Spell {}", slot + 1)
    }
}

/// Derived per-spell numbers for the readout (`sim::spell_cooldown` turns `pts` into cooldown).
fn spell_numbers(m: &UiModel, book: &Spellbook, slot: u8) -> (u16, u8) {
    let mods = book.slot(slot).map_or(&[][..], |(x, _)| &x.0[..]);
    let mut pts = 0u16;
    let mut triggers = 0u8;
    let targets = sim::rune_targets(&m.cat.tables, mods);
    for (r, target) in mods.iter().zip(targets) {
        if let Some(p) = m.cat.tables.modules.get(usize::from(r.module)) {
            pts = pts.saturating_add(u16::from(p.pts));
            if target.is_some() && matches!(p.kind, ModuleKind::Trigger(_)) {
                triggers += 1;
            }
        }
    }
    (pts, triggers)
}

/// Use the same target decisions as the runtime. An unpaired rune offers a next step
/// while the rest of the spell remains playable.
fn cast_summary(t: &sim::Tables, rail: &[ModuleRef], targets: &[Option<u8>]) -> String {
    let mut parts = Vec::new();
    let mut prefix = String::from("Cast ");
    for (i, r) in rail.iter().enumerate() {
        let Some(m) = t.modules.get(usize::from(r.module)) else {
            continue;
        };
        let name = crate::human_id(&m.id);
        if targets.get(i).is_none_or(Option::is_none) {
            return match m.kind {
                ModuleKind::Trigger(_) => format!("{name} is idle. Put it between two shots."),
                _ => format!("{name} is idle. Move it before a shot."),
            };
        }
        match m.kind {
            ModuleKind::Trigger(kind) => {
                use sim::tables::TriggerKind;
                prefix = match kind {
                    TriggerKind::Timer { ticks: 30 } => ". After 0.5s, cast ".into(),
                    TriggerKind::Timer { ticks: 90 } => ". After 1.5s, cast ".into(),
                    TriggerKind::Apex => ". At the peak, cast ".into(),
                    TriggerKind::OnImpact => ". On impact, cast ".into(),
                    TriggerKind::OnBounce => ". On bounce, cast ".into(),
                    TriggerKind::Timer { ticks } => format!(". After {ticks} ticks, cast "),
                };
            }
            ModuleKind::Delivery(_) => {
                let mut shot = prefix;
                let mut trail = None;
                for (j, modifier) in rail.iter().enumerate().take(i) {
                    if targets.get(j) == Some(&Some(i as u8))
                        && let Some(p) = t.modules.get(usize::from(modifier.module))
                        && p.kind == ModuleKind::Modifier
                    {
                        if p.id == "material_trail" {
                            trail = modifier.material.and_then(|id| t.mat(id));
                            continue;
                        }
                        if let Some(mat) = modifier.material.and_then(|id| t.mat(id)) {
                            shot.push_str(&mat.name);
                            shot.push(' ');
                        }
                        shot.push_str(&crate::human_id(&p.id));
                        shot.push(' ');
                    }
                }
                if let Some(mat) = r.material.and_then(|id| t.mat(id)) {
                    shot.push_str(&mat.name);
                    shot.push(' ');
                }
                shot.push_str(&name);
                if let Some(mat) = trail {
                    shot.push_str(&format!(" with a {} trail", mat.name));
                }
                parts.push(shot);
                prefix = " + ".into();
            }
            ModuleKind::Modifier => {}
        }
    }
    if parts.is_empty() {
        "Choose a shot to start".into()
    } else {
        parts.concat()
    }
}

/// The `err.craft.*` id and message for one validation error, and the slot it belongs to
/// (`None` = whole book).
fn err_for(e: &SpellbookError) -> (Option<u8>, ids::FixedId, String) {
    use SpellbookError as E;
    match *e {
        E::SpellOverBudget { slot, pts } => {
            let cap = if is_ultimate_slot(slot) {
                ULTIMATE_MAX_PTS
            } else {
                SPELL_MAX_PTS
            };
            (
                Some(slot),
                ids::ERR_CRAFT_SPELL_OVER_BUDGET,
                format!("{} is {pts} / {cap} points", spell_error_label(slot)),
            )
        }
        E::BookOverBudget { pts } => (
            None,
            ids::ERR_CRAFT_BOOK_OVER_BUDGET,
            format!("Standard spells total {pts} / {} points", sim::BOOK_MAX_PTS),
        ),
        E::MissingDelivery { slot } => (
            Some(slot),
            ids::ERR_CRAFT_MISSING_DELIVERY,
            format!(
                "{} needs a delivery rune (Bolt, Lob, Flask …)",
                spell_error_label(slot)
            ),
        ),
        E::ModuleCount { slot, count } => (
            Some(slot),
            ids::ERR_CRAFT_MISSING_DELIVERY,
            format!(
                "{} has {count} runes; it needs 1–5 with a delivery",
                spell_error_label(slot)
            ),
        ),
        E::Grammar { slot, pos } => (
            Some(slot),
            ids::ERR_CRAFT_BAD_ORDER,
            format!(
                "{} slot {}: check this rune and its target",
                spell_error_label(slot),
                pos + 1
            ),
        ),
        E::UnknownModule { slot, pos } | E::BadMaterial { slot, pos } => (
            Some(slot),
            ids::ERR_CRAFT_BAD_ORDER,
            format!(
                "{} slot {}: unknown rune or material",
                spell_error_label(slot),
                pos + 1
            ),
        ),
        E::UltimateOnlyInStandardSlot { slot, pos } => (
            Some(slot),
            ids::ERR_CRAFT_ULTIMATE_ONLY,
            format!(
                "{} slot {}: Apex rune requires an Ultimate slot (U1/U2)",
                spell_error_label(slot),
                pos + 1
            ),
        ),
        E::UnknownUtility => (
            None,
            ids::ERR_CRAFT_BAD_ORDER,
            "Unknown swift utility".to_owned(),
        ),
        E::NoZeroCdSpell => (
            None,
            ids::ERR_CRAFT_NO_ZERO_CD,
            "At least one standard spell must be 4 points or fewer (0-turn cooldown)".to_owned(),
        ),
    }
}

impl UiModel {
    pub(super) fn open_forge(&mut self, back: Screen) -> Vec<UiEffect> {
        self.screen = Screen::Spellcraft;
        self.return_to = back;
        self.forge.work = Some(self.books.clone());
        self.forge.dirty = [false; 3];
        self.forge.slot = None;
        self.forge.swap_legendary = false;
        self.forge.util_open = false;
        self.forge.testbox_readout = None;
        Vec::new()
    }

    /// The unsaved book and slot currently shown on the Spellcraft rail.
    pub fn forge_preview(&self) -> (&Spellbook, u8) {
        let book = match self.forge.sel {
            BookSel::Preset(i) => self.cat.presets.get(usize::from(i)),
            BookSel::Custom(i) => self
                .forge
                .work
                .as_ref()
                .unwrap_or(&self.books)
                .get(usize::from(i)),
        }
        .unwrap_or(&self.cat.tables.default_spellbook);
        (book, self.forge.spell)
    }

    pub(super) fn active_book(&self) -> Spellbook {
        self.forge_preview().0.clone()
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

    fn slot_has_apex(&self, book: &Spellbook, slot: u8) -> bool {
        book.slot(slot).is_some_and(|(sp, _)| {
            sp.0.iter().any(|r| {
                self.cat
                    .tables
                    .modules
                    .get(usize::from(r.module))
                    .is_some_and(|m| m.ultimate_only)
            })
        })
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
    /// No implicit runes, point costs or changes to existing rune order.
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
        if props.ultimate_only && !is_ultimate_slot(w) {
            return;
        }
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

    /// Swaps standard slot `std_slot` (`0..5`) with Ultimate slot `ult_slot` (`5..7`).
    /// Keeps all runes intact (including Apex runes on the demoted spell so validation flags them
    /// and offers `btn.craft.strip_apex`).
    fn swap_standard_and_ultimate(&mut self, std_slot: u8, ult_slot: u8) {
        let s_idx = usize::from(std_slot);
        let u_idx = usize::from(ult_slot).saturating_sub(STANDARD_SLOTS);
        if s_idx >= STANDARD_SLOTS || u_idx >= sim::ULTIMATE_SLOTS {
            return;
        }
        let book = self.edit_book();
        core::mem::swap(&mut book.spells[s_idx], &mut book.ultimates[u_idx]);
        self.forge.slot = None;
        self.forge.swap_legendary = false;
        self.forge.last_standard = std_slot;
    }

    pub(super) fn forge_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        let idx = |p: &str| s.strip_prefix(p).and_then(|i| i.parse::<u8>().ok());
        if let Some(i) = idx("tab.craft.preset.") {
            self.forge.sel = BookSel::Preset(i);
            self.forge.slot = None;
            self.forge.swap_legendary = false;
        } else if let Some(i) = idx("tab.craft.custom.") {
            self.forge.sel = BookSel::Custom(i);
            self.forge.last_custom = i;
            self.forge.slot = None;
            self.forge.swap_legendary = false;
        } else if let Some(i) = idx("tab.craft.spell.") {
            if self.forge.swap_legendary
                && !is_ultimate_slot(self.forge.spell)
                && is_ultimate_slot(i)
            {
                let std_slot = self.forge.spell;
                self.swap_standard_and_ultimate(std_slot, i);
                let demoted_bad = sim::validate_spellbook(&self.cat.tables, &self.active_book())
                    .err()
                    .is_some_and(|errs| errs.iter().any(|e| err_for(e).0 == Some(std_slot)));
                self.forge.spell = if demoted_bad { std_slot } else { i };
            } else {
                self.forge.spell = i.min((SLOTS - 1) as u8);
                if !is_ultimate_slot(self.forge.spell) {
                    self.forge.last_standard = self.forge.spell;
                }
                self.forge.slot = None;
                self.forge.swap_legendary = false;
            }
        } else if let Some(i) = s
            .strip_prefix("filter.craft.category.")
            .and_then(|n| FILTERS.iter().position(|f| *f == n))
        {
            self.forge.filter = i as u8;
        } else if let Some(i) = idx("slot.craft.rune.") {
            self.forge.swap_legendary = false;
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
            self.forge.swap_legendary = false;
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
                "btn.craft.toggle_legendary" => {
                    if is_ultimate_slot(self.forge.spell) {
                        let std_slot = self.forge.last_standard.min((STANDARD_SLOTS - 1) as u8);
                        let ult_slot = self.forge.spell;
                        self.swap_standard_and_ultimate(std_slot, ult_slot);
                        self.forge.spell = std_slot;
                    } else {
                        self.forge.swap_legendary = !self.forge.swap_legendary;
                    }
                }
                "btn.craft.strip_apex" => {
                    let w = self.forge.spell;
                    if !is_ultimate_slot(w) {
                        let tables = self.cat.tables.clone();
                        if let Some((spell, _)) = self.edit_book().slot_mut(w) {
                            spell.0.retain(|r| {
                                !tables
                                    .modules
                                    .get(usize::from(r.module))
                                    .is_some_and(|m| m.ultimate_only)
                            });
                        }
                        self.forge.slot = None;
                    }
                }
                "tab.craft.utility" => self.forge.util_open = !self.forge.util_open,
                "btn.craft.testbox_reset" => {
                    self.forge.testbox_readout = None;
                    return vec![UiEffect::Testbox(TestboxOp::Reset)];
                }
                "btn.craft.export" => {
                    let code = docs::book_code(&self.active_book());
                    self.open_share(code);
                }
                "btn.craft.import" => self.open_import(DocKind::Spellbook),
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
        self.forge.swap_legendary = false;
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
        let b = docs::parse_book_code_result(text)?;
        if sim::validate_spellbook(&self.cat.tables, &b).is_err() {
            return Err(BookCodeError::Invalid);
        }
        *self.edit_book() = b;
        self.forge.slot = None;
        self.forge.swap_legendary = false;
        Ok(())
    }

    pub(super) fn forge_discard(&mut self) {
        self.forge.work = None;
        self.forge.dirty = [false; 3];
        self.forge.swap_legendary = false;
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
                        self.forge.spell = w;
                        if !is_ultimate_slot(w) {
                            self.forge.last_standard = w;
                        }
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
        } else if matches!(self.return_to, Screen::Match { sandbox: true }) {
            out.extend(self.refresh_sandbox_book(chosen));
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
            spell_error_label(self.forge.spell)
        ));
        vec![UiEffect::Testbox(TestboxOp::Fire {
            spellbook: Box::new(self.active_book()),
            slot: self.forge.spell,
            x,
            y,
        })]
    }

    /// `err.craft.*` nodes for the active book and spell.
    pub(super) fn forge_errors(&self, v: &mut View) {
        let book = self.active_book();
        if let Err(errs) = sim::validate_spellbook(&self.cat.tables, &book) {
            for e in &errs {
                let (w, mut id, mut msg) = err_for(e);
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
                if (w.is_none() || w == Some(self.forge.spell)) && !v.nodes.contains_key(&id.id()) {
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
            let mut node = UiNode::new(Role::Tab, spell_tab_label(w))
                .sel(f.spell == w)
                .err(spell_bad(w).then(|| "invalid".to_owned()));
            if let Some((spell, _)) = book.slot(w)
                && let Some(name) = self.cat.spell_name(spell)
                && let Some(hint) = crate::keywords::breach_hint(name)
            {
                node = node.tip_full(name, hint, ["Break terrain"], ["Delivery"]);
            }
            if f.swap_legendary && is_ultimate_slot(w) {
                node = node.val("Swap here");
            }
            v.fam(ids::TAB_CRAFT_SPELL, usize::from(w), node);
        }
        let ultimate = is_ultimate_slot(f.spell);
        let toggle_label = if ultimate {
            "Move to Standard"
        } else if f.swap_legendary {
            "Pick U1 or U2 (Cancel)"
        } else {
            "★ Make Legendary"
        };
        v.put(
            ids::BTN_CRAFT_TOGGLE_LEGENDARY,
            UiNode::new(Role::Button, toggle_label)
                .sel(f.swap_legendary)
                .tip_full(
                    if ultimate {
                        "Move to Standard"
                    } else {
                        "Make Legendary"
                    },
                    if ultimate {
                        "Swap this Ultimate spell back into a standard 10 pt slot."
                    } else {
                        "Swap this spell into Ultimate slot U1 or U2 (20 pt budget + Apex runes)."
                    },
                    [if ultimate {
                        "10 pt cap"
                    } else {
                        "20 pt cap · Apex access"
                    }],
                    ["Legendary", "Apex"],
                ),
        );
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
        let targets = sim::rune_targets(&self.cat.tables, rail);
        for (s, target) in targets.iter().enumerate() {
            let r = rail.get(s);
            let mod_props = r.and_then(|r| self.cat.tables.modules.get(usize::from(r.module)));
            let label = mod_props.map_or("(empty)".to_owned(), |m| m.id.clone());
            let mat = r
                .and_then(|r| r.material)
                .and_then(|m| self.cat.tables.mat(m))
                .map(|p| p.name.clone());
            let bad_here = errs.iter().any(|e| {
                matches!(*e, SpellbookError::Grammar { slot, pos }
                    | SpellbookError::BadMaterial { slot, pos }
                    | SpellbookError::UnknownModule { slot, pos }
                    | SpellbookError::UltimateOnlyInStandardSlot { slot, pos }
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
                n.tooltip = Some(rune_tooltip(m, false, false));
            }
            v.fam(ids::SLOT_CRAFT_RUNE, s, n);
        }
        for (i, name) in FILTERS.iter().enumerate() {
            v.named(
                ids::FILTER_CRAFT_CATEGORY,
                name,
                UiNode::new(Role::Tab, *name).sel(usize::from(f.filter) == i),
            );
        }
        let (wpts, _) = spell_numbers(self, &book, f.spell);
        let cap = if ultimate {
            ULTIMATE_MAX_PTS
        } else {
            SPELL_MAX_PTS
        };
        let full = rail.len() >= SPELL_MAX_MODULES;
        for m in &self.cat.tables.modules {
            let cat_ok = match f.filter {
                0 => true,
                1 => matches!(m.kind, ModuleKind::Delivery(_)),
                2 => matches!(m.kind, ModuleKind::Trigger(_)),
                3 => matches!(m.kind, ModuleKind::Modifier),
                4 => m.ultimate_only,
                _ => true,
            };
            if !cat_ok {
                continue;
            }
            let locked = m.ultimate_only && !ultimate;
            let over = wpts + u16::from(m.pts) > cap;
            let pts_txt = crate::fmt_pts(u16::from(m.pts));
            let val = if locked {
                format!("{pts_txt} · ULT · Ultimate slots (U1/U2) only")
            } else if m.ultimate_only {
                format!(
                    "{pts_txt} · ULT{}",
                    if over { " (over budget)" } else { "" }
                )
            } else {
                format!("{pts_txt}{}", if over { " (over budget)" } else { "" })
            };
            let mut card = UiNode::new(Role::Card, m.id.clone())
                .on(!full && !locked)
                .val(val);
            card.tooltip = Some(rune_tooltip(m, locked, over));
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
        let book_pts: u16 = (0..STANDARD_SLOTS as u8)
            .map(|w| spell_numbers(self, &book, w).0)
            .sum();
        let (pts, triggers) = spell_numbers(self, &book, f.spell);
        v.put(
            ids::METER_CRAFT_SPELL_BUDGET,
            UiNode::new(
                Role::Meter,
                if ultimate {
                    "Ultimate Complexity"
                } else {
                    "Spell Complexity"
                },
            )
            .val(format!("{pts} / {cap}"))
            .err((pts > cap).then(|| "over budget".to_owned())),
        );
        v.put(
            ids::METER_CRAFT_BOOK_BUDGET,
            UiNode::new(Role::Meter, "Spellbook Complexity")
                .val(format!("{book_pts} / {}", sim::BOOK_MAX_PTS))
                .err((book_pts > sim::BOOK_MAX_PTS).then(|| "over budget".to_owned())),
        );
        v.put(
            ids::READOUT_CRAFT_SPELL_STATS,
            UiNode::new(
                Role::Readout,
                cast_summary(&self.cat.tables, rail, &targets),
            )
            .val(format!(
                "cooldown {} · trigger depth {triggers}",
                sim::spell_cooldown(pts, ultimate)
            )),
        );
        self.forge_errors(v);
        if !ultimate && self.slot_has_apex(&book, f.spell) {
            v.put(
                ids::BTN_CRAFT_STRIP_APEX,
                UiNode::new(Role::Button, "Strip Apex Runes"),
            );
        }
        let mut tb = UiNode::new(Role::Canvas, "Testbox 160×120").on(!spell_bad(f.spell));
        if let Some(r) = &f.testbox_readout {
            tb = tb.val(r.clone());
        }
        v.put(ids::CANVAS_CRAFT_TESTBOX, tb);
        v.put(
            ids::BTN_CRAFT_TESTBOX_RESET,
            UiNode::new(Role::Button, "Reset Testbox"),
        );
        v.put(
            ids::BTN_CRAFT_EXPORT,
            UiNode::new(Role::Button, "Export").on(errs.is_empty()),
        );
        v.put(ids::BTN_CRAFT_IMPORT, UiNode::new(Role::Button, "Import"));
        v.put(
            ids::BTN_CRAFT_SAVE_BACK,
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

/// Builds a rich two-tier tooltip for a Spellcraft rune card or placed rune slot.
fn rune_tooltip(m: &sim::tables::ModuleProps, locked: bool, over: bool) -> crate::Tooltip {
    let role_badge = match m.kind {
        ModuleKind::Delivery(_) => "DELIVERY",
        ModuleKind::Trigger(_) => "TRIGGER",
        ModuleKind::Modifier => "MODIFIER",
    };
    let (summary, kws) = crate::keywords::module_summary(&m.id);
    let mut chips = vec![role_badge.to_owned(), crate::fmt_pts(u16::from(m.pts))];
    if m.ultimate_only {
        chips.push("APEX".to_owned());
    }
    if !m.materials.is_empty() {
        chips.push("Binds material".to_owned());
    }
    if locked {
        chips.push("Ultimate slots (U1/U2) only".to_owned());
    } else if over {
        chips.push("Over spell budget".to_owned());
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

    use crate::{Catalog, UiAction, UiModel, ids};

    #[test]
    fn taps_fit_modifiers_and_connect_shots_but_drag_is_literal() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::BTN_TITLE_SPELLCRAFT.id()));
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
        for (i, name) in ["spark_bolt", "on_impact", "bouncy", "lobbed_bomb"]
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
        assert_eq!(m.view().nodes[&slot(4)].label, "bouncy");
        assert!(!m.view().nodes.contains_key(&bad));
        assert_eq!(m.view().nodes[&slot(4)].value.as_deref(), Some("Idle"));
    }

    #[test]
    fn seven_tabs_ultimate_filter_make_legendary_and_strip_apex() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 7);
        m.update(UiAction::Click(ids::BTN_TITLE_SPELLCRAFT.id()));

        let s = m.view();
        assert_eq!(s.active_screen, ids::SCREEN_SPELLCRAFT.id());
        for i in 0..7u16 {
            assert!(
                s.nodes.contains_key(&ids::TAB_CRAFT_SPELL.at(i).unwrap()),
                "missing tab.craft.spell.{i}"
            );
        }
        // On a standard slot (0), Apex rune `apex_nova` is dimmed & disabled with tooltip.
        let apex_card = ids::CARD_CRAFT_RUNE.named("apex_nova").unwrap();
        assert!(!s.nodes[&apex_card].enabled);
        assert!(
            s.nodes[&apex_card]
                .value
                .as_deref()
                .unwrap_or("")
                .contains("Ultimate slots (U1/U2) only")
        );

        // Select Ultimate 1 (slot 5) + filter `ultimate`: Apex runes unlock and budget cap is 20.
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(5).unwrap()));
        m.update(UiAction::Click(
            ids::FILTER_CRAFT_CATEGORY.named("ultimate").unwrap(),
        ));
        let s = m.view();
        assert_eq!(
            s.nodes[&ids::METER_CRAFT_SPELL_BUDGET.id()]
                .value
                .as_deref(),
            Some("1 / 20")
        );
        assert!(s.nodes[&apex_card].enabled);
        assert!(
            !s.nodes
                .contains_key(&ids::CARD_CRAFT_RUNE.named("bouncy").unwrap()),
            "ultimate filter should only show ultimate_only runes"
        );

        // Add `apex_nova` into Ultimate 1 before spark_bolt (slot 0).
        m.update(UiAction::Drag {
            from: apex_card.clone(),
            to: ids::SLOT_CRAFT_RUNE.at(0).unwrap(),
        });
        assert!(
            !m.view()
                .nodes
                .contains_key(&ids::ERR_CRAFT_ULTIMATE_ONLY.id())
        );

        // Demote Ultimate 1 into standard slot 0 via `Move to Standard` (`btn.craft.toggle_legendary`).
        m.update(UiAction::Click(ids::BTN_CRAFT_TOGGLE_LEGENDARY.id()));
        let s = m.view();
        assert!(s.nodes[&ids::TAB_CRAFT_SPELL.at(0).unwrap()].selected);
        assert!(s.nodes.contains_key(&ids::ERR_CRAFT_ULTIMATE_ONLY.id()));
        assert!(s.nodes.contains_key(&ids::BTN_CRAFT_STRIP_APEX.id()));

        // 1-click Strip Apex Runes clears the Apex rune and resolves the error.
        m.update(UiAction::Click(ids::BTN_CRAFT_STRIP_APEX.id()));
        let s = m.view();
        assert!(!s.nodes.contains_key(&ids::ERR_CRAFT_ULTIMATE_ONLY.id()));
        assert!(!s.nodes.contains_key(&ids::BTN_CRAFT_STRIP_APEX.id()));

        // Promote Spell 1 back to ★ Ult 2 via `★ Make Legendary` → pick `tab.craft.spell.6`.
        m.update(UiAction::Click(ids::BTN_CRAFT_TOGGLE_LEGENDARY.id()));
        assert!(m.view().nodes[&ids::BTN_CRAFT_TOGGLE_LEGENDARY.id()].selected);
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(6).unwrap()));
        let s = m.view();
        assert!(s.nodes[&ids::TAB_CRAFT_SPELL.at(6).unwrap()].selected);
        assert!(!s.nodes[&ids::BTN_CRAFT_TOGGLE_LEGENDARY.id()].selected);
    }

    #[test]
    fn zero_ultimate_only_runes_handled_gracefully() {
        let mut cat = Catalog::stub();
        let mut tables = (*cat.tables).clone();
        tables.modules.retain(|m| !m.ultimate_only);
        cat.tables = Arc::new(tables);
        let mut m = UiModel::new(Arc::new(cat), 9);
        m.update(UiAction::Click(ids::BTN_TITLE_SPELLCRAFT.id()));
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
        m.update(UiAction::Click(ids::BTN_TITLE_SPELLCRAFT.id()));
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
}
