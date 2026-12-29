//! What fire does to the wood of a map in whole six-player Live Trials between bots.
//!
//! ```sh
//! cargo run --release -p harness --example wood_census [matches] [map title | all]
//! ```
//! One line per match: its length, how much of the wood is left after 15 to 120 s, when half of it is gone, damage by
//! cause and knockouts. On Sunken Orchard also when each great tree's lower trunk is burnt through and each middle
//! platform has lost half its wood. Run it before and after a change that touches fire; same seeds, but the
//! matches differ as soon as the sand does.
use std::collections::BTreeMap;

use agent::BotKind::{Easy, Tactical};
use harness::play::{MatchSpec, SeatKind};
use sim::{DamageCause, Sim, SimEvent};

/// Left, top, right, bottom (exclusive): the lower trunks and the middle platforms of Sunken Orchard.
const PARTS: [(&str, [usize; 4]); 4] = [
    ("left trunk", [115, 376, 206, 444]),
    ("right trunk", [818, 376, 909, 444]),
    ("left platform", [296, 310, 454, 354]),
    ("right platform", [570, 310, 728, 354]),
];
const LOOKS: [u32; 6] = [15, 30, 45, 60, 90, 120];

fn wood(sim: &Sim, wood: u8, [x0, y0, x1, y1]: [usize; 4]) -> Vec<u32> {
    let w = usize::from(sim.size().0);
    (y0..y1)
        .map(|y| {
            sim.cells()[y * w + x0..y * w + x1]
                .iter()
                .filter(|c| c.mat.0 == wood)
                .count() as u32
        })
        .collect()
}

fn play(map: &str, title: &str, n: u64) -> String {
    let (tables, _) = harness::play::content().unwrap();
    let name = |m: u8| tables.materials[usize::from(m)].name.clone();
    let id = (0..tables.materials.len() as u8)
        .find(|&m| name(m) == "Wood")
        .unwrap();
    let bot = |i: usize| {
        SeatKind::Bot(if (i + n as usize).is_multiple_of(2) {
            Tactical
        } else {
            Easy
        })
    };
    let mut spec = MatchSpec::duel(map, 3_000 + n, bot(0), bot(1));
    spec.seats = (0..6).map(bot).collect();
    // Each book sits in each seat in turn.
    let books: Vec<String> = content::starter::books(&tables)
        .unwrap()
        .iter()
        .map(|b| b.0.name.clone())
        .collect();
    spec.books = (0..6)
        .map(|i| Some(books[(i + n as usize) % books.len()].clone()))
        .collect();
    let (mut first, mut parts0) = (0, vec![]);
    let (mut left, mut half) = (vec![], None);
    let mut gone = [None; 4];
    let mut damage = BTreeMap::<&str, u32>::new();
    let mut knocked = 0;
    let report = harness::live::run_live(&spec, |sim, events| {
        let t = sim.tick_count();
        for e in events {
            match *e {
                SimEvent::Damage { amount, cause, .. } => {
                    let kind = match cause {
                        DamageCause::Contact { mat } => match name(mat.0).as_str() {
                            "Fire" | "Ember" | "Wood" | "Oil" => "fire",
                            "Lava" => "lava",
                            _ => "other touch",
                        },
                        DamageCause::Status { .. } => "status",
                        DamageCause::Inferno => "fire",
                        DamageCause::Storm => "storm",
                        DamageCause::Tide => "tide",
                        DamageCause::Crush => "crush",
                        DamageCause::Fall | DamageCause::Slam => "fall",
                        _ => "spells",
                    };
                    *damage.entry(kind).or_default() += u32::from(amount);
                }
                SimEvent::Knockout { .. } => knocked += 1,
                _ => {}
            }
        }
        if t % 30 != 0 && t != 1 {
            return true;
        }
        let (w, h) = sim.size();
        let all: u32 = wood(sim, id, [0, 0, w.into(), h.into()]).iter().sum();
        if first == 0 {
            first = all.max(1);
            if title == "Sunken Orchard" {
                parts0 = PARTS.map(|(_, r)| wood(sim, id, r)).to_vec();
            }
        }
        if LOOKS.contains(&(t / 60)) && t % 60 == 0 {
            left.push(all * 100 / first);
        }
        if half.is_none() && all * 2 < first {
            half = Some(t / 60);
        }
        for (k, before) in parts0.iter().enumerate() {
            let now = wood(sim, id, PARTS[k].1);
            let lost = if k < 2 {
                before
                    .iter()
                    .zip(&now)
                    .any(|(b, n)| *b >= 20 && n * 10 < *b)
            } else {
                now.iter().sum::<u32>() * 2 < before.iter().sum::<u32>()
            };
            if gone[k].is_none() && lost {
                gone[k] = Some(t / 60);
            }
        }
        true
    })
    .unwrap();
    let or = |v: Option<u32>| v.map_or("-".to_owned(), |v| v.to_string());
    let d = [
        "spells",
        "fire",
        "status",
        "lava",
        "other touch",
        "tide",
        "fall",
    ]
    .map(|k| damage.get(k).copied().unwrap_or(0).to_string());
    format!(
        "{};{n};{};{};{};{};{};{knocked}",
        title.replace(' ', "_"),
        report.ticks / 60,
        LOOKS
            .iter()
            .enumerate()
            .map(|(i, _)| or(left.get(i).copied()))
            .collect::<Vec<_>>()
            .join(" "),
        or(half),
        gone.map(or).join(" "),
        d.join(" "),
    )
}

fn main() {
    let matches: u64 = std::env::args()
        .nth(1)
        .map_or(12, |n| n.parse().expect("a number"));
    let only = std::env::args().nth(2).unwrap_or("Sunken Orchard".into());
    let levels = content::builtin::levels().unwrap();
    let jobs: Vec<_> = levels
        .iter()
        .filter(|(_, l)| (only == "all" || l.meta.title == only) && l.meta.spawns.len() >= 6)
        .flat_map(|(map, l)| (0..matches).map(move |n| (*map, l.meta.title.clone(), n)))
        .collect();
    println!(
        "map;match;seconds;% wood after 15 30 45 60 90 120 s;half gone at;left trunk, right trunk, left platform, right platform gone at;damage spells fire status lava other tide fall;knockouts"
    );
    let threads = std::env::var("CI_JOBS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(4);
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some((map, title, n)) =
                    jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    println!("{}", play(map, title, *n));
                }
            });
        }
    });
}
