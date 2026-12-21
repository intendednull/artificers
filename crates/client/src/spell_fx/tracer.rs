//! A short record of the real sweep. The renderer gets one stroke per
//! segment, even when the whole cast fits between two animation frames.

use super::{ARC, HOT, INK, Rgba, Tables, Vec2, point};
use sim::view::BallTrace;

/// Coordinates in arena pixels, y down. The cavern rasterizes the same
/// strokes that the match batches into rotated quads.
pub(crate) fn draw(
    trace: BallTrace,
    tables: &Tables,
    quiet: bool,
    mut line: impl FnMut(Vec2, Vec2, f32, Rgba),
) {
    let a = point(trace.from);
    let b = point(trace.to);
    let Some(axis) = (b - a).try_normalize() else {
        return;
    };
    let side = axis.perp();
    let age = f32::from(trace.age);
    let life = (1. - age / BallTrace::TICKS as f32).clamp(0., 1.);
    if life <= 0. {
        return;
    }
    let strength = (f32::from(trace.speed) / 160.).clamp(0.15, 1.);
    let color = trace.element.and_then(|m| tables.mat(m)).map_or(ARC, |m| {
        let [r, g, b] = crate::elements::material_colors(&m.name).tip;
        [r, g, b, 255]
    });
    let tint = |[r, g, b, _]: Rgba, amount: f32| {
        let opacity = if quiet { 0.68 } else { 1. };
        [r, g, b, (255. * opacity * amount * life).round() as u8]
    };
    let width = 1. + life * (0.9 + strength * 1.6);
    // A shaded outer edge holds against daylight, a hot centre against caves.
    line(a, b, width + 2., tint(INK, 0.45));
    line(a, b, width, tint(color, 0.72 + strength * 0.24));
    line(a, b, 1., tint(if quiet { color } else { HOT }, 1.));
    // A fainter pair of displaced afterimages. They never run beyond the
    // last swept cell, so a wall clearly cuts the wake short.
    if age < 17. {
        for sign in [-1., 1.] {
            let amount = if sign < 0. { 0.16 } else { 0.38 };
            let drift = side * sign * (2.2 + strength * 1.8 + age * 0.22);
            line(
                a.lerp(b, amount) + drift,
                a.lerp(b, 0.88) + drift,
                1.,
                tint(color, (17. - age) / 25.),
            );
        }
    }
    if trace.launch && age < 15. {
        let r = 5. + strength * 5. + age * 0.65;
        let rim = |k: f32| {
            let (s, c) = (std::f32::consts::TAU * k / 20.).sin_cos();
            a + side * c * r + axis * (s * r * 0.35 + 3.)
        };
        for k in 0..20 {
            if k % 10 == 0 {
                continue;
            }
            line(
                rim(k as f32),
                rim(k as f32 + 1.),
                1.,
                tint(if k < 10 { color } else { HOT }, (15. - age) / 15.),
            );
        }
    }
    if trace.contact && !quiet && age < 5. {
        let r = (4. + strength * 8.) * (1. - age / 6.);
        for d in [
            side,
            -side,
            -axis,
            (side - axis) * 0.5,
            (-side - axis) * 0.5,
        ] {
            line(b, b + d * r, 1.5, tint(HOT, (5. - age) / 5.));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::Px;

    #[test]
    fn a_one_tick_hit_is_visible_for_half_a_second_and_the_flash_is_optional() {
        let tables = Tables::phase1_stub();
        let trace = BallTrace {
            from: Px { x: 10, y: 30 },
            to: Px { x: 150, y: 30 },
            speed: 173,
            age: 0,
            element: None,
            launch: true,
            contact: true,
        };
        let render = |trace, quiet| {
            let mut strokes = Vec::new();
            draw(trace, &tables, quiet, |a, b, r, c| {
                strokes.push((a, b, r, c))
            });
            strokes
        };
        let full = render(trace, false);
        let dim = render(trace, true);
        assert!(dim.len() > 20);
        assert_eq!(full.len(), dim.len() + 5);
        assert_eq!(
            dim,
            render(
                BallTrace {
                    contact: false,
                    ..trace
                },
                true
            )
        );
        assert_eq!(dim[0].0, point(trace.from));
        assert_eq!(dim[0].1, point(trace.to));
        assert!(full[1].2 > render(BallTrace { speed: 30, ..trace }, false)[1].2);
        for quiet in [true, false] {
            let last = render(BallTrace { age: 29, ..trace }, quiet);
            assert!(last[1].3[3] > 0 && last[1].3[3] < dim[1].3[3]);
            assert!(render(BallTrace { age: 30, ..trace }, quiet).is_empty());
        }
    }
}
