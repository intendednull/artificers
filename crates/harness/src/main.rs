//! `artificers-cli`: the headless harness CLI (tech §5.4).
//!
//! U0 commands:
//!
//! ```text
//! artificers-cli version                                       SIM_VERSION, PROTO_VERSION, build target
//! artificers-cli hash-trail [--seed N] [--ticks N] [--every N] one "tick hash" line per sample
//! artificers-cli bench [--scene churn|flood|liquids|fire|blast|spells|volley|react|paint|dig|runes|live|alchemy|tide]
//!                      [--seed N] [--warmup N] [--ticks N] [--size S|M|L|XS|WIDE|TALL|WxH]
//!                      [--json]
//!                                                  tick-time statistics (tech §2.9)
//! artificers-cli replay trail FILE                           replay a golden replay; "tick hash" lines
//! artificers-cli replay verify FILE …                          replay and compare with the stored trails
//! artificers-cli replay record-corpus DIR                      re-record the golden corpus into DIR
//! artificers-cli ui walk [suite.json …]                        headless UI suites (default tests/ui/suite_*.json)
//! artificers-cli ui crawl [--seed N] [--steps N]               random UI crawler (UI-3/4/5)
//! artificers-cli run [--map M] [--seed N] [--p1 K] [--p2 K] [--books B,B] [--max-ticks N] [--quiet]
//!                                                  one headless match; K = bot:easy|bot:tactical|pass
//! artificers-cli live [--map M] [--seed N] [--seats K,K,…] [--books B,B,…] [--max-ticks N]
//!                                                  one headless Live Trial of reactive bots
//!                                                  (K = bot:easy|bot:tactical|pass; 2–6 seats)
//! artificers-cli observe [run flags] [--tick N] [--seat S] [--detail brief|standard|full]
//!                                                  the observation JSON at the first Action phase
//!                                                  at or after tick N (default: the first one)
//! artificers-cli join URL --room CODE --dir D [--token HEX] [--bot easy|tactical]
//! artificers-cli host URL --dir D [--bot …] [--llm-slots N] [--map M] [--hp N] [--llm-think S]
//!                                                  live relay rooms (feature `online`, I2c)
//! artificers-cli match new|rules|observe|preview|act|status|replay-check|summarize|serve …
//!                                                  turn-file matches for LLM seats (E2;
//!                                                  `artificers-cli match` alone prints its usage)
//! ```

use std::process::ExitCode;

const USAGE: &str = "usage: artificers-cli version | artificers-cli hash-trail [--seed N] [--ticks N] [--every N] [--size S|M|L|XS|WIDE|TALL|WxH] \
                     | artificers-cli bench [--scene churn|flood|liquids|fire|blast|spells|volley|react|paint|dig|runes|live|alchemy|tide] [--seed N] [--warmup N] [--ticks N] [--size S|M|L|XS|WIDE|TALL|WxH] [--json] \
                     | artificers-cli replay trail FILE | artificers-cli replay verify FILE... \
                     | artificers-cli replay record-corpus DIR | artificers-cli ui walk [suite.json ...] | artificers-cli ui crawl [--seed N] [--steps N] \
                     | artificers-cli run [--map M] [--seed N] [--p1 K] [--p2 K] [--books B,B] [--max-ticks N] [--quiet] \
                     | artificers-cli live [--map M] [--seed N] [--seats K,K,...] [--books B,B,...] [--max-ticks N] \
                     | artificers-cli observe [run flags] [--tick N] [--seat S] [--detail brief|standard|full] \
                     | artificers-cli match … | artificers-cli join … | artificers-cli host … (feature online)";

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
            Ok((seed, ticks, every, None)) => {
                for (tick, hash) in harness::hash_trail(seed, ticks, every) {
                    println!("{tick} {hash:016x}");
                }
                ExitCode::SUCCESS
            }
            Ok((seed, ticks, every, Some((w, h)))) => {
                match harness::hash_trail_sized(w, h, seed, ticks, every) {
                    Ok(trail) => {
                        for (tick, hash) in trail {
                            println!("{tick} {hash:016x}");
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("artificers-cli hash-trail: {e}");
                        ExitCode::FAILURE
                    }
                }
            }
            Err(e) => {
                eprintln!("artificers-cli hash-trail: {e}\n{USAGE}");
                ExitCode::from(2)
            }
        },
        Some("run") => sp_run(&args[1..]),
        Some("live") => sp_live(&args[1..]),
        Some("match") => ExitCode::from(harness::matchcmd::main(&args[1..])),
        #[cfg(feature = "online")]
        Some("join") => ExitCode::from(harness::join::main_join(&args[1..])),
        #[cfg(feature = "online")]
        Some("host") => ExitCode::from(harness::join::main_host(&args[1..])),
        #[cfg(feature = "online")]
        Some("live-probe") => ExitCode::from(harness::live_probe::main(&args[1..])),
        #[cfg(not(feature = "online"))]
        Some("join" | "host" | "live-probe") => {
            eprintln!(
                "artificers-cli join/host need the `online` feature: cargo build -p harness --features online"
            );
            ExitCode::from(2)
        }
        Some("observe") => sp_observe(&args[1..]),
        Some("replay") => replay(&args[1..]),
        Some("ui") => match args.get(1).map(String::as_str) {
            Some("walk") => ui_walk(&args[2..]),
            Some("crawl") => ui_crawl(&args[2..]),
            _ => {
                eprintln!("{USAGE}");
                ExitCode::from(2)
            }
        },
        Some("bench") => match parse_bench_args(&args[1..]) {
            Ok((scene, seed, warmup, ticks, size, json)) => {
                let res = match size {
                    None => harness::bench(seed, scene, warmup, ticks)
                        .ok_or_else(|| "arena failed to build".to_string()),
                    Some((w, h)) => harness::bench_sized(w, h, seed, scene, warmup, ticks),
                };
                match res {
                    Ok(r) => {
                        let target = if cfg!(target_arch = "wasm32") {
                            "wasm32"
                        } else {
                            "native"
                        };
                        let dims = size.unwrap_or((harness::arena::W, harness::arena::H));
                        if json {
                            let min_us = r.samples_us.iter().copied().min().unwrap_or(0);
                            let profile = match r.profile_totals_ns {
                                Some(totals) => {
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
                                    let n = r.profile_ticks.max(1) as f64;
                                    let mut totals_ns = serde_json::Map::new();
                                    let mut mean_us = serde_json::Map::new();
                                    for (name, ns) in names.iter().zip(totals.iter()) {
                                        totals_ns.insert((*name).into(), serde_json::json!(ns));
                                        let us = *ns as f64 / n / 1000.0;
                                        mean_us.insert(
                                            (*name).into(),
                                            serde_json::json!((us * 100.0).round() / 100.0),
                                        );
                                    }
                                    serde_json::json!({
                                        "ticks": r.profile_ticks,
                                        "totals_ns": totals_ns,
                                        "mean_us": mean_us,
                                    })
                                }
                                None => serde_json::Value::Null,
                            };
                            let out = serde_json::json!({
                                "schema": "artificers.bench.v1",
                                "scene": scene.name(),
                                "width": dims.0,
                                "height": dims.1,
                                "seed": seed,
                                "target": target,
                                "sim_version": sim::SIM_VERSION,
                                "content_hash": format!("{:016x}", r.content_hash),
                                "warmup": warmup,
                                "ticks": r.ticks,
                                "tick_us": {
                                    "min": min_us,
                                    "mean": r.mean_us,
                                    "p50": r.p50_us,
                                    "p95": r.p95_us,
                                    "p99": r.p99_us,
                                    "max": r.max_us,
                                    "samples": r.samples_us,
                                },
                                "awake_chunks": {
                                    "mean": r.mean_awake_chunks,
                                    "max": r.max_awake_chunks,
                                    "total": r.chunks,
                                },
                                "bodies": { "mean": r.mean_bodies, "max": r.max_bodies },
                                "effects_queued": { "mean": r.mean_effects, "max": r.max_effects },
                                "final_hash": format!("{:016x}", r.final_hash),
                                "profile": profile,
                            });
                            println!("{out}");
                        } else {
                            println!(
                                "bench {scene:?} {}x{} seed {seed} target {target}: {} ticks after {warmup} warmup\n  \
                                 tick us: mean {} p50 {} p95 {} p99 {} max {}\n  \
                                 awake chunks: mean {} max {} of {}\n  \
                                 bodies: mean {} max {}  effects: mean {} max {}\n  \
                                 real-time factor at mean: {:.1}x",
                                dims.0,
                                dims.1,
                                r.ticks,
                                r.mean_us,
                                r.p50_us,
                                r.p95_us,
                                r.p99_us,
                                r.max_us,
                                r.mean_awake_chunks,
                                r.max_awake_chunks,
                                r.chunks,
                                r.mean_bodies,
                                r.max_bodies,
                                r.mean_effects,
                                r.max_effects,
                                16_667.0 / r.mean_us.max(1) as f64,
                            );
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("artificers-cli bench: {e}");
                        ExitCode::FAILURE
                    }
                }
            }
            Err(e) => {
                eprintln!("artificers-cli bench: {e}\n{USAGE}");
                ExitCode::from(2)
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// `artificers-cli ui walk`: runs suite files, prints one line per suite and the UI-2 coverage report.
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
                eprintln!("artificers-cli ui walk: {}: {e}", dir.display());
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

/// `artificers-cli ui crawl`: one seeded random crawl; exits non-zero on any invariant violation.
fn ui_crawl(args: &[String]) -> ExitCode {
    let (mut seed, mut steps) = (1u64, 2000u32);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let Some(value) = it.next() else {
            eprintln!("artificers-cli ui crawl: {flag} needs a value\n{USAGE}");
            return ExitCode::from(2);
        };
        let ok = match flag.as_str() {
            "--seed" => value.parse().map(|v| seed = v).is_ok(),
            "--steps" => value.parse().map(|v| steps = v).is_ok(),
            _ => false,
        };
        if !ok {
            eprintln!("artificers-cli ui crawl: bad flag {flag} {value}\n{USAGE}");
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

type TrailArgs = (u64, u32, u32, Option<(u16, u16)>);
type BenchArgs = (
    harness::arena::Scene,
    u64,
    u32,
    u32,
    Option<(u16, u16)>,
    bool,
);

fn parse_trail_args(args: &[String]) -> Result<TrailArgs, String> {
    let (mut seed, mut ticks, mut every, mut size) = (1u64, 600u32, 60u32, None);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let bad = |_| format!("bad value for {flag}: {value}");
        match flag.as_str() {
            "--seed" => seed = value.parse().map_err(bad)?,
            "--ticks" => ticks = value.parse().map_err(bad)?,
            "--every" => every = value.parse().map_err(bad)?,
            "--size" => {
                size = Some(
                    harness::arena::parse_size(value)
                        .ok_or_else(|| format!("invalid map size {value}"))?,
                );
            }
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    Ok((seed, ticks, every, size))
}

fn parse_bench_args(args: &[String]) -> Result<BenchArgs, String> {
    let (mut scene, mut seed, mut warmup, mut ticks, mut size, mut json) = (
        harness::arena::Scene::Churn,
        1u64,
        0u32,
        600u32,
        None,
        false,
    );
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--json" {
            json = true;
            continue;
        }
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
            "--size" => {
                size = Some(
                    harness::arena::parse_size(value)
                        .ok_or_else(|| format!("invalid map size {value}"))?,
                );
            }
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    Ok((scene, seed, warmup, ticks, size, json))
}

/// Flags shared by `artificers-cli run` and `artificers-cli observe`, plus the observe-only ones.
struct RunArgs {
    spec: harness::play::MatchSpec,
    quiet: bool,
    tick: u32,
    seat: Option<u8>,
    detail: agent::Detail,
}

fn parse_run_args(args: &[String]) -> Result<RunArgs, String> {
    use harness::play::{MatchSpec, SeatKind};
    let mut spec = MatchSpec::duel(
        "drowned_apothecary",
        1,
        SeatKind::parse("bot:easy")?,
        SeatKind::parse("bot:tactical")?,
    );
    let mut out = RunArgs {
        spec: spec.clone(),
        quiet: false,
        tick: 0,
        seat: None,
        detail: agent::Detail::Standard,
    };
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        if flag == "--quiet" {
            out.quiet = true;
            continue;
        }
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let bad = |_| format!("bad value for {flag}: {value}");
        match flag.as_str() {
            "--map" => spec.map = value.clone(),
            "--seed" => spec.seed = value.parse().map_err(bad)?,
            "--p1" => spec.seats[0] = SeatKind::parse(value)?,
            "--p2" => spec.seats[1] = SeatKind::parse(value)?,
            "--books" => {
                spec.books = value
                    .split(',')
                    .map(|b| (b != "default").then(|| b.to_string()))
                    .collect();
            }
            "--max-ticks" => spec.max_ticks = value.parse().map_err(bad)?,
            "--tick" => out.tick = value.parse().map_err(bad)?,
            "--seat" => out.seat = Some(value.parse().map_err(bad)?),
            "--detail" => {
                out.detail = agent::Detail::parse(value)
                    .ok_or_else(|| format!("unknown detail {value} (brief, standard, full)"))?
            }
            _ => return Err(format!("unknown flag {flag}")),
        }
    }
    out.spec = spec;
    Ok(out)
}

/// `artificers-cli run`: one headless match; prints a summary and the hash trail.
fn sp_run(args: &[String]) -> ExitCode {
    let a = match parse_run_args(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("artificers-cli run: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let r = match harness::play::run(&a.spec, |_, _, _| true) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("artificers-cli run: {e}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "match {} seed {} {:?}: {} after {} turns, {} rounds, {} ticks ({} s of play)",
        a.spec.map,
        a.spec.seed,
        a.spec.seats,
        match r.outcome {
            Some(sim::Outcome::Win(t)) => format!("team {} wins", agent::team_label(t)),
            Some(sim::Outcome::Draw) => "draw".into(),
            None => "NO RESULT (tick cap: softlock)".into(),
        },
        r.turns,
        r.rounds,
        r.ticks,
        r.ticks / sim::TICKS_PER_SECOND
    );
    for w in &r.artificers {
        println!(
            "  {} team {} hp {}/{} {} at [{}, {}]",
            agent::artificer_label(w.id),
            agent::team_label(w.team),
            w.hp,
            w.max_hp,
            if w.alive && w.hp > 0 {
                "standing"
            } else {
                "down"
            },
            w.pos.x,
            w.pos.y
        );
    }
    for (i, s) in r.seats.iter().enumerate() {
        println!(
            "  seat {i}: {} casts, {} passes, {} failed steps, {} rejected inputs",
            s.casts, s.passes, s.failed_steps, s.rejected_inputs
        );
    }
    println!(
        "  replay of the log reproduces the trail: {}",
        if r.replay_matches { "yes" } else { "NO" }
    );
    if !a.quiet {
        println!("events:");
        for line in r.events.since(0) {
            println!("  {line}");
        }
    }
    println!("hash trail (turn tick hash next_seat):");
    for h in &r.trail {
        println!(
            "  {} {} {:016x} {}",
            h.turn,
            h.tick,
            h.hash,
            h.next_seat.map_or("-".into(), |s| s.0.to_string())
        );
    }
    if r.outcome.is_some() && r.replay_matches {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `artificers-cli observe`: plays the match with its bot seats up to the first `Action` phase at or after
/// `--tick` and prints the observation for the active seat (or `--seat`).
fn sp_observe(args: &[String]) -> ExitCode {
    let a = match parse_run_args(args) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("artificers-cli observe: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let (_, init, _) = match harness::play::start(&a.spec) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("artificers-cli observe: {e}");
            return ExitCode::FAILURE;
        }
    };
    let info = agent::MatchInfo::from_init(&init);
    let mut found = None;
    let res = harness::play::run(&a.spec, |sim, _, log| {
        let t = sim.turn();
        if sim.tick_count() >= a.tick
            && t.phase == sim::TurnPhase::Action
            && t.ticks_in_phase <= 1
            && let Some(active) = t.active_seat
        {
            let seat = a.seat.map_or(active, sim::SeatId);
            let events = log.since(0);
            found = Some(agent::obs::observe(sim, &info, seat, a.detail, &events));
            return false;
        }
        true
    });
    if let Err(e) = res {
        eprintln!("artificers-cli observe: {e}");
        return ExitCode::FAILURE;
    }
    match found {
        Some(o) => {
            let text = serde_json::to_string_pretty(&o).unwrap_or_default();
            println!("{text}");
            eprintln!(
                "observation: {} chars compact, ~{} tokens (chars/4; target {})",
                o.to_json().len(),
                o.approx_tokens(),
                a.detail.token_target()
            );
            ExitCode::SUCCESS
        }
        None => {
            eprintln!(
                "artificers-cli observe: the match ended before tick {}",
                a.tick
            );
            ExitCode::FAILURE
        }
    }
}

fn read_replay(path: &str) -> Result<serde_json::Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))
}

/// `artificers-cli replay …` (tech §5.5 INV-1/INV-2 golden corpus).
fn replay(args: &[String]) -> ExitCode {
    match (args.first().map(String::as_str), &args[1.min(args.len())..]) {
        (Some("trail"), [path]) => match read_replay(path).and_then(|f| harness::replay::trail(&f))
        {
            Ok(trail) => {
                for (tick, hash) in trail {
                    println!("{tick} {hash:016x}");
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("artificers-cli replay trail: {e}");
                ExitCode::FAILURE
            }
        },
        (Some("verify"), paths) if !paths.is_empty() => {
            let mut bad = 0;
            for p in paths {
                let r = read_replay(p).and_then(|f| {
                    let want = harness::replay::expected(&f)?;
                    let got = harness::replay::trail(&f)?;
                    match want.iter().zip(&got).position(|(a, b)| a != b) {
                        _ if want == got => Ok(want.len()),
                        Some(i) => Err(format!("diverges at tick {}", want[i].0)),
                        None => Err(format!("{} samples, expected {}", got.len(), want.len())),
                    }
                });
                match r {
                    Ok(n) => println!("pass {p} ({n} samples)"),
                    Err(e) => {
                        println!("FAIL {p}: {e}");
                        bad += 1;
                    }
                }
            }
            if bad == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        (Some("record-corpus"), [dir]) => {
            for recipe in harness::replay::corpus() {
                let path = format!("{dir}/{}.json", recipe.name);
                let r = harness::replay::record(&recipe).and_then(|f| {
                    let text = serde_json::to_string(&f).map_err(|e| e.to_string())?;
                    std::fs::write(&path, text + "\n").map_err(|e| e.to_string())
                });
                match r {
                    Ok(()) => println!("recorded {path}"),
                    Err(e) => {
                        eprintln!("artificers-cli replay record-corpus: {path}: {e}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// `artificers-cli live`: one headless Live Trial; prints per-seat lines and the hash trail.
fn sp_live(args: &[String]) -> ExitCode {
    use harness::play::{MatchSpec, SeatKind};
    let parsed = (|| -> Result<MatchSpec, String> {
        let bot = SeatKind::parse("bot:tactical")?;
        let mut spec = MatchSpec::duel("drowned_apothecary", 1, bot, bot);
        // Live Trial runs about 2.5–4.5 minutes; stop a stuck match at 10.
        spec.max_ticks = 10 * 60 * 60;
        let mut it = args.iter();
        while let Some(flag) = it.next() {
            let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
            let bad = |_| format!("bad value for {flag}: {value}");
            match flag.as_str() {
                "--map" => spec.map = value.clone(),
                "--seed" => spec.seed = value.parse().map_err(bad)?,
                "--seats" => {
                    spec.seats = value
                        .split(',')
                        .map(SeatKind::parse)
                        .collect::<Result<_, _>>()?;
                }
                "--books" => {
                    spec.books = value
                        .split(',')
                        .map(|b| (b != "default").then(|| b.to_string()))
                        .collect();
                }
                "--max-ticks" => spec.max_ticks = value.parse().map_err(bad)?,
                _ => return Err(format!("unknown flag {flag}")),
            }
        }
        if !(2..=6).contains(&spec.seats.len()) {
            return Err("a Live Trial needs 2 to 6 seats".into());
        }
        spec.books.resize(spec.seats.len(), None);
        Ok(spec)
    })();
    let spec = match parsed {
        Ok(s) => s,
        Err(e) => {
            eprintln!("artificers-cli live: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let r = match harness::live::run_live(&spec, |_, _| true) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("artificers-cli live: {e}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "live {} seed {} seats {}: {:?} after {} ticks ({} s); {} knockouts, {} respawns ({} picked), {} explosions, {} s of sudden death",
        spec.map,
        spec.seed,
        spec.seats.len(),
        r.outcome,
        r.ticks,
        r.ticks / sim::TICKS_PER_SECOND,
        r.knockouts,
        r.respawns,
        r.picked_respawns,
        r.explosions,
        r.sudden_death_ticks / sim::TICKS_PER_SECOND,
    );
    for (i, s) in r.seats.iter().enumerate() {
        println!(
            "seat {i}: casts {} rejected {} damage {} knocked-out {} lives-left {}",
            s.casts, s.rejected, s.damage_dealt, s.knockouts_taken, s.lives_left
        );
    }
    for (tick, hash) in &r.trail {
        println!("{tick} {hash:016x}");
    }
    if r.outcome.is_some() {
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "artificers-cli live: no outcome by tick {} (softlock?)",
            r.ticks
        );
        ExitCode::FAILURE
    }
}
