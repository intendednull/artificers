//! Pixel layers shared by the live world and the practice cavern. All positions
//! are in cells, with positive y down. The match batches these into one mesh.
mod marks;
use bevy::math::Vec2;
use sim::{
    ArtificerId, Px, SimEvent, SpellRef, Tables,
    tables::TriggerKind,
    view::{BodyAdornments, EmitterHead},
};

type Rgba = [u8; 4];
type Rect<'a> = dyn FnMut(i32, i32, i32, i32, Rgba) + 'a;
const INK: Rgba = [18, 20, 37, 255];
const BRASS: Rgba = [209, 134, 62, 255];
const GOLD: Rgba = [255, 202, 101, 255];
const HOT: Rgba = [255, 249, 210, 255];
const ARC: Rgba = [125, 242, 255, 255];
const RUBBER: Rgba = [78, 244, 189, 255];
const MAGMA: Rgba = [255, 90, 33, 255];
const RUNE: Rgba = [218, 164, 255, 255];

fn point(p: Px) -> Vec2 {
    Vec2::new(p.x as f32, p.y as f32)
}

fn dot(rect: &mut Rect<'_>, p: Vec2, size: i32, colour: Rgba) {
    rect(p.x.round() as i32, p.y.round() as i32, size, size, colour);
}

/// Build the projectile around a dark rim and a tinted glass centre. A modifier
/// adds its own moving mark without having to choose a single dominant effect.
pub fn draw_tip(b: BodyAdornments, tables: &Tables, reduced: bool, rect: &mut Rect<'_>) {
    let centre = point(b.at);
    let dir = Vec2::new(b.heading.0 as f32, b.heading.1 as f32).normalize_or(Vec2::X);
    let side = dir.perp();
    let t = f32::from(b.age);
    let radius = match b.emitter {
        EmitterHead::Ball => (3 + i32::from(b.size_pct.saturating_sub(100).div_ceil(30))).min(9),
        EmitterHead::Brush | EmitterHead::Liquid => i32::from(b.width / 2).clamp(2, 16),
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
        let [red, green, blue] = crate::elements::material_colors(&m.name).tip;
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
    if b.duration_pct > 100 {
        let ticks = (b.duration_pct / 100).min(10);
        let angle = if reduced { 0. } else { t * 0.07 };
        for k in 0..ticks {
            let p =
                Vec2::from_angle(angle + std::f32::consts::TAU * f32::from(k) / f32::from(ticks));
            dot(rect, centre + p * (r + 5.), 2, RUNE);
            dot(rect, centre + p * (r + 4.), 1, shine);
        }
    }
    if b.mine {
        for sign in [-1., 1.] {
            for sign_y in [-1., 1.] {
                let corner = centre + Vec2::new(sign, sign_y) * r;
                dot(rect, corner, 2, INK);
                dot(rect, corner, 1, MAGMA);
            }
        }
        if b.planted {
            // Draw only short marks at the actual sensing radius.
            for i in 0..24 {
                let p = Vec2::from_angle(std::f32::consts::TAU * i as f32 / 24.);
                dot(
                    rect,
                    centre + p * f32::from(b.range),
                    1,
                    [255, 119, 75, 178],
                );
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
            for y in -radius..=radius {
                let w = ((r + 0.35).powi(2) - (y * y) as f32).sqrt() as i32;
                rect(b.at.x - w, b.at.y + y, w * 2 + 1, 1, INK);
                if w > 0 && y.abs() < radius {
                    rect(b.at.x - w + 1, b.at.y + y, w * 2 - 1, 1, tint);
                    let dark = [shadow[0], shadow[1], shadow[2], 255];
                    let rim = (1 + y).clamp(1, 2 * w - 1);
                    rect(b.at.x + w - rim, b.at.y + y, rim, 1, dark);
                }
            }
            dot(
                rect,
                centre - Vec2::ONE * (r * 0.48),
                if radius >= 5 { 2 } else { 1 },
                shine,
            );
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
            for k in 0..20 {
                let p = Vec2::from_angle(std::f32::consts::TAU * k as f32 / 20.);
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
    }
}

/// Short directional glints travel over an already open channel. The visual
/// animation never delays the terrain change or the next emitter.
#[derive(Default)]
pub struct Sweeps {
    cuts: Vec<Sweep>,
    beams: Vec<Beam>,
    recovery: Vec<(Vec2, u8, f32)>,
}

#[derive(Clone, Copy, Default)]
struct LineStyle {
    width: u16,
    tint: Option<Rgba>,
    electric: bool,
    shatter: bool,
    transmute: bool,
    force: u16,
    power: u16,
    pulse: bool,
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
    }

    /// Instantaneous beams have no BodyView. Match spawn and impact by ID
    /// within one simulation tick so a late frame cannot join unrelated rays.
    pub fn observe<'a>(
        &mut self,
        events: &[SimEvent],
        t: &Tables,
        spell: impl Fn(ArtificerId, u8) -> Option<&'a SpellRef>,
    ) {
        let mut births = Vec::new();
        let mut recovery = 0;
        let mut style = LineStyle::default();
        for event in events {
            match *event {
                SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    recovery = 0;
                    style = LineStyle::default();
                    let Some(spell) = spell(artificer, slot) else {
                        continue;
                    };
                    let targets = sim::rune_targets(t, &spell.0);
                    let line = spell.0.iter().position(|r| {
                        t.modules
                            .get(usize::from(r.module))
                            .is_some_and(|m| m.id == "line")
                    });
                    let active = sim::rune_activity(t, &spell.0);
                    for ((r, target), enabled) in spell.0.iter().zip(targets).zip(active) {
                        if !enabled {
                            continue;
                        }
                        let Some(m) = t.modules.get(usize::from(r.module)) else {
                            continue;
                        };
                        if m.id == "cooldown_up" && target.is_some() {
                            recovery = (recovery + 1).min(5);
                        }
                        if line.is_none() || target.map(usize::from) != line {
                            continue;
                        }
                        match m.id.as_str() {
                            "element" | "transmute" | "create_terrain" => {
                                style.transmute |= m.id == "transmute";
                                if let Some(mat) = r.material.and_then(|id| t.mat(id)) {
                                    style.electric |= mat.name == "Electricity";
                                    let [r, g, b] = crate::elements::material_colors(&mat.name).tip;
                                    style.tint = Some([r, g, b, 255]);
                                }
                            }
                            "lightning" => style.electric = true,
                            "force_up" => style.force += 20,
                            "power_up" => style.power += 20,
                            "pulse" => style.pulse = true,
                            "shatter" => style.shatter = true,
                            _ => {}
                        }
                    }
                    if line.is_some()
                        && let Some((r, stats, _, _)) = sim::opening_shot(t, &spell.0)
                        && t.modules[usize::from(r.module)].id == "line"
                    {
                        style.width = stats.width;
                    }
                }
                SimEvent::BodySpawned { body, at } => {
                    if recovery > 0 && self.recovery.len() < 16 {
                        self.recovery.push((point(at), recovery, 0.));
                        recovery = 0;
                    }
                    if births.len() < 64 {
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
                width: f32::from(size).clamp(4., 36.),
                age: 0.,
                travel: (span / 660.).clamp(0.13, 0.32),
            });
        }
    }

    pub fn step(&mut self, seconds: f32) {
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
                    let col = if b.style.transmute {
                        [RUNE[0], RUNE[1], RUNE[2], tint[3]]
                    } else {
                        tint
                    };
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
    fn spin_and_component_marks_remain_visible_with_reduced_flash() {
        let tables = Tables::minimal();
        let pixels = |b| {
            let mut out = Vec::new();
            draw_tip(b, &tables, true, &mut |x, y, w, h, col| {
                out.push((x, y, w, h, col))
            });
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
