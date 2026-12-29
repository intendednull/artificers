//! Paired bot trials for simulations.yml, arguments FROM COUNT. Even seeds
//! play turns, odd seeds Live. Half use extra HP to exercise late phases.
use agent::{Bot, BotKind, Controller, LiveBot, MatchInfo};
use serde_json::json;
use sim::{
    Calamity, MatchConfig, MatchMode, Needs, Outcome, SeatId, Sim, SimEvent, TeamId, TickInput,
};
use std::time::Instant;

fn phase(sim: &Sim) -> usize {
    match sim.storm_ticks() {
        Some(t) if t < Sim::STORM_WARNING => 1,
        Some(t) if t >= Sim::STORM_HEAT => 5,
        Some(t) => 2 + usize::from((t - Sim::STORM_WARNING) / Sim::STORM_BAND % 3),
        None if sim.full_lava_tide() => 7,
        None if sim.lava_tide_px() > 0 => 6,
        None => usize::from(sim.turn().sudden_death),
    }
}

fn main() {
    let args: Vec<usize> = std::env::args()
        .skip(1)
        .map(|x| x.parse().unwrap())
        .collect();
    // A third argument requests ordinary Live trials, alternating 4/6 seats.
    // 1 = standard, 2 = Crown Hunt. This set isolates the timing experiment.
    let suite = args.get(2).copied().unwrap_or_default();
    let (tables, books) = harness::play::content().unwrap();
    let levels = content::builtin::levels().unwrap();
    for seed in args[0]..args[0] + args[1] {
        let live = suite != 0 || seed % 2 == 1;
        let big = seed / 2 % 10 == 0;
        let n = if big {
            6
        } else if suite != 0 {
            4 + 2 * (seed % 2)
        } else {
            [2, 4, 6][seed / 2 % 3]
        };
        let maps: Vec<_> = levels
            .iter()
            .filter(|(_, l)| l.meta.spawns.len() >= n && (l.w == 1024) == big)
            .collect();
        let (map, level) = maps[(seed / 2 + seed / 6) % maps.len()];
        let seats: Vec<_> = (0..n)
            .map(|i| content::LocalSeat {
                team: TeamId(i as u8),
                skin: None,
                spellbook: books[(seed / 2 + i) % books.len()].clone(),
            })
            .collect();
        for storm in [false, true] {
            let mut cfg = MatchConfig::duel();
            cfg.mode = if live {
                MatchMode::Live
            } else {
                MatchMode::FreeForAll
            };
            if suite == 2 {
                cfg.live_rules = sim::LiveRules::Leader;
            }
            cfg.hp = if suite != 0 || seed / 4 % 2 == 0 {
                120
            } else {
                400
            };
            cfg.wind = level.meta.wind();
            cfg.gravity = level.meta.gravity().unwrap();
            cfg.sudden_death.start_round = if cfg.hp == 120 { 8 } else { 1 };
            if storm {
                cfg.sudden_death.calamity = Some(Calamity::AlchemicalStorm)
            }
            let (start, blobs) =
                content::local_start(seed as u64, cfg.clone(), level, &seats).unwrap();
            let init = content::resolve(&start, &blobs, &tables).unwrap();
            let info = MatchInfo::from_init(&init);
            let mut sim = Sim::new(tables.clone(), &init).unwrap();
            let mut players: Vec<_> = (0..n)
                .map(|i| {
                    let s = SeatId(i as u8);
                    (
                        Controller::new(s),
                        Bot::new(BotKind::Easy, s),
                        LiveBot::new(BotKind::Easy, s),
                    )
                })
                .collect();
            let mut events = vec![];
            let mut strikes = 0;
            let mut steals = 0;
            let mut inputs = vec![TickInput::default(); n];
            let mut damage = [0u64; 8];
            let mut kos = [0u32; 8];
            let mut ticks = [0u32; 8];
            let mut samples: [Vec<u64>; 8] = Default::default();
            let mut peak = [0u64; 8];
            let mut slow = [0u32; 8];
            while sim.tick_count() < 60000 && !matches!(sim.needs(), Needs::Finished(_)) {
                let mut input = TickInput::default();
                if live {
                    for ((_, _, b), f) in players.iter_mut().zip(&mut inputs) {
                        *f = b.input(&sim, &info)
                    }
                } else if let Needs::Input(s) = sim.needs() {
                    let (c, b, _) = &mut players[usize::from(s.0)];
                    if c.wants_plan(&sim) {
                        c.set_plan(&sim, &b.plan(&sim, &info))
                    }
                    input = c.input(&sim, &info);
                }
                let p = phase(&sim);
                events.clear();
                let begin = Instant::now();
                if live {
                    sim.tick_multi(&inputs, &mut events)
                } else {
                    sim.tick(input, &mut events)
                }
                let us = begin.elapsed().as_micros() as u64;
                samples[p].push(us);
                if us > peak[p] {
                    peak[p] = us;
                    slow[p] = sim.tick_count()
                }
                ticks[p] += 1;
                for e in &events {
                    match e {
                        SimEvent::Damage { amount, .. } => damage[p] += u64::from(*amount),
                        SimEvent::LifeTaken { .. } if p > 0 => steals += 1,
                        SimEvent::Explosion { .. }
                            if p == 4
                                && sim
                                    .storm_ticks()
                                    .is_some_and(|age| (age - Sim::STORM_WARNING) % 105 == 91) =>
                        {
                            strikes += 1
                        }
                        SimEvent::Knockout { .. } | SimEvent::RingOut { .. } => kos[p] += 1,
                        _ => {}
                    }
                }
            }
            let winner = match sim.needs() {
                Needs::Finished(Outcome::Win(TeamId(i))) => i32::from(i),
                Needs::Finished(Outcome::Draw) => -1,
                _ => -2,
            };
            let p99 = samples.map(|mut v| {
                v.sort_unstable();
                v.get(v.len() * 99 / 100).copied().unwrap_or_default()
            });
            println!(
                "{}",
                json!({"suite":suite,"meteors":strikes,"steals":steals,"seed":seed,"live":live,"storm":storm,"map":map,"w":level.w,"n":n,"hp":cfg.hp,"winner":winner,"ticks":ticks,"damage":damage,"kos":kos,"p99_us":p99,"peak_us":peak,"at":slow,"round":sim.turn().round})
            );
        }
    }
}
