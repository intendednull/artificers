//! Thin in-world boundaries in the same coordinates as the simulation.
//! Small teeth on a well point in the direction of the force. A sensor
//! uses spaced amber studs. The field itself stays transparent.
use sim::Px;

#[derive(Clone, Copy)]
pub(crate) enum Edge {
    Pull,
    Push,
    Sensor,
    Arming,
}

type Mark<'a> = dyn FnMut(i32, i32, i32, i32, [u8; 3]) + 'a;

impl Edge {
    fn ink(self, quiet: bool) -> [u8; 3] {
        match (self, quiet) {
            (Self::Pull, false) => [204, 161, 255],
            (Self::Pull, true) => [175, 145, 202],
            (Self::Push, false) => [98, 239, 209],
            (Self::Push, true) => [114, 182, 167],
            (Self::Sensor, false) => [255, 119, 75],
            (Self::Sensor, true) => [202, 124, 93],
            (Self::Arming, false) => [237, 203, 137],
            (Self::Arming, true) => [185, 157, 99],
        }
    }

    pub(crate) fn well(repulsion: bool) -> Self {
        if repulsion { Self::Push } else { Self::Pull }
    }

    pub(crate) fn ring(
        self,
        centre: Px,
        radius: u16,
        arena: (u16, u16),
        quiet: bool,
        mark: &mut Mark<'_>,
    ) {
        if radius == 0 {
            return;
        }
        let ink = self.ink(quiet);
        let well = matches!(self, Self::Push | Self::Pull);
        let (w, h) = (i32::from(arena.0), i32::from(arena.1));
        if w == 0 || h == 0 {
            return;
        }
        let covers = |x: i32, y: i32| {
            (x - centre.x).pow(2) + (y - centre.y).pow(2) <= i32::from(radius).pow(2)
        };
        // Clip against the actual play area. The rim still signals when a
        // map-wide field's entire circumference is off screen.
        let r = i32::from(radius);
        for x in [0, w - 1] {
            if (centre.x - x).abs() <= r {
                for y in (0..h).step_by(7) {
                    if covers(x, y) {
                        mark(x, y, 1, 1, ink);
                    }
                }
            }
        }
        for y in [0, h - 1] {
            if (centre.y - y).abs() <= r {
                for x in (0..w).step_by(7) {
                    if covers(x, y) {
                        mark(x, y, 1, 1, ink);
                    }
                }
            }
        }
        if covers(0, 0) && covers(w - 1, 0) && covers(0, h - 1) && covers(w - 1, h - 1) {
            return;
        }
        // Evenly spaced dashes, with an exact mark at all four axes.
        // Never round a mark beyond the last affected pixel.
        let segments = usize::from(radius).div_ceil(7).max(3) * 8;
        let r = f32::from(radius);
        for k in 0..segments {
            let (dy, dx) = (std::f32::consts::TAU * k as f32 / segments as f32).sin_cos();
            let x = centre.x + (dx * r) as i32;
            let y = centre.y + (dy * r) as i32;
            if !(0..w).contains(&x) || !(0..h).contains(&y) {
                continue;
            }
            let post = k.is_multiple_of(segments / 8);
            if well && post {
                let sign = if matches!(self, Self::Push) { -1. } else { 1. };
                for i in [-2_i32, -1, 1, 2] {
                    let a = sign * i.abs() as f32;
                    mark(
                        x + (dx * a - dy * i as f32).round() as i32,
                        y + (dy * a + dx * i as f32).round() as i32,
                        1,
                        1,
                        ink,
                    );
                }
            } else if post {
                mark(x - 1, y - 1, 3, 3, [34, 22, 41]);
            } else if well {
                mark(
                    x - (dy.abs() > 0.5) as i32,
                    y - (dx.abs() > 0.5) as i32,
                    1 + 2 * i32::from(dy.abs() > 0.5),
                    1 + 2 * i32::from(dx.abs() > 0.5),
                    [50, 36, 71],
                );
            }
            mark(x, y, 1, 1, ink);
        }
    }
}

/// Form a dotted outline of the union of the *actual* discrete sensor discs.
/// A horizontal slice through one disc is one interval. Merge these in
/// centre order, then repeat vertically for the upper and lower edges.
/// This avoids drawing a circle per liquid pixel or scanning the entire arena.
/// No interior seams, and disconnected parts keep their own boundaries.
pub(super) fn outline(mut centres: Vec<Px>, radius: u16, (w, h): (u16, u16)) -> Vec<Px> {
    let mut edge = Vec::new();
    let r = i32::from(radius);
    let extent: Vec<_> = (0..=r).map(|y| (r * r - y * y).isqrt()).collect();
    let mut intervals: Vec<(i32, i32)> = Vec::new();
    for vertical in [false, true] {
        if vertical {
            for p in &mut centres {
                std::mem::swap(&mut p.x, &mut p.y);
            }
        }
        let (width, height) = if vertical {
            (i32::from(h), i32::from(w))
        } else {
            (i32::from(w), i32::from(h))
        };
        centres.sort_unstable_by_key(|p| p.x);
        let top = centres.iter().map(|p| p.y).min().unwrap_or(0);
        let bottom = centres.iter().map(|p| p.y).max().unwrap_or(0);
        for y in ((top - r).max(0)..=(bottom + r).min(height - 1)).step_by(4) {
            intervals.clear();
            for p in &centres {
                let Some(&half) = extent.get(p.y.abs_diff(y) as usize) else {
                    continue;
                };
                let (mut lo, mut hi) = (p.x - half, p.x + half);
                while let Some(&(l, h)) = intervals.last() {
                    if h + 1 < lo {
                        break;
                    }
                    lo = l.min(lo);
                    hi = h.max(hi);
                    intervals.pop();
                }
                intervals.push((lo, hi));
                if lo <= 0 && hi >= width - 1 {
                    break;
                }
            }
            for &(lo, hi) in &intervals {
                for x in [lo.max(0), hi.min(width - 1)] {
                    if x >= 0 && x < width {
                        edge.push(if vertical {
                            Px { x: y, y: x }
                        } else {
                            Px { x, y }
                        });
                    }
                }
            }
        }
    }
    edge
}

/// Vapor has soft, advected edges. A single pale fleck marks each visible
/// outer cell edge. A paired hot fleck marks the actual contact-damage zone.
/// Compute boundaries with ceil division, the inverse of world_to_gas.
pub(crate) fn cloud(gas: &sim::GasSnapshot, size: (u16, u16), quiet: bool, mark: &mut Mark<'_>) {
    let (w, h) = (usize::from(gas.w), usize::from(gas.h));
    if w == 0 || h == 0 {
        return;
    }
    let (ww, hh) = (usize::from(size.0), usize::from(size.1));
    let x = |gx: usize| (gx * ww).div_ceil(w) as i32;
    let y = |gy: usize| (gy * hh).div_ceil(h) as i32;
    let outside = (false, false);
    let hot = if quiet {
        [201, 151, 100]
    } else {
        [255, 175, 93]
    };
    let cool = if quiet {
        [144, 164, 182]
    } else {
        [191, 211, 231]
    };
    for j in 0..h {
        for i in 0..w {
            let k = j * w + i;
            let here = gas.cloud_contact(k);
            if !here.0 {
                continue;
            }
            let (l, r, t, b) = (x(i), x(i + 1) - 1, y(j), y(j + 1) - 1);
            let (cx, cy) = ((l + r) / 2, (t + b) / 2);
            for (other, px, py, dx, dy) in [
                (
                    if i > 0 {
                        gas.cloud_contact(k - 1)
                    } else {
                        outside
                    },
                    l,
                    cy,
                    1,
                    0,
                ),
                (
                    if i + 1 < w {
                        gas.cloud_contact(k + 1)
                    } else {
                        outside
                    },
                    r,
                    cy,
                    -1,
                    0,
                ),
                (
                    if j > 0 {
                        gas.cloud_contact(k - w)
                    } else {
                        outside
                    },
                    cx,
                    t,
                    0,
                    1,
                ),
                (
                    if j + 1 < h {
                        gas.cloud_contact(k + w)
                    } else {
                        outside
                    },
                    cx,
                    b,
                    0,
                    -1,
                ),
            ] {
                if here.1 && !other.1 {
                    mark(px + dx, py + dy, 1, 1, [89, 45, 57]);
                    mark(px, py, 1, 1, hot);
                } else if !other.0 {
                    mark(px, py, 1, 1, cool);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_disc_union_keeps_holes_and_detached_spills_with_no_interior_seams() {
        let centres = vec![
            Px { x: 31, y: 37 },
            Px { x: 43, y: 37 },
            Px { x: 49, y: 29 },
            Px { x: 102, y: 72 },
        ];
        let filled = |x: i32, y: i32| {
            centres
                .iter()
                .any(|p| (x - p.x).pow(2) + (y - p.y).pow(2) <= 20 * 20)
        };
        let marks = outline(centres.clone(), 20, (160, 100));
        assert!(marks.iter().any(|p| p.x > 110));
        for p in marks {
            assert!(filled(p.x, p.y));
            assert!(
                !filled(p.x + 1, p.y)
                    || !filled(p.x - 1, p.y)
                    || !filled(p.x, p.y - 1)
                    || !filled(p.x, p.y + 1),
                "{p:?}"
            );
        }
    }
    #[test]
    fn arena_wide_fields_mark_every_affected_edge_without_filling_the_screen() {
        let mut hits = Vec::new();
        Edge::Pull.ring(
            Px { x: 141, y: 13 },
            sim::enhancement::WORLD_SPAN,
            (160, 120),
            true,
            &mut |x, y, _, _, _| {
                assert!(x == 0 || x == 159 || y == 0 || y == 119);
                hits.push((x, y));
            },
        );
        assert!(hits.len() <= 84);
        for p in [(0, 21), (159, 49), (7, 0), (70, 119)] {
            assert!(hits.contains(&p));
        }
    }

    #[test]
    fn either_direction_has_marks_at_full_reach_even_in_reduced_flash() {
        for edge in [Edge::Push, Edge::Pull, Edge::Sensor, Edge::Arming] {
            for quiet in [true, false] {
                let mut dots = Vec::new();
                edge.ring(
                    Px { x: 110, y: 110 },
                    88,
                    (220, 220),
                    quiet,
                    &mut |x, y, _, _, ink| {
                        if ink == edge.ink(quiet) {
                            dots.push((x, y));
                        }
                    },
                );
                for p in [(22, 110), (198, 110), (110, 22), (110, 198)] {
                    assert!(dots.contains(&p));
                }
            }
        }
    }
}
