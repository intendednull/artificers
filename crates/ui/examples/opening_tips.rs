//! Check the recommendations presented by the lobby. Each pair uses
//! the same sim and idle target. A card showing Step adds 20 movement
//! ticks toward the centre, then six ticks of rest before the cast.
//! Run with `cargo run --locked -p ui --example opening_tips`.
//! `--nearby` checks small manual aiming errors using separate seeds.
//! `--smoke` checks the full roster with one seed per numeric setting.
//! `--verify` requires each advertised shot to hit from either ledge, up to two degrees beside it too.
//! `--search` measures new ones, after a change of starting places, recipes or rules.
//! Landmark and technique tips go to stderr. They have no numeric aim.

use sim::{Act, MatchConfig, Needs, Sim, SimEvent, TeamId, TickInput};
use std::sync::Arc;
use ui::{Catalog, UiAction, docs::LevelDoc, ids, shell::HeadlessShell};

fn read_setting(text: &str) -> Option<(i32, u8)> {
    if let Some(step) = text.strip_prefix("Step in · ") {
        return Some((step.strip_suffix("° full")?.parse().ok()?, 100));
    }
    let (a, p) = text.strip_prefix("Try ")?.split_once("° · ")?;
    Some((a.parse().ok()?, p.strip_suffix('%')?.parse().ok()?))
}

fn opening(
    t: &Arc<sim::Tables>,
    level: &content::LevelData,
    book: &sim::Spellbook,
    seed: u64,
    config: MatchConfig,
) -> Sim {
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: TeamId(i),
        spellbook: book.clone(),
        skin: None,
    });
    let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, t).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut events = Vec::new();
    for _ in 0..180 {
        if matches!(sim.needs(), Needs::Input(_)) {
            return sim;
        }
        events.clear();
        sim.tick(TickInput::default(), &mut events);
    }
    panic!("opening turn unavailable");
}

/// What the third shortcut does, which the Attack card names.
fn cast(sim: &Sim, degrees: i32, power: u8) -> (u32, u32, u32) {
    cast_slot(sim, 2, degrees, power)
}

fn cast_slot(sim: &Sim, spell: u8, degrees: i32, power: u8) -> (u32, u32, u32) {
    let mut sim = sim.clone();
    let me = sim.turn().active_artificer.unwrap();
    let art = sim.artificers();
    let from = art.iter().find(|a| a.id == me).unwrap();
    let foe = art.iter().find(|a| a.id != me).unwrap();
    assert_eq!(from.cooldowns[usize::from(spell)], 0);
    let elevation = degrees * 65536 / 360;
    let aim = if from.pos.x < foe.pos.x {
        elevation
    } else {
        32768 - elevation
    } as u16;
    let (mut them, mut us, mut blasts) = (0, 0, 0);
    let mut events = Vec::new();
    let mut fired = false;
    for tick in 0..180 {
        events.clear();
        sim.tick(
            TickInput {
                aim,
                act: (tick == 0).then_some(Act::Cast { slot: spell, power }),
                ..TickInput::default()
            },
            &mut events,
        );
        for ev in &events {
            match *ev {
                SimEvent::Cast {
                    artificer, slot, ..
                } if artificer == me && slot == spell => fired = true,
                SimEvent::Damage {
                    artificer, amount, ..
                } if artificer == me => us += u32::from(amount),
                SimEvent::Damage { amount, .. } => them += u32::from(amount),
                SimEvent::Explosion { .. } => blasts += 1,
                SimEvent::InputRejected { .. } => panic!("opening rejected"),
                _ => {}
            }
        }
    }
    assert!(fired);
    (them, us, blasts)
}

/// Walks towards the rival, 20 ticks as a card with Step says, and rests for six.
fn step_in(sim: &Sim, ticks: u32) -> Sim {
    let mut ready = sim.clone();
    let me = ready.turn().active_artificer.unwrap();
    let x = |mine: bool| {
        let all = ready.artificers();
        all.iter().find(|a| (a.id == me) == mine).unwrap().pos.x
    };
    let toward = if x(true) < x(false) {
        sim::buttons::RIGHT
    } else {
        sim::buttons::LEFT
    };
    let mut events = Vec::new();
    for tick in 0..ticks + 6 {
        events.clear();
        ready.tick(
            TickInput {
                buttons: if tick < ticks { toward } else { 0 },
                ..TickInput::default()
            },
            &mut events,
        );
    }
    ready
}

/// Seeds on which either ledge opens, then fresh ones for the best candidates.
const ENDS: [u64; 2] = [7, 42];
const FRESH: [u64; 6] = [500, 501, 620, 621, 622, 623];
/// How far beside the tip a shot must still hit, in degrees.
const ROOM: i32 = 2;

/// The angle with the most room around it: it hits from both ledges and never hurts the caster, on the
/// fresh seeds as well. Full power first, which is the easiest to repeat, and standing still first.
fn search() {
    let set = content::load(&content::builtin::files()).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    let books: Vec<_> = (content::starter::books(&t).unwrap().into_iter())
        .map(|(book, _)| book)
        .filter(|b| ["Ignis", "Volta", "Vial", "Geoclast"].contains(&b.name.as_str()))
        .collect();
    assert_eq!(books.len(), 4);
    let levels = content::builtin::levels().unwrap();
    std::thread::scope(|scope| {
        for (id, level) in &levels {
            let (t, books) = (&t, &books);
            scope.spawn(move || {
                let cfg = duel_config(t, level);
                for book in books {
                    println!("{}", best(t, id, level, book, &cfg));
                }
            });
        }
    });
}

fn best(
    t: &Arc<sim::Tables>,
    id: &str,
    level: &content::LevelData,
    book: &sim::Spellbook,
    cfg: &MatchConfig,
) -> String {
    // The spell the card names, standing, after a step, or after a longer walk; then the others.
    let mut ways: Vec<(u32, u8, u8)> = [100, 90, 80, 70].map(|p| (0, 2, p)).to_vec();
    ways.push((20, 2, 100));
    ways.extend([0, 1, 3, 4, 5, 6].map(|slot| (0, slot, 100)));
    ways.extend([40, 60, 80].map(|ticks| (ticks, 2, 100)));
    ways.extend([0, 1, 3, 4, 5, 6].map(|slot| (20, slot, 100)));
    for (walk, slot, power) in ways {
        let at = |seeds: &[u64]| -> Vec<Sim> {
            (seeds.iter())
                .map(|&seed| opening(t, level, book, seed, cfg.clone()))
                .map(|sim| step_in(&sim, walk))
                // Whoever fell into the lava has no shot, and their turn is over.
                .filter(|s| s.turn().active_artificer.is_some())
                .collect()
        };
        let (ends, fresh) = (at(&ENDS), at(&FRESH));
        if ends.len() < ENDS.len() || fresh.len() < FRESH.len() {
            continue;
        }
        let ready = |s: &Sim| {
            let me = s.turn().active_artificer.unwrap();
            let all = s.artificers();
            let me = all.iter().find(|a| a.id == me).unwrap();
            me.cooldowns[usize::from(slot)] == 0 && matches!(s.needs(), Needs::Input(_))
        };
        if !ends.iter().chain(&fresh).all(ready) {
            continue;
        }
        let side = |s: &Sim| s.turn().active_artificer.unwrap();
        assert_ne!(side(&ends[0]), side(&ends[1]), "both ledges open");
        // Damage, the smallest of all these openings; 0 for a miss or a hurt caster.
        let shot = |sims: &[Sim], angle, power| {
            let mut least = u32::MAX;
            for s in sims {
                match cast_slot(s, slot, angle, power) {
                    (them @ 1.., 0, _) => least = least.min(them),
                    _ => return 0,
                }
            }
            least
        };
        let (low, high) = (-10, 75);
        let hits: Vec<u32> = (low..=high).map(|a| shot(&ends, a, power)).collect();
        let good = |a: i32| a >= low && a <= high && hits[(a - low) as usize] > 0;
        let room = |a: i32| (0..12).take_while(|d| good(a - d) && good(a + d)).count() as i32 - 1;
        let mut found: Vec<_> = (low..=high)
            .filter(|&a| room(a) >= ROOM)
            .map(|a| (room(a).min(5), hits[(a - low) as usize], a))
            .collect();
        found.sort_by(|a, b| b.cmp(a));
        for &(room, damage, angle) in found.iter().take(12) {
            if (-ROOM..=ROOM).all(|d| shot(&fresh, angle + d, power) > 0)
                && shot(&fresh, angle, power - 4) > 0
            {
                return format!(
                    "TIP {id} {}: walk {walk}, shortcut {}, {angle} at {power}, room {room}, damage {damage}",
                    book.name,
                    slot + 1
                );
            }
        }
    }
    format!("NONE {id} {}", book.name)
}

/// What Quick Duel sets up for this arena.
fn duel_config(t: &Arc<sim::Tables>, level: &content::LevelData) -> MatchConfig {
    let mut catalog = Catalog::stub();
    catalog.tables = t.clone();
    catalog.arenas = vec![(level.meta.title.clone(), LevelDoc::from_level_data(level))];
    let mut sh = HeadlessShell::with_catalog(Arc::new(catalog));
    sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
    sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
    sh.act(UiAction::Select {
        id: ids::SELECT_LOBBY_MAP.id(),
        option: level.meta.title.clone(),
    });
    let cfg = sh.model.room().unwrap().lobby.config.clone();
    assert_eq!(cfg.gravity, level.meta.gravity().unwrap());
    assert_eq!(cfg.wind, level.meta.wind());
    cfg
}

fn main() {
    if std::env::args().any(|v| v == "--search") {
        return search();
    }
    measure(
        std::env::args().any(|v| v == "--nearby"),
        std::env::args().any(|v| v == "--smoke"),
        std::env::args().any(|v| v == "--verify"),
    );
}

fn measure(nearby: bool, smoke: bool, verify: bool) {
    let mut checked = 0;
    let mut misses = Vec::new();
    let set = content::load(&content::builtin::files()).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    let books: Vec<_> = content::starter::books(&t)
        .unwrap()
        .into_iter()
        .map(|(book, _)| book)
        .collect();
    let levels = content::builtin::levels().unwrap();
    let mut catalog = Catalog::stub();
    catalog.tables = t.clone();
    catalog.presets = books.clone();
    catalog.arenas = levels
        .iter()
        .map(|(_, l)| (l.meta.title.clone(), LevelDoc::from_level_data(l)))
        .collect();
    let mut sh = HeadlessShell::with_catalog(Arc::new(catalog));
    sh.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
    sh.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
    println!("arena,book,seed,guide,angle,power,walk,angle_offset,power_offset,foe,self,blasts");
    for (id, level) in &levels {
        sh.act(UiAction::Select {
            id: ids::SELECT_LOBBY_MAP.id(),
            option: level.meta.title.clone(),
        });
        let cfg = sh.model.room().unwrap().lobby.config.clone();
        assert_eq!(cfg.gravity, level.meta.gravity().unwrap(), "{id}");
        assert_eq!(cfg.wind, level.meta.wind(), "{id}");
        for book in &books {
            sh.act(UiAction::Select {
                id: ids::SELECT_LOBBY_SPELLBOOK.at(0).unwrap(),
                option: format!("{} · ready-made", book.name),
            });
            let hint = sh.model.lobby_openers().unwrap()[0];
            assert_eq!(sh.model.lobby_book(), Some(book));
            let Some(new) = read_setting(hint.tip) else {
                assert!(!hint.tip.contains('°'), "malformed guide {}", hint.tip);
                eprintln!("{id},{}: {}", book.name, hint.tip);
                continue;
            };
            assert_eq!(hint.slot, 2);
            let step = hint.tip.starts_with("Step in · ");
            let old = if book.name == "Volta" {
                (25, 55)
            } else {
                (45, 100)
            };
            let seeds = if verify {
                vec![7, 42]
            } else if smoke {
                vec![620]
            } else if nearby {
                vec![500, 501]
            } else {
                (620..640).collect()
            };
            for seed in seeds {
                let sim = opening(&t, level, book, seed, cfg.clone());
                for (kind, (angle, power)) in [("book", old), ("arena", new)] {
                    if verify && kind == "book" {
                        continue;
                    }
                    let walk = kind == "arena" && step;
                    let mut ready = sim.clone();
                    if walk {
                        let me = ready.turn().active_artificer.unwrap();
                        let players = ready.artificers();
                        let toward = if players.iter().find(|a| a.id == me).unwrap().pos.x
                            < players.iter().find(|a| a.id != me).unwrap().pos.x
                        {
                            sim::buttons::RIGHT
                        } else {
                            sim::buttons::LEFT
                        };
                        let mut events = Vec::new();
                        for tick in 0..26 {
                            events.clear();
                            ready.tick(
                                TickInput {
                                    buttons: if tick < 20 { toward } else { 0 },
                                    ..TickInput::default()
                                },
                                &mut events,
                            );
                        }
                    }
                    let errors: &[(i32, i16)] = if nearby {
                        &[(0, 0), (-1, 0), (1, 0), (0, -2), (0, 2)]
                    } else {
                        &[(0, 0)]
                    };
                    for &(da, dp) in errors {
                        let p = (i16::from(power) + dp).clamp(5, 100) as u8;
                        if dp != 0 && p == power {
                            continue;
                        }
                        let (them, us, blasts) = cast(&ready, angle + da, p);
                        if verify && da == 0 && dp == 0 {
                            checked += 1;
                            if them == 0 || us > 0 {
                                misses.push((id, &book.name, seed, them, us));
                            }
                        }
                        println!(
                            "{id},{},{seed},{kind},{angle},{power},{walk},{da},{dp},{them},{us},{blasts}",
                            book.name
                        );
                    }
                }
            }
        }
    }
    if verify {
        assert_eq!(checked, 11 * 4 * 2, "numeric hints must stay covered");
        assert!(misses.is_empty(), "missed or hurt the caster: {misses:?}");
    }
}

#[test]
fn numeric_tips_reach_a_stationary_target_from_both_ends() {
    measure(false, false, true);
}

/// `cargo nextest run -p ui --example opening_tips --run-ignored only --no-capture` prints new tips.
#[test]
#[ignore = "a measurement: about two minutes on four cores"]
fn search_for_new_tips() {
    search();
}

/// Every spell at every power for the pairs without a tip: what comes closest, and what it leaves out.
#[test]
#[ignore = "a measurement"]
fn look_closer() {
    let set = content::load(&content::builtin::files()).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    let books: Vec<_> = (content::starter::books(&t).unwrap().into_iter())
        .map(|(book, _)| book)
        .collect();
    let levels = content::builtin::levels().unwrap();
    let jobs: Vec<_> = [
        (
            "drowned_apothecary",
            ["Ignis", "Volta", "Vial", "Geoclast"].as_slice(),
        ),
        ("crystal_conduit", &["Ignis", "Volta", "Vial", "Geoclast"]),
        ("volcanic_forge", &["Ignis", "Volta", "Vial", "Geoclast"]),
        ("gallows_bridges", &["Geoclast"]),
        ("powder_mill", &["Geoclast"]),
    ]
    .iter()
    .flat_map(|(id, names)| names.iter().map(move |n| (*id, *n)))
    .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(id, name)) = jobs.get(n) else {
                        return;
                    };
                    let level = &levels.iter().find(|(l, _)| *l == id).unwrap().1;
                    let book = books.iter().find(|b| b.name.as_str() == name).unwrap();
                    let cfg = duel_config(&t, level);
                    let ends = ENDS.map(|seed| opening(&t, level, book, seed, cfg.clone()));
                    let mut found = Vec::new();
                    for slot in 0..7u8 {
                        let me = ends[0].turn().active_artificer.unwrap();
                        let all = ends[0].artificers();
                        if all.iter().find(|a| a.id == me).unwrap().cooldowns[usize::from(slot)] > 0 {
                            continue;
                        }
                        for power in [100u8, 92, 84, 76, 68, 60, 50] {
                            // (damage, own damage) of the worse ledge at each angle
                            let line: Vec<(u32, u32)> = (-20..=88)
                                .map(|a| {
                                    let (x, xs, _) = cast_slot(&ends[0], slot, a, power);
                                    if x == 0 {
                                        return (0, xs);
                                    }
                                    let (y, ys, _) = cast_slot(&ends[1], slot, a, power);
                                    (x.min(y), xs.max(ys))
                                })
                                .collect();
                            for (own, limit) in [("safe", 0), ("own<=10", 10)] {
                                let mut from = None;
                                for (i, &(them, us)) in line.iter().chain([&(0, 0)]).enumerate() {
                                    if them > 0 && us <= limit {
                                        from.get_or_insert(i);
                                    } else if let Some(f) = from.take() {
                                        let mid = usize::midpoint(f, i - 1);
                                        found.push((i - f, power, line[mid].0, slot + 1, mid as i32 - 20, own));
                                    }
                                }
                            }
                        }
                    }
                    found.sort_unstable();
                    found.reverse();
                    let best: Vec<_> = found.iter().take(8).collect();
                    println!("NEAR {id} {name} (degrees wide, power, damage, shortcut, middle, own): {best:?}");
                }
            });
        }
    });
}
