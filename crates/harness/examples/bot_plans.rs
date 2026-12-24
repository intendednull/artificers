//! Prints the turn plan of each bot on fixed positions, one line per plan, so two versions of the
//! bots can be compared with `diff`.
//!
//! ```sh
//! cargo run --release -p harness --example bot_plans -- 40 4 > plans.txt   # seed, turns
//! ```
//! Puppets with fixed luck play every match, so the positions do not depend on the bots. The
//! `states` line at the end must match for the comparison to mean anything. `bot_plans 40 4 pieces`
//! times the pieces a [`agent::Mind`] thinks in instead: a page can stop only between two of them.
use agent::{Bot, BotKind, MatchInfo};
use sim::{Act, MatchConfig, Needs, SeatId, Sim, TeamId, TickInput, buttons};
use std::sync::Arc;
use std::time::Instant;

/// SplitMix64.
fn dice(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn main() {
    let arg = |n: usize, or: u64| {
        std::env::args()
            .nth(n)
            .and_then(|a| a.parse().ok())
            .unwrap_or(or)
    };
    let (base, turns) = (arg(1, 40), arg(2, 4) as u32);
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let books: Vec<_> = content::starter::books(&t).unwrap();
    let levels = content::builtin::levels().unwrap();
    let pieces = std::env::args().any(|a| a == "pieces");
    let mut us: [Vec<u128>; 2] = Default::default();
    let mut states = 0u64;
    for (n, (name, level)) in levels.iter().enumerate() {
        let seed = base + n as u64;
        let mut config = MatchConfig::duel();
        config.gravity = level.meta.gravity().unwrap();
        config.wind = level.meta.wind();
        let seats: Vec<_> = (0..2)
            .map(|i| content::LocalSeat {
                team: TeamId(i),
                spellbook: books[(seed as usize + usize::from(i)) % books.len()]
                    .0
                    .clone(),
                skin: None,
            })
            .collect();
        let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
        let init = content::resolve(&start, &blobs, &t).unwrap();
        let info = MatchInfo::from_init(&init);
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let (mut luck, mut ev, mut seen) = (seed, vec![], None);
        while !matches!(sim.needs(), Needs::Finished(_)) {
            let turn = sim.turn();
            let mut input = TickInput::default();
            if let Needs::Input(SeatId(seat)) = sim.needs() {
                if turn.turn >= turns {
                    break;
                }
                if turn.phase == sim::TurnPhase::Action && seen != Some(turn.turn) {
                    seen = Some(turn.turn);
                    for (k, kind) in [BotKind::Easy, BotKind::Tactical].into_iter().enumerate() {
                        if !pieces {
                            break;
                        }
                        let bot = Bot::new(kind, SeatId(seat));
                        let mut mind = agent::Mind::new(vec![bot], &sim, &info).unwrap();
                        let mut last = Instant::now();
                        let mut piece = 0;
                        mind.work(|| {
                            let took = last.elapsed().as_micros();
                            if took > 4_000 {
                                println!(
                                    "{kind:?} {name:?} turn {} piece {piece}: {took} us",
                                    turn.turn
                                );
                            }
                            piece += 1;
                            us[k].push(took);
                            last = Instant::now();
                            true
                        });
                    }
                    for kind in [BotKind::Easy, BotKind::Tactical] {
                        if pieces {
                            break;
                        }
                        let plan = Bot::new(kind, SeatId(seat)).plan(&sim, &info);
                        println!("{name:?} {seed} {} {kind:?} {plan:?}", turn.turn);
                    }
                }
                // Walk a little, then cast, so that the positions differ.
                let roll = dice(&mut luck);
                input = TickInput {
                    buttons: [buttons::LEFT, buttons::RIGHT, buttons::HOVER, 0]
                        [((u64::from(sim.tick_count()) / 30 + seed) % 4) as usize],
                    aim: agent::angle_from_decideg((dice(&mut luck) % 1800) as i32),
                    act: roll.is_multiple_of(90).then_some(Act::Cast {
                        slot: (roll / 90 % 7) as u8,
                        power: 50 + (roll / 700 % 51) as u8,
                    }),
                };
            }
            sim.tick(input, &mut ev);
            ev.clear();
        }
        states = states.rotate_left(7) ^ sim.state_hash();
    }
    for (kind, us) in ["Easy", "Tactical"].into_iter().zip(&mut us) {
        if us.is_empty() {
            continue;
        }
        us.sort_unstable();
        let at = |per_mille: usize| us[(us.len() - 1) * per_mille / 1000] as f64 / 1000.0;
        println!(
            "{kind}: {} pieces  median {:.2} ms  p99 {:.2} ms  p99.9 {:.2} ms  worst {:.2} ms",
            us.len(),
            at(500),
            at(990),
            at(999),
            at(1000)
        );
    }
    println!("states {states:016x}");
}
