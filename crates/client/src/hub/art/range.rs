//! The workbench's last bay catches spent spells. Original pixel art by
//! GPT-6.3 Astra, MIT OR Apache-2.0. The metal lip is on the bedrock, never
//! in front of the powder or the two breakable stops.
use super::*;

const INLAY: Rgb = 0x437c79;
const BLUE: Rgb = 0x222c40;
const LIP: Rgb = 0xb5794f;
const SEAM: Rgb = 0x151824;
const SHADOW: Rgb = 0x382631;
const REED: Rgb = 0x725341;
const PATINA: Rgb = 0x224450;
const HOT: Rgb = 0xf6bc65;

// A shallow, riveted backboard beneath the library window. Keep the empty
// air above the sand dark so the little target reads against it in motion.
pub(super) fn back(c: &mut Canvas) {
    for x in 420..510 {
        let u = (x - 465i32).abs();
        let top = if u > 34 { 213 } else { 218 + (34 - u).min(5) };
        c.rect(x, top, 1, 254 - top, INK);
        c.dot(x, top, 0x8a5950);
        c.dot(x, top + 1, 0x452a32);
        c.rect(
            x,
            top + 3,
            1,
            251 - top,
            if x % 8 == 0 { SEAM } else { 0x242538 },
        );
        c.dot(x, top + 3, 0x413745);
    }
    for x in [422, 442, 474, 501] {
        c.rect(x - 1, 225, 4, 26, INK);
        c.rect(x, 226, 2, 25, 0x343041);
        c.dot(x, 227, REED);
    }
    // Two sockets on the rear wall support the actual stone and crystal
    // stops. When a shot breaks a stop the empty socket stays visible.
    for (x, span) in [(429, 6), (493, 5)] {
        c.rect(x - span, 222, 2 * span + 1, 25, INK);
        c.rect(x - span + 1, 223, 2 * span - 1, 22, 0x473545);
        c.rect(x - span + 2, 224, 2 * span - 3, 21, BLUE);
        c.rect(x - span, 226, 2 * span + 1, 2, 0x765043);
        for sign in [-1, 1] {
            let a = x + sign * (span - 1);
            c.rect(a, 224, 1, 21, COPPER);
            c.dot(a, 224, HOT);
            c.rect(a, 230, 1, 8, INLAY);
            c.dot(a, 239, GOLD);
        }
        c.glow(x, 225, 11, 0xe2a868, 28);
    }
    // Edge of the trough is behind the changing sand line.
    c.rect(420, 241, 90, 13, 0x442f36);
    c.rect(420, 241, 90, 1, REED);
    c.rect(420, 243, 90, 2, SHADOW);
    for x in (423..510).step_by(11) {
        c.rect(x, 245, 1, 9, 0x2b232f);
        c.dot(x + 3, 248, REED);
    }
}

/// Continue the original masonry to the far wall. The inset copper rail
/// descends exactly one course beneath the sand and returns up the jamb.
pub(super) fn front(c: &mut Canvas) {
    for x in [411, 502] {
        let y = if x == 411 { 236 } else { 254 };
        let w = if x == 411 { 9 } else { 10 };
        c.rect(x, y, w, 280 - y, INK);
        c.rect(x + 1, y + 1, w - 2, 277 - y, BLUE);
        c.rect(x + 1, y + 1, w - 2, 1, STEEL);
        c.rect(x + 2, y + 3, 2, 273 - y, 0x343d50);
    }
    // Stagger the lintel seams relative to the wall courses below.
    c.rect(420, 254, 92, 8, INK);
    for x in (420..512).step_by(16) {
        c.rect(x, 254, 15, 6, BLUE);
        c.rect(x, 254, 15, 1, 0x79707a);
        c.rect(x + 1, 255, 12, 1, STEEL);
        c.rect(x + 2, 258, 9, 1, 0x181a27);
    }
    // Bronze cylinder, recessed vent slats and shadow at the top of the
    // retaining wall, all underneath the lowest destructible cell.
    c.rect(420, 254, 92, 3, SHADOW);
    c.rect(420, 254, 92, 1, LIP);
    c.rect(420, 256, 92, 1, 0x724437);
    for x in [422, 445, 468, 491] {
        c.rect(x, 254, 5, 8, INK);
        c.rect(x + 1, 254, 3, 7, RUST);
        c.rect(x + 1, 254, 1, 5, COPPER);
        c.rect(x + 1, 254, 3, 1, HOT);
        c.dot(x + 2, 258, GOLD);
    }
    c.rect(419, 262, 93, 5, INK);
    c.rect(420, 262, 92, 1, REED);
    c.rect(422, 263, 90, 2, PATINA);
    c.rect(422, 263, 90, 1, INLAY);
    for x in [431, 472] {
        c.rect(x, 268, 23, 10, INK);
        c.rect(x + 1, 269, 21, 8, 0x12121f);
        for j in 0..7 {
            let a = x + 2 + 3 * j;
            c.line(a, 269, a - 1, 276, 0x364054);
            c.dot(a, 269, 0x58424a);
        }
        c.rect(x + 1, 277, 21, 1, 0x3b3642);
    }
    for x in [423, 462, 504] {
        c.rect(x - 4, 260, 9, 21, INK);
        c.rect(x - 3, 262, 7, 16, BLUE);
        c.rect(x - 2, 262, 1, 14, STEEL);
        c.rect(x - 3, 277, 7, 1, 0x3b384a);
        c.jewel(x, 265, 4, INK);
        c.jewel(x, 265, 3, COPPER);
        c.jewel(x, 265, 2, RUST);
        c.jewel(x, 265, 1, if x == 462 { INLAY } else { BRASS });
        c.dot(x, 264, GOLD);
    }
    c.rect(414, 236, 6, 19, INK);
    c.rect(415, 237, 4, 18, RUST);
    c.rect(417, 237, 1, 17, LIP);
    c.rect(411, 236, 9, 1, LIP);
    c.rect(411, 237, 5, 1, REED);
    for y in [241, 252] {
        c.rect(414, y, 6, 3, SHADOW);
        c.rect(415, y, 4, 1, COPPER);
        c.dot(416, y, HOT);
    }
    for (k, col) in [(0, INK), (1, INLAY), (2, PATINA), (3, INK)] {
        c.path(
            &[
                (406, 248 + k),
                (411, 248 + k),
                (411, 255 + k),
                (419, 262 + k),
            ],
            col,
        );
    }
    c.line(418, 254, 425, 254, LIP);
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
