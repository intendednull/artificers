//! One line of hashes per bot match, to compare two builds that must give the same results.
//!
//! ```sh
//! cargo run --release -p harness --example match_trails [seeds] [live|turns] [part of] [parts]
//! ```
//! Six-player Live Trials (or as many as the map has places for) and turn-based duels on every
//! shipped map. The hash takes in every event and the whole state twice a second. Runs on wasm too
//! (`scripts/run-wasi.mjs`).
use harness::play::{MatchSpec, SeatKind, run};
use sim::{Sim, SimEvent};

fn main() {
    let arg = |i: usize| std::env::args().nth(i);
    let number = |i: usize, or: usize| arg(i).map_or(or, |n| n.parse().expect("a number"));
    let (seeds, part, parts) = (number(1, 1), number(3, 0), number(4, 1));
    let only = arg(2);
    let bot = |i: usize| SeatKind::Bot([agent::BotKind::Tactical, agent::BotKind::Easy][i % 2]);
    let levels = content::builtin::levels().unwrap();
    let mut n = 0;
    for (map, level) in &levels {
        for seed in 0..seeds as u64 {
            for live in [true, false] {
                if only.as_deref().is_some_and(|o| (o == "live") != live) {
                    continue;
                }
                n += 1;
                if n % parts != part {
                    continue;
                }
                let mut spec = MatchSpec::duel(map, 900 + seed, bot(0), bot(1));
                if live {
                    spec.seats = (0..level.meta.spawns.len().min(6)).map(bot).collect();
                    spec.books = vec![None; spec.seats.len()];
                }
                let (mut hash, mut last) = (0xcbf2_9ce4_8422_2325u64, 0);
                let mut see = |sim: &Sim, events: &[SimEvent]| {
                    let mut mix =
                        |b: u8| hash = (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
                    format!("{events:?}").bytes().for_each(&mut mix);
                    last = sim.tick_count();
                    if last % 30 == 0 {
                        sim.clone()
                            .state_hash()
                            .to_le_bytes()
                            .into_iter()
                            .for_each(mix);
                    }
                    true
                };
                if live {
                    harness::live::run_live(&spec, see).unwrap();
                } else {
                    run(&spec, |sim, events, _| see(sim, events)).unwrap();
                }
                println!(
                    "{map} {} {seed} {last} {hash:016x}",
                    if live { "live" } else { "turns" }
                );
            }
        }
    }
}
