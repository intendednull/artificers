//! What a caster throws flies through sparks in the air. A payload still goes off on them, and embers
//! that lie on something stop everything.
use std::sync::{Arc, OnceLock};

use sim::{Act, Level, MatId, MatchInit, Needs, Sim, SimEvent, Tables, TickInput};

fn tables() -> Arc<Tables> {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    })
    .clone()
}

/// What each ray of one level cast hits on open stone, with `embers` painted before the caster.
fn hits(recipe: &str, embers: impl Fn(usize, usize) -> bool) -> Vec<String> {
    let t = tables();
    let id = |name: &str| MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8);
    let mut init = MatchInit::duel(2, &t);
    init.level = Level::flat(640, 320);
    for (i, cell) in init.level.cells.iter_mut().enumerate() {
        let (x, y) = (i % 640, i / 640);
        if (256..319).contains(&y) {
            *cell = id("Stone");
        } else if embers(x, y) {
            *cell = id("Ember");
        }
    }
    init.level.spawns = vec![(100, 256), (500, 256)];
    for seat in &mut init.seats {
        let book = &mut seat.spellbook;
        book.spells
            .iter_mut()
            .chain(&mut book.ultimates)
            .for_each(|s| s.0.clear());
        book.spells[0] = content::starter::recipe(&t, 0, recipe).unwrap();
    }
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut events = Vec::new();
    while !matches!(sim.needs(), Needs::Input(_)) {
        sim.tick(TickInput::default(), &mut events);
    }
    events.clear();
    let cast = TickInput {
        act: Some(Act::Cast { slot: 0, power: 90 }),
        ..TickInput::default()
    };
    sim.tick(cast, &mut events);
    for _ in 0..120 {
        sim.tick(TickInput::default(), &mut events);
    }
    events
        .iter()
        .filter_map(|e| match e {
            SimEvent::Impact { mat, .. } => t.mat(*mat).map(|m| m.name.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_level_exploding_fan_is_not_set_off_by_its_own_sparks() {
    let hits = hits("ball straight explosive split split split split", |_, _| {
        false
    });
    assert!(
        !hits.is_empty() && !hits.contains(&"Ember".into()),
        "{hits:?}"
    );
}

#[test]
fn a_heap_of_embers_still_stops_a_ball() {
    let heap = |x: usize, y: usize| (150..180).contains(&x) && (236..256).contains(&y);
    assert_eq!(hits("ball straight explosive", heap)[0], "Ember");
}

#[test]
fn a_payload_still_goes_off_in_the_embers_of_its_carrier() {
    let hits = hits(
        "ball explosive on_impact ball explosive split split split",
        |_, _| false,
    );
    assert!(hits.contains(&"Ember".into()), "{hits:?}");
}
