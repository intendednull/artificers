//! Headless match runner, replay tools, invariants and UI walker behind the `artificers-cli` CLI (tech §5.4).
//!
//! No Bevy. `net` only behind the `online` feature, `tokio`/`reqwest` only behind `llm`, so the
//! default build also compiles to `wasm32-wasip1` for the cross-target determinism gate (INV-2).
//!
//! # Status (A1)
//!
//! [`hash_trail`]: a fixed synthetic match on the churn arena whose per-tick hashes CI compares
//! between native and `wasm32-wasip1` until the golden replay corpus exists; [`bench`]: tick-time
//! statistics for tech §2.9.
//!
//! # Status (E1)
//!
//! [`play`]: headless matches with bot seats through `local_start` → `resolve` → `Lockstep`
//! (`artificers-cli run`, `artificers-cli observe`).

pub mod arena;
#[cfg(feature = "online")]
pub mod join;
pub mod matchcmd;
pub mod matchdir;
pub mod play;
pub mod replay;

use std::sync::Arc;

use sim::{Act, MatchInit, Needs, Sim, Tables, TickInput};

/// The match `hash_trail` and `bench` run: the churn or flood arena over the Phase 1 stub
/// tables, two seats with the default spellbook.
fn arena_sim(seed: u64, scene: arena::Scene) -> Option<Sim> {
    let tables = Arc::new(Tables::phase1_stub());
    let mut init = MatchInit::duel(seed, &tables);
    init.level = arena::level(&tables, seed, scene);
    Sim::new(tables, &init).ok()
}

/// Runs a synthetic match for `ticks` ticks and returns `(tick, state_hash)` every `every` ticks
/// (and after the last tick). Inputs are derived from `seed` with the sim's own stateless rng,
/// so the trail is a pure function of `(seed, ticks, every)` and the build.
pub fn hash_trail(seed: u64, ticks: u32, every: u32) -> Vec<(u32, u64)> {
    let every = every.max(1);
    // Built directly. Once B2 lands the level codec this goes through `content::resolve`
    // like every other start (tech §4.4).
    let Some(mut sim) = arena_sim(seed, arena::Scene::Churn) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut trail = Vec::new();
    for t in 0..ticks {
        let input = match sim.needs() {
            Needs::Input(_) => synthetic_input(seed, t),
            Needs::Nothing | Needs::All => TickInput::default(),
            Needs::Finished(_) => break,
        };
        sim.tick(input, &mut out);
        out.clear();
        let done = sim.tick_count();
        if done % every == 0 || t + 1 == ticks {
            trail.push((done, sim.state_hash()));
        }
    }
    trail
}

/// Tick-time statistics over a run (tech §2.9). Times in microseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BenchReport {
    pub ticks: u32,
    pub mean_us: u64,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
    pub mean_awake_chunks: u32,
    pub max_awake_chunks: u16,
    /// Chunks in the grid.
    pub chunks: u16,
}

/// Runs `warmup` untimed ticks, then times `ticks` ticks of the arena `scene`.
pub fn bench(seed: u64, scene: arena::Scene, warmup: u32, ticks: u32) -> Option<BenchReport> {
    let mut sim = arena_sim(seed, scene)?;
    let mut out = Vec::new();
    for _ in 0..warmup {
        sim.tick(TickInput::default(), &mut out);
        out.clear();
    }
    let mut times = Vec::with_capacity(ticks as usize);
    let (mut awake_sum, mut awake_max) = (0u64, 0u16);
    for _ in 0..ticks.max(1) {
        let t0 = std::time::Instant::now();
        sim.tick(TickInput::default(), &mut out);
        times.push(t0.elapsed().as_micros() as u64);
        out.clear();
        let a = sim.stats().awake_chunks;
        awake_sum += u64::from(a);
        awake_max = awake_max.max(a);
    }
    let n = times.len() as u64;
    let mean = times.iter().sum::<u64>() / n;
    times.sort_unstable();
    let pct = |p: usize| times[(times.len() * p / 100).min(times.len() - 1)];
    let (w, h) = sim.size();
    Some(BenchReport {
        ticks: n as u32,
        mean_us: mean,
        p50_us: pct(50),
        p95_us: pct(95),
        p99_us: pct(99),
        max_us: times[times.len() - 1],
        mean_awake_chunks: (awake_sum / n) as u32,
        max_awake_chunks: awake_max,
        chunks: w.div_ceil(32) * h.div_ceil(32),
    })
}

/// Builds a deterministic match on a validated `w × h` level using the shipped content tables
/// and `Ignis` vs `Geoclast` spellbooks through `content::local_start` → `content::resolve`.
pub fn sized_content_sim(w: u16, h: u16, seed: u64, scene: arena::Scene) -> Result<Sim, String> {
    let (tables, books) = play::content()?;
    let level = arena::level_data_sized(&tables, w, h, seed, scene)
        .map_err(|e| format!("arena {w}x{h}: {e:?}"))?;
    let report = level.validate(&tables);
    if !report.ok() {
        return Err(format!("arena {w}x{h} invalid: {:?}", report.failures));
    }
    let find_book = |name: &str| {
        books
            .iter()
            .find(|b| b.name == name)
            .cloned()
            .unwrap_or_else(|| tables.default_spellbook.clone())
    };
    let seats = vec![
        content::LocalSeat {
            team: sim::TeamId(0),
            spellbook: find_book("Ignis"),
            skin: None,
        },
        content::LocalSeat {
            team: sim::TeamId(1),
            spellbook: find_book("Geoclast"),
            skin: None,
        },
    ];
    let (start, blobs) = content::local_start(seed, sim::MatchConfig::duel(), &level, &seats)
        .map_err(|e| format!("local_start: {e:?}"))?;
    let init = content::resolve(&start, &blobs, &tables).map_err(|e| format!("resolve: {e:?}"))?;
    Sim::new(tables, &init).map_err(|e| format!("Sim::new: {e:?}"))
}

/// Runs a deterministic shipped-content match on a `w × h` arena for `ticks` ticks and returns
/// `(tick, state_hash)` every `every` ticks (and after the last tick), for `Map-0` S/M/L/Extreme
/// INV-2 cross-target verification.
pub fn hash_trail_sized(
    w: u16,
    h: u16,
    seed: u64,
    ticks: u32,
    every: u32,
) -> Result<Vec<(u32, u64)>, String> {
    let every = every.max(1);
    let mut sim = sized_content_sim(w, h, seed, arena::Scene::Churn)?;
    let mut out = Vec::new();
    let mut trail = Vec::new();
    for t in 0..ticks {
        let input = match sim.needs() {
            Needs::Input(_) => synthetic_input_sized(&sim, seed, t),
            Needs::Nothing | Needs::All => TickInput::default(),
            Needs::Finished(_) => break,
        };
        sim.tick(input, &mut out);
        out.clear();
        let done = sim.tick_count();
        if done.is_multiple_of(every) || t + 1 == ticks {
            trail.push((done, sim.state_hash()));
        }
    }
    Ok(trail)
}

/// Runs `warmup` untimed ticks, then times `ticks` ticks of a `w × h` arena `scene` using the
/// shipped content tables.
pub fn bench_sized(
    w: u16,
    h: u16,
    seed: u64,
    scene: arena::Scene,
    warmup: u32,
    ticks: u32,
) -> Result<BenchReport, String> {
    let mut sim = sized_content_sim(w, h, seed, scene)?;
    let mut out = Vec::new();
    for _ in 0..warmup {
        sim.tick(TickInput::default(), &mut out);
        out.clear();
    }
    let mut times = Vec::with_capacity(ticks as usize);
    let (mut awake_sum, mut awake_max) = (0u64, 0u16);
    for _ in 0..ticks.max(1) {
        let t0 = std::time::Instant::now();
        sim.tick(TickInput::default(), &mut out);
        times.push(t0.elapsed().as_micros() as u64);
        out.clear();
        let a = sim.stats().awake_chunks;
        awake_sum += u64::from(a);
        awake_max = awake_max.max(a);
    }
    let n = times.len() as u64;
    let mean = times.iter().sum::<u64>() / n;
    times.sort_unstable();
    let pct = |p: usize| times[(times.len() * p / 100).min(times.len() - 1)];
    let (sw, sh) = sim.size();
    Ok(BenchReport {
        ticks: n as u32,
        mean_us: mean,
        p50_us: pct(50),
        p95_us: pct(95),
        p99_us: pct(99),
        max_us: times[times.len() - 1],
        mean_awake_chunks: (awake_sum / n) as u32,
        max_awake_chunks: awake_max,
        chunks: sw.div_ceil(32) * sh.div_ceil(32),
    })
}

fn synthetic_input_sized(sim: &Sim, seed: u64, tick: u32) -> TickInput {
    let r = sim::rng::rng(seed ^ 0x4D41_5030_5349, tick, 0, 0, 0);
    let (w, h) = sim.size();
    let act = match r >> 28 {
        0 => Some(Act::Cast {
            slot: (r % sim::SLOTS as u32) as u8,
            power: ((r >> 8) % 61 + 40) as u8,
        }),
        1 => {
            // Exercise `Act::CastStroke` near the active artificer so Geoclast paints terrain too.
            let me = sim
                .turn()
                .active_artificer
                .and_then(|id| sim.artificers().into_iter().find(|a| a.id == id));
            if let Some(a) = me {
                let x0 = (a.pos.x + 18).clamp(8, i32::from(w) - 8) as u16;
                let y0 = (a.pos.y - 4).clamp(8, i32::from(h) - 8) as u16;
                let x1 = (a.pos.x + 36).clamp(8, i32::from(w) - 8) as u16;
                let y1 = (a.pos.y - 22).clamp(8, i32::from(h) - 8) as u16;
                let mut pts = [(0u16, 0u16); sim::STROKE_MAX_PTS];
                pts[0] = (x0, y0);
                pts[1] = (x1, y1);
                Some(Act::CastStroke {
                    slot: 0,
                    stroke: sim::Stroke { n: 2, pts },
                })
            } else {
                Some(Act::Swift {
                    power: ((r >> 8) % 100 + 1) as u8,
                })
            }
        }
        2 => Some(Act::Swift {
            power: ((r >> 8) % 100 + 1) as u8,
        }),
        3 => Some(Act::EndTurn),
        _ => None,
    };
    TickInput {
        buttons: (r & 0x07) as u8,
        aim: ((r >> 12) % 28_000 + 2_000) as u16,
        act,
    }
}

fn synthetic_input(seed: u64, tick: u32) -> TickInput {
    let r = sim::rng::rng(seed ^ 0x5350_4841_5348, tick, 0, 0, 0);
    let act = match r >> 28 {
        0 => Some(Act::Cast {
            slot: (r % sim::SLOTS as u32) as u8,
            power: ((r >> 8) % 100 + 1) as u8,
        }),
        1 => Some(Act::Swift {
            power: ((r >> 8) % 100 + 1) as u8,
        }),
        2 => Some(Act::EndTurn),
        _ => None,
    };
    TickInput {
        buttons: (r & 0x1F) as u8,
        aim: (r >> 12) as u16,
        act,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn trail_is_reproducible_and_seed_dependent() {
        let a = super::hash_trail(1, 300, 60);
        assert_eq!(a.len(), 5);
        assert_eq!(a, super::hash_trail(1, 300, 60));
        assert_ne!(a, super::hash_trail(2, 300, 60));
    }

    /// INV-4 on every tick and INV-3 (plus incremental = from-scratch hash, via restore) every
    /// 100 ticks, on both arenas: thousands of cells crossing chunk borders every tick.
    #[test]
    fn arenas_keep_cell_and_snapshot_invariants() {
        use super::arena::Scene;
        for scene in [Scene::Churn, Scene::Flood] {
            let mut sim = super::arena_sim(3, scene).expect("arena builds");
            let tables = sim.tables().clone();
            let mut out = Vec::new();
            for t in 0..400u32 {
                sim.tick(sim::TickInput::default(), &mut out);
                out.clear();
                if let Err(v) = sim.check_cells() {
                    panic!("{scene:?} tick {t}: INV-4 {v:?}");
                }
                if t % 100 == 50 {
                    let mut restored =
                        sim::Sim::restore(tables.clone(), &sim.snapshot()).expect("restores");
                    assert_eq!(
                        restored.state_hash(),
                        sim.state_hash(),
                        "{scene:?} tick {t}"
                    );
                }
            }
        }
    }
}
