//! What the Storm or the lava does to a player is the Storm's or nobody's: never self-damage, and never an award.
use super::*;
use sim::{Calamity, DamageCause, DamageKind, tables::StatusKind};

const AT: sim::Px = sim::Px { x: 100, y: 100 };
const ME: ArtificerId = ArtificerId(0);
const OWNERS: [Option<usize>; 2] = [Some(0), Some(1)];
const BURNING: u8 = StatusKind::Burning as u8;

fn hurt(amount: u16, cause: DamageCause, by: Option<SeatId>) -> SimEvent {
    SimEvent::Damage {
        artificer: ME,
        amount,
        kind: DamageKind::Burn,
        at: AT,
        cause,
        by,
        ticked: true,
    }
}

fn begins(seat: u8) -> SimEvent {
    SimEvent::TurnBegan {
        seat: SeatId(seat),
        artificer: ArtificerId(seat),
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

fn aflame() -> SimEvent {
    SimEvent::StatusApplied {
        artificer: ME,
        status: BURNING,
    }
}

fn burns(amount: u16) -> SimEvent {
    hurt(amount, DamageCause::Status { stain: BURNING }, None)
}

fn falls_out() -> SimEvent {
    SimEvent::RingOut {
        artificer: ME,
        at: AT,
    }
}

/// Each tick's events, in a match whose finale is at work.
fn score(live: bool, ticks: &[(u32, Vec<SimEvent>)]) -> Scorecard {
    let mut m = test_match(&["Player", "Easy Bot"], 120);
    m.live = live;
    m.finale = true;
    if live {
        m.turn_seat = None;
    }
    for (tick, events) in ticks {
        apply_match_events(&mut m, events, &OWNERS, None, *tick);
    }
    m
}

/// "Own Worst Enemy, 38 self-damage" in a match without a single cast.
#[test]
fn a_burn_from_the_storm_is_nobodys_even_after_ones_own_cast() {
    let storm = || hurt(5, DamageCause::Storm, None);
    for (what, ticks) in [
        (
            "nobody cast",
            vec![
                (10, vec![begins(0)]),
                (20, vec![aflame(), storm()]),
                (50, vec![burns(38)]),
            ],
        ),
        (
            "the rain set fire to a player who had cast",
            vec![
                (10, vec![begins(0), casts(0)]),
                (20, vec![aflame(), storm()]),
                (50, vec![burns(38)]),
            ],
        ),
        (
            "it began in the turn of somebody who passed",
            vec![
                (10, vec![begins(1)]),
                (20, vec![aflame()]),
                (600, vec![begins(0), casts(0)]),
                (630, vec![burns(38)]),
            ],
        ),
        (
            "a pool, in the turn of somebody who passed",
            vec![
                (10, vec![begins(1)]),
                (
                    20,
                    vec![hurt(
                        38,
                        DamageCause::Contact {
                            mat: sim::MatId(18),
                        },
                        None,
                    )],
                ),
            ],
        ),
    ] {
        let m = score(false, &ticks);
        assert_eq!(m.stats, [RowStats::default(); 2], "{what}");
        let told = highlight(&rows_of(&m, 700), &[]);
        assert!(told.starts_with("Cold Feet"), "{what}: {told}");
    }
}

#[test]
fn a_burn_from_a_spell_still_counts_in_the_finale() {
    let own = score(
        false,
        &[
            (10, vec![begins(0), casts(0)]),
            (20, vec![aflame()]),
            (50, vec![burns(38)]),
        ],
    );
    assert_eq!((own.stats[0].self_dmg, own.stats[1].env), (38, 0));
    assert!(highlight(&rows_of(&own, 700), &[]).contains("38 self-damage"));
    // The fire of a rival's spell burns on in one's own turn.
    let rival = score(
        false,
        &[
            (10, vec![begins(1), casts(1)]),
            (20, vec![aflame()]),
            (600, vec![begins(0), casts(0)]),
            (630, vec![burns(38)]),
        ],
    );
    assert_eq!((rival.stats[0].self_dmg, rival.stats[1].env), (0, 38));
}

/// Usurp: the Storm ate the floor, and the fall was "120 self-damage".
#[test]
fn a_fall_through_a_floor_that_the_finale_took_is_nobodys() {
    for live in [true, false] {
        let begin = if live { vec![] } else { vec![begins(0)] };
        let m = score(live, &[(10, begin), (400, vec![falls_out()])]);
        assert_eq!(m.stats[0].self_dmg, 0, "live {live}");
        assert_eq!(m.stats[0].out_at, Some(400));
        assert_eq!((m.stats[1].env, m.stats[1].kos), (0, 0), "live {live}");
        // Blown over the edge by one's own spell is still one's own.
        let own = || hurt(20, DamageCause::Blast, Some(SeatId(0)));
        let begin = if live {
            vec![casts(0), own()]
        } else {
            vec![begins(0), casts(0), own()]
        };
        let soon = score(live, &[(10, begin), (100, vec![falls_out()])]);
        assert_eq!(soon.stats[0].self_dmg, 120, "live {live}");
    }
    // The bot only passed. That wins it nothing either.
    let m = score(false, &[(10, vec![begins(1)]), (20, vec![falls_out()])]);
    assert_eq!(m.stats[1], RowStats::default());
    // Before the finale a fall without a rival's hit stays one's own.
    let mut m = test_match(&["Player", "Easy Bot"], 120);
    m.live = true;
    apply_match_events(&mut m, &[falls_out()], &OWNERS, None, 400);
    assert_eq!(m.stats[0].self_dmg, 120);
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
        }
        assert!(left_behind > 0, "{calamity:?} left nothing to get wrong");
    }
}
