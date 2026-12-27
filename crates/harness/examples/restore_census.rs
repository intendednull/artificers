//! Tries to restore whole bot matches from their own snapshots, on every shipped map.
//!
//! ```sh
//! cargo run --release -p harness --example restore_census [matches per map and kind] [every N ticks] [first match]
//! ```
//! Live Trials with up to six bots and turn-based duels, a different book in each seat. Lists every match
//! with a moment at which `Sim::restore` refused it or went on differently (`harness::restores`), and fails
//! if there is one. `crates/harness/tests/restores.rs` runs a small set of these in CI.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

fn main() -> std::process::ExitCode {
    let number = |i: usize, or: u64| {
        std::env::args()
            .nth(i)
            .map_or(or, |n| n.parse().expect("a number"))
    };
    let (matches, every, first) = (number(1, 4), number(2, 15) as u32, number(3, 0));
    let levels = content::builtin::levels().unwrap();
    let jobs: Vec<_> = levels
        .iter()
        .flat_map(|(map, l)| {
            let seats = l.meta.spawns.len().min(6);
            (first..first + matches)
                .flat_map(move |n| [true, false].map(|live| (*map, seats, n, live)))
        })
        .collect();
    let threads = std::env::var("CI_JOBS").ok();
    let threads = threads.and_then(|n| n.parse().ok()).unwrap_or(4);
    let (next, bad) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let sums = std::sync::Mutex::new([[0u64; 4]; 2]);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(&(map, seats, n, live)) = jobs.get(next.fetch_add(1, Relaxed)) {
                    let seats = if live { seats } else { 2 };
                    let spec = harness::restores::spec(map, seats, n).unwrap();
                    let r = harness::restores::play(&spec, live, every).unwrap();
                    let mut sums = sums.lock().unwrap();
                    let sum = &mut sums[usize::from(live)];
                    let faults = !r.refused.is_empty() || !r.strayed.is_empty();
                    for (to, n) in sum.iter_mut().zip([1, u64::from(faults), r.tried.into(), r.refused.len() as u64]) {
                        *to += n;
                    }
                    if faults {
                        bad.fetch_add(1, Relaxed);
                        let kind = if live { "live" } else { "turns" };
                        let from = r.refused.first();
                        println!("{map} {kind} {n}: refused {} times, first {from:?}; went on differently from {:?}", r.refused.len(), r.strayed);
                    }
                }
            });
        }
    });
    for (kind, s) in ["turn-based", "Live"]
        .iter()
        .zip(sums.into_inner().unwrap())
    {
        let share = 100. * s[3] as f64 / s[2].max(1) as f64;
        println!(
            "{kind}: {} of {} matches had such a moment; refused {} of {} tries ({share:.3} %)",
            s[1], s[0], s[3], s[2]
        );
    }
    std::process::ExitCode::from(u8::from(bad.into_inner() > 0))
}
