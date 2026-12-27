//! First-party pixel layers for players who are entering or away from a
//! room. Original art by GPT-6.3 Astra, under MIT OR Apache-2.0.
use super::Canvas;

const LIGHT: u32 = 0xffffff;
const SHADOW: u32 = 0x101522;

/// An Artificer projected above a tiny engraved base. Horizontal scan lines
/// distinguish this silhouette from a living body, even without colour.
pub fn echo() -> Vec<u8> {
    let mut c = Canvas::new(20, 28);
    c.glow(10, 14, 10, LIGHT, 56);
    c.oval(10, 25, 8, 2, SHADOW);
    c.oval(10, 24, 8, 2, 0x999999);
    c.oval(10, 24, 6, 1, SHADOW);
    c.rect(7, 24, 7, 1, LIGHT);
    for (row, cells) in [
        "       x   ",
        "     xxx   ",
        "    x--x   ",
        "   x----x  ",
        "  x------x ",
        " xxxxxxxxxx",
        "   x####x  ",
        "   x#x#x#  ",
        "   x####x  ",
        "   -xxxx-  ",
        "  x---x--x ",
        "  x---x--x ",
        " x---x----x",
        " x---x----x",
        "x----x----x",
        "xx--x---xxx",
        "  xx-xxx   ",
        "    x x    ",
    ]
    .iter()
    .enumerate()
    {
        for (col, b) in cells.bytes().enumerate() {
            let value = match b {
                b'x' => LIGHT,
                b'-' => 0x808080,
                b'#' => SHADOW,
                _ => continue,
            };
            c.tint(
                5 + col as i32,
                3 + row as i32,
                value,
                if row % 3 == 2 { 130 } else { 234 },
            );
        }
    }
    c.glint(15, 3, 1, LIGHT);
    c.tint(7, 22, LIGHT, 164);
    c.tint(13, 21, LIGHT, 164);
    c.rgba
}

/// Light behind a friend. White, so that the seat's colour can tint it.
pub fn halo() -> Vec<u8> {
    let mut c = Canvas::new(44, 44);
    c.glow(22, 22, 21, LIGHT, 150);
    c.rgba
}

/// A chalked anvil and a rising spark over the last place the player stood.
pub fn crafting() -> Vec<u8> {
    let mut c = Canvas::new(22, 26);
    c.glow(11, 13, 11, LIGHT, 82);
    c.path(&[(11, 3), (20, 12), (11, 21), (2, 12), (11, 3)], 0x909090);
    c.jewel(11, 12, 7, SHADOW);
    c.rect(6, 10, 11, 2, LIGHT);
    c.rect(5, 10, 2, 1, 0xaaaaaa);
    c.rect(9, 12, 5, 1, 0xaaaaaa);
    c.rect(10, 13, 3, 2, LIGHT);
    c.rect(8, 15, 7, 1, LIGHT);
    c.oval(11, 23, 7, 1, 0x858585);
    c.rect(7, 23, 9, 1, SHADOW);
    c.glint(12, 6, 1, LIGHT);
    c.rgba
}

/// A single short shaft of light at the arrival point. It is a visual cue
/// only, independent of terrain, collisions and spell effects.
pub fn arrival() -> Vec<u8> {
    let mut c = Canvas::new(28, 58);
    c.glow(14, 46, 15, LIGHT, 124);
    for x in -9i32..=9 {
        let top = if x.abs() == 7 { 1 } else { x.abs() * 2 + 10 };
        for y in top..54 {
            let a = match x.abs() {
                7 => 214,
                4 => 119,
                0 => 170,
                _ => 36,
            };
            c.tint(14 + x, y, LIGHT, a * (y - top) / (54 - top));
        }
    }
    c.oval(14, 54, 12, 2, LIGHT);
    c.oval(14, 53, 10, 1, SHADOW);
    c.glint(6, 34, 2, LIGHT);
    c.glint(21, 21, 1, LIGHT);
    c.rgba
}
