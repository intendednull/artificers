//! Compare mirrored duel starts. Each sample plays the ten pairs of distinct
//! starter books in both directions. Simulations args: PART PARTS starts [seed].
use super::*;
use content::LevelData;

const SITES: &[(&str, &[[u16; 2]])] = &[
    (
        "skyforge_aqueducts",
        &[
            [96, 145],
            [102, 145],
            [116, 145],
            [122, 145],
            [49, 65],
            [38, 43],
            [84, 43],
        ],
    ),
    (
        "alchemists_cistern",
        &[
            [78, 147],
            [91, 147],
            [112, 141],
            [119, 141],
            [135, 141],
            [144, 141],
            [51, 87],
        ],
    ),
    (
        "acid_catacombs",
        &[
            [76, 143],
            [88, 143],
            [104, 139],
            [110, 139],
            [124, 139],
            [131, 139],
            [165, 144],
            [181, 145],
            [202, 144],
            [50, 83],
        ],
    ),
    (
        "frozen_reliquary",
        &[
            [116, 137],
            [130, 137],
            [135, 137],
            [49, 77],
            [209, 147],
            [214, 147],
        ],
    ),
    (
        "belltower_foundry",
        &[
            [189, 246],
            [196, 246],
            [203, 246],
            [209, 246],
            [220, 246],
            [228, 246],
            [264, 261],
            [285, 261],
        ],
    ),
    (
        "sunken_orchard",
        &[
            [333, 309],
            [344, 309],
            [356, 309],
            [368, 309],
            [376, 309],
            [392, 309],
            [401, 309],
            [386, 450],
            [419, 450],
        ],
    ),
];

fn swap_or_move(level: &LevelData, [x, y]: [u16; 2]) -> LevelData {
    let mut changed = level.clone();
    let starts = &mut changed.meta.spawns;
    if let Some(i) = starts.iter().position(|p| *p == [x, y]) {
        starts.swap(0, i);
        starts.swap(1, i + 1);
    } else {
        starts[0] = [x, y];
        starts[1] = [level.w - x, y];
    }
    changed
}

fn safe(t: &Tables, level: &LevelData) -> bool {
    level.validate(t).ok()
        && level.meta.spawns[..2].iter().all(|&[x, y]| {
            (y - 20..=y + 14).all(|j| {
                (x - 16..=x + 16).all(|i| {
                    !matches!(
                        level.cells[usize::from(j) * usize::from(level.w) + usize::from(i)].0,
                        10 | 11 | 13 | 16 | 17 | 18
                    )
                })
            })
        })
}

// The same criterion as starter_maps: first landing at most 16 pixels
// from the rival in calm wind. Check both sides, including the large maps.
fn reaches(t: &Arc<Tables>, init: &MatchInit, seed: u64) -> bool {
    let mut init = init.clone();
    init.seed = seed;
    init.config.wind = sim::WindPreset::Calm;
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    while !matches!(sim.needs(), Needs::Input(_)) {
        assert!(sim.tick_count() < 300);
        sim.tick(TickInput::default(), &mut vec![]);
    }
    let me = sim.turn().active_artificer.unwrap();
    let foe = sim.artificers().into_iter().find(|a| a.id != me).unwrap();
    let mut p = sim::ShotPreview::default();
    for slot in 0..sim::SLOTS as u8 {
        let Some(preview) = sim.lead_previewer(me, slot, 600) else {
            continue;
        };
        for deg in -30..=210i32 {
            let aim = (deg.rem_euclid(360) * 65536 / 360) as u16;
            for power in (40..=100).step_by(5).rev() {
                preview(aim, power, &mut p);
                if let Some(hit) = p.impact {
                    let near = match hit.hit {
                        sim::PreviewHit::Artificer(id) => id == foe.id,
                        sim::PreviewHit::Terrain(_) => {
                            (hit.at.x - foe.pos.x)
                                .abs()
                                .max((hit.at.y - foe.pos.y).abs())
                                <= 16
                        }
                        _ => false,
                    };
                    if near {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub(super) fn scan(part: usize, parts: usize, from: u64) {
    let (t, books) = harness::play::content().unwrap();
    let levels = content::builtin::levels().unwrap();
    let bot = SeatKind::Bot(BotKind::Tactical);
    let mut index = 0;
    for &(map, spots) in SITES {
        let level = &levels.iter().find(|l| l.0 == map).unwrap().1;
        let spec = MatchSpec::duel(map, from, bot, bot);
        let (_, base, _) = harness::play::start(&spec).unwrap();
        let candidates = level.meta.spawns.iter().step_by(2).chain(spots);
        for &[x, y] in candidates {
            let mut init = base.clone();
            let changed = swap_or_move(level, [x, y]);
            let valid = safe(&t, &changed);
            init.level = changed.to_sim();
            let shot = valid && reaches(&t, &init, 6) && reaches(&t, &init, 7);
            if part == 0 {
                println!("site\t{map}\t{x}\t{y}\t{valid}\t{shot}");
            }
            if !shot && [x, y] != level.meta.spawns[0] {
                continue;
            }
            for error in ["3,3", "0,0"] {
                if error == "0,0" && [x, y] != level.meta.spawns[0] {
                    continue;
                }
                for k in 0..10 {
                    index += 1;
                    if index % parts != part {
                        continue;
                    }
                    let seed = from + k as u64;
                    init.seed = seed;
                    let a = k % 5;
                    let b = (a + 1 + k / 5) % 5;
                    for (l, r) in [(a, b), (b, a)] {
                        init.seats[0].spellbook = books[l].clone();
                        init.seats[1].spellbook = books[r].clone();
                        let (won, turns, ko) = play(&t, &init, shake::Shake::parse(error).unwrap());
                        println!(
                            "game\t{map}\t{x}\t{y}\t{error}\t{seed}\t{l}\t{r}\t{won}\t{turns}\t{ko}"
                        );
                    }
                }
            }
        }
    }
}

// Alongside each cartridge, render all six actual Wardrobe sprites against
// the indexed terrain. Keep the preview distinct from the playable file.
fn export(map: &str, level: &LevelData) {
    let Some(path) = std::env::var_os("JSON") else {
        return;
    };
    let dir = std::path::PathBuf::from(path);
    let mut palette = content::level_palette(&content::load(&content::builtin::files()).unwrap());
    let png = level.to_png(&palette).unwrap();
    assert_eq!(LevelData::from_png(&png).unwrap(), *level);
    let [x, y] = level.meta.spawns[0];
    let name = format!("{map}-{x}-{y}");
    std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
    let mut view = level.clone();
    let sky = palette.len() as u8;
    palette.push([47, 53, 73]);
    palette.extend(content::skin::CURATED_PALETTE);
    for mat in &mut view.cells {
        if *mat == sim::MatId::AIR {
            *mat = sim::MatId(sky);
        }
    }
    for (i, &[sx, sy]) in level.meta.spawns.iter().enumerate() {
        let skin = ui::docs::SkinDoc::preset((i % 4) as u8);
        for (row, dx, dy, width) in [(&skin.layers[1], 2, 8, 12), (&skin.layers[0], 0, 0, 16)] {
            for (k, &ink) in row.iter().enumerate() {
                if ink == 0 {
                    continue;
                }
                let px = usize::from(sx) - 8 + dx + k % width;
                let py = usize::from(sy) - 19 + dy + k / width;
                view.cells[py * usize::from(level.w) + px] = sim::MatId(sky + ink);
            }
        }
    }
    std::fs::write(
        dir.join(format!("{name}-preview.png")),
        view.to_png(&palette).unwrap(),
    )
    .unwrap();
}

fn site_duels(
    t: &Arc<Tables>,
    base: &MatchInit,
    books: &[Spellbook],
    from: u64,
    rounds: usize,
    share: (usize, usize),
    case: (&str, &str),
) {
    let (part, parts) = share;
    let (x, y) = base.level.spawns[0];
    let (map, error) = case;
    for k in (part..rounds * 10).step_by(parts) {
        let seed = from + k as u64;
        let a = k % 5;
        let b = (a + 1 + k / 5 % 2) % 5;
        for (l, r) in [(a, b), (b, a)] {
            let mut init = base.clone();
            init.seed = seed;
            init.seats[0].spellbook = books[l].clone();
            init.seats[1].spellbook = books[r].clone();
            let (won, turns, ko) = play(t, &init, shake::Shake::parse(error).unwrap());
            println!("game\t{map}\t{x}\t{y}\t{error}\t{seed}\t{l}\t{r}\t{won}\t{turns}\t{ko}");
        }
    }
}

pub(super) fn compare(part: usize, parts: usize, from: u64, rounds: usize, sites: &[String]) {
    let (t, books) = harness::play::content().unwrap();
    let levels = content::builtin::levels().unwrap();
    let bot = SeatKind::Bot(BotKind::Tactical);
    for item in sites {
        let mut args = item.split(',');
        let map = args.next().unwrap();
        let level = &levels.iter().find(|l| l.0 == map).unwrap().1;
        let (_, mut init, _) = harness::play::start(&MatchSpec::duel(map, from, bot, bot)).unwrap();
        for value in args {
            let pos = if value == "base" {
                level.meta.spawns[0]
            } else {
                let (x, y) = value.split_once(':').unwrap();
                [x.parse().unwrap(), y.parse().unwrap()]
            };
            let trial = swap_or_move(level, pos);
            init.level = trial.to_sim();
            if part == 0 {
                assert!(safe(&t, &trial));
                assert!(reaches(&t, &init, 6) && reaches(&t, &init, 7));
                export(map, &trial);
                println!("version\t{map}\t{pos:?}\t{:?}", level.blob_hash().unwrap());
            }
            for error in ["3,3", "0,0"] {
                site_duels(&t, &init, &books, from, rounds, (part, parts), (map, error));
            }
        }
    }
}
