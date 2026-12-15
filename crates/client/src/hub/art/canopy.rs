//! The other end of the living conduit. Original pixel art for Artificers,
//! GPT-6.3 Astra, MIT OR Apache-2.0. All growth is painted once, in Lab cells.
use super::*;

const LEAF: Rgb = 0x596334;
const MOSS: Rgb = 0x697134;
const PEAR: Rgb = 0xc6db83;

pub(super) fn roof(c: &mut Canvas) {
    // Following the old arch, the bare end disappears into the stone shoulder.
    let branch = [
        (246, 13),
        (268, 16),
        (289, 11),
        (303, 14),
        (333, 10),
        (348, 17),
        (367, 17),
        (403, 0),
    ];
    for (dy, ink) in [
        (4, INK),
        (3, RUST),
        (2, 0x603b32),
        (1, 0x764733),
        (0, 0x49303a),
        (-1, 0x43303a),
        (-2, INK),
    ] {
        for pair in branch.windows(2) {
            c.line(pair[0].0, pair[0].1 + dy, pair[1].0, pair[1].1 + dy, ink);
        }
    }
    for x in [276, 332, 365] {
        let y = match x {
            276 => 15,
            332 => 11,
            _ => 17,
        };
        c.line(x - 2, y - 3, x, y + 5, RUST);
        c.line(x - 1, y - 3, x + 1, y + 5, COPPER);
        c.dot(x, y - 1, BRASS);
    }
    c.path(
        &[(344, 16), (358, 25), (378, 22), (406, 32), (424, 20)],
        0x3e2930,
    );
    c.path(&[(386, 10), (408, 5), (424, 11), (433, 10)], 0x50303b);
    c.path(&[(409, 19), (427, 29), (447, 20), (462, 21)], 0x211e2d);
    // Irregular groups of ochre leaves, deep shadows behind the crown.
    for (x, y, r, lit) in [
        (253, 0, 16, false),
        (270, 1, 14, false),
        (286, 3, 17, false),
        (306, 0, 17, false),
        (327, 2, 14, false),
        (342, 5, 19, false),
        (361, 2, 20, false),
        (380, 1, 18, false),
        (398, 0, 16, false),
        (419, 0, 14, false),
        (432, 2, 13, false),
        (489, 0, 11, false),
        (282, 6, 5, true),
        (308, 2, 11, true),
        (329, 7, 9, true),
        (346, 10, 12, true),
        (359, 15, 8, true),
        (375, 11, 11, true),
        (390, 8, 13, true),
        (412, 5, 7, true),
        (425, 13, 6, true),
        (337, 21, 6, true),
        (361, 24, 5, true),
        (371, 19, 7, false),
        (396, 16, 7, false),
        (400, 23, 4, true),
        (413, 31, 5, false),
        (426, 30, 4, false),
        (456, 12, 6, false),
        (490, 12, 5, false),
    ] {
        tuft(c, x, y, r, lit);
    }
    for (x, y) in [
        (306, 14),
        (322, 20),
        (343, 29),
        (381, 31),
        (393, 26),
        (398, 29),
        (434, 18),
        (482, 18),
    ] {
        leaf(
            c,
            x,
            y,
            if x < 423 { 0xca8234 } else { LEAF },
            if x % 2 == 0 { 1 } else { -1 },
        );
    }
}

fn tuft(c: &mut Canvas, x: i32, y: i32, r: i32, lit: bool) {
    let palette = if lit {
        [0x694332, 0x93582a, 0xc07d30, 0xe39a34, 0xfaba42]
    } else {
        [0x102433, 0x172f30, 0x264333, 0x364f35, 0x4a5d2e]
    };
    c.oval(x, y, r, (r * 4 / 7).max(1), palette[0]);
    for j in 0..r * 2 {
        let a = fleck(j, x, 2 * r) - r;
        let b = fleck(y, j, r + 2) - r / 2;
        let sun = (fleck(x + j, y, 4) + i32::from(b > 1 && j % 3 != 0)).min(4);
        let h = 1 + fleck(j, x + y, 3);
        let px = x + a;
        let py = y + b;
        c.rect(px, py, 3, h, palette[sun as usize]);
        c.dot(px - 1, py + 1, palette[sun as usize]);
        if j % 3 != 0 {
            let edge = palette[(sun + 1).min(4) as usize];
            c.rect(px + 1, py + 2, 2, 2, edge);
            c.dot(px + 2, py + 4, edge);
            if j % 2 == 0 {
                c.dot(px + 3, py + 2, edge);
            }
        }
    }
}

fn leaf(c: &mut Canvas, x: i32, y: i32, k: Rgb, dir: i32) {
    c.line(x, y, x + dir * 2, y + 3, k);
    c.rect(x + dir, y + 1, 2, 2, k);
    c.dot(x + dir, y + 2, mix(k, GOLD, 1, 3));
}

/// Tiny curls at cracks and wet ledges. There are deliberately no
/// independent particles or isolated sprouts in the middle of the sky.
pub(super) fn moss(c: &mut Canvas, x: i32, y: i32, width: i32) {
    for u in x..x + width {
        let depth = fleck(u / 3, y, 4) + fleck(u, y, width.clamp(2, 4));
        for v in -1..depth {
            let col = match v {
                -1 if fleck(u, y, 4) == 0 => MOSS,
                -1 => LEAF,
                0 => 0x43532d,
                _ if v + 1 < depth => 0x2c4232,
                _ => 0x1b2c30,
            };
            c.tint(u, y + v, col, 205);
        }
        if fleck(u * 2, y, 7) == 0 {
            leaf(c, u, y - 3, LEAF, 1);
        }
    }
}

pub(super) fn ledges(c: &mut Canvas) {
    for (x, y, w) in [
        (18, 32, 11),
        (22, 107, 9),
        (363, 112, 12),
        (379, 113, 9),
        (397, 184, 13),
        (486, 108, 8),
        (434, 184, 13),
        (469, 184, 7),
        (26, 165, 7),
        (472, 146, 13),
        (495, 208, 11),
    ] {
        moss(c, x, y, w);
    }
    // A bent celadon bell. The dark inner rim reads against the patinated
    // stone, and each of the gills converges at the top of its stem.
    c.glow(374, 105, 12, 0xc9e585, 37);
    c.glow(382, 108, 8, 0xffdf95, 30);
    c.path(&[(375, 112), (373, 109), (371, 105), (372, 101)], 0x1d2f2f);
    c.path(&[(376, 112), (375, 109), (372, 105), (373, 101)], 0x738050);
    c.path(&[(376, 109), (373, 104), (373, 101)], 0xc7cf80);
    // Marks are individual screen pixels. Dots leave the silhouette open.
    for (j, row) in [
        ".....aa......",
        "....abbc.....",
        "...abbbcd....",
        "..abccbcdd...",
        "..abccbbced..",
        ".abccbbcceee.",
        "abbbbcdeeeeea",
        "abfghgghgggfa",
        ".ebbfgghgffe.",
        "...eeeeee....",
    ]
    .iter()
    .enumerate()
    {
        for (i, b) in row.bytes().enumerate() {
            let k = match b {
                b'a' => 0x243235,
                b'b' => 0x648676,
                b'c' => 0x88b3a0,
                b'd' => 0xb4c393,
                b'e' => 0x465742,
                b'f' => 0x899653,
                b'g' => PEAR,
                b'h' => 0xfff1a5,
                _ => continue,
            };
            c.dot(367 + i as i32, 94 + j as i32, k);
        }
    }
    // The smaller cap is round and ivory. A darker crescent at its foot
    // keeps the two different species distinct at landscape phone scale.
    c.path(&[(377, 112), (380, 110), (381, 106)], 0x41482e);
    c.path(&[(378, 112), (381, 110), (382, 106)], 0xb7ac68);
    c.oval(382, 106, 4, 3, 0x383327);
    c.oval(382, 106, 3, 2, 0x939869);
    c.oval(381, 105, 2, 1, 0xe9d9a0);
    c.dot(381, 104, 0xffedbc);
    c.rect(380, 107, 4, 1, 0x585331);
    c.dot(383, 107, PEAR);
    c.tint(382, 108, GOLD, 128);
    // A small irregular mycelium network, rooted beneath this colony. The
    // brightest points are the junctions and the rest recedes into cracks.
    c.glow(375, 119, 10, 0xeaa036, 25);
    for path in [
        &[
            (375, 110),
            (377, 113),
            (374, 115),
            (375, 119),
            (377, 120),
            (378, 123),
            (381, 126),
        ][..],
        &[(375, 118), (372, 119), (370, 118), (367, 120)],
        &[(374, 117), (379, 116), (381, 114)],
        &[(377, 120), (381, 119), (382, 121)],
        &[(378, 123), (375, 125), (375, 128)],
        &[(372, 119), (373, 122), (371, 125)],
    ] {
        c.path(path, 0xa26a2b);
    }
    for (u, v) in [
        (375, 118),
        (377, 120),
        (375, 115),
        (370, 118),
        (378, 123),
        (379, 116),
    ] {
        c.dot(u, v, 0xe9a948);
    }
    c.dot(375, 119, 0xffcf68);
}

pub(super) fn desk(c: &mut Canvas) {
    // Mapmaking supplies at the World Table: brass-bound vellum
    // rolls, field notes and a single tucked quill.
    c.rect(404, 212, 17, 3, INK);
    c.rect(407, 207, 11, 6, RUST);
    c.rect(408, 207, 9, 1, COPPER);
    c.rect(410, 208, 3, 4, 0x484057);
    c.rect(406, 206, 13, 2, 0x8e6551);
    c.rect(407, 206, 4, 1, GOLD);
    for i in 0..17 {
        let x = 411 + i;
        let y = 205 - i;
        let span = (i.min(17 - i) * 3 / 5).min(3);
        c.line(
            x - span,
            y - span,
            x + span,
            y + span,
            if i % 4 == 2 { 0x9f7872 } else { 0xdfc59b },
        );
        c.line(
            x - span,
            y - span + 1,
            x + span,
            y + span + 1,
            if i % 4 == 2 { 0x90726a } else { 0xc59678 },
        );
        c.dot(x, y, 0x76554c);
        c.dot(x - span, y - span, 0xf0dba3);
    }
    c.line(408, 209, 429, 187, 0x815842);
    c.line(407, 209, 428, 187, 0xecd39f);
    c.rect(409, 206, 7, 1, 0xd69952);
    for (x, y) in [(321, 209), (425, 211)] {
        c.rect(x - 11, y, 18, 3, 0x754645);
        c.rect(x - 10, y - 3, 17, 4, 0xc29168);
        c.rect(x - 9, y - 3, 15, 1, 0xe8bb84);
        c.rect(x, y - 3, 2, 5, 0x9e4d34);
        c.oval(x + 7, y, 2, 2, 0x392733);
        c.oval(x + 7, y - 1, 2, 2, 0xd9ab79);
        c.dot(x + 7, y - 1, 0x775045);
    }
    for x in [318, 415] {
        c.rect(x, 216, 12, 1, 0x694344);
    }
}

/// Cracked flagstones retain their exact collision edge.
pub(super) fn paving(c: &mut Canvas) {
    for (a, b) in [(36, 91), (110, 170), (210, 301), (344, 400)] {
        for i in a..=b {
            c.tint(i, 236, INK, 130);
            c.tint(i, 237, INK, 80);
            c.tint(i, 238, INK, 46);
        }
    }
    for (x, y) in [
        (37, 256),
        (85, 268),
        (132, 254),
        (221, 273),
        (276, 256),
        (355, 261),
        (387, 275),
    ] {
        c.path(
            &[(x, y), (x - 4, y + 4), (x - 3, y + 6), (x - 7, y + 8)],
            0x0c1321,
        );
        c.path(&[(x - 3, y + 4), (x - 2, y + 6), (x - 4, y + 7)], 0x343a4c);
    }
    for (x, y, w) in [
        (3, 237, 9),
        (77, 238, 6),
        (166, 241, 10),
        (202, 237, 9),
        (314, 238, 7),
        (391, 237, 8),
        (472, 257, 5),
    ] {
        moss(c, x, y, w);
    }
    // The inlay below the bay is worn most strongly at the stairs.
    for x in [45, 83, 159, 219, 341, 383] {
        for i in 0..8 {
            c.tint(x + i, 249, 0x624942, 120 + fleck(i, x, 110));
        }
    }
    for (x, y) in [
        (22, 236),
        (92, 237),
        (176, 236),
        (302, 236),
        (326, 236),
        (409, 237),
    ] {
        c.rect(x, y, 3, 1, 0xc58335);
        c.dot(x + 1, y + 1, 0x78543a);
    }
    // A low root running off the mirror's base and into a crack.
    for (dy, col) in [(2, INK), (1, 0x61383b), (0, 0xbe7d4b)] {
        c.path(
            &[
                (16, 239 + dy),
                (26, 238 + dy),
                (31, 236 + dy),
                (37, 236 + dy),
            ],
            col,
        );
    }
}
