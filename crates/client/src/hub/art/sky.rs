//! Beyond the broken aqueduct. All distances are in Lab pixels.
use super::*;

pub fn backdrop() -> Vec<u8> {
    let mut c = Canvas::scene();
    for (y0, y1, top, bottom) in [
        (0, 54, 0x0c142d, 0x204363),
        (54, 99, 0x204363, 0x56799b),
        (99, 138, 0x56799b, 0xdf9892),
        (138, 190, 0xdf9892, 0x48496a),
        (190, 288, 0x48496a, 0x151929),
    ] {
        for y in y0..y1 {
            c.rect(
                0,
                y,
                W as i32,
                1,
                mix(top, bottom, (y - y0) / 2, (y1 - y0) / 2),
            );
        }
    }
    c.glow(250, 116, 91, 0xffb89a, 82);
    c.glow(268, 66, 69, 0x70e6dc, 52);
    for i in 0..430 {
        let x = fleck(i, 5, 512);
        let y = fleck(i, 8, 100);
        c.tint(x, y, ICE, 40 + fleck(x, y, 130));
    }
    for (x, y) in [(206, 67), (323, 82), (280, 46), (62, 90), (451, 97)] {
        c.glow(x, y, 6, CYAN, 61);
        c.glint(x, y, 1, 0xcef1ed);
    }
    // The new moon. A thin atmospheric rim continues into the shadow.
    let (mx, my) = (258, 76);
    c.glow(mx, my, 36, 0xffdfb1, 74);
    for y in -20..=20 {
        for x in -20..=20 {
            let d = x * x + y * y;
            if d <= 385 {
                let shadow = (x - 6) * (x - 6) + (y + 6) * (y + 6);
                if shadow > 350 {
                    c.dot(mx + x, my + y, mix(0xfff6ce, 0xffc49f, y + 10, 32));
                } else {
                    c.tint(mx + x, my + y, 0xb8e0dc, if d > 354 { 115 } else { 30 });
                }
            }
        }
    }
    // Wind-sheared clouds, darkest above the warm horizon.
    for (x, y, r) in [
        (62, 109, 46),
        (157, 82, 56),
        (172, 88, 35),
        (209, 105, 34),
        (287, 93, 29),
        (344, 75, 49),
        (336, 107, 40),
        (462, 98, 46),
        (257, 127, 68),
    ] {
        let base = mix(0x354f79, 0xd58793, y - 81, 47);
        for i in 0..10 {
            let dx = fleck(x, i, 2 * r) - r;
            let h = (r - dx.abs()) / 6 + 1;
            let len = 3 + fleck(i, y, 16);
            let cy = y - h / 2 + fleck(x + i, y, 4);
            c.oval(x + dx, cy, len, h, base);
            c.rect(
                x + dx - len,
                cy + h - 1,
                len + 6,
                1,
                mix(base, 0xffcaac, 1, 3),
            );
        }
        c.rect(x - r / 2, y + 6, r, 1, mix(base, 0xffc199, 2, 3));
    }
    // Successive ridgelines dissolve into the mist.
    for (level, color) in [(144, 0x8b7186), (161, 0x5d5c7b), (182, 0x393e5e)] {
        for x in 0..512 {
            let mut h = level;
            for s in [34, 12, 5] {
                let k = x / s;
                let a = fleck(k, level + s, s);
                let b = fleck(k + 1, level + s, s);
                h -= a + (b - a) * (x % s) / s;
            }
            c.rect(x, h, 1, 228 - h, color);
            if fleck(x, level, 23) == 0 {
                let height = 5 + fleck(x, 14, 21);
                c.rect(x, h - height, 4, height + 7, color);
                c.rect(x + 1, h - height - 3, 2, 4, color);
            }
        }
    }
    for (x, y, r) in [
        (102, 109, 16),
        (223, 111, 6),
        (280, 105, 5),
        (332, 77, 7),
        (422, 102, 13),
    ] {
        island(&mut c, x, y, r, 0x4a5473);
    }
    ruins(&mut c);
    for i in 0..8 {
        let x = 216 + fleck(i, 77, 32);
        let y = 76 + fleck(i, 51, 15);
        c.path(&[(x - 2, y), (x, y + 1), (x + 2, y - 1)], 0x374965);
    }
    c.rgba
}

fn island(c: &mut Canvas, x: i32, y: i32, r: i32, rock: Rgb) {
    for i in -r..=r {
        let u = x + i;
        let h = (r - i.abs()) * 4 / 5 + fleck(u / 4, y, r / 2) + fleck(u, y, 4);
        let top = y - fleck(u / 3, y, 3);
        let shade = mix(rock, 0x16213a, fleck(u / 3, y, 4), 8);
        c.rect(u, top, 1, h, shade);
        c.rect(u, top, 1, 2, mix(rock, 0x91c6b5, 1, 4));
        if fleck(u, y, 7) == 0 {
            c.rect(u, top + h + 3, 1, 2, rock);
        }
        if fleck(u, 24, 4) == 0 {
            c.rect(u, top - 3, 1, 3, shade);
            c.oval(u, top - 3, 2, 1, shade);
        }
    }
}

fn ruins(c: &mut Canvas) {
    let rock = 0x293854;
    // The broken aqueduct, with its last uninterrupted curtain of water.
    for (x, h, w) in [(171, 8, 6), (181, 23, 8), (191, 14, 4), (203, 18, 4)] {
        c.rect(x, 110 - h, w, h + 2, rock);
        c.rect(x, 110 - h, 1, h, 0x50627b);
        c.rect(x, 108 - h, w - 2, 2, rock);
        c.rect(x + 2, 115 - h, 1, 4, 0xd79789);
    }
    for d in 0i32..=10 {
        let h = 9 - (25 - (d - 5) * (d - 5)).isqrt();
        c.rect(193 + d, 92, 1, h, rock);
    }
    c.rect(180, 87, 11, 3, rock);
    c.rect(183, 78, 1, 9, rock);
    island(c, 189, 110, 22, rock);

    // The leaning lighthouse. Its magic still works, though the island's split.
    for j in 0..38 {
        let u = 311 + j / 5;
        let w = match j {
            0..=5 => 6,
            6..=27 => 5,
            28..=34 => 7,
            _ => 9,
        };
        c.rect(u - w, 79 + j, w * 2, 1, rock);
        c.rect(u - w, 79 + j, 2, 1, 0x405572);
        if j % 14 == 0 {
            c.rect(u - w - 1, 79 + j, w * 2 + 2, 2, 0x39455f);
        }
        if (5..=13).contains(&j) {
            c.dot(u, 79 + j, 0x84c6bf);
        }
    }
    c.rect(310, 73, 2, 6, rock);
    c.glow(311, 74, 8, 0x92fff1, 83);
    c.glint(311, 74, 1, 0xe9ffdd);
    c.rect(296, 108, 5, 12, rock);
    c.rect(297, 100, 2, 12, rock);
    island(c, 313, 117, 23, rock);
    island(c, 338, 102, 7, rock);
    // A chain of hanging roots.
    for j in 0..35 {
        c.dot(300 + j, 115 - j / 3 + j * (34 - j) / 22, rock);
    }

    for (x, y, h) in [
        (45, 137, 18),
        (59, 137, 9),
        (86, 150, 6),
        (436, 133, 25),
        (445, 133, 31),
        (452, 133, 12),
    ] {
        c.rect(x, y - h, 5, h + 5, rock);
        c.rect(x + 1, y - h - 4, 2, 7, rock);
        c.rect(x - 1, y - h + 3, 7, 1, 0x405572);
        c.rect(x + 2, y - h + 7, 1, 4, 0xd29983);
    }
    island(c, 52, 137, 19, rock);
    island(c, 89, 150, 10, rock);
    island(c, 446, 133, 20, rock);
    for x in [177, 178, 180, 181, 325, 327, 459, 460] {
        let y = if x < 250 {
            110
        } else if x < 400 {
            117
        } else {
            133
        };
        for j in 0..48 {
            c.tint(x, y + j, 0x97edeb, 141 - 3 * j + fleck(x, j, 30));
        }
    }
}
