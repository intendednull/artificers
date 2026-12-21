//! Lava can drain through the gaps in Gallows Bridges. Without a terminal
//! rule the four idle players can spend forever on the same fallback ledge.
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
const FINAL: u32 = 12 * 60;

#[test]
fn gallows_fallback_cannot_outlive_a_full_lava_tide() {
    let mut sim = gallows(true);
    let mut events = vec![];
    let idle = [TickInput::default(); 4];
    for _ in 0..FULL {
        assert_eq!(sim.live_final_ticks(), None);
        events.clear();
        sim.tick_multi(&idle, &mut events);
        assert_eq!(sim.turn().outcome, None);
    }
    assert_eq!(sim.live_final_ticks(), Some(FINAL));
    let mut restored = Sim::restore(sim.tables().clone(), &sim.snapshot()).unwrap();
    let mut replay = vec![];
    for ticks in (1..=FINAL).rev() {
        assert_eq!(sim.live_final_ticks(), Some(ticks));
        assert_eq!(restored.live_final_ticks(), Some(ticks));
        events.clear();
        replay.clear();
        sim.tick_multi(&idle, &mut events);
        restored.tick_multi(&idle, &mut replay);
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SimEvent::SuddenDeath { .. }))
        );
        assert_eq!(events, replay);
        if ticks % 60 == 1 {
            assert_eq!(sim.state_hash(), restored.state_hash());
        }
    }
    assert_eq!(sim.live_final_ticks(), None);
    let outcome = sim.turn().outcome.unwrap();
    assert_eq!(outcome, sim::Outcome::Draw);
    let score = sim.live_tide_score().expect("several teams still playing");
    assert!(score.0 > 0);
    assert_eq!(
        Sim::restore(sim.tables().clone(), &sim.snapshot())
            .unwrap()
            .live_tide_score(),
        Some(score)
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e,SimEvent::MatchEnded {outcome:o} if *o==outcome))
            .count(),
        1
    );
    assert_eq!(sim.tick_count(), FULL + FINAL);
}

#[test]
fn a_disabled_tide_never_starts_a_final_countdown() {
    let mut sim = gallows(false);
    let mut out = vec![];
    for _ in 0..FULL + FINAL + 60 {
        out.clear();
        sim.tick_multi(&[TickInput::default(); 4], &mut out);
        assert_eq!(sim.live_final_ticks(), None);
        assert_eq!(sim.turn().outcome, None);
    }
}
