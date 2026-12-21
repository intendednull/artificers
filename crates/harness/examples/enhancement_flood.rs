//! Reproducible Flood measurements on native and wasm32-wasip1.
//!
//! Run with cargo run -p harness --example enhancement_flood, then build
//! with --target wasm32-wasip1 and run the resulting example in Wasmtime.
//! Only tick() is timed. Snapshots and restores are outside the samples.
//! The two *stress rows use a private test tariff to exercise a larger
//! point allowance without changing any public content or sim rules.

use harness::arena::{Scene, level_sized};
use sim::{Act, MatchInit, MatchMode, Sim, SimEvent, Stroke, Tables, TickInput, WindPreset};
use std::{sync::Arc, time::Instant};

const TICKS: usize = 300;
const SEED: u64 = 530106;

fn measure(t: &Arc<Tables>, name: &str, base: &str, size: usize, range: usize, duration: usize) {
    let mut tables = Arc::clone(t);
    if name.ends_with('*') {
        for m in &mut Arc::make_mut(&mut tables).modules {
            if m.id == "size_up" {
                m.pts = 0;
            }
        }
    }
    let mut init = MatchInit::duel(SEED, &tables);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.seats.truncate(1);
    init.level = level_sized(&tables, 1024, 576, SEED, Scene::Flood).unwrap();
    // Clear the same casting lane for every run. Otherwise the first
    // powder pixel at the muzzle can absorb an entire jet.
    let (x, y) = init.level.spawns[0];
    for row in y - 41..=y {
        let start = usize::from(row) * 1024 + usize::from(x);
        init.level.cells[start..start + 795].fill(sim::MatId::AIR);
    }
    let book = &mut init.seats[0].spellbook;
    for slot in book.spells.iter_mut().chain(&mut book.ultimates) {
        slot.0.clear();
    }
    let recipe = format!(
        "{base} {}{}{}",
        "size_up ".repeat(size),
        "range_up ".repeat(range),
        "duration_up ".repeat(duration)
    );
    book.spells[0] = content::starter::recipe(&tables, 0, &recipe).unwrap();
    let rail = &book.spells[0].0;
    let active = sim::rune_activity(&tables, rail)
        .into_iter()
        .take(rail.len())
        .filter(|a| *a)
        .count();
    let stats = sim::emitter_stats(&tables, rail, 0).unwrap();
    let damage_radius = sim::spell_blast_radius(&tables, rail);
    let pts = sim::book_points(&tables, book);
    sim::validate_spellbook(&tables, book).unwrap();
    let mut s = Sim::new(Arc::clone(&tables), &init).unwrap();
    let mut events = Vec::new();
    let mut dirty = Vec::new();
    let mut samples = Vec::with_capacity(TICKS);
    let mut peak_bytes = 0;
    let mut peak_explosions = 0;
    let mut fields = 0;
    let mut hits = 0;
    let action = if base.starts_with("brush") {
        Act::CastStroke {
            slot: 0,
            stroke: Stroke::from_slice(&[(x, y - 10), (x + 120, y - 10), (x + 10, y - 85)])
                .unwrap(),
        }
    } else {
        Act::Cast {
            slot: 0,
            power: 100,
        }
    };
    for i in 0..TICKS {
        let input = TickInput {
            act: (i == 0).then_some(action),
            aim: if base.starts_with("ball") { 60_000 } else { 0 },
            ..TickInput::default()
        };
        events.clear();
        let start = Instant::now();
        s.tick(input, &mut events);
        samples.push(start.elapsed().as_micros());
        dirty.clear();
        s.drain_render_dirty(&mut dirty);
        if i == 0 {
            assert!(
                events
                    .iter()
                    .any(|e| matches!(e, SimEvent::Cast { slot: 0, .. })),
                "{name} failed to cast"
            );
        }
        let blows = events
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { .. }))
            .count();
        hits += events
            .iter()
            .filter(|e| matches!(e, SimEvent::Impact { .. }))
            .count();
        fields = fields.max(s.active_phenomena().count());
        peak_explosions = peak_explosions.max(blows);
        if matches!(i, 0 | 4 | 15 | 29 | 44 | 90 | 179 | 299) {
            let bytes = s.snapshot();
            peak_bytes = peak_bytes.max(bytes.len());
            let mut restored = Sim::restore(Arc::clone(&tables), &bytes)
                .unwrap_or_else(|e| panic!("{name} failed restore after tick {i} with {e:?}"));
            assert_eq!(s.state_hash(), restored.state_hash());
        }
    }
    if base.contains("volcano") {
        assert!(fields > 0);
    }
    let cast_us = samples[0];
    samples.sort_unstable();
    let p = |pct: usize| samples[(TICKS * pct).div_ceil(100) - 1];
    println!(
        "{name} pts={pts} active={active} range={} width={} cells={} blast={damage_radius:?} p50_us={} p99_us={} max_us={} cast_us={cast_us} snapshot_B={peak_bytes} fields={fields} impacts={hits} peak_explosions={peak_explosions} hash={:016x}",
        stats.range,
        stats.width,
        stats.cells,
        p(50),
        p(99),
        p(100),
        s.state_hash()
    );
}

fn main() {
    let (t, _) = harness::play::content().unwrap();
    println!(
        "SIM {} L Flood 1024x576 seed={SEED} ticks={TICKS}",
        sim::SIM_VERSION
    );
    for (name, base, size, range, duration) in [
        ("control", "line", 0, 0, 0),
        ("liquid", "liquid:Water", 31, 35, 0),
        ("payload", "ball element:Water", 47, 0, 0),
        ("cloud", "gas element:Acid", 47, 0, 0),
        ("blast", "ball explosive", 47, 0, 0),
        ("brush", "brush:Stone dig", 47, 0, 0),
        ("volcano", "ball volcano explosive", 0, 0, 44),
        ("well", "ball black_hole", 45, 0, 1),
        ("payload*", "ball element:Water", 100, 0, 0),
        ("cloud*", "gas element:Acid", 100, 0, 0),
    ] {
        measure(&t, name, base, size, range, duration)
    }
}
