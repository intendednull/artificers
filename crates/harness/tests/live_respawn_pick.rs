//! Live Trial pick-anywhere respawn in whole headless matches (`lives-spec.md` §2, §5; SIM 32).
//! Reactive bots drop in by `Act::Respawn` as soon as their pick window opens. A seat that
//! never picks is placed by the fallback once the window closes.

use agent::BotKind::{Easy, Tactical};
use harness::live::run_live;
use harness::play::{MatchSpec, SeatKind};
use sim::{ArtificerId, SimEvent};

#[test]
fn reactive_bots_pick_every_respawn_and_the_match_ends() {
    for (map, seed) in [("drowned_apothecary", 1), ("gallows_bridges", 2)] {
        let spec = MatchSpec::duel(map, seed, SeatKind::Bot(Easy), SeatKind::Bot(Tactical));
        let mut placed_ok = true;
        let r = run_live(&spec, |sim, events| {
            for e in events {
                if let SimEvent::Respawned { artificer, .. } = *e {
                    // INV-13: standing, inside the grid, with full HP after placement.
                    placed_ok &= sim
                        .artificers()
                        .iter()
                        .find(|w| w.id == artificer)
                        .is_some_and(|w| w.alive && w.hp == w.max_hp);
                    placed_ok &= sim.live_life(artificer).is_some_and(|l| l.down == 0);
                }
            }
            true
        })
        .expect("live trial runs");
        assert!(r.outcome.is_some(), "{map}: the match ends");
        assert!(placed_ok, "{map}: every placement stands with full HP");
        assert!(r.respawns > 0, "{map}: someone respawned");
        assert_eq!(
            r.picked_respawns, r.respawns,
            "{map}: bots pick every respawn"
        );
    }
}

#[test]
fn a_seat_that_never_picks_is_placed_by_the_fallback_after_the_window() {
    let mut waits = Vec::new();
    // Until a match in which the bot knocks them out.
    for seed in 3..13 {
        if waits.is_empty() {
            waits = waits_of_an_idle_seat(seed);
        }
    }
    assert!(
        !waits.is_empty(),
        "the idle seat was knocked out and placed"
    );
    assert!(
        waits
            .iter()
            .all(|&w| w.abs_diff(u32::from(sim::DOWN_TOTAL_TICKS)) <= 1),
        "placed when the 10 s window closes: {waits:?}"
    );
}

fn waits_of_an_idle_seat(seed: u64) -> Vec<u32> {
    let spec = MatchSpec::duel(
        "drowned_apothecary",
        seed,
        SeatKind::Pass,
        SeatKind::Bot(Tactical),
    );
    let mut down_since = None;
    let mut waits = Vec::new();
    let r = run_live(&spec, |sim, events| {
        let idle = ArtificerId(
            sim.artificers()
                .iter()
                .find(|w| w.seat == Some(sim::SeatId(0)))
                .unwrap()
                .id
                .0,
        );
        for e in events {
            match *e {
                SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. }
                    if artificer == idle =>
                {
                    down_since = Some(sim.tick_count());
                }
                SimEvent::Respawned {
                    artificer,
                    fallback,
                    ..
                } if artificer == idle => {
                    assert!(fallback, "an idle seat is placed by the fallback");
                    waits.push(sim.tick_count() - down_since.take().unwrap());
                }
                _ => {}
            }
        }
        true
    })
    .expect("live trial runs");
    assert!(r.outcome.is_some());
    waits
}
