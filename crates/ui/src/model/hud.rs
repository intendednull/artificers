//! `screen.match_hud` (UA §3.8), the sandbox bar, and the match modals (pause, forfeit,
//! post-match, UA §3.9). The HUD is drawn from [`HudFacts`] the shell derives from the sim.

use sim::{Act, MatchConfig, MatchMode, MatchStart, SeatStart, TeamId, TurnPhase};

use super::live_mode::LiveMode;
use super::lobby::RoomRules;
use super::{Modal, NodeExt, Pending, Screen, UiModel, View};
use crate::ids::{self, QaId};
use crate::keys::KeyAction;
use crate::{
    CanvasOp, HudFacts, PaintedCell, PostMatchFacts, Role, SandboxOp, TransportState, UiEffect,
    UiNode,
};

/// Display fractional live delays without turning the 72-tick minimum into 2s.
pub(super) fn live_seconds(ticks: u16) -> String {
    // Prices above 40 advance in quarter-second steps.
    let quarters = u32::from(ticks) * 4;
    if quarters.is_multiple_of(sim::TICKS_PER_SECOND) {
        let q = quarters / sim::TICKS_PER_SECOND;
        if q % 2 == 1 {
            return format!("{}.{}s", q / 4, q % 4 * 25);
        }
    }
    let tenths = (u32::from(ticks) * 10).div_ceil(sim::TICKS_PER_SECOND);
    if tenths.is_multiple_of(10) {
        format!("{}s", tenths / 10)
    } else {
        format!("{}.{}s", tenths / 10, tenths % 10)
    }
}

/// How long the 2-tap `Pass?` confirmation stays armed in `CompactTouch` (mobile spec §3.6, §7.1).
pub const PASS_CONFIRM_MS: u32 = 1800;

/// Effective per-shortcut waits after applying the Practice settings.
/// A turn change or the brief global recovery can disable a ready button
/// without putting that spell on cooldown.
#[derive(Clone, Copy, Debug, Default)]
pub struct DockCooldowns {
    pub spells: [u8; sim::SLOTS],
    pub swift: u8,
    pub swift_used: bool,
    pub live: bool,
}

impl DockCooldowns {
    /// Full units in the accessible value, including at one.
    fn label(&self, count: u8) -> String {
        if count == 0 {
            return "ready".into();
        }
        let unit = if self.live { "second" } else { "turn" };
        let plural = if count == 1 { "" } else { "s" };
        format!("{count} {unit}{plural}")
    }
}

/// Exactly one action owns a new world gesture. A rejected selection has no fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CastSelection {
    Spell(u8),
    Swift,
    Disarmed,
}

impl Default for CastSelection {
    fn default() -> Self {
        Self::Spell(0)
    }
}

impl CastSelection {
    fn from_button(id: &QaId) -> Option<Self> {
        if id.as_str() == "btn.hud.utility" {
            return Some(Self::Swift);
        }
        let slot = id
            .as_str()
            .strip_prefix("btn.hud.spell.")?
            .parse::<u8>()
            .ok()?;
        (usize::from(slot) < sim::SLOTS).then_some(Self::Spell(slot))
    }
}

/// Static HUD tooltip parts for one spell slot.
///
/// Exhaustive list of inputs to the static part:
/// - `Catalog` (immutable on `UiModel`: `tables`, `spell_names`, `former_names`)
/// - `book.slot(slot)` (module ids, order, materials, parameters)
/// - `book.spell_names[slot]` and `book.name` (custom/starter display title & breach hint)
/// - `live: bool` (Turns vs Live phrasing in `cast_summary_for` and live cooldown-reduction suffix)
///
/// Dynamic per-snapshot inputs applied by [`SpellTooltipStatic::with_status`]:
/// - `cd: u8` (`0` = Ready, `1` = singular unit, `>= 2` = plural unit)
/// - `waits.live: bool` (unit language: `"second(s)"` / `"Ready in"` vs `"turn(s)"` / `"Cooldown:"`)
/// - `round: u16` (Turns Round-1 heavy-spell lock when `cd == 1 && round <= 1 && is_ult`)
/// - `recovery_ticks: u16` (Live global recovery `"Recovering ..."` when `cd == 0`)
#[derive(Clone, Debug)]
struct SpellTooltipStatic {
    name: String,
    is_ult: bool,
    title: String,
    summary: String,
    chips: Vec<String>,
    keywords: Vec<String>,
}

impl SpellTooltipStatic {
    fn compile(cat: &crate::Catalog, spell: &sim::SpellRef, name: String, live: bool) -> Self {
        let tables = &cat.tables;
        let is_ult = sim::legacy_ultimate(tables, &spell.0);
        let targets = sim::rune_targets(tables, &spell.0);
        let activity = sim::rune_activity(tables, &spell.0);
        let mut active = 0;
        let mut single = None;
        let mut reduced = false;
        let mut kws: Vec<String> = Vec::new();
        let mut push_kw = |k: &str| {
            if kws.len() < 3 && !kws.iter().any(|x| x.eq_ignore_ascii_case(k)) {
                kws.push(k.to_owned());
            }
        };
        if is_ult {
            push_kw("Ultimate");
        }
        for (r, applies) in spell.0.iter().zip(activity) {
            if !applies {
                continue;
            }
            let Some(m) = tables.modules.get(usize::from(r.module)) else {
                continue;
            };
            if m.id == "stamp_row" {
                continue;
            }
            active += 1;
            single = Some((m, r));
            reduced |= m.id == "cooldown_up";
            let (_, mod_kws) = crate::keywords::module_summary(&m.id);
            for &k in mod_kws {
                if !matches!(k, "Delivery" | "Modifier" | "Apex") {
                    push_kw(k);
                }
            }
            if let Some(mat) = r.material.and_then(|mat| tables.mat(mat)) {
                match mat.name.as_str() {
                    "Water" => push_kw("Wet"),
                    "Oil" => push_kw("Oiled"),
                    "Acid" => push_kw("Acid"),
                    "Fire" | "Lava" | "Brimstone" | "Ember" => push_kw("Burning"),
                    "Ice" | "Snow" => push_kw("Frozen"),
                    "Electricity" => push_kw("Shocked"),
                    _ => {}
                }
            }
        }

        let describe = || super::forge::cast_summary_for(tables, &spell.0, &targets, live);
        let breach = cat.breach_hint(spell, &name);
        let mut summary = if let Some(hint) = breach {
            format!("{hint} {}", describe())
        } else if active == 1
            && let Some((module, rune)) = single
        {
            // An idle leading trigger must not replace the actual shot's description.
            let spell_name = pretty_id(&module.id);
            let label = rune.material.and_then(|id| tables.mat(id)).map_or_else(
                || spell_name.clone(),
                |m| {
                    format!(
                        "{spell_name} ({})",
                        crate::keywords::material_display(&m.name)
                    )
                },
            );
            format!(
                "{label} — {}",
                crate::keywords::module_summary(&module.id).0
            )
        } else {
            describe()
        };
        let numbers = super::comparison::Comparison::read(tables, &spell.0);
        let mut chips = numbers.chips();
        if breach.is_some() {
            chips.push("Break terrain".to_owned());
        }
        if live && reduced {
            let delay = live_seconds(numbers.ticks);
            let before = live_seconds(sim::spell_base_cooldown_ticks(tables, &spell.0));
            summary.push_str(&format!(" · Cooldown {before} to {delay}"));
        }
        let title = if is_ult {
            format!("Ultimate · {name}")
        } else {
            name.clone()
        };
        Self {
            name,
            is_ult,
            title,
            summary,
            chips,
            keywords: kws,
        }
    }

    fn with_status(
        &self,
        waits: DockCooldowns,
        cd: u8,
        round: u16,
        recovery_ticks: u16,
    ) -> crate::Tooltip {
        let mut chips = Vec::with_capacity(self.chips.len() + 1);
        chips.extend(self.chips.iter().cloned());
        let status = if waits.live {
            if cd > 0 {
                format!("Ready in {}", waits.label(cd))
            } else if recovery_ticks > 0 {
                format!("Recovering {}", live_seconds(recovery_ticks))
            } else {
                "Ready".to_owned()
            }
        } else if cd == 1 && round <= 1 && self.is_ult {
            "Locked Round 1 — heavy spell".to_owned()
        } else if cd > 0 {
            format!("Cooldown: {}", waits.label(cd))
        } else {
            "Ready".to_owned()
        };
        chips.push(status);
        crate::Tooltip {
            title: self.title.clone(),
            summary: self.summary.clone(),
            chips,
            keywords: self.keywords.clone(),
        }
    }
}

/// Static HUD tooltip parts for Swift utility.
///
/// Exhaustive list of inputs to the static part:
/// - `Catalog` (immutable on `UiModel`: `tables.utilities`)
/// - `book.swift` (`UtilityId`)
/// - `live: bool` (Turns vs Live cooldown phrasing & `"You can still cast a spell."` suffix)
///
/// Dynamic per-snapshot inputs applied by [`SwiftTooltipStatic::with_status`]:
/// - `cd: u8`, `used: bool`, `waits.live: bool`
#[derive(Clone, Debug)]
struct SwiftTooltipStatic {
    name: Option<String>,
    title: String,
    summary: String,
    chips: Vec<String>,
    keywords: Vec<String>,
}

impl SwiftTooltipStatic {
    fn compile(cat: &crate::Catalog, swift: sim::UtilityId, live: bool) -> Self {
        let util = cat.tables.utilities.get(usize::from(swift.0));
        let (name, title, desc, base_cd, kws): (Option<String>, String, &str, u8, &[&str]) =
            match util {
                Some(u) => {
                    let pretty = pretty_id(&u.id);
                    let (d, k) = crate::keywords::utility_summary(&u.id);
                    (Some(pretty.clone()), pretty, d, u.cooldown_turns, k)
                }
                None => (
                    None,
                    "Swift Utility".to_owned(),
                    "Aim, then cast in the arena.",
                    1,
                    &["Swift"],
                ),
            };
        let (summary, cd_chip) = if live {
            let delay = live_seconds(sim::live_swift_cd_ticks(base_cd));
            (desc.to_owned(), format!("Cooldown {delay}"))
        } else {
            (
                format!("{desc} You can still cast a spell."),
                format!("{base_cd}-turn cooldown"),
            )
        };
        Self {
            name,
            title: format!("Swift: {title}"),
            summary,
            chips: vec!["Swift: free action".to_owned(), cd_chip],
            keywords: kws.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn with_status(&self, waits: DockCooldowns, cd: u8, used: bool) -> crate::Tooltip {
        let mut chips = Vec::with_capacity(self.chips.len() + 1);
        chips.extend(self.chips.iter().cloned());
        let status = if waits.live {
            if cd > 0 {
                format!("Ready in {}", waits.label(cd))
            } else {
                "Ready".to_owned()
            }
        } else if used {
            "Used this turn".to_owned()
        } else if cd > 0 {
            format!("Cooldown: {}", waits.label(cd))
        } else {
            "Ready".to_owned()
        };
        chips.push(status);
        crate::Tooltip {
            title: self.title.clone(),
            summary: self.summary.clone(),
            chips,
            keywords: self.keywords.clone(),
        }
    }
}

/// Cached static HUD tooltip descriptions for one `(Spellbook, live)` pair.
#[derive(Clone, Debug)]
pub(super) struct HudBookTooltips {
    book: sim::Spellbook,
    live: bool,
    spells: [Option<SpellTooltipStatic>; sim::SLOTS],
    swift: SwiftTooltipStatic,
    builds: u64,
}

impl HudBookTooltips {
    fn compile(cat: &crate::Catalog, book: &sim::Spellbook, live: bool, builds: u64) -> Self {
        let spells = std::array::from_fn(|i| {
            let slot = i as u8;
            let (spell, _) = book.slot(slot)?;
            let name = cat.display_spell_name(book, slot);
            Some(SpellTooltipStatic::compile(cat, spell, name, live))
        });
        let swift = SwiftTooltipStatic::compile(cat, book.swift, live);
        Self {
            book: book.clone(),
            live,
            spells,
            swift,
            builds,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct HudState {
    pub(super) watchers: Vec<String>,
    pub(super) continuing: bool,
    pub(super) result_only: bool,
    pub(super) free: bool,
    pub(super) active: bool,
    sandbox: bool,
    pub(super) facts: HudFacts,
    pub(super) net: Option<TransportState>,
    armed: CastSelection,
    selection_revision: u64,
    cheatsheet: bool,
    pub(super) post: Option<PostMatchFacts>,
    pub(super) readout: Option<String>,
    no_cooldowns: bool,
    paint_mat: u8,
    /// The last sample of the brush stroke under way in practice.
    painting: Option<(i32, i32)>,
    /// Show a current reason for the failed selection until the player picks a ready action.
    refused: Option<CastSelection>,
    /// Remaining ms on the 2-tap `Pass?` confirmation window (`CompactTouch`).
    pub(super) pass_confirm_ms: u32,
    /// True while the previous `HudFacts` update was already in our own `Action` phase.
    prev_my_action: bool,
}

impl HudState {
    /// The summary of the match just played, while it shows.
    pub(super) fn post_facts(&self) -> Option<&PostMatchFacts> {
        self.post.as_ref()
    }

    pub(super) fn begin(&mut self, sandbox: bool) {
        *self = HudState {
            active: true,
            sandbox,
            no_cooldowns: sandbox,
            net: self.net,
            paint_mat: 2,
            painting: None,
            ..HudState::default()
        };
    }
}

/// Damage and survival anchor every row, even for a player who never cast.
fn score_line(row: &crate::PostMatchRow) -> String {
    use std::fmt::Write;
    let mut line = format!("{}: {} damage", row.name, row.total_damage());
    if row.env_damage > 0 {
        let _ = write!(line, " ({} indirect)", row.env_damage);
    }
    if row.self_damage > 0 {
        let _ = write!(line, " · {} self-damage", row.self_damage);
    }
    if row.kos > 0 {
        let unit = if row.kos == 1 { "KO" } else { "KOs" };
        let _ = write!(line, " · {} {unit}", row.kos);
    }
    if row.stolen > 0 {
        let unit = if row.stolen == 1 { "life" } else { "lives" };
        let _ = write!(line, " · stole {} {unit}", row.stolen);
    }
    let seconds = row.survived_ticks / sim::TICKS_PER_SECOND;
    let _ = write!(line, " · survived {seconds} s");
    line
}

/// `ember_dart` becomes "Ember Dart".
fn pretty_id(id: &str) -> String {
    crate::human_id(id)
}

fn phase_name(p: Option<TurnPhase>) -> &'static str {
    match p {
        Some(TurnPhase::TurnIntro) => "turn_intro",
        Some(TurnPhase::Action) => "action",
        Some(TurnPhase::Retreat) => "retreat",
        Some(TurnPhase::Chaos) => "chaos_resolution",
        Some(TurnPhase::TurnResolve) => "turn_resolve",
        Some(TurnPhase::Sandbox) => "sandbox",
        None => "waiting",
    }
}

impl UiModel {
    fn sandbox_start_effects(&self, book: sim::Spellbook, no_cooldowns: bool) -> Vec<UiEffect> {
        let Some((_, arena)) = self.cat.arenas.first() else {
            return Vec::new();
        };
        let blob = arena.to_bytes();
        let start = MatchStart {
            seed: 1,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                ..MatchConfig::duel()
            },
            level: sim::BlobHash::of(&blob),
            seats: vec![SeatStart {
                team: TeamId(0),
                artificers: 1,
                spellbook: book,
                tombstone: self.skin.tombstone_mask(),
                skin: None,
            }],
        };
        vec![
            UiEffect::StartLocal {
                start: Box::new(start),
                blobs: vec![blob],
                name: self.profile_name.clone(),
            },
            UiEffect::Sandbox(SandboxOp::NoCooldowns(no_cooldowns)),
        ]
    }

    pub(super) fn start_sandbox(&mut self) -> Vec<UiEffect> {
        let book = self.lab_book().clone();
        let effects = self.sandbox_start_effects(book, true);
        if effects.is_empty() {
            return effects;
        }
        self.screen = Screen::Match { sandbox: true };
        self.hud.begin(true);
        effects
    }

    /// Re-syncs the running Trial Lab sim after saving edits in Spellcraft while preserving
    /// the current `no_cooldowns` setting.
    pub(super) fn refresh_sandbox_book(&mut self, book: sim::Spellbook) -> Vec<UiEffect> {
        self.hud.refused = None;
        self.sandbox_start_effects(book, self.hud.no_cooldowns)
    }

    pub fn cast_selection(&self) -> CastSelection {
        self.hud.armed
    }

    /// A selection can be cancelled and restored within the same input frame.
    pub fn selection_revision(&self) -> u64 {
        self.hud.selection_revision
    }

    pub fn armed_spell(&self) -> Option<u8> {
        match self.hud.armed {
            CastSelection::Spell(slot) => Some(slot),
            CastSelection::Swift | CastSelection::Disarmed => None,
        }
    }

    /// Scripted casts use the same checks as the dock.
    pub fn set_selected_spell(&mut self, slot: u8) {
        self.select_cast(CastSelection::Spell(slot));
        self.bump_view();
    }

    /// The seat the HUD speaks for: the active seat when it is a human seat this client owns
    /// (hot-seat: control passes on each turn), else this client's own seat.
    pub fn hud_seat(&self) -> Option<sim::SeatId> {
        if self.hud.sandbox {
            let f = &self.hud.facts;
            return f.active_seat.filter(|&seat| {
                f.artificers
                    .iter()
                    .any(|w| w.seat == Some(seat) && w.is_local)
            });
        }
        let r = self.room.as_ref()?;
        let me = r.seat?;
        let owner = r.lobby.seats.get(usize::from(me.0))?.owner;
        let active = self.hud.facts.active_seat.filter(|a| {
            r.lobby.seats.get(usize::from(a.0)).is_some_and(|s| {
                s.kind == proto::SeatKind::Human && owner.is_some() && s.owner == owner
            })
        });
        Some(active.unwrap_or(me))
    }

    /// Active spellbook shown by the match HUD (the owned seat's lobby book in matches, or the
    /// currently active/edited Spellcraft book in Trial Lab).
    pub fn hud_book(&self) -> sim::Spellbook {
        self.hud_book_ref().clone()
    }

    /// The dock and its seven tooltips are rebuilt frequently. Read one book
    /// in place without copying seven rune vectors per lookup.
    pub fn hud_book_ref(&self) -> &sim::Spellbook {
        self.room
            .as_ref()
            .and_then(|r| {
                self.hud_seat()
                    .and_then(|s| r.lobby.seats.get(usize::from(s.0)))
            })
            .and_then(|s| s.spellbook.as_ref())
            .unwrap_or_else(|| self.forge_preview().0)
    }

    /// A short, playable version of the cast for narrow docks. The full tooltip
    /// stays available. Only the selected recipe needs this when the dock changes.
    pub fn hud_short_cast(&self, limit: usize) -> Option<String> {
        let (spell, _) = self.hud_book_ref().slot(self.armed_spell()?)?;
        short_cast(&self.cat.tables, spell, limit)
    }

    fn ensure_hud_tooltips(&self, book: &sim::Spellbook, live: bool) {
        let mut cache = self.hud_tooltip_cache.borrow_mut();
        let hit = cache
            .as_ref()
            .is_some_and(|c| c.live == live && c.book == *book);
        if !hit {
            let builds = cache.as_ref().map_or(0, |c| c.builds) + 1;
            *cache = Some(HudBookTooltips::compile(&self.cat, book, live, builds));
        }
    }

    #[cfg(test)]
    fn hud_tooltip_cache_builds(&self) -> u64 {
        self.hud_tooltip_cache
            .borrow()
            .as_ref()
            .map_or(0, |c| c.builds)
    }

    #[cfg(test)]
    fn spell_tooltip(&self, spell: &sim::SpellRef, name: &str, cd: u8) -> crate::Tooltip {
        let tables = &self.cat.tables;
        let live = self.hud.facts.live;
        let is_ult = sim::legacy_ultimate(tables, &spell.0);
        let targets = sim::rune_targets(tables, &spell.0);
        let activity = sim::rune_activity(tables, &spell.0);
        let mut active = 0;
        let mut single = None;
        let mut reduced = false;
        let mut kws: Vec<String> = Vec::new();
        let mut push_kw = |k: &str| {
            if kws.len() < 3 && !kws.iter().any(|x| x.eq_ignore_ascii_case(k)) {
                kws.push(k.to_owned());
            }
        };
        if is_ult {
            push_kw("Ultimate");
        }
        for (r, applies) in spell.0.iter().zip(activity) {
            if !applies {
                continue;
            }
            let Some(m) = tables.modules.get(usize::from(r.module)) else {
                continue;
            };
            if m.id == "stamp_row" {
                continue;
            }
            active += 1;
            single = Some((m, r));
            reduced |= m.id == "cooldown_up";
            let (_, mod_kws) = crate::keywords::module_summary(&m.id);
            for &k in mod_kws {
                if !matches!(k, "Delivery" | "Modifier" | "Apex") {
                    push_kw(k);
                }
            }
            if let Some(mat) = r.material.and_then(|mat| self.cat.tables.mat(mat)) {
                match mat.name.as_str() {
                    "Water" => push_kw("Wet"),
                    "Oil" => push_kw("Oiled"),
                    "Acid" => push_kw("Acid"),
                    "Fire" | "Lava" | "Brimstone" | "Ember" => push_kw("Burning"),
                    "Ice" | "Snow" => push_kw("Frozen"),
                    "Electricity" => push_kw("Shocked"),
                    _ => {}
                }
            }
        }

        let describe =
            || super::forge::cast_summary_for(tables, &spell.0, &targets, live.is_some());
        let round1_locked = cd == 1 && self.hud.facts.round <= 1 && is_ult;
        let breach = self.cat.breach_hint(spell, name);
        let mut summary = if let Some(hint) = breach {
            format!("{hint} {}", describe())
        } else if active == 1
            && let Some((module, rune)) = single
        {
            // An idle leading trigger must not replace the actual shot's description.
            let spell_name = pretty_id(&module.id);
            let label = rune.material.and_then(|id| tables.mat(id)).map_or_else(
                || spell_name.clone(),
                |m| {
                    format!(
                        "{spell_name} ({})",
                        crate::keywords::material_display(&m.name)
                    )
                },
            );
            format!(
                "{label} — {}",
                crate::keywords::module_summary(&module.id).0
            )
        } else {
            describe()
        };
        let numbers = super::comparison::Comparison::read(tables, &spell.0);
        let mut chips = numbers.chips();
        if breach.is_some() {
            chips.push("Break terrain".to_owned());
        }
        if let Some(clock) = live {
            if reduced {
                let delay = live_seconds(numbers.ticks);
                let before = live_seconds(sim::spell_base_cooldown_ticks(tables, &spell.0));
                summary.push_str(&format!(" · Cooldown {before} to {delay}"));
            }
            chips.push(if cd > 0 {
                format!("Ready in {}", self.dock_cooldowns().label(cd))
            } else if clock.recovery_ticks > 0 {
                format!("Recovering {}", live_seconds(clock.recovery_ticks))
            } else {
                "Ready".to_owned()
            });
        } else if round1_locked {
            chips.push("Locked Round 1 — heavy spell".to_owned());
        } else if cd > 0 {
            chips.push(format!("Cooldown: {}", self.dock_cooldowns().label(cd)));
        } else {
            chips.push("Ready".to_owned());
        }
        let title = if is_ult {
            format!("Ultimate · {name}")
        } else {
            name.to_owned()
        };
        crate::Tooltip {
            title,
            summary,
            chips,
            keywords: kws,
        }
    }

    #[cfg(test)]
    fn swift_tooltip(&self, cd: u8, used: bool) -> crate::Tooltip {
        let book = self.hud_book_ref();
        let util = self.cat.tables.utilities.get(usize::from(book.swift.0));
        let (title, desc, base_cd, kws): (String, &str, u8, &[&str]) = match util {
            Some(u) => {
                let (d, k) = crate::keywords::utility_summary(&u.id);
                (pretty_id(&u.id), d, u.cooldown_turns, k)
            }
            None => (
                "Swift Utility".to_owned(),
                "Aim, then cast in the arena.",
                1,
                &["Swift"],
            ),
        };
        if self.hud.facts.live.is_some() {
            let delay = live_seconds(sim::live_swift_cd_ticks(base_cd));
            return crate::Tooltip {
                title: format!("Swift: {title}"),
                summary: desc.to_owned(),
                chips: vec![
                    "Swift: free action".to_owned(),
                    format!("Cooldown {delay}"),
                    if cd > 0 {
                        format!("Ready in {}", self.dock_cooldowns().label(cd))
                    } else {
                        "Ready".to_owned()
                    },
                ],
                keywords: kws.iter().map(|s| (*s).to_owned()).collect(),
            };
        }
        let status_chip = if used {
            "Used this turn".to_owned()
        } else if cd > 0 {
            format!("Cooldown: {}", self.dock_cooldowns().label(cd))
        } else {
            "Ready".to_owned()
        };
        crate::Tooltip {
            title: format!("Swift: {title}"),
            summary: format!("{desc} You can still cast a spell."),
            chips: vec![
                "Swift: free action".to_owned(),
                format!("{base_cd}-turn cooldown"),
                status_chip,
            ],
            keywords: kws.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    pub fn camera_free(&self) -> bool {
        self.hud.free
    }
    pub fn watching(&self) -> bool {
        if self.hud.sandbox {
            return false;
        }
        self.room.as_ref().is_some_and(|r| {
            r.lobby.started
                && r.kind == super::lobby::RoomKind::Relay
                && (r.seat.is_none()
                    || self.hud.continuing
                    || self.hud.facts.live.is_some_and(|l| l.left)
                    || self.hud.facts.live.is_none()
                        && self.hud.facts.artificers.iter().any(|w| w.is_local)
                        && !self
                            .hud
                            .facts
                            .artificers
                            .iter()
                            .any(|w| w.is_local && w.hp > 0))
        })
    }
    fn watcher_names(&self) -> Vec<String> {
        let mut names = self.hud.watchers.clone();
        if let Some(r) = &self.room
            && r.kind == super::lobby::RoomKind::Relay
        {
            for (i, s) in r.lobby.seats.iter().enumerate() {
                let seat = Some(sim::SeatId(i as u8));
                let mut bodies = self
                    .hud
                    .facts
                    .artificers
                    .iter()
                    .filter(|w| w.seat == seat)
                    .peekable();
                if s.kind == proto::SeatKind::Human
                    && s.owner.is_some()
                    && bodies.peek().is_some()
                    && bodies.all(|w| w.hp == 0 && w.lives.is_none_or(|n| n == 0))
                {
                    names.push(s.name.clone());
                }
            }
        }
        names
    }
    pub fn my_turn(&self) -> bool {
        if self.watching() {
            return false;
        }
        if self.hud.sandbox {
            return self.hud.facts.phase.is_none() || self.hud_seat().is_some();
        }
        if self.hud.facts.catching_up {
            return false;
        }
        let me = self.hud_seat();
        me.is_some() && self.hud.facts.active_seat == me
    }

    /// Bots can share their host's connection. Only another human on that connection
    /// makes "Your Turn" ambiguous, including when sharing a keyboard in an online room.
    fn shared_keyboard(&self) -> bool {
        let Some(room) = &self.room else {
            return false;
        };
        let seats = &room.lobby.seats;
        let Some(owner) = room.seat.and_then(|me| seats.get(usize::from(me.0))?.owner) else {
            return false;
        };
        seats
            .iter()
            .filter(|s| s.kind == proto::SeatKind::Human && s.owner == Some(owner))
            .nth(1)
            .is_some()
    }

    /// What this room calls its Live Trial.
    fn live_name(&self) -> &'static str {
        (self.room.as_ref())
            .and_then(|r| LiveMode::of(&r.lobby.config))
            .unwrap_or(LiveMode::Standing)
            .name()
    }

    fn turn_banner(&self, phase: Option<TurnPhase>, mine: bool) -> String {
        if let Some(l) = self.hud.facts.live.filter(|_| !self.hud.sandbox) {
            if self.hud.facts.catching_up {
                return "Catching up...".into();
            }
            if l.syncing {
                // The arena accepts a pick before the clock settles. During
                // that interval show the action, without a stale countdown.
                if l.down_ticks
                    .is_some_and(|n| (1..=sim::RESPAWN_PICK_TICKS).contains(&n))
                    && self.hud.net != Some(crate::TransportState::Reconnecting)
                {
                    return "Choose respawn".into();
                }
                return "Syncing…".into();
            }
            return match l.down_ticks {
                // `lives-spec.md` §6: 2 s of knockout, then the pick window.
                Some(t) if t > sim::RESPAWN_PICK_TICKS => "Knocked out".into(),
                Some(t) => match (l.dropping_in, self.layout) {
                    (None, _) => format!("Choose respawn · {}s", t.div_ceil(60)),
                    (Some(0), _) => "Dropping you in".into(),
                    (Some(wait), layout) => {
                        let how = match layout {
                            crate::LayoutMode::CompactTouch => "tap",
                            _ => "move",
                        };
                        let secs = wait.div_ceil(60);
                        format!("Dropping you in · {secs}s · {how} to choose")
                    }
                },
                None if l.lives == 0 => "Eliminated · Watching".into(),
                None if self.hud.facts.full_tide => "Final tide".into(),
                None if !mine => "Watching".into(),
                None if l.shield_ticks > 0 => "Shielded".into(),
                None => self.live_name().into(),
            };
        }
        if phase == Some(TurnPhase::Sandbox) {
            return if mine {
                "Practice".into()
            } else {
                "Watching".into()
            };
        }
        if self.hud.facts.catching_up {
            return "Catching up...".into();
        }
        if mine && !self.shared_keyboard() {
            return "Your Turn".into();
        }
        let Some(active) = self.hud.facts.active_seat else {
            return "Enemy Turn".into();
        };
        let name = self
            .room
            .as_ref()
            .and_then(|r| r.lobby.seats.get(usize::from(active.0)))
            .map(|seat| seat.name.trim())
            .filter(|name| !name.is_empty())
            .or_else(|| {
                self.hud
                    .facts
                    .artificers
                    .iter()
                    .find(|w| w.seat == Some(active))
                    .map(|w| w.name.trim())
                    .filter(|name| !name.is_empty())
            });
        match name {
            Some(name) => format!("{name}'s Turn"),
            None if mine => format!("Player {}'s Turn", usize::from(active.0) + 1),
            None => "Enemy Turn".into(),
        }
    }

    fn active_hover(&self) -> u8 {
        let f = &self.hud.facts;
        f.active_artificer
            .and_then(|id| f.artificers.iter().find(|w| w.id == id))
            .map_or(0, |w| w.hover)
    }

    /// In a Live Trial: the local Artificer is down or out, so it can neither move nor cast.
    pub fn live_sidelined(&self) -> bool {
        self.hud
            .facts
            .live
            .is_some_and(|l| l.down_ticks.is_some() || l.lives == 0)
    }

    /// In a Live Trial on a touch layout: the local Artificer is down or out, so the arena under
    /// the player cards and the Feedback pill takes taps for the respawn pick
    /// (`lives-spec.md` §6).
    pub fn touch_pick_through(&self) -> bool {
        self.layout == crate::LayoutMode::CompactTouch && !self.watching() && self.live_sidelined()
    }

    pub fn dock_cooldowns(&self) -> DockCooldowns {
        let h = &self.hud;
        DockCooldowns {
            spells: if h.no_cooldowns {
                [0; sim::SLOTS]
            } else {
                h.facts.spell_cooldowns
            },
            swift: if h.no_cooldowns {
                0
            } else {
                h.facts.swift_cooldown
            },
            swift_used: h.facts.swift_used && !h.sandbox,
            live: h.facts.live.is_some(),
        }
    }

    fn can_act(&self) -> bool {
        !self.live_sidelined()
            && self.my_turn()
            && matches!(
                self.hud.facts.phase,
                Some(TurnPhase::Action | TurnPhase::Sandbox)
            )
    }

    pub fn can_move(&self) -> bool {
        !self.live_sidelined()
            && self.my_turn()
            && matches!(
                self.hud.facts.phase,
                Some(TurnPhase::Action | TurnPhase::Retreat | TurnPhase::Sandbox)
            )
    }

    pub(super) fn hud_tick(&mut self, dt_ms: u32) {
        self.hud.pass_confirm_ms = self.hud.pass_confirm_ms.saturating_sub(dt_ms);
        if !(self.my_turn() && self.hud.facts.phase == Some(TurnPhase::Action)) {
            self.hud.pass_confirm_ms = 0;
        }
    }

    pub(super) fn hud_facts_updated(&mut self) {
        let my_action = self.my_turn() && self.hud.facts.phase == Some(TurnPhase::Action);
        if !my_action {
            self.hud.pass_confirm_ms = 0;
        } else if !self.hud.prev_my_action
            && !self.hud.no_cooldowns
            && let Some(w) = self.armed_spell()
        {
            // MF-P2-1: when a turn starts with the previously selected spell on cooldown,
            // auto-select the first ready slot (`0..7`) so the player never wastes an aim.
            if self.hud.facts.spell_cooldowns[usize::from(w)] > 0
                && let Some(ready) = (0..sim::SLOTS as u8)
                    .find(|&i| self.hud.facts.spell_cooldowns[usize::from(i)] == 0)
            {
                self.select_cast(CastSelection::Spell(ready));
            }
        }
        self.hud.prev_my_action = my_action;
    }

    fn cast_block(&self, choice: CastSelection) -> Option<String> {
        let f = &self.hud.facts;
        if !self.can_act() {
            return Some(
                if f.catching_up {
                    "Catching up. Casting is paused."
                } else if self.live_sidelined() {
                    "You can’t cast while down or out."
                } else if !self.my_turn() {
                    "Wait for your turn."
                } else {
                    "You can only cast during the action phase."
                }
                .into(),
            );
        }
        let cd = match choice {
            CastSelection::Spell(w) => {
                let Some(&cd) = f.spell_cooldowns.get(usize::from(w)) else {
                    return Some("Spell unavailable.".into());
                };
                if !self.hud.no_cooldowns
                    && cd == 0
                    && let Some(live) = f.live.filter(|l| l.recovery_ticks > 0)
                {
                    return Some(format!(
                        "Recovering for {}",
                        live_seconds(live.recovery_ticks)
                    ));
                }
                cd
            }
            CastSelection::Swift if f.swift_used && !self.hud.sandbox => {
                return Some("Swift already used this turn.".into());
            }
            CastSelection::Swift => f.swift_cooldown,
            CastSelection::Disarmed => return Some("Select a ready spell or Swift.".into()),
        };
        if self.hud.no_cooldowns || cd == 0 {
            return None;
        }
        let name = match choice {
            CastSelection::Spell(w) => format!("Spell {}", w + 1),
            _ => "Swift".into(),
        };
        Some(if f.live.is_some() {
            format!("{name} recharges in {cd}s")
        } else {
            format!(
                "{name} is on cooldown for {cd} turn{}",
                if cd == 1 { "" } else { "s" }
            )
        })
    }

    fn select_cast(&mut self, choice: CastSelection) {
        let blocked = self.cast_block(choice).is_some();
        let next = if blocked {
            CastSelection::Disarmed
        } else {
            choice
        };
        if self.hud.armed != next || blocked {
            self.hud.selection_revision = self.hud.selection_revision.wrapping_add(1);
            self.hud.armed = next;
            if let Some(aim) = &mut self.hud.facts.aim {
                aim.power = 0;
            }
        }
        self.hud.refused = blocked.then_some(choice);
        if blocked {
            self.reject_derived(ids::BADGE_HUD_CAST_WARN.id());
        }
    }

    pub(super) fn disabled_cast_selection(&mut self, id: &QaId) {
        if self.modals.is_empty()
            && matches!(self.screen, Screen::Match { .. })
            && let Some(choice) = CastSelection::from_button(id)
        {
            self.select_cast(choice);
        }
    }

    pub(super) fn hud_options(&self, id: &QaId) -> Option<Vec<(String, bool)>> {
        (id.as_str() == "select.sandbox.paint_mat").then(|| {
            (1..self.cat.material_count())
                .filter_map(|m| self.cat.tables.mat(sim::MatId(m)))
                .map(|p| (p.name.clone(), true))
                .collect()
        })
    }

    pub(super) fn sandbox_select(&mut self, option: &str) -> Vec<UiEffect> {
        let mat = self.cat.mat(option).or_else(|| {
            (1..self.cat.material_count()).map(sim::MatId).find(|&id| {
                self.cat
                    .tables
                    .mat(id)
                    .is_some_and(|p| crate::keywords::material_display(&p.name) == option)
            })
        });
        match mat {
            Some(m) => {
                self.hud.paint_mat = m.0;
                vec![UiEffect::Sandbox(SandboxOp::PaintMaterial(m))]
            }
            None => Vec::new(),
        }
    }

    pub(super) fn hud_key(&self, key: &str) -> Option<QaId> {
        if let Some(slot) = self.keybinds.spell_slot_for_key(key) {
            return ids::BTN_HUD_SPELL.at(u16::from(slot));
        }
        if self.keybinds.matches_key(KeyAction::Swift, key) {
            return Some(ids::BTN_HUD_UTILITY.id());
        }
        None
    }

    /// HUD button bound to a mouse button (`0..=4`), if any (e.g. side mouse button bound to Swift).
    pub fn hud_mouse(&self, button: u8) -> Option<QaId> {
        if let Some(slot) = self.keybinds.spell_slot_for_mouse(button) {
            return ids::BTN_HUD_SPELL.at(u16::from(slot));
        }
        if self.keybinds.matches_mouse(KeyAction::Swift, button) {
            return Some(ids::BTN_HUD_UTILITY.id());
        }
        None
    }

    pub(super) fn hud_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        if s == "btn.hud.touch.pass" {
            if self.hud.pass_confirm_ms > 0 {
                self.hud.pass_confirm_ms = 0;
                return vec![UiEffect::MatchAct {
                    act: Act::EndTurn,
                    target: None,
                }];
            }
            self.hud.pass_confirm_ms = PASS_CONFIRM_MS;
            return Vec::new();
        }
        self.hud.pass_confirm_ms = 0;
        if let Some(choice) = CastSelection::from_button(id) {
            self.select_cast(choice);
            return Vec::new();
        }
        match s {
            "btn.practice.return_lab" if self.hud.sandbox => return self.go_title(),
            "btn.hud.leave" => return self.go_title(),
            "btn.hud.follow" => self.hud.free = false,
            "btn.hud.watchers" => {
                let names = names_that_fit(&self.watcher_names());
                self.toast(ids::TOAST_PARTY_NOTICE, &names);
            }
            "btn.hud.pause" => self.open(Modal::Pause),
            "btn.hud.touch.cancel_cast" => {
                self.hud.refused = None;
                if let Some(aim) = &mut self.hud.facts.aim {
                    aim.power = 0;
                }
            }
            "toggle.sandbox.no_cooldowns" => {
                self.hud.no_cooldowns = !self.hud.no_cooldowns;
                return vec![UiEffect::Sandbox(SandboxOp::NoCooldowns(
                    self.hud.no_cooldowns,
                ))];
            }
            "toggle.sandbox.walk_dummies" if self.hud.sandbox && self.my_turn() => {
                // Wait for the logged input before showing the new setting.
                return vec![UiEffect::Sandbox(SandboxOp::WalkDummies(
                    !self.hud.facts.walking_dummies,
                ))];
            }
            "btn.sandbox.spawn_dummy" => return vec![UiEffect::Sandbox(SandboxOp::SpawnDummy)],
            "btn.sandbox.reset" => return vec![UiEffect::Sandbox(SandboxOp::Reset)],
            "btn.sandbox.craft" => return self.open_forge(Screen::Match { sandbox: true }),
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn hud_modal_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        match id.as_str() {
            "btn.pause.resume" => self.close(Modal::Pause),
            "btn.pause.controls" => self.hud.cheatsheet = !self.hud.cheatsheet,
            "btn.pause.settings" => self.open(Modal::Settings),
            "btn.pause.forfeit" => {
                if self.hud.sandbox {
                    return self.go_title();
                }
                self.open(Modal::ConfirmForfeit);
            }
            "btn.forfeit.cancel" => self.close(Modal::ConfirmForfeit),
            "btn.forfeit.confirm" => {
                if self.hud.sandbox {
                    return self.go_title();
                }
                self.modals.clear();
                self.set_pending(Pending::Concede);
                return vec![UiEffect::Concede];
            }
            "btn.post.rematch" if self.hud.continuing => {
                self.hud.post = None;
                self.hud.active = true;
                self.modals.clear();
                return self.party_on_screen_changed();
            }
            "btn.post.rematch" => {
                let kind = self.room.as_ref().map(|r| r.kind);
                match kind {
                    Some(super::lobby::RoomKind::Local) => {
                        self.modals.clear();
                        self.errs.clear();
                        self.hud = HudState {
                            net: self.hud.net,
                            ..HudState::default()
                        };
                        self.screen = Screen::LobbyRoom;
                        if let Some(r) = &mut self.room {
                            r.lobby.started = false;
                        }
                        self.set_pending(Pending::Start);
                        return vec![
                            UiEffect::Lobby(proto::LobbyOp::SetReady(true)),
                            UiEffect::Lobby(proto::LobbyOp::Start),
                        ];
                    }
                    Some(super::lobby::RoomKind::Relay) => {
                        let finished = self.room.as_ref().map(|r| r.lobby.room.clone());
                        if let Some(join) = finished.and_then(|f| self.party_next_match(&f)) {
                            return join;
                        }
                        let (name, mode) = self
                            .room
                            .as_ref()
                            .map(|r| {
                                let name = r
                                    .my_seat()
                                    .map(|s| s.name.clone())
                                    .filter(|n| !n.is_empty())
                                    .unwrap_or_else(|| self.profile_name.clone());
                                (name, r.lobby.config.mode)
                            })
                            .unwrap_or_else(|| (self.profile_name.clone(), MatchMode::Duel));
                        let rules = match self.room.take() {
                            Some(r) => RoomRules::Again(Box::new(r.lobby.config), r.lobby.level),
                            None => RoomRules::Mode(0),
                        };
                        self.modals.clear();
                        self.errs.clear();
                        self.hud = HudState::default();
                        self.screen = Screen::Title;
                        self.lobby.create_name = name.clone();
                        let create =
                            self.create_room(name, mode, crate::RoomTransport::Relay, rules);
                        return vec![UiEffect::LeaveRoom, create];
                    }
                    Some(super::lobby::RoomKind::P2pHost | super::lobby::RoomKind::P2pGuest)
                    | None => {}
                }
            }
            "btn.post.main_menu" => return self.go_title(),
            _ => {}
        }
        Vec::new()
    }

    /// They gave up and the others play on. The numbers follow once a reloaded page has caught up. Whoever
    /// watches on by then is not sent back to the summary.
    pub(super) fn match_continues(&mut self, facts: PostMatchFacts) -> Vec<UiEffect> {
        if !matches!(self.screen, Screen::Match { sandbox: false }) {
            return Vec::new();
        }
        if !std::mem::replace(&mut self.hud.continuing, true) {
            return self.match_over(facts);
        }
        if self.hud.post.is_some() {
            self.hud.post = Some(facts);
        }
        Vec::new()
    }

    pub(super) fn match_over(&mut self, facts: PostMatchFacts) -> Vec<UiEffect> {
        if !matches!(self.screen, Screen::Match { sandbox: false }) {
            return Vec::new();
        }
        if self.pending() == Some(Pending::Concede) {
            self.pending = None;
        }
        self.hud.facts.ticks_left = None;
        self.hud.facts.aim = None;
        let decided = facts.outcome.is_some();
        self.hud.post = Some(facts);
        self.hud.active = false;
        self.modals = vec![Modal::PostMatch];
        // Someone who forfeits leaves a match the others still play.
        let mut out = self.party_on_screen_changed();
        if decided {
            out.extend(self.party_on_match_over());
        }
        out
    }

    pub(super) fn world_op(&mut self, op: CanvasOp) -> Vec<UiEffect> {
        match op {
            CanvasOp::ClickAt { x, y } => {
                if !self.can_act() {
                    return Vec::new();
                }
                if self.hud.armed == CastSelection::Disarmed {
                    return Vec::new();
                }
                // A cooldown or recovery can start between press and release.
                self.select_cast(self.hud.armed);
                let act = match self.hud.armed {
                    CastSelection::Spell(slot) => Act::Cast { slot, power: 100 },
                    CastSelection::Swift => Act::Swift { power: 100 },
                    CastSelection::Disarmed => return Vec::new(),
                };
                self.hud.pass_confirm_ms = 0;
                vec![UiEffect::MatchAct {
                    act,
                    target: Some((x, y)),
                }]
            }
            CanvasOp::Paint { x, y } => self.world_paint(&[(x, y)]),
            CanvasOp::StrokeStart { x, y } => {
                self.hud.painting = Some((x, y));
                self.world_paint(&[(x, y)])
            }
            // From the last sample to this one: a fast pointer skips everything between.
            CanvasOp::StrokeMove { x, y } => {
                let from = self.hud.painting.replace((x, y)).unwrap_or((x, y));
                self.world_paint(&[from, (x, y)])
            }
            CanvasOp::StrokeEnd { .. } => Vec::new(),
            CanvasOp::DragPath(p) => {
                let p: Vec<_> = p.into_iter().take(1024).collect();
                self.world_paint(&p)
            }
        }
    }

    /// The points of a brush stroke, one cell each. The shell joins them.
    fn world_paint(&mut self, pts: &[(i32, i32)]) -> Vec<UiEffect> {
        if !self.hud.sandbox || !self.my_turn() {
            return Vec::new();
        }
        let v = self.hud.paint_mat;
        let cells: Vec<_> = pts
            .iter()
            .filter_map(|&(x, y)| {
                let (x, y) = (u16::try_from(x).ok()?, u16::try_from(y).ok()?);
                Some(PaintedCell { x, y, v })
            })
            .collect();
        if cells.is_empty() {
            return Vec::new();
        }
        vec![UiEffect::Painted {
            canvas: ids::CANVAS_HUD_WORLD.id(),
            cells,
        }]
    }

    pub(super) fn view_hud(&self, v: &mut View, sandbox: bool) {
        let h = &self.hud;
        let f = &h.facts;
        let phase = f.phase;
        let mut world = UiNode::new(Role::Canvas, "World");
        if let Some(r) = &h.readout {
            world = world.val(r.clone());
        }
        v.put(ids::CANVAS_HUD_WORLD, world.on(!sandbox || self.my_turn()));
        v.put(
            ids::HUD_PHASE,
            UiNode::new(Role::Hud, "Phase").val(phase_name(phase)),
        );
        let mine = self.my_turn();
        // Resolve the incoming seat once for both the persistent banner and the intro flash.
        let watching = self.watching();
        let live_viewer = watching
            && self
                .room
                .as_ref()
                .is_some_and(|r| r.seat.is_none() && r.lobby.config.mode == sim::MatchMode::Live);
        let progress = f.live.and_then(|l| l.catch_up_percent);
        let banner = if let Some(percent) = progress {
            format!("Catching up {percent}%")
        } else if live_viewer {
            match f.live {
                None => "Waiting for the 5 s delay…".into(),
                Some(_) => format!("{} · 5 s behind", self.live_name()),
            }
        } else if watching && f.live.is_some() {
            // They gave up and stay to the end. Nobody has a turn.
            format!("Watching · {}", self.live_name())
        } else if watching {
            let name = f
                .active_seat
                .and_then(|s| self.room.as_ref()?.lobby.seats.get(usize::from(s.0)))
                .map(|s| s.name.as_str());
            match name {
                Some(n) if phase == Some(TurnPhase::Retreat) => format!("{n}’s retreat"),
                Some(n) if self.layout == crate::LayoutMode::CompactTouch => {
                    format!("Watching · {n}")
                }
                Some(n) => format!("Watching · {n}’s turn"),
                None => "Watching".to_string(),
            }
        } else {
            self.turn_banner(phase, mine)
        };
        if !f.catching_up
            && let Some(c) = &f.callout
        {
            if c.eq_ignore_ascii_case("Your Turn!") {
                // A short turn can end before the callout expires.
                if mine && !sandbox {
                    v.put(
                        ids::HUD_TOAST_CALLOUT,
                        UiNode::new(Role::Toast, format!("{banner}!")),
                    );
                }
            } else {
                v.put(ids::HUD_TOAST_CALLOUT, UiNode::new(Role::Toast, c.clone()));
            }
        }
        let sync_banner = progress.is_some() || banner == "Catching up..." || banner == "Syncing…";
        v.put(
            ids::HUD_BANNER_TURN,
            UiNode::new(Role::Hud, "Turn")
                .val(banner)
                .sel(mine && !sandbox),
        );
        let unlimited_turn = self
            .room
            .as_ref()
            .is_some_and(|r| r.lobby.config.action_limit().is_none());
        let match_over = !h.active || h.post.is_some();
        let timer_val = if match_over {
            if unlimited_turn {
                "∞".to_owned()
            } else {
                "—".to_owned()
            }
        } else if unlimited_turn
            && matches!(
                phase,
                Some(TurnPhase::Action | TurnPhase::TurnIntro | TurnPhase::TurnResolve)
            )
        {
            "∞".to_owned()
        } else if let Some(l) = f.live {
            // Live Trial: the clock that matters is Sudden Death (hidden while syncing).
            match l.sudden_death_in {
                _ if l.syncing => "—".to_owned(),
                _ if f.full_tide => "LAVA".to_owned(),
                _ if l.sudden_death => "SD".to_owned(),
                Some(t) => {
                    let s = t.div_ceil(sim::TICKS_PER_SECOND);
                    format!("{}:{:02}", s / 60, s % 60)
                }
                None => "∞".to_owned(),
            }
        } else {
            f.ticks_left
                .map(|t| t.div_ceil(sim::TICKS_PER_SECOND))
                .map_or("∞".to_owned(), |s| s.to_string())
        };
        if !live_viewer || f.live.is_some() {
            v.put(
                ids::HUD_TIMER_TURN,
                UiNode::new(
                    Role::Hud,
                    if self.room.as_ref().is_some_and(|r| {
                        r.lobby.config.sudden_death.calamity == Some(sim::Calamity::AlchemicalStorm)
                    }) {
                        "Storm timer"
                    } else {
                        "Timer"
                    },
                )
                .val(timer_val),
            );
            let wind = i32::from(f.wind_pct);
            v.put(
                ids::HUD_WIND_VANE,
                UiNode::new(Role::Hud, "Wind").val(format!(
                    "{}{}.{:02}",
                    if wind < 0 { "-" } else { "+" },
                    wind.abs() / 100,
                    wind.abs() % 100
                )),
            );
        }
        if !(watching && f.live.is_some() || live_viewer) {
            v.put(
                ids::HUD_ROUND_COUNTER,
                match f.live {
                    Some(l) => UiNode::new(Role::Hud, "Lives").val(format!(
                        "{} {}",
                        l.lives,
                        if l.lives == 1 { "life" } else { "lives" }
                    )),
                    None => UiNode::new(Role::Hud, "Round").val(format!("Round {}", f.round)),
                },
            );
        }
        // Live Trial adds the local input delay, so playtesters can report what they had.
        // One line a playtester can read out: transport RTT, input delay, stutters.
        let input = f.live.filter(|_| !live_viewer).map_or(String::new(), |l| {
            let delay = l
                .input_delay_ms
                .map_or(String::new(), |ms| format!(" · input {ms}ms"));
            format!("{delay} · stutters {}/10s", l.stutters_10s)
        });
        let net = if f.catching_up || f.live.is_some_and(|l| l.syncing) {
            "Syncing...".to_owned()
        } else {
            match h.net {
                Some(TransportState::Relay { rtt_ms }) if rtt_ms == u16::MAX => {
                    "Relay —".to_owned()
                }
                Some(TransportState::Relay { rtt_ms }) => format!("Relay {rtt_ms}ms{input}"),
                Some(TransportState::P2p { rtt_ms }) if rtt_ms == u16::MAX => "P2P —".to_owned(),
                Some(TransportState::P2p { rtt_ms }) => format!("P2P {rtt_ms}ms{input}"),
                Some(TransportState::Reconnecting) => "Syncing...".to_owned(),
                Some(TransportState::Local) | None => "Local".to_owned(),
            }
        };
        if !sync_banner {
            v.put(
                ids::HUD_NET_TRANSPORT,
                UiNode::new(Role::Hud, "Network").val(net),
            );
        }
        if sandbox {
            v.put(
                ids::BTN_PRACTICE_RETURN_LAB,
                UiNode::new(Role::Button, "Back to Lab")
                    .tip("Leave Practice without resetting the arena for anyone else."),
            );
        }
        if watching {
            v.put(ids::BTN_HUD_LEAVE, UiNode::new(Role::Button, "Leave"));
            if h.free {
                v.put(
                    ids::BTN_HUD_FOLLOW,
                    UiNode::new(Role::Button, "Follow again"),
                );
            }
        } else {
            v.put(ids::BTN_HUD_PAUSE, UiNode::new(Role::Button, "Pause"));
        }
        let names = self.watcher_names();
        if !names.is_empty() {
            v.put(
                ids::BTN_HUD_WATCHERS,
                UiNode::new(Role::Button, format!("{} watching", names.len()))
                    .tip(names.join(" · ")),
            );
        }
        // On a phone, a Live Trial player who is down or out can neither move nor cast, and the
        // dock, move pad and aim row would cover arena it may want to tap to drop in on
        // (`lives-spec.md` §6). The banner, cards and Pause stay.
        let act = self.can_act();
        let touch_sidelined =
            watching || self.layout == crate::LayoutMode::CompactTouch && self.live_sidelined();
        if !touch_sidelined {
            v.put(ids::HUD_DOCK_SPELLS, UiNode::new(Role::Panel, "Spells"));
            let hover = self.active_hover();
            let book = self.hud_book_ref();
            let waits = self.dock_cooldowns();
            self.ensure_hud_tooltips(book, waits.live);
            let cached_tips = self.hud_tooltip_cache.borrow();
            let cached = cached_tips.as_ref().expect("hud tooltip cache populated");
            let recovery_ticks = f.live.map_or(0, |l| l.recovery_ticks);
            let recovering = recovery_ticks > 0 && !h.no_cooldowns;
            for w in 0..sim::SLOTS as u8 {
                let cd = waits.spells[usize::from(w)];
                let Some(entry) = cached.spells[usize::from(w)].as_ref() else {
                    continue;
                };
                let hint = KeyAction::for_spell_slot(w)
                    .map(|a| self.keybinds.hint(a))
                    .unwrap_or_else(|| (w + 1).to_string());
                // Keep HUD Ultimate labels free of raw `★` (which triggers glyph fallback in
                // PixelifySans); the view renders a dedicated pixel star icon + gold trim instead.
                let label = format!("[{hint}] {}", entry.name);
                let mut spell_node = UiNode::new(Role::Button, label)
                    .on(act && cd == 0 && !recovering)
                    .sel(h.armed == CastSelection::Spell(w))
                    .val(waits.label(cd));
                spell_node.tooltip = Some(entry.with_status(waits, cd, f.round, recovery_ticks));
                v.fam(ids::BTN_HUD_SPELL, usize::from(w), spell_node);
            }
            let swift_cd = waits.swift;
            let swift_used = waits.swift_used;
            let swift_hint = self.keybinds.hint(KeyAction::Swift);
            let mut swift_node = UiNode::new(
                Role::Button,
                format!(
                    "[{swift_hint}] {}",
                    cached.swift.name.as_deref().unwrap_or("Swift")
                ),
            )
            .on(act && !swift_used && swift_cd == 0)
            .sel(h.armed == CastSelection::Swift)
            .val(if swift_used {
                "USED".to_owned()
            } else {
                waits.label(swift_cd)
            });
            swift_node.tooltip = Some(cached.swift.with_status(waits, swift_cd, swift_used));
            v.put(ids::BTN_HUD_UTILITY, swift_node);
            v.put(
                ids::HUD_BAR_HOVER,
                UiNode::new(Role::Meter, "Hover").val(format!("{hover}/100")),
            );
        }
        if self.layout == crate::LayoutMode::CompactTouch && !touch_sidelined {
            if self.touch_controls == crate::TouchControlMode::Buttons {
                let can_move = self.can_move();
                for (id, label, bit) in [
                    (ids::HOLD_HUD_TOUCH_LEFT, "Left", sim::buttons::LEFT),
                    (ids::HOLD_HUD_TOUCH_RIGHT, "Right", sim::buttons::RIGHT),
                    (ids::HOLD_HUD_TOUCH_HOVER, "Hover", sim::buttons::HOVER),
                ] {
                    v.put(
                        id,
                        UiNode::new(Role::Hold, label)
                            .on(can_move)
                            .sel(self.holds & bit != 0),
                    );
                }
            }
            // A disabled Pass also blocks aiming in its touch rectangle.
            // Live Trial has no turns, so leave that part of the world clear.
            if f.live.is_none() {
                let can_pass = mine && phase == Some(TurnPhase::Action);
                let armed = can_pass && h.pass_confirm_ms > 0;
                v.put(
                    ids::BTN_HUD_TOUCH_PASS,
                    UiNode::new(Role::Button, if armed { "Pass?" } else { "Pass" })
                        .on(can_pass)
                        .sel(armed),
                );
            }
            if act && f.aim.is_some_and(|a| a.power > 0) {
                v.put(
                    ids::BTN_HUD_TOUCH_CANCEL_CAST,
                    UiNode::new(Role::Button, "× Cancel"),
                );
            }
        }
        match phase {
            Some(TurnPhase::Action | TurnPhase::Sandbox) if !touch_sidelined => {
                v.put(ids::HUD_WORLD_AIM_ARC, UiNode::new(Role::Hud, "Aim Arc"));
                let aim = f.aim.unwrap_or(crate::HudAim { angle: 0, power: 0 });
                v.put(
                    ids::HUD_AIM_ANGLE,
                    UiNode::new(Role::Hud, "Aim Angle").val(aim.angle.to_string()),
                );
                v.put(
                    ids::HUD_AIM_POWER,
                    UiNode::new(Role::Hud, "Aim Power").val(aim.power.to_string()),
                );
                v.put(
                    ids::HUD_SELECTED_SPELL,
                    UiNode::new(Role::Hud, "Selected Spell").val(match h.armed {
                        CastSelection::Spell(w) => (w + 1).to_string(),
                        CastSelection::Swift => "Swift".into(),
                        CastSelection::Disarmed => "None".into(),
                    }),
                );
            }
            Some(TurnPhase::Retreat) => {
                let ms = f.ticks_left.unwrap_or(0) * 1000 / sim::TICKS_PER_SECOND;
                v.put(
                    ids::HUD_BAR_RETREAT,
                    UiNode::new(Role::Meter, "Retreat!").val(format!(
                        "{}.{}s",
                        ms / 1000,
                        ms % 1000 / 100
                    )),
                );
                v.put(
                    ids::HUD_RETREAT_REMAINING_MS,
                    UiNode::new(Role::Hud, "Retreat ms").val(ms.to_string()),
                );
            }
            _ => {}
        }
        if !watching && let Some(choice) = h.refused {
            let mut n = UiNode::new(Role::Badge, "Cannot cast");
            n.error_text = Some(
                self.cast_block(choice)
                    .unwrap_or_else(|| "Select a ready spell or Swift.".into()),
            );
            v.put(ids::BADGE_HUD_CAST_WARN, n);
        }
        for wz in &f.artificers {
            let i = usize::from(wz.id.0);
            let base_name = if !wz.name.is_empty() {
                wz.name.as_str()
            } else {
                wz.seat
                    .and_then(|s| {
                        self.room
                            .as_ref()
                            .and_then(|r| r.lobby.seats.get(usize::from(s.0)))
                            .map(|seat| seat.name.as_str())
                    })
                    .filter(|n| !n.is_empty())
                    .unwrap_or("")
            };
            let label = if base_name.is_empty()
                || (sandbox && matches!(base_name, "Sandbox" | "Trial Lab"))
            {
                if wz.is_local {
                    "Artificer (You)".to_owned()
                } else {
                    format!("Artificer {}", i + 1)
                }
            } else if wz.is_local {
                format!("{base_name} (You)")
            } else {
                base_name.to_owned()
            };
            v.fam(
                ids::HUD_ARTIFICER_HP,
                i,
                UiNode::new(Role::Hud, label).val(wz.hp.to_string()),
            );
            if let Some((kind, gauge)) = wz.stain {
                let stain_name = format!("{kind:?}");
                let mut chips = vec!["Status Stain".to_owned(), format!("Gauge: {gauge}%")];
                use sim::tables::{StatusKind, StatusMod};
                if let Some(row) = self.cat.tables.statuses.get(kind as usize) {
                    for modifier in &row.modifiers {
                        match *modifier {
                            StatusMod::DamagePerTick(hit) => {
                                let name = match kind {
                                    StatusKind::Corroding => "Corrode",
                                    StatusKind::Choking => "Choke",
                                    StatusKind::Shocked => "Shock",
                                    _ => "Burn",
                                };
                                let rate =
                                    u32::from(hit) * (sim::TICKS_PER_SECOND / sim::DAMAGE_TICK);
                                chips.push(format!("{name} {rate} per second"));
                            }
                            StatusMod::DamageTakenPct { kind, pct } => {
                                chips.push(format!("{kind:?} {pct:+}%"))
                            }
                            _ => {}
                        }
                    }
                }
                let related: &[&str] = match stain_name.as_str() {
                    "Wet" => &["Burning", "Shocked"],
                    "Oiled" => &["Burning"],
                    "Burning" => &["Wet", "Oiled"],
                    "Corroding" => &["Acid"],
                    _ => &[],
                };
                v.fam(
                    ids::HUD_ARTIFICER_STAIN,
                    i,
                    UiNode::new(Role::Hud, "Stain")
                        .val(stain_name.clone())
                        .tip_full(
                            stain_name.clone(),
                            crate::keywords::stain_summary(&stain_name),
                            chips,
                            related.iter().copied(),
                        ),
                );
            }
            if let Some(lives) = wz.lives {
                let pips = "◆".repeat(usize::from(lives.min(9)));
                v.fam(
                    ids::HUD_ARTIFICER_LIVES,
                    i,
                    UiNode::new(Role::Hud, if wz.down { "Down" } else { "Lives" })
                        .val(if lives == 0 { "Out".to_owned() } else { pips })
                        // The crown.
                        .sel(wz.leads),
                );
            }
            if wz.danger {
                v.fam(
                    ids::HUD_ARTIFICER_DANGER,
                    i,
                    UiNode::new(Role::Hud, "!").tip_full(
                        "Hazard Warning",
                        "Standing on burning, submerged, or unstable ground",
                        ["Danger"],
                        std::iter::empty::<&str>(),
                    ),
                );
            }
        }
        if sandbox {
            v.put(
                ids::HUD_SANDBOX_TOOLBAR,
                UiNode::new(Role::Panel, "Practice"),
            );
            v.put(
                ids::TOGGLE_SANDBOX_NO_COOLDOWNS,
                UiNode::new(Role::Toggle, "No Cooldowns")
                    .sel(h.no_cooldowns)
                    .on(mine),
            );
            let mat = self
                .cat
                .tables
                .mat(sim::MatId(h.paint_mat))
                .map_or(String::new(), |p| p.name.clone());
            v.put(
                ids::SELECT_SANDBOX_PAINT_MAT,
                UiNode::new(Role::Select, "Live Paint Material").on(mine)
                    .val(mat)
                    .tip_full(
                        "Live Paint Material",
                        "Choose a material, then Shift+Click or Shift+Drag on the arena to paint cells live without casting.",
                        ["Shift+Click / Shift+Drag"],
                        std::iter::empty::<&str>(),
                    ),
            );
            v.put(
                ids::BTN_SANDBOX_SPAWN_DUMMY,
                UiNode::new(Role::Button, "Spawn Dummy").on(mine),
            );
            v.put(
                ids::TOGGLE_SANDBOX_WALK_DUMMIES,
                UiNode::new(Role::Toggle, "Walk Dummies")
                    .sel(f.walking_dummies)
                    .on(mine),
            );
            v.put(
                ids::BTN_SANDBOX_RESET,
                UiNode::new(Role::Button, "Reset Terrain").on(mine),
            );
            v.put(
                ids::BTN_SANDBOX_CRAFT,
                UiNode::new(Role::Button, "Open Spellcraft"),
            );
        }
    }

    pub(super) fn view_hud_modal(&self, v: &mut View, m: Modal) {
        let h = &self.hud;
        match m {
            Modal::Pause => {
                v.put(ids::BTN_PAUSE_RESUME, UiNode::new(Role::Button, "Resume"));
                let online = self
                    .room
                    .as_ref()
                    .is_some_and(|r| r.kind != super::lobby::RoomKind::Local);
                if online && !h.sandbox {
                    v.put(
                        ids::BADGE_PAUSE_LIVE_CLOCK,
                        UiNode::new(
                            Role::Badge,
                            if h.facts.live.is_some() {
                                "Live Trial keeps running online"
                            } else {
                                "The turn timer keeps running online"
                            },
                        ),
                    );
                }
                v.put(
                    ids::BTN_PAUSE_CONTROLS,
                    UiNode::new(Role::Button, "Controls").sel(h.cheatsheet),
                );
                if h.cheatsheet {
                    let help = if self.layout == crate::LayoutMode::CompactTouch {
                        match self.touch_controls {
                            crate::TouchControlMode::Joystick => {
                                "Left thumbstick move, up to jump, hold to hover · Drag right arena to aim · Release to cast · Pinch to zoom".to_owned()
                            }
                            crate::TouchControlMode::Buttons => {
                                "Left pad move, up to jump, hold to hover · Drag arena to aim · Release to cast · Pinch to zoom".to_owned()
                            }
                        }
                    } else {
                        format!(
                            "{}/{} walk · {} jump, hold to hover · {}-{} spells · {} & {} shortcuts · {} swift · {} center · Esc pause",
                            self.keybinds.hint(KeyAction::MoveLeft),
                            self.keybinds.hint(KeyAction::MoveRight),
                            self.keybinds.hint(KeyAction::Hover),
                            self.keybinds.hint(KeyAction::Spell1),
                            self.keybinds.hint(KeyAction::Spell5),
                            self.keybinds.hint(KeyAction::Ultimate1),
                            self.keybinds.hint(KeyAction::Ultimate2),
                            self.keybinds.hint(KeyAction::Swift),
                            self.keybinds.hint(KeyAction::CenterCamera),
                        )
                    };
                    v.put(ids::PANEL_PAUSE_CHEATSHEET, UiNode::new(Role::Panel, help));
                }
                v.put(
                    ids::BTN_PAUSE_SETTINGS,
                    UiNode::new(Role::Button, "Settings"),
                );
                v.put(
                    ids::BTN_PAUSE_FORFEIT,
                    UiNode::new(
                        Role::Button,
                        if h.sandbox { "Back to Lab" } else { "Forfeit" },
                    ),
                );
            }
            Modal::ConfirmForfeit => {
                v.put(
                    ids::BTN_FORFEIT_CONFIRM,
                    UiNode::new(Role::Button, "Confirm"),
                );
                v.put(ids::BTN_FORFEIT_CANCEL, UiNode::new(Role::Button, "Cancel"));
            }
            Modal::PostMatch => {
                let post = h.post.as_ref();
                let gave_up = post.is_some_and(|p| p.gave_up && p.outcome.is_none());
                let winner = match post.and_then(|p| p.outcome) {
                    Some(sim::Outcome::Win(team)) => {
                        let names: Vec<String> = post
                            .map(|p| {
                                p.rows
                                    .iter()
                                    .filter(|r| r.team == team)
                                    .map(|r| r.name.clone())
                                    .collect()
                            })
                            .unwrap_or_default();
                        if names.is_empty() {
                            format!("Team {} wins", u16::from(team.0) + 1)
                        } else if names.len() > 1 {
                            format!("{} — Last team standing", names.join(" & "))
                        } else {
                            format!("{} — Last Artificer Standing", names.join(" & "))
                        }
                    }
                    Some(sim::Outcome::Draw) => "Mutual Annihilation — Draw".to_owned(),
                    // Nobody has won yet, and the others are still at it. The result follows.
                    // A page that still catches up doesn't know: the match may be over.
                    None if gave_up && h.continuing && post.is_some_and(|p| p.rows.is_empty()) => {
                        "You gave up".to_owned()
                    }
                    None if gave_up && h.continuing => "You gave up · the match goes on".to_owned(),
                    // This page has left the room and hears no more of it.
                    None if gave_up => "You gave up before the end".to_owned(),
                    None => "No Contest".to_owned(),
                };
                let label = if gave_up { "" } else { "Winner" };
                v.put(
                    ids::READOUT_POST_WINNER,
                    UiNode::new(Role::Readout, label).val(winner),
                );
                if let Some(why) = post.and_then(|p| p.why.as_deref()) {
                    v.put(ids::READOUT_POST_WHY, UiNode::new(Role::Readout, why));
                }
                let rows = post.map_or(0, |p| p.rows.len());
                if h.result_only
                    && let Some(result) = post
                {
                    if let Some(text) = &result.highlight {
                        v.put(ids::BADGE_POST_HIGHLIGHT, UiNode::new(Role::Badge, text));
                    }
                    v.put(
                        ids::BTN_POST_MAIN_MENU,
                        UiNode::new(Role::Button, "Back to Lab"),
                    );
                    return;
                }
                let table = post
                    .map(|p| p.rows.iter().map(score_line).collect::<Vec<_>>().join("; "))
                    .unwrap_or_default();
                // Nothing to count yet on a page that is still catching up.
                if rows > 0 || !h.continuing {
                    v.put(
                    ids::LIST_POST_STATS,
                    UiNode::new(Role::List, format!("{rows} artificers")).val(table).tip_full(
                        "Indirect damage",
                        "Pools, fire, falls and even the rising tide can count toward your total. A hazard nobody made can count for the last attacker or the player taking a turn.",
                        std::iter::empty::<&str>(), std::iter::empty::<&str>(),
                    ),
                );
                }
                let next = self
                    .party_next_room()
                    .filter(|_| {
                        self.room
                            .as_ref()
                            .is_some_and(|r| r.kind == super::lobby::RoomKind::Relay)
                    })
                    .map(|name| format!("{name} opened the next room"));
                let waiting = next.is_some();
                if let Some(hl) = next.or_else(|| post.and_then(|p| p.highlight.clone())) {
                    v.put(ids::BADGE_POST_HIGHLIGHT, UiNode::new(Role::Badge, hl));
                }
                let forfeited_continuing = post.is_some_and(|p| p.outcome.is_none());
                let room_kind = self.room.as_ref().map(|r| r.kind);
                let rematch = match room_kind {
                    Some(super::lobby::RoomKind::Relay) if h.continuing => {
                        UiNode::new(Role::Button, "Keep watching").target("keep_watching")
                    }
                    Some(super::lobby::RoomKind::Relay)
                        if self.party.watching.is_some() && !waiting =>
                    {
                        UiNode::new(Role::Button, "Join Room")
                            .on(false)
                            .target("join_room")
                    }
                    Some(super::lobby::RoomKind::Local) => UiNode::new(Role::Button, "Rematch")
                        .on(!forfeited_continuing)
                        .target("rematch"),
                    Some(super::lobby::RoomKind::Relay) if waiting => {
                        UiNode::new(Role::Button, "Join Room")
                            .target("join_room")
                            .tip("Join your party's next match")
                    }
                    Some(super::lobby::RoomKind::Relay) => UiNode::new(Role::Button, "New Room")
                        .on(!forfeited_continuing)
                        .target("new_room"),
                    Some(super::lobby::RoomKind::P2pHost | super::lobby::RoomKind::P2pGuest) => {
                        UiNode::new(Role::Button, "Rematch")
                            .on(false)
                            .target("rematch")
                            .tip(if self.offers_p2p_host {
                                "Rematch isn't available for P2P yet — start a new P2P room"
                            } else {
                                "Rematch isn't available for P2P yet"
                            })
                    }
                    None => UiNode::new(Role::Button, "Rematch")
                        .on(false)
                        .target("rematch"),
                };
                v.put(ids::BTN_POST_REMATCH, rematch);
                v.put(
                    ids::BTN_POST_MAIN_MENU,
                    UiNode::new(
                        Role::Button,
                        if forfeited_continuing {
                            "Return to Lab"
                        } else {
                            "Back to Lab"
                        },
                    ),
                );
            }
            _ => {}
        }
    }
}

/// Prefer the names of the emitted shots and their timing over a clipped list
/// of modifiers. Drop the material names first if space runs out.
fn short_cast(t: &sim::Tables, spell: &sim::SpellRef, limit: usize) -> Option<String> {
    use sim::tables::{ModuleKind, TriggerKind};
    let rail = &spell.0;
    let counts = sim::spell_shot_counts(t, rail);
    // A terminal Split has no following emitter. Its shape and total ray
    // count complete the bounce cue, even for a single Ball.
    let rebound = rail
        .iter()
        .rposition(|r| {
            t.modules
                .get(usize::from(r.module))
                .is_some_and(|m| m.id == "on_bounce")
        })
        .and_then(|i| {
            let (rays, ring, terminal) = sim::split_info(t, rail, i + 1)?;
            (terminal && rays > 1).then_some((i, rays, ring))
        });
    if rebound.is_none() && counts.iter().filter(|&&n| n > 0).count() < 2 {
        return None;
    }
    let targets = sim::rune_targets(t, rail);
    let activity = sim::rune_activity(t, rail);
    let render = |materials: bool| {
        let mut text = String::new();
        let mut first = true;
        for (i, r) in rail.iter().enumerate() {
            if activity.get(i) != Some(&true) {
                continue;
            }
            let Some(&Some(shot)) = targets.get(i) else {
                continue;
            };
            let m = t.modules.get(usize::from(r.module))?;
            if let ModuleKind::Trigger(kind) = m.kind {
                let cue = match kind {
                    TriggerKind::Timer { ticks: 30 } => "0.5s".to_owned(),
                    TriggerKind::Timer { ticks: 90 } => "1.5s".to_owned(),
                    TriggerKind::Timer { ticks } => format!("{ticks} ticks"),
                    TriggerKind::Apex => "peak".to_owned(),
                    TriggerKind::OnImpact if m.id == "pulse" => "pulse".to_owned(),
                    TriggerKind::OnImpact => "impact".to_owned(),
                    TriggerKind::OnBounce => "bounce".to_owned(),
                };
                let cue =
                    super::forge::release_cue(t, rail, usize::from(shot), &m.id).unwrap_or(cue);
                let each = if counts[usize::from(shot)] > 1 {
                    " each"
                } else {
                    ""
                };
                text.push_str(&format!(" · {cue}{each} · "));
                if let Some((_, rays, ring)) = rebound.filter(|(at, ..)| *at == i) {
                    let shape = if ring { "Ring" } else { "Fan" };
                    text.push_str(&format!("{shape} ×{rays}"));
                    break;
                }
                first = true;
            } else if counts[i] > 0 {
                if !first {
                    text.push_str(" + ");
                }
                first = false;
                if counts[i] > 1 {
                    text.push_str(&format!("{}x ", counts[i]));
                }
                if materials && let Some(mat) = r.material.and_then(|id| t.mat(id)) {
                    text.push_str(crate::keywords::material_display(&mat.name));
                    text.push(' ');
                }
                text.push_str(&crate::human_id(&m.id));
            }
        }
        Some(text)
    };
    let named = render(true)?;
    if named.chars().count() <= limit {
        Some(named)
    } else {
        render(false)
    }
}

/// Whole names as far as they fit, and how many more there are.
fn names_that_fit(names: &[String]) -> String {
    let most = super::message_limit(ids::TOAST_PARTY_NOTICE.0);
    let fits = |line: &String| line.chars().count() <= most;
    let some = |shown: usize| {
        let more = names.len() - shown;
        format!("{} · {more} more", names[..shown].join(" · "))
    };
    let all = Some(names.join(" · ")).filter(fits);
    all.or_else(|| (1..names.len()).rev().map(some).find(fits))
        .unwrap_or_default()
}

#[cfg(test)]
pub(super) mod tests {
    #[test]
    fn many_watchers_are_whole_names_and_a_number() {
        let names = |n: usize| -> Vec<String> {
            (0..n)
                .map(|i| format!("Sixteen letters{}", i % 10))
                .collect()
        };
        let all = super::names_that_fit(&names(8));
        assert_eq!(all.matches("Sixteen letters").count(), 8);
        assert!(!all.contains("more"), "{all}");
        let some = super::names_that_fit(&names(16));
        let shown = some.matches("Sixteen letters").count();
        assert!(shown >= 6, "{some}");
        let end = format!("Sixteen letters{} · {} more", shown - 1, 16 - shown);
        assert!(some.ends_with(&end), "{some}");
        assert!(some.chars().count() <= crate::model::message_limit("toast.party.notice"));
        assert_eq!(super::names_that_fit(&names(1)), "Sixteen letters0");
    }

    use std::sync::Arc;

    use proto::{ConnId, LevelAck, LobbySeat, LobbyState, RoomCode, SeatKind};
    use sim::{ArtificerId, MatchConfig, SeatId, TeamId, TombstoneMask, TurnPhase};

    use crate::{Catalog, HudArtificer, HudFacts, UiAction, UiModel, ids};

    pub(in crate::model) fn two_player_lobby() -> LobbyState {
        LobbyState {
            room: RoomCode("ABC234".into()),
            admin: SeatId(0),
            config: MatchConfig::duel(),
            level: None,
            llm_think_s: 120,
            seats: vec![
                LobbySeat {
                    name: "Morgana".into(),
                    kind: SeatKind::Human,
                    team: TeamId(0),
                    ready: true,
                    spellbook: None,
                    skin: None,
                    tombstone: TombstoneMask::SOLID,
                    owner: Some(ConnId(1)),
                    level_ack: LevelAck::Ok,
                },
                LobbySeat {
                    name: "Hecate".into(),
                    kind: SeatKind::Human,
                    team: TeamId(1),
                    ready: true,
                    spellbook: None,
                    skin: None,
                    tombstone: TombstoneMask::SOLID,
                    owner: Some(ConnId(2)),
                    level_ack: LevelAck::Ok,
                },
            ],
            started: true,
        }
    }

    #[test]
    fn dock_shows_the_emitted_recipe_and_ignores_a_leading_idle_trigger() {
        let mut cat = Catalog::stub();
        let t = Arc::make_mut(&mut cat.tables);
        let fork = t
            .modules
            .iter_mut()
            .find(|m| m.id == "triple_cast")
            .unwrap();
        fork.mods.push(sim::tables::StatMod::Copies(3));
        let rune = |name: &str| sim::ModuleRef {
            module: t.modules.iter().position(|m| m.id == name).unwrap() as u8,
            material: None,
        };
        let idle = sim::SpellRef(vec![rune("on_impact"), rune("spark_bolt")]);
        let mixed = sim::SpellRef(vec![
            rune("triple_cast"),
            rune("spark_bolt"),
            rune("lobbed_bomb"),
        ]);
        let delayed = sim::SpellRef(vec![
            rune("triple_cast"),
            rune("spark_bolt"),
            rune("on_impact"),
            rune("lobbed_bomb"),
        ]);
        assert_eq!(super::short_cast(t, &idle, 45), None);
        assert_eq!(
            super::short_cast(t, &mixed, 45).as_deref(),
            Some("2x Spark Bolt + Lobbed Bomb")
        );
        assert_eq!(
            super::short_cast(t, &delayed, 45).as_deref(),
            Some("3x Spark Bolt · impact each · Lobbed Bomb")
        );
        let model = UiModel::new(Arc::new(cat), 7);
        let first = model.spell_tooltip(&idle, "Spark Bolt", 0);
        assert!(first.summary.contains("Fast low-gravity bolt"));
        assert!(!first.summary.contains("On Impact"));
        let second = model.spell_tooltip(&mixed, "Spark Bolt", 0);
        assert_eq!(second.summary, "3 shots · 2x Spark Bolt + Lobbed Bomb");
    }

    #[test]
    fn live_tooltips_compare_actual_delays_and_keep_the_turn_rail_intact() {
        let set = content::load(&content::builtin::files()).unwrap();
        let mut cat = Catalog::stub();
        cat.tables = Arc::new(content::compile(&set).unwrap());
        let t = cat.tables.clone();
        let spell = |text| content::starter::recipe(&t, 0, text).unwrap();
        let mut model = UiModel::new(Arc::new(cat), 7);
        let dart = spell("ball straight trail cooldown_up");
        let turn = model.spell_tooltip(&dart, "Dart", 1);
        assert!(turn.summary.contains("Cooldown −1 turn"));
        assert!(turn.chips.iter().any(|c| c == "Cooldown: 1 turn"));

        model.hud.facts.live = Some(crate::HudLive {
            lives: 4,
            ..Default::default()
        });
        for (text, expected) in [
            ("ball straight trail cooldown_up", "Cooldown 5s to 1.2s"),
            (
                "ball explosive size_up cooldown_up",
                "Cooldown 7.5s to 2.5s",
            ),
            (
                "ball explosive size_up cooldown_up cooldown_up",
                "Cooldown 7.5s to 1.2s",
            ),
            (
                "ball explosive black_hole size_up power_up force_up cooldown_up",
                "Cooldown 30.5s to 25.5s",
            ),
            ("gas duration_up", "Cloud +5s"),
            ("line volcano duration_up", "Field · 10s"),
            ("liquid:Water duration_up when_near ball", "Sensor · 15s"),
            ("ball duration_up short_fuse gas", "5.5s"),
        ] {
            let tip = model.spell_tooltip(&spell(text), "Test", 2);
            assert!(tip.summary.contains(expected), "{text}: {}", tip.summary);
            assert!(!tip.summary.contains(" turn"));
            assert!(tip.chips.iter().any(|c| c == "Ready in 2 seconds"));
        }
        let ready = model.spell_tooltip(&spell("ball cooldown_up"), "Ball", 0);
        assert!(!ready.summary.contains("Cooldown"));
        assert!(ready.chips.iter().any(|c| c == "Every turn · 1.2s live"));
        model.hud.facts.live.as_mut().unwrap().recovery_ticks = 35;
        let recovering = model.spell_tooltip(&dart, "Dart", 0);
        assert!(recovering.chips.iter().any(|c| c == "Recovering 0.6s"));
        let swift = model.swift_tooltip(3, false);
        assert!(!swift.summary.contains("turn"));
        assert!(swift.chips.iter().any(|c| c == "Ready in 3 seconds"));
        assert!(swift.chips.iter().all(|c| !c.contains("turn")));
    }

    #[test]
    fn short_dock_names_terminal_splits_and_keeps_linked_bounces_distinct() {
        let set = content::load(&content::builtin::files()).unwrap();
        let t = content::compile(&set).unwrap();
        let caption = |keys: &[&str]| {
            let spell = sim::SpellRef(
                keys.iter()
                    .map(|&key| sim::ModuleRef {
                        module: t.modules.iter().position(|m| m.id == key).unwrap() as u8,
                        material: None,
                    })
                    .collect(),
            );
            super::short_cast(&t, &spell, 45).unwrap()
        };
        assert_eq!(
            caption(&["ball", "bounce", "on_bounce", "split"]),
            "Ball · bounce · Fan ×2"
        );
        assert_eq!(
            caption(&[
                "gas",
                "on_impact",
                "ball",
                "bounce",
                "on_bounce",
                "split",
                "split_ring"
            ]),
            "Gas · impact · Ball · bounce · Ring ×3"
        );
        assert_eq!(
            caption(&["ball", "bounce", "on_bounce", "split", "gas"]),
            "Ball · bounce · 2x Gas"
        );
        assert_eq!(
            caption(&["ball", "duration_up", "short_fuse", "gas"]),
            "Ball · 5.5s · Gas"
        );
    }

    #[test]
    fn hot_seat_handoff_names_and_colours_follow_each_local_human() {
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            m.set_layout(layout);
            let mut lobby = two_player_lobby();
            lobby.seats[1].owner = lobby.seats[0].owner;
            lobby.seats[0].name = "Artificer-1234".into();
            lobby.seats[1].name = "Artificer-123 2".into();
            let _ = m.update(UiAction::RoomJoined {
                lobby: Box::new(lobby),
                seat: Some(SeatId(0)),
            });
            for (seat, name) in [(0, "Artificer-1234"), (1, "Artificer-123 2")] {
                let mut facts = HudFacts {
                    active_seat: Some(SeatId(seat)),
                    phase: Some(TurnPhase::TurnIntro),
                    callout: Some("Your Turn!".into()),
                    ..HudFacts::default()
                };
                let _ = m.update(UiAction::HudFacts(Box::new(facts.clone())));
                assert!(m.my_turn());
                assert_eq!(m.hud_seat(), facts.active_seat); // player_color index
                let intro = m.view();
                assert_eq!(
                    intro.nodes[&ids::HUD_TOAST_CALLOUT.id()].label,
                    format!("{name}'s Turn!")
                );
                facts.phase = Some(TurnPhase::Action);
                facts.callout = Some("SUDDEN DEATH!".into());
                let _ = m.update(UiAction::HudFacts(Box::new(facts)));
                let action = m.view();
                assert_eq!(
                    action.nodes[&ids::HUD_BANNER_TURN.id()].value,
                    Some(format!("{name}'s Turn"))
                );
                assert!(action.nodes[&ids::HUD_BANNER_TURN.id()].selected);
                assert_eq!(
                    action.nodes[&ids::HUD_TOAST_CALLOUT.id()].label,
                    "SUDDEN DEATH!"
                );
            }
        }
    }

    #[test]
    fn owned_bot_and_remote_human_do_not_share_the_keyboard() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        let mut lobby = two_player_lobby();
        let mut bot = lobby.seats[0].clone();
        bot.kind = SeatKind::Bot(proto::BotKind::Easy);
        bot.name = "Easy Bot".into();
        lobby.seats.push(bot);
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(0)),
        });
        for (seat, banner) in [
            (0, "Your Turn"),
            (1, "Hecate's Turn"),
            (2, "Easy Bot's Turn"),
        ] {
            let _ = m.update(UiAction::HudFacts(Box::new(HudFacts {
                active_seat: Some(SeatId(seat)),
                phase: Some(TurnPhase::Action),
                callout: Some("Your Turn!".into()),
                ..HudFacts::default()
            })));
            let s = m.view();
            assert_eq!(m.my_turn(), seat == 0);
            assert_eq!(
                s.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
                Some(banner)
            );
            assert_eq!(
                s.nodes
                    .get(&ids::HUD_TOAST_CALLOUT.id())
                    .map(|n| n.label.as_str()),
                (seat == 0).then_some("Your Turn!")
            );
        }
    }

    #[test]
    fn keeping_watch_after_a_forfeit_preserves_the_player_connection() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        m.update(UiAction::ContinuingMatch(Box::new(crate::PostMatchFacts {
            gave_up: false,
            why: None,
            outcome: None,
            rows: vec![],
            highlight: None,
            cast_log: vec![],
            has_replay: false,
            knockout_without_line: false,
        })));
        m.update(UiAction::Tick { dt_ms: 600 });
        assert_eq!(
            m.view().nodes[&ids::BTN_POST_REMATCH.id()].label,
            "Keep watching"
        );
        let effects = m.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
        assert!(!effects.iter().any(|e| matches!(
            e,
            crate::UiEffect::LeaveRoom | crate::UiEffect::WatchRoom { .. }
        )));
        assert!(m.watching());
        assert_eq!(m.room().unwrap().seat, Some(SeatId(0)));
        assert!(m.view().nodes.contains_key(&ids::BTN_HUD_LEAVE.id()));
    }

    /// Whoever is out of a Live Trial for good watches it in real time, also after a reload, and has no
    /// controls. They are not one of the viewers who see it five seconds later.
    #[test]
    fn a_player_who_left_the_trial_only_watches() {
        for left in [false, true] {
            let mut m = local_action_model();
            m.room.as_mut().unwrap().kind = crate::model::lobby::RoomKind::Relay;
            m.hud.facts.live = Some(crate::HudLive {
                lives: 3,
                left,
                ..Default::default()
            });
            assert_eq!(m.watching(), left);
            assert_eq!(m.my_turn(), !left);
            let nodes = m.view().nodes;
            let bar = nodes[&ids::HUD_BANNER_TURN.id()].value.clone().unwrap();
            assert_eq!(bar.starts_with("Watching · "), left, "{bar}");
            assert!(!bar.contains("behind"), "{bar}");
            assert_eq!(nodes.contains_key(&ids::HUD_ROUND_COUNTER.id()), !left);
            assert_eq!(nodes.contains_key(&ids::BTN_HUD_LEAVE.id()), left);
        }
    }

    #[test]
    fn the_numbers_after_giving_up_follow_only_into_an_open_summary() {
        for watches_on in [false, true] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            m.update(UiAction::RoomJoined {
                lobby: Box::new(two_player_lobby()),
                seat: Some(SeatId(0)),
            });
            let facts = |rows| {
                UiAction::ContinuingMatch(Box::new(crate::PostMatchFacts {
                    gave_up: true,
                    why: None,
                    outcome: None,
                    rows,
                    highlight: None,
                    cast_log: vec![],
                    has_replay: false,
                    knockout_without_line: false,
                }))
            };
            let list = ids::LIST_POST_STATS.id();
            // From the match before.
            m.replay.has_latest_replay = true;
            m.update(facts(vec![]));
            m.update(UiAction::Tick { dt_ms: 600 });
            for id in [ids::BTN_POST_WATCH_REPLAY, ids::BTN_POST_EXPORT_REPLAY] {
                assert!(!m.view().nodes[&id.id()].enabled, "{id:?}");
            }
            assert!(!m.view().nodes.contains_key(&list));
            assert!(!m.view().nodes.contains_key(&ids::PANEL_POST_CAST_LOG.id()));
            if watches_on {
                m.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
            }
            m.update(facts(vec![crate::PostMatchRow {
                name: "Morgana".into(),
                team: TeamId(0),
                survived_ticks: 60,
                damage_dealt: 0,
                env_damage: 0,
                self_damage: 0,
                kos: 0,
                stolen: 0,
            }]));
            assert_eq!(m.view().open_modals.is_empty(), watches_on);
            assert_eq!(m.view().nodes.contains_key(&list), !watches_on);
        }
    }

    /// Players, viewers and whoever came back mid-match have the room's settings, and so its name.
    #[test]
    fn the_hud_names_the_live_mode_for_players_and_viewers() {
        for w in &crate::model::live_mode::WORDS {
            for (seat, banner) in [
                (Some(SeatId(0)), w.name.to_owned()),
                (None, format!("{} · 5 s behind", w.name)),
            ] {
                let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
                let mut lobby = two_player_lobby();
                w.mode.set(&mut lobby.config);
                m.update(UiAction::RoomJoined {
                    lobby: Box::new(lobby),
                    seat,
                });
                m.update(UiAction::HudFacts(Box::new(HudFacts {
                    phase: Some(TurnPhase::Sandbox),
                    active_seat: Some(SeatId(0)),
                    live: Some(crate::HudLive {
                        lives: 3,
                        ..Default::default()
                    }),
                    ..Default::default()
                })));
                let v = m.view();
                assert_eq!(
                    v.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
                    Some(&*banner)
                );
            }
        }
    }

    #[test]
    fn a_live_viewer_sees_progress_and_lives_without_a_playable_seat() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        let mut lobby = two_player_lobby();
        lobby.config.mode = sim::MatchMode::Live;
        m.party.watching = Some(lobby.room.clone());
        m.toast(ids::TOAST_PARTY_NOTICE, "Joining…");
        m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: None,
        });
        let waiting = m.view();
        for id in [
            ids::HUD_ROUND_COUNTER,
            ids::HUD_WIND_VANE,
            ids::HUD_TIMER_TURN,
            ids::TOAST_PARTY_NOTICE,
        ] {
            assert!(!waiting.nodes.contains_key(&id.id()));
        }
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            m.set_layout(layout);
            for percent in [Some(0), Some(40), Some(99), None] {
                m.update(UiAction::HudFacts(Box::new(HudFacts {
                    phase: Some(TurnPhase::Sandbox),
                    active_seat: Some(SeatId(0)),
                    live: Some(crate::HudLive {
                        catch_up_percent: percent,
                        down_ticks: Some(60),
                        ..Default::default()
                    }),
                    ..Default::default()
                })));
                let s = m.view();
                let heading = s.nodes[&ids::HUD_BANNER_TURN.id()]
                    .value
                    .as_deref()
                    .unwrap();
                assert_eq!(
                    heading,
                    percent.map_or_else(
                        || "Live Trial · 5 s behind".into(),
                        |n| format!("Catching up {n}%")
                    )
                );
                assert!(s.nodes.contains_key(&ids::BTN_HUD_LEAVE.id()));
                assert!(!m.can_move() && !m.touch_pick_through());
                assert!(s.nodes.keys().all(|id| {
                    !["aim", "spell", "touch.", "utility", "cooldown", "respawn"]
                        .iter()
                        .any(|word| id.as_str().contains(word))
                }));
            }
        }
    }

    fn watching_duel() -> UiModel {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        let lobby = two_player_lobby();
        m.party.watching = Some(lobby.room.clone());
        m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: None,
        });
        assert!(m.watching());
        m
    }

    /// A player who is out, was taken out of a Live Trial or gave up looks on, but from their own seat. Only a
    /// page without one may be noted as watching, or a reload would cost the player the seat.
    #[test]
    fn only_a_page_without_a_seat_is_noted_as_watching() {
        assert_eq!(watching_duel().room_watched_without_seat(), Some("ABC234"));
        let looks_on = |facts: HudFacts, continuing: bool| {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            m.update(UiAction::RoomJoined {
                lobby: Box::new(two_player_lobby()),
                seat: Some(SeatId(0)),
            });
            m.update(UiAction::HudFacts(Box::new(facts)));
            m.hud.continuing = continuing;
            assert!(m.watching() && m.watching_room().is_some());
            assert_eq!(m.room_watched_without_seat(), None);
        };
        let out = crate::HudArtificer {
            id: sim::ArtificerId(0),
            team: sim::TeamId(0),
            hp: 0,
            hover: 0,
            stain: None,
            danger: false,
            name: "Morgana".into(),
            seat: Some(SeatId(0)),
            is_local: true,
            is_active: false,
            lives: None,
            down: false,
            leads: false,
        };
        let removed = crate::HudLive {
            left: true,
            ..Default::default()
        };
        looks_on(
            HudFacts {
                artificers: vec![out],
                ..Default::default()
            },
            false,
        );
        looks_on(
            HudFacts {
                live: Some(removed),
                ..Default::default()
            },
            false,
        );
        looks_on(HudFacts::default(), true);
    }

    #[test]
    fn a_watcher_keeps_result_and_replay_after_every_late_room_error() {
        use proto::ErrorCode::*;
        let late = [
            VersionMismatch,
            RoomNotFound,
            RoomFull,
            InProgress,
            NotAdmin,
            CannotStart,
            BadToken,
            TooLarge,
            RateLimited,
            Malformed,
            MapTooSmall,
            CannotWatch,
        ]
        .into_iter()
        .map(UiAction::JoinFailed)
        .chain([UiAction::Party(crate::PartyUiEvent::Error(
            proto::PartyErrorCode::CannotWatch,
        ))]);
        for action in late {
            let mut m = watching_duel();
            m.update(UiAction::MatchOver(Box::new(crate::PostMatchFacts {
                outcome: Some(sim::Outcome::Draw),
                rows: vec![],
                gave_up: false,
                has_replay: true,
                knockout_without_line: false,
                highlight: None,
                why: None,
                cast_log: vec![],
            })));
            m.update(UiAction::Tick { dt_ms: 600 });
            let before = m.view();
            let winner = ids::READOUT_POST_WINNER.id();
            let replay = ids::BTN_POST_WATCH_REPLAY.id();
            assert!(before.nodes[&replay].enabled);
            let effects = m.update(action);
            assert!(
                !effects
                    .iter()
                    .any(|e| matches!(e, crate::UiEffect::LeaveRoom))
            );
            let view = m.view();
            assert_eq!(view.nodes[&winner].value, before.nodes[&winner].value);
            assert!(view.nodes[&replay].enabled);
            assert!(!view.nodes.contains_key(&ids::TOAST_PARTY_NOTICE.id()));
            let actions = m.update(UiAction::Click(replay));
            assert!(
                actions
                    .iter()
                    .any(|e| matches!(e, crate::UiEffect::Replay(crate::ReplayOp::OpenLatest)))
            );
        }
    }

    #[test]
    fn a_watcher_without_a_result_still_gets_the_lab_message() {
        let mut m = watching_duel();
        m.update(UiAction::JoinFailed(proto::ErrorCode::RoomNotFound));
        let v = m.view();
        assert_eq!(v.active_screen, ids::SCREEN_TITLE.id());
        assert_eq!(
            v.nodes[&ids::TOAST_PARTY_NOTICE.id()].label,
            "That match is over"
        );
        // A watcher back in the Lab has as long to read it as a player.
        m.update(UiAction::Tick { dt_ms: 4_900 });
        assert!(m.view().nodes.contains_key(&ids::TOAST_PARTY_NOTICE.id()));
    }

    #[test]
    fn a_watcher_sees_whose_retreat_it_is() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: None,
        });
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            m.set_layout(layout);
            for (seat, name) in [(0, "Morgana"), (1, "Hecate")] {
                m.update(UiAction::HudFacts(Box::new(HudFacts {
                    phase: Some(TurnPhase::Retreat),
                    active_seat: Some(SeatId(seat)),
                    ticks_left: Some(144),
                    ..Default::default()
                })));
                let snap = m.view();
                assert_eq!(
                    snap.nodes[&ids::HUD_BANNER_TURN.id()].value,
                    Some(format!("{name}’s retreat"))
                );
                assert_eq!(
                    snap.nodes[&ids::HUD_BAR_RETREAT.id()].value.as_deref(),
                    Some("2.4s")
                );
                assert!(!snap.nodes.contains_key(&ids::HUD_SELECTED_SPELL.id()));
            }
        }
    }

    #[test]
    fn a_watcher_has_no_spell_row_no_aim_and_no_cooldowns() {
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            m.set_layout(layout);
            m.update(UiAction::RoomJoined {
                lobby: Box::new(two_player_lobby()),
                seat: None,
            });
            m.update(UiAction::HudFacts(Box::new(HudFacts {
                phase: Some(TurnPhase::Action),
                active_seat: Some(SeatId(1)),
                spell_cooldowns: [3; sim::SLOTS],
                swift_cooldown: 4,
                aim: Some(crate::HudAim {
                    power: 55,
                    angle: 21,
                }),
                ..Default::default()
            })));
            m.update(UiAction::Watchers(vec!["Mara".into()]));
            let snap = m.view();
            assert!(snap.nodes.contains_key(&ids::BTN_HUD_LEAVE.id()));
            assert!(snap.nodes.contains_key(&ids::BTN_HUD_WATCHERS.id()));
            let clear = |s: &crate::UiSnapshot| {
                s.nodes.iter().all(|(id, node)| {
                    let text = format!("{} {node:?}", id.as_str()).to_lowercase();
                    ![
                        "spell", "swift", "cooldown", "aim", "pass", "utility", "touch.",
                    ]
                    .iter()
                    .any(|term| text.contains(term))
                })
            };
            assert!(clear(&snap));
            for id in [
                ids::HUD_AIM_POWER,
                ids::HUD_DOCK_SPELLS,
                ids::BTN_HUD_UTILITY,
            ] {
                let mut leaked = snap.clone();
                leaked
                    .nodes
                    .insert(id.id(), crate::UiNode::new(crate::Role::Hud, "Visible"));
                assert!(!clear(&leaked));
            }
            let mut leaked = snap;
            leaked
                .nodes
                .get_mut(&ids::HUD_BANNER_TURN.id())
                .unwrap()
                .label = "Cooldown 4".into();
            assert!(!clear(&leaked));
        }
    }

    #[test]
    fn enemy_turn_banner_and_roster_use_real_names_and_you_tag() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        let _ = m.update(UiAction::HudFacts(Box::new(HudFacts {
            phase: Some(TurnPhase::Action),
            round: 1,
            active_seat: Some(SeatId(1)),
            active_artificer: Some(ArtificerId(1)),
            artificers: vec![
                HudArtificer {
                    id: ArtificerId(0),
                    team: TeamId(0),
                    hp: 120,
                    hover: 100,
                    stain: None,
                    danger: false,
                    name: "Morgana".into(),
                    seat: Some(SeatId(0)),
                    is_local: true,
                    is_active: false,
                    lives: None,
                    down: false,
                    leads: false,
                },
                HudArtificer {
                    id: ArtificerId(1),
                    team: TeamId(1),
                    hp: 95,
                    hover: 100,
                    stain: None,
                    danger: false,
                    name: "Hecate".into(),
                    seat: Some(SeatId(1)),
                    is_local: false,
                    is_active: true,
                    lives: None,
                    down: false,
                    leads: false,
                },
            ],
            ..HudFacts::default()
        })));
        let s = m.view();
        assert_eq!(
            s.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
            Some("Hecate's Turn")
        );
        assert_eq!(
            s.nodes[&ids::HUD_ARTIFICER_HP.at(0).unwrap()].label,
            "Morgana (You)"
        );
        assert_eq!(
            s.nodes[&ids::HUD_ARTIFICER_HP.at(1).unwrap()].label,
            "Hecate"
        );
        assert!(!m.my_turn());
    }

    #[test]
    fn hud_key_routes_5_plus_2_spells_and_ultimates_via_keybinds() {
        let mut m = local_action_model();
        m.set_layout(crate::LayoutMode::Desktop);
        for (key, expected_slot) in [
            ("Digit1", "1"),
            ("Digit5", "5"),
            ("Digit6", "6"),
            ("KeyE", "6"),
            ("Digit7", "7"),
            ("KeyR", "7"),
        ] {
            m.update(UiAction::Key(key.into()));
            let s = m.view();
            assert_eq!(
                s.nodes[&ids::HUD_SELECTED_SPELL.id()].value.as_deref(),
                Some(expected_slot),
                "key {key}"
            );
        }
    }

    /// `lives-spec.md` §6: while a Live Trial player is down, a phone hides the dock, the move pad
    /// and the aim row so the whole arena is tappable for the respawn pick; the banner, cards
    /// and Pause stay. Desktop keeps its dock.
    #[test]
    fn a_phone_clears_the_dock_and_pads_while_the_player_is_down() {
        let dock = [
            ids::HUD_DOCK_SPELLS.id(),
            ids::BTN_HUD_UTILITY.id(),
            ids::HUD_BAR_HOVER.id(),
            ids::HUD_AIM_POWER.id(),
        ];
        for controls in [
            crate::TouchControlMode::Joystick,
            crate::TouchControlMode::Buttons,
        ] {
            let mut m = local_action_model();
            m.touch_controls = controls;
            m.hud.facts.live = Some(crate::HudLive {
                lives: 4,
                ..Default::default()
            });
            let s = m.view();
            assert!(dock.iter().all(|id| s.nodes.contains_key(id)), "standing");
            assert!(!m.touch_pick_through(), "cards take taps while standing");
            assert!(
                s.nodes
                    .keys()
                    .any(|k| k.as_str().starts_with("btn.hud.spell."))
            );

            for down in [sim::RESPAWN_PICK_TICKS + 60, 300] {
                m.hud.facts.live.as_mut().unwrap().down_ticks = Some(down);
                let s = m.view();
                for id in &dock {
                    assert!(!s.nodes.contains_key(id), "{id:?} while down");
                }
                assert!(
                    !s.nodes
                        .keys()
                        .any(|k| k.as_str().starts_with("btn.hud.spell."))
                );
                assert!(!s.nodes.contains_key(&ids::HOLD_HUD_TOUCH_LEFT.id()));
                assert!(s.nodes[&ids::BTN_HUD_PAUSE.id()].enabled, "Pause stays");
                assert!(
                    s.nodes.contains_key(&ids::HUD_BANNER_TURN.id()),
                    "banner stays"
                );
            }

            m.set_layout(crate::LayoutMode::Desktop);
            let s = m.view();
            assert!(
                s.nodes.contains_key(&ids::HUD_DOCK_SPELLS.id()),
                "desktop keeps its dock"
            );
        }
    }

    /// A reconnected client replaying its missed log shows "Syncing…" instead of a stale
    /// countdown or clock, then the real values; the network readout carries the input delay.
    #[test]
    fn syncing_hides_stale_countdowns_and_the_readout_shows_input_delay() {
        let mut m = local_action_model();
        m.hud.facts.live = Some(crate::HudLive {
            lives: 3,
            down_ticks: Some(sim::RESPAWN_PICK_TICKS + 1),
            sudden_death_in: Some(3_000),
            syncing: true,
            ..Default::default()
        });
        m.hud.net = Some(crate::TransportState::Relay { rtt_ms: 52 });
        let s = m.view();
        assert_eq!(
            s.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
            Some("Syncing…")
        );
        assert_eq!(
            s.nodes[&ids::HUD_TIMER_TURN.id()].value.as_deref(),
            Some("—")
        );
        assert!(!s.nodes.contains_key(&ids::HUD_NET_TRANSPORT.id()));

        // At the same boundary as Sim::live_pick_open the player can
        // choose, even if the jitter buffer is still draining.
        for ticks in [sim::RESPAWN_PICK_TICKS, 1] {
            m.hud.facts.live.as_mut().unwrap().down_ticks = Some(ticks);
            let s = m.view();
            assert_eq!(
                s.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
                Some("Choose respawn")
            );
            assert_eq!(
                s.nodes[&ids::HUD_TIMER_TURN.id()].value.as_deref(),
                Some("—")
            );
            assert_eq!(
                s.nodes[&ids::HUD_NET_TRANSPORT.id()].value.as_deref(),
                Some("Syncing...")
            );
        }
        m.hud.facts.catching_up = true;
        assert_eq!(
            m.view().nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
            Some("Catching up...")
        );
        m.hud.facts.live.as_mut().unwrap().catch_up_percent = Some(40);
        let progress = m.view();
        assert_eq!(
            progress.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
            Some("Catching up 40%")
        );
        assert!(!progress.nodes.contains_key(&ids::HUD_NET_TRANSPORT.id()));
        m.hud.facts.catching_up = false;
        let live = m.hud.facts.live.as_mut().unwrap();
        live.catch_up_percent = None;
        live.down_ticks = Some(400);
        live.syncing = false;
        live.input_delay_ms = Some(85);
        let s = m.view();
        assert_eq!(
            s.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
            Some("Choose respawn · 7s")
        );
        assert_eq!(
            s.nodes[&ids::HUD_TIMER_TURN.id()].value.as_deref(),
            Some("0:50")
        );
        assert_eq!(
            s.nodes[&ids::HUD_NET_TRANSPORT.id()].value.as_deref(),
            Some("Relay 52ms · input 85ms · stutters 0/10s")
        );
    }

    /// Whoever does nothing reads that they are about to be dropped in and how to stop it. Before the
    /// window opens and while the clock settles, the prompt is as for everyone.
    #[test]
    fn the_prompt_says_when_the_page_is_about_to_drop_the_player_in() {
        for (layout, says) in [
            (
                crate::LayoutMode::Desktop,
                "Dropping you in · 3s · move to choose",
            ),
            (
                crate::LayoutMode::CompactTouch,
                "Dropping you in · 3s · tap to choose",
            ),
        ] {
            let mut m = local_action_model();
            m.set_layout(layout);
            for (down, dropping_in, syncing, banner) in [
                (sim::RESPAWN_PICK_TICKS + 1, Some(181), false, "Knocked out"),
                (sim::RESPAWN_PICK_TICKS, Some(180), false, says),
                (301, Some(1), false, &says.replace("3s", "1s")),
                (300, Some(0), false, "Dropping you in"),
                (sim::RESPAWN_PICK_TICKS, Some(180), true, "Choose respawn"),
                (sim::RESPAWN_PICK_TICKS, None, false, "Choose respawn · 8s"),
            ] {
                m.hud.facts.live = Some(crate::HudLive {
                    lives: 2,
                    down_ticks: Some(down),
                    dropping_in,
                    syncing,
                    ..Default::default()
                });
                assert_eq!(
                    m.view().nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
                    Some(banner)
                );
            }
        }
    }

    #[test]
    fn full_tide_stays_visible_through_shield_respawn_and_sync() {
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            let mut m = local_action_model();
            m.set_layout(layout);
            m.hud.facts.full_tide = true;
            for (down, syncing, banner, clock) in [
                (None, false, "Final tide", "LAVA"),
                (Some(590), false, "Knocked out", "LAVA"),
                (Some(150), false, "Choose respawn · 3s", "LAVA"),
                (Some(150), true, "Choose respawn", "—"),
                (None, true, "Syncing…", "—"),
            ] {
                m.hud.facts.live = Some(crate::HudLive {
                    lives: 1,
                    sudden_death: true,
                    down_ticks: down,
                    syncing,
                    shield_ticks: 120,
                    ..Default::default()
                });
                let view = m.view();
                assert_eq!(
                    view.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
                    Some(banner)
                );
                assert_eq!(
                    view.nodes[&ids::HUD_TIMER_TURN.id()].value.as_deref(),
                    Some(clock)
                );
            }
        }
    }

    #[test]
    fn only_a_player_who_was_in_the_match_is_told_it_is_too_late_to_return() {
        for started in [false, true] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            let mut lobby = two_player_lobby();
            lobby.started = started;
            m.update(UiAction::RoomJoined {
                lobby: Box::new(lobby),
                seat: Some(SeatId(0)),
            });
            m.update(UiAction::JoinFailed(proto::ErrorCode::InProgress));
            let view = m.view();
            let (id, expected) = if started {
                (
                    ids::TOAST_LOBBY_LATE_RETURN,
                    "It's too late to rejoin this match.",
                )
            } else {
                (
                    ids::TOAST_LOBBY_HOST_LEFT,
                    "The match started while you were away",
                )
            };
            assert_eq!(view.nodes[&id.id()].label, expected);
        }
    }

    fn local_action_model() -> UiModel {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        m.set_layout(crate::LayoutMode::CompactTouch);
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        let _ = m.update(UiAction::HudFacts(Box::new(HudFacts {
            phase: Some(TurnPhase::Action),
            round: 1,
            active_seat: Some(SeatId(0)),
            active_artificer: Some(ArtificerId(0)),
            artificers: vec![HudArtificer {
                id: ArtificerId(0),
                team: TeamId(0),
                hp: 120,
                hover: 100,
                stain: None,
                danger: false,
                name: "Morgana".into(),
                seat: Some(SeatId(0)),
                is_local: true,
                is_active: true,
                lives: None,
                down: false,
                leads: false,
            }],
            ..HudFacts::default()
        })));
        m
    }

    #[test]
    fn compact_touch_holds_set_bits_and_release_on_modal_phase_and_layout() {
        let mut m = local_action_model();
        // Default CompactTouch mode is Joystick: classic hold pads are hidden.
        let s = m.view();
        assert!(!s.nodes.contains_key(&ids::HOLD_HUD_TOUCH_LEFT.id()));
        assert!(!s.nodes.contains_key(&ids::HOLD_HUD_TOUCH_RIGHT.id()));
        assert!(!s.nodes.contains_key(&ids::HOLD_HUD_TOUCH_HOVER.id()));

        // Switch to Buttons fallback: classic hold pads appear and work identically.
        m.set_touch_controls(crate::TouchControlMode::Buttons);
        let s = m.view();
        assert!(s.nodes.contains_key(&ids::HOLD_HUD_TOUCH_LEFT.id()));
        assert!(s.nodes[&ids::HOLD_HUD_TOUCH_LEFT.id()].enabled);
        assert_eq!(m.held(), 0);

        // Multi-pad hold (slide-to-steer: left + hover).
        m.update(UiAction::Hold {
            id: ids::HOLD_HUD_TOUCH_LEFT.id(),
            down: true,
        });
        m.update(UiAction::Hold {
            id: ids::HOLD_HUD_TOUCH_HOVER.id(),
            down: true,
        });
        assert_eq!(m.held(), sim::buttons::LEFT | sim::buttons::HOVER);
        assert!(m.view().nodes[&ids::HOLD_HUD_TOUCH_LEFT.id()].selected);
        assert!(m.view().nodes[&ids::HOLD_HUD_TOUCH_HOVER.id()].selected);

        // Release one pad.
        m.update(UiAction::Hold {
            id: ids::HOLD_HUD_TOUCH_LEFT.id(),
            down: false,
        });
        assert_eq!(m.held(), sim::buttons::HOVER);

        // Opening a modal releases all holds.
        m.update(UiAction::Click(ids::BTN_HUD_PAUSE.id()));
        assert_eq!(m.held(), 0);
        m.update(UiAction::Click(ids::BTN_PAUSE_RESUME.id()));

        // Holds work in Retreat, then release and disable in Chaos.
        let mut facts = m.hud_facts().clone();
        facts.phase = Some(TurnPhase::Retreat);
        m.update(UiAction::HudFacts(Box::new(facts.clone())));
        m.update(UiAction::Hold {
            id: ids::HOLD_HUD_TOUCH_RIGHT.id(),
            down: true,
        });
        assert_eq!(m.held(), sim::buttons::RIGHT);
        facts.phase = Some(TurnPhase::Chaos);
        m.update(UiAction::HudFacts(Box::new(facts.clone())));
        assert_eq!(m.held(), 0);
        assert!(!m.view().nodes[&ids::HOLD_HUD_TOUCH_RIGHT.id()].enabled);
        m.update(UiAction::Hold {
            id: ids::HOLD_HUD_TOUCH_RIGHT.id(),
            down: true,
        });
        assert_eq!(m.held(), 0, "disabled hold pad ignores press");

        // Switching back to Joystick releases holds and hides hold pads.
        facts.phase = Some(TurnPhase::Action);
        m.update(UiAction::HudFacts(Box::new(facts)));
        m.update(UiAction::Hold {
            id: ids::HOLD_HUD_TOUCH_LEFT.id(),
            down: true,
        });
        assert_eq!(m.held(), sim::buttons::LEFT);
        m.set_touch_controls(crate::TouchControlMode::Joystick);
        assert_eq!(m.held(), 0);
        assert!(!m.view().nodes.contains_key(&ids::HOLD_HUD_TOUCH_LEFT.id()));

        // Switching layout releases holds and hides touch controls.
        m.set_touch_controls(crate::TouchControlMode::Buttons);
        m.update(UiAction::Hold {
            id: ids::HOLD_HUD_TOUCH_LEFT.id(),
            down: true,
        });
        assert_eq!(m.held(), sim::buttons::LEFT);
        m.set_layout(crate::LayoutMode::Desktop);
        assert_eq!(m.held(), 0);
        assert!(!m.view().nodes.contains_key(&ids::HOLD_HUD_TOUCH_LEFT.id()));
    }

    #[test]
    fn compact_touch_pass_requires_two_taps_within_1800ms() {
        let mut m = local_action_model();
        let pass = ids::BTN_HUD_TOUCH_PASS.id();
        assert_eq!(m.view().nodes[&pass].label, "Pass");
        assert!(!m.view().nodes[&pass].selected);

        // First tap arms, emits no EndTurn.
        let eff = m.update(UiAction::Click(pass.clone()));
        assert!(eff.is_empty());
        assert_eq!(m.view().nodes[&pass].label, "Pass?");
        assert!(m.view().nodes[&pass].selected);

        // Expires after 1800 ms.
        m.update(UiAction::Tick { dt_ms: 1800 });
        assert_eq!(m.view().nodes[&pass].label, "Pass");
        assert!(!m.view().nodes[&pass].selected);

        // Two taps within window emits Act::EndTurn.
        assert!(m.update(UiAction::Click(pass.clone())).is_empty());
        m.update(UiAction::Tick { dt_ms: 500 });
        assert!(m.view().nodes[&pass].selected);
        let eff = m.update(UiAction::Click(pass.clone()));
        assert_eq!(
            eff,
            vec![crate::UiEffect::MatchAct {
                act: sim::Act::EndTurn,
                target: None,
            }]
        );
        assert_eq!(m.view().nodes[&pass].label, "Pass");
    }

    #[test]
    fn compact_touch_cancel_cast_visible_while_charging() {
        let mut m = local_action_model();
        let cancel = ids::BTN_HUD_TOUCH_CANCEL_CAST.id();
        assert!(!m.view().nodes.contains_key(&cancel));

        let mut facts = m.hud_facts().clone();
        facts.aim = Some(crate::HudAim {
            angle: 1200,
            power: 68,
        });
        m.update(UiAction::HudFacts(Box::new(facts)));
        assert!(m.view().nodes.contains_key(&cancel));

        m.update(UiAction::Click(cancel.clone()));
        assert!(!m.view().nodes.contains_key(&cancel));
    }

    #[test]
    fn compact_touch_editor_gate_replaces_canvas_and_wardrobe_interiors() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        m.set_layout(crate::LayoutMode::CompactTouch);

        // World Canvas gate.
        m.update(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let s = m.view();
        assert_eq!(s.active_screen, ids::SCREEN_WORLD_CANVAS.id());
        assert!(s.nodes.contains_key(&ids::PANEL_MOBILE_EDITOR_GATE.id()));
        assert!(s.nodes.contains_key(&ids::BTN_CANVAS_EXIT.id()));
        assert!(!s.nodes.contains_key(&ids::TOOL_CANVAS_PENCIL.id()));
        assert!(!s.nodes.contains_key(&ids::CANVAS_CANVAS_LEVEL.id()));
        // Switching to desktop reveals the editor without changing screen.
        m.set_layout(crate::LayoutMode::Desktop);
        assert!(m.view().nodes.contains_key(&ids::CANVAS_CANVAS_LEVEL.id()));
        m.set_layout(crate::LayoutMode::CompactTouch);
        m.update(UiAction::Click(ids::BTN_CANVAS_EXIT.id()));
        assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());

        // Pixel Wardrobe gate.
        m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
        let s = m.view();
        assert_eq!(s.active_screen, ids::SCREEN_PIXEL_WARDROBE.id());
        assert!(s.nodes.contains_key(&ids::PANEL_MOBILE_EDITOR_GATE.id()));
        assert!(s.nodes.contains_key(&ids::BTN_WARDROBE_SAVE_BACK.id()));
        assert!(!s.nodes.contains_key(&ids::CANVAS_WARDROBE_GRID.id()));
        m.update(UiAction::Click(ids::BTN_WARDROBE_SAVE_BACK.id()));
        assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());
    }

    #[test]
    fn the_dock_names_the_actual_unit_and_honours_practice_settings() {
        let mut m = local_action_model();
        let display = |m: &UiModel| {
            let snap = m.view();
            [
                ids::BTN_HUD_SPELL.at(0).unwrap(),
                ids::BTN_HUD_SPELL.at(1).unwrap(),
                ids::BTN_HUD_SPELL.at(2).unwrap(),
                ids::BTN_HUD_UTILITY.id(),
            ]
            .map(|id| snap.nodes[&id].value.clone().unwrap())
        };
        let mut f = m.hud_facts().clone();
        f.spell_cooldowns[0] = 1;
        f.spell_cooldowns[1] = 3;
        f.swift_cooldown = 2;
        m.update(UiAction::HudFacts(Box::new(f.clone())));
        assert_eq!(display(&m), ["1 turn", "3 turns", "ready", "2 turns"]);
        f.phase = Some(TurnPhase::Sandbox);
        f.live = Some(crate::HudLive {
            lives: 3,
            recovery_ticks: 12,
            ..Default::default()
        });
        m.update(UiAction::HudFacts(Box::new(f)));
        assert_eq!(display(&m), ["1 second", "3 seconds", "ready", "2 seconds"]);
        assert!(!m.view().nodes[&ids::BTN_HUD_SPELL.at(2).unwrap()].enabled);
        m.hud.no_cooldowns = true;
        m.bump_view();
        assert_eq!(display(&m), ["ready"; 4]);
    }

    #[test]
    fn rejected_hotkeys_and_dock_clicks_disarm_until_a_ready_choice() {
        use crate::{CanvasOp, CastSelection, UiEffect};
        for layout in [crate::LayoutMode::Desktop, crate::LayoutMode::CompactTouch] {
            for live in [false, true] {
                let mut m = local_action_model();
                m.set_layout(layout);
                let mut f = m.hud_facts().clone();
                if live {
                    f.phase = Some(TurnPhase::Sandbox);
                    f.live = Some(crate::HudLive {
                        lives: 3,
                        ..Default::default()
                    });
                }
                f.spell_cooldowns[2] = 3;
                f.swift_cooldown = 2;
                m.update(UiAction::HudFacts(Box::new(f.clone())));
                let world = || UiAction::Canvas {
                    id: ids::CANVAS_HUD_WORLD.id(),
                    op: CanvasOp::ClickAt { x: 84, y: 25 },
                };
                for action in [
                    UiAction::Key("Digit3".into()),
                    UiAction::Click(ids::BTN_HUD_SPELL.at(2).unwrap()),
                    UiAction::Key("KeyQ".into()),
                    UiAction::Click(ids::BTN_HUD_UTILITY.id()),
                ] {
                    m.update(UiAction::Key("Digit2".into()));
                    assert_eq!(m.armed_spell(), Some(1));
                    m.hud.facts.aim = Some(crate::HudAim {
                        angle: 300,
                        power: 63,
                    });
                    let rev = m.selection_revision();
                    assert!(m.update(action).is_empty());
                    assert_ne!(m.selection_revision(), rev);
                    assert_eq!(m.cast_selection(), CastSelection::Disarmed);
                    assert_eq!(m.hud.facts.aim.unwrap().power, 0);
                    let snap = m.view();
                    let reason = snap.nodes[&ids::BADGE_HUD_CAST_WARN.id()]
                        .error_text
                        .as_deref()
                        .unwrap();
                    assert!(reason.contains(if live { "recharges" } else { "cooldown" }));
                    assert!(!snap.nodes[&ids::BTN_HUD_SPELL.at(1).unwrap()].selected);
                    assert_eq!(
                        snap.nodes[&ids::HUD_SELECTED_SPELL.id()].value.as_deref(),
                        Some("None")
                    );
                    assert!(m.can_move());
                    assert!(m.update(world()).is_empty());
                }
                f.spell_cooldowns[2] = 0;
                f.swift_cooldown = 0;
                m.update(UiAction::HudFacts(Box::new(f)));
                assert!(m.update(world()).is_empty());
                m.update(UiAction::Key("Digit3".into()));
                assert!(matches!(
                    m.update(world()).as_slice(),
                    [UiEffect::MatchAct {
                        act: sim::Act::Cast { slot: 2, .. },
                        ..
                    }]
                ));
            }
        }
    }

    #[test]
    fn swift_uses_a_fresh_aimed_click_and_ignores_primary_recovery() {
        use crate::{CanvasOp, CastSelection, UiEffect};
        for live in [false, true] {
            let mut m = local_action_model();
            if live {
                let mut f = m.hud_facts().clone();
                f.phase = Some(TurnPhase::Sandbox);
                f.live = Some(crate::HudLive {
                    lives: 3,
                    recovery_ticks: 15,
                    ..Default::default()
                });
                m.update(UiAction::HudFacts(Box::new(f)));
                m.update(UiAction::Key("Digit2".into()));
                assert_eq!(m.cast_selection(), CastSelection::Disarmed);
                assert!(
                    m.view().nodes[&ids::BADGE_HUD_CAST_WARN.id()]
                        .error_text
                        .as_deref()
                        .unwrap()
                        .contains("Recovering")
                );
            }
            for action in [
                UiAction::Key("KeyQ".into()),
                UiAction::Click(ids::BTN_HUD_UTILITY.id()),
            ] {
                assert!(m.update(action).is_empty());
                assert_eq!(m.cast_selection(), CastSelection::Swift);
                assert_eq!(m.armed_spell(), None);
                let s = m.view();
                let utility = &s.nodes[&ids::BTN_HUD_UTILITY.id()];
                assert!(utility.selected);
                assert!(
                    utility
                        .tooltip
                        .as_ref()
                        .unwrap()
                        .chips
                        .iter()
                        .any(|c| c == "Swift: free action")
                );
                assert!(!s.nodes.contains_key(&ids::BADGE_HUD_CAST_WARN.id()));
                assert!(matches!(
                    m.update(UiAction::Canvas {
                        id: ids::CANVAS_HUD_WORLD.id(),
                        op: CanvasOp::ClickAt { x: 12, y: 51 },
                    })
                    .as_slice(),
                    [UiEffect::MatchAct {
                        act: sim::Act::Swift { power: 100 },
                        target: Some((12, 51)),
                    }]
                ));
            }
        }
    }

    #[test]
    fn turn_start_auto_selects_first_ready_spell_when_selected_on_cooldown() {
        let mut m = local_action_model();
        // Player selects Slot 2 (index 2) and casts; next turn starts with Slot 2 on cooldown.
        m.update(UiAction::Click(ids::BTN_HUD_SPELL.at(2).unwrap()));
        assert_eq!(m.armed_spell(), Some(2));

        let mut facts = m.hud_facts().clone();
        facts.phase = Some(TurnPhase::Retreat);
        facts.spell_cooldowns[2] = 2;
        m.update(UiAction::HudFacts(Box::new(facts.clone())));

        // Next turn enters Action with slots 0 and 2 on cooldown -> auto-selects slot 1.
        facts.phase = Some(TurnPhase::Action);
        facts.spell_cooldowns[0] = 1;
        facts.spell_cooldowns[2] = 1;
        m.update(UiAction::HudFacts(Box::new(facts)));
        assert_eq!(m.armed_spell(), Some(1));
        let snap = m.view();
        assert!(snap.nodes[&ids::BTN_HUD_SPELL.at(1).unwrap()].selected);
        assert!(snap.nodes[&ids::BTN_HUD_SPELL.at(1).unwrap()].enabled);
        assert!(!snap.nodes[&ids::BTN_HUD_SPELL.at(2).unwrap()].selected);
    }

    #[test]
    fn exit_trial_lab_returns_directly_without_forfeit_modal() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_SANDBOX.id()));
        assert_eq!(m.view().active_screen, ids::SCREEN_MATCH_HUD.id());

        m.update(UiAction::Click(ids::BTN_HUD_PAUSE.id()));
        assert_eq!(m.view().open_modals, vec![ids::MODAL_PAUSE.id()]);

        // Clicking "Back to Lab" exits straight to Title without ConfirmForfeit.
        let eff = m.update(UiAction::Click(ids::BTN_PAUSE_FORFEIT.id()));
        assert!(eff.contains(&crate::UiEffect::LeaveRoom));
        let snap = m.view();
        assert_eq!(snap.active_screen, ids::SCREEN_TITLE.id());
        assert!(snap.open_modals.is_empty());
    }

    #[test]
    fn compact_touch_paste_failure_omits_ctrl_v() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        m.set_layout(crate::LayoutMode::CompactTouch);
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_JOIN_ROOM.id()));
        m.update(UiAction::Click(ids::BTN_JOIN_PASTE_CODE.id()));
        m.update(UiAction::ClipboardFailed);
        let err = m.view().nodes[&ids::ERR_JOIN_INVALID_FORMAT.id()]
            .error_text
            .clone()
            .expect("paste failure error");
        assert!(
            !err.contains("Ctrl+V"),
            "CompactTouch paste hint must not mention Ctrl+V: {err}"
        );
        assert!(
            err.contains("tap Paste or long-press to paste"),
            "expected mobile paste hint, got: {err}"
        );
    }

    #[test]
    fn quiet_score_rows_keep_only_damage_and_survival() {
        let mut row = crate::PostMatchRow {
            name: "Theo".into(),
            team: TeamId(0),
            survived_ticks: 93 * sim::TICKS_PER_SECOND,
            damage_dealt: 0,
            env_damage: 0,
            self_damage: 60,
            kos: 0,
            stolen: 0,
        };
        assert_eq!(
            super::score_line(&row),
            "Theo: 0 damage · 60 self-damage · survived 93 s"
        );
        row.self_damage = 0;
        row.survived_ticks = 0;
        assert_eq!(super::score_line(&row), "Theo: 0 damage · survived 0 s");
        row.env_damage = 8;
        row.kos = 2;
        assert_eq!(
            super::score_line(&row),
            "Theo: 8 damage (8 indirect) · 2 KOs · survived 0 s"
        );
        row.stolen = 1;
        assert_eq!(
            super::score_line(&row),
            "Theo: 8 damage (8 indirect) · 2 KOs · stole 1 life · survived 0 s"
        );
    }

    #[test]
    fn the_summary_counts_indirect_damage_once_and_explains_it() {
        let mut m = local_action_model();
        m.update(UiAction::MatchOver(Box::new(crate::PostMatchFacts {
            outcome: Some(sim::Outcome::Win(TeamId(0))),
            gave_up: false,
            why: None,
            rows: vec![crate::PostMatchRow {
                name: "Ash".into(),
                team: TeamId(0),
                survived_ticks: 120,
                damage_dealt: 26,
                env_damage: 53,
                self_damage: 10,
                kos: 1,
                stolen: 0,
            }],
            highlight: None,
            cast_log: Vec::new(),
            has_replay: false,
            knockout_without_line: false,
        })));
        let snap = m.view();
        let stats = &snap.nodes[&ids::LIST_POST_STATS.id()];
        assert_eq!(
            stats.value.as_deref(),
            Some("Ash: 79 damage (53 indirect) · 10 self-damage · 1 KO · survived 2 s")
        );
        let tip = stats.tooltip.as_ref().unwrap();
        assert!(tip.summary.contains("rising tide") && tip.summary.contains("last attacker"));
    }

    #[test]
    fn post_match_rematch_handles_local_relay_forfeit_and_p2p_guest() {
        use crate::{PostMatchFacts, RoomTransport, UiEffect};
        use proto::LobbyOp;
        use sim::Outcome;

        let post = |outcome: Option<Outcome>, highlight: Option<&str>| PostMatchFacts {
            cast_log: Vec::new(),
            gave_up: false,
            why: None,
            has_replay: false,
            knockout_without_line: false,
            outcome,
            rows: Vec::new(),
            highlight: highlight.map(str::to_owned),
        };

        // 1. Local Quick Duel completed: Rematch emits SetReady(true) + Start immediately (MF-P1-3).
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat.clone(), 1);
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        m.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        m.update(UiAction::MatchOver(Box::new(post(
            Some(Outcome::Win(TeamId(0))),
            Some("Heaviest Hand"),
        ))));
        m.update(UiAction::Tick { dt_ms: 600 });
        let snap = m.view();
        assert!(snap.nodes[&ids::BTN_POST_REMATCH.id()].enabled);
        assert_eq!(snap.nodes[&ids::BTN_POST_REMATCH.id()].label, "Rematch");
        let eff = m.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
        assert_eq!(
            eff,
            vec![
                UiEffect::Lobby(LobbyOp::SetReady(true)),
                UiEffect::Lobby(LobbyOp::Start),
            ]
        );

        // 2. Relay completed: button labeled "New Room" and opens a fresh Relay room (QM-3).
        let mut m = UiModel::new(cat.clone(), 1);
        m.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        m.update(UiAction::MatchOver(Box::new(post(
            Some(Outcome::Win(TeamId(0))),
            Some("Heaviest Hand"),
        ))));
        m.update(UiAction::Tick { dt_ms: 600 });
        let snap = m.view();
        assert!(snap.nodes[&ids::BTN_POST_REMATCH.id()].enabled);
        assert_eq!(snap.nodes[&ids::BTN_POST_REMATCH.id()].label, "New Room");
        let eff = m.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
        assert_eq!(
            eff,
            vec![
                UiEffect::LeaveRoom,
                UiEffect::CreateRoom {
                    name: "Morgana".into(),
                    mode: sim::MatchMode::Duel,
                    transport: RoomTransport::Relay,
                },
            ]
        );

        // 3. Continuing-match Forfeit (outcome == None): Rematch is disabled and Main Menu reads
        //    "Return to Lab" (QM-8).
        let mut m = UiModel::new(cat.clone(), 1);
        m.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        m.update(UiAction::MatchOver(Box::new(PostMatchFacts {
            gave_up: true,
            why: None,
            ..post(None, None)
        })));
        let snap = m.view();
        let winner = &snap.nodes[&ids::READOUT_POST_WINNER.id()];
        assert_eq!(
            (winner.label.as_str(), winner.value.as_deref()),
            ("", Some("You gave up before the end"))
        );
        assert!(!snap.nodes[&ids::BTN_POST_REMATCH.id()].enabled);
        assert_eq!(
            snap.nodes[&ids::BTN_POST_MAIN_MENU.id()].label,
            "Return to Lab"
        );
        // Clicking the disabled Rematch button does nothing (stays on modal.post_match).
        let eff = m.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
        assert!(eff.is_empty());
        assert_eq!(m.view().open_modals, vec![ids::MODAL_POST_MATCH.id()]);

        // 4. P2P Guest completed: Rematch is disabled so guest never lands in a zombie lobby.
        let mut m = UiModel::new(cat, 1);
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_JOIN_ROOM.id()));
        m.update(UiAction::Click(ids::BTN_JOIN_P2P_JOIN.id()));
        m.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(1)),
        });
        m.update(UiAction::MatchOver(Box::new(post(
            Some(Outcome::Win(TeamId(0))),
            Some("Heaviest Hand"),
        ))));
        assert!(!m.view().nodes[&ids::BTN_POST_REMATCH.id()].enabled);
    }

    #[test]
    fn a_reload_can_show_the_live_result_without_a_roster_or_replay() {
        for (result, text) in [
            (sim::Outcome::Win(sim::TeamId(1)), "Team 2 wins"),
            (sim::Outcome::Draw, "Draw"),
        ] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            m.update(UiAction::TrialEnded(result));
            m.update(UiAction::Tick { dt_ms: 600 });
            let view = m.view();
            assert!(view.open_modals.contains(&ids::MODAL_POST_MATCH.id()));
            assert!(
                view.nodes[&ids::READOUT_POST_WINNER.id()]
                    .value
                    .as_ref()
                    .unwrap()
                    .contains(text)
            );
            for missing in [
                ids::LIST_POST_STATS,
                ids::PANEL_POST_CAST_LOG,
                ids::BTN_POST_WATCH_REPLAY,
                ids::BTN_POST_EXPORT_REPLAY,
            ] {
                assert!(!view.nodes.contains_key(&missing.id()));
            }
            m.update(UiAction::Click(ids::BTN_POST_MAIN_MENU.id()));
            assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());
        }
    }

    #[test]
    fn trial_lab_defaults_no_cooldowns_on_and_tracks_active_spellbook() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);

        // A high-energy ingredient can be equipped on the first shortcut.
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(ids::TAB_CRAFT_BOOK.at(1).unwrap()));
        let before_slot0 = m.hud_book().spells[0].clone();
        let before_ult0 = m.hud_book().ultimates[0].clone();
        m.update(UiAction::Click(
            ids::CARD_CRAFT_RUNE.named("apex_nova").unwrap(),
        ));
        let edited = m.hud_book().spells[0].clone();
        assert_ne!(before_slot0, edited);
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        assert_eq!(m.view().active_screen, ids::SCREEN_TITLE.id());

        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        let effects = m.update(UiAction::Click(ids::BTN_TITLE_SANDBOX.id()));
        let start = effects.iter().find_map(|e| match e {
            crate::UiEffect::StartLocal { start, .. } => Some(start),
            _ => None,
        });
        let start = start.expect("StartLocal effect");
        assert_eq!(start.config.mode, sim::MatchMode::Sandbox);
        assert_eq!(start.seats[0].spellbook.spells[0], edited);
        assert_eq!(start.seats[0].spellbook.ultimates[0], before_ult0);
        assert!(
            effects.iter().any(|e| matches!(
                e,
                crate::UiEffect::Sandbox(crate::SandboxOp::NoCooldowns(true))
            )),
            "Trial Lab must emit SandboxOp::NoCooldowns(true) on start: {effects:?}"
        );

        let snap = m.view();
        assert!(
            snap.nodes[&ids::TOGGLE_SANDBOX_NO_COOLDOWNS.id()].selected,
            "No Cooldowns must default ON in Trial Lab"
        );
        // Toggle OFF -> emits NoCooldowns(false), then toggle back ON.
        let off = m.update(UiAction::Click(ids::TOGGLE_SANDBOX_NO_COOLDOWNS.id()));
        assert_eq!(
            off,
            vec![crate::UiEffect::Sandbox(crate::SandboxOp::NoCooldowns(
                false
            ))]
        );
        assert!(!m.view().nodes[&ids::TOGGLE_SANDBOX_NO_COOLDOWNS.id()].selected);

        // Remove the added modifier and refresh the active practice book.
        m.update(UiAction::Click(ids::BTN_SANDBOX_CRAFT.id()));
        m.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(0).unwrap()));
        for _ in 0..2 {
            m.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(0).unwrap()));
        }
        let back_effects = m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
        assert_eq!(m.view().active_screen, ids::SCREEN_MATCH_HUD.id());
        let refreshed = back_effects.iter().find_map(|e| match e {
            crate::UiEffect::StartLocal { start, .. } => Some(start),
            _ => None,
        });
        let refreshed = refreshed.expect("returning from Spellcraft must refresh Trial Lab");
        assert_eq!(refreshed.seats[0].spellbook.spells[0], before_slot0);
        assert!(
            back_effects.iter().any(|e| matches!(
                e,
                crate::UiEffect::Sandbox(crate::SandboxOp::NoCooldowns(false))
            )),
            "refresh must preserve current no_cooldowns toggle"
        );
    }

    #[test]
    fn practice_follows_the_owned_seat_and_disables_spectator_tools() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
        m.start_sandbox();
        let mut f = HudFacts {
            phase: Some(TurnPhase::Sandbox),
            active_seat: Some(SeatId(4)),
            artificers: vec![HudArtificer {
                id: ArtificerId(2),
                team: TeamId(4),
                hp: 120,
                hover: 80,
                stain: None,
                danger: false,
                name: "Reed".into(),
                seat: Some(SeatId(4)),
                is_local: true,
                is_active: true,
                lives: None,
                down: false,
                leads: false,
            }],
            ..HudFacts::default()
        };
        for owned in [true, false, true] {
            f.active_seat = owned.then_some(SeatId(4));
            f.artificers[0].is_local = owned;
            m.update(UiAction::HudFacts(Box::new(f.clone())));
            assert_eq!(m.hud_seat(), f.active_seat);
            assert_eq!(m.can_move(), owned);
            let snap = m.view();
            for id in [
                ids::BTN_HUD_SPELL.at(0).unwrap(),
                ids::BTN_SANDBOX_SPAWN_DUMMY.id(),
                ids::TOGGLE_SANDBOX_NO_COOLDOWNS.id(),
                ids::BTN_SANDBOX_RESET.id(),
                ids::CANVAS_HUD_WORLD.id(),
            ] {
                assert_eq!(snap.nodes[&id].enabled, owned, "{id:?}");
            }
            assert!(snap.nodes[&ids::BTN_HUD_PAUSE.id()].enabled);
        }
    }

    #[test]
    fn trial_lab_roster_normalizes_trial_lab_name_and_material_display_spaces_pascal_case() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_SANDBOX.id()));
        m.update(UiAction::HudFacts(Box::new(HudFacts {
            phase: Some(TurnPhase::Sandbox),
            round: 1,
            artificers: vec![HudArtificer {
                id: ArtificerId(0),
                team: TeamId(0),
                hp: 120,
                hover: 100,
                stain: None,
                danger: false,
                name: "Trial Lab".into(),
                seat: Some(SeatId(0)),
                is_local: true,
                is_active: true,
                lives: None,
                down: false,
                leads: false,
            }],
            ..HudFacts::default()
        })));
        let s = m.view();
        assert_eq!(
            s.nodes[&ids::HUD_ARTIFICER_HP.at(0).unwrap()].label,
            "Artificer (You)"
        );
        assert!(
            s.nodes[&ids::SELECT_SANDBOX_PAINT_MAT.id()]
                .tooltip
                .is_some()
        );
        for (raw, expected) in [
            ("BouncyShroom", "Bouncy Shroom"),
            ("ArcaneFlux", "Arcane Flux"),
            ("HexOoze", "Hex Ooze"),
            ("ToxicGas", "Toxic Gas"),
            ("OilVapor", "Oil Vapor"),
            ("Stone", "Stone"),
        ] {
            assert_eq!(crate::keywords::material_display(raw), expected);
        }
    }

    #[test]
    fn catching_up_suppresses_your_turn_callout_and_input_and_restores_live() {
        let mut m = local_action_model();
        let _ = m.update(UiAction::Transport(crate::TransportState::Relay {
            rtt_ms: 42,
        }));

        // Even when the replayed historical turn belongs to our seat and carries a callout,
        // `catching_up == true` must suppress "Your Turn", callout, spells, Swift, Pass, and clicks.
        let mut facts = m.hud_facts().clone();
        facts.active_seat = Some(SeatId(0));
        facts.phase = Some(TurnPhase::Action);
        facts.callout = Some("Your Turn!".into());
        facts.catching_up = true;
        let _ = m.update(UiAction::HudFacts(Box::new(facts.clone())));

        assert!(!m.my_turn(), "my_turn must be false while catching up");
        assert!(!m.can_move(), "can_move must be false while catching up");
        let s = m.view();
        assert_eq!(
            s.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
            Some("Catching up...")
        );
        assert!(!s.nodes.contains_key(&ids::HUD_NET_TRANSPORT.id()));
        assert!(!s.nodes.contains_key(&ids::HUD_TOAST_CALLOUT.id()));
        assert!(!s.nodes[&ids::BTN_HUD_SPELL.at(0).unwrap()].enabled);
        assert!(!s.nodes[&ids::BTN_HUD_UTILITY.id()].enabled);
        assert!(!s.nodes[&ids::BTN_HUD_TOUCH_PASS.id()].enabled);

        // Ultimate dock labels carry no raw `★` glyph (preventing fallback tofu/asterisk glyphs).
        for slot in [5u16, 6] {
            let label = &s.nodes[&ids::BTN_HUD_SPELL.at(slot).unwrap()].label;
            assert!(
                !label.contains('★'),
                "btn.hud.spell.{slot} must not contain raw '★': {label:?}"
            );
        }

        // Clicking world canvas while catching up must emit zero MatchAct effects.
        let eff = m.update(UiAction::Canvas {
            id: ids::CANVAS_HUD_WORLD.id(),
            op: crate::CanvasOp::ClickAt { x: 120, y: 80 },
        });
        assert!(
            eff.is_empty(),
            "match world clicks must be suppressed while catching up: {eff:?}"
        );

        // Once caught up to live, "Your Turn", transport, callout, and input restore cleanly.
        facts.catching_up = false;
        let _ = m.update(UiAction::HudFacts(Box::new(facts)));
        assert!(m.my_turn());
        let live = m.view();
        assert_eq!(
            live.nodes[&ids::HUD_BANNER_TURN.id()].value.as_deref(),
            Some("Your Turn")
        );
        assert_eq!(
            live.nodes[&ids::HUD_NET_TRANSPORT.id()].value.as_deref(),
            Some("Relay 42ms")
        );
        assert!(live.nodes[&ids::BTN_HUD_SPELL.at(0).unwrap()].enabled);
        assert!(live.nodes[&ids::BTN_HUD_TOUCH_PASS.id()].enabled);
    }

    #[test]
    fn room_replaced_in_another_tab_returns_to_title_with_toast() {
        let mut m = local_action_model();
        let _ = m.update(UiAction::RoomReplacedInAnotherTab);
        let s = m.view();
        assert_eq!(s.active_screen, ids::SCREEN_TITLE.id());
        let toast = s
            .nodes
            .get(&ids::TOAST_LOBBY_HOST_LEFT.id())
            .expect("replaced-in-another-tab toast");
        assert_eq!(toast.label, "Room is open in another tab");
        // Long enough to be read, and not for ever.
        for (ms, there) in [(4_900, true), (200, false)] {
            m.update(UiAction::Tick { dt_ms: ms });
            let nodes = m.view().nodes;
            assert_eq!(nodes.contains_key(&ids::TOAST_LOBBY_HOST_LEFT.id()), there);
        }
    }

    #[test]
    fn another_tab_that_plays_on_leaves_an_open_draft_alone() {
        use crate::model::Screen;
        let toast = ids::TOAST_LOBBY_HOST_LEFT.id();
        for (open, screen) in [
            (ids::BTN_LOBBY_OPEN_CRAFT, Screen::Spellcraft),
            (ids::BTN_LOBBY_OPEN_WARDROBE, Screen::PixelWardrobe),
        ] {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            let mut lobby = two_player_lobby();
            lobby.started = false;
            m.update(UiAction::RoomJoined {
                lobby: Box::new(lobby),
                seat: Some(SeatId(0)),
            });
            m.update(UiAction::Click(open.id()));
            assert_eq!(m.screen(), screen);
            if screen == Screen::Spellcraft {
                m.update(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
                m.update(UiAction::Type {
                    id: ids::INPUT_CRAFT_BOOK_NAME.id(),
                    text: "Half done".into(),
                });
            } else {
                m.wardrobe.doc.epitaph = "Half done".into();
            }
            m.update(UiAction::RoomReplacedInAnotherTab);
            assert_eq!(m.screen(), screen, "the work stays open");
            assert!(m.room().is_none() && m.view().nodes.contains_key(&toast));
            if screen == Screen::Spellcraft {
                m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
                assert_eq!(m.lab_book().name, "Half done");
            } else {
                assert_eq!(m.wardrobe.doc.epitaph, "Half done");
                m.update(UiAction::Click(ids::BTN_WARDROBE_CANCEL.id()));
                m.update(UiAction::Click(ids::BTN_DISCARD_CONFIRM.id()));
            }
            assert_eq!(m.screen(), Screen::Title, "Back leads to the Lab");
        }
    }

    #[test]
    fn p2p_post_match_disables_rematch_while_local_and_relay_allow_it() {
        let cat = Arc::new(Catalog::stub());
        let facts = || {
            Box::new(crate::PostMatchFacts {
                cast_log: Vec::new(),
                gave_up: false,
                why: None,
                has_replay: false,
                knockout_without_line: false,
                outcome: Some(sim::Outcome::Win(TeamId(0))),
                rows: vec![crate::PostMatchRow {
                    name: "Morgana".into(),
                    team: TeamId(0),
                    survived_ticks: 600,
                    damage_dealt: 120,
                    env_damage: 0,
                    self_damage: 0,
                    kos: 1,
                    stolen: 0,
                }],
                highlight: Some("Clean KO".into()),
            })
        };

        // 1. P2P Host: rematch disabled with clear P2P tooltip, clicking is ignored, Main Menu works.
        let mut host = UiModel::new(cat.clone(), 1);
        host.offer_p2p_host(true);
        host.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        host.update(UiAction::Click(ids::BTN_TITLE_CREATE_ROOM.id()));
        host.update(UiAction::Click(ids::BTN_CREATE_P2P_HOST.id()));
        host.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        host.update(UiAction::MatchOver(facts()));
        host.update(UiAction::Tick { dt_ms: 600 });
        let hs = host.view();
        assert_eq!(hs.open_modals, vec![ids::MODAL_POST_MATCH.id()]);
        let rematch = &hs.nodes[&ids::BTN_POST_REMATCH.id()];
        assert!(!rematch.enabled, "P2P host must not enable zombie rematch");
        assert!(
            rematch
                .tooltip
                .as_ref()
                .is_some_and(|t| t.summary.contains("P2P")),
            "P2P rematch tooltip should explain P2P limitation: {:?}",
            rematch.tooltip
        );
        for offered in [false, true] {
            host.offers_p2p_host = offered;
            host.bump_view();
            let tip = host.view().nodes[&ids::BTN_POST_REMATCH.id()]
                .tooltip
                .clone();
            let recommends = tip.is_some_and(|t| t.summary.contains("start a new P2P room"));
            assert_eq!(recommends, offered);
        }
        assert!(hs.nodes[&ids::BTN_POST_MAIN_MENU.id()].enabled);
        host.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
        assert_eq!(host.view().open_modals, vec![ids::MODAL_POST_MATCH.id()]);
        host.update(UiAction::Click(ids::BTN_POST_MAIN_MENU.id()));
        assert_eq!(host.view().active_screen, ids::SCREEN_TITLE.id());
        assert!(host.leaks().is_empty());

        // 2. P2P Guest: rematch disabled with clear P2P tooltip, Main Menu works.
        let mut guest = UiModel::new(cat.clone(), 2);
        guest.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        guest.update(UiAction::Click(ids::BTN_TITLE_JOIN_ROOM.id()));
        guest.update(UiAction::Click(ids::BTN_JOIN_P2P_JOIN.id()));
        guest.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(1)),
        });
        guest.update(UiAction::MatchOver(facts()));
        guest.update(UiAction::Tick { dt_ms: 600 });
        let gs = guest.view();
        let rematch = &gs.nodes[&ids::BTN_POST_REMATCH.id()];
        assert!(!rematch.enabled, "P2P guest must not enable zombie rematch");
        assert!(
            rematch
                .tooltip
                .as_ref()
                .is_some_and(|t| t.summary.contains("P2P")),
            "P2P guest rematch tooltip: {:?}",
            rematch.tooltip
        );
        guest.update(UiAction::Click(ids::BTN_POST_MAIN_MENU.id()));
        assert_eq!(guest.view().active_screen, ids::SCREEN_TITLE.id());

        // 3. Relay room: QM-3 "New Room" is enabled and creates a fresh Relay room.
        let mut relay = UiModel::new(cat.clone(), 3);
        relay.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        relay.update(UiAction::MatchOver(facts()));
        relay.update(UiAction::Tick { dt_ms: 600 });
        let relay_btn = &relay.view().nodes[&ids::BTN_POST_REMATCH.id()];
        assert!(relay_btn.enabled, "Relay should enable New Room (QM-3)");
        assert_eq!(relay_btn.label, "New Room");

        // 4. Local room (Quick Duel): rematch stays enabled and returns to LobbyRoom.
        let mut local = UiModel::new(cat, 4);
        local.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        local.update(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
        local.update(UiAction::RoomJoined {
            lobby: Box::new(two_player_lobby()),
            seat: Some(SeatId(0)),
        });
        local.update(UiAction::MatchOver(facts()));
        local.update(UiAction::Tick { dt_ms: 600 });
        assert!(local.view().nodes[&ids::BTN_POST_REMATCH.id()].enabled);
        local.update(UiAction::Click(ids::BTN_POST_REMATCH.id()));
        assert_eq!(local.view().active_screen, ids::SCREEN_LOBBY_ROOM.id());
        assert!(local.view().open_modals.is_empty());
    }

    #[test]
    fn unlimited_and_match_over_timer_and_backdrop_hp_flush() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1);
        let mut lobby = two_player_lobby();
        lobby.config.phase_ticks.action = None; // Unlimited
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(0)),
        });

        // During TurnResolve on an Unlimited match, sim reports 60 ticks (1s) left in resolve,
        // but HUD timer must render ∞ (never 1s).
        let _ = m.update(UiAction::HudFacts(Box::new(HudFacts {
            phase: Some(TurnPhase::TurnResolve),
            round: 2,
            ticks_left: Some(60),
            active_seat: Some(SeatId(0)),
            active_artificer: Some(ArtificerId(0)),
            artificers: vec![
                HudArtificer {
                    id: ArtificerId(0),
                    team: TeamId(0),
                    hp: 120,
                    hover: 100,
                    stain: None,
                    danger: false,
                    name: "Morgana".into(),
                    seat: Some(SeatId(0)),
                    is_local: true,
                    is_active: true,
                    lives: None,
                    down: false,
                    leads: false,
                },
                HudArtificer {
                    id: ArtificerId(1),
                    team: TeamId(1),
                    hp: 0,
                    hover: 0,
                    stain: None,
                    danger: false,
                    name: "Hecate".into(),
                    seat: Some(SeatId(1)),
                    is_local: false,
                    is_active: false,
                    lives: None,
                    down: false,
                    leads: false,
                },
            ],
            ..HudFacts::default()
        })));
        let _ = m.update(UiAction::MatchOver(Box::new(crate::PostMatchFacts {
            cast_log: Vec::new(),
            gave_up: false,
            why: None,
            has_replay: false,
            knockout_without_line: false,
            outcome: Some(sim::Outcome::Win(TeamId(0))),
            rows: Vec::new(),
            highlight: Some("Heaviest Hand: Morgana · 120 damage".into()),
        })));

        let backdrop = m.view_screen();
        assert_eq!(
            backdrop.nodes[&ids::HUD_ARTIFICER_HP.at(1).unwrap()]
                .value
                .as_deref(),
            Some("0"),
            "backdrop behind modal.post_match must flush 0 HP on KO"
        );
        assert_eq!(
            backdrop.nodes[&ids::HUD_TIMER_TURN.id()].value.as_deref(),
            Some("∞"),
            "Unlimited match behind modal.post_match must render ∞"
        );
        assert_eq!(m.hud_facts().ticks_left, None);
    }

    fn shipped_catalog() -> Arc<Catalog> {
        let set = content::load(&content::builtin::files()).expect("embedded content loads");
        let tables = content::compile(&set).expect("embedded content compiles");
        let mut cat = Catalog::stub();
        cat.tables = Arc::new(tables);
        cat.presets.clear();
        cat.spell_names.clear();
        for (book, labels) in content::starter::books(&cat.tables).expect("starter books") {
            cat.spell_names.extend(
                book.spells
                    .iter()
                    .chain(&book.ultimates)
                    .cloned()
                    .zip(labels),
            );
            cat.presets.push(book);
        }
        Arc::new(cat.with_former_names().expect("former names"))
    }

    fn match_model_with_book(cat: Arc<Catalog>, book: sim::Spellbook) -> UiModel {
        let mut m = UiModel::new(cat, 7);
        let mut lobby = two_player_lobby();
        lobby.seats[0].spellbook = Some(book);
        let _ = m.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(SeatId(0)),
        });
        m
    }

    fn assert_cached_matches_uncached(m: &UiModel, context: &str) {
        let snap = m.view_arc();
        let book = m.hud_book_ref();
        let waits = m.dock_cooldowns();
        for w in 0..sim::SLOTS as u8 {
            let (spell, _) = book.slot(w).expect("slot present");
            let name = m.cat.display_spell_name(book, w);
            let expected = m.spell_tooltip(spell, &name, waits.spells[usize::from(w)]);
            let id = ids::BTN_HUD_SPELL.at(u16::from(w)).unwrap();
            let node = &snap.nodes[&id];
            assert_eq!(
                node.tooltip.as_ref(),
                Some(&expected),
                "{context}: spell slot {w} ({name}) tooltip mismatch"
            );
            let hint = crate::keys::KeyAction::for_spell_slot(w)
                .map(|a| m.keybinds.hint(a))
                .unwrap_or_else(|| (w + 1).to_string());
            assert_eq!(
                node.label,
                format!("[{hint}] {name}"),
                "{context}: spell slot {w} label mismatch"
            );
        }
        let expected_swift = m.swift_tooltip(waits.swift, waits.swift_used);
        let swift_node = &snap.nodes[&ids::BTN_HUD_UTILITY.id()];
        assert_eq!(
            swift_node.tooltip.as_ref(),
            Some(&expected_swift),
            "{context}: swift tooltip mismatch"
        );
    }

    #[test]
    fn cached_hud_tooltips_equal_uncached_for_all_shipped_books() {
        let cat = shipped_catalog();
        let mut all_books = cat.presets.clone();
        all_books.extend(content::league_books(&cat.tables));
        assert!(all_books.len() >= 5, "expected all shipped books");

        let mut m = match_model_with_book(Arc::clone(&cat), all_books[0].clone());

        let mut expected_builds = 0u64;
        for book in &all_books {
            m.room.as_mut().unwrap().lobby.seats[0].spellbook = Some(book.clone());
            for live in [false, true] {
                expected_builds += 1;
                for (cd, round, recovery, used) in [
                    (0u8, 1u16, 0u16, false),
                    (1, 1, 0, true),
                    (1, 2, 0, false),
                    (2, 2, 0, false),
                    (0, 2, 30, false),
                ] {
                    let facts = HudFacts {
                        phase: Some(if live {
                            TurnPhase::Sandbox
                        } else {
                            TurnPhase::Action
                        }),
                        active_seat: Some(SeatId(0)),
                        round,
                        spell_cooldowns: [cd; sim::SLOTS],
                        swift_cooldown: cd,
                        swift_used: used,
                        live: live.then_some(crate::HudLive {
                            lives: 3,
                            recovery_ticks: recovery,
                            ..Default::default()
                        }),
                        ..Default::default()
                    };
                    let _ = m.update(UiAction::HudFacts(Box::new(facts)));
                    assert_cached_matches_uncached(
                        &m,
                        &format!(
                            "book={} live={live} cd={cd} round={round} rec={recovery} used={used}",
                            book.name
                        ),
                    );
                    assert_eq!(
                        m.hud_tooltip_cache_builds(),
                        expected_builds,
                        "dynamic state change must not recompile book {}",
                        book.name
                    );
                }
            }
        }
    }

    #[test]
    fn cached_hud_tooltips_recompute_on_every_input() {
        let cat = shipped_catalog();
        let mut book = cat.presets[0].clone();
        let mut m = match_model_with_book(Arc::clone(&cat), book.clone());

        let push_facts = |m: &mut UiModel,
                          live: bool,
                          cds: [u8; sim::SLOTS],
                          swift_cd: u8,
                          swift_used: bool,
                          round: u16,
                          recovery: u16| {
            let _ = m.update(UiAction::HudFacts(Box::new(HudFacts {
                phase: Some(if live {
                    TurnPhase::Sandbox
                } else {
                    TurnPhase::Action
                }),
                active_seat: Some(sim::SeatId(0)),
                round,
                spell_cooldowns: cds,
                swift_cooldown: swift_cd,
                swift_used,
                live: live.then_some(crate::HudLive {
                    lives: 3,
                    recovery_ticks: recovery,
                    ..Default::default()
                }),
                ..Default::default()
            })));
        };

        // 1. Initial compilation (Turns mode).
        push_facts(&mut m, false, [0; sim::SLOTS], 0, false, 2, 0);
        assert_cached_matches_uncached(&m, "initial turns");
        assert_eq!(m.hud_tooltip_cache_builds(), 1);

        // 2. Dynamic cooldowns (0 -> 1 singular -> 2 plural), round, swift_used -> NO recompile.
        push_facts(&mut m, false, [1, 2, 0, 0, 0, 0, 1], 1, false, 1, 0);
        assert_cached_matches_uncached(&m, "turns cd=1/2 round=1");
        assert_eq!(m.hud_tooltip_cache_builds(), 1);
        push_facts(&mut m, false, [1, 2, 0, 0, 0, 0, 1], 0, true, 2, 0);
        assert_cached_matches_uncached(&m, "turns swift_used round=2");
        assert_eq!(m.hud_tooltip_cache_builds(), 1);

        // 3. Mode + unit language switch (Turns -> Live: "turn(s)" -> "second(s)", "Cooldown:" -> "Ready in").
        push_facts(&mut m, true, [1, 3, 0, 0, 0, 0, 0], 2, false, 1, 30);
        let live_snap = m.view_arc();
        assert!(
            live_snap.nodes[&ids::BTN_HUD_SPELL.at(0).unwrap()]
                .tooltip
                .as_ref()
                .unwrap()
                .chips
                .last()
                .unwrap()
                .contains("1 second")
        );
        assert!(
            live_snap.nodes[&ids::BTN_HUD_SPELL.at(1).unwrap()]
                .tooltip
                .as_ref()
                .unwrap()
                .chips
                .last()
                .unwrap()
                .contains("3 seconds")
        );
        assert!(
            live_snap.nodes[&ids::BTN_HUD_SPELL.at(2).unwrap()]
                .tooltip
                .as_ref()
                .unwrap()
                .chips
                .last()
                .unwrap()
                .starts_with("Recovering ")
        );
        assert_cached_matches_uncached(&m, "live mode + recovery");
        assert_eq!(m.hud_tooltip_cache_builds(), 2);

        // 4. Live recovery_ticks changing (30 -> 0) -> NO recompile.
        push_facts(&mut m, true, [1, 3, 0, 0, 0, 0, 0], 2, false, 1, 0);
        assert_cached_matches_uncached(&m, "live recovery cleared");
        assert_eq!(m.hud_tooltip_cache_builds(), 2);

        // 5. Spellbook edit: change a spell's runes -> MUST recompile.
        let cd_up = cat.module("cooldown_up").expect("cooldown_up module");
        book.spells[0].0.push(sim::ModuleRef {
            module: cd_up,
            material: None,
        });
        m.room.as_mut().unwrap().lobby.seats[0].spellbook = Some(book.clone());
        m.bump_view();
        assert_cached_matches_uncached(&m, "after rune edit");
        assert_eq!(m.hud_tooltip_cache_builds(), 3);

        // 6. Custom spell name edit (`book.spell_names`) -> MUST recompile.
        book.spell_names[0] = "Custom Bolt".into();
        m.room.as_mut().unwrap().lobby.seats[0].spellbook = Some(book.clone());
        m.bump_view();
        let renamed = m.view_arc();
        assert_eq!(
            renamed.nodes[&ids::BTN_HUD_SPELL.at(0).unwrap()]
                .tooltip
                .as_ref()
                .unwrap()
                .title,
            "Custom Bolt"
        );
        assert_cached_matches_uncached(&m, "after spell rename");
        assert_eq!(m.hud_tooltip_cache_builds(), 4);

        // 7. Book name edit (`book.name`, affects starter name matching) -> MUST recompile.
        book.name = "My Custom Book".into();
        m.room.as_mut().unwrap().lobby.seats[0].spellbook = Some(book.clone());
        m.bump_view();
        assert_cached_matches_uncached(&m, "after book rename");
        assert_eq!(m.hud_tooltip_cache_builds(), 5);

        // 8. Swift utility change (`book.swift`) -> MUST recompile.
        let next_swift =
            sim::UtilityId(((book.swift.0 as usize + 1) % cat.tables.utilities.len()) as u8);
        book.swift = next_swift;
        m.room.as_mut().unwrap().lobby.seats[0].spellbook = Some(book.clone());
        m.bump_view();
        assert_cached_matches_uncached(&m, "after swift change");
        assert_eq!(m.hud_tooltip_cache_builds(), 6);

        // 9. Switch to a different preset book -> MUST recompile.
        let other = cat.presets[1].clone();
        m.room.as_mut().unwrap().lobby.seats[0].spellbook = Some(other);
        m.bump_view();
        assert_cached_matches_uncached(&m, "after book switch");
        assert_eq!(m.hud_tooltip_cache_builds(), 7);

        // 10. Switch back to Turns mode -> MUST recompile.
        push_facts(&mut m, false, [2, 0, 0, 0, 0, 0, 0], 1, false, 2, 0);
        assert_cached_matches_uncached(&m, "back to turns");
        assert_eq!(m.hud_tooltip_cache_builds(), 8);

        // 11. Practice no_cooldowns toggle -> NO recompile, updates status chip to Ready.
        m.hud.no_cooldowns = true;
        m.bump_view();
        assert_cached_matches_uncached(&m, "no_cooldowns enabled");
        assert_eq!(m.hud_tooltip_cache_builds(), 8);
    }

    #[test]
    fn meaning_change_pauses_buttons_for_clicks_and_keys_until_elapsed() {
        use proto::{MemberId, PartyCode, PartyMember, PartyState, Presence};

        let rematch = ids::BTN_POST_REMATCH.id();
        let menu = ids::BTN_POST_MAIN_MENU.id();
        let post_modal = ids::MODAL_POST_MATCH.id();

        let finished_facts = || crate::PostMatchFacts {
            outcome: Some(sim::Outcome::Win(TeamId(1))),
            rows: vec![crate::PostMatchRow {
                name: "Morgana".into(),
                team: TeamId(0),
                survived_ticks: 600,
                damage_dealt: 40,
                env_damage: 0,
                self_damage: 0,
                kos: 0,
                stolen: 0,
            }],
            highlight: Some("Heaviest Hand: Hecate · 100 damage".into()),
            why: Some("0:10 · Hecate won the match".into()),
            cast_log: vec![],
            has_replay: true,
            knockout_without_line: false,
            gave_up: false,
        };

        // 1) "Keep watching" -> "New Room" pauses `btn.post.rematch` for 600 ms,
        // while `btn.post.main_menu` ("Return to Lab" -> "Back to Lab", same meaning) stays active.
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 1);
            m.update(UiAction::RoomJoined {
                lobby: Box::new(two_player_lobby()),
                seat: Some(SeatId(0)),
            });
            m.update(UiAction::ContinuingMatch(Box::new(crate::PostMatchFacts {
                gave_up: true,
                why: None,
                outcome: None,
                rows: vec![],
                highlight: None,
                cast_log: vec![],
                has_replay: false,
                knockout_without_line: false,
            })));
            m.update(UiAction::Tick { dt_ms: 600 });
            let before = m.view();
            assert_eq!(before.nodes[&rematch].label, "Keep watching");
            assert!(before.nodes[&rematch].enabled);
            assert_eq!(before.nodes[&menu].label, "Return to Lab");
            assert!(before.nodes[&menu].enabled);

            m.update(UiAction::MatchOver(Box::new(finished_facts())));
            let after = m.view();
            assert_eq!(after.nodes[&rematch].label, "New Room");
            assert!(
                !after.nodes[&rematch].enabled,
                "meaning change must dim and disable btn.post.rematch"
            );
            assert_eq!(after.nodes[&menu].label, "Back to Lab");
            assert!(
                after.nodes[&menu].enabled,
                "same-meaning wording tweak on btn.post.main_menu must not pause"
            );

            assert!(m.update(UiAction::Click(rematch.clone())).is_empty());
            assert!(m.view().open_modals.contains(&post_modal));

            m.update(UiAction::Tick { dt_ms: 300 });
            assert!(!m.view().nodes[&rematch].enabled);
            assert!(m.update(UiAction::Click(rematch.clone())).is_empty());
            assert!(m.view().open_modals.contains(&post_modal));

            m.update(UiAction::Tick { dt_ms: 299 });
            assert!(!m.view().nodes[&rematch].enabled);

            m.update(UiAction::Tick { dt_ms: 1 });
            assert!(m.view().nodes[&rematch].enabled);
            let out = m.update(UiAction::Click(rematch.clone()));
            assert!(
                out.iter()
                    .any(|e| matches!(e, crate::UiEffect::CreateRoom { .. })),
                "click after pause must create a new room: {out:?}"
            );
        }

        // 2) "New Room" -> "Join Room" when a party teammate opens the next room on the summary.
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 2);
            let party_state = |game: Option<RoomCode>| PartyState {
                code: PartyCode("23456789ABCDE".into()),
                leader: MemberId(1),
                members: vec![
                    PartyMember {
                        id: MemberId(1),
                        name: "Mara".into(),
                        online: true,
                        presence: Presence::InLab,
                    },
                    PartyMember {
                        id: MemberId(2),
                        name: "Theo".into(),
                        online: true,
                        presence: Presence::InMatch,
                    },
                ],
                open: true,
                members_can_launch: true,
                lab: None,
                practice: None,
                game,
                watchable: false,
                live_watch: None,
            };
            m.update(UiAction::Party(crate::PartyUiEvent::Welcome {
                member_id: MemberId(2),
                state: Box::new(party_state(None)),
            }));
            m.update(UiAction::RoomJoined {
                lobby: Box::new(two_player_lobby()),
                seat: Some(SeatId(1)),
            });
            m.update(UiAction::MatchOver(Box::new(finished_facts())));
            m.update(UiAction::Tick { dt_ms: 600 });
            assert_eq!(m.view().nodes[&rematch].label, "New Room");
            assert!(m.view().nodes[&rematch].enabled);

            m.update(UiAction::Party(crate::PartyUiEvent::State(Box::new(
                party_state(Some(RoomCode("XYZ789".into()))),
            ))));
            assert_eq!(m.view().nodes[&rematch].label, "Join Room");
            assert!(
                !m.view().nodes[&rematch].enabled,
                "New Room -> Join Room must pause btn.post.rematch"
            );
            m.update(UiAction::Tick { dt_ms: 300 });
            assert!(m.update(UiAction::Click(rematch.clone())).is_empty());
            m.update(UiAction::Tick { dt_ms: 300 });
            assert!(m.view().nodes[&rematch].enabled);
            let out = m.update(UiAction::Click(rematch.clone()));
            assert!(
                out.iter()
                    .any(|e| matches!(e, crate::UiEffect::JoinRoom { .. })),
                "click after pause must join teammate's room: {out:?}"
            );
        }

        // 3) Party roster shift: Bob leaves, so slot 1 changes from Bob to Carol.
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 3);
            let members_of = |names: &[(u16, &str)]| PartyState {
                code: PartyCode("23456789ABCDE".into()),
                leader: MemberId(1),
                members: names
                    .iter()
                    .map(|&(id, name)| PartyMember {
                        id: MemberId(id),
                        name: name.into(),
                        online: true,
                        presence: Presence::InLab,
                    })
                    .collect(),
                open: true,
                members_can_launch: true,
                lab: None,
                practice: None,
                game: None,
                watchable: false,
                live_watch: None,
            };
            m.update(UiAction::Party(crate::PartyUiEvent::Welcome {
                member_id: MemberId(1),
                state: Box::new(members_of(&[(1, "Ada"), (2, "Bob"), (3, "Carol")])),
            }));
            m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
            m.update(UiAction::Click(ids::BTN_PARTY_OPEN.id()));
            let promote = ids::BTN_PARTY_PROMOTE.at(1).unwrap();
            let kick = ids::BTN_PARTY_KICK.at(1).unwrap();
            assert_eq!(m.view().nodes[&promote].label, "Promote Bob");
            assert_eq!(m.view().nodes[&kick].label, "Kick Bob");
            assert!(m.view().nodes[&promote].enabled && m.view().nodes[&kick].enabled);

            m.update(UiAction::Party(crate::PartyUiEvent::State(Box::new(
                members_of(&[(1, "Ada"), (3, "Carol")]),
            ))));
            assert_eq!(m.view().nodes[&promote].label, "Promote Carol");
            assert_eq!(m.view().nodes[&kick].label, "Kick Carol");
            assert!(
                !m.view().nodes[&promote].enabled && !m.view().nodes[&kick].enabled,
                "roster shift must pause promote/kick buttons"
            );
            m.update(UiAction::Tick { dt_ms: 300 });
            assert!(m.update(UiAction::Click(kick.clone())).is_empty());
            m.update(UiAction::Tick { dt_ms: 300 });
            assert!(m.view().nodes[&promote].enabled && m.view().nodes[&kick].enabled);
            let out = m.update(UiAction::Click(kick.clone()));
            assert!(
                out.iter().any(|e| matches!(
                    e,
                    crate::UiEffect::Party(crate::PartyOp::Kick(MemberId(3)))
                )),
                "kick after pause must target Carol: {out:?}"
            );
        }

        // 4) `btn.party.open` member count ("Party (1)" -> "Party (2)") is NOT falsely paused.
        {
            let mut m = UiModel::new(Arc::new(Catalog::stub()), 4);
            m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
            let open = ids::BTN_PARTY_OPEN.id();
            assert_eq!(m.view().nodes[&open].label, "Party");
            assert!(m.view().nodes[&open].enabled);
            m.update(UiAction::Party(crate::PartyUiEvent::Welcome {
                member_id: MemberId(1),
                state: Box::new(PartyState {
                    code: PartyCode("23456789ABCDE".into()),
                    leader: MemberId(1),
                    members: vec![
                        PartyMember {
                            id: MemberId(1),
                            name: "Ada".into(),
                            online: true,
                            presence: Presence::InLab,
                        },
                        PartyMember {
                            id: MemberId(2),
                            name: "Bob".into(),
                            online: true,
                            presence: Presence::InLab,
                        },
                    ],
                    open: true,
                    members_can_launch: true,
                    lab: None,
                    practice: None,
                    game: None,
                    watchable: false,
                    live_watch: None,
                }),
            }));
            assert_eq!(m.view().nodes[&open].label, "Party (2)");
            assert!(
                m.view().nodes[&open].enabled,
                "party pill count change must not pause btn.party.open"
            );
        }
    }
}
