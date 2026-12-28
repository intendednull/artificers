//! Authored starter maps (CD §4.3, §7): generated here, shipped as PNG cartridges in
//! `content/levels/`.
//!
//! `cargo nextest run -p content --test starter_maps` regenerates these maps and checks the
//! committed files match byte for byte. To change a map, edit its painter below and run with
//! `BLESS=1` to rewrite the files; `PREVIEW=1` also writes 2× colour previews to
//! `target/level-previews/`.
//!
//! Each map is painted on the left half (x < width/2) and mirrored, so duels are mirror-fair; the
//! spawn `(x, y)` mirrors to `(width - x, y)` (feet cell, bottom centre; see `content::level`).

use std::sync::Arc;

use content::level::{LevelData, LevelMeta, LevelTheme, SuddenDeathDefault, WindProfile};
use content::{LocalSeat, Tables, level_palette, local_start, resolve};
use sim::{
    ArtificerId, MatId, MatchConfig, Needs, PreviewHit, ShotPreview, Sim, TeamId, TickInput,
};

const W: i32 = 512;
const H: i32 = 288;

// Material ids (content/materials.ron).
const AIR: u8 = 0;
const BEDROCK: u8 = 1;
const STONE: u8 = 2;
const DIRT: u8 = 3;
const WOOD: u8 = 4;
const METAL: u8 = 5;
const ICE: u8 = 6;
const CRYSTAL: u8 = 7;
const BOUNCY_SHROOM: u8 = 8;
const SAND: u8 = 9;
const GUNPOWDER: u8 = 10;
const EMBER: u8 = 11;
const SNOW: u8 = 12;
const BRIMSTONE: u8 = 13;
const WATER: u8 = 15;
const OIL: u8 = 16;
const ACID: u8 = 17;
const LAVA: u8 = 18;
const SLIME: u8 = 19;
const ARCANE_FLUX: u8 = 20;

struct Canvas {
    w: i32,
    h: i32,
    c: Vec<u8>,
}

impl Canvas {
    fn new() -> Canvas {
        Self::sized(W, H)
    }
    fn sized(w: i32, h: i32) -> Self {
        Canvas {
            w,
            h,
            c: vec![AIR; (w * h) as usize],
        }
    }

    fn set(&mut self, x: i32, y: i32, m: u8) {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            self.c[(y * self.w + x) as usize] = m;
        }
    }

    fn get(&self, x: i32, y: i32) -> u8 {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) {
            self.c[(y * self.w + x) as usize]
        } else {
            AIR
        }
    }

    /// Half-open rectangle `[x0, x1) × [y0, y1)`.
    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, m: u8) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.set(x, y, m);
            }
        }
    }

    /// Like `rect`, but only over Air.
    fn fill_air(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, m: u8) {
        for y in y0..y1 {
            for x in x0..x1 {
                if self.get(x, y) == AIR {
                    self.set(x, y, m);
                }
            }
        }
    }

    /// A thick line from `(x0, y0)` to `(x1, y1)` sagging by `sag` px at its middle
    /// (a rope bridge), `t` px thick going down from the line.
    #[allow(clippy::too_many_arguments)] // a drawing call: two points, sag, thickness, material
    fn plank(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, sag: i32, t: i32, m: u8) {
        let n = (x1 - x0).abs().max(1);
        for i in 0..=n {
            let x = x0 + (x1 - x0) * i / n;
            // Parabola: 4·sag·u·(1-u), u = i/n.
            let y = y0 + (y1 - y0) * i / n + 4 * sag * i * (n - i) / (n * n);
            for d in 0..t {
                self.set(x, y + d, m);
            }
        }
    }

    /// Crystal flask, bottom row at `y`, centred on `x`: a 9×11 shell with a neck, filled
    /// with `fluid`.
    fn flask(&mut self, x: i32, y: i32, fluid: u8) {
        // Body 9 wide, 8 tall; neck 3 wide, 3 tall.
        self.rect(x - 4, y - 7, x + 5, y + 1, CRYSTAL);
        self.rect(x - 3, y - 6, x + 4, y, fluid);
        self.rect(x - 1, y - 10, x + 2, y - 7, CRYSTAL);
        self.set(x, y - 8, fluid);
        self.set(x, y - 7, fluid);
    }

    /// 6×6 Gunpowder keg: 1 px Wood casing around a 4×4 Gunpowder core, bottom row at `y`,
    /// spanning `[x - 3, x + 3)`.
    fn keg(&mut self, x: i32, y: i32) {
        self.rect(x - 3, y - 5, x + 3, y + 1, WOOD);
        self.rect(x - 2, y - 4, x + 2, y, GUNPOWDER);
    }

    /// Copies the left half onto the right, mirrored about the centre.
    fn mirror(&mut self) {
        for y in 0..self.h {
            for x in 0..self.w / 2 {
                let m = self.get(x, y);
                self.set(self.w - 1 - x, y, m);
            }
        }
    }
}

/// Deterministic per-position noise in `0..n`.
fn noise(x: i32, y: i32, salt: u32, n: i32) -> i32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ salt.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h % n as u32) as i32
}

/// Spawns as mirrored pairs `[L0, R0, L1, R1, …]`. `Sim::new` hands out spawns in artificer order
/// (seat by seat), so a duel takes the first pair and every 2-seat or 2-team match takes whole
/// mirrored pairs: one artificer on each half.
fn mirrored_spawns(left: &[[u16; 2]]) -> Vec<[u16; 2]> {
    left.iter()
        .flat_map(|&[x, y]| [[x, y], [512 - x, y]])
        .collect()
}

fn level(
    title: &str,
    theme: LevelTheme,
    wind: WindProfile,
    c: Canvas,
    spawns: Vec<[u16; 2]>,
) -> LevelData {
    LevelData {
        meta: LevelMeta {
            format: content::level::LEVEL_FORMAT,
            title: title.into(),
            author: "Artificers".into(),
            theme,
            gravity_pct: 100,
            wind_profile: wind,
            sudden_death: SuddenDeathDefault::LavaTide,
            spawns,
        },
        w: c.w as u16,
        h: c.h as u16,
        cells: c.c.into_iter().map(MatId).collect(),
    }
}

fn terrain_level(
    title: &str,
    theme: LevelTheme,
    gravity_pct: u16,
    wind: WindProfile,
    c: Canvas,
    spawns: Vec<[u16; 2]>,
) -> LevelData {
    LevelData {
        meta: LevelMeta {
            format: content::level::LEVEL_FORMAT,
            title: title.into(),
            author: "Artificers".into(),
            theme,
            gravity_pct,
            wind_profile: wind,
            sudden_death: SuddenDeathDefault::LavaTide,
            spawns,
        },
        w: c.w as u16,
        h: c.h as u16,
        cells: c.c.into_iter().map(MatId).collect(),
    }
}

/// *The Drowned Apothecary*: stone-and-timber lab shelves hung on burnable Wood ropes over twin
/// basins of Water under a slick of Oil, lined with Crystal flasks of Acid and Oil. A Metal
/// catwalk crowns the central stone column and a Metal drain pipe runs flush down its face into
/// each basin, so a shock on the catwalk lights both pools. The upper shelves hang out over the
/// cliffs, leaving a ~300 px lob vault over the centre (P2b, Neon's F5 redesign; P3b, N7).
fn drowned_apothecary() -> LevelData {
    let mut c = Canvas::new();

    // Thin vaulted ceiling with short drips of stone (to y 12 at most).
    c.rect(0, 0, 256, 3, BEDROCK);
    c.rect(0, 3, 256, 8, STONE);
    for x in 0..256 {
        let drip = if x % 23 < 5 {
            1 + noise(x / 23, 0, 1, 4)
        } else {
            noise(x, 0, 2, 2)
        };
        c.rect(x, 8, x + 1, 8 + drip, STONE);
    }

    // Outer cliff: stone under a dirt crust, its inner face the basin's outer wall.
    for x in 0..54 {
        let top = 170 + if x < 26 { 0 } else { noise(x, 0, 3, 3) };
        c.rect(x, top, x + 1, 176, DIRT);
        c.rect(x, 176, x + 1, H, STONE);
    }
    // Footing ledge for the cliff spawn stays flat.
    c.rect(4, 170, 46, 176, DIRT);
    // Blastable parapet on the outer corner (cover for the cliff spawn).
    c.rect(0, 158, 8, 170, STONE);
    c.rect(0, 272, 256, H, BEDROCK);

    // Central column with a Metal catwalk cap (mirrors to x 220..292), low Wood crates on it,
    // and a Brimstone powder mound right in the middle between the two Wood blocks (C4).
    c.rect(236, 180, 256, 272, STONE);
    c.rect(220, 175, 256, 180, METAL);
    c.rect(224, 169, 230, 175, WOOD);
    // Settled 45° Brimstone mound on the central deck (mirrors to x 248..264, height 4).
    for row in 0..4 {
        c.rect(248 + row * 2, 174 - row, 256, 175 - row, BRIMSTONE);
    }

    // Basin: ~30 px of Water under an 8 px slick of Oil.
    c.rect(54, 242, 236, 272, WATER);
    c.rect(54, 234, 236, 242, OIL);
    // Conductive Metal rail flush against the column face, from the catwalk through the Oil
    // deep into the Water (painted after the liquids): a shock on the catwalk reaches both pools
    // (CONDUCT_RADIUS = 120 px), and no gap between rail and column can trap a artificer (QA1 F1).
    c.rect(232, 180, 236, 260, METAL);
    // Stone stepping stone in the basin (cover from the column, a perch over the oil).
    c.rect(118, 204, 146, 272, STONE);
    c.rect(118, 202, 146, 204, DIRT);

    // Lower shelf on stone brackets (P3b, N7: moved 16 px toward the centre; C4: Gunpowder Keg
    // on the inner edge over the Oil basin). A duel can start here, so it never falls. Since
    // SIM 46 it hangs from a plain Metal chain: rope means that a thing can be cut down. The
    // chain runs clear of the upper shelf, which does fall.
    c.rect(92, 128, 186, 132, WOOD);
    c.rect(92, 132, 98, 136, STONE);
    c.rect(178, 132, 186, 136, STONE);
    for y in 8..128 {
        // Links five rows long, with a bar of four between them.
        match (127 - y) % 9 {
            0 | 4 => c.fill_air(110, y, 113, y + 1, METAL),
            1..4 => {
                c.fill_air(110, y, 111, y + 1, METAL);
                c.fill_air(112, y, 113, y + 1, METAL);
            }
            _ => c.fill_air(111, y, 112, y + 1, METAL),
        }
    }
    // Cover on the lower shelf: a slim stone bookcase.
    c.rect(164, 120, 170, 128, STONE);
    c.flask(104, 127, ACID);
    c.flask(152, 127, OIL);
    c.keg(181, 127);

    // Upper shelf out over the cliff, hung by its outer Wood rope (P3b, N7: moved outward so
    // a ~300 px lob vault opens over the centre).
    c.rect(46, 66, 104, 70, WOOD);
    c.fill_air(50, 12, 52, 66, WOOD);
    c.flask(62, 65, OIL);
    c.flask(84, 65, ACID);

    // C4: Central hanging Wood chandelier shelf (mirrors to x 282..322) poised above the central
    // pillar & inner shelf, suspended from the ceiling by a thin 2 px Wood rope, holding a
    // Crystal Acid Vat, a 6×6 Gunpowder Keg, and a Crystal Oil Flask. Placed at y 44..47 so a
    // turn-1 43°–50° Brimstone Mortar clears cleanly underneath while high arcs or snipes drop
    // the entire rig onto the lower shelf and central deck.
    c.rect(190, 44, 230, 47, WOOD);
    c.fill_air(209, 12, 211, 44, WOOD);
    c.flask(197, 43, ACID);
    c.keg(210, 43);
    c.flask(223, 43, OIL);

    c.mirror();
    level(
        "The Drowned Apothecary",
        LevelTheme::DrownedApothecary,
        WindProfile::Calm,
        c,
        // Duel on the lower shelves, 260 px apart; then the cliffs.
        mirrored_spawns(&[[40, 169], [126, 127]]),
    )
}

/// *Gallows Bridges*: five stone spires over the abyss, linked by sagging Wood bridges. The
/// lowered central spire carries a timber gallows with an oil lantern; Gunpowder kegs sit under
/// the inner bridges, Crystal oil lanterns hang under the outer ones, and a Water trough with an
/// iron rod hangs on each inner spire's flank (P2b, Neon's F5 redesign).
fn gallows_bridges() -> LevelData {
    let mut c = Canvas::new();

    // (centre x, top y, top half-width) for the left spires; the central one straddles 256.
    let spires = [(40, 144, 22), (142, 126, 18), (256, 118, 20)];
    for (i, &(cx, top, hw)) in spires.iter().enumerate() {
        // The outer spire is anchored flush to the map edge (P3b, N6): no pocket behind it.
        let outer = i == 0;
        for y in top..H {
            let depth = y - top;
            let half = hw + depth / 7 + noise(cx, y / 3, 10 + i as u32, 3);
            let half = if depth < 10 { hw } else { half };
            let dirt = depth < 6;
            c.rect(
                if outer { 0 } else { cx - half },
                y,
                cx + half,
                y + 1,
                if dirt { DIRT } else { STONE },
            );
        }
        // Deep roots are bedrock: the spires never topple into the abyss.
        c.rect(
            if outer { 0 } else { cx - hw - 6 },
            268,
            cx + hw + 6,
            H,
            BEDROCK,
        );
    }
    // Clear the abyss between spires at the very bottom so falls are ring-outs.
    for x in 0..256 {
        let solid_col = spires.iter().any(|&(cx, _, hw)| (x - cx).abs() < hw + 30);
        if !solid_col {
            c.rect(x, 240, x + 1, H, AIR);
        }
    }

    // Bridges (top surface flush with the spire tops at each end).
    c.plank(62, 144, 124, 126, 9, 3, WOOD);
    c.plank(160, 126, 236, 118, 10, 3, WOOD);
    // C4: Relocated Gunpowder Keg on a visible, hittable Stone ledge right at the inner
    // bridge-to-spire junction (clear of spawn [142, 125] and Ember Dart self-burn distance).
    c.rect(164, 128, 172, 132, STONE);
    c.keg(168, 127);
    // Oil lantern hung under the outer bridge on a short chain.
    c.fill_air(79, 146, 81, 158, METAL);
    c.flask(80, 168, OIL);
    // C4: Crystal Acid Vat hung on a thin 2 px Wood rope above the outer rope bridge.
    c.rect(86, 72, 98, 75, STONE);
    c.fill_air(91, 75, 93, 83, WOOD);
    c.flask(92, 93, ACID);
    // Water trough on the inner spire's outer flank, linked by Metal chains to both the outer
    // bridge and the inner spire cap for Volta shock traps (C4).
    c.rect(96, 176, 124, 179, STONE);
    c.rect(96, 168, 99, 176, STONE);
    c.rect(98, 170, 118, 176, WATER);
    // Iron rod up through the outer bridge to the deck, flush with it.
    let deck = (100..H).find(|&y| c.get(106, y) == WOOD).unwrap_or(152);
    c.rect(106, deck, 108, 174, METAL);
    // Thin Metal chain linking the trough directly up the spire flank to the spire cap.
    c.rect(118, 171, 124, 173, METAL);
    c.rect(122, 126, 124, 173, METAL);
    c.rect(122, 126, 132, 128, METAL);
    // Blastable cover on the outer spire: a Stone cairn.
    c.rect(4, 134, 12, 144, STONE);
    // Central gallows (left half; asymmetric post fixed after mirror below).
    c.rect(238, 76, 240, 118, WOOD);
    c.rect(238, 76, 256, 79, WOOD);
    c.plank(240, 88, 250, 79, 0, 2, WOOD);

    c.mirror();
    // Undo the mirrored gallows post: one post on the left, symmetric beam across the top.
    c.rect(256, 76, 280, 118, AIR);
    c.rect(256, 76, 274, 79, WOOD);
    // C4: Central gallows triple-threat rig: Wood-rope Oil Lantern + Acid Vat hanging directly
    // above a 6×6 Gunpowder Keg perched on the center stone deck.
    c.rect(249, 79, 251, 84, WOOD);
    c.flask(250, 94, OIL);
    c.rect(260, 79, 262, 84, WOOD);
    c.flask(261, 94, ACID);
    c.keg(256, 117);
    level(
        "Gallows Bridges",
        LevelTheme::GallowsBridges,
        WindProfile::Gusty,
        c,
        // Duel on the inner spires, 228 px apart; then the outer spires.
        mirrored_spawns(&[[142, 125], [36, 143]]),
    )
}

/// *The Powder Mill* (Maps-Terrain-1): multi-tier salvaged-timber viaducts and dirt-capped quarry
/// piers suspending Gunpowder silos and Oil vats over a deep central Oil-on-Water quench canal.
/// One spark or dig under a support beam collapses whole catwalks into cascading chain detonations.
/// Thin 4 px Bedrock basin floor leaves `y = 272..284` as live Water so Lava Tide step 1 erupts
/// visibly on its first rise.
fn powder_mill() -> LevelData {
    let mut c = Canvas::new();

    // Rugged outer quarry cliff (x = 0..90) anchored to thin 4 px Bedrock floor.
    c.rect(0, 284, 256, H, BEDROCK);
    for x in 0..90 {
        let top = if x < 70 {
            180
        } else {
            180 + (x - 70) * 3 + noise(x, 0, 21, 3)
        };
        let top = top.min(278);
        c.rect(x, top, x + 1, (top + 6).min(284), DIRT);
        c.rect(x, (top + 6).min(284), x + 1, 284, STONE);
    }
    // Flat Stone+Dirt lower cliff terrace for Spawn 2 ([46, 179]) + small outer cover parapet.
    c.rect(12, 180, 70, 186, DIRT);
    c.rect(12, 186, 70, 200, STONE);
    c.rect(0, 166, 10, 180, STONE);

    // Outer quarry buttress wall framing the upper overlook (leaves Spawn 2 wide open).
    c.rect(0, 76, 18, 134, STONE);
    for y in 96..134 {
        let w = 18 + (134 - y) / 5 + noise(y, 0, 22, 2);
        c.rect(0, y, w.min(26), y + 1, STONE);
    }

    // Left viaduct stone pier rising straight out of the central canal (Spawn 0: [110, 125]).
    c.rect(94, 260, 126, 284, STONE);
    c.rect(98, 136, 122, 260, STONE);
    c.rect(90, 132, 130, 138, STONE);
    // Flat non-flammable Dirt-over-Stone spawn deck (x = 88..132).
    c.rect(88, 130, 132, 134, STONE);
    c.rect(88, 126, 132, 130, DIRT);

    // Central mill stone pier (mirrors to x = 232..280).
    c.rect(230, 260, 256, 284, STONE);
    c.rect(234, 192, 256, 260, STONE);
    c.rect(228, 188, 256, 192, STONE);
    c.rect(232, 184, 256, 188, DIRT);

    // Mid-span Wood trestle stilt standing down into the basin floor (fire climbs up from burning Oil!).
    c.rect(176, 136, 180, 284, WOOD);
    c.plank(164, 148, 176, 136, 0, 2, WOOD);
    c.plank(180, 136, 192, 148, 0, 2, WOOD);
    c.plank(176, 210, 190, 232, 0, 2, WOOD);
    c.plank(166, 232, 176, 210, 0, 2, WOOD);

    // Deep central Oil-on-Water quench basin (fills Air around piers from y = 232..284).
    c.fill_air(84, 242, 256, 284, WATER);
    c.fill_air(84, 232, 256, 242, OIL);

    // Outer cliff stepping ledge (x = 0..36) + Outer Wood viaduct linking it to Spawn 0 pier.
    c.rect(0, 124, 36, 134, STONE);
    c.rect(0, 122, 36, 124, DIRT);
    c.plank(36, 128, 88, 128, 4, 3, WOOD);
    // Suspended Oil vat hanging beneath the outer viaduct (clear of Spawn 2 [46, 179]).
    c.fill_air(62, 132, 64, 144, WOOD);
    c.fill_air(74, 132, 76, 144, WOOD);
    c.rect(60, 144, 78, 160, WOOD);
    c.rect(62, 146, 76, 158, OIL);
    c.rect(65, 158, 73, 160, CRYSTAL);

    // Inner Wood viaduct spanning from Spawn 0 pier (x = 132) to central mill tower (x = 232).
    c.plank(132, 129, 232, 134, 6, 4, WOOD);
    // Dirt saddle ledge over the trestle pier.
    c.rect(166, 131, 188, 137, DIRT);
    // Mid-viaduct Gunpowder silo (x = 190..208; 80+ px from Spawn 0, prime skill shot).
    c.rect(190, 117, 208, 135, WOOD);
    c.rect(192, 119, 206, 133, GUNPOWDER);
    // Suspended Oil vat hanging under the inner viaduct right over the basin.
    c.fill_air(152, 134, 154, 154, WOOD);
    c.fill_air(164, 135, 166, 154, WOOD);
    c.rect(150, 154, 168, 170, WOOD);
    c.rect(152, 156, 166, 168, OIL);
    c.rect(155, 168, 163, 170, CRYSTAL);

    // Central timber-and-metal mill derrick rising from the central pier (y = 92..184).
    // Low profile (top at y = 92) leaves a huge open lob vault for Turn-1 duel arcs!
    c.rect(236, 94, 240, 184, WOOD);
    c.rect(230, 134, 256, 138, METAL);
    // Mid-level central Oil vat inside the derrick frame (mirrors to 26×12 Oil core).
    c.rect(240, 152, 256, 171, WOOD);
    c.rect(243, 156, 256, 168, OIL);
    c.rect(246, 168, 256, 171, CRYSTAL);
    // Central Gunpowder silo perched at y = 92..114 (mirrors to 26×16 Gunpowder core).
    c.rect(232, 110, 256, 114, WOOD);
    c.rect(240, 92, 256, 111, WOOD);
    c.rect(243, 94, 256, 110, GUNPOWDER);

    // Upper quarry overlook (Spawn 4: [34, 71]) + elevated diagonal Wood crane boom.
    c.rect(0, 76, 62, 84, STONE);
    c.rect(8, 72, 62, 76, DIRT);
    c.rect(0, 62, 8, 72, STONE);
    // Angled Wood crane boom climbing high to (134, 42) so a Turn-1 40°-50° duel arc from
    // Spawn 0 [110, 125] clears cleanly underneath while high arcs drop the silo onto the viaduct!
    c.plank(60, 74, 146, 44, 0, 3, WOOD);
    c.plank(60, 82, 92, 64, 0, 2, METAL);
    // Suspended upper Gunpowder silo hanging high at crane tip (x = 138..156, y = 46..64).
    c.rect(138, 46, 156, 64, WOOD);
    c.rect(140, 48, 154, 62, GUNPOWDER);

    c.mirror();
    terrain_level(
        "The Powder Mill",
        LevelTheme::CopperFoundry,
        100,
        WindProfile::Gusty,
        c,
        mirrored_spawns(&[[110, 125], [46, 179], [34, 71]]),
    )
}

/// *Crystal Conduit* (Maps-Terrain-1): shatterable Crystal bridges, riveted Metal conductor
/// towers, conductive Water pools, and meltable Ice dams framing a wide Low-G chasm.
/// Lightning floods entire metal/water circuits, blasts shatter crystal walkways out from under
/// rivals, overhead Crystal prisms reflect trickshots, and open abyss lanes reveal Lava Tide
/// immediately.
fn crystal_conduit() -> LevelData {
    let mut c = Canvas::new();

    // Ruined vaulted obsidian ceiling arch on the outer flanks (leaves wide 270 px open sky).
    c.rect(0, 0, 116, 3, BEDROCK);
    for x in 0..124 {
        let drop = if x < 44 {
            16 + noise(x / 5, 0, 31, 4)
        } else {
            ((124 - x) * 16 / 80).max(2) + noise(x / 4, 0, 32, 3)
        };
        c.rect(x, 3, x + 1, 3 + drop, STONE);
    }

    // Outer obsidian-stone monolith spire wall & buttress (x = 0..60).
    // Carved side pillar links upper spire to lower cliff with an arched ruined gallery.
    c.rect(0, 0, 14, 180, STONE);
    for x in 0..60 {
        let extra = if x < 52 { 0 } else { (x - 52) * 4 };
        c.rect(x, 180 + extra / 3, x + 1, 278, STONE);
    }
    c.rect(0, 180, 58, 194, STONE);
    c.rect(0, 278, 50, H, BEDROCK);
    // Slippery Ice overhang ledge jutting over the outer abyss gap.
    c.rect(58, 180, 84, 186, ICE);

    // Upper moonlit spire balcony (Spawn 4: [34, 83], safely clear of outer wall x = 0..14).
    c.rect(0, 84, 58, 96, STONE);
    for y in 96..136 {
        let w = 14 + (136 - y) / 3 + noise(y, 0, 33, 2);
        c.rect(0, y, w.min(34), y + 1, STONE);
    }

    // Elevated meltable Ice dam holding a Water flood reservoir right beside the upper spire.
    c.rect(58, 82, 102, 98, ICE);
    c.rect(61, 84, 99, 94, WATER);
    c.rect(61, 82, 99, 84, AIR);

    // Mid-field Metal Conductor Tower & Water cooling basin (x = 104..176, Spawn 0: [140, 133]).
    // Sculpted obsidian-stone foundation island with slender Bedrock anchor leaving abyss gaps.
    c.rect(104, 212, 176, 250, STONE);
    for y in 250..268 {
        let inset = (y - 250) * 2;
        c.rect(104 + inset, y, (176 - inset).max(142), y + 1, STONE);
    }
    c.rect(132, 268, 148, H, BEDROCK);
    // Stone walls of the lower conductive Water basin.
    c.rect(104, 196, 112, 214, STONE);
    c.rect(168, 196, 176, 214, STONE);
    // Twin vertical Metal conductor legs plunging from the duel deck straight into the Water pool.
    c.rect(112, 138, 118, 210, METAL);
    c.rect(162, 138, 168, 210, METAL);
    // Fill lower conductive Water pool around the Metal legs.
    c.fill_air(112, 200, 168, 212, WATER);
    // Duel deck: solid Stone center (x = 122..160) flanked by Metal conductor deck wings.
    c.rect(110, 134, 122, 140, METAL);
    c.rect(160, 134, 170, 140, METAL);
    c.rect(122, 134, 160, 144, STONE);
    // Outer Metal lightning rod antenna linked toward the Ice Water dam.
    c.rect(110, 104, 114, 134, METAL);
    c.rect(100, 106, 110, 109, METAL);

    // Outer Crystal walkway + Ice stepping ledge linking outer cliff and conductor tower.
    c.plank(58, 180, 110, 172, -3, 3, CRYSTAL);
    c.rect(76, 138, 102, 144, ICE);

    // Central floating Conduit Sanctuary over the open chasm (mirrors to x = 230..282).
    // Upper Metal chassis with faceted Crystal keel and shallow conductive Water mirror pool.
    c.rect(232, 134, 256, 146, METAL);
    c.rect(232, 128, 236, 136, METAL);
    c.rect(236, 130, 256, 134, WATER);
    for dy in 0..12 {
        c.rect(236 + dy * 2, 146 + dy, 256, 147 + dy, CRYSTAL);
    }
    // Lower Metal conductor node with Stone core tied to upper sanctuary by a central Metal spine.
    c.rect(232, 198, 256, 210, METAL);
    c.rect(238, 210, 256, 222, STONE);
    c.rect(254, 146, 256, 198, METAL);

    // Shatterable Crystal upper chasm bridge (x = 170..232) + lower Crystal/Ice bridge.
    c.plank(170, 136, 232, 134, -4, 3, CRYSTAL);
    c.rect(176, 200, 198, 205, CRYSTAL);
    c.rect(198, 200, 232, 205, ICE);

    // Overhead angled Crystal prism mirrors anchored to sleek obsidian keystone brackets.
    c.plank(206, 48, 248, 30, 0, 5, CRYSTAL);
    c.rect(246, 24, 256, 33, STONE);
    c.plank(114, 46, 148, 34, 0, 4, CRYSTAL);
    c.rect(112, 3, 118, 42, STONE);

    c.mirror();
    terrain_level(
        "Crystal Conduit",
        LevelTheme::ObsidianReliquary,
        65,
        WindProfile::Calm,
        c,
        mirrored_spawns(&[[34, 83], [32, 179], [140, 133]]),
    )
}

/// *Alchemist's Cistern* (Maps-Terrain-1): vaulted subterranean catacombs housing stacked Stone
/// cisterns filled with Acid (glass-lined in shatterable Crystal so it stays inert until cracked),
/// Slime, and ArcaneFlux perched above BouncyShroom bounce-chutes, pre-settled Sand dunes, and dry
/// Brimstone pockets. Open under-cistern drain channels leave > 70 % of `y = 272..288` open for
/// Lava Tide step 1.
fn alchemists_cistern() -> LevelData {
    let mut c = Canvas::new();

    // Vaulted subterranean catacomb roof + outer masonry walls framing the cistern chambers.
    c.rect(0, 0, 256, 3, BEDROCK);
    c.rect(0, 3, 256, 13, STONE);
    for x in 0..256 {
        let arch = if x < 72 {
            14 + (72 - x) / 5 + noise(x / 4, 0, 41, 3)
        } else if x > 200 {
            8 + (x - 200) / 7 + noise(x / 5, 0, 42, 2)
        } else {
            2 + noise(x / 7, 0, 43, 4)
        };
        c.rect(x, 13, x + 1, 13 + arch, STONE);
    }
    // Outer catacomb retaining wall (x = 0..16) with carved masonry brackets.
    c.rect(0, 13, 16, 270, STONE);

    // Lower outer catacomb balcony (Spawn 2: [36, 237]) anchored to outer Bedrock pier.
    c.rect(0, 238, 60, 270, STONE);
    c.rect(0, 270, 54, H, BEDROCK);

    // Destructible catacomb floor (x = 60..150, 6 px Dirt over 10 px Stone) above open drain abyss!
    // Acid unleashed from the cistern above eats straight through this slab into the abyss.
    c.rect(60, 238, 150, 244, DIRT);
    c.rect(60, 244, 150, 256, STONE);

    // Sculpted upper arch corbel beneath the walkway (leaves y = 172..238 wide open so Spawn 2
    // walks freely onto the Sand dune and fires across the catacomb!).
    c.rect(48, 148, 60, 166, STONE);
    c.rect(52, 166, 60, 174, STONE);

    // Pre-settled 1:2 Sand dune resting on the destructible catacomb floor (x = 62..118).
    for row in 0..14 {
        c.rect(62 + row * 2, 237 - row, 118 - row * 2, 238 - row, SAND);
    }

    // Recessed dry Brimstone pocket on the inner edge of the lower floor (x = 122..146).
    c.rect(118, 238, 150, 256, STONE);
    c.rect(122, 238, 146, 246, BRIMSTONE);

    // BouncyShroom bounce-chute between the lower floor and the central alchemical vault!
    // Bottom trampoline pad perched over open abyss (y = 266..288 open for Lava Tide).
    c.rect(164, 250, 212, 258, BOUNCY_SHROOM);
    c.rect(172, 258, 204, 266, STONE);
    // Vertical bouncy fungus bumpers lining both sides of the chute.
    c.rect(150, 162, 158, 198, BOUNCY_SHROOM);
    c.rect(150, 208, 158, 236, BOUNCY_SHROOM);
    c.rect(218, 162, 226, 198, BOUNCY_SHROOM);

    // Central stacked Alchemical Vault (mirrors to x = 224..288):
    // BouncyShroom under-cap above the central open sump.
    c.rect(232, 244, 256, 252, BOUNCY_SHROOM);
    // Lower Slime cistern (y = 190..228) with thick Stone walls and fragile Crystal drain plug.
    c.rect(224, 190, 233, 228, STONE);
    c.rect(224, 218, 246, 228, STONE);
    c.rect(246, 218, 256, 224, CRYSTAL);
    c.rect(233, 196, 256, 218, SLIME);
    // Upper ArcaneFlux cistern perched directly above the open Slime vat (y = 132..166).
    // Shattering the Crystal bottom plug drops ArcaneFlux into Slime -> violet shockwave chain!
    c.rect(226, 132, 235, 166, STONE);
    c.rect(226, 160, 244, 166, STONE);
    c.rect(244, 160, 256, 165, CRYSTAL);
    c.rect(235, 140, 256, 160, ARCANE_FLUX);

    // Mid-tier stone pedestal and corrodible outer walkway. The duel starts at [135, 141].
    c.rect(104, 142, 150, 154, STONE);
    c.rect(104, 154, 150, 160, DIRT);
    c.rect(58, 148, 104, 151, DIRT);
    c.rect(58, 151, 104, 154, WOOD);

    // Upper outer alcove (Spawn 4: [36, 87]) tied cleanly into the outer wall & Acid cistern corbel.
    c.rect(16, 88, 66, 102, STONE);
    for y in 102..132 {
        let w = 16 + (132 - y) / 2;
        c.rect(16, y, w.min(38), y + 1, STONE);
    }

    // Perched Glass-Lined Acid Cistern (x = 64..106, y = 56..94) above the corrodible walkway.
    // Every Acid cell (x = 72..98, y = 66..86) borders ONLY Crystal, Acid, or Air (zero Stone
    // contact even diagonally) so Acid stays 100 % inert until a shot shatters the Crystal window!
    // Supported by the alcove corbel on the left + a single Wood hoist rope on the inner lip so
    // Spawn 4 ([36, 87]) has an unobstructed firing lane right over the Acid cistern!
    c.rect(64, 56, 70, 94, STONE);
    c.rect(100, 56, 106, 94, STONE);
    c.rect(64, 88, 106, 94, STONE);
    c.rect(62, 56, 71, 60, STONE);
    c.rect(99, 56, 108, 60, STONE);
    c.fill_air(102, 13, 104, 56, WOOD);
    // Inner 2 px Crystal glass liner (sides + floor).
    c.rect(70, 64, 72, 88, CRYSTAL);
    c.rect(98, 64, 100, 88, CRYSTAL);
    c.rect(70, 86, 100, 88, CRYSTAL);
    // Shatterable Crystal viewing & drain windows punching through the outer Stone shell.
    c.rect(76, 88, 94, 94, CRYSTAL);
    c.rect(100, 72, 106, 82, CRYSTAL);
    // Fill interior with bubbling Acid.
    c.rect(72, 66, 98, 86, ACID);

    // High hanging Slime vat perched above the BouncyShroom chute, hung from ceiling by Stone struts.
    c.fill_air(174, 13, 178, 42, STONE);
    c.fill_air(198, 13, 202, 42, STONE);
    c.rect(172, 42, 204, 64, STONE);
    c.rect(176, 42, 200, 60, AIR);
    c.rect(182, 60, 194, 64, CRYSTAL);
    c.rect(176, 48, 200, 60, SLIME);

    c.mirror();
    terrain_level(
        "Alchemist's Cistern",
        LevelTheme::DrownedApothecary,
        100,
        WindProfile::Calm,
        c,
        mirrored_spawns(&[[135, 141], [36, 237], [36, 87]]),
    )
}

/// *Volcanic Forge* (Maps-Terrain-2): bronze-and-stone foundry crucibles suspending glowing Lava
/// reservoirs beside and beneath elevated Water tanks separated by breakable Dirt/Crystal
/// quench-gates, all poised above Sand molding beds and recessed Gunpowder blast pits.
/// Blasting a quench-gate pours Water straight onto Lava, forging brand-new Stone bridges and
/// towering Steam clouds live mid-match; cracking a crucible tap unleashes molten Lava cascades
/// onto Sand (glassblowing Crystal) and Gunpowder (chain detonations) across the lower foundry
/// floor. Open abyss channels & central Water quench sump expose > 55 % of `y = 272..288` for
/// immediate Lava Tide Step 1 visibility.
fn volcanic_forge() -> LevelData {
    let mut c = Canvas::new();

    // Vaulted foundry ceiling (y = 0..14) with heavy stone arches on flanks and center keystone.
    c.rect(0, 0, 256, 3, BEDROCK);
    c.rect(0, 3, 256, 11, STONE);
    for x in 0..256 {
        let rib = if x < 88 {
            4 + (88 - x) / 10 + noise(x / 5, 0, 51, 3)
        } else if x > 218 {
            3 + (x - 218) / 8 + noise(x / 4, 0, 52, 2)
        } else {
            1 + noise(x / 8, 0, 53, 2)
        };
        c.rect(x, 11, x + 1, 11 + rib, STONE);
    }

    // Outer foundry masonry wall (x = 0..18) + thin 4 px Bedrock sump floor (x = 60..256).
    c.rect(0, 11, 18, 274, STONE);
    c.rect(0, 274, 60, H, BEDROCK);
    c.rect(60, 284, 256, H, BEDROCK);

    // Lower Foundry Bastion (Spawn 1: [38, 211]) anchored cleanly to the outer wall and bedrock.
    c.rect(18, 216, 66, 274, STONE);
    c.rect(18, 212, 66, 216, DIRT);
    c.rect(18, 198, 23, 212, STONE);
    // Decorative foundry buttress stepping down the outer wall.
    for y in 122..180 {
        let w = 18 + (180 - y) / 10;
        c.rect(18, y, w.min(26), y + 1, STONE);
    }

    // Destructible Lower Foundry Floor Slab (x = 66..198, y = 218..236) over open abyss!
    c.rect(66, 224, 198, 236, STONE);
    c.rect(66, 218, 198, 224, DIRT);
    // Underside forged Metal beam ribs reinforcing the foundry deck over the open sump.
    c.rect(66, 236, 198, 239, METAL);

    // Pre-settled 1:2 Sand molding mound on the outer lower floor (x = 68..96, height 7).
    for row in 0..7 {
        c.rect(68 + row * 2, 217 - row, 96 - row * 2, 218 - row, SAND);
    }

    // Recessed Foundry Gunpowder charge pit (x = 132..164, y = 218..228, framed in Stone).
    // 94 px from Spawn 1 and 79 px below Spawn 0 -> safely clear of CT-9.
    c.rect(128, 218, 168, 236, STONE);
    c.rect(132, 218, 164, 228, GUNPOWDER);

    // Lower Sand Crucible Catch-Bed (x = 170..196, y = 218..226) directly beneath the mid-field
    // Lava Crucible bottom tap: molten Lava drops straight onto Sand (glassblowing Crystal) and
    // spills into the adjacent Gunpowder pit!
    c.rect(168, 218, 198, 236, STONE);
    c.rect(170, 218, 196, 226, SAND);

    // Mid-Tier Duel Anvil Pier (Spawn 0: [112, 139], mirrors to [400, 139] -> 288 px duel span).
    // Vaulted archway underneath (y = 194..218) lets lower-floor Artificers stride right under
    // the anvil pier between the Sand mound and the Gunpowder foundry floor!
    c.rect(94, 154, 130, 194, STONE);
    c.rect(94, 194, 102, 218, STONE);
    c.rect(122, 194, 130, 218, STONE);
    c.rect(94, 154, 98, 218, METAL);
    c.rect(126, 154, 130, 218, METAL);
    c.rect(86, 144, 138, 154, STONE);
    c.rect(84, 144, 90, 152, METAL);
    c.rect(134, 144, 140, 152, METAL);
    c.rect(88, 140, 136, 144, DIRT);

    // Upper Foundry Gantry Overlook (Spawn 2: [36, 73]) + riveted Metal/Dirt gantry walkway.
    c.rect(18, 78, 66, 92, STONE);
    c.rect(18, 74, 66, 78, DIRT);
    c.rect(18, 60, 23, 74, STONE);
    for y in 92..126 {
        let w = 18 + (126 - y) / 2;
        c.rect(18, y, w.min(44), y + 1, STONE);
    }
    c.rect(66, 78, 94, 83, METAL);
    c.rect(94, 78, 116, 83, DIRT);
    c.plank(64, 90, 90, 82, 0, 2, METAL);

    // Twin Mid-Field Quench Crucible Assembly (x = 142..212, y = 152..184).
    // Cantilevered from the Anvil Pier via a forged Metal bracket + diagonal brace!
    c.rect(130, 154, 142, 158, METAL);
    c.plank(130, 174, 144, 160, 0, 2, METAL);
    // Left chamber: Water Quench Tank (x = 146..164, y = 158..178).
    c.rect(142, 152, 146, 184, METAL);
    c.rect(142, 178, 170, 184, STONE);
    c.rect(146, 158, 164, 178, WATER);
    // Breakable Dirt + Crystal vertical quench-gate separating Water from Lava (x = 164..170).
    // 6 px thick: 0 idle contact, 1 blast floods Water horizontally into Lava -> Stone bridge + Steam!
    c.rect(164, 154, 170, 166, DIRT);
    c.rect(164, 166, 170, 178, CRYSTAL);
    // Right chamber: Suspended Stone & Metal Lava Crucible (x = 170..212, y = 152..184).
    c.rect(206, 152, 212, 184, METAL);
    c.rect(170, 178, 212, 184, STONE);
    // Breakable Dirt + Crystal bottom crucible tap over the lower Sand & Gunpowder floor!
    c.rect(176, 178, 192, 181, DIRT);
    c.rect(176, 181, 192, 184, CRYSTAL);
    // Glowing molten Lava reservoir (inert against Stone, Metal, Dirt, Crystal, Air).
    c.rect(170, 160, 206, 178, LAVA);

    // Elevated Overhead Water Quench Tank (x = 166..208, y = 34..62) hung directly above the
    // Suspended Lava Crucible by Metal chains; blasting its Crystal bottom drops a waterfall onto Lava!
    c.fill_air(168, 11, 171, 34, METAL);
    c.fill_air(203, 11, 206, 34, METAL);
    // SIM 46: a stretch of rope in the chain, so that ordinary shots can cut it.
    c.rect(168, 19, 171, 25, WOOD);
    c.rect(203, 19, 206, 25, WOOD);
    c.rect(166, 34, 170, 62, METAL);
    c.rect(204, 34, 208, 62, METAL);
    c.rect(166, 58, 208, 62, STONE);
    c.rect(176, 58, 198, 62, CRYSTAL);
    c.rect(170, 40, 204, 58, WATER);

    // Deep Central Water Quench Sump (x = 202..256 mirrored -> 202..310, y = 244..284).
    // Thin Stone weir (x = 198..202) separates it from the open outer abyss; Water in y = 272..284
    // stays non-Solid so Lava Tide Step 1 erupts immediately in Steam & Stone across the whole center!
    c.rect(198, 242, 202, 284, STONE);
    c.fill_air(202, 246, 256, 284, WATER);

    // Central Grand Smelter Cauldron (x = 226..256 mirrored -> 226..286, y = 188..224).
    // Suspended by diagonal Metal crane chains from the mid-field crucibles directly over the sump!
    c.plank(211, 178, 227, 194, 0, 2, METAL);
    c.rect(226, 188, 232, 224, METAL);
    c.rect(226, 216, 246, 224, STONE);
    // Fragile Crystal bottom drain plug (mirrors to 20 px wide) -> unleashes Lava into Water sump!
    c.rect(246, 216, 256, 224, CRYSTAL);
    c.rect(232, 196, 256, 216, LAVA);

    // Central Overhead Water Quench Tank (x = 232..256 mirrored -> 232..280, y = 30..56).
    // Hung high from the foundry ceiling keystone so y = 62..188 stays wide open for duel arcs!
    c.fill_air(234, 11, 237, 30, METAL);
    c.rect(234, 20, 237, 26, WOOD);
    c.rect(232, 30, 236, 56, METAL);
    c.rect(232, 52, 242, 56, STONE);
    c.rect(242, 52, 256, 56, CRYSTAL);
    c.rect(236, 36, 256, 52, WATER);

    c.mirror();
    terrain_level(
        "Volcanic Forge",
        LevelTheme::CopperFoundry,
        100,
        WindProfile::Calm,
        c,
        mirrored_spawns(&[[36, 73], [38, 211], [112, 139]]),
    )
}

/// *Frozen Reliquary* (Maps-Terrain-2): dramatic Ice spires, pre-settled Snow drifts, and fragile
/// Crystal arches suspended over permanent molten Lava braziers, sealed Brimstone reliquary vaults,
/// conductive Metal-lined Water lagoons, and an open central ring-out abyss.
/// Fire and breached braziers melt entire Ice floors and Snowdrifts into flooding Water torrents
/// that conduct Volta's lightning or hiss violently into Brimstone vaults (Steam + ToxicGas),
/// while blasts shatter Crystal walkways cleanly over the abyss. Uses Low-G (`65%`, the legal
/// low-gravity `GravityPreset`) + `Gusty` wind.
fn frozen_reliquary() -> LevelData {
    let mut c = Canvas::new();

    // Ruined vaulted obsidian reliquary roof on outer flanks + slender central nave arch keystone.
    c.rect(0, 0, 126, 3, BEDROCK);
    for x in 0..136 {
        let drop = if x < 54 {
            16 + noise(x / 4, 0, 61, 4)
        } else {
            ((136 - x) * 16 / 82).max(2) + noise(x / 5, 0, 62, 3)
        };
        c.rect(x, 3, x + 1, 3 + drop, STONE);
    }
    // Central ruined cathedral nave keystone (x = 236..256 mirrored -> 236..276) anchoring the
    // overhead Crystal nave arch cleanly to the top!
    c.rect(236, 0, 256, 3, BEDROCK);
    c.rect(238, 3, 256, 18, STONE);
    c.rect(244, 18, 256, 34, STONE);
    // Icicle stalactites hanging cleanly from the outer vault roof (static Ice).
    for &(ix, len) in &[(28, 14), (52, 18), (78, 15), (102, 12)] {
        for dy in 0..len {
            let hw = ((len - dy) / 4).max(1);
            c.rect(ix - hw, 17 + dy, ix + hw, 18 + dy, ICE);
        }
    }

    // Outer Obsidian Reliquary Cliff & Gothic Buttress Wall (x = 0..60).
    c.rect(0, 16, 18, 276, STONE);
    c.rect(0, 190, 60, 276, STONE);
    c.rect(0, 276, 60, H, BEDROCK);
    // Frosted Ice trim & obsidian pilasters stepping down the outer nave wall.
    for y in 124..176 {
        let w = 18 + (176 - y) / 8;
        c.rect(18, y, w.min(26), y + 1, STONE);
    }

    // Lower Obsidian Cliff Alcove (Spawn 1: [36, 189]) with frosted outer Ice-capped parapet.
    c.rect(18, 178, 23, 190, STONE);
    c.rect(18, 172, 23, 178, ICE);

    // Upper Spire Belfry (Spawn 2: [38, 77]) on solid Stone with deep gothic Ice-trimmed corbel.
    c.rect(18, 78, 62, 92, STONE);
    for y in 92..130 {
        let w = 18 + (130 - y) / 2;
        c.rect(18, y, w.min(42), y + 1, STONE);
    }
    c.rect(18, 64, 23, 78, STONE);
    c.rect(18, 60, 23, 64, ICE);

    // Deep Conductive Water Lagoon (x = 60..196, y = 248..284) over thin 4 px Bedrock floor.
    // Bounded on the inner edge by a narrow Stone weir (x = 196..202), leaving x = 202..310
    // (108 px wide across center) as a TRUE OPEN RING-OUT ABYSS!
    c.rect(60, 284, 202, H, BEDROCK);
    c.rect(196, 246, 202, 284, STONE);
    c.fill_air(60, 248, 196, 284, WATER);

    // Mid-Field Ice Spire Duel Pedestal (Spawn 0: [116, 137], mirrors to [396, 137] -> 280 px span).
    // Flat solid Stone footing (x = 108..140) prevents Spawn 0 from sliding on Ice and keeps
    // Ember Dart 100 % safe, flanked by gleaming Ice spire wings and a Metal conductor spine
    // plunging directly into the conductive Water lagoon below!
    c.rect(116, 148, 132, 284, STONE);
    c.rect(122, 148, 126, 276, METAL);
    // Frosted Ice skirt sheathing the spire column down to the waterline.
    c.rect(112, 150, 116, 210, ICE);
    c.rect(132, 150, 136, 210, ICE);
    c.rect(108, 138, 140, 148, STONE);
    // Gleaming Ice spire shoulders & decorative crystal-ice buttresses flanking the pedestal.
    c.rect(98, 140, 108, 152, ICE);
    c.rect(140, 140, 152, 152, ICE);
    for dy in 0..18 {
        c.rect(102 + dy / 2, 152 + dy, 116, 153 + dy, ICE);
        c.rect(132, 152 + dy, 148 - dy / 2, 153 + dy, ICE);
    }
    // Tall sculpted Ice needle rising cleanly outside the pedestal (x = 103..108, clear of both
    // Spawn 0 clearance box x = 108..=123 and the High Brazier x = 64..98!).
    for dy in 0..26 {
        let w = (1 + dy / 8).min(3);
        c.rect(105 - w, 114 + dy, 105 + w, 115 + dy, ICE);
    }

    // Lower Ice & Snowdrift Bridge spanning from Lower Cliff (x = 60) to Ice Spire (x = 116).
    // Melting this floor with Fire or the overhead Brazier turns the bridge + Snowdrift into a
    // cascading Water torrent flooding straight onto the conductive lagoon!
    c.rect(60, 190, 116, 200, ICE);
    // Pre-settled 1:2 Snowdrift piled smoothly on top of the Ice bridge (x = 62..114, height 13).
    for row in 0..13 {
        c.rect(62 + row * 2, 189 - row, 114 - row * 2, 190 - row, SNOW);
    }

    // Upper Shatterable Crystal Arch linking the Upper Spire Belfry (x = 62) toward mid-field!
    c.plank(62, 78, 112, 72, -10, 4, CRYSTAL);
    c.rect(108, 66, 116, 76, STONE);
    c.fill_air(111, 14, 113, 66, METAL);

    // High Suspended Molten Reliquary Brazier (x = 64..98, y = 96..118) hung by Metal chains
    // beneath the Crystal arch, poised directly over the Lower Ice & Snowdrift Bridge!
    // Uses permanent molten Lava (0 idle decay) inside a Stone+Metal bowl with Crystal bottom lens.
    // Safely clear of Spawn 2 ([38, 77]), Spawn 0 ([116, 137]), and the Ice spire tip (x = 105)!
    c.fill_air(68, 74, 70, 96, METAL);
    c.fill_air(92, 72, 94, 96, METAL);
    // SIM 46: a stretch of rope in the chain, so that ordinary shots can cut it.
    c.rect(68, 84, 70, 90, WOOD);
    c.rect(92, 84, 94, 90, WOOD);
    c.rect(64, 96, 70, 118, STONE);
    c.rect(92, 96, 98, 118, STONE);
    c.rect(64, 112, 98, 118, METAL);
    c.rect(74, 112, 88, 118, CRYSTAL);
    c.rect(70, 102, 92, 112, LAVA);

    // Mid-Field Ice Cathedral Bridge & Snow Avalanche Mound (x = 152..224, y = 148..158).
    // Thick meltable Ice deck with tapered Ice underside ribs just below the Spawn 0 sightline.
    c.rect(152, 148, 224, 158, ICE);
    for dy in 0..8 {
        c.rect(156 + dy * 2, 158 + dy, 220 - dy * 2, 159 + dy, ICE);
    }
    // Pre-settled 1:2 Snow avalanche mound perched on top (x = 162..206, height 11).
    for row in 0..11 {
        c.rect(162 + row * 2, 147 - row, 206 - row * 2, 148 - row, SNOW);
    }

    // Sealed Mid-Field Brimstone Reliquary Vault (x = 156..200, y = 188..216) suspended beneath
    // the Ice Cathedral Bridge by Metal chains! Crack its Crystal skylight as melted Water pours
    // down -> violent hissing Steam + ToxicGas eruption; ignite it -> roaring sticky flames!
    c.fill_air(160, 164, 162, 188, METAL);
    c.fill_air(194, 164, 196, 188, METAL);
    c.rect(156, 188, 200, 216, STONE);
    c.rect(160, 192, 196, 210, BRIMSTONE);
    c.rect(166, 188, 190, 192, CRYSTAL);

    // Central Gothic Crystal Archway spanning over the central abyss (x = 224..256 mirrored -> 224..288).
    // Shattering this fragile Crystal arch drops rivals directly onto the Central Molten Brazier
    // or straight through the open central abyss chasm!
    c.plank(224, 150, 256, 142, -4, 4, CRYSTAL);
    // Pre-settled central Snow cap perched on a flat Ice keystone at the arch crown!
    c.rect(238, 138, 256, 144, ICE);
    for row in 0..5 {
        c.rect(240 + row * 2, 137 - row, 256, 138 - row, SNOW);
    }

    // Central Suspended Molten Brazier Sanctum (x = 228..256 mirrored -> 228..284, y = 194..224).
    // Anchored by gothic Metal chains to the Brimstone Vault flank; cradles a glowing Lava hearth
    // right above the open central abyss chasm!
    c.plank(200, 192, 228, 196, 0, 2, METAL);
    c.rect(228, 194, 234, 224, METAL);
    c.rect(228, 216, 246, 224, STONE);
    c.rect(246, 216, 256, 224, CRYSTAL);
    c.rect(234, 202, 256, 216, LAVA);

    // High Overhead Ice-and-Crystal Chandelier Arch (x = 192..256 mirrored, y = 34..56).
    // Anchored cleanly to the central cathedral nave keystone (leaves y = 60..136 wide open for
    // soaring Gusty Low-G duel arcs!) with Crystal prism faces & meltable Ice drip-ribs!
    c.plank(194, 54, 256, 34, -4, 5, CRYSTAL);
    for &(ix, len) in &[(208, 12), (228, 15), (246, 11)] {
        for dy in 0..len {
            let hw = ((len - dy) / 4).max(1);
            c.rect(ix - hw, 48 + dy, ix + hw, 49 + dy, ICE);
        }
    }

    c.mirror();
    terrain_level(
        "Frozen Reliquary",
        LevelTheme::ObsidianReliquary,
        65,
        WindProfile::Gusty,
        c,
        mirrored_spawns(&[[116, 137], [36, 189], [38, 77]]),
    )
}

/// *The Acid Catacombs* (Maps-Terrain-3): vaulted gothic catacombs suspending glass-lined,
/// Crystal-plugged Acid vats high above destructible Stone-and-Wood bridges and sealed Oil &
/// Gunpowder crypt chambers, all draining into an open central Acid/Water sump (`y = 272..288`
/// visible for Lava Tide Step 1). Shattering a Crystal plug rains corrosive Acid through the
/// catacomb bridges into the volatile crypt vaults below, while a single spark turns the sealed
/// Oil & Gunpowder crypts into a floor-shattering subterranean inferno.
fn acid_catacombs() -> LevelData {
    let mut c = Canvas::new();

    // Vaulted catacomb roof (y = 0..15) with gothic stone ceiling ribs.
    c.rect(0, 0, 256, 3, BEDROCK);
    c.rect(0, 3, 256, 11, STONE);
    for x in 0..256 {
        let rib = if x < 72 {
            4 + (72 - x) / 9 + noise(x / 5, 0, 71, 3)
        } else if x > 212 {
            3 + (x - 212) / 9 + noise(x / 4, 0, 72, 2)
        } else {
            1 + noise(x / 7, 0, 73, 3)
        };
        c.rect(x, 11, x + 1, 11 + rib, STONE);
    }

    // Outer catacomb retaining wall (x = 0..16) + outer Bedrock footing + thin 4 px sump Bedrock.
    c.rect(0, 11, 16, 274, STONE);
    c.rect(0, 274, 56, H, BEDROCK);
    c.rect(56, 284, 256, H, BEDROCK);

    // Lower Crypt Alcove (Spawn 1: [36, 217]) anchored cleanly to the outer wall and bedrock.
    c.rect(16, 222, 62, 284, STONE);
    c.rect(16, 218, 62, 222, DIRT);
    c.rect(16, 204, 21, 218, STONE);
    // Decorative gothic wall buttress stepping down the outer catacomb wall.
    for y in 126..182 {
        let w = 16 + (182 - y) / 9;
        c.rect(16, y, w.min(24), y + 1, STONE);
    }

    // Upper Ossuary Gallery (Spawn 2: [36, 83]) on solid Stone with gothic corbel & parapet.
    c.rect(16, 88, 60, 100, STONE);
    c.rect(16, 84, 60, 88, DIRT);
    c.rect(16, 70, 21, 84, STONE);
    for y in 100..126 {
        let w = 16 + (126 - y) / 2;
        c.rect(16, y, w.min(38), y + 1, STONE);
    }

    // Destructible Lower Crypt Floor Slab (x = 62..194, y = 228..244) spanning over the open
    // under-crypt drainage channel (y = 244..284 -> Air + shallow Water).
    c.rect(62, 232, 194, 244, STONE);
    c.rect(62, 228, 194, 232, DIRT);

    // Mid-Tier Catacomb Duel Pier (Spawn 0: [116, 139], mirrors to [396, 139] -> 280 px span).
    // Vaulted Stone arch underneath (y = 198..228) lets lower-floor Artificers move freely!
    c.rect(98, 144, 136, 154, STONE);
    c.rect(98, 140, 136, 144, DIRT);
    c.rect(104, 154, 130, 198, STONE);
    c.rect(104, 198, 111, 228, STONE);
    c.rect(123, 198, 130, 228, STONE);
    // Small Gunpowder keg tucked under the vaulted catacomb arch (clear of all spawns!).
    c.keg(117, 227);

    // Outer Destructible Wood-and-Stone Catacomb Bridge (x = 60..98, y = 144..152).
    // Hung from the Upper Ossuary Gallery inner lip by a Wood support strut so Spawn 1's alcove
    // stays completely open above!
    c.fill_air(60, 100, 63, 144, WOOD);
    c.rect(60, 144, 98, 148, WOOD);
    c.rect(60, 148, 98, 152, STONE);

    // Inner Grand Destructible Stone-and-Wood Catacomb Bridge (x = 136..226, y = 142..150).
    // Wood timber roadway over destructible Stone arch blocks + central Wood support stilt.
    c.plank(136, 142, 226, 142, 4, 4, WOOD);
    c.plank(136, 146, 226, 146, 4, 4, STONE);
    c.rect(178, 150, 182, 200, WOOD);

    // Central Ossuary Arch Bridge (x = 226..256 mirrored -> 226..286, y = 140..150).
    // Destructible Wood roadway over Stone ribs spanning cleanly above the central Acid/Water pit!
    c.rect(226, 140, 256, 144, WOOD);
    c.rect(226, 144, 256, 150, STONE);
    c.rect(224, 144, 230, 156, STONE);

    // Sealed Outer Oil Sarcophagus Pool (x = 72..102, y = 226..240) recessed in the outer floor.
    // 36+ px right of Spawn 1 ([36, 217]) -> safely clear of CT-9.
    c.rect(70, 226, 104, 244, STONE);
    c.rect(74, 228, 100, 238, OIL);

    // Sealed Twin Oil & Gunpowder Crypt Chambers (x = 134..196, y = 200..232) right below the
    // Inner Catacomb Bridge! Separated by a thin burnable Wood door with fragile Crystal skylights.
    // Left crypt: Oil Chamber (x = 138..164, y = 206..228).
    c.rect(134, 200, 196, 232, STONE);
    c.rect(138, 204, 164, 228, AIR);
    c.rect(142, 200, 160, 204, CRYSTAL);
    c.rect(138, 208, 164, 228, OIL);
    // Burnable Wood partition door linking the Oil crypt straight into the Gunpowder crypt!
    c.rect(164, 206, 168, 226, WOOD);
    // Right crypt: Gunpowder Vault (x = 168..192, y = 206..228).
    c.rect(168, 204, 192, 228, AIR);
    c.rect(172, 200, 188, 204, CRYSTAL);
    c.rect(168, 208, 192, 228, GUNPOWDER);

    // Overhead Crystal-Plugged Acid Vats (2 px Crystal inner liner on sides & floor -> 0 Acid
    // contact with Stone/Wood/Metal even diagonally -> 0 idle cell changes over 600 ticks!).
    // Vat A (Outer Acid Vat above Outer Catacomb Bridge, x = 64..96, y = 46..74):
    c.fill_air(66, 11, 68, 46, WOOD);
    c.fill_air(92, 11, 94, 46, WOOD);
    c.rect(64, 46, 68, 74, STONE);
    c.rect(92, 46, 96, 74, STONE);
    c.rect(64, 70, 96, 74, STONE);
    c.rect(68, 50, 70, 70, CRYSTAL);
    c.rect(90, 50, 92, 70, CRYSTAL);
    c.rect(68, 68, 92, 70, CRYSTAL);
    c.rect(72, 70, 88, 74, CRYSTAL);
    c.rect(70, 52, 90, 68, ACID);

    // Vat B (Mid-Field Acid Vat suspended directly over the Inner Bridge & Crypts, x = 162..202, y = 40..70):
    c.fill_air(165, 11, 167, 40, WOOD);
    c.fill_air(197, 11, 199, 40, WOOD);
    c.rect(162, 40, 168, 70, STONE);
    c.rect(196, 40, 202, 70, STONE);
    c.rect(162, 66, 202, 70, STONE);
    c.rect(168, 46, 170, 66, CRYSTAL);
    c.rect(194, 46, 196, 66, CRYSTAL);
    c.rect(168, 64, 196, 66, CRYSTAL);
    c.rect(172, 66, 192, 70, CRYSTAL);
    c.rect(162, 52, 168, 60, CRYSTAL);
    c.rect(196, 52, 202, 60, CRYSTAL);
    c.rect(170, 48, 194, 64, ACID);

    // Vat C (Central Grand Acid Vat at ceiling keystone, x = 230..256 mirrored -> 230..282, y = 26..56):
    c.fill_air(233, 11, 235, 26, WOOD);
    c.rect(230, 26, 236, 56, STONE);
    c.rect(230, 52, 240, 56, STONE);
    c.rect(236, 32, 238, 52, CRYSTAL);
    c.rect(236, 50, 256, 52, CRYSTAL);
    c.rect(240, 52, 256, 56, CRYSTAL);
    c.rect(238, 34, 256, 50, ACID);

    // Outer Under-Crypt Water Drainage Channel (x = 56..194, y = 266..284) + Open Central
    // Crystal-Lined Acid/Water Drainage Pit (x = 200..256 mirrored -> 200..312, y = 250..284).
    // Stone weir (x = 194..198) + 2 px Crystal liner (x = 198..200) keeps Acid 100 % inert on
    // Bedrock (y = 284..288), with lighter Water (density 100) floating calmly on Acid (120)!
    c.rect(194, 246, 198, 284, STONE);
    c.rect(198, 246, 200, 284, CRYSTAL);
    c.fill_air(56, 268, 194, 284, WATER);
    c.fill_air(200, 268, 256, 284, ACID);
    c.fill_air(200, 252, 256, 268, WATER);

    c.mirror();
    terrain_level(
        "The Acid Catacombs",
        LevelTheme::ObsidianReliquary,
        100,
        WindProfile::Calm,
        c,
        mirrored_spawns(&[[116, 139], [36, 217], [36, 83]]),
    )
}

/// *Skyforge Aqueducts* (Maps-Terrain-3): twin cantilevered Sand-and-Stone sky aqueducts brimming
/// with Water and Oil sealed behind breakable Dirt/Crystal sluice gates, poised directly above
/// suspended Wood & Gunpowder trestles, sealed Brimstone pilings, and a deep central open trough
/// (`y = 272..288` for immediate Lava Tide Step 1 visibility & ring-out peril). Gusty wind bends
/// lobs across the open skyline while breaching either sluice gate unleashes cascading Water or
/// flaming Oil torrents across the trestles and Brimstone pilings below.
fn skyforge_aqueducts() -> LevelData {
    let mut c = Canvas::new();

    // Open windswept Skyforge skyline with tall bronze-and-stone outer aqueduct pylons (x = 0..16).
    c.rect(0, 22, 16, 274, STONE);
    c.rect(0, 22, 20, 28, METAL);
    c.rect(0, 128, 18, 134, METAL);
    c.rect(0, 274, 52, H, BEDROCK);

    // Lower Foundry Dock Bastion (Spawn 1: [36, 203]) anchored to the outer pylon & Bedrock.
    c.rect(16, 208, 62, 284, STONE);
    c.rect(16, 204, 62, 208, DIRT);
    c.rect(16, 190, 21, 204, STONE);
    // Thin 4 px Bedrock floor under the outer quench canal (x = 52..194); center x = 194..318
    // (124 px wide) stays a completely open ring-out trough all the way to y = 288!
    c.rect(52, 284, 194, H, BEDROCK);
    c.rect(188, 262, 194, 284, STONE);
    c.fill_air(62, 266, 188, 284, WATER);

    // High Aqueduct Bastion (Spawn 2: [36, 65]) overlooking the twin high aqueduct channels!
    c.rect(16, 70, 62, 82, STONE);
    c.rect(16, 66, 62, 70, DIRT);
    c.rect(16, 52, 21, 66, STONE);
    for y in 82..116 {
        let w = 16 + (116 - y) / 2;
        c.rect(16, y, w.min(44), y + 1, STONE);
    }

    // Mid-Tier Aqueduct Duel Pier (Spawn 0: [102, 145], mirrors to [410, 145] -> 308 px span).
    // Twin arched Stone-and-Metal legs stand over the outer dock & canal, leaving an open archway!
    c.rect(88, 150, 128, 160, STONE);
    c.rect(88, 146, 128, 150, DIRT);
    c.rect(86, 150, 90, 158, METAL);
    c.rect(126, 150, 130, 158, METAL);
    c.rect(92, 160, 100, 284, STONE);
    c.rect(116, 160, 124, 224, STONE);
    c.rect(92, 160, 124, 172, STONE);
    // Diagonal Metal/Stone aqueduct arch tying the inner leg cleanly back into the main pier!
    c.plank(98, 238, 120, 218, 0, 4, STONE);
    c.plank(98, 242, 122, 222, 0, 2, METAL);
    // Outer Wood walkway linking the pylon bracket to Spawn 0 pier.
    c.rect(16, 150, 44, 156, STONE);
    c.plank(44, 152, 88, 150, 3, 3, WOOD);

    // Twin High Sand-and-Stone Aqueduct Channels (x = 62..188, y = 44..74).
    // Cantilevered outward from the High Aqueduct Bastion with riveted Metal suspension braces
    // angled cleanly behind Spawn 0 so the entire mid-field & Turn-1 duel arc remain unobstructed!
    c.plank(24, 108, 82, 74, 0, 3, METAL);
    c.plank(16, 36, 126, 52, 0, 2, METAL);
    c.plank(16, 26, 186, 48, 0, 2, METAL);
    // Outer Channel: Water Aqueduct over Sand silt bed (x = 62..124, y = 48..74).
    c.rect(62, 48, 66, 74, STONE);
    c.rect(62, 68, 124, 74, STONE);
    // Breakable Crystal bottom floodgate in the Water Aqueduct floor!
    c.rect(84, 68, 100, 74, CRYSTAL);
    c.rect(66, 64, 120, 68, SAND);
    c.rect(66, 52, 120, 64, WATER);
    // Breakable Dirt + Crystal inter-channel sluice gate (x = 120..126, y = 48..68).
    c.rect(120, 48, 126, 58, DIRT);
    c.rect(120, 58, 126, 68, CRYSTAL);
    // Inner Channel: Oil Aqueduct over Sand silt bed (x = 126..188, y = 44..74).
    c.rect(124, 68, 188, 74, STONE);
    // Breakable Crystal bottom floodgate poised straight over the Gunpowder trestle below!
    c.rect(152, 68, 170, 74, CRYSTAL);
    c.rect(126, 64, 182, 68, SAND);
    c.rect(126, 50, 182, 64, OIL);
    // Breakable Dirt + Crystal outlet sluice gate facing the central canyon (x = 182..188).
    c.rect(182, 46, 188, 57, DIRT);
    c.rect(182, 57, 188, 68, CRYSTAL);

    // Upper Suspended Wood & Gunpowder Trestle Bridge (x = 128..232, y = 148..156).
    // Spans from Spawn 0 pier to the Central Brimstone Spire right under the Oil aqueduct!
    c.plank(128, 150, 232, 152, 5, 4, WOOD);
    // Elevated Gunpowder Trestle Magazine (x = 152..176, y = 136..154; 50 px from Spawn 0!).
    c.rect(152, 136, 176, 154, WOOD);
    c.rect(154, 138, 174, 152, GUNPOWDER);

    // Lower Suspended Wood & Gunpowder Trestle (x = 124..200, y = 208..214) over the open trough.
    c.plank(124, 210, 200, 208, 3, 4, WOOD);
    c.keg(150, 208);
    c.keg(180, 208);

    // Mid-Field Brimstone Piling (x = 198..224, y = 154..226) hung beneath the upper trestle!
    // Stone frame with fragile Crystal flood-windows so Water from the aqueduct triggers Steam +
    // ToxicGas while flaming Oil or Gunpowder ignites a roaring Brimstone blaze!
    c.rect(198, 154, 224, 226, STONE);
    c.rect(203, 160, 219, 220, BRIMSTONE);
    c.rect(198, 176, 203, 204, CRYSTAL);
    c.rect(219, 176, 224, 204, CRYSTAL);
    c.rect(206, 154, 216, 160, CRYSTAL);

    // Central Skyforge Brimstone Piling & Bridge Deck (x = 232..256 mirrored -> 232..280).
    // Perched directly above the 124 px wide open central ring-out trough (y = 228..288 is AIR!).
    c.rect(232, 152, 256, 164, STONE);
    c.rect(240, 152, 256, 160, BRIMSTONE);
    c.rect(236, 164, 256, 226, STONE);
    c.rect(242, 172, 256, 218, BRIMSTONE);
    c.rect(236, 184, 242, 206, CRYSTAL);
    c.rect(246, 218, 256, 226, CRYSTAL);

    c.mirror();
    terrain_level(
        "Skyforge Aqueducts",
        LevelTheme::CopperFoundry,
        100,
        WindProfile::Gusty,
        c,
        mirrored_spawns(&[[102, 145], [36, 203], [36, 65]]),
    )
}

/// *Obsidian Spire* (Maps-Terrain-3): vertical mirrored Low-G (`65%`, `Gusty`) twin obsidian
/// fortress towers equipped with BouncyShroom launch pads, hanging Crystal & Oil lanterns, and
/// breakable Wood/Crystal bridge floors, framing a dramatic central molten Lava forge shaft
/// flanked by deep open ring-out trenches (`y = 272..288` wide open for CT-5 Lava Tide Step 1).
fn obsidian_spire() -> LevelData {
    let mut c = Canvas::new();

    // Gothic vaulted obsidian fortress roof cap (x = 0..124) + tall outer fortress wall
    // (x = 0..20, y = 14..274) + heavy Bedrock tower foundation (x = 0..118, y = 274..288),
    // leaving x = 118..212 as a 94 px wide OPEN RING-OUT TRENCH flanking the central molten
    // Lava forge shaft on each side!
    c.rect(0, 0, 120, 3, BEDROCK);
    c.rect(0, 3, 124, 18, STONE);
    for x in 0..124 {
        let drop = if x < 48 {
            6 + noise(x / 4, 0, 81, 3)
        } else {
            2 + noise(x / 5, 0, 82, 3)
        };
        c.rect(x, 18, x + 1, 18 + drop, STONE);
    }
    c.rect(0, 18, 20, 274, STONE);
    c.rect(0, 274, 118, H, BEDROCK);

    // Tier 1: Lower Fortress Courtyard (Spawn 1: [44, 221], massive obsidian bastion masonry
    // with gothic vaulted foundation chamber underneath!).
    c.rect(20, 222, 122, 274, STONE);
    c.rect(52, 248, 88, 274, AIR);
    c.rect(58, 242, 82, 248, AIR);
    c.rect(20, 208, 25, 222, STONE);
    // Outer fortress stepped buttresses climbing the wall between tiers.
    for y in 154..206 {
        let w = 20 + (206 - y) / 10;
        c.rect(20, y, w.min(28), y + 1, STONE);
    }
    // Courtyard BouncyShroom Launch Pad (x = 74..108, y = 216..222; 30+ px right of Spawn 1!)
    // catapults Artificers & bouncing spells sky-high in 65% Low-G!
    c.rect(74, 216, 108, 222, BOUNCY_SHROOM);

    // Tier 2: Mid Fortress Battlement (Spawn 0 Duel: [102, 139], mirrors to [410, 139] -> 308 px).
    // Solid Stone battlement deck (x = 74..126, y = 140..152) + gothic inner tower pillar.
    c.rect(74, 140, 126, 152, STONE);
    c.rect(112, 152, 122, 222, STONE);
    c.rect(114, 152, 120, 222, METAL);
    // Gothic stone corbel supporting the battlement lip over the open trench.
    for dy in 0..16 {
        c.rect(122, 152 + dy, (128 - dy / 3).max(122), 153 + dy, STONE);
    }
    // Breakable Wood & Crystal interior tower floor (x = 20..74, y = 142..148) over the Courtyard!
    c.rect(20, 142, 44, 148, WOOD);
    c.rect(44, 142, 74, 148, CRYSTAL);

    // Tier 3: Upper Spire Crown (Spawn 2: [50, 65], solid Stone turret deck + crenellation).
    c.rect(20, 66, 84, 80, STONE);
    c.rect(20, 52, 26, 66, STONE);
    for y in 80..112 {
        let w = 20 + (112 - y) / 2;
        c.rect(20, y, w.min(40), y + 1, STONE);
    }
    // Breakable upper spire cantilever floor (x = 84..122, y = 68..74) of Wood & Crystal!
    c.rect(84, 68, 104, 74, WOOD);
    c.rect(104, 68, 122, 74, CRYSTAL);
    // Soaring obsidian flying-buttress arch arm extending from the fortress roof out above the
    // chasm and molten forge shaft to anchor Lantern 1 and Lantern 4 cleanly!
    c.plank(118, 16, 166, 44, -4, 6, STONE);
    c.plank(118, 10, 220, 28, -5, 6, STONE);

    // Chasm Breakable Bridge Floor (x = 126..214, y = 144..150) spanning over the open ring-out
    // trench directly to the Central Molten Lava Forge Shaft!
    c.plank(126, 145, 156, 147, 1, 4, WOOD);
    c.plank(156, 147, 186, 147, 2, 4, CRYSTAL);
    c.plank(186, 147, 214, 145, 1, 4, WOOD);

    // Trench-Edge BouncyShroom Trampoline Island (x = 144..182, y = 202..220) floating over the
    // open ring-out trench (y = 220..288 stays 100 % open AIR!).
    c.rect(144, 202, 182, 210, BOUNCY_SHROOM);
    c.rect(148, 210, 178, 218, STONE);
    c.rect(154, 218, 172, 222, STONE);

    // Upper Chasm BouncyShroom Deflector Pad (x = 132..150, y = 92..104) for Low-G trickshots!
    c.rect(132, 92, 150, 98, BOUNCY_SHROOM);
    c.rect(134, 98, 148, 104, STONE);

    // Vertical BouncyShroom Shaft Bumpers hugging the outer face of the central Lava forge shaft!
    c.rect(204, 158, 212, 192, BOUNCY_SHROOM);

    // Hanging Crystal & Oil Lanterns (all >= 32 px clear of every spawn for CT-9!).
    // Lantern 1: High Chasm Lantern suspended from the flying-buttress arch above the Crystal bridge!
    c.fill_air(159, 44, 161, 68, METAL);
    // SIM 46: a stretch of rope in the chain, so that ordinary shots can cut it.
    c.rect(159, 54, 161, 60, WOOD);
    c.flask(160, 78, OIL);
    // Lantern 2: Under-Bridge Lantern dangling directly above the Trench Trampoline!
    c.fill_air(173, 151, 175, 164, METAL);
    c.rect(173, 155, 175, 161, WOOD);
    c.flask(174, 174, OIL);
    // Lantern 3: Lower Courtyard Lantern hung under the breakable mid-tower floor!
    c.fill_air(83, 152, 85, 164, METAL);
    c.rect(83, 155, 85, 161, WOOD);
    c.flask(84, 174, OIL);
    // Lantern 4: High Forge Shaft Lantern suspended from the upper flying buttress over the Lava shaft!
    c.fill_air(214, 30, 216, 52, METAL);
    c.rect(214, 40, 216, 46, WOOD);
    c.flask(215, 62, OIL);

    // Dramatic Central Molten Lava Forge Shaft (x = 212..256 mirrored -> 212..300).
    // Thick riveted Stone+Metal forge shaft walls flanking a deep molten Lava hearth (y = 248..284)
    // over thin 4 px Bedrock (y = 284..288), topped by a mid-shaft suspended Lava Crucible and a
    // fragile Crystal skylight walkway spanning the forge mouth at y = 144..148!
    c.rect(212, 142, 222, 284, STONE);
    c.rect(222, 142, 226, 284, METAL);
    c.rect(212, 284, 256, H, BEDROCK);
    // Lower Molten Lava Forge Sump (y = 248..284 -> visible in CT-5 band y = 272..284!).
    c.rect(226, 248, 256, 284, LAVA);
    // Mid-Shaft Suspended Molten Lava Crucible (y = 180..210) with shatterable Crystal bottom lens!
    c.rect(226, 204, 242, 210, STONE);
    c.rect(242, 204, 256, 210, CRYSTAL);
    c.rect(226, 186, 256, 204, LAVA);
    // Breakable Crystal Skylight Bridge spanning directly across the central Lava forge mouth!
    c.rect(226, 144, 256, 148, CRYSTAL);

    c.mirror();
    terrain_level(
        "Obsidian Spire",
        LevelTheme::ObsidianReliquary,
        65,
        WindProfile::Gusty,
        c,
        mirrored_spawns(&[[102, 139], [44, 221], [50, 65]]),
    )
}

fn tables_and_palette() -> (Tables, Vec<[u8; 3]>) {
    let set = content::load(&content::builtin::files()).unwrap();
    let tables = content::compile(&set).unwrap();
    (tables, level_palette(&set))
}

mod biomes;

fn maps() -> [(&'static str, LevelData); 14] {
    [
        ("drowned_apothecary", drowned_apothecary()),
        ("gallows_bridges", gallows_bridges()),
        ("powder_mill", powder_mill()),
        ("crystal_conduit", crystal_conduit()),
        ("alchemists_cistern", alchemists_cistern()),
        ("volcanic_forge", volcanic_forge()),
        ("frozen_reliquary", frozen_reliquary()),
        ("acid_catacombs", acid_catacombs()),
        ("skyforge_aqueducts", skyforge_aqueducts()),
        ("obsidian_spire", obsidian_spire()),
        ("mossfall_vale", biomes::mossfall_vale()),
        ("helix_laboratory", biomes::helix_laboratory()),
        ("cinder_rail", biomes::cinder_rail()),
        ("sunken_orchard", biomes::sunken_orchard()),
    ]
}

fn repo_path(rel: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

#[test]
fn shipped_maps_match_their_generator() {
    let (tables, palette) = tables_and_palette();
    let bless = std::env::var_os("BLESS").is_some();
    for (id, level) in maps() {
        let report = level.validate(&tables);
        assert!(report.ok(), "{id}: {:?}", report.failures);
        let png = level.to_png(&palette).unwrap();
        eprintln!(
            "{id}: density {}/{} = {}%, blob {} B, png {} B, spawns {:?}",
            report.dense_cells,
            report.area,
            report.dense_cells * 100 / report.area,
            level.to_blob().unwrap().len(),
            png.len(),
            level.meta.spawns
        );
        let path = repo_path(&format!("content/levels/{id}.png"));
        if bless {
            std::fs::write(&path, &png).unwrap();
        }
        let shipped = std::fs::read(&path).unwrap();
        assert!(
            shipped == png,
            "{id}: content/levels differs from the generator; run with BLESS=1"
        );
        assert_eq!(LevelData::from_png(&shipped).unwrap(), level);
        if std::env::var_os("PREVIEW").is_some() {
            write_preview(id, &level, &palette);
        }
    }
}

#[test]
fn maps_are_mirror_fair() {
    for (id, level) in maps() {
        let w = usize::from(level.w);
        let mut asym = 0;
        for row in level.cells.chunks(w) {
            for x in 0..w / 2 {
                asym += usize::from(row[x] != row[w - 1 - x]);
            }
        }
        // Only the gallows (one post, one beam) is deliberately asymmetric.
        assert!(asym < 200, "{id}: {asym} asymmetric cells");
        let n = level.meta.spawns.len();
        assert!((2..=6).contains(&n) && n % 2 == 0, "{id}: {n} spawns");
        if !matches!(id, "drowned_apothecary" | "gallows_bridges") {
            assert_eq!(n, 6, "{id}: expected 6 spawns");
        }
        // Artificers take spawns in order, so each consecutive pair must be a mirror image with
        // the left spawn first: a duel (spawns 0, 1) starts one artificer per half.
        for (k, pair) in level.meta.spawns.chunks(2).enumerate() {
            let [[lx, ly], [rx, ry]] = [pair[0], pair[1]];
            assert!(
                lx < level.w / 2 && rx == level.w - lx && ry == ly,
                "{id}: spawn pair {k} {:?} is not a left/right mirror",
                pair
            );
        }
    }
}

/// ~10 s of sim on each map: nothing structural collapses, liquids settle, little is lost to
/// the abyss, and every spawn keeps its footing and headroom.
#[test]
fn maps_are_stable_for_ten_seconds() {
    let (tables, _) = tables_and_palette();
    let tables = Arc::new(tables);
    for (id, level) in maps() {
        let seats: Vec<LocalSeat> = (0..2)
            .map(|t| LocalSeat {
                team: TeamId(t),
                spellbook: tables.default_spellbook.clone(),
                skin: None,
            })
            .collect();
        let (start, blobs) = local_start(7, MatchConfig::duel(), &level, &seats).unwrap();
        let init = resolve(&start, &blobs, &tables).unwrap();
        let mut sim = Sim::new(tables.clone(), &init).unwrap();
        // A duel puts one artificer on each half, at mirror-image spots.
        let width = i32::from(level.w);
        let wz = sim.artificers();
        assert_eq!(wz.len(), 2);
        assert!(
            wz[0].pos.x < width / 2 && wz[1].pos.x > width / 2 && wz[0].pos.y == wz[1].pos.y,
            "{id}: duel spawns {:?} vs {:?}",
            wz[0].pos,
            wz[1].pos
        );
        assert_eq!(
            wz[0].pos.x + wz[1].pos.x,
            width,
            "{id}: duel spawns not mirrored"
        );
        let count = |sim: &Sim| {
            let mut n = [0u32; 64];
            for c in sim.cells() {
                n[usize::from(c.mat.0)] += 1;
            }
            n
        };
        let before = count(&sim);
        let snap_0: Vec<MatId> = sim.cells().iter().map(|c| c.mat).collect();
        let mut out = Vec::new();
        let mut snap_9s = Vec::new();
        for t in 0..600 {
            sim.tick(TickInput::default(), &mut out);
            if t == 539 {
                snap_9s = sim.cells().iter().map(|c| c.mat).collect();
            }
        }
        let after = count(&sim);
        let changed_over_600 = sim
            .cells()
            .iter()
            .zip(&snap_0)
            .filter(|(c, m)| c.mat != **m)
            .count();
        let moved_last_second = sim
            .cells()
            .iter()
            .zip(&snap_9s)
            .filter(|(c, m)| c.mat != **m)
            .count();
        let names = |m: usize| tables.materials[m].name.clone();
        let diff: Vec<String> = (0..tables.materials.len())
            .filter(|&m| before[m] != after[m])
            .map(|m| format!("{}: {} → {}", names(m), before[m], after[m]))
            .collect();
        eprintln!(
            "{id}: after 600 ticks; changed total: {changed_over_600}; changed in the last second: {moved_last_second}; {diff:?}"
        );
        // Structure: static solids never move while untouched.
        for m in [
            BEDROCK,
            STONE,
            DIRT,
            WOOD,
            METAL,
            ICE,
            CRYSTAL,
            BOUNCY_SHROOM,
        ] {
            assert_eq!(
                before[usize::from(m)],
                after[usize::from(m)],
                "{id}: {} changed",
                names(usize::from(m))
            );
        }
        // Liquids and powders: at most 2 % lost, and settled (little change in the last second).
        for m in [
            WATER,
            OIL,
            ACID,
            LAVA,
            SLIME,
            ARCANE_FLUX,
            SAND,
            SNOW,
            GUNPOWDER,
            BRIMSTONE,
        ] {
            let (b, a) = (before[usize::from(m)], after[usize::from(m)]);
            assert!(
                a * 100 >= b * 98,
                "{id}: {} {b} → {a}",
                names(usize::from(m))
            );
        }
        assert!(
            moved_last_second < 300,
            "{id}: still churning ({moved_last_second})"
        );
        // Maps-Terrain-1..3 arenas must settle with literally 0 idle cell changes
        // over 600 ticks (no leaking basins, no cascading powders, no accidental reactions).
        if !matches!(id, "drowned_apothecary" | "gallows_bridges") {
            assert_eq!(
                changed_over_600, 0,
                "{id}: expected 0 idle cell changes over 600 ticks, got {changed_over_600}"
            );
        }
        // Spawns still valid on the settled grid.
        let settled = LevelData {
            cells: sim.cells().iter().map(|c| c.mat).collect(),
            ..level.clone()
        };
        let report = settled.validate(&tables);
        assert!(report.ok(), "{id} after 10 s: {:?}", report.failures);
    }
}

/// The order of the pairs matters: duels begin at the first one. Four maps begin at places from which the
/// first shot still arrives but does not decide the duel, which whoever went first won 72 times in 100.
///
/// Neon's F5 redesign: in a duel on either map the first artificer has a viable shot on turn 1:
/// some spell, at some aim and power, hits the other artificer or lands within 16 px of it (aim
/// preview from the spawn, Calm wind).
#[test]
fn duels_have_a_turn_one_shot() {
    let (tables, _) = tables_and_palette();
    let tables = Arc::new(tables);
    for (id, level) in maps() {
        let (sim, me, foe) = turn_one(&tables, &level);
        let mut p = ShotPreview::default();
        let mut best: Option<(i32, u8, i32, u8)> = None;
        for wand in 0..sim::SLOTS as u8 {
            let preview = sim.lead_previewer(me, wand, 600).expect("ready shortcut");
            for deg in -30..=210i32 {
                let aim = (deg.rem_euclid(360) * 65_536 / 360) as u16;
                for power in (40..=100u8).step_by(5) {
                    preview(aim, power, &mut p);
                    let Some(i) = p.impact else { continue };
                    let d = match i.hit {
                        PreviewHit::Artificer(w) if w == foe.id => 0,
                        PreviewHit::Artificer(ArtificerId(_)) | PreviewHit::OutOfBounds => continue,
                        PreviewHit::Terrain(_) => {
                            (i.at.x - foe.pos.x).abs().max((i.at.y - foe.pos.y).abs())
                        }
                    };
                    if best.is_none_or(|b| d < b.0) {
                        best = Some((d, wand, deg, power));
                    }
                }
            }
        }
        eprintln!("{id}: best turn-1 shot (miss px, wand, aim°, power%) = {best:?}");
        let (d, ..) = best.expect("some shot lands");
        assert!(
            d <= 16,
            "{id}: nearest turn-1 shot lands {d} px from the foe"
        );
    }
}

/// A Calm-wind duel on `level`, advanced to the first `Action`: the sim, the active artificer and
/// its opponent.
fn turn_one(tables: &Arc<Tables>, level: &LevelData) -> (Sim, ArtificerId, sim::ArtificerView) {
    let seats: Vec<LocalSeat> = (0..2)
        .map(|t| LocalSeat {
            team: TeamId(t),
            spellbook: tables.default_spellbook.clone(),
            skin: None,
        })
        .collect();
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (start, blobs) = local_start(7, config, level, &seats).unwrap();
    let init = resolve(&start, &blobs, tables).unwrap();
    let mut sim = Sim::new(tables.clone(), &init).unwrap();
    let mut out = Vec::new();
    while !matches!(sim.needs(), Needs::Input(_)) {
        sim.tick(TickInput::default(), &mut out);
    }
    let me = sim.turn().active_artificer.expect("someone acts");
    let foe = sim.artificers().into_iter().find(|w| w.id != me).unwrap();
    (sim, me, foe)
}

/// Neon's N7 ruling (P3b): from an inner place of the Apothecary, where duels began until 2026-12-26, a full-power Brimstone Mortar
/// (spell 5, slot 4) at about 45° clears the central vault and lands on the opponent (within 16 px).
#[test]
fn apothecary_mortar_reaches_the_opponent_on_turn_one() {
    let (tables, _) = tables_and_palette();
    let tables = Arc::new(tables);
    let mut level = drowned_apothecary();
    level.meta.spawns.rotate_left(2);
    let (sim, me, foe) = turn_one(&tables, &level);
    let mine = sim.artificers().into_iter().find(|w| w.id == me).unwrap();
    let right = foe.pos.x > mine.pos.x;
    let mut p = ShotPreview::default();
    let mut best: Option<(i32, i32)> = None;
    for up in 40..=50i32 {
        let deg = if right { up } else { 180 - up };
        let aim = (deg * 65_536 / 360) as u16;
        sim.preview_shot(me, 2, aim, 100, 900, &mut p).unwrap();
        let Some(i) = p.impact else { continue };
        let d = match i.hit {
            PreviewHit::Artificer(w) if w == foe.id => 0,
            PreviewHit::Artificer(_) | PreviewHit::OutOfBounds => continue,
            PreviewHit::Terrain(_) => (i.at.x - foe.pos.x).abs().max((i.at.y - foe.pos.y).abs()),
        };
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, up));
        }
    }
    eprintln!("apothecary: full-power mortar, best (miss px, elevation°) = {best:?}");
    let (d, _) = best.expect("some mortar lands");
    assert!(d <= 16, "the mortar lands {d} px from the foe");
}

/// Neon's N6 ruling (P3b): the outer spires are flush with the map edges, so the old pockets
/// behind them (QA2 m2's [9, 172] and [503, 172]) are solid rock, and the edge columns are
/// solid from the spire top down.
#[test]
fn gallows_outer_spires_leave_no_edge_pocket() {
    let level = gallows_bridges();
    let at = |x: i32, y: i32| level.cells[(y * W + x) as usize].0;
    for x in [9, 503] {
        for y in 159..=172 {
            assert_ne!(at(x, y), AIR, "pocket cell ({x}, {y}) is open");
        }
    }
    for x in [0, 1, 510, 511] {
        assert!(
            (144..H).all(|y| at(x, y) != AIR),
            "edge column {x} has a gap"
        );
    }
}

/// Maps-Terrain-1..3: the 8 terrain-first arenas (`2..=9`) each ship 6
/// solid-footing spawns, balanced density (25–55 %), open bottom bands so Lava Tide step 1 is
/// immediately visible (CT-5), safe hazard separation around every spawn pedestal (CT-9), and
/// 6-seat FFA grounded spawn settle stability.
#[test]
fn terrain_arenas_meet_playability_and_ct_invariants() {
    let (tables, _) = tables_and_palette();
    let tables = Arc::new(tables);
    for (id, level) in maps().into_iter().skip(2) {
        let (width, height) = (i32::from(level.w), i32::from(level.h));
        let report = level.validate(&tables);
        assert!(report.ok(), "{id}: {:?}", report.failures);
        assert_eq!(level.meta.spawns.len(), 6, "{id}: must have 6 spawns");
        let density_pct = report.dense_cells * 100 / report.area;
        assert!(
            (25..=55).contains(&density_pct),
            "{id}: density {density_pct}% outside 25–55%"
        );

        // CT-5: Lava Tide step 1 fills non-Solid cells in bottom 16 rows; ensure >= 25% of that
        // band is non-Solid so rising Lava Tide is immediately visible on its first step.
        let non_solid_bottom = (height - 16..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let m = level.cells[(y * width + x) as usize];
                tables.mat(m).is_some_and(|p| p.phase != sim::Phase::Solid)
            })
            .count();
        assert!(
            non_solid_bottom >= (width * 4) as usize,
            "{id}: only {non_solid_bottom} non-Solid cells in Lava Tide step-1 band"
        );

        // CT-9: keep volatile/corrosive hazards safely away from all 6 spawn pedestals so no
        // seat gets deleted by Turn-1 spawn-trap RNG.
        for (si, &[sx, sy]) in level.meta.spawns.iter().enumerate() {
            let (sx, sy) = (i32::from(sx), i32::from(sy));
            for y in (sy - 20).max(0)..=(sy + 14).min(height - 1) {
                for x in (sx - 16).max(0)..=(sx + 16).min(width - 1) {
                    let m = level.cells[(y * width + x) as usize].0;
                    assert!(
                        !matches!(m, GUNPOWDER | ACID | OIL | BRIMSTONE | LAVA | EMBER),
                        "{id}: volatile/hazard mat {m} at ({x}, {y}) too close to spawn {si} ({sx}, {sy})"
                    );
                }
            }
        }

        // All 6 spawns hold 6 FFA Artificers grounded with zero damage and zero falls for 60 ticks.
        let seats: Vec<LocalSeat> = (0..6)
            .map(|t| LocalSeat {
                team: TeamId(t),
                spellbook: tables.default_spellbook.clone(),
                skin: None,
            })
            .collect();
        let config = MatchConfig {
            mode: sim::MatchMode::FreeForAll,
            ..MatchConfig::duel()
        };
        let (start, blobs) = local_start(13, config, &level, &seats).unwrap();
        let init = resolve(&start, &blobs, &tables).unwrap();
        let mut sim = Sim::new(tables.clone(), &init).unwrap();
        let mut ev = Vec::new();
        for _ in 0..60 {
            sim.tick(TickInput::default(), &mut ev);
        }
        for (w, &(x, y)) in sim.artificers().iter().zip(&init.level.spawns) {
            assert!(w.grounded, "{id}: artificer {:?} not grounded", w.id);
            assert_eq!(
                w.hp, w.max_hp,
                "{id}: artificer {:?} damaged at spawn",
                w.id
            );
            assert_eq!(
                (w.pos.x, w.pos.y),
                (i32::from(x), i32::from(y) - 6),
                "{id}: artificer {:?} drifted from spawn",
                w.id
            );
        }
        assert!(
            !ev.iter().any(|e| matches!(e, sim::SimEvent::Landed { .. })),
            "{id}: an artificer fell during spawn settle"
        );
    }
}

fn write_preview(id: &str, level: &LevelData, palette: &[[u8; 3]]) {
    let dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| repo_path("target"))
        .join("level-previews");
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = (u32::from(level.w) * 2, u32::from(level.h) * 2);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let m = level.cells[(y / 2 * u32::from(level.w) + x / 2) as usize].0;
            let c = if m == 0 {
                [24, 22, 34]
            } else {
                palette[usize::from(m)]
            };
            rgb.extend(c);
        }
    }
    for &[sx, sy] in &level.meta.spawns {
        for d in 0..8u32 {
            for (px, py) in [
                (u32::from(sx) * 2 + d, u32::from(sy) * 2),
                (u32::from(sx) * 2, u32::from(sy) * 2 - d),
            ] {
                let i = ((py * w + px) * 3) as usize;
                rgb[i..i + 3].copy_from_slice(&[255, 40, 200]);
            }
        }
    }
    let f = std::fs::File::create(dir.join(format!("{id}.png"))).unwrap();
    let mut enc = png::Encoder::new(f, w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.write_header().unwrap().write_image_data(&rgb).unwrap();
}

/// Blob hashes from shipped cartridges before moving these three pairs.
/// Rebuilding a replay from a newly generated fixture alone cannot spot a
/// typo in the archived places, since both ends would use the same typo.
#[test]
fn earlier_duel_starts_keep_their_recorded_blob_hashes() {
    let former = content::builtin::former_levels().unwrap();
    for (name, hash) in [
        (
            "sunken_orchard",
            0x836e_4744_7c73_ab81_4406_e4a3_542e_526a_u128,
        ),
        (
            "skyforge_aqueducts",
            0x132f_b2b1_b63a_856a_a758_bf66_c840_894c_u128,
        ),
        (
            "alchemists_cistern",
            0xdf2f_2a22_ed6d_a9f3_3dd7_e0ac_7043_f3af_u128,
        ),
        (
            "frozen_reliquary",
            0x30bf_14bb_345c_7e38_61e3_d8dc_6540_06c4_u128,
        ),
    ] {
        assert!(
            former
                .iter()
                .any(|(id, level)| *id == name && level.blob_hash().unwrap().0 == hash),
            "{name}"
        );
    }
}
