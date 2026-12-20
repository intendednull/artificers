//! Pixel reactions and spell emitters share the same moving gas field.
use std::sync::Arc;

use sim::{
    Act, Level, MatId, MatchInit, MatchMode, ModuleRef, Sim, SpellRef, Tables, TickInput,
    WindPreset,
};

const WIDTH: u16 = 256;
const FLOOR: u16 = 116;

fn material(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).expect(name) as u8)
}

fn count(sim: &Sim, name: &str) -> usize {
    let mat = material(sim.tables(), name);
    sim.cells().iter().filter(|c| c.mat == mat).count()
}

fn lane(setup: impl FnOnce(&Tables, &mut Level)) -> Sim {
    let set = content::load(&content::builtin::files()).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    let mut init = MatchInit::duel(51, &t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.seats.truncate(1);
    let book = &mut init.seats[0].spellbook;
    book.spells
        .iter_mut()
        .chain(&mut book.ultimates)
        .for_each(|s| s.0.clear());
    book.spells[0] = SpellRef(
        ["gas", "steam"]
            .map(|id| ModuleRef {
                module: t.modules.iter().position(|m| m.id == id).unwrap() as u8,
                material: None,
            })
            .to_vec(),
    );
    let mut level = Level::flat(WIDTH, 144);
    level.spawns = vec![(24, FLOOR - 1)];
    level.cells[usize::from(FLOOR * WIDTH)..].fill(material(&t, "Bedrock"));
    setup(&t, &mut level);
    init.level = level;
    Sim::new(t, &init).unwrap()
}

fn interface(above: &str, below: &str) -> Sim {
    let mut sim = lane(|tables, level| {
        for (y, name) in [(FLOOR - 2, above), (FLOOR - 1, below)] {
            let start = usize::from(y * WIDTH + 96);
            level.cells[start..start + 64].fill(material(tables, name));
        }
    });
    assert!(sim.gas_snapshot().is_none());
    for _ in 0..6 {
        sim.tick(TickInput::default(), &mut Vec::new());
    }
    sim
}

#[test]
fn quenched_lava_leaves_stone_and_a_steam_cloud() {
    let sim = interface("Water", "Lava");
    let field = sim.gas_snapshot().expect("vapor from the reaction");
    assert!(count(&sim, "Stone") > 0);
    assert!(field.steam.iter().any(|&v| v > 0));
    assert_eq!(
        count(&sim, "Steam"),
        0,
        "do not duplicate the vapor in the pixel grid"
    );
}

#[test]
fn acid_corroding_metal_vents_miasma() {
    let sim = interface("Acid", "Metal");
    let field = sim.gas_snapshot().expect("vapor from the reaction");
    assert!(count(&sim, "Metal") < 64);
    assert!(field.miasma.iter().any(|&v| v > 0));
    assert_eq!(count(&sim, "ToxicGas"), 0);
}

#[test]
fn a_steam_spell_condenses_only_against_ice_and_survives_restore() {
    for wall in ["Ice", "Stone"] {
        let mut sim = lane(|tables, level| {
            for y in 64..FLOOR {
                let start = usize::from(y * WIDTH + 92);
                level.cells[start..start + 8].fill(material(tables, wall));
            }
        });
        assert_eq!(count(&sim, "Water"), 0);
        let mut events = Vec::new();
        sim.tick(
            TickInput {
                act: Some(Act::Cast {
                    slot: 0,
                    power: 100,
                }),
                ..TickInput::default()
            },
            &mut events,
        );
        for _ in 0..4 {
            sim.tick(TickInput::default(), &mut events);
        }
        assert!(sim.gas_snapshot().unwrap().steam.iter().any(|&v| v > 0));
        let mut restored = Sim::restore(sim.tables().clone(), &sim.snapshot()).unwrap();
        for _ in 0..32 {
            sim.tick(TickInput::default(), &mut events);
            restored.tick(TickInput::default(), &mut events);
        }
        assert_eq!(count(&sim, "Water") > 0, wall == "Ice", "wall {wall}");
        assert_eq!(count(&sim, "Steam"), 0);
        assert_eq!(sim.state_hash(), restored.state_hash());
    }
}
