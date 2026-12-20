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
    /// Raw per-tick times in measurement order (microseconds), for cross-run statistics.
    pub samples_us: Vec<u64>,
    /// Bodies alive after each measured tick: mean and max.
    pub mean_bodies: u32,
    pub max_bodies: u32,
    /// Queued grid effects after each measured tick: mean and max.
    pub mean_effects: u32,
    pub max_effects: u32,
    /// Final state hash after the measured ticks (outside the timed loop).
    pub final_hash: u64,
    /// `Tables::content_hash` of the tables the scenario ran on.
    pub content_hash: u64,
    /// Per-phase tick timing totals (nanoseconds) when built with `--features profile`.
    pub profile_totals_ns: Option<[u64; 8]>,
    pub profile_ticks: u32,
}

#[cfg(feature = "profile")]
fn profile_clock() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

/// Runs `warmup` untimed ticks, then times `ticks` ticks of the 512×288 arena `scene` using the
/// shipped content tables (same path as [`bench_sized`]).
pub fn bench(seed: u64, scene: arena::Scene, warmup: u32, ticks: u32) -> Option<BenchReport> {
    bench_sized(arena::W, arena::H, seed, scene, warmup, ticks).ok()
}

/// Builds the solo-Sandbox CA load used by the pure automaton scenarios: shipped content, one
/// seat, no turn machine transitions or early match end, so the measured work is the CA and
/// effects driven by the arena itself.
fn ca_bench_sim(w: u16, h: u16, seed: u64, scene: arena::Scene) -> Result<Sim, String> {
    let (tables, _) = play::content()?;
    let level = arena::level_data_sized(&tables, w, h, seed, scene)
        .map_err(|e| format!("arena {w}x{h}: {e:?}"))?;
    let report = level.validate(&tables);
    if !report.ok() {
        return Err(format!("arena {w}x{h} invalid: {:?}", report.failures));
    }
    let seats = vec![content::LocalSeat {
        team: sim::TeamId(0),
        spellbook: tables.default_spellbook.clone(),
        skin: None,
    }];
    let config = sim::MatchConfig {
        mode: sim::MatchMode::Sandbox,
        ..sim::MatchConfig::duel()
    };
    let (start, blobs) = content::local_start(seed, config, &level, &seats)
        .map_err(|e| format!("local_start: {e:?}"))?;
    let init = content::resolve(&start, &blobs, &tables).map_err(|e| format!("resolve: {e:?}"))?;
    Sim::new(tables, &init).map_err(|e| format!("Sim::new: {e:?}"))
}

/// Crafted six-seat spellbooks covering every shipped module at least once and all six swift
/// utilities: standard slots cycle standard deliveries/modifiers/triggers, Ultimate slots cycle
/// all ultimate-only modules plus trigger+delivery pairs.
fn runes_books(tables: &Tables) -> Result<Vec<sim::Spellbook>, String> {
    use sim::tables::ModuleKind;
    let mref = |idx: usize, n: usize| -> sim::ModuleRef {
        let m = &tables.modules[idx];
        let material = if m.materials.is_empty() {
            None
        } else {
            Some(m.materials[n % m.materials.len()])
        };
        sim::ModuleRef {
            module: idx as u8,
            material,
        }
    };
    let (mut sd, mut sm, mut st) = (Vec::new(), Vec::new(), Vec::new());
    let (mut ud, mut um) = (Vec::new(), Vec::new());
    for (i, m) in tables.modules.iter().enumerate() {
        if m.id == "stamp_row" {
            continue;
        }
        match (m.ultimate_only, m.kind) {
            (false, ModuleKind::Delivery(_)) => sd.push(i),
            (false, ModuleKind::Modifier) => sm.push(i),
            (false, ModuleKind::Trigger(_)) => st.push(i),
            (true, ModuleKind::Delivery(_)) => ud.push(i),
            (true, ModuleKind::Modifier) => um.push(i),
            (true, ModuleKind::Trigger(_)) => {}
        }
    }
    if sd.is_empty() || ud.is_empty() {
        return Err("content has no standard or ultimate delivery module".into());
    }
    let mut std_spells = Vec::with_capacity(30);
    for i in 0..30usize {
        let mut mods = Vec::new();
        if !sm.is_empty() {
            mods.push(mref(sm[i % sm.len()], i));
        }
        mods.push(mref(sd[i % sd.len()], i));
        if !st.is_empty() && i % 2 == 0 {
            mods.push(mref(st[i % st.len()], i));
            mods.push(mref(sd[(i + 1) % sd.len()], i + 1));
        }
        std_spells.push(sim::SpellRef(mods));
    }
    let mut ult_spells = Vec::with_capacity(12);
    for i in 0..12usize {
        let mut mods = Vec::new();
        if !um.is_empty() {
            mods.push(mref(um[i % um.len()], i));
        }
        mods.push(mref(ud[i % ud.len()], i));
        if !st.is_empty() && i % 2 == 0 {
            mods.push(mref(st[(i + 2) % st.len()], i + 2));
            mods.push(mref(ud[(i + 1) % ud.len()], i + 1));
        }
        ult_spells.push(sim::SpellRef(mods));
    }
    let mut books = Vec::with_capacity(6);
    for seat in 0..6usize {
        let mut spells: [sim::SpellRef; sim::STANDARD_SLOTS] =
            core::array::from_fn(|_| sim::SpellRef(Vec::new()));
        let mut ultimates: [sim::SpellRef; sim::ULTIMATE_SLOTS] =
            core::array::from_fn(|_| sim::SpellRef(Vec::new()));
        for (slot, s) in spells.iter_mut().enumerate() {
            *s = std_spells[(seat * 5 + slot) % std_spells.len()].clone();
        }
        for (slot, s) in ultimates.iter_mut().enumerate() {
            *s = ult_spells[(seat * 2 + slot) % ult_spells.len()].clone();
        }
        let util = if tables.utilities.is_empty() {
            0
        } else {
            (seat % tables.utilities.len()) as u8
        };
        let book = sim::Spellbook {
            name: format!("Runes {}", seat + 1),
            spells,
            ultimates,
            swift: sim::UtilityId(util),
        };
        if let Err(e) = sim::validate_spellbook(tables, &book) {
            return Err(format!("crafted runes book {seat} invalid: {e:?}"));
        }
        books.push(book);
    }
    Ok(books)
}

/// Builds the turn-based sudden-death scenario: short phases and high HP keep the turn machine
/// and Rising Lava Tide active across a default 300-tick run.
fn tide_bench_sim(w: u16, h: u16, seed: u64) -> Result<Sim, String> {
    let (tables, books) = play::content()?;
    let level = arena::level_data_sized(&tables, w, h, seed, arena::Scene::Tide)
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
    let mut config = sim::MatchConfig::duel();
    config.hp = 60_000;
    config.phase_ticks = sim::PhaseTicks {
        intro: 2,
        action: Some(4),
        retreat: 2,
        chaos_min: 2,
        chaos_cap: 4,
        resolve: 2,
    };
    config.sudden_death = sim::SuddenDeath {
        calamity: Some(sim::Calamity::LavaTide),
        start_round: 1,
    };
    let (start, blobs) = content::local_start(seed, config, &level, &seats)
        .map_err(|e| format!("local_start: {e:?}"))?;
    let init = content::resolve(&start, &blobs, &tables).map_err(|e| format!("resolve: {e:?}"))?;
    Sim::new(tables, &init).map_err(|e| format!("Sim::new: {e:?}"))
}

/// Builds the six-seat scripted load for every spell scenario: shipped content, scene-specific
/// spellbooks, open Sandbox (or Live Trial for `live`) so matches do not end early.
fn spell_bench_sim(w: u16, h: u16, seed: u64, scene: arena::Scene) -> Result<Sim, String> {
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
    let names: [&str; 6] = match scene {
        arena::Scene::Paint => ["Geoclast"; 6],
        arena::Scene::Dig => [
            "Geoclast", "Volta", "Geoclast", "Volta", "Geoclast", "Volta",
        ],
        arena::Scene::Runes => [""; 6],
        _ => ["Ignis", "Volta", "Vial", "Geoclast", "Ignis", "Volta"],
    };
    let custom = if scene == arena::Scene::Runes {
        Some(runes_books(&tables)?)
    } else {
        None
    };
    let live = scene == arena::Scene::Live;
    let seats: Vec<content::LocalSeat> = (0..6)
        .map(|i| content::LocalSeat {
            team: sim::TeamId(if live { 0 } else { (i % 2) as u8 }),
            spellbook: match &custom {
                Some(c) => c[i].clone(),
                None => find_book(names[i]),
            },
            skin: None,
        })
        .collect();
    let config = sim::MatchConfig {
        mode: if live {
            sim::MatchMode::Live
        } else {
            sim::MatchMode::Sandbox
        },
        hp: if live {
            1000
        } else {
            sim::MatchConfig::duel().hp
        },
        ..sim::MatchConfig::duel()
    };
    let (start, blobs) = content::local_start(seed, config, &level, &seats)
        .map_err(|e| format!("local_start: {e:?}"))?;
    let init = content::resolve(&start, &blobs, &tables).map_err(|e| format!("resolve: {e:?}"))?;
    if live {
        Sim::new(tables, &init).map_err(|e| format!("Sim::new: {e:?}"))
    } else {
        Sim::new_open_sandbox(tables, &init).map_err(|e| format!("Sim::new_open_sandbox: {e:?}"))
    }
}

/// Deterministic scripted inputs for the live spell scenarios. Fills `inputs` with one entry
/// per seat (six seats).
fn bench_inputs(
    scene: arena::Scene,
    seed: u64,
    tick: u32,
    w: u16,
    h: u16,
    inputs: &mut Vec<TickInput>,
) {
    inputs.clear();
    inputs.resize(6, TickInput::default());
    match scene {
        arena::Scene::Spells => {
            // Normal live cooldowns: each seat tries to cast every 36 ticks (staggered), cycling
            // the five standard slots and firing an Ultimate periodically.
            for s in 0..6u32 {
                if !(tick + s * 6).is_multiple_of(36) {
                    continue;
                }
                let r = sim::rng::rng(seed ^ 0x0053_5045_4C4C, tick, s as u16, 0, 7);
                let slot = if (tick / 360 + s).is_multiple_of(4) && (tick + s).is_multiple_of(3) {
                    5 + (s as u8 % 2)
                } else {
                    ((tick / 36 + s) % 5) as u8
                };
                inputs[s as usize] = TickInput {
                    buttons: 0,
                    aim: ((r >> 12) % 28_000 + 2_000) as u16,
                    act: Some(Act::Cast {
                        slot,
                        power: ((r >> 8) % 61 + 40) as u8,
                    }),
                };
            }
        }
        arena::Scene::Volley => {
            if tick == 0 {
                // Turn off cooldowns for every seat (open-Sandbox tool).
                for input in inputs.iter_mut() {
                    input.act = Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(true)));
                }
            } else {
                // One seat casts per tick, cycling all seven slots including both Ultimates.
                let s = (tick as usize) % 6;
                let r = sim::rng::rng(seed ^ 0x564F_4C4C_4559, tick, s as u16, 0, 8);
                let slot = ((tick / 6 + s as u32) % sim::SLOTS as u32) as u8;
                inputs[s] = TickInput {
                    buttons: 0,
                    aim: ((r >> 12) % 28_000 + 2_000) as u16,
                    act: Some(Act::Cast {
                        slot,
                        power: ((r >> 8) % 61 + 40) as u8,
                    }),
                };
            }
        }
        arena::Scene::Paint => {
            if tick == 0 {
                for input in inputs.iter_mut() {
                    input.act = Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(true)));
                }
            } else {
                let s = ((tick - 1) as usize) % 6;
                let phase = (tick - 1) / 6 + s as u32;
                let r = sim::rng::rng(seed ^ 0x0050_4149_4E54, tick, s as u16, 0, 9);
                let x0 = ((u32::from(w) / 5 + (phase * 37) % (u32::from(w) * 3 / 5)) as u16)
                    .min(w.saturating_sub(2));
                let y0 = ((u32::from(h) / 4 + (phase * 23) % (u32::from(h) / 3)) as u16)
                    .min(h.saturating_sub(2));
                let x1 = (x0 + w / 6).min(w.saturating_sub(1));
                let y1 = (y0 + h / 10).min(h.saturating_sub(1));
                let mut pts = [(0u16, 0u16); sim::STROKE_MAX_PTS];
                pts[0] = (x0, y0);
                pts[1] = (x1, y1);
                let slot = if phase.is_multiple_of(2) { 0 } else { 5 };
                inputs[s] = TickInput {
                    buttons: 0,
                    aim: (r >> 16) as u16,
                    act: Some(Act::CastStroke {
                        slot,
                        stroke: sim::Stroke { n: 2, pts },
                    }),
                };
            }
        }
        arena::Scene::Dig => {
            if tick == 0 {
                for input in inputs.iter_mut() {
                    input.act = Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(true)));
                }
            } else {
                let s = ((tick - 1) as usize) % 6;
                let round = (tick - 1) / 6;
                let slot = (round % sim::SLOTS as u32) as u8;
                let r = sim::rng::rng(seed ^ 0x0044_4947, tick, s as u16, 0, 10);
                let aim = (49_152i32 + (r >> 12) as i32 % 6_000 - 3_000).clamp(0, 65_535) as u16;
                inputs[s] = TickInput {
                    buttons: 0,
                    aim,
                    act: Some(Act::Cast {
                        slot,
                        power: ((r >> 8) % 31 + 70) as u8,
                    }),
                };
            }
        }
        arena::Scene::Runes => {
            if tick == 0 {
                for input in inputs.iter_mut() {
                    input.act = Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(true)));
                }
            } else {
                let s = ((tick - 1) as usize) % 6;
                let round = (tick - 1) / 6;
                let r = sim::rng::rng(seed ^ 0x0052_554E_4553, tick, s as u16, 0, 11);
                let act = if round.is_multiple_of(8) {
                    Some(Act::Swift {
                        power: ((r >> 8) % 61 + 40) as u8,
                    })
                } else {
                    Some(Act::Cast {
                        slot: (round % sim::SLOTS as u32) as u8,
                        power: ((r >> 8) % 41 + 60) as u8,
                    })
                };
                inputs[s] = TickInput {
                    buttons: 0,
                    aim: (r >> 16) as u16,
                    act,
                };
            }
        }
        arena::Scene::Alchemy => {
            if tick == 0 {
                for input in inputs.iter_mut() {
                    input.act = Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(true)));
                }
            } else {
                let s = ((tick - 1) as usize) % 6;
                let round = (tick - 1) / 6;
                let r = sim::rng::rng(seed ^ 0x414C_4348_454D, tick, s as u16, 0, 13);
                let act = if round.is_multiple_of(8) {
                    let k = round / 8;
                    let xs = [18u32, 30, 42, 58, 70, 82];
                    let x = ((u32::from(w) * xs[((k as usize) + s) % 6] / 100) as u16).min(w - 1);
                    let y = ((u32::from(h) * 58 / 100) as u16).min(h - 1);
                    Some(Act::Sandbox(sim::SandboxOp::Paint {
                        x,
                        y,
                        mat: sim::MatId((k % 28) as u8),
                        radius: (5 + (k % 4)) as u8,
                    }))
                } else if round % 8 == 4 {
                    let x =
                        ((u32::from(w) / 4 + (round * 37) % (u32::from(w) / 2)) as u16).min(w - 1);
                    let y =
                        ((u32::from(h) / 2 + (round * 13) % (u32::from(h) / 3)) as u16).min(h - 1);
                    Some(Act::Sandbox(sim::SandboxOp::SpawnDummy { x, y }))
                } else {
                    Some(Act::Cast {
                        slot: (round % sim::SLOTS as u32) as u8,
                        power: ((r >> 8) % 41 + 60) as u8,
                    })
                };
                inputs[s] = TickInput {
                    buttons: 0,
                    aim: (r >> 16) as u16,
                    act,
                };
            }
        }
        arena::Scene::Live => {
            for s in 0..6u32 {
                let r = sim::rng::rng(seed ^ 0x4C49_5645, tick, s as u16, 0, 12);
                let buttons = match (tick / 30 + s) % 4 {
                    0 => sim::buttons::LEFT,
                    1 => sim::buttons::RIGHT,
                    2 => sim::buttons::HOVER,
                    _ => sim::buttons::RIGHT | sim::buttons::HOVER,
                };
                let mut act = None;
                if (tick + s * 6).is_multiple_of(36) {
                    let slot = ((tick / 36 + s) % sim::SLOTS as u32) as u8;
                    act = Some(Act::Cast {
                        slot,
                        power: ((r >> 8) % 61 + 40) as u8,
                    });
                } else if (tick + s * 11).is_multiple_of(90) {
                    act = Some(Act::Swift {
                        power: ((r >> 8) % 61 + 40) as u8,
                    });
                }
                inputs[s as usize] = TickInput {
                    buttons,
                    aim: ((r >> 12) % 28_000 + 2_000) as u16,
                    act,
                };
            }
        }
        _ => {}
    }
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
/// shipped content tables. `spells` and `volley` run six-seat open Sandbox sessions with
/// scripted casts; the other scenes are pure CA workloads with default input.
pub fn bench_sized(
    w: u16,
    h: u16,
    seed: u64,
    scene: arena::Scene,
    warmup: u32,
    ticks: u32,
) -> Result<BenchReport, String> {
    let mut sim = if scene == arena::Scene::Tide {
        tide_bench_sim(w, h, seed)?
    } else if scene.is_spell_scene() {
        spell_bench_sim(w, h, seed, scene)?
    } else {
        ca_bench_sim(w, h, seed, scene)?
    };
    let spell = scene.is_spell_scene();
    let mut out = Vec::new();
    let mut inputs = Vec::new();
    let mut times = Vec::with_capacity(ticks as usize);
    let (mut awake_sum, mut awake_max) = (0u64, 0u16);
    let (mut body_sum, mut body_max) = (0u64, 0u32);
    let (mut effect_sum, mut effect_max) = (0u64, 0u32);
    let total = warmup.saturating_add(ticks.max(1));
    for t in 0..total {
        #[cfg(feature = "profile")]
        if t == warmup {
            sim.set_profiler(Some(profile_clock));
        }
        if spell {
            bench_inputs(scene, seed, t, w, h, &mut inputs);
        }
        let t0 = std::time::Instant::now();
        if spell {
            sim.tick_multi(&inputs, &mut out);
        } else {
            sim.tick(TickInput::default(), &mut out);
        }
        let elapsed = t0.elapsed().as_micros() as u64;
        out.clear();
        if t >= warmup {
            times.push(elapsed);
            let a = sim.stats().awake_chunks;
            awake_sum += u64::from(a);
            awake_max = awake_max.max(a);
            let b = sim.bodies().len() as u32;
            body_sum += u64::from(b);
            body_max = body_max.max(b);
            let e = sim.effects_queued();
            effect_sum += u64::from(e);
            effect_max = effect_max.max(e);
        }
    }
    #[cfg(feature = "profile")]
    let (profile_totals_ns, profile_ticks) = (Some(sim.profile_totals()), sim.profile_ticks());
    #[cfg(not(feature = "profile"))]
    let (profile_totals_ns, profile_ticks) = (None, 0);
    let final_hash = sim.state_hash();
    let content_hash = sim.tables().content_hash;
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
        samples_us: times,
        mean_bodies: (body_sum / n) as u32,
        max_bodies: body_max,
        mean_effects: (effect_sum / n) as u32,
        max_effects: effect_max,
        final_hash,
        content_hash,
        profile_totals_ns,
        profile_ticks,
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

    /// Every benchmark scenario builds, runs cleanly, and is deterministic in its seed; spell
    /// scenarios actually exercise scripted casts and bodies.
    #[test]
    fn bench_scenarios_run_cleanly_and_deterministically() {
        use super::arena::Scene;
        let scenes = [
            Scene::Churn,
            Scene::Flood,
            Scene::Liquids,
            Scene::Fire,
            Scene::Blast,
            Scene::Spells,
            Scene::Volley,
            Scene::React,
            Scene::Paint,
            Scene::Dig,
            Scene::Runes,
            Scene::Live,
            Scene::Alchemy,
            Scene::Tide,
        ];
        for scene in scenes {
            let run = || {
                let mut sim = if scene.is_spell_scene() {
                    super::spell_bench_sim(512, 288, 1, scene).expect("spell sim")
                } else {
                    super::ca_bench_sim(512, 288, 1, scene).expect("ca sim")
                };
                let mut out = Vec::new();
                let mut inputs = Vec::new();
                let mut bodies = 0u32;
                for t in 0..30u32 {
                    if scene.is_spell_scene() {
                        super::bench_inputs(scene, 1, t, 512, 288, &mut inputs);
                        sim.tick_multi(&inputs, &mut out);
                    } else {
                        sim.tick(sim::TickInput::default(), &mut out);
                    }
                    out.clear();
                    sim.check_cells()
                        .unwrap_or_else(|v| panic!("{scene:?} tick {t}: INV-4 {v:?}"));
                    sim.check_actors()
                        .unwrap_or_else(|v| panic!("{scene:?} tick {t}: INV-5/6/8 {v}"));
                    bodies = bodies.max(sim.bodies().len() as u32);
                }
                (sim.state_hash(), bodies)
            };
            let (h1, bodies1) = run();
            let (h2, _) = run();
            assert_eq!(h1, h2, "{scene:?} is not deterministic");
            if scene.is_spell_scene() {
                assert!(bodies1 > 0, "{scene:?} spawned no bodies");
            }
        }
    }

    /// Lockstep/networking hot operations on a golden replay: per-tick sim step, periodic state
    /// hash (turn/snapshot checkpoints), snapshot serialization and restore validation.
    /// Median ns over the measured operations; run with --ignored --nocapture.
    #[test]
    #[ignore = "manual native lockstep/net benchmark"]
    fn time_net_paths() {
        use std::time::Instant;
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/replays/ignis_v_volta_apothecary.json"
        );
        let file: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("golden replay"))
                .expect("json");
        let start: sim::MatchStart =
            serde_json::from_str(file["start"].as_str().expect("start")).expect("start");
        let blobs: Vec<Vec<u8>> = serde_json::from_value(file["blobs"].clone()).expect("blobs");
        let inputs: Vec<(u32, sim::TickInput)> =
            serde_json::from_value(file["inputs"].clone()).expect("inputs");
        let tables = crate::replay::shipped_tables().expect("tables");
        let blobs: content::Blobs = blobs
            .into_iter()
            .map(|b| (sim::BlobHash::of(&b), b))
            .collect();
        let init = content::resolve(&start, &blobs, &tables).expect("resolve");
        let mut sim = sim::Sim::new(tables.clone(), &init).expect("sim");
        let ticks = file["ticks"].as_u64().unwrap_or(600).min(600) as u32;
        let mut next = inputs.iter().peekable();
        let mut out = Vec::new();
        let mut tick_ns = Vec::new();
        let mut hash_ns = Vec::new();
        let mut snapshot_ns = Vec::new();
        let mut restore_ns = Vec::new();
        let mut snapshot_bytes = 0usize;
        for k in 0..ticks {
            let tick = sim.tick_count();
            while next.peek().is_some_and(|(t, _)| *t < tick) {
                next.next();
            }
            let input = match sim.needs() {
                sim::Needs::Input(_) => match next.peek() {
                    Some((t, i)) if *t == tick => *i,
                    _ => sim::TickInput::default(),
                },
                sim::Needs::Nothing | sim::Needs::All => sim::TickInput::default(),
                sim::Needs::Finished(_) => break,
            };
            let t0 = Instant::now();
            sim.tick(input, &mut out);
            tick_ns.push(t0.elapsed().as_nanos() as u64);
            out.clear();
            if (k + 1).is_multiple_of(60) {
                let t = Instant::now();
                let _ = sim.state_hash();
                hash_ns.push(t.elapsed().as_nanos() as u64);
            }
            if (k + 1) == ticks / 2 || (k + 1) == ticks {
                let snap = {
                    let t = Instant::now();
                    let s = sim.snapshot();
                    snapshot_ns.push(t.elapsed().as_nanos() as u64);
                    s
                };
                snapshot_bytes = snap.len();
                let t = Instant::now();
                let restored = sim::Sim::restore(tables.clone(), &snap).expect("restore");
                restore_ns.push(t.elapsed().as_nanos() as u64);
                assert_eq!(restored.tick_count(), sim.tick_count());
            }
        }
        let median = |mut v: Vec<u64>| -> u64 {
            v.sort_unstable();
            v.get(v.len() / 2).copied().unwrap_or(0)
        };
        println!("net tick median {} ns ticks {}", median(tick_ns), ticks);
        println!("net hash median {} ns", median(hash_ns));
        println!(
            "net snapshot median {} ns bytes {}",
            median(snapshot_ns),
            snapshot_bytes
        );
        println!("net restore median {} ns", median(restore_ns));

        // Lockstep rollback/resimulation: speculate one local tick, then deliver a canonical
        // Forfeit that does not echo it, forcing the turn-start snapshot restore + log replay.
        let mut rollback_ns = Vec::new();
        for _ in 0..21 {
            let base = sim::Sim::new(tables.clone(), &init).expect("sim");
            let mut ls = proto::Lockstep::new(base, 0, vec![sim::SeatId(0), sim::SeatId(1)]);
            let mut ev = Vec::new();
            let mut guard = 0u32;
            while ls.local_turn().is_none() && guard < 2_000 {
                ls.advance(1, &mut ev);
                ev.clear();
                guard += 1;
            }
            assert!(ls.push_local(sim::TickInput::default(), &mut ev));
            let seq = ls.next_seq();
            let t = Instant::now();
            ls.on_log(
                seq,
                proto::LogEntry::Ctl(proto::Ctl::Forfeit(sim::SeatId(0))),
            )
            .expect("on_log");
            rollback_ns.push(t.elapsed().as_nanos() as u64);
            assert_eq!(ls.rollbacks(), 1);
        }
        println!("net rollback median {} ns", median(rollback_ns));
    }

    #[test]
    fn large_map_gas_stream_and_fuse_restore_within_wire_budget() {
        let set = content::load(&content::builtin::files()).unwrap();
        let tables = std::sync::Arc::new(content::compile(&set).unwrap());
        let mut init = sim::MatchInit::duel(7, &tables);
        init.config.mode = sim::MatchMode::Sandbox;
        init.seats.truncate(1);
        init.seats[0].spellbook = content::spellbooks(&set, &tables)
            .unwrap()
            .into_iter()
            .find(|b| b.name == "Zephyr")
            .unwrap();
        init.level = sim::Level::flat(1024, 576);
        init.level.spawns = vec![(256, 440)];
        let mut live = sim::Sim::new(tables.clone(), &init).unwrap();
        let mut events = Vec::new();
        live.tick(
            sim::TickInput {
                act: Some(sim::Act::Cast {
                    slot: 0,
                    power: 100,
                }),
                ..Default::default()
            },
            &mut events,
        );
        for tick in 1..=105 {
            if matches!(tick, 20 | 60 | 95) {
                let gas = live.gas_snapshot().unwrap();
                assert!(if tick < 90 {
                    gas.miasma.iter().any(|&d| d > 0)
                } else {
                    gas.flame.iter().any(|&d| d > 0)
                });
                let bytes = live.snapshot();
                eprintln!("gas snapshot t={tick} {} bytes", bytes.len());
                assert!(bytes.len() <= proto::MAX_SNAPSHOT_RAW_BYTES);
                let mut restored = sim::Sim::restore(tables.clone(), &bytes).unwrap();
                restored.tick(Default::default(), &mut events);
                live.tick(Default::default(), &mut events);
                assert_eq!(restored.state_hash(), live.state_hash());
            } else {
                live.tick(Default::default(), &mut events);
            }
        }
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
