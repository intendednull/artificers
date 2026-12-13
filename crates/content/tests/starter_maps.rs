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
const CRYSTAL: u8 = 7;
const GUNPOWDER: u8 = 10;
const BRIMSTONE: u8 = 13;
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

    /// 6×6 Gunpowder keg: 1 px Wood casing around a 4×4 Gunpowder core, bottom row at `y`,
    /// spanning `[x - 3, x + 3)`.
    fn keg(&mut self, x: i32, y: i32) {
        self.rect(x - 3, y - 5, x + 3, y + 1, WOOD);
        self.rect(x - 2, y - 4, x + 2, y, GUNPOWDER);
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

    // Lower shelf on stone brackets, hung from the ceiling by one outer Wood rope (P3b, N7:
    // moved 16 px toward the centre; C4: Gunpowder Keg on the inner edge over the Oil basin).
    c.rect(92, 128, 186, 132, WOOD);
    c.rect(92, 132, 98, 136, STONE);
    c.rect(178, 132, 186, 136, STONE);
    c.fill_air(94, 12, 96, 128, WOOD);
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
    // Neon's spec put this flask at x 92, over the lower shelf's rope (x 94..96); 84 keeps the
    // rope whole.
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
        mirrored_spawns(&[[126, 127], [40, 169]]),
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
        // Artificers take spawns in order, so each consecutive pair must be a mirror image with
        // the left spawn first: a duel (spawns 0, 1) starts one artificer per half.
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
        // A duel puts one artificer on each half, at mirror-image spots.
        let wz = sim.artificers();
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
        for wand in 0..4u8 {
            for deg in (-30..=150i32).step_by(2) {
                let aim = (deg.rem_euclid(360) * 65_536 / 360) as u16;
                for power in [40u8, 55, 70, 85, 100] {
                    if sim.preview_shot(me, wand, aim, power, 600, &mut p).is_err() {
                        continue;
                    }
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

/// Neon's N7 ruling (P3b): from an Apothecary duel spawn, a full-power Brimstone Mortar
/// (spell 5, slot 4) at about 45° clears the central vault and lands on the opponent (within 16 px).
#[test]
fn apothecary_mortar_reaches_the_opponent_on_turn_one() {
    let (tables, _) = tables_and_palette();
    let tables = Arc::new(tables);
    let (sim, me, foe) = turn_one(&tables, &drowned_apothecary());
    let mine = sim.artificers().into_iter().find(|w| w.id == me).unwrap();
    let right = foe.pos.x > mine.pos.x;
    let mut p = ShotPreview::default();
    let mut best: Option<(i32, i32)> = None;
    for up in 40..=50i32 {
        let deg = if right { up } else { 180 - up };
        let aim = (deg * 65_536 / 360) as u16;
        sim.preview_shot(me, 4, aim, 100, 900, &mut p).unwrap();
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
