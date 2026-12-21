//! Warnings reuse the very ray the player sees. A guide is deliberately a
//! frozen-world prediction: later links, reactions and future movement are
//! unknown. Never treat the end of a short flight preview as a collision.

use super::*;

impl Sim {
    pub(super) fn guide_warning(
        &self,
        caster: &Artificer,
        n: &Node,
        origin: &Origin,
        impact: Option<PreviewImpact>,
        path: &[Px],
    ) -> Option<Px> {
        let at = match impact {
            Some(PreviewImpact {
                hit: PreviewHit::OutOfBounds,
                ..
            }) => return None,
            Some(hit) => {
                if hit.hit == PreviewHit::Artificer(ArtificerId(caster.id)) && n.damage > 0 {
                    return Some(hit.at);
                }
                if n.ball && n.gravity_pct > 0 && matches!(hit.hit, PreviewHit::Terrain(_)) {
                    // A low roof must be above the caster's head and block
                    // an ascending shot within two body lengths. A passing
                    // arc, sky exit or a distant wall is not a low roof.
                    let c = caster.centre();
                    let h = i32::from(ARTIFICER_H);
                    let at = hit.at;
                    let prev_y = path.iter().rev().nth(1).map_or(origin.y, |p| p.y);
                    if at.y <= c.y - h / 2
                        && at.y <= prev_y
                        && (c.x - at.x).pow(2) + (c.y - at.y).pow(2) <= (2 * h).pow(2)
                        && self.blocks(at.x, at.y - 1)
                    {
                        return Some(at);
                    }
                }
                hit.at
            }
            // A Line detonates on the last clear pixel, even if the
            // muzzle is flush with a wall. A Brush ends at its last stamp.
            None if n.emitter && n.kind == DeliveryKind::Drill => {
                path.last().copied().unwrap_or(Px {
                    x: origin.x,
                    y: origin.y,
                })
            }
            None if n.emitter && matches!(n.kind, DeliveryKind::Paint | DeliveryKind::Brush) => {
                *path.last()?
            }
            None => return None,
        };
        self.effect_reaches(caster, n, at).then_some(at)
    }

    fn effect_reaches(&self, caster: &Artificer, n: &Node, at: Px) -> bool {
        let c = caster.centre();
        let d2 = (c.x - at.x).pow(2) + (c.y - at.y).pow(2);
        let blast = n
            .blast
            .and_then(|id| self.tables.blasts.get(usize::from(id)));
        if let Some(b) = blast
            && (b.damage > 0 || b.impulse > 0)
            && d2 < crate::sim::actors::blast_reach(b, n.crater_pct).pow(2)
        {
            return true;
        }
        if n.vortex_strength > 0 && d2 > 0 && d2 <= i32::from(n.vortex_radius).pow(2) {
            return true;
        }
        let plume = n.kind == DeliveryKind::Brush && n.gas_emit.is_some();
        if n.cryo {
            let r = if plume {
                PLUME_CRYO_RADIUS
            } else {
                blast.map_or(CRYO_RADIUS, |b| {
                    scaled_blast_radius(b, n.crater_pct).clamp(CRYO_RADIUS, 16)
                })
            };
            if d2 <= (i32::from(r) + CHILL_MARGIN).pow(2) {
                return true;
            }
        }

        // Stains and hot material affect the whole hitbox. Use the size
        // of the actual payload rather than the direct damage of its ray.
        let (x, y) = caster.px();
        let dx = at.x - at.x.clamp(x, x + i32::from(ARTIFICER_W) - 1);
        let dy = at.y - at.y.clamp(y, y + i32::from(ARTIFICER_H) - 1);
        let touches = |r: u16| dx * dx + dy * dy <= i32::from(r).pow(2);
        let hot = |m: Option<MatId>| {
            m.and_then(|m| self.tables.mat(m))
                .and_then(|p| p.contact_damage)
                .is_some_and(|d| d.hp_per_second > 0)
        };
        if n.volcano && dx.abs() <= 2 && (0..=17).contains(&dy) {
            return true;
        }
        if n.ball && hot(n.element) {
            // Splash grows in rings, then spills into adjacent open cells.
            // Estimate the initial footprint from volume only. Predicting
            // subsequent flow would require changing the frozen terrain.
            return touches(element_volume(n.size_pct).isqrt());
        }
        if plume {
            return (n.burning_gas || matches!(n.gas_emit, Some((crate::GasSpecies::Brine, ..))))
                && touches(n.width.div_ceil(2));
        }
        match n.kind {
            DeliveryKind::Paint => {
                hot(n.mat)
                    && touches(
                        scaled_radius(n.width.max(1), n.crater_pct).clamp(1, STROKE_MAX_RADIUS),
                    )
            }
            DeliveryKind::Brush => hot(n.mat) && n.phase_step > 0 && touches(n.width.div_ceil(2)),
            DeliveryKind::Drill => {
                hot(n.element.or(n.trail))
                    && touches(
                        scale(n.width, n.crater_pct)
                            .min(DRILL_WIDTH_CAP)
                            .div_ceil(2),
                    )
            }
            _ => false,
        }
    }

    /// A hand-painted Brush uses the actual freehand stroke, including
    /// clipped ink and the rotated copies from Split.
    pub fn stroke_warnings(&self, owner: ArtificerId, slot: u8, stroke: &Stroke) -> Vec<Px> {
        let mut warnings = Vec::new();
        let Some(w) = self
            .state
            .artificers
            .iter()
            .find(|a| a.id == owner.0 && a.standing())
        else {
            return warnings;
        };
        let Some((n, offset)) = self
            .root_group(w, slot)
            .and_then(|shots| shots.first().copied())
        else {
            return warnings;
        };
        if n.kind != DeliveryKind::Paint {
            return warnings;
        }
        let c = w.centre();
        let range = n.range.saturating_add(n.phase_step);
        let (width, height) = self.size();
        let hand = rotate_stroke(width, height, c, range, stroke, offset);
        for k in 0..n.copies {
            let copy = rotate_stroke(width, height, c, range, &hand, copy_angle_offset(&n, k));
            let plan = plan_stroke(width, height, c, range, n.cells.min(STROKE_MAX_INK), &copy);
            if let Some(&(x, y)) = plan.pixels.last() {
                let at = Px {
                    x: x.into(),
                    y: y.into(),
                };
                if self.effect_reaches(w, &n, at) {
                    warnings.push(at);
                }
            }
        }
        warnings
    }
}
