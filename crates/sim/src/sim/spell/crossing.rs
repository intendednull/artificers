//! What a flying Ball does to the liquid it crosses: the same as a cell of its element would when it
//! touches that liquid. Every effect comes from the reaction table; a pair without an entry does nothing.
use super::*;
use crate::sim::GAS_H;
use crate::tables::{ReactionProduct, VaporForm};

/// Most cells of liquid one Ball acts on in a flight, split rays together. Cold freezes every cell of its
/// path; anything else acts on one in [`STRIDE`], so its path is four times as long.
pub(in crate::sim) const CROSS_MAX: u16 = 96;
/// Most of them in one tick.
const CROSS_TICK: usize = 16;
const STRIDE: i32 = 4;

impl Node {
    /// What touches the liquid: the Ball's element, or the fire of a plain Trail.
    pub(super) fn touch(&self) -> Option<MatId> {
        self.element.or(self.trail).filter(|_| self.ball)
    }
}

impl Sim {
    /// Whether the element of `b` acts on the cell `(x, y)`, just left behind, after `noted` others this tick.
    pub(super) fn crosses(&self, b: &Body, (x, y): (i32, i32), noted: usize) -> bool {
        let Some(touch) = b.node.touch() else {
            return false;
        };
        // Along the longer axis, so a path has no gaps wider than the stride.
        let along = if b.vx.abs() >= b.vy.abs() { x } else { y };
        b.cross_left > 0
            && b.armed
            && noted < CROSS_TICK
            && self
                .cell_mat(x, y)
                .is_some_and(|m| self.info(m).phase == Phase::Liquid)
            && (along % STRIDE == 0 || self.is_cold(touch))
            && self.clear_of_owner(b.owner, x, y, TRAIL_GRACE_PX)
    }

    /// Ice and Snow.
    fn is_cold(&self, m: MatId) -> bool {
        let form = self.tables.reactions.field.form(m);
        form.is_some_and(|f| f.cold) && self.info(m).phase != Phase::Gas
    }

    /// Lets the element of `b` touch the noted cells.
    pub(super) fn touch_liquid(&mut self, b: &Body, cells: &[(i32, i32)], key: u64) {
        let Some(touch) = b.node.touch().filter(|_| !cells.is_empty()) else {
            return;
        };
        let t = self.tables.clone();
        let by = self.seat_byte(b.owner);
        let frozen = self.is_cold(touch).then(|| self.frozen_forms());
        for &(x, y) in cells {
            // An earlier ray of this tick may have changed it.
            let Some(m) = self
                .cell_mat(x, y)
                .filter(|m| self.info(*m).phase == Phase::Liquid)
            else {
                continue;
            };
            let at = (x as u16, y as u16); // on the grid (cell_mat)
            let r = cell_rng(key ^ 3, at.0, at.1);
            if let Some(to) = &frozen {
                if let Some(solid) = to[usize::from(m.0) & 63] {
                    let c = self.new_cell(solid, r);
                    self.put(at.0, at.1, c);
                }
            } else if self.touch_cell(&t, at, touch, by, r) {
                // One explosion or discharge a tick is enough.
                break;
            }
        }
    }

    /// Where vapor from the liquid at `at` comes out: it rises to the open air above that liquid. Gas has
    /// no room among liquid, so the place is half a coarse gas cell up, where at least half of one is open.
    /// Under a lid it stays where it is, and is lost.
    pub(in crate::sim) fn vent(&self, at: (u16, u16)) -> (u16, u16) {
        let (x, mut y) = (i32::from(at.0), i32::from(at.1));
        let phase = |y| self.cell_mat(x, y).map(|m| self.info(m).phase);
        while phase(y) == Some(Phase::Liquid) {
            y -= 1;
        }
        let open = |y| {
            self.cell_mat(x, y)
                .is_some_and(|m| self.info(m).phase == Phase::Gas)
        };
        if !open(y) {
            return at;
        }
        let half = i32::from(self.state.h / GAS_H / 2) + 1;
        let up = (0..half).take_while(|d| open(y - d - 1)).count() as i32;
        (at.0, (y - up) as u16) // on the grid (cell_mat)
    }
}

/// The vapor that a reaction leaves in place of a cell, if any.
pub(in crate::sim) fn vapor(t: &Tables, p: ReactionProduct) -> Option<VaporForm> {
    match p {
        ReactionProduct::Vapor(element) => t.reactions.field.form(element),
        ReactionProduct::Pixel(m) => t.reactions.field.product(m),
    }
}
