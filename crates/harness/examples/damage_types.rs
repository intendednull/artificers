//! What a spell does to somebody who stands still, by type of damage, and whether mixing types pays.
//!
//! ```sh
//! cargo run --release -p harness --example damage_types              # the fixed sets, one type against several
//! cargo run --release -p harness --example damage_types -- 'ball explosive' 'gas element:Fire'
//! cargo run --release -p harness --example damage_types -- --alone   # one cloud, one pool, one Ball of each element
//! cargo run --release -p harness --example damage_types -- --search 30   # every short spell up to 30 points; `--search 30 PART PARTS` a share of them
//! ```
//! Each spell is aimed every five degrees at six powers at a target 100 and 220 px away. The aim that hurts most within a turn (5 s)
//! counts, and is then followed for three. The target has 5,000 health and is never healed, so nothing is cut off by a knockout.
//! `TURNS=1` plays it as turns, in which nobody else does anything, instead of a Live Trial. `JOBS` sets the threads.
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sim::{
    Act, ArtificerId, DamageCause, DamageKind, Level, MatId, MatchInit, MatchMode, Needs, SeatId,
    Sim, SimEvent, Tables, TickInput, WindPreset,
};

/// Clouds one after the other from the same Ball: about how many points, and the recipe with the elements left open. Every
/// element costs the same, so one filled with a single element and one with several differ in nothing else. Fixed, so that two
/// versions of the rules can be compared.
const SETS: &[(u16, &str)] = &[
    (
        40,
        "ball on_impact gas element:1 on_expire gas element:2 size_up on_expire gas element:3 size_up",
    ),
    (
        60,
        "ball on_impact gas element:1 size_up on_expire gas element:2 size_up size_up on_expire gas element:3 size_up size_up on_expire gas element:1 size_up size_up",
    ),
    (
        100,
        "ball split split on_impact gas element:1 size_up size_up on_expire gas element:2 size_up size_up size_up on_expire gas element:3 size_up size_up size_up on_expire gas element:1 size_up size_up size_up on_expire gas element:2 size_up size_up",
    ),
];
/// The elements, and in which order they are mixed.
const FILLS: &[(&str, [&str; 3])] = &[
    ("fire only", ["Fire"; 3]),
    ("lightning only", ["Electricity"; 3]),
    ("acid only", ["Acid"; 3]),
    ("mixed", ["Fire", "Electricity", "Acid"]),
    ("mixed, other order", ["Acid", "Fire", "Electricity"]),
];

fn fill(set: &str, with: &[&str; 3]) -> String {
    (1..=3).fold(set.to_owned(), |s, k| {
        s.replace(&format!("element:{k}"), &format!("element:{}", with[k - 1]))
    })
}

/// Damage of the types the world deals, by type, and what the spell's own hits deal at once.
#[derive(Clone, Default, Debug)]
struct Dealt {
    by_type: BTreeMap<&'static str, u32>,
    direct: u32,
}

impl Dealt {
    fn all(&self) -> u32 {
        self.direct + self.by_type.values().sum::<u32>()
    }

    /// Types that matter: at least 8 health.
    fn types(&self) -> usize {
        self.by_type.values().filter(|d| **d >= 8).count()
    }

    fn add(&mut self, amount: u16, kind: DamageKind, cause: DamageCause) {
        let name = match (kind, cause) {
            // A spell's own hit, a fall and a wall are no ticks of the world.
            (_, DamageCause::Hit | DamageCause::Fall | DamageCause::Slam) => {
                self.direct += u32::from(amount);
                return;
            }
            (DamageKind::Impact, _) => "Impact",
            (DamageKind::Blast, _) => "Blast",
            (DamageKind::Burn, _) => "Burn",
            (DamageKind::Corrode, _) => "Corrode",
            (DamageKind::Shock, _) => "Shock",
            (DamageKind::Choke, _) => "Choke",
        };
        *self.by_type.entry(name).or_default() += u32::from(amount);
    }

    fn text(&self) -> String {
        let types: Vec<String> = self
            .by_type
            .iter()
            .map(|(k, d)| format!("{k} {d}"))
            .collect();
        format!(
            "{} ({}; hits and falls {})",
            self.all(),
            types.join(", "),
            self.direct
        )
    }
}

fn world(t: &Arc<Tables>, recipe: &str, gap: u16, turns: bool) -> Option<Sim> {
    let mut init = MatchInit::duel(11, t);
    if !turns {
        init.config.mode = MatchMode::Live;
    }
    init.config.wind = WindPreset::Calm;
    init.config.hp = 5_000;
    init.config.sudden_death.calamity = None;
    init.level = Level::flat(512, 256);
    init.level.spawns = vec![(100, 199), (100 + gap, 199)];
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone")? as u8);
    for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
        row.fill(if y >= 200 { stone } else { MatId::AIR });
    }
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] = content::starter::recipe(t, 0, recipe).ok()?;
    let mut sim = Sim::new(t.clone(), &init).ok()?;
    // On to the caster's own turn.
    while turns && sim.needs() != Needs::Input(SeatId(0)) && sim.tick_count() < 10_000 {
        let input = pass(&sim);
        sim.tick(input, &mut vec![]);
    }
    Some(sim)
}

fn pass(sim: &Sim) -> TickInput {
    TickInput {
        act: matches!(sim.needs(), Needs::Input(_)).then_some(Act::EndTurn),
        ..TickInput::default()
    }
}

/// Damage to the target within one turn, and within three.
fn cast(base: &Sim, degrees: i32, power: u8, turns: bool, long: bool) -> (Dealt, Dealt) {
    let mut sim = base.clone();
    let aim = (degrees.rem_euclid(360) * 65536 / 360) as u16;
    let (mut one, mut three) = (Dealt::default(), Dealt::default());
    let (start, round) = (sim.tick_count(), sim.turn().round);
    let mut events = vec![];
    let act = Act::Cast { slot: 0, power };
    for tick in 0.. {
        let first = if turns {
            sim.turn().round == round
        } else {
            tick < 300
        };
        let on = if turns {
            sim.turn().round < round + if long { 3 } else { 1 } && sim.tick_count() < start + 20_000
        } else {
            tick < if long { 900 } else { 300 }
        };
        if !on || matches!(sim.needs(), Needs::Finished(_)) {
            break;
        }
        events.clear();
        let mut input = if turns {
            pass(&sim)
        } else {
            TickInput::default()
        };
        if tick == 0 {
            input = TickInput {
                aim,
                act: Some(act),
                ..TickInput::default()
            };
        }
        if turns {
            sim.tick(input, &mut events);
        } else {
            sim.tick_multi(&[input, TickInput::default()], &mut events);
        }
        for e in &events {
            if let SimEvent::Damage {
                artificer: ArtificerId(1),
                amount,
                kind,
                cause,
                ..
            } = e
            {
                three.add(*amount, *kind, *cause);
                if first {
                    one.add(*amount, *kind, *cause);
                }
            }
        }
    }
    (one, three)
}

struct Row {
    recipe: String,
    points: u16,
    /// At 100 and 220 px: one turn and three.
    at: Vec<(Dealt, Dealt)>,
}

fn measure(t: &Arc<Tables>, recipe: &str, turns: bool, coarse: bool) -> Option<Row> {
    let rail = content::starter::recipe(t, 0, recipe).ok()?.0;
    let points = sim::spell_points(t, &rail);
    let (step, powers): (usize, &[u8]) = if coarse {
        (15, &[50, 75, 100])
    } else {
        (5, &[35, 48, 61, 74, 87, 100])
    };
    let mut at = vec![];
    for gap in if coarse { &[100u16][..] } else { &[100, 220] } {
        let base = world(t, recipe, *gap, turns)?;
        let mut best = (0, 0, 100);
        for degrees in (-30..=85).step_by(step) {
            for power in powers {
                let (one, _) = cast(&base, degrees, *power, turns, false);
                if one.all() > best.0 {
                    best = (one.all(), degrees, *power);
                }
            }
        }
        at.push(cast(&base, best.1, best.2, turns, true));
    }
    Some(Row {
        recipe: recipe.to_owned(),
        points,
        at,
    })
}

fn all(t: &Arc<Tables>, recipes: &[String], turns: bool, coarse: bool) -> Vec<Option<Row>> {
    let next = AtomicUsize::new(0);
    let jobs = std::env::var("JOBS").ok().and_then(|j| j.parse().ok());
    let jobs: usize =
        jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from));
    let mut rows: Vec<(usize, Option<Row>)> = std::thread::scope(|s| {
        let work: Vec<_> = (0..jobs)
            .map(|_| {
                s.spawn(|| {
                    let mut done = vec![];
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(recipe) = recipes.get(i) else {
                            return done;
                        };
                        done.push((i, measure(t, recipe, turns, coarse)));
                    }
                })
            })
            .collect();
        work.into_iter()
            .flat_map(|w| w.join().expect("a spell failed"))
            .collect()
    });
    rows.sort_by_key(|(i, _)| *i);
    rows.into_iter().map(|(_, r)| r).collect()
}

fn show(row: &Row) {
    println!("{} | {} points", row.recipe, row.points);
    for (gap, (one, three)) in ["100 px", "220 px"].iter().zip(&row.at) {
        println!(
            "  {gap}: one turn {}\n          three    {}",
            one.text(),
            three.text()
        );
    }
}

const ELEMENTS: [&str; 11] = [
    "Fire",
    "Electricity",
    "Acid",
    "Lava",
    "Ice",
    "Water",
    "Oil",
    "Gunpowder",
    "Brimstone",
    "Snow",
    "ToxicGas",
];

/// Every Ball, Line, Gas and Liquid with up to two more parts, among them every element.
fn short_spells(t: &Arc<Tables>, most: u16) -> Vec<String> {
    let mut parts: Vec<String> = [
        "explosive",
        "trail",
        "bounce",
        "on_impact",
        "split",
        "size_up",
        "duration_up",
        "power_up",
        "range_up",
        "when_near",
        "pulse",
        "sticky",
        "volcano",
        "lightning",
        "black_hole",
        "shatter",
        "dig",
        "gas",
        "liquid",
        "line",
        "ball",
    ]
    .map(String::from)
    .to_vec();
    for e in ELEMENTS {
        for rune in ["element", "liquid", "create_terrain", "transmute"] {
            parts.push(format!("{rune}:{e}"));
        }
    }
    let mut out = vec![];
    let ok = |s: &str| {
        content::starter::recipe(t, 0, s).is_ok_and(|r| sim::spell_points(t, &r.0) <= most)
    };
    for first in ["ball", "line", "gas", "liquid", "brush"] {
        for a in &parts {
            let two = format!("{first} {a}");
            if ok(&two) {
                out.push(two.clone());
            }
            for b in &parts {
                let three = format!("{two} {b}");
                if ok(&three) {
                    out.push(three);
                }
            }
        }
    }
    out
}

fn main() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let turns = std::env::var("TURNS").is_ok_and(|v| v == "1");
    if args.first().is_some_and(|a| a == "--alone") {
        // What one cloud, one pool and one Ball deals by itself: a spell only mixes what is on top of that.
        let one: Vec<String> = ELEMENTS
            .iter()
            .flat_map(|e| {
                [
                    format!("gas element:{e}"),
                    format!("ball on_impact gas element:{e}"),
                    format!("ball on_impact liquid:{e}"),
                    format!("ball element:{e}"),
                ]
            })
            .collect();
        for r in all(&t, &one, turns, true).into_iter().flatten() {
            println!(
                "{} types for {} points | {} | {}",
                r.at[0].0.types(),
                r.points,
                r.recipe,
                r.at[0].0.text()
            );
        }
        return;
    }
    if args.first().is_some_and(|a| a == "--price") {
        for recipe in &args[1..] {
            match content::starter::recipe(&t, 0, recipe) {
                Ok(r) => println!("{:>4}  {recipe}", sim::spell_points(&t, &r.0)),
                Err(e) => println!("  no  {recipe}: {e:?}"),
            }
        }
        return;
    }
    if args.first().is_some_and(|a| a == "--search") {
        let most = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(30);
        let mut spells = short_spells(&t, most);
        // `--search POINTS PART PARTS`: only this share, one line for each spell.
        let share = args
            .get(2)
            .and_then(|a| a.parse::<usize>().ok())
            .zip(args.get(3).and_then(|a| a.parse::<usize>().ok()));
        if let Some((part, parts)) = share {
            let mut i = 0;
            spells.retain(|_| {
                i += 1;
                i % parts.max(1) == part % parts.max(1)
            });
            for r in all(&t, &spells, turns, true).into_iter().flatten() {
                println!(
                    "{} | {} | {} | {}",
                    r.at[0].0.types(),
                    r.points,
                    r.recipe,
                    r.at[0].0.text()
                );
            }
            return;
        }
        eprintln!("{} spells", spells.len());
        let mut rows: Vec<Row> = all(&t, &spells, turns, true)
            .into_iter()
            .flatten()
            .collect();
        // Types within a turn, then cheapness, then damage.
        rows.sort_by_key(|r| {
            let one = &r.at[0].0;
            (
                std::cmp::Reverse(one.types() * 1000 / usize::from(r.points.max(1))),
                std::cmp::Reverse(one.all()),
            )
        });
        println!("The most types of damage per point:");
        for r in rows.iter().take(10) {
            println!(
                "{} types for {} points | {} | {}",
                r.at[0].0.types(),
                r.points,
                r.recipe,
                r.at[0].0.text()
            );
        }
        rows.sort_by_key(|r| (std::cmp::Reverse(r.at[0].0.types()), r.points));
        println!("The most types at all:");
        for r in rows.iter().take(10) {
            println!(
                "{} types for {} points | {} | {}",
                r.at[0].0.types(),
                r.points,
                r.recipe,
                r.at[0].0.text()
            );
        }
        return;
    }
    if !args.is_empty() {
        for (recipe, row) in args.iter().zip(all(&t, &args, turns, false)) {
            match row {
                Some(row) => show(&row),
                None => println!("{recipe} | not a spell"),
            }
        }
        return;
    }
    let recipes: Vec<String> = SETS
        .iter()
        .flat_map(|(_, set)| FILLS.iter().map(|(_, with)| fill(set, with)))
        .collect();
    let rows = all(&t, &recipes, turns, false);
    println!("Damage within one turn, and within three, at 100 px and at 220 px");
    for ((points, _), rows) in SETS.iter().zip(rows.chunks(FILLS.len())) {
        for ((name, _), row) in FILLS.iter().zip(rows) {
            if let Some(r) = row {
                println!("about {points} ({}), {name}", r.points);
                show(r);
            }
        }
    }
}
