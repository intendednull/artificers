//! A real Live Trial at a decision tick. Preceding casts exhaust all six
//! projectile slots. The actors and the ground are still in their places.
use agent::{BotKind, LiveBot, MatchInfo};
use sim::{Act, Level, MatId, MatchInit, MatchMode, SeatId, Sim, TickInput, WindPreset};
use std::sync::Arc;

#[derive(Default)]
struct Setup {
    rock: bool,
    gap: Option<u16>,
    no_floor: bool,
    quiet: bool,
    ally: bool,
    cliff: bool,
    no_shots: bool,
    ink: Option<u16>,
    reach: Option<u16>,
}

fn at(brush: &str, tick: u32, opt: Setup) -> (Sim, MatchInfo) {
    let mut t = content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap();
    let m = t.modules.iter_mut().find(|m| m.id == "brush").unwrap();
    if let Some(n) = opt.ink {
        m.stats.cells = n;
    }
    if let Some(n) = opt.reach {
        m.stats.range = n;
    }
    let mut init = MatchInit::duel(120, &t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    init.config.hp = 5000;
    init.level = Level::flat(512, 256);
    init.level.spawns = vec![(100, 199), (100 + opt.gap.unwrap_or(160), 199)];
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    init.level.cells[512 * 200..].fill(stone);
    if opt.rock {
        for y in 160..200 {
            init.level.cells[y * 512 + 180] = stone;
        }
    }
    if opt.cliff {
        for row in init.level.cells.chunks_mut(512) {
            row[..96].fill(MatId::AIR);
        }
    }
    if opt.no_floor {
        for row in init.level.cells.chunks_mut(512) {
            row[116..129].fill(MatId::AIR);
        }
    }
    if opt.ally {
        init.seats.push(init.seats[0].clone());
        init.level.spawns.push((122, 199));
    }
    let book = &mut init.seats[0].spellbook;
    for s in 0..7 {
        let recipe = if s == 0 {
            brush
        } else {
            "ball range_up range_up range_up range_up range_up"
        };
        *book.slot_mut(s).unwrap().0 =
            content::starter::recipe(&t, usize::from(s), recipe).unwrap();
    }
    init.seats[1].spellbook = init.seats[0].spellbook.clone();
    let info = MatchInfo::from_init(&init);
    let mut sim = Sim::new(Arc::new(t), &init).unwrap();
    let mut ev = vec![];
    for frame in 0..tick {
        let mut inputs = [TickInput::default(); 3];
        if !opt.no_shots && frame % 42 == 0 && frame <= 210 {
            inputs[0].aim = 16384;
            inputs[0].act = Some(Act::Cast {
                slot: (1 + frame / 42) as u8,
                power: 100,
            });
        }
        if !opt.quiet && frame == 210 {
            inputs[1].aim = 16384;
            inputs[1].act = Some(Act::Cast {
                slot: 1,
                power: 100,
            });
        }
        ev.clear();
        sim.tick_multi(&inputs[..init.seats.len()], &mut ev);
    }
    (sim, info)
}

fn decision(sim: &Sim, info: &MatchInfo) -> TickInput {
    LiveBot::new(BotKind::Tactical, SeatId(0)).input(sim, info)
}

#[test]
fn each_solid_starter_brush_blocks_sight_and_leaves_an_exit() {
    for brush in [
        "brush:Stone range_up",
        "brush:Ice range_up",
        "brush:BouncyShroom range_up size_up",
    ] {
        let (mut sim, info) = at(brush, 260, Setup::default());
        let mut bot = LiveBot::new(BotKind::Tactical, SeatId(0));
        let input = bot.input(&sim, &info);
        assert!(
            matches!(input.act, Some(Act::CastStroke { slot: 0, .. })),
            "{brush}: {input:?}"
        );
        assert!(!matches!(
            LiveBot::new(BotKind::Easy, SeatId(0))
                .input(&sim, &info)
                .act,
            Some(Act::CastStroke { .. })
        ));
        let expected = info.book(SeatId(0)).unwrap().spells[0].0[0]
            .material
            .unwrap();
        sim.tick_multi(&[input, TickInput::default()], &mut vec![]);
        for frame in 1..60 {
            if frame < 6 || frame % 5 == 0 {
                println!(
                    "{brush} {frame} {:?} wall={} bodies={}",
                    sim.artificers()[0].pos,
                    agent::world::blocks(&sim, 122, 195),
                    sim.bodies().len()
                );
            }
            let follow = bot.input(&sim, &info);
            sim.tick_multi(&[follow, TickInput::default()], &mut vec![]);
            assert!(
                sim.artificers()[0].pos.x < 110,
                "{brush} frame {frame} {follow:?}"
            );
        }
        for _ in 0..12 {
            let act = TickInput {
                buttons: sim::buttons::LEFT,
                ..Default::default()
            };
            sim.tick_multi(&[act, TickInput::default()], &mut vec![]);
        }
        let actors = sim.artificers();
        let (_, mat) = agent::world::line_of_sight(&sim, actors[0].pos, actors[1].pos).unwrap();
        assert_eq!(mat, expected);
        assert!(actors[0].pos.x < 100);
        sim.check_actors().unwrap();
    }
}

#[test]
fn walls_wait_for_a_real_window_and_a_clear_site() {
    for (brush, tick, opt) in [
        (
            "brush:Stone",
            260,
            Setup {
                gap: Some(60),
                ..Default::default()
            },
        ),
        (
            "brush:Stone",
            260,
            Setup {
                gap: Some(245),
                ..Default::default()
            },
        ),
        (
            "brush:Stone",
            260,
            Setup {
                quiet: true,
                ..Default::default()
            },
        ),
        (
            "brush:Stone",
            260,
            Setup {
                no_floor: true,
                ..Default::default()
            },
        ),
        (
            "brush:Stone",
            260,
            Setup {
                no_shots: true,
                ..Default::default()
            },
        ),
        ("brush:Stone", 402, Setup::default()),
        (
            "brush:Stone",
            260,
            Setup {
                ally: true,
                ..Default::default()
            },
        ),
        (
            "brush:Stone",
            260,
            Setup {
                rock: true,
                ..Default::default()
            },
        ),
        (
            "brush:Stone",
            260,
            Setup {
                cliff: true,
                ..Default::default()
            },
        ),
        (
            "brush:Stone",
            260,
            Setup {
                reach: Some(10),
                ..Default::default()
            },
        ),
        (
            "brush:Stone",
            260,
            Setup {
                ink: Some(5),
                ..Default::default()
            },
        ),
        ("brush:Lava", 260, Setup::default()),
        ("brush:Stone explosive", 260, Setup::default()),
    ] {
        let (sim, info) = at(brush, tick, opt);
        assert!(
            !matches!(decision(&sim, &info).act, Some(Act::CastStroke { .. })),
            "{brush} at {tick}"
        );
    }
}
