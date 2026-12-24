//! Liquid channels along one ray. The moving front writes real material
//! cells, which immediately enter normal falling-sand physics. Each tick
//! visits at most ceil(range / BRUSH_TICKS) cross-sections. The whole
//! jet can deposit at most the u16 cell counter, including fractional lanes.

use super::{
    BRUSH_START, BRUSH_TICKS, Body, DRILL_POWER, Node, Origin, PreviewHit, PreviewImpact, Px, Q14,
    SALT_SPELL, Sim, SimEvent, StampRule, cell_rng, tick_key,
};
use crate::{ArtificerId, MatId};

/// As with a Brush, a surface has a single response even when multiple
/// terrain modifiers have been attached.
fn surface(n: &Node) -> Option<StampRule> {
    if let Some(mat) = n.transmute {
        Some(StampRule::Transmute { mat })
    } else if n.shatter {
        Some(StampRule::Shatter { power: DRILL_POWER })
    } else if n.erode {
        Some(StampRule::Erase { power: DRILL_POWER })
    } else {
        None
    }
}

/// Open cells searched per tick for the rest of a jet. A full pool simply takes no more.
const SPILL_CELLS: usize = 256;

fn tip((x, y): (i32, i32), (dx, dy): (i32, i32), d: u16) -> Px {
    Px {
        x: x + dx * i32::from(d) / Q14,
        y: y + dy * i32::from(d) / Q14,
    }
}

impl Sim {
    fn jet_hit(&self, node: &Node, owner: u8, p: Px) -> Option<PreviewHit> {
        let Some(mat) = self.cell_mat(p.x, p.y) else {
            return Some(PreviewHit::OutOfBounds);
        };
        if let Some(w) = self
            .state
            .artificers
            .iter()
            .find(|w| w.alive && w.id != owner && w.contains(p.x, p.y))
        {
            return Some(PreviewHit::Artificer(ArtificerId(w.id)));
        }
        if self.blocks(p.x, p.y)
            && !(matches!(surface(node), Some(StampRule::Erase { .. }))
                && self.borable(p.x, p.y, DRILL_POWER))
        {
            return Some(PreviewHit::Terrain(mat));
        }
        None
    }

    fn wet_surface(&mut self, p: Px, rule: Option<StampRule>, key: u64) {
        // Stamp rules enforce hardness and guard solid transmutations
        // against entombing an actor. blocks also checks grid bounds.
        if let Some(rule) = rule
            && self.blocks(p.x, p.y)
        {
            self.apply_stamp_cell(p.x as u16, p.y as u16, rule, 0, key);
        }
    }

    pub(super) fn preview_liquid(
        &self,
        o: &Origin,
        node: &Node,
        dir: (i32, i32),
        path: &mut Vec<Px>,
    ) -> Option<PreviewImpact> {
        let mut last = Px { x: o.x, y: o.y };
        for d in 1..=node.range {
            let p = tip((o.x, o.y), dir, d);
            if let Some(hit) = self.jet_hit(node, o.owner, p) {
                let tick = (u32::from(d) * u32::from(BRUSH_TICKS)).div_ceil(u32::from(node.range));
                return Some(PreviewImpact {
                    tick: tick as u16,
                    at: last,
                    hit,
                });
            }
            path.push(p);
            last = p;
        }
        None
    }

    pub(super) fn step_liquid(
        &mut self,
        b: &mut Body,
        left: u8,
        mat: MatId,
        out: &mut Vec<SimEvent>,
    ) -> bool {
        let node = b.node;
        let origin = (i32::from(b.ox), i32::from(b.oy));
        let dir = (i32::from(b.dx), i32::from(b.dy));
        let width = i32::from(node.width.clamp(1, super::JET_WIDTH_CAP));
        let steps = u32::from(node.range.clamp(1, super::REACH_CAP));
        let volume = u32::from(node.cells).min(steps * width as u32);
        let k = u32::from(BRUSH_TICKS - left.min(BRUSH_TICKS));
        let progress = |tick: u32| steps * tick / u32::from(BRUSH_TICKS);
        let budget = |step: u32| volume * step / steps;
        let key = tick_key(
            self.state.seed,
            self.state.tick,
            SALT_SPELL ^ u64::from(b.id) ^ 3,
        );
        let caster_team = self.caster_team(b.owner);
        let muzzle = b.stage == 0 && node.phase_step == 0;
        let nozzle = i32::from(node.part(BRUSH_START as u16));
        let grace = i32::from(node.part(10)).max(1);
        // A shorter and thinner jet has less room than its part of the volume. The rest runs out
        // at the tip. An open jet lands about half of what it has.
        let due = |tick: u32| u32::from(node.cells) * tick / (2 * u32::from(BRUSH_TICKS));
        let mut landed = 0u32;
        let rule = surface(&node);
        // Only the last attempted step decides the landing. The jet can
        // resume if a player hit earlier moves clear of the stream.
        let mut contact = None;
        // Cells a jet stopped inside its nozzle gap still has to pour.
        let mut owed = 0u16;

        // Sweep even the invisible nozzle gap. Thin cover in front of the
        // caster must block the stream unless Dig actually pierced it.
        for step in progress(k)..progress(k + 1) {
            let next = tip(origin, dir, b.head.saturating_add(1));
            let hit = self.jet_hit(&node, b.owner, next);
            contact = hit;
            if hit.is_none() {
                b.head = b.head.saturating_add(1);
            } else if let Some(PreviewHit::Artificer(id)) = hit
                && !b.hit
                && let Some(wi) = self.artificer_index(id.0)
            {
                b.hit = true;
                self.direct_hit(b, wi, out);
            }
            let centre = tip(origin, dir, b.head);
            let lanes = (budget(step + 1) - budget(step)) as i32;
            b.placed = budget(step + 1) as u16;
            let offset = |p: Px, s: i32| Px {
                x: p.x + (-dir.1 * s + Q14 / 2).div_euclid(Q14),
                y: p.y + (dir.0 * s + Q14 / 2).div_euclid(Q14),
            };
            // Ground, cover or a player closer than the nozzle gap stops the
            // jet before it opens. Pour from there instead of wasting the
            // cast, as close to the caster as their own hitbox allows.
            let short = muzzle && i32::from(b.head) < nozzle;
            let choked = short && hit.is_some();
            let grace = if choked { 1 } else { grace };
            if choked {
                owed = owed.saturating_add(lanes.max(0) as u16);
            }
            // Work from the centre outward. Each half stops at its first
            // obstacle so the outer lanes cannot emerge through a thin roof.
            for sign in [-1, 1] {
                let edge = if sign < 0 { (width - 1) / 2 } else { width / 2 };
                let limit = edge + i32::from(node.deposit.is_some());
                for lane in i32::from(sign > 0)..=limit {
                    let side = sign * lane;
                    let p = offset(centre, side);
                    if !self.on_grid(p.x, p.y) {
                        break;
                    }
                    if matches!(hit, Some(PreviewHit::Terrain(_))) && lane <= edge {
                        self.wet_surface(offset(next, side), rule, key);
                    }
                    self.wet_surface(p, rule, key);
                    if self.blocks(p.x, p.y) {
                        break;
                    }
                    if short && !choked
                        || (muzzle && !self.clear_of_owner(b.owner, p.x, p.y, grace))
                    {
                        continue;
                    }
                    let material = if lane > edge {
                        // Create Terrain lines the sides of the jet while
                        // leaving the core free to flow.
                        let Some(coating) = node.deposit else {
                            break;
                        };
                        coating
                    } else {
                        // Above the material budget, distribute the remaining
                        // cells across the whole fan without shortening the jet.
                        let i = side + (width - 1) / 2;
                        let phase = step as i32 % width;
                        if ((i + 1) * lanes + phase) / width == (i * lanes + phase) / width {
                            continue;
                        }
                        if side == 0 {
                            node.trail.unwrap_or(mat)
                        } else {
                            mat
                        }
                    };
                    // Record only this cast's successful liquid writes. A
                    // jet passing through a pre-existing lake cannot arm it.
                    let before = self.cell_mat(p.x, p.y);
                    let fluid = material == mat && lane <= edge && before != Some(mat);
                    self.apply_stamp_cell(
                        p.x as u16,
                        p.y as u16,
                        StampRule::Fill {
                            mat: material,
                            caster_team,
                        },
                        0,
                        key,
                    );
                    if fluid && self.cell_mat(p.x, p.y) == Some(mat) {
                        landed += 1;
                        if choked {
                            owed = owed.saturating_sub(1);
                        }
                        if node.watches_pool() {
                            self.track_liquid(b.id, p);
                        }
                    }
                }
            }
        }
        let end = tip(origin, dir, b.head);
        // An open jet lands about half its volume. A choked one matches it.
        let owed = if node.share > 1 {
            (due(k + 1) - due(k)).saturating_sub(landed) as u16 // <= cells
        } else {
            owed.div_ceil(2)
        };
        if owed > 0 {
            let pool = node.watches_pool().then_some(b.id);
            self.spill_liquid(b.owner, pool, mat, end, owed, key);
        }
        self.finish_brush_tick(b, left, (end.x, end.y), contact, out)
    }

    /// The rest of a choked jet's volume for this tick. It spreads only
    /// through connected open cells, so it can never appear behind thin
    /// cover, and starts beside the caster when the jet ends inside them.
    ///
    /// `pool` is the jet whose liquid is watched. A crowd of jets with no room searches here on
    /// every tick, so a map of the cells found tells which are new, not the list of them.
    fn spill_liquid(
        &mut self,
        owner: u8,
        pool: Option<u32>,
        mat: MatId,
        from: Px,
        n: u16,
        key: u64,
    ) {
        if !self.on_grid(from.x, from.y) || self.blocks(from.x, from.y) {
            return;
        }
        let mut left = n;
        let mut next = 0;
        let mut open = core::mem::take(&mut self.flood);
        let mut seen = core::mem::take(&mut self.flood_seen);
        seen.resize(self.state.cells.len().div_ceil(64), 0);
        let place = |i: usize| (i / 64, 1u64 << (i % 64));
        open.clear();
        open.push((from.x as u16, from.y as u16));
        let (word, bit) = place(self.idx(from.x as u16, from.y as u16));
        seen[word] |= bit;
        while left > 0 && next < open.len() {
            let (ux, uy) = open[next];
            next += 1;
            let (x, y) = (i32::from(ux), i32::from(uy));
            if self.clear_of_owner(owner, x, y, 1) && self.open_for(mat, x, y, false) {
                let cell = self.new_cell(mat, cell_rng(key, ux, uy));
                self.put(ux, uy, cell);
                if let Some(id) = pool {
                    self.track_liquid(id, Px { x, y });
                }
                left -= 1;
            }
            for (dx, dy) in [(0, 1), (-1, 0), (1, 0), (0, -1)] {
                let p = (x + dx, y + dy);
                if open.len() < SPILL_CELLS && self.on_grid(p.0, p.1) && !self.blocks(p.0, p.1) {
                    let cell = (p.0 as u16, p.1 as u16);
                    let (word, bit) = place(self.idx(cell.0, cell.1));
                    if seen[word] & bit == 0 {
                        seen[word] |= bit;
                        open.push(cell);
                    }
                }
            }
        }
        for &(x, y) in &open {
            seen[place(self.idx(x, y)).0] = 0;
        }
        self.flood = open;
        self.flood_seen = seen;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::{MatProps, ReactionTable};
    use crate::{Phase, Tables};
    use std::sync::Arc;

    impl Sim {
        /// The search as it was until SIM 40, which asked the list whether a cell is new.
        fn spill_by_list(&mut self, owner: u8, mat: MatId, from: Px, n: u16, key: u64) {
            if !self.on_grid(from.x, from.y) || self.blocks(from.x, from.y) {
                return;
            }
            let mut left = n;
            let mut next = 0;
            let mut open = vec![(from.x as u16, from.y as u16)];
            while left > 0 && next < open.len() {
                let (ux, uy) = open[next];
                next += 1;
                let (x, y) = (i32::from(ux), i32::from(uy));
                if self.clear_of_owner(owner, x, y, 1) && self.open_for(mat, x, y, false) {
                    let cell = self.new_cell(mat, cell_rng(key, ux, uy));
                    self.put(ux, uy, cell);
                    left -= 1;
                }
                for (dx, dy) in [(0, 1), (-1, 0), (1, 0), (0, -1)] {
                    let p = (x + dx, y + dy);
                    if open.len() < 256 && self.on_grid(p.0, p.1) && !self.blocks(p.0, p.1) {
                        let cell = (p.0 as u16, p.1 as u16);
                        if !open.contains(&cell) {
                            open.push(cell);
                        }
                    }
                }
            }
            self.flood = open;
        }
    }

    #[test]
    fn a_spill_finds_the_same_cells_in_the_same_order_as_the_list_search() {
        const WATER: MatId = MatId(2);
        const SMOKE: MatId = MatId(3);
        let mut t = Tables::minimal();
        let air = t.materials[0].clone();
        for (name, phase, density) in [("Water", Phase::Liquid, 100), ("Smoke", Phase::Gas, 1)] {
            t.materials.push(MatProps {
                name: name.into(),
                phase,
                density,
                ..air.clone()
            });
        }
        t.reactions = ReactionTable::empty(4);
        let t = Arc::new(t);
        // Widths on both sides of a word of the map, and a cave with room for more than a search.
        let (mut full, mut emptied) = (0, 0);
        for (w, h, walls) in [(64u16, 40u16, 38), (97, 61, 30), (130, 50, 0), (31, 33, 20)] {
            let cells: Vec<MatId> = (0..u32::from(w) * u32::from(h))
                .map(|i| {
                    let r = crate::rng::mix64(u64::from(i) ^ u64::from(w) << 32) % 100;
                    match r {
                        r if r < walls => MatId(1),
                        r if r < walls + 15 => WATER,
                        r if r < walls + 25 => SMOKE,
                        _ => MatId::AIR,
                    }
                })
                .collect();
            let mut new = Sim::from_grid(t.clone(), 5, w, h, &cells, 1);
            let mut old = new.clone();
            for k in 0..400u64 {
                let r = crate::rng::mix64(k ^ 0xA5);
                // Also from outside the map.
                let from = Px {
                    x: (r % (u64::from(w) + 4)) as i32 - 2,
                    y: ((r >> 20) % (u64::from(h) + 4)) as i32 - 2,
                };
                let n = [0, 1, 7, 60, 400][(r >> 40) as usize % 5];
                let was = new.flood.clone();
                new.spill_liquid(0, None, WATER, from, n, k);
                old.flood = was;
                old.spill_by_list(0, WATER, from, n, k);
                assert_eq!(
                    new.flood, old.flood,
                    "{w}x{h}, spill {k} of {n} from {from:?}"
                );
                assert!(new.state == old.state, "{w}x{h}, spill {k}");
                assert!(new.flood_seen.iter().all(|word| *word == 0), "spill {k}");
                full += u32::from(new.flood.len() == SPILL_CELLS);
                emptied += u32::from(new.flood.len() < 20);
            }
        }
        assert!(full > 100 && emptied > 100, "{full} full, {emptied} short");
    }
}
