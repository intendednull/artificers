//! Review probes for the suspended pieces. Prints first, asserts little.
use sim::{Act, MatId, MatchConfig, MatchInit, MatchMode, SandboxOp, Sim, SimEvent, Tables, TeamId, TickInput};
use std::sync::{Arc, OnceLock};

fn tables() -> Arc<Tables> {
    static T: OnceLock<Arc<Tables>> = OnceLock::new();
    T.get_or_init(|| Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())).clone()
}
fn level(id: &str) -> content::LevelData {
    content::builtin::levels().unwrap().into_iter().find(|(n, _)| *n == id).unwrap().1
}
fn init(data: &content::LevelData) -> MatchInit {
    let t = tables();
    let seats = [0, 1].map(|i| content::LocalSeat { team: TeamId(i), spellbook: t.default_spellbook.clone(), skin: None });
    let (start, blobs) = content::local_start(4, MatchConfig::duel(), data, &seats).unwrap();
    content::resolve(&start, &blobs, &t).unwrap()
}
fn world(id: &str) -> Sim {
    let mut i = init(&level(id));
    i.config.mode = MatchMode::Sandbox;
    i.seats.truncate(1);
    Sim::new(tables(), &i).unwrap()
}
fn tick(s: &mut Sim) -> Vec<SimEvent> {
    let mut e = Vec::new();
    s.tick(TickInput::default(), &mut e);
    e
}
fn fill(s: &mut Sim, x: u16, y: u16, w: u16, h: u16, m: u8) {
    for j in y..y + h { for i in x..x + w { s.paint_cell(i, j, MatId(m)); } }
}
fn count(s: &Sim) -> [u32; 32] {
    let mut n = [0; 32];
    for c in s.cells() { n[usize::from(c.mat.0) & 31] += 1; }
    n
}
/// Runs until nothing falls: ticks, how far the last falling piece got, and what is under it.
fn fall(name: &str, s: &mut Sim) {
    let mut path = vec![];
    let mut err = String::new();
    for t in 0..400 {
        let f: Vec<_> = s.falling_pieces().collect();
        if f.is_empty() && t > 3 { println!("{name}: stopped after {t}, counts {:?}, path {:?} {err}", s.piece_counts(), path.last()); return; }
        if let Some(&p) = f.first() { path.push(p); }
        tick(s);
        if let Err(e) = s.check_cells() { err = format!("{t}: cells {e:?}"); }
        if let Err(e) = s.check_actors() { err = format!("{t}: actors {e:?}"); }
    }
    println!("{name}: still falling {:?} {err}", path.last());
}
const G: &str = "gallows_bridges";

/// Drops the acid vial (88..97, 83..94) over open air; `spoil` sets the scene first.
fn vial(name: &str, spoil: impl Fn(&mut Sim)) {
    let mut s = world(G);
    fill(&mut s, 91, 79, 2, 1, 0);
    for _ in 0..12 { tick(&mut s); }
    println!("{name}: at {:?}", s.falling_pieces().next());
    spoil(&mut s);
    fall(name, &mut s);
}

#[test]
fn one_grain_in_the_air() {
    vial("vial plain", |_| {});
    vial("vial, one sand grain 6 px below", |s| {
        let (_, _, row) = s.falling_pieces().next().unwrap();
        s.paint_cell(92, row + 6, MatId(9));
    });
    vial("vial, one ash 2 px below", |s| {
        let (_, _, row) = s.falling_pieces().next().unwrap();
        s.paint_cell(88, row + 2, MatId(14));
    });
}

#[test]
fn a_leak_and_a_shard() {
    vial("vial, 1 px hole in the base", |s| {
        let (_, _, row) = s.falling_pieces().next().unwrap();
        s.paint_cell(92, row, MatId(0));
    });
    vial("vial, one base cell broken to snow", |s| {
        let (_, _, row) = s.falling_pieces().next().unwrap();
        s.paint_cell(92, row, MatId(12));
    });
    vial("vial, one lid cell broken to snow", |s| {
        let (_, _, row) = s.falling_pieces().next().unwrap();
        s.paint_cell(92, row - 9, MatId(12));
    });
    for hole in [false, true] {
        let mut s = world("drowned_apothecary");
        fill(&mut s, 209, 26, 2, 1, 0);
        for _ in 0..10 { tick(&mut s); }
        let (lo, _, row) = s.falling_pieces().next().unwrap();
        println!("shelf at {lo} {row}");
        if hole { fill(&mut s, lo + 19, row - 3, 1, 4, 0); }
        fall(if hole { "gunpowder shelf, 1 px hole under the box" } else { "gunpowder shelf plain" }, &mut s);
    }
}

#[test]
fn burning() {
    // Bridge: some of its planks have burnt to embers before the ends go.
    for (name, embers) in [("bridge plain", false), ("bridge with 3 embers in the planks", true)] {
        let mut s = world(G);
        if embers { for x in [200, 205, 210] { s.paint_cell(x, 133, MatId(11)); } }
        fill(&mut s, 177, 126, 1, 12, 0);
        fill(&mut s, 230, 118, 1, 10, 0);
        fall(name, &mut s);
    }
    // Real fire along the deck, no cut at all.
    let mut s = world(G);
    fill(&mut s, 178, 124, 50, 4, 26);
    fill(&mut s, 185, 128, 20, 3, 26);
    let mut last = [0; 3];
    for t in 0..1500 {
        tick(&mut s);
        if s.piece_counts() != last {
            last = s.piece_counts();
            println!("fire {t}: {last:?} falling {:?}", s.falling_pieces().collect::<Vec<_>>());
        }
    }
    // The crossbar on fire: does it fall free or stick on its own embers?
    let mut s = world(G);
    fill(&mut s, 238, 72, 34, 4, 26);
    fill(&mut s, 236, 84, 2, 20, 26);
    let mut last = [0; 3];
    for t in 0..1500 {
        tick(&mut s);
        if s.piece_counts() != last {
            last = s.piece_counts();
            println!("crossbar fire {t}: {last:?} falling {:?}", s.falling_pieces().collect::<Vec<_>>());
        }
    }
}

#[test]
fn a_cut_through_the_body() {
    let mut s = world(G);
    fill(&mut s, 200, 120, 2, 20, 0);
    for _ in 0..60 { tick(&mut s); }
    println!("bridge cut in the middle: {:?}", s.piece_counts());
    fill(&mut s, 230, 118, 1, 10, 0);
    for _ in 0..60 { tick(&mut s); }
    println!("then its right end too: {:?}", s.piece_counts());
    let mut s = world(G);
    fill(&mut s, 242, 74, 2, 26, 0);
    for _ in 0..60 { tick(&mut s); }
    println!("crossbar cut 2 px beside its post: {:?}", s.piece_counts());
}

#[test]
fn nothing_is_lost_through_a_pool() {
    // The vial with oil sinks through water, air and smoke. Every cell is counted each tick.
    let mut s = world(G);
    fill(&mut s, 86, 98, 14, 3, 22);
    for y in 103..108 { fill(&mut s, 60, y, 60, 1, 15); }
    fill(&mut s, 91, 79, 2, 1, 0);
    let mut was = count(&s);
    let mut seen = vec![];
    while s.piece_counts()[2] == 0 && s.tick_count() < 300 {
        tick(&mut s);
        let now = count(&s);
        for m in [4, 7, 15, 16, 17] {
            if now[m] != was[m] { seen.push((s.tick_count(), m, was[m], now[m], s.falling_pieces().next())); }
        }
        was = now;
    }
    println!("pool: {seen:?}");
}

#[test]
fn restores_agree_on_every_tick() {
    for (id, cuts) in [(G, vec![(238u16, 95u16, 2u16, 1u16), (91, 79, 2, 1), (177, 126, 1, 12), (230, 118, 1, 10)]), ("frozen_reliquary", vec![(68, 88, 2, 1), (92, 86, 2, 1)])] {
        let mut s = world(id);
        for (x, y, w, h) in cuts { fill(&mut s, x, y, w, h, 0); }
        let mut n = 0;
        for _ in 0..120 {
            let mut copy = Sim::restore(tables(), &s.snapshot()).unwrap();
            assert_eq!(tick(&mut s), tick(&mut copy));
            assert_eq!(s.state_hash(), copy.state_hash());
            n += 1;
        }
        println!("{id}: {n} restores agree, {:?}", s.piece_counts());
    }
}

#[test]
fn bodies_under_and_inside() {
    for x in (238..278).step_by(3) {
        for y in [100u16, 108, 117] {
            let mut s = world(G);
            let mut e = vec![];
            s.tick(TickInput { act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x, y })), ..Default::default() }, &mut e);
            fill(&mut s, 238, 97, 2, 1, 0);
            let mut hits = vec![];
            let mut bad = None;
            for t in 0..90 {
                for e in tick(&mut s) {
                    if let SimEvent::Damage { artificer, kind: sim::DamageKind::Impact, amount, .. } = e { hits.push((t, artificer.0, amount)); }
                }
                if let Err(e) = s.check_actors() { bad = Some(format!("{t} {e:?}")); }
            }
            println!("dummy {x},{y}: {hits:?} {:?} {bad:?}", s.piece_counts());
        }
    }
}

#[test]
fn other_maps_stay_out() {
    let t = tables();
    let mut m = level(G);
    let same = content::LevelData::from_blob(&m.to_blob().unwrap()).unwrap();
    println!("round trip {:?}", same.to_sim().piece_set.is_some());
    m.meta.title.push('x');
    println!("other title {:?}", m.to_sim().piece_set.is_some());
    let mut m = level(G);
    m.meta.spawns.swap(0, 1);
    println!("spawns swapped {:?}", m.to_sim().piece_set.is_some());
    println!("sets {}, bytes {}", t.piece_sets.len(), t.piece_sets.iter().map(|s| s.pieces.iter().map(|p| p.body.cells.len()).sum::<usize>()).sum::<usize>());
}
