//! Reproducible Flood measurements on native and wasm32-wasip1.
//!
//! Run with cargo run -p harness --example enhancement_flood, then build
//! with --target wasm32-wasip1 and run the resulting example in Wasmtime.
//! Only tick() is timed. Snapshots and restores are outside the samples.
//! Add --live for two seats with the Live Trial cellular budget, real
//! input-log encoding, decode and simulation catch-up. With --features
//! profile the native harness also prints exclusive phase times in µs.
//! The two *stress rows use a private test tariff to exercise a larger
//! point allowance without changing any public content or sim rules.

use harness::arena::{Scene, level_sized};
use sim::{Act, MatchInit, MatchMode, Sim, SimEvent, Stroke, Tables, TickInput, WindPreset};
use std::{sync::Arc, time::Instant};

const TICKS: usize = 300;
const SEED: u64 = 530106;

#[cfg(feature = "profile")]
fn clock_ns() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

#[cfg(feature = "profile")]
fn costs(s: &Sim) -> [u64; 11] {
    let p = s.profile_totals();
    let q = s.spell_profile();
    [
        p[0],
        p[1],
        p[2] - q.jet_ns - q.plume_ns,
        q.jet_ns,
        q.plume_ns,
        p[3],
        p[4],
        q.gas_ns - q.phenomena_ns,
        q.phenomena_ns,
        p[5],
        p[6] + p[7] - q.gas_ns,
    ]
}

/// Measure just the missed live input stream, without sockets, game
/// rendering, handshake or level transfer. Include the scheduled hashes.
fn catch_up(t: &Arc<Tables>, init: &MatchInit, inputs: &[TickInput], expected: u64, name: &str) {
    let n = proto::BUNDLE_TICKS as usize;
    let log: Vec<_> = inputs
        .chunks_exact(n)
        .enumerate()
        .map(|(seq, pair)| {
            let frame = proto::ServerMsg::Log {
                seq: seq as u32 + 1,
                entry: proto::LogEntry::Bundle {
                    first_tick: (seq * n) as u32,
                    inputs: vec![
                        proto::Frames::encode(pair),
                        proto::Frames::encode(
                            &[TickInput::default(); proto::BUNDLE_TICKS as usize],
                        ),
                    ],
                    ctl: Vec::new(),
                },
            };
            proto::encode(&frame)
        })
        .collect();
    let bytes: usize = log.iter().map(Vec::len).sum();
    let mut s = Sim::new(t.clone(), init).unwrap();
    let mut events = Vec::new();
    let start = Instant::now();
    let mut pages = 0;
    for page in log.chunks(proto::LIVE_REPLAY_PAGE_ENTRIES) {
        pages += 1;
        for raw in page {
            let proto::ServerMsg::Log {
                entry:
                    proto::LogEntry::Bundle {
                        first_tick, inputs, ..
                    },
                ..
            } = proto::decode_server(raw).unwrap()
            else {
                panic!("missing input bundle")
            };
            assert_eq!(first_tick, s.tick_count());
            for (a, b) in inputs[0].decode().zip(inputs[1].decode()) {
                events.clear();
                s.tick_multi(&[a, b], &mut events);
                if s.tick_count()
                    .is_multiple_of(proto::LIVE_HASH_INTERVAL_TICKS)
                {
                    std::hint::black_box(s.state_hash());
                }
            }
        }
    }
    let catch_us = start.elapsed().as_micros();
    assert_eq!(s.state_hash(), expected);
    println!(
        "REJOIN {name} ticks={} pages={pages} input_B={bytes} catchup_us={catch_us} hash={expected:016x}",
        s.tick_count()
    );
}

fn measure(
    t: &Arc<Tables>,
    name: &str,
    base: &str,
    size: usize,
    range: usize,
    duration: usize,
    live: bool,
) {
    let mut tables = Arc::clone(t);
    if name.ends_with('*') {
        for m in &mut Arc::make_mut(&mut tables).modules {
            if m.id == "size_up" {
                m.pts = 0;
            }
        }
    }
    let mut init = MatchInit::duel(SEED, &tables);
    init.config.mode = if live {
        MatchMode::Live
    } else {
        MatchMode::Sandbox
    };
    init.config.wind = WindPreset::Calm;
    if !live {
        init.seats.truncate(1);
    }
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
    let mut stream = Vec::with_capacity(TICKS);
    #[cfg(feature = "profile")]
    s.set_profiler(Some(clock_ns));
    #[cfg(feature = "profile")]
    let mut phases = Vec::with_capacity(TICKS);
    let mut hash_us = 0;
    let mut hashes = 0;
    for i in 0..TICKS {
        let input = TickInput {
            act: (i == 0).then_some(action),
            aim: if base.starts_with("ball") { 60_000 } else { 0 },
            ..TickInput::default()
        };
        events.clear();
        #[cfg(feature = "profile")]
        let before = costs(&s);
        stream.push(input);
        let start = Instant::now();
        if live {
            s.tick_multi(&[input, TickInput::default()], &mut events);
        } else {
            s.tick(input, &mut events);
        }
        samples.push(start.elapsed().as_micros());
        #[cfg(feature = "profile")]
        {
            let after = costs(&s);
            let delta: [u64; 11] = std::array::from_fn(|j| after[j] - before[j]);
            phases.push(delta);
        }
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
            let hash_start = Instant::now();
            let actual = s.state_hash();
            hash_us += hash_start.elapsed().as_micros();
            hashes += 1;
            assert_eq!(actual, restored.state_hash());
        }
    }
    if base.contains("volcano") {
        assert!(fields > 0);
    }
    assert_eq!(s.tick_count(), TICKS as u32);
    if live {
        catch_up(&tables, &init, &stream, s.state_hash(), name);
    }
    #[cfg(feature = "profile")]
    {
        let slowest = samples
            .iter()
            .enumerate()
            .max_by_key(|(_, n)| *n)
            .unwrap()
            .0;
        let names = [
            "input",
            "actors",
            "bodies",
            "liquid",
            "plume",
            "effects",
            "ca",
            "gas",
            "phenomena",
            "contact",
            "other",
        ];
        let totals = costs(&s);
        for (kind, values, n) in [
            ("mean", totals, TICKS as u64),
            ("slowest", phases[slowest], 1),
        ] {
            print!("PHASE {name} {kind} slowest_tick={slowest}");
            for (k, ns) in names.into_iter().zip(values) {
                print!(" {k}={}", ns / (n * 1000));
            }
            println!();
        }
    }
    let hash_mean_us = hash_us / hashes;
    let cast_us = samples[0];
    samples.sort_unstable();
    let p = |pct: usize| samples[(TICKS * pct).div_ceil(100) - 1];
    println!(
        "{name} pts={pts} active={active} range={} width={} cells={} blast={damage_radius:?} p50_us={} p99_us={} max_us={} cast_us={cast_us} snapshot_B={peak_bytes} fields={fields} impacts={hits} peak_explosions={peak_explosions} hash_mean_us={hash_mean_us} hash={:016x}",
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
    let live = std::env::args().any(|arg| arg == "--live");
    if live {
        println!("LIVE cell_budget={}", sim::LIVE_CELL_BUDGET);
    }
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
        measure(&t, name, base, size, range, duration, live)
    }
}
