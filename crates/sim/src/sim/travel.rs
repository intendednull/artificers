//! Caster movement for one accepted cast and one life. The first ray of
//! each stage can move the owner. A later cast or hover breaks the link
//! without removing the projectile or any of its delayed payloads.
use super::Sim;
use super::actors::{Artificer, clamp_speed};
use super::spell::{Body, Node, Origin, Step};
use crate::trig::Q14;
use crate::view::WarpLanding;
use crate::{ARTIFICER_H, ARTIFICER_W, CellFlags, FX_ONE, Px};
use serde::{Deserialize, Serialize};

const W: i32 = ARTIFICER_W as i32;
const H: i32 = ARTIFICER_H as i32;
pub(super) const GRAPPLE_TICKS: u8 = crate::enhancement::WORLD_SPAN.div_ceil(6) as u8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Journey {
    /// One plus the first body ID reserved by this cast. Zero disarms.
    pub ticket: u32,
    /// A bounce or another Pulse cannot claim an already used stage.
    pub next: u8,
    pub pull_pct: u16,
}

impl Artificer {
    pub(super) fn leave_journey(&mut self) {
        if self.travel.pull_pct != 0 {
            self.reel = 0;
        }
        self.travel = Journey::default();
    }
}

impl Sim {
    pub(super) fn begin_journey(&mut self, wi: usize, slot: u8) -> u32 {
        let seat = self.state.artificers[wi].seat;
        let enabled = self
            .state
            .books
            .get(usize::from(seat))
            .and_then(|b| b.slot(slot))
            .is_some_and(|(rail, _)| {
                rail.0.iter().any(|r| {
                    self.tables
                        .modules
                        .get(usize::from(r.module))
                        .is_some_and(|m| matches!(m.id.as_str(), "carry" | "warp"))
                }) && crate::uses_emitters(&self.tables, &rail.0)
            });
        let actor = &mut self.state.artificers[wi];
        actor.leave_journey();
        if enabled {
            actor.travel.ticket = self.state.next_body.saturating_add(1);
        }
        actor.travel.ticket
    }

    /// A stage may run repeatedly or fan out. Its non-leading rays still
    /// deliver every ordinary effect, including subsequent triggers.
    pub(super) fn claim_journey(
        &mut self,
        mut o: Origin,
        stage: u8,
        mut n: Node,
        k: u8,
    ) -> (Origin, Node) {
        if k != 0 {
            o.journey = 0;
        }
        if n.carry || n.warp {
            if let Some(i) = self.artificer_index(o.owner)
                && let w = &mut self.state.artificers[i]
                && o.journey != 0
                && w.travel.ticket == o.journey
                && w.seat == o.book
                && w.standing()
                && stage >= w.travel.next
            {
                w.travel.next = stage + 1;
                if w.travel.pull_pct > 0 {
                    w.reel = 0;
                    w.travel.pull_pct = 0;
                }
            } else {
                n.carry = false;
                n.warp = false;
            }
        }
        (o, n)
    }

    pub(super) fn journey_owner(&self, b: &Body) -> Option<usize> {
        if b.journey == 0 {
            return None;
        }
        let i = self.artificer_index(b.owner)?;
        let w = &self.state.artificers[i];
        (w.standing()
            && w.seat == b.book
            && w.travel.ticket == b.journey
            && w.travel.next == b.stage + 1)
            .then_some(i)
    }

    /// Swept movement and teleportation share the complete hitbox and
    /// never displace another player. Unlike regular falling, a carried
    /// step must stay inside the arena, including the feet.
    fn travel_clear(&self, wi: usize, at: Px) -> bool {
        let x = at.x - W / 2;
        let y = at.y - H / 2;
        if x < 0 || y < 0 || x + W > i32::from(self.state.w) || y + H > i32::from(self.state.h) {
            return false;
        }
        if self.state.artificers.iter().enumerate().any(|(i, w)| {
            let p = w.centre();
            i != wi && w.standing() && (p.x - at.x).abs() < W && (p.y - at.y).abs() < H
        }) {
            return false;
        }
        (y..y + H).all(|py| (x..x + W).all(|px| !self.blocks(px, py)))
    }

    fn move_centre(&mut self, wi: usize, at: Px) {
        let (px, py) = (at.x - W / 2, at.y - H / 2);
        let grounded = self.support_mat(px, py).is_some();
        let w = &mut self.state.artificers[wi];
        let dx = at.x - w.centre().x;
        if dx != 0 {
            w.facing_left = dx < 0;
        }
        w.x = px * FX_ONE;
        w.y = py * FX_ONE;
        w.vx = 0;
        w.vy = 0;
        w.fall_top = py;
        w.reel = 0;
        w.grounded = grounded;
        w.stuck = 0;
    }

    fn ride_to(&mut self, wi: usize, at: Px) -> bool {
        let start = self.state.artificers[wi].centre();
        let (dx, dy) = (at.x - start.x, at.y - start.y);
        let steps = dx.abs().max(dy.abs());
        let mut last = start;
        for k in 1..=steps {
            let p = Px {
                x: start.x + dx * k / steps,
                y: start.y + dy * k / steps,
            };
            if !self.travel_clear(wi, p) {
                self.move_centre(wi, last);
                return false;
            }
            last = p;
        }
        self.move_centre(wi, at);
        true
    }

    fn release_momentum(&mut self, wi: usize, b: &Body) {
        let w = &mut self.state.artificers[wi];
        let speed = 2 * FX_ONE * i32::from(b.node.force_pct) / 100;
        w.vx = clamp_speed(speed * i32::from(b.dx) / Q14);
        w.vy = clamp_speed(speed * i32::from(b.dy) / Q14);
    }

    pub(super) fn travel_ball(&mut self, b: &mut Body, step: Step) {
        let Some(wi) = self.journey_owner(b) else {
            return;
        };
        let at = match step {
            Step::Impact { free, .. } => free,
            _ => (b.x >> 8, b.y >> 8),
        };
        let arriving = step != Step::Flying || b.burrowing;
        if b.node.carry {
            if !self.ride_to(wi, Px { x: at.0, y: at.1 }) {
                b.node.carry = false;
            } else if arriving {
                self.release_momentum(wi, b);
                b.node.carry = false;
            }
        }
        if arriving {
            self.arrive_warp(b, at, step.blocks_warp());
        }
    }

    pub(super) fn dash_stroke(&mut self, b: &mut Body, ink: &[(u16, u16)], last: bool) {
        if !b.node.carry {
            return;
        }
        let Some(wi) = self.journey_owner(b) else {
            return;
        };
        for &(x, y) in ink {
            if !self.ride_to(
                wi,
                Px {
                    x: i32::from(x),
                    y: i32::from(y),
                },
            ) {
                b.node.carry = false;
                return;
            }
        }
        if last {
            self.release_momentum(wi, b);
        }
    }

    /// The lift and its on-screen marker use the same cloud samples.
    /// Include the nozzle gap and half a coarse cell.
    pub(super) fn touches_lift(&self, b: &Body, wi: usize) -> bool {
        let c = self.state.artificers[wi].centre();
        let range = 12 + i32::from(self.state.w.div_ceil(crate::GAS_W)) / 2;
        self.state.gas.as_ref().is_some_and(|g| {
            g.watched_cloud(b.id, self.state.w, self.state.h)
                .any(|(p, d)| {
                    d >= super::gas::CLOUD_EDGE
                        && (p.x - c.x).pow(2) + (p.y - c.y).pow(2) <= range * range
                })
        })
    }

    pub(super) fn travel_stream(&mut self, b: &Body) {
        if !b.node.carry {
            return;
        }
        let Some(wi) = self.journey_owner(b) else {
            return;
        };
        let gain = i32::from(b.node.force_pct);
        let (dx, dy) = if b.node.gas_emit.is_some() {
            if !self.touches_lift(b, wi) {
                return;
            }
            (0, -120 * gain / 100)
        } else {
            let accel = 92 * gain / 100;
            (
                -accel * i32::from(b.dx) / Q14,
                -accel * i32::from(b.dy) / Q14,
            )
        };
        let w = &mut self.state.artificers[wi];
        w.vx = clamp_speed(w.vx + dx);
        w.vy = clamp_speed(w.vy + dy);
        if dy < 0 {
            w.grounded = false;
        }
    }

    pub(super) fn travel_line(&mut self, o: &Origin, node: &Node, end: (i32, i32)) {
        if !node.carry && !node.warp {
            return;
        }
        let Some(wi) = self.artificer_index(o.owner) else {
            return;
        };
        let at = Px { x: end.0, y: end.1 };
        if node.warp && self.warp_to(wi, at, false) {
            return;
        }
        if node.carry && self.cell_mat(at.x, at.y).is_some() {
            let w = &mut self.state.artificers[wi];
            w.reel_x = at.x as i16;
            w.reel_y = at.y as i16;
            w.travel.pull_pct = node.force_pct;
            // Vine Grapple already sweeps the actor and releases at an
            // obstacle. One complete traverse at base speed is sufficient.
            w.reel = GRAPPLE_TICKS;
        }
    }

    /// Whether the caster could stand at `p` on ground that does it no harm.
    fn clean_footing(&self, wi: usize, p: Px) -> bool {
        let (x, y) = (p.x - W / 2, p.y - H / 2);
        if self.support_mat(x, y).is_none()
            || !self.travel_clear(wi, p)
            || self.inside_well_core(p.x, p.y)
        {
            return false;
        }
        (y..=y + H).all(|py| {
            (x..x + W).all(|px| {
                if py >= i32::from(self.state.h) {
                    return false;
                }
                let c = self.state.cells[self.idx(px as u16, py as u16)];
                !c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED)
                    && self
                        .tables
                        .mat(c.mat)
                        .is_none_or(|m| m.contact_damage.is_none())
            })
        })
    }

    /// The nearest centre to `at` that passes `fits`, within one body to the sides, one up and two
    /// down. Ties go to the highest, then to the leftmost.
    fn nearest_centre(&self, at: Px, fits: impl Fn(Px) -> bool) -> Option<Px> {
        let (mut best, mut found) = (i32::MAX, None);
        for dy in -H..=2 * H {
            if dy * dy > best {
                continue;
            }
            for dx in -W..=W {
                let d = dx * dx + dy * dy;
                if d >= best {
                    continue;
                }
                let p = Px {
                    x: at.x + dx,
                    y: at.y + dy,
                };
                if fits(p) {
                    best = d;
                    found = Some(p);
                }
            }
        }
        found
    }

    /// Where a Warp that ends at `at` puts the caster: on clean ground right beside it, or else
    /// where it ended, in the air, under a ceiling or in the lava, and then they fall. Only a rival,
    /// the edge of the map or a place too small for the body blocks it.
    fn warp_landing(&self, wi: usize, at: Px, blocked: bool) -> WarpLanding {
        let mut result = WarpLanding {
            target: at,
            centre: None,
        };
        if blocked
            // It left the map, or stopped at its open side.
            || at.x < W / 2
            || at.x > i32::from(self.state.w) - W / 2
            || at.y < 0
            || at.y >= i32::from(self.state.h)
            || self
                .state
                .artificers
                .iter()
                .enumerate()
                .any(|(i, w)| i != wi && w.standing() && w.contains(at.x, at.y))
        {
            return result;
        }
        result.centre = self
            .nearest_centre(at, |p| self.clean_footing(wi, p))
            .or_else(|| self.travel_clear(wi, at).then_some(at))
            .or_else(|| self.nearest_centre(at, |p| self.travel_clear(wi, p)));
        result
    }

    fn warp_to(&mut self, wi: usize, at: Px, blocked: bool) -> bool {
        let landing = self.warp_landing(wi, at, blocked);
        let from = self.state.artificers[wi].centre();
        if self.warps.len() >= 64 {
            self.warps.pop_front();
        }
        self.warps.push_back((self.state.tick, from, landing));
        let Some(p) = landing.centre else {
            return false;
        };
        self.move_centre(wi, p);
        true
    }

    pub(super) fn arrive_warp(&mut self, b: &mut Body, at: (i32, i32), blocked: bool) {
        if !b.node.warp {
            return;
        }
        if let Some(wi) = self.journey_owner(b) {
            self.warp_to(wi, Px { x: at.0, y: at.1 }, blocked);
        }
        b.node.warp = false;
    }

    /// A Line vanishes immediately. Its moving owner retains the hook.
    pub fn carry_links(&self) -> impl Iterator<Item = (Px, Px)> + '_ {
        self.state
            .artificers
            .iter()
            .filter(|w| w.standing() && w.reel > 0 && w.travel.pull_pct > 0)
            .map(|w| {
                (
                    w.centre(),
                    Px {
                        x: w.reel_x.into(),
                        y: w.reel_y.into(),
                    },
                )
            })
    }

    /// Renderer-only placement feedback. Discard it on restore and replay seek.
    pub fn recent_warps(&self) -> impl Iterator<Item = (Px, WarpLanding, u8)> + '_ {
        self.warps.iter().rev().map_while(|(tick, from, landing)| {
            let age = self.state.tick.wrapping_sub(*tick).saturating_sub(1);
            (age < 24).then_some((*from, *landing, age as u8))
        })
    }

    /// The same search as the actual arrival.
    pub(super) fn preview_landing(
        &self,
        id: crate::ArtificerId,
        target: Px,
        blocked: bool,
    ) -> Option<WarpLanding> {
        let wi = self.artificer_index(id.0)?;
        Some(self.warp_landing(wi, target, blocked))
    }
}
