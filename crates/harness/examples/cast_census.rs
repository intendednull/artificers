//! One line per sampled cast with what it did, for comparing two builds.
//!
//! ```sh
//! cargo run --release -p harness --example cast_census -- playtests/league/.../round-1-entries.json > now.txt
//! ```
//! Run it on both builds and diff the lines. Covers every starter spell and
//! every spell in the given entry files, against a rival at 90 and 200 px on
//! level ground. Each line ends with the state hash, the damage to the rival
//! and to the caster within eight seconds, the damage to a caster who walks
//! away from the aim from half a second on, and whether the league's
//! self-hit warning (`Sim::guide_warnings`) fired. Players see no warning.
//! Both have 1,000 health, so damage counts past an ordinary knockout at 120.
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, MatchMode, ShotPreview, Sim, SimEvent, Tables,
    TickInput, WindPreset, buttons,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const DEGREES: [i32; 16] = [-20, -8, 0, 2, 4, 7, 10, 15, 20, 30, 40, 50, 60, 75, 90, 120];
const POWERS: [u8; 2] = [60, 100];

/// When a walking caster sets off, in ticks after the cast.
const WALK_FROM: u32 = 30;

fn world(t: &Arc<Tables>, recipe: &str, gap: u16) -> Sim {
    let mut init = MatchInit::duel(11, t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    init.config.hp = 1_000;
    init.level = Level::flat(512, 256);
    init.level.spawns = vec![(150, 199), (150 + gap, 199)];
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

/// The finished world with the damage to the caster and to the rival.
fn play(base: &Sim, degrees: i32, power: u8, walk: bool) -> (Sim, [u32; 2]) {
    let mut sim = base.clone();
    let away = if degrees > 90 {
        buttons::RIGHT
    } else {
        buttons::LEFT
    };
    let mut dealt = [0u32; 2];
    let mut events = vec![];
    for tick in 0..480 {
        events.clear();
        let input = TickInput {
            aim: angle(degrees),
            buttons: if walk && tick >= WALK_FROM { away } else { 0 },
            act: (tick == 0).then_some(Act::Cast { slot: 0, power }),
        };
        sim.tick_multi(&[input, TickInput::default()], &mut events);
        for e in &events {
            if let SimEvent::Damage {
                artificer: ArtificerId(id @ (0 | 1)),
                amount,
                ..
            } = e
            {
                dealt[usize::from(*id)] += u32::from(*amount);
            }
        }
    }
    (sim, dealt)
}

fn angle(degrees: i32) -> u16 {
    (degrees.rem_euclid(360) * 65536 / 360) as u16
}

fn cast(base: &Sim, degrees: i32, power: u8) -> String {
    let mut path = ShotPreview::default();
    let risks = base.guide_warnings(ArtificerId(0), 0, angle(degrees), power, 36, &mut path);
    let warned = !risks.unwrap().is_empty();
    let (mut sim, [me, rival]) = play(base, degrees, power, false);
    let (_, [walked, _]) = play(base, degrees, power, true);
    format!("{:?}|{rival}|{me}|{walked}|{warned}", sim.state_hash())
}

fn main() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let read = |text: &str| serde_json::from_str::<Vec<serde_json::Value>>(text).unwrap();
    let mut spells = vec![];
    for book in read(include_str!("../../../content/workshop.json")) {
        for s in book["spells"].as_array().unwrap() {
            spells.push((
                format!("starter|{}", s[0]),
                s[1].as_str().unwrap().to_owned(),
            ));
        }
    }
    for file in std::env::args().skip(1) {
        for book in read(&std::fs::read_to_string(file).unwrap()) {
            for (i, s) in book["spells"].as_array().unwrap().iter().enumerate() {
                // An entry may leave a shortcut empty.
                if s.as_str().unwrap().is_empty() {
                    continue;
                }
                let name = format!("{}|{}", book["name"].as_str().unwrap(), i + 1);
                spells.push((name, s.as_str().unwrap().to_owned()));
            }
        }
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                while let Some((name, recipe)) = spells.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut lines = String::new();
                    for gap in [90, 200] {
                        let base = world(&t, recipe, gap);
                        for degrees in DEGREES {
                            for power in POWERS {
                                let did = cast(&base, degrees, power);
                                lines +=
                                    &format!("{name}|{recipe}|{gap}|{degrees}|{power}|{did}\n");
                            }
                        }
                    }
                    print!("{lines}");
                }
            });
        }
    });
}
