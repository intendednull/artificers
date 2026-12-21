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
