//! How many turns a player gets in a match with 2, 3, 4 and 6 players: what "every 7th turn" is worth.
//!
//! ```sh
//! cargo run --release -p harness --example own_turns FROM COUNT
//! ```
//! One seed is a match on every map for each number of players, everyone for themselves, Easy and Tactical Bots in
//! turn with the ready-made books. Prints one line a match: players, rounds, and the turns of each seat.
use agent::BotKind::{Easy, Tactical};
use harness::play::{MatchSpec, SeatKind, content, run};
use sim::{MatchMode, SimEvent};

fn main() {
    let mut args = std::env::args().skip(1).map(|a| a.parse::<u64>());
    let (Some(Ok(from)), Some(Ok(count))) = (args.next(), args.next()) else {
        panic!("own_turns FROM COUNT");
    };
    let (tables, books) = content().unwrap();
    let books: Vec<_> = (books.iter())
        .filter(|b| sim::workshop_book(&tables, b))
        .map(|b| b.name.clone())
        .collect();
    for seed in from..from + count {
        for (map, level) in content::builtin::levels().unwrap() {
            for players in [2, 3, 4, 6] {
                if level.meta.spawns.len() < players {
                    continue;
                }
                let bot = |i: usize| {
                    SeatKind::Bot(if (i + seed as usize).is_multiple_of(2) {
                        Tactical
                    } else {
                        Easy
                    })
                };
                let mut spec = MatchSpec::duel(map, 7_000 + seed, bot(0), bot(1));
                spec.seats = (0..players).map(bot).collect();
                if players > 2 {
                    spec.config.mode = MatchMode::FreeForAll;
                }
                spec.books = (0..players)
                    .map(|i| Some(books[(i + seed as usize) % books.len()].clone()))
                    .collect();
                let mut own = vec![0u32; players];
                let report = run(&spec, |_, events, _| {
                    for e in events {
                        if let SimEvent::TurnBegan { seat, .. } = e {
                            own[usize::from(seat.0)] += 1;
                        }
                    }
                    true
                })
                .unwrap();
                println!("OWN {players} {} {own:?}", report.rounds);
            }
        }
    }
}
