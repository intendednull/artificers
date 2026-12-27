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
    scene_at([100, 400], seed, spell, blocks)
}

/// The same with the players at these places.
fn scene_at(x: [u16; 2], seed: u64, spell: &str, blocks: &[(&str, [u16; 4])]) -> Sim {
    let t = tables();
    let mut init = MatchInit::duel(seed, &t);
    for seat in &mut init.seats {
        for slot in 0..sim::SLOTS as u8 {
            // The whole budget is for the first one.
            let recipe = if slot == 0 { spell } else { "ball" };
            let recipe = content::starter::recipe(&t, slot.into(), recipe).unwrap();
            *seat.spellbook.slot_mut(slot).unwrap().0 = recipe;
        }
        let gust = |u: &sim::tables::UtilityProps| u.kind == sim::tables::UtilityKind::Gust;
        let i = t.utilities.iter().position(gust).unwrap();
        seat.spellbook.swift = sim::UtilityId(i as u8);
    }
    init.config.hp = 1_000;
    init.config.wind = WindPreset::Calm;
    init.config.phase_ticks.action = Some(100_000);
    init.config.sudden_death = SuddenDeath {
        calamity: None,
        start_round: 8,
    };
    init.level = Level::flat(512, 288);
    init.level.spawns = x.map(|x| (x, 199)).to_vec();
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

fn pass_with(sim: &mut Sim, act: Act, aim: u16) {
    let input = TickInput {
        aim,
        act: Some(act),
        ..TickInput::default()
    };
    sim.tick(input, &mut vec![]);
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
        hits.values().all(|(hp, n)| (*hp, *n) == (20, 1)),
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

/// Player 1 at x 300 throws `spell` towards player 0 at x 120, `up` tenths of a degree, and then player 0 aims.
fn after_a_throw(spell: &str, up: i32) -> Sim {
    let mut sim = scene_at([120, 300], 3, spell, &[]);
    assert_eq!(sim.turn().active_seat, Some(sim::SeatId(1)));
    let throw = TickInput {
        // Half a turn is to the left; more than that is down.
        aim: (32_768 - up * 65_536 / 3_600) as u16,
        act: Some(Act::Cast {
            slot: 0,
            power: 100,
        }),
        ..TickInput::default()
    };
    sim.tick(throw, &mut vec![]);
    while sim.turn().phase != TurnPhase::Action {
        sim.tick(TickInput::default(), &mut vec![]);
    }
    assert_eq!(sim.turn().active_seat, Some(sim::SeatId(0)));
    assert!(sim.world_stands());
    sim
}

fn walk(sim: &mut Sim, buttons: u8, ticks: u32) -> Vec<SimEvent> {
    let mut out = vec![];
    for _ in 0..ticks {
        let step = TickInput {
            buttons,
            ..TickInput::default()
        };
        sim.tick(step, &mut out);
    }
    out
}

fn explodes(out: &[SimEvent]) -> bool {
    out.iter().any(|e| matches!(e, SimEvent::Explosion { .. }))
}

/// A mine on the ground, stuck or sticky, goes off under whoever walks up to it while they aim, and that hit is direct.
#[test]
fn a_mine_watches_while_somebody_aims() {
    for spell in [
        "ball straight when_near ball explosive",
        "ball straight sticky when_near ball explosive",
    ] {
        let mut sim = after_a_throw(spell, -55);
        assert_eq!(sim.bodies().len(), 1, "{spell}: it lies there");
        let mine = sim.bodies()[0].pos.x;
        assert!(
            (170..260).contains(&mine),
            "{spell}: between them, at {mine}"
        );
        assert!(!explodes(&wait(&mut sim, 300)), "{spell}: nobody is near");
        let mut out = vec![];
        for _ in 0..600 {
            out.extend(walk(&mut sim, sim::buttons::RIGHT, 1));
            if explodes(&out) {
                break;
            }
        }
        assert!(explodes(&out), "{spell}: walked right over it");
        assert_eq!(sim.turn().phase, TurnPhase::Action, "{spell}");
        assert!(sim.world_stands(), "{spell}: and the world still stands");
        out.extend(wait(&mut sim, 60));
        let mut hits = out.iter().filter_map(|e| match e {
            SimEvent::Damage {
                artificer, ticked, ..
            } if artificer.0 == 0 => Some(*ticked),
            _ => None,
        });
        assert_eq!(hits.next(), Some(false), "{spell}: a direct hit");
    }
}

/// What sticks to a player moves with them while they aim: a mine, and a bomb whose fuse waits meanwhile.
#[test]
fn what_sticks_to_a_player_follows_while_they_aim() {
    for spell in [
        "ball straight sticky when_near ball explosive",
        "ball straight sticky duration_up duration_up timed_fuse ball explosive",
    ] {
        let mut sim = after_a_throw(spell, 0);
        assert_eq!(sim.bodies().len(), 1, "{spell}: it sticks");
        let gap = |sim: &Sim| {
            let (b, w) = (sim.bodies()[0].pos, sim.artificers()[0].pos);
            (b.x - w.x, b.y - w.y)
        };
        let (from, before) = (sim.artificers()[0].pos.x, gap(&sim));
        assert!(
            before.0.abs() <= 12 && before.1.abs() <= 14,
            "{spell}: {before:?}"
        );
        let left = sim.pending_fuses().next();
        for _ in 0..60 {
            assert!(!explodes(&walk(&mut sim, sim::buttons::LEFT, 1)), "{spell}");
            assert_eq!(gap(&sim), before, "{spell}");
        }
        assert!(
            sim.artificers()[0].pos.x < from - 20,
            "{spell}: they walked"
        );
        let still = sim.pending_fuses().next();
        assert_eq!(
            left.map(|f| (f.1, f.2)),
            still.map(|f| (f.1, f.2)),
            "{spell}"
        );
        assert_eq!(left.is_some(), spell.contains("timed_fuse"), "{spell}");
    }
}

/// Every fuse at rest waits, whatever it lies in, and burns on after the pass: a ball on the floor, a sticky one, and the
/// mark that a line leaves behind.
#[test]
fn a_fuse_at_rest_waits_and_then_burns_on() {
    for (spell, up) in [
        ("ball duration_up duration_up timed_fuse ball", -55),
        (
            "ball straight sticky duration_up duration_up timed_fuse ball",
            -55,
        ),
        ("line duration_up duration_up timed_fuse ball", 300),
    ] {
        let mut sim = after_a_throw(spell, up);
        let left = |sim: &Sim| sim.pending_fuses().next().map(|f| f.1);
        let before = left(&sim).unwrap_or_else(|| panic!("{spell}: no fuse"));
        wait(&mut sim, 500);
        assert_eq!(left(&sim), Some(before), "{spell}");
        pass(&mut sim);
        wait(&mut sim, 99);
        assert_eq!(left(&sim), Some(before - 100), "{spell}");
        let mut released = false;
        for _ in 0..2_000 {
            released |= wait(&mut sim, 1)
                .iter()
                .any(|e| matches!(e, SimEvent::BodySpawned { .. }));
            if sim.turn().phase == TurnPhase::Action {
                pass(&mut sim);
            }
        }
        assert!(released, "{spell}: it goes off in the end");
    }
}

/// A charge falls when what it lies on is gone, also while somebody aims.
#[test]
fn a_resting_charge_falls_when_its_floor_goes() {
    let mut sim = after_a_throw("ball duration_up duration_up timed_fuse ball", -55);
    let at = sim.bodies()[0].pos;
    for y in 200..230 {
        for x in at.x - 12..at.x + 12 {
            sim.paint_cell(x as u16, y, MatId::AIR);
        }
    }
    wait(&mut sim, 90);
    assert!(sim.world_stands());
    assert!(
        sim.bodies()[0].pos.y > at.y + 15,
        "{:?} from {at:?}",
        sim.bodies()[0].pos
    );
}

/// A Gust Wave blows a cloud away while its caster still aims, and only that: nobody is hurt or pushed by the gas.
#[test]
fn a_gust_moves_a_waiting_cloud_at_once() {
    let mut sim = scene_with(3, "gas element:Slime duration_up", &[]);
    let me = sim.turn().active_seat.unwrap().0;
    pass_with(
        &mut sim,
        Act::Cast {
            slot: 0,
            power: 100,
        },
        if me == 0 { 0 } else { 32_768 },
    );
    while sim.turn().phase != TurnPhase::Action {
        wait(&mut sim, 1);
    }
    let cloud = |sim: &Sim| sim.gas_snapshot().map(|g| g.brine.clone());
    let before = cloud(&sim).expect("a cloud");
    wait(&mut sim, 200);
    assert_eq!(cloud(&sim).as_ref(), Some(&before), "it stands");
    let hp: Vec<_> = sim.artificers().iter().map(|w| w.hp).collect();
    let other = sim.artificers()[usize::from(me)].pos;
    pass_with(
        &mut sim,
        Act::Swift { power: 100 },
        if me == 0 { 32_768 } else { 0 },
    );
    assert_eq!(sim.turn().phase, TurnPhase::Action);
    wait(&mut sim, 60);
    let after = cloud(&sim);
    assert_ne!(after.as_ref(), Some(&before), "blown away");
    wait(&mut sim, 200);
    assert_eq!(cloud(&sim), after, "and it stands again");
    assert_eq!(
        sim.artificers().iter().map(|w| w.hp).collect::<Vec<_>>(),
        hp
    );
    assert!(
        (sim.artificers()[usize::from(me)].pos.x - other.x).abs() < 40,
        "the gust itself may push"
    );
}

/// A black hole that lasts over turns doesn't pull on a player who only thinks.
#[test]
fn a_lasting_black_hole_waits_too() {
    let mut sim = after_a_throw(
        "line black_hole force_up force_up duration_up duration_up",
        -30,
    );
    assert!(sim.active_phenomena().next().is_some(), "it is there");
    // It has drawn them in. They walk off unhindered and come to rest.
    let drawn = sim.artificers()[0].pos.x;
    walk(&mut sim, sim::buttons::LEFT, 45);
    wait(&mut sim, 60);
    let at = sim.artificers()[0].pos;
    assert!(at.x < drawn - 15, "{drawn} to {}", at.x);
    wait(&mut sim, 600);
    assert_eq!(sim.artificers()[0].pos, at);
    pass(&mut sim);
    wait(&mut sim, 200);
    assert!(
        sim.artificers()[0].pos.x > at.x + 5,
        "after the pass it pulls again"
    );
}
