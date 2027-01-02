//! In the finale harm without an owner counts for anybody only if a spell was cast: whoever walks, passes or stands
//! still neither hurts themselves nor earns a knockout by the weather.
use super::*;
use sim::{Calamity, DamageCause, DamageKind, tables::StatusKind};

const AT: sim::Px = sim::Px { x: 100, y: 100 };
const ME: ArtificerId = ArtificerId(0);

fn burns(amount: u16, cause: DamageCause) -> SimEvent {
    SimEvent::Damage {
        artificer: ME,
        amount,
        kind: DamageKind::Burn,
        at: AT,
        cause,
        by: None,
        ticked: true,
    }
}

fn casts(seat: u8) -> SimEvent {
    SimEvent::Cast {
        artificer: ArtificerId(seat),
        slot: 0,
        aim: 0,
        power: 80,
    }
}

/// What both players have after the events, at the end of `seat`'s turn.
fn score(finale: bool, live: bool, seat: u8, events: &[(u32, Vec<SimEvent>)]) -> Scorecard {
    let mut m = test_match(&["Player", "Easy Bot"], 120);
    (m.finale, m.live) = (finale, live);
    let begins = SimEvent::TurnBegan {
        seat: SeatId(seat),
        artificer: ArtificerId(seat),
    };
    let owners = [Some(0), Some(1)];
    if !live {
        apply_match_events(&mut m, &[begins], &owners, None, 0);
    }
    for (tick, events) in events {
        apply_match_events(&mut m, events, &owners, None, *tick);
    }
    m
}

#[test]
fn harm_of_the_finale_needs_a_cast_in_that_turn() {
    let stain = StatusKind::Burning as u8;
    let pool = DamageCause::Contact {
        mat: sim::MatId(17),
    };
    let fatal = |cause| {
        let down = SimEvent::Knockout {
            artificer: ME,
            at: AT,
        };
        vec![
            (50, vec![burns(38, cause)]),
            (80, vec![burns(82, cause), down]),
        ]
    };
    let out = vec![(
        50,
        vec![SimEvent::RingOut {
            artificer: ME,
            at: AT,
        }],
    )];
    for (what, harm) in [
        ("a burn", fatal(DamageCause::Status { stain })),
        ("a pool", fatal(pool)),
        ("the lava", fatal(DamageCause::Tide)),
        ("a hard landing", fatal(DamageCause::Fall)),
        ("a hole in the floor", out),
    ] {
        for seat in [0, 1] {
            let at = format!("{what} in the turn of {seat}");
            let idle = score(true, false, seat, &harm);
            for row in &idle.stats {
                assert_eq!((row.env, row.self_dmg, row.kos), (0, 0, 0), "{at}");
            }
            assert!(idle.stats[0].out_at.is_some(), "{at}");
            assert!(highlight(&rows_of(&idle, 90), &[]).starts_with("Cold Feet"));
            // With a cast it counts as before the finale, one's own burning spell included.
            let cast = [vec![(10, vec![casts(seat)])], harm.clone()].concat();
            let (finale, before) = (
                score(true, false, seat, &cast),
                score(false, false, seat, &cast),
            );
            assert_eq!(finale.stats, before.stats, "{at}");
            let counted = [finale.stats[0].self_dmg, finale.stats[1].env];
            assert_eq!(counted[usize::from(seat)], 120, "{at}");
            assert_eq!(finale.stats[1].kos, seat, "{at}");
            // And before the finale nobody needs a cast.
            let before = score(false, false, seat, &harm);
            let counted = [before.stats[0].self_dmg, before.stats[1].env];
            assert_eq!(counted[usize::from(seat)], 120, "{at}");
        }
    }
}

/// Usurp: the Storm ate the floor, and the fall was "120 self-damage".
#[test]
fn a_fall_in_a_live_finale_is_ones_own_only_after_a_cast() {
    let out = |tick| {
        vec![(
            tick,
            vec![SimEvent::RingOut {
                artificer: ME,
                at: AT,
            }],
        )]
    };
    let window = sim::KNOCKOUT_CREDIT_TICKS;
    for (finale, cast, tick, own) in [
        (true, None, 400, 0),
        (true, Some(1), 20, 0),
        (true, Some(0), 10 + window, 120),
        (true, Some(0), 11 + window, 0),
        (false, None, 400, 120),
    ] {
        let begun = cast.map(|seat| (10, vec![casts(seat)]));
        let events: Vec<_> = begun.into_iter().chain(out(tick)).collect();
        let m = score(finale, true, 0, &events);
        let what = format!("finale {finale}, cast by {cast:?}, out at {tick}");
        assert_eq!(m.stats[0].self_dmg, own, "{what}");
        assert_eq!((m.stats[1].env, m.stats[1].kos), (0, 0), "{what}");
    }
}

/// Real matches in turns in which everybody passes until the finale has decided.
#[test]
fn a_match_without_a_cast_has_no_self_damage_and_no_award() {
    let tables = real_catalog().tables.clone();
    let book = content::starter::books(&tables).unwrap()[0].0.clone();
    for calamity in [Calamity::AlchemicalStorm, Calamity::LavaTide] {
        // What used to count for somebody.
        let mut left_behind = 0;
        for map in ["gallows_bridges", "powder_mill"] {
            let (_, level) = built_in_maps().iter().find(|(id, _)| *id == map).unwrap();
            let seats = [0, 1].map(|team| content::LocalSeat {
                team: sim::TeamId(team),
                spellbook: book.clone(),
                skin: None,
            });
            let mut config = sim::MatchConfig::duel();
            config.sudden_death.calamity = Some(calamity);
            config.sudden_death.start_round = 2;
            let (start, blobs) = content::local_start(11, config, level, &seats).unwrap();
            let init = content::resolve(&start, &blobs, &tables).unwrap();
            let mut world = Sim::new(tables.clone(), &init).unwrap();
            let teams = vec![sim::TeamId(0), sim::TeamId(1)];
            let (mut score, owners) = Scorecard::new(&world, teams);
            let mut events = Vec::new();
            let pass = TickInput {
                act: Some(sim::Act::EndTurn),
                ..TickInput::default()
            };
            while !matches!(world.needs(), sim::Needs::Finished(_)) {
                assert!(world.tick_count() < 60 * 60 * 10, "{map}: no end");
                let input = match world.turn().phase {
                    sim::TurnPhase::Action => pass,
                    _ => TickInput::default(),
                };
                events.clear();
                world.tick(input, &mut events);
                left_behind += (events.iter())
                    .filter(|e| match e {
                        SimEvent::RingOut { .. } => true,
                        SimEvent::Damage {
                            by: None, cause, ..
                        } => *cause != DamageCause::Storm && !score.full_tide,
                        _ => false,
                    })
                    .count();
                let active = world.turn().active_seat.map(|s| usize::from(s.0));
                score.record_tick(&world, &events, &owners, active);
            }
            for row in &score.stats {
                let counted = (row.dealt, row.env, row.self_dmg, row.kos);
                assert_eq!(counted, (0, 0, 0, 0), "{map}, {calamity:?}");
            }
            assert!(highlight(&rows_of(&score, 0), &[]).starts_with("Cold Feet"));
            assert_eq!(score.last_cast.last(), None, "nobody cast");
        }
        assert!(left_behind > 0, "{calamity:?} left nothing to get wrong");
    }
}
