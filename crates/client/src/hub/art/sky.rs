//! The gap between two abandoned waterworks at dusk. Original Artificers
//! artwork by GPT-6.3 Astra. MIT OR Apache-2.0.
use super::*;

pub fn backdrop() -> Vec<u8> {
    let mut c = Canvas::scene();
    // Keep a broad expanse of low-contrast sky above the instruments.
    // The last band of warm sunlight is only a few cells deep.
    for (a, b, top, bottom) in [
        (0, 52, 0x0d2543, 0x17476b),
        (52, 86, 0x17476b, 0x4e6d9b),
        (86, 113, 0x4e6d9b, 0xcf829c),
        (113, 125, 0xcf829c, 0xec9988),
        (125, 165, 0xec9988, 0x514e76),
        (165, 288, 0x514e76, 0x1e273e),
    ] {
        for y in a..b {
            c.rect(
                0,
                y,
                W as i32,
                1,
                mix(top, bottom, (y - a) / 2, (b - a) / 2),
            );
        }
    }
    c.glow(260, 117, 88, 0xf69370, 54);
    c.glow(251, 72, 80, 0x52cbd1, 45);
    for i in 0..85 {
        let x = fleck(i, 5, 512);
        let y = fleck(i, 8, 97);
        c.tint(x, y, ICE, 22 + fleck(i, y, 66));
    }
    for (x, y, r) in [
        (38, 102, 1),
        (64, 91, 2),
        (116, 90, 1),
        (285, 48, 1),
        (311, 75, 1),
        (410, 99, 1),
        (468, 86, 1),
    ] {
        c.glow(x, y, 7, CYAN, 62);
        c.glint(x, y, r, 0xb2eee5);
        c.dot(x, y, 0xfcffdb);
    }
    let (mx, my) = (256, 77);
    c.glow(mx, my, 39, 0xfcd7a1, 42);
    for y in -20..=20 {
        for x in -20..=20 {
            let d = x * x + y * y;
            if d <= 373 {
                let offset = (x - 7) * (x - 7) + (y + 6) * (y + 6);
                if offset > 338 {
                    let base = mix(0xfff2bf, 0xffc99d, y + 5, 29);
                    let fade = if fleck(x / 2, 77 + y / 2, 14) == 0 {
                        1
                    } else {
                        0
                    };
                    c.dot(mx + x, my + y, mix(base, 0xe89281, fade, 6));
                } else if d > 346 && fleck(x, y, 7) < 2 {
                    c.tint(mx + x, my + y, 0xe9f1de, 120);
                }
            }
        }
    }
    for (x, y, r) in [
        (46, 113, 60),
        (121, 102, 33),
        (173, 85, 53),
        (178, 91, 39),
        (215, 105, 21),
        (327, 86, 55),
        (347, 80, 27),
        (343, 100, 49),
        (432, 104, 44),
        (472, 113, 66),
        (287, 114, 42),
        (188, 119, 68),
    ] {
        cloud(&mut c, x, y, r);
    }
    for (x, y, l) in [
        (217, 99, 19),
        (237, 95, 12),
        (271, 92, 18),
        (294, 97, 22),
        (231, 118, 50),
        (262, 109, 15),
    ] {
        c.rect(x, y, l, 1, mix(0x926e91, 0xffb491, y - 88, 33));
    }
    // The oldest arches have no surviving roadway between them.
    for (x, y, span, color) in [
        (34, 118, 56, 0x79577a),
        (106, 129, 53, 0x83617f),
        (178, 128, 43, 0x765b7c),
        (254, 130, 56, 0x92627c),
        (335, 126, 21, 0x775377),
        (417, 124, 42, 0x806184),
    ] {
        broken_bridge(&mut c, x, y, span, color);
    }
    ridge(&mut c, 149, 0x595379, 0x454e75);
    for (x, y, n) in [
        (209, 123, 18),
        (225, 134, 27),
        (266, 132, 9),
        (285, 137, 14),
        (322, 118, 24),
        (80, 119, 14),
        (455, 120, 12),
    ] {
        tower(&mut c, x, y, n, 4, 0x5b5378);
    }
    ridge(&mut c, 177, 0x323b62, 0x2c3c5c);
    ridge(&mut c, 208, 0x1e2c49, 0x17223c);
    // Receding silhouettes frame the two nearer floating islands.
    for (x, y, r) in [
        (82, 118, 12),
        (123, 105, 17),
        (216, 114, 4),
        (286, 102, 5),
        (334, 77, 4),
        (428, 96, 14),
    ] {
        island(&mut c, x, y, r, 0x4a5474);
    }
    ruins(&mut c);
    c.rgba
}

fn cloud(c: &mut Canvas, x: i32, y: i32, r: i32) {
    let base = mix(0x414774, 0xc07492, y - 76, 48);
    for k in 0..15 {
        let dx = fleck(x, k, 2 * r) - r;
        let height = (r - dx.abs()) / 8 + 1;
        let len = 2 + fleck(k, y, 12);
        let cy = y - height / 2 + fleck(x + k, y, 4);
        c.oval(x + dx, cy, len, height, base);
        if k % 3 == 0 {
            c.rect(x + dx - len, cy - height, len, 1, mix(base, 0xf4928e, 1, 3));
        }
        c.rect(
            x + dx - len,
            cy + height / 2,
            len + 4,
            1,
            mix(base, 0xffb692, 1, 4),
        );
    }
    c.rect(x - r / 2, y + 5, r, 1, mix(base, 0xffa491, 1, 3));
}

fn ridge(c: &mut Canvas, y: i32, top: Rgb, bottom: Rgb) {
    for x in 0..W as i32 {
        let mut h = y;
        for width in [37, 13, 4] {
            let k = x / width;
            let a = fleck(k, y + width, width);
            let b = fleck(k + 1, y + width, width);
            h -= (a + (b - a) * (x % width) / width) * 2 / 3;
        }
        let base = y + fleck(x / 55, y, 8);
        for v in h..base + 30 {
            c.dot(x, v, mix(top, bottom, v - h, 30));
        }
        if fleck(x, y, 31) == 0 {
            let ht = 4 + fleck(x, 1, 12);
            c.rect(x, h - ht, 3, ht + 3, top);
            c.rect(x + 1, h - ht - 2, 1, 4, top);
        }
    }
}

fn broken_bridge(c: &mut Canvas, x: i32, y: i32, span: i32, rock: Rgb) {
    for i in 0..span {
        let d = (i % 16 - 8).abs();
        let h = if d >= 7 {
            21 + fleck(i / 16, x, 5)
        } else {
            10 - (49 - d * d).isqrt()
        };
        let v = y + if i > span - 7 { fleck(i, 2, 4) } else { 0 };
        c.rect(x + i, v, 1, h, rock);
        c.dot(x + i, v, mix(rock, 0xa4c8b2, 1, 4));
    }
}
fn tower(c: &mut Canvas, x: i32, y: i32, height: i32, width: i32, rock: Rgb) {
    c.rect(x, y - height, width, height + 2, rock);
    c.rect(x - 1, y - height, width + 2, 2, rock);
    c.rect(x, y - height + 2, 1, height - 1, mix(rock, 0xa47985, 1, 4));
    c.rect(
        x - 2,
        y - height - 1,
        width + 4,
        1,
        mix(rock, 0x91a390, 1, 3),
    );
    c.rect(x + 2, y - height + 4, 1, 4, mix(rock, 0xeeac8c, 2, 3));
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
        if fleck(u, 24, 5) == 0 {
            c.rect(u, top - 3, 1, 3, shade);
            c.oval(u, top - 3, 2, 1, shade);
        }
    }
}

fn ruins(c: &mut Canvas) {
    let rock = 0x233553;
    // Left observatory: an arch intact between two broken roofs.
    tower(c, 170, 111, 9, 5, rock);
    tower(c, 181, 111, 31, 6, rock);
    tower(c, 192, 111, 20, 5, rock);
    tower(c, 209, 111, 18, 5, rock);
    broken_bridge(c, 193, 93, 20, rock);
    c.rect(186, 86, 10, 2, rock);
    c.rect(184, 78, 1, 5, 0x213044);
    island(c, 190, 111, 27, rock);
    // The far pump leans away from the break.
    for v in 0..32 {
        let u = 312 + v / 5;
        let w = match v {
            0..=4 => 7,
            5..=22 => 5,
            23..=28 => 7,
            _ => 8,
        };
        c.rect(u - w, 84 + v, w * 2, 1, rock);
        c.rect(u - w, 84 + v, 2, 1, 0x38516e);
        if v % 13 == 0 {
            c.rect(u - w - 1, 84 + v, w * 2 + 3, 2, 0x39455f);
        }
    }
    tower(c, 299, 115, 15, 5, rock);
    tower(c, 327, 115, 18, 5, rock);
    tower(c, 347, 109, 18, 4, rock);
    island(c, 314, 116, 23, rock);
    island(c, 345, 110, 11, rock);
    for j in 0..35 {
        c.dot(306 + j, 114 - j / 6 + j * (34 - j) / 30, rock);
    }
    for (x, y, h) in [
        (51, 136, 18),
        (62, 136, 10),
        (86, 151, 6),
        (438, 137, 24),
        (449, 137, 33),
        (454, 138, 12),
    ] {
        tower(c, x, y, h, 5, rock);
    }
    island(c, 54, 137, 22, rock);
    island(c, 89, 151, 10, rock);
    island(c, 447, 138, 21, rock);
    for (x, y) in [
        (178, 111),
        (179, 111),
        (181, 111),
        (203, 111),
        (322, 116),
        (323, 116),
        (342, 110),
        (455, 138),
    ] {
        for j in 0..43 {
            c.tint(x, y + j, 0x96d3dd, (114 - 3 * j + fleck(x, j, 30)).max(0));
        }
    }
}
