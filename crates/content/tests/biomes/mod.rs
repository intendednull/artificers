//! Original cartridge geometry by GPT-6 (MIT OR Apache-2.0).
use super::*;

impl Canvas {
    fn oval(&mut self, x: i32, y: i32, a: i32, b: i32, m: u8) {
        for j in -b..=b {
            let r = (a * a * (b * b - j * j)).isqrt() / b;
            self.rect(x - r, y + j, x + r + 1, y + j + 1, m);
        }
    }

    fn finish(
        mut self,
        title: &str,
        theme: LevelTheme,
        gravity: u16,
        left: [[u16; 2]; 3],
    ) -> LevelData {
        self.mirror();
        let spawns = left
            .into_iter()
            .flat_map(|[x, y]| [[x, y], [self.w as u16 - x, y]])
            .collect();
        terrain_level(title, theme, gravity, WindProfile::Calm, self, spawns)
    }

    fn spring(&mut self, x: i32, y: i32, r: i32) {
        self.rect(x - 4, y, x + 5, y + 15, WOOD);
        self.oval(x, y, r, 6, BOUNCY_SHROOM);
        for dx in [-7, 0, 7] {
            self.rect(x + dx - 1, y - 3, x + dx + 2, y, DIRT);
        }
    }
}

// A continuous running route across the hanging valley. Below it a second
// path skirts a spring-fed cave. Cut the thin soil to drain the tarn.
pub(super) fn mossfall_vale() -> LevelData {
    let mut c = Canvas::new();
    for x in 0..256 {
        let y = match x {
            0..=63 => 95,
            64..=109 => 95 + (x - 64),
            110..=173 => 141,
            174..=218 => 141 + (x - 174) * 3 / 4,
            _ => 174,
        };
        let base = if x < 95 {
            205 - x / 4
        } else {
            y + 17 + (210 - x).max(0) / 4
        };
        let rock = base + noise(x / 5, 0, 48, 7);
        c.rect(x, y, x + 1, rock, DIRT);
        c.rect(x, y + 9 + noise(x / 8, 0, 17, 6), x + 1, rock - 4, STONE);
        if x < 187 {
            let floor = 232 + (x - 144).max(0) / 2;
            c.rect(x, floor, x + 1, 288, DIRT);
            c.rect(x, floor + 9, x + 1, 288, STONE);
        }
    }
    c.oval(256, 172, 35, 11, WATER);
    c.rect(218, 156, 256, 174, AIR);
    c.oval(0, 210, 24, 35, STONE);
    c.oval(0, 210, 15, 20, CRYSTAL);
    c.spring(177, 251, 14);
    c.spring(95, 129, 13);
    for (x, y, r) in [(16, 24, 37), (86, 45, 26), (198, 82, 28)] {
        c.oval(x, y, r, 9, DIRT);
        for i in -r + 4..r - 3 {
            c.rect(
                x + i,
                y + 4,
                x + i + 1,
                y + 9 + (r - i.abs()) / 2 + noise(i / 4, y, 8, 5),
                DIRT,
            );
        }
        c.oval(x, y + 10, r / 2, 6, WOOD);
    }
    c.finish(
        "Mossfall Vale",
        LevelTheme::GallowsBridges,
        100,
        [[141, 140], [37, 94], [102, 231]],
    )
}

// Ribbed sample columns, a suspended round reactor and a low escape
// duct. Glass bottoms and metal caps invite different kinds of attacks.
pub(super) fn helix_laboratory() -> LevelData {
    let mut c = Canvas::new();
    c.rect(0, 0, 17, 288, METAL);
    for (x, top, bottom, r, fluid) in [
        (45, 16, 99, 20, ACID),
        (120, 134, 210, 27, WATER),
        (256, 151, 226, 44, ARCANE_FLUX),
    ] {
        let mid = (top + bottom) / 2;
        c.oval(x, mid, r, (bottom - top) / 2, CRYSTAL);
        c.oval(x, mid, r - 5, (bottom - top) / 2 - 10, fluid);
        for y in [top, bottom] {
            c.rect(x - r + 2, y - 6, x + r - 1, y + 6, METAL);
            c.rect(x - r, y - 2, x + r + 1, y + 2, STONE);
        }
        c.rect(x - 4, if x == 45 { 0 } else { top - 10 }, x + 5, top, METAL);
    }
    // Twin helical bus bars link the upper samples to the ceiling.
    for j in 0..5 {
        let y = 10 + j * 16;
        c.plank(74, y, 103, y + 14, 0, 3, METAL);
        c.plank(74, y + 14, 103, y, 0, 3, CRYSTAL);
    }
    c.rect(73, 0, 76, 91, METAL);
    c.rect(102, 0, 105, 91, METAL);
    c.rect(0, 112, 171, 132, STONE);
    c.rect(0, 117, 171, 123, METAL);
    c.plank(171, 112, 206, 146, 0, 6, METAL);
    c.rect(18, 171, 83, 186, STONE);
    c.rect(18, 177, 76, 182, METAL);
    c.rect(0, 238, 201, 278, STONE);
    c.rect(0, 244, 201, 250, METAL);
    c.rect(18, 255, 178, 276, METAL);
    c.rect(23, 259, 173, 272, OIL);
    for x in (30..170).step_by(30) {
        c.rect(x, 256, x + 5, 275, STONE);
    }
    c.rect(172, 188, 224, 196, METAL);
    c.rect(177, 196, 187, 236, METAL);
    c.rect(66, 43, 88, 49, METAL);
    c.finish(
        "Helix Laboratory",
        LevelTheme::CopperFoundry,
        100,
        [[129, 111], [49, 170], [75, 237]],
    )
}

// A high freight line, switchback maintenance stairs and a derailed
// train. The central expansion joint opens straight onto the tide.
pub(super) fn cinder_rail() -> LevelData {
    let mut c = Canvas::sized(768, 432);
    c.rect(0, 158, 327, 181, STONE);
    c.rect(0, 163, 330, 169, METAL);
    for x in [0, 94, 188, 282] {
        c.plank(x, 178, x + 47, 213, 0, 7, METAL);
        c.plank(x + 47, 213, x + 94, 178, 0, 7, METAL);
    }
    for x in [0, 175] {
        c.rect(x, 179, x + 41, 432, STONE);
        c.rect(x + 9, 180, x + 31, 432, METAL);
        for y in (220..423).step_by(45) {
            c.rect(x - 5, y, x + 46, y + 7, METAL);
        }
    }
    for (x, y) in [(15, 158), (120, 158), (232, 360)] {
        for wheel in [x + 16, x + 73] {
            c.oval(wheel, y - 11, 11, 11, METAL);
            c.oval(wheel, y - 11, 5, 5, STONE);
        }
        c.rect(x, y - 27, x + 92, y - 17, METAL);
        c.rect(x + 5, y - 70, x + 87, y - 27, WOOD);
        c.rect(
            x + 9,
            y - 65,
            x + 83,
            y - 32,
            if x == 120 { GUNPOWDER } else { OIL },
        );
        c.rect(x + 1, y - 74, x + 91, y - 69, METAL);
        for i in [8, 42, 79] {
            c.rect(x + i, y - 70, x + i + 3, y - 27, METAL);
        }
    }
    // Open the piers for passage underneath; staggered gantries let
    // grounded players climb out from the sidings.
    c.rect(0, 230, 223, 259, AIR);
    c.rect(0, 321, 223, 360, AIR);
    c.rect(0, 360, 362, 417, STONE);
    c.rect(55, 379, 330, 416, METAL);
    c.rect(64, 389, 322, 408, LAVA);
    c.rect(224, 273, 339, 286, METAL);
    c.rect(40, 259, 129, 272, METAL);
    for i in 0..10 {
        c.rect(126 + i * 5, 268 + i * 10, 133 + i * 5, 279 + i * 10, WOOD);
        c.rect(331 + i * 5, 275 + i * 9, 339 + i * 5, 286 + i * 9, METAL);
    }
    c.finish(
        "Cinder Rail",
        LevelTheme::CopperFoundry,
        100,
        [[268, 157], [82, 258], [274, 272]],
    )
}

// Two ancient fruit trees, linked by a low rope bridge over a flooded
// root vault. Low gravity opens jumps between the staggered boughs.
pub(super) fn sunken_orchard() -> LevelData {
    let mut c = Canvas::sized(1024, 576);
    for (x, y, r) in [(142, 123, 113i32), (305, 246, 85), (36, 219, 76)] {
        for i in -r..=r {
            let depth = (r * r - i * i).isqrt();
            let top = y - depth / 3 - noise(i / 11, y, 31, 7);
            c.rect(x + i, top, x + i + 1, y + depth / 4, DIRT);
        }
        for j in [-1, 1] {
            c.plank(x, y + 74, x + j * (r - 8), y, 8, 15, WOOD);
            c.oval(x + j * r / 2, y - 26, r / 3, 28, DIRT);
        }
        c.oval(x, y - 32, r / 2, 39, DIRT);
        // Lift the outside fruit clear of both boughs. Keep the old crown,
        // roots and spawn platforms, with a narrower visible stem.
        let (cx, cy, half) = if x == 36 {
            (38, 255, 2)
        } else {
            (x, y + 48, 4)
        };
        c.rect(cx - half, y + 5, cx + half + 1, cy, WOOD);
        c.oval(cx, cy, 16, 16, CRYSTAL);
        c.oval(cx, cy, 12, 12, if x == 142 { OIL } else { WATER });
    }
    for y in 161i32..495 {
        let x = 146 + ((y - 161) % 124 - 62).abs() / 3;
        let r = 21 + (y - 350).max(0) / 3;
        c.rect(x - r, y, x + r, y + 1, WOOD);
        c.rect(x - 8, y, x, y + 1, DIRT);
    }
    c.plank(166, 389, 345, 276, 12, 24, WOOD);
    c.plank(144, 362, 11, 263, 18, 20, WOOD);
    // Hollows through the old trunks; both bark terraces have exits.
    c.rect(105, 445, 229, 478, AIR);
    c.rect(96, 337, 200, 367, AIR);
    c.rect(103, 367, 199, 375, WOOD);
    c.rect(0, 478, 379, 576, DIRT);
    c.rect(0, 509, 343, 576, STONE);
    c.rect(0, 447, 76, 479, DIRT);
    c.rect(310, 437, 363, 485, DIRT);
    c.rect(346, 490, 512, 550, WATER);
    c.rect(346, 550, 512, 558, CRYSTAL);
    c.rect(346, 558, 512, 576, AIR);
    c.rect(344, 486, 512, 490, AIR);
    c.rect(344, 490, 346, 576, STONE);
    c.plank(359, 451, 512, 451, 18, 6, WOOD);
    c.rect(310, 310, 453, 333, DIRT);
    c.oval(372, 333, 73, 22, WOOD);
    c.rect(19, 371, 117, 389, DIRT);
    c.plank(55, 387, 153, 419, 4, 12, WOOD);
    c.spring(283, 468, 18);
    c.spring(94, 361, 16);
    c.spring(427, 300, 16);
    c.rect(179, 188, 254, 202, WOOD);
    c.rect(215, 398, 275, 411, WOOD);
    // Branch tips and small blossoms break up the broad crowns.
    for (x, y) in [
        (73, 96),
        (155, 65),
        (221, 104),
        (27, 168),
        (303, 193),
        (356, 214),
    ] {
        c.oval(x, y, 10, 7, BOUNCY_SHROOM);
        c.oval(x, y, 4, 4, CRYSTAL);
    }
    c.finish(
        "Sunken Orchard",
        LevelTheme::GallowsBridges,
        65,
        [[384, 309], [54, 370], [237, 477]],
    )
}

#[test]
fn every_roster_starts_safe_and_each_site_has_a_walk_out() {
    let tables = Arc::new(tables_and_palette().0);
    for (id, mut level) in maps().into_iter().skip(10) {
        for n in 2..=6 {
            let seats: Vec<_> = (0..n)
                .map(|i| LocalSeat {
                    team: TeamId(i),
                    spellbook: tables.default_spellbook.clone(),
                    skin: None,
                })
                .collect();
            let mut cfg = MatchConfig::duel();
            if n > 2 {
                cfg.mode = sim::MatchMode::FreeForAll;
            }
            let (start, blobs) = local_start(42, cfg, &level, &seats).unwrap();
            let init = resolve(&start, &blobs, &tables).unwrap();
            let mut world = Sim::new(tables.clone(), &init).unwrap();
            let mut events = Vec::new();
            for _ in 0..180 {
                if matches!(world.needs(), Needs::Input(_)) {
                    break;
                }
                world.tick(TickInput::default(), &mut events);
            }
            assert!(matches!(world.needs(), Needs::Input(_)), "{id} {n}");
            assert_eq!(world.artificers().len(), usize::from(n));
            for actor in world.artificers() {
                assert!(actor.grounded && actor.hp == actor.max_hp, "{id} {n}");
            }
        }
        // Rotate the actual pedestals through the active seat; no teleport
        // or synthetic physics. Leave room for a run-up in both directions.
        for _ in 0..6 {
            for (direction, buttons) in [(-1, sim::buttons::LEFT), (1, sim::buttons::RIGHT)] {
                let (mut world, me, _) = turn_one(&tables, &level);
                let actor =
                    |world: &Sim| world.artificers().into_iter().find(|a| a.id == me).unwrap();
                let x = actor(&world).pos.x;
                let mut events = Vec::new();
                for _ in 0..24 {
                    world.tick(
                        TickInput {
                            buttons,
                            ..TickInput::default()
                        },
                        &mut events,
                    );
                    if (actor(&world).pos.x - x) * direction >= 12 {
                        break;
                    }
                }
                let a = actor(&world);
                assert!(
                    (a.pos.x - x) * direction >= 12 && a.hp == a.max_hp,
                    "{id} {x} dir {direction}: {:?}",
                    a.pos
                );
            }
            level.meta.spawns.rotate_left(1);
        }
    }
}

/// Use the workshop presets and the map's own gravity. These interactions
/// should be available on turn one from both sides, without a modified map.
#[test]
fn a_starter_can_trigger_each_landmark_from_either_side() {
    use sim::{Act, SimEvent};

    let t = Arc::new(tables_and_palette().0);
    let books = content::starter::books(&t).unwrap();
    let levels = content::builtin::levels().unwrap();
    for (map, preset, degrees) in [
        ("mossfall_vale", "Geoclast", -7i32),
        ("helix_laboratory", "Ignis", 165),
        ("cinder_rail", "Ignis", 157),
        ("sunken_orchard", "Ignis", 25),
    ] {
        let (_, level) = levels.iter().find(|(name, _)| *name == map).unwrap();
        let (book, names) = books.iter().find(|(b, _)| b.name == preset).unwrap();
        let seats = [0, 1].map(|i| LocalSeat {
            team: TeamId(i),
            spellbook: book.clone(),
            skin: None,
        });
        let mut sides = [false; 2];
        for seed in [7, 42] {
            let mut cfg = MatchConfig::duel();
            cfg.gravity = level.meta.gravity().unwrap();
            cfg.wind = level.meta.wind();
            let (start, blobs) = local_start(seed, cfg, level, &seats).unwrap();
            let init = resolve(&start, &blobs, &t).unwrap();
            let mut world = Sim::new(t.clone(), &init).unwrap();
            let mut events = Vec::new();
            for _ in 0..180 {
                if matches!(world.needs(), Needs::Input(_)) {
                    break;
                }
                world.tick(TickInput::default(), &mut events);
            }
            let actor = world.turn().active_artificer.unwrap();
            let art = &world.artificers()[usize::from(actor.0)];
            let w = usize::from(world.size().0);
            let right = art.pos.x > w as i32 / 2;
            sides[usize::from(right)] = true;
            let angle = if right { 180 - degrees } else { degrees };
            let aim = (angle.rem_euclid(360) * 65_536 / 360) as u16;
            let cells = |s: &Sim, mat: u8, below: usize| {
                s.cells()[below * w..]
                    .iter()
                    .filter(|cell| cell.mat == MatId(mat))
                    .count()
            };
            let wood = cells(&world, WOOD, 0);
            let powder = cells(&world, GUNPOWDER, 0);
            let mut blasts = 0;
            for tick in 0..120 {
                events.clear();
                world.tick(
                    TickInput {
                        aim,
                        act: (tick == 0).then_some(Act::Cast {
                            slot: 2,
                            power: 100,
                        }),
                        ..TickInput::default()
                    },
                    &mut events,
                );
                blasts += events
                    .iter()
                    .filter(|e| matches!(e, SimEvent::Explosion { .. }))
                    .count();
            }
            let works = match map {
                "mossfall_vale" => cells(&world, WATER, 191) >= 100,
                "helix_laboratory" => cells(&world, ACID, 94) >= 100,
                "cinder_rail" => blasts > 20 && cells(&world, GUNPOWDER, 0) + 500 < powder,
                "sunken_orchard" => {
                    cells(&world, WOOD, 0) + 100 < wood && cells(&world, EMBER, 0) > 0
                }
                _ => unreachable!(),
            };
            assert!(works, "{} on {map}, seed {seed} at {angle}°", names[2]);
            world.check_cells().unwrap();
            world.check_actors().unwrap();
        }
        assert_eq!(sides, [true, true], "test both sides of {map}");
    }
}
