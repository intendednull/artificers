//! Liquid channels along one ray. The moving front writes real material
//! cells, which immediately enter normal falling-sand physics. Each tick
//! visits at most ceil(range / BRUSH_TICKS) cross-sections. The whole
//! jet can deposit at most the u16 cell counter, including fractional lanes.

use super::{
    BRUSH_START, BRUSH_TICKS, Body, DRILL_POWER, Node, Origin, PreviewHit, PreviewImpact, Px, Q14,
    SALT_SPELL, Sim, SimEvent, StampRule, tick_key,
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
        let width = i32::from(node.width.clamp(2, super::JET_WIDTH_CAP));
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
        let rule = surface(&node);
        // Only the last attempted step decides the landing. The jet can
        // resume if a player hit earlier moves clear of the stream.
        let mut contact = None;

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
            let visible = !muzzle || i32::from(b.head) >= BRUSH_START;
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
                    if !visible || (muzzle && !self.clear_of_owner(b.owner, p.x, p.y, 10)) {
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
                    let track = node.watches_pool()
                        && material == mat
                        && lane <= edge
                        && self.cell_mat(p.x, p.y) != Some(mat);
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
                    if track && self.cell_mat(p.x, p.y) == Some(mat) {
                        self.track_liquid(b.id, p);
                    }
                }
            }
        }
        let end = tip(origin, dir, b.head);
        self.finish_brush_tick(b, left, (end.x, end.y), contact, out)
    }
}
