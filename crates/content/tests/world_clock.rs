//! The world of a turn-based match runs for a fixed time from each cast or pass. While somebody aims, sand and water
//! still settle, but nothing burns, reacts, decays or drifts.
use sim::{
    Act, DamageKind, Level, MatId, MatchInit, Sim, SimEvent, SuddenDeath, Tables, TickInput,
    TurnPhase, WindPreset,
};
use std::sync::Arc;

fn tables() -> Arc<Tables> {
    Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
}

fn mat(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8)
}

/// Two players on a stone floor at y 200, with blocks of material above it.
fn scene(blocks: &[(&str, [u16; 4])]) -> Sim {
    scene_with(3, "ball", blocks)
}

/// The same with a seed, and `spell` in everybody's first slot.
fn scene_with(seed: u64, spell: &str, blocks: &[(&str, [u16; 4])]) -> Sim {
    let t = tables();
    let mut init = MatchInit::duel(seed, &t);
    for seat in &mut init.seats {
        *seat.spellbook.slot_mut(0).unwrap().0 = content::starter::recipe(&t, 0, spell).unwrap();
    }
    init.config.hp = 1_000;
    init.config.wind = WindPreset::Calm;
    init.config.phase_ticks.action = Some(100_000);
    init.config.sudden_death = SuddenDeath {
        calamity: None,
        start_round: 8,
    };
    init.level = Level::flat(512, 288);
    init.level.spawns = vec![(100, 199), (400, 199)];
    let stone = mat(&t, "Stone");
    for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
        row.fill(if y >= 200 { stone } else { MatId::AIR });
        for (name, [x0, y0, x1, y1]) in blocks {
            if (usize::from(*y0)..=usize::from(*y1)).contains(&y) {
                row[usize::from(*x0)..=usize::from(*x1)].fill(mat(&t, name));
            }
        }
    }
    let mut sim = Sim::new(t, &init).unwrap();
    while sim.turn().phase != TurnPhase::Action {
        sim.tick(TickInput::default(), &mut vec![]);
    }
    sim
}

fn count(sim: &Sim, name: &str) -> usize {
    let m = mat(sim.tables(), name);
    sim.cells().iter().filter(|c| c.mat == m).count()
}

fn wait(sim: &mut Sim, ticks: u32) -> Vec<SimEvent> {
    let mut out = vec![];
    for _ in 0..ticks {
        sim.tick(TickInput::default(), &mut out);
    }
    out
}

fn pass(sim: &mut Sim) {
    let end = TickInput {
        act: Some(Act::EndTurn),
        ..TickInput::default()
    };
    sim.tick(end, &mut vec![]);
}

#[test]
fn while_somebody_aims_sand_falls_and_fire_waits() {
    let mut sim = scene(&[
        ("Wood", [200, 180, 230, 199]),
        ("Fire", [200, 176, 230, 179]),
        ("Smoke", [250, 100, 260, 110]),
        ("Sand", [300, 100, 310, 110]),
    ]);
    let before = ["Wood", "Fire", "Smoke", "Sand"].map(|n| count(&sim, n));
    assert!(before.iter().all(|n| *n > 0), "{before:?}");
    assert!(sim.world_stands());
    let smoke = |sim: &Sim| {
        let m = mat(sim.tables(), "Smoke");
        sim.cells().iter().position(|c| c.mat == m).unwrap() / 512
    };
    let top = smoke(&sim);
    wait(&mut sim, 900);
    assert_eq!(smoke(&sim), top, "smoke hangs still");
    assert_eq!(
        ["Wood", "Fire", "Smoke", "Sand"].map(|n| count(&sim, n)),
        before
    );
    let sand = mat(sim.tables(), "Sand");
    let lowest = sim.cells().iter().rposition(|c| c.mat == sand).unwrap() / 512;
    assert_eq!(lowest, 199, "the sand lies on the floor");
    // The pass sets it going, for five seconds.
    pass(&mut sim);
    assert!(!sim.world_stands());
    let mut ran = 1;
    while !sim.world_stands() {
        wait(&mut sim, 1);
        ran += 1;
    }
    assert_eq!(ran, u32::from(sim::WORLD_TICKS_PER_TURN));
    assert!(count(&sim, "Wood") < before[0]);
    assert!(smoke(&sim) < top, "and rises");
}

/// However many grains go off, each tick feels one explosion.
#[test]
fn a_barrel_of_gunpowder_is_one_explosion_a_tick() {
    let mut sim = scene(&[
        ("Gunpowder", [105, 180, 130, 199]),
        ("Fire", [118, 176, 121, 179]),
    ]);
    let powder = sim.tables().materials[usize::from(mat(sim.tables(), "Gunpowder").0)]
        .name
        .clone();
    pass(&mut sim);
    let mut hits = std::collections::BTreeMap::<u32, (u32, u32)>::new();
    for tick in 0..300 {
        for e in wait(&mut sim, 1) {
            if let SimEvent::Damage {
                artificer,
                amount,
                kind: DamageKind::Blast,
                ticked,
                ..
            } = e
                && artificer.0 == 0
            {
                assert!(ticked, "a chain, not a shot");
                let hit = hits.entry((tick + 1) / sim::DAMAGE_TICK).or_default();
                hit.0 += u32::from(amount);
                hit.1 += 1;
            }
        }
    }
    println!("{powder}: {hits:?}");
    assert!(!hits.is_empty(), "it went off next to them");
    assert!(
        hits.values().all(|(hp, n)| (*hp, *n) == (30, 1)),
        "{hits:?}"
    );
}

/// Powder painted onto embers goes off within the world's time after the cast, however long its painter aimed: the
/// embers neither cool nor fall asleep meanwhile.
#[test]
fn powder_painted_onto_embers_goes_off_after_any_thought() {
    for seed in 0..6 {
        for think in [0, 40, 600, 2_000] {
            let mut sim = scene_with(
                seed,
                "brush:Gunpowder",
                &[
                    ("Ember", [140, 196, 156, 199]),
                    ("Ember", [344, 196, 360, 199]),
                ],
            );
            let me = sim.turn().active_seat.unwrap().0;
            let glowing = count(&sim, "Ember");
            wait(&mut sim, think);
            assert_eq!(
                count(&sim, "Ember"),
                glowing,
                "none cooled in {think} ticks"
            );
            let x = if me == 0 { 140 } else { 344 };
            let points = [(x, 194), (x + 16, 194)];
            let paint = TickInput {
                act: Some(Act::CastStroke {
                    slot: 0,
                    stroke: sim::Stroke::from_slice(&points).unwrap(),
                }),
                ..TickInput::default()
            };
            let mut out = vec![];
            sim.tick(paint, &mut out);
            assert!(!sim.world_stands(), "the stroke was cast: {out:?}");
            let mut at = None;
            for tick in 1..u32::from(sim::WORLD_TICKS_PER_TURN) {
                let went_off = |e: &SimEvent| matches!(e, SimEvent::Explosion { .. });
                if at.is_none() && wait(&mut sim, 1).iter().any(went_off) {
                    at = Some(tick);
                }
            }
            println!("seed {seed}, {think} ticks of thought: off after {at:?}");
            assert!(at.is_some_and(|t| t <= 120), "seed {seed}, {think}: {at:?}");
        }
    }
}

/// A bolt and a shot's own blast are direct; the discharge of a cloud and what a cloud does are the world's.
#[test]
fn events_tell_the_world_s_damage_from_direct_hits() {
    let mut seen = std::collections::BTreeSet::new();
    for spell in [
        "ball explosive",
        "line element:Electricity",
        "gas element:Electricity",
    ] {
        for aim in [0u16, 32_768] {
            let mut sim = scene_with(3, spell, &[]);
            let cast = TickInput {
                aim,
                act: Some(Act::Cast {
                    slot: 0,
                    power: 100,
                }),
                ..TickInput::default()
            };
            // Beside the rival, so that everything reaches them.
            let (me, foe) = (sim.turn().active_seat.unwrap().0, sim.artificers());
            let gap = foe[0].pos.x.abs_diff(foe[1].pos.x);
            let towards = if me == 0 { aim == 0 } else { aim != 0 };
            if !towards {
                continue;
            }
            let walk = if me == 0 {
                sim::buttons::RIGHT
            } else {
                sim::buttons::LEFT
            };
            for _ in 0..2_000 {
                let w = sim.artificers();
                if w[0].pos.x.abs_diff(w[1].pos.x) <= 50 || gap <= 50 {
                    break;
                }
                let step = TickInput {
                    buttons: walk,
                    ..TickInput::default()
                };
                sim.tick(step, &mut vec![]);
            }
            let mut out = vec![];
            sim.tick(cast, &mut out);
            out.extend(wait(&mut sim, 299));
            for e in out {
                if let SimEvent::Damage {
                    kind,
                    cause,
                    ticked,
                    ..
                } = e
                {
                    let direct = matches!(
                        cause,
                        sim::DamageCause::Hit | sim::DamageCause::Fall | sim::DamageCause::Slam
                    );
                    assert!(!(direct && ticked), "{spell}: {kind:?} {cause:?}");
                    seen.insert((spell, kind, ticked));
                }
            }
        }
    }
    println!("{seen:?}");
    assert!(
        seen.contains(&("ball explosive", DamageKind::Blast, false)),
        "{seen:?}"
    );
    assert!(
        !seen.contains(&("ball explosive", DamageKind::Blast, true)),
        "{seen:?}"
    );
    assert!(
        seen.iter().any(|s| s.0.starts_with("line") && !s.2),
        "{seen:?}"
    );
    assert!(
        seen.contains(&("gas element:Electricity", DamageKind::Shock, true)),
        "{seen:?}"
    );
}
