//! Lights a layer of oil and counts how long it burns, on stone and on water.
use sim::{CellFlags, Level, MatId, MatchInit, MatchMode, Sim, TickInput, WindPreset};
use std::sync::Arc;

fn main() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let mat = |n: &str| MatId(t.materials.iter().position(|m| m.name == n).unwrap() as u8);
    let (stone, water, oil, fire) = (mat("Bedrock"), mat("Water"), mat("Oil"), mat("Fire"));
    let (w, h) = (160usize, 100usize);
    for (what, depth, slope) in [
        ("stone", 0, false),
        ("water 1", 1, false),
        ("water 3", 3, false),
        ("water 12", 12, false),
        ("sloshing water", 12, true),
    ] {
        for thick in [1usize, 3] {
            let (mut out, mut stuck, mut left, mut flames) = (vec![], 0, 0, 0u64);
            for seed in 0..12 {
                let mut init = MatchInit::duel(seed, &t);
                init.config.mode = MatchMode::Sandbox;
                init.config.wind = WindPreset::Calm;
                init.seats.truncate(1);
                init.level = Level::flat(w as u16, h as u16);
                init.level.spawns = vec![(12, 39)];
                let floor = 70;
                for (y, row) in init.level.cells.chunks_mut(w).enumerate() {
                    row.fill(MatId::AIR);
                    if y >= floor || y >= 40 {
                        row[..40].fill(stone);
                        row[120..].fill(stone);
                    }
                    if y >= floor {
                        row.fill(stone);
                    }
                    if y < floor && y + depth >= floor && !slope {
                        row[40..120].fill(water);
                    }
                    // The same water, all on the left: it runs back and forth.
                    if slope && y < floor && y + 2 * depth >= floor {
                        row[40..80].fill(water);
                    }
                    if y + depth + thick >= floor && y + depth < floor && !slope {
                        row[40..120].fill(oil);
                    }
                    if slope && y + 2 * depth + 2 * thick >= floor && y + 2 * depth < floor {
                        row[40..80].fill(oil);
                    }
                    if y + depth + thick + 1 == floor {
                        row[44..116].iter_mut().step_by(2).for_each(|c| {
                            if *c == MatId::AIR {
                                *c = fire
                            }
                        });
                    }
                }
                let mut s = Sim::new(t.clone(), &init).unwrap();
                let mut ev = vec![];
                let mut end = None;
                for tick in 0..3600u32 {
                    ev.clear();
                    s.tick(TickInput::default(), &mut ev);
                    let n = s
                        .cells()
                        .iter()
                        .filter(|c| c.mat == oil && c.flags.contains(CellFlags::BURNING))
                        .count();
                    flames += n as u64;
                    if n == 0 && tick > 5 {
                        end = Some(tick);
                        break;
                    }
                }
                left += s.cells().iter().filter(|c| c.mat == oil).count();
                match end {
                    Some(e) => out.push(e),
                    None => stuck += 1,
                }
            }
            out.sort_unstable();
            println!(
                "{what}, oil {thick} deep: burnt out after median {:?} worst {:?} ticks; still burning at 3600 in {stuck} of 12; oil left {left}; burning cell ticks {}",
                out.get(out.len() / 2),
                out.last(),
                flames / 12
            );
        }
    }
}
