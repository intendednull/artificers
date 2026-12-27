//! What exploding shots hit, and whom they hurt, thrown by hand at fixed angles on open stone. No script aims.
//! `cargo run --release -p harness --example fan_reach`: one line per recipe, over 7 lifts and 3 distances.
use std::collections::BTreeMap;

use sim::{Act, MatchInit, Needs, Sim, SimEvent, TickInput};

const RECIPES: &[&str] = &[
    "ball straight explosive split split",
    "ball straight explosive split split split split",
    "ball straight explosive split split split split split split split",
    "ball explosive split split",
    "ball explosive split split split split",
    "ball explosive split split split split split split split",
    "ball lob explosive split split split split",
    "ball straight explosive split_ring split_ring split_ring split_ring",
    "ball explosive",
    "ball straight explosive",
    "ball bounce bounce explosive split split",
    "line explosive split split split split",
    "ball on_impact ball explosive split split split",
    "ball on_impact ball explosive split split split split split",
    "ball on_impact ball explosive split split split split split split split",
    "ball black_hole on_impact ball split split split split split explosive",
    "ball element:Gunpowder on_impact ball explosive",
    "ball transmute:Gunpowder on_impact ball explosive split split",
    "gas element:Oil explosive",
    "ball element:Oil on_impact ball explosive split split",
    "ball volcano",
    "ball explosive on_impact ball element:Acid",
    "ball explosive on_impact ball explosive split split split",
    "ball explosive on_impact ball element:Gunpowder",
    "ball lob explosive on_impact ball volcano",
    "ball explosive on_impact liquid:Lava",
    "ball lob on_impact line volcano",
];

fn main() -> Result<(), String> {
    let (t, _) = harness::play::content()?;
    let stone = t
        .materials
        .iter()
        .position(|m| m.name == "Stone")
        .ok_or("Stone")?;
    println!("sim {}", sim::SIM_VERSION);
    for recipe in RECIPES {
        let spell = content::starter::recipe(&t, 0, recipe)?;
        let (mut hits, mut lost, mut casts) = (BTreeMap::<String, u32>::new(), [0i32; 2], 0);
        for gap in [100u16, 160, 220] {
            for lift in (0..=60).step_by(10) {
                let mut init = MatchInit::duel(2, &t);
                init.config.hp = 5000;
                init.level = sim::Level::flat(640, 320);
                init.level.cells[256 * 640..319 * 640].fill(sim::MatId(stone as u8));
                init.level.spawns = vec![(160, 256), (160 + gap, 256)];
                for seat in &mut init.seats {
                    let book = &mut seat.spellbook;
                    book.spells
                        .iter_mut()
                        .chain(&mut book.ultimates)
                        .for_each(|s| s.0.clear());
                    book.spells[0] = spell.clone();
                }
                let mut sim = Sim::new(t.clone(), &init).map_err(|e| format!("{e:?}"))?;
                let mut events = Vec::new();
                while !matches!(sim.needs(), Needs::Input(_)) {
                    sim.tick(TickInput::default(), &mut events);
                }
                events.clear();
                let aim = agent::angle_from_decideg(lift * 10);
                let act = Some(Act::Cast { slot: 0, power: 90 });
                sim.tick(
                    TickInput {
                        aim,
                        act,
                        ..TickInput::default()
                    },
                    &mut events,
                );
                for _ in 0..400 {
                    sim.tick(TickInput::default(), &mut events);
                }
                casts += 1;
                for e in &events {
                    match e {
                        SimEvent::Impact { mat, .. } => {
                            let name = t.mat(*mat).map_or("?", |m| m.name.as_str());
                            *hits.entry(name.into()).or_default() += 1;
                        }
                        SimEvent::Damage {
                            artificer, amount, ..
                        } => {
                            lost[usize::from(artificer.0)] += i32::from(*amount);
                        }
                        _ => {}
                    }
                }
            }
        }
        let all: u32 = hits.values().sum();
        let sparks = hits.get("Ember").copied().unwrap_or(0);
        println!(
            "{recipe} | {all} hits, {sparks} on embers | per cast: caster {} rival {}",
            lost[0] / casts,
            lost[1] / casts
        );
    }
    Ok(())
}
