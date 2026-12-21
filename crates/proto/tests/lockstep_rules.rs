//! The reading rule (tech §4.2–§4.3 as ruled by Fable): `Lockstep` reads a log entry only when
//! the sim needs input and has no buffered frames, so a `Ctl` applies at a sim state fixed by log
//! order alone.

use proto::testkit::{FakeRules, FakeSim};
use proto::{Ctl, Frames, Lockstep, LockstepSim, LogEntry};
use sim::{Act, MatchStart, SeatId, SeatStart, TeamId, TickInput, TurnPhase};

fn start(seats: u8) -> MatchStart {
    MatchStart {
        // first_seat(0, n) = seat 0.
        seed: 0,
        config: sim::MatchConfig::duel(),
        level: sim::BlobHash(1),
        seats: (0..seats)
            .map(|i| SeatStart {
                team: TeamId(i),
                artificers: 1,
                spellbook: sim::Tables::minimal().default_spellbook.clone(),
                tombstone: sim::TombstoneMask::SOLID,
                skin: None,
            })
            .collect(),
    }
}

fn input(seat: u8, turn: u32, n: usize, end: bool) -> LogEntry {
    let mut ticks = vec![
        TickInput {
            buttons: 1,
            aim: 7,
            act: None
        };
        n
    ];
    if end {
        ticks.push(TickInput {
            act: Some(Act::EndTurn),
            ..TickInput::default()
        });
    }
    LogEntry::Input {
        seat: SeatId(seat),
        turn,
        frames: Frames::encode(&ticks),
    }
}

fn observer(seats: u8) -> Lockstep<FakeSim> {
    Lockstep::new(
        FakeSim::from_start(&start(seats), FakeRules::default()),
        0,
        Vec::new(),
    )
}

fn run(log: &[LogEntry], seats: u8) -> Lockstep<FakeSim> {
    let mut ls = observer(seats);
    for (i, e) in log.iter().enumerate() {
        ls.on_log(i as u32 + 1, e.clone()).unwrap();
    }
    ls.advance(100_000, &mut Vec::new());
    ls
}

fn hash(ls: &Lockstep<FakeSim>) -> u64 {
    ls.sim().clone().state_hash()
}

/// `Forfeit(s)` read when the sim does not need input from `s` is a no-op: the turn's last
/// frames preceded it in log order.
#[test]
fn late_forfeit_is_a_no_op() {
    let plain = [input(0, 0, 5, true), input(1, 1, 8, false)];
    let with = [
        input(0, 0, 5, true),
        LogEntry::Ctl(Ctl::Forfeit(SeatId(0))),
        input(1, 1, 8, false),
    ];
    let (a, b) = (run(&plain, 2), run(&with, 2));
    assert_eq!(hash(&a), hash(&b));
    assert_eq!(a.hash_trail(), b.hash_trail());
    assert_eq!(a.sim().tick_count(), b.sim().tick_count());
    // A timely forfeit (while seat 0 still needs input) does end the turn early: after 3
    // frames, and the 5 that follow are discarded.
    let timely = [
        input(0, 0, 3, false),
        LogEntry::Ctl(Ctl::Forfeit(SeatId(0))),
        input(0, 0, 5, true),
        input(1, 1, 8, false),
    ];
    let c = run(&timely, 2);
    assert_ne!(hash(&a), hash(&c));
    let ended_early = [input(0, 0, 3, true), input(1, 1, 8, false)];
    assert_eq!(hash(&c), hash(&run(&ended_early, 2)));
}

/// A `Ctl` logged during a non-interactive phase applies at the first interactive tick that
/// follows, whenever it arrives.
#[test]
fn ctl_during_free_run_applies_at_next_interactive_tick() {
    let concede = LogEntry::Ctl(Ctl::Concede(SeatId(2)));
    let full = [input(0, 0, 5, true), concede.clone(), input(1, 1, 8, false)];
    // Early: everything known before simulating.
    let early = run(&full, 3);
    // Late: the Concede arrives while the sim free-runs TurnResolve, and later still.
    for stop_at in [TurnPhase::TurnResolve, TurnPhase::TurnIntro] {
        let mut ls = observer(3);
        ls.on_log(1, full[0].clone()).unwrap();
        let mut guard = 0;
        while ls.sim().phase() != stop_at && guard < 10_000 {
            ls.advance(1, &mut Vec::new());
            guard += 1;
        }
        assert_eq!(ls.sim().phase(), stop_at);
        ls.on_log(2, full[1].clone()).unwrap();
        ls.on_log(3, full[2].clone()).unwrap();
        ls.advance(100_000, &mut Vec::new());
        assert_eq!(hash(&ls), hash(&early));
        assert_eq!(ls.hash_trail(), early.hash_trail());
    }
    // Turn 0's boundary hash was taken before the Concede applied...
    let without = run(&[input(0, 0, 5, true), input(1, 1, 8, false)], 3);
    assert_eq!(early.hash_trail()[0], without.hash_trail()[0]);
    // ...and it did apply before turn 1 went on.
    assert_ne!(hash(&early), hash(&without));
}

/// tech §4.3 (Fable's ruling): `SeatLeft`/`Concede` call `remove_seat` and nothing else. The
/// sim ends the removed active seat's phase itself; no `EndTurn` is fed (unlike `Forfeit`).
#[test]
fn seat_left_feeds_no_end_turn() {
    let left = [
        input(0, 0, 3, false),
        LogEntry::Ctl(Ctl::SeatLeft(SeatId(0))),
        input(1, 1, 8, false),
    ];
    let forfeit_then_left = [
        input(0, 0, 3, false),
        LogEntry::Ctl(Ctl::Forfeit(SeatId(0))),
        LogEntry::Ctl(Ctl::SeatLeft(SeatId(0))),
        input(1, 1, 8, false),
    ];
    let (a, b) = (run(&left, 3), run(&forfeit_then_left, 3));
    // Both end the turn after one more tick, but only the forfeit folds an EndTurn input.
    assert_eq!(a.sim().tick_count(), b.sim().tick_count());
    assert_eq!(a.turn(), 1);
    assert_ne!(hash(&a), hash(&b));
}

/// With at most one team left, `Action` ends at once whoever's turn it is: a duel where the
/// waiting seat leaves shows the result without the active seat ending its turn.
#[test]
fn removal_leaving_one_team_ends_action_at_once() {
    let ls = run(
        &[
            input(0, 0, 3, false),
            LogEntry::Ctl(Ctl::Concede(SeatId(1))),
        ],
        2,
    );
    assert_eq!(ls.outcome(), Some(sim::Outcome::Win(TeamId(0))));
    assert!(ls.caught_up());
}

/// A leader can run through Resolve while the last input is still in
/// flight. Its local draw is provisional. A competing control entry
/// can still make this a win for the other peer.
#[test]
fn a_predicted_finish_waits_for_the_log_before_publishing_a_result() {
    use sim::{Needs, Outcome};

    let rules = FakeRules {
        turn_limit: 1,
        ..FakeRules::default()
    };
    let world = FakeSim::from_start(&start(2), rules);
    for (entry, expected) in [
        (input(0, 0, 0, true), Outcome::Draw),
        (
            LogEntry::Ctl(Ctl::Concede(SeatId(1))),
            Outcome::Win(TeamId(0)),
        ),
    ] {
        let mut leader = Lockstep::new(world.clone(), 0, vec![SeatId(0)]);
        let mut guest = Lockstep::new(world.clone(), 0, Vec::new());
        let mut events = Vec::new();
        leader.advance(100, &mut events);
        assert!(leader.push_local(
            TickInput {
                act: Some(Act::EndTurn),
                ..Default::default()
            },
            &mut events
        ));
        leader.advance(100, &mut events);
        assert!(leader.is_speculating());
        assert_eq!(leader.sim().needs(), Needs::Finished(Outcome::Draw));
        assert_eq!(leader.outcome(), None, "a draw can still be rolled back");
        assert!(leader.hash_trail().is_empty());

        for peer in [&mut leader, &mut guest] {
            peer.on_log(1, entry.clone()).unwrap();
            peer.advance(100, &mut events);
            assert_eq!(peer.outcome(), Some(expected));
            assert_eq!(peer.hash_trail().len(), 1);
            assert!(!peer.is_speculating());
        }
        assert_eq!(leader.hash_trail(), guest.hash_trail());
        assert_eq!(leader.sim().tick_count(), guest.sim().tick_count());
    }
}
