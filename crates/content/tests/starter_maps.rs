//! The two Phase 1 starter maps (CD §4.3, §7): generated here, shipped as PNG cartridges in
//! `content/levels/`.
//!
//! `cargo nextest run -p content --test starter_maps` regenerates both maps and checks the
//! committed files match byte for byte. To change a map, edit its painter below and run with
//! `BLESS=1` to rewrite the files; `PREVIEW=1` also writes 2× colour previews to
//! `target/level-previews/`.
//!
//! Each map is painted on the left half (x < 256) and mirrored, so duels are mirror-fair; the
//! spawn `(x, y)` mirrors to `(512 - x, y)` (feet cell, bottom centre; see `content::level`).

use std::sync::Arc;

use content::level::{LevelData, LevelMeta, LevelTheme, SuddenDeathDefault, WindProfile};
use content::{LocalSeat, Tables, level_palette, local_start, resolve};
use sim::{MatId, MatchConfig, Sim, TeamId, TickInput};

const W: i32 = 512;
const H: i32 = 288;

// Material ids (content/materials.ron).
const AIR: u8 = 0;
const BEDROCK: u8 = 1;
const STONE: u8 = 2;
const DIRT: u8 = 3;
const WOOD: u8 = 4;
const METAL: u8 = 5;
const CRYSTAL: u8 = 7;
const GUNPOWDER: u8 = 10;
const WATER: u8 = 15;
const OIL: u8 = 16;
const ACID: u8 = 17;

struct Canvas {
    c: Vec<u8>,
}

impl Canvas {
    fn new() -> Canvas {
        Canvas {
            c: vec![AIR; (W * H) as usize],
        }
    }

    fn set(&mut self, x: i32, y: i32, m: u8) {
        if (0..W).contains(&x) && (0..H).contains(&y) {
            self.c[(y * W + x) as usize] = m;
        }
    }

    fn get(&self, x: i32, y: i32) -> u8 {
        if (0..W).contains(&x) && (0..H).contains(&y) {
            self.c[(y * W + x) as usize]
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

    /// Copies the left half onto the right, mirrored about x = 256.
    fn mirror(&mut self) {
        for y in 0..H {
            for x in 0..W / 2 {
                let m = self.get(x, y);
                self.set(W - 1 - x, y, m);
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

/// Spawns as mirrored pairs `[L0, R0, L1, R1, …]`. `Sim::new` hands out spawns in wizard order
/// (seat by seat), so a duel takes the first pair and every 2-seat or 2-team match takes whole
/// mirrored pairs: one wizard on each half.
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
            author: "Brimstroke".into(),
            theme,
            gravity_pct: 100,
            wind_profile: wind,
            sudden_death: SuddenDeathDefault::LavaTide,
            spawns,
        },
        w: W as u16,
        h: H as u16,
        cells: c.c.into_iter().map(MatId).collect(),
    }
}

/// *The Drowned Apothecary*: stone-and-timber lab shelves hung on iron chains over twin basins
/// of Water under a slick of Oil, lined with Crystal flasks of Acid and Oil. A Metal catwalk
/// crowns the central stone column and a Metal drain pipe runs from it into each basin, so a
/// shock on the catwalk lights both pools.
fn drowned_apothecary() -> LevelData {
    let mut c = Canvas::new();

    // Vaulted ceiling with drips of stone.
    c.rect(0, 0, 256, 3, BEDROCK);
    c.rect(0, 3, 256, 10, STONE);
    for x in 0..256 {
        let drip = if x % 23 < 5 {
            4 + noise(x / 23, 0, 1, 8)
        } else {
            noise(x, 0, 2, 3)
        };
        c.rect(x, 10, x + 1, 10 + drip, STONE);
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
    c.rect(0, 154, 8, 170, STONE);
    c.rect(0, 272, 256, H, BEDROCK);

    // Central column with a Metal catwalk cap (mirrors to x 230..282).
    c.rect(232, 150, 256, 272, STONE);
    c.rect(214, 145, 256, 150, METAL);
    // Stone parapet on the catwalk.
    c.rect(218, 133, 226, 145, STONE);

    // Basin: ~30 px of Water under an 8 px slick of Oil, rim at y 196.
    c.rect(54, 242, 232, 272, WATER);
    c.rect(54, 234, 232, 242, OIL);
    // Drain pipe from the catwalk through the Oil into the Water (painted after the liquids),
    // so a shock on the catwalk reaches the pool.
    c.rect(222, 150, 226, 255, METAL);
    // Stone stepping stone in the basin (cover from the column, a perch over the oil).
    c.rect(118, 202, 146, 272, STONE);
    c.rect(118, 200, 146, 202, DIRT);

    // Lower shelf, hung on two chains.
    c.rect(66, 120, 180, 124, WOOD);
    c.rect(66, 124, 74, 130, STONE); // stone brackets
    c.rect(172, 124, 180, 130, STONE);
    for &x in &[70, 176] {
        c.fill_air(x - 1, 13, x + 1, 120, METAL);
    }
    // Cover on the lower shelf: a stone bookcase.
    c.rect(150, 104, 160, 120, STONE);
    c.flask(84, 119, ACID);
    c.flask(166, 119, OIL);

    // Upper shelf toward the centre, hung from the ceiling.
    c.rect(146, 70, 210, 74, WOOD);
    c.rect(202, 74, 210, 80, STONE);
    c.fill_air(205, 13, 207, 70, METAL);
    c.flask(160, 69, OIL);
    c.flask(194, 69, ACID);

    c.mirror();
    level(
        "The Drowned Apothecary",
        LevelTheme::DrownedApothecary,
        WindProfile::Calm,
        c,
        mirrored_spawns(&[[34, 169], [116, 119]]),
    )
}

/// *Gallows Bridges*: five stone spires over the abyss, linked by sagging Wood bridges. The
/// central spire carries a timber gallows; Gunpowder kegs sit under the inner bridges, Crystal
/// oil lanterns hang under the outer ones, and a Water trough with an iron chain hangs on each inner spire's flank.
fn gallows_bridges() -> LevelData {
    let mut c = Canvas::new();

    // (centre x, top y, top half-width) for the left spires; the central one straddles 256.
    let spires = [(36, 150, 20), (140, 124, 16), (256, 98, 23)];
    for (i, &(cx, top, hw)) in spires.iter().enumerate() {
        for y in top..H {
            let depth = y - top;
            let half = hw + depth / 7 + noise(cx, y / 3, 10 + i as u32, 3);
            let half = if depth < 10 { hw } else { half };
            let dirt = depth < 6;
            c.rect(
                cx - half,
                y,
                cx + half,
                y + 1,
                if dirt { DIRT } else { STONE },
            );
        }
        // Deep roots are bedrock: the spires never topple into the abyss.
        c.rect(cx - hw - 6, 268, cx + hw + 6, H, BEDROCK);
    }
    // Clear the abyss between spires at the very bottom so falls are ring-outs.
    for x in 0..256 {
        let solid_col = spires.iter().any(|&(cx, _, hw)| (x - cx).abs() < hw + 30);
        if !solid_col {
            c.rect(x, 240, x + 1, H, AIR);
        }
    }

    // Bridges (top surface flush with the spire tops at each end).
    c.plank(56, 150, 124, 124, 10, 3, WOOD);
    c.plank(156, 124, 233, 98, 12, 3, WOOD);
    // Under-bridge Gunpowder keg on the inner spire's shoulder.
    c.rect(154, 140, 166, 152, WOOD);
    c.rect(156, 142, 164, 150, GUNPOWDER);
    // Oil lantern hung under the outer bridge on a short chain.
    c.fill_air(79, 146, 81, 158, METAL);
    c.flask(80, 168, OIL);
    // Water trough on the inner spire's outer flank, an iron chain dipping into it.
    c.rect(96, 176, 124, 179, STONE);
    c.rect(96, 168, 99, 176, STONE);
    c.rect(98, 170, 118, 176, WATER);
    // Its iron rod runs up through the outer bridge and pokes 2 px above the deck: a
    // lightning-rod post (painted after the bridge).
    let deck = (100..H).find(|&y| c.get(106, y) == WOOD).unwrap_or(152);
    c.rect(106, deck - 2, 108, 174, METAL);
    // Blastable cover on the outer shoulders: a Stone cairn on the outer spire, a Wood crate
    // on the inner one.
    c.rect(16, 136, 26, 150, STONE);
    c.rect(124, 114, 132, 124, WOOD);
    // The gallows on the central spire: post, beam and brace.
    c.rect(236, 62, 240, 98, WOOD);
    c.rect(236, 62, 256, 65, WOOD);
    c.plank(240, 80, 252, 65, 0, 2, WOOD);

    c.mirror();
    // Undo the mirrored gallows: one post on the left, beam reaching right, a noose-chain.
    c.rect(256, 62, 280, 98, AIR);
    c.rect(256, 62, 276, 65, WOOD);
    // A Crystal flask of Oil hangs from the beam over the spire's centre line (high enough
    // to walk under), so it is equally far from both sides.
    c.rect(255, 65, 257, 68, METAL);
    c.flask(256, 78, OIL);
    level(
        "Gallows Bridges",
        LevelTheme::GallowsBridges,
        WindProfile::Gusty,
        c,
        mirrored_spawns(&[[36, 149], [140, 123]]),
    )
}

fn tables_and_palette() -> (Tables, Vec<[u8; 3]>) {
    let set = content::load(&content::builtin::files()).unwrap();
    let tables = content::compile(&set).unwrap();
    (tables, level_palette(&set))
}

fn maps() -> [(&'static str, LevelData); 2] {
    [
        ("drowned_apothecary", drowned_apothecary()),
        ("gallows_bridges", gallows_bridges()),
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
        assert!((2..=4).contains(&n) && n % 2 == 0, "{id}: {n} spawns");
        // Wizards take spawns in order, so each consecutive pair must be a mirror image with
        // the left spawn first: a duel (spawns 0, 1) starts one wizard per half.
        for (k, pair) in level.meta.spawns.chunks(2).enumerate() {
            let [[lx, ly], [rx, ry]] = [pair[0], pair[1]];
            assert!(
                lx < 256 && rx == 512 - lx && ry == ly,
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
        // A duel puts one wizard on each half, at mirror-image spots.
        let wz = sim.wizards();
        assert_eq!(wz.len(), 2);
        assert!(
            wz[0].pos.x < W / 2 && wz[1].pos.x > W / 2 && wz[0].pos.y == wz[1].pos.y,
            "{id}: duel spawns {:?} vs {:?}",
            wz[0].pos,
            wz[1].pos
        );
        assert_eq!(
            wz[0].pos.x + wz[1].pos.x,
            W,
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
        let mut out = Vec::new();
        let mut snap_9s = Vec::new();
        for t in 0..600 {
            sim.tick(TickInput::default(), &mut out);
            if t == 539 {
                snap_9s = sim.cells().iter().map(|c| c.mat).collect();
            }
        }
        let after = count(&sim);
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
            "{id}: after 600 ticks; changed in the last second: {moved_last_second}; {diff:?}"
        );
        // Structure: static solids never move in Phase 1.
        for m in [BEDROCK, STONE, DIRT, WOOD, METAL, CRYSTAL] {
            assert_eq!(
                before[usize::from(m)],
                after[usize::from(m)],
                "{id}: {} changed",
                names(usize::from(m))
            );
        }
        // Liquids: at most 2 % lost, and settled (little change in the last second).
        for m in [WATER, OIL, ACID] {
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
        // Spawns still valid on the settled grid.
        let settled = LevelData {
            cells: sim.cells().iter().map(|c| c.mat).collect(),
            ..level.clone()
        };
        let report = settled.validate(&tables);
        assert!(report.ok(), "{id} after 10 s: {:?}", report.failures);
    }
}

fn write_preview(id: &str, level: &LevelData, palette: &[[u8; 3]]) {
    let dir = repo_path("target/level-previews");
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
