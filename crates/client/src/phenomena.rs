//! Persistent spell markers shared by the cavern and arena. Small counts
//! use one pip per turn. Longer fields show a count above their progress bar.

pub(crate) mod boundary;
use boundary::Edge;
use sim::view::{PendingTrigger, Phenomenon, TriggerSource};
use sim::{Px, Sim};

/// A bounded copy of the simulator's actual stroke samples. Reuse the
/// match's marker storage on sync, including after a rollback or seek.
const WIRE_LIMIT: usize = 64;

pub(crate) struct Signal {
    trigger: PendingTrigger,
    wire: [Px; WIRE_LIMIT],
    len: usize,
    outline: Option<Vec<Px>>,
}

pub(crate) fn pending(sim: &Sim) -> impl Iterator<Item = Signal> + '_ {
    sim.pending_triggers().map(|trigger| {
        let mut signal = Signal::new(trigger, sim.pending_wire(trigger.id));
        if !trigger.on_expire && trigger.source != TriggerSource::Field {
            let mut points = Vec::new();
            let radius = sim.trigger_footprint(trigger.id, |p| points.push(p));
            // A dispersed cloud has no live detection area even if its
            // last peak is still visible for this simulation tick.
            signal.outline =
                Some(radius.map_or_else(Vec::new, |r| boundary::outline(points, r, sim.size())));
        }
        signal
    })
}

impl Signal {
    fn new(trigger: PendingTrigger, samples: impl Iterator<Item = Px>) -> Self {
        let mut wire = [Px::default(); WIRE_LIMIT];
        let mut len = 0;
        if trigger.source == TriggerSource::Stroke {
            for (dst, p) in wire.iter_mut().zip(samples) {
                *dst = p;
                len += 1;
            }
        }
        Self {
            trigger,
            wire,
            len,
            outline: None,
        }
    }

    pub(crate) fn draw(
        &self,
        size: (u16, u16),
        reduced_flash: bool,
        mut rect: impl FnMut(i32, i32, i32, i32, [u8; 3]),
    ) {
        let (w, h) = (i32::from(size.0), i32::from(size.1));
        let mut mark = |x: i32, y: i32, dx: i32, dy: i32, rgb| {
            let (x0, y0) = (x.max(0), y.max(0));
            let (x1, y1) = ((x + dx).min(w), (y + dy).min(h));
            if x1 > x0 && y1 > y0 {
                rect(x0, y0, x1 - x0, y1 - y0, rgb);
            }
        };
        let t = self.trigger;
        let Px { x, y } = t.at;
        let ink = [30, 21, 40];
        let ember = if reduced_flash {
            [202, 124, 93]
        } else {
            [255, 119, 75]
        };
        let gold = if reduced_flash {
            [205, 167, 113]
        } else {
            [255, 218, 133]
        };
        if t.on_expire {
            // Place the hourglass beside a well or vent, leaving the centre,
            // movement and lifetime pips unobscured. Gas has no fixed clock.
            let ice = if reduced_flash {
                [115, 184, 180]
            } else {
                [123, 243, 227]
            };
            let x = x + if x + 14 < w { 10 } else { -10 };
            let y = y.clamp(8, (h - 6).max(8));
            mark(x - 4, y - 4, 9, 9, ink);
            for d in [-1, 1] {
                mark(x - 3, y + 3 * d, 7, 1, ice);
                for i in -2..=2i32 {
                    mark(x + i.abs() * d, y + i, 1, 1, ice);
                }
            }
            if t.total == 0 {
                // Dispersing motes instead of counting down an invented life.
                for (dx, dy) in [(-4, -6), (-1, -8), (3, -6)] {
                    mark(x + dx, y + dy, 1, 1, ice);
                }
            } else {
                let top = (3 * i32::from(t.left) / i32::from(t.total)).min(3);
                mark(x - 1, y - 2, top, 1, gold);
                mark(x - 1 + top, y + 2, 3 - top, 1, gold);
            }
            return;
        }
        if let Some(edge) = &self.outline {
            for p in edge {
                mark(p.x, p.y, 1, 1, ember);
            }
        } else {
            Edge::Sensor.ring(t.at, t.radius, size, reduced_flash, &mut mark);
        }
        if self.len > 1 {
            // The stitched centreline and two end studs remain visible
            // independently of the full sensor outline.
            let wire = &self.wire[..self.len];
            let mut prev = None;
            for &p in wire {
                if prev.is_some_and(|a: Px| a.x.abs_diff(p.x) + a.y.abs_diff(p.y) < 4) {
                    continue;
                }
                mark(p.x - 1, p.y - 1, 3, 3, ink);
                mark(p.x, p.y, 1, 1, gold);
                prev = Some(p);
            }
            for p in [wire[0], wire[wire.len() - 1]] {
                mark(p.x - 2, p.y - 2, 5, 5, ink);
                mark(p.x - 1, p.y - 1, 3, 3, ember);
                mark(p.x, p.y, 1, 1, gold);
            }
            return;
        }
        if t.source != TriggerSource::Field {
            for d in [-1, 1] {
                mark(x + 3 * d - 1, y - 2, 3, 5, ink);
                mark(x + 3 * d, y - 1, 1, 3, gold);
                mark(x + 2 * d, y, 1, 1, ember);
            }
        }
    }
}

pub(crate) fn draw(
    field: Phenomenon,
    arena: (u16, u16),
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
    Edge::well(field.repulsion).ring(
        field.at,
        field.vortex_radius,
        arena,
        reduced_flash,
        &mut rect,
    );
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
    crate::fuse::field_clock(
        (x, top),
        arena,
        field.left,
        field.total,
        if field.volcano { fire } else { glow },
        &mut rect,
    );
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

    fn sensor(source: TriggerSource) -> PendingTrigger {
        PendingTrigger {
            id: 1,
            at: Px { x: 41, y: 31 },
            source,
            on_expire: false,
            radius: 22,
            left: 0,
            total: 0,
        }
    }

    fn marks(signal: &Signal, reduced: bool) -> Vec<(i32, i32, i32, i32, [u8; 3])> {
        let mut frame = vec![];
        signal.draw((128, 90), reduced, |x, y, w, h, rgb| {
            assert!(x >= 0 && y >= 0 && x + w <= 128 && y + h <= 90);
            assert!(w > 0 && h > 0);
            frame.push((x, y, w, h, rgb));
        });
        frame
    }

    #[test]
    fn radius_follows_the_marked_material_and_clips_at_the_world_edge() {
        for source in [
            TriggerSource::Pool,
            TriggerSource::Cloud,
            TriggerSource::Field,
        ] {
            let mut t = sensor(source);
            for p in [t.at, Px { x: 0, y: 3 }] {
                t.at = p;
                let signal = Signal::new(t, std::iter::empty());
                let frame = marks(&signal, false);
                assert!(frame.contains(&(p.x + 22, p.y, 1, 1, [255, 119, 75])));
                assert!(frame.contains(&(p.x, p.y + 22, 1, 1, [255, 119, 75])));
                let dim = marks(&signal, true);
                assert_eq!(dim.len(), frame.len());
                assert!(dim.iter().all(|m| m.4[0] < 210));
            }
        }
    }

    #[test]
    fn wire_follows_the_stroke_and_has_bounded_samples_and_two_end_studs() {
        let signal = Signal::new(
            sensor(TriggerSource::Stroke),
            (0..).map(|x| Px {
                x: x + 3,
                y: 6 + (x - 32i32).abs(),
            }),
        );
        let frame = marks(&signal, false);
        assert_eq!(signal.len, WIRE_LIMIT);
        assert!(frame.len() < 160);
        assert!(frame.contains(&(2, 37, 3, 3, [255, 119, 75])));
        assert!(frame.contains(&(65, 36, 3, 3, [255, 119, 75])));
        assert!(frame.contains(&(35, 6, 1, 1, [255, 218, 133])));
    }

    #[test]
    fn natural_expiry_has_motes_and_field_sand_follows_the_real_clock() {
        let mut t = sensor(TriggerSource::Cloud);
        t.on_expire = true;
        let render = |t| marks(&Signal::new(t, std::iter::empty()), false);
        let cloud = render(t);
        assert!(cloud.contains(&(50, 23, 1, 1, [123, 243, 227])));
        t.source = TriggerSource::Field;
        t.total = 600;
        t.left = 600;
        let full = render(t);
        assert_ne!(cloud, full);
        t.left = 10;
        assert_ne!(full, render(t));
    }

    #[test]
    fn long_field_clock_changes_even_when_the_pip_count_does_not() {
        let render = |left, total| {
            let mut out = Vec::new();
            crate::fuse::field_clock(
                (0, -1),
                (160, 120),
                left,
                total,
                [255; 3],
                |x, y, w, h, c| {
                    assert!(x >= 0 && y >= 0 && x + w <= 160 && y + h <= 120);
                    out.push((x, y, w, h, c));
                },
            );
            out
        };
        assert_eq!(render(7, 9), vec![]);
        assert_ne!(render(44, 45), render(45, 45));
        assert_ne!(render(600, 1200), render(601, 1200));
        assert_eq!(render(601, 1200), render(659, 1200));
    }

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
            draw(f, (160, 120), true, |x, y, w, h, c| {
                pixels.push((x, y, w, h, c))
            });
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
        draw(field, (160, 120), false, |x, y, w, h, c| {
            arrows.push((x, y, w, h, c))
        });
        assert_ne!(outward, arrows);
    }
}
