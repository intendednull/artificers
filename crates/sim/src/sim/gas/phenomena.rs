//! Persistent spell effects share the gas clock, rollback state and sleep rule.
//! No projectile or queued effect is kept alive to hold a field open.

use super::{GAS_N, GAS_W, GasField, SALT_GAS, Vapor};
use crate::LIVE_FIELD_TICKS_PER_TURN as TICKS_PER_TURN;
use crate::sim::Sim;
use crate::sim::ca::{cell_rng, tick_key};
use crate::sim::spell::{Node, VORTEX_MAX_RADIUS, VORTEX_MAX_STRENGTH};
use crate::sim::stamp::{StampRule, StampShape};
use crate::tables::VaporChannel;
use crate::{GasSpecies, MatId, Phase, Px, RestoreError, Tables, TurnPhase};
use serde::{Deserialize, Serialize};

const MAX_ANCHORS: usize = 16;
use crate::enhancement::MAX_DURATION;
const ERUPTION_INTERVAL: u8 = 90;
const MAX_CONTACTS: usize = 32;
const CONTACT_CADENCE: u32 = 6;
const MAX_CONTACT_POWER: u8 = 130;

/// The dominant gas carries its contact effect as it rolls around cover.
/// An enhanced cast also sustains a pool at its origin. Carrying that reserve
/// downstream would multiply it, so only the contact effect travels.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(in crate::sim) struct Infusion {
    species: Option<Vapor>,
    // The dominant carrier travels with the same advection as its material.
    watch: Option<u32>,
    /// Air means an untyped or legacy cloud.
    pub(super) element: MatId,
    deposit: Option<MatId>,
    /// An elemental film settles more slowly than deliberate construction.
    settles: bool,
    erode: bool,
    shatter: bool,
    transmute: Option<MatId>,
    hold: u16,
}

impl Infusion {
    /// The same moving contact payload for a field product and a cast.
    pub(super) fn from_form(form: crate::tables::VaporForm) -> Self {
        if form.element == MatId::AIR {
            return Self::default();
        }
        Self {
            species: Some(form.channel.into()),
            element: form.element,
            deposit: form.settles,
            settles: form.settles.is_some(),
            ..Default::default()
        }
    }

    pub(in crate::sim) fn track(&mut self, id: u32, vapor: Vapor) {
        self.watch = Some(id);
        self.species = Some(vapor);
    }

    /// The source of a sustained cloud keeps its mark while the reserve lasts.
    pub(super) fn held(self) -> bool {
        self.hold > 0
    }

    pub(super) fn is_mist(self) -> bool {
        self.species == Some(Vapor::Reactive(GasSpecies::Brine))
    }

    fn travels(self) -> bool {
        self.watch.is_some()
            || self.deposit.is_some()
            || self.erode
            || self.shatter
            || self.transmute.is_some()
            || self.element != MatId::AIR
    }

    pub(super) fn flavor(self, g: &GasField, i: usize) -> u8 {
        if self.density(g, i) > 0 {
            self.element.0
        } else {
            0
        }
    }

    fn density(self, g: &GasField, i: usize) -> u16 {
        match self.species {
            Some(Vapor::Neutral) => g.neutral[i],
            Some(Vapor::Burning) => g.flame[i],
            Some(Vapor::Reactive(GasSpecies::Miasma)) => g.miasma[i],
            Some(Vapor::Reactive(GasSpecies::Ether)) => g.ether[i],
            Some(Vapor::Reactive(GasSpecies::Brine)) => g.brine[i],
            Some(Vapor::Reactive(GasSpecies::Steam)) => g.steam[i],
            None => 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
struct Anchor {
    at: Px,
    watch: Option<u32>,
    radius: u16,
    strength: u16,
    repulsion: bool,
    volcano: bool,
    by: u8,
    left: u16,
    total: u16,
    eruption: u8,
    /// Rays of a Split that share this field.
    share: u16,
}

#[derive(Default, Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(in crate::sim) struct Phenomena {
    /// Empty until a cloud with special properties is emitted.
    pub(super) clouds: Vec<Infusion>,
    /// What the mist (`Brine`) in each cell is made of, whatever else is in the cell: air for none, or for one
    /// without an element. Empty until a mist with an element is emitted.
    pub(super) mists: Vec<MatId>,
    anchors: Vec<Anchor>,
}

impl Phenomena {
    pub(super) fn anchored(&self) -> bool {
        !self.anchors.is_empty()
    }

    pub(in crate::sim) fn validate(
        &self,
        tables: &Tables,
        w: u16,
        h: u16,
    ) -> Result<(), RestoreError> {
        if self.anchors.len() > MAX_ANCHORS
            || self.anchors.iter().any(|a| {
                !(0..i32::from(w)).contains(&a.at.x)
                    || !(0..i32::from(h)).contains(&a.at.y)
                    || (a.by != super::NO_SEAT && usize::from(a.by) >= super::MAX_SEATS)
                    || a.left == 0
                    || a.left > a.total
                    || a.total > TICKS_PER_TURN * MAX_DURATION
                    || a.eruption >= ERUPTION_INTERVAL
                    || a.radius > VORTEX_MAX_RADIUS
                    || a.strength > VORTEX_MAX_STRENGTH
                    || a.share == 0
            })
            || (!self.clouds.is_empty() && self.clouds.len() != GAS_N)
            || (!self.mists.is_empty() && self.mists.len() != GAS_N)
            || self.mists.iter().any(|&m| {
                let form = tables.reactions.field.form(m);
                m != MatId::AIR
                    && form.is_none_or(|f| f.channel != VaporChannel::Heavy || f.element != m)
            })
            || self.clouds.iter().any(|c| {
                c.hold > MAX_DURATION * TICKS_PER_TURN
                    || tables.mat(c.element).is_none()
                    || [c.deposit, c.transmute]
                        .into_iter()
                        .flatten()
                        .any(|m| m == MatId::AIR || tables.mat(m).is_none())
            })
        {
            return Err(RestoreError::Malformed);
        }
        Ok(())
    }
}

impl GasField {
    pub(in crate::sim) fn detach_watch(&mut self, id: u32) {
        for a in &mut self.effects.anchors {
            if a.watch == Some(id) {
                a.watch = None;
            }
        }
        for c in &mut self.effects.clouds {
            if c.watch == Some(id) {
                c.watch = None;
            }
        }
    }

    pub(in crate::sim) fn attach_field(&mut self, id: u32) {
        if let Some(a) = self.effects.anchors.last_mut() {
            a.watch = Some(id);
        }
    }

    pub(in crate::sim) fn field_clock(&self, id: u32) -> Option<(u16, u16)> {
        self.effects
            .anchors
            .iter()
            .find(|a| a.watch == Some(id))
            .map(|a| (a.left, a.total))
    }

    pub(in crate::sim) fn watched_cloud(
        &self,
        id: u32,
        w: u16,
        h: u16,
    ) -> impl Iterator<Item = (Px, u16)> + '_ {
        self.effects
            .clouds
            .iter()
            .enumerate()
            .filter_map(move |(i, c)| {
                if c.watch != Some(id) || self.solid[i] != 0 {
                    return None;
                }
                let d = c.density(self, i);
                if d == 0 {
                    return None;
                }
                let stride = usize::from(GAS_W);
                let (x, y) = Self::gas_to_world(i % stride, i / stride, w, h);
                Some((Px { x, y }, d))
            })
    }

    pub(in crate::sim) fn valid_watch_tags(&self, next_body: u32) -> bool {
        self.effects
            .anchors
            .iter()
            .all(|a| a.watch.is_none_or(|id| id < next_body))
            && self.effects.clouds.iter().all(|c| {
                c.watch
                    .is_none_or(|id| id < next_body && c.species.is_some())
            })
    }

    /// Refresh only gas still present at the original nozzle or burst. Ignition,
    /// condensation, electrical boiling and new walls can consume the source.
    pub(super) fn sustain(&mut self, advance: bool) {
        for (i, c) in self.effects.clouds.iter_mut().enumerate() {
            if c.hold == 0 {
                continue;
            }
            let burning = self.flame[i] > 200 && matches!(c.species, Some(Vapor::Reactive(_)));
            let d = match c.species {
                Some(Vapor::Neutral) => &mut self.neutral[i],
                Some(Vapor::Burning) => &mut self.flame[i],
                Some(Vapor::Reactive(GasSpecies::Miasma)) => &mut self.miasma[i],
                Some(Vapor::Reactive(GasSpecies::Brine)) => &mut self.brine[i],
                Some(Vapor::Reactive(GasSpecies::Ether)) => &mut self.ether[i],
                Some(Vapor::Reactive(GasSpecies::Steam)) => &mut self.steam[i],
                None => continue,
            };
            if self.solid[i] != 0 || burning || *d == 0 {
                *c = Infusion::default();
                continue;
            }
            if advance {
                c.hold -= 1;
            }
            // Modest trickle, below direct steam damage. The natural flow can
            // still overwhelm the source or carry the charge around a corner.
            *d = (*d).max(if c.species == Some(Vapor::Burning) {
                1300
            } else {
                820
            });
        }
    }

    /// Copy a contact rune from the dominant upstream cell, independently of
    /// attribution (a spark may change kill credit without changing material).
    pub(super) fn advect_infusion(&mut self, i: usize, src: usize) {
        if self.effects.clouds.is_empty() {
            return;
        }
        let local = self.effects.clouds[i];
        if local.hold > 0 {
            return;
        }
        let upstream = self.effects.clouds[src];
        let here = local.density(self, i);
        if upstream.travels() && self.solid[src] == 0 && upstream.density(self, src) > here {
            self.cloud_tmp[i] = Infusion {
                hold: 0,
                ..upstream
            };
        } else if here == 0 || !local.travels() {
            self.cloud_tmp[i] = Infusion::default();
        }
    }
}

impl Phenomena {
    /// What the mist in cell `i` is made of.
    pub(super) fn mist(&self, i: usize) -> MatId {
        self.mists.get(i).copied().unwrap_or(MatId::AIR)
    }

    /// `amount` of a mist of `element` came to the `had` in cell `i`. It names the cell if it is at least half as
    /// much, as a new cloud does.
    pub(super) fn add_mist(&mut self, i: usize, element: MatId, amount: i32, had: i32) {
        if amount <= 0 || amount < had / 2 {
            return;
        }
        if element != MatId::AIR && self.mists.is_empty() {
            self.mists.resize(GAS_N, MatId::AIR);
        }
        if let Some(m) = self.mists.get_mut(i) {
            *m = element;
        }
    }
}

/// The element that most of the mist in a cell comes from, given the parts that flow into it (`from`) and what it
/// was (`own`). Parts of one element count together. Of equal ones the cell keeps its own, and otherwise the lower
/// material number wins. All parts are from before the tick, so neither the order in which cells are visited nor
/// the side that a part comes from matters.
pub(super) fn most_of(own: MatId, from: [(MatId, i32); 5]) -> MatId {
    let mut best = (0, own);
    for (element, _) in from {
        let all = from.iter().filter(|p| p.0 == element);
        let sum: i64 = all.map(|p| i64::from(p.1)).sum();
        let tied = sum == best.0 && best.1 != own && (element == own || element < best.1);
        if sum > best.0 || tied {
            best = (sum, element);
        }
    }
    best.1
}

impl Sim {
    pub(in crate::sim) fn field_duration(&self, percentage: u16) -> u16 {
        let turns = (percentage / 100).clamp(1, MAX_DURATION);
        if self.state.turn.phase == TurnPhase::Sandbox {
            turns * TICKS_PER_TURN
        } else {
            turns
        }
    }

    pub(in crate::sim) fn cloud_effect(&self, n: &Node) -> Infusion {
        let Some((species, _, _)) = n.gas_emit else {
            return Infusion::default();
        };
        let base = n
            .element
            .and_then(|m| self.tables.reactions.field.form(m))
            .map(Infusion::from_form)
            .unwrap_or_default();
        let deposit = n.deposit.or(base.deposit);
        if n.duration <= 100
            && n.element.is_none()
            && !n.erode
            && deposit.is_none()
            && !n.shatter
            && n.transmute.is_none()
        {
            return Infusion::default();
        }
        Infusion {
            species: Some(Vapor::for_node(n, species)),
            watch: None,
            element: base.element,
            deposit,
            settles: n.deposit.is_none() && deposit.is_some(),
            erode: n.erode,
            shatter: n.shatter,
            transmute: n.transmute,
            hold: if n.duration <= 100 {
                0
            } else if self.state.turn.phase == TurnPhase::Sandbox {
                self.field_duration(n.duration) - TICKS_PER_TURN
            } else {
                // Pay for whole *following* turns, plus the partial cast turn.
                self.field_duration(n.duration)
            },
        }
    }

    pub(in crate::sim) fn emit_spell_gas(&mut self, n: &Node, (x, y): (i32, i32), by: u8) {
        if let Some((species, amount, radius)) = n.gas_emit {
            self.emit_cloud(
                Vapor::for_node(n, species),
                x,
                y,
                radius,
                amount,
                (by, self.cloud_effect(n)),
            );
        }
    }

    /// Where a Volcano released at `at` stands: on the first ground below.
    /// With none before the arena's open floor it stays where it was
    /// released. The scan covers one column of the grid at most.
    pub(in crate::sim) fn vent_floor(&self, at: Px) -> Px {
        (at.y..i32::from(self.state.h) - 1)
            .find(|&y| self.blocks(at.x, y + 1))
            .map_or(at, |y| Px { x: at.x, y })
    }

    /// Returns where the field settled.
    pub(in crate::sim) fn anchor_phenomenon(&mut self, n: &Node, x: i32, y: i32, by: u8) -> Px {
        let mut at = Px { x, y };
        if (!n.volcano && n.vortex_radius == 0) || self.cell_mat(x, y).is_none() {
            return at;
        }
        if n.volcano {
            at = self.vent_floor(at);
        }
        let total = self.field_duration(n.duration);
        let anchor = Anchor {
            at,
            watch: None,
            radius: n.vortex_radius,
            strength: n.vortex_strength,
            repulsion: n.repulsion,
            volcano: n.volcano,
            by,
            left: total,
            total,
            eruption: 0,
            share: n.share.max(1),
        };
        let anchors = &mut self.ensure_gas().effects.anchors;
        let evicted = (anchors.len() >= MAX_ANCHORS).then(|| anchors.remove(0));
        anchors.push(anchor);
        if let Some(id) = evicted.and_then(|a| a.watch) {
            // Capacity eviction is cancellation, never a recursive detonation.
            self.cancel_watch(id);
        }
        if n.volcano {
            self.raise_cone(at.x, at.y, i32::from(n.share.max(1)));
        }
        at
    }

    /// Remaining sustain time at the longest-lived cloud source. Like field
    /// timers, this counts ticks in the practice cavern and turns in a duel.
    /// Natural drifting wisps have no clock of their own.
    pub fn plume_sustain_left(&self) -> Option<u16> {
        self.state
            .gas
            .as_ref()?
            .effects
            .clouds
            .iter()
            .map(|c| c.hold)
            .max()
            .filter(|&left| left > 0)
    }

    /// Read-only markers for the arena and workshop, in oldest-first order.
    /// Returns centre, vortex radius (0 if absent), volcanic vent, remaining
    /// and total lifetime in the same units (turns or live ticks).
    pub fn active_phenomena(&self) -> impl Iterator<Item = crate::view::Phenomenon> + '_ {
        self.state.gas.iter().flat_map(|g| {
            g.effects.anchors.iter().map(|a| crate::view::Phenomenon {
                at: a.at,
                vortex_radius: a.radius,
                repulsion: a.repulsion,
                volcano: a.volcano,
                left: a.left,
                total: a.total,
                tick: self.state.tick,
            })
        })
    }

    pub(in crate::sim) fn anchored_vortexes(
        &self,
    ) -> impl Iterator<Item = (Px, u16, u16, bool)> + '_ {
        self.state.gas.iter().flat_map(|g| {
            g.effects
                .anchors
                .iter()
                .filter(|a| a.radius > 0 && a.strength > 0)
                .map(|a| (a.at, a.radius, a.strength, a.repulsion))
        })
    }

    fn raise_cone(&mut self, x: i32, y: i32, share: i32) {
        let Some(id) = self.tables.materials.iter().position(|m| m.name == "Stone") else {
            return;
        };
        let rule = StampRule::Fill {
            mat: MatId(id as u8),
            caster_team: None,
        };
        let key = tick_key(self.state.seed, self.state.tick, SALT_GAS ^ 6);
        // Leave a five-pixel open chimney down the centre.
        let foot = 23 / share;
        for dx in 3..=foot {
            for sx in [x - dx, x + dx] {
                self.stamp(
                    StampShape::Column {
                        x0: sx,
                        x1: sx,
                        y_top: y - (foot - dx) * 2 / 3,
                        y_bot: y + 2 / share,
                    },
                    rule,
                    key,
                );
            }
        }
    }

    fn erupt(&mut self, a: Anchor, lava: MatId) {
        let Px { x, y } = a.at;
        let key = tick_key(self.state.seed, self.state.tick, SALT_GAS ^ 7);
        if lava != MatId::AIR {
            let rule = StampRule::Fill {
                mat: lava,
                caster_team: None,
            };
            // A central molten vent and an arc of descending droplets, or one ray's part of both.
            let share = i32::from(a.share);
            let vent = 90 / share;
            let half = if share == 1 { 2 } else { (vent / 18).min(2) };
            let tall = vent / (2 * half + 1);
            if tall > 0 {
                self.stamp(
                    StampShape::Column {
                        x0: x - half,
                        x1: x + half,
                        y_top: y - tall + 1,
                        y_bot: y,
                    },
                    rule,
                    key,
                );
            }
            for i in 0..9 / a.share {
                let noise = cell_rng(key, x as u16, y as u16 + i);
                let dx = ((noise % 51) as i32 - 25) / share;
                let top = y - (27 + ((noise >> 8) % 20) as i32) / share + dx * dx / 50;
                self.stamp(
                    StampShape::Disc {
                        cx: x + dx,
                        cy: top,
                        r: 1,
                    },
                    rule,
                    key,
                );
            }
        }
        let part = |whole: u16| whole / a.share.max(1);
        self.gas_impulse_radial(
            x,
            y - 17 / i32::from(a.share.max(1)),
            (part(3) as u8).max(1), // <= 3
            part(450),
            part(1200),
            part(1800),
            a.by,
        );
    }

    /// One contact per sampled ray, limited globally. Only touch the first
    /// surface exposed to the cloud. No ray continues through a wall.
    fn gas_contacts(&self, g: &GasField) -> Vec<(u16, u16, StampRule)> {
        let tick = self.state.tick;
        let mut changes = Vec::new();
        if g.effects.clouds.is_empty() || !tick.is_multiple_of(CONTACT_CADENCE) {
            return changes;
        }
        let (w, h) = self.size();
        let stride = usize::from(GAS_W);
        let key = tick_key(self.state.seed, tick, SALT_GAS ^ 8);
        let start = (key % GAS_N as u64) as usize;
        for offset in 0..GAS_N {
            let i = (start + offset) % GAS_N;
            let c = g.effects.clouds[i];
            let rules = &self.tables.reactions.field;
            let density = c.density(g, i);
            if !c.travels() || g.solid[i] != 0 || density == 0 {
                continue;
            }
            let corrosive = density >= rules.corrode_at
                && rules
                    .form(c.element)
                    .is_some_and(|v| v.corrosive && Some(Vapor::from(v.channel)) == c.species);
            let payload = density >= 170;
            if !corrosive
                && (!payload
                    || (!c.erode && !c.shatter && c.deposit.is_none() && c.transmute.is_none()))
            {
                continue;
            }
            let (cx, cy) = GasField::gas_to_world(i % stride, i / stride, w, h);
            let jitter = cell_rng(key, cx as u16, cy as u16);
            for (dx, dy, span, side) in [
                (0, 1, h / super::GAS_H, w / super::GAS_W),
                (0, -1, h / super::GAS_H, w / super::GAS_W),
                (1, 0, w / super::GAS_W, h / super::GAS_H),
                (-1, 0, w / super::GAS_W, h / super::GAS_H),
            ] {
                let cross = (jitter % u64::from(side.max(1))) as i32 - i32::from(side / 2);
                let (x, y) = (cx + dy * cross, cy + dx * cross);
                if self.cell_mat(x, y) != Some(MatId::AIR) {
                    continue;
                }
                for dist in 1..=i32::from(span.max(1)) + 1 {
                    let (sx, sy) = (x + dx * dist, y + dy * dist);
                    let Some(m) = self.cell_mat(sx, sy) else {
                        break;
                    };
                    if m == MatId::AIR || matches!(self.info(m).phase, Phase::Gas | Phase::Energy) {
                        continue;
                    }
                    let action = if payload && let Some(mat) = c.transmute {
                        Some(StampRule::Transmute { mat })
                    } else if payload && c.shatter {
                        (self.info(m).hardness <= MAX_CONTACT_POWER).then_some(StampRule::Shatter {
                            power: MAX_CONTACT_POWER,
                        })
                    } else if payload && c.erode {
                        Some(StampRule::Erase {
                            power: MAX_CONTACT_POWER,
                        })
                    } else if corrosive
                        && rules.surface_contact(c.element, m)
                            == Some(crate::tables::FieldContact::Corrode)
                    {
                        Some(StampRule::Erase {
                            power: rules.corrode_hardness,
                        })
                    } else {
                        None
                    };
                    if let Some(rule) = action {
                        changes.push((sx as u16, sy as u16, rule));
                    }
                    if payload
                        && let Some(mat) = c.deposit
                        && (!c.settles || tick.is_multiple_of(3 * CONTACT_CADENCE))
                        && changes.len() < MAX_CONTACTS
                        && self.cell_mat(sx - dx, sy - dy) == Some(MatId::AIR)
                    {
                        changes.push((
                            (sx - dx) as u16,
                            (sy - dy) as u16,
                            StampRule::Fill {
                                mat,
                                caster_team: None,
                            },
                        ));
                    }
                    break;
                }
                if changes.len() >= MAX_CONTACTS {
                    return changes;
                }
            }
        }
        changes
    }

    /// While the world stands a field only counts its turns, at the start of each.
    pub(super) fn count_field_turn(&mut self) {
        let turn = &self.state.turn;
        if turn.phase != TurnPhase::TurnIntro || turn.ticks_in_phase != 0 {
            return;
        }
        if let Some(g) = self.state.gas.as_mut() {
            g.sustain(true);
            g.effects.anchors.retain_mut(|a| {
                a.left = a.left.saturating_sub(1);
                a.left != 0
            });
        }
    }

    pub(super) fn step_phenomena(&mut self, lava: MatId) {
        let turn = &self.state.turn;
        let advance = turn.phase == TurnPhase::Sandbox
            || turn.phase == TurnPhase::TurnIntro && turn.ticks_in_phase == 0;
        let Some(g) = self.state.gas.as_ref() else {
            return;
        };
        let changes = self.gas_contacts(g);
        let g = self.state.gas.as_mut().expect("active gas field");
        g.sustain(advance);
        let mut erupt = Vec::new();
        g.effects.anchors.retain_mut(|a| {
            if advance {
                a.left = a.left.saturating_sub(1);
            }
            if a.volcano && a.left > 0 {
                if a.eruption == 0 {
                    erupt.push(*a);
                }
                a.eruption = (a.eruption + 1) % ERUPTION_INTERVAL;
            }
            a.left != 0
        });
        let key = tick_key(self.state.seed, self.state.tick, SALT_GAS ^ 9);
        for (x, y, rule) in changes {
            self.apply_stamp_cell(x, y, rule, 0, key);
        }
        for a in erupt {
            self.erupt(a, lava);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_transmutation_ids_are_rejected_before_a_cloud_touches_terrain() {
        let tables = Tables::minimal();
        let mut p = Phenomena::default();
        p.clouds.resize(GAS_N, Infusion::default());
        p.clouds[90].species = Some(Vapor::Reactive(GasSpecies::Brine));
        for target in [MatId::AIR, MatId(u8::MAX)] {
            p.clouds[90].transmute = Some(target);
            assert_eq!(p.validate(&tables, 512, 288), Err(RestoreError::Malformed));
        }
        p.clouds[90].transmute = Some(MatId(1));
        assert!(p.validate(&tables, 512, 288).is_ok());
        p.clouds[90].element = MatId(u8::MAX);
        assert_eq!(p.validate(&tables, 512, 288), Err(RestoreError::Malformed));
    }

    #[test]
    fn sustained_fields_exceed_ten_turns_and_the_seventeenth_replaces_only_the_oldest() {
        let t = std::sync::Arc::new(Tables::phase1_stub());
        let mut init = crate::MatchInit::duel(8, &t);
        init.config.phase_ticks.intro = 1;
        init.config.phase_ticks.action = Some(2);
        init.config.phase_ticks.resolve = 1;
        let mut sim = Sim::new(t, &init).unwrap();
        let mut n = sim.node_of(0, 0, 0).unwrap();
        assert_eq!(sim.field_duration(u16::MAX), MAX_DURATION);
        n.duration = 1400;
        n.vortex_radius = 40;
        n.vortex_strength = 90;
        for x in 200..217 {
            sim.anchor_phenomenon(&n, x, 70, 0);
        }
        assert_eq!(
            sim.active_phenomena().map(|a| a.at.x).collect::<Vec<_>>(),
            (201..217).collect::<Vec<_>>()
        );
        for remaining in (1..=14).rev() {
            assert_eq!(sim.active_phenomena().count(), 16);
            assert!(
                sim.active_phenomena()
                    .all(|a| a.total == 14 && a.left == remaining)
            );
            let turn = sim.turn().turn;
            while sim.turn().turn == turn {
                sim.tick(crate::TickInput::default(), &mut vec![]);
            }
        }
        assert_eq!(sim.turn().turn, 14);
        assert_eq!(sim.active_phenomena().count(), 0);
    }
}
