//! A clear walk under a released Gallows vial.
use agent::{Bot, BotKind, LiveBot, MatchInfo, Step, action::Dir};
use sim::{MatId, MatchInit, MatchMode, SeatId, Sim, TickInput, buttons};
use std::sync::Arc;

#[test]
fn bots_take_the_short_exit_from_under_a_drop() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let level = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(id, _)| *id == "gallows_bridges")
        .unwrap()
        .1;
    for mode in [MatchMode::Duel, MatchMode::Live] {
        let mut init = MatchInit::duel(4, &t);
        init.level = level.to_sim();
        init.level.spawns[0] = (95, 120);
        init.config.mode = mode;
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        for x in 60..120 {
            for y in 121..126 {
                sim.paint_cell(x, y, MatId(2));
            }
        }
        for _ in 0..65 {
            sim.tick(TickInput::default(), &mut vec![]);
        }
        for x in [91, 92] {
            sim.paint_cell(x, 79, MatId::AIR);
        }
        sim.tick(TickInput::default(), &mut vec![]);
        let info = MatchInfo::from_init(&init);
        assert_eq!(sim.piece_counts(), [6, 1, 0]);
        if mode == MatchMode::Live {
            for kind in [BotKind::Tactical, BotKind::Easy] {
                let input = LiveBot::new(kind, SeatId(0)).input(&sim, &info);
                assert_eq!(input.buttons, buttons::RIGHT);
            }
        } else {
            let plan = Bot::new(BotKind::Tactical, SeatId(0)).plan(&sim, &info);
            assert!(
                matches!(
                    plan.steps.first(),
                    Some(Step::Walk {
                        dir: Dir::Right,
                        ..
                    })
                ),
                "{:?}",
                plan.steps
            );
        }
    }
}
