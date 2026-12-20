//! Persistent spell markers shared by the cavern and arena. Each pip is a
//! remaining turn. In real time the same strip drains smoothly over five seconds.

use sim::view::Phenomenon;

pub(crate) fn draw(
    field: Phenomenon,
    reduced_flash: bool,
    mut rect: impl FnMut(i32, i32, i32, i32, [u8; 3]),
) {
    let sim::Px { x, y } = field.at;
    let tick = if reduced_flash { 0 } else { field.tick };
    let ink = [13, 10, 31];
    let amethyst = [169, 105, 246];
    let glow = if field.repulsion {
        [178, 255, 243]
    } else {
        [236, 206, 255]
    };
    let fire = [255, 152, 49];
    if field.vortex_radius > 0 && field.repulsion {
        // Radial arrowheads leave a bright, square-cut core. Place the
        // lifetime strip above the core just as for attraction.
        let outer = f32::from(field.vortex_radius.min(36));
        for spoke in 0..8 {
            let angle = std::f32::consts::FRAC_PI_4 * spoke as f32;
            let (dy, dx) = angle.sin_cos();
            let phase = ((tick % 32 + (spoke % 2) * 16) % 32) as f32 / 32.;
            let r = 8. + (outer - 8.) * phase;
            for i in -2i32..=2 {
                let radial = r - i.abs() as f32;
                rect(
                    x + (dx * radial - dy * i as f32).round() as i32,
                    y + (dy * radial + dx * i as f32).round() as i32,
                    1,
                    1,
                    if i == 0 { glow } else { [44, 215, 202] },
                );
            }
        }
        rect(x - 4, y - 4, 9, 9, ink);
        rect(x - 3, y - 3, 7, 7, [38, 184, 174]);
        rect(x - 1, y - 4, 3, 9, glow);
        rect(x - 4, y - 1, 9, 3, glow);
    } else if field.vortex_radius > 0 {
        // Three spiral arms contract to a dark eye. Limit their extent so the
        // marker never hides a character at the outer edge of the pull.
        let outer = f32::from(field.vortex_radius.min(36));
        for arm in 0..3 {
            for i in 0..10 {
                let t = (i as f32 + (tick % 9) as f32 / 9.) / 10.;
                let r = 4. + (outer - 4.) * (1. - t).powi(2);
                let angle = arm as f32 * std::f32::consts::TAU / 3.
                    + (tick % 180) as f32 * std::f32::consts::TAU / 90.
                    + t * 2.3;
                let (dy, dx) = angle.sin_cos();
                rect(
                    x + (dx * r).round() as i32,
                    y + (dy * r).round() as i32,
                    1 + i / 7,
                    1,
                    if i >= 7 { glow } else { amethyst },
                );
            }
        }
        rect(x - 3, y - 4, 7, 9, glow);
        rect(x - 4, y - 3, 9, 7, amethyst);
        rect(x - 3, y - 2, 7, 5, ink);
        rect(x - 2, y - 3, 5, 7, ink);
    }
    if field.volcano {
        for i in 0..7 {
            let rise = ((tick / 2 + i * 5) % 23) as i32;
            let side = i as i32 % 3 - 1;
            rect(x + side * (2 + rise / 4), y - 14 - rise, 1, 2, fire);
        }
    }
    let count = i32::from(field.total).clamp(1, 10);
    let edge = x - count * 3 / 2;
    let top = y - if field.volcano { 22 } else { 10 };
    rect(edge - 1, top - 1, count * 3 + 1, 4, ink);
    let left = (count * i32::from(field.left) + i32::from(field.total) - 1)
        / i32::from(field.total.max(1));
    for pip in 0..left.min(count) {
        rect(
            edge + pip * 3,
            top,
            2,
            2,
            if field.volcano { fire } else { glow },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pips_follow_turns_and_reduced_flash_keeps_the_marker_still() {
        let mut field = Phenomenon {
            at: sim::Px { x: 50, y: 50 },
            tick: 10,
            vortex_radius: 80,
            repulsion: false,
            volcano: true,
            left: 2,
            total: 3,
        };
        let render = |f| {
            let mut pixels = vec![];
            draw(f, true, |x, y, w, h, c| pixels.push((x, y, w, h, c)));
            pixels
        };
        let first = render(field);
        field.tick += 11;
        assert_eq!(first, render(field));
        field.left -= 1;
        assert_eq!(first.len(), render(field).len() + 1);
        field.repulsion = true;
        let outward = render(field);
        assert_ne!(first, outward);
        field.tick += 9;
        assert_eq!(outward, render(field));
        let mut arrows = Vec::new();
        draw(field, false, |x, y, w, h, c| arrows.push((x, y, w, h, c)));
        assert_ne!(outward, arrows);
    }
}
