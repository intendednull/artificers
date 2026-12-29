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
