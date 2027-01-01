//! Long-evening soak harness for one local Artificers relay binary (`127.0.0.1` only; NEVER hits
//! the live server). Shares the single WebSocket driver with `crates/relay/tests/relay_evening.rs`.
//!
//! Build and run with the `online` feature (which enables `net::WsNative`):
//! ```sh
//! cargo build --release -p relay
//! cargo run --release -p harness --features online --example relay_evening -- \
//!   --seed 101 --waves 4 --cycles 60
//! ```

#[cfg(feature = "online")]
#[path = "../../relay/tests/common/evening.rs"]
#[allow(dead_code)]
mod evening;

#[cfg(feature = "online")]
fn find_relay_bin(explicit: Option<&str>) -> Result<std::path::PathBuf, String> {
    use std::path::{Path, PathBuf};
    if let Some(p) = explicit {
        return Ok(PathBuf::from(p));
    }
    if let Ok(p) = std::env::var("SP_RELAY_BIN")
        && !p.is_empty()
    {
        return Ok(PathBuf::from(p));
    }
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let candidates = [
        exe.with_file_name("relay"),
        exe.parent()
            .and_then(Path::parent)
            .map(|p| p.join("relay"))
            .unwrap_or_default(),
        PathBuf::from("target/release/relay"),
        PathBuf::from("target/debug/relay"),
    ];
    for c in candidates {
        if c.is_file() {
            return Ok(c);
        }
    }
    Err(
        "relay binary not found; build `cargo build --release -p relay` or pass --relay PATH"
            .into(),
    )
}

#[cfg(feature = "online")]
fn parse_args() -> Result<(u64, usize, usize, Option<String>), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut seed, mut waves, mut cycles, mut relay) = (1u64, 4usize, 20usize, None);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--seed" => {
                i += 1;
                seed = args
                    .get(i)
                    .ok_or("missing --seed")?
                    .parse()
                    .map_err(|_| "bad --seed")?;
            }
            "--waves" => {
                i += 1;
                waves = args
                    .get(i)
                    .ok_or("missing --waves")?
                    .parse()
                    .map_err(|_| "bad --waves")?;
            }
            "--cycles" => {
                i += 1;
                cycles = args
                    .get(i)
                    .ok_or("missing --cycles")?
                    .parse()
                    .map_err(|_| "bad --cycles")?;
            }
            "--relay" => {
                i += 1;
                relay = Some(args.get(i).ok_or("missing --relay")?.clone());
            }
            other => {
                if let Ok(n) = other.parse::<u64>() {
                    seed = n;
                } else {
                    return Err(format!("unknown argument: {other}"));
                }
            }
        }
        i += 1;
    }
    Ok((seed, waves, cycles, relay))
}

#[cfg(feature = "online")]
fn main() {
    let res = parse_args().and_then(|(seed, waves, cycles, relay)| {
        let bin = find_relay_bin(relay.as_deref())?;
        evening::run_child_evening(&bin, seed, waves, cycles)
    });
    if let Err(e) = res {
        eprintln!("relay_evening: {e}");
        std::process::exit(1);
    }
}

#[cfg(not(feature = "online"))]
fn main() {
    eprintln!("relay_evening requires `--features online` (for net::WsNative)");
    std::process::exit(2);
}

#[cfg(all(test, feature = "online"))]
mod tests {
    use super::evening::slope_per_100;

    #[test]
    fn shared_evening_driver_slope_is_exact() {
        assert!((slope_per_100(&[(100.0, 20_000.0), (200.0, 20_500.0)]) - 500.0).abs() < 1e-9);
    }
}
