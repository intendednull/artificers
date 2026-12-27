//! Times the bots' thinking: a turn plan for each bot, and one tick of each Live Trial bot.
//!
//! ```sh
//! cargo run --release -p harness --example bot_cost
//! cargo build --release -p harness --example bot_cost --target wasm32-wasip1
//! node scripts/run-wasi.mjs target/wasm32-wasip1/release/examples/bot_cost.wasm
//! ```
//! The second pair runs it on the engine Chromium uses. Puppets with fixed luck play every match,
//! so two versions of the bots are timed on exactly the same positions (compare the `states`
//! hash). Each figure is the best of three.
use agent::{Bot, BotKind, LiveBot, MatchInfo};
use sim::{Act, MatchConfig, MatchMode, Needs, SeatId, Sim, TeamId, TickInput, buttons};
use std::sync::Arc;
use std::time::Instant;

const KINDS: [(&str, BotKind); 2] = [("easy", BotKind::Easy), ("tactical", BotKind::Tactical)];

/// SplitMix64.
fn dice(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Best of three, in microseconds.
fn time(mut f: impl FnMut()) -> u128 {
    let one = |f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        t.elapsed().as_micros()
    };
    (0..3).map(|_| one(&mut f)).min().unwrap_or(0)
}

fn show(what: &str, mut us: Vec<u128>) {
    us.sort_unstable();
    let at = |pct: usize| us[(us.len() - 1) * pct / 100] as f64 / 1000.0;
    println!(
        "{what:<22} {:>5} calls  median {:>8.2} ms  p95 {:>8.2} ms  worst {:>8.2} ms",
        us.len(),
        at(50),
        at(95),
        at(100)
    );
}

fn main() {
    let turns: u32 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(6);
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let books: Vec<_> = content::starter::books(&t).unwrap();
    let levels = content::builtin::levels().unwrap();
    // `bot_cost 6 easy`: only that bot. `bot_cost 6 both live`: only Live Trials, which is quick.
    let only = std::env::args().nth(2);
    let wanted = |name: &str| only.as_deref().is_none_or(|o| o == name || o == "both");
    let live_only = std::env::args().nth(3).is_some_and(|a| a == "live");
    let mut states = 0u64;
    for mode in [MatchMode::Duel, MatchMode::Live] {
        if live_only && mode != MatchMode::Live {
            continue;
        }
        let mut us = [vec![], vec![]];
        for (n, (_, level)) in levels.iter().enumerate() {
            let mut config = MatchConfig::duel();
            config.mode = mode;
            config.gravity = level.meta.gravity().unwrap();
            config.wind = level.meta.wind();
            let seats: Vec<_> = (0..2)
                .map(|i| content::LocalSeat {
                    team: TeamId(i),
                    spellbook: books[(n + usize::from(i)) % books.len()].0.clone(),
                    skin: None,
                })
                .collect();
            let seed = 40 + n as u64;
            let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
            let init = content::resolve(&start, &blobs, &t).unwrap();
            let info = MatchInfo::from_init(&init);
            let mut sim = Sim::new(t.clone(), &init).unwrap();
            let (mut luck, mut ev, mut seen) = (seed, vec![], None);
            let mut bots = KINDS.map(|(_, k)| LiveBot::new(k, SeatId(0)));
            let puppet = |luck: &mut u64| TickInput {
                buttons: [buttons::LEFT, buttons::RIGHT, 0][(dice(luck) % 3) as usize],
                aim: agent::angle_from_decideg((dice(luck) % 1800) as i32),
                act: Some(Act::Cast {
                    slot: (dice(luck) % 7) as u8,
                    power: 50 + (dice(luck) % 51) as u8,
                }),
            };
            while !matches!(sim.needs(), Needs::Finished(_)) {
                if mode == MatchMode::Live {
                    if sim.tick_count() >= turns * 200 {
                        break;
                    }
                    for ((bot, us), (name, _)) in bots.iter_mut().zip(&mut us).zip(KINDS) {
                        if !wanted(name) {
                            continue;
                        }
                        let before = bot.clone();
                        us.push(time(|| {
                            *bot = before.clone();
                            std::hint::black_box(bot.input(&sim, &info));
                        }));
                    }
                    let mut both = [puppet(&mut luck), puppet(&mut luck)];
                    if !sim.tick_count().is_multiple_of(40) {
                        both.iter_mut().for_each(|i| i.act = None);
                    }
                    sim.tick_multi(&both, &mut ev);
                } else {
                    let turn = sim.turn();
                    let mut input = TickInput::default();
                    if let Needs::Input(seat) = sim.needs()
                        && turn.phase == sim::TurnPhase::Action
                    {
                        if turn.turn >= turns {
                            break;
                        }
                        if seen != Some(turn.turn) {
                            seen = Some(turn.turn);
                            for ((name, kind), us) in KINDS.iter().zip(&mut us) {
                                if !wanted(name) {
                                    continue;
                                }
                                let bot = Bot::new(*kind, seat);
                                us.push(time(|| {
                                    std::hint::black_box(bot.plan(&sim, &info));
                                }));
                            }
                        }
                        input = puppet(&mut luck);
                        input.buttons = 0;
                    }
                    sim.tick(input, &mut ev);
                }
                ev.clear();
            }
            states = states.rotate_left(7) ^ sim.state_hash();
        }
        for ((name, _), us) in KINDS.iter().zip(us) {
            if us.is_empty() {
                continue;
            }
            let what = if mode == MatchMode::Live {
                "live tick"
            } else {
                "turn plan"
            };
            show(&format!("{name} {what}"), us);
        }
    }
    println!("states {states:016x}");
}
