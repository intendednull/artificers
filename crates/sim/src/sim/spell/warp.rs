//! The landing guide follows the first ray that can exercise Warp. Trace a
//! single path against the current terrain. A sensor or expiration depends
//! on the future world, so there is no promised landing beyond that joint.
use super::*;
use crate::view::WarpLanding;

type Pair = (i32, i32);

struct Arrival {
    at: Pair,
    dir: Pair,
    blocked: bool,
}

impl Arrival {
    fn release(at: Pair, dir: Pair) -> Self {
        Self {
            at,
            dir,
            blocked: false,
        }
    }
}

/// Keep the same fractional distances as pulse_segment, including a
/// marker that lies exactly on a tick boundary.
#[derive(Default)]
struct FirstPulse(u32);

impl FirstPulse {
    fn along(&mut self, node: &Node, a: Pair, b: Pair) -> Option<Arrival> {
        if !node.pulse || a == b {
            return None;
        }
        let (end, mut marks) = pulse_markers(a, b, self.0, node.pulse_limit);
        self.0 = end;
        marks
            .next()
            .map(|p| Arrival::release(p, (b.0 - a.0, b.1 - a.1)))
    }
}

impl Sim {
    /// Project the first Warp on the rail. Charge, aim and stroke apply to
    /// the opening volley. Child casts use the trigger's own origin, power
    /// and direction. All projectile legs share one flight preview budget.
    pub fn warp_guide(
        &self,
        owner: ArtificerId,
        slot: u8,
        aim: Angle,
        power: u8,
        stroke: Option<&Stroke>,
    ) -> Option<WarpLanding> {
        self.warp_guide_from(owner, slot, aim, power, stroke, None)
    }

    /// [`Sim::warp_guide`] for a caster in the pose `from` (see [`Sim::guide_warnings_from`]).
    pub fn warp_guide_from(
        &self,
        owner: ArtificerId,
        slot: u8,
        aim: Angle,
        power: u8,
        stroke: Option<&Stroke>,
        from: Option<Pose>,
    ) -> Option<WarpLanding> {
        let w = &self.posed(self.artificer_index(owner.0)?, from);
        let posed = from.is_some().then_some(w);
        let rail = &self.book(w.seat)?.slot(slot)?.0.0;
        if !w.standing()
            || !rail.iter().any(|r| {
                self.tables
                    .modules
                    .get(usize::from(r.module))
                    .is_some_and(|m| m.id == "warp")
            })
        {
            return None;
        }
        let ultimate = crate::spellbook::high_damage_cap(&self.tables, rail);
        let nodes = compile(&self.tables, rail, ultimate)?;
        if !nodes.iter().any(|n| n.warp) {
            return None;
        }
        let c = w.centre();
        let mut o = Origin {
            ray: 0,
            owner: w.id,
            book: w.seat,
            slot,
            x: c.x,
            y: c.y,
            motion: (w.vx, w.vy),
            journey: 0,
        };
        let mut dir = aim_dir(aim);
        let mut power = if stroke.is_some() { 100 } else { power };
        let mut budget = BODY_LIFETIME;
        for stage in 0..=crate::MAX_TRIGGERS {
            let shots = volley(&nodes, stage, ultimate);
            let (lane, &(node, offset)) = shots
                .iter()
                .enumerate()
                .find(|(_, (n, _))| n.warp || n.trigger.is_some())?;
            if !node.warp && (node.when_near || node.on_expire) {
                return None;
            }
            let base = rotate(dir, offset);
            if node.phase_step > 0 && node.kind != DeliveryKind::Paint {
                (o.x, o.y) = self.phase_step_origin((o.x, o.y), base, node.phase_step);
            }
            let first = copy_dir(base, &node, 0);
            let hit = if node.ball {
                let body = self.new_body(&o, stage, &node, first, power);
                self.guide_ball(body, &mut budget, posed)?
            } else if node.kind == DeliveryKind::Paint {
                // launch_stroke_group only gives the gesture to the lead Brush.
                let hand = stroke.filter(|_| stage == 0 && lane == 0);
                let fallback = self.straight_stroke_for_cast((o.x, o.y), stage, &node, base, power);
                self.guide_paint(&o, &node, hand.unwrap_or(&fallback))?
            } else if node.kind == DeliveryKind::Drill {
                self.guide_line(&o, &node, first)
            } else if node.kind == DeliveryKind::Brush {
                self.guide_stream(&o, stage, &node, first)
            } else {
                return None;
            };
            if node.warp {
                return self.preview_landing(
                    owner,
                    Px {
                        x: hit.at.0,
                        y: hit.at.1,
                    },
                    hit.blocked,
                );
            }
            (o.x, o.y) = hit.at;
            dir = normalise(hit.dir);
            power = TRIGGER_POWER;
        }
        None
    }

    /// Refresh the marker for a flying Warp using the Ball's real velocity.
    /// A field or a new plume can change it after launch. Never predict a
    /// landing for a former owner, a sibling ray or an earlier life.
    pub fn flying_warp_guide(&self, owner: ArtificerId) -> Option<WarpLanding> {
        let wi = self.artificer_index(owner.0)?;
        if self.state.artificers[wi].travel.ticket == 0 {
            return None;
        }
        let b = self.state.bodies.iter().find(|b| {
            b.node.ball && b.node.warp && b.mode == Mode::Fly && self.journey_owner(b) == Some(wi)
        })?;
        let mut budget = BODY_LIFETIME;
        let hit = self.guide_ball(*b, &mut budget, None)?;
        self.preview_landing(
            owner,
            Px {
                x: hit.at.0,
                y: hit.at.1,
            },
            hit.blocked,
        )
    }

    fn guide_ball(
        &self,
        mut b: Body,
        budget: &mut u16,
        posed: Option<&Artificer>,
    ) -> Option<Arrival> {
        let mut writes = Writes::guide(posed);
        let mut bore = Vec::new();
        let mut rested: Option<Body> = None;
        let mut pulse = FirstPulse::default();
        while *budget > 0 {
            *budget -= 1;
            writes.clear();
            let from = b.px();
            let step = self.advance(&mut b, &mut writes, &bore);
            if b.node.warp {
                if step != Step::Flying || b.burrowing {
                    let at = if let Step::Impact { free, .. } = step {
                        free
                    } else {
                        b.px()
                    };
                    return Some(Arrival {
                        at,
                        dir: (0, 0),
                        blocked: step.blocks_warp(),
                    });
                }
                continue;
            }
            bore.extend_from_slice(&writes.burrow_half);
            let to = if let Step::Impact { at, .. } = step {
                at
            } else {
                b.px()
            };
            if let Some(mark) = pulse.along(&b.node, from, to) {
                return Some(mark);
            }
            let at = b.px();
            let dir = match step {
                Step::Flying => continue,
                Step::Gone | Step::Stuck => return None,
                Step::Bounce { free, in_v, .. } => {
                    if b.node.trigger != Some(TriggerKind::OnBounce) {
                        continue;
                    }
                    return Some(Arrival::release(free, self.outward(free.0, free.1, in_v)));
                }
                Step::Impact {
                    free, artificer, ..
                } => {
                    let out = if b.can_attach() {
                        self.outward(free.0, free.1, (0, 0))
                    } else {
                        self.impact_direction(&b, free, artificer)
                    };
                    return Some(Arrival::release(free, out));
                }
                Step::Apex => (0, Q14),
                Step::Settled { artificer } => {
                    // A loose charge keeps integrating gravity until its
                    // fuse fires. The last tick determines release direction.
                    // Skip only complete, identical cycles of a resting body.
                    b.hit |= artificer.is_some();
                    if let Some(mut previous) = rested
                        && let Some(TriggerKind::Timer { ticks }) = b.node.trigger
                    {
                        let period = b.age - previous.age;
                        previous.age = b.age;
                        if b == previous && period > 0 {
                            let before_fuse = ticks.saturating_sub(b.age + 1);
                            b.age += before_fuse / period * period;
                        }
                    }
                    rested = Some(b);
                    continue;
                }
                Step::Fuse | Step::Expired if (b.vx, b.vy) == (0, 0) => {
                    self.outward(at.0, at.1, (0, 0))
                }
                Step::Fuse | Step::Expired => (b.vx, b.vy),
            };
            return Some(Arrival::release(at, dir));
        }
        None
    }

    fn guide_line(&self, o: &Origin, n: &Node, dir: Pair) -> Arrival {
        let origin = (o.x, o.y);
        let len = self.drill_len(origin, dir, n.range, self.line_power(n));
        let end = (o.x + dir.0 * len / Q14, o.y + dir.1 * len / Q14);
        if !n.warp
            && let Some(mark) = FirstPulse::default().along(n, origin, end)
        {
            return mark;
        }
        let out = match n.trigger {
            Some(TriggerKind::Timer { .. } | TriggerKind::Apex) => (0, Q14),
            _ => self.line_release(o, dir, len),
        };
        Arrival::release(end, out)
    }

    fn guide_paint(&self, o: &Origin, n: &Node, stroke: &Stroke) -> Option<Arrival> {
        let origin = Px { x: o.x, y: o.y };
        let range = n.range.saturating_add(n.phase_step);
        let stroke = rotate_stroke(
            self.state.w,
            self.state.h,
            origin,
            range,
            stroke,
            copy_angle_offset(n, 0),
        );
        let plan = plan_stroke(
            self.state.w,
            self.state.h,
            origin,
            range,
            n.cells.min(STROKE_MAX_INK),
            &stroke,
        );
        let px = |(x, y): (u16, u16)| (i32::from(x), i32::from(y));
        let mut end = plan.pixels.len();
        if !n.warp {
            if let Some(TriggerKind::Timer { ticks }) = n.trigger {
                let speed = usize::try_from((n.speed >> 8).clamp(1, 12)).unwrap_or(12);
                end = end.min(usize::from(ticks) * speed);
            }
            if n.pulse {
                let mut pulse = FirstPulse::default();
                for line in plan.pixels.windows(2) {
                    if let Some(mark) = pulse.along(n, px(line[0]), px(line[1])) {
                        return Some(mark);
                    }
                }
            }
        }
        let dir = if n.trigger == Some(TriggerKind::Apex) {
            (0, Q14)
        } else if plan.end_dir == (0, 0) {
            (Q14, 0)
        } else {
            (i32::from(plan.end_dir.0), i32::from(plan.end_dir.1))
        };
        Some(Arrival::release(px(*plan.pixels[..end].last()?), dir))
    }

    fn guide_stream(&self, o: &Origin, stage: u8, n: &Node, dir: Pair) -> Arrival {
        let origin = (o.x, o.y);
        let mut path = Vec::new();
        let (_, contact) = self.trace_preview_copy(o, n, dir, 100, 0, &mut path, None, None);
        let at = |d: usize| {
            path.get(d.saturating_sub(1))
                .filter(|_| d > 0)
                .map_or(origin, |p| (p.x, p.y))
        };
        if n.warp {
            return Arrival {
                at: at(path.len()),
                dir,
                blocked: contact.is_some_and(|p| blocks_warp(p.hit)),
            };
        }
        let gas = n.gas_emit.is_some();
        let ticks = u16::from(BRUSH_TICKS);
        let release = match n.trigger {
            Some(TriggerKind::Timer { ticks }) => ticks,
            _ => ticks,
        };
        let mut prev = origin;
        let mut pulse = FirstPulse::default();
        for tick in 1..=release.min(ticks) {
            let d = if gas {
                n.range
                    .min(tick.saturating_mul(n.range.div_ceil(ticks).max(10)))
            } else {
                ((u32::from(n.range) * u32::from(tick)) / u32::from(ticks)) as u16
            };
            let end = at(usize::from(d).min(path.len()));
            if let Some(mark) = pulse.along(n, prev, end) {
                return mark;
            }
            prev = end;
        }
        if gas && !n.pulse {
            let start = gas_nozzle(origin, prev, dir, stage, (n.phase_step, n.share));
            prev = ((start.0 + prev.0) / 2, (start.1 + prev.1) / 2);
        }
        let out = if !gas && release > ticks {
            (0, Q14)
        } else {
            dir
        };
        Arrival::release(prev, out)
    }
}
