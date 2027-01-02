//! Spellcraft presets, seven equal spell tabs, the rune rail, live testbox and share codes.
//! The simulator determines active runes, weight, cooldown and validity.

mod books;
mod choices;
mod combos;
mod context;
mod fuse;
mod names;
mod rail;
mod split;
mod stamp;
mod tuning;
mod variants;
pub(super) use books::IMPORT_FULL;
pub use combos::{Combo, Ingredient};
pub use context::workshop_warnings;
pub use variants::{RuneMenu, RuneOption, variant_name, workshop_card, workshop_card_id};

use content::share::BOOK_NAME_MAX;
use sim::tables::ModuleKind;
use sim::{ModuleRef, SLOTS, SPELL_MAX_MODULES, Spellbook, SpellbookError};

use super::{DocKind, Modal, NodeExt, Screen, UiModel, View, slug};
use crate::codex::{Codex, Entry};
use crate::docs::BookCodeError;
use crate::ids::{self, QaId};
use crate::{CanvasOp, Role, TestboxOp, UiEffect, UiNode};

/// Testbox size in pixels (UA §3.5).
pub const TESTBOX_W: i32 = 160;
pub const TESTBOX_H: i32 = 120;
const FILTERS: &[&str] = &["all", "delivery", "modifier", "trigger", "enhancement"];

/// Tools that give way to Back and Save, in the order they do, with their names in the list.
const FOLDING: [(ids::FixedId, &str); 4] = [
    (ids::BTN_CRAFT_COMBOS, "Combos"),
    (ids::BTN_CRAFT_EXPORT, "Export"),
    (ids::BTN_CRAFT_IMPORT, "Import"),
    (ids::BTN_CRAFT_TESTBOX_RESET, "Reset"),
];

/// Spellcraft state. Edits go to a draft of the whole list of books; save commits it.
#[derive(Clone, Debug, Default)]
pub struct ForgeState {
    /// Index of the open book in the draft, or of the equipped one in the saved list.
    pub sel: usize,
    pub spell: u8,
    undo_clear: Option<ClearSnapshot>,
    trial: Option<combos::Trial>,
    /// What Try combos can compare the open spell with, worked out when it opens.
    mine: Option<combos::Mine>,
    /// How many letters fewer of a book's name the button that takes a spell over has room for.
    use_short: usize,
    util_open: bool,
    filter: u8,
    slot: Option<u8>,
    /// The player chose that rune. A rune that has just been added is selected too, but that alone doesn't
    /// say where the next one belongs.
    picked: bool,
    /// The card in the library whose explanation is open after a tap or a click.
    pub(super) asked: Option<QaId>,
    start: usize,
    /// How many groups fewer than usual a narrow phone has room for.
    rail_short: u8,
    /// How many of [`FOLDING`] stand behind one button, because a narrow phone has no room.
    folded: usize,
    stamp: u64,
    pub(super) testbox_readout: Option<String>,
    work: Option<Codex>,
    /// What Undo in the list brings back, until the next change to it.
    undo_list: Option<books::Undo>,
    /// What the player searches for in the list.
    find: String,
    /// Book and shortcut before the editor opened. A cancelled draft cannot change them.
    on_entry: (usize, u8),
    /// An imported code that found no room in the list.
    pub(super) waiting_code: String,
}

impl ForgeState {
    /// The equipped book as it was saved.
    pub(super) fn load_choice(&mut self, chosen: usize) {
        if self.work.is_none() {
            self.sel = chosen;
        }
    }

    /// Until Save commits the draft, even a different *saved* tab is
    /// private to this editor. A reconnect must keep the original loadout.
    pub(super) fn equipped(&self) -> usize {
        if self.work.is_some() {
            self.on_entry.0
        } else {
            self.sel
        }
    }
}

/// The open book before a spell was cleared or taken over from an example.
#[derive(Clone, Debug)]
struct ClearSnapshot {
    book: usize,
    spell: u8,
    entry: Entry,
    kind: UndoSpell,
}

#[derive(Clone, Copy, Debug)]
enum UndoSpell {
    Rune,
    Clear,
    Combo,
    Swap,
}

impl ForgeState {
    pub(super) fn item_changed(&mut self) {
        self.undo_clear = None;
    }

    fn can_undo_clear(&self) -> bool {
        self.undo_clear
            .as_ref()
            .is_some_and(|undo| self.sel == undo.book && self.spell == undo.spell)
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

fn wait_label(t: &sim::Tables, rail: &[ModuleRef]) -> String {
    super::comparison::wait(sim::spell_cooldown_ticks(t, rail))
}

/// How often a player gets to cast a spell that rests `rest` turns. In bot matches a player has three to six
/// turns of their own whether two or six play (`crates/harness/examples/own_turns.rs`), so one sentence is true
/// for all of them. A short wait needs none.
fn casts_a_match(rest: u8) -> Option<&'static str> {
    match rest {
        0..=2 => None,
        3..=4 => Some("Once or twice a match"),
        _ => Some("About once a match"),
    }
}

fn is_fork(m: &sim::tables::ModuleProps) -> bool {
    split::is_level(&m.id)
        || m.mods
            .iter()
            .any(|stat| matches!(stat, sim::tables::StatMod::Copies(n) if *n > 1))
}

/// Timer labels reflect the actual delay, including Duration purchases.
pub(super) fn release_cue(
    t: &sim::Tables,
    rail: &[ModuleRef],
    owner: usize,
    key: &str,
) -> Option<String> {
    match key {
        "short_fuse" | "timed_fuse" => fuse::delay(t, rail, owner),
        "when_near" => Some("When Near".into()),
        "on_expire" => Some("On Expire".into()),
        "airburst" => Some("At Peak".into()),
        _ => None,
    }
}

pub(super) fn spell_hazards(t: &sim::Tables, rail: &[ModuleRef]) -> Vec<super::comparison::Hazard> {
    let ctx = context::Context {
        t,
        rail,
        targets: &sim::rune_targets(t, rail),
        active: sim::rune_activity(t, rail),
    };
    let coat = ctx.coating();
    (0..rail.len())
        .filter_map(|i| ctx.hazard(i, coat))
        .collect()
}

/// The direct hit of every emitter that fires, all of its rays together, under the name the player knows it by.
pub(super) fn spell_hits(t: &sim::Tables, rail: &[ModuleRef]) -> Vec<(String, u16)> {
    let ctx = context::Context {
        t,
        rail,
        targets: &sim::rune_targets(t, rail),
        active: sim::rune_activity(t, rail),
    };
    let counts = sim::spell_shot_counts(t, rail);
    (0..rail.len().min(counts.len()))
        .filter(|&i| counts[i] > 0)
        .filter_map(|i| {
            let (direct, _) = sim::power_shares(t, rail, i)?;
            let key = rail::id(t, &rail[i]);
            let who = match ctx.base_material(i).filter(|_| key == "liquid") {
                Some(mat) => crate::keywords::material_display(mat).to_owned(),
                None => rail::label(key),
            };
            Some((who, direct.total))
        })
        .collect()
}

const MIST: &str = "In Live: lightning lights it";
const BOLT: &str = "In Live: lights your charged mist";
const BOTH: &str = "In Live: makes and lights charged mist";

/// Advice on the open card and the matching shortcut's tooltip.
pub fn spell_pair_hint(card: &UiNode) -> Option<&str> {
    card.tooltip
        .as_ref()?
        .chips
        .iter()
        .map(String::as_str)
        .find(|s| matches!(*s, MIST | BOLT | BOTH))
}

/// Check the current draft, including triggered stages and the last two
/// shortcuts. Only a different spell can supply the other half of a pair.
fn pair_hints(t: &sim::Tables, book: &Spellbook) -> [Option<&'static str>; SLOTS] {
    #[derive(Default)]
    struct Role {
        mist: bool,
        bolt: bool,
    }
    let roles: [Role; SLOTS] = std::array::from_fn(|i| {
        let mut role = Role::default();
        let Some((spell, _)) = book.slot(i as u8) else {
            return role;
        };
        let rail = &spell.0;
        if !rail.iter().any(|r| r.material == Some(t.flags.charged_as)) {
            return role;
        }
        let targets = sim::rune_targets(t, rail);
        let counts = sim::spell_shot_counts(t, rail);
        for ((r, on), owner) in rail.iter().zip(sim::rune_activity(t, rail)).zip(targets) {
            let Some(j) = owner.map(usize::from) else {
                continue;
            };
            if !on
                || counts[j] == 0
                || rail::id(t, r) != "element"
                || r.material != Some(t.flags.charged_as)
            {
                continue;
            }
            // A Gas jet only has its own final pulse. Line arcs through
            // mist, and all four non-gas emitters discharge at detonation.
            match rail::id(t, &rail[j]) {
                "gas" => role.mist = true,
                "ball" | "line" | "brush" | "liquid" => role.bolt = true,
                _ => {}
            }
        }
        role
    });
    std::array::from_fn(|i| {
        let mut others = roles.iter().enumerate().filter(|(j, _)| *j != i);
        let mist = roles[i].mist && others.clone().any(|(_, r)| r.bolt);
        let bolt = roles[i].bolt && others.any(|(_, r)| r.mist);
        match (mist, bolt) {
            (true, true) => Some(BOTH),
            (true, false) => Some(MIST),
            (false, true) => Some(BOLT),
            _ => None,
        }
    })
}

/// Count one activation at a time. A timer may never fire, a bounce can
/// fire several times, and a split carrier can release several payloads.
pub(super) fn cast_summary(t: &sim::Tables, rail: &[ModuleRef], targets: &[Option<u8>]) -> String {
    cast_summary_for(t, rail, targets, false)
}

pub(super) fn cast_summary_for(
    t: &sim::Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>],
    live: bool,
) -> String {
    let counts = sim::spell_shot_counts(t, rail);
    let ctx = context::Context {
        t,
        rail,
        targets,
        active: sim::rune_activity(t, rail),
    };
    let modern = sim::uses_emitters(t, rail);
    let group = |start: usize| {
        let mut total = 0u16;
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
                total += u16::from(counts[i]);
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
        if m.id == "stamp_row" {
            continue;
        }
        let name = rail::label(&m.id);
        if modern && !ctx.active.get(i).copied().unwrap_or(false) {
            if matches!(m.kind, ModuleKind::Trigger(_))
                && let Some(hint) = ctx.idle_reason(i)
            {
                idle.get_or_insert_with(|| format!("{name} is idle. {hint}"));
            }
            continue;
        }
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
                    TriggerKind::Timer { ticks } => targets[i]
                        .and_then(|owner| fuse::delay(t, rail, usize::from(owner)))
                        .map_or_else(
                            || format!("After {ticks} ticks"),
                            |delay| format!("After {delay}"),
                        ),
                    TriggerKind::Apex => "At Peak".into(),
                    TriggerKind::OnImpact if m.id == "when_near" => targets[i]
                        .and_then(|owner| sim::near_radius(t, rail, usize::from(owner)))
                        .map_or_else(
                            || "When a player approaches".into(),
                            |radius| format!("When a player comes within {radius} px"),
                        ),
                    TriggerKind::OnImpact if m.id == "on_expire" => "On Expire".into(),
                    TriggerKind::OnImpact if m.id == "pulse" => {
                        let limit = targets[i].map_or(3, |raw| {
                            sim::enhancement::pulse_count(
                                ctx.active_level(usize::from(raw), "range_up") as u16,
                            )
                        });
                        format!("Every 40 px and at the end (up to {limit} times)")
                    }
                    TriggerKind::OnImpact => "On impact".into(),
                    TriggerKind::OnBounce => match rail::bounce(t, rail, targets, i) {
                        Some(rail::Bounce::Link(when)) => when.into(),
                        Some(rail::Bounce::Split(message)) => {
                            parts.push(format!(". {message}"));
                            continue;
                        }
                        Some(rail::Bounce::Missing(hint)) => {
                            parts.push(format!(". {hint}"));
                            continue;
                        }
                        None => "On bounce".into(),
                    },
                };
                let when = targets[i]
                    .and_then(|raw| ctx.timing(usize::from(raw), &m.id))
                    .map_or(when, str::to_owned);
                let verb = if each { "each casts" } else { "cast" };
                prefix = format!(". {when}, {verb} {}", group(i + 1));
            }
            ModuleKind::Delivery(_) => {
                let mut shot = prefix;
                if counts[i] > 1 {
                    shot.push_str(&format!("{}x ", counts[i]));
                }
                if modern {
                    if let Some(mat) = ctx.base_material(i) {
                        shot.push_str(crate::keywords::material_display(mat));
                        shot.push(' ');
                    }
                    shot.push_str(&name);
                    shot.push_str(&ctx.describe_cast(i, live));
                    parts.push(shot);
                    prefix = " + ".into();
                    continue;
                }
                let mut trail = None;
                for (j, modifier) in rail.iter().enumerate() {
                    if targets.get(j) == Some(&Some(i as u8))
                        && let Some(p) = t.modules.get(usize::from(modifier.module))
                        && p.kind == ModuleKind::Modifier
                    {
                        // The shot quantities already describe the fan. Its name
                        // stays on the rune itself and in the inspection card.
                        if is_fork(p) || p.id == "stamp_row" {
                            continue;
                        }
                        if rail::enhancement(&p.id) {
                            if !rail[..j].iter().zip(targets).any(|(prev, target)| {
                                prev.module == modifier.module && *target == Some(i as u8)
                            }) {
                                let count = rail::level(t, rail, targets, i, &p.id);
                                shot.push_str(&format!(
                                    "{} {} ",
                                    rail::label(&p.id),
                                    rail::bonus(&p.id, count)
                                ));
                            }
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
                        shot.push_str(&rail::label(&p.id));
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
        (true, None) => "Basic Ball".into(),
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
        E::SpellOverBudget { .. } | E::UltimateOnlyInStandardSlot { .. } | E::NoZeroCdSpell => {
            return None;
        }
        E::BookOverBudget { pts } => (
            None,
            ids::ERR_CRAFT_BUDGET,
            format!(
                "Over budget by {}. Each tab shows what its spell costs.",
                crate::fmt_pts(pts.saturating_sub(sim::BOOK_MAX_PTS))
            ),
        ),
        E::MissingDelivery { slot } | E::ModuleCount { slot, count: 0 } => (
            Some(slot),
            ids::ERR_CRAFT_MISSING_DELIVERY,
            format!(
                "{} needs an emitter. Try Ball, Line, Gas, Liquid or Brush.",
                spell_label(slot)
            ),
        ),
        E::ModuleCount { slot: 0, count } if count as usize > sim::BOOK_WIRE_MAX_MODULES => (
            None,
            ids::ERR_CRAFT_BUDGET,
            "Book data is full. Remove idle runes or custom shapes from any spell.".to_owned(),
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
        let hub_selection = (self.forge.sel, self.forge.spell);
        // Lobby selections are authoritative. A player can pick another
        // book there without ever opening the editor. Match the complete
        // recipe (including Swift), not just a possibly duplicated label.
        if back == Screen::LobbyRoom
            && let Some(equipped) = self.lobby_book()
        {
            // Two books can be equal. Then the one that is open already is the right one.
            let open = self.codex.entries.get(self.forge.sel);
            let selection = if open.is_some_and(|e| &e.book == equipped) {
                Some(self.forge.sel)
            } else {
                (self.codex.entries.iter()).position(|e| &e.book == equipped)
            };
            if let Some(selection) = selection {
                if self.forge.sel != selection {
                    self.forge.spell = 0;
                    self.forge.filter = 0;
                }
                self.forge.sel = selection;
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
        self.forge.work = Some(self.codex.clone());
        self.forge.undo_list = None;
        self.forge.on_entry = hub_selection;
        self.forge.slot = None;
        self.forge.start = 0;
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
        self.books_on_desk()
            .entries
            .get(self.forge.sel)
            .map_or(&self.cat.tables.default_spellbook, |e| &e.book)
    }

    pub(super) fn active_book(&self) -> Spellbook {
        self.forge_preview().0.clone()
    }

    /// The draft while the editor is open, the saved list otherwise.
    pub(super) fn books_on_desk(&self) -> &Codex {
        self.forge.work.as_ref().unwrap_or(&self.codex)
    }

    fn draft(&mut self) -> &mut Codex {
        self.forge.work.get_or_insert_with(|| self.codex.clone())
    }

    fn edit_entry(&mut self) -> &mut Entry {
        self.forge.undo_clear = None;
        self.forge.undo_list = None;
        let sel = self.forge.sel;
        self.draft().edit(sel)
    }

    /// The open book, to change it. A ready-made one becomes the player's own in its place.
    fn edit_book(&mut self) -> &mut Spellbook {
        &mut self.edit_entry().book
    }

    /// How many tools of the top row this phone has no room for. `true` if that has changed.
    pub fn fold_tools(&mut self, count: usize) -> bool {
        let count = count.min(FOLDING.len());
        let changed = self.forge.folded != count;
        if changed {
            self.forge.folded = count;
            self.bump_view();
        }
        changed
    }

    /// The tools behind the one button, each with whether it works now.
    fn folded_tools(&self) -> Vec<(ids::FixedId, &'static str, bool)> {
        let mut v = View::default();
        self.view_tools(&mut v);
        let on = |id: &ids::FixedId| v.nodes.get(&id.id()).is_some_and(|n| n.enabled);
        let folded = FOLDING.iter().take(self.forge.folded);
        folded.map(|(id, name)| (*id, *name, on(id))).collect()
    }

    pub(super) fn folded_tool_works(&self, id: &QaId) -> bool {
        self.screen == Screen::Spellcraft
            && self.modals.is_empty()
            && self.combo().is_none()
            && self.layout == crate::LayoutMode::CompactTouch
            && (self.folded_tools().iter()).any(|(tool, _, on)| tool.id() == *id && *on)
    }

    pub(super) fn pick_tool(&mut self, option: &str) -> Vec<UiEffect> {
        let tools = self.folded_tools();
        match tools.iter().find(|(_, name, on)| *name == option && *on) {
            Some((id, ..)) => self.click(&id.id()),
            None => Vec::new(),
        }
    }

    pub(super) fn forge_options(&self, id: &QaId) -> Option<Vec<(String, bool)>> {
        if *id == ids::SELECT_CRAFT_MORE.id() {
            let tools = self.folded_tools().into_iter();
            return Some(tools.map(|(_, name, on)| (name.to_owned(), on)).collect());
        }
        (id.as_str() == "select.craft.mat_param").then(|| {
            self.selected_module()
                .map(|(m, _)| {
                    if let Some(choices) = self.variant_options(m) {
                        return choices;
                    }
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
        self.edit_book().name = names::clean_label(&text);
    }

    pub(super) fn forge_select(&mut self, option: &str) -> Vec<UiEffect> {
        if self.choose_variant(option) {
            return Vec::new();
        }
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
            "KeyS" => Some(ids::BTN_CRAFT_TRY_SWAP.id()),
            "Ctrl+KeyZ" if self.forge.can_undo_clear() => Some(ids::BTN_CRAFT_CLEAR_SPELL.id()),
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
        if sim::uses_emitters(&self.cat.tables, rail) {
            return None;
        }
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

    /// Where a tapped rune of this kind goes on `rail`.
    fn landing(&self, rail: &[ModuleRef], kind: ModuleKind) -> usize {
        let t = &self.cat.tables;
        if !sim::uses_emitters(t, rail) {
            return rail.len();
        }
        let slot = self.forge.slot.filter(|_| self.forge.picked);
        choices::landing(t, rail, &sim::rune_targets(t, rail), slot, kind)
    }

    fn add_module(&mut self, module: u8, at: Option<usize>) {
        // The new rune is selected, and its controls need the room of the Swift choices.
        self.forge.util_open = false;
        let Some(props) = self.cat.tables.modules.get(usize::from(module)) else {
            return;
        };
        let w = self.forge.spell;
        // Go on behind the new rune, unless the game or a drag chose its place.
        let mut picked = self.forge.picked && self.forge.slot.is_some() && at.is_none();
        if at.is_none()
            && (props.id == "element" || variants::group(&props.id).is_some())
            && let Some((spell, _)) = self.book_on_rail().slot(w)
            && let Some(i) = choices::replacement(
                &self.cat.tables,
                &spell.0,
                &sim::rune_targets(&self.cat.tables, &spell.0),
                props,
                self.landing(&spell.0, props.kind),
            )
        {
            self.focus_rune(i);
            return;
        }
        let material = props.materials.first().copied();
        let at = at
            .or_else(|| {
                let (spell, _) = self.book_on_rail().slot(w)?;
                let end = self.landing(&spell.0, props.kind);
                let before = choices::before_split(&self.cat.tables, &spell.0[..end], props);
                picked &= before.is_none();
                before.or((end < spell.0.len()).then_some(end))
            })
            .or_else(|| self.tap_position(props.kind));
        let Some((spell, _)) = self.edit_book().slot_mut(w) else {
            return;
        };
        let rail = &mut spell.0;
        let r = ModuleRef { module, material };
        let idx = match at {
            Some(i) if i <= rail.len() && rail.len() < SPELL_MAX_MODULES => {
                rail.insert(i, r);
                i
            }
            _ if rail.len() < SPELL_MAX_MODULES => {
                rail.push(r);
                rail.len() - 1
            }
            _ => return,
        };
        self.focus_rune(idx);
        self.forge.picked = picked;
    }

    /// One thing to add to the first spell of a new book, and what it costs. A new book looks ready with
    /// its seven spells, but most of its points are still there. Gone with the first change to the book.
    fn suggestion(&self) -> Option<(u8, u16)> {
        let f = &self.forge;
        let book = self.book_on_rail();
        if !self.newcomer
            || f.trial.is_some()
            || f.util_open
            || f.spell != 0
            || book.spells.first()?.0.len() != 1
        {
            return None;
        }
        let fresh = self.cat.fresh_book();
        if book.spells != fresh.spells || book.ultimates != fresh.ultimates {
            return None;
        }
        let module = self.cat.module("explosive")?;
        let t = &self.cat.tables;
        let mut more = fresh.clone();
        more.spells[0].0.push(ModuleRef {
            module,
            material: None,
        });
        sim::validate_spellbook(t, &more).ok()?;
        let price = sim::book_points(t, &more).saturating_sub(sim::book_points(t, &fresh));
        Some((module, price))
    }

    /// An ordinary addition by the player's own press, which one press takes back.
    fn take_suggestion(&mut self) {
        let Some((module, _)) = self.suggestion() else {
            return;
        };
        let Some(entry) = self.books_on_desk().entries.get(self.forge.sel) else {
            return;
        };
        let undo = ClearSnapshot {
            book: self.forge.sel,
            spell: self.forge.spell,
            entry: entry.clone(),
            kind: UndoSpell::Rune,
        };
        self.add_module(module, None);
        self.forge.undo_clear = Some(undo);
    }

    fn clear_or_restore_spell(&mut self) {
        self.forge.slot = None;
        self.forge.start = 0;
        if self.forge.can_undo_clear() {
            if let Some(undo) = self.forge.undo_clear.take()
                && let Some(entry) = self.draft().entries.get_mut(undo.book)
            {
                *entry = undo.entry;
            }
            return;
        }

        let Some(entry) = self.books_on_desk().entries.get(self.forge.sel) else {
            return;
        };
        let undo = ClearSnapshot {
            book: self.forge.sel,
            spell: self.forge.spell,
            entry: entry.clone(),
            kind: UndoSpell::Clear,
        };
        if let Some((spell, _)) = self.edit_book().slot_mut(undo.spell) {
            spell.0.clear();
            self.forge.undo_clear = Some(undo);
        }
    }

    /// The card whose explanation is open after a tap or a click.
    pub fn asked_card(&self) -> Option<&QaId> {
        self.forge.asked.as_ref()
    }

    pub(super) fn forge_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        // Whatever is pressed, the explanation has been read.
        let asked = self.forge.asked.take();
        // The same examples, offered in the spell row while a spell has only its first piece.
        let s = if s == "btn.craft.rail_combos" {
            "btn.craft.combos"
        } else {
            s
        };
        if s == "btn.craft.suggest" {
            self.take_suggestion();
            return Vec::new();
        }
        if s == "btn.craft.try_swap" {
            return self.begin_swap(None);
        }
        if s == "btn.craft.combos" || self.forge.trial.is_some() {
            return self.combo_click(s);
        }
        let idx = |p: &str| s.strip_prefix(p).and_then(|i| i.parse::<u8>().ok());
        if let Some(i) = s
            .strip_prefix("tab.craft.book.")
            .and_then(|i| i.parse::<usize>().ok())
        {
            self.show_book(i);
        } else if let Some(i) = idx("tab.craft.spell.") {
            self.forge.spell = i.min((SLOTS - 1) as u8);
            self.forge.slot = None;
            self.forge.start = 0;
        } else if let Some(i) = s
            .strip_prefix("filter.craft.category.")
            .and_then(|n| FILTERS.iter().position(|f| *f == n))
        {
            self.forge.filter = i as u8;
        } else if let Some(i) = idx("slot.craft.rune.") {
            // On a low phone the Swift choices stand where a rune's controls belong.
            self.forge.util_open = false;
            if let Some(raw) = self.rail_groups().get(usize::from(i)).map(|g| g.start) {
                if self.forge.slot.map(usize::from) == Some(raw) {
                    self.remove_rune(raw);
                } else {
                    self.focus_rune(raw);
                    self.forge.picked = true;
                }
            } else {
                // The open end is both a drag target and a quick way to
                // find the next compatible group of components.
                // Without a selection the next rune goes there.
                self.forge.slot = None;
                self.forge.picked = false;
                self.forge.filter = if self.rail_groups().is_empty() { 1 } else { 0 };
            }
        } else if let Some(name) = s.strip_prefix("card.craft.rune.").or_else(|| {
            // Add in the explanation of a card does what the card does.
            let asked = asked.as_ref().filter(|_| s == "btn.craft.add_rune")?;
            asked.as_str().strip_prefix("card.craft.rune.")
        }) {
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
                "btn.craft.rail_prev" => self.shift_window(false),
                "btn.craft.rail_next" => self.shift_window(true),
                "btn.craft.move_left" => self.step_rune(false),
                "btn.craft.move_right" => self.step_rune(true),
                "btn.craft.tune_up" => self.tune(true),
                "btn.craft.tune_down" => self.tune(false),
                "btn.craft.shape" => self.open_stamp(),
                "btn.craft.add_book" => self.add_book(),
                "btn.craft.books" => {
                    self.forge.find.clear();
                    self.open(Modal::Codex);
                }
                "btn.craft.clear_spell" => self.clear_or_restore_spell(),
                "tab.craft.utility" => self.forge.util_open = !self.forge.util_open,
                "btn.craft.testbox_reset" => {
                    self.forge.testbox_readout = None;
                    return vec![UiEffect::Testbox(TestboxOp::Reset)];
                }
                "btn.craft.export" => {
                    let mut book = self.active_book();
                    if !sim::Spellbook::display_name_ok(&book.name) {
                        book.name = crate::catalog::NEW_BOOK.into();
                    }
                    if content::upgrade_workshop_book(&self.cat.tables, &mut book).is_err() {
                        self.toast(
                            ids::TOAST_PROFILE_NOTICE,
                            "Cannot export this book. Check its runes and budget.",
                        );
                        return Vec::new();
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
                    let mut effects = self.forge_save_back();
                    // A failed save selects its incomplete slot and stays in
                    // Spellcraft. Never open a room over the recovery dialog.
                    if self.screen == Screen::Title && self.modals.is_empty() {
                        effects.extend(self.local_duel(super::Pending::CraftDuel));
                    }
                    return effects;
                }
                "btn.craft.cancel" => {
                    if self
                        .forge
                        .work
                        .as_ref()
                        .is_some_and(|work| !work.same(&self.codex))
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
        let groups = self.rail_groups();
        let end = groups.last().map_or(0, |g| g.end);
        if let Some(name) = from.as_str().strip_prefix("card.craft.rune.") {
            if let Some(m) = self.module_by_slug(name) {
                self.add_module(m, Some(groups.get(dst).map_or(end, |g| g.start)));
            }
        } else if let Some(src) = from
            .as_str()
            .strip_prefix("slot.craft.rune.")
            .and_then(|i| i.parse::<usize>().ok())
        {
            self.move_group(src, dst);
        }
        Vec::new()
    }

    pub(super) fn forge_import(&mut self, text: &str) -> Result<(), BookCodeError> {
        if text.len() <= 8192 && text.contains("#spell=") {
            return self
                .preview_pasted_spell(text)
                .then_some(())
                .ok_or(BookCodeError::Invalid);
        }
        let (report, upgraded) = content::import_spellbook_doc_code(text, &self.cat.tables)
            .map_err(|e| match e {
                content::ItemCodecError::OldCode => BookCodeError::OldFormat,
                _ => BookCodeError::Invalid,
            })?;
        let books = self.books_on_desk();
        if books.is_full() {
            return Err(BookCodeError::Full);
        }
        let mut incoming = report.doc.book;
        incoming.name = names::import_label(&incoming.name, &self.cat.presets, books);
        // Strip any colours a third-party code included without using on an item.
        let looks = report
            .doc
            .looks
            .as_ref()
            .map_or_else(content::ItemLooks::default_templates, public_looks);
        self.append_book(incoming, looks);
        if report.dropped_looks.is_some() {
            self.toast(
                ids::TOAST_PROFILE_NOTICE,
                "Imported the spells. Invalid icons were skipped.",
            );
        } else if upgraded {
            self.toast(
                ids::TOAST_PROFILE_NOTICE,
                "Converted older runes. Try the new recipes before saving.",
            );
        }
        self.forge.slot = None;
        self.forge.start = 0;
        Ok(())
    }

    pub(super) fn cancel_forge(&mut self) {
        (self.forge.sel, self.forge.spell) = self.forge.on_entry;
        self.forge_discard();
    }

    pub(super) fn forge_discard(&mut self) {
        self.forge.trial = None;
        self.forge.work = None;
        self.forge.undo_clear = None;
        self.forge.undo_list = None;
    }

    /// Commits the draft and equips the open book, in the room as well as in the Lab.
    fn forge_save_back(&mut self) -> Vec<UiEffect> {
        let mut work = self
            .forge
            .work
            .clone()
            .unwrap_or_else(|| self.codex.clone());
        for (i, entry) in work.entries.iter_mut().enumerate() {
            if !entry.changed {
                continue;
            }
            let book = &mut entry.book;
            // A blank label is convenient while typing but cannot round-trip in
            // a portable book. Give it the same name as a new book on save.
            if !sim::Spellbook::display_name_ok(&book.name) {
                book.name = crate::catalog::NEW_BOOK.into();
            }
            if let Err(errs) = sim::validate_spellbook(&self.cat.tables, book) {
                self.forge.sel = i;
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
            if content::upgrade_workshop_book(&self.cat.tables, book).is_err() {
                self.forge.sel = i;
                self.toast(
                    ids::TOAST_PROFILE_NOTICE,
                    "This book uses retired runes that cannot fit the workshop.",
                );
                return Vec::new();
            }
        }
        work.settle(&self.cat);
        if work.stored() > crate::codex::CODEX_MAX {
            self.toast(ids::TOAST_PROFILE_NOTICE, crate::codex::FULL);
            return Vec::new();
        }
        let chosen = self.forge.sel.min(work.entries.len() - 1);
        let changed = work.entries.iter().any(|e| e.changed || e.painted);
        let mut out = Vec::new();
        if changed || !work.same(&self.codex) || chosen != self.forge.on_entry.0 {
            out.push(self.store_codex(&work, chosen));
        }
        work.saved();
        self.codex = work;
        self.forge_discard();
        self.forge.sel = chosen;
        if self.return_to == Screen::LobbyRoom
            && let Some(seat) = self.room.as_ref().and_then(|r| r.seat)
        {
            out.push(UiEffect::Lobby(proto::LobbyOp::SetSpellbook {
                seat,
                spellbook: self.lab_book().clone(),
            }));
        } else if matches!(self.return_to, Screen::Match { sandbox: true }) {
            out.extend(self.refresh_sandbox_book(self.lab_book().clone()));
        }
        out.extend(self.leave_editor());
        out
    }

    /// Saves `list`, which replaces the saved one.
    pub(super) fn store_codex(&self, list: &Codex, chosen: usize) -> UiEffect {
        UiEffect::Storage(crate::StorageOp::Save {
            key: super::keys::CODEX.into(),
            bytes: list.wire(&self.codex, chosen),
        })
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
            msg = "Add an emitter. A trigger connects two emissions.".into();
        }
        Some((w, id, msg))
    }

    /// The price of one more Cooldown level at the end of the spell, if that shortens its wait by a turn.
    fn shorter_wait(&self, rail: &[ModuleRef]) -> Option<u16> {
        let t = &self.cat.tables;
        let mut shorter = rail.to_vec();
        shorter.push(ModuleRef {
            module: self.cat.module("cooldown_up")?,
            material: None,
        });
        (sim::spell_cooldown_turns(t, &shorter) < sim::spell_cooldown_turns(t, rail))
            .then(|| sim::spell_points(t, &shorter).saturating_sub(sim::spell_points(t, rail)))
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
        self.view_tools(v);
        if self.layout == crate::LayoutMode::CompactTouch && self.forge.folded > 0 {
            for (id, _) in &FOLDING[..self.forge.folded] {
                v.nodes.remove(&id.id());
            }
            v.put(
                ids::SELECT_CRAFT_MORE,
                UiNode::new(Role::Select, "More").tip("Tools that have no room here."),
            );
        }
    }

    fn view_tools(&self, v: &mut View) {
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
        self.view_books(v);
        v.put(
            ids::INPUT_CRAFT_BOOK_NAME,
            UiNode::new(Role::TextInput, "Spellbook Name").val(book.name.clone()),
        );
        v.put(ids::INPUT_CRAFT_SPELL_NAME, self.spell_title_editor(&book));
        let pairs = pair_hints(&self.cat.tables, &book);
        // Where are the points? Only while some have to go.
        let over_budget = sim::book_points(&self.cat.tables, &book) > sim::BOOK_MAX_PTS;
        for w in 0..SLOTS as u8 {
            let Some((spell, _)) = book.slot(w) else {
                continue;
            };
            let label = spell_label(w);
            let name = self.cat.display_spell_name(&book, w);
            let hint = self.cat.breach_hint(spell, &name);
            let mut chips = super::comparison::Comparison::read(&self.cat.tables, &spell.0).chips();
            if let Some(pair) = pairs[usize::from(w)] {
                chips.push(pair.into());
            }
            if hint.is_some() {
                chips.push("Break terrain".to_owned());
            }
            let invalid = errs
                .iter()
                .filter_map(|e| self.visible_error(&book, e))
                .find_map(|(slot, _, msg)| (slot == Some(w)).then_some(msg));
            let summary = if let Some(reason) = &invalid {
                chips.push("Invalid".into());
                reason.clone()
            } else if let Some(reason) = names::first_idle(&self.cat.tables, &spell.0) {
                chips.push("Idle".into());
                reason
            } else if let Some(hint) = hint {
                hint.to_owned()
            } else if spell.0.is_empty() {
                "Empty shortcut. Fires a basic Ball.".into()
            } else {
                cast_summary(
                    &self.cat.tables,
                    &spell.0,
                    &sim::rune_targets(&self.cat.tables, &spell.0),
                )
            };
            let mut node = UiNode::new(Role::Tab, &label)
                .sel(f.spell == w)
                .err(invalid)
                .tip_full(name, summary, chips, hint.map(|_| "Delivery"));
            if over_budget {
                node = node.val(crate::fmt_pts(sim::spell_points(
                    &self.cat.tables,
                    &spell.0,
                )));
            }
            v.fam(ids::TAB_CRAFT_SPELL, usize::from(w), node);
        }
        let active_util = self.cat.tables.utilities.get(usize::from(book.swift.0));
        let util_name = active_util.map_or("—".to_owned(), |u| crate::human_id(&u.id));
        let (util_desc, util_kws) = active_util.map_or(
            (
                "Aim, then cast in the arena. You can still cast a spell.",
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
                    ["Swift: free action", "Doesn't end turn"],
                    util_kws.iter().copied(),
                ),
        );
        if f.util_open {
            for (i, u) in self.cat.tables.utilities.iter().enumerate() {
                let u_title = crate::human_id(&u.id);
                let (u_desc, u_kws) = crate::keywords::utility_summary(&u.id);
                let cd_label = super::comparison::every(u.cooldown_turns);
                v.named(
                    ids::BTN_CRAFT_UTIL,
                    &slug(&u.id),
                    UiNode::new(Role::Button, u_title.clone())
                        .sel(usize::from(book.swift.0) == i)
                        .val(cd_label.clone())
                        .tip_full(
                            format!("Swift: {u_title}"),
                            u_desc,
                            ["Swift: free action".to_owned(), cd_label],
                            u_kws.iter().copied(),
                        ),
                );
            }
        }
        let rail = book
            .slot(f.spell.min((SLOTS - 1) as u8))
            .map_or(&[][..], |(s, _)| &s.0[..]);
        let undo = f.can_undo_clear();
        let restore = f.undo_clear.as_ref().filter(|_| undo).map(|x| x.kind);
        if self.cat.module("ball").is_some() {
            v.put(ids::BTN_CRAFT_TRY_SWAP,
                UiNode::new(Role::Button, "Try swap")
                    .on(sim::uses_emitters(&self.cat.tables, rail))
                    .tip("Try a different rune or element in the cavern. Only Keep B edits the draft. [S]"));
        }
        v.put(
            ids::BTN_CRAFT_COMBOS,
            UiNode::new(Role::Button, "Try combos").tip(
                "Try the examples or compare orders of your own spell. Back keeps your draft.",
            ),
        );
        if let Some((module, price)) = self.suggestion() {
            let name = rail::label(&self.cat.tables.modules[usize::from(module)].id).to_owned();
            let mut node = UiNode::new(Role::Button, format!("+ {name}"))
                .val(crate::fmt_pts(price))
                .tip("Adds this rune to the spell. Clear spell takes it back.");
            node.target = ids::CARD_CRAFT_RUNE
                .named(&slug(&self.cat.tables.modules[usize::from(module)].id))
                .map(|card| card.to_string());
            v.put(ids::BTN_CRAFT_SUGGEST, node);
        }
        if rail.len() == 1 && self.cat.module("ball").is_some() {
            v.put(
                ids::BTN_CRAFT_RAIL_COMBOS,
                UiNode::new(Role::Button, "Try combos")
                    .tip("See two spells side by side, fire them and take one over."),
            );
        }
        v.put(
            ids::BTN_CRAFT_CLEAR_SPELL,
            UiNode::new(
                Role::Button,
                match restore {
                    Some(UndoSpell::Swap) => "Undo swap",
                    Some(UndoSpell::Combo) => "Undo combo",
                    Some(UndoSpell::Clear) => "Undo clear",
                    Some(UndoSpell::Rune) => "Undo rune",
                    None => "Clear spell",
                },
            )
            .on(undo || !rail.is_empty())
            .tip(
                if matches!(restore, Some(UndoSpell::Combo | UndoSpell::Swap)) {
                    "Restore your spell from before the comparison."
                } else if matches!(restore, Some(UndoSpell::Rune)) {
                    "Take the new rune out again."
                } else if undo {
                    "Restore the spell you cleared."
                } else {
                    "Remove all runes from this spell. Undo before the next edit."
                },
            ),
        );
        let t = &self.cat.tables;
        let targets = sim::rune_targets(t, rail);
        let slots = rail::groups(t, rail);
        let stages = tuning::stages(t, rail, &targets);
        let ctx = context::Context {
            t,
            rail,
            targets: &targets,
            active: sim::rune_activity(t, rail),
        };
        let opening = rail::launch_readout(t, rail, &targets);
        let modern = t.modules.iter().any(|m| m.id == "ball");
        let len = rail::window_len(t, &slots);
        let visible = self.visible_len(len);
        let start = f.start.min(len - visible);
        if len > visible {
            v.put(
                ids::BTN_CRAFT_RAIL_PREV,
                UiNode::new(Role::Button, "<")
                    .on(start > 0)
                    .tip("Show previous runes"),
            );
            v.put(
                ids::BTN_CRAFT_RAIL_NEXT,
                UiNode::new(Role::Button, ">")
                    .on(start + visible < len)
                    .tip("Show next runes"),
            );
        }
        if f.slot.is_some() && slots.len() > 1 {
            for (id, label, right, tip) in [
                (
                    ids::BTN_CRAFT_MOVE_LEFT,
                    "< Move",
                    false,
                    "Move this rune one place left. Key: Left arrow.",
                ),
                (
                    ids::BTN_CRAFT_MOVE_RIGHT,
                    "Move >",
                    true,
                    "Move this rune one place right. Key: Right arrow.",
                ),
            ] {
                v.put(
                    id,
                    UiNode::new(Role::Button, label)
                        .on(self.step_target(right).is_some())
                        .tip(tip),
                );
            }
        }
        // One open end shows where to append. The number of visible
        // cards is independent from the maximum transport length.
        let coat = ctx.coating();
        for ordinal in start..start + visible {
            let s = slots.get(ordinal).map_or(rail.len(), |g| g.start);
            let target = targets.get(s).copied().flatten();
            let r = rail.get(s);
            let mod_props = r.and_then(|r| self.cat.tables.modules.get(usize::from(r.module)));
            let label = mod_props.map_or("(empty)".to_owned(), |m| rail::label(&m.id));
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
                .on(r.is_some() || modern)
                .sel(f.slot == Some(s as u8))
                .err(bad_here.then(|| "invalid placement".to_owned()));
            if r.is_none() && modern {
                n = n.tip("Drop a rune here to add it at the end.");
            } else if r.is_some() && target.is_none() {
                n = n.val("Idle");
            } else if let Some(mat) = mat {
                n = n.val(mat);
            }
            if let Some(m) = mod_props {
                if target.map(usize::from) == Some(s)
                    && let Some(effective) = ctx.base_material(s)
                {
                    n = n.val(effective);
                }
                let mut tip = rune_tooltip(m, target.is_none());
                if let Some(owner) = target.map(usize::from) {
                    if !ctx.describe(&mut tip, m, owner, Some(s)) {
                        n = n.val("Idle");
                    }
                } else if modern {
                    tip.summary = match m.kind {
                        ModuleKind::Trigger(_) => "Place this trigger between two emitters.".into(),
                        _ => "Place this rune after an emitter. Idle runes cost nothing.".into(),
                    };
                }
                if m.id == "on_bounce"
                    && let Some(event) = rail::bounce(t, rail, &targets, s)
                {
                    tip.summary = match event {
                        rail::Bounce::Link(when) => format!("{when}, release the next emission."),
                        rail::Bounce::Missing(hint) => hint.to_owned(),
                        rail::Bounce::Split(message) => {
                            format!("{message}. Children inherit remaining bounces.")
                        }
                    };
                }
                if let Some((index, detail)) = &opening
                    && target == Some(*index)
                    && (matches!(m.kind, ModuleKind::Delivery(_)) || rail::enhancement(&m.id))
                {
                    tip.summary.push_str(&format!(" {detail}."));
                }
                if rail::enhancement(&m.id) || split::is_level(&m.id) {
                    let total = slots[ordinal].len();
                    let levels = slots[ordinal].clone().filter(|&i| ctx.active[i]).count();
                    tip.chips[1] = crate::fmt_pts(levels as u16 * u16::from(m.pts));
                    if split::is_level(&m.id)
                        && let Some(value) = split::value(t, rail, s)
                    {
                        tip.chips.push(value.clone());
                        n = n.val(value);
                    } else {
                        tip.chips.push(format!("Level {levels}"));
                    }
                    if levels > 0
                        && levels < total
                        && let Some(reason) =
                            slots[ordinal].clone().find_map(|i| ctx.idle_reason(i))
                    {
                        tip.chips.push(format!("{} idle", total - levels));
                        tip.summary.push_str(&format!(" {reason}"));
                    }
                    tip.summary.push_str(
                        " Use + or − for one level. Double-click or double-tap to remove the stack.",
                    );
                }
                if let Some(raw) = target.map(usize::from).filter(|&i| i != s)
                    && let Some(receiver) = rail.get(raw)
                {
                    let name = rail::label(rail::id(t, receiver));
                    if m.id == "carry" {
                        n.label = rail::carry_name(rail::id(t, receiver)).into();
                    }
                    let index = slots
                        .iter()
                        .position(|g| g.start == raw)
                        .map_or(1, |i| i + 1);
                    tip.chips.push(format!(
                        "{} · #{index} {name}",
                        if matches!(m.kind, ModuleKind::Trigger(_)) {
                            "From"
                        } else {
                            "On"
                        }
                    ));
                    if fuse::is_fuse(&m.id)
                        && let Some(delay) = fuse::delay(t, rail, raw)
                    {
                        n = n.val(delay);
                    } else if m.id == "when_near"
                        && let Some(radius) = sim::near_radius(t, rail, raw)
                    {
                        n = n.val(format!("{radius} px"));
                    } else if m.id == "duration_up"
                        && let Some(delay) = fuse::delay(t, rail, raw)
                    {
                        n = n.val(format!("Fuse {delay}"));
                    } else if m.id == "cooldown_up" && ctx.active[s] {
                        n = n.val(super::hud::live_seconds(sim::spell_cooldown_ticks(t, rail)));
                    } else if rail::enhancement(&m.id) && n.value.as_deref() != Some("Idle") {
                        let count = ctx.active_level(raw, &m.id);
                        n = n.val(rail::bonus(&m.id, count));
                    } else if n.value.is_none() {
                        n = n.val(format!("#{index} {name}"));
                    }
                }
                if modern {
                    tip.chips.push(format!("Stage {}", stages[s]));
                    if !ctx.active[s] {
                        n = n.val("Idle");
                        tip.chips[1] = crate::fmt_pts(0);
                        if let Some(reason) = ctx.idle_reason(s) {
                            tip.summary = format!("Idle · 0 pts. {reason}");
                        }
                    }
                }
                if let Some(h) = ctx.hazard(s, coat) {
                    h.add_chips(&mut tip.chips);
                }
                n.tooltip = Some(tip);
            }
            v.fam(ids::SLOT_CRAFT_RUNE, ordinal, n);
        }
        for (i, name) in FILTERS.iter().enumerate() {
            v.named(
                ids::FILTER_CRAFT_CATEGORY,
                name,
                UiNode::new(
                    Role::Tab,
                    ["All", "Emitters", "Modifiers", "Triggers", "Enhancements"][i],
                )
                .sel(usize::from(f.filter) == i),
            );
        }
        let full = rail.len() >= SPELL_MAX_MODULES;
        let (cost, cooldown_fee) = sim::spell_points_and_cooldown_fee(t, rail);
        let rest = sim::spell_cooldown_turns(t, rail);
        let emitters = (rail.iter())
            .filter(|r| {
                let m = t.modules.get(usize::from(r.module));
                m.is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
            })
            .count();
        let mut candidate = rail.to_vec();
        for (index, m) in t.modules.iter().enumerate() {
            if modern && !crate::workshop_card(m) {
                continue;
            }
            let cat_ok = match f.filter {
                1 => matches!(m.kind, ModuleKind::Delivery(_)),
                2 => m.kind == ModuleKind::Modifier && !rail::enhancement(&m.id),
                3 => matches!(m.kind, ModuleKind::Trigger(_)),
                4 => rail::enhancement(&m.id),
                _ => true,
            };
            if !cat_ok {
                continue;
            }
            let end = self.landing(rail, m.kind);
            let replacement = modern
                .then(|| choices::replacement(t, rail, &targets, m, end))
                .flatten();
            let next = ModuleRef {
                module: index as u8,
                material: m.materials.first().copied(),
            };
            let (total, next_fee, next_rest) = if replacement.is_some() {
                (cost, cooldown_fee, rest)
            } else {
                let dest = choices::before_split(t, &rail[..end], m).unwrap_or(end);
                candidate.insert(dest, next);
                let (total, fee) = sim::spell_points_and_cooldown_fee(t, &candidate);
                let rest = sim::spell_cooldown_turns(t, &candidate);
                candidate.remove(dest);
                (total, fee, rest)
            };
            let price = i32::from(total) - i32::from(cost);
            let group = variants::group(&m.id).filter(|_| modern);
            let title = group.map_or_else(|| rail::label(&m.id), |v| v.name.to_owned());
            let mut card = UiNode::new(Role::Card, &title)
                .on(!full || replacement.is_some())
                .val(price.to_string());
            let mut tooltip = rune_tooltip(m, false);
            tooltip.chips[1] = if price < 0 {
                format!("Refund {}", crate::fmt_pts((-price) as u16))
            } else {
                crate::fmt_pts(price as u16)
            };
            if let Some(g) = group {
                tooltip.title = title;
                tooltip.summary = g.summary.into();
                tooltip.chips.truncate(2);
                tooltip.chips.push(format!("{} choices", g.options.len()));
            }
            if replacement.is_some() {
                tooltip.chips.push("Edit choice".into());
            }
            if modern && let Some(owner) = ctx.tap_target(m, end) {
                ctx.describe(&mut tooltip, m, owner, None);
                tooltip
                    .chips
                    .push(format!("On {}", rail::label(rail::id(t, &rail[owner]))));
            }
            // The price of a further emitter is its own and a part for being one more.
            let alone = i32::from(sim::spell_points(t, &[next]));
            if modern && matches!(m.kind, ModuleKind::Delivery(_)) && emitters > 0 && price > alone
            {
                let which = match emitters {
                    1 => "second",
                    2 => "third",
                    _ => "further",
                };
                let more = price - alone;
                tooltip.chips.insert(2, format!("+{more} {which} emitter"));
            }
            if let Some(wait) = super::comparison::new_wait(rest, next_rest).filter(|_| modern) {
                tooltip.chips.push(wait);
            }
            if let Some(reason) = tuning::cooldown_note(&m.id, cooldown_fee, next_fee) {
                tooltip.summary = format!("{reason} {}", tooltip.summary);
            }
            card.tooltip = Some(tooltip);
            v.named(ids::CARD_CRAFT_RUNE, &slug(&m.id), card);
        }
        if let Some(card) = f.asked.as_ref().and_then(|id| v.nodes.get(id))
            && card.enabled
        {
            let what = format!("Put {} into this spell", card.label);
            v.put(
                ids::BTN_CRAFT_ADD_RUNE,
                UiNode::new(Role::Button, "Add").tip(what),
            );
        }
        if let Some((m, _)) = self.selected_module()
            && modern
            && let Some(g) = variants::group(&m.id)
        {
            v.put(
                ids::SELECT_CRAFT_MAT_PARAM,
                UiNode::new(Role::Select, g.name)
                    .val(f.slot.map_or(m.id.as_str(), |i| {
                        split::effective_id(t, rail, usize::from(i))
                    }))
                    .tip(g.summary),
            );
        } else if let Some((m, r)) = self.selected_module()
            && !m.materials.is_empty()
            && !f
                .slot
                .is_some_and(|s| self.replaces_material(usize::from(s), rail, &targets))
        {
            let cur = r
                .material
                .and_then(|x| self.cat.tables.mat(x))
                .map_or(String::new(), |p| p.name.clone());
            let mut selector = UiNode::new(Role::Select, "Bound Material").val(cur.clone());
            if let Some(emitter) = self.element_picker() {
                selector = UiNode::new(
                    Role::Select,
                    if emitter == "gas" {
                        "Gas Element"
                    } else {
                        "Element"
                    },
                )
                .tip(format!(
                    "{}. Open the picker to change this element.",
                    crate::keywords::element_effect(emitter, &cur)
                ))
                .val(cur);
            }
            v.put(ids::SELECT_CRAFT_MAT_PARAM, selector);
        }
        if let Some((m, _)) = self.selected_module()
            && let Some(raw) = f.slot.map(usize::from)
        {
            if rail::enhancement(&m.id) || split::is_level(&m.id) {
                let active = ctx.active[raw];
                tuning::stepper(v, t, rail, raw, active);
            }
            if m.id == "create_terrain"
                && targets[raw]
                    .and_then(|i| rail.get(usize::from(i)))
                    .is_some_and(|r| matches!(rail::id(t, r), "line" | "ball"))
            {
                let mask = sim::terrain_stamp(t, rail, raw);
                let name = sim::STAMP_PRESETS
                    .into_iter()
                    .find(|p| p.1 == mask)
                    .map_or("Custom", |p| p.0);
                let room = rail.len() + 8 <= SPELL_MAX_MODULES
                    || rail
                        .get(raw + 1)
                        .is_some_and(|r| rail::id(t, r) == "stamp_row");
                v.put(
                    ids::BTN_CRAFT_SHAPE,
                    UiNode::new(Role::Button, format!("Shape · {name}"))
                        .on(room)
                        .tip("Choose a shape or draw one around the impact point."),
                );
            }
        }
        let spent = sim::book_points(t, &book);
        let remaining = sim::BOOK_MAX_PTS.saturating_sub(spent);
        v.put(
            ids::METER_CRAFT_SPELL_BUDGET,
            UiNode::new(Role::Meter, "Spell").val(crate::fmt_pts(cost))
                .tip("Each extra emitter costs 5 more points, plus 1 per extra incoming ray. Idle runes cost nothing."),
        );
        v.put(
            ids::METER_CRAFT_BOOK_BUDGET,
            UiNode::new(
                Role::Meter,
                if self.suggestion().is_some() {
                    "To spend"
                } else {
                    "Book left"
                },
            )
            .val(format!("{remaining} / {}", sim::BOOK_MAX_PTS))
            .err((spent > sim::BOOK_MAX_PTS).then(|| "Over budget".to_owned()))
            .tip(format!(
                "{} spent across this entire book.",
                crate::fmt_pts(spent)
            )),
        );
        let summary = if rail.is_empty() {
            "Start with Ball, Line, Gas, Liquid or Brush".to_owned()
        } else if modern
            && let Some(raw) = f.slot.map(usize::from)
            && let Some(r) = rail.get(raw)
            && let Some(reason) = ctx.idle_reason(raw)
        {
            format!("{} is idle · 0 pts. {reason}", rail::label(rail::id(t, r)))
        } else {
            cast_summary(t, rail, &targets)
        };
        let limit = if self.layout == crate::LayoutMode::CompactTouch {
            110
        } else {
            220
        };
        let brief = if summary.chars().count() > limit {
            format!("{}…", summary.chars().take(limit - 1).collect::<String>())
        } else {
            summary
        };
        // Beside an idle rune the reason for that matters more.
        let idle = f
            .slot
            .is_some_and(|raw| ctx.idle_reason(usize::from(raw)).is_some());
        let numbers = super::comparison::Comparison::read(t, rail);
        let mut chips = numbers.chips();
        if !idle && let Some(Some(pair)) = pairs.get(usize::from(f.spell)) {
            chips.push((*pair).into());
        }
        v.put(
            ids::READOUT_CRAFT_SPELL_STATS,
            UiNode::new(Role::Readout, brief).val(wait_label(t, rail)).tip_full(
                self.cat.display_spell_name(&book, f.spell),
                format!(
                    "Hits and blasts each include all rays. Blasts weaken at the edge. Follow-ups must trigger. Twice a second, only the strongest hit of each damage type counts.{}",
                    numbers.throw_note().map_or(String::new(), |note| format!(" {note}"))
                ),
                chips,
                std::iter::empty::<&str>(),
            ),
        );
        if let Some(often) = casts_a_match(sim::spell_cooldown_turns(t, rail)).filter(|_| !idle) {
            let shorter = self
                .shorter_wait(rail)
                .map(|pts| format!(" · Cooldown −1: {}", crate::fmt_pts(pts)));
            v.put(
                ids::READOUT_CRAFT_WAIT_NOTE,
                UiNode::new(
                    Role::Readout,
                    format!("{often}{}", shorter.unwrap_or_default()),
                )
                .tip("Most players get three to six turns in a match played in turns. Each Cooldown −1 shortens the wait."),
            );
        }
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
        ModuleKind::Delivery(_) => "EMITTER",
        ModuleKind::Trigger(_) => "TRIGGER",
        ModuleKind::Modifier if rail::enhancement(&m.id) => "ENHANCEMENT",
        ModuleKind::Modifier => "MODIFIER",
    };
    let (summary, kws) = crate::keywords::module_summary(&m.id);
    let mut chips = vec![role_badge.to_owned(), crate::fmt_pts(u16::from(m.pts))];
    if !split::is_level(&m.id)
        && let Some(fan) = fan_label(m)
    {
        chips.push(fan);
    }
    if idle {
        chips.push("Idle".to_owned());
    }
    if !m.materials.is_empty() {
        chips.push("Binds material".to_owned());
    }
    let keywords = kws
        .iter()
        .filter(|&&k| !matches!(k, "Apex" | "Ultimate"))
        .map(|s| (*s).to_owned())
        .collect();
    crate::Tooltip {
        title: rail::label(&m.id),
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

    pub(super) fn workshop() -> UiModel {
        let mut cat = Catalog::stub();
        let set = content::load(&content::builtin::files()).unwrap();
        let tables = content::compile(&set).unwrap();
        cat.presets = content::starter::books(&tables)
            .unwrap()
            .into_iter()
            .map(|(b, _)| b)
            .collect();
        cat.tables = Arc::new(tables);
        let mut m = UiModel::new(Arc::new(cat), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        assert!(m.view().nodes[&ids::TAB_CRAFT_BOOK.at(0).unwrap()].selected);
        m.update(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        assert_eq!(
            m.view().nodes[&ids::SLOT_CRAFT_RUNE.at(0).unwrap()].label,
            "Ball"
        );
        assert_eq!(sim::book_points(&m.cat.tables, m.forge_preview().0), 36);
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        m
    }

    /// "Remove runes from any spell", said the error, and none of the seven tabs said what its spell costs.
    #[test]
    fn every_tab_shows_its_points_while_the_book_is_over_budget() {
        let mut m = workshop();
        m.update(UiAction::Click(ids::TAB_CRAFT_BOOK.at(0).unwrap()));
        let tabs = |m: &UiModel| -> Vec<Option<String>> {
            let v = m.view();
            (ids::TAB_CRAFT_SPELL.all().iter())
                .map(|id| v.nodes[id].value.clone())
                .collect()
        };
        let error = ids::ERR_CRAFT_BUDGET.id();
        let spent = |m: &UiModel| sim::book_points(&m.cat.tables, m.forge_preview().0);
        assert_eq!(spent(&m), sim::BOOK_MAX_PTS);
        assert!(tabs(&m).iter().all(Option::is_none), "a full book fits");

        m.update(UiAction::Click(
            ids::CARD_CRAFT_RUNE.named("explosive").unwrap(),
        ));
        let over = spent(&m) - sim::BOOK_MAX_PTS;
        assert!(over > 0);
        let said = m.view().nodes[&error].error_text.clone().unwrap();
        let start = format!("Over budget by {}.", crate::fmt_pts(over));
        assert!(said.starts_with(&start) && said.contains("tab"), "{said}");
        let book = m.forge_preview().0.clone();
        let want: Vec<_> = (book.spells.iter().chain(&book.ultimates))
            .map(|s| Some(crate::fmt_pts(sim::spell_points(&m.cat.tables, &s.0))))
            .collect();
        assert_eq!(tabs(&m), want);
        let sum: u16 = (tabs(&m).iter().flatten())
            .map(|v| v.split(' ').next().unwrap().parse::<u16>().unwrap())
            .sum();
        assert_eq!(sum, spent(&m), "the tabs add up to the book");

        // Gone with the points, whichever spell gave them.
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(6).unwrap()));
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert!(!m.view().nodes.contains_key(&error));
        assert!(tabs(&m).iter().all(Option::is_none));
    }

    #[test]
    fn mist_pairs_follow_the_draft_and_both_cards() {
        use super::{BOLT, MIST, spell_pair_hint};
        let mut m = workshop();
        let tab = |slot: usize| ids::TAB_CRAFT_SPELL.at(slot as u16).unwrap();
        let stats = ids::READOUT_CRAFT_SPELL_STATS.id();
        for (book, pairs) in [
            ("Zephyr", &[(0, MIST), (3, BOLT)][..]),
            (
                "Volta",
                &[(2, BOLT), (3, BOLT), (4, MIST), (5, BOLT), (6, BOLT)][..],
            ),
        ] {
            let index = m.cat.presets.iter().position(|b| b.name == book).unwrap();
            m.update(UiAction::Click(
                ids::TAB_CRAFT_BOOK.at(index as u16).unwrap(),
            ));
            assert_eq!(m.forge_preview().0.name, book);
            for slot in 0..sim::SLOTS {
                m.update(UiAction::Click(tab(slot)));
                let view = m.view();
                let want = pairs.iter().find(|(i, _)| *i == slot).map(|(_, s)| *s);
                for id in [tab(slot), stats.clone()] {
                    assert_eq!(spell_pair_hint(&view.nodes[&id]), want, "{book} {slot}");
                }
            }
        }
        // Clearing Volta's only source of mist retires all four tips.
        m.update(UiAction::Click(tab(4)));
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        let view = m.view();
        assert!((0..sim::SLOTS).all(|slot| spell_pair_hint(&view.nodes[&tab(slot)]).is_none()));
    }

    #[test]
    fn an_idle_rune_keeps_its_explanation_above_a_live_tip() {
        use super::{BOLT, spell_pair_hint};
        let mut m = workshop();
        let t = m.cat.tables.clone();
        m.edit_book().spells[0] =
            content::starter::recipe(&t, 0, "line element:Electricity bounce").unwrap();
        m.edit_book().spells[1] =
            content::starter::recipe(&t, 1, "gas element:Electricity").unwrap();
        m.forge.slot = Some(2);
        m.bump_view();
        let view = m.view();
        let card = &view.nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()];
        assert!(card.label.contains("idle"), "{}", card.label);
        assert!(spell_pair_hint(card).is_none());
        assert_eq!(
            spell_pair_hint(&view.nodes[&ids::TAB_CRAFT_SPELL.at(0).unwrap()]),
            Some(BOLT)
        );
    }

    #[test]
    fn mist_pairs_need_two_different_active_shortcuts() {
        use super::{BOLT, BOTH, MIST, pair_hints};
        let m = workshop();
        let t = &m.cat.tables;
        let recipe = |s: &str| content::starter::recipe(t, 0, s).unwrap();
        let mut book = m.forge_preview().0.clone();
        let mist = "gas element:Electricity";
        let both = "ball element:Electricity on_impact gas element:Electricity";
        book.spells[0] = recipe(both);
        assert_eq!(pair_hints(t, &book), [None; sim::SLOTS]);
        *book.slot_mut(6).unwrap().0 = recipe(both);
        let hints = pair_hints(t, &book);
        assert_eq!([hints[0], hints[6]], [Some(BOTH); 2]);
        book.spells[0] = recipe(mist);
        for other in [
            mist,
            "line",
            "ball element:Electricity element:Ice",
            "line bounce on_expire ball element:Electricity",
        ] {
            *book.slot_mut(6).unwrap().0 = recipe(other);
            assert_eq!(pair_hints(t, &book), [None; sim::SLOTS], "{other}");
        }
        for emitter in [
            "line",
            "ball",
            "brush:Stone",
            "liquid:Water",
            "ball on_impact line",
        ] {
            *book.slot_mut(6).unwrap().0 = recipe(&format!("{emitter} element:Electricity"));
            let hints = pair_hints(t, &book);
            assert_eq!([hints[0], hints[6]], [Some(MIST), Some(BOLT)], "{emitter}");
        }
    }

    #[test]
    fn visible_modifier_budget_and_adaptive_hints_follow_the_actual_target() {
        let mut m = workshop();
        let card = |id| ids::CARD_CRAFT_RUNE.named(id).unwrap();
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        let view = m.view();
        assert_eq!(
            view.nodes
                .values()
                .filter(|n| n.role == crate::Role::Card)
                .count(),
            36
        );
        for m in &m.cat.tables.modules {
            assert_eq!(
                view.nodes
                    .contains_key(&ids::CARD_CRAFT_RUNE.named(&m.id).unwrap()),
                crate::workshop_card(m),
                "{}",
                m.id
            );
        }
        for old in [
            "bouncy",
            "abyssal_homing",
            "abyssal_drill",
            "digging_aura",
            "burrow_mole",
            "vortex_core",
            "brimstone_wake",
            "stamp_row",
            "miasma",
            "aether",
            "brine",
            "steam",
            "lightning",
            "cryo",
            "twin_fork",
            "triple_cast",
            "cluster_nova",
            "starburst_ring",
            "proximity",
            "shed_echo",
            "split_ring",
        ] {
            assert!(!view.nodes.contains_key(&card(old)));
        }
        for new in [
            "transmute",
            "shatter",
            "sticky",
            "homing_drift",
            "when_near",
            "on_expire",
            "bounce",
            "split",
        ] {
            assert!(view.nodes.contains_key(&card(new)));
        }
        m.update(UiAction::Click(card("line")));
        assert!(
            m.view().nodes[&card("sticky")]
                .tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains("Needs a Ball")
        );
        m.update(UiAction::Click(card("sticky")));
        assert_eq!(m.view().nodes[&slot(1)].value.as_deref(), Some("Idle"));
        assert!(
            m.view().nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()]
                .label
                .contains("Needs a Ball")
        );
        m.update(UiAction::Click(card("ball")));
        m.update(UiAction::Drag {
            from: slot(1),
            to: slot(2),
        });
        assert!(
            !m.view().nodes[&slot(2)]
                .tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains("Needs a Ball")
        );
        assert!(
            m.view().nodes[&card("on_impact")]
                .tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains("attached")
        );
        m.update(UiAction::Click(card("on_impact")));
        m.update(UiAction::Click(card("gas")));
        assert!(
            m.view().nodes[&card("dig")]
                .tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains("Erode")
        );
        let view = m.view();
        let dormant = &view.nodes[&slot(2)];
        assert_eq!(dormant.value.as_deref(), Some("Idle"));
        let hint = &dormant.tooltip.as_ref().unwrap().summary;
        assert!(hint.contains("0 pts") && hint.contains("Fuse"), "{hint}");
        assert!(
            !view.nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()]
                .label
                .contains("When the stuck Ball detonates")
        );
    }

    #[test]
    fn toolbar_review_desktop_ignores_saved_phone_folds() {
        let mut m = workshop();
        let more = ids::SELECT_CRAFT_MORE.id();
        let before = m.view().nodes;
        m.set_layout(crate::LayoutMode::CompactTouch);
        m.fold_tools(4);
        assert!(m.view().nodes.contains_key(&more));
        m.set_layout(crate::LayoutMode::Desktop);
        let now = m.view().nodes;
        assert!(!now.contains_key(&more));
        assert_eq!(
            before.keys().collect::<Vec<_>>(),
            now.keys().collect::<Vec<_>>()
        );
        for (id, _) in super::FOLDING {
            let id = id.id();
            assert_eq!(before[&id].enabled, now[&id].enabled);
            assert_eq!(before[&id].label, now[&id].label);
        }
    }

    #[test]
    fn toolbar_review_reset_key_still_works_when_reset_is_folded() {
        let mut m = workshop();
        m.set_layout(crate::LayoutMode::CompactTouch);
        for count in [0, 3, 4] {
            m.fold_tools(count);
            let effects = m.update(UiAction::Key("KeyR".into()));
            assert!(
                matches!(
                    effects.as_slice(),
                    [UiEffect::Testbox(crate::TestboxOp::Reset)]
                ),
                "folded {count}"
            );
        }
    }

    #[test]
    fn toolbar_review_export_is_rechecked_and_invisible_selects_do_nothing() {
        let mut m = workshop();
        let more = ids::SELECT_CRAFT_MORE.id();
        let pick = |m: &mut UiModel, name: &str| {
            m.update(UiAction::Select {
                id: more.clone(),
                option: name.into(),
            })
        };
        m.fold_tools(4);
        assert!(pick(&mut m, "Import").is_empty());
        assert!(m.modals().is_empty());
        m.set_layout(crate::LayoutMode::CompactTouch);
        assert!(m.options(&more).contains(&("Export".into(), true)));
        m.fold_tools(3);
        assert!(pick(&mut m, "Reset").is_empty());
        m.fold_tools(0);
        assert!(pick(&mut m, "Import").is_empty());
        assert!(m.modals().is_empty());
        m.fold_tools(4);
        while sim::validate_spellbook(&m.cat.tables, &m.active_book()).is_ok() {
            add_runes(&mut m, &["ball"]);
        }
        assert!(m.options(&more).contains(&("Export".into(), false)));
        assert!(pick(&mut m, "Export").is_empty());
        assert!(m.modals().is_empty());
    }

    #[test]
    fn a_narrow_phones_tools_behind_one_button_all_work() {
        let more = ids::SELECT_CRAFT_MORE.id();
        let mut m = workshop();
        m.fold_tools(3);
        assert!(!m.view().nodes.contains_key(&more), "desktop has room");
        m.set_layout(crate::LayoutMode::CompactTouch);
        let nodes = m.view().nodes;
        assert!(nodes.contains_key(&more));
        for id in [ids::BTN_CRAFT_CANCEL, ids::BTN_CRAFT_SAVE_BACK] {
            assert!(nodes[&id.id()].enabled);
        }
        for (id, name) in super::FOLDING {
            for count in 1..=super::FOLDING.len() {
                m.fold_tools(count);
                let options: Vec<_> = m.options(&more).into_iter().map(|o| o.0).collect();
                let folded = options.iter().any(|o| o == name);
                assert_ne!(
                    m.view().nodes.contains_key(&id.id()),
                    folded,
                    "{name} {count}"
                );
            }
        }
        m.fold_tools(4);
        let pick = |m: &mut UiModel, name: &str| {
            m.update(UiAction::Select {
                id: ids::SELECT_CRAFT_MORE.id(),
                option: name.into(),
            })
        };
        assert!(
            pick(&mut m, "Export")
                .iter()
                .all(|e| !matches!(e, UiEffect::Storage(_)))
        );
        assert_eq!(m.modals(), &[Modal::ShareCode]);
        m.modals.clear();
        pick(&mut m, "Import");
        assert_eq!(m.modals(), &[Modal::ImportCode]);
        m.modals.clear();
        assert!(
            !pick(&mut m, "Reset").is_empty(),
            "the practice target starts over"
        );
        let key = m.update(UiAction::Key("KeyR".into()));
        assert!(!key.is_empty(), "so does its key");
        for (id, name) in super::FOLDING {
            assert!(m.update(UiAction::Click(id.id())).is_empty(), "{name}");
            assert!(
                m.modals().is_empty() && m.combo().is_none(),
                "{name} is not on the screen"
            );
        }
        pick(&mut m, "Combos");
        assert!(m.combo().is_some());
    }

    #[test]
    fn a_book_with_a_fault_cannot_be_exported_from_the_list_either() {
        let mut m = workshop();
        m.set_layout(crate::LayoutMode::CompactTouch);
        m.fold_tools(3);
        while sim::validate_spellbook(&m.cat.tables, &m.active_book()).is_ok() {
            add_runes(&mut m, &["ball"]);
        }
        let more = ids::SELECT_CRAFT_MORE.id();
        assert!(m.options(&more).contains(&("Export".into(), false)));
        m.update(UiAction::Select {
            id: more,
            option: "Export".into(),
        });
        assert!(m.modals().is_empty());
    }

    #[test]
    fn add_puts_a_rune_in_once_at_the_selected_group_and_never_beyond_the_limit() {
        let mut m = workshop();
        add_runes(&mut m, &["ball", "on_impact", "gas"]);
        let card = ids::CARD_CRAFT_RUNE.named("bounce").unwrap();
        m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(0).unwrap()));
        let mut expected = m.clone();
        expected.update(UiAction::Click(card.clone()));
        m.update(UiAction::Inspect(Some(card.clone())));
        for _ in 0..3 {
            m.update(UiAction::Click(ids::BTN_CRAFT_ADD_RUNE.id()));
        }
        assert_eq!(rail_names(&m), rail_names(&expected));
        assert_eq!(rail_names(&m), ["ball", "bounce", "on_impact", "gas"]);
        let mut m = workshop();
        add_runes(&mut m, &["ball"]);
        let b = m.edit_book();
        let r = b.spells[0].0[0];
        b.spells[0].0.resize(sim::SPELL_MAX_MODULES - 1, r);
        m.update(UiAction::Inspect(Some(card.clone())));
        m.update(UiAction::Click(ids::BTN_CRAFT_ADD_RUNE.id()));
        assert_eq!(rail_names(&m).len(), sim::SPELL_MAX_MODULES);
        m.update(UiAction::Inspect(Some(card)));
        assert!(m.asked_card().is_none());
        assert!(!m.view().nodes.contains_key(&ids::BTN_CRAFT_ADD_RUNE.id()));
        m.update(UiAction::Click(ids::BTN_CRAFT_ADD_RUNE.id()));
        assert_eq!(rail_names(&m).len(), sim::SPELL_MAX_MODULES);
        assert!(!m.view().nodes[&ids::BTN_CRAFT_SAVE_BACK.id()].enabled);
    }

    #[test]
    fn a_narrow_phone_shows_fewer_groups_and_still_reaches_the_last() {
        let mut m = workshop();
        m.set_layout(crate::LayoutMode::CompactTouch);
        m.set_rail_room(5);
        let shown = |m: &UiModel| {
            let v = m.view();
            (0..32)
                .filter(|&i| v.nodes.contains_key(&ids::SLOT_CRAFT_RUNE.at(i).unwrap()))
                .collect::<Vec<_>>()
        };
        // Both arrows are as wide as two groups, so six and the open end still fit without them.
        add_runes(&mut m, &LONG[..6]);
        assert_eq!(shown(&m), [0, 1, 2, 3, 4, 5, 6]);
        add_runes(&mut m, &LONG[6..7]);
        assert_eq!(shown(&m), [3, 4, 5, 6, 7]);
        m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_PREV.id()));
        assert_eq!(shown(&m), [0, 1, 2, 3, 4]);
        m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_NEXT.id()));
        assert_eq!(shown(&m), [3, 4, 5, 6, 7]);
        // Turned to a wider place and back: the rune in hand stays in view.
        m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(3).unwrap()));
        for room in [9, 4, 1, 5] {
            m.set_rail_room(room);
            assert!(shown(&m).contains(&3), "{room}: {:?}", shown(&m));
        }
        // With room for a single one, that is the selected rune, and the arrows still go on.
        m.set_rail_room(0);
        assert_eq!(shown(&m), [3]);
        m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_NEXT.id()));
        while m.view().nodes[&ids::BTN_CRAFT_RAIL_NEXT.id()].enabled {
            m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_NEXT.id()));
        }
        m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_PREV.id()));
        m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(6).unwrap()));
        m.set_rail_room(2);
        assert_eq!(shown(&m), [6, 7]);
        m.set_rail_room(1);
        assert_eq!(shown(&m), [6], "the last rune, not the open end");
        m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_PREV.id()));
        let mut seen = shown(&m);
        while m.view().nodes[&ids::BTN_CRAFT_RAIL_NEXT.id()].enabled {
            m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_NEXT.id()));
            assert_ne!(shown(&m), seen);
            seen = shown(&m);
        }
        assert_eq!(seen, [7]);
    }

    #[test]
    fn a_selected_rune_stays_in_view_when_the_layout_changes() {
        let mut m = workshop();
        add_runes(&mut m, &LONG[..8]);
        for at in [0, 7] {
            m.set_layout(crate::LayoutMode::Desktop);
            let slot = ids::SLOT_CRAFT_RUNE.at(at).unwrap();
            m.update(UiAction::Click(slot.clone()));
            for layout in [crate::LayoutMode::CompactTouch, crate::LayoutMode::Desktop] {
                m.set_layout(layout);
                assert!(m.view().nodes.contains_key(&slot), "{layout:?} {at}");
            }
        }
    }

    #[test]
    fn a_long_spell_shows_more_groups_and_pages_only_when_they_do_not_fit() {
        for (layout, most) in [
            (crate::LayoutMode::Desktop, 8),
            (crate::LayoutMode::CompactTouch, 6),
        ] {
            let mut m = workshop();
            m.set_layout(layout);
            let shown = |m: &UiModel| {
                let v = m.view();
                let slots =
                    (0..32).filter(|&i| v.nodes.contains_key(&ids::SLOT_CRAFT_RUNE.at(i).unwrap()));
                let first = slots.clone().next().unwrap();
                (
                    first,
                    slots.count(),
                    v.nodes.contains_key(&ids::BTN_CRAFT_RAIL_NEXT.id()),
                )
            };
            // Without arrows one more fits: every rune and the open end.
            for n in 1..=most {
                add_runes(&mut m, &LONG[n - 1..n]);
                assert_eq!(shown(&m), (0, n + 1, false), "{layout:?}");
            }
            add_runes(&mut m, &LONG[most..most + 1]);
            // The last page: the rune just added and the open end.
            assert_eq!(shown(&m), (2, most, true), "{layout:?}");
        }
    }

    /// Fifteen groups, no two alike next to each other.
    const LONG: [&str; 15] = [
        "ball",
        "bounce",
        "size_up",
        "on_bounce",
        "gas",
        "carry",
        "range_up",
        "on_impact",
        "line",
        "dig",
        "force_up",
        "on_expire",
        "ball",
        "homing_drift",
        "power_up",
    ];

    fn add_runes(m: &mut UiModel, names: &[&str]) {
        for name in names {
            m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(name).unwrap()));
        }
    }

    fn rail_names(m: &UiModel) -> Vec<String> {
        let (spell, _) = m.forge_preview().0.slot(m.forge.spell).unwrap();
        (spell
            .0
            .iter()
            .map(|r| super::rail::id(&m.cat.tables, r).to_owned()))
        .collect()
    }

    #[test]
    fn a_selected_rune_steps_along_a_long_spell_and_stays_in_view() {
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            let mut m = workshop();
            m.set_layout(layout);
            add_runes(&mut m, &LONG);
            let before = rail_names(&m);
            assert_eq!(before.len(), 15);
            let (left, right) = (
                ids::BTN_CRAFT_MOVE_LEFT.id(),
                ids::BTN_CRAFT_MOVE_RIGHT.id(),
            );
            for _ in 0..5 {
                m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_PREV.id()));
            }
            assert!(!m.view().nodes.contains_key(&left), "nothing is selected");
            m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(0).unwrap()));
            assert!(
                !m.view().nodes[&left].enabled,
                "the first rune cannot go left"
            );
            // To the end with the key, and back with the button.
            for at in 1..15 {
                m.update(UiAction::Key("ArrowRight".into()));
                let slot = &m.view().nodes[&ids::SLOT_CRAFT_RUNE.at(at).unwrap()];
                assert!(slot.selected && slot.label == "Ball", "{layout:?} at {at}");
            }
            assert!(
                !m.view().nodes[&right].enabled,
                "the last rune cannot go right"
            );
            m.update(UiAction::Key("ArrowRight".into()));
            let mut moved = before.clone();
            moved.rotate_left(1);
            assert_eq!(rail_names(&m), moved);
            for _ in 0..14 {
                m.update(UiAction::Click(left.clone()));
            }
            assert_eq!(rail_names(&m), before);
        }
    }

    #[test]
    fn phone_anvil_closes_swift_after_a_reorder_only() {
        let mut m = workshop();
        m.set_layout(crate::LayoutMode::CompactTouch);
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        add_runes(&mut m, &["ball", "element", "explosive"]);
        let first = ids::SLOT_CRAFT_RUNE.at(0).unwrap();
        let second = ids::SLOT_CRAFT_RUNE.at(1).unwrap();
        let mut wanted = rail_names(&m);
        m.update(UiAction::Click(ids::TAB_CRAFT_UTILITY.id()));
        m.update(UiAction::Drag {
            from: first.clone(),
            to: first.clone(),
        });
        assert!(m.forge.util_open);
        m.update(UiAction::Drag {
            from: first,
            to: second.clone(),
        });
        wanted.swap(0, 1);
        assert_eq!(rail_names(&m), wanted);
        assert!(m.view().nodes[&second].selected);
        assert!(!m.forge.util_open);
    }

    #[test]
    fn a_rune_that_is_selected_or_added_closes_the_swift_choices() {
        let open = |m: &UiModel| {
            let nodes = m.view().nodes;
            let swift = nodes
                .keys()
                .any(|id| id.as_str().starts_with("btn.craft.util."));
            (swift, nodes.contains_key(&ids::BTN_CRAFT_MOVE_LEFT.id()))
        };
        let mut m = workshop();
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        add_runes(&mut m, &["ball", "element"]);
        for id in [
            ids::SLOT_CRAFT_RUNE.at(0).unwrap(),
            ids::CARD_CRAFT_RUNE.named("size_up").unwrap(),
        ] {
            m.update(UiAction::Click(ids::TAB_CRAFT_UTILITY.id()));
            assert!(open(&m).0, "before {id}");
            m.update(UiAction::Click(id.clone()));
            assert_eq!(open(&m), (false, true), "after {id}");
        }
    }

    #[test]
    fn rail_review_change_layout_with_last_rune_selected() {
        let mut m = workshop();
        m.set_layout(crate::LayoutMode::Desktop);
        m.set_rail_room(12);
        add_runes(&mut m, &LONG[..8]);
        let id = ids::SLOT_CRAFT_RUNE.at(7).unwrap();
        assert!(m.view().nodes[&id].selected);
        m.set_layout(crate::LayoutMode::CompactTouch);
        m.set_rail_room(6);
        assert!(
            m.view().nodes.get(&id).is_some_and(|node| node.selected),
            "the last rune fell out of view on the phone"
        );
    }

    #[test]
    fn rail_review_resize_while_dragging_a_group() {
        let mut m = workshop();
        m.set_layout(crate::LayoutMode::CompactTouch);
        add_runes(&mut m, &LONG);
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        m.scroll_rail(-100);
        m.update(UiAction::Click(slot(0)));
        let mut expected = rail_names(&m);
        for room in [5, 4, 6, 2, 5] {
            m.scroll_rail(7);
            m.set_rail_room(room);
            assert_eq!(rail_names(&m), expected);
            assert!(m.view().nodes[&slot(0)].selected);
        }
        m.scroll_rail(100);
        m.update(UiAction::Drag {
            from: slot(0),
            to: slot(15),
        });
        expected.rotate_left(1);
        assert_eq!(rail_names(&m), expected);
    }

    #[test]
    fn the_rail_scrolls_under_a_dragged_rune_and_takes_it_at_the_far_end() {
        let mut m = workshop();
        add_runes(&mut m, &LONG);
        let before = rail_names(&m);
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        m.scroll_rail(-100);
        m.update(UiAction::Click(slot(0)));
        m.scroll_rail(3);
        let v = m.view();
        assert!(!v.nodes.contains_key(&slot(2)) && v.nodes.contains_key(&slot(3)));
        m.scroll_rail(100);
        assert_eq!(m.view().nodes[&slot(15)].label, "(empty)");
        // The rune came from a slot that is no longer shown.
        m.update(UiAction::Drag {
            from: slot(0),
            to: slot(15),
        });
        let mut moved = before.clone();
        moved.rotate_left(1);
        assert_eq!(rail_names(&m), moved);
        m.scroll_rail(-100);
        m.update(UiAction::Drag {
            from: slot(14),
            to: slot(0),
        });
        assert_eq!(rail_names(&m), before);
    }

    #[test]
    fn transformation_priority_and_last_gas_are_visible() {
        let mut m = workshop();
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        for id in ["line", "dig", "shatter", "transmute", "gas", "element"] {
            m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(id).unwrap()));
        }
        let snap = m.view();
        assert_eq!(snap.nodes[&slot(5)].value.as_deref(), Some("Acid"));
        let text = &snap.nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()].label;
        assert!(
            text.contains("Turn to Sand") && text.contains("Corrosive conducting fog"),
            "{text}"
        );
        assert!(!text.contains("Miasma") && !text.contains("Shatter") && !text.contains("Dig"));
        m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_PREV.id()));
        for n in [1, 2] {
            assert!(
                m.view().nodes[&slot(n)]
                    .tooltip
                    .as_ref()
                    .unwrap()
                    .summary
                    .contains("Transmute takes priority")
            );
        }
    }

    #[test]
    fn dock_cast_and_editor_quote_the_same_numbers_of_all_rays_and_both_clocks() {
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            let mut m = workshop();
            m.set_layout(layout);
            let t = m.cat.tables.clone();
            let mut check = |spec: &str, reach: &str, hit: u16, exploding: Option<usize>| {
                let spell = content::starter::recipe(&t, 0, spec).unwrap();
                let power = exploding.map(|i| sim::power_shares(&t, &spell.0, i).unwrap());
                let blast = power.map_or(0, |p| p.1.total);
                let all = if power.is_some_and(|p| p.1.rays > 1) {
                    "All rays: "
                } else {
                    ""
                };
                let cost = crate::fmt_pts(sim::spell_points(&t, &spell.0));
                let seconds =
                    crate::model::hud::live_seconds(sim::spell_cooldown_ticks(&t, &spell.0));
                let turns = sim::spell_cooldown_turns(&t, &spell.0);
                let clock = super::wait_label(&t, &spell.0);
                m.edit_book().spells[0] = spell;
                let nodes = m.view().nodes;
                let stats = &nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()];
                let chips = &stats.tooltip.as_ref().unwrap().chips;
                assert_eq!(stats.value.as_ref(), Some(&clock));
                for s in [
                    cost.clone(),
                    clock,
                    // Several emitters say who hits: `several_emitters_say_who_hits`.
                    match spec
                        .split(' ')
                        .filter(|r| ["ball", "line"].contains(r))
                        .count()
                    {
                        0 | 1 if blast > 0 => format!("{all}Peak hit {hit} · Blast {blast}"),
                        0 | 1 => format!("{all}Peak hit {hit}"),
                        _ => chips
                            .iter()
                            .find(|c| c.contains(&format!(" hits {hit}")))
                            .unwrap()
                            .clone(),
                    },
                    reach.into(),
                ] {
                    assert!(chips.contains(&s), "{spec}: {chips:?} missing {s}");
                }
                let old = m.screen;
                m.screen = Screen::Match { sandbox: true };
                for live in [false, true] {
                    m.hud.facts.live = live.then(|| crate::HudLive {
                        lives: 4,
                        ..Default::default()
                    });
                    let dock = &m.view().nodes[&ids::BTN_HUD_SPELL.at(0).unwrap()];
                    assert!(dock.tooltip.as_ref().unwrap().chips.starts_with(chips));
                    let line = m.hud_cast_stats().unwrap();
                    if layout == crate::LayoutMode::CompactTouch {
                        assert!(line.starts_with(&format!("{cost} · Hit {hit}")), "{line}");
                        assert!(
                            line.ends_with(reach.split_whitespace().last().unwrap()),
                            "{line}"
                        );
                    }
                    let turn_value = if turns == 0 {
                        "Every turn".into()
                    } else {
                        super::super::comparison::every(turns)
                    };
                    for v in [
                        &seconds,
                        &cost,
                        &turn_value,
                        &format!("Hit {hit}"),
                        &(if blast > 0 {
                            format!("Blast {blast}")
                        } else {
                            String::new()
                        }),
                        reach.split_whitespace().last().unwrap(),
                    ] {
                        assert!(line.contains(v), "{line} misses {v}");
                    }
                }
                m.screen = old;
            };
            check("ball size_up", "Ball radius 3.6px", 14, None);
            check(
                // Two rays: 16 and 21 between them, and half of a wave of 32 px each.
                "ball split explosive size_up power_up cooldown_up",
                "Wave radius 16px",
                16,
                Some(0),
            );
            check(
                "ball on_impact line explosive power_up power_up",
                "Wave radius 29px",
                16,
                Some(2),
            );
            check("line range_up bounce", "Reach 126px", 12, None);
            check("ball dig range_up", "Dig 76px", 14, None);
            check("gas", "Reach 116px", 0, None);
        }
    }

    #[test]
    fn workshop_diagnostics_match_rail_conflicts_and_keep_bore_payloads() {
        let m = workshop();
        let warn = |names: &[&str]| {
            let rail = names
                .iter()
                .map(|name| {
                    let module = m.cat.module(name).unwrap();
                    sim::ModuleRef {
                        module,
                        material: m.cat.tables.modules[usize::from(module)]
                            .materials
                            .first()
                            .copied(),
                    }
                })
                .collect::<Vec<_>>();
            crate::workshop_warnings(&m.cat.tables, &rail)
        };
        let issues = warn(&[
            "line",
            "range_up",
            "range_up",
            "dig",
            "shatter",
            "transmute",
            "gas",
            "brine",
            "miasma",
        ]);
        assert_eq!(issues.len(), 3);
        assert!(issues[0].contains("Rune 3 (Dig)") && issues[0].contains("Transmute"));
        assert!(issues[1].contains("Shatter") && issues[2].contains("Brine"));
        assert!(warn(&["ball", "dig", "transmute"]).is_empty());
        assert!(warn(&["ball", "explosive", "explosive"])[0].contains("One copy"));
        assert!(warn(&["ball", "bounce", "bounce"]).is_empty());
        assert!(warn(&["ball", "on_bounce", "split"])[0].contains("add Bounce"));
        assert!(warn(&["ball", "bounce", "on_bounce", "split"]).is_empty());
        assert!(warn(&["ball", "brine", "on_impact", "gas", "aether"]).is_empty());
        // The Ball before the trigger is no use to a rune after it.
        assert!(warn(&["ball", "on_impact", "size_up"])[1].contains("Place an emitter between"));
    }

    #[test]
    fn loading_and_pasting_old_gas_books_changes_only_the_draft() {
        let cat = workshop().cat;
        let mut legacy = cat.fresh_book();
        let rune = |name: &str| sim::ModuleRef {
            module: cat.module(name).unwrap(),
            material: None,
        };
        legacy.name = "Marsh".into();
        legacy.spells[0].0 = vec![rune("gas"), rune("aether")];
        let mut expected = legacy.clone();
        assert!(content::upgrade_workshop_book(&cat.tables, &mut expected).unwrap());
        let plain = content::ItemLooks::default_templates;
        let mut m = UiModel::new(cat.clone(), 21);
        m.load_books(vec![(legacy.clone(), plain())]);
        assert_eq!(m.lab_book(), &expected);
        assert!(m.codex.entries.iter().all(|e| !e.changed));
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let saved = m.codex.clone();
        m.forge_import(&content::spellbook_code(&legacy)).unwrap();
        expected.name = "Marsh (2)".into();
        assert_eq!(m.active_book(), expected);
        let mut unsupported = legacy;
        unsupported.spells[1].0 = vec![sim::ModuleRef {
            module: cat.module("world_brush").unwrap(),
            material: cat.mat("Metal"),
        }];
        assert!(
            m.forge_import(&content::spellbook_code(&unsupported))
                .is_err()
        );
        assert_eq!(m.active_book(), expected);
        assert!(m.codex.same(&saved));
        // A stored book that cannot be converted is not on show, and no save deletes it.
        let mut m = UiModel::new(cat.clone(), 21);
        m.load_books(vec![(unsupported, plain())]);
        assert_eq!(m.codex.entries.len(), cat.presets.len());
        let wire: crate::codex::Wire = proto::decode(&m.codex.wire(&m.codex, 0)).unwrap();
        assert!(wire.deleted.is_empty());
        assert_eq!(wire.hidden, 1);
    }

    #[test]
    fn the_equipped_book_reopens_without_replacing_its_other_spells() {
        let cat = workshop().cat;
        let mut m = UiModel::new(cat.clone(), 7);
        let mut saved = cat.fresh_book();
        saved.name = "Tidepool".into();
        saved.spells.swap(1, 3);
        let plain = content::ItemLooks::default_templates;
        m.load_books(vec![(saved.clone(), plain()), (cat.fresh_book(), plain())]);
        assert_eq!(m.lab_book(), &saved);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let at = cat.presets.len();
        assert!(m.view().nodes[&ids::TAB_CRAFT_BOOK.at(at as u16).unwrap()].selected);
        m.update(UiAction::Click(
            ids::CARD_CRAFT_RUNE.named("bounce").unwrap(),
        ));
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        let edited = &m.codex.entries[at].book;
        assert_eq!(edited.name, saved.name);
        assert_ne!(edited.spells[0], saved.spells[0]);
        assert_eq!(edited.spells[1..], saved.spells[1..]);
        assert_eq!(edited.ultimates, saved.ultimates);
    }

    #[test]
    fn end_drop_after_five_or_more_groups_attaches_to_the_last_emitter() {
        let mut m = workshop();
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        let card = |id| ids::CARD_CRAFT_RUNE.named(id).unwrap();
        for name in [
            "ball",
            "range_up",
            "range_up",
            "size_up",
            "on_impact",
            "gas",
        ] {
            m.update(UiAction::Click(card(name)));
        }
        for (index, name) in [(5, "dig"), (6, "element")] {
            assert_eq!(m.view().nodes[&slot(index)].label, "(empty)");
            m.update(UiAction::Drag {
                from: card(name),
                to: slot(index),
            });
            let rail = &m.forge_preview().0.spells[0].0;
            assert_eq!(super::rail::id(&m.cat.tables, rail.last().unwrap()), name);
            assert_eq!(
                sim::rune_targets(&m.cat.tables, rail)[rail.len() - 1],
                Some(5)
            );
        }
        m.update(UiAction::Drag {
            from: slot(5),
            to: slot(7),
        });
        assert_eq!(m.view().nodes[&slot(6)].label, "Dig");
    }

    #[test]
    fn bounce_hints_distinguish_terminal_splits_from_endpoint_releases() {
        let m = workshop();
        let t = &m.cat.tables;
        let describe = |names: &[&str]| {
            let rail = names
                .iter()
                .map(|id| {
                    let module = m.cat.module(id).unwrap();
                    sim::ModuleRef {
                        module,
                        material: t.modules[usize::from(module)].materials.first().copied(),
                    }
                })
                .collect::<Vec<_>>();
            super::cast_summary(t, &rail, &sim::rune_targets(t, &rail))
        };
        for emitter in ["gas", "liquid", "brush", "line"] {
            let split = describe(&[emitter, "on_bounce", "split"]);
            assert!(split.contains("use Ball with Bounce"), "{split}");
            let linked = describe(&[emitter, "on_bounce", "ball"]);
            assert!(
                linked.contains("end") && !linked.contains("On bounce"),
                "{linked}"
            );
        }
        assert!(describe(&["ball", "on_bounce", "split"]).contains("add Bounce"));
        assert!(
            describe(&["ball", "bounce", "on_bounce", "split"]).contains("split into 2 rays (Fan)")
        );
    }

    #[test]
    fn modifier_taps_keep_a_finished_bounce_split_together() {
        let mut m = workshop();
        let pick = |id| UiAction::Click(ids::CARD_CRAFT_RUNE.named(id).unwrap());
        for id in ["ball", "bounce", "on_bounce", "split"] {
            m.update(pick(id));
        }
        let size = ids::CARD_CRAFT_RUNE.named("size_up").unwrap();
        assert_eq!(m.view().nodes[&size].value.as_deref(), Some("2"));
        m.update(pick("size_up"));
        let r = &m.forge_preview().0.spells[0].0;
        assert_eq!(
            r.iter()
                .map(|v| super::rail::id(&m.cat.tables, v))
                .collect::<Vec<_>>(),
            ["ball", "bounce", "size_up", "on_bounce", "split"]
        );
        assert!(
            sim::rune_activity(&m.cat.tables, r)[..r.len()]
                .iter()
                .all(|&v| v)
        );
    }

    #[test]
    fn emitter_palette_long_rail_drag_tuning_and_shared_budget() {
        let mut m = workshop();
        let card = |name| ids::CARD_CRAFT_RUNE.named(name).unwrap();
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        let filter = |name| ids::FILTER_CRAFT_CATEGORY.named(name).unwrap();
        m.update(UiAction::Click(filter("delivery")));
        let view = m.view();
        let cards = view
            .nodes
            .values()
            .filter(|n| n.role == crate::Role::Card)
            .count();
        assert_eq!(cards, 5);
        for name in ["ball", "line", "gas", "liquid", "brush"] {
            assert!(view.nodes.contains_key(&card(name)));
        }
        m.update(UiAction::Click(card("ball")));
        m.update(UiAction::Click(filter("modifier")));
        assert!(m.view().nodes.contains_key(&card("split")));
        m.update(UiAction::Click(card("bounce")));
        m.update(UiAction::Click(filter("all")));
        m.update(UiAction::Click(card("on_bounce")));
        m.update(UiAction::Click(card("split")));
        assert!(
            m.view().nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()]
                .label
                .contains("split into 2 rays (Fan)")
        );
        m.update(UiAction::Click(slot(3)));
        m.update(UiAction::Click(card("gas")));
        m.update(UiAction::Click(card("element")));
        m.update(UiAction::Click(filter("enhancement")));
        m.update(UiAction::Click(card("range_up")));
        assert_eq!(m.view().nodes[&slot(5)].value.as_deref(), Some("+20%"));
        let cost = sim::book_points(&m.cat.tables, m.forge_preview().0);
        m.update(UiAction::Click(ids::BTN_CRAFT_TUNE_UP.id()));
        assert_eq!(m.view().nodes[&slot(5)].value.as_deref(), Some("+40%"));
        assert!(m.view().nodes[&slot(5)].selected);
        assert_eq!(m.view().nodes[&slot(6)].label, "(empty)");
        assert_eq!(
            sim::book_points(&m.cat.tables, m.forge_preview().0),
            cost + 1
        );
        m.update(UiAction::Click(ids::BTN_CRAFT_TUNE_DOWN.id()));
        assert_eq!(sim::book_points(&m.cat.tables, m.forge_preview().0), cost);
        m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_PREV.id()));
        assert_eq!(m.view().nodes[&slot(0)].label, "Ball");
        m.update(UiAction::Click(ids::BTN_CRAFT_RAIL_NEXT.id()));
        m.update(UiAction::Drag {
            from: slot(5),
            to: slot(4),
        });
        assert_eq!(m.view().nodes[&slot(4)].label, "Range");
        for _ in 0..72 {
            m.update(UiAction::Click(card("range_up")));
        }
        // The plume has reached its limit. Surplus Range is free, while
        // more Power still raises the total beyond the book's budget.
        assert!(!m.view().nodes.contains_key(&ids::ERR_CRAFT_BUDGET.id()));
        for _ in 0..20 {
            m.update(UiAction::Click(card("power_up")));
        }
        let view = m.view();
        assert!(view.nodes.contains_key(&ids::ERR_CRAFT_BUDGET.id()));
        assert!(!view.nodes[&ids::BTN_CRAFT_SAVE_BACK.id()].enabled);
        assert!(view.nodes[&ids::BTN_CRAFT_TUNE_DOWN.id()].enabled);
    }

    #[test]
    fn consecutive_levels_move_together_and_keep_their_price_and_link() {
        let mut m = workshop();
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        for id in ["line", "dig", "range_up", "range_up", "range_up"] {
            m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(id).unwrap()));
        }
        let snap = m.view();
        let tip = snap.nodes[&slot(2)].tooltip.as_ref().unwrap();
        assert!(tip.summary.contains("Reach 168 px"));
        assert!(tip.chips.iter().any(|s| s == "3 pts"));
        assert_eq!(snap.nodes[&slot(3)].label, "(empty)");
        m.update(UiAction::Drag {
            from: slot(2),
            to: slot(1),
        });
        assert_eq!(m.view().nodes[&slot(1)].value.as_deref(), Some("+60%"));
        m.update(UiAction::Click(ids::BTN_CRAFT_EXPORT.id()));
        assert_eq!(
            m.current_spell_link().as_deref(),
            Some("#spell=1.line.range_up.range_up.range_up.dig")
        );
        m.update(UiAction::Click(ids::BTN_SHARE_CLOSE.id()));
        m.update(UiAction::Click(ids::BTN_CRAFT_TUNE_DOWN.id()));
        assert_eq!(m.view().nodes[&slot(1)].value.as_deref(), Some("+40%"));
        m.update(UiAction::Click(slot(1)));
        assert_eq!(m.forge_preview().0.spells[0].0.len(), 2);
    }

    #[test]
    fn custom_shape_survives_move_link_and_removal_as_one_ingredient() {
        let mut m = workshop();
        let card = |name| ids::CARD_CRAFT_RUNE.named(name).unwrap();
        let slot = |i| ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        for key in ["line", "size_up", "create_terrain"] {
            m.update(UiAction::Click(card(key)));
        }
        m.update(UiAction::Select {
            id: ids::SELECT_CRAFT_MAT_PARAM.id(),
            option: "Ice".into(),
        });
        m.update(UiAction::Click(ids::BTN_CRAFT_SHAPE.id()));
        assert!(
            m.view().nodes[&ids::READOUT_STAMP_FOOTPRINT.id()]
                .label
                .starts_with("38×38")
        );
        m.update(UiAction::Click(ids::BTN_STAMP_CLEAR.id()));
        m.update(UiAction::Canvas {
            id: ids::CANVAS_STAMP_GRID.id(),
            op: crate::CanvasOp::DragPath(vec![(0, 0), (7, 7)]),
        });
        m.update(UiAction::Click(ids::BTN_STAMP_APPLY.id()));
        m.update(UiAction::Drag {
            from: slot(2),
            to: slot(1),
        });
        let rail = &m.forge_preview().0.spells[0].0;
        assert_eq!(rail.len(), 11);
        assert_eq!(
            sim::terrain_stamp(&m.cat.tables, rail, 1),
            0x8040_2010_0804_0201
        );
        assert_eq!(m.view().nodes[&slot(1)].value.as_deref(), Some("Ice"));
        assert_eq!(m.view().nodes[&slot(2)].label, "Size");
        m.update(UiAction::Click(ids::BTN_CRAFT_EXPORT.id()));
        assert!(
            m.current_spell_link()
                .unwrap()
                .contains("create_terrain-Ice~8040201008040201")
        );
        m.update(UiAction::Click(ids::BTN_SHARE_CLOSE.id()));
        m.update(UiAction::Click(slot(1)));
        assert_eq!(m.forge_preview().0.spells[0].0.len(), 2);
    }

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
            ("delivery", "Emitters"),
            ("trigger", "Triggers"),
            ("modifier", "Modifiers"),
            ("enhancement", "Enhancements"),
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

    #[test]
    fn every_shortcut_charges_for_a_rune_only_when_it_applies() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let modifier = ids::CARD_CRAFT_RUNE.named("apex_nova").unwrap();
        m.update(UiAction::Click(
            ids::FILTER_CRAFT_CATEGORY.named("modifier").unwrap(),
        ));
        let meter = ids::METER_CRAFT_SPELL_BUDGET.id();
        for i in 0..7 {
            let tab = ids::TAB_CRAFT_SPELL.at(i).unwrap();
            m.update(UiAction::Click(tab.clone()));
            let (spell, _) = m.forge_preview().0.slot(i as u8).unwrap();
            let cost = sim::spell_points(&m.cat.tables, &spell.0);
            let slot = ids::SLOT_CRAFT_RUNE.at(spell.0.len() as u16).unwrap();
            m.update(UiAction::Drag {
                from: modifier.clone(),
                to: slot.clone(),
            });
            let view = m.view();
            assert_eq!(view.nodes[&tab].label, format!("Spell {}", i + 1));
            assert_eq!(view.nodes[&meter].value, Some(crate::fmt_pts(cost)));
            assert_eq!(view.nodes[&slot].value.as_deref(), Some("Idle"));
            m.update(UiAction::Drag {
                from: slot,
                to: ids::SLOT_CRAFT_RUNE.at(0).unwrap(),
            });
            assert_eq!(
                m.view().nodes[&meter].value,
                Some(format!("{} pts", cost + 4))
            );
        }
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());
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
        let book = source.model.cat.presets[0].clone();
        source.model.load_books(vec![(book, looks.clone())]);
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
        assert_eq!(source.model.lab_looks(), &looks);

        let mut sh = HeadlessShell::stub();
        let before = sh.model.codex.clone();
        sh.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        sh.model.forge_import(code).unwrap();
        assert_eq!(sh.model.visible_item_art(), Some(&painted));
        assert!(sh.storage.load("codex").is_none());
        sh.act(UiAction::Click(ids::BTN_CRAFT_CANCEL.id()));
        sh.act(UiAction::Click(ids::BTN_DISCARD_CONFIRM.id()));
        assert!(sh.model.codex.same(&before));
        sh.model.open_forge(Screen::Title);
        sh.model.forge_import(code).unwrap();
        sh.act(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        let mut imported = decoded.book;
        imported.name = "Ignis (2)".into();
        let mut reloaded = HeadlessShell::stub();
        reloaded.storage = sh.storage.clone();
        reloaded.boot();
        for m in [&sh.model, &reloaded.model] {
            assert_eq!(m.codex.entries.len(), before.entries.len() + 1);
            assert_eq!(
                m.lab_book(),
                &imported,
                "an imported book is saved and equipped"
            );
            assert_eq!(m.lab_looks(), &painted);
        }
    }

    #[test]
    fn an_icon_on_a_ready_made_book_stays_with_it_and_out_of_the_others() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 42);
        m.open_forge(Screen::Title);
        m.update(UiAction::Click(ids::TAB_CRAFT_BOOK.at(1).unwrap()));
        m.update(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        m.update(UiAction::Select {
            id: ids::SELECT_ANVIL_TEMPLATE.id(),
            option: "Mask".into(),
        });
        assert_eq!(
            m.view().nodes[&ids::BTN_ANVIL_SAVE.id()].label,
            "Apply to draft"
        );
        m.update(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        let painted = m.visible_item_art().unwrap().clone();
        assert_eq!(painted.items[0].item_kind(), Some(content::ItemKind::Mask));
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.visible_item_art(), Some(&painted));
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        assert_eq!(m.visible_item_art(), Some(&painted));
        m.update(UiAction::Click(ids::TAB_CRAFT_BOOK.at(0).unwrap()));
        assert_eq!(m.visible_item_art(), None);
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
        m.update(UiAction::Click(ids::TAB_CRAFT_BOOK.at(1).unwrap()));
        let out = m.update(UiAction::Click(duel.clone()));
        assert!(!out.iter().any(|e| matches!(e, UiEffect::CreateRoom { .. })));
        assert!(m.room().is_none());
        assert_eq!(m.modals(), &[Modal::ConfirmDiscard]);
        m.update(UiAction::Click(ids::BTN_DISCARD_CONFIRM.id()));
        m.open_forge(Screen::Match { sandbox: true });
        assert!(!m.view().nodes.contains_key(&duel));
    }

    #[test]
    fn save_and_duel_equips_the_validated_title_even_after_clearing_the_book_name() {
        let mut m = workshop();
        m.forge_rename("  ".to_owned());
        m.update(UiAction::Type {
            id: ids::INPUT_CRAFT_SPELL_NAME.id(),
            text: "Slipstream".into(),
        });
        m.update(UiAction::Click(ids::BTN_CRAFT_DUEL.id()));
        assert_eq!(m.screen(), Screen::Title);
        assert_eq!(m.lab_book().name, "New book");
        assert_eq!(m.lab_book().spell_names[0], "Slipstream");
    }

    #[test]
    fn blank_name_gets_a_portable_default_only_on_save() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        m.forge_rename(" \r\n".to_owned());
        assert_eq!(m.active_book().name, " ");
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        assert_eq!(m.lab_book().name, "New book");
    }

    #[test]
    fn a_new_book_offers_one_rune_that_only_a_press_adds_and_one_press_takes_back() {
        let set = content::load(&content::builtin::files()).unwrap();
        let mut cat = Catalog::stub();
        cat.tables = Arc::new(content::compile(&set).unwrap());
        cat.presets = content::spellbooks(&set, &cat.tables).unwrap();
        let mut m = UiModel::new(Arc::new(cat), 7);
        let suggest = ids::BTN_CRAFT_SUGGEST.id();
        let budget = ids::METER_CRAFT_BOOK_BUDGET.id();
        let offers = |m: &UiModel| m.view().nodes.contains_key(&suggest);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.set_newcomer(true);
        assert!(!offers(&m), "a ready-made book");
        m.update(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        let fresh = m.active_book();
        let n = m.view().nodes[&suggest].clone();
        assert_eq!(
            (n.label.as_str(), n.value.as_deref()),
            ("+ Explode", Some("3 pts"))
        );
        assert!(
            m.view()
                .nodes
                .contains_key(&crate::QaId::parse(&n.target.unwrap()).unwrap())
        );
        assert_eq!(m.view().nodes[&budget].value.as_deref(), Some("64 / 100"));
        // Looking around spends nothing, and only the first spell has an offer.
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(2).unwrap()));
        assert!(!offers(&m));
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(0).unwrap()));
        assert!(offers(&m));
        assert_eq!(m.active_book(), fresh);

        m.update(UiAction::Click(suggest.clone()));
        assert!(!offers(&m));
        assert_eq!(m.active_book().spells[0].0.len(), 2);
        assert_eq!(m.view().nodes[&budget].value.as_deref(), Some("61 / 100"));
        let undo = ids::BTN_CRAFT_CLEAR_SPELL.id();
        assert_eq!(m.view().nodes[&undo].label, "Undo rune");
        m.update(UiAction::Click(undo));
        assert_eq!(m.active_book(), fresh);
        assert!(offers(&m));

        // Any other change of the book ends it, and nobody else sees it.
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(3).unwrap()));
        m.update(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(0).unwrap()));
        assert!(!offers(&m));
        m.update(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        assert!(offers(&m));
        m.set_newcomer(false);
        assert!(!offers(&m));
    }

    #[test]
    fn undo_clear_gives_back_an_untouched_ready_made_book() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(
            ids::CARD_CRAFT_RUNE.named("bouncy").unwrap(),
        ));
        let edited = m.active_book();
        let other = ids::TAB_CRAFT_BOOK.at(1).unwrap();
        m.update(UiAction::Click(other.clone()));
        let clear = ids::BTN_CRAFT_CLEAR_SPELL.id();
        m.update(UiAction::Click(clear.clone()));
        assert!(m.active_book().spells[0].0.is_empty());
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(6).unwrap()));
        assert_eq!(m.view().nodes[&clear].label, "Clear spell");
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(0).unwrap()));
        assert_eq!(m.view().nodes[&clear].label, "Undo clear");
        m.update(UiAction::Click(clear));
        assert!(m.view().nodes[&other].selected);
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        assert_eq!(m.codex.entries[0].book, edited);
        assert!(m.codex.entries[1].handle.is_none());
    }

    #[test]
    fn empty_enhancement_tab_handled_gracefully() {
        let mut cat = Catalog::stub();
        let mut tables = (*cat.tables).clone();
        tables.modules.retain(|m| !m.ultimate_only);
        cat.tables = Arc::new(tables);
        let mut m = UiModel::new(Arc::new(cat), 9);
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(
            ids::FILTER_CRAFT_CATEGORY.named("enhancement").unwrap(),
        ));
        let s = m.view();
        assert!(s.nodes[&ids::FILTER_CRAFT_CATEGORY.named("enhancement").unwrap()].selected);
        assert!(
            !s.nodes
                .keys()
                .any(|k| k.as_str().starts_with("card.craft.rune.")),
            "no rune cards should appear when no enhancements exist"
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
                tip.summary.contains("Spell 1 needs an emitter"),
                "expected blocking error reason in {id} tooltip, got: {:?}",
                tip.summary
            );
        }
        let err = &s.nodes[&ids::ERR_CRAFT_MISSING_DELIVERY.id()];
        assert!(
            err.label.contains("Spell 1 needs an emitter"),
            "expected inline error for Spell 1 while viewing Spell 2, got: {:?}",
            err.label
        );
    }
}
