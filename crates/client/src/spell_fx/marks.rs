//! Small directional details shared by all emitters, in cell coordinates.
use super::*;

/// A sharp gold burst indicates power. Force pushes the pale chevrons
/// farther ahead as levels increase, leaving the element-colored core visible.
pub(super) fn enhancements(
    centre: Vec2,
    dir: Vec2,
    r: f32,
    power: u16,
    force: u16,
    rect: &mut Rect<'_>,
) {
    if power > 100 {
        let levels = ((power - 100) / 20).max(1);
        let strength = levels.min(8) + levels.saturating_sub(8).isqrt();
        let core = if levels > 8 { HOT } else { GOLD };
        for i in 0..4 {
            let ray = Vec2::from_angle(std::f32::consts::FRAC_PI_4 * (2 * i + 1) as f32);
            for k in 0..=strength {
                let d = r + f32::from(k);
                dot(
                    rect,
                    centre + ray * d,
                    if k == 0 { 2 } else { 1 },
                    if k == strength { MAGMA } else { core },
                );
            }
        }
    }
    if force > 100 {
        let levels = ((force - 100) / 20).max(1);
        let bands = levels.min(4) + levels.saturating_sub(4).isqrt();
        for j in 0..bands {
            for i in -3i32..=3 {
                let arrow = centre + dir * (r + 3. + 3. * f32::from(j) - i.abs() as f32 * 0.7);
                dot(rect, arrow + dir.perp() * i as f32, 1, ARC);
            }
        }
    }
}

pub(super) fn pulse(at: Vec2, phase: f32, reduced: bool, rect: &mut Rect<'_>) {
    let r = if reduced { 4. } else { 2. + 4. * phase };
    for k in 0..16 {
        let ray = Vec2::from_angle(std::f32::consts::TAU * k as f32 / 16.);
        dot(rect, at + ray * r, 1, RUNE);
    }
    dot(rect, at, 2, RUBBER);
}

pub(super) fn flight(b: BodyAdornments, centre: Vec2, dir: Vec2, radius: i32, rect: &mut Rect<'_>) {
    let Some(gravity) = b.gravity_pct else { return };
    let r = radius as f32;
    if b.weightless {
        // Twin lifting wings for the floating trajectory.
        for sign in [-1., 1.] {
            for k in 0..=4 {
                dot(
                    rect,
                    centre + Vec2::new(sign * (r + k as f32), -1. - (k / 2) as f32),
                    1,
                    ARC,
                );
            }
        }
    } else if gravity < 30 {
        for k in 1..=12 {
            dot(
                rect,
                centre - dir * (r + k as f32),
                1,
                [255, 222, 124, 230 - k * 14],
            );
        }
    } else {
        // The lob carries a bronze counterweight below the orb.
        rect(b.at.x - 3, b.at.y + radius, 7, 2, BRASS);
        rect(b.at.x - 1, b.at.y + radius + 2, 3, 1, INK);
    }
}

/// Carry frost and electric marks back through the jet, where they can be
/// distinguished from neutral Vapor and Acid even on the smaller testbox.
pub(super) fn gas(b: BodyAdornments, centre: Vec2, reduced: bool, rect: &mut Rect<'_>) {
    if !b.cryo && !b.lightning {
        return;
    }
    let d = centre - point(b.origin);
    let length = d.length();
    if length < 18. {
        return;
    }
    let dir = d / length;
    let phase = if reduced {
        0.
    } else {
        f32::from(b.age % 20) / 20.
    };
    let steps = (length / 18.).clamp(1., 8.) as i32;
    for k in 0..steps {
        let f = (k as f32 + phase) / steps as f32;
        let p =
            centre - dir * (f * (length - 18.)) + dir.perp() * if k % 2 == 0 { -3. } else { 2. };
        if b.cryo {
            rect(p.x as i32 - 2, p.y as i32, 5, 1, [57, 141, 216, 225]);
            rect(p.x as i32, p.y as i32 - 2, 1, 5, [57, 141, 216, 225]);
            dot(rect, p, 1, ARC);
        }
        if b.lightning {
            for i in -4i32..=4 {
                let zig = if i < 0 { i + 3 } else { i - 2 };
                dot(rect, p + dir * i as f32 + dir.perp() * zig as f32, 1, ARC);
            }
        }
    }
}

/// A shape for each Element a Ball can carry, so Balls of similar color differ
/// in outline as well. Fire licks upward and Lava drips. Water trails to a
/// point, Ice is spiked and Snow is lumpy with loose flakes.
pub(super) fn ball(
    name: &str,
    b: BodyAdornments,
    centre: Vec2,
    dir: Vec2,
    radius: i32,
    reduced: bool,
    rect: &mut Rect<'_>,
) {
    const FLAME: [Rgba; 3] = [
        [255, 240, 130, 255],
        [255, 140, 36, 245],
        [214, 52, 20, 220],
    ];
    const CRUST: Rgba = [74, 20, 16, 255];
    const FROST: Rgba = [240, 254, 255, 255];
    let r = radius as f32;
    let t = if reduced { 0. } else { f32::from(b.age) };
    let side = dir.perp();
    match name {
        "Fire" => {
            let length = radius + 6;
            for k in 0..length {
                let f = k as f32 / length as f32;
                let half = ((1. - f) * r).round() as i32;
                let sway = (t * 0.5 - k as f32 * 0.8).sin() * 1.4 * f;
                let row = centre - dir * (r * 0.7 + k as f32) - Vec2::Y * (k as f32 * 0.45);
                for i in -half..=half {
                    let tone = (f * 2.2 + i.abs() as f32 * 0.35).min(2.) as usize;
                    dot(rect, row + side * (i as f32 + sway), 1, FLAME[tone]);
                }
            }
        }
        "Lava" => {
            for (x, y) in [(-0.5, 0.1), (0.35, -0.45), (0.3, 0.5)] {
                dot(rect, centre + Vec2::new(x, y) * r, 2, CRUST);
            }
            for k in 0..3 {
                let fall = (t + 5. * k as f32) % 15.;
                let p =
                    centre - dir * (r * 0.4 + fall * 0.7) + Vec2::new(0., r + fall * fall * 0.055);
                dot(rect, p, 2, [255, 98, 30, 255]);
                dot(rect, p + Vec2::Y * 2., 1, [255, 206, 74, 255]);
                dot(rect, p - Vec2::Y, 1, CRUST);
            }
        }
        "Water" => {
            let length = radius + 5;
            for k in 0..length {
                let half = ((1. - k as f32 / length as f32) * (r - 0.5)).round() as i32;
                let row = centre - dir * (r * 0.7 + k as f32);
                for i in -half..=half {
                    let color = if i == -half {
                        [207, 239, 250, 235]
                    } else {
                        [48, 118, 196, 225]
                    };
                    dot(rect, row + side * i as f32, 1, color);
                }
            }
        }
        "Ice" => {
            for k in 0..6 {
                let ray = Vec2::from_angle(dir.to_angle() + std::f32::consts::FRAC_PI_3 * k as f32);
                let long = if k % 3 == 0 { 5 } else { 4 };
                for i in 0..long {
                    let p = centre + ray * (r + i as f32);
                    dot(rect, p, if i < 2 { 2 } else { 1 }, FROST);
                }
            }
            // One cut facet across the glass.
            for i in -radius + 1..radius {
                dot(
                    rect,
                    centre + Vec2::new(i as f32, -i as f32) * 0.7,
                    1,
                    FROST,
                );
            }
        }
        "Snow" => {
            // Packed lumps over the round body, shaded underneath.
            for k in 0..7 {
                let ray = Vec2::from_angle(std::f32::consts::TAU * k as f32 / 7. + 0.4);
                let p = centre + ray * (r + 0.4);
                let low = ray.y > 0.3;
                dot(
                    rect,
                    p,
                    2,
                    if low { [164, 170, 214, 255] } else { [255; 4] },
                );
            }
            dot(
                rect,
                centre + Vec2::new(0.3, 0.4) * r,
                2,
                [176, 182, 222, 255],
            );
            for k in 0..3 {
                let drift = (t * 0.6 + 6. * k as f32) % 18.;
                let sway = (drift * 0.6 + k as f32 * 2.).sin() * 2.5;
                let p = centre - dir * (r + 3. + drift) + side * sway;
                let flake = [232, 236, 255, 245 - (drift * 8.) as u8];
                rect(p.x as i32 - 1, p.y as i32, 3, 1, flake);
                rect(p.x as i32, p.y as i32 - 1, 1, 3, flake);
            }
        }
        "Gunpowder" => {
            for (x, y) in [(-0.4, -0.2), (0.4, 0.2), (0., 0.55), (0.1, -0.6)] {
                dot(rect, centre + Vec2::new(x, y) * r, 1, [30, 24, 30, 255]);
            }
            // A spitting fuse at the back, then loose grains.
            let fuse = centre - dir * (r + 2.);
            let turn = (t / 3.).floor() * 0.7;
            for k in 0..5 {
                let ray = Vec2::from_angle(std::f32::consts::TAU * k as f32 / 5. + turn);
                for i in 1..=3 {
                    dot(rect, fuse + ray * i as f32, 1, FLAME[(i - 1).min(1)]);
                }
            }
            dot(rect, fuse, 2, HOT);
            for k in 0..5 {
                let lag = 3. + (t + 4. * k as f32) % 14.;
                let p = centre - dir * (r + lag)
                    + side * (((k * 7) % 5) as f32 - 2.)
                    + Vec2::Y * lag * 0.35;
                dot(
                    rect,
                    p,
                    1,
                    if k % 2 == 0 {
                        [255, 176, 74, 255]
                    } else {
                        [150, 134, 144, 255]
                    },
                );
            }
        }
        "Electricity" => {
            let turn = (t / 4.).floor() * 0.9;
            for k in 0..4 {
                let ray = Vec2::from_angle(std::f32::consts::FRAC_PI_2 * k as f32 + 0.4 + turn);
                for i in 0..5 {
                    let zig = if i % 2 == 0 { -1. } else { 1. };
                    dot(
                        rect,
                        centre + ray * (r + i as f32) + ray.perp() * zig,
                        1,
                        if i < 2 { HOT } else { ARC },
                    );
                }
            }
        }
        _ => {}
    }
}

/// A caret for At Peak and a zigzag for On Bounce, beside the colored link
/// that marks every trigger. The two must differ without relying on color.
pub(super) fn trigger(kind: TriggerKind, at: Vec2, rect: &mut Rect<'_>) {
    match kind {
        TriggerKind::Apex => {
            for i in -2i32..=2 {
                let p = at + Vec2::new(i as f32, i.abs() as f32 - 5.);
                dot(rect, p, 1, ARC);
            }
        }
        TriggerKind::OnBounce => {
            for i in -3i32..=3 {
                let p = at + Vec2::new(i as f32, if i % 2 == 0 { 5. } else { 3. });
                dot(rect, p, 1, RUBBER);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Judge outlines alone: which cells are painted, never their color.
    #[test]
    fn similar_balls_differ_in_outline_even_with_reduced_flash() {
        let b = BodyAdornments {
            age: 20,
            ..Default::default()
        };
        for reduced in [false, true] {
            let outline = |name: &str| {
                let mut cells = std::collections::BTreeSet::new();
                let mut mark = |x: i32, y: i32, w: i32, h: i32, _: Rgba| {
                    for yy in y..y + h {
                        for xx in x..x + w {
                            // Outside the shared round body.
                            if (xx - 50).pow(2) + (yy - 50).pow(2) > 16 {
                                cells.insert((xx, yy));
                            }
                        }
                    }
                };
                ball(name, b, Vec2::splat(50.), Vec2::X, 4, reduced, &mut mark);
                cells
            };
            for group in [
                &["Fire", "Lava", "Gunpowder", "Stone"][..],
                &["Water", "Ice", "Snow", "Electricity"],
            ] {
                for (i, a) in group.iter().enumerate() {
                    for b in &group[i + 1..] {
                        let (a_cells, b_cells) = (outline(a), outline(b));
                        let differ = a_cells.symmetric_difference(&b_cells).count();
                        assert!(differ >= 10, "{a} and {b} differ in {differ} cells");
                    }
                }
            }
        }
    }
}
