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

/// Solid groups of eight cells or more inside the masks that touch nothing outside them.
fn afloat(s: &Sim, masks: &[&sim::pieces::Mask]) -> usize { afloat_at(s, masks).0 }
/// The largest such group, its box and what it is made of.
fn afloat_at(s: &Sim, masks: &[&sim::pieces::Mask]) -> (usize, [usize; 4], [u32; 32]) {
    let (w, h) = (usize::from(s.size().0), usize::from(s.size().1));
    let t = tables();
    let solid: Vec<bool> = s.cells().iter().map(|c| t.mat(c.mat).is_some_and(|p| matches!(p.phase, sim::Phase::Solid | sim::Phase::Powder))).collect();
    let mut inside = vec![false; w * h];
    for m in masks { for i in 0..m.cells.len() { let (x, y) = m.position(i); if m.cells[i] != MatId::AIR { inside[usize::from(y) * w + usize::from(x)] = true; } } }
    let mut solid = solid;
    // Contents still in place carry their decorations.
    for m in masks { for i in 0..m.cells.len() { let (x, y) = m.position(i); let c = usize::from(y) * w + usize::from(x); solid[c] |= m.cells[i] != MatId::AIR && s.cells()[c].mat == m.cells[i]; } }
    let mut seen = vec![false; w * h];
    let mut worst = (0, [0; 4], [0; 32]);
    for a in 0..w * h {
        if !solid[a] || seen[a] || !inside[a] { continue; }
        let (mut todo, mut n, mut out) = (vec![a], 0, false);
        let (mut b, mut mats) = ([w, h, 0, 0], [0u32; 32]);
        seen[a] = true;
        while let Some(i) = todo.pop() {
            n += 1;
            out |= !inside[i];
            let (x, y) = (i % w, i / w);
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            mats[usize::from(s.cells()[i].mat.0) & 31] += 1;
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 { continue; }
                let j = ny as usize * w + nx as usize;
                if solid[j] && !seen[j] { seen[j] = true; todo.push(j); }
            }
        }
        if !out && n > worst.0 { worst = (n, b, mats); }
    }
    worst
}

fn sweep(id: &str) {
    let t = tables();
    let key = level(id).to_sim().piece_set.unwrap();
    let set = t.piece_sets.iter().find(|s| s.level == key).unwrap();
    let masks: Vec<_> = set.pieces.iter().flat_map(|p| std::iter::once(&p.body).chain(p.supports.iter().map(|a| &a.strip))).collect();
    let (mut n, mut fell, mut bad) = (0, 0, vec![]);
    for (k, p) in set.pieces.iter().enumerate() {
        let m = &p.body;
        for x in (m.x + 1..m.x + m.w - 2).step_by(usize::from((m.w / 10).max(4))) {
            let mut s = world(id);
            fill(&mut s, x, m.y, 2, m.h, 0);
            for _ in 0..200 { tick(&mut s); s.check_cells().unwrap(); s.check_actors().unwrap(); }
            n += 1;
            fell += u32::from(s.piece_counts()[2] > 0);
            let f = afloat(&s, &masks);
            if f >= 8 || s.piece_counts()[1] > 0 { bad.push((k, x - m.x, f, s.piece_counts())); }
        }
    }
    println!("sweep {id}: {n} cuts, {fell} fell, afloat {bad:?}");
}
#[test]
fn sweep_gallows() { sweep(G); }
#[test]
fn sweep_apothecary() { sweep("drowned_apothecary"); }
#[test]
fn sweep_reliquary() { sweep("frozen_reliquary"); }

#[test]
fn what_floats_after_the_crossbar_falls() {
    let t = tables();
    let key = level(G).to_sim().piece_set.unwrap();
    let set = t.piece_sets.iter().find(|s| s.level == key).unwrap();
    let masks: Vec<_> = set.pieces.iter().flat_map(|p| std::iter::once(&p.body).chain(p.supports.iter().map(|a| &a.strip))).collect();
    let m = masks[0];
    for dx in [1u16, 17, 21, 25] {
        let mut s = world(G);
        fill(&mut s, m.x + dx, m.y, 2, m.h, 0);
        let (mut counts, mut size) = ([9; 3], 0);
        for t in 0..900 {
            tick(&mut s);
            let f = afloat_at(&s, &masks);
            if s.piece_counts() != counts || (f.0 >= 8) != (size >= 8) || t == 899 {
                let mats: Vec<_> = f.2.iter().enumerate().filter(|(_, n)| **n > 0).collect();
                println!("floats dx={dx} t={t} {:?} falling {:?} group {} box {:?} mats {mats:?}", s.piece_counts(), s.falling_pieces().collect::<Vec<_>>(), f.0, f.1);
            }
            counts = s.piece_counts();
            size = f.0;
        }
    }
}

#[test]
fn the_turn_waits_for_the_fall() {
    for release in [false, true] {
        let mut s = Sim::new(tables(), &init(&level(G))).unwrap();
        while !matches!(s.needs(), sim::Needs::Input(_)) { tick(&mut s); }
        let mut e = vec![];
        s.tick(TickInput { act: Some(Act::Cast { slot: 0, power: 30 }), aim: 2700, ..Default::default() }, &mut e);
        let mut cut = false;
        let mut log = vec![];
        let first = s.turn().turn;
        for t in 0..1200 {
            if release && !cut && s.turn().phase == sim::TurnPhase::Chaos && s.turn().ticks_in_phase >= 80 {
                fill(&mut s, 91, 79, 2, 1, 0);
                cut = true;
                log.push((t, s.turn().phase, s.turn().ticks_in_phase, s.piece_counts()));
            }
            let was = (s.turn().phase, s.piece_counts());
            tick(&mut s);
            if was != (s.turn().phase, s.piece_counts()) { log.push((t, s.turn().phase, s.turn().ticks_in_phase, s.piece_counts())); }
            if s.turn().turn > first { break; }
        }
        println!("turn waits release={release} cut={cut}: {log:?}");
    }
}
#[test]
fn sweep_powder_mill() { sweep("powder_mill"); }
#[test]
fn sweep_crystal_conduit() { sweep("crystal_conduit"); }
#[test]
fn sweep_alchemists_cistern() { sweep("alchemists_cistern"); }
#[test]
fn sweep_volcanic_forge() { sweep("volcanic_forge"); }
#[test]
fn sweep_acid_catacombs() { sweep("acid_catacombs"); }
#[test]
fn sweep_skyforge_aqueducts() { sweep("skyforge_aqueducts"); }
#[test]
fn sweep_obsidian_spire() { sweep("obsidian_spire"); }
#[test]
fn sweep_belltower_foundry() { sweep("belltower_foundry"); }
#[test]
fn sweep_sunken_orchard() { sweep("sunken_orchard"); }
#[test]
fn chip_powder_mill() { chip("powder_mill"); }
#[test]
fn idle_powder_mill() { idle("powder_mill"); }
#[test]
fn chip_crystal_conduit() { chip("crystal_conduit"); }
#[test]
fn idle_crystal_conduit() { idle("crystal_conduit"); }
#[test]
fn chip_alchemists_cistern() { chip("alchemists_cistern"); }
#[test]
fn idle_alchemists_cistern() { idle("alchemists_cistern"); }
#[test]
fn chip_volcanic_forge() { chip("volcanic_forge"); }
#[test]
fn idle_volcanic_forge() { idle("volcanic_forge"); }
#[test]
fn chip_acid_catacombs() { chip("acid_catacombs"); }
#[test]
fn idle_acid_catacombs() { idle("acid_catacombs"); }
#[test]
fn chip_skyforge_aqueducts() { chip("skyforge_aqueducts"); }
#[test]
fn idle_skyforge_aqueducts() { idle("skyforge_aqueducts"); }
#[test]
fn chip_obsidian_spire() { chip("obsidian_spire"); }
#[test]
fn idle_obsidian_spire() { idle("obsidian_spire"); }
#[test]
fn chip_belltower_foundry() { chip("belltower_foundry"); }
#[test]
fn idle_belltower_foundry() { idle("belltower_foundry"); }
#[test]
fn chip_sunken_orchard() { chip("sunken_orchard"); }
#[test]
fn idle_sunken_orchard() { idle("sunken_orchard"); }
#[test]
fn chip_gallows_bridges() { chip("gallows_bridges"); }
#[test]
fn idle_gallows_bridges() { idle("gallows_bridges"); }
#[test]
fn chip_drowned_apothecary() { chip("drowned_apothecary"); }
#[test]
fn idle_drowned_apothecary() { idle("drowned_apothecary"); }
#[test]
fn chip_frozen_reliquary() { chip("frozen_reliquary"); }
#[test]
fn idle_frozen_reliquary() { idle("frozen_reliquary"); }

/// Nobody touches anything for 3000 ticks.
fn idle(id: &str) {
    let mut s = world(id);
    let start = s.piece_counts();
    for t in 0..3000 {
        tick(&mut s);
        if s.piece_counts() != start { println!("idle {id}: {start:?} becomes {:?} at {t}", s.piece_counts()); return; }
    }
    println!("idle {id}: still {start:?}");
}

/// Carve a loose 4 x 3 frame chip off each piece, let it land, then cut every support.
fn chip(id: &str) {
    let t = tables();
    let key = level(id).to_sim().piece_set.unwrap();
    let set = t.piece_sets.iter().find(|s| s.level == key).unwrap();
    for (k, p) in set.pieces.iter().enumerate() {
        let m = &p.body;
        let solid = |x: u16, y: u16| m.at(x, y).is_some_and(|i| p.frame[i]);
        // The lowest solid 4 x 2 block (8 cells) of the frame.
        let spot = (m.y..m.y + m.h - 1).rev().flat_map(|y| (m.x..m.x + m.w - 3).map(move |x| (x, y)))
            .find(|&(x, y)| (0..4).all(|i| (0..2).all(|j| solid(x + i, y + j))));
        let Some((x, y)) = spot else { println!("chip {id} {k}: no 4 x 2 block"); continue; };
        let mut s = world(id);
        for j in y.saturating_sub(1)..=y + 2 { for i in x.saturating_sub(1)..=x + 4 {
            if !((x..x + 4).contains(&i) && (y..y + 2).contains(&j)) && m.at(i, j).is_some_and(|c| m.cells[c] != MatId::AIR) { s.paint_cell(i, j, MatId::AIR); }
        } }
        let e = tick(&mut s);
        let bell = e.iter().any(|e| matches!(e, SimEvent::SupportLost { bell: true, .. }));
        let after = s.piece_counts();
        for _ in 0..150 { tick(&mut s); }
        let landed = s.piece_counts();
        for a in &p.supports { for i in 0..a.strip.cells.len() { if a.strip.cells[i] != MatId::AIR { let (x, y) = a.strip.position(i); s.paint_cell(x, y, MatId::AIR); } } }
        for _ in 0..200 { tick(&mut s); }
        let left = p.occupied.iter().filter(|&&i| { let i = usize::from(i); let (x, y) = m.position(i); p.frame[i] && s.cells()[usize::from(y) * usize::from(s.size().0) + usize::from(x)].mat == m.cells[i] }).count();
        println!("chip {id} {k} at {x},{y}: chipped {after:?} bell {bell}, landed {landed:?}, all supports gone {:?}, frame still in place {left} of {}", s.piece_counts(), p.frame.iter().filter(|f| **f).count());
    }
}

/// The one group the sweep of the bell still reports.
#[test]
fn bell_leftover() {
    let t = tables();
    let key = level("belltower_foundry").to_sim().piece_set.unwrap();
    let set = t.piece_sets.iter().find(|s| s.level == key).unwrap();
    let masks: Vec<_> = set.pieces.iter().flat_map(|p| std::iter::once(&p.body).chain(p.supports.iter().map(|a| &a.strip))).collect();
    let m = masks[0];
    let mut s = world("belltower_foundry");
    fill(&mut s, m.x + 71, m.y, 2, m.h, 0);
    for k in 1..=600 {
        tick(&mut s);
        if k % 25 == 0 {
            let f = afloat_at(&s, &masks);
            let mats: Vec<_> = f.2.iter().enumerate().filter(|(_, n)| **n > 0).collect();
            println!("bell71 {k} group {} box {:?} mats {mats:?} {:?}", f.0, f.1, s.piece_counts());
        }
    }
}

fn ropes(id: &str) {
    let t = tables();
    let key = level(id).to_sim().piece_set.unwrap();
    let set = t.piece_sets.iter().find(|s| s.level == key).unwrap();
    let masks: Vec<_> = set.pieces.iter().flat_map(|p| std::iter::once(&p.body).chain(p.supports.iter().map(|a| &a.strip))).collect();
    let (mut n, mut bad) = (0, vec![]);
    for (k, p) in set.pieces.iter().enumerate() {
        for (j, a) in p.supports.iter().enumerate() {
            let m = &a.strip;
            for step in 1..4 {
                let mut s = world(id);
                if m.h >= m.w || matches!(a.anchor, sim::pieces::Edge::Top | sim::pieces::Edge::Bottom) { fill(&mut s, m.x, m.y + m.h * step / 4, m.w, 1, 0); } else { fill(&mut s, m.x + m.w * step / 4, m.y, 1, m.h, 0); }
                for k in 0..200 { tick(&mut s); s.check_cells().unwrap(); s.check_actors().unwrap(); if k % 3 == 0 && s.piece_counts()[1] > 0 { assert!(Sim::restore(tables(), &s.snapshot()).is_ok(), "{id} {k}"); } }
                n += 1;
                let f = afloat_at(&s, &masks);
                if f.0 >= 3 || s.piece_counts()[1] > 0 { bad.push((k, j, step, f.0, f.1, s.piece_counts())); }
            }
        }
    }
    println!("ropes {id}: {n} cuts, afloat {bad:?}");
}
#[test]
fn ropes_powder_mill() { ropes("powder_mill"); }
#[test]
fn ropes_crystal_conduit() { ropes("crystal_conduit"); }
#[test]
fn ropes_alchemists_cistern() { ropes("alchemists_cistern"); }
#[test]
fn ropes_volcanic_forge() { ropes("volcanic_forge"); }
#[test]
fn ropes_acid_catacombs() { ropes("acid_catacombs"); }
#[test]
fn ropes_skyforge_aqueducts() { ropes("skyforge_aqueducts"); }
#[test]
fn ropes_obsidian_spire() { ropes("obsidian_spire"); }
#[test]
fn ropes_belltower_foundry() { ropes("belltower_foundry"); }
#[test]
fn ropes_sunken_orchard() { ropes("sunken_orchard"); }
#[test]
fn ropes_gallows_bridges() { ropes("gallows_bridges"); }
#[test]
fn ropes_drowned_apothecary() { ropes("drowned_apothecary"); }
#[test]
fn ropes_frozen_reliquary() { ropes("frozen_reliquary"); }

/// Every map on fire and leaking: whatever state that reaches must restore.
fn blaze(id: &str) {
    let t = tables();
    let key = level(id).to_sim().piece_set.unwrap();
    let set = t.piece_sets.iter().find(|s| s.level == key).unwrap();
    let (mut n, mut fell) = (0, 0);
    for round in 0..4u16 {
        let mut s = world(id);
        for (k, p) in set.pieces.iter().enumerate() {
            let m = &p.body;
            // A slanted cut, a hole and fire, differently on each round.
            for y in 0..m.h { let x = (y * (round + 1) / 2 + k as u16 * 3 + round * 7) % m.w; s.paint_cell(m.x + x, m.y + y, MatId(if round % 2 == 0 { 0 } else { 26 })); }
            fill(&mut s, m.x, m.y.saturating_sub(2), m.w, 2, 26);
            for a in &p.supports { let q = &a.strip; let y = q.y + (q.h * (round + 1)) / 5; if round != 1 { for x in q.x..q.x + q.w { s.paint_cell(x, y, MatId(0)); } } }
        }
        for k in 0..400 {
            tick(&mut s);
            if s.piece_counts()[1] > 0 || k % 40 == 0 { assert!(Sim::restore(t.clone(), &s.snapshot()).is_ok(), "{id} round {round} tick {k}"); n += 1; }
        }
        fell += s.piece_counts()[2];
    }
    println!("blaze {id}: {n} restores, {fell} spent");
}
#[test]
fn blaze_powder_mill() { blaze("powder_mill"); }
#[test]
fn blaze_crystal_conduit() { blaze("crystal_conduit"); }
#[test]
fn blaze_alchemists_cistern() { blaze("alchemists_cistern"); }
#[test]
fn blaze_volcanic_forge() { blaze("volcanic_forge"); }
#[test]
fn blaze_acid_catacombs() { blaze("acid_catacombs"); }
#[test]
fn blaze_skyforge_aqueducts() { blaze("skyforge_aqueducts"); }
#[test]
fn blaze_obsidian_spire() { blaze("obsidian_spire"); }
#[test]
fn blaze_belltower_foundry() { blaze("belltower_foundry"); }
#[test]
fn blaze_sunken_orchard() { blaze("sunken_orchard"); }
#[test]
fn blaze_gallows_bridges() { blaze("gallows_bridges"); }
#[test]
fn blaze_drowned_apothecary() { blaze("drowned_apothecary"); }
#[test]
fn blaze_frozen_reliquary() { blaze("frozen_reliquary"); }
