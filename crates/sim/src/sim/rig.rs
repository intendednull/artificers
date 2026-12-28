//! Small authored pieces. A moving bit marks a cell in the real grid.
//! There is no second inventory to pour back into the level on landing.
use super::{Sim, status};
use crate::pieces::{MAX_PIECES, MAX_SIDE, MAX_SUPPORT_CELLS, Mask, Piece, Support};
use crate::{
    ARTIFICER_H, ARTIFICER_W, BlobHash, DamageCause, DamageKind, InitError, Level, MatId, Phase,
    Px, SimEvent, Tables,
};
use serde::{Deserialize, Serialize};

const ACCEL: u16 = 16;
const TERMINAL: u16 = 3 * 256;
const SHORT_DROP: u16 = 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Rig {
    level: BlobHash,
    parts: Vec<Part>,
    /// The solids left hanging after a partial release, in original mask
    /// indices. They can crumble but never deal a second crush.
    stubs: Vec<Vec<u16>>,
    /// The support cells left after the release, numbered through all strips of a piece.
    ropes: Vec<Vec<u16>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Part {
    /// Index of a surviving support, for the cue when the last one goes.
    Held(u8),
    Falling(Fall),
    Spent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fall {
    drop: u16,
    speed: u16,
    fraction: u8,
    rows: Vec<u128>,
}

impl Fall {
    /// The way fallen follows from the speed alone, until the speed no longer grows.
    fn moves_like_a_fall(&self) -> bool {
        let ticks = u32::from(self.speed / ACCEL);
        let way = u32::from(ACCEL) * ticks * (ticks + 1) / 2;
        let since = u32::from(self.drop) * 256 + u32::from(self.fraction);
        self.speed > 0
            && self.speed.is_multiple_of(ACCEL)
            && match self.speed.cmp(&TERMINAL) {
                std::cmp::Ordering::Less => since == way,
                std::cmp::Ordering::Equal => {
                    since >= way && (since - way).is_multiple_of(u32::from(TERMINAL))
                }
                std::cmp::Ordering::Greater => false,
            }
    }
}

impl Rig {
    pub(super) fn valid(&self, t: &Tables, size: (u16, u16)) -> bool {
        let Some(set) = t.piece_sets.iter().find(|s| s.level == self.level) else {
            return false;
        };
        if self.stubs.len() != self.parts.len()
            || self.ropes.len() != self.parts.len()
            || set.size != size
            || self.parts.len() != set.pieces.len()
            || self.parts.len() > MAX_PIECES
        {
            return false;
        }
        self.parts
            .iter()
            .zip(&set.pieces)
            .zip(self.stubs.iter().zip(&self.ropes))
            .all(|((part, p), (stub, rope))| {
                let strips = || p.supports.iter().flat_map(|a| &a.strip.cells);
                if !stub.windows(2).all(|w| w[0] < w[1])
                    || !rope.windows(2).all(|w| w[0] < w[1])
                    || !rope
                        .iter()
                        .all(|&i| strips().nth(usize::from(i)).is_some_and(|&c| solid(t, c)))
                    || !stub.iter().all(|&i| {
                        p.body
                            .cells
                            .get(usize::from(i))
                            .is_some_and(|&c| solid(t, c))
                    })
                {
                    return false;
                }
                if let Part::Held(i) = part {
                    return stub.is_empty()
                        && rope.is_empty()
                        && usize::from(*i) < p.supports.len();
                }
                let Part::Falling(f) = part else { return true };
                let m = &p.body;
                let w = usize::from(m.w);
                let shape = f.rows.len() == usize::from(m.h)
                    && f.drop < size.1 - m.y
                    && f.rows.iter().enumerate().all(|(j, &row)| {
                        let allowed = m.cells[j * w..][..w]
                            .iter()
                            .enumerate()
                            .fold(0_u128, |bits, (i, &mat)| {
                                bits | (u128::from(mat != MatId::AIR) << i)
                            });
                        row & !allowed == 0 && (row == 0 || j < usize::from(size.1 - m.y - f.drop))
                    });
                let moving = |i: usize| f.rows[i / w] >> (i % w) & 1 != 0;
                // One connected frame falls, and nothing of it still hangs. Contents can have
                // been displaced since the last check, so nothing is asked of them.
                f.moves_like_a_fall()
                    && shape
                    && !stub.iter().any(|&i| moving(usize::from(i)))
                    && matches!(
                        Sim::loose_groups(p, vec![false; m.cells.len()], moving).as_slice(),
                        [frame] if frame.len() >= 8
                    )
            })
    }
}

fn solid(t: &Tables, mat: MatId) -> bool {
    mat != MatId::AIR && t.mat(mat).is_some_and(|v| v.phase == Phase::Solid)
}

/// Returns true for a surviving member of the original mask. Empty cells
/// and liquid cargo can never reconnect the two ends of a cut beam.
fn intact(sim: &Sim, air: &Air, mask: &Mask, i: usize) -> bool {
    let (x, y) = mask.position(i);
    let mat = mask.cells[i];
    mat != MatId::AIR && sim.state.cells[sim.idx(x, y)].mat == mat && !air.owns(x, y)
}

/// The cells of the pieces in flight. One that passes through a gap in another piece is not part
/// of that piece, whatever it is made of.
struct Air(Vec<(u16, u16, Vec<u128>)>);

impl Air {
    fn owns(&self, x: u16, y: u16) -> bool {
        self.0.iter().any(|(left, top, rows)| {
            let (Some(i), Some(j)) = (x.checked_sub(*left), y.checked_sub(*top)) else {
                return false;
            };
            i < MAX_SIDE && rows.get(usize::from(j)).is_some_and(|r| r >> i & 1 != 0)
        })
    }
}

// Each index reaches the stack at most once. All lengths are checked
// while the shipped map and its sidecar are compiled together.
fn connected(
    m: &Mask,
    seen: &mut [bool],
    starts: impl IntoIterator<Item = usize>,
    mut allowed: impl FnMut(usize) -> bool,
) {
    let mut stack = Vec::new();
    for i in starts {
        if !seen[i] && allowed(i) {
            seen[i] = true;
            stack.push(i);
        }
    }
    while let Some(i) = stack.pop() {
        for (x, y) in m.neighbours(i) {
            if let Some(j) = m.at(x, y)
                && !seen[j]
                && allowed(j)
            {
                seen[j] = true;
                stack.push(j);
            }
        }
    }
}

fn members(p: &Piece) -> impl Iterator<Item = usize> + '_ {
    p.occupied.iter().copied().map(usize::from)
}

impl Support {
    /// Visit every joint that still has an edge-connected path to this anchor. Returns whether
    /// there is one, and whether the strip is undamaged.
    fn roots(
        &self,
        sim: &Sim,
        air: &Air,
        body: &Mask,
        mut visit: impl FnMut(usize),
    ) -> (bool, bool) {
        let m = &self.strip;
        let whole = m
            .cells
            .iter()
            .enumerate()
            .all(|(i, &v)| v == MatId::AIR || intact(sim, air, m, i));
        let mut seen = [false; MAX_SUPPORT_CELLS];
        if !whole {
            let ends = (0..m.cells.len()).filter(|&i| m.on_edge(i, self.anchor));
            connected(m, &mut seen, ends, |i| intact(sim, air, m, i));
        }
        let mut holds = false;
        for &(i, j) in &self.joints {
            if (whole || seen[usize::from(i)]) && intact(sim, air, body, usize::from(j)) {
                visit(usize::from(j));
                holds = true;
            }
        }
        (holds, whole)
    }
}

impl Sim {
    fn held_frame(&self, air: &Air, p: &Piece, allowed: impl Fn(usize) -> bool) -> Vec<bool> {
        let mut roots = Vec::new();
        for a in &p.supports {
            a.roots(self, air, &p.body, |i| roots.push(i));
        }
        let mut fixed = vec![false; p.body.cells.len()];
        connected(&p.body, &mut fixed, roots, |i| {
            p.frame[i] && allowed(i) && intact(self, air, &p.body, i)
        });
        fixed
    }

    /// Adds the contents that touch the marked frame, directly or through each other. Liquid and
    /// enclosed decorations cannot bridge the gap between two severed halves.
    fn hold_contents(&self, p: &Piece, part: &mut [bool], there: impl Fn(usize) -> bool) {
        let m = &p.body;
        let beside = members(p)
            .filter(|&i| {
                !p.frame[i]
                    && m.neighbours(i)
                        .any(|(x, y)| m.at(x, y).is_some_and(|j| p.frame[j] && part[j]))
            })
            .collect::<Vec<_>>();
        connected(m, part, beside, |i| !p.frame[i] && there(i));
    }

    /// The connected parts of the frame that are there and not yet `seen`, in row order.
    fn loose_groups(
        p: &Piece,
        mut seen: Vec<bool>,
        there: impl Fn(usize) -> bool,
    ) -> Vec<Vec<usize>> {
        let mut groups = Vec::new();
        for i in members(p) {
            if seen[i] || !p.frame[i] || !there(i) {
                continue;
            }
            let mut group = Vec::new();
            connected(&p.body, &mut seen, [i], |j| {
                let ours = p.frame[j] && there(j);
                if ours {
                    group.push(j);
                }
                ours
            });
            groups.push(group);
        }
        groups
    }

    /// Turns a solid of a piece that has moved down by `drop` into its rubble.
    fn crumble(&mut self, m: &Mask, i: usize, drop: u16) {
        if let Some(rubble) = self.info(m.cells[i]).rubble {
            let (x, y) = m.position(i);
            self.paint_cell(x, y + drop, rubble);
        }
    }

    /// Crumbles what is left of the supports without a path to an anchor or to a held part of the
    /// body. Returns the cells that stay. With `ours`, only those cells still count.
    fn shed_strips(
        &mut self,
        air: &Air,
        p: &Piece,
        ours: Option<&[u16]>,
        held: impl Fn(usize) -> bool,
    ) -> Vec<u16> {
        let mut stay = Vec::new();
        let mut from = 0;
        for a in &p.supports {
            let m = &a.strip;
            let there = |i: usize| {
                ours.is_none_or(|o| o.binary_search(&(from + i as u16)).is_ok())
                    && intact(self, air, m, i)
            };
            let mut kept = vec![false; m.cells.len()];
            let starts = (0..m.cells.len())
                .filter(|&i| m.on_edge(i, a.anchor))
                .chain(
                    a.joints
                        .iter()
                        .filter(|j| held(usize::from(j.1)))
                        .map(|j| usize::from(j.0)),
                );
            connected(m, &mut kept, starts, there);
            let loose = (0..m.cells.len())
                .filter(|&i| !kept[i] && there(i))
                .collect::<Vec<_>>();
            for i in loose {
                self.crumble(m, i, 0);
            }
            stay.extend(
                (0..m.cells.len())
                    .filter(|&i| kept[i])
                    .map(|i| from + i as u16),
            );
            from += m.cells.len() as u16;
        }
        stay
    }

    fn check_stub(&mut self, air: &Air, p: &Piece, stub: &mut Vec<u16>, rope: &mut Vec<u16>) {
        if stub.is_empty() {
            *rope = self.shed_strips(air, p, Some(rope.as_slice()), |_| false);
            return;
        }
        let mut fixed = self.held_frame(air, p, |i| stub.binary_search(&(i as u16)).is_ok());
        self.hold_contents(p, &mut fixed, |i| intact(self, air, &p.body, i));
        stub.retain(|&j| {
            let i = usize::from(j);
            if !fixed[i] && intact(self, air, &p.body, i) {
                self.crumble(&p.body, i, 0);
            }
            fixed[i]
        });
        *rope = self.shed_strips(air, p, Some(rope.as_slice()), |j| fixed[j]);
    }

    /// Decides what a damaged piece does. What still hangs stays. Of the loose parts at most one
    /// falls, the largest, and only if it is a fair share of the frame. It takes along its own
    /// contents. Every other solid without a hold crumbles.
    fn release_piece(
        &mut self,
        air: &Air,
        p: &Piece,
        previous: u8,
        stub: &mut Vec<u16>,
        rope: &mut Vec<u16>,
        out: &mut Vec<SimEvent>,
    ) -> Part {
        let m = &p.body;
        let mut held = None;
        let mut undamaged = true;
        for (i, a) in p.supports.iter().enumerate() {
            let (holds, whole) = a.roots(self, air, m, |_| {});
            undamaged &= whole;
            if holds && held.is_none() {
                held = Some(i as u8);
            }
        }
        // The connected frame is known at load time. Contents matter only around decorations.
        let inlaid = members(p).any(|i| !p.frame[i] && solid(&self.tables, m.cells[i]));
        undamaged &= members(p).all(|i| !(p.frame[i] || inlaid) || intact(self, air, m, i));
        if let Some(support) = held
            && undamaged
        {
            return Part::Held(support);
        }
        let mut fixed = self.held_frame(air, p, |_| true);
        let minimum = p.frame.iter().filter(|&&v| v).count().div_ceil(4).max(8);
        let mut largest = Vec::new();
        for mut group in Self::loose_groups(p, fixed.clone(), |i| intact(self, air, m, i)) {
            // Equal fragments keep the first one in row order.
            if group.len() >= minimum && group.len() > largest.len() {
                std::mem::swap(&mut largest, &mut group);
            }
            for i in group {
                self.crumble(m, i, 0);
            }
        }
        self.hold_contents(p, &mut fixed, |i| intact(self, air, m, i));
        let mut moving = vec![false; m.cells.len()];
        for &i in &largest {
            moving[i] = true;
        }
        self.hold_contents(p, &mut moving, |i| !fixed[i] && intact(self, air, m, i));
        // A decoration whose casing or contents are gone comes loose too.
        for i in members(p) {
            if !p.frame[i]
                && !fixed[i]
                && !moving[i]
                && solid(&self.tables, m.cells[i])
                && intact(self, air, m, i)
            {
                self.crumble(m, i, 0);
            }
        }
        let anchored = self.shed_strips(air, p, None, |j| fixed[j]);
        let Some(&first) = largest.iter().min() else {
            if let Some(support) = held {
                return Part::Held(support);
            }
            *rope = anchored;
            return Part::Spent;
        };
        *rope = anchored;
        stub.extend(
            members(p)
                .filter(|&i| fixed[i] && solid(&self.tables, m.cells[i]))
                .map(|i| i as u16),
        );
        let mut rows = vec![0; usize::from(m.h)];
        for i in members(p).filter(|&i| moving[i]) {
            let (x, y) = m.position(i);
            rows[usize::from(y - m.y)] |= 1 << (x - m.x);
        }
        let ((x, y), mat) = if held.is_some() {
            (m.position(first), m.cells[first])
        } else {
            let a = &p.supports[usize::from(previous)];
            let i = usize::from(a.joints[0].0);
            (a.strip.position(i), a.strip.cells[i])
        };
        out.push(SimEvent::SupportLost {
            bell: p.bell,
            at: Px {
                x: x.into(),
                y: y.into(),
            },
            mat,
        });
        Part::Falling(Fall {
            drop: 0,
            speed: 0,
            fraction: 0,
            rows,
        })
    }

    /// Forgets the cells a falling piece has lost since the last tick. If that split it, only the
    /// largest part of the frame goes on falling, with its own contents. Returns false when too
    /// little is left.
    fn trim_fall(&mut self, p: &Piece, f: &mut Fall) -> bool {
        let m = &p.body;
        let bit = |i: usize| {
            let (x, y) = m.position(i);
            (usize::from(y - m.y), 1u128 << (x - m.x))
        };
        let mut lost = false;
        let mut there = vec![false; m.cells.len()];
        for i in members(p) {
            let (row, b) = bit(i);
            if f.rows[row] & b == 0 {
                continue;
            }
            let (x, y) = m.position(i);
            there[i] = self.state.cells[self.idx(x, y + f.drop)].mat == m.cells[i];
            if !there[i] {
                f.rows[row] &= !b;
                lost = true;
            }
        }
        if !lost {
            return true;
        }
        let mut part = vec![false; m.cells.len()];
        let mut largest = Vec::new();
        for group in Self::loose_groups(p, part.clone(), |i| there[i]) {
            if group.len() > largest.len() {
                largest = group;
            }
        }
        if largest.len() >= 8 {
            for i in largest {
                part[i] = true;
            }
            self.hold_contents(p, &mut part, |i| there[i]);
        }
        let mut goes_on = false;
        for i in members(p).filter(|&i| there[i]) {
            goes_on |= part[i];
            if !part[i] {
                let (row, b) = bit(i);
                f.rows[row] &= !b;
                if solid(&self.tables, m.cells[i]) {
                    self.crumble(m, i, f.drop);
                }
            }
        }
        goes_on
    }
}

impl Sim {
    pub(super) fn install_pieces(&mut self, level: &Level) -> Result<(), InitError> {
        if let Some(key) = level.piece_set {
            let set = self
                .tables
                .piece_sets
                .iter()
                .find(|s| s.level == key)
                .ok_or(InitError::BadPieces)?;
            if set.size != self.size() || set.pieces.len() > MAX_PIECES {
                return Err(InitError::BadPieces);
            }
            self.state.rig = Some(Rig {
                level: key,
                parts: vec![Part::Held(0); set.pieces.len()],
                stubs: vec![Vec::new(); set.pieces.len()],
                ropes: vec![Vec::new(); set.pieces.len()],
            });
        }
        Ok(())
    }

    /// The snapshot receiver checks this against its verified level blob.
    pub fn piece_set(&self) -> Option<BlobHash> {
        self.state.rig.as_ref().map(|r| r.level)
    }

    /// Held, in flight and spent pieces, for headless checks.
    pub fn piece_counts(&self) -> [u8; 3] {
        let mut counts = [0; 3];
        if let Some(rig) = &self.state.rig {
            for p in &rig.parts {
                counts[match p {
                    Part::Held(_) => 0,
                    Part::Falling(_) => 1,
                    Part::Spent => 2,
                }] += 1;
            }
        }
        counts
    }

    /// Horizontal span and leading row of each falling structure, for footwork.
    pub fn falling_pieces(&self) -> impl Iterator<Item = (u16, u16, u16)> + '_ {
        self.state
            .rig
            .iter()
            .flat_map(|rig| {
                self.tables
                    .piece_sets
                    .iter()
                    .filter(move |s| s.level == rig.level)
                    .flat_map(move |s| s.pieces.iter().zip(&rig.parts))
            })
            .filter_map(|(piece, part)| {
                let Part::Falling(f) = part else { return None };
                let m = &piece.body;
                let bits = f.rows.iter().fold(0u128, |mask, row| mask | row);
                let bottom = f.rows.iter().rposition(|&row| row != 0)? as u16;
                Some((
                    m.x + bits.trailing_zeros() as u16,
                    m.x + 127 - bits.leading_zeros() as u16,
                    m.y + f.drop + bottom,
                ))
            })
    }

    // Settlement runs after effects even while someone aims. Each substep
    // sweeps one pixel. Pieces lower down move first, then declaration order.
    pub(super) fn step_pieces(&mut self, out: &mut Vec<SimEvent>) {
        let Some(mut rig) = self.state.rig.take() else {
            return;
        };
        let tables = self.tables.clone();
        let Some(set) = tables.piece_sets.iter().find(|s| s.level == rig.level) else {
            return;
        };
        let air = Air(set
            .pieces
            .iter()
            .zip(&rig.parts)
            .filter_map(|(p, part)| match part {
                Part::Falling(f) => Some((p.body.x, p.body.y + f.drop, f.rows.clone())),
                _ => None,
            })
            .collect());
        let mut order = [(std::cmp::Reverse(0u16), 0usize); MAX_PIECES];
        let mut count = 0;
        for (i, (p, part)) in set.pieces.iter().zip(&mut rig.parts).enumerate() {
            let m = &p.body;
            if let Part::Held(previous) = *part {
                *part = self.release_piece(
                    &air,
                    p,
                    previous,
                    &mut rig.stubs[i],
                    &mut rig.ropes[i],
                    out,
                );
            } else {
                if !rig.stubs[i].is_empty() || !rig.ropes[i].is_empty() {
                    self.check_stub(&air, p, &mut rig.stubs[i], &mut rig.ropes[i]);
                }
                if let Part::Falling(f) = part
                    && !self.trim_fall(p, f)
                {
                    *part = Part::Spent;
                }
            }
            if let Part::Falling(f) = part {
                let last = f.rows.iter().rposition(|&row| row != 0).unwrap_or(0) as u16;
                order[count] = (std::cmp::Reverse(m.y + f.drop + last), i);
                count += 1;
            }
        }
        order[..count].sort_unstable();
        for &(_, i) in &order[..count] {
            let Part::Falling(f) = &mut rig.parts[i] else {
                continue;
            };
            f.speed = f.speed.saturating_add(ACCEL).min(TERMINAL);
            let travel = f.speed + u16::from(f.fraction);
            f.fraction = travel as u8;
            for _ in 0..travel / 256 {
                if !self.lower_piece(&set.pieces[i], f, out) {
                    rig.parts[i] = Part::Spent;
                    break;
                }
                f.drop += 1;
            }
        }
        self.state.rig = Some(rig);
    }

    fn lower_piece(&mut self, p: &Piece, f: &mut Fall, out: &mut Vec<SimEvent>) -> bool {
        let m = &p.body;
        let floor = self.state.h - self.state.turn.tide;
        let mut blocked = false;
        let mut at_floor = false;
        let mut mass = 0u32;
        let mut frame = false;
        let mut hit = [false; super::turn::SANDBOX_MAX_ARTIFICERS];
        let mut riding = [false; super::turn::SANDBOX_MAX_ARTIFICERS];
        // A shot, the tide, combustion or a leak can remove cells. Never
        // restore a missing bit, even if the same material later flows in.
        for k in p.occupied.iter().rev().copied().map(usize::from) {
            let expected = m.cells[k];
            let (x, y) = m.position(k);
            let row = usize::from(y - m.y);
            let y = y + f.drop;
            let bit = 1u128 << (x - m.x);
            if f.rows[row] & bit == 0 {
                continue;
            }
            let mat = self.state.cells[self.idx(x, y)].mat;
            if mat != expected {
                f.rows[row] &= !bit;
                continue;
            }
            at_floor |= y + 1 >= floor;
            let props = self.info(mat);
            frame |= props.phase == Phase::Solid;
            mass += u32::from(props.piece_weight);
            // Someone can swim or stand in the contents, so only solids shut a side off.
            let own = |up: bool| {
                let (j, i) = if up {
                    (row.checked_sub(1)?, k.checked_sub(usize::from(m.w))?)
                } else {
                    (row + 1, k + usize::from(m.w))
                };
                (f.rows.get(j)? & bit != 0).then(|| self.info(m.cells[i]).phase)
            };
            let (above, below_own) = (own(true), own(false));
            if props.phase == Phase::Solid && above != Some(Phase::Solid) {
                for (a, rider) in self.state.artificers.iter().zip(&mut riding) {
                    let (px, py) = a.px();
                    *rider |= a.standing()
                        && a.grounded
                        && a.vy == 0
                        && i32::from(y) == py + i32::from(ARTIFICER_H)
                        && (px..px + i32::from(ARTIFICER_W)).contains(&i32::from(x));
                }
            }
            if below_own.is_none() && y + 1 < self.state.h {
                let below = self.state.cells[self.idx(x, y + 1)].mat;
                // Loose ash, flying embers and shards pass through like any
                // other loose grains. A settled pile can take the weight.
                blocked |= match self.info(below).phase {
                    Phase::Solid => true,
                    Phase::Powder => {
                        // A shard lodged inside this shape rests on the piece
                        // itself. It cannot be the ground for that piece.
                        !f.rows[row + 1..].iter().any(|bits| bits & bit != 0)
                            && self.artificer_blocks(i32::from(x), i32::from(y + 1))
                    }
                    _ => false,
                };
            }
            if props.phase == Phase::Solid && below_own != Some(Phase::Solid) {
                for (a, touch) in self.state.artificers.iter().zip(&mut hit) {
                    *touch |= a.standing() && a.contains(i32::from(x), i32::from(y + 1));
                }
            }
        }
        if !frame {
            return false;
        }
        let crush = hit.contains(&true);
        if crush {
            // 6144 cells at two units each and 3 px/tick give at most 4608.
            let damage = (mass * u32::from(f.speed)).div_ceil(8 * 256) as u16;
            for (a, touch) in self.state.artificers.iter_mut().zip(hit) {
                if touch {
                    status::hurt(
                        &self.tables,
                        a,
                        damage,
                        DamageKind::Impact,
                        DamageCause::Crush,
                        None,
                        out,
                    );
                }
            }
        }
        let land = blocked || crush || at_floor;
        let break_up = crush || p.fragile || f.drop > SHORT_DROP || at_floor;
        for k in p.occupied.iter().rev().copied().map(usize::from) {
            let mat = m.cells[k];
            let (x, y) = m.position(k);
            if f.rows[usize::from(y - m.y)] & (1u128 << (x - m.x)) == 0 {
                continue;
            }
            let y = y + f.drop;
            if !land {
                // Use the CA's swap so liquid sensors travel with their cells.
                self.swap(x, y, x, y + 1);
            } else if break_up && let Some(rubble) = self.tables.mat(mat).and_then(|v| v.rubble) {
                self.paint_cell(x, y, rubble);
            }
        }
        if land {
            return false;
        }
        for (i, rider) in riding.into_iter().enumerate() {
            if !rider {
                continue;
            }
            let (px, py) = self.state.artificers[i].px();
            if self.support_mat(px, py).is_none() && self.free(px, py + 1) {
                let a = &mut self.state.artificers[i];
                a.y += 256;
                a.fall_top = py + 1;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ArtificerId, MatchInit, MatchMode, TickInput,
        pieces::{Edge, Set},
    };
    use std::sync::Arc;
    const WOOD: MatId = MatId(4);
    const KEY: BlobHash = BlobHash(1);

    const WATER: MatId = MatId(9);

    // A piece at (240, 64) clear of other terrain, on one-cell strings above the given columns.
    // `w` is its wooden frame, `~` water inside it, `i` a decoration of ice.
    fn scene(rows: &[&str], strings: &[u16]) -> Sim {
        let mut t = Tables::phase1_stub();
        t.materials[4].rubble = Some(MatId(8));
        t.materials[6].rubble = Some(MatId(8));
        let mut init = MatchInit::duel(4, &t);
        init.config.mode = MatchMode::Live;
        let w = rows[0].len();
        let cells: Vec<_> = rows
            .iter()
            .flat_map(|r| r.bytes())
            .map(|c| match c {
                b'w' => WOOD,
                b'~' => WATER,
                b'i' => MatId(6),
                _ => MatId::AIR,
            })
            .collect();
        for (i, &c) in cells.iter().enumerate() {
            init.level.cells[(64 + i / w) * 512 + 240 + i % w] = c;
        }
        let supports = strings
            .iter()
            .map(|&x| {
                init.level.cells[63 * 512 + 240 + usize::from(x)] = WOOD;
                Support {
                    strip: Mask {
                        x: 240 + x,
                        y: 63,
                        w: 1,
                        h: 1,
                        cells: vec![WOOD],
                    },
                    anchor: Edge::Top,
                    joints: vec![(0, x)],
                }
            })
            .collect();
        t.piece_sets.push(Set {
            level: KEY,
            size: (512, 288),
            pieces: vec![Piece {
                occupied: (0..cells.len() as u16)
                    .filter(|&i| cells[usize::from(i)] != MatId::AIR)
                    .collect(),
                frame: cells.iter().map(|&c| c == WOOD).collect(),
                bell: false,
                body: Mask {
                    x: 240,
                    y: 64,
                    w: w as u16,
                    h: rows.len() as u16,
                    cells,
                },
                fragile: false,
                supports,
            }],
        });
        init.level.piece_set = Some(KEY);
        Sim::new(Arc::new(t), &init).unwrap()
    }

    // An eight-cell plank whose string has just been cut.
    fn stage() -> Sim {
        let mut s = scene(&["wwwwwwww"], &[3]);
        s.paint_cell(243, 63, MatId::AIR);
        s
    }

    fn put_player(s: &mut Sim, x: i32, y: i32, grounded: bool) {
        let a = &mut s.state.artificers[0];
        (a.x, a.y, a.vx, a.vy, a.grounded) = (x * 256, y * 256, 0, 0, grounded);
    }

    fn crushed(events: &[SimEvent]) -> bool {
        let by_piece = |e: &SimEvent| {
            matches!(
                e,
                SimEvent::Damage {
                    cause: DamageCause::Crush,
                    ..
                }
            )
        };
        events.iter().any(by_piece)
    }

    #[test]
    fn a_roof_over_its_own_water_crushes_who_swims_in_it() {
        let water = "~~~~~~~~~~~~~~~~";
        let mut s = scene(&["wwwwwwwwwwwwwwww", water, water, water], &[3]);
        put_player(&mut s, 244, 65, false);
        s.paint_cell(243, 63, MatId::AIR);
        let mut events = Vec::new();
        for _ in 0..20 {
            s.step_pieces(&mut events);
        }
        assert!(crushed(&events));
        assert!(s.state.artificers[0].hp < 120);
        assert_eq!(s.piece_counts(), [0, 0, 1]);
    }

    #[test]
    fn a_full_tub_carries_who_stands_on_its_floor() {
        let mut rows = vec!["w~~~~~~~~~~~~~~w"; 16];
        rows.push("wwwwwwwwwwwwwwww");
        let mut s = scene(&rows, &[0]);
        let feet = 64 + 16 - i32::from(ARTIFICER_H);
        put_player(&mut s, 244, feet, true);
        s.paint_cell(240, 63, MatId::AIR);
        let mut events = Vec::new();
        for _ in 0..20 {
            s.step_pieces(&mut events);
        }
        let (_, _, floor) = s.falling_pieces().next().unwrap();
        assert!(floor > 85, "{floor}");
        let y = s.state.artificers[0].px().1;
        assert_eq!(y + i32::from(ARTIFICER_H), i32::from(floor));
        assert!(!crushed(&events));
    }

    #[test]
    fn the_water_of_a_crumbled_part_does_not_join_the_fall() {
        let mut s = scene(&["wwwwwwwwwwwwwwww", "...~~..........."], &[1]);
        for x in [242, 245, 246] {
            s.paint_cell(x, 64, MatId::AIR);
        }
        s.step_pieces(&mut Vec::new());
        let Part::Falling(f) = &s.state.rig.as_ref().unwrap().parts[0] else {
            panic!("the right part should fall")
        };
        assert_eq!(f.rows, [0b1111_1111_1000_0000, 0]);
        assert_eq!(s.falling_pieces().next(), Some((247, 255, 64)));
        assert_eq!(s.cells()[64 * 512 + 240].mat, WOOD, "held");
        assert_ne!(s.cells()[64 * 512 + 243].mat, WOOD, "crumbled");
    }

    // What passes through a gap in a damaged piece is not its own, whatever it is made of.
    #[test]
    fn a_piece_does_not_take_a_passing_one_for_its_own() {
        // Once with the lower piece held throughout, once with its string cut while the upper one
        // passes: then it must let go on that very tick.
        for cut_at in [None, Some(62), Some(64)] {
            let mut s = scene(&["wwwwwwwwwwwwwwww"], &[1]);
            let mut t = (*s.tables).clone();
            let mut upper = t.piece_sets[0].pieces[0].clone();
            upper.body.y = 50;
            upper.supports[0].strip.y = 49;
            t.piece_sets[0].pieces.push(upper);
            s.tables = Arc::new(t);
            let rig = s.state.rig.as_mut().unwrap();
            rig.parts.push(Part::Held(0));
            rig.stubs.push(Vec::new());
            rig.ropes.push(Vec::new());
            // Only the left end of the lower piece is left, so the upper one falls through its
            // place, beside that end.
            for x in 240..256 {
                s.paint_cell(x, 64, if x < 243 { WOOD } else { MatId::AIR });
                s.paint_cell(x, 50, if x < 244 { MatId::AIR } else { WOOD });
            }
            let wood = |s: &Sim, y: u16, x: std::ops::Range<usize>| {
                let row = &s.cells()[usize::from(y) * 512..][..512];
                row[x].iter().filter(|c| c.mat == WOOD).count()
            };
            let mut cut = false;
            for _ in 0..40 {
                s.step_pieces(&mut Vec::new());
                let (_, _, y) = s.falling_pieces().next().unwrap();
                assert_eq!(wood(&s, y, 244..256), 12);
                assert_eq!(wood(&s, 64, 240..243), if cut { 0 } else { 3 });
                if !cut && cut_at.is_some_and(|at| y >= at) {
                    s.paint_cell(241, 63, MatId::AIR);
                    cut = true;
                }
            }
            let held = u8::from(cut_at.is_none());
            assert_eq!(s.piece_counts(), [held, 1, 1 - held]);
        }
    }

    #[test]
    fn a_loose_ember_cannot_stop_the_fall_or_duplicate_the_plank() {
        let mut s = stage();
        s.paint_cell(244, 65, MatId(8));
        for _ in 0..10 {
            s.step_pieces(&mut vec![]);
        }
        assert_eq!(s.piece_counts(), [0, 1, 0]);
        assert_eq!(s.cells().iter().filter(|c| c.mat == WOOD).count(), 8);
        assert_eq!(s.cells().iter().filter(|c| c.mat == MatId(8)).count(), 1);
    }

    #[test]
    fn the_tide_breaks_a_piece_even_on_a_short_drop() {
        let mut s = stage();
        s.state.turn.tide = 288 - 68;
        for _ in 0..20 {
            s.step_pieces(&mut vec![]);
        }
        assert_eq!(s.piece_counts(), [0, 0, 1]);
        assert!(
            s.cells()[67 * 512 + 240..67 * 512 + 248]
                .iter()
                .all(|c| c.mat == MatId(8))
        );
        assert_eq!(s.cells()[68 * 512 + 243].mat, MatId::AIR);
    }

    #[test]
    fn a_short_landing_blocks_a_previously_clear_respawn() {
        let mut s = stage();
        // Stage a platform nine pixels above its landing.
        // First sample the pick with only the supporting rock in place.
        let mut empty = s.clone();
        for x in 240..248 {
            empty.paint_cell(x, 64, MatId::AIR);
        }
        for sim in [&mut empty, &mut s] {
            sim.paint_cell(243, 74, MatId(2));
        }
        assert!(empty.respawn_ok(ArtificerId(0), 244, 71));
        for _ in 0..30 {
            s.step_pieces(&mut vec![]);
        }
        assert_eq!(s.piece_counts(), [0, 0, 1]);
        assert_eq!(s.cells()[73 * 512 + 243].mat, WOOD);
        assert!(!s.respawn_ok(ArtificerId(0), 244, 71));
        let (x, y) = s.respawn_snap(ArtificerId(0), 244, 71).unwrap();
        assert!(s.respawn_ok(ArtificerId(0), x, y));
    }

    #[test]
    fn falling_state_is_hashed_and_wrong_shapes_or_motion_are_refused() {
        let mut s = stage();
        s.tick(TickInput::default(), &mut vec![]);
        let mut copy = Sim::restore(s.tables.clone(), &s.snapshot()).unwrap();
        assert_eq!(copy.state_hash(), s.state_hash());
        copy.state.rig.as_mut().unwrap().parts[0] = Part::Spent;
        assert_ne!(copy.state_hash(), s.state_hash());
        let invalid: [fn(&mut Fall); 4] = [
            |f| f.drop = u16::MAX,
            |f| f.speed = TERMINAL + 1,
            |f| f.rows[0] |= 1 << 10,
            |f| f.rows.clear(),
        ];
        for mutate in invalid {
            let mut other = s.clone();
            let Part::Falling(f) = &mut other.state.rig.as_mut().unwrap().parts[0] else {
                panic!()
            };
            mutate(f);
            assert!(Sim::restore(s.tables.clone(), &other.snapshot()).is_err());
        }
    }

    #[test]
    fn a_snapshot_holds_only_falls_that_can_happen() {
        // The right part of a plank falls, the left one hangs on.
        let mut s = scene(&["wwwwwwwwwwwwwwwwwwwwwwww"], &[1]);
        s.paint_cell(244, 64, MatId::AIR);
        let restores = |s: &Sim| Sim::restore(s.tables.clone(), &s.snapshot()).is_ok();
        assert!(restores(&s));
        let mut early = None;
        let mut fastest = 0;
        while s.piece_counts()[2] == 0 {
            s.step_pieces(&mut Vec::new());
            assert!(restores(&s));
            let Part::Falling(f) = &s.state.rig.as_ref().unwrap().parts[0] else {
                break;
            };
            fastest = f.speed;
            if f.drop == 3 {
                early = Some(s.clone());
            }
        }
        assert_eq!(
            fastest, TERMINAL,
            "the fall should be long enough to see the last speed"
        );
        let s = early.unwrap();
        assert_eq!(s.state.rig.as_ref().unwrap().stubs[0], [0, 1, 2, 3]);
        assert_eq!(s.state.rig.as_ref().unwrap().ropes[0], [0]);
        fn fall(rig: &mut Rig) -> &mut Fall {
            let Part::Falling(f) = &mut rig.parts[0] else {
                panic!()
            };
            f
        }
        let invalid: [fn(&mut Rig); 13] = [
            |r| fall(r).fraction ^= 1,
            |r| (fall(r).drop, fall(r).speed) = (120, 16),
            |r| fall(r).drop += 1,
            |r| (fall(r).drop, fall(r).speed, fall(r).fraction) = (74, TERMINAL, 128),
            |r| fall(r).speed = 0,
            |r| fall(r).rows[0] = 1 << 9,
            |r| fall(r).rows[0] = 0b1111_1110_0000,
            |r| fall(r).rows[0] = 0b1111_1111_0111_1111_1000_0000,
            |r| fall(r).rows[0] |= 1 << 2,
            |r| r.stubs[0] = vec![5],
            |r| r.ropes[0] = vec![0, 0],
            |r| r.ropes[0] = vec![1],
            |r| r.parts[0] = Part::Held(0),
        ];
        for (i, mutate) in invalid.iter().enumerate() {
            let mut other = s.clone();
            mutate(other.state.rig.as_mut().unwrap());
            assert!(!restores(&other), "case {i}");
        }
    }

    #[test]
    fn two_crushes_share_the_pre_tick_crowns_and_the_credit_window() {
        use crate::{LiveRules, SeatId, TeamId};
        let fixture = scene(&["wwwwwwwwwwwwwwwwwwwwwwwwwwwwwwww"], &[3]);
        let mut init = MatchInit::duel(4, &fixture.tables);
        init.config.mode = MatchMode::Live;
        init.level.piece_set = Some(KEY);
        init.level.cells = fixture.cells().iter().map(|c| c.mat).collect();
        for i in 2..4 {
            let mut extra = init.seats[0].clone();
            extra.team = TeamId(i);
            init.seats.push(extra);
            init.level.spawns.push((80 + u16::from(i) * 64, 180));
        }
        for (rules, age, before, after, steals) in [
            (LiveRules::Leader, 300, [3, 3, 1, 1], [2, 2, 3, 1], 2),
            (LiveRules::Leader, 301, [3, 3, 1, 1], [2, 2, 1, 1], 0),
            (LiveRules::Leader, 30, [3, 3, 1, 3], [2, 2, 1, 3], 0),
            (LiveRules::Standard, 30, [4, 4, 1, 1], [3, 3, 1, 1], 0),
        ] {
            init.config.live_rules = rules;
            let mut s = Sim::new(fixture.tables.clone(), &init).unwrap();
            let ids = [0, 1, 2, 3].map(ArtificerId);
            let lives = |s: &Sim| ids.map(|id| s.live_life(id).unwrap().lives);
            assert_eq!(lives(&s), [rules.lives(); 4]);
            for (a, n) in s.state.live.as_mut().unwrap().actors.iter_mut().zip(before) {
                a.lives = n;
            }
            for x in 236..276 {
                s.paint_cell(x, 65 + ARTIFICER_H, MatId(1));
            }
            for (i, x) in [242, 258].into_iter().enumerate() {
                let a = &mut s.state.artificers[i];
                a.x = x * 256;
                a.y = 65 * 256;
                a.grounded = true;
                a.fall_top = 65;
                a.hp = 1;
                let at = a.centre();
                s.note_live_rivals(&[SimEvent::Damage {
                    artificer: ids[i],
                    amount: 1,
                    kind: DamageKind::Impact,
                    at,
                    cause: DamageCause::Hit,
                    by: Some(SeatId(2)),
                    ticked: false,
                }]);
            }
            let inputs = [TickInput::default(); 4];
            for t in 0..age {
                if t == age - 5 {
                    s.paint_cell(243, 63, MatId::AIR);
                }
                s.tick_multi(&inputs, &mut vec![]);
            }
            assert_eq!(s.piece_counts(), [0, 1, 0]);
            assert_eq!(lives(&s), before);
            let mut resumed = Sim::restore(s.tables.clone(), &s.snapshot()).unwrap();
            let mut original = vec![];
            for world in [&mut s, &mut resumed] {
                let crowned = rules == LiveRules::Leader && before[3] < 3;
                assert_eq!(ids.map(|id| world.live_leads(id)), [crowned, crowned, false, false]);
                let mut events = vec![];
                world.tick_multi(&inputs, &mut events);
                let crushed = events.iter().filter(|e| matches!(e, SimEvent::Damage {
                    cause: DamageCause::Crush, by: None, ..
                })).count();
                assert_eq!(crushed, 2);
                assert_eq!(lives(world), after);
                let taken = events.iter().filter(|e| matches!(e, SimEvent::LifeTaken {
                    artificer: ArtificerId(2), ..
                })).count();
                assert_eq!(taken, steals);
                if original.is_empty() {
                    original = events;
                } else {
                    assert_eq!(original, events);
                }
            }
            assert_eq!(s.state_hash(), resumed.state_hash());
        }
    }
}
