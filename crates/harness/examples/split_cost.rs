//! What a many-rayed Split costs. Casts each recipe at several ray counts, up to the most that
//! 100 points buy, on the largest shipped map, and times every tick for ten seconds.
//!
//! ```sh
//! cargo run --release -p harness --example split_cost            # or: -- 40 "ball explosive S"
//! cargo build --release -p harness --example split_cost --target wasm32-wasip1
//! node scripts/run-wasi.mjs target/wasm32-wasip1/release/examples/split_cost.wasm
//! ```
//! `split_cost crowd` lets two, four and six players of a Live Trial all cast the dearest version
//! at the same moment, whenever it is ready, for 70 seconds.
//! `split_cost cascade` is about Splits that split again (`harness::cascade`): see that module.
//! `S` stands for the Split levels. Columns: rays, points, most bodies, tick times in ms (worst,
//! mean of the 30 worst), the aim guide in ms, the snapshot in bytes beyond the map's cells, and
//! the effects left waiting at the worst moment.
use sim::{Act, ArtificerId, MatchConfig, MatchMode, ShotPreview, Sim, TeamId, TickInput};
use std::sync::Arc;
use std::time::Instant;

#[path = "split_cost/cascade.rs"]
mod cascade;

const RECIPES: &[&str] = &[
    "ball S",
    "ball explosive S",
    "ball element:Lava S",
    "ball black_hole S",
    "ball dig S",
    "ball bounce bounce on_bounce S",
    "ball bounce bounce explosive on_bounce S",
    "ball S on_impact ball explosive",
    "ball airburst ball explosive S",
    "ball pulse ball S",
    "ball S on_impact gas element:Oil",
    "line explosive S",
    "line dig S",
    "line volcano S",
    "line shatter S",
    "gas element:Oil S",
    "gas explosive S",
    "liquid:Lava S",
    "liquid:Water S",
    "brush:Stone S",
];

/// Everyone casts at once, again and again.
fn crowd(t: &Arc<sim::Tables>, level: &content::LevelData, only: Option<&String>) {
    println!(
        "recipe | rays | players | casts | bodies | worst | 60 worst | mean | over 8 ms | snapshot+"
    );
    for (recipe, most) in [
        ("liquid:Lava S", 98),
        ("liquid:Water S", 98),
        ("ball element:Lava S", 97),
        ("ball explosive S", 96),
        ("line shatter S", 95),
        ("gas element:Oil S", 96),
        ("brush:Stone S", 97),
        // Half in rays, half in length.
        (
            "brush:Stone range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up S",
            60,
        ),
        // What a book could buy before.
        ("liquid:Lava S", 5),
        (
            "liquid:Lava size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up size_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up range_up S",
            5,
        ),
    ] {
        if only.is_some_and(|o| o != recipe) {
            continue;
        }
        for players in [2u8, 4, 6] {
            let mut config = MatchConfig::duel();
            config.mode = MatchMode::Live;
            let text = recipe.replace(" S", &" split_ring".repeat(most - 1));
            let mut book = t.default_spellbook.clone();
            for r in book.spells.iter_mut().chain(&mut book.ultimates) {
                r.0.clear();
            }
            book.spells[0] = content::starter::recipe(t, 0, &text).unwrap();
            let seats: Vec<_> = (0..players)
                .map(|i| content::LocalSeat {
                    team: TeamId(i),
                    spellbook: book.clone(),
                    skin: None,
                })
                .collect();
            let (start, blobs) = content::local_start(7, config, level, &seats).unwrap();
            let init = content::resolve(&start, &blobs, t).unwrap();
            let mut sim = Sim::new(t.clone(), &init).unwrap();
            let (w, h) = sim.size();
            let cells = usize::from(w) * usize::from(h) * 4;
            let (mut ev, mut ms) = (vec![], vec![]);
            let (mut casts, mut bodies, mut extra) = (0, 0, 0);
            for tick in 0..4_200u32 {
                ev.clear();
                let input = TickInput {
                    aim: agent::angle_from_decideg(300),
                    act: (tick >= 240 && tick % 10 == 0).then_some(Act::Cast {
                        slot: 0,
                        power: 100,
                    }),
                    ..Default::default()
                };
                let clock = Instant::now();
                sim.tick_multi(&vec![input; usize::from(players)], &mut ev);
                ms.push(clock.elapsed().as_secs_f64() * 1e3);
                casts += (ev.iter())
                    .filter(|e| matches!(e, sim::SimEvent::Cast { .. }))
                    .count();
                bodies = bodies.max(sim.bodies().len());
                if tick % 60 == 0 {
                    extra = extra.max(sim.snapshot().len().saturating_sub(cells));
                }
            }
            let mean = ms.iter().sum::<f64>() / ms.len() as f64;
            let slow = ms.iter().filter(|m| **m > 8.0).count();
            ms.sort_by(|a, b| b.total_cmp(a));
            println!(
                "{:.40} | {most} | {players} | {casts} | {bodies} | {:.2} | {:.2} | {mean:.2} | {slow} | {extra}",
                recipe,
                ms[0],
                ms[..60].iter().sum::<f64>() / 60.0
            );
        }
    }
}

fn main() {
    let only: Vec<String> = std::env::args().skip(1).collect();
    if only.first().is_some_and(|a| a == "cascade") {
        return cascade::main(&only[1..]);
    }
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let levels = content::builtin::levels().unwrap();
    let (_, level) = levels
        .iter()
        .max_by_key(|(_, l)| (l.cells.len(), l.meta.title.len()))
        .unwrap();
    if only.first().is_some_and(|a| a == "crowd") {
        return crowd(&t, level, only.get(1));
    }
    println!("recipe | rays | points | bodies | worst | 30 worst | guide | snapshot+ | hash");
    // A recipe of your own, with or without an S.
    let own = only.get(1).map(String::as_str);
    let own = own.filter(|o| !RECIPES.contains(o));
    for recipe in RECIPES.iter().copied().chain(own) {
        if only.get(1).is_some_and(|o| o != recipe) {
            continue;
        }
        let rail = |rays: usize| {
            let text = recipe.replace(" S", &" split_ring".repeat(rays - 1));
            content::starter::recipe(&t, 0, &text)
        };
        let points = |rays| rail(rays).ok().map(|r| sim::spell_weight(&t, &r.0));
        let most = (2..=100)
            .take_while(|&n| points(n).is_some_and(|p| p <= 100))
            .last()
            .unwrap_or(1);
        let mut counts = vec![5, 10, 20, 40, 60, most];
        if let Some(n) = only.first().and_then(|n| n.parse().ok()) {
            counts = vec![n];
        }
        counts.retain(|n| *n <= most);
        counts.dedup();
        for rays in counts {
            let mut config = MatchConfig::duel();
            config.mode = MatchMode::Live;
            let spell = rail(rays).unwrap();
            let mut book = t.default_spellbook.clone();
            for r in book.spells.iter_mut().chain(&mut book.ultimates) {
                r.0.clear();
            }
            book.spells[0] = spell;
            let seats: Vec<_> = (0..2)
                .map(|i| content::LocalSeat {
                    team: TeamId(i),
                    spellbook: book.clone(),
                    skin: None,
                })
                .collect();
            let (start, blobs) = content::local_start(7, config, level, &seats).unwrap();
            let init = content::resolve(&start, &blobs, &t).unwrap();
            let mut sim = Sim::new(t.clone(), &init).unwrap();
            let mut ev = vec![];
            for _ in 0..240 {
                sim.tick_multi(&[TickInput::default(); 2], &mut ev);
            }
            let aim = agent::angle_from_decideg(300);
            let mut path = ShotPreview::default();
            let mut guide = f64::MAX;
            for _ in 0..5 {
                let clock = Instant::now();
                let _ = sim.preview_guide(ArtificerId(0), 0, aim, 100, 36, &mut path);
                guide = guide.min(clock.elapsed().as_secs_f64() * 1e3);
            }
            let (w, h) = sim.size();
            let cells = usize::from(w) * usize::from(h) * 4;
            let (mut ms, mut bodies, mut extra) = (vec![], 0, 0);
            for tick in 0..600 {
                ev.clear();
                let act = (tick == 0).then_some(Act::Cast {
                    slot: 0,
                    power: 100,
                });
                let me = TickInput {
                    aim,
                    act,
                    ..Default::default()
                };
                let clock = Instant::now();
                sim.tick_multi(&[me, TickInput::default()], &mut ev);
                ms.push(clock.elapsed().as_secs_f64() * 1e3);
                assert!(
                    !ev.iter()
                        .any(|e| matches!(e, sim::SimEvent::InputRejected { .. })),
                    "{recipe}: {ev:?}"
                );
                bodies = bodies.max(sim.bodies().len());
                if tick % 20 == 0 {
                    extra = extra.max(sim.snapshot().len().saturating_sub(cells));
                }
            }
            ms.sort_by(|a, b| b.total_cmp(a));
            println!(
                "{recipe} | {rays} | {} | {bodies} | {:.2} | {:.2} | {guide:.2} | {extra} | {:016x}",
                points(rays).unwrap(),
                ms[0],
                ms[..30].iter().sum::<f64>() / 30.0,
                sim.state_hash()
            );
        }
    }
}
