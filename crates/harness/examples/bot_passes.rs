//! How often the Tactical Bot ends its turn without a cast, on every map, as a duel and as 3v3:
//! `bot_passes [SEEDS] [THREADS] [MAP]`. Every seat has another ready-made book. Matches stop after round 8.
use agent::BotKind;
use harness::play::{MatchSpec, SeatKind, run};
use std::sync::Mutex;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, or: u64| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (seeds, threads) = (number(0, 2), number(1, 4));
    let (_, books) = harness::play::content().unwrap();
    let levels = content::builtin::levels().unwrap();
    let mut jobs = vec![];
    for (map, _) in &levels {
        if args.get(2).is_some_and(|m| m != map) {
            continue;
        }
        for seats in [2, 6] {
            jobs.extend((0..seeds).map(|seed| (*map, seats, seed)));
        }
    }
    let rows = Mutex::new(std::collections::BTreeMap::<(&str, usize), [u32; 6]>::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&(map, seats, seed)) = jobs.get(i) else {
                        return;
                    };
                    let mut spec = MatchSpec::duel(
                        map,
                        seed,
                        SeatKind::Bot(BotKind::Tactical),
                        SeatKind::Bot(BotKind::Tactical),
                    );
                    spec.seats = vec![SeatKind::Bot(BotKind::Tactical); seats];
                    spec.books = (0..seats)
                        .map(|k| Some(books[(k + seed as usize) % books.len()].name.clone()))
                        .collect();
                    spec.teams = Some(2);
                    if seats > 2 {
                        spec.config.mode = sim::MatchMode::Squad;
                    }
                    let (mut full, mut hurt) = (0, 0);
                    let report = match run(&spec, |sim, _, _| {
                        let health = |a: &sim::ArtificerView| u32::from(a.hp);
                        let now: u32 = sim.artificers().iter().map(health).sum();
                        full = full.max(now);
                        hurt = full - now;
                        sim.turn().round < 9
                    }) {
                        Ok(report) => report,
                        Err(why) => {
                            eprintln!("{map}, {seats} seats: {why}");
                            continue;
                        }
                    };
                    let casts: u32 = report.seats.iter().map(|s| s.casts).sum();
                    let passes: u32 = report.seats.iter().map(|s| s.passes).sum();
                    let idle = report.seats.iter().filter(|s| s.casts == 0).count() as u32;
                    let mut rows = rows.lock().unwrap();
                    let row = rows.entry((map, seats)).or_default();
                    let over = u32::from(report.outcome.is_some());
                    for (sum, n) in row.iter_mut().zip([1, casts, passes, hurt, idle, over]) {
                        *sum += n;
                    }
                }
            });
        }
    });
    println!(
        "map, seats, matches, casts, passes, share passed, health lost a match, seats that never cast, over by round 8"
    );
    let mut all = [[0; 2]; 2];
    for ((map, seats), [n, casts, passes, hurt, idle, over]) in rows.into_inner().unwrap() {
        let share = 100 * passes / (casts + passes).max(1);
        println!(
            "{map}, {seats}, {n}, {casts}, {passes}, {share}%, {}, {idle}, {over}",
            hurt / n
        );
        let sum = &mut all[usize::from(seats == 6)];
        sum[0] += casts;
        sum[1] += passes;
    }
    for (name, [casts, passes]) in ["duels", "3v3"].iter().zip(all) {
        println!(
            "{name}: {}% of {} turns passed",
            100 * passes / (casts + passes).max(1),
            casts + passes
        );
    }
}
