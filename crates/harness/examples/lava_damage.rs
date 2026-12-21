//! What each way of placing lava does to somebody who stands still.
//!
//! ```sh
//! cargo run --release -p harness --example lava_damage [recipe ...]
//! ```
//! Sweeps every five degrees and six powers at 100 and 220 px, keeps the aim
//! that hurts most within one turn (5 s) and then follows it for three turns.
//! The target has 1,000 health, so nothing is cut off by a knockout.
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, MatchMode, Sim, SimEvent, Tables, TickInput,
    WindPreset,
};
use std::sync::Arc;

const RECIPES: &[&str] = &[
    "liquid:Lava",
    "brush:Lava",
    "ball element:Lava",
    "line element:Lava",
    "ball transmute:Lava",
    "ball create_terrain:Lava",
    "ball straight volcano",
    "ball split split split split transmute:Lava",
    "ball straight on_impact liquid:Lava",
    "ball lob on_impact line volcano duration_up",
];

fn world(t: &Arc<Tables>, recipe: &str, gap: u16) -> Sim {
    let mut init = MatchInit::duel(11, t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    init.config.hp = 1_000;
    init.level = Level::flat(512, 256);
    init.level.spawns = vec![(100, 199), (100 + gap, 199)];
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
        row.fill(if y >= 200 { stone } else { MatId::AIR });
    }
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] = content::starter::recipe(t, 0, recipe).unwrap();
    Sim::new(t.clone(), &init).unwrap()
}

/// Damage to the target after one turn and after `ticks`.
fn cast(base: &Sim, degrees: i32, power: u8, ticks: u32) -> (u32, u32) {
    let mut sim = base.clone();
    let aim = (degrees.rem_euclid(360) * 65536 / 360) as u16;
    let (mut turn, mut all) = (0, 0);
    let mut events = vec![];
    for tick in 0..ticks {
        events.clear();
        let input = TickInput {
            aim,
            act: (tick == 0).then_some(Act::Cast { slot: 0, power }),
            ..Default::default()
        };
        sim.tick_multi(&[input, TickInput::default()], &mut events);
        for e in &events {
            if let SimEvent::Damage {
                artificer: ArtificerId(1),
                amount,
                ..
            } = e
            {
                all += u32::from(*amount);
                if tick < 300 {
                    turn += u32::from(*amount);
                }
            }
        }
    }
    (turn, all)
}

fn main() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let given: Vec<String> = std::env::args().skip(1).collect();
    let recipes: Vec<String> = if given.is_empty() {
        RECIPES.iter().map(|r| (*r).to_owned()).collect()
    } else {
        given
    };
    println!("recipe | points | wait | 100 px: one turn / three | 220 px: one turn / three");
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                while let Some(recipe) =
                    recipes.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let mut row = String::new();
                    for gap in [100, 220] {
                        let base = world(&t, recipe, gap);
                        let mut best = (0, 0, 100);
                        for degrees in (-30..=85).step_by(5) {
                            for power in [35, 48, 61, 74, 87, 100] {
                                let (turn, _) = cast(&base, degrees, power, 300);
                                if turn > best.0 {
                                    best = (turn, degrees, power);
                                }
                            }
                        }
                        let (turn, all) = cast(&base, best.1, best.2, 900);
                        row += &format!(" | {turn} / {all} (at {}, {})", best.1, best.2);
                    }
                    let rail = content::starter::recipe(&t, 0, recipe).unwrap().0;
                    println!(
                        "{recipe} | {} | {}{row}",
                        sim::spell_points(&t, &rail),
                        sim::spell_cooldown_turns(&t, &rail)
                    );
                }
            });
        }
    });
}
