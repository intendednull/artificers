//! Reproducible `#[ignore]` performance benchmark for Ignis's **Caldera** (zero-based slot 6).
//! Keep the existing filenames so the client benchmark can read the event logs.
//!
//! Measures per-tick simulation time, explosion counts, effect queue pressure, dirty rects,
//! gunpowder cell counts, and (when built with `--features profile`) per-system tick breakdown.
//!
//! Run:
//! ```sh
//! nix develop .#headless --command cargo test -p harness --test monolith_bench -- --ignored --nocapture
//! nix develop .#headless --command cargo test -p harness --features profile --test monolith_bench -- --ignored --nocapture
//! ```

use std::io::Write;
use std::sync::Arc;
use std::time::Instant;

use sim::{
    Act, DirtyRect, Level, MatId, MatchConfig, MatchInit, MatchMode, SeatInit, Sim, SimEvent,
    TeamId, TickInput,
};

const SEED: u64 = 1;
const SETTLE_TICKS: u32 = 30;
const MEASURE_TICKS: u32 = 600;
const CALDERA_SLOT: u8 = 6;

#[cfg(feature = "profile")]
fn bench_clock_ns() -> u64 {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

#[derive(Clone, Debug)]
struct TickRow {
    tick: u32,
    us: u64,
    explosions: u32,
    total_events: u32,
    dirty_chunks: u32,
    dirty_cells: u64,
    bodies: u32,
    effects_queued: u32,
    awake_chunks: u16,
    gunpowder_cells: u32,
    stamps: u32,
}

fn percentile(sorted: &[u64], num: usize, den: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) * num) / den;
    sorted[idx]
}

fn find_mat(t: &sim::Tables, name: &str) -> MatId {
    t.materials
        .iter()
        .enumerate()
        .find(|(_, m)| m.name.eq_ignore_ascii_case(name))
        .map(|(i, _)| MatId(i as u8))
        .unwrap_or_else(|| panic!("material {name} not found"))
}

fn flat_arena(t: &sim::Tables) -> Level {
    let (w, h) = (512u16, 288u16);
    let stone = find_mat(t, "Stone");
    let mut cells = vec![MatId::AIR; usize::from(w) * usize::from(h)];
    for y in 252..h {
        for x in 0..w {
            cells[usize::from(y) * usize::from(w) + usize::from(x)] = stone;
        }
    }
    Level {
        piece_set: None,
        w,
        h,
        cells,
        spawns: vec![(160, 232), (352, 232)],
    }
}

fn count_mat(cells: &[sim::Cell], mat: MatId) -> u32 {
    cells.iter().filter(|c| c.mat == mat).count() as u32
}

fn run_scenario(name: &str, level: Level, aim_deg: f64, power: u8, dump_path: Option<&str>) {
    let (tables, books) = harness::play::content().expect("load shipped content");
    let ignis = books
        .into_iter()
        .find(|b| b.name == "Ignis")
        .expect("Ignis spellbook");
    let (spell, _) = ignis.slot(CALDERA_SLOT).unwrap();
    assert!(
        spell
            .0
            .iter()
            .any(|r| tables.modules[usize::from(r.module)].id == "volcano")
    );
    let gp = find_mat(&tables, "Gunpowder");

    let cfg = MatchConfig {
        mode: MatchMode::Sandbox,
        ..MatchConfig::duel()
    };
    let init = MatchInit {
        seed: SEED,
        level,
        seats: vec![SeatInit {
            team: TeamId(0),
            artificers: 1,
            spellbook: ignis,
            tombstone: sim::TombstoneMask::SOLID,
        }],
        config: cfg,
    };
    let mut sim = Sim::new(Arc::clone(&tables), &init).expect("Sim::new");
    let (w, h) = sim.size();
    let total_chunks = usize::from(w.div_ceil(32)) * usize::from(h.div_ceil(32));

    let mut events: Vec<SimEvent> = Vec::new();
    let mut dirty: Vec<DirtyRect> = Vec::new();

    // Settle initial terrain/player.
    for _ in 0..SETTLE_TICKS {
        events.clear();
        sim.tick(TickInput::default(), &mut events);
        dirty.clear();
        sim.drain_render_dirty(&mut dirty);
    }

    let aim_angle = ((aim_deg / 360.0) * 65536.0).round() as i32;
    let aim = (aim_angle.rem_euclid(65536)) as u16;
    let gp_before = count_mat(sim.cells(), gp);

    #[cfg(feature = "profile")]
    sim.set_profiler(Some(bench_clock_ns));

    let mut rows: Vec<TickRow> = Vec::with_capacity(MEASURE_TICKS as usize);
    let mut exp_csv = String::new();
    let mut total_explosions: u64 = 0;
    let mut total_events: u64 = 0;
    let mut total_stamps: u64 = 0;
    let mut total_damages: u64 = 0;
    let mut total_impacts: u64 = 0;
    let mut total_casts: u64 = 0;
    let mut total_rejected: u64 = 0;
    let mut ticks_with_explosion: u32 = 0;
    let mut peak_gp: u32 = gp_before;
    let mut peak_effects: u32 = 0;
    let mut peak_explosions_in_tick: u32 = 0;
    let mut peak_bodies: u32 = 0;
    let mut peak_dirty_chunks: u32 = 0;
    let mut peak_dirty_cells: u64 = 0;
    let mut first_explosion_tick: Option<u32> = None;
    let mut last_explosion_tick: Option<u32> = None;
    let mut min_radius: u16 = u16::MAX;
    let mut max_radius: u16 = 0;
    let mut radius_hist: std::collections::BTreeMap<u16, u64> = std::collections::BTreeMap::new();
    let mut cast_event_seen = false;
    let mut volcano_ticks = 0;

    for i in 0..MEASURE_TICKS {
        let input = if i == 0 {
            TickInput {
                buttons: 0,
                aim,
                act: Some(Act::Cast {
                    slot: CALDERA_SLOT,
                    power,
                }),
            }
        } else {
            TickInput {
                buttons: 0,
                aim,
                act: None,
            }
        };
        events.clear();
        let t0 = Instant::now();
        sim.tick(input, &mut events);
        let us = t0.elapsed().as_nanos() as u64 / 1000;

        dirty.clear();
        sim.drain_render_dirty(&mut dirty);
        let dirty_chunks = dirty.len() as u32;
        let dirty_cells: u64 = dirty.iter().map(|r| u64::from(r.w) * u64::from(r.h)).sum();

        let mut explosions = 0u32;
        let mut stamps = 0u32;
        for e in &events {
            match *e {
                SimEvent::Explosion { at, radius } => {
                    explosions += 1;
                    min_radius = min_radius.min(radius);
                    max_radius = max_radius.max(radius);
                    *radius_hist.entry(radius).or_insert(0) += 1;
                    exp_csv.push_str(&format!("{i},{},{},{radius}\n", at.x, at.y));
                }
                SimEvent::Stamp { .. } => {
                    stamps += 1;
                    total_stamps += 1;
                }
                SimEvent::Damage { .. } => total_damages += 1,
                SimEvent::Impact { .. } => total_impacts += 1,
                SimEvent::Cast { .. } => {
                    total_casts += 1;
                    cast_event_seen = true;
                }
                SimEvent::InputRejected { reason, .. } => {
                    total_rejected += 1;
                    eprintln!("[{name}] tick {i}: InputRejected({reason:?})");
                }
                _ => {}
            }
        }
        if explosions > 0 {
            ticks_with_explosion += 1;
            if first_explosion_tick.is_none() {
                first_explosion_tick = Some(i);
            }
            last_explosion_tick = Some(i);
        }
        if sim.active_phenomena().any(|f| f.volcano) {
            volcano_ticks += 1;
        }
        let bodies = sim.bodies().len() as u32;
        let effects_queued = sim.effects_queued();
        let awake_chunks = sim.stats().awake_chunks;
        // Sample gunpowder count sparsely (every tick during first 150, else every 10) to avoid skewing anything (outside timer anyway).
        let gp_now = if i < 150 || i % 10 == 0 || explosions > 0 {
            count_mat(sim.cells(), gp)
        } else {
            0
        };
        peak_gp = peak_gp.max(gp_now);
        peak_effects = peak_effects.max(effects_queued);
        peak_explosions_in_tick = peak_explosions_in_tick.max(explosions);
        peak_bodies = peak_bodies.max(bodies);
        peak_dirty_chunks = peak_dirty_chunks.max(dirty_chunks);
        peak_dirty_cells = peak_dirty_cells.max(dirty_cells);

        total_explosions += u64::from(explosions);
        total_events += events.len() as u64;

        rows.push(TickRow {
            tick: i,
            us,
            explosions,
            total_events: events.len() as u32,
            dirty_chunks,
            dirty_cells,
            bodies,
            effects_queued,
            awake_chunks,
            gunpowder_cells: gp_now,
            stamps,
        });
    }

    let mut times: Vec<u64> = rows.iter().map(|r| r.us).collect();
    times.sort_unstable();
    let total_us: u64 = times.iter().sum();
    let mean_us = total_us / u64::from(MEASURE_TICKS);

    println!("\n=== Caldera on {name} ({w}x{h}, {total_chunks} chunks) ===");
    println!("volcano_ticks={volcano_ticks}");
    assert!(
        cast_event_seen && volcano_ticks > 0,
        "{name} did not exercise the Volcano field"
    );
    println!(
        "aim_deg={aim_deg} power={power} cast_seen={cast_event_seen} rejected={total_rejected} gp_before={gp_before} peak_gp={peak_gp} gp_added={}",
        peak_gp.saturating_sub(gp_before)
    );
    println!(
        "sim_tick_us: p50={} p95={} p99={} max={} mean={} total_ms={:.2}",
        percentile(&times, 50, 100),
        percentile(&times, 95, 100),
        percentile(&times, 99, 100),
        times.last().copied().unwrap_or(0),
        mean_us,
        total_us as f64 / 1000.0
    );
    println!(
        "events: total={total_events} explosions={total_explosions} (ticks_with_exp={ticks_with_explosion}, peak/tick={peak_explosions_in_tick}, span={first_explosion_tick:?}..={last_explosion_tick:?}) stamps={total_stamps} impacts={total_impacts} damages={total_damages} casts={total_casts}"
    );
    println!(
        "peaks: effects_queued={peak_effects} bodies={peak_bodies} dirty_chunks={peak_dirty_chunks}/{total_chunks} dirty_cells={peak_dirty_cells} radius_min_max=({min_radius}, {max_radius})"
    );
    println!("radius_hist: {radius_hist:?}");

    #[cfg(feature = "profile")]
    {
        let totals = sim.profile_totals();
        let n = u64::from(sim.profile_ticks().max(1));
        let names = [
            "input",
            "artificers",
            "bodies",
            "effects",
            "ca",
            "contact",
            "turn",
            "other",
        ];
        let sum_ns: u64 = totals.iter().sum();
        print!(
            "profile_avg_us (total {:.1} us/tick):",
            sum_ns as f64 / (n as f64 * 1000.0)
        );
        for (nm, ns) in names.iter().zip(totals.iter()) {
            let pct = if sum_ns > 0 {
                *ns as f64 * 100.0 / sum_ns as f64
            } else {
                0.0
            };
            print!(" {nm}={:.1}({pct:.1}%)", *ns as f64 / (n as f64 * 1000.0));
        }
        println!();
    }

    let mut slow = rows.clone();
    slow.sort_by_key(|b| std::cmp::Reverse(b.us));
    println!(
        "top 15 slowest ticks (tick, us, explosions, total_events, dirty_chunks, dirty_cells, bodies, effects_queued, awake_chunks, gp, stamps):"
    );
    for r in slow.iter().take(15) {
        println!(
            "  t={:3} us={:6} exp={:2} ev={:3} dch={:3} dcells={:6} bodies={:2} effq={:4} awake={:3} gp={:5} st={}",
            r.tick,
            r.us,
            r.explosions,
            r.total_events,
            r.dirty_chunks,
            r.dirty_cells,
            r.bodies,
            r.effects_queued,
            r.awake_chunks,
            r.gunpowder_cells,
            r.stamps
        );
    }

    // Count contiguous explosion streak length and frames > 16.667ms.
    let over_budget = rows.iter().filter(|r| r.us > 16_667).count();
    let over_8ms = rows.iter().filter(|r| r.us > 8_000).count();
    let over_4ms = rows.iter().filter(|r| r.us > 4_000).count();
    println!("budget_counts: >4ms={over_4ms} >8ms={over_8ms} >16.67ms={over_budget}");

    // Show explosion queue drain timeline every 10 ticks while active.
    let active_ticks: Vec<&TickRow> = rows
        .iter()
        .filter(|r| r.explosions > 0 || r.effects_queued > 0 || r.gunpowder_cells > gp_before)
        .collect();
    if !active_ticks.is_empty() {
        println!("timeline_sample (every 15 active ticks):");
        for r in active_ticks.iter().step_by(15) {
            println!(
                "  t={:3} us={:6} exp={:2} effq={:4} gp={:5} dch={:3} awake={:3}",
                r.tick,
                r.us,
                r.explosions,
                r.effects_queued,
                r.gunpowder_cells,
                r.dirty_chunks,
                r.awake_chunks
            );
        }
    }

    if let Some(path) = dump_path {
        let mut f = std::fs::File::create(path).expect("create event csv");
        f.write_all(b"tick,x,y,radius\n").unwrap();
        f.write_all(exp_csv.as_bytes()).unwrap();
        println!("wrote {} explosion events to {path}", total_explosions);
    }
}

fn load_level(name: &str) -> Level {
    let (tables, _) = harness::play::content().expect("load shipped content");
    let (_, level_data) = content::builtin::levels()
        .expect("builtin levels")
        .into_iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("level {name} not found"));
    let seat = content::LocalSeat {
        team: TeamId(0),
        spellbook: tables.default_spellbook.clone(),
        skin: None,
    };
    let cfg = MatchConfig {
        mode: MatchMode::Sandbox,
        ..MatchConfig::duel()
    };
    let (start, blobs) =
        content::local_start(SEED, cfg, &level_data, &[seat]).expect("local_start");
    let init = content::resolve(&start, &blobs, &tables).expect("resolve");
    init.level
}

#[test]
#[ignore = "perf benchmark for the current Ignis Volcano spell"]
fn bench_caldera_sim() {
    let (tables, _) = harness::play::content().expect("load shipped content");

    let csv_dir = std::env::var("MONOLITH_CSV_DIR").ok();
    let path_for = |file: &str| csv_dir.as_deref().map(|d| format!("{d}/{file}"));

    // 1. Flat arena with no other ignition sources.
    let p_flat = path_for("monolith_events_flat.csv");
    run_scenario(
        "flat_512x288",
        flat_arena(&tables),
        10.0,
        65,
        p_flat.as_deref(),
    );

    // 2. Shipped drowned_apothecary map.
    let p_drowned = path_for("monolith_events_drowned.csv");
    run_scenario(
        "drowned_apothecary",
        load_level("drowned_apothecary"),
        12.0,
        55,
        p_drowned.as_deref(),
    );

    // 3. Shipped powder_mill map (extra chaotic chain!).
    let p_mill = path_for("monolith_events_powder_mill.csv");
    run_scenario(
        "powder_mill",
        load_level("powder_mill"),
        12.0,
        55,
        p_mill.as_deref(),
    );
}
