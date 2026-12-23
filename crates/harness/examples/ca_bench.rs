//! Sim performance bench and parity check on L Flood (1024 × 576), native or wasm32-wasip1.
//!
//! Builds the same casts as `enhancement_flood` and times only `tick()`. Unlike that example it
//! times thread CPU time on native Linux (a shared host's CPU quota throttles wall time) and
//! hashes the state after **every** tick and folds the hashes into one trail digest, so two
//! builds that print the same `trail` agree on every intermediate state, not just the last.
//!
//! ```sh
//! cargo build --release -p harness --example ca_bench
//! target/release/examples/ca_bench [--ticks N] [--reps N] [--no-trail] [--wall] [--live] [--scenes a,b] [case ...]
//! cargo build --release -p harness --example ca_bench --target wasm32-wasip1
//! wasmtime run target/wasm32-wasip1/release/examples/ca_bench.wasm [args]
//! ```
//!
//! `--live` runs two seats in Live Trial (`MatchMode::Live`, the budgeted automaton) through
//! `tick_multi`, as `enhancement_flood --live` does.
//!
//! `--predict` (implies `--live`) times one frame of own-movement prediction instead of the
//! tick: `Sim::predict_walk` over 12 ticks of walking and hovering, once before every tick.
//!
//! With `--features profile`, `PHASES=1` also prints each tick's phase times in µs.
//!
//! Cases: control liquid payload cloud blast brush volcano well payload* cloud* (default: all).
//! `--forms` runs the vapor-form cases instead: one `gas` cloud per Element the rune accepts, and
//! uninfused Gas, and a few casts in sequence (Brimstone and Oil clouds lit by Fire, Water vapor
//! over Lava for steam).
//! These print how many casts the sim accepted and rejected, so a refused cast cannot thin out
//! the coverage unnoticed, each gas channel's peak density (neutral, fuel, heavy, buoyant, steam,
//! flame, gust) and the plume identities (material ids) seen during the run.
//! With `--reps N` each case runs N times (asserting identical hashes and trails) and the
//! percentiles are taken over the per-tick median across reps.

use harness::arena::{Scene, level_sized};
use sim::{Act, MatchInit, MatchMode, Sim, Stroke, Tables, TickInput, WindPreset};
use std::sync::Arc;
#[cfg(feature = "profile")]
use std::time::Instant;

const SEED: u64 = 530106;

const CASES: [(&str, &str, usize, usize, usize); 10] = [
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
];

/// Ticks between the casts of a multi-cast case.
const CAST_GAP: usize = 12;

/// A case: the recipes go in slots 0.. and are cast at ticks 0, `CAST_GAP`, ...
struct Case {
    name: String,
    recipes: Vec<String>,
    size: usize,
    range: usize,
    duration: usize,
}

fn cases(t: &Tables, forms: bool) -> Vec<Case> {
    let case = |name: &str, recipes: &[&str], size| Case {
        name: name.to_string(),
        recipes: recipes.iter().map(|r| (*r).to_string()).collect(),
        size,
        range: 0,
        duration: 0,
    };
    if !forms {
        return CASES
            .iter()
            .map(|&(name, base, size, range, duration)| Case {
                range,
                duration,
                ..case(name, &[base], size)
            })
            .collect();
    }
    let gas = t
        .modules
        .iter()
        .find(|m| m.id == "element")
        .expect("element rune");
    let mut out: Vec<Case> = gas
        .materials
        .iter()
        .map(|&m| {
            let name = &t.mat(m).expect("bound material").name;
            case(
                &format!("gas:{name}"),
                &[&format!("gas element:{name}")],
                47,
            )
        })
        .collect();
    out.push(case("gas", &["gas"], 47));
    // `*`: free size runes, so several large spells fit the shared point budget.
    out.push(case(
        "brim+oil*",
        &[
            "gas element:Brimstone",
            "gas element:Oil",
            "ball element:Fire",
        ],
        47,
    ));
    out.push(case(
        "oil+brim*",
        &[
            "gas element:Oil",
            "gas element:Brimstone",
            "ball element:Fire",
        ],
        47,
    ));
    out.push(case(
        "steam*",
        &["gas element:Water", "ball element:Lava"],
        47,
    ));
    out
}

struct Run {
    samples: Vec<u128>,
    hash: u64,
    trail: u64,
    casts: usize,
    rejected: usize,
    /// `--forms` only: peak density per gas channel, and the plume identities seen.
    peak: [u16; 7],
    flavors: std::collections::BTreeSet<u8>,
}

fn setup(t: &Arc<Tables>, scene: Scene, case: &Case) -> (Sim, Vec<Act>, u16) {
    let Case {
        name,
        recipes,
        size,
        range,
        duration,
    } = case;
    let (size, range, duration) = (*size, *range, *duration);
    let base = recipes[0].as_str();
    let mut tables = Arc::clone(t);
    if name.ends_with('*') {
        for m in &mut Arc::make_mut(&mut tables).modules {
            if m.id == "size_up" {
                m.pts = 0;
            }
        }
    }
    let mut init = MatchInit::duel(SEED, &tables);
    init.config.wind = WindPreset::Calm;
    if live() {
        // Two-seat Live Trial: the budgeted automaton path (as `enhancement_flood --live`).
        init.config.mode = MatchMode::Live;
        if PREDICT.load(std::sync::atomic::Ordering::Relaxed) {
            init.config.hp = 5_000; // the flood wears a 120 HP walker down in 86 ticks
        }
    } else {
        init.config.mode = MatchMode::Sandbox;
        init.seats.truncate(1);
    }
    init.level = level_sized(&tables, 1024, 576, SEED, scene).unwrap();
    let (x, y) = init.level.spawns[0];
    for row in y - 41..=y {
        let start = usize::from(row) * 1024 + usize::from(x);
        init.level.cells[start..start + 795].fill(sim::MatId::AIR);
    }
    let book = &mut init.seats[0].spellbook;
    for slot in book.spells.iter_mut().chain(&mut book.ultimates) {
        slot.0.clear();
    }
    for (slot, base) in recipes.iter().enumerate() {
        let recipe = format!(
            "{base} {}{}{}",
            "size_up ".repeat(size),
            "range_up ".repeat(range),
            "duration_up ".repeat(duration)
        );
        book.spells[slot] = content::starter::recipe(&tables, slot, &recipe).unwrap();
    }
    let s = Sim::new(Arc::clone(&tables), &init).unwrap();
    let mut actions: Vec<Act> = (1..recipes.len())
        .map(|slot| Act::Cast {
            slot: slot as u8,
            power: 100,
        })
        .collect();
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
    let aim = if base.starts_with("ball") { 60_000 } else { 0 };
    actions.insert(0, action);
    (s, actions, aim)
}

fn run(mut s: Sim, actions: &[Act], aim: u16, ticks: usize, trail_on: bool) -> Run {
    let mut events = Vec::new();
    let mut dirty = Vec::new();
    let mut samples = Vec::with_capacity(ticks);
    let mut trail = 0xcbf2_9ce4_8422_2325u64;
    let (mut casts, mut rejected) = (0, 0);
    let mut peak = [0u16; 7];
    let mut flavors = std::collections::BTreeSet::new();
    #[cfg(feature = "profile")]
    s.set_profiler(Some(clock_ns));
    #[cfg(feature = "profile")]
    let mut prev = [0u64; sim::PROFILE_PHASES];
    for i in 0..ticks {
        let input = TickInput {
            act: (i % CAST_GAP == 0)
                .then(|| actions.get(i / CAST_GAP).copied())
                .flatten(),
            aim,
            ..TickInput::default()
        };
        events.clear();
        if PREDICT.load(std::sync::atomic::Ordering::Relaxed) {
            let id = s.artificers()[0].id;
            let plan: [u8; 12] = std::array::from_fn(|k| {
                let way = if i / 30 % 2 == 0 {
                    sim::buttons::LEFT
                } else {
                    sim::buttons::RIGHT
                };
                way | if k < 6 { sim::buttons::HOVER } else { 0 }
            });
            let start = clock::now_ns();
            let walk = std::hint::black_box(s.predict_walk(id, std::hint::black_box(&plan)));
            // Nanoseconds: a prediction is far shorter than the microsecond a tick is counted in.
            samples.push(u128::from(clock::now_ns() - start));
            assert!(walk.is_some(), "the Artificer went down at tick {i}");
            s.tick_multi(&[input, TickInput::default()], &mut events);
            continue;
        }
        let start = clock::now_ns();
        if live() {
            s.tick_multi(&[input, TickInput::default()], &mut events);
        } else {
            s.tick(input, &mut events);
        }
        samples.push(u128::from(clock::now_ns() - start) / 1000);
        for e in &events {
            match e {
                sim::SimEvent::Cast { .. } => casts += 1,
                sim::SimEvent::InputRejected { .. } => rejected += 1,
                _ => {}
            }
        }
        #[cfg(feature = "profile")]
        if std::env::var("PHASES").is_ok() {
            let p = s.profile_totals();
            let d: Vec<u64> = (0..p.len()).map(|k| (p[k] - prev[k]) / 1000).collect();
            prev = p;
            println!("P {i} {} {:?}", samples[i], d);
        }
        if FORMS.load(std::sync::atomic::Ordering::Relaxed)
            && let Some(g) = s.gas_snapshot()
        {
            let chans = [
                &g.neutral, &g.miasma, &g.brine, &g.ether, &g.steam, &g.flame, &g.gust,
            ];
            for (p, c) in peak.iter_mut().zip(chans) {
                *p = (*p).max(c.iter().copied().max().unwrap_or(0));
            }
            flavors.extend(g.flavor.iter().copied().filter(|&f| f != 0));
        }
        dirty.clear();
        s.drain_render_dirty(&mut dirty);
        if trail_on {
            trail = (trail ^ s.state_hash()).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    Run {
        samples,
        hash: s.state_hash(),
        trail,
        casts,
        rejected,
        peak,
        flavors,
    }
}

#[cfg(feature = "profile")]
fn clock_ns() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Thread CPU time on native Linux, so CPU contention on a shared host does not show up as tick
/// time; wall time with `--wall` and on wasm32-wasip1 (no thread clock there).
mod clock {
    use std::sync::atomic::{AtomicBool, Ordering};

    pub static WALL: AtomicBool = AtomicBool::new(false);

    pub fn wall() -> bool {
        WALL.load(Ordering::Relaxed) || cfg!(not(target_os = "linux"))
    }

    pub fn now_ns() -> u64 {
        if wall() { wall_ns() } else { cpu_ns() }
    }

    fn wall_ns() -> u64 {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_nanos() as u64
    }

    #[cfg(target_os = "linux")]
    fn cpu_ns() -> u64 {
        #[repr(C)]
        struct Timespec {
            sec: i64,
            nsec: i64,
        }
        unsafe extern "C" {
            fn clock_gettime(clk: i32, ts: *mut Timespec) -> i32;
        }
        const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
        let mut ts = Timespec { sec: 0, nsec: 0 };
        // SAFETY: a valid out-pointer to a C timespec; the call has no other effects.
        let rc = unsafe { clock_gettime(CLOCK_THREAD_CPUTIME_ID, &mut ts) };
        assert_eq!(rc, 0);
        ts.sec as u64 * 1_000_000_000 + ts.nsec as u64
    }

    #[cfg(not(target_os = "linux"))]
    fn cpu_ns() -> u64 {
        wall_ns()
    }
}

static PREDICT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static FORMS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn live() -> bool {
    LIVE.load(std::sync::atomic::Ordering::Relaxed)
}

fn pct(sorted: &[u128], p: usize) -> u128 {
    sorted[(sorted.len() * p).div_ceil(100) - 1]
}

fn main() {
    let mut ticks = 300usize;
    let mut reps = 1usize;
    let mut trail_on = true;
    let mut want: Vec<String> = Vec::new();
    let mut scenes: Vec<Scene> = vec![Scene::Flood];
    let mut forms = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--ticks" => ticks = args.next().unwrap().parse().unwrap(),
            "--reps" => reps = args.next().unwrap().parse().unwrap(),
            "--no-trail" => trail_on = false,
            "--wall" => clock::WALL.store(true, std::sync::atomic::Ordering::Relaxed),
            "--live" => LIVE.store(true, std::sync::atomic::Ordering::Relaxed),
            "--predict" => {
                LIVE.store(true, std::sync::atomic::Ordering::Relaxed);
                PREDICT.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            "--forms" => {
                forms = true;
                FORMS.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            // Run the cases on these L scenes instead of Flood, e.g. `--scenes fire,blast`.
            "--scenes" => {
                scenes = args
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|n| Scene::parse(n).unwrap_or_else(|| panic!("unknown scene {n}")))
                    .collect()
            }
            _ => want.push(a),
        }
    }
    let (t, _) = harness::play::content().unwrap();
    println!(
        "SIM {} L 1024x576 seed={SEED} ticks={ticks} reps={reps} trail={trail_on} live={} clock={}",
        sim::SIM_VERSION,
        live(),
        if clock::wall() { "wall" } else { "thread-cpu" }
    );
    let cases = cases(&t, forms);
    for (scene, case) in scenes
        .iter()
        .flat_map(|&sc| cases.iter().map(move |c| (sc, c)))
    {
        let name = &case.name;
        if !want.is_empty() && !want.iter().any(|w| w == name) {
            continue;
        }
        let mut runs = Vec::new();
        for _ in 0..reps {
            let (s, actions, aim) = setup(&t, scene, case);
            runs.push(run(s, &actions, aim, ticks, trail_on));
        }
        for r in &runs[1..] {
            assert_eq!(
                (r.hash, r.trail),
                (runs[0].hash, runs[0].trail),
                "{name} not repeatable"
            );
        }
        // Per-tick median across reps damps one-off stalls on a shared host.
        let med: Vec<u128> = (0..ticks)
            .map(|i| {
                let mut v: Vec<u128> = runs.iter().map(|r| r.samples[i]).collect();
                v.sort_unstable();
                v[v.len() / 2]
            })
            .collect();
        let mut sorted = med.clone();
        sorted.sort_unstable();
        let total: u128 = med.iter().sum();
        let casts = if forms {
            let r = &runs[0];
            let peak: Vec<String> = r.peak.iter().map(u16::to_string).collect();
            let flavors: Vec<String> = r.flavors.iter().map(u8::to_string).collect();
            format!(
                " casts={} rejected={} peak={} flavors={}",
                r.casts,
                r.rejected,
                peak.join(","),
                flavors.join(",")
            )
        } else {
            String::new()
        };
        let unit = if PREDICT.load(std::sync::atomic::Ordering::Relaxed) {
            "ns"
        } else {
            "us"
        };
        println!(
            "{:8} {name:9} p50_{unit}={:6} p90_{unit}={:6} p99_{unit}={:6} max_{unit}={:6} mean_{unit}={:6} hash={:016x} trail={:016x}{casts}",
            scene.name(),
            pct(&sorted, 50),
            pct(&sorted, 90),
            pct(&sorted, 99),
            pct(&sorted, 100),
            total / ticks as u128,
            runs[0].hash,
            runs[0].trail,
        );
    }
}
