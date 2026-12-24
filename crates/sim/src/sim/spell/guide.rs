//! The aim guide, and the self-hit warnings that only the league's guided scripts use.
//!
//! Warnings reuse the very ray the player sees. A guide is deliberately a
//! frozen-world prediction: new terrain, reactions and future movement are
//! unknown. Never treat the end of a short flight preview as a collision.
//!
//! The drawn arc is short, but the warning follows each ray to its end and
//! then the stages it releases. All of that shares one budget per aim.

use super::*;

/// Work a single aim may spend on warnings. One unit is a tick of flight or
/// eight cells of an instant ray.
const GUIDE_STEPS: usize = 2_400;
/// More markers than this only clutter the caster.
const GUIDE_MARKS: usize = 12;
/// Vents of later stages whose fall is drawn.
const GUIDE_FALLS: usize = 16;
/// How far a Volcano's lava runs over level ground within eight seconds, and
/// how far its droplets reach somebody standing above the vent. Measured with
/// the `cast_census` example.
const VENT_FLOW: i32 = 100;
const VENT_SPLASH: i32 = 27;
/// Height of the highest droplets over the vent.
const VENT_PLUME: i32 = 47;

/// What a traced copy tells the guide besides its path.
#[derive(Default)]
pub(super) struct Follow {
    pub stage: u8,
    /// Where, and which way, the next stage would be released.
    pub releases: Vec<((i32, i32), (i32, i32))>,
    /// Where a flight ended by itself, at its peak or on its fuse.
    pub burst: Option<Px>,
    /// Where the ray ended for any reason inside the arena. Empty while a
    /// short preview leaves the shot in flight.
    pub end: Option<Px>,
}

impl Follow {
    pub(super) fn settle(&mut self, instant: bool, impact: Option<PreviewImpact>, path: &[Px]) {
        self.end = match impact {
            Some(hit) => (hit.hit != PreviewHit::OutOfBounds).then_some(hit.at),
            None if instant => path.last().copied(),
            None => self.burst,
        };
    }
}

/// One release still to follow.
struct Launch {
    stage: u8,
    at: (i32, i32),
    dir: (i32, i32),
    power: u8,
}

impl Sim {
    /// Whether a Volcano may open in a stage after the first: the recipe has one, and a trigger.
    pub(super) fn later_volcano(&self, book: u8, slot: u8, shots: &[(Node, i32)]) -> bool {
        let modules = &self.tables.modules;
        shots.iter().any(|(node, _)| node.trigger.is_some())
            && self
                .book(book)
                .and_then(|b| b.slot(slot))
                .is_some_and(|(spell, _)| {
                    (spell.0.iter())
                        .filter_map(|r| modules.get(usize::from(r.module)))
                        .any(|m| m.id == "volcano")
                })
    }

    /// Contacts of an ordinary cast that could hurt its caster (none unless `WARN`).
    #[allow(clippy::too_many_arguments)] // the opening volley, and the guide's scratch
    pub(super) fn volley_warnings<const WARN: bool>(
        &self,
        w: &Artificer,
        posed: Option<&Artificer>,
        slot: u8,
        shots: &[(Node, i32)],
        dir: (i32, i32),
        power: u8,
        falls: &mut Vec<Vec<Px>>,
    ) -> Vec<Px> {
        let c = w.centre();
        let mut warnings = Vec::new();
        let first = Launch {
            stage: 0,
            at: (c.x, c.y),
            dir,
            power,
        };
        self.follow_launches::<WARN>(
            w,
            posed,
            slot,
            Some(shots),
            vec![first],
            &mut warnings,
            falls,
        );
        warnings
    }

    /// Breadth first, so a budget spent on deep chains never hides a
    /// warning about the opening rays. `falls` receives the drop of each
    /// later Volcano, from the end of its ray to the ground.
    #[allow(clippy::too_many_arguments)] // one queue of releases, and the guide's scratch
    fn follow_launches<const WARN: bool>(
        &self,
        w: &Artificer,
        posed: Option<&Artificer>,
        slot: u8,
        opening: Option<&[(Node, i32)]>,
        mut queue: Vec<Launch>,
        warnings: &mut Vec<Px>,
        falls: &mut Vec<Vec<Px>>,
    ) {
        let mut drawn = 0;
        let mut steps = GUIDE_STEPS;
        let mut path = Vec::new();
        let mut compiled: Option<(u8, Vec<(Node, i32)>)> = None;
        let mut next = 0;
        while let Some(&Launch {
            stage,
            at,
            dir,
            power,
        }) = queue.get(next)
        {
            next += 1;
            // Stages arrive in order, so each one is compiled once.
            if stage > 0 && compiled.as_ref().is_none_or(|(s, _)| *s != stage) {
                let Some(group) = self.cast_group(w.seat, slot, stage) else {
                    return;
                };
                compiled = Some((stage, group));
            }
            let group = match (&compiled, opening) {
                (Some((s, group)), _) if *s == stage => group.as_slice(),
                (_, Some(shots)) => shots,
                _ => return,
            };
            for (node, offset) in group {
                let aim = rotate(dir, *offset);
                let (x, y) = if node.phase_step > 0 && node.kind != DeliveryKind::Paint {
                    self.phase_step_origin(at, aim, node.phase_step)
                } else {
                    at
                };
                let o = Origin {
                    ray: 0,
                    journey: 0,
                    owner: w.id,
                    book: w.seat,
                    slot,
                    x,
                    y,
                    motion: (w.vx, w.vy),
                };
                let lead = lead_copy(node);
                let others = (0..node.copies).filter(|&k| k != lead);
                for k in std::iter::once(lead).chain(others) {
                    if steps == 0 || warnings.len() >= GUIDE_MARKS {
                        return;
                    }
                    path.clear();
                    let mut follow = Follow {
                        stage,
                        ..Follow::default()
                    };
                    let ticks = (steps as u16).min(BODY_LIFETIME);
                    let (instant, impact) = self.trace_preview_copy(
                        &o,
                        node,
                        copy_dir(aim, node, k),
                        power,
                        ticks,
                        &mut path,
                        Some(&mut follow),
                        posed,
                    );
                    let mut cost = if instant { path.len() / 8 } else { path.len() };
                    follow.settle(instant, impact, &path);
                    if node.volcano
                        && let Some(end) = follow.end
                        && let floor = self.vent_floor(end).y
                        && floor > end.y
                    {
                        cost += (floor - end.y) as usize / 8;
                        if stage > 0 && drawn < GUIDE_FALLS {
                            drawn += 1;
                            falls.push((end.y..=floor).map(|y| Px { x: end.x, y }).collect());
                        }
                    }
                    steps = steps.saturating_sub(cost.max(1));
                    if WARN
                        && let Some(at) = self
                            .guide_warning(w, node, stage, &o, impact, &path)
                            .or_else(|| follow.burst.filter(|at| self.effect_reaches(w, node, *at)))
                        && !warnings.contains(&at)
                    {
                        warnings.push(at);
                    }
                    if node.trigger.is_some()
                        && !node.awaits_footprint()
                        && stage < crate::MAX_TRIGGERS
                    {
                        queue.extend(follow.releases.iter().map(|&(at, dir)| Launch {
                            stage: stage + 1,
                            at,
                            dir: normalise(dir),
                            power: TRIGGER_POWER,
                        }));
                    }
                }
            }
        }
    }

    pub(super) fn guide_warning(
        &self,
        caster: &Artificer,
        n: &Node,
        stage: u8,
        origin: &Origin,
        impact: Option<PreviewImpact>,
        path: &[Px],
    ) -> Option<Px> {
        // Hot liquid falls from its jet and runs along the floor. Close
        // beside or above the caster it lands on their feet. An opening jet
        // starts beyond them, but a released one can cross them on its way.
        let (px, py) = caster.px();
        let falls_on = |p: &Px, near: i32| {
            let gap = (px - p.x).max(p.x - (px + i32::from(ARTIFICER_W) - 1));
            gap < near && p.y < py + i32::from(ARTIFICER_H)
        };
        if n.kind == DeliveryKind::Brush && self.hot(n.mat) {
            let crossing = path.iter().find(|p| stage > 0 && falls_on(p, 4));
            let end = path
                .last()
                .filter(|p| falls_on(p, i32::from(n.part(BRUSH_START as u16))));
            if let Some(&at) = crossing.or(end) {
                return Some(at);
            }
        }
        let at = match impact {
            Some(PreviewImpact {
                hit: PreviewHit::OutOfBounds,
                ..
            }) => return None,
            Some(hit) => {
                if hit.hit == PreviewHit::Artificer(ArtificerId(caster.id)) && n.damage > 0 {
                    return Some(hit.at);
                }
                if stage == 0
                    && n.ball
                    && n.gravity_pct > 0
                    && matches!(hit.hit, PreviewHit::Terrain(_))
                {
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

    fn hot(&self, m: Option<MatId>) -> bool {
        m.and_then(|m| self.tables.mat(m))
            .and_then(|p| p.contact_damage)
            .is_some_and(|d| d.hp_per_second > 0)
    }

    fn effect_reaches(&self, caster: &Artificer, n: &Node, at: Px) -> bool {
        let c = caster.centre();
        let d2 = (c.x - at.x).pow(2) + (c.y - at.y).pow(2);
        let blast = n
            .blast
            .and_then(|id| self.tables.blasts.get(usize::from(id)));
        if let Some(b) = blast
            && (b.damage > 0 || b.impulse > 0)
            && d2 < n.blast_reach(b).pow(2)
        {
            return true;
        }
        if n.vortex_strength > 0 && d2 > 0 && d2 <= i32::from(n.vortex_radius).pow(2) {
            return true;
        }
        let plume = n.kind == DeliveryKind::Brush && n.gas_emit.is_some();
        if n.cryo {
            let r = if plume {
                n.part(PLUME_CRYO_RADIUS)
            } else {
                let plain = n.part(CRYO_RADIUS);
                blast.map_or(plain, |b| {
                    scaled_blast_radius(b, n.crater_pct).clamp(plain, 16)
                })
            };
            if r > 0 && d2 <= (i32::from(r) + CHILL_MARGIN / i32::from(n.share.max(1))).pow(2) {
                return true;
            }
        }

        // Stains and hot material affect the whole hitbox. Use the size
        // of the actual payload rather than the direct damage of its ray.
        let (x, y) = caster.px();
        let dx = at.x - at.x.clamp(x, x + i32::from(ARTIFICER_W) - 1);
        let dy = at.y - at.y.clamp(y, y + i32::from(ARTIFICER_H) - 1);
        let touches = |r: u16| dx * dx + dy * dy <= i32::from(r).pow(2);
        let hot = |m| self.hot(m);
        if n.volcano {
            // The cone stands on the ground below. Its lava runs along level
            // ground and downhill, but only droplets climb to a ledge.
            let vent = self.vent_floor(at);
            let feet = y + i32::from(ARTIFICER_H) - 1;
            let share = i32::from(n.share.max(1));
            let reach = if feet + 2 < vent.y {
                VENT_SPLASH / share
            } else {
                VENT_FLOW / share
            };
            if (vent.x - c.x).abs() < reach
                && (y - VENT_FLOW / share..=feet + VENT_PLUME / share).contains(&vent.y)
            {
                return true;
            }
        }
        if n.ball && hot(n.element) {
            // Splash grows in rings, then spills into adjacent open cells.
            // Estimate the initial footprint from volume only. Predicting
            // subsequent flow would require changing the frozen terrain.
            return touches(n.cells.isqrt());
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
        self.stroke_warnings_from(owner, slot, stroke, None)
    }

    /// [`Sim::stroke_warnings`] for a caster in the pose `from` (see [`Sim::guide_warnings_from`]).
    pub fn stroke_warnings_from(
        &self,
        owner: ArtificerId,
        slot: u8,
        stroke: &Stroke,
        from: Option<Pose>,
    ) -> Vec<Px> {
        let mut warnings = Vec::new();
        let Some(w) = self
            .artificer_index(owner.0)
            .map(|wi| self.posed(wi, from))
            .filter(Artificer::standing)
        else {
            return warnings;
        };
        let w = &w;
        let posed = from.is_some().then_some(w);
        let Some((n, offset)) = self
            .root_group(w, slot)
            .and_then(|shots| shots.first().copied())
        else {
            return warnings;
        };
        if n.kind != DeliveryKind::Paint {
            return warnings;
        }
        let mut releases = Vec::new();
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
                if n.trigger.is_some() && !n.awaits_footprint() {
                    releases.push(Launch {
                        stage: 1,
                        at: (at.x, at.y),
                        dir: normalise((plan.end_dir.0.into(), plan.end_dir.1.into())),
                        power: TRIGGER_POWER,
                    });
                }
            }
        }
        if !releases.is_empty() {
            self.follow_launches::<true>(
                w,
                posed,
                slot,
                None,
                releases,
                &mut warnings,
                &mut Vec::new(),
            );
        }
        warnings
    }
}
