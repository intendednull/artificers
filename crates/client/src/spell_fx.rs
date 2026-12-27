//! Pixel layers shared by the live world and the practice cavern. All positions
//! are in cells, with positive y down. The match batches these into one mesh.
pub(crate) mod cover;
pub(crate) mod discharge;
mod dye;
pub(crate) mod glass;
mod marks;
pub(crate) mod tracer;
pub(crate) mod travel;
use bevy::math::Vec2;
use sim::{
    ArtificerId, Px, SimEvent, SpellRef, Tables,
    tables::TriggerKind,
    view::{BodyAdornments, EmitterHead},
};

type Rgba = [u8; 4];
pub(crate) type Rect<'a> = dyn FnMut(i32, i32, i32, i32, Rgba) + 'a;
const INK: Rgba = [18, 20, 37, 255];
const BRASS: Rgba = [209, 134, 62, 255];
const GOLD: Rgba = [255, 202, 101, 255];
const HOT: Rgba = [255, 249, 210, 255];
const ARC: Rgba = [125, 242, 255, 255];
const RUBBER: Rgba = [78, 244, 189, 255];
const MAGMA: Rgba = [255, 90, 33, 255];
const RUNE: Rgba = [218, 164, 255, 255];

/// One moving spark per actual purchase. A stencil is part of its parent,
/// and a dormant rune cannot change the look of a cast.
fn cast_sparks(t: &Tables, spell: &SpellRef) -> Vec<Rgba> {
    spell
        .0
        .iter()
        .zip(sim::rune_activity(t, &spell.0))
        .filter_map(|(r, active)| {
            let m = t.modules.get(usize::from(r.module))?;
            if !active || m.id == "stamp_row" {
                return None;
            }
            if let Some(mat) = r.material.and_then(|id| t.mat(id)) {
                let [r, g, b] = crate::elements::material_colors(&mat.name).tip;
                return Some([r, g, b, 255]);
            }
            Some(match m.id.as_str() {
                "explosive" | "power_up" | "volcano" => MAGMA,
                "range_up" | "force_up" | "cooldown_up" => ARC,
                "size_up" | "bounce" | "boomerang" => RUBBER,
                "carry" => RUBBER,
                "warp" => RUNE,
                "dig" | "shatter" => BRASS,
                _ if matches!(m.kind, sim::tables::ModuleKind::Trigger(_)) => RUNE,
                _ => GOLD,
            })
        })
        .skip(1)
        .take(20)
        .collect()
}

fn point(p: Px) -> Vec2 {
    Vec2::new(p.x as f32, p.y as f32)
}

fn dot(rect: &mut Rect<'_>, p: Vec2, size: i32, colour: Rgba) {
    rect(p.x.round() as i32, p.y.round() as i32, size, size, colour);
}

fn ball_radius(b: &BodyAdornments) -> i32 {
    i32::from(sim::enhancement::ball_radius_hundredths(b.size_pct).div_ceil(100))
}

/// Whether the glass of this Ball lies over all of the small orb that every projectile without a
/// drawing of its own gets (`sprites.rs`). It doesn't for the small Balls of a Split, and the glass
/// of a Ball that carries a player is see-through.
pub(crate) fn hides_orb(b: &BodyAdornments) -> bool {
    b.emitter == EmitterHead::Ball && b.carry_from.is_none() && ball_radius(b) >= 4
}

/// Build the projectile around a dark rim and a tinted glass centre. A modifier
/// adds its own moving mark without having to choose a single dominant effect.
/// With `stamp` the glass of a Ball is three stamps of [`glass::image`], else rows.
pub(crate) fn draw_tip(
    b: BodyAdornments,
    tables: &Tables,
    arena: (u16, u16),
    reduced: bool,
    stamp: Option<&mut dyn FnMut(glass::Stamp)>,
    rect: &mut Rect<'_>,
) {
    let centre = point(b.at);
    if let Some(at) = b.carry_from {
        travel::carry(at, b, reduced, rect);
    }
    if b.warp {
        travel::gate(b.at, 0., if reduced { 130 } else { 225 }, rect);
    }
    let dir = Vec2::new(b.heading.0 as f32, b.heading.1 as f32).normalize_or(Vec2::X);
    let side = dir.perp();
    let t = f32::from(b.age);
    let radius = match b.emitter {
        EmitterHead::Ball => ball_radius(&b),
        EmitterHead::Brush | EmitterHead::Liquid => i32::from(b.width / 2).max(2),
        EmitterHead::Gas => i32::from(b.width / 6).clamp(3, 9),
    };
    let r = radius as f32;
    let pigment = b.material.and_then(|mat| tables.mat(mat));
    let gas_color = crate::elements::gas_tip(b, tables)
        .or_else(|| b.gas.map(|g| crate::elements::gas_colors(Some(g), false)))
        .map(|c| {
            let [r, g, b] = c.tip;
            [r, g, b, 255]
        });
    let tint = if let Some(color) = gas_color.filter(|_| b.emitter == EmitterHead::Gas) {
        color
    } else if let Some(m) = pigment {
        let c = crate::elements::material_colors(&m.name);
        // A powder Ball is a grey shell. Its brass is in the fuse and grains.
        let powder = b.emitter == EmitterHead::Ball && m.name == "Gunpowder";
        let [red, green, blue] = if powder { c.ring } else { c.tip };
        [red, green, blue, 255]
    } else if let Some(color) = gas_color {
        color
    } else if b.lightning || b.cryo {
        ARC
    } else {
        GOLD
    };
    let shine = if reduced { GOLD } else { HOT };
    // Separate orbits, side rails and tail marks stay visible when combined.
    if b.range_pct > 100 && !b.planted {
        let length = 6 + (b.range_pct.saturating_sub(100) / 20).min(14);
        for sign in [-1., 1.] {
            for i in 0..length {
                let p = centre - dir * (r + f32::from(i)) + side * sign * (r * 0.68);
                let alpha = 240 - (i * 165 / length) as u8;
                dot(rect, p, 1, [152, 224, 255, alpha]);
            }
        }
    }
    if b.phase_step && b.age < 12 {
        for sign in [-1., 1.] {
            for k in 0..6 {
                let p = centre - dir * (r + 3. + k as f32) + side * sign * (r + 1.);
                dot(rect, p, 1, RUNE);
            }
        }
    }
    if b.duration_pct > 100 && !matches!(b.trigger, Some(TriggerKind::Timer { .. })) {
        let ticks = (b.duration_pct / 100).min(10);
        let angle = if reduced { 0. } else { t * 0.07 };
        for k in 0..ticks {
            let p =
                Vec2::from_angle(angle + std::f32::consts::TAU * f32::from(k) / f32::from(ticks));
            dot(rect, centre + p * (r + 5.), 2, RUNE);
            dot(rect, centre + p * (r + 4.), 1, shine);
        }
    }
    let mut edge = |x, y, w, h, [r, g, b]: [u8; 3]| rect(x, y, w, h, [r, g, b, 220]);
    use crate::phenomena::boundary::Edge;
    Edge::well(b.repulsion).ring(b.at, b.vortex_radius, arena, reduced, &mut edge);
    if b.mine && b.planted {
        let sensor = if b.sensor_armed {
            Edge::Sensor
        } else {
            Edge::Arming
        };
        sensor.ring(b.at, b.range, arena, reduced, &mut edge);
    }
    if b.mine {
        for sign in [-1., 1.] {
            for sign_y in [-1., 1.] {
                let corner = centre + Vec2::new(sign, sign_y) * r;
                dot(rect, corner, 2, INK);
                dot(rect, corner, 1, MAGMA);
            }
        }
    }
    if b.bounces > 0 {
        let stretch = 0.7 * (t * 0.45).sin();
        for k in 0..24 {
            let p = Vec2::from_angle(std::f32::consts::TAU * k as f32 / 24.);
            let shell = dir * p.x * (r + 2. + stretch) + side * p.y * (r + 2. - stretch);
            dot(rect, centre + shell, 1, RUBBER);
        }
    }
    if b.vortex || b.gas.is_some() {
        for k in 0..8 {
            let angle = t * 0.16 + std::f32::consts::FRAC_PI_4 * k as f32;
            let expansion = if b.repulsion && !reduced {
                (t % 12.) / 3.
            } else {
                0.
            };
            let p = centre + Vec2::from_angle(angle) * (r + 3. + (angle * 2.).sin() + expansion);
            let col = if b.repulsion && k % 2 == 0 {
                RUBBER
            } else if b.vortex && k % 2 == 0 {
                RUNE
            } else {
                gas_color.unwrap_or(INK)
            };
            dot(rect, p, 2, col);
        }
    }
    if b.trail || b.material.is_some() || b.volcano || b.burrowing {
        let count = if b.burrowing || b.trail { 8 } else { 4 };
        for i in 0..count {
            let age = (t + i as f32 * 3.) % if b.trail { 19. } else { 11. };
            let spread = if i % 2 == 0 { -1. } else { 1. };
            let gravity = match pigment.map(|m| m.name.as_str()) {
                Some("Fire" | "Lava") => -0.038,
                Some("Acid" | "Slime") => -0.012,
                _ => 0.028,
            };
            let drift = side * spread * (1. + age * 0.31) + Vec2::Y * age * age * gravity;
            let col = if b.burrowing && i % 3 != 0 {
                BRASS
            } else if b.volcano {
                MAGMA
            } else {
                tint
            };
            dot(
                rect,
                centre - dir * (r + age) + drift,
                if age < 4. { 2 } else { 1 },
                col,
            );
        }
    }

    match b.emitter {
        EmitterHead::Ball => {
            // A shaded glass rim, hot glint and deep shadow on the underside.
            let shadow = tint.map(|c| c / 2);
            let clear = |mut c: Rgba| {
                if b.carry_from.is_some() {
                    c[3] = 92;
                }
                c
            };
            let colours = [
                clear(INK),
                clear(tint),
                [shadow[0], shadow[1], shadow[2], 255],
            ];
            match stamp.filter(|_| radius <= glass::LARGEST) {
                Some(stamp) => {
                    for (part, colour) in (0..).zip(colours) {
                        stamp(glass::Stamp {
                            at: (b.at.x - radius, b.at.y - radius),
                            side: 2 * radius + 1,
                            uv: glass::stamp(radius, part),
                            colour,
                        });
                    }
                }
                None => {
                    for y in -radius..=radius {
                        for (span, colour) in glass::row(radius, y).into_iter().zip(colours) {
                            if let Some((from, wide)) = span {
                                rect(b.at.x + from, b.at.y + y, wide, 1, colour);
                            }
                        }
                    }
                }
            }
            dot(
                rect,
                centre - Vec2::ONE * (r * 0.48),
                if radius >= 5 { 2 } else { 1 },
                shine,
            );
            if let Some(m) = pigment {
                marks::ball(&m.name, b, centre, dir, radius, reduced, rect);
            }
        }
        EmitterHead::Gas => {
            marks::gas(b, centre, reduced, rect);
            // Two curling, expanding ribbons on the leading edge of the plume.
            for sign in [-1., 1.] {
                for i in 0..8 {
                    let a = i as f32 * 0.46 + (t * 0.14).sin() * 0.35;
                    let (s, c) = a.sin_cos();
                    let p = centre + side * (sign * (1. + s) * r) - dir * (1. + c) * r;
                    dot(rect, p, if i < 4 { 2 } else { 1 }, tint);
                    if i < 3 {
                        dot(
                            rect,
                            p,
                            1,
                            if reduced { tint } else { [255, 233, 249, 190] },
                        );
                    }
                }
            }
        }
        EmitterHead::Liquid => {
            // Bright lip and loose droplets downstream of the liquid jet.
            for k in -radius..=radius {
                let front = centre + side * k as f32 - dir * (k.abs() / 2) as f32;
                dot(rect, front - dir, 2, tint);
                dot(rect, front, 1, shine);
            }
            for i in 0..3 {
                let age = (t + 4. * i as f32) % 12.;
                dot(
                    rect,
                    centre - dir * age + Vec2::Y * (r + age * age * 0.066),
                    2,
                    tint,
                );
            }
        }
        EmitterHead::Brush => {
            // Dash the actual diameter around the moving nib.
            let marks = radius.max(20);
            for k in 0..marks {
                let p = Vec2::from_angle(std::f32::consts::TAU * k as f32 / marks as f32);
                dot(
                    rect,
                    centre + p * r,
                    1,
                    if k % 5 == 0 { shine } else { INK },
                );
            }
            for i in -3i32..=3 {
                let w = 3 - i.abs();
                rect(b.at.x - w, b.at.y + i, w * 2 + 1, 1, INK);
            }
            for i in -2i32..=2 {
                let w = 2 - i.abs();
                rect(
                    b.at.x - w,
                    b.at.y + i,
                    w * 2 + 1,
                    1,
                    if b.drill { BRASS } else { tint },
                );
            }
            dot(rect, centre, 1, shine);
        }
    }
    marks::flight(b, centre, dir, radius, rect);
    marks::enhancements(centre, dir, r, b.power_pct, b.force_pct, rect);
    if b.impulse_pct > 100 && b.force_pct <= 100 {
        let bands = if b.impulse_pct > 300 { 2 } else { 1 };
        for j in 0..bands {
            for i in -3i32..=3 {
                let front = centre + dir * (r + 2. + 3. * j as f32 - i.abs() as f32 * 0.5);
                dot(
                    rect,
                    front + side * i as f32,
                    1,
                    if j == 0 { GOLD } else { MAGMA },
                );
            }
        }
    }
    if b.returning {
        for i in -2i32..=2 {
            dot(
                rect,
                centre - dir * (r + 6. - i.abs() as f32) + side * i as f32,
                1,
                GOLD,
            );
        }
    }
    if b.echo {
        for i in 1..=3 {
            dot(rect, centre + Vec2::Y * (r + 3. * i as f32), 1, RUNE);
        }
    }
    if b.explosive {
        let half = if !reduced && b.age % 10 < 4 { 2 } else { 1 };
        rect(b.at.x - half, b.at.y - 1, half * 2 + 1, 3, MAGMA);
        dot(rect, centre, 1, shine);
    }
    if b.build {
        rect(b.at.x - 2, b.at.y + 1, 5, 1, BRASS);
        rect(b.at.x - 1, b.at.y, 3, 1, GOLD);
    }
    if b.lightning {
        for i in -4..=4 {
            let offset = if i <= 0 { -1 } else { 1 };
            dot(
                rect,
                centre + Vec2::new((offset - i / 2) as f32, i as f32),
                1,
                ARC,
            );
        }
    }
    if b.cryo {
        for i in 0..6 {
            let p = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_3);
            dot(rect, centre + p * (r + 1.), 1, ARC);
            dot(rect, centre + p * (r + 2.), 1, shine);
        }
    }
    if b.homing {
        for sign in [-1., 1.] {
            for i in 0..3 {
                let p = centre + side * sign * (r + i as f32) - dir * i as f32;
                dot(rect, p, 1, GOLD);
            }
        }
    }
    if b.shatter {
        for sign in [-1., 1.] {
            for k in 0..4 {
                let p = centre + side * sign * (r + k as f32) + dir * (k % 2 + 1) as f32;
                dot(rect, p, 2, if k % 2 == 0 { BRASS } else { MAGMA });
            }
        }
    }
    if let Some(m) = b.transmute.and_then(|mat| tables.mat(mat)) {
        let [red, green, blue] = crate::elements::material_colors(&m.name).tip;
        for i in 0..4 {
            let angle =
                std::f32::consts::FRAC_PI_2 * i as f32 + if reduced { 0.78 } else { t * 0.13 };
            let p = centre + Vec2::from_angle(angle) * (r + 3.);
            dot(rect, p - Vec2::ONE, 3, RUNE);
            dot(rect, p, 2, [red, green, blue, 255]);
        }
    }
    if b.drill {
        // Tapered helical cutting head, seen from the side. The engraved ribs
        // turn faster after contact, even while the body itself is stationary.
        let phase = t * if b.burrowing { 0.95 } else { 0.42 };
        for k in 0..6 {
            let tooth = centre + dir * (r - 1. + k as f32);
            let reach = (5 - k) as f32 * 0.55;
            dot(rect, tooth, 2, BRASS);
            let (s, c) = (phase - k as f32 * 1.3).sin_cos();
            dot(
                rect,
                tooth + side * s * reach,
                2,
                if c > 0. { shine } else { GOLD },
            );
        }
    }
    if b.sticky {
        // Outstretched pads in flight, a flattened band of resin on contact.
        let axis = b.contact.map_or(dir, |(x, y)| {
            Vec2::new(f32::from(x), f32::from(y)).normalize_or(dir)
        });
        let edge = centre + axis * r;
        for i in -3i32..=3 {
            let offset = if b.contact.is_some() {
                0.
            } else {
                (i.abs() - 1) as f32
            };
            let p = edge + axis.perp() * i as f32 + axis * offset;
            dot(rect, p, 2, [245, 98, 147, 255]);
            if i.abs() == 3 {
                dot(rect, p, 1, [255, 217, 224, 255]);
            }
        }
    }
    if b.pulse {
        marks::pulse(centre - dir * (r + 6.), t % 18. / 18., reduced, rect);
    } else if b.split > 1 || b.trigger.is_some() {
        let anchor = centre - dir * (r + 3.);
        let arms = if b.split > 1 { b.split.min(5) } else { 2 };
        let colour = match b.trigger {
            Some(TriggerKind::Timer { .. }) => MAGMA,
            Some(TriggerKind::Apex) => ARC,
            Some(TriggerKind::OnBounce) => RUBBER,
            _ => RUNE,
        };
        dot(rect, anchor, 2, colour);
        for k in 0..arms {
            let d = 2. * f32::from(k) - f32::from(arms - 1);
            dot(rect, anchor - dir * 2. + side * d, 1, colour);
        }
        if let Some(kind) = b.trigger {
            marks::trigger(kind, anchor, rect);
        }
    }
}

/// Short directional glints travel over an already open channel. The visual
/// animation never delays the terrain change or the next emitter.
#[derive(Default)]
pub struct Sweeps {
    cuts: Vec<Sweep>,
    beams: Vec<Beam>,
    recovery: Vec<(Vec2, u8, f32)>,
    sparks: Vec<(Vec2, Vec<Rgba>, f32)>,
    pub dye: dye::Dye,
}

#[derive(Clone, Copy, Default)]
struct LineStyle {
    width: u16,
    tint: Option<Rgba>,
    electric: bool,
    shatter: bool,
    transmute: Option<Rgba>,
    deposit: Option<Rgba>,
    force: u16,
    power: u16,
    pulse: bool,
}

impl LineStyle {
    fn from_flash(t: &Tables, flash: sim::view::LineFlash) -> Self {
        let tint = |id| {
            t.mat(id).map(|m| {
                let [r, g, b] = crate::elements::material_colors(&m.name).tip;
                [r, g, b, 255]
            })
        };
        Self {
            width: flash.width,
            tint: flash
                .ink
                .or(flash.transmute)
                .or(flash.deposit)
                .and_then(tint),
            electric: flash.lightning,
            shatter: flash.shatter,
            transmute: flash.transmute.and_then(tint),
            deposit: flash.deposit.and_then(tint),
            force: flash.force_pct.saturating_sub(100),
            power: flash.power_pct.saturating_sub(100),
            pulse: flash.pulse,
        }
    }
}

struct Beam {
    from: Vec2,
    to: Vec2,
    age: f32,
    style: LineStyle,
}

struct Sweep {
    from: Vec2,
    to: Vec2,
    width: f32,
    age: f32,
    travel: f32,
}

impl Sweeps {
    pub fn clear(&mut self) {
        self.cuts.clear();
        self.beams.clear();
        self.recovery.clear();
        self.sparks.clear();
        self.dye.clear();
    }

    /// Instantaneous beams have no BodyView. Match spawn and impact by ID
    /// within one simulation tick so a late frame cannot join unrelated rays.
    pub fn observe<'a>(
        &mut self,
        events: &[SimEvent],
        t: &Tables,
        line: impl Fn(sim::BodyId) -> Option<sim::view::LineFlash>,
        spell: impl Fn(ArtificerId, u8) -> Option<&'a SpellRef>,
    ) {
        let mut births = Vec::new();
        let mut recovery = 0;
        let mut sparks = Vec::new();
        for event in events {
            match *event {
                SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    sparks = spell(artificer, slot)
                        .map(|s| cast_sparks(t, s))
                        .unwrap_or_default();
                    recovery = spell(artificer, slot).map_or(0, |spell| {
                        spell
                            .0
                            .iter()
                            .zip(sim::rune_activity(t, &spell.0))
                            .filter(|(r, active)| {
                                *active && t.modules[usize::from(r.module)].id == "cooldown_up"
                            })
                            .take(5)
                            .count() as u8
                    });
                }
                SimEvent::BodySpawned { body, at } => {
                    if !sparks.is_empty() && self.sparks.len() < 16 {
                        self.sparks
                            .push((point(at), std::mem::take(&mut sparks), 0.));
                    }
                    if recovery > 0 && self.recovery.len() < 16 {
                        self.recovery.push((point(at), recovery, 0.));
                        recovery = 0;
                    }
                    if births.len() < 64 {
                        let style = line(body)
                            .map(|flash| LineStyle::from_flash(t, flash))
                            .unwrap_or_default();
                        births.push((body, point(at), style));
                    }
                }
                SimEvent::Impact { body, at, .. } if self.beams.len() < 32 => {
                    if let Some(&(_, from, style)) = births.iter().find(|(id, _, _)| *id == body) {
                        let to = point(at);
                        if from.distance(to) >= 13. {
                            self.beams.push(Beam {
                                from,
                                to,
                                age: 0.,
                                style,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn push(&mut self, at: Px, to: Px, size: u16) {
        let (from, to) = (point(at), point(to));
        let span = from.distance(to);
        if span >= 8. && self.cuts.len() < 32 {
            self.cuts.push(Sweep {
                from,
                to,
                width: f32::from(size).max(4.),
                age: 0.,
                travel: (span / 660.).clamp(0.13, 0.32),
            });
        }
    }

    pub fn step(&mut self, seconds: f32) {
        self.sparks.retain_mut(|(_, _, age)| {
            *age += seconds;
            *age < 0.32
        });
        self.beams.retain_mut(|b| {
            b.age += seconds;
            b.age < 0.25
        });
        self.recovery.retain_mut(|(_, _, age)| {
            *age += seconds;
            *age < 0.35
        });
        self.cuts.retain_mut(|s| {
            s.age += seconds;
            s.age < s.travel + 0.16
        });
    }

    pub fn draw(&self, reduced: bool, rect: &mut Rect<'_>) {
        for (origin, sparks, age) in &self.sparks {
            let p = *age / 0.32;
            for (i, &color) in sparks.iter().enumerate() {
                let offset = std::f32::consts::TAU * (i as f32 + 0.25) / sparks.len() as f32;
                let turn = if reduced {
                    0.
                } else if i % 2 == 0 {
                    p
                } else {
                    -p
                };
                let d = Vec2::from_angle(offset + turn);
                let radius = 6. + p * (2. - p) * (7. + (i % 4) as f32 + sparks.len() as f32 * 0.42);
                let mut c = color;
                c[3] = ((1. - p) * if reduced { 108. } else { 215. }) as u8;
                dot(rect, *origin + d * radius, if reduced { 1 } else { 2 }, c);
                c[3] /= 2;
                dot(rect, *origin + d * (radius - 2.), 1, c);
            }
        }
        for b in &self.beams {
            let delta = b.to - b.from;
            let side = delta.normalize_or(Vec2::X).perp();
            let steps = delta.length().ceil().min(512.) as i32;
            let mut tint = b
                .style
                .tint
                .unwrap_or(if b.style.electric { ARC } else { GOLD });
            tint[3] = ((1. - b.age * 4.) * if reduced { 110. } else { 225. }) as u8;
            let width = f32::from(b.style.width.max(4)) * 0.5;
            marks::enhancements(
                b.to,
                delta.normalize_or(Vec2::X),
                width,
                100 + b.style.power,
                100 + b.style.force,
                rect,
            );
            if b.style.pulse {
                marks::pulse(b.to, b.age * 4., reduced, rect);
            }
            if let Some(mut material) = b.style.deposit {
                // Four short corners frame the stamp anchor. The core
                // retains the ink color even when the stamp is different.
                material[3] = tint[3];
                let arm = width.clamp(5., 12.) * (1.3 - b.age);
                for x in [-1., 1.] {
                    for y in [-1., 1.] {
                        let p = b.to + Vec2::new(x, y) * arm;
                        for k in 0..4 {
                            dot(rect, p - Vec2::X * x * k as f32, 1, material);
                            dot(rect, p - Vec2::Y * y * k as f32, 1, material);
                        }
                    }
                }
            }
            for i in 0..=steps {
                let f = i as f32 / steps.max(1) as f32;
                let p = b.from + delta * f;
                let zig = if b.style.electric {
                    2.0 - ((i % 8) - 4).abs() as f32
                } else {
                    0.
                };
                if i > 6 {
                    dot(rect, p + side * zig, if steps > 200 { 2 } else { 1 }, tint);
                }
                if i % 4 == 0 && i > 5 {
                    let mut col = b
                        .style
                        .transmute
                        .map_or(tint, |color| if i % 8 == 0 { color } else { RUNE });
                    col[3] = tint[3];
                    for sign in [-1., 1.] {
                        let edge = p + side
                            * sign
                            * (width + if b.style.shatter { (i % 7) as f32 } else { 0. });
                        dot(rect, edge, if b.style.shatter { 2 } else { 1 }, col);
                    }
                }
            }
        }
        for &(origin, levels, age) in &self.recovery {
            // The broken cyan rings close back towards the focus as it recovers.
            let phase = age / 0.35;
            let arcs = levels + 1;
            for k in 0..arcs {
                let angle = std::f32::consts::TAU * f32::from(k) / f32::from(arcs);
                for i in 0..11 {
                    let p = Vec2::from_angle(angle + (i as f32 - 5.) * 0.12 + phase * 1.2);
                    let col = [
                        60,
                        245,
                        216,
                        ((1. - phase) * if reduced { 130. } else { 225. }) as u8,
                    ];
                    dot(
                        rect,
                        origin + p * (18. - phase * 11.),
                        if i >= 8 { 2 } else { 1 },
                        col,
                    );
                }
            }
        }
        for s in &self.cuts {
            let dir = (s.to - s.from).normalize_or(Vec2::X);
            let side = dir.perp();
            let radius = s.width * 0.5;
            let progress = (s.age / s.travel).min(1.);
            let head = s.from.lerp(s.to, progress);
            if progress < 1. {
                for k in 0..=s.width as i32 {
                    let offset = k as f32 - radius;
                    let edge = head + side * offset - dir * offset.abs() * 0.65;
                    dot(
                        rect,
                        edge,
                        if reduced { 1 } else { 2 },
                        if reduced { BRASS } else { HOT },
                    );
                    dot(rect, edge - dir * 3., 1, GOLD);
                }
            }
            for k in 0..20 {
                let fraction = k as f32 / 20.;
                let age = s.age - fraction * s.travel;
                if !(0.0..0.16).contains(&age) {
                    continue;
                }
                let sign = if k % 2 == 0 { -1. } else { 1. };
                let chip = s.from.lerp(s.to, fraction)
                    + side * sign * (radius + age * (60. + (k % 4) as f32 * 22.))
                    - dir * age * 48.
                    + Vec2::Y * age * age * 260.;
                dot(
                    rect,
                    chip,
                    if age < 0.07 { 2 } else { 1 },
                    if reduced || k % 3 > 0 { BRASS } else { GOLD },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_and_fused_lines_keep_their_own_width_color_and_marks() {
        use sim::{Act, Level, MatchInit, MatchMode, Sim, TickInput, WindPreset};
        let data = crate::scene::GameData::load().unwrap();
        let t = &data.tables;
        let mut init = MatchInit::duel(33, t);
        init.config.mode = MatchMode::Sandbox;
        init.config.wind = WindPreset::Calm;
        init.level = Level::flat(512, 288);
        init.level.spawns = vec![(32, 180)];
        init.seats.truncate(1);
        let book = &mut init.seats[0].spellbook;
        for slot in book.spells.iter_mut().chain(&mut book.ultimates) {
            slot.0.clear();
        }
        let spell = content::starter::recipe(t, 0,
            "line element:Water line element:Oil size_up force_up short_fuse line element:Acid size_up size_up power_up"
        ).unwrap();
        book.spells[0] = spell.clone();
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let mut sweeps = Sweeps::default();
        let mut styles = vec![];
        for tick in 0..40 {
            let mut events = vec![];
            sim.tick(
                TickInput {
                    act: (tick == 0).then_some(Act::Cast {
                        slot: 0,
                        power: 100,
                    }),
                    ..Default::default()
                },
                &mut events,
            );
            sweeps.observe(
                &events,
                t,
                |id| sim.recent_lines().find(|l| l.body == id),
                |_, _| Some(&spell),
            );
            styles.extend(sweeps.beams.drain(..).map(|b| b.style));
            if tick == 0 {
                assert_eq!(styles.len(), 2);
                let mut restored = Sim::restore(t.clone(), &sim.snapshot()).unwrap();
                assert_eq!(restored.recent_lines().count(), 0);
                assert_eq!(sim.state_hash(), restored.state_hash());
                sim = restored;
            }
        }
        assert_eq!(styles.len(), 3);
        for (style, (name, width, force, power)) in
            styles
                .iter()
                .zip([("Water", 8, 0, 0), ("Oil", 9, 20, 0), ("Acid", 11, 0, 20)])
        {
            let [r, g, b] = crate::elements::material_colors(name).tip;
            assert_eq!(style.tint, Some([r, g, b, 255]));
            assert_eq!(
                (style.width, style.force, style.power),
                (width, force, power)
            );
        }
    }

    #[test]
    fn launch_sparks_follow_active_components_not_stencil_bytes_or_idle_runes() {
        let data = crate::scene::GameData::load().unwrap();
        let sparks = |text| {
            cast_sparks(
                &data.tables,
                &content::starter::recipe(&data.tables, 0, text).unwrap(),
            )
        };
        assert!(sparks("gas bounce").is_empty());
        assert_eq!(
            sparks("ball create_terrain:Ice"),
            sparks("ball create_terrain:Ice~1818181818181818")
        );
        assert_eq!(sparks("ball bounce power_up force_up").len(), 3);
        assert_eq!(sparks(&format!("ball {}", "bounce ".repeat(24))).len(), 20);
    }

    #[test]
    fn spin_and_component_marks_remain_visible_with_reduced_flash() {
        let tables = Tables::minimal();
        let pixels = |b| {
            let mut out = Vec::new();
            draw_tip(
                b,
                &tables,
                (160, 120),
                true,
                None,
                &mut |x, y, w, h, col| out.push((x, y, w, h, col)),
            );
            out
        };
        let base = BodyAdornments {
            heading: (256, 0),
            ..Default::default()
        };
        let rich = BodyAdornments {
            drill: true,
            burrowing: true,
            bounces: 3,
            split: 2,
            explosive: true,
            ..base
        };
        let a = pixels(rich);
        assert!(a.len() > pixels(base).len());
        for color in [RUBBER, RUNE, MAGMA, BRASS] {
            assert!(a.iter().any(|p| p.4 == color));
        }
        assert!(!a.iter().any(|p| p.4 == HOT));
        assert_ne!(a, pixels(BodyAdornments { age: 2, ..rich }));
    }

    #[derive(Clone, Copy, PartialEq)]
    enum How {
        /// The glass row by row.
        Rows,
        Stamps,
        /// Stamps, without the marks that are completely covered, as the match draws them.
        Seen,
    }

    /// Draws `balls` over each other on a small world, as the renderer does, and counts the quads.
    /// There is a margin around the world, as for a camera at its edge.
    fn paint(balls: &[BodyAdornments], tables: &Tables, how: How) -> (Vec<[u32; 3]>, usize) {
        const ARENA: (u16, u16) = (160, 120);
        const EDGE: i32 = 24;
        const W: i32 = 160 + 2 * EDGE;
        const H: i32 = 120 + 2 * EDGE;
        let texture = glass::image();
        let texels = texture.data.as_ref().unwrap();
        let wide = texture.width() as usize;
        let mut world = vec![[90_000u32, 40_000, 160_000]; (W * H) as usize];
        let mut marks = Vec::new();
        if how == How::Seen {
            cover::Cover::default().draw(
                ARENA,
                |tips| tips.extend(balls),
                |tip, stamp, rect| draw_tip(tip, tables, ARENA, false, Some(stamp), rect),
                |mark| marks.push(*mark),
            );
        } else {
            let all = std::cell::RefCell::new(&mut marks);
            let mut stamp = |s: glass::Stamp| {
                all.borrow_mut().push(cover::Mark {
                    at: s.at,
                    size: (s.side, s.side),
                    colour: s.colour,
                    uv: Some(s.uv),
                });
            };
            for b in balls {
                draw_tip(
                    *b,
                    tables,
                    ARENA,
                    false,
                    (how == How::Stamps).then_some(&mut stamp as &mut dyn FnMut(glass::Stamp)),
                    &mut |x, y, w, h, colour| {
                        all.borrow_mut().push(cover::Mark {
                            at: (x, y),
                            size: (w, h),
                            colour,
                            uv: None,
                        });
                    },
                );
            }
        }
        for m in &marks {
            for y in 0..m.size.1 {
                for x in 0..m.size.0 {
                    if let Some(uv) = m.uv {
                        // The texel at the middle of this cell, as the sampler finds it.
                        let at = |from: f32, to: f32, k: i32, size: u32| {
                            let t = (k as f32 + 0.5) / m.size.0 as f32;
                            ((from + (to - from) * t) * size as f32) as usize
                        };
                        let u = at(uv[0], uv[2], x, texture.width());
                        let v = at(uv[1], uv[3], y, texture.height());
                        if texels[(v * wide + u) * 4 + 3] == 0 {
                            continue;
                        }
                    }
                    let (x, y) = (m.at.0 + x + EDGE, m.at.1 + y + EDGE);
                    if (0..W).contains(&x) && (0..H).contains(&y) {
                        let old = &mut world[(y * W + x) as usize];
                        let a = u32::from(m.colour[3]);
                        for (old, new) in old.iter_mut().zip(m.colour) {
                            *old = (u32::from(new) * 1_000 * a + *old * (255 - a)) / 255;
                        }
                    }
                }
            }
        }
        (world, marks.len())
    }

    #[test]
    fn balls_from_stamps_have_the_same_pixels_as_balls_from_rows() {
        let tables = crate::scene::GameData::load().unwrap().tables;
        let mats = [None, Some(sim::MatId(3)), Some(sim::MatId(7))];
        for level in 0..60u16 {
            let ball = |x, y, k: u16| BodyAdornments {
                at: Px { x, y },
                heading: (256 - i32::from(k) * 70, i32::from(level) * 9 - 200),
                size_pct: 100 + level * 20,
                age: level + k,
                bounces: (k % 2) as u8 * 3,
                explosive: k.is_multiple_of(3),
                split: k as u8,
                trail: k == 2,
                trigger: Some(TriggerKind::OnBounce),
                material: mats[usize::from(k % 3)],
                carry_from: (k == 3).then_some(Px { x: 20, y: 100 }),
                ..Default::default()
            };
            // Overlapping, and one over the edge of the world.
            let balls = [
                ball(60, 50, 0),
                ball(66, 54, 1),
                ball(71, 47, 2),
                ball(58, 60, 3),
                ball(1, 118, 4),
            ];
            let (rows, many) = paint(&balls, &tables, How::Rows);
            let (stamps, few) = paint(&balls, &tables, How::Stamps);
            let (seen, fewest) = paint(&balls, &tables, How::Seen);
            assert!(rows == stamps, "size level {level}");
            assert!(rows == seen, "size level {level}, only what can be seen");
            assert!(
                fewest < few && few <= many,
                "size level {level}: {fewest} of {few} of {many} quads"
            );
        }
    }

    /// The balls of the cascade benchmark (`harness::cascade`): the plain one has the normal
    /// size and the blasting one has twenty levels of Size.
    #[test]
    fn a_ball_takes_few_quads_however_large_it_is() {
        let tables = Tables::minimal();
        let quads = |size_pct, how| {
            let ball = BodyAdornments {
                at: Px { x: 80, y: 60 },
                heading: (256, 0),
                size_pct,
                bounces: 9,
                split: 5,
                explosive: size_pct > 100,
                trigger: Some(TriggerKind::OnBounce),
                ..Default::default()
            };
            paint(&[ball], &tables, how).1
        };
        let table = [100, 500].map(|size| (quads(size, How::Rows), quads(size, How::Stamps)));
        eprintln!("quads of a ball by rows and by stamps, normal and large: {table:?}");
        for (rows, stamps) in table {
            assert!(stamps <= 48 && stamps < rows, "{table:?}");
        }
    }

    /// 600 Balls with a wide Repulsion field, close together: the most that one frame can have to
    /// draw. All of them took 84,000 rectangles.
    #[test]
    fn a_crowd_of_balls_takes_no_more_quads_than_can_be_seen() {
        let tables = Tables::minimal();
        let crowd: Vec<_> = (0..600)
            .map(|k| BodyAdornments {
                at: Px {
                    x: 70 + k * 7 % 23,
                    y: 50 + k * 5 % 19,
                },
                heading: (256 - k % 512, k * 11 % 512 - 256),
                size_pct: 240,
                bounces: 9,
                split: 5,
                repulsion: true,
                vortex_radius: 60,
                explosive: true,
                trigger: Some(TriggerKind::OnBounce),
                ..Default::default()
            })
            .collect();
        let (all, many) = paint(&crowd, &tables, How::Stamps);
        let (seen, few) = paint(&crowd, &tables, How::Seen);
        eprintln!("quads of a crowd: {many}, of them seen: {few}");
        // The colours are in thousandths of a step.
        let off = all.iter().flatten().zip(seen.iter().flatten());
        let off = off.map(|(a, b)| a.abs_diff(*b)).max().unwrap();
        assert!(off < 100, "{off} thousandths of a colour step");
        assert!(many > 60_000 && few < many / 4, "{few} of {many}");
    }

    #[test]
    fn cutting_edge_travels_down_the_bore_and_disappears() {
        let mut sweeps = Sweeps::default();
        sweeps.push(Px { x: 5, y: 2 }, Px { x: 5, y: 152 }, 14);
        let head = |sweeps: &Sweeps| {
            let mut furthest = None;
            sweeps.draw(false, &mut |_, y, _, _, col| {
                if col == HOT {
                    furthest = Some(furthest.map_or(y, |prev: i32| prev.max(y)));
                }
            });
            furthest
        };
        assert_eq!(head(&sweeps), Some(2));
        sweeps.step(0.12);
        assert!(head(&sweeps).is_some_and(|y| (70..90).contains(&y)));
        sweeps.step(0.4);
        sweeps.draw(false, &mut |_, _, _, _, _| panic!("expired bore"));
    }
}
