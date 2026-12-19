//! Integration tests verifying `BotKind::Tactical` handles active gas fields deterministically.

use std::sync::Arc;

use agent::{Bot, BotKind, MatchInfo};
use sim::{Needs, Sim, TickInput, TurnPhase};

fn setup_gas_duel(seed: u64) -> (Sim, MatchInfo) {
    let set = content::load(&content::builtin::files()).expect("content");
    let tables = Arc::new(content::compile(&set).expect("compile"));
    let books = content::spellbooks(&set, &tables).expect("books");
    let levels = content::builtin::levels().expect("levels");
    let level = &levels
        .iter()
        .find(|(id, _)| *id == "drowned_apothecary")
        .expect("drowned_apothecary")
        .1;
    let find = |name: &str| {
        books
            .iter()
            .find(|b| b.name.eq_ignore_ascii_case(name))
            .expect("book")
            .clone()
    };
    let seats = [
        content::LocalSeat {
            team: sim::TeamId(0),
            spellbook: find("Ignis"),
            skin: None,
        },
        content::LocalSeat {
            team: sim::TeamId(1),
            spellbook: find("Volta"),
            skin: None,
        },
    ];
    let (start, blobs) =
        content::local_start(seed, sim::MatchConfig::duel(), level, &seats).expect("start");
    let init = content::resolve(&start, &blobs, &tables).expect("resolve");
    let mut sim = Sim::new(tables, &init).expect("sim");
    let info = MatchInfo::from_init(&init);
    let mut ev = Vec::new();
    while sim.turn().phase != TurnPhase::Action || !matches!(sim.needs(), Needs::Input(_)) {
        sim.tick(TickInput::default(), &mut ev);
        ev.clear();
    }
    sim.set_gas_demo(true);
    for _ in 0..120 {
        sim.tick(TickInput::default(), &mut ev);
        ev.clear();
    }
    (sim, info)
}

#[test]
fn tactical_bot_with_active_gas_is_deterministic_and_valid() {
    let (sim, info) = setup_gas_duel(3);
    assert!(
        sim.gas_snapshot().is_some(),
        "expected active gas field before planning"
    );
    let seat = sim.turn().active_seat.expect("active seat");
    let bot = Bot::new(BotKind::Tactical, seat);
    let p1 = bot.plan(&sim, &info);
    let p2 = bot.plan(&sim.clone(), &info);
    assert_eq!(
        p1, p2,
        "tactical plan must be deterministic with active gas"
    );
    assert!(!p1.steps.is_empty(), "plan must contain at least one step");
}
