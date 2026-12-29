//! Native control for weather frame captures. The browser probe includes the
//! same function. Compare every second and the last frame, without goldens.
use sim::{Act, Calamity, LiveRules, MatchInit, MatchMode, Sim, TickInput};
use std::sync::Arc;

pub fn trail() -> Vec<String> {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let mut result = Vec::new();
    for mode in [MatchMode::Duel, MatchMode::Live] {
        let mut init = MatchInit::duel(701, &t);
        init.config.mode = mode;
        init.config.live_rules = LiveRules::Standard;
        init.config.hp = 4000;
        init.config.sudden_death.calamity = Some(Calamity::AlchemicalStorm);
        init.config.sudden_death.start_round = 2;
        init.level = sim::Level::flat(256, 160);
        let mut world = Sim::new(t.clone(), &init).unwrap();
        let mut events = Vec::new();
        for _ in 0..20000 {
            events.clear();
            if mode == MatchMode::Live {
                world.tick_multi(&[TickInput::default(); 2], &mut events)
            } else {
                world.tick(
                    TickInput {
                        act: Some(Act::EndTurn),
                        ..Default::default()
                    },
                    &mut events,
                )
            }
            if world.tick_count().is_multiple_of(60) || world.turn().outcome.is_some() {
                result.push(format!(
                    "{mode:?} {} {:016x}",
                    world.tick_count(),
                    world.state_hash()
                ));
            }
            if world.turn().outcome.is_some() {
                break;
            }
        }
        assert!(world.turn().outcome.is_some());
    }
    result
}

fn main() {
    println!("{}", serde_json::to_string(&trail()).unwrap());
}
