//! Prototype check: same two ready-made books and seats, with and without the rig.
//! Use rig_duels FROM COUNT on the Simulations workflow.
use agent::{Bot, BotKind, Controller, MatchInfo};
use sim::{DamageCause, DamageKind, MatchInit, Needs, SeatId, Sim, SimEvent, Tables, TickInput};
use std::sync::Arc;

fn play(t: &Arc<Tables>, init: &MatchInit, on: bool) {
    let info = MatchInfo::from_init(init);
    let mut sim = Sim::new(t.clone(), init).unwrap();
    let mut ctl = [SeatId(0), SeatId(1)].map(Controller::new);
    let mut events = vec![];
    let mut first = None;
    let mut casts = 0;
    let mut moving = 0;
    let mut slam = 0;
    while !matches!(sim.needs(), Needs::Finished(_)) {
        assert!(sim.tick_count() < 100000);
        events.clear();
        if let Needs::Input(seat) = sim.needs() {
            let c = &mut ctl[usize::from(seat.0)];
            if c.wants_plan(&sim) {
                c.set_plan(&sim, &Bot::new(BotKind::Tactical, seat).plan(&sim, &info));
            }
            let input = c.input(&sim, &info);
            sim.tick(input, &mut events);
            c.observe(&events);
        } else {
            sim.tick(TickInput::default(), &mut events);
        }
        for event in &events {
            match *event {
                SimEvent::Cast {
                    slot, aim, power, ..
                } => {
                    first.get_or_insert((slot, aim, power));
                    casts += 1;
                }
                SimEvent::Damage {
                    kind: DamageKind::Impact,
                    cause: DamageCause::Slam,
                    amount,
                    ..
                } => slam += u32::from(amount),
                _ => {}
            }
        }
        if sim.rig_counts()[1] > 0 {
            moving += 1;
        }
        sim.check_actors().unwrap();
    }
    println!(
        "duel\t{}\t{on}\t{:?}\t{}\t{casts}\t{moving}\t{}\t{slam}\t{first:?}",
        init.seed,
        sim.needs(),
        sim.tick_count(),
        sim.rig_counts()[2]
    );
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let from: u64 = args[1].parse().unwrap();
    let count: u64 = args[2].parse().unwrap();
    let (t, books) = harness::play::content().unwrap();
    let mut control = (*t).clone();
    control.materials[4].collapses = false;
    let control = Arc::new(control);
    let mut init = MatchInit::duel(from, &t);
    init.level = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(id, _)| *id == "gallows_bridges")
        .unwrap()
        .1
        .to_sim();
    for seed in from..from + count {
        init.seed = seed;
        init.seats[0].spellbook = books[seed as usize % 5].clone();
        init.seats[1].spellbook = books[(seed as usize + 1 + (seed as usize / 5) % 4) % 5].clone();
        play(&control, &init, false);
        play(&t, &init, true);
    }
}
