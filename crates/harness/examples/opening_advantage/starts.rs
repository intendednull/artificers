//! Compare mirrored duel starts. Each sample plays the ten pairs of distinct
//! starter books in both directions. See docs/playtest/duel-starts.md for
//! `starts`, `compare`, `hold`, and `rosters` and their argument lists.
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
    assert!(x < level.w / 2, "supply the left place of the pair");
    let mut changed = level.clone();
    let starts = &mut changed.meta.spawns;
    if let Some(pair) = starts.chunks_exact(2).position(|p| p[0] == [x, y]) {
        let i = pair * 2;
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
            (y.saturating_sub(20)..=(y + 14).min(level.h - 1)).all(|j| {
                (x.saturating_sub(16)..=(x + 16).min(level.w - 1)).all(|i| {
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
        let candidates = level
            .meta
            .spawns
            .iter()
            .step_by(2)
            .chain(spots.iter().filter(|s| !level.meta.spawns.contains(s)));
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

pub(super) fn compare(
    part: usize,
    parts: usize,
    from: u64,
    rounds: usize,
    sites: &[String],
    human_only: bool,
) {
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
                if human_only && error == "0,0" {
                    continue;
                }
                site_duels(&t, &init, &books, from, rounds, (part, parts), (map, error));
            }
        }
    }
}

// Use the actual team allocation and respawn rules. Count a win for the
// left side, independently of who takes the first turn. Each pairing
// repeats with the two teams' books exchanged.
pub(super) fn rosters(part: usize, parts: usize, from: u64) {
    let (t, books) = harness::play::content().unwrap();
    let bot = SeatKind::Bot(BotKind::Tactical);
    let mut k = 0;
    for &(map, _) in SITES {
        for (mode, n) in [(sim::MatchMode::Live, 2), (sim::MatchMode::Squad, 6)] {
            let live = mode == sim::MatchMode::Live;
            let mut spec = MatchSpec::duel(map, from, bot, bot);
            spec.seats = vec![bot; n];
            spec.config.mode = mode;
            spec.teams = Some(2);
            let (_, mut init, _) = harness::play::start(&spec).unwrap();
            for i in 0..10 {
                k += 1;
                if k % parts != part {
                    continue;
                }
                let seed = from + i as u64;
                init.seed = seed;
                for swap in 0..2 {
                    for (j, s) in init.seats.iter_mut().enumerate() {
                        let side = (j + swap) % 2;
                        let b = (i + j / 2 + side * (1 + i / 5)) % 5;
                        s.spellbook = books[b].clone();
                    }
                    let left = if live {
                        let info = MatchInfo::from_init(&init);
                        let mut sim = Sim::new(t.clone(), &init).unwrap();
                        let mut bots = [SeatId(0), SeatId(1)]
                            .map(|seat| agent::LiveBot::new(BotKind::Tactical, seat));
                        let mut events = vec![];
                        loop {
                            if let Needs::Finished(outcome) = sim.needs() {
                                break match outcome {
                                    Outcome::Draw => "draw",
                                    Outcome::Win(sim::TeamId(0)) => "left",
                                    Outcome::Win(_) => "right",
                                };
                            }
                            assert!(sim.tick_count() < spec.max_ticks);
                            events.clear();
                            let inputs = bots.each_mut().map(|b| b.input(&sim, &info));
                            sim.tick_multi(&inputs, &mut events);
                            sim.check_actors().unwrap();
                        }
                    } else {
                        let (result, _, _) = play(&t, &init, shake::Shake::parse("3,3").unwrap());
                        let first_left = sim::first_seat(seed, 6).0.is_multiple_of(2);
                        if result == "draw" {
                            "draw"
                        } else if (result == "first") == first_left {
                            "left"
                        } else {
                            "right"
                        }
                    };
                    println!("side\t{map}\t{mode:?}\t{seed}\t{swap}\t{left}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duel_lanes_and_safe_mirrored_teams() {
        let (t, _) = harness::play::content().unwrap();
        let levels = content::builtin::levels().unwrap();
        let bot = SeatKind::Bot(BotKind::Tactical);
        for &(map, _) in SITES {
            let level = &levels.iter().find(|l| l.0 == map).unwrap().1;
            assert!(safe(&t, level), "{map}");
            let mut spec = MatchSpec::duel(map, 6, bot, bot);
            let (_, init, _) = harness::play::start(&spec).unwrap();
            for seed in [6, 7] {
                assert!(reaches(&t, &init, seed), "{map} seed {seed}");
            }
            spec.seats = vec![bot; 6];
            spec.teams = Some(2);
            for mode in [sim::MatchMode::Squad, sim::MatchMode::Live] {
                spec.config.mode = mode;
                let (_, _, mut sim) = harness::play::start(&spec).unwrap();
                let mut events = vec![];
                for _ in 0..60 {
                    events.clear();
                    if mode == sim::MatchMode::Live {
                        sim.tick_multi(&[TickInput::default(); 6], &mut events);
                    } else {
                        sim.tick(TickInput::default(), &mut events);
                    }
                    assert!(
                        !events.iter().any(|e| matches!(
                            e,
                            SimEvent::Damage { .. } | SimEvent::RingOut { .. }
                        )),
                        "{map} {mode:?}"
                    );
                }
                let actors = sim.artificers();
                assert_eq!(actors.len(), 6);
                for pair in actors.chunks_exact(2) {
                    assert!(pair.iter().all(|a| a.grounded && a.hp == a.max_hp), "{map}");
                    assert_ne!(pair[0].team, pair[1].team);
                    assert!(
                        (pair[0].pos.x + pair[1].pos.x - i32::from(level.w)).abs() <= 1,
                        "{map}"
                    );
                    assert_eq!(pair[0].pos.y, pair[1].pos.y, "{map}");
                }
            }
        }
    }
}
