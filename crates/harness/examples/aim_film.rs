//! Scratch: a short scripted duel as a replay file, to see on film what stands and what moves while somebody aims.
//! `aim_film MAP SEED THINK FILE`
use sim::{Act, MatchInit, SeatId, Sim, TickInput, TurnPhase};
use std::sync::Arc;

#[path = "league/film.rs"]
#[allow(dead_code)]
mod film;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (seed, think): (u64, u32) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    let t = Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let levels = content::builtin::levels().unwrap();
    let (_, level) = levels.iter().find(|(id, _)| *id == a[1]).expect("a map");
    let mut config = sim::MatchConfig::duel();
    config.hp = 400;
    let mut book = content::starter::books(&t).unwrap()[0].0.clone();
    // What each turn casts: a lasting cloud, fire, a bomb that rests, sand.
    let spells = ["ball element:Fire size_up size_up", "ball straight sticky duration_up duration_up duration_up timed_fuse line", "ball element:Fire size_up", "ball straight sticky duration_up duration_up timed_fuse line", "ball"];
    for (i, s) in spells.iter().enumerate() {
        *book.slot_mut(i as u8).unwrap().0 = content::starter::recipe(&t, i, s).unwrap();
    }
    let seats: Vec<_> = (0..2).map(|i| content::LocalSeat { team: sim::TeamId(i), spellbook: book.clone(), skin: None }).collect();
    let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
    let init: MatchInit = content::resolve(&start, &blobs, &t).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut inputs: film::Inputs = vec![];
    let mut aimed = 0;
    // Up to the next player's move, as far as the replay plays by itself.
    while (sim.turn().turn < 4 || !matches!(sim.needs(), sim::Needs::Input(_)))
        && !matches!(sim.needs(), sim::Needs::Finished(_))
    {
        let turn = sim.turn();
        let mut input = TickInput::default();
        if let sim::Needs::Input(SeatId(s)) = sim.needs() {
            if turn.phase == TurnPhase::Action {
                let w = sim.artificers();
                let right = w[usize::from(1 - s)].pos.x > w[usize::from(s)].pos.x;
                let up = if turn.turn % 2 == 0 { 1_500 } else { 0 };
                input.aim = if right { up } else { 32_768 - up };
                aimed += 1;
                if aimed > think {
                    aimed = 0;
                    input.act = Some(Act::Cast { slot: turn.turn as u8, power: 70 });
                }
            }
            inputs.push((SeatId(s), turn.turn, input));
        }
        let before = sim.world_stands();
        sim.tick(input, &mut vec![]);
        if before != sim.world_stands() {
            println!("tick {}: turn {} {:?}, the world {}", sim.tick_count(), turn.turn, turn.phase, if before { "runs" } else { "stands" });
        }
    }
    let gas = sim.gas_snapshot().is_some();
    println!("{} ticks, gas at the end: {gas}", sim.tick_count());
    let end = sim.state_hash();
    std::fs::write(&a[4], film::save(&t, level, &init, &inputs, ["Aiming", "Waiting"], end).unwrap()).unwrap();
}
