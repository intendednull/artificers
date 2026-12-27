//! Prototype only. Gallows Bridges has five authored assemblies. They stay
//! in the grid throughout the fall, so rays, CA, render and bots see them.
//! No global connectivity pass or floating-point rigid-body solver.
use super::{Sim, status};
use crate::{ARTIFICER_H, ARTIFICER_W, DamageCause, DamageKind, MatId, Phase, SimEvent};
use serde::{Deserialize, Serialize};

const ROWS: usize = 19;
const MAX_SPEED: u16 = 3 * 256;

/// The prototype's map-local content. All bounds inclusive, x grows right,
/// y grows down. The moving part never includes its stationary attachment.
#[derive(Clone, Copy)]
struct Assembly {
    x: u16,
    y: u16,
    w: u16,
    h: u16,
    hook_x: u16,
    hook_y: u16,
}
const fn lamp(x: u16, y: u16, hook_y: u16) -> Assembly {
    Assembly {
        x: x - 4,
        y: y - 10,
        w: 9,
        h: 11,
        hook_x: if x > 256 { x } else { x - 1 },
        hook_y,
    }
}
const RIG: [Assembly; 5] = [
    Assembly {
        x: 240,
        y: 76,
        w: 34,
        h: 19,
        hook_x: 239,
        hook_y: 76,
    },
    lamp(92, 93, 75),
    lamp(419, 93, 75),
    lamp(80, 168, 146),
    lamp(431, 168, 146),
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Part {
    Held,
    Falling {
        top: u16,
        speed: u16,
        fraction: u8,
        rows: [u64; ROWS],
    },
    Spent,
}
pub(super) type Rig = Box<[Part; RIG.len()]>;

impl Assembly {
    fn attached(self, sim: &Sim) -> bool {
        let solid = |x, y| {
            let m = sim.state.cells[sim.idx(x, y)].mat;
            sim.tables.mat(m).is_some_and(|p| p.phase == Phase::Solid)
        };
        if self.hook_x < self.x {
            // Any surviving joint between the timber upright and the crossbar.
            (self.hook_y..=88).any(|y| solid(self.hook_x, y) && solid(self.x, y))
        } else {
            // The two one-pixel columns of a rope can share the load.
            (self.hook_y..self.y).all(|y| solid(self.hook_x, y) || solid(self.hook_x + 1, y))
        }
    }

    fn detach(self, sim: &Sim) -> Part {
        let mut rows = [0u64; ROWS];
        for j in 0..self.h {
            for i in 0..self.w {
                let cell = sim.state.cells[sim.idx(self.x + i, self.y + j)];
                // Carry the contents of the flasks too. No dust, flames,
                // replacement rock or bedrock becomes part of the assembly.
                if matches!(cell.mat, MatId(4 | 7 | 16 | 17)) {
                    rows[usize::from(j)] |= 1 << i;
                }
            }
        }
        Part::Falling {
            top: self.y,
            speed: 0,
            fraction: 0,
            rows,
        }
    }
}

pub(super) fn valid(rig: &Rig, w: u16, h: u16) -> bool {
    if w < 512 || h < 288 {
        return false;
    }
    RIG.iter().zip(rig.iter()).all(|(a, p)| match p {
        Part::Falling {
            top, speed, rows, ..
        } => {
            *speed <= MAX_SPEED
                && *top >= a.y
                && *top <= h - a.h
                && rows
                    .iter()
                    .enumerate()
                    .all(|(j, r)| *r >> a.w == 0 && (j < usize::from(a.h) || *r == 0))
        }
        _ => true,
    })
}

impl Sim {
    /// The demo opts in only on the authored gallows. Recognition by
    /// coordinates is a fixture shortcut, unsuitable for a public map format.
    pub(super) fn install_rig(&mut self) {
        if self.state.w < 512
            || self.state.h < 288
            || !self.tables.materials.get(4).is_some_and(|m| m.collapses)
        {
            return;
        }
        let mat = |x, y| self.state.cells[self.idx(x, y)].mat;
        if mat(238, 76) == MatId(4)
            && mat(273, 76) == MatId(4)
            && mat(250, 94) == MatId(7)
            && mat(261, 94) == MatId(7)
        {
            self.state.rig = Some(Box::new(std::array::from_fn(|_| Part::Held)));
        }
    }

    /// Number of held, moving and spent pieces for the headless comparison.
    pub fn rig_counts(&self) -> [u8; 3] {
        let mut n = [0; 3];
        if let Some(rig) = &self.state.rig {
            for part in rig.iter() {
                n[match part {
                    Part::Held => 0,
                    Part::Falling { .. } => 1,
                    Part::Spent => 2,
                }] += 1;
            }
        }
        n
    }

    // Movement is settlement, even when reactions are paused. The pass
    // runs outside the CA scan, after effects, in the same order in Live.
    pub(super) fn step_rig(&mut self, out: &mut Vec<SimEvent>) {
        let Some(mut rig) = self.state.rig.take() else {
            return;
        };
        for (a, p) in RIG.iter().zip(rig.iter_mut()) {
            if matches!(p, Part::Held) && !a.attached(self) {
                *p = a.detach(self);
            }
            let Part::Falling {
                top,
                speed,
                fraction,
                rows,
            } = p
            else {
                continue;
            };
            *speed = speed.saturating_add(16).min(MAX_SPEED);
            let travel = *speed + u16::from(*fraction);
            *fraction = travel as u8;
            for _ in 0..travel / 256 {
                // One-cell sweep: no tunnelling through a thin deck or a player.
                if !self.lower(*a, *top, *speed, rows, out) {
                    *p = Part::Spent;
                    break;
                }
                *top += 1;
            }
        }
        self.state.rig = Some(rig);
    }

    fn lower(
        &mut self,
        a: Assembly,
        top: u16,
        speed: u16,
        rows: &mut [u64; ROWS],
        out: &mut Vec<SimEvent>,
    ) -> bool {
        let mut blocked = top + a.h >= self.state.h;
        let mut mass = 0u16;
        let mut hit = [false; Sim::MAX_ARTIFICERS as usize];
        for j in (0..a.h).rev() {
            let y = top + j;
            let row = usize::from(j);
            for i in 0..a.w {
                let bit = 1u64 << i;
                if rows[row] & bit == 0 {
                    continue;
                }
                let x = a.x + i;
                let mat = self.state.cells[self.idx(x, y)].mat;
                if !matches!(mat, MatId(4 | 7 | 16 | 17)) {
                    rows[row] &= !bit;
                    continue;
                }
                mass += if mat == MatId(7) { 2 } else { 1 };
                if j + 1 < a.h && rows[row + 1] & bit != 0 {
                    continue;
                }
                if y + 1 < self.state.h {
                    let m = self.state.cells[self.idx(x, y + 1)].mat;
                    blocked |= self
                        .tables
                        .mat(m)
                        .is_some_and(|m| matches!(m.phase, Phase::Solid | Phase::Powder));
                }
                for (w, touch) in self.state.artificers.iter().zip(hit.iter_mut()) {
                    let (px, py) = w.px();
                    *touch |= w.standing()
                        && (px..px + i32::from(ARTIFICER_W)).contains(&i32::from(x))
                        && (py..py + i32::from(ARTIFICER_H)).contains(&i32::from(y + 1));
                }
            }
        }
        if mass == 0 {
            return false;
        }
        let land = blocked || hit.contains(&true);
        if land {
            let damage = (u32::from(mass) * u32::from(speed)).div_ceil(8 * 256) as u16;
            for (w, touch) in self.state.artificers.iter_mut().zip(hit) {
                if touch {
                    status::hurt(
                        &self.tables,
                        w,
                        damage,
                        DamageKind::Impact,
                        DamageCause::Slam,
                        None,
                        out,
                    );
                }
            }
        }
        for j in (0..a.h).rev() {
            let y = top + j;
            for i in 0..a.w {
                if rows[usize::from(j)] & (1 << i) == 0 {
                    continue;
                }
                let x = a.x + i;
                let here = self.state.cells[self.idx(x, y)];
                if land {
                    if let Some(m) = self.tables.mat(here.mat).and_then(|m| m.rubble) {
                        self.paint_cell(x, y, m);
                    }
                } else {
                    let below = self.state.cells[self.idx(x, y + 1)];
                    self.put(x, y + 1, here);
                    self.put(x, y, below);
                }
            }
        }
        !land
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MatchInit, Tables};
    use std::sync::Arc;
    #[test]
    fn moving_bits_are_hashed_and_out_of_bounds_motion_is_refused() {
        let t = Arc::new(Tables::phase1_stub());
        let init = MatchInit::duel(4, &t);
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let empty = sim.snapshot().len();
        let base = sim.state_hash();
        let mut rig: Rig = Box::new(std::array::from_fn(|_| Part::Held));
        let mut rows = [0; ROWS];
        rows[1] = 15;
        let piece = |top, speed, rows| Part::Falling {
            top,
            speed,
            fraction: 128,
            rows,
        };
        rig[0] = piece(80, 40, rows);
        sim.state.rig = Some(rig.clone());
        assert_ne!(base, sim.state_hash());
        let bytes = sim.snapshot();
        let mut copy = Sim::restore(t.clone(), &bytes).unwrap();
        assert_eq!(copy.state_hash(), sim.state_hash());
        assert!(bytes.len() <= empty + 105);
        for bad in [
            piece(75, 40, rows),
            piece(288, 40, rows),
            piece(80, MAX_SPEED + 1, rows),
            piece(80, 40, [u64::MAX; ROWS]),
        ] {
            rig[0] = bad;
            sim.state.rig = Some(rig.clone());
            assert!(Sim::restore(t.clone(), &sim.snapshot()).is_err());
        }
    }
}
