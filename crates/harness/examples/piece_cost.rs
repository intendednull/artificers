//! Same six-seat Live input and same cuts on either side of the change.
//! The measurement script supplies the current maps' sidecars to both
//! builds. Only the new simulation turns the detached cells into pieces.
use sim::{ArtificerId, MatId, MatchInit, MatchMode, Sim, TeamId, TickInput};
use std::time::Instant;

fn cuts(json: &str) -> Vec<(u16, u16)> {
    let map: serde_json::Value = serde_json::from_str(json).unwrap();
    let mut cells = vec![];
    for piece in map["pieces"].as_array().unwrap() {
        for strip in piece["supports"].as_array().unwrap() {
            let x = strip["at"][0].as_u64().unwrap() as u16;
            let y = strip["at"][1].as_u64().unwrap() as u16;
            for (j, r) in strip["rows"].as_array().unwrap().iter().enumerate() {
                for (i, c) in r.as_str().unwrap().bytes().enumerate() {
                    if c != b'.' {
                        cells.push((x + i as u16, y + j as u16));
                    }
                }
            }
        }
    }
    cells
}

/// A cut through the middle of every support, across its shorter side.
fn middles(json: &str) -> Vec<(u16, u16)> {
    let map: serde_json::Value = serde_json::from_str(json).unwrap();
    let mut cells = vec![];
    for piece in map["pieces"].as_array().unwrap() {
        for strip in piece["supports"].as_array().unwrap() {
            let at = |k: usize| strip["at"][k].as_u64().unwrap() as u16;
            let rows = strip["rows"].as_array().unwrap();
            let (w, h) = (rows[0].as_str().unwrap().len() as u16, rows.len() as u16);
            if matches!(strip["anchor"].as_str(), Some("top" | "bottom")) {
                cells.extend((0..w).map(|i| (at(0) + i, at(1) + h / 2)));
            } else {
                cells.extend((0..h).map(|j| (at(0) + w / 2, at(1) + j)));
            }
        }
    }
    cells
}

/// One frame cell of every piece: the first solid of its last row, far from its support.
fn nicks(json: &str) -> Vec<(u16, u16)> {
    let map: serde_json::Value = serde_json::from_str(json).unwrap();
    let pieces = map["pieces"].as_array().unwrap();
    pieces
        .iter()
        .filter_map(|piece| {
            let mask = &piece["mask"];
            let rows = mask["rows"].as_array().unwrap();
            let (j, i) = rows
                .iter()
                .enumerate()
                .rev()
                .find_map(|(j, r)| Some((j, r.as_str()?.find(|c| c != '.')?)))?;
            let at = |k: usize| mask["at"][k].as_u64().unwrap() as u16;
            Some((at(0) + i as u16, at(1) + j as u16))
        })
        .collect()
}

fn main() {
    let clock = Instant::now();
    let (tables, books) = harness::play::content().unwrap();
    println!("compile_ns {}", clock.elapsed().as_nanos());
    let levels = content::builtin::levels().unwrap();
    println!("with_maps_ns {}", clock.elapsed().as_nanos());
    for &(id, definition) in CASES {
        let level = &levels.iter().find(|(name, _)| *name == id).unwrap().1;
        let mut init = MatchInit::duel(400, &tables);
        init.config.mode = MatchMode::Live;
        init.config.hp = 30_000;
        init.level = level.to_sim();
        // Add safe starting positions for the benchmark only on maps
        // with four starts. The cell grid stays exactly as shipped.
        while init.level.spawns.len() < 6 {
            init.seats
                .resize(init.level.spawns.len(), init.seats[0].clone());
            for (i, seat) in init.seats.iter_mut().enumerate() {
                seat.team = TeamId(i as u8);
            }
            let scan = Sim::new(tables.clone(), &init).unwrap();
            let mut candidates = Vec::new();
            scan.respawn_spots(ArtificerId(0), &mut candidates);
            let spot = candidates
                .iter()
                .find(|s| {
                    init.level
                        .spawns
                        .iter()
                        .all(|&(x, y)| s.x.abs_diff(x) > 10 || s.y.abs_diff(y) > 16)
                })
                .expect("additional benchmark spawn");
            init.level.spawns.push((spot.x, spot.y));
        }
        init.seats.resize(6, init.seats[0].clone());
        for (i, seat) in init.seats.iter_mut().enumerate() {
            seat.team = TeamId(i as u8);
            seat.spellbook = books[i % 5].clone();
        }
        let remove = cuts(definition);
        let mut base = Sim::new(tables.clone(), &init).unwrap();
        let mut events = Vec::new();
        let idle = [TickInput::default(); 6];
        for _ in 0..120 {
            events.clear();
            base.tick_multi(&idle, &mut events);
        }
        let mut rested = base.clone();
        let idle_clock = Instant::now();
        for _ in 0..240 {
            events.clear();
            rested.tick_multi(&idle, &mut events);
        }
        println!("idle {id} mean={}", idle_clock.elapsed().as_nanos() / 240);
        // A frame with a nick in it is searched on every tick from then on.
        let mut nicked = rested.clone();
        for (x, y) in nicks(definition) {
            nicked.paint_cell(x, y, MatId::AIR);
        }
        let nicked_clock = Instant::now();
        for _ in 0..240 {
            events.clear();
            nicked.tick_multi(&idle, &mut events);
        }
        println!(
            "nicked {id} mean={}",
            nicked_clock.elapsed().as_nanos() / 240
        );
        // After the falls, with an end of each support still hanging from its anchor.
        let mut fallen = rested.clone();
        for (x, y) in middles(definition) {
            fallen.paint_cell(x, y, MatId::AIR);
        }
        for _ in 0..240 {
            events.clear();
            fallen.tick_multi(&idle, &mut events);
        }
        let fallen_clock = Instant::now();
        for _ in 0..240 {
            events.clear();
            fallen.tick_multi(&idle, &mut events);
        }
        println!(
            "fallen {id} mean={}",
            fallen_clock.elapsed().as_nanos() / 240
        );
        for &(x, y) in &remove {
            base.paint_cell(x, y, MatId::AIR);
        }
        let mut times = Vec::new();
        let mut peaks = Vec::new();
        // The same tick in every pass does the same work, so its median leaves out what the
        // computer did meanwhile.
        let mut by_tick = vec![Vec::new(); 240];
        let mut long = Vec::new();
        let mut hash = None;
        let mut sizes = (0, 0);
        for pass in 0..10 {
            let mut s = base.clone();
            let mut peak = (0, 0);
            for tick in 0..240 {
                events.clear();
                let start = Instant::now();
                s.tick_multi(&idle, &mut events);
                let ns = start.elapsed().as_nanos();
                if pass >= 2 {
                    times.push(ns);
                    by_tick[tick].push(ns);
                    if ns > 8_000_000 {
                        long.push((ns / 10_000, pass, tick));
                    }
                    peak = peak.max((ns, tick));
                }
                if pass == 0 && [1, 24, 60, 120, 239].contains(&tick) {
                    let raw = s.snapshot();
                    sizes.0 = sizes.0.max(raw.len());
                    sizes.1 = sizes.1.max(content::pixel::encode_deflate(&raw).len());
                }
            }
            let end = s.state_hash();
            assert_eq!(*hash.get_or_insert(end), end);
            if pass >= 2 {
                peaks.push(peak);
            }
        }
        let (steady, steady_at) = by_tick
            .iter_mut()
            .enumerate()
            .map(|(tick, ns)| {
                ns.sort_unstable();
                (ns[ns.len() / 2], tick)
            })
            .max()
            .unwrap();
        println!("steady {id} slowest={steady} at={steady_at}");
        println!("long {id} {long:?} of {}", times.len());
        times.sort_unstable();
        peaks.sort_unstable();
        let (slowest, at) = *peaks.last().unwrap();
        println!(
            "cost {id} mean={} p99={} typical_peak={} max={slowest} at={at} raw={} compressed={} hash={:016x}",
            times.iter().sum::<u128>() / times.len() as u128,
            times[times.len() * 99 / 100],
            peaks[peaks.len() / 2].0,
            sizes.0,
            sizes.1,
            hash.unwrap()
        );
    }
}

const CASES: &[(&str, &str)] = include!("../../../content/levels/pieces.rs");
