//! A2 scenarios on the **shipped** content (`content/*.ron`): a real spell kills a artificer and
//! wins the match; touching liquids stains and burns. The sim's own `tests/scenarios.rs` covers
//! the turn machine in detail on its Phase 1 stub.

use std::sync::Arc;

use sim::tables::StatusKind;
use sim::{
    Act, ArtificerId, DamageKind, Level, MatId, MatchConfig, MatchInit, Needs, Outcome, SeatInit,
    Sim, SimEvent, Tables, TeamId, TickInput, TombstoneMask, TurnPhase,
};

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn mat(t: &Tables, name: &str) -> MatId {
    let i = t.materials.iter().position(|m| m.name == name);
    MatId(u8::try_from(i.expect("material exists")).expect("< 64"))
}

/// A 512×288 level with a bedrock floor (as `Level::flat`, but by name).
fn level(t: &Tables, spawns: Vec<(u16, u16)>) -> Level {
    let mut lv = Level::flat(512, 288);
    let bedrock = mat(t, "Bedrock");
    for c in &mut lv.cells[287 * 512..] {
        *c = bedrock;
    }
    lv.spawns = spawns;
    lv
}

fn duel(t: &Arc<Tables>, level: Level, hp: u16) -> Sim {
    let seat = |team| SeatInit {
        team: TeamId(team),
        artificers: 1,
        spellbook: t.default_spellbook.clone(),
        tombstone: TombstoneMask::SOLID,
    };
    let init = MatchInit {
        seed: 2, // first_seat(2, 2) == seat 0
        config: MatchConfig {
            hp,
            wind: sim::WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level,
        seats: vec![seat(0), seat(1)],
    };
    Sim::new(t.clone(), &init).expect("valid init")
}

fn tick(sim: &mut Sim, input: TickInput, all: &mut Vec<SimEvent>) {
    let i = match sim.needs() {
        Needs::Input(_) => input,
        _ => TickInput::default(),
    };
    sim.tick(i, all);
    sim.check_cells().expect("INV-4");
    sim.check_actors().expect("INV-5");
}

#[test]
fn ignis_mortar_kills_and_wins() {
    let t = tables();
    // Spawns 45 px apart so the caster clears Brimstone Mortar's Juice-2 blast radius (25 px + 12 px reach).
    let mut sim = duel(&t, level(&t, vec![(100, 286), (145, 286)]), 20);
    let mut ev = Vec::new();
    while sim.turn().phase != TurnPhase::Action {
        tick(&mut sim, TickInput::default(), &mut ev);
    }
    // Ignis spell 5 (slot 4), "Brimstone Mortar" (9 pts -> 3-turn cooldown), and both Ultimates
    // (slots 5..=6) start on cd 1 on Turn 1 (Q4-1, `artificer-spec.md` §2); pass round 1 for both
    // seats so they are ready on round 2.
    assert_eq!(
        sim.artificers()[0].cooldowns[4],
        1,
        "Q4-1: 3-CD standard spell starts on cd 1"
    );
    assert_eq!(
        sim.artificers()[0].cooldowns[5],
        1,
        "Ultimate U1 starts on cd 1"
    );
    assert_eq!(
        sim.artificers()[0].cooldowns[6],
        1,
        "Ultimate U2 starts on cd 1"
    );
    for _ in 0..2 {
        tick(
            &mut sim,
            TickInput {
                act: Some(Act::EndTurn),
                ..TickInput::default()
            },
            &mut ev,
        );
        while sim.turn().phase != TurnPhase::Action {
            tick(&mut sim, TickInput::default(), &mut ev);
        }
    }
    assert_eq!(sim.artificers()[0].cooldowns[4], 0, "ready on second turn");
    assert_eq!(
        sim.artificers()[0].cooldowns[5],
        0,
        "U1 ready on second turn"
    );
    assert_eq!(
        sim.artificers()[0].cooldowns[6],
        0,
        "U2 ready on second turn"
    );
    let cast = TickInput {
        buttons: 0,
        aim: 0,
        act: Some(Act::Cast {
            slot: 4,
            power: 100,
        }),
    };
    tick(&mut sim, cast, &mut ev);
    let w = sim.artificers()[0];
    assert_eq!(w.cooldowns[4], 3, "9–10 pts: 3 turns");
    for _ in 0..3000 {
        if matches!(sim.needs(), Needs::Finished(_)) {
            break;
        }
        tick(&mut sim, TickInput::default(), &mut ev);
    }
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Damage {
            artificer: ArtificerId(1),
            kind: DamageKind::Impact,
            ..
        }
    )));
    assert!(ev.iter().any(|e| matches!(e, SimEvent::Explosion { .. })));
    assert_eq!(sim.needs(), Needs::Finished(Outcome::Win(TeamId(0))));
}

#[test]
fn water_wets_and_lava_burns() {
    let t = tables();
    let mut lv = level(&t, vec![(100, 286), (300, 286)]);
    let (water, lava) = (mat(&t, "Water"), mat(&t, "Lava"));
    // A water pool round artificer 0, a lava pool round artificer 1 (both walled by bedrock).
    let bedrock = mat(&t, "Bedrock");
    for (x0, m) in [(90u16, water), (290, lava)] {
        for y in 270..287u16 {
            for x in x0..x0 + 20 {
                let edge = x == x0 || x == x0 + 19;
                lv.cells[usize::from(y) * 512 + usize::from(x)] = if edge { bedrock } else { m };
            }
        }
    }
    let mut sim = duel(&t, lv, 120);
    let mut ev = Vec::new();
    for _ in 0..60 {
        tick(&mut sim, TickInput::default(), &mut ev);
    }
    let w = sim.artificers();
    assert!(w[0].stains[StatusKind::Wet as usize] > 0, "wet");
    assert!(w[1].stains[StatusKind::Burning as usize] > 0, "burning");
    assert!(w[1].hp < 120, "lava contact damage");
    assert_eq!(w[0].hp, 120);
    assert!(ev.iter().any(|e| matches!(
        e,
        SimEvent::Damage {
            artificer: ArtificerId(1),
            kind: DamageKind::Burn,
            ..
        }
    )));
}

/// Every starter map, built the way a local match is (`local_start` → `resolve` → `Sim::new`):
/// artificers stand on their spawns (B2's feet-cell convention) without falling or taking
/// damage, and a random-input free-for-all keeps INV-4/5/6.
#[test]
fn starter_maps_spawn_artificers_on_their_feet() {
    let t = tables();
    let levels = content::builtin::levels().expect("starter maps decode");
    assert!(!levels.is_empty());
    for (name, data) in &levels {
        let seats: Vec<content::LocalSeat> = (0..4)
            .map(|i| content::LocalSeat {
                team: TeamId(i),
                spellbook: t.default_spellbook.clone(),
                skin: None,
            })
            .collect();
        let config = MatchConfig {
            mode: sim::MatchMode::FreeForAll,
            ..MatchConfig::duel()
        };
        let (start, blobs) =
            content::local_start(9, config, data, &seats).expect("local start builds");
        let init = content::resolve(&start, &blobs, &t).expect("resolves");
        let mut sim = Sim::new(t.clone(), &init).expect("valid init");
        let mut ev = Vec::new();
        for _ in 0..60 {
            tick(&mut sim, TickInput::default(), &mut ev);
        }
        for (w, &(x, y)) in sim.artificers().iter().zip(&init.level.spawns) {
            assert!(w.grounded, "{name}: wizard {:?} grounded", w.id);
            assert_eq!(w.hp, w.max_hp, "{name}: no damage at spawn");
            // Hitbox centre of an 8×14 box whose bottom-centre cell is the spawn.
            assert_eq!(
                (w.pos.x, w.pos.y),
                (i32::from(x), i32::from(y) - 6),
                "{name}: wizard {:?} stands on its spawn",
                w.id
            );
        }
        assert!(
            !ev.iter().any(|e| matches!(e, SimEvent::Landed { .. })),
            "{name}: nobody fell"
        );
        // A random-input match.
        for k in 0..3000u32 {
            let r = sim::rng::rng(9, k, 0, 0, 3);
            let act = match r >> 28 {
                0 => Some(Act::Cast {
                    slot: (r % 7) as u8,
                    power: ((r >> 8) % 100 + 1) as u8,
                }),
                1 => Some(Act::EndTurn),
                _ => None,
            };
            let input = TickInput {
                buttons: ((r >> 4) & 0x0F) as u8,
                aim: (r >> 12) as u16,
                act,
            };
            tick(&mut sim, input, &mut ev);
        }
    }
}
