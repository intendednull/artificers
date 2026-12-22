//! Times the aim guide, and checks the league's self-hit warning against real casts.
//!
//! ```sh
//! cargo run --release -p harness --example guide_cost
//! ```
//! Every recipe is aimed at 24 angles on flat ground. Each cast is then run
//! for ten seconds with the caster standing still, to see whether the spell
//! really hurt them. The times are one refresh of the guide a player sees, and of the league's
//! guide with its warnings.
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, MatchMode, ShotPreview, Sim, SimEvent, TickInput,
    WindPreset,
};
use std::sync::Arc;
use std::time::Instant;

const RECIPES: &[&str] = &[
    "ball",
    "ball explosive",
    "ball straight explosive split split split split",
    "ball airburst ball split split split split explosive power_up",
    "ball airburst split split split split ball explosive",
    "ball straight on_impact ball explosive",
    "ball on_impact ball explosive split_ring split_ring split_ring split_ring",
    "ball on_impact liquid:Lava",
    "liquid:Lava",
    "ball short_fuse ball explosive",
    "ball bounce bounce on_bounce ball explosive",
    "line short_fuse ball explosive",
    "gas on_impact ball explosive",
    "ball lob on_impact line volcano duration_up",
    "ball split split split split on_impact ball split split split split on_impact line volcano",
    "ball split split split split on_impact ball split split split split on_impact ball explosive",
];

fn main() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    let mut slowest = [(0u128, ""); 2];
    println!(
        "recipe | hurt & warned | hurt, no warning | warned, no harm | guide us: median, worst | with warnings us: median, worst"
    );
    for recipe in RECIPES {
        let mut init = MatchInit::duel(7, &t);
        init.config.mode = MatchMode::Live;
        init.config.wind = WindPreset::Calm;
        init.level = Level::flat(512, 256);
        init.level.spawns = vec![(256, 199), (24, 199)];
        for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
            row.fill(if y >= 200 { stone } else { MatId::AIR });
        }
        let book = &mut init.seats[0].spellbook;
        for s in book.spells.iter_mut().chain(&mut book.ultimates) {
            s.0.clear();
        }
        book.spells[0] = content::starter::recipe(&t, 0, recipe).unwrap();
        let base = Sim::new(t.clone(), &init).unwrap();
        let (mut hit, mut missed, mut extra) = (0, 0, 0);
        let mut times = [vec![], vec![]];
        for k in 0..24u32 {
            let aim = (k * 65536 / 24) as u16;
            let mut path = ShotPreview::default();
            let mut warned = false;
            for _ in 0..5 {
                let clock = Instant::now();
                let risk = base.guide_warnings(ArtificerId(0), 0, aim, 80, 36, &mut path);
                times[1].push(clock.elapsed().as_nanos());
                let clock = Instant::now();
                (base.preview_guide(ArtificerId(0), 0, aim, 80, 36, &mut path)).unwrap();
                times[0].push(clock.elapsed().as_nanos());
                warned = !risk.unwrap().is_empty();
            }
            let mut sim = base.clone();
            let mut events = vec![];
            let mut hurt = false;
            for tick in 0..600 {
                events.clear();
                let input = TickInput {
                    aim,
                    act: (tick == 0).then_some(Act::Cast { slot: 0, power: 80 }),
                    ..Default::default()
                };
                sim.tick_multi(&[input, TickInput::default()], &mut events);
                hurt |= events.iter().any(|e| {
                    matches!(
                        e,
                        SimEvent::Damage {
                            artificer: ArtificerId(0),
                            ..
                        }
                    )
                });
            }
            match (hurt, warned) {
                (true, true) => hit += 1,
                (true, false) => missed += 1,
                (false, true) => extra += 1,
                _ => {}
            }
        }
        let cost = [0, 1].map(|i| {
            times[i].sort_unstable();
            let worst = times[i][times[i].len() * 99 / 100];
            if worst > slowest[i].0 {
                slowest[i] = (worst, recipe);
            }
            let us = |ns: u128| ns as f64 / 1e3;
            format!("{:.1}, {:.1}", us(times[i][times[i].len() / 2]), us(worst))
        });
        println!(
            "{recipe} | {hit} | {missed} | {extra} | {} | {}",
            cost[0], cost[1]
        );
    }
    for (what, (ns, recipe)) in ["guide", "with warnings"].into_iter().zip(slowest) {
        println!("slowest {what}: {:.1} us for {recipe}", ns as f64 / 1e3);
    }
}
