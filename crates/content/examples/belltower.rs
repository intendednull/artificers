//! Rebuild the Belltower Foundry level cartridge from original material
//! geometry. Run with `cargo run -p content --example belltower -- <path.png>`.
//! Original design and geometry by GPT-6.3 Astra, MIT OR Apache-2.0.
//! No external art, fonts, RNG or sampled image data.
use content::level::{
    LEVEL_FORMAT, LevelData, LevelMeta, LevelTheme, SuddenDeathDefault, WindProfile,
};
use sim::MatId;
use std::path::PathBuf;

const W: i32 = 768;
const H: i32 = 432;
const SKY: u8 = 0;
const FOUNDATION: u8 = 1;
const ROCK: u8 = 2;
const CLAY: u8 = 3;
const TIMBER: u8 = 4;
const IRON: u8 = 5;
const ICE: u8 = 6;
const GLASS: u8 = 7;
const SPRING: u8 = 8;
const POWDER: u8 = 10;
const GOLD: u8 = 13;
const WATER: u8 = 15;
const OIL: u8 = 16;
const LAVA: u8 = 18;
const FLUX: u8 = 20;

struct Works(Vec<MatId>);
impl Works {
    fn new() -> Self {
        Self(vec![MatId(SKY); (W * H) as usize])
    }
    fn set(&mut self, x: i32, y: i32, m: u8) {
        assert!((0..W).contains(&x) && (0..H).contains(&y), "{x},{y}");
        self.0[(y * W + x) as usize] = MatId(m);
    }
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, m: u8) {
        for row in y..y + h {
            for col in x..x + w {
                self.set(col, row, m);
            }
        }
    }
    fn bar(&mut self, x: i32, y: i32, u: i32, v: i32, thickness: i32, m: u8) {
        let n = (u - x).abs().max((v - y).abs()).max(1);
        for i in 0..=n {
            self.rect(
                x + (u - x) * i / n - thickness / 2,
                y + (v - y) * i / n - thickness / 2,
                thickness,
                thickness,
                m,
            );
        }
    }
    fn disc(&mut self, x: i32, y: i32, r: i32, m: u8) {
        for j in -r..=r {
            for i in -r..=r {
                if i * i + j * j <= r * r {
                    self.set(x + i, y + j, m);
                }
            }
        }
    }
    fn gem(&mut self, x: i32, y: i32, r: i32, m: u8) {
        for i in -r..=r {
            let q = r - i.abs();
            self.rect(x - q, y + i, 2 * q + 1, 1, m);
        }
    }
    fn chain(&mut self, x: i32, top: i32, bottom: i32) {
        self.rect(x, top, 1, bottom - top, IRON);
        for y in (top..bottom - 5).step_by(9) {
            self.rect(x - 1, y, 3, 5, IRON);
            self.rect(x, y + 1, 1, 3, SKY);
        }
    }
    fn arch(&mut self, x: i32, y: i32, r: i32, bottom: i32, m: u8) {
        for i in -r..=r {
            let rise = ((r * r - i * i) as u32).isqrt() as i32;
            self.rect(x + i, y - rise, 1, bottom - y + rise, m);
        }
    }
    fn finial(&mut self, x: i32, base: i32, h: i32) {
        self.rect(x - 1, base - h, 3, h, IRON);
        self.gem(x, base - h + 5, 5, IRON);
        self.gem(x, base - h + 5, 3, GLASS);
        for i in 0..5 {
            self.rect(x - 4 - i * 4, base - 18 + i * 4, 9 + i * 8, 4, ROCK);
        }
        self.rect(x - 26, base, 53, 3, IRON);
    }
    fn tank(&mut self, x: i32, y: i32, r: i32, fill: u8) {
        self.disc(x, y, r + 2, IRON);
        self.disc(x, y, r, GLASS);
        self.disc(x, y, r - 2, fill);
        self.rect(x - r - 3, y - 1, 2 * r + 7, 3, IRON);
        self.rect(x - 3, y - r - 4, 7, 4, IRON);
        self.gem(x, y, 3, IRON);
        self.gem(x, y, 1, ICE);
    }
    fn reverse_half(&mut self) {
        for row in self.0.chunks_exact_mut(W as usize) {
            for x in 0..W as usize / 2 {
                row[row.len() - 1 - x] = row[x];
            }
        }
    }

    // The molten channels and the cooling baths never meet at rest.
    // Only the thin base is bedrock. The furnace and all arches can break.
    fn reservoir(&mut self) {
        self.rect(0, 415, 384, 17, ROCK);
        self.rect(0, 427, 384, 5, FOUNDATION);
        self.rect(0, 377, 306, 38, WATER);
        self.rect(13, 366, 77, 11, OIL);
        self.rect(299, 364, 19, 59, IRON);
        self.rect(304, 370, 9, 42, CLAY);
        self.rect(318, 382, 66, 33, LAVA);
        self.rect(296, 360, 25, 5, ROCK);
        self.rect(294, 357, 29, 3, IRON);
        self.rect(301, 388, 14, 3, IRON);
        self.rect(295, 410, 24, 5, IRON);
        for x in [27, 86, 145, 204, 263] {
            self.rect(x - 2, 407, 5, 14, ROCK);
            self.rect(x - 4, 405, 9, 3, IRON);
        }
        self.rect(0, 344, 13, 75, ROCK);
        // Spillway hatches below the bridge.
        self.rect(169, 351, 42, 67, ROCK);
        self.rect(167, 348, 46, 7, CLAY);
        self.rect(164, 343, 52, 6, IRON);
        self.rect(171, 338, 38, 5, SPRING);
        self.arch(190, 378, 11, 402, IRON);
        self.arch(190, 378, 8, 402, SKY);
        self.rect(182, 382, 17, 20, WATER);
        for x in [171, 205] {
            self.rect(x, 360, 3, 49, CLAY);
        }
        self.rect(224, 330, 82, 12, TIMBER);
        self.rect(224, 341, 82, 2, IRON);
        self.bar(229, 343, 206, 365, 3, TIMBER);
        self.bar(277, 343, 299, 366, 3, TIMBER);
        self.rect(301, 342, 5, 20, IRON);
        // A low breakable span above the smelter. Small gaps leave space
        // to drop material into the hot basin while aiming from the floor.
        self.rect(317, 351, 43, 6, ROCK);
        self.rect(318, 347, 43, 4, GLASS);
        self.bar(317, 368, 335, 354, 4, IRON);
    }

    fn stack(&mut self) {
        // The outside chimney, with alternating vents and copper bands.
        self.rect(0, 68, 50, 285, ROCK);
        self.rect(0, 326, 76, 26, ROCK);
        self.rect(2, 84, 8, 215, CLAY);
        self.rect(40, 75, 4, 210, IRON);
        for y in [70, 104, 166, 226, 286, 319] {
            self.rect(0, y, 56, 5, IRON);
            self.rect(0, y + 5, 51, 3, TIMBER);
        }
        for y in [124, 184, 244] {
            self.arch(25, y, 11, y + 31, IRON);
            self.arch(25, y, 8, y + 28, SKY);
            self.rect(17, y + 4, 17, 24, LAVA);
            self.rect(24, y - 7, 2, 35, IRON);
            self.rect(17, y + 12, 17, 3, IRON);
        }
        self.rect(10, 40, 26, 28, ROCK);
        self.rect(6, 37, 34, 5, IRON);
        for x in [9, 20, 31] {
            self.rect(x, 31, 6, 6, ROCK);
        }
        // Twin side arches. The bays are open all the way to the water.
        self.rect(45, 259, 93, 80, ROCK);
        self.arch(94, 295, 36, 340, IRON);
        self.arch(94, 295, 32, 340, SKY);
        self.rect(119, 317, 22, 64, ROCK);
        self.rect(116, 333, 28, 6, IRON);
        self.rect(114, 375, 30, 7, IRON);
        self.rect(124, 340, 3, 34, CLAY);
        self.rect(134, 340, 3, 34, CLAY);
        self.chain(91, 264, 292);
        self.tank(91, 302, 10, FLUX);
    }

    fn platforms(&mut self) {
        self.rect(47, 134, 124, 12, ROCK);
        self.rect(48, 145, 125, 4, IRON);
        self.bar(48, 198, 99, 147, 6, IRON);
        self.bar(53, 187, 94, 146, 2, TIMBER);
        self.rect(56, 125, 65, 9, CLAY);
        self.rect(77, 125, 38, 9, ROCK);
        // High window filled with a trapped coolant.
        self.rect(63, 95, 65, 30, ROCK);
        self.arch(95, 93, 32, 122, ROCK);
        self.arch(95, 93, 25, 120, IRON);
        self.arch(95, 93, 22, 117, SKY);
        self.rect(73, 84, 45, 33, WATER);
        self.rect(93, 67, 5, 53, IRON);
        self.rect(70, 92, 51, 4, IRON);
        self.rect(82, 87, 2, 32, ICE);
        self.rect(106, 87, 2, 32, ICE);
        self.gem(95, 93, 8, GLASS);
        self.gem(95, 93, 5, FLUX);
        self.finial(95, 63, 46);
        // The low pair of ledges leaves a direct lane across the central
        // shaft. Dropping down one step lines a high arc up with the bell.
        self.rect(48, 247, 185, 12, ROCK);
        self.rect(47, 258, 149, 4, IRON);
        self.rect(133, 259, 84, 5, TIMBER);
        self.rect(215, 247, 22, 5, TIMBER);
        self.rect(227, 253, 21, 6, TIMBER);
        self.rect(230, 258, 28, 5, TIMBER);
        self.rect(229, 262, 76, 11, TIMBER);
        self.rect(272, 262, 26, 10, ROCK);
        self.rect(274, 271, 26, 4, IRON);
        self.rect(296, 262, 12, 4, IRON);
        self.bar(251, 274, 231, 288, 3, TIMBER);
        for x in [237, 251, 265, 300] {
            self.rect(x, 265, 3, 3, IRON);
        }
        for i in (54..211).step_by(26) {
            self.rect(i, 247, 1, 6, CLAY);
        }
        self.rect(190, 247, 28, 9, ROCK);
        self.bar(135, 310, 188, 261, 5, IRON);
        self.bar(139, 295, 173, 261, 2, IRON);
        self.bar(162, 262, 151, 285, 3, TIMBER);
        self.chain(252, 273, 293);
        self.tank(252, 302, 9, OIL);
        self.rect(135, 137, 6, 110, TIMBER);
        self.bar(139, 210, 178, 247, 3, TIMBER);
        self.rect(118, 184, 42, 5, IRON);
        self.tank(145, 174, 8, POWDER);
        self.chain(164, 148, 182);
        self.tank(164, 193, 11, OIL);
        // Two bright jump pads, outside the six standing positions.
        self.rect(68, 239, 37, 8, SPRING);
        self.rect(72, 236, 29, 3, SPRING);
        self.rect(43, 333, 40, 5, IRON);
        self.rect(48, 329, 30, 4, GLASS);
    }

    // The ceiling's two vaulted arms carry baffles and cooling lines.
    fn gantry(&mut self) {
        self.rect(0, 0, 384, 5, ROCK);
        for x in (0..384).step_by(16) {
            self.rect(x, 4, 7, 4, IRON);
        }
        self.rect(275, 4, 27, 18, IRON);
        self.rect(265, 22, 39, 7, TIMBER);
        self.rect(276, 29, 23, 29, ROCK);
        self.rect(278, 29, 3, 30, IRON);
        self.rect(294, 29, 3, 30, IRON);
        self.rect(266, 53, 46, 6, IRON);
        self.rect(280, 58, 14, 24, TIMBER);
        self.gem(287, 82, 11, IRON);
        self.gem(287, 82, 6, GLASS);
        self.gem(287, 82, 3, FLUX);
        self.bar(300, 40, 347, 85, 5, IRON);
        self.bar(282, 63, 340, 108, 3, TIMBER);
        self.rect(312, 79, 7, 18, TIMBER);
        self.rect(307, 94, 12, 4, IRON);

        // Walkable side pipes and an exposed glass reservoir high
        // above the main platform. A broken tank rains onto the bridge.
        self.chain(189, 5, 106);
        self.chain(242, 5, 106);
        self.rect(179, 105, 75, 5, TIMBER);
        self.rect(177, 101, 79, 4, IRON);
        self.rect(198, 51, 37, 49, IRON);
        self.disc(216, 51, 18, IRON);
        self.disc(216, 51, 13, GLASS);
        self.rect(202, 51, 29, 50, GLASS);
        self.rect(205, 46, 23, 52, WATER);
        self.rect(205, 43, 23, 4, ICE);
        self.rect(195, 74, 43, 4, IRON);
        self.gem(216, 76, 6, IRON);
        self.gem(216, 76, 3, ICE);
        self.rect(204, 34, 25, 4, TIMBER);
        self.rect(212, 21, 9, 14, IRON);
        self.rect(187, 103, 6, 5, IRON);
        self.rect(238, 103, 6, 5, IRON);
        self.rect(197, 110, 39, 3, GLASS);
        self.rect(258, 76, 8, 36, TIMBER);
        self.bar(257, 108, 271, 96, 3, IRON);
        self.bar(254, 83, 273, 64, 3, IRON);

        // Three thin, distinct chains leave plenty of room to arc a shot.
        self.chain(324, 93, 132);
        self.tank(324, 140, 9, POWDER);
        self.rect(148, 5, 5, 17, IRON);
        self.gem(150, 27, 7, GLASS);
        self.gem(150, 27, 4, FLUX);
        self.rect(150, 36, 1, 5, IRON);
    }

    fn clock(&mut self) {
        let (x, y) = (384, 66);
        // Cut teeth and four suspension lugs into a circular iron rim.
        for (dx, dy) in [(0, 53), (27, 46), (46, 27), (53, 0), (46, -27), (27, -46)] {
            for sign in [-1, 1] {
                self.rect(x + sign * dx - 6, y + sign * dy - 6, 13, 13, IRON);
            }
        }
        for (r, m) in [
            (55, IRON),
            (52, CLAY),
            (50, ROCK),
            (47, IRON),
            (45, SKY),
            (43, GLASS),
            (41, SKY),
        ] {
            self.disc(x, y, r, m);
        }
        for (dx, dy) in [(0, 37), (18, 32), (32, 18), (37, 0), (32, -18), (18, -32)] {
            for sign in [-1, 1] {
                let delta = (sign * dx, sign * dy);
                self.gem(
                    x + delta.0,
                    y + delta.1,
                    if dx == 0 || dy == 0 { 4 } else { 2 },
                    ICE,
                );
            }
        }
        // Two frozen hands at ten past ten. A small crystal pendulum.
        for (dx, dy, r) in [(-22, -14, 6), (28, -18, 4), (0, 25, 2)] {
            self.bar(x, y, x + dx, y + dy, r, IRON);
            self.bar(x, y, x + dx, y + dy, r - 1, GLASS);
        }
        self.gem(x, y + 25, 4, GLASS);
        self.gem(x, y + 25, 2, FLUX);
        self.disc(x, y, 7, IRON);
        self.disc(x, y, 4, ICE);
        self.disc(x, y, 2, FLUX);
    }

    fn bell(&mut self) {
        let x = 384;
        self.rect(x - 12, 117, 25, 9, IRON);
        self.rect(x - 7, 125, 15, 11, GLASS);
        self.rect(x - 4, 122, 9, 14, TIMBER);
        self.rect(x - 18, 132, 37, 6, IRON);
        // The molten bell has a stepped flare and a fragile glass
        // underside. The clapper is a separate powder-filled vessel.
        for i in 0..49 {
            let half = match i {
                0..=6 => 15 + i * 2,
                7..=27 => 27 + (i - 7) / 6,
                _ => 30 + ((i - 27) * (i - 27)) / 23,
            };
            self.rect(x - half, 138 + i, 2 * half + 1, 1, IRON);
            self.rect(x - half + 3, 138 + i, 2 * half - 5, 1, GLASS);
            if i >= 4 {
                let inside = half - 6;
                self.rect(
                    x - inside,
                    138 + i,
                    inside * 2 + 1,
                    1,
                    if i < 15 { GOLD } else { LAVA },
                );
            }
        }
        self.rect(x - 32, 148, 65, 4, IRON);
        self.rect(x - 32, 151, 65, 2, CLAY);
        self.rect(x - 26, 152, 53, 3, GLASS);
        self.rect(x - 51, 186, 103, 4, GLASS);
        self.rect(x - 52, 183, 105, 3, IRON);
        for s in [-1, 1] {
            self.rect(x + 33 * s - 1, 176, 3, 13, IRON);
            self.gem(x + 43 * s, 185, 6, IRON);
            self.gem(x + 43 * s, 185, 2, ICE);
        }
        self.rect(x - 1, 188, 3, 11, GLASS);
        self.tank(x, 203, 10, POWDER);
        self.rect(x - 6, 193, 13, 3, GLASS);
        // A second, glass-edged chamber is part of the bell's lip.
        // Striking the clapper opens the mould above the centre pit.
        self.rect(x - 24, 183, 49, 9, GLASS);
        self.rect(x - 4, 190, 9, 10, GLASS);
        self.rect(x - 20, 186, 41, 3, POWDER);
        self.rect(x - 1, 189, 3, 11, POWDER);
        // A star on the casting.
        self.gem(x, 168, 12, IRON);
        self.gem(x, 168, 8, GLASS);
        self.gem(x, 168, 5, FLUX);
        self.gem(x, 168, 2, ICE);
    }

    fn finish(mut self) -> LevelData {
        self.reservoir();
        self.stack();
        self.platforms();
        self.gantry();
        self.reverse_half();
        self.clock();
        self.bell();
        LevelData {
            meta: LevelMeta {
                format: LEVEL_FORMAT,
                title: "The Belltower Foundry".into(),
                author: String::new(),
                theme: LevelTheme::CopperFoundry,
                gravity_pct: 100,
                wind_profile: WindProfile::Gusty,
                sudden_death: SuddenDeathDefault::LavaTide,
                spawns: vec![
                    [285, 261],
                    [482, 261],
                    [148, 133],
                    [619, 133],
                    [116, 246],
                    [651, 246],
                ],
            },
            w: W as u16,
            h: H as u16,
            cells: self.0,
        }
    }
}

fn main() {
    let path = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("pass the destination PNG"),
    );
    let set = content::load(&content::builtin::files()).unwrap();
    let tables = content::compile(&set).unwrap();
    let map = Works::new().finish();
    let report = map.validate(&tables);
    assert!(report.ok(), "{:?}", report.failures);
    let png = map.to_png(&content::level_palette(&set)).unwrap();
    assert_eq!(LevelData::from_png(&png).unwrap(), map);
    let blob = map.to_blob().unwrap();
    assert!(blob.len() < 20 * 1024);
    assert_eq!(LevelData::from_blob(&blob).unwrap(), map);
    println!(
        "{}×{} · {} spawns · {}% dense · PNG {} B · level {} B · blob {:?} · table {:x}",
        map.w,
        map.h,
        map.meta.spawns.len(),
        100 * report.dense_cells / report.area,
        png.len(),
        blob.len(),
        map.blob_hash().unwrap(),
        tables.content_hash
    );
    use std::io::Write;
    std::fs::File::create_new(path)
        .expect("choose a new destination file")
        .write_all(&png)
        .unwrap();
}
