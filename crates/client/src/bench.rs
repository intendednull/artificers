//! Spike configuration and frame-time benchmark (C1).
//!
//! Options come from the URL query on the web (`?churn=high&upload=rects&bench=1`) and from
//! `--key value` arguments natively (`client --headless --bench`):
//!
//! | Key | Values | Default |
//! | :--- | :--- | :--- |
//! | `churn` | `low`, `high`, `max` | `low` |
//! | `upload` | `auto`, `rects`, `full`, `none` | `auto` |
//! | `shading` | `0`, `1` | `1` |
//! | `bench` | `1`: cycle every churn × upload pair, log one `BENCH` line each | off |
//! | `secs` | measured seconds per scenario (after 1 s warm-up) | `3` |
//! | `headless` | native only: no window, render to a 1536×864 image, wait for the GPU each frame | off |
//! | `screenshot` | native headless only: PNG path, taken 2 s into the first scenario | none |

use std::time::Duration;

use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};

use crate::churn::{Churn, Grid};
use crate::world_render::{CellFeed, Probe, UploadMode};

#[derive(Resource, Clone, Debug)]
pub struct Config {
    pub churn: Churn,
    pub upload: UploadMode,
    pub shading: bool,
    pub bench: bool,
    pub secs: f32,
    pub headless: bool,
    pub screenshot: Option<String>,
}

impl Config {
    pub fn load() -> Config {
        let mut c = Config {
            churn: Churn::Low,
            upload: UploadMode::Auto,
            shading: true,
            bench: false,
            secs: 3.0,
            headless: false,
            screenshot: None,
        };
        for (k, v) in options() {
            match k.as_str() {
                "churn" => c.churn = Churn::parse(&v).unwrap_or(c.churn),
                "upload" => c.upload = UploadMode::parse(&v).unwrap_or(c.upload),
                "shading" => c.shading = v != "0",
                "bench" => c.bench = v != "0",
                "secs" => c.secs = v.parse().unwrap_or(c.secs),
                "headless" => c.headless = v != "0",
                "screenshot" => c.screenshot = Some(v),
                _ => {}
            }
        }
        c
    }
}

#[cfg(target_arch = "wasm32")]
fn options() -> Vec<(String, String)> {
    use wasm_bindgen::prelude::*;
    #[wasm_bindgen(inline_js = "export function query() { return window.location.search; }")]
    extern "C" {
        fn query() -> String;
    }
    query()
        .trim_start_matches('?')
        .split('&')
        .filter(|kv| !kv.is_empty())
        .map(|kv| match kv.split_once('=') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None => (kv.to_string(), "1".to_string()),
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn options() -> Vec<(String, String)> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let Some(k) = args[i].strip_prefix("--") else {
            i += 1;
            continue;
        };
        match args.get(i + 1).filter(|v| !v.starts_with("--")) {
            Some(v) => {
                out.push((k.to_string(), v.clone()));
                i += 2;
            }
            None => {
                out.push((k.to_string(), "1".to_string()));
                i += 1;
            }
        }
    }
    out
}

/// The churn source (stands in for the sim).
#[derive(Resource)]
pub struct Source {
    pub grid: Grid,
    pub churn: Churn,
    pub churn_ns: u64,
}

/// Offscreen target in native headless mode (for screenshots).
#[derive(Resource)]
pub struct HeadlessTarget(pub Handle<Image>);

#[derive(Resource)]
struct Bench {
    scenarios: Vec<(Churn, UploadMode)>,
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
    churn_us: f64,
    pack_us: f64,
    write_us: f64,
    bytes: f64,
    calls: f64,
    dirty: f64,
}

const WARMUP: f32 = 1.0;
const SEED: u64 = 0x5eed_c1c1;

pub struct BenchPlugin;

impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        let cfg = app.world().resource::<Config>().clone();
        let scenarios = if cfg.bench {
            let mut v = Vec::new();
            for churn in [Churn::Low, Churn::High, Churn::Max] {
                for up in [
                    UploadMode::Auto,
                    UploadMode::Rects,
                    UploadMode::Full,
                    UploadMode::None,
                ] {
                    v.push((churn, up));
                }
            }
            v
        } else {
            vec![(cfg.churn, cfg.upload)]
        };
        // Setup builds the source and upload mode from the config: start on scenario 0.
        let (churn, upload) = scenarios[0];
        app.insert_resource(Config {
            churn,
            upload,
            ..cfg
        })
        .insert_resource(Bench {
            scenarios,
            current: 0,
            started: Duration::ZERO,
            samples: Samples::default(),
            shot_taken: false,
            done: false,
        })
        .add_systems(First, frame_start)
        .add_systems(Update, (churn_step, advance).chain());
    }
}

/// Records last frame's probe into the samples, then stamps this frame's start.
fn frame_start(
    probe: Res<Probe>,
    time: Res<Time<Real>>,
    src: Option<Res<Source>>,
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
        s.churn_us += src.map_or(0, |s| s.churn_ns) as f64 / 1e3;
        s.pack_us += p.pack_ns as f64 / 1e3;
        s.write_us += p.write_ns as f64 / 1e3;
        s.bytes += p.bytes as f64;
        s.calls += f64::from(p.calls);
        s.dirty += f64::from(p.dirty_chunks);
    }
    p.frame_start = Some(bevy::platform::time::Instant::now());
}

fn churn_step(mut src: ResMut<Source>, mut feed: ResMut<CellFeed>) {
    let t0 = bevy::platform::time::Instant::now();
    let feed = &mut *feed;
    let churn = src.churn;
    src.grid.step(&mut feed.cells, churn);
    src.grid.drain_render_dirty(&mut feed.dirty);
    src.churn_ns = t0.elapsed().as_nanos() as u64;
}

#[allow(clippy::too_many_arguments)]
fn advance(
    mut commands: Commands,
    cfg: Res<Config>,
    time: Res<Time<Real>>,
    mut bench: ResMut<Bench>,
    mut src: ResMut<Source>,
    mut feed: ResMut<CellFeed>,
    mut mode: ResMut<UploadMode>,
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
        && since > 2.0
    {
        bench.shot_taken = true;
        commands
            .spawn(Screenshot::image(target.0.clone()))
            .observe(save_to_disk(path.clone()));
        info!("screenshot -> {path}");
    }
    let (churn, up) = bench.scenarios[bench.current];
    let report_every = if cfg.bench {
        cfg.secs
    } else {
        cfg.secs.max(2.0)
    };
    if since < WARMUP + report_every || bench.samples.dt_ms.len() < 10 {
        return;
    }
    report(&bench.samples, churn, up);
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
    if bench.current == bench.scenarios.len() {
        bench.done = true;
        info!("BENCH DONE");
        if cfg.headless {
            exit.write(AppExit::Success);
        }
        return;
    }
    // Fresh grid per scenario so every run starts from the same picture.
    let (churn, up) = bench.scenarios[bench.current];
    let (grid, cells) = Grid::new(SEED);
    src.grid = grid;
    src.churn = churn;
    feed.cells = cells;
    feed.dirty.clear();
    *mode = up;
}

fn report(s: &Samples, churn: Churn, up: UploadMode) {
    let n = s.dt_ms.len() as f64;
    let mean = |v: &[f32]| v.iter().map(|&x| f64::from(x)).sum::<f64>() / n;
    let p95 = |v: &[f32]| {
        let mut v = v.to_vec();
        v.sort_by(f32::total_cmp);
        f64::from(v[((v.len() as f64 * 0.95) as usize).min(v.len() - 1)])
    };
    let dt = mean(&s.dt_ms);
    info!(
        "BENCH churn={} upload={} frames={} fps={:.1} dt_ms={:.2} dt_p95={:.2} cpu_ms={:.2} \
         cpu_p95={:.2} churn_us={:.0} pack_us={:.0} write_us={:.0} kb_per_frame={:.1} \
         writes_per_frame={:.1} dirty_chunks={:.1}",
        churn.name(),
        up.name(),
        n,
        1000.0 / dt,
        dt,
        p95(&s.dt_ms),
        mean(&s.cpu_ms),
        p95(&s.cpu_ms),
        s.churn_us / n,
        s.pack_us / n,
        s.write_us / n,
        s.bytes / n / 1024.0,
        s.calls / n,
        s.dirty / n,
    );
}

/// Grid seed shared by setup and scenario resets.
pub fn seed() -> u64 {
    SEED
}
