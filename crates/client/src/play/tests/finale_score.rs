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
    m.claims.finale = true;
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

fn hit(by: u8, amount: u16) -> SimEvent {
    hurt(amount, DamageCause::Hit, Some(SeatId(by)))
}

fn stained(status: StatusKind, gauge: u8) -> SimEvent {
    SimEvent::StainChanged {
        artificer: ME,
        stain: status as u8,
        gauge,
    }
}

fn down() -> SimEvent {
    SimEvent::Knockout {
        artificer: ME,
        at: AT,
    }
}

/// A spell that hit or stained somebody keeps what follows from it, whatever else touched them.
#[test]
fn what_follows_from_a_spell_is_its_casters_in_the_finale() {
    let graze = |cause| hurt(3, cause, None);
    let corroding = StatusKind::Corroding as u8;
    let corrodes = |n| hurt(n, DamageCause::Status { stain: corroding }, None);
    for graze in [
        vec![],
        vec![graze(DamageCause::Storm)],
        vec![graze(DamageCause::Tide)],
    ] {
        for by in [0, 1] {
            // The spell burns somebody who stood in the rain or the lava a moment ago, and that kills them.
            let what = format!("by {by} after {graze:?}");
            let spell = [vec![hit(by, 10), aflame()], graze.clone()].concat();
            let m = score(
                false,
                &[
                    (10, [vec![begins(by), casts(by)], graze.clone()].concat()),
                    (20, spell),
                    (600, vec![begins(0)]),
                    (630, vec![burns(120)]),
                    (640, vec![down()]),
                ],
            );
            // Rain and lava right after one's own hit count for nobody and for the spell, in this order.
            let (me, bot) = (&m.stats[0], &m.stats[1]);
            assert_eq!((me.kos, bot.kos), (0, by), "{what}");
            if by == 1 {
                assert_eq!(me.self_dmg, 0, "{what}");
                assert!(bot.dealt == 10 && bot.env >= 100, "{what}: {bot:?}");
            } else {
                assert_eq!((bot.dealt, bot.env), (0, 0), "{what}");
                assert!(me.self_dmg >= 100, "{what}: {me:?}");
            }
        }
    }
    // The rival's acid began the stain. A pool completes it in the victim's next turn.
    let m = score(
        false,
        &[
            (10, vec![begins(1), casts(1), hit(1, 5)]),
            (25, vec![stained(StatusKind::Corroding, 50)]),
            (600, vec![begins(0)]),
            (
                610,
                vec![
                    stained(StatusKind::Corroding, 100),
                    SimEvent::StatusApplied {
                        artificer: ME,
                        status: corroding,
                    },
                ],
            ),
            (640, vec![corrodes(115), down()]),
        ],
    );
    assert_eq!((m.stats[1].env, m.stats[1].kos), (115, 1));
    // Washed off, and later back from the rain.
    let m = score(
        false,
        &[
            (10, vec![begins(1), casts(1), hit(1, 5)]),
            (20, vec![stained(StatusKind::Corroding, 100)]),
            (100, vec![stained(StatusKind::Corroding, 0)]),
            (200, vec![stained(StatusKind::Corroding, 100)]),
            (640, vec![corrodes(20)]),
        ],
    );
    assert_eq!((m.stats[0].self_dmg, m.stats[1].env), (0, 0));
}

/// The knockout is told when the world has come to rest. By then the lava can have begun to rise.
#[test]
fn a_fatal_hit_just_before_the_finale_keeps_its_knockout() {
    let mut m = test_match(&["Player", "Easy Bot"], 120);
    let fatal = [begins(1), casts(1), hit(1, 120)];
    apply_match_events(&mut m, &fatal, &OWNERS, None, 100);
    m.claims.finale = true;
    apply_match_events(&mut m, &[down()], &OWNERS, None, 200);
    assert_eq!((m.stats[1].dealt, m.stats[1].kos), (120, 1));
}

/// The Storm's oil and then its fire took 24, "Own Worst Enemy" after any cast of one's own.
#[test]
fn a_flash_is_whoevers_oil_or_fire_it_was() {
    let flash = || {
        vec![
            hurt(24, DamageCause::Inferno, None),
            stained(StatusKind::Oiled, 0),
            aflame(),
        ]
    };
    let oil = || stained(StatusKind::Oiled, 100);
    let burn = (600, vec![burns(6)]);
    let storms = score(
        false,
        &[
            (10, vec![begins(0), casts(0)]),
            (20, vec![oil()]),
            (90, flash()),
            burn.clone(),
        ],
    );
    assert_eq!(storms.stats, [RowStats::default(); 2]);
    for by in [0, 1] {
        let oiled = vec![
            (10, vec![begins(by), casts(by), hit(by, 1), oil()]),
            (90, flash()),
            burn.clone(),
        ];
        let lit = vec![
            (5, vec![oil()]),
            (10, vec![begins(by), casts(by)]),
            (20, [vec![hit(by, 1)], flash()].concat()),
            burn.clone(),
        ];
        for (what, ticks) in [("oiled", oiled), ("lit", lit)] {
            let m = score(false, &ticks);
            let got = (m.stats[0].self_dmg, m.stats[1].env);
            assert_eq!(
                got,
                if by == 0 { (31, 0) } else { (0, 30) },
                "{what} by {by}"
            );
        }
    }
}

/// The cast log settles the same events by the same rule.
#[test]
fn the_cast_log_gives_the_finales_knockouts_as_the_summary_does() {
    let tables = real_catalog().tables.clone();
    let mut init = sim::MatchInit::duel(42, &tables);
    init.config.sudden_death.calamity = Some(Calamity::LavaTide);
    init.config.sudden_death.start_round = 2;
    let mut world = Sim::new(tables.clone(), &init).unwrap();
    while !finale_at_work(&world) {
        let act = (world.turn().phase == TurnPhase::Action).then_some(Act::EndTurn);
        let input = TickInput {
            act,
            ..TickInput::default()
        };
        world.tick(input, &mut Vec::new());
    }
    let rival = || vec![begins(1), casts(1)];
    let cloud = || hurt(120, DamageCause::Status { stain: BURNING }, None);
    for (what, events, kos) in [
        (
            "the lava, in the turn of somebody who cast elsewhere",
            vec![hurt(120, DamageCause::Tide, None), down()],
            0,
        ),
        ("a cloud of nobody's", vec![cloud(), down()], 0),
        (
            "the Storm",
            vec![hurt(120, DamageCause::Storm, None), down()],
            0,
        ),
        ("a hole in the floor", vec![falls_out()], 0),
        ("the spell", vec![hit(1, 120), down()], 1),
        (
            "the spell's burn",
            vec![hit(1, 9), aflame(), cloud(), down()],
            1,
        ),
        (
            "the spell's burn on top of the Storm",
            vec![
                hurt(1, DamageCause::Storm, None),
                hit(1, 9),
                aflame(),
                cloud(),
                down(),
            ],
            1,
        ),
        (
            "pushed into the lava",
            vec![hit(1, 9), hurt(120, DamageCause::Tide, None), down()],
            1,
        ),
        ("pushed out", vec![hit(1, 9), falls_out()], 1),
        (
            "their own spell",
            vec![hit(0, 9), aflame(), cloud(), down()],
            0,
        ),
    ] {
        let events = [rival(), events].concat();
        let m = score(false, &[(world.tick_count(), events.clone())]);
        assert_eq!(
            (m.stats[0].kos, m.stats[1].kos),
            (0, kos),
            "summary: {what}"
        );
        let books = init.seats.iter().map(|s| s.spellbook.clone()).collect();
        let mut log =
            crate::replay::CastLogRecorder::new(vec![], books, vec![]).with_health(&[120, 120]);
        log.observe(&tables, &world, &events);
        let lines = log.snapshot(&tables);
        let shown: u8 = (lines.iter().filter(|l| l.seat == SeatId(1)))
            .map(|l| l.knockouts)
            .sum();
        assert_eq!(shown, kos, "cast log: {what}: {lines:?}");
    }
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
