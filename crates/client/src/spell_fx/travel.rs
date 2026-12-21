//! Carry links, Warp guides and actual arrivals in both arena renderers.
//! All endpoints come from the sim. The ghost is one Artificer hitbox.
use super::{Px, Rect, Vec2, dot, point};
use sim::view::WarpLanding;

const MINT: [u8; 4] = [119, 255, 207, 244];
const IRIS: [u8; 4] = [196, 153, 255, 244];
const ROSE: [u8; 4] = [255, 116, 95, 255];
const DARK: [u8; 4] = [24, 19, 40, 225];

fn limit(at: Px, size: (u16, u16)) -> Px {
    Px {
        x: at.x.clamp(6, (i32::from(size.0) - 7).max(6)),
        y: at.y.clamp(6, (i32::from(size.1) - 7).max(6)),
    }
}

pub(crate) fn guide(landing: WarpLanding, size: (u16, u16), quiet: bool, rect: &mut Rect<'_>) {
    if let Some(Px { x, y }) = landing.centre {
        let rim = if quiet { [116, 189, 173, 220] } else { MINT };
        let glass = [56, 208, 181, 93];
        // A hood, shoulders and a cut-away cloak, with two separate boots
        // at the exact supporting row. Keep the interior translucent.
        for (j, span) in [2, 3, 3, 3, 3, 2, 3, 4, 4, 3, 3, 4].into_iter().enumerate() {
            let py = y - 7 + j as i32;
            rect(x - span - 1, py, span * 2 + 2, 1, [12, 21, 36, 110]);
            rect(x - span, py, span * 2, 1, if j == 0 { rim } else { glass });
            rect(x - span, py, 1, 1, rim);
            rect(x + span - 1, py, 1, 1, rim);
        }
        rect(x - 2, y - 4, 4, 1, rim);
        for dx in [-3, 1] {
            rect(x + dx, y + 5, 2, 2, rim);
        }
        rect(x - 5, y + 7, 10, 1, DARK);
        rect(x - 4, y + 7, 8, 1, rim);
    } else {
        let Px { x, y } = limit(landing.target, size);
        let col = if quiet { [210, 143, 112, 230] } else { ROSE };
        for i in -4i32..=4 {
            let dy = 4 - i.abs();
            for side in [-1, 1] {
                rect(x + i - 1, y + dy * side - 1, 3, 3, DARK);
            }
        }
        for i in -4i32..=4 {
            for side in [-1, 1] {
                rect(x + i, y + (4 - i.abs()) * side, 1, 1, col);
            }
        }
        for i in -5..=5 {
            rect(x + i - 1, y - i - 1, 3, 3, DARK);
        }
        for i in -5..=5 {
            rect(x + i, y - i, 1, 1, col);
        }
    }
}

/// Ride and Dash travel with the body. Lift and Recoil point in the
/// direction the caster is actually being accelerated.
pub(crate) fn carry(at: Px, b: sim::view::BodyAdornments, quiet: bool, rect: &mut Rect<'_>) {
    use sim::view::EmitterHead::*;
    let centre = point(at);
    let aim = Vec2::new(b.heading.0 as f32, b.heading.1 as f32).normalize_or(Vec2::X);
    let dir = match b.emitter {
        Gas => Vec2::NEG_Y,
        Liquid => -aim,
        _ => aim,
    };
    let phase = if quiet {
        0.
    } else {
        f32::from(b.age % 10) / 10.
    };
    for sign in [-1., 1.] {
        let wing = dir.perp() * sign;
        match b.emitter {
            Gas | Liquid => {
                for k in -2_i32..=2 {
                    let p =
                        centre + wing * (7. + k as f32) + dir * (6. + phase * 5. - k.abs() as f32);
                    dot(rect, p - Vec2::ONE, 3, DARK);
                }
                for k in -2_i32..=2 {
                    let p =
                        centre + wing * (7. + k as f32) + dir * (6. + phase * 5. - k.abs() as f32);
                    dot(rect, p, 1, MINT);
                }
            }
            Ball | Brush => {
                for k in 0..9 {
                    let t = k as f32;
                    let wide = if b.emitter == Ball {
                        7. + (t * 0.36).sin() * 2.
                    } else {
                        7.
                    };
                    dot(
                        rect,
                        centre + wing * wide - dir * (t * 1.5 + phase * 3. - 2.),
                        1,
                        [119, 255, 207, 245 - 20 * k],
                    );
                }
            }
        }
    }
}

/// Alternating links make the tether distinct from the dotted aim arc.
pub(crate) fn tether(from: Px, to: Px, rect: &mut Rect<'_>) {
    let a = point(from);
    let b = point(to);
    let axis = (b - a).normalize_or(Vec2::X);
    let n = ((b - a).length() as usize / 4).min(160);
    for i in 1..n {
        let p = a.lerp(b, i as f32 / n as f32);
        dot(rect, p - Vec2::ONE, 3, DARK);
        dot(rect, p, 1, MINT);
        if i % 2 == 0 {
            dot(rect, p + axis.perp(), 1, MINT);
        }
    }
    for s in [-1, 1] {
        rect(to.x + 3 * s, to.y - 2, 1, 5, MINT);
        rect(to.x - 2, to.y + 3 * s, 5, 1, MINT);
    }
}

pub(crate) fn gate(at: Px, phase: f32, alpha: u8, rect: &mut Rect<'_>) {
    for side in [-1., 1.] {
        for i in -5i32..=5 {
            let p = point(at)
                + Vec2::new(
                    side * (5. + phase * 4. - i.abs() as f32 * 0.5),
                    i as f32 * 1.55,
                );
            dot(
                rect,
                p,
                if i.abs() == 5 { 2 } else { 1 },
                [IRIS[0], IRIS[1], IRIS[2], alpha],
            );
        }
    }
}

pub(crate) fn arrival(
    from: Px,
    landing: WarpLanding,
    age: u8,
    size: (u16, u16),
    quiet: bool,
    rect: &mut Rect<'_>,
) {
    if let Some(at) = landing.centre {
        let phase = f32::from(age) / 24.;
        let alpha = (if quiet { 155. } else { 237. } * (1. - phase)) as u8;
        gate(from, if quiet { 0.5 } else { 1. - phase }, alpha, rect);
        gate(at, if quiet { 0.5 } else { phase }, alpha, rect);
        if !quiet {
            for s in [-1., 1.] {
                let p = point(at) + Vec2::new(s * (5. + phase * 6.), 6. - phase * 17.);
                dot(rect, p, 2, [MINT[0], MINT[1], MINT[2], alpha]);
            }
        }
    } else {
        guide(landing, size, quiet, rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn warp_silhouette_marks_the_real_footing_and_failure_is_a_cross_even_without_flash() {
        let paint = |centre, quiet| {
            let mut pixels = vec![];
            let landing = WarpLanding {
                target: Px { x: -4, y: 65 },
                centre,
            };
            guide(landing, (120, 64), quiet, &mut |x, y, w, h, c| {
                assert!(x >= 0 && y >= 0 && x + w <= 120 && y + h <= 64);
                pixels.push((x, y, w, h, c));
            });
            pixels
        };
        let at = Px { x: 65, y: 30 };
        let yes = paint(Some(at), false);
        assert!(yes.contains(&(61, 37, 8, 1, MINT)));
        assert!(paint(None, false).contains(&(6, 57, 1, 1, ROSE)));
        assert_ne!(paint(None, true), paint(Some(at), true));
    }
}
