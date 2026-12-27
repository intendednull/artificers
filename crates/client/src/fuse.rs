//! Tenths of a second and a burning wick, both driven by simulation ticks.
//! Identical in the practice cavern and match. No flashing or wall clock.

const LENGTH: i32 = 19;
const WIDTH: i32 = LENGTH + 2;
const HEIGHT: i32 = 10;
pub(crate) const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];
const SECONDS: [u8; 5] = [0, 3, 4, 2, 6];

fn tenths(left: u16) -> u32 {
    (u32::from(left) * 10).div_ceil(sim::TICKS_PER_SECOND)
}

/// Exact remaining time for a long field. The segmented bar below it
/// still shows how much of the original lifetime remains.
pub(crate) fn field_clock(
    at: (i32, i32),
    arena: (u16, u16),
    left: u16,
    total: u16,
    ink: [u8; 3],
    mut rect: impl FnMut(i32, i32, i32, i32, [u8; 3]),
) {
    if total <= 10 || arena.0 < 24 || arena.1 < 16 {
        return;
    }
    let seconds = total >= sim::LIVE_FIELD_TICKS_PER_TURN;
    let value = if seconds {
        u32::from(left).div_ceil(sim::TICKS_PER_SECOND)
    } else {
        u32::from(left)
    };
    let count = value.max(1).ilog10() as i32 + 1;
    let w = (count + i32::from(seconds)) * 4 + 1;
    let x = (at.0 - w / 2).clamp(0, i32::from(arena.0) - w);
    let y = (at.1 - 8).clamp(0, i32::from(arena.1) - 7);
    rect(x, y, w, 7, [13, 10, 31]);
    let mut glyph = |slot: i32, rows: [u8; 5]| {
        for (j, bits) in rows.iter().enumerate() {
            for k in 0..3 {
                if bits & (4 >> k) != 0 {
                    rect(x + 1 + slot * 4 + k, y + 1 + j as i32, 1, 1, ink);
                }
            }
        }
    };
    let mut n = value;
    for i in (0..count).rev() {
        glyph(i, DIGITS[n as usize % 10]);
        n /= 10;
    }
    if seconds {
        glyph(count, SECONDS);
    }
}

/// One layout pass per frame. Offset overlapping charges on the same surface.
#[derive(Default)]
pub struct Labels(Vec<(i32, i32)>);

impl Labels {
    /// While the fuse `waits` its wick is grey and has no spark, and two bars stand for the pause.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        at: sim::Px,
        left: u16,
        total: u16,
        waits: bool,
        size: (u16, u16),
        mut rect: impl FnMut(i32, i32, i32, i32, [u8; 3]),
    ) {
        let (width, height) = (i32::from(size.0), i32::from(size.1));
        if total == 0
            || left == 0
            || width < WIDTH
            || height < HEIGHT
            || !(0..width).contains(&at.x)
            || !(0..height).contains(&at.y)
        {
            return;
        }
        let x = (at.x - WIDTH / 2).clamp(0, width - WIDTH);
        let y = (0..5)
            .flat_map(|i| {
                let step = i * (HEIGHT + 1);
                [at.y - HEIGHT - 6 - step, at.y + 6 + step]
            })
            .find(|&y| {
                y >= 0
                    && y + HEIGHT <= height
                    && self
                        .0
                        .iter()
                        .all(|&(a, b)| (a - x).abs() >= WIDTH || (b - y).abs() >= HEIGHT)
            })
            .unwrap_or_else(|| (at.y - HEIGHT - 6).clamp(0, height - HEIGHT));
        self.0.push((x, y));
        let remaining =
            (u32::from(left.min(total)) * LENGTH as u32).div_ceil(u32::from(total)) as i32;
        rect(x, y, WIDTH, HEIGHT, [10, 15, 24]);
        rect(x + 1, y + 7, LENGTH, 2, [105, 66, 44]);
        let (wick, tip) = if waits {
            ([150, 158, 172], [150, 158, 172])
        } else {
            ([255, 140, 46], [255, 249, 188])
        };
        rect(x + 1, y + 7, remaining, 2, wick);
        rect(x + remaining, y + 7, 1, 2, tip);
        if waits {
            // Above the label, or below it at the top of the arena.
            let y = if y >= 6 { y - 6 } else { y + HEIGHT + 1 };
            let middle = x + WIDTH / 2;
            rect(middle - 3, y, 7, 5, [10, 15, 24]);
            rect(middle - 2, y + 1, 2, 3, [255, 235, 189]);
            rect(middle + 1, y + 1, 2, 3, [255, 235, 189]);
        }
        let value = tenths(left.min(total)) as usize;
        let base = x + if value >= 100 { 1 } else { 3 };
        let ink = [255, 235, 189];
        let mut glyph = |offset: i32, rows: [u8; 5]| {
            for (dy, bits) in rows.into_iter().enumerate() {
                for dx in 0..3 {
                    if bits & (4 >> dx) != 0 {
                        rect(base + offset + dx, y + 1 + dy as i32, 1, 1, ink);
                    }
                }
            }
        };
        // At 100s and beyond, switch to whole seconds rounded up so
        // long charges stay true to the clock inside the same footprint.
        if value >= 1000 {
            let sec = value.div_ceil(10);
            let digits = if sec >= 1000 { 4 } else { 3 };
            let mut n = sec;
            for place in (0..digits).rev() {
                glyph(place * 4, DIGITS[n % 10]);
                n /= 10;
            }
            glyph(digits * 4, SECONDS);
            return;
        }
        if value >= 100 {
            glyph(0, DIGITS[value / 100]);
        }
        let units = if value >= 100 { 4 } else { 0 };
        glyph(units, DIGITS[(value / 10) % 10]);
        glyph(units + 6, DIGITS[value % 10]);
        glyph(units + 10, SECONDS);
        rect(base + units + 4, y + 5, 1, 1, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wick_shrinks_without_flicker_or_leaving_the_arena() {
        for total in [30, 90, 2790, 14_790, u16::MAX] {
            let mut lengths = Vec::new();
            for left in (1..=total).rev() {
                let mut widths = Vec::new();
                Labels::default().draw(
                    sim::Px { x: 1, y: 2 },
                    left,
                    total,
                    false,
                    (160, 120),
                    |x, y, w, h, _| {
                        assert!(x >= 0 && y >= 0 && x + w <= 160 && y + h <= 120);
                        widths.push(w);
                    },
                );
                assert!(widths.len() > 4);
                lengths.push(widths[2]);
            }
            assert_eq!(lengths[0], LENGTH);
            assert_eq!(lengths.last(), Some(&1));
            assert!(lengths.windows(2).all(|pair| pair[1] <= pair[0]));
        }
        for (x, y, left, total) in [
            (1, 1, 0, 90),
            (1, 1, 1, 0),
            (-1, 0, 30, 30),
            (20, -1, 30, 30),
        ] {
            Labels::default().draw(
                sim::Px { x, y },
                left,
                total,
                false,
                (160, 120),
                |_, _, _, _, _| panic!("invalid wick"),
            );
        }
    }

    #[test]
    fn a_waiting_fuse_has_no_spark_and_shows_a_pause() {
        let paint = |waits, at_y| {
            let mut rects = vec![];
            let at = sim::Px { x: 80, y: at_y };
            Labels::default().draw(at, 60, 90, waits, (160, 120), |x, y, w, h, ink| {
                assert!(x >= 0 && y >= 0 && x + w <= 160 && y + h <= 120);
                rects.push(ink);
            });
            rects
        };
        for at_y in [1, 17, 60, 118] {
            let (burns, waits) = (paint(false, at_y), paint(true, at_y));
            assert_eq!(waits.len(), burns.len() + 3);
            assert!(burns.contains(&[255, 140, 46]) && !waits.contains(&[255, 140, 46]));
        }
    }

    #[test]
    fn seconds_round_up_until_release_and_stacked_charges_are_readable() {
        assert_eq!(
            [14_790, 6030, 2790, 2730, 90, 60, 30, 1, 0].map(tenths),
            [2465, 1005, 465, 455, 15, 10, 5, 1, 0]
        );
        let mut labels = Labels::default();
        for left in [330, 299] {
            labels.draw(
                sim::Px { x: 80, y: 55 },
                left,
                330,
                false,
                (160, 120),
                |_, _, _, _, _| {},
            );
        }
        assert!((labels.0[0].1 - labels.0[1].1).abs() >= HEIGHT);
    }
}
