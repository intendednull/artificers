//! Check the recommendations presented by the lobby. Each pair uses
//! the same sim and idle target. A card showing Step adds 20 movement
//! ticks toward the centre, then six ticks of rest before the cast.
//! Run with `cargo run --locked -p ui --example opening_tips`.
//! `--nearby` checks small manual aiming errors using separate seeds.
//! `--smoke` checks the full roster with one seed per numeric setting.
//! `--verify` requires each advertised shot to hit from either ledge.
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

fn cast(sim: &Sim, degrees: i32, power: u8) -> (u32, u32, u32) {
    let mut sim = sim.clone();
    let me = sim.turn().active_artificer.unwrap();
    let art = sim.artificers();
    let from = art.iter().find(|a| a.id == me).unwrap();
    let foe = art.iter().find(|a| a.id != me).unwrap();
    assert_eq!(from.cooldowns[2], 0);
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
                act: (tick == 0).then_some(Act::Cast { slot: 2, power }),
                ..TickInput::default()
            },
            &mut events,
        );
        for ev in &events {
            match *ev {
                SimEvent::Cast {
                    artificer, slot: 2, ..
                } if artificer == me => fired = true,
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

fn main() {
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
