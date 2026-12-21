//! A stationary warning on each risky ray, with one label per cast.
use super::{HOT, INK, Rect};
use sim::Px;

pub(crate) const TEXT: &str = "may hit you";

/// Keep a familiar contact bracket and add a legible exclamation mark.
/// Colour alone cannot distinguish this from a safe exit on all displays.
pub(crate) fn contact(Px { x, y }: Px, reduced: bool, rect: &mut Rect<'_>) {
    let tint = if reduced {
        [228, 143, 93, 255]
    } else {
        [255, 102, 69, 255]
    };
    for outline in [1, 0] {
        let ink = if outline == 1 { INK } else { tint };
        let mut line = |u, v, w, h| {
            rect(
                u - outline,
                v - outline,
                w + 2 * outline,
                h + 2 * outline,
                ink,
            )
        };
        for dx in [-1, 1] {
            for dy in [-1, 1] {
                line(x + 3 * dx - dx.max(0), y + 3 * dy, 2, 1);
                line(x + 3 * dx, y + 3 * dy - dy.max(0), 1, 2);
            }
        }
        line(x, y - 2, 1, 3);
        line(x, y + 2, 1, 1);
    }
}

/// The cavern is a tiny pixel canvas. Its compact mobile layout does
/// not have a separate text readout, so keep this label inside the image.
pub(crate) fn cavern_label(rect: &mut Rect<'_>) {
    let mut x = 5;
    rect(x - 3, 2, 61, 11, INK);
    for c in TEXT.bytes() {
        let rows = match c {
            b'm' => [0, 0, 26, 21, 21, 21, 0],
            b'a' => [0, 0, 14, 2, 14, 14, 0],
            b'y' => [0, 0, 10, 10, 14, 2, 12],
            b'h' => [8, 8, 14, 10, 10, 10, 0],
            b'i' => [4, 0, 12, 4, 4, 14, 0],
            b't' => [0, 4, 14, 4, 4, 6, 0],
            b'o' => [0, 0, 14, 10, 10, 14, 0],
            b'u' => [0, 0, 10, 10, 10, 14, 0],
            _ => [0; 7],
        };
        for (i, row) in rows.into_iter().enumerate() {
            for j in 0..5 {
                if row & (16 >> j) != 0 {
                    rect(x + j, 4 + i as i32, 1, 1, HOT);
                }
            }
        }
        x += if c == b'm' { 6 } else { 5 };
    }
}
