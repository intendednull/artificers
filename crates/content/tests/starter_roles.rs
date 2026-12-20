//! Archived free-order starter fixtures from the 2026-12-14 review.
//! The current workshop recipes live in content/workshop.json. The tests
//! here use the older RON data directly. Slot numbers below are one-based.
use std::sync::Arc;

use sim::{
    ARTIFICER_W, Act, ArtificerId, DamageCause, MatId, MatchInit, MatchMode, Phase, SandboxOp,
    ShotPreview, Sim, SimEvent, Spellbook, Stroke, Tables, TickInput, WindPreset, rune_targets,
    validate_spellbook,
};

const W: usize = 512;
const FLOOR: usize = 220;
const WALL: std::ops::Range<usize> = 160..172;

fn starters() -> (Arc<Tables>, Vec<Spellbook>) {
    let set = content::load(&content::builtin::files()).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    let books = content::spellbooks(&set, &t).unwrap();
    for name in ["Ignis", "Volta", "Vial", "Geoclast", "Zephyr"] {
        assert!(books.iter().any(|b| b.name == name), "missing {name}");
    }
    (t, books)
}

fn material(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).expect(name) as u8)
}

enum Lane {
    Target,
    Wall,
    TwoWalls,
    Shelf,
}

fn arena(t: &Arc<Tables>, book: &Spellbook, lane: Lane) -> Sim {
    let mut init = MatchInit::duel(42, t);
    init.config.mode = MatchMode::Sandbox;
    init.config.hp = 10_000;
    init.config.wind = WindPreset::Calm;
    init.seats.truncate(1);
    init.seats[0].spellbook = book.clone();
    let level = &mut init.level;
    level.spawns = vec![(100, 219)];
    level.cells[W * FLOOR..].fill(material(t, "Bedrock"));
    let stone = material(t, "Stone");
    match lane {
        Lane::Target => (),
        Lane::Wall | Lane::TwoWalls => {
            for row in level.cells.chunks_mut(W).take(FLOOR).skip(140) {
                row[WALL].fill(stone);
                if matches!(lane, Lane::TwoWalls) {
                    row[330..342].fill(stone);
                }
            }
        }
        Lane::Shelf => {
            for (y, row) in level.cells.chunks_mut(W).enumerate().take(280).skip(FLOOR) {
                row[135..270].fill(if y < 240 { stone } else { MatId::AIR });
            }
        }
    }
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    if matches!(lane, Lane::Target) {
        step(
            &mut sim,
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x: 180, y: 219 })),
                ..TickInput::default()
            },
        );
    }
    for _ in 0..10 {
        step(&mut sim, TickInput::default());
    }
    sim
}

fn step(sim: &mut Sim, input: TickInput) -> Vec<SimEvent> {
    let mut events = Vec::new();
    sim.tick(input, &mut events);
    for event in &events {
        assert!(
            !matches!(event, SimEvent::InputRejected { .. }),
            "{event:?}"
        );
    }
    events
}

#[test]
fn ignis_fuse_keeps_counting_after_landing_and_restores_mid_wait() {
    let (tables, books) = starters();
    let book = books.iter().find(|b| b.name == "Ignis").unwrap();
    let mut sim = arena(&tables, book, Lane::Target);
    let mut resting = None;
    for elapsed in 1..=90 {
        step(
            &mut sim,
            TickInput {
                aim: 0,
                act: (elapsed == 1).then_some(Act::Cast {
                    slot: 2,
                    power: 100,
                }),
                ..TickInput::default()
            },
        );
        let hash = sim.state_hash();
        let fuses: Vec<_> = sim.pending_fuses().collect();
        assert_eq!(
            sim.state_hash(),
            hash,
            "reading a timer cannot affect state"
        );
        if elapsed == 90 {
            assert!(fuses.is_empty());
            break;
        }
        assert_eq!(fuses.len(), 1);
        let (at, left, total) = fuses[0];
        assert_eq!((left, total), (90 - elapsed, 90));
        if elapsed >= 20 {
            assert_eq!(at, *resting.get_or_insert(at));
        }
        if elapsed == 45 {
            sim = Sim::restore(tables.clone(), &sim.snapshot()).unwrap();
            assert_eq!(sim.pending_fuses().next(), Some((at, left, total)));
        }
    }
}

// A frozen-world preview describes the opening flight. Later copies can
// hit fresh terrain and trigger payloads aren't part of the lead path.
#[derive(Default)]
struct GasPeaks {
    miasma: u64,
    brine: u64,
    ether: u64,
    steam: u64,
    flame: u64,
    gust: u64,
}

fn shoot(sim: &mut Sim, number: u8, degrees: u16) -> Vec<(u16, DamageCause)> {
    shoot_with_gas(sim, number, degrees).0
}

fn shoot_with_gas(sim: &mut Sim, number: u8, degrees: u16) -> (Vec<(u16, DamageCause)>, GasPeaks) {
    let slot = number - 1;
    let aim = degrees * 182;
    let mut preview = ShotPreview::default();
    sim.preview_shot(ArtificerId(0), slot, aim, 100, 120, &mut preview)
        .unwrap();
    assert!(!preview.path.is_empty(), "slot {number}");
    let mut damage = Vec::new();
    let mut gas = GasPeaks::default();
    for tick in 1..=120 {
        let events = step(
            sim,
            TickInput {
                aim,
                act: (tick == 1).then_some(Act::Cast { slot, power: 100 }),
                ..TickInput::default()
            },
        );
        if tick == 1 {
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, SimEvent::Cast { slot: s, .. } if *s == slot))
            );
            if !preview.instant {
                assert!(
                    sim.bodies().iter().any(|b| b.pos == preview.path[0]),
                    "slot {number} launch disagrees with preview"
                );
            }
        }
        if let Some(s) = sim.gas_snapshot() {
            let sum = |v: &[u16]| v.iter().map(|&d| u64::from(d)).sum::<u64>();
            gas.miasma = gas.miasma.max(sum(&s.miasma));
            gas.brine = gas.brine.max(sum(&s.brine));
            gas.ether = gas.ether.max(sum(&s.ether));
            gas.steam = gas.steam.max(sum(&s.steam));
            gas.flame = gas.flame.max(sum(&s.flame));
            gas.gust = gas.gust.max(sum(&s.gust));
        }
        for event in events {
            if let SimEvent::Damage {
                artificer: ArtificerId(1),
                cause,
                ..
            } = event
            {
                damage.push((tick, cause));
            }
        }
    }
    sim.check_actors().unwrap();
    sim.check_cells().unwrap();
    (damage, gas)
}

#[test]
fn every_starter_has_an_opening_attack_and_repeatable_options() {
    let (t, books) = starters();
    for book in books {
        let costs = validate_spellbook(&t, &book).unwrap();
        let cds: [_; sim::SLOTS] = std::array::from_fn(|i| {
            sim::spell_cooldown_turns(&t, &book.slot(i as u8).unwrap().0.0)
        });
        assert_eq!(
            costs.map(|c| sim::is_ultimate(c.pts)),
            [false, false, false, false, true, true, true],
            "{}",
            book.name
        );
        assert_eq!(cds[0], if book.name == "Zephyr" { 3 } else { 0 });
        assert!(cds.iter().filter(|&&cd| cd == 0).count() >= 2);
        let mut duel = MatchInit::duel(42, &t);
        duel.seats[0].spellbook = book.clone();
        let sim = Sim::new(t.clone(), &duel).unwrap();
        // S4 is the breach in every book. S1–S4 include the attacks checked below.
        assert_eq!(
            sim.artificers()[0].cooldowns,
            [0, 0, 0, 0, 1, 1, 1],
            "{}",
            book.name
        );
        duel.config.mode = MatchMode::Live;
        let live = Sim::new(t.clone(), &duel).unwrap();
        assert_eq!(
            live.live_cooldowns(ArtificerId(0)).unwrap().0,
            [0, 0, 0, 0, 900, 900, 900],
            "{}",
            book.name
        );
    }
}

#[test]
fn all_slots_preview_and_deliver_their_roles() {
    let (t, books) = starters();
    for book in books {
        for number in 1..=7 {
            let (spell, _) = book.slot(number - 1).unwrap();
            let targets = rune_targets(&t, &spell.0);
            let label = format!("{} {number}", book.name);
            assert!(
                targets[..spell.0.len()].iter().all(Option::is_some),
                "{label} dormant rune"
            );
            let mut sim = arena(&t, &book, Lane::Target);
            let role = (book.name.as_str(), number);
            let angle = if role == ("Geoclast", 3) { 10 } else { 0 };
            let (damage, gas) = shoot_with_gas(&mut sim, number, angle);
            let dealt = |cause| damage.iter().any(|&(_, c)| c == cause);
            let made = |name| {
                let mat = material(&t, name);
                sim.cells()[..W * FLOOR]
                    .iter()
                    .filter(|c| c.mat == mat)
                    .count()
            };
            use DamageCause::{Blast, Contact, Hit};
            let effective = match role {
                ("Ignis", 1) | ("Volta", 3) => dealt(Hit),
                ("Ignis", 2) | ("Geoclast", 1 | 2) => made("Stone") >= 500,
                ("Ignis", 3) => made("Brimstone") >= 300 && dealt(Blast),
                ("Ignis", 4) | ("Geoclast", 5 | 7) | ("Volta", 7) => damage.contains(&(1, Hit)),
                ("Ignis", 5) => dealt(Blast) && made("Oil") > 0,
                ("Ignis", 6) => dealt(Blast) && made("Lava") > 0,
                ("Ignis", 7) => made("Gunpowder") >= 500,
                ("Volta", 1) => made("Crystal") >= 500,
                ("Volta", 2) => made("Ice") >= 500,
                ("Volta", 4) => dealt(Hit) && dealt(Blast),
                ("Volta", 5 | 6) => {
                    made("Water") > 0
                        && dealt(Contact {
                            mat: material(&t, "Electricity"),
                        })
                }
                ("Vial", 1) => made("BouncyShroom") >= 500,
                ("Vial", 2) => {
                    dealt(Hit)
                        && dealt(Contact {
                            mat: material(&t, "Acid"),
                        })
                }
                ("Vial", 3) => made("BouncyShroom") >= 300 && dealt(Blast),
                ("Vial", 4) => made("Acid") > 0,
                ("Vial", 5) => made("ArcaneFlux") > 0 && dealt(Hit),
                ("Vial", 6) => made("Acid") > 0 && made("ToxicGas") > 0,
                ("Vial", 7) => dealt(Blast) && made("Acid") > 0,
                ("Geoclast", 3) => made("Sand") >= 500 && dealt(Blast),
                ("Geoclast", 4) => dealt(Blast),
                ("Geoclast", 6) => made("Metal") >= 500,
                ("Zephyr", 1) => gas.miasma > 0 && gas.flame > 0,
                ("Zephyr", 2) => gas.brine > 0,
                ("Zephyr", 3) => gas.ether > 0 && made("Snow") > 0,
                ("Zephyr", 4) => dealt(Blast),
                ("Zephyr", 5) => gas.brine > 0 && gas.gust > 0,
                ("Zephyr", 6) => gas.steam > 0,
                ("Zephyr", 7) => gas.steam > 0 && gas.miasma > 0,
                _ => panic!("unreviewed {label}"),
            };
            if book.name == "Zephyr" {
                println!(
                    "Zephyr {number}: miasma={} brine={} ether={} steam={} flame={} gust={} snow={} dmg={damage:?}",
                    gas.miasma,
                    gas.brine,
                    gas.ether,
                    gas.steam,
                    gas.flame,
                    gas.gust,
                    made("Snow")
                );
            }
            assert!(
                effective,
                "{label} missed its role, target damage {damage:?}"
            );
        }
    }
}

#[test]
fn fourth_spell_opens_a_contiguous_gap_through_stone() {
    let (t, books) = starters();
    for book in books {
        let shelf = book.name == "Volta";
        let mut sim = arena(&t, &book, if shelf { Lane::Shelf } else { Lane::Wall });
        shoot(&mut sim, 4, if book.name == "Vial" { 15 } else { 0 });
        // Count only clear lines spanning the obstacle after the rubble has fallen.
        let open = |x: usize, y: usize| {
            let mat = sim.cells()[y * W + x].mat;
            !matches!(
                t.materials[usize::from(mat.0)].phase,
                Phase::Solid | Phase::Powder
            )
        };
        let clear: Vec<bool> = if shelf {
            (135..270)
                .map(|x| (FLOOR..240).all(|y| open(x, y)))
                .collect()
        } else {
            (140..FLOOR)
                .map(|y| WALL.clone().all(|x| open(x, y)))
                .collect()
        };
        // A firing slit or shaft at least one character wide. Some cuts
        // are too short to walk through, especially after ash settles.
        let gap = clear
            .split(|line| !line)
            .map(<[bool]>::len)
            .max()
            .unwrap_or(0);
        println!("{} S4, largest clear span {gap} px", book.name);
        assert!(
            gap >= usize::from(ARTIFICER_W),
            "{} S4 left a {gap} px gap",
            book.name
        );
    }
}

#[test]
fn geoclast_freehand_opener_builds_where_planned() {
    let (t, books) = starters();
    let book = books.iter().find(|b| b.name == "Geoclast").unwrap();
    let mut sim = arena(&t, book, Lane::Target);
    let stroke = Stroke::from_slice(&[(140, 219), (140, 160), (155, 160)]).unwrap();
    let plan = sim.plan_stroke(ArtificerId(0), 0, &stroke).unwrap();
    assert!(!plan.truncated && plan.pixels.len() >= 70);
    step(
        &mut sim,
        TickInput {
            act: Some(Act::CastStroke { slot: 0, stroke }),
            ..TickInput::default()
        },
    );
    for _ in 0..30 {
        step(&mut sim, TickInput::default());
    }
    let stone = material(&t, "Stone");
    for (x, y) in plan.pixels {
        assert_eq!(
            sim.cells()[usize::from(y) * W + usize::from(x)].mat,
            stone,
            "hole at {x},{y}"
        );
    }
}

#[test]
fn forge_lance_bores_the_near_wall_and_hardens_the_far_one() {
    let (t, books) = starters();
    let book = books.iter().find(|b| b.name == "Geoclast").unwrap();
    let mut sim = arena(&t, book, Lane::TwoWalls);
    shoot(&mut sim, 5, 0);
    let row = &sim.cells()[213 * W..214 * W];
    assert!(
        row[WALL]
            .iter()
            .all(|c| c.mat != material(&t, "Stone") && c.mat != material(&t, "Metal"))
    );
    assert_eq!(row[330].mat, material(&t, "Metal"));
}
