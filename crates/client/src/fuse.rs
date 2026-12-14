//! A lit wick shared by the practice cavern and the match. Its length follows
//! simulation ticks, including during pauses. No flashing or wall-clock effects.

const LENGTH: i32 = 12;
const WIDTH: i32 = LENGTH + 2;
const HEIGHT: i32 = 4;

pub fn draw(
    at: sim::Px,
    left: u16,
    total: u16,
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
    let y = if at.y >= 10 {
        at.y - 10
    } else {
        (at.y + 6).min(height - HEIGHT)
    };
    let remaining = (u32::from(left.min(total)) * LENGTH as u32).div_ceil(u32::from(total)) as i32;
    rect(x, y, WIDTH, HEIGHT, [10, 15, 24]);
    rect(x + 1, y + 1, LENGTH, 2, [105, 66, 44]);
    rect(x + 1, y + 1, remaining, 2, [255, 140, 46]);
    rect(x + remaining, y + 1, 1, 2, [255, 249, 188]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wick_shrinks_without_flicker_or_leaving_the_arena() {
        for total in [30, 90] {
            let mut lengths = Vec::new();
            for left in (1..=total).rev() {
                let mut widths = Vec::new();
                draw(
                    sim::Px { x: 1, y: 2 },
                    left,
                    total,
                    (160, 120),
                    |x, y, w, h, _| {
                        assert!(x >= 0 && y >= 0 && x + w <= 160 && y + h <= 120);
                        widths.push(w);
                    },
                );
                assert_eq!(widths.len(), 4);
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
            draw(
                sim::Px { x, y },
                left,
                total,
                (160, 120),
                |_, _, _, _, _| panic!("invalid wick"),
            );
        }
    }
}
