//! A cut through the east wall leading to the waterworks. Original pixel
//! art by GPT-6.3 Astra, MIT OR Apache-2.0.
use super::*;
const SHADOW: Rgb = 0x382631;

// A deep, vaulted opening, lit from the other side. The wall carries the
// same ivy, bronze courses and oblique evening light as the big windows.
pub(super) fn back(c: &mut Canvas) {
    for y in 151..236 {
        for x in 426..512 {
            let h = (194i32 - y).max(0);
            let d = (((x - 479i32) * (x - 479) + h * h) as u32).isqrt();
            let tone = match d {
                0..=29 => mix(0x674c72, 0xe29780, (y - 164).clamp(0, 38), 38),
                30..=31 => 0x251e34,
                32 => BRASS,
                33..=34 => 0x392c38,
                35..=42 => {
                    if (x + y / 2) % 12 == 0 && y < 194 || y >= 194 && y % 12 == 1 {
                        INK
                    } else {
                        mix(IRON, STEEL, fleck(x / 8, y / 8, 8), 10)
                    }
                }
                43 => INK,
                _ => continue,
            };
            c.dot(x, y, tone);
        }
    }
    for x in 450..509 {
        let ridge = 212 + ((x - 451) / 6 * 17 % 8);
        c.rect(x, ridge, 1, 236 - ridge, 0x52435c);
        c.rect(x, 224 + fleck(x / 5, 1, 4), 1, 12, 0x262b42);
    }
    for x in [457, 498] {
        c.rect(x, 207, 5, 23, 0x42384e);
        c.rect(x - 2, 205, 9, 3, 0x4a3c53);
        c.rect(x - 2, 205, 9, 1, 0xbd7769);
    }
    // The far railing and a thin glint from the cistern.
    c.rect(450, 229, 59, 7, INK);
    c.rect(450, 230, 59, 2, 0x216773);
    for x in (451..509).step_by(5) {
        c.rect(x, 230, 3, 1, 0x63c7ae);
    }
    for x in [436, 504] {
        c.rect(x, 190, 12, 46, INK);
        c.rect(x + 2, 193, 8, 43, IRON);
        c.rect(x + 8, 193, 2, 43, STEEL);
        for y in [191, 227, 234] {
            c.rect(x - 1, y, 14, 3, RUST);
            c.rect(x - 1, y, 14, 1, BRASS);
        }
    }
    for x in [443, 451, 458, 493, 498] {
        let start = if x < 454 { 169 } else { 160 };
        for i in 0..(8 + fleck(x, 5, 14)) {
            let j = x + i / 4;
            c.dot(j, start + i, 0x393331);
            if i % 3 == 0 {
                let dir = if i % 2 == 0 { 1 } else { -1 };
                c.oval(j + 2 * dir, start + i, 2, 1, 0x486246);
                c.dot(j + dir, start + i - 1, 0x989448);
            }
        }
    }
    c.jewel(479, 157, 7, INK);
    c.jewel(479, 157, 5, COPPER);
    c.jewel(479, 157, 3, IRON);
    c.jewel(479, 157, 2, CYAN);
    c.glow(479, 157, 12, CYAN, 48);
    // Chevron inlays in a hanging bronze wayfinder.
    c.rect(440, 198, 30, 10, INK);
    c.rect(441, 199, 28, 8, RUST);
    c.rect(442, 200, 26, 6, SHADOW);
    for x in [455, 461] {
        c.path(&[(x, 201), (x + 2, 203), (x, 205)], GOLD);
    }
    c.glow(456, 203, 12, GOLD, 34);
}

pub(super) fn front(c: &mut Canvas) {
    for x in (420..512).step_by(15) {
        c.rect(x, 236, 15, 8, INK);
        c.rect(x, 236, 14, 6, STEEL);
        c.rect(x, 236, 14, 1, 0xd99e74);
        c.rect(x + 2, 239, 11, 2, IRON);
    }
    c.rect(399, 248, 113, 5, INK);
    c.rect(399, 249, 113, 2, 0x1b5d66);
    c.rect(399, 249, 113, 1, 0x309a98);
    for x in [423, 477, 505] {
        c.rect(x - 2, 245, 5, 11, INK);
        c.jewel(x, 250, 4, COPPER);
        c.jewel(x, 250, 2, BRASS);
        c.dot(x, 250, GOLD);
    }
}

/// 28×28, anchored at the simulated centre. The two enamel rings surround
/// the real hitbox. The side vanes and the wind ribbon are decorative.
pub(super) fn target(c: &mut Canvas, frame: usize) {
    let x = 14;
    let y = 14;
    let beat = [0, 1, 2, 4, 5, 3, 2, 1][frame];
    c.glow(x, y - 1, 13, 0xe99135, 28 + 4 * beat);
    // Split brass feet on a spring below the dial.
    for dir in [-1, 1] {
        let base = x + 5 * dir;
        c.line(x + 2 * dir, y + 2, base, y + 6, INK);
        c.rect(base - 3, y + 5, 7, 2, INK);
        c.rect(base - 2, y + 5, 5, 1, BRASS);
        c.dot(base - 2, y + 5, GOLD);
        c.rect(base - 1, y + 6, 3, 1, RUST);
    }
    // Narrow faded red wind pennant, like the tall observatory banners.
    for i in 0..11 {
        let at = 6 + [0, 0, -1, -2, -1, 0, 1, 1][(frame + i / 2) % 8];
        let h = if i >= 9 { 2 } else { 4 };
        c.rect(15 + i as i32, at, 1, h, 0x592632);
        c.dot(15 + i as i32, at, 0xc16142);
        c.dot(15 + i as i32, at + 1, 0x99333d);
    }
    for dir in [-1, 1] {
        let a = x + dir * 9;
        c.rect(a - 1, y - 2, 3, 5, INK);
        c.rect(a, y - 1, 2, 3, COPPER);
        c.dot(a, y - 1, GOLD);
    }
    for v in -8i32..=8 {
        for u in -8i32..=8 {
            let r = u * u + v * v;
            let q = x + u;
            let h = y + v;
            if r > 64 || v > 6 {
                continue;
            }
            let light = u + v < 0;
            let col = match r {
                0..=2 => mix(0xffdb84, 0xffffce, beat, 5),
                3..=8 => 0x9e3433,
                9..=14 => {
                    if light {
                        0xffda8a
                    } else {
                        0xe29154
                    }
                }
                15..=23 => {
                    if light {
                        0xad4640
                    } else {
                        0x792d3a
                    }
                }
                24..=29 => SHADOW,
                30..=38 => {
                    if light {
                        0xeab46c
                    } else {
                        0x91553c
                    }
                }
                39..=48 => {
                    if light {
                        0x98593c
                    } else {
                        0x623637
                    }
                }
                _ => INK,
            };
            c.dot(q, h, col);
        }
    }
    for (a, b) in [(8, 14), (20, 14), (14, 8)] {
        c.dot(a, b, INK);
        c.dot(a, b - 1, GOLD);
    }
    c.jewel(x, 5, 3, INK);
    c.jewel(x, 5, 2, COPPER);
    c.jewel(x, 5, 1, 0xffc678);
    c.dot(x, 4, ICE);
}
