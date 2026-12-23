//! Lights a layer of oil and counts how long it burns, on stone and on water.
use sim::{CellFlags, Level, MatId, MatchInit, MatchMode, Sim, TickInput, WindPreset};
use std::sync::Arc;

fn main() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let mat = |n: &str| MatId(t.materials.iter().position(|m| m.name == n).unwrap() as u8);
    let (stone, water, oil, fire) = (mat("Bedrock"), mat("Water"), mat("Oil"), mat("Fire"));
    let (w, h) = (160usize, 100usize);
    // How many of ten cells of the surface row are water, and whether water runs in from the left.
    for (what, wet, pour) in [
        ("oil on stone", 0, false),
        ("oil on water", 0, true),
        ("surface 1/10 water", 1, true),
        ("surface 3/10 water", 3, true),
        ("surface 6/10 water", 6, true),
        ("surface 9/10 water", 9, true),
    ] {
        for inflow in [false, true] {
            if !pour && inflow {
                continue;
            }
            let (mut out, mut stuck, mut left, mut flames, mut lit) = (vec![], 0, 0, 0u64, 0);
            for seed in 0..12u64 {
                let mut init = MatchInit::duel(seed, &t);
                init.config.mode = MatchMode::Sandbox;
                init.config.wind = WindPreset::Calm;
                init.seats.truncate(1);
                init.level = Level::flat(w as u16, h as u16);
                init.level.spawns = vec![(12, 39)];
                for (y, row) in init.level.cells.chunks_mut(w).enumerate() {
                    row.fill(if y >= 70 { stone } else { MatId::AIR });
                    if y >= 40 {
                        row[..40].fill(stone);
                        row[120..].fill(stone);
                    }
                    if pour && (60..70).contains(&y) {
                        row[40..120].fill(water);
                    }
                    if y == if pour { 59 } else { 69 } {
                        for (x, c) in row.iter_mut().enumerate().take(120).skip(40) {
                            *c = if (x * 7 + seed as usize) % 10 < wet {
                                water
                            } else {
                                oil
                            };
                        }
                    }
                    if inflow && (20..50).contains(&y) {
                        row[40..44].fill(water);
                    }
                }
                let mut s = Sim::new(t.clone(), &init).unwrap();
                let mut ev = vec![];
                // Light every fourth oil cell of the surface by hand of fire above it.
                for x in (40..120u16).step_by(4) {
                    s.paint_cell(x, if pour { 58 } else { 68 }, fire);
                }
                let mut end = None;
                let mut most = 0;
                for tick in 0..7200u32 {
                    ev.clear();
                    s.tick(TickInput::default(), &mut ev);
                    let n = s
                        .cells()
                        .iter()
                        .filter(|c| c.mat == oil && c.flags.contains(CellFlags::BURNING))
                        .count();
                    flames += n as u64;
                    most = most.max(n);
                    if n == 0 && tick > 60 {
                        end = Some(tick);
                        break;
                    }
                }
                lit += most;
                left += s.cells().iter().filter(|c| c.mat == oil).count();
                match end {
                    Some(e) => out.push(e),
                    None => stuck += 1,
                }
            }
            out.sort_unstable();
            println!(
                "{what}{}: burnt out after median {:?} worst {:?} ticks; still burning at 7200 in {stuck} of 12; most alight {}; oil left {}; ticks per lit cell {}",
                if inflow { ", water pouring in" } else { "" },
                out.get(out.len() / 2),
                out.last(),
                lit / 12,
                left / 12,
                flames / lit.max(1) as u64
            );
        }
    }
}
