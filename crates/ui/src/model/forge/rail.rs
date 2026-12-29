//! A custom silhouette travels with its rune. Adjacent levels of a single
//! enhancement share one selectable tile, keeping all paid levels in the recipe.
//! UI slot IDs count ingredients. Simulator targets use raw positions.
use super::*;
use std::ops::Range;

/// The row of sockets a legacy fixture always has.
const SOCKETS: usize = 5;

/// The most groups that a phone shows beside the two arrows. A narrow one has room for fewer.
const PHONE_GROUPS: usize = 6;

pub(super) fn id<'a>(t: &'a sim::Tables, r: &ModuleRef) -> &'a str {
    t.modules
        .get(usize::from(r.module))
        .map_or("", |m| m.id.as_str())
}

/// A link keeps each purchased level explicit, unlike the presentation.
pub(super) fn ingredients(t: &sim::Tables, rail: &[ModuleRef]) -> Vec<Range<usize>> {
    let mut spans: Vec<Range<usize>> = Vec::new();
    for (i, r) in rail.iter().enumerate() {
        if id(t, r) == "stamp_row" {
            if let Some(last) = spans.last_mut() {
                last.end = i + 1;
            }
        } else {
            spans.push(i..i + 1);
        }
    }
    spans
}

pub(super) fn groups(t: &sim::Tables, rail: &[ModuleRef]) -> Vec<Range<usize>> {
    let mut result: Vec<Range<usize>> = Vec::new();
    // Show excess purchases as a separate free Idle tile. Otherwise the
    // first paid level masks the price and reason of the dormant levels.
    let recovery = rail
        .iter()
        .any(|r| id(t, r) == "cooldown_up")
        .then(|| sim::rune_activity(t, rail));
    for span in ingredients(t, rail) {
        if let Some(prev) = result.last_mut()
            && !(id(t, &rail[span.start]) == "cooldown_up"
                && recovery
                    .as_ref()
                    .is_some_and(|mask| mask.get(prev.start) != mask.get(span.start)))
            && ((rail[prev.start] == rail[span.start] && enhancement(id(t, &rail[span.start])))
                || (split::is_level(id(t, &rail[prev.start]))
                    && split::is_level(id(t, &rail[span.start]))))
        {
            prev.end = span.end;
        } else {
            result.push(span);
        }
    }
    result
}

/// Page over both the runes and the append target. Legacy fixtures have
/// a row of five sockets, where a short recipe already has an empty end.
pub(super) fn window_len(t: &sim::Tables, groups: &[Range<usize>]) -> usize {
    if t.modules.iter().any(|m| m.id == "ball") {
        groups.len() + usize::from(groups.last().is_none_or(|g| g.end < SPELL_MAX_MODULES))
    } else {
        groups.len().max(SOCKETS)
    }
}

pub(super) fn enhancement(name: &str) -> bool {
    matches!(
        name,
        "range_up" | "size_up" | "duration_up" | "cooldown_up" | "force_up" | "power_up"
    )
}

pub(super) use crate::human_id as label;

pub(super) fn level(
    t: &sim::Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>],
    index: usize,
    name: &str,
) -> usize {
    rail.iter()
        .zip(targets)
        .filter(|(r, target)| **target == Some(index as u8) && id(t, r) == name)
        .count()
}

/// The same Carry card follows the selected emission, including after
/// a drag into a different stage.
pub(super) fn carry_name(emitter: &str) -> &'static str {
    match emitter {
        "ball" => "Carry · Ride",
        "line" => "Carry · Grapple",
        "gas" => "Carry · Lift",
        "liquid" => "Carry · Recoil",
        "brush" => "Carry · Dash",
        _ => "Carry",
    }
}

/// Damage of all rays together, and what one of them has: `14 (4 to 5 each)`.
pub(super) fn shared(p: sim::PowerShare) -> String {
    match p {
        _ if p.rays <= 1 => p.total.to_string(),
        _ if p.least == p.most => format!("{} ({} each)", p.total, p.least),
        _ => format!("{} ({} to {} each)", p.total, p.least, p.most),
    }
}

pub(super) fn bonus(name: &str, levels: usize) -> String {
    match name {
        "range_up" | "size_up" | "power_up" | "force_up" => format!("+{}%", 20 * levels),
        "duration_up" => format!("+{}%", 100 * levels),
        "cooldown_up" => format!("−{levels} turn{}", if levels == 1 { "" } else { "s" }),
        _ => String::new(),
    }
}

/// On Bounce either carries a new emission or spends one existing
/// projectile rebound per split. Streams and strokes only have endpoints.
pub(super) enum Bounce {
    Link(&'static str),
    Split(String),
    Missing(&'static str),
}

pub(super) fn bounce(
    t: &sim::Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>],
    i: usize,
) -> Option<Bounce> {
    let owner = targets.get(i).copied().flatten()?;
    let receiver = t
        .modules
        .get(usize::from(rail.get(usize::from(owner))?.module))?;
    let endpoint = match receiver.id.as_str() {
        "line" => Some("At the end of the Line"),
        "brush" => Some("At the end of the stroke"),
        "gas" | "liquid" => Some("When the stream ends"),
        _ => None,
    };
    if let Some(fork) = rail
        .get(i + 1)
        .and_then(|r| t.modules.get(usize::from(r.module)))
        && is_fork(fork)
        && targets.get(i + 1) == Some(&Some(owner))
    {
        if endpoint.is_some() {
            return Some(Bounce::Missing("To split on bounce, use Ball with Bounce."));
        }
        if level(t, rail, targets, usize::from(owner), "sticky") > 0 {
            return Some(Bounce::Missing(
                "Sticky prevents bounces. Remove Sticky to split on bounce.",
            ));
        }
        if let Some((rays, ring, true)) = sim::split_info(t, rail, i + 1)
            && rays > 1
        {
            return Some(Bounce::Split(format!(
                "On bounce, split into {rays} rays ({})",
                split::shape(ring)
            )));
        }
        let purchased = receiver.stats.bounces > 0
            || rail.iter().zip(targets).any(|(r, target)| {
                *target == Some(owner)
                    && t.modules.get(usize::from(r.module)).is_some_and(|m| {
                        m.mods
                            .iter()
                            .any(|stat| matches!(stat,sim::tables::StatMod::Bounces(n) if *n>0))
                    })
            });
        return Some(if purchased {
            Bounce::Split(format!("On bounce, split with {}", label(&fork.id)))
        } else {
            Bounce::Missing("To split, add Bounce before On Bounce.")
        });
    }
    Some(Bounce::Link(
        endpoint.unwrap_or("On bounce or first impact"),
    ))
}

/// Read the same opening stats as the aim guide. A stroke's width field
/// is its drawing radius. The other emitters report full width.
pub(super) fn launch_readout(
    t: &sim::Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>],
) -> Option<(u8, String)> {
    let (r, stats, _, _) = sim::opening_shot(t, rail)?;
    let i = rail.iter().position(|m| m.module == r.module)?;
    let size = 100 + 20 * level(t, rail, targets, i, "size_up");
    let mut text = match id(t, &r) {
        "brush" => format!(
            "Reach {} px · radius {} px · ink {} px",
            stats.range, stats.width, stats.cells
        ),
        "line" | "gas" | "liquid" => format!("Reach {} px · width {} px", stats.range, stats.width),
        "ball"
            if level(t, rail, targets, i, "dig") > 0
                && level(t, rail, targets, i, "sticky") == 0 =>
        {
            let bore = sim::emitter_stats(t, rail, i)?;
            format!("Bore {} px · width {} px", bore.range, bore.width)
        }
        "ball" => format!(
            "Full power {:.1} px/tick · bounces {}",
            stats.speed as f32 / sim::FX_ONE as f32,
            stats.bounces
        ),
        _ => return None,
    };
    if matches!(id(t, &r), "ball" | "line") && level(t, rail, targets, i, "create_terrain") > 0 {
        let side = sim::enhancement::stamp_side(size as u16 / sim::spell_share(t, rail, i)).max(1);
        text.push_str(&format!(" · stamp {side}×{side} px"));
    }
    Some((i as u8, text))
}

impl UiModel {
    /// How many groups show beside the two arrows. A phone's stay 44 px wide, for a finger.
    fn window(&self) -> usize {
        match self.layout {
            crate::LayoutMode::Desktop => 8,
            crate::LayoutMode::CompactTouch => PHONE_GROUPS - usize::from(self.forge.rail_short),
        }
    }

    /// How many of `len` show. Without the arrows there is room for more: a phone's are as wide as
    /// two groups.
    pub(super) fn visible_len(&self, len: usize) -> usize {
        let most = self.window();
        let all = match self.layout {
            crate::LayoutMode::Desktop => most + 1,
            crate::LayoutMode::CompactTouch => (most + 2).min(PHONE_GROUPS + 1),
        };
        if len <= all { len } else { most }
    }

    /// The number of groups that this phone has room for beside both arrows.
    pub fn set_rail_room(&mut self, groups: usize) {
        let short = PHONE_GROUPS.saturating_sub(groups).min(PHONE_GROUPS - 1) as u8;
        if short == self.forge.rail_short {
            return;
        }
        self.forge.rail_short = short;
        self.fit_rail();
        self.bump_view();
    }

    /// After a change of the window: it ends with the rail, and the selected rune stays in view.
    pub(in crate::model) fn fit_rail(&mut self) {
        self.clamp_window();
        if let Some(raw) = self.forge.slot {
            self.focus_rune(raw.into());
        }
    }

    pub(super) fn rail_groups(&self) -> Vec<Range<usize>> {
        self.book_on_rail()
            .slot(self.forge.spell)
            .map_or_else(Vec::new, |(s, _)| groups(&self.cat.tables, &s.0))
    }

    /// Number of groups of the open spell.
    pub fn rail_len(&self) -> usize {
        self.rail_groups().len()
    }

    pub(super) fn focus_rune(&mut self, raw: usize) {
        let groups = self.rail_groups();
        if let Some(ordinal) = groups.iter().position(|g| g.contains(&raw)) {
            self.forge.slot = u8::try_from(groups[ordinal].start).ok();
            let len = window_len(&self.cat.tables, &groups);
            let width = self.visible_len(len);
            // The open end comes along with the last rune, unless there is room for one only.
            let end = if ordinal + 1 == groups.len() && width > 1 {
                len
            } else {
                ordinal + 1
            };
            self.forge.start = self
                .forge
                .start
                .min(ordinal)
                .min(len - width)
                .max(end.saturating_sub(width));
        }
    }

    fn clamp_window(&mut self) {
        let len = window_len(&self.cat.tables, &self.rail_groups());
        self.forge.start = self.forge.start.min(len - self.visible_len(len));
    }

    pub(super) fn shift_window(&mut self, forward: bool) {
        let page = (self.window() as i32 - 1).max(1);
        self.scroll_rail(if forward { page } else { -page });
        self.forge.slot = None;
    }

    /// Moves the rail along by some groups, for a rune that is being dragged. Keeps the selection.
    pub fn scroll_rail(&mut self, by: i32) {
        self.forge.start = self.forge.start.saturating_add_signed(by as isize);
        self.clamp_window();
        self.bump_view();
    }

    /// Puts group `src` where `dst` is, past it when moving right. `dst` can be the open end.
    pub(super) fn move_group(&mut self, src: usize, dst: usize) {
        let groups = self.rail_groups();
        let Some(span) = groups.get(src).cloned() else {
            return;
        };
        let end = groups.last().map_or(0, |g| g.end);
        let to = if src < dst {
            groups.get(dst).map_or(end, |g| g.end) - span.len()
        } else {
            groups[dst].start
        };
        let w = self.forge.spell;
        if span.start != to
            && let Some((spell, _)) = self.edit_book().slot_mut(w)
        {
            let runes: Vec<_> = spell.0.drain(span).collect();
            spell.0.splice(to..to, runes);
            // Commit the new selection on drop. While dragging, keep every target in place.
            self.forge.util_open = false;
            self.focus_rune(to);
        }
    }

    /// A rune of this spell whose slot has scrolled out of view: it can still be dropped.
    pub(in crate::model) fn carried_rune(&self, from: &QaId) -> bool {
        self.screen == Screen::Spellcraft
            && self.modals.is_empty()
            && (from.as_str().strip_prefix("slot.craft.rune."))
                .and_then(|i| i.parse::<usize>().ok())
                .is_some_and(|i| i < self.rail_groups().len())
    }

    /// The selected group and its neighbour on one side, if both exist.
    pub(super) fn step_target(&self, right: bool) -> Option<(usize, usize)> {
        let raw = usize::from(self.forge.slot?);
        let groups = self.rail_groups();
        let src = groups.iter().position(|g| g.contains(&raw))?;
        let dst = if right { src + 1 } else { src.checked_sub(1)? };
        (dst < groups.len()).then_some((src, dst))
    }

    pub(super) fn step_rune(&mut self, right: bool) {
        if let Some((src, dst)) = self.step_target(right) {
            self.move_group(src, dst);
        }
    }

    pub(super) fn remove_rune(&mut self, raw: usize) {
        let Some(group) = self.rail_groups().into_iter().find(|g| g.start == raw) else {
            return;
        };
        let w = self.forge.spell;
        if let Some((spell, _)) = self.edit_book().slot_mut(w) {
            spell.0.drain(group);
        }
        self.forge.slot = None;
        self.clamp_window();
    }

    pub(super) fn tune(&mut self, up: bool) {
        let Some((m, r)) = self.selected_module() else {
            return;
        };
        let is_split = split::is_level(&m.id);
        if !enhancement(&m.id) && !is_split {
            return;
        }
        let Some(raw) = self.forge.slot.map(usize::from) else {
            return;
        };
        if up {
            let next =
                if is_split && let Some((spell, _)) = self.book_on_rail().slot(self.forge.spell) {
                    split::next_level(&self.cat.tables, &spell.0, raw)
                } else {
                    r
                };
            self.add_module(next.module, Some(raw + 1));
        } else {
            let w = self.forge.spell;
            let grouped = self
                .rail_groups()
                .iter()
                .any(|g| g.start == raw && g.len() > 1);
            if let Some((s, _)) = self.edit_book().slot_mut(w) {
                s.0.remove(raw);
                if grouped {
                    self.focus_rune(raw);
                } else {
                    self.forge.slot = None;
                    self.clamp_window();
                }
            }
        }
    }
}
