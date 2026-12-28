//! Small authored pieces. A moving bit marks a cell in the real grid.
//! There is no second inventory to pour back into the level on landing.
use super::{Sim, status};
use crate::pieces::{MAX_PIECES, MAX_SUPPORT_CELLS, Mask, Piece, Support};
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

impl Rig {
    pub(super) fn valid(&self, t: &Tables, size: (u16, u16)) -> bool {
        let Some(set) = t.piece_sets.iter().find(|s| s.level == self.level) else {
            return false;
        };
        if self.stubs.len() != self.parts.len()
            || set.size != size
            || self.parts.len() != set.pieces.len()
            || self.parts.len() > MAX_PIECES
        {
            return false;
        }
        self.parts
            .iter()
            .zip(&set.pieces)
            .zip(&self.stubs)
            .all(|((part, p), stub)| {
                if !stub.windows(2).all(|w| w[0] < w[1])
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
                    return stub.is_empty() && usize::from(*i) < p.supports.len();
                }
                let Part::Falling(f) = part else { return true };
                let m = &p.body;
                f.speed <= TERMINAL
                    && f.speed > 0
                    && f.speed.is_multiple_of(ACCEL)
                    && f.drop < size.1 - m.y
                    && f.rows.iter().any(|&r| r != 0)
                    && f.rows.len() == usize::from(m.h)
                    && f.rows.iter().enumerate().all(|(j, &row)| {
                        let allowed = m.cells[j * usize::from(m.w)..][..usize::from(m.w)]
                            .iter()
                            .enumerate()
                            .fold(0_u128, |bits, (i, &mat)| {
                                bits | (u128::from(mat != MatId::AIR) << i)
                            });
                        row & !allowed == 0 && (row == 0 || j < usize::from(size.1 - m.y - f.drop))
                    })
            })
    }
}

fn solid(t: &Tables, mat: MatId) -> bool {
    mat != MatId::AIR && t.mat(mat).is_some_and(|v| v.phase == Phase::Solid)
}

/// Returns true for a surviving member of the original mask. Empty cells
/// and liquid cargo can never reconnect the two ends of a cut beam.
fn intact(sim: &Sim, mask: &Mask, i: usize) -> bool {
    let (x, y) = mask.position(i);
    let mat = mask.cells[i];
    mat != MatId::AIR && sim.state.cells[sim.idx(x, y)].mat == mat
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

impl Support {
    /// Visit every joint that still has an edge-connected path to this anchor.
    fn roots(&self, sim: &Sim, body: &Mask, mut visit: impl FnMut(usize)) -> bool {
        let m = &self.strip;
        let whole = m
            .cells
            .iter()
            .enumerate()
            .all(|(i, &v)| v == MatId::AIR || intact(sim, m, i));
        let mut seen = [false; MAX_SUPPORT_CELLS];
        if !whole {
            let ends = (0..m.cells.len()).filter(|&i| m.on_edge(i, self.anchor));
            connected(m, &mut seen, ends, |i| intact(sim, m, i));
        }
        let mut holds = false;
        for &(i, j) in &self.joints {
            if (whole || seen[usize::from(i)]) && intact(sim, body, usize::from(j)) {
                visit(usize::from(j));
                holds = true;
            }
        }
        holds
    }
}

impl Sim {
    fn held_frame(&self, p: &Piece, allowed: impl Fn(usize) -> bool) -> Vec<bool> {
        let mut roots = Vec::new();
        for a in &p.supports {
            a.roots(self, &p.body, |i| roots.push(i));
        }
        let mut fixed = vec![false; p.body.cells.len()];
        connected(&p.body, &mut fixed, roots, |i| {
            p.frame[i] && allowed(i) && intact(self, &p.body, i)
        });
        fixed
    }

    /// Adds the contents that still touch the held frame, directly or through each other.
    /// Liquid and enclosed decorations cannot bridge the gap between two severed halves.
    fn hold_contents(&self, p: &Piece, fixed: &mut [bool]) {
        let m = &p.body;
        let beside = p
            .occupied
            .iter()
            .copied()
            .map(usize::from)
            .filter(|&i| {
                !p.frame[i]
                    && m.neighbours(i)
                        .any(|(x, y)| m.at(x, y).is_some_and(|j| p.frame[j] && fixed[j]))
            })
            .collect::<Vec<_>>();
        connected(m, fixed, beside, |i| !p.frame[i] && intact(self, m, i));
    }

    fn crumble(&mut self, m: &Mask, i: usize) {
        if let Some(rubble) = self.info(m.cells[i]).rubble {
            let (x, y) = m.position(i);
            self.paint_cell(x, y, rubble);
        }
    }

    fn check_stub(&mut self, p: &Piece, stub: &mut Vec<u16>) {
        let mut fixed = self.held_frame(p, |i| stub.binary_search(&(i as u16)).is_ok());
        self.hold_contents(p, &mut fixed);
        stub.retain(|&j| {
            let i = usize::from(j);
            if !fixed[i] && intact(self, &p.body, i) {
                self.crumble(&p.body, i);
            }
            fixed[i]
        });
    }

    /// The connected frame is known at load time. Only a damaged frame
    /// needs a flood. A small chip does not spend the prop's heavy fall.
    fn release_piece(
        &mut self,
        p: &Piece,
        previous: u8,
        stub: &mut Vec<u16>,
        out: &mut Vec<SimEvent>,
    ) -> Part {
        let m = &p.body;
        let members = || p.occupied.iter().copied().map(usize::from);
        let held = p.supports.iter().position(|a| a.roots(self, m, |_| {}));
        let mut fixed = Vec::new();
        if let Some(support) = held {
            if members().all(|i| !p.frame[i] || intact(self, m, i)) {
                return Part::Held(support as u8);
            }
            fixed = self.held_frame(p, |_| true);
            let mut seen = fixed.clone();
            let mut largest = vec![];
            let minimum = p.frame.iter().filter(|&&v| v).count().div_ceil(4).max(8);
            for i in members() {
                if seen[i] || !p.frame[i] || !intact(self, m, i) {
                    continue;
                }
                let mut group = vec![];
                connected(m, &mut seen, [i], |j| {
                    if p.frame[j] && intact(self, m, j) {
                        group.push(j);
                        true
                    } else {
                        false
                    }
                });
                // Equal fragments keep the first one in row order.
                if group.len() >= minimum && group.len() > largest.len() {
                    std::mem::swap(&mut largest, &mut group);
                }
                for j in group {
                    self.crumble(m, j);
                }
            }
            self.hold_contents(p, &mut fixed);
            if largest.is_empty() {
                // A decoration whose casing and contents are gone comes loose too.
                for i in members() {
                    if !p.frame[i]
                        && !fixed[i]
                        && solid(&self.tables, m.cells[i])
                        && intact(self, m, i)
                    {
                        self.crumble(m, i);
                    }
                }
                return Part::Held(support as u8);
            }
            stub.extend(
                members()
                    .filter(|&i| fixed[i] && solid(&self.tables, m.cells[i]))
                    .map(|i| i as u16),
            );
        }
        let mut rows = vec![0; usize::from(m.h)];
        let mut first = None;
        for i in members() {
            if !fixed.get(i).copied().unwrap_or(false) && intact(self, m, i) {
                let (x, y) = m.position(i);
                if p.frame[i] {
                    first.get_or_insert((x, y, m.cells[i]));
                }
                rows[usize::from(y - m.y)] |= 1 << (x - m.x);
            }
        }
        let Some(mut cue) = first else {
            return Part::Spent;
        };
        if held.is_none() {
            let a = &p.supports[usize::from(previous)];
            let i = usize::from(a.joints[0].0);
            let (x, y) = a.strip.position(i);
            cue = (x, y, a.strip.cells[i]);
        }
        let (x, y, mat) = cue;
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
        let mut order = [(std::cmp::Reverse(0u16), 0usize); MAX_PIECES];
        let mut count = 0;
        for (i, (p, part)) in set.pieces.iter().zip(&mut rig.parts).enumerate() {
            let m = &p.body;
            if let Part::Held(previous) = *part {
                *part = self.release_piece(p, previous, &mut rig.stubs[i], out);
            } else if !rig.stubs[i].is_empty() {
                self.check_stub(p, &mut rig.stubs[i]);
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
            if props.phase == Phase::Solid && (row == 0 || f.rows[row - 1] & bit == 0) {
                for (a, rider) in self.state.artificers.iter().zip(&mut riding) {
                    let (px, py) = a.px();
                    *rider |= a.standing()
                        && a.grounded
                        && a.vy == 0
                        && i32::from(y) == py + i32::from(ARTIFICER_H)
                        && (px..px + i32::from(ARTIFICER_W)).contains(&i32::from(x));
                }
            }
            if f.rows.get(row + 1).is_some_and(|r| r & bit != 0) {
                continue;
            }
            if y + 1 < self.state.h {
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
            if props.phase == Phase::Solid {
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

    // An eight-cell plank with a thin string, clear of other terrain.
    fn stage() -> Sim {
        let mut t = Tables::phase1_stub();
        t.materials[4].rubble = Some(MatId(8));
        let mut init = MatchInit::duel(4, &t);
        init.config.mode = MatchMode::Live;
        init.level.cells[64 * 512 + 240..64 * 512 + 248].fill(WOOD);
        init.level.cells[63 * 512 + 243] = WOOD;
        let body = Mask {
            x: 240,
            y: 64,
            w: 8,
            h: 1,
            cells: vec![WOOD; 8],
        };
        let support = Support {
            strip: Mask {
                x: 243,
                y: 63,
                w: 1,
                h: 1,
                cells: vec![WOOD],
            },
            anchor: Edge::Top,
            joints: vec![(0, 3)],
        };
        t.piece_sets.push(Set {
            level: KEY,
            size: (512, 288),
            pieces: vec![Piece {
                occupied: (0..8).collect(),
                frame: vec![true; 8],
                bell: false,
                body,
                fragile: false,
                supports: vec![support],
            }],
        });
        init.level.piece_set = Some(KEY);
        let mut s = Sim::new(Arc::new(t), &init).unwrap();
        s.paint_cell(243, 63, MatId::AIR);
        s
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
}
