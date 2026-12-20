//! Elemental plumes carry a light residue even without a Create Terrain rune.
//! Check real CA cells before they fall, dissolve, or react on a subsequent tick.
use sim::{Act, Level, MatId, MatchInit, MatchMode, ModuleRef, Sim, TickInput};
use std::sync::Arc;

#[test]
fn elemental_residue_settles_on_contact_and_explicit_coatings_replace_it() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let material = |id: &str| MatId(t.materials.iter().position(|m| m.name == id).unwrap() as u8);
    let rune = |id: &str, mat| ModuleRef {
        module: t.modules.iter().position(|m| m.id == id).unwrap() as u8,
        material: mat,
    };
    for (element, residue) in [
        ("Slime", "Slime"),
        ("HexOoze", "HexOoze"),
        ("Gunpowder", "Gunpowder"),
        ("Brimstone", "Brimstone"),
        ("Snow", "Snow"),
        ("Lava", "Ember"),
    ] {
        for coat in [false, true] {
            let mut init = MatchInit::duel(571, &t);
            init.config.mode = MatchMode::Sandbox;
            init.seats.truncate(1);
            init.level = Level::flat(160, 120);
            init.level.spawns = vec![(24, 93)];
            for y in 0..119 {
                init.level.cells[y * 160 + 98..y * 160 + 108].fill(material("Stone"));
            }
            let book = &mut init.seats[0].spellbook;
            for s in book.spells.iter_mut().chain(&mut book.ultimates) {
                s.0.clear();
            }
            let rail = &mut book.spells[0].0;
            rail.extend([rune("gas", None), rune("element", Some(material(element)))]);
            if coat {
                rail.push(rune("create_terrain", Some(material("Crystal"))));
            }
            let mut sim = Sim::new(t.clone(), &init).unwrap();
            let mut seen = false;
            let mut events = Vec::new();
            let expected = material(if coat { "Crystal" } else { residue });
            let incidental = material(residue);
            let lava = material("Lava");
            for i in 0..42 {
                sim.tick(
                    TickInput {
                        act: (i == 0).then_some(Act::Cast {
                            slot: 0,
                            power: 100,
                        }),
                        ..Default::default()
                    },
                    &mut events,
                );
                if i == 14 {
                    let flavor = sim.gas_snapshot().unwrap().flavor;
                    assert!(flavor.contains(&material(element).0));
                    let mut restored = Sim::restore(t.clone(), &sim.snapshot()).unwrap();
                    assert_eq!(sim.state_hash(), restored.state_hash());
                    assert_eq!(flavor, restored.gas_snapshot().unwrap().flavor);
                    sim = restored;
                }
                seen |= sim.cells().iter().any(|c| c.mat == expected);
                assert!(
                    !sim.cells()
                        .iter()
                        .any(|c| c.mat == lava || (coat && c.mat == incidental)),
                    "{element} leaked at tick {i}"
                );
            }
            assert!(seen, "{element} never settled with coat={coat}");
        }
    }
}
