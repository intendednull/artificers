//! One-shot links detached from the spent carrier. The original seat's book
//! supplies the next stage exactly as it does for an in-flight trigger.
//! Waiting footprints do not occupy flight slots or affect turn quiescence.

use super::{Body, Node, Origin, Sim, TRIGGER_POWER, normalise};
use crate::sim::{State, actors::NO_SEAT, gas::CLOUD_EDGE};
use crate::view::{PendingTrigger, TriggerSource};
use crate::{MAX_TRIGGERS, Px, RestoreError, STROKE_MAX_INK, SimEvent, Tables, TurnPhase};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_WATCHES: usize = 16;
/// Sparse ownership is bounded independently of the amount of liquid drawn.
/// Reserve space for all owners under the non-grid snapshot budget.
const MAX_MARKS: usize = 4096;
const OWNER_GRACE: u32 = 60;
const WIRE_VIEW_LIMIT: usize = 64;

/// A stroke is an eight-connected path. One byte per step preserves every
/// bend while keeping all sixteen longest tripwires below 10 KiB.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Wire {
    start: Px,
    steps: Vec<u8>,
    radius: u8,
}

impl Wire {
    fn new(points: &[(u16, u16)], radius: u8) -> Option<Self> {
        let &(x, y) = points.first()?;
        let steps = points
            .windows(2)
            .map(|p| {
                let dx = i32::from(p[1].0) - i32::from(p[0].0);
                let dy = i32::from(p[1].1) - i32::from(p[0].1);
                (dx + 1 + 3 * (dy + 1)) as u8
            })
            .collect();
        Some(Self {
            start: Px {
                x: x.into(),
                y: y.into(),
            },
            steps,
            radius,
        })
    }

    fn points(&self) -> impl Iterator<Item = Px> + '_ {
        core::iter::once(self.start).chain(self.steps.iter().scan(self.start, |p, &step| {
            p.x += i32::from(step % 3) - 1;
            p.y += i32::from(step / 3) - 1;
            Some(*p)
        }))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Footprint {
    Cloud,
    Pool,
    Stroke(Wire),
    Field,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Watch {
    id: u32,
    owner: u8,
    book: u8,
    slot: u8,
    journey: u32,
    stage: u8,
    /// The ray that left this trigger behind ([`Node::ray`]).
    ray: u16,
    source: Footprint,
    at: Px,
    dir: (i16, i16),
    on_expire: bool,
    radius: u16,
    born: u32,
    turn: u32,
    total: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::sim) struct Watches {
    // In arming order. Each entry owns exactly one delayed activation.
    pending: Vec<Watch>,
    // Row-major index -> original jet ID. Tags move in the same swaps as
    // liquid, including density displacements between two different pools.
    liquid: BTreeMap<u32, u32>,
}

impl Watches {
    pub(in crate::sim) fn snapshot_reserve(&self) -> usize {
        self.liquid.len() * 7
            + self
                .pending
                .iter()
                .map(|w| match &w.source {
                    Footprint::Stroke(path) => 64 + path.steps.len(),
                    _ => 64,
                })
                .sum::<usize>()
    }

    #[inline]
    pub(in crate::sim) fn forget_liquid(&mut self, i: usize) {
        if !self.liquid.is_empty() {
            self.liquid.remove(&(i as u32));
        }
    }

    #[inline]
    pub(in crate::sim) fn swap_liquid(&mut self, i: usize, j: usize) {
        if self.liquid.is_empty() {
            return;
        }
        let (i, j) = (i as u32, j as u32);
        let a = self.liquid.remove(&i);
        let b = self.liquid.remove(&j);
        if let Some(id) = a {
            self.liquid.insert(j, id);
        }
        if let Some(id) = b {
            self.liquid.insert(i, id);
        }
    }

    pub(in crate::sim) fn validate(&self, s: &State, t: &Tables) -> Result<(), RestoreError> {
        let valid =
            |p: Px| (0..i32::from(s.w)).contains(&p.x) && (0..i32::from(s.h)).contains(&p.y);
        if self.pending.len() > MAX_WATCHES
            || self.liquid.len() > MAX_MARKS
            || s.gas
                .as_ref()
                .is_some_and(|g| !g.valid_watch_tags(s.next_body))
        {
            return Err(RestoreError::Malformed);
        }
        for (index, w) in self.pending.iter().enumerate() {
            if !valid(w.at)
                || s.tick.wrapping_sub(w.born) > u32::MAX / 2
                || s.turn.turn.wrapping_sub(w.turn) > u32::MAX / 2
                || w.id >= s.next_body
                || w.journey > s.next_body
                || self.pending[..index].iter().any(|other| other.id == w.id)
                || s.bodies.iter().any(|b| b.id == w.id)
                || !s
                    .artificers
                    .iter()
                    .any(|a| a.id == w.owner && a.seat == w.book)
                || w.stage >= MAX_TRIGGERS
                || w.radius > super::MINE_REACH_CAP
                || (w.radius == 0) != w.on_expire
                || i32::from(w.dir.0).abs() > crate::trig::Q14
                || i32::from(w.dir.1).abs() > crate::trig::Q14
            {
                return Err(RestoreError::Malformed);
            }
            let book = if w.book == NO_SEAT {
                &t.default_spellbook
            } else {
                s.books
                    .get(usize::from(w.book))
                    .ok_or(RestoreError::Malformed)?
            };
            let (spell, _) = book.slot(w.slot).ok_or(RestoreError::Malformed)?;
            let nodes = super::compile(t, &spell.0, false).ok_or(RestoreError::Malformed)?;
            let node = nodes
                .split_inclusive(|n| n.trigger.is_some())
                .nth(usize::from(w.stage))
                .and_then(|g| g.last())
                .ok_or(RestoreError::Malformed)?;
            if !super::counts(w.ray, node.share)
                || node.on_expire != w.on_expire
                || node.when_near == w.on_expire
                || node.near_radius != w.radius
            {
                return Err(RestoreError::Malformed);
            }
            let timed = matches!(w.source, Footprint::Pool | Footprint::Stroke(_));
            let units = if s.turn.phase == TurnPhase::Sandbox {
                crate::LIVE_FIELD_TICKS_PER_TURN
            } else {
                1
            };
            let total = if timed {
                crate::enhancement::duration_turns(1, node.duration / 100) * units
            } else {
                0
            };
            let matches = match &w.source {
                Footprint::Cloud => node.watches_cloud(),
                Footprint::Pool => node.watches_pool(),
                Footprint::Field => node.has_field(),
                Footprint::Stroke(wire) => {
                    node.when_near
                        && !node.has_field()
                        && node.kind == crate::tables::DeliveryKind::Paint
                        && (1..=crate::STROKE_MAX_RADIUS).contains(&u16::from(wire.radius))
                        && wire.steps.len() <= usize::from(STROKE_MAX_INK)
                        && wire.steps.iter().all(|&step| step <= 8)
                        && wire.points().all(valid)
                }
            };
            if !matches || w.total != total {
                return Err(RestoreError::Malformed);
            }
        }
        for (&i, &id) in &self.liquid {
            let marked = s
                .cells
                .get(i as usize)
                .and_then(|c| t.mat(c.mat))
                .is_some_and(|m| m.phase == crate::Phase::Liquid);
            let watching = self
                .pending
                .iter()
                .any(|w| w.id == id && matches!(w.source, Footprint::Pool));
            // Before the jet finishes, its tags belong to its travelling body.
            let filling = s.bodies.iter().any(|b| b.id == id && b.node.watches_pool());
            if !marked || (!watching && !filling) {
                return Err(RestoreError::Malformed);
            }
        }
        Ok(())
    }
}

impl Node {
    fn has_field(&self) -> bool {
        self.vortex_radius > 0 || self.volcano
    }
    pub(super) fn awaits_footprint(&self) -> bool {
        self.on_expire || self.when_near && (!self.ball || self.has_field())
    }
    pub(super) fn watches_cloud(&self) -> bool {
        self.awaits_footprint()
            && !self.has_field()
            && self.kind == crate::tables::DeliveryKind::Brush
            && self.mat.is_none()
            && self.gas_emit.is_some()
    }
    pub(super) fn watches_pool(&self) -> bool {
        self.when_near
            && !self.has_field()
            && self.kind == crate::tables::DeliveryKind::Brush
            && self.mat.is_some()
    }
}

impl Watch {
    fn detection_radius(&self) -> u16 {
        self.radius
            + match &self.source {
                Footprint::Stroke(wire) => u16::from(wire.radius),
                _ => 0,
            }
    }

    fn clock(&self, sim: &Sim) -> (u16, u16) {
        if matches!(self.source, Footprint::Field) {
            return sim
                .state
                .gas
                .as_ref()
                .and_then(|g| g.field_clock(self.id))
                .unwrap_or_default();
        }
        let elapsed = if sim.state.turn.phase == TurnPhase::Sandbox {
            sim.state.tick.wrapping_sub(self.born)
        } else {
            sim.state.turn.turn.wrapping_sub(self.turn)
        };
        (
            self.total
                .saturating_sub(elapsed.min(u32::from(u16::MAX)) as u16),
            self.total,
        )
    }

    fn view(&self, sim: &Sim) -> PendingTrigger {
        let (left, total) = self.clock(sim);
        let source = match self.source {
            Footprint::Cloud => TriggerSource::Cloud,
            Footprint::Pool => TriggerSource::Pool,
            Footprint::Stroke(_) => TriggerSource::Stroke,
            Footprint::Field => TriggerSource::Field,
        };
        PendingTrigger {
            id: self.id,
            source,
            // The cellular step can move tagged material after polling.
            // Keep the marker on this frame's footprint, including after a seek.
            at: if matches!(self.source, Footprint::Pool | Footprint::Cloud) {
                sim.footprint_anchor(self, |_| {}).0
            } else {
                self.at
            },
            radius: self.radius,
            on_expire: self.on_expire,
            left,
            total,
        }
    }
}

impl Sim {
    /// One marker per armed persistent carrier, oldest first.
    pub fn pending_triggers(&self) -> impl Iterator<Item = PendingTrigger> + '_ {
        self.state.watches.pending.iter().map(|w| w.view(self))
    }

    /// At most 64 actual pixel centres including the two ends. Detection
    /// uses every centre along the original painted path.
    pub fn pending_wire(&self, id: u32) -> impl Iterator<Item = Px> + '_ {
        self.state
            .watches
            .pending
            .iter()
            .find_map(|w| match &w.source {
                Footprint::Stroke(path) if w.id == id => Some(path),
                _ => None,
            })
            .into_iter()
            .flat_map(|path| {
                let stride = path.steps.len().div_ceil(WIRE_VIEW_LIMIT - 1).max(1);
                path.points().enumerate().filter_map(move |(i, p)| {
                    (i.is_multiple_of(stride) || i == path.steps.len()).then_some(p)
                })
            })
    }

    /// Every centre tested by When Near, and its inclusive radius in arena
    /// pixels. Includes the actual brush nib, tagged liquid and moving gas.
    /// This is a read-only view. The wire shown down the middle may be sampled.
    pub fn trigger_footprint(&self, id: u32, visit: impl FnMut(Px)) -> Option<u16> {
        let w = self
            .state
            .watches
            .pending
            .iter()
            .find(|w| w.id == id && !w.on_expire)?;
        self.footprint_anchor(w, visit)
            .1
            .then_some(w.detection_radius())
    }

    /// Returns the anchor used by expiry, even on the last fading frame.
    /// The bool says whether there is still a detectable footprint.
    fn footprint_anchor(&self, w: &Watch, mut visit: impl FnMut(Px)) -> (Px, bool) {
        match &w.source {
            Footprint::Cloud => {
                let mut peak = 0;
                let mut at = w.at;
                if let Some(g) = &self.state.gas {
                    for (p, d) in g.watched_cloud(w.id, self.state.w, self.state.h) {
                        if d > peak {
                            peak = d;
                            at = p;
                        }
                        if d >= CLOUD_EDGE {
                            visit(p);
                        }
                    }
                }
                (at, peak >= CLOUD_EDGE)
            }
            Footprint::Pool => {
                let width = u32::from(self.state.w);
                let mut first = None;
                for (&i, &id) in &self.state.watches.liquid {
                    if id == w.id {
                        let p = Px {
                            x: (i % width) as i32,
                            y: (i / width) as i32,
                        };
                        first.get_or_insert(p);
                        visit(p);
                    }
                }
                (first.unwrap_or(w.at), first.is_some())
            }
            Footprint::Stroke(wire) => {
                wire.points().for_each(visit);
                (w.at, true)
            }
            Footprint::Field => {
                visit(w.at);
                (w.at, true)
            }
        }
    }

    fn owner_present(&self, seat: u8) -> bool {
        seat == NO_SEAT || seat < 8 && (self.state.turn.removed & (1 << seat)) == 0
    }

    fn untag(&mut self, id: u32) {
        self.state.watches.liquid.retain(|_, owner| *owner != id);
        if let Some(g) = self.state.gas.as_mut() {
            g.detach_watch(id);
        }
    }

    pub(in crate::sim) fn cancel_watch(&mut self, id: u32) {
        self.state.watches.pending.retain(|w| w.id != id);
        self.untag(id);
    }

    /// A later occupant of this seat must never release the former
    /// occupant's trap with their own book.
    pub(in crate::sim) fn cancel_seat_triggers(&mut self, seat: u8) {
        let mut ids: Vec<_> = self
            .state
            .watches
            .pending
            .iter()
            .filter(|w| w.book == seat)
            .map(|w| w.id)
            .collect();
        ids.extend(
            self.state
                .bodies
                .iter()
                .filter(|b| b.book == seat && b.node.awaits_footprint())
                .map(|b| b.id),
        );
        for id in ids {
            self.cancel_watch(id);
        }
    }

    fn arm_watch(&mut self, b: &Body, id: u32, at: Px, source: Footprint) {
        if !self.owner_present(b.book) || !self.on_grid(at.x, at.y) || b.stage >= MAX_TRIGGERS {
            self.untag(id);
            return;
        }
        let total = match source {
            Footprint::Pool | Footprint::Stroke(_) => {
                self.field_duration(b.node.duration.saturating_add(100))
            }
            _ => 0,
        };
        if self.state.watches.pending.len() >= MAX_WATCHES {
            let oldest = self.state.watches.pending.remove(0);
            self.untag(oldest.id);
        }
        self.state.watches.pending.push(Watch {
            id,
            owner: b.owner,
            book: b.book,
            slot: b.slot,
            journey: b.journey,
            stage: b.stage,
            ray: b.node.ray,
            source,
            at,
            dir: (b.dx, b.dy),
            on_expire: b.node.on_expire,
            radius: b.node.near_radius,
            born: self.state.tick,
            turn: self.state.turn.turn,
            total,
        });
    }

    pub(super) fn place_field(&mut self, b: &Body, x: i32, y: i32, by: u8) {
        let n = &b.node;
        if !n.has_field() || !self.on_grid(x, y) {
            return;
        }
        let at = self.anchor_phenomenon(n, x, y, by);
        if n.awaits_footprint() {
            // A Line's ephemeral body has no reserved ID. Allocate one for
            // the field itself, distinct from the visual flash and its carrier.
            let id = self.flash_id();
            self.ensure_gas().attach_field(id);
            self.arm_watch(b, id, at, Footprint::Field);
        }
    }

    pub(super) fn arm_wire(&mut self, b: &Body, index: usize, radius: u8) {
        if !b.node.when_near || b.node.has_field() {
            return;
        }
        let pts = &self.state.strokes[index].pts;
        if let Some(wire) = Wire::new(pts, radius) {
            let (x, y) = pts[pts.len() / 2];
            self.arm_watch(
                b,
                b.id,
                Px {
                    x: x.into(),
                    y: y.into(),
                },
                Footprint::Stroke(wire),
            );
        }
    }

    pub(super) fn track_liquid(&mut self, id: u32, p: Px) {
        let index = p.y as u32 * u32::from(self.state.w) + p.x as u32;
        let map = &mut self.state.watches.liquid;
        if map.len() == MAX_MARKS {
            // At saturation, keep alternating real cells of each spill in
            // row-major order. Even a one-drop pool keeps a witness. At most
            // 256 jets and 16 armed pools leave <= 2,184 marks, so another
            // pass cannot be necessary for the next 1,912 successful writes.
            let mut parity = BTreeMap::<u32, bool>::new();
            map.retain(|_, source| {
                let keep = parity.entry(*source).or_default();
                *keep = !*keep;
                *keep
            });
        }
        if map.len() < MAX_MARKS {
            map.insert(index, id);
        }
    }

    pub(super) fn arm_stream(&mut self, b: &Body) {
        let (x, y) = b.px();
        if b.node.watches_cloud() {
            self.arm_watch(b, b.id, Px { x, y }, Footprint::Cloud);
        } else if b.node.watches_pool() && self.state.watches.liquid.values().any(|&id| id == b.id)
        {
            self.arm_watch(b, b.id, Px { x, y }, Footprint::Pool);
        }
    }

    /// Evaluate against a single snapshot of the moving footprints. The
    /// closest qualifying pixel wins, then actor ID and pixel coordinates.
    fn poll_watch(&self, w: &mut Watch) -> WatchResult {
        if !self.owner_present(w.book) {
            return WatchResult::Discard;
        }
        if self.state.tick == w.born {
            return WatchResult::Keep;
        }
        let mut nearest = None;
        let owner_grace = self.state.tick.wrapping_sub(w.born) < OWNER_GRACE;
        let r = i64::from(w.detection_radius());
        let (at, present) = self.footprint_anchor(w, |at: Px| {
            if w.on_expire {
                return;
            }
            for actor in &self.state.artificers {
                if !actor.standing()
                    || (owner_grace && actor.id == w.owner)
                    || !self.owner_present(actor.seat)
                {
                    continue;
                }
                let c = actor.centre();
                let (dx, dy) = (c.x - at.x, c.y - at.y);
                let d2 = i64::from(dx).pow(2) + i64::from(dy).pow(2);
                if d2 <= r * r {
                    let candidate = (d2, actor.id, at.y, at.x, dx, dy);
                    if nearest.is_none_or(|best| candidate < best) {
                        nearest = Some(candidate);
                    }
                }
            }
        });
        w.at = at;
        let expired = !present || (!matches!(w.source, Footprint::Cloud) && w.clock(self).0 == 0);
        if expired {
            return if w.on_expire {
                WatchResult::Fire(w.at, (0, 0))
            } else {
                WatchResult::Discard
            };
        }
        match nearest {
            Some((_, _, y, x, dx, dy)) => WatchResult::Fire(Px { x, y }, (dx, dy)),
            None => WatchResult::Keep,
        }
    }

    pub(super) fn step_pending_triggers(&mut self, out: &mut Vec<SimEvent>) {
        if self.state.watches.pending.is_empty() {
            return;
        }
        let mut pending = core::mem::take(&mut self.state.watches.pending);
        let mut releases = Vec::new();
        pending.retain_mut(|watch| {
            match self.poll_watch(watch) {
                WatchResult::Keep => return true,
                WatchResult::Discard => {}
                WatchResult::Fire(at, dir) => {
                    let origin = Origin {
                        ray: watch.ray,
                        owner: watch.owner,
                        book: watch.book,
                        slot: watch.slot,
                        journey: watch.journey,
                        x: at.x,
                        y: at.y,
                        motion: (0, 0),
                    };
                    let dir = if dir == (0, 0) {
                        (i32::from(watch.dir.0), i32::from(watch.dir.1))
                    } else {
                        dir
                    };
                    releases.push((origin, watch.stage + 1, normalise(dir)));
                }
            }
            self.untag(watch.id);
            false
        });
        self.state.watches.pending = pending;
        for (origin, stage, dir) in releases {
            if self.emissions_left == 0 {
                break;
            }
            if let Some(child) = self.cast_group(origin.book, origin.slot, stage) {
                self.launch_group(origin, stage, &child, dir, TRIGGER_POWER, out);
            }
        }
    }
}

enum WatchResult {
    Keep,
    Discard,
    Fire(Px, (i32, i32)),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::{DeliveryKind, ModuleKind, ModuleProps, ModuleStats, TriggerKind};
    use crate::{Act, Level, MatId, MatchInit, MatchMode, ModuleRef, Stroke, TickInput};
    use std::sync::Arc;

    #[test]
    fn restore_checks_the_carrier_owner_wire_and_trigger_budget() {
        let mut t = Tables::phase1_stub();
        let template = t.modules[0].clone();
        t.modules.push(ModuleProps {
            id: "brush".into(),
            kind: ModuleKind::Delivery(DeliveryKind::Paint),
            materials: vec![MatId(9)],
            stats: ModuleStats {
                range: 120,
                cells: 180,
                width: 5,
                ..Default::default()
            },
            ..template.clone()
        });
        t.modules.push(ModuleProps {
            id: "when_near".into(),
            kind: ModuleKind::Trigger(TriggerKind::OnImpact),
            ..template
        });
        let t = Arc::new(t);
        let mut init = MatchInit::duel(18, &t);
        init.seats.truncate(1);
        init.config.mode = MatchMode::Sandbox;
        init.level = Level::flat(160, 120);
        init.level.spawns = vec![(20, 118)];
        init.seats[0].spellbook.spells[0].0 = vec![
            ModuleRef {
                module: 1,
                material: Some(MatId(9)),
            },
            ModuleRef {
                module: 2,
                material: None,
            },
            ModuleRef {
                module: 0,
                material: None,
            },
        ];
        let mut s = Sim::new(t.clone(), &init).unwrap();
        let stroke = Stroke::from_slice(&[(62, 86), (64, 88)]).unwrap();
        s.tick(
            TickInput {
                act: Some(Act::CastStroke { slot: 0, stroke }),
                ..Default::default()
            },
            &mut vec![],
        );
        assert_eq!(s.pending_triggers().count(), 1);
        Sim::restore(t.clone(), &s.snapshot()).unwrap();
        for case in 0..8 {
            let mut bad = s.clone();
            let watches = &mut bad.state.watches;
            let w = &mut watches.pending[0];
            match case {
                0 => w.owner = 15,
                1 => w.slot = 1,
                2 => w.stage = MAX_TRIGGERS,
                3 => w.total = u16::MAX,
                4 => w.radius = u16::MAX,
                5 => {
                    if let Footprint::Stroke(wire) = &mut w.source {
                        wire.steps[0] = 255
                    }
                }
                6 => {
                    watches.liquid.insert(u32::MAX, 0);
                }
                _ => {
                    let duplicate = w.clone();
                    watches.pending.resize(MAX_WATCHES + 1, duplicate);
                }
            }
            assert!(
                Sim::restore(t.clone(), &bad.snapshot()).is_err(),
                "case {case}"
            );
        }
    }
}
