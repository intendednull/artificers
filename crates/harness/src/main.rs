//! `sp`: the headless harness CLI (tech §5.4).
//!
//! U0 commands:
//!
//! ```text
//! sp version                                       SIM_VERSION, PROTO_VERSION, build target
//! sp hash-trail [--seed N] [--ticks N] [--every N] one "tick hash" line per sample
//! sp bench [--scene churn|flood] [--seed N] [--warmup N] [--ticks N]
//!                                                  tick-time statistics (tech §2.9)
//! sp ui walk [suite.json …]                        headless UI suites (default tests/ui/suite_*.json)
//! sp ui crawl [--seed N] [--steps N]               random UI crawler (UI-3/4/5)
//! ```

use std::process::ExitCode;

const USAGE: &str = "usage: sp version | sp hash-trail [--seed N] [--ticks N] [--every N] \
                     | sp bench [--scene churn|flood] [--seed N] [--warmup N] [--ticks N] \
                     | sp ui walk [suite.json ...] | sp ui crawl [--seed N] [--steps N]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("version") => {
            println!(
                "sim_version {} proto_version {} target {}",
                sim::SIM_VERSION,
                proto::PROTO_VERSION,
                if cfg!(target_arch = "wasm32") {
                    "wasm32"
                } else {
                    "native"
                }
            );
            ExitCode::SUCCESS
        }
        Some("hash-trail") => match parse_trail_args(&args[1..]) {
            Ok((seed, ticks, every)) => {
                for (tick, hash) in harness::hash_trail(seed, ticks, every) {
                    println!("{tick} {hash:016x}");
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("sp hash-trail: {e}\n{USAGE}");
                ExitCode::from(2)
            }
        },
        Some("ui") => match args.get(1).map(String::as_str) {
            Some("walk") => ui_walk(&args[2..]),
            Some("crawl") => ui_crawl(&args[2..]),
            _ => {
                eprintln!("{USAGE}");
                ExitCode::from(2)
            }
        },
        Some("bench") => match parse_bench_args(&args[1..]) {
            Ok((scene, seed, warmup, ticks)) => match harness::bench(seed, scene, warmup, ticks) {
                Some(r) => {
                    let target = if cfg!(target_arch = "wasm32") {
                        "wasm32"
                    } else {
                        "native"
                    };
                    println!(
                        "bench {scene:?} seed {seed} target {target}: {} ticks after {warmup} warmup\n  \
                         tick us: mean {} p50 {} p95 {} p99 {} max {}\n  \
                         awake chunks: mean {} max {} of {}\n  \
                         real-time factor at mean: {:.1}x",
                        r.ticks,
                        r.mean_us,
                        r.p50_us,
                        r.p95_us,
                        r.p99_us,
                        r.max_us,
                        r.mean_awake_chunks,
                        r.max_awake_chunks,
                        r.chunks,
                        16_667.0 / r.mean_us.max(1) as f64,
                    );
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("sp bench: arena failed to build");
                    ExitCode::FAILURE
                }
            },
            Err(e) => {
                eprintln!("sp bench: {e}\n{USAGE}");
                ExitCode::from(2)
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// `sp ui walk`: runs suite files, prints one line per suite and the UI-2 coverage report.
fn ui_walk(files: &[String]) -> ExitCode {
    let mut paths: Vec<std::path::PathBuf> = files.iter().map(Into::into).collect();
    if paths.is_empty() {
        let dir = std::path::Path::new("tests/ui");
        match std::fs::read_dir(dir) {
            Ok(rd) => {
                paths = rd
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("suite_") && n.ends_with(".json"))
                    })
                    .collect();
                paths.sort();
            }
            Err(e) => {
                eprintln!("sp ui walk: {}: {e}", dir.display());
                return ExitCode::from(2);
            }
        }
    }
    let mut cov = ui::walk::Coverage::default();
    let mut failed = 0;
    for p in &paths {
        let suite: ui::walk::Suite = match std::fs::read_to_string(p)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
        {
            Ok(s) => s,
            Err(e) => {
                println!("FAIL {}: {e}", p.display());
                failed += 1;
                continue;
            }
        };
        let r = ui::walk::run_suite(&suite);
        match &r.failure {
            None => println!("pass {} ({} steps)", r.name, r.steps_run),
            Some((i, msg)) => {
                failed += 1;
                println!("FAIL {} step {i}: {msg}", r.name);
            }
        }
        cov.merge(&r.coverage);
    }
    let report = cov.report();
    println!("coverage: {report}");
    if !report.unseen.is_empty() {
        println!("never visible: {:?}", report.unseen);
    }
    if !report.unactivated.is_empty() {
        println!("never activated: {:?}", report.unactivated);
    }
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `sp ui crawl`: one seeded random crawl; exits non-zero on any invariant violation.
fn ui_crawl(args: &[String]) -> ExitCode {
    let (mut seed, mut steps) = (1u64, 2000u32);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let Some(value) = it.next() else {
            eprintln!("sp ui crawl: {flag} needs a value\n{USAGE}");
            return ExitCode::from(2);
        };
        let ok = match flag.as_str() {
            "--seed" => value.parse().map(|v| seed = v).is_ok(),
            "--steps" => value.parse().map(|v| steps = v).is_ok(),
            _ => false,
        };
        if !ok {
            eprintln!("sp ui crawl: bad flag {flag} {value}\n{USAGE}");
            return ExitCode::from(2);
        }
    }
    let r = ui::walk::crawl(seed, steps);
    println!(
        "crawl seed {seed}: {} steps, {} screen/modal states, coverage: {}",
        r.steps,
        r.states,
        r.coverage.report()
    );
    for v in &r.violations {
        println!("VIOLATION {v}");
    }
    if r.violations.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn parse_trail_args(args: &[String]) -> Result<(u64, u32, u32), String> {
    let (mut seed, mut ticks, mut every) = (1u64, 600u32, 60u32);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let bad = |_| format!("bad value for {flag}: {value}");
        match flag.as_str() {
            "--seed" => seed = value.parse().map_err(bad)?,
            "--ticks" => ticks = value.parse().map_err(bad)?,
            "--every" => every = value.parse().map_err(bad)?,
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    Ok((seed, ticks, every))
}

fn parse_bench_args(args: &[String]) -> Result<(harness::arena::Scene, u64, u32, u32), String> {
    let (mut scene, mut seed, mut warmup, mut ticks) =
        (harness::arena::Scene::Churn, 1u64, 0u32, 600u32);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let bad = |_| format!("bad value for {flag}: {value}");
        match flag.as_str() {
            "--scene" => {
                scene = harness::arena::Scene::parse(value)
                    .ok_or_else(|| format!("unknown scene {value}"))?
            }
            "--seed" => seed = value.parse().map_err(bad)?,
            "--warmup" => warmup = value.parse().map_err(bad)?,
            "--ticks" => ticks = value.parse().map_err(bad)?,
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    Ok((scene, seed, warmup, ticks))
}
