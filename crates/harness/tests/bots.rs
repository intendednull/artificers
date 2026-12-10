//! E1: bot-versus-bot matches through `local_start` → `resolve` → `Lockstep` always end (no
//! softlock), replay to the same hash trail, and their controllers never send an input the sim
//! rejects. One test per (map, pairing) so nextest runs them in parallel.

use agent::BotKind::{Easy, Tactical};
use harness::play::{MatchSpec, SeatKind, run};

fn matches(map: &str, p1: SeatKind, p2: SeatKind, seeds: std::ops::Range<u64>) {
    let mut wins = [0u32; 2];
    let mut draws = 0;
    for seed in seeds {
        let spec = MatchSpec::duel(map, seed, p1, p2);
        let r = run(&spec, |sim, _, _| {
            sim.check_actors().expect("INV-5/6/8");
            true
        })
        .unwrap_or_else(|e| panic!("{map} seed {seed}: {e}"));
        let outcome = r
            .outcome
            .unwrap_or_else(|| panic!("{map} seed {seed}: no result after {} ticks", r.ticks));
        match outcome {
            sim::Outcome::Win(t) => wins[usize::from(t.0)] += 1,
            sim::Outcome::Draw => draws += 1,
        }
        assert!(r.replay_matches, "{map} seed {seed}: replay diverged");
        assert_eq!(
            r.trail.len() as u32,
            r.turns,
            "{map} seed {seed}: one hash per turn"
        );
        for (i, s) in r.seats.iter().enumerate() {
            assert_eq!(s.rejected_inputs, 0, "{map} seed {seed} seat {i}: {s:?}");
            assert_eq!(s.failed_steps, 0, "{map} seed {seed} seat {i}: {s:?}");
        }
    }
    eprintln!("{map} {p1:?} vs {p2:?}: wins {wins:?}, draws {draws}");
}

#[test]
fn easy_vs_tactical_drowned_apothecary() {
    matches(
        "drowned_apothecary",
        SeatKind::Bot(Easy),
        SeatKind::Bot(Tactical),
        0..20,
    );
}

#[test]
fn easy_vs_tactical_gallows_bridges() {
    matches(
        "gallows_bridges",
        SeatKind::Bot(Easy),
        SeatKind::Bot(Tactical),
        0..20,
    );
}

#[test]
fn tactical_vs_easy_both_maps() {
    for map in ["drowned_apothecary", "gallows_bridges"] {
        matches(map, SeatKind::Bot(Tactical), SeatKind::Bot(Easy), 100..110);
    }
}

#[test]
fn mirrors_and_passers_terminate() {
    for map in ["drowned_apothecary", "gallows_bridges"] {
        matches(map, SeatKind::Bot(Easy), SeatKind::Bot(Easy), 200..205);
        matches(
            map,
            SeatKind::Bot(Tactical),
            SeatKind::Bot(Tactical),
            300..305,
        );
        // A seat that never casts: the match still ends (sudden death or round limit).
        matches(map, SeatKind::Pass, SeatKind::Bot(Easy), 400..402);
        matches(map, SeatKind::Pass, SeatKind::Pass, 500..501);
    }
}

/// Same spec, same match: bots and controllers are deterministic.
#[test]
fn matches_are_reproducible() {
    let spec = MatchSpec::duel(
        "gallows_bridges",
        9,
        SeatKind::Bot(Tactical),
        SeatKind::Bot(Easy),
    );
    let a = run(&spec, |_, _, _| true).expect("runs");
    let b = run(&spec, |_, _, _| true).expect("runs");
    assert_eq!(a.trail, b.trail);
    assert_eq!(a.events.since(0), b.events.since(0));
    let other = run(&MatchSpec { seed: 10, ..spec }, |_, _, _| true).expect("runs");
    assert_ne!(a.trail, other.trail);
}
