//! Pixel layers shared by the live world and the practice cavern. All positions
//! are in cells, with positive y down. The match batches these into one mesh.
use bevy::math::Vec2;
use sim::{GasSpecies, Px, Tables, tables::TriggerKind, view::BodyAdornments};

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

fn gas_tint(species: GasSpecies) -> Rgba {
    match species {
        GasSpecies::Miasma => [192, 108, 245, 255],
        GasSpecies::Brine => [166, 233, 77, 255],
        GasSpecies::Ether => [90, 235, 250, 255],
        GasSpecies::Steam => [255, 202, 181, 255],
    }
}

/// Build the projectile around a dark rim and a tinted glass centre. A modifier
/// adds its own moving mark without having to choose a single dominant effect.
pub fn ball(b: BodyAdornments, tables: &Tables, reduced: bool, rect: &mut Rect<'_>) {
    let centre = point(b.at);
    let dir = Vec2::new(b.heading.0 as f32, b.heading.1 as f32).normalize_or(Vec2::X);
    let side = dir.perp();
    let t = f32::from(b.age);
    let radius = (3 + i32::from(b.size_pct.saturating_sub(100)) / 60).min(7);
    let r = radius as f32;
    let tint = if let Some(m) = b.material.and_then(|mat| tables.mat(mat)) {
        let [red, green, blue] = crate::elements::material_colors(&m.name).tip;
        [red, green, blue, 255]
    } else if let Some(g) = b.gas {
        gas_tint(g)
    } else if b.lightning || b.cryo {
        ARC
    } else {
        GOLD
    };
    let shine = if reduced { GOLD } else { HOT };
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
            let p = centre + Vec2::from_angle(angle) * (r + 3. + (angle * 2.).sin());
            let col = if b.vortex && k % 2 == 0 {
                RUNE
            } else {
                b.gas.map_or(INK, gas_tint)
            };
            dot(rect, p, 2, col);
        }
    }
    if b.trail || b.material.is_some() || b.volcano || b.burrowing {
        let count = if b.burrowing { 8 } else { 4 };
        for i in 0..count {
            let age = (t + i as f32 * 3.) % 11.;
            let spread = if i % 2 == 0 { -1. } else { 1. };
            let drift = side * spread * (1. + age * 0.45) + Vec2::Y * age * age * 0.035;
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

    // One scanline per row keeps large fans cheap in the live mesh.
    for y in -radius..=radius {
        let w = ((r + 0.35).powi(2) - (y * y) as f32).sqrt() as i32;
        rect(b.at.x - w, b.at.y + y, w * 2 + 1, 1, INK);
        if w > 0 && y.abs() < radius {
            rect(b.at.x - w + 1, b.at.y + y, w * 2 - 1, 1, tint);
        }
    }
    dot(rect, centre - Vec2::ONE, 1, shine);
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
    if b.cryo || b.homing {
        for sign in [-1., 1.] {
            for i in 0..3 {
                let p = centre + side * sign * (r + i as f32) - dir * i as f32;
                dot(rect, p, 1, if b.cryo { ARC } else { GOLD });
            }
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
    if b.split > 1 || b.trigger.is_some() {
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
pub struct Sweeps(Vec<Sweep>);

struct Sweep {
    from: Vec2,
    to: Vec2,
    width: f32,
    age: f32,
    travel: f32,
}

impl Sweeps {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn push(&mut self, at: Px, to: Px, size: u16) {
        let (from, to) = (point(at), point(to));
        let span = from.distance(to);
        if span >= 8. && self.0.len() < 32 {
            self.0.push(Sweep {
                from,
                to,
                width: f32::from(size).clamp(4., 36.),
                age: 0.,
                travel: (span / 660.).clamp(0.13, 0.32),
            });
        }
    }

    pub fn step(&mut self, seconds: f32) {
        self.0.retain_mut(|s| {
            s.age += seconds;
            s.age < s.travel + 0.16
        });
    }

    pub fn draw(&self, reduced: bool, rect: &mut Rect<'_>) {
        for s in &self.0 {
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
            ball(b, &tables, true, &mut |x, y, w, h, col| {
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
