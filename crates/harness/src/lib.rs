//! Headless match runner, replay tools, invariants and UI walker behind the `sp` CLI (tech §5.4).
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
//! (`sp run`, `sp observe`).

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
            Needs::Nothing => TickInput::default(),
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

fn synthetic_input(seed: u64, tick: u32) -> TickInput {
    let r = sim::rng::rng(seed ^ 0x5350_4841_5348, tick, 0, 0, 0);
    let act = match r >> 28 {
        0 => Some(Act::Cast {
            wand: (r & 3) as u8,
            power: ((r >> 8) % 100 + 1) as u8,
            overcast: r & 4 != 0,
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
