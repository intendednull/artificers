//! The old tree around the orrery. Original pixel art by GPT-6.3 Astra, MIT OR Apache-2.0.
use super::*;

pub(super) fn draw(c: &mut Canvas) {
    crown(c);
    trunk(c);
    conduit(c);
    // Soft silver on the knotted ridges facing the sky.
    for (x, y) in [
        (49, 46),
        (63, 22),
        (73, 15),
        (86, 9),
        (89, 170),
        (91, 151),
        (99, 161),
        (110, 148),
        (113, 134),
        (121, 70),
        (130, 61),
        (151, 47),
        (152, 121),
        (155, 59),
        (163, 42),
        (172, 24),
        (183, 50),
    ] {
        c.tint(x, y, 0xffddae, 127);
        c.tint(x + 1, y - 1, 0xffe0c7, 80);
        c.tint(x + 2, y - 1, 0xffe0c7, 52);
    }
    foliage(c);
    shelf(c);
}

// Bark ridges. Knots give distance along the main axis, center and half-width.
// A cubic between knots keeps the sides of the flutes curved as they taper.
type Knot = (u8, u8, u8);
fn flute(c: &mut Canvas, upright: bool, light: i32, knots: &[Knot]) {
    const WOOD: [Rgb; 9] = [
        0x121421, 0x201d2b, 0x2b2734, 0x3c323d, 0x4d3e47, 0x694d4b, 0x896455, 0xb28364, 0xe1ab68,
    ];
    let seed = i32::from(knots[0].1);
    for (i, pair) in knots.windows(2).enumerate() {
        let a = knots[i.saturating_sub(1)];
        let [b, d] = [pair[0], pair[1]];
        let e = knots[(i + 2).min(knots.len() - 1)];
        for t in i32::from(b.0)..=i32::from(d.0) {
            let s = (t - i32::from(b.0)) * 64 / i32::from(d.0 - b.0);
            let curve = |a: u8, b: u8, d: u8, e: u8| {
                let [a, b, d, e] = [a, b, d, e].map(i32::from);
                let k = 2 * a - 5 * b + 4 * d - e + (3 * (b - d) + e - a) * s / 64;
                b + ((d - a + k * s / 64) * s + 64).div_euclid(128)
            };
            let mid = curve(a.1, b.1, d.1, e.1);
            let r = curve(a.2, b.2, d.2, e.2).max(0);
            let rough = fleck((t + seed) / 7, seed, 4) - 2;
            for u in -r..=r {
                let edge = (u * 3 + r).pow(2) / (3 * r * r).max(1);
                let p = fleck((t + u + seed) / 5, u + seed, 17);
                let mut value = light - edge;
                if u.abs() == r {
                    value = if r > 1 { 0 } else { light - 3 };
                } else if p < 2 {
                    value -= 2;
                } else {
                    value += rough.max(0) - fleck(mid + u, t, 8) / 7;
                }
                let (x, y) = if upright { (mid + u, t) } else { (t, mid + u) };
                c.dot(x, y, WOOD[value.clamp(0, 8) as usize]);
            }
        }
    }
}

fn crown(c: &mut Canvas) {
    // A limb curves over the smaller window, breaking around the gear.
    flute(
        c,
        true,
        4,
        &[
            (0, 95, 15),
            (11, 76, 17),
            (27, 59, 14),
            (39, 48, 15),
            (57, 41, 11),
            (68, 33, 5),
            (74, 29, 0),
        ],
    );
    flute(
        c,
        true,
        4,
        &[
            (0, 43, 2),
            (10, 46, 3),
            (20, 50, 5),
            (33, 51, 4),
            (42, 47, 0),
        ],
    );
    flute(
        c,
        true,
        5,
        &[
            (0, 88, 6),
            (14, 73, 7),
            (23, 60, 5),
            (39, 48, 6),
            (47, 41, 7),
            (61, 37, 3),
            (67, 36, 0),
        ],
    );
    flute(
        c,
        true,
        5,
        &[
            (0, 120, 8),
            (9, 95, 10),
            (17, 80, 9),
            (28, 72, 7),
            (39, 59, 6),
            (53, 49, 7),
            (65, 41, 3),
            (69, 38, 0),
        ],
    );
    flute(
        c,
        true,
        4,
        &[
            (0, 104, 6),
            (11, 93, 6),
            (20, 73, 6),
            (36, 64, 3),
            (43, 57, 0),
        ],
    );
    // The crown follows the lintel. Leave small pockets of blue between fronds.
    flute(
        c,
        true,
        4,
        &[
            (0, 182, 3),
            (10, 174, 6),
            (19, 162, 7),
            (29, 160, 6),
            (37, 152, 0),
        ],
    );
    flute(
        c,
        true,
        4,
        &[(0, 149, 2), (12, 157, 4), (23, 164, 3), (29, 163, 0)],
    );
    flute(
        c,
        false,
        4,
        &[
            (130, 55, 0),
            (142, 45, 11),
            (158, 33, 9),
            (180, 26, 8),
            (195, 22, 6),
            (209, 13, 6),
            (221, 14, 4),
            (236, 17, 4),
            (246, 15, 2),
        ],
    );
    flute(
        c,
        false,
        5,
        &[
            (145, 44, 0),
            (154, 34, 5),
            (178, 23, 4),
            (191, 23, 3),
            (209, 12, 3),
            (216, 11, 0),
        ],
    );
    flute(
        c,
        false,
        5,
        &[
            (207, 14, 0),
            (218, 12, 2),
            (229, 15, 3),
            (238, 16, 2),
            (246, 14, 0),
        ],
    );
}

fn trunk(c: &mut Canvas) {
    // The shadowed heart of the trunk and its buttresses.
    flute(
        c,
        true,
        2,
        &[
            (35, 153, 0),
            (48, 149, 17),
            (63, 138, 21),
            (78, 133, 22),
            (97, 137, 18),
            (111, 139, 25),
            (126, 135, 28),
            (143, 119, 27),
            (160, 105, 25),
            (177, 101, 29),
            (193, 102, 30),
            (210, 107, 27),
        ],
    );
    flute(
        c,
        true,
        3,
        &[
            (103, 155, 0),
            (117, 164, 1),
            (128, 163, 2),
            (138, 157, 2),
            (145, 146, 0),
        ],
    );
    flute(
        c,
        true,
        4,
        &[
            (22, 188, 0),
            (39, 163, 8),
            (59, 149, 9),
            (72, 141, 8),
            (93, 139, 6),
            (119, 132, 9),
            (139, 123, 8),
            (162, 122, 7),
            (181, 117, 8),
            (195, 126, 7),
            (210, 128, 8),
        ],
    );
    flute(
        c,
        true,
        4,
        &[
            (44, 145, 0),
            (62, 133, 7),
            (78, 127, 6),
            (91, 126, 7),
            (104, 118, 6),
            (120, 119, 6),
            (134, 108, 7),
            (146, 89, 9),
            (165, 81, 6),
            (181, 73, 6),
            (195, 68, 0),
        ],
    );
    flute(
        c,
        true,
        3,
        &[
            (121, 149, 0),
            (143, 133, 7),
            (161, 120, 10),
            (178, 115, 9),
            (190, 110, 9),
            (200, 96, 8),
            (210, 90, 9),
        ],
    );
    flute(
        c,
        true,
        5,
        &[
            (123, 127, 0),
            (135, 113, 6),
            (151, 97, 10),
            (161, 87, 8),
            (170, 77, 9),
            (183, 73, 3),
            (191, 72, 0),
        ],
    );
    flute(
        c,
        true,
        4,
        &[
            (121, 117, 0),
            (136, 106, 3),
            (143, 93, 6),
            (154, 86, 6),
            (162, 81, 0),
        ],
    );
    // Outer twist cuts back in front of the sap channel at the crook.
    flute(
        c,
        true,
        5,
        &[
            (50, 167, 0),
            (63, 159, 5),
            (76, 149, 8),
            (91, 147, 7),
            (103, 151, 8),
            (116, 152, 7),
            (126, 149, 4),
            (134, 142, 0),
        ],
    );
    flute(
        c,
        true,
        4,
        &[
            (38, 160, 0),
            (56, 140, 8),
            (66, 129, 8),
            (82, 123, 7),
            (96, 126, 6),
            (103, 126, 0),
        ],
    );
    flute(
        c,
        true,
        5,
        &[
            (81, 136, 0),
            (91, 132, 4),
            (111, 125, 6),
            (127, 120, 9),
            (147, 110, 7),
            (162, 96, 8),
            (181, 88, 7),
            (198, 79, 5),
            (205, 78, 0),
        ],
    );
    flute(
        c,
        true,
        5,
        &[
            (54, 135, 0),
            (65, 120, 9),
            (79, 116, 6),
            (93, 119, 5),
            (103, 119, 0),
        ],
    );
    flute(
        c,
        false,
        6,
        &[
            (118, 81, 0),
            (120, 72, 3),
            (128, 64, 6),
            (141, 59, 6),
            (153, 46, 7),
            (164, 44, 5),
            (178, 50, 4),
            (191, 46, 3),
            (202, 45, 2),
            (215, 41, 1),
            (222, 36, 0),
        ],
    );
}

fn twist(c: &mut Canvas) {
    flute(
        c,
        true,
        5,
        &[
            (94, 153, 0),
            (105, 158, 5),
            (119, 156, 8),
            (129, 147, 11),
            (139, 131, 10),
            (151, 121, 10),
            (163, 105, 12),
            (175, 94, 10),
            (188, 89, 10),
            (205, 82, 6),
            (210, 80, 0),
        ],
    );
    flute(
        c,
        true,
        5,
        &[
            (108, 163, 0),
            (123, 162, 2),
            (136, 151, 6),
            (146, 134, 3),
            (159, 127, 4),
            (174, 117, 7),
            (183, 115, 4),
            (192, 117, 0),
        ],
    );
    flute(
        c,
        true,
        5,
        &[
            (112, 154, 0),
            (121, 150, 3),
            (134, 130, 5),
            (145, 119, 4),
            (157, 104, 8),
            (164, 96, 6),
            (182, 89, 4),
            (189, 84, 0),
        ],
    );
    flute(
        c,
        true,
        4,
        &[
            (136, 132, 0),
            (149, 127, 5),
            (162, 111, 5),
            (179, 104, 5),
            (186, 99, 4),
            (196, 94, 0),
        ],
    );
}

// A pair of vitreous channels in worn iron, converging above the anvil.
fn conduit(c: &mut Canvas) {
    c.rect(171, 180, 5, 7, INK);
    c.rect(172, 181, 2, 5, COPPER);
    pipe(
        c,
        &[
            (138, 110),
            (138, 135),
            (134, 146),
            (134, 155),
            (137, 163),
            (143, 168),
        ],
    );
    pipe(
        c,
        &[
            (147, 94),
            (145, 105),
            (144, 133),
            (141, 148),
            (142, 158),
            (144, 168),
            (147, 174),
            (153, 178),
            (173, 178),
            (179, 180),
            (183, 184),
            (187, 194),
            (190, 197),
            (195, 199),
            (222, 199),
        ],
    );
    twist(c);
    // Occasional fissures of sap where the tree has overgrown the metal.
    for points in [
        &[(53, 55), (57, 45), (64, 39), (70, 31), (74, 28), (78, 20)][..],
        &[
            (131, 57),
            (141, 53),
            (145, 47),
            (152, 40),
            (156, 34),
            (161, 30),
            (163, 22),
            (161, 15),
        ],
        &[(147, 91), (150, 83), (156, 76), (163, 72)],
        &[(228, 16), (232, 17), (239, 16)],
    ] {
        for &(x, y) in points {
            c.glow(x, y, 7, 0xff790c, 42);
        }
        c.path(points, 0xbf702d);
    }
    for seam in [
        &[(64, 39), (67, 36), (67, 35), (70, 33), (70, 31), (73, 29)][..],
        &[(138, 54), (142, 52), (144, 48), (149, 43), (152, 42)],
        &[(156, 34), (161, 30), (162, 26)],
        &[(232, 17), (236, 16)],
    ] {
        c.path(seam, 0xffb433);
    }
    for (x, y) in [
        (70, 31),
        (145, 47),
        (163, 22),
        (147, 94),
        (134, 155),
        (156, 178),
        (187, 194),
        (211, 199),
    ] {
        c.glow(x, y, 10, 0xff720d, 55);
        c.glow(x, y, 4, 0xff9c1b, 101);
        c.dot(x, y, 0xffeb94);
    }
    for (x, y, len, vertical) in [
        (140, 111, 9, false),
        (145, 107, 8, false),
        (143, 133, 8, false),
        (144, 167, 8, false),
        (167, 178, 6, true),
        (201, 199, 6, true),
    ] {
        clamp(c, x, y, len, vertical);
    }
}

fn pipe(c: &mut Canvas, points: &[(i32, i32)]) {
    for (radius, dy, color) in [
        (4i32, 0, INK),
        (3, 0, 0x4d4044),
        (2, 1, 0x211e2b),
        (1, 0, 0x844125),
    ] {
        for v in -radius..=radius {
            let w = (radius * radius - v * v).isqrt();
            for u in -w..=w {
                for p in points.windows(2) {
                    let (x, y) = p[0];
                    let (a, b) = p[1];
                    c.line(x + u, y + dy + v, a + u, b + dy + v, color);
                }
            }
        }
    }
    c.path(points, 0xffab2f);
}

fn clamp(c: &mut Canvas, x: i32, y: i32, len: i32, vertical: bool) {
    for u in -len..=len {
        let band = match u.abs() {
            0 => GOLD,
            1 => 0xcb7640,
            2 | 3 => 0x76463c,
            _ => 0x4b3738,
        };
        for v in -3..=3 {
            let color = match v {
                _ if u.abs() == len => INK,
                -2 => mix(band, GOLD, 2, 5),
                -1..=0 => band,
                1 => mix(band, INK, 1, 3),
                2 => 0x292433,
                _ => INK,
            };
            let (a, b) = if vertical { (v, u) } else { (u, v) };
            c.dot(x + a, y + b, color);
        }
    }
    for d in [2 - len, len - 2] {
        let (x, y) = if vertical { (x, y + d) } else { (x + d, y) };
        c.jewel(x, y, 1, INK);
        c.dot(x, y, 0x6e716c);
        c.dot(x, y - 1, BRASS);
    }
}

// The old shelf tilts up at both ends. Each pleat runs from the stem to the lip.
fn shelf(c: &mut Canvas) {
    c.oval(134, 96, 7, 4, 0x2d2129);
    for (i, (rim, crown)) in [
        (93, 92),
        (92, 91),
        (92, 90),
        (91, 90),
        (91, 89),
        (90, 89),
        (90, 88),
        (90, 88),
        (90, 88),
        (90, 88),
        (91, 89),
        (91, 89),
        (91, 89),
        (92, 88),
        (92, 88),
        (92, 87),
        (92, 87),
        (92, 86),
        (92, 86),
        (92, 85),
        (92, 85),
        (91, 85),
        (91, 86),
        (91, 86),
        (91, 87),
        (90, 87),
        (90, 87),
        (89, 87),
        (89, 87),
        (88, 87),
        (88, 87),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 121 + i as i32;
        let foot = 99 - (x - 135).pow(2) / 23;
        c.rect(x, crown - 1, 1, foot - crown + 2, 0x42262a);
        for y in rim + 1..foot {
            let v = 12 * (x - 135) / (100 - y);
            let shade = if (v + 1).rem_euclid(5) < 2 {
                0xa67446
            } else {
                0xf9d480
            };
            c.dot(x, y, mix(0x5a3731, shade, 99 - y, 8));
        }
        for y in crown..rim {
            let a = (y - crown) * 4 / (rim - crown);
            c.dot(x, y, mix(0x87431e, 0xee9725, a + fleck(x, y, 2), 4));
        }
        c.dot(x, rim, 0xffe9a3);
        if (126..=132).contains(&x) || (140..=144).contains(&x) {
            c.dot(x, rim - 1, 0xffbe49);
        }
    }
    for (x, y, r) in [(125, 99, 4), (131, 104, 2)] {
        c.oval(x, y, r + 1, r, 0x242229);
        c.line(x, y, x + 1, y + r + 1, 0x765632);
        c.line(x - 1, y, x, y + r, 0xc5ae6a);
        c.dot(x + 1, y + r + 1, 0xc5ae6a);
        c.oval(x, y, r, r - 1, 0x58502a);
        c.oval(x - 1, y - 1, r - 1, (r - 2).max(1), 0x8e8f34);
        c.oval(x - 1, y - 1, (r - 2).max(1), 1, 0xbdb747);
        c.dot(x - 1, y - 2, 0xe0d371);
        c.dot(x + 1, y + 1, 0xc1a95b);
    }
    // Sparse, quiet hyphae only below the buttons and on the high fork.
    for (a, b, d, e) in [
        (118, 131, 119, 125),
        (119, 125, 124, 120),
        (124, 120, 125, 117),
        (126, 116, 128, 114),
        (122, 122, 122, 119),
        (122, 119, 120, 117),
        (119, 127, 118, 125),
        (118, 124, 118, 121),
        (123, 121, 126, 120),
        (126, 120, 128, 117),
        (120, 124, 122, 126),
        (124, 119, 123, 115),
        (175, 42, 181, 36),
        (181, 36, 187, 34),
        (188, 34, 193, 31),
        (181, 36, 180, 33),
        (180, 33, 178, 31),
        (182, 36, 186, 39),
        (186, 34, 189, 36),
        (182, 35, 184, 32),
    ] {
        c.line(a, b, d, e, if a % 2 == 0 { 0xb57a2c } else { 0x88602c });
    }
}

// Three-lobed sprays. The lower gold fans hang clear of the dark lintel.
fn spray(c: &mut Canvas, x: i32, y: i32, light: i32, autumn: bool) {
    let palette = if autumn {
        [
            0x553633, 0x754328, 0x995726, 0xbc722b, 0xdf972f, 0xffb741, 0xffcd58,
        ]
    } else {
        [
            0x172330, 0x22383b, 0x34453e, 0x4b593e, 0x6b7740, 0x999643, 0xb3a648,
        ]
    };
    for d in [-1, 1, 0] {
        let h = (if d == 0 { 5 } else { 3 }) + fleck(x + d, y, 3);
        for j in 0..=h {
            let w = match j * 6 / h {
                0 | 6 => 0,
                1 | 5 => 1,
                _ => 2,
            };
            let u = x + d * (j + 1);
            let v = y + j + d * (x % 3 - 1);
            for k in -w..=w {
                let shade = light + i32::from(k < 0) - j * 2 / h - i32::from(d > 0);
                c.dot(u + k, v, palette[shade.clamp(0, 6) as usize]);
            }
        }
    }
}

fn foliage(c: &mut Canvas) {
    for points in [
        &[(47, 22), (47, 13), (58, 2)][..],
        &[(48, 19), (38, 14), (32, 5)],
        &[(103, 6), (117, 9), (126, 6), (136, 0)],
        &[(138, 51), (132, 45), (116, 40), (106, 39)],
        &[(203, 17), (210, 4), (214, 0)],
        &[(184, 48), (190, 52), (192, 58), (188, 65)],
        &[(190, 52), (198, 50), (204, 50), (212, 56), (215, 64)],
        &[(212, 56), (218, 58), (222, 62)],
        &[(199, 45), (204, 47), (208, 50)],
        &[(214, 42), (221, 40), (225, 34), (231, 32), (239, 31)],
    ] {
        c.path(points, 0x462d34);
    }
    for (x, y, len) in [
        (65, 39, 32),
        (68, 37, 23),
        (108, 40, 8),
        (114, 42, 12),
        (126, 44, 9),
    ] {
        for i in 0..len {
            let u = x + fleck(x, i / 3, 2);
            c.tint(u, y + i, 0x666a37, 194);
            if i % 5 == 2 {
                c.tint(u - 1, y + i + 1, 0x79803f, 166);
            }
        }
    }
    for (x, y, light) in [
        (18, 4, 2),
        (23, 0, 3),
        (29, 5, 2),
        (34, 0, 4),
        (39, 2, 2),
        (28, 0, 2),
        (21, 8, 3),
        (34, 7, 2),
        (42, 0, 3),
        (53, 5, 3),
        (57, 8, 2),
        (63, 10, 3),
        (67, 4, 3),
        (60, 7, 2),
        (71, 2, 3),
        (117, 3, 3),
        (121, 4, 3),
        (130, 6, 2),
        (133, 0, 3),
        (148, 0, 2),
        (129, 1, 1),
        (136, 8, 1),
        (140, 0, 3),
        (146, 4, 3),
        (144, 9, 2),
        (155, 0, 2),
        (159, 10, 2),
        (161, 0, 3),
        (164, 5, 2),
        (167, 2, 3),
        (172, 6, 2),
        (170, 0, 2),
        (177, 7, 2),
        (185, 3, 2),
        (192, 9, 3),
        (192, 0, 2),
        (198, 6, 3),
        (205, 0, 1),
        (188, 6, 2),
        (200, 1, 2),
        (205, 3, 2),
        (216, 0, 3),
        (229, 0, 2),
        (237, 3, 3),
        (32, 57, 3),
        (31, 54, 3),
        (37, 64, 2),
        (31, 62, 3),
        (40, 60, 3),
        (50, 38, 2),
        (62, 39, 2),
        (47, 35, 3),
        (54, 37, 3),
        (51, 33, 4),
        (106, 40, 2),
        (110, 38, 4),
        (113, 40, 2),
        (117, 37, 3),
        (108, 39, 3),
        (116, 39, 4),
        (124, 42, 2),
        (130, 47, 2),
        (115, 42, 2),
        (141, 71, 1),
        (147, 68, 2),
        (151, 62, 2),
    ] {
        spray(c, x, y, light, false);
    }
    for (x, y) in [
        (88, 152),
        (95, 147),
        (105, 138),
        (117, 110),
        (123, 143),
        (128, 140),
        (111, 194),
        (107, 196),
        (118, 186),
    ] {
        for j in 0..5 {
            let a = x + fleck(x, j, 6) - 3;
            let b = y + fleck(y, j, 7) - 3;
            c.oval(a, b, 2, 2, 0x333832);
            c.line(a - 1, b, a + 1, b - 2, 0x5a5c31);
            c.dot(a + 1, b - 2, 0x898040);
        }
    }
    for (x, y, light) in [
        (48, 1, 3),
        (56, 3, 4),
        (106, 5, 3),
        (114, 0, 4),
        (124, 2, 4),
        (128, 12, 4),
        (212, 6, 3),
        (220, 0, 3),
        (188, 65, 4),
        (195, 59, 4),
        (209, 55, 5),
        (214, 65, 4),
        (222, 61, 4),
        (202, 49, 3),
        (212, 45, 4),
        (219, 48, 4),
        (218, 37, 3),
        (227, 33, 4),
        (238, 31, 4),
    ] {
        spray(c, x, y, light, true);
    }
}
