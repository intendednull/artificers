//! How much a room keeps of a turn-based match (`proto::room::TURN_LOG_RESERVE`).
//!
//! ```sh
//! cargo run --release -p harness --example turn_log_size [matches per map] [first match]
//! ```
//! Bots play duels and six-player matches on every shipped map, with the shortest and the longest timer.
//! They move less than people do. So beside what they left behind stands what the same matches would have:
//! with a player who uses the whole timer of every turn and aims somewhere else on every tick.
use std::sync::atomic::{AtomicUsize, Ordering};

use agent::BotKind::{Easy, Tactical};
use harness::play::{MatchSpec, SeatKind, run};
use proto::lockstep::BATCH_TICKS;
use proto::{Frames, LogEntry, MatchMode, SeatId, TickInput, encode};

/// An entry in a page has two bytes beside its own.
fn packed(log: &[LogEntry]) -> usize {
    log.iter().map(|e| encode(e).len() + 2).sum()
}

fn restless() -> usize {
    let aims = [20_000, 30_000, 40_000, 50_000];
    let ticks: Vec<_> = (0..BATCH_TICKS)
        .map(|i| TickInput {
            buttons: 1,
            aim: aims[i % aims.len()],
            act: None,
        })
        .collect();
    packed(&[LogEntry::Input {
        seat: SeatId(5),
        turn: 200,
        frames: Frames::encode(&ticks),
    }])
}

fn line(what: &str, mut of: Vec<usize>) {
    of.sort_unstable();
    let at = |p: usize| of[(of.len() - 1) * p / 100];
    println!(
        "  {what:<28} p50 {:>7} p90 {:>7} p99 {:>7} max {:>7}",
        at(50),
        at(90),
        at(99),
        at(100)
    );
}

fn main() {
    let args: Vec<u64> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let (per_map, first) = (
        args.first().copied().unwrap_or(4),
        args.get(1).copied().unwrap_or(0),
    );
    let maps: Vec<&str> = content::builtin::levels()
        .expect("levels")
        .iter()
        .map(|(id, _)| *id)
        .collect();
    println!(
        "a batch of a player who aims anew on every tick: {} bytes",
        restless()
    );
    for seats in [2, 6] {
        for timer in [900, 1800] {
            let jobs: Vec<(&str, u64)> = maps
                .iter()
                .flat_map(|m| (first..first + per_map).map(|s| (*m, s)))
                .collect();
            let next = AtomicUsize::new(0);
            let play = || {
                let mut done = Vec::new();
                while let Some((map, seed)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let bot = |i: u64| SeatKind::Bot([Easy, Tactical][(i + seed) as usize % 2]);
                    let mut spec = MatchSpec::duel(map, *seed, bot(0), bot(1));
                    spec.seats = (0..seats).map(bot).collect();
                    spec.books = vec![None; spec.seats.len()];
                    spec.config.phase_ticks.action = Some(timer);
                    if seats > 2 {
                        spec.config.mode = MatchMode::FreeForAll;
                    }
                    match run(&spec, |_, _, _| true) {
                        Ok(r) => done.push(r),
                        // Not every map has room for six.
                        Err(e) => println!("  {map} {seed}: {e}"),
                    }
                }
                done.iter()
                    .map(|r| {
                        let batches = (timer as usize + 180).div_ceil(BATCH_TICKS);
                        [
                            r.turns as usize,
                            r.log.len(),
                            packed(&r.log),
                            r.turns as usize * batches * restless(),
                        ]
                    })
                    .collect::<Vec<_>>()
            };
            let all: Vec<[usize; 4]> = std::thread::scope(|s| {
                let n = std::thread::available_parallelism().map_or(1, |n| n.get());
                let threads: Vec<_> = (0..n).map(|_| s.spawn(&play)).collect();
                (threads.into_iter())
                    .flat_map(|t| t.join().expect("a match panicked"))
                    .collect()
            });
            println!(
                "{seats} players, {} s a turn, {} matches",
                timer / 60,
                all.len()
            );
            if all.is_empty() {
                continue;
            }
            for (i, what) in ["turns", "entries", "bytes", "bytes, restless, whole timer"]
                .into_iter()
                .enumerate()
            {
                line(what, all.iter().map(|m| m[i]).collect());
            }
        }
    }
}
