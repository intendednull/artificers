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
