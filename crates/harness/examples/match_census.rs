//! Landings, launches and self-harm in ordinary bot matches.
//!
//! ```sh
//! cargo run --release -p harness --example match_census [matches per map] [live|both] [first match]
//! ```
//! Every shipped map gets as many turn-based duels and four-player Live Trials (90 s). Run it
//! before and after a movement or launch change and compare. Same seeds, same matches.
use std::collections::BTreeMap;

use agent::BotKind::{Easy, Tactical};
use harness::play::{MatchSpec, SeatKind, run};
use sim::{ArtificerView, DamageCause, SeatId, Sim, SimEvent};

#[derive(Default, Debug, Clone)]
struct Census {
    matches: u32,
    minutes: f64,
    /// Falls that ended on ground, and those without a `Landed`.
    landings: u32,
    unnoticed: u32,
    /// The same, for falls of more than 70 px.
    deep: u32,
    deep_unnoticed: u32,
    /// Those falls by what came before: thrown, a jump, or neither (walked off, out of fuel).
    deep_after: [u32; 3],
    fall_damage: u32,
    /// All damage and what falls did of it; knockouts whose last damage was a fall; ring-outs.
    damage: u32,
    fell_for: u32,
    fall_knockouts: u32,
    ring_outs: u32,
    casts: u32,
    knockouts: u32,
    /// Knockouts whose last damage was one's own, and all damage to oneself.
    self_knockouts: u32,
    self_damage: u32,
    /// Direct hits by one's own spell in flight.
    self_hits: u32,
    rises: Vec<i32>,
}

#[derive(Clone, Copy, Default)]
struct Body {
    was: Option<ArtificerView>,
    /// Highest row since the last support or thrust, and the lowest before that rise.
    top: i32,
    from: i32,
    last_by: Option<SeatId>,
    last_fell: bool,
    /// Since the last support or thrust.
    thrown: bool,
    jumped: bool,
}

impl Census {
    fn see(&mut self, bodies: &mut BTreeMap<u8, Body>, sim: &Sim, events: &[SimEvent]) {
        for e in events {
            match *e {
                SimEvent::Cast { .. } => self.casts += 1,
                SimEvent::Damage {
                    artificer,
                    amount,
                    cause,
                    by,
                    ..
                } => {
                    let own = bodies
                        .get(&artificer.0)
                        .and_then(|b| b.was)
                        .and_then(|w| w.seat);
                    let fell = cause == DamageCause::Fall;
                    self.fall_damage += u32::from(fell);
                    self.damage += u32::from(amount);
                    self.fell_for += u32::from(amount) * u32::from(fell);
                    bodies.entry(artificer.0).or_default().last_fell = fell;
                    if own.is_some() && by == own {
                        self.self_damage += u32::from(amount);
                        self.self_hits += u32::from(cause == DamageCause::Hit);
                    }
                    if by.is_some() {
                        bodies.entry(artificer.0).or_default().last_by = by;
                    }
                }
                SimEvent::Knockout { artificer, .. } => {
                    self.knockouts += 1;
                    let b = bodies.entry(artificer.0).or_default();
                    let own = b.was.and_then(|w| w.seat);
                    self.self_knockouts += u32::from(own.is_some() && b.last_by == own);
                    self.fall_knockouts += u32::from(b.last_fell);
                    *b = Body::default();
                }
                SimEvent::RingOut { .. } => self.ring_outs += 1,
                _ => {}
            }
        }
        for w in sim.artificers() {
            let b = bodies.entry(w.id.0).or_default();
            if !w.alive || w.hp == 0 {
                b.was = None;
                continue;
            }
            let Some(was) = b.was.replace(w) else {
                (b.top, b.from) = (w.pos.y, w.pos.y);
                continue;
            };
            // A kick upwards that is no jump, or more speed sideways than legs give.
            let leaps = w.jumping && !was.jumping;
            // Not on the landing tick: the stop is a change of speed too.
            let kick = was.vy - w.vy >= 300 && !leaps;
            b.thrown |= !w.grounded && (w.vx.abs() >= 400 || kick);
            b.jumped |= w.jumping;
            // Fast enough to be a fall, not a step down.
            if w.grounded && !was.grounded && was.vy >= 256 {
                let seen = events
                    .iter()
                    .any(|e| matches!(e, SimEvent::Landed { artificer, .. } if *artificer == w.id));
                let deep = w.pos.y - b.top > 70;
                self.landings += 1;
                self.unnoticed += u32::from(!seen);
                self.deep += u32::from(deep);
                self.deep_unnoticed += u32::from(deep && !seen);
                let cause = if b.thrown {
                    0
                } else if b.jumped {
                    1
                } else {
                    2
                };
                self.deep_after[cause] += u32::from(deep);
            }
            let blinked = (w.pos.y - was.pos.y).abs() > 14 || (w.pos.x - was.pos.x).abs() > 14;
            if w.grounded || w.hovering || blinked {
                if b.from - b.top >= 8 {
                    self.rises.push(b.from - b.top);
                }
                (b.top, b.from) = (w.pos.y, w.pos.y);
                (b.thrown, b.jumped) = (false, false);
            }
            b.top = b.top.min(w.pos.y);
        }
    }

    fn add(&mut self, o: Census) {
        self.matches += o.matches;
        self.minutes += o.minutes;
        self.landings += o.landings;
        self.unnoticed += o.unnoticed;
        self.deep += o.deep;
        self.deep_unnoticed += o.deep_unnoticed;
        for (sum, n) in self.deep_after.iter_mut().zip(o.deep_after) {
            *sum += n;
        }
        self.fall_damage += o.fall_damage;
        self.damage += o.damage;
        self.fell_for += o.fell_for;
        self.fall_knockouts += o.fall_knockouts;
        self.ring_outs += o.ring_outs;
        self.casts += o.casts;
        self.knockouts += o.knockouts;
        self.self_knockouts += o.self_knockouts;
        self.self_damage += o.self_damage;
        self.self_hits += o.self_hits;
        self.rises.extend(o.rises);
    }

    fn print(&mut self, name: &str) {
        self.rises.sort_unstable();
        let n = self.rises.len();
        let pct = |p: usize| self.rises.get(n * p / 100).or(self.rises.last());
        println!(
            "{name}: {} matches, {:.0} min, {} casts\n  landings {} (unnoticed {}), over 70 px {} (unnoticed {}; after a throw, a jump, neither: {:?}), hurt by {} falls\n  knockouts {} (by oneself {}), damage to oneself {}, own direct hits {}\n  damage {}, by falls {} ({:.1} %); knockouts by falls {} ({:.1} %), ring-outs {}\n  rises without thrust: {n}, p50 {:?}, p99 {:?}, highest {:?}",
            self.matches,
            self.minutes,
            self.casts,
            self.landings,
            self.unnoticed,
            self.deep,
            self.deep_unnoticed,
            self.deep_after,
            self.fall_damage,
            self.knockouts,
            self.self_knockouts,
            self.self_damage,
            self.self_hits,
            self.damage,
            self.fell_for,
            f64::from(self.fell_for) * 100. / f64::from(self.damage.max(1)),
            self.fall_knockouts,
            f64::from(self.fall_knockouts) * 100. / f64::from(self.knockouts.max(1)),
            self.ring_outs,
            pct(50),
            pct(99),
            self.rises.last(),
        );
    }
}

fn play(map: &str, seed: u64, live: bool) -> Census {
    let bot = |i: usize| SeatKind::Bot(if i.is_multiple_of(2) { Tactical } else { Easy });
    let mut spec = MatchSpec::duel(map, seed, bot(0), bot(1));
    if live {
        spec.seats = (0..4).map(bot).collect();
        spec.max_ticks = 90 * 60;
    }
    // The books of the workshop, which is what matches are played with.
    let (tables, books) = harness::play::content().unwrap();
    let books: Vec<_> = (books.iter())
        .filter(|b| sim::workshop_book(&tables, b))
        .map(|b| b.name.clone())
        .collect();
    assert!(books.len() > 1, "workshop books");
    spec.books = (0..spec.seats.len())
        .map(|i| Some(books[(i + seed as usize) % books.len()].clone()))
        .collect();
    let mut census = Census {
        matches: 1,
        ..Census::default()
    };
    let mut bodies = BTreeMap::new();
    let ticks = if live {
        let see = |sim: &Sim, events: &[SimEvent]| {
            census.see(&mut bodies, sim, events);
            true
        };
        harness::live::run_live(&spec, see).unwrap().ticks
    } else {
        let mut last = 0;
        run(&spec, |sim, events, _| {
            census.see(&mut bodies, sim, events);
            last = sim.tick_count();
            true
        })
        .unwrap();
        last
    };
    census.minutes = f64::from(ticks) / 3_600.;
    census
}

fn main() {
    let each: u64 = std::env::args()
        .nth(1)
        .map_or(4, |n| n.parse().expect("a number"));
    let live_only = std::env::args().nth(2).is_some_and(|a| a == "live");
    let first: u64 = std::env::args()
        .nth(3)
        .map_or(0, |n| n.parse().expect("a number"));
    let mut jobs = Vec::new();
    for (map, _) in content::builtin::levels().unwrap() {
        for live in [false, true] {
            if !live && live_only {
                continue;
            }
            jobs.extend((first..first + each).map(|n| (map, 500 + n, live)));
        }
    }
    // Three unless `CI_JOBS` says otherwise.
    let at_once = std::env::var("CI_JOBS").ok();
    let jobs_at_once = at_once.and_then(|n| n.parse().ok()).unwrap_or(3);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut all = [Census::default(), Census::default()];
    std::thread::scope(|s| {
        let work = || {
            let mut mine = [Census::default(), Census::default()];
            while let Some(&(map, seed, live)) =
                jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
            {
                mine[usize::from(live)].add(play(map, seed, live));
            }
            mine
        };
        let threads: Vec<_> = (0..jobs_at_once).map(|_| s.spawn(work)).collect();
        for t in threads {
            for (sum, part) in all.iter_mut().zip(t.join().unwrap()) {
                sum.add(part);
            }
        }
    });
    let [mut duel, mut live] = all;
    duel.print("Turn-based duels");
    live.print("Live Trials");
}
