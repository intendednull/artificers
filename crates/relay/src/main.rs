//! `relay`: the Fly.io relay binary (tech §4.5). See the library docs for behaviour.
//!
//! ```text
//! relay                      serve (configured by the environment below)
//! relay dev-proxy LISTEN ID=ADDR [ID=ADDR …]
//!                            local stand-in for Fly Proxy's fly-replay handling (never deployed)
//! ```
//!
//! Environment (all optional):
//!
//! | Variable | Default | Meaning |
//! | :--- | :--- | :--- |
//! | `RELAY_ADDR` | `0.0.0.0:8080` | public listener |
//! | `RELAY_INTERNAL_ADDR` | `fly-local-6pn:8081` on Fly, else `127.0.0.1:8081` | `/internal/owns` and `/internal/adopt` listener |
//! | `RELAY_STATIC_DIR` | `dist` | trunk output served at `/` |
//! | `FLY_MACHINE_ID` / `RELAY_MACHINE_ID` | `local` | this Machine's id for `fly-replay` |
//! | `RELAY_SIBLINGS` | — | comma-separated sibling internal `host:port`s (local runs) |
//! | `FLY_APP_NAME` | — | without `RELAY_SIBLINGS`: siblings are `<app>.internal:8081` |
//! | `RELAY_MAX_ROOMS` | `300` | soft cap; above it creation replays `elsewhere=true` |
//! | `RELAY_IDLE_EXIT_SECS` | never | exit 0 after this long without a room, party or socket |
//!
//! `SIGTERM` (or Ctrl-C) starts draining; the process exits when no room is mid-match (Fly's
//! `kill_timeout = 300` bounds the wait). No Fly commands until the deploy gate in
//! `docs/deploy-conventions.md` opens.

use relay::devproxy::DevProxy;
use relay::{Config, Relay};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("dev-proxy") {
        return dev_proxy(&args[1..]).await;
    }
    if !args.is_empty() {
        eprintln!("usage: relay | relay dev-proxy LISTEN ID=ADDR [ID=ADDR ...]");
        std::process::exit(2);
    }
    let cfg = Config::from_env();
    let relay = match Relay::start(cfg.clone()).await {
        Ok(r) => r,
        Err(e) => {
            eprintln!("relay: cannot start: {e}");
            std::process::exit(1);
        }
    };
    println!(
        "relay: proto {} machine {} on {} (internal {}), static {}, siblings {:?}",
        proto::PROTO_VERSION,
        relay.machine_id,
        relay.addr,
        relay.internal_addr,
        cfg.static_dir.display(),
        cfg.siblings,
    );
    let after = std::env::var("RELAY_IDLE_EXIT_SECS").ok();
    let after = relay::idle::parse_after(after.as_deref()).unwrap_or_else(|e| {
        eprintln!("relay: {e}");
        None
    });
    match after {
        Some(d) => println!("relay: idle exit after {} s", d.as_secs()),
        None => println!("relay: idle exit never"),
    }
    tokio::select! {
        () = shutdown_signal() => {}
        idle = relay.sleep_when_idle(after) => {
            println!("relay: idle for {} s, exiting", idle.as_secs());
            return;
        }
    }
    let (rooms, playing) = relay.rooms();
    let parties = relay.parties();
    println!("relay: draining ({rooms} rooms, {playing} mid-match, {parties} parties)");
    relay.drain();
    relay.drained().await;
    println!("relay: drained, exiting");
}

async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    match signal(SignalKind::terminate()) {
        Ok(mut term) => {
            tokio::select! {
                _ = term.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
        }
        Err(_) => {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}

async fn dev_proxy(args: &[String]) {
    let Some((listen, backends)) = args.split_first() else {
        eprintln!("usage: relay dev-proxy LISTEN ID=ADDR [ID=ADDR ...]");
        std::process::exit(2);
    };
    let mut list = Vec::new();
    for b in backends {
        let parsed = b
            .split_once('=')
            .and_then(|(id, a)| Some((id.to_string(), a.parse().ok()?)));
        match parsed {
            Some(p) => list.push(p),
            None => {
                eprintln!("dev-proxy: bad backend {b:?} (want ID=IP:PORT)");
                std::process::exit(2);
            }
        }
    }
    let listener = match tokio::net::TcpListener::bind(listen.as_str()).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("dev-proxy: cannot bind {listen}: {e}");
            std::process::exit(1);
        }
    };
    println!("dev-proxy: {listen} -> {list:?}");
    DevProxy::new(list).run(listener).await;
}
