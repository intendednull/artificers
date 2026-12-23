//! A [`Mind`] thinks in pieces while the match goes on, and must still act on the plan the bot
//! would have made at once, on the world it then finds.
use agent::{Bot, BotKind, Controller, MatchInfo, Mind, Step, TurnPlan, think};
use sim::{Act, MatchConfig, Needs, SeatId, Sim, TeamId, TickInput, TurnPhase};
use std::sync::Arc;

fn duel(seed: u64, level: usize) -> (Sim, MatchInfo) {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let books: Vec<_> = content::starter::books(&t).unwrap();
    let levels = content::builtin::levels().unwrap();
    let (_, level) = &levels[level % levels.len()];
    let mut config = MatchConfig::duel();
    config.gravity = level.meta.gravity().unwrap();
    config.wind = level.meta.wind();
    let seats: Vec<_> = (0..2)
        .map(|i| content::LocalSeat {
            team: TeamId(i),
            spellbook: books[(seed as usize + usize::from(i)) % books.len()]
                .0
                .clone(),
            skin: None,
        })
        .collect();
    let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &t).unwrap();
    (Sim::new(t, &init).unwrap(), MatchInfo::from_init(&init))
}

/// Plays the first seat as a person who casts at once, up to where nobody has a say any more.
/// Returns the other seat, which is the bot's.
fn until_the_world_settles(sim: &mut Sim) -> SeatId {
    let mut ev = vec![];
    while sim.needs() == Needs::Nothing {
        sim.tick(TickInput::default(), &mut ev);
    }
    let Needs::Input(person) = sim.needs() else {
        panic!("{:?}", sim.needs());
    };
    while sim.needs() == Needs::Input(person) {
        let act =
            (sim.turn().phase == TurnPhase::Action).then_some(Act::Cast { slot: 0, power: 80 });
        let aim = agent::angle_from_decideg(500);
        sim.tick(
            TickInput {
                buttons: 0,
                aim,
                act,
            },
            &mut ev,
        );
    }
    assert_eq!(sim.needs(), Needs::Nothing, "the shot is still in flight");
    SeatId(1 - person.0)
}

/// Runs on with `pieces` of thought a tick until the bot decides. Returns the plan and how many
/// ticks of its turn had passed.
fn decide(sim: &mut Sim, mind: &mut Mind, pieces: u32) -> (TurnPlan, u32) {
    let mut ev = vec![];
    let mut waited = 0;
    loop {
        if let Needs::Input(_) = sim.needs() {
            assert_eq!(sim.turn().phase, TurnPhase::Action);
            if let Some(plan) = mind.decide(sim) {
                return (plan, waited);
            }
            waited += 1;
            assert!(waited < 1_000, "it never made up its mind: {mind:?}");
        }
        sim.tick(TickInput::default(), &mut ev);
        let mut left = pieces;
        mind.work(|| {
            left -= 1;
            left > 0
        });
    }
}

#[test]
fn thinking_ahead_gives_the_plan_the_bot_would_make_on_the_spot() {
    for (seed, level) in [(40, 0), (41, 3), (42, 6)] {
        for kind in [BotKind::Easy, BotKind::Tactical] {
            let (mut sim, info) = duel(seed, level);
            let seat = until_the_world_settles(&mut sim);
            let bot = Bot::new(kind, seat);
            let mut mind = Mind::new(vec![bot], &sim, &info).expect("nobody can act now");
            let (plan, waited) = decide(&mut sim, &mut mind, 1_000);
            assert_eq!(waited, think::BEAT_TICKS, "{kind:?}: ready, after a beat");
            assert_eq!(plan, bot.plan(&sim, &info), "{kind:?} {seed}");
        }
    }
}

#[test]
fn a_world_that_turned_out_differently_is_thought_through_again() {
    let (mut sim, info) = duel(43, 2);
    let seat = until_the_world_settles(&mut sim);
    let bot = Bot::new(BotKind::Tactical, seat);
    // It foresaw another match altogether.
    let (mut other, _) = duel(44, 2);
    until_the_world_settles(&mut other);
    while other.tick_count() < sim.tick_count() {
        other.tick(TickInput::default(), &mut vec![]);
    }
    while sim.tick_count() < other.tick_count() {
        sim.tick(TickInput::default(), &mut vec![]);
    }
    let mut mind = Mind::new(vec![bot], &other, &info).expect("mind");
    mind.work(|| true);
    let (plan, waited) = decide(&mut sim, &mut mind, u32::MAX);
    assert!(waited >= think::BEAT_TICKS, "waited {waited}");
    assert_eq!(plan, bot.plan(&sim, &info), "a plan for the real world");
}

#[test]
fn a_slow_page_still_gets_a_plan_that_works() {
    for (seed, level) in [(45, 1), (46, 4), (47, 7)] {
        let (mut sim, info) = duel(seed, level);
        let seat = until_the_world_settles(&mut sim);
        let bot = Bot::new(BotKind::Tactical, seat);
        let mut mind = Mind::new(vec![bot], &sim, &info).expect("mind");
        let (plan, waited) = decide(&mut sim, &mut mind, 6);
        assert!(
            waited <= think::PATIENCE_TICKS + 90,
            "{seed}: out of patience after {waited} ticks"
        );
        // Nothing in it is refused.
        let mut ctl = Controller::new(seat);
        assert!(ctl.wants_plan(&sim));
        ctl.set_plan(&sim, &plan);
        let mut ev = vec![];
        while sim.needs() == Needs::Input(seat) {
            let input = ctl.input(&sim, &info);
            sim.tick(input, &mut ev);
            ctl.observe(&ev);
            ev.clear();
        }
        assert!(ctl.reports().iter().all(|r| r.ok), "{:?}", ctl.reports());
        println!("{seed}: {waited} ticks, {plan:?}");
    }
}

#[test]
fn with_no_time_to_think_it_passes_rather_than_hang() {
    let (mut sim, info) = duel(48, 5);
    let seat = until_the_world_settles(&mut sim);
    let bot = Bot::new(BotKind::Tactical, seat);
    let mut mind = Mind::new(vec![bot], &sim, &info).expect("mind");
    let (plan, waited) = decide(&mut sim, &mut mind, 1);
    assert!(waited <= think::PATIENCE_TICKS + 90, "{waited}");
    assert!(matches!(plan.steps.last(), Some(s) if s.is_final() || *s == Step::EndTurn));
}

#[test]
fn a_mind_is_dropped_when_the_turn_is_not_its_own() {
    let (mut sim, info) = duel(49, 0);
    let seat = until_the_world_settles(&mut sim.clone());
    let bots = [Bot::new(BotKind::Easy, seat)];
    let mut mind = Mind::new(bots.to_vec(), &sim, &info).expect("the intro takes no input");
    mind.work(|| true);
    assert_eq!(mind.stage_name(), "idle", "the other seat goes first");
    let mut ev = vec![];
    while sim.needs() == Needs::Nothing {
        assert!(!mind.is_stale(&sim, &bots), "no need to look twice");
        sim.tick(TickInput::default(), &mut ev);
    }
    assert!(mind.is_stale(&sim, &bots));
    assert!(
        Mind::new(bots.to_vec(), &sim, &info).is_none(),
        "a player acts"
    );
    until_the_world_settles(&mut sim);
    assert!(Mind::new(vec![], &sim, &info).is_none(), "no bots here");
    let mind = Mind::new(bots.to_vec(), &sim, &info).expect("next is the bot");
    assert!(mind.is_stale(&sim, &[]), "another client took the seat");
}
