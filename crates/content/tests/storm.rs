//! The first prototype lost whole weather bands on arenas with a solid ceiling.
use sim::{Calamity, MatId, MatchInit, MatchMode, Sim, TickInput};
use std::sync::Arc;

#[test]
fn storm_inside_a_sealed_arena_replays_and_ends_even_with_idle_seats() {
    let tables =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let mut init = MatchInit::duel(771, &tables);
    init.config.hp = 5000;
    init.config.phase_ticks.action = None;
    init.config.sudden_death.calamity = Some(Calamity::AlchemicalStorm);
    init.config.sudden_death.start_round = 1;
    let w = usize::from(init.level.w);
    init.level.cells[..w * 3].fill(MatId(1));
    for mode in [MatchMode::Duel, MatchMode::Live] {
        init.config.mode = mode;
        let mut sim = Sim::new(tables.clone(), &init).unwrap();
        let mut events = vec![];
        let idle = [TickInput::default(); 2];
        for _ in 0..50000 {
            events.clear();
            if mode == MatchMode::Live {
                sim.tick_multi(&idle, &mut events)
            } else {
                sim.tick(
                    if sim.turn().round > 1 {
                        TickInput {
                            act: Some(sim::Act::EndTurn),
                            ..Default::default()
                        }
                    } else {
                        idle[0]
                    },
                    &mut events,
                )
            }
            assert_eq!(sim.lava_tide_px(), 0);
            match sim.storm_ticks() {
                Some(181) if !sim.world_stands() => {
                    assert!(sim.cells()[3 * w..8 * w].iter().any(|c| c.mat == MatId(17)))
                }
                Some(601) => assert!(sim.cells().iter().any(|c| c.mat == MatId(16))),
                Some(1111) => {
                    let mut copy = Sim::restore(tables.clone(), &sim.snapshot()).unwrap();
                    let mut next = sim.clone();
                    for _ in 0..60 {
                        next.tick_multi(&idle, &mut vec![]);
                        copy.tick_multi(&idle, &mut vec![]);
                    }
                    assert_eq!(next.state_hash(), copy.state_hash());
                }
                _ => {}
            }
            if sim.turn().outcome.is_some() {
                break;
            }
        }
        assert!(sim.storm_ticks().is_some_and(|age| age >= Sim::STORM_HEAT));
        assert!(sim.turn().outcome.is_some());
    }
}

#[test]
fn storm_waits_for_every_seat_and_aiming_does_not_charge_a_strike() {
    use sim::{Act, Needs, SeatId, TurnPhase};
    let tables =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let mut init = MatchInit::duel(77, &tables);
    init.config.hp = 50000;
    init.config.sudden_death.calamity = Some(Calamity::AlchemicalStorm);
    init.config.sudden_death.start_round = 3;
    let mut sim = Sim::new(tables, &init).unwrap();
    let mut seen = [0u8; 6];
    let mut events = vec![];
    for _ in 0..16000 {
        let t = sim.turn();
        if t.round >= 6 {
            break;
        }
        let aim = t.phase == TurnPhase::Action;
        if aim && let Needs::Input(SeatId(s)) = sim.needs() {
            seen[usize::from(t.round)] |= 1 << s;
            let expect = match t.round {
                1 => None,
                2 => Some(0),
                r => Some(Sim::STORM_WARNING + (r - 3) * Sim::STORM_BAND),
            };
            assert_eq!(sim.storm_ticks(), expect);
            if t.round >= 4 {
                let beat = 4 * (t.round - 3);
                assert_ne!(sim.storm_lane(beat) < 256, sim.storm_lane(beat + 1) < 256);
            }
            if t.ticks_in_phase == 0 {
                for _ in 0..150 {
                    events.clear();
                    sim.tick(TickInput::default(), &mut events);
                    assert_eq!(sim.storm_ticks(), expect);
                    assert!(sim.stats().storm_cue.is_none());
                    assert!(!events.iter().any(|e| matches!(
                        e,
                        sim::SimEvent::Damage {
                            cause: sim::DamageCause::Storm,
                            ..
                        }
                    )));
                }
            }
        }
        events.clear();
        sim.tick(
            TickInput {
                act: aim.then_some(Act::EndTurn),
                ..Default::default()
            },
            &mut events,
        );
    }
    assert_eq!(seen, [0, 3, 3, 3, 3, 3]);
}

#[test]
fn storm_content_rejects_an_unbounded_or_missing_rule() {
    let mut set = content::load(&content::builtin::files()).unwrap();
    let Some(content::schema::CalamityDef::AlchemicalStorm { rain_period, .. }) =
        set.calamities.last_mut()
    else {
        panic!("weather missing")
    };
    *rain_period = 0;
    assert!(content::compile(&set).is_err());
}

#[test]
fn storm_bolt_in_oil_sets_off_a_powder_chain() {
    use sim::{SimEvent, StormCue};
    let tables =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let mut init = MatchInit::duel(4, &tables);
    init.config.mode = MatchMode::Live;
    init.config.hp = 5000;
    init.config.sudden_death.calamity = Some(Calamity::AlchemicalStorm);
    let mut sim = Sim::new(tables.clone(), &init).unwrap();
    let mut events = Vec::new();
    let idle = [TickInput::default(); 2];
    let strike = Sim::STORM_WARNING + Sim::STORM_BAND + 90;
    for _ in 0..sim.live_sudden_death_in().unwrap() + 1 + u32::from(strike) {
        events.clear();
        sim.tick_multi(&idle, &mut events);
    }
    assert_eq!(sim.storm_ticks(), Some(strike));
    let (w, h) = sim.size();
    let x = sim.storm_lane(4);
    let p = sim.storm_props().unwrap();
    assert!(sim.cells().iter().any(|c| c.mat == p.oil));
    // An uninterrupted shot at a packed horizontal fuse below the rain.
    for i in x.saturating_sub(24)..=x.saturating_add(24).min(w - 1) {
        for y in 0..h - 1 {
            sim.paint_cell(i, y, if y >= h - 8 { MatId(10) } else { MatId::AIR });
        }
    }
    events.clear();
    sim.tick_multi(&idle, &mut events);
    assert_eq!(sim.stats().storm_cue, Some(StormCue::Lightning));
    let mut copy = Sim::restore(tables, &sim.snapshot()).unwrap();
    let mut count = 0;
    for _ in 0..60 {
        let mut replay = vec![];
        events.clear();
        sim.tick_multi(&idle, &mut events);
        copy.tick_multi(&idle, &mut replay);
        assert_eq!(events, replay);
        count += events
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { .. }))
            .count();
    }
    assert!(count >= 2, "only {count} powder blasts");
    assert_eq!(sim.state_hash(), copy.state_hash());
}
