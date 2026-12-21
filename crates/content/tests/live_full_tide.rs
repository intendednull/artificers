//! The four idle players on Gallows Bridges once survived 450 seconds on
//! a dry ledge after the last rise. Require real damage and actual elimination.
use sim::{MatchInit, MatchMode, Sim, SimEvent, TeamId, TickInput, WindPreset};
use std::sync::Arc;

fn gallows(sudden_death: bool) -> Sim {
    let tables =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let mut init = MatchInit::duel(17, &tables);
    init.level = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(id, _)| *id == "gallows_bridges")
        .unwrap()
        .1
        .to_sim();
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    if !sudden_death {
        init.config.sudden_death.calamity = None;
    }
    init.seats.resize(4, init.seats[0].clone());
    for (i, s) in init.seats.iter_mut().enumerate() {
        s.team = TeamId(i as u8);
    }
    Sim::new(tables, &init).unwrap()
}

const FULL: u32 = 90 * 60 + 35 * 180 + 30 + 1;
const LIMIT: u32 = 46 * sim::TICKS_PER_SECOND;

#[test]
fn gallows_fallback_cannot_outlive_a_full_lava_tide() {
    let mut game = gallows(true);
    let mut events = vec![];
    let idle = [TickInput::default(); 4];
    for _ in 0..FULL {
        assert!(!game.full_lava_tide());
        events.clear();
        game.tick_multi(&idle, &mut events);
        assert!(game.turn().outcome.is_none());
    }
    assert!(game.full_lava_tide());
    let mut restored = Sim::restore(game.tables().clone(), &game.snapshot()).unwrap();
    let mut replay = vec![];
    let mut hits = [0; 4];
    let mut elapsed = 0;
    while game.turn().outcome.is_none() && elapsed < LIMIT {
        elapsed += 1;
        events.clear();
        replay.clear();
        game.tick_multi(&idle, &mut events);
        restored.tick_multi(&idle, &mut replay);
        assert_eq!(events, replay);
        for event in &events {
            match event {
                SimEvent::SuddenDeath { .. } => panic!("no new rise after the last row"),
                SimEvent::Damage {
                    artificer,
                    amount,
                    cause: sim::DamageCause::Tide,
                    kind: sim::DamageKind::Burn,
                    by: None,
                    ..
                } if *amount > 0 => {
                    hits[usize::from(artificer.0)] += 1;
                }
                _ => {}
            }
        }
        if elapsed.is_multiple_of(30) {
            assert_eq!(game.state_hash(), restored.state_hash());
        }
    }
    eprintln!(
        "Gallows full={FULL}, elapsed={elapsed}, hits={hits:?}, result={:?}",
        game.turn().outcome
    );
    assert!(hits.iter().all(|&n| n > 0));
    let mut survivors: Vec<_> = game
        .artificers()
        .into_iter()
        .filter(|a| game.live_life(a.id).unwrap().lives > 0)
        .map(|a| a.team)
        .collect();
    survivors.sort_unstable_by_key(|t| t.0);
    survivors.dedup();
    let expected = match survivors.as_slice() {
        [] => sim::Outcome::Draw,
        [team] => sim::Outcome::Win(*team),
        _ => panic!("surviving rivals at the end"),
    };
    assert_eq!(game.turn().outcome, Some(expected));
    assert!(game.tick_count() < 450 * sim::TICKS_PER_SECOND);
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, SimEvent::MatchEnded { .. }))
            .count(),
        1
    );
    assert_eq!(game.state_hash(), restored.state_hash());
}

#[test]
fn disabling_the_tide_keeps_the_same_arena_playable_beyond_450_seconds() {
    let mut game = gallows(false);
    let mut out = vec![];
    for _ in 0..450 * sim::TICKS_PER_SECOND {
        out.clear();
        game.tick_multi(&[TickInput::default(); 4], &mut out);
        assert!(!game.full_lava_tide() && !game.turn().sudden_death);
        assert!(game.turn().outcome.is_none());
        assert!(!out.iter().any(|e| matches!(
            e,
            SimEvent::SuddenDeath { .. }
                | SimEvent::Damage {
                    cause: sim::DamageCause::Tide,
                    ..
                }
        )));
    }
}
