//! Frame-time benchmark and periodic stats (C1, extended in C2).
//!
//! Without `bench`, logs one `BENCH` line every `secs` for the running scene (native headless
//! exits after the first). With `bench=1`, cycles [`SCENES`] with the configured upload mode
//! and logs one line each, then `BENCH DONE`. Native headless takes the `screenshot` at
//! `shot_at` seconds into the first scenario.

use std::time::Duration;

use bevy::app::AppExit;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use sim::DirtyRect;

use crate::camera::HeadlessTarget;
use crate::churn::Churn;
use crate::config::Config;
use crate::game::SimClock;
use crate::scene::{GameData, Scene, WorldSource};
use crate::world_render::{CellFeed, Probe};

/// Benchmark scenes: a starter map, a busy sim, and the synthetic worst cases.
const SCENES: [Scene; 4] = [
    Scene::Starter(0),
    Scene::Storm,
    Scene::Synthetic(Churn::Low),
    Scene::Synthetic(Churn::Max),
];
const WARMUP: f32 = 1.0;

#[derive(Resource)]
struct Bench {
    scenes: Vec<Scene>,
    current: usize,
    started: Duration,
    samples: Samples,
    shot_taken: bool,
    done: bool,
}

#[derive(Default)]
struct Samples {
    dt_ms: Vec<f32>,
    cpu_ms: Vec<f32>,
    sim_us: f64,
    ticks: f64,
    pack_us: f64,
    write_us: f64,
    bytes: f64,
    calls: f64,
    dirty: f64,
}

pub struct BenchPlugin;

impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        let cfg = app.world().resource::<Config>().clone();
        let scenes = if cfg.bench {
            match cfg.bench_scene {
                Some(s) => vec![s],
                None => SCENES.to_vec(),
            }
        } else {
            vec![cfg.scene]
        };
        // Setup builds the first scene from the config.
        app.insert_resource(Config {
            scene: scenes[0],
            ..cfg
        })
        .insert_resource(Bench {
            scenes,
            current: 0,
            started: Duration::ZERO,
            samples: Samples::default(),
            shot_taken: false,
            done: false,
        })
        .add_systems(First, frame_start)
        .add_systems(Last, advance);
    }
}

/// Records last frame's probe into the samples, then stamps this frame's start.
fn frame_start(
    probe: Res<Probe>,
    time: Res<Time<Real>>,
    clock: Res<SimClock>,
    mut bench: ResMut<Bench>,
) {
    let Ok(mut p) = probe.0.lock() else {
        return;
    };
    let since = time.elapsed().saturating_sub(bench.started).as_secs_f32();
    if since > WARMUP && p.frame_start.is_some() {
        let s = &mut bench.samples;
        s.dt_ms.push(time.delta_secs() * 1000.0);
        s.cpu_ms.push(p.frame_cpu_ns as f32 / 1e6);
        s.sim_us += clock.sim_ns_last_frame as f64 / 1e3;
        s.ticks += f64::from(clock.ticks_last_frame);
        s.pack_us += p.pack_ns as f64 / 1e3;
        s.write_us += p.write_ns as f64 / 1e3;
        s.bytes += p.bytes as f64;
        s.calls += f64::from(p.calls);
        s.dirty += f64::from(p.dirty_chunks);
    }
    p.frame_start = Some(Instant::now());
}

#[allow(clippy::too_many_arguments)]
fn advance(
    mut commands: Commands,
    cfg: Res<Config>,
    time: Res<Time<Real>>,
    data: Res<GameData>,
    mut bench: ResMut<Bench>,
    mut source: ResMut<WorldSource>,
    mut feed: ResMut<CellFeed>,
    target: Option<Res<HeadlessTarget>>,
    mut exit: MessageWriter<AppExit>,
) {
    if bench.done {
        return;
    }
    let since = time.elapsed().saturating_sub(bench.started).as_secs_f32();
    if let (Some(path), Some(target)) = (&cfg.screenshot, target)
        && !bench.shot_taken
        && bench.current == 0
        && since > cfg.shot_at
    {
        bench.shot_taken = true;
        commands
            .spawn(Screenshot::image(target.0.clone()))
            .observe(save_to_disk(path.clone()));
        info!("screenshot -> {path}");
    }
    let scene = bench.scenes[bench.current];
    let mut period = cfg.secs;
    if cfg.headless && !cfg.bench && cfg.screenshot.is_some() {
        period = period.max(cfg.shot_at + 0.5 - WARMUP);
    }
    if since < WARMUP + period || bench.samples.dt_ms.len() < 10 {
        return;
    }
    report(&bench.samples, scene, cfg.upload.name());
    bench.samples = Samples::default();
    if !cfg.bench {
        bench.started = time.elapsed() - Duration::from_secs_f32(WARMUP);
        if cfg.headless {
            bench.done = true;
            exit.write(AppExit::Success);
        }
        return;
    }
    bench.current += 1;
    bench.started = time.elapsed();
    if bench.current == bench.scenes.len() {
        bench.done = true;
        info!("BENCH DONE");
        if cfg.headless {
            exit.write(AppExit::Success);
        }
        return;
    }
    // Next scene: same grid size, so the texture is reused with one full upload.
    let next = bench.scenes[bench.current];
    match WorldSource::build(next, cfg.seed, &data) {
        Ok(mut s) => {
            let mut drop = Vec::new();
            s.drain_render_dirty(&mut drop);
            let (w, h) = s.size();
            *source = s;
            feed.dirty.clear();
            feed.dirty.push(DirtyRect { x: 0, y: 0, w, h });
        }
        Err(e) => error!("bench scene {}: {e}", next.name()),
    }
}

fn report(s: &Samples, scene: Scene, upload: &str) {
    let n = s.dt_ms.len() as f64;
    let mean = |v: &[f32]| v.iter().map(|&x| f64::from(x)).sum::<f64>() / n;
    let p95 = |v: &[f32]| {
        let mut v = v.to_vec();
        v.sort_by(f32::total_cmp);
        f64::from(v[((v.len() as f64 * 0.95) as usize).min(v.len() - 1)])
    };
    let dt = mean(&s.dt_ms);
    info!(
        "BENCH scene={} upload={} frames={} fps={:.1} dt_ms={:.2} dt_p95={:.2} cpu_ms={:.2} \
         cpu_p95={:.2} sim_us={:.0} ticks_per_frame={:.2} tick_us={:.0} pack_us={:.0} write_us={:.0} \
         kb_per_frame={:.1} writes_per_frame={:.1} dirty_chunks={:.1}",
        scene.name(),
        upload,
        n,
        1000.0 / dt,
        dt,
        p95(&s.dt_ms),
        mean(&s.cpu_ms),
        p95(&s.cpu_ms),
        s.sim_us / n,
        s.ticks / n,
        if s.ticks > 0.0 {
            s.sim_us / s.ticks
        } else {
            0.0
        },
        s.pack_us / n,
        s.write_us / n,
        s.bytes / n / 1024.0,
        s.calls / n,
        s.dirty / n,
    );
}
