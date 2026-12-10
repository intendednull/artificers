//! `sp`: the headless harness CLI (tech §5.4).
//!
//! U0 commands:
//!
//! ```text
//! sp version                                       SIM_VERSION, PROTO_VERSION, build target
//! sp hash-trail [--seed N] [--ticks N] [--every N] one "tick hash" line per sample
//! ```

use std::process::ExitCode;

const USAGE: &str = "usage: sp version | sp hash-trail [--seed N] [--ticks N] [--every N]";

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
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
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
