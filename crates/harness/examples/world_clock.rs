//! Scratch: how long the world runs in each phase of a turn, what hurts whom, and what one tick per interval,
//! player and kind of damage would leave of it. `world_clock FROM COUNT`: duels on every map, and Live Trials.
use sim::{DamageCause, DamageKind, SimEvent};
use std::collections::BTreeMap;

const PHASES: [&str; 5] = ["Intro", "Action", "Retreat", "Chaos", "Resolve"];

/// Health lost, one entry per (turn or 5 s, player): all of it now, and by the rule for each interval.
#[derive(Default)]
struct Sums {
    by: BTreeMap<(String, String), [u64; 2]>,
    per_turn: Vec<u64>,
    ruled: [Vec<u64>; 4],
    blasts: Vec<u32>,
    /// Explosions in a row (at most 10 ticks between two that hit): how long, and the health of those over a border of 30.
    rows: Vec<u64>,
    split: Vec<u64>,
    split_hp: u64,
}
const EVERY: [u32; 4] = [15, 20, 30, 60];

type Hit = (u32, u8, DamageKind, u64);

fn direct(cause: DamageCause) -> bool {
    matches!(
        cause,
        DamageCause::Hit | DamageCause::Fall | DamageCause::Slam | DamageCause::Tide
    )
}

fn close(s: &mut Sums, hits: &mut Vec<Hit>, other: &mut BTreeMap<u8, u64>) {
    let mut who: Vec<u8> = hits
        .iter()
        .map(|h| h.1)
        .chain(other.keys().copied())
        .collect();
    who.sort();
    who.dedup();
    for w in who {
        let base = other.get(&w).copied().unwrap_or(0);
        let mine: Vec<&Hit> = hits.iter().filter(|h| h.1 == w).collect();
        s.per_turn
            .push(base + mine.iter().map(|h| h.3).sum::<u64>());
        for (k, every) in EVERY.iter().enumerate() {
            // The strongest of each kind in each interval. One health at a time is a rate: those add up inside it.
            let mut best = BTreeMap::<(u32, DamageKind), (u64, u64)>::new();
            for h in &mine {
                let b = best.entry((h.0 / every, h.2)).or_default();
                if h.3 <= 2 {
                    b.1 += h.3
                } else {
                    b.0 = b.0.max(h.3)
                }
            }
            s.ruled[k].push(base + best.values().map(|b| b.0.max(b.1)).sum::<u64>());
        }
        let mut blasts = BTreeMap::<u32, u32>::new();
        for h in mine.iter().filter(|h| h.2 == DamageKind::Blast) {
            *blasts.entry(h.0 / 30).or_default() += 1;
        }
        s.blasts.extend(blasts.values());
        let mut row: Vec<&Hit> = vec![];
        let all: Vec<&Hit> = mine
            .iter()
            .copied()
            .filter(|h| h.2 == DamageKind::Blast)
            .collect();
        for (i, h) in all.iter().enumerate() {
            row.push(h);
            if all.get(i + 1).is_none_or(|n| n.0 > h.0 + 10) {
                s.rows.push(u64::from(h.0 - row[0].0));
                if row[0].0 / 30 != h.0 / 30 && h.0 - row[0].0 < 30 {
                    let part = |last: bool| {
                        row.iter()
                            .filter(|r| (r.0 / 30 == h.0 / 30) == last)
                            .map(|r| r.3)
                            .max()
                            .unwrap_or(0)
                    };
                    s.split.push(u64::from(h.0 - row[0].0));
                    s.split_hp += part(true).min(part(false));
                }
                row.clear();
            }
        }
    }
    hits.clear();
    other.clear();
}

fn spread(mut v: Vec<u64>) -> String {
    v.sort_unstable();
    let at = |p: usize| {
        v.get((v.len() * p / 1000).min(v.len().saturating_sub(1)))
            .copied()
            .unwrap_or(0)
    };
    let n = v.len();
    format!(
        "n {n}, median {}, 90% {}, 99% {}, 99.9% {}, most {}; at 100+: {}, at 120+: {}",
        at(500),
        at(900),
        at(990),
        at(999),
        at(1000),
        v.iter().filter(|x| **x >= 100).count(),
        v.iter().filter(|x| **x >= 120).count()
    )
}

fn main() {
    let arg = |i: usize| {
        std::env::args()
            .nth(i)
            .and_then(|n| n.parse::<u64>().ok())
            .expect("FROM COUNT")
    };
    let (from, count) = (arg(1), arg(2));
    let mut phases: [Vec<u64>; 5] = Default::default();
    let mut turns: Vec<u64> = vec![];
    let mut sums = [Sums::default(), Sums::default()];
    for (map, level) in content::builtin::levels().unwrap() {
        for n in from..from + count {
            for live in [false, true] {
                let seats = if live {
                    level.meta.spawns.len().min(6)
                } else {
                    2
                };
                let spec = harness::restores::spec(map, seats, n).unwrap();
                let s = &mut sums[usize::from(live)];
                let (mut hits, mut other) = (Vec::<Hit>::new(), BTreeMap::<u8, u64>::new());
                let (mut phase, mut since, mut turn, mut now) = (usize::MAX, 0u32, 0u64, 0u32);
                let mut see = |tick: u32, events: &[SimEvent]| {
                    now = tick;
                    for e in events {
                        match *e {
                            SimEvent::PhaseChanged { phase: p, .. } if !live => {
                                if phase < 5 {
                                    phases[phase].push(u64::from(tick - since));
                                    turn += u64::from(tick - since);
                                }
                                phase = p as usize;
                                since = tick;
                                if phase == 0 {
                                    if turn > 0 {
                                        turns.push(turn)
                                    }
                                    turn = 0;
                                    close(s, &mut hits, &mut other);
                                }
                            }
                            SimEvent::Damage {
                                artificer,
                                amount,
                                kind,
                                cause,
                                by,
                                ..
                            } => {
                                let name = match cause {
                                    DamageCause::Contact { mat } => format!("Contact {}", mat.0),
                                    DamageCause::Status { stain } => format!("Status {stain}"),
                                    c => format!(
                                        "{c:?} {}",
                                        if by.is_some() {
                                            "by a player"
                                        } else {
                                            "by nobody"
                                        }
                                    ),
                                };
                                let to = s.by.entry((format!("{kind:?}"), name)).or_default();
                                to[0] += u64::from(amount);
                                to[1] += 1;
                                if kind == DamageKind::Shock
                                    && !matches!(cause, DamageCause::Contact { .. })
                                {
                                    let mode = if live { "live" } else { "duel" };
                                    let what = if cause == DamageCause::Slam {
                                        "FOG"
                                    } else {
                                        "BOLT"
                                    };
                                    println!(
                                        "{what}\t{mode}\t{map}\t{n}\t{tick}\t{}\t{amount}",
                                        artificer.0
                                    );
                                }
                                if direct(cause) && kind != DamageKind::Shock {
                                    *other.entry(artificer.0).or_default() += u64::from(amount)
                                } else {
                                    hits.push((tick, artificer.0, kind, u64::from(amount)))
                                }
                            }
                            _ => {}
                        }
                    }
                    if live && tick % 300 == 299 {
                        close(s, &mut hits, &mut other)
                    }
                };
                if live {
                    harness::live::run_live(&spec, |sim, ev| {
                        see(sim.tick_count(), ev);
                        true
                    })
                    .unwrap();
                } else {
                    harness::play::run(&spec, |sim, ev, _| {
                        see(sim.tick_count(), ev);
                        true
                    })
                    .unwrap();
                }
                close(s, &mut hits, &mut other);
            }
        }
    }
    println!("PHASE ticks");
    for (name, v) in PHASES.iter().zip(phases) {
        println!("  {name}: {}", spread(v))
    }
    println!("  whole turn: {}", spread(turns));
    for (name, s) in [
        "DUELS, health lost per player and turn",
        "LIVE, health lost per player and 5 s",
    ]
    .iter()
    .zip(sums)
    {
        println!("{name}\n  now: {}", spread(s.per_turn));
        for (e, v) in EVERY.iter().zip(s.ruled) {
            println!("  one tick in {e}: {}", spread(v))
        }
        println!(
            "  blasts that hit one player within half a second: {}",
            spread(s.blasts.into_iter().map(u64::from).collect())
        );
        println!(
            "  explosions in a row, ticks from first to last: {}",
            spread(s.rows)
        );
        println!(
            "  of them shorter than a tick of 30 and over its border: {}; {} health counted twice",
            spread(s.split),
            s.split_hp
        );
        for ((kind, cause), [hp, n]) in s.by {
            println!("  {kind}\t{cause}\t{hp} health\t{n} times")
        }
    }
}
