//! Paired cost for the Gallows prototype. Identical single-threaded V8
//! inputs on the authored map and a Large stress fixture. No rendering.
use sim::{MatId, MatchInit, MatchMode, Sim, Tables, TeamId, TickInput};
use std::{sync::Arc, time::Instant};

fn main() {
    let (t, books) = harness::play::content().unwrap();
    let levels = content::builtin::levels().unwrap();
    let map = |id| {
        levels
            .iter()
            .find(|(name, _)| *name == id)
            .unwrap()
            .1
            .to_sim()
    };
    let small = map("gallows_bridges");
    let mut large = map("sunken_orchard");
    // Keep the Orchard size, most of its active terrain and six original
    // spawns. Put the Gallows rig in its top left for this stress test only.
    for y in 70..=173 {
        let a = y * 1024 + 72;
        let b = y * 512 + 72;
        large.cells[a..a + 368].copy_from_slice(&small.cells[b..b + 368]);
    }
    for level in [small, large] {
        let mut init = MatchInit::duel(400, &t);
        init.config.mode = MatchMode::Live;
        init.config.hp = 30000;
        init.level = level;
        init.seats = (0..init.level.spawns.len())
            .map(|i| {
                let mut s = init.seats[0].clone();
                s.team = TeamId(i as u8);
                s.spellbook = books[i % 5].clone();
                s
            })
            .collect();
        let mut results = [vec![], vec![], vec![], vec![], vec![], vec![]];
        for n in 0..16 {
            for off in 0..2 {
                let on = (off + n) % 2;
                let mut tables: Tables = (*t).clone();
                tables.materials[4].collapses = on == 1;
                let mut sim = Sim::new(Arc::new(tables), &init).unwrap();
                assert_eq!(sim.rig_counts()[0], 5 * on as u8);
                let idle = vec![TickInput::default(); init.seats.len()];
                let mut ev = vec![];
                for _ in 0..60 {
                    ev.clear();
                    sim.tick_multi(&idle, &mut ev);
                }
                for (group, count) in [120, 32, 100].into_iter().enumerate() {
                    if group == 1 {
                        for y in 76..=89 {
                            sim.paint_cell(239, y, MatId::AIR);
                        }
                        for (x, y) in [(91, 79), (419, 79), (79, 153), (431, 153)] {
                            for i in [x, x + 1] {
                                sim.paint_cell(i, y, MatId::AIR);
                            }
                        }
                    }
                    let before = Instant::now();
                    for _ in 0..count {
                        ev.clear();
                        sim.tick_multi(&idle, &mut ev);
                    }
                    let ns = before.elapsed().as_nanos() / count;
                    if n >= 4 {
                        results[group * 2 + on].push(ns);
                    }
                    if n == 4 {
                        println!(
                            "phase {} {on} {group} {:?} {} {}",
                            init.level.w,
                            sim.rig_counts(),
                            sim.snapshot().len(),
                            sim.state_hash()
                        );
                    }
                }
            }
        }
        for (i, mut times) in results.into_iter().enumerate() {
            times.sort_unstable();
            println!(
                "ns {} {} {} {} {}",
                init.level.w, i, times[1], times[6], times[10]
            );
        }
    }
}
