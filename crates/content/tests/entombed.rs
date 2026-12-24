//! Nobody stays inside solid rock (INV-6). A buried player is lifted out; at the top edge of the map,
//! where there is nowhere left to lift them, the rock crumbles around them.
use sim::{
    Act, Level, MatId, MatchInit, MatchMode, Phase, SandboxOp, Sim, SimEvent, StampKind, Tables,
    TickInput, buttons,
};
use std::sync::{Arc, OnceLock};

/// Ticks it may take from being buried to being free: the climb, and a third of a second.
const SOON: u32 = 60;

fn tables() -> Arc<Tables> {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    })
    .clone()
}

fn mat(name: &str) -> MatId {
    let t = tables();
    MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8)
}

fn sandbox(level: Level, recipe: &str) -> Sim {
    let t = tables();
    let mut init = MatchInit::duel(3, &t);
    init.config.mode = MatchMode::Sandbox;
    init.level = level;
    let book = &mut init.seats[0].spellbook;
    let all = book.spells.iter_mut().chain(&mut book.ultimates);
    all.for_each(|s| s.0.clear());
    book.spells[0] = content::starter::recipe(&t, 0, recipe).unwrap();
    Sim::new(t, &init).unwrap()
}

/// `name` with rock from the top down to row 60 round the first player, who sits in a snug pocket
/// just under the roof.
fn pocket(name: &str, rock: &str, recipe: &str) -> Sim {
    let levels = content::builtin::levels().unwrap();
    let mut level = levels.iter().find(|(n, _)| *n == name).unwrap().1.to_sim();
    let w = usize::from(level.w);
    let x = 226;
    level.spawns[0] = (x as u16, 24);
    for (i, cell) in level.cells.iter_mut().enumerate() {
        let (cx, cy) = (i % w, i / w);
        if cy < 60 && cx.abs_diff(x) < 60 {
            let inside = cx.abs_diff(x) <= 5 && (8..24).contains(&cy);
            *cell = if inside { MatId::AIR } else { mat(rock) };
        }
    }
    sandbox(level, recipe)
}

fn step(sim: &mut Sim, act: Option<Act>, buttons: u8, events: &mut Vec<SimEvent>) {
    let input = TickInput {
        act,
        buttons,
        ..TickInput::default()
    };
    sim.tick(input, events);
}

/// Rock forms in the pocket: one pebble across the player's middle.
fn bury(sim: &mut Sim, rock: &str, events: &mut Vec<SimEvent>) {
    for _ in 0..10 {
        step(sim, None, 0, events);
    }
    let at = sim.artificers()[0].pos;
    events.clear();
    let paint = SandboxOp::Paint {
        x: at.x as u16,
        y: at.y as u16,
        mat: mat(rock),
        radius: 4,
    };
    step(sim, Some(Act::Sandbox(paint)), 0, events);
}

fn in_rock(sim: &Sim) -> bool {
    let (t, at, w) = (tables(), sim.artificers()[0].pos, usize::from(sim.size().0));
    (at.y - 6..=at.y + 6).any(|y| {
        let cell = sim.cells()[y as usize * w + at.x as usize];
        t.mat(cell.mat).unwrap().phase == Phase::Solid
    })
}

fn crumbled(events: &[SimEvent]) -> usize {
    let hole = |e: &&SimEvent| {
        matches!(
            e,
            SimEvent::Stamp {
                kind: StampKind::Erase,
                ..
            }
        )
    };
    events.iter().filter(hole).count()
}

/// Found by random building spells on this arena: a pebble in a snug pocket under the roof lifted
/// the player into the roof, for the rest of the match.
#[test]
fn a_player_lifted_into_the_roof_of_frozen_reliquary_gets_out() {
    let mut sim = pocket("frozen_reliquary", "Stone", "ball");
    let mut events = vec![];
    bury(&mut sim, "Stone", &mut events);
    let rock = |s: &Sim| s.cells().iter().filter(|c| c.mat == mat("Stone")).count();
    let before = rock(&sim);
    let mut longest = 0;
    let mut inside = 0;
    for _ in 0..300 {
        step(&mut sim, None, 0, &mut events);
        inside = if in_rock(&sim) { inside + 1 } else { 0 };
        longest = longest.max(inside);
        sim.check_actors().unwrap();
    }
    assert!((15..=30).contains(&longest), "in rock for {longest} ticks");
    assert_eq!(crumbled(&events), 1, "one hole, once");
    let hole = usize::from(sim::ARTIFICER_W * sim::ARTIFICER_H);
    let gone = before - rock(&sim);
    assert!(gone > 0 && gone <= hole, "{gone} of {hole} cells");
}

#[test]
fn unbreakable_rock_moves_them_to_the_nearest_free_place() {
    let mut sim = pocket("frozen_reliquary", "Bedrock", "ball");
    let mut events = vec![];
    bury(&mut sim, "Bedrock", &mut events);
    let from = sim.artificers()[0].pos;
    for _ in 0..SOON {
        step(&mut sim, None, 0, &mut events);
        sim.check_actors().unwrap();
    }
    let to = sim.artificers()[0].pos;
    assert!(!in_rock(&sim), "at {to:?}");
    assert!((to.x - from.x).abs() <= 80, "near by: {from:?} to {to:?}");
}

/// Solid rock everywhere: nothing to find, and nothing breaks.
#[test]
fn a_map_of_bedrock_is_harmless() {
    let mut level = Level::flat(512, 288);
    level.cells.fill(mat("Bedrock"));
    let mut sim = sandbox(level, "ball");
    let mut events = vec![];
    for _ in 0..200 {
        step(&mut sim, None, 0, &mut events);
    }
    sim.check_cells().unwrap();
}

/// A blast frees them before the rock crumbles, and then they can walk.
#[test]
fn a_blast_gets_you_out() {
    let mut sim = pocket("frozen_reliquary", "Stone", "ball explosive");
    let mut events = vec![];
    bury(&mut sim, "Stone", &mut events);
    while !in_rock(&sim) || sim.artificers()[0].pos.y > 7 {
        step(&mut sim, None, 0, &mut events);
    }
    step(
        &mut sim,
        Some(Act::Cast { slot: 0, power: 80 }),
        0,
        &mut events,
    );
    for _ in 0..SOON {
        step(&mut sim, None, 0, &mut events);
    }
    assert!(!in_rock(&sim));
    assert_eq!(crumbled(&events), 0, "no need to wait for the rock");
    let from = sim.artificers()[0].pos.x;
    for _ in 0..60 {
        step(&mut sim, None, buttons::RIGHT, &mut events);
    }
    assert!(sim.artificers()[0].pos.x >= from + 8, "from {from}");
}

/// The hole is their own size, and pushing against its walls never makes another: this is not a way to
/// tunnel.
#[test]
fn the_hole_is_no_digging_tool() {
    for keys in [
        buttons::RIGHT,
        buttons::HOVER,
        buttons::LEFT | buttons::HOVER,
    ] {
        let mut sim = pocket("frozen_reliquary", "Stone", "ball");
        let mut events = vec![];
        bury(&mut sim, "Stone", &mut events);
        for _ in 0..600 {
            step(&mut sim, None, keys, &mut events);
        }
        assert_eq!(crumbled(&events), 1, "keys {keys}");
    }
}

/// A save made inside the rock, before it crumbles, plays on the same way.
#[test]
fn a_save_inside_the_rock_plays_on_the_same() {
    let mut sim = pocket("frozen_reliquary", "Stone", "ball");
    let mut events = vec![];
    bury(&mut sim, "Stone", &mut events);
    for _ in 0..10 {
        step(&mut sim, None, 0, &mut events);
    }
    assert!(in_rock(&sim) && crumbled(&events) == 0, "not yet");
    let mut saved = Sim::restore(tables(), &sim.snapshot()).unwrap();
    for _ in 0..60 {
        step(&mut sim, None, 0, &mut events);
        step(&mut saved, None, 0, &mut vec![]);
        assert_eq!(sim.state_hash(), saved.state_hash());
    }
    assert_eq!(crumbled(&events), 1);
}

/// The only free place is one snug hole at the far end of the largest map. The search looks at part of the
/// map at a time, and still finds it.
#[test]
fn the_only_free_place_on_a_huge_map_is_found_in_the_end() {
    let mut level = Level::flat(1024, 576);
    for (i, cell) in level.cells.iter_mut().enumerate() {
        let (x, y) = (i % 1024, i / 1024);
        let hole = (901..901 + usize::from(sim::ARTIFICER_W)).contains(&x)
            && (503..503 + usize::from(sim::ARTIFICER_H)).contains(&y);
        *cell = if hole { MatId::AIR } else { mat("Bedrock") };
    }
    level.spawns[0] = (100, 14);
    let mut sim = sandbox(level, "ball");
    let mut events = vec![];
    for _ in 0..20 * 64 {
        step(&mut sim, None, 0, &mut events);
    }
    assert!(
        sim.artificers()[0].pos.y > 500,
        "{:?}",
        sim.artificers()[0].pos
    );
    sim.check_actors().unwrap();
}
