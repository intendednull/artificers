//! `artificers-cli live-probe` (rule 14: no human in the measurement loop): N headless Live Trial
//! seats in one process against a real relay, each sending an id-tagged probe action every
//! 333 ms and timing its echo in the seat's own log. Run it inside an unprivileged network
//! namespace with `tc netem` on loopback (`scripts/netem-live.sh`) and the loss and delay hit real
//! kernel TCP. It reports what `client::play::tests::netem_matrix` reports for its model:
//! confirmed delay p50/p95/p99, bundle inter-arrival gaps, and gaps over 67 ms per 10 s.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use net::{Session, SessionConfig, SessionState, TransportKind, WsNative};
use proto::{LobbyOp, LogEntry, MatchMode, Role, RoomCode, SeatId};
use sim::{Act, TickInput, buttons};

use crate::join::{Factory, create_room, ws_url};

pub const USAGE: &str = "\
artificers-cli live-probe URL [--seats N] [--secs S] [--map M] [--sender client|dense]
      start a Live Trial room of N (2..=6, default 2) probe seats on the relay at URL (http://host:port),
      play S seconds (default 30) and print one NETEM-style summary line plus per-seat lines.
      --sender client (default) sends as the game does: changes and actions at once, held
      controls every 50 ms. dense sends every tick, as the game did before SIM 34.";

/// A probe every 20 frames (333 ms).
const PROBE_FRAMES: u64 = 20;
/// The game's refresh of a player's held controls (`PLAYER_REFRESH_MS` in the client's live driver).
const REFRESH_MS: u64 = 50;
/// A seat presses or releases a button every 37 frames (617 ms), out of step with its probes.
/// `DOWN` moves nobody, so the probes stay where they spawned.
const EDGE_FRAMES: u64 = 37;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sender {
    Client,
    Dense,
}

/// When the game's sender lets a sample go: an action, a changed button or a due refresh.
fn leaves(last: Option<(u64, u8)>, now: u64, input: &TickInput) -> bool {
    last.is_none_or(|(at, buttons)| {
        input.act.is_some() || buttons != input.buttons || now.saturating_sub(at) >= REFRESH_MS
    })
}

struct Seat {
    session: Session<WsNative, sim::Sim, Factory>,
    seat: Option<SeatId>,
    probes: BTreeMap<u8, u64>,
    probe_no: u32,
    /// When the last controls left, and their buttons.
    sent: Option<(u64, u8)>,
    messages: u64,
    scanned: u32,
    echo_ms: Vec<u64>,
    arrivals: Vec<u64>,
}

fn pct(xs: &[u64], p: f64) -> u64 {
    let mut v = xs.to_vec();
    v.sort_unstable();
    if v.is_empty() {
        return 0;
    }
    v[((v.len() - 1) as f64 * p).round() as usize]
}

pub fn main(args: &[String]) -> u8 {
    match run(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("artificers-cli live-probe: {e}\n{USAGE}");
            1
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let url = args.first().ok_or("missing URL")?.clone();
    let mut seats_n = 2usize;
    let mut secs = 30u64;
    let mut map = "crystal_conduit".to_string();
    let mut sender = Sender::Client;
    let mut it = args[1..].iter();
    while let Some(k) = it.next() {
        let v = it.next().ok_or(format!("{k} needs a value"))?;
        match k.as_str() {
            "--seats" => seats_n = v.parse().map_err(|_| "bad --seats")?,
            "--secs" => secs = v.parse().map_err(|_| "bad --secs")?,
            "--map" => map = v.clone(),
            "--sender" => {
                sender = match v.as_str() {
                    "client" => Sender::Client,
                    "dense" => Sender::Dense,
                    _ => return Err("--sender must be client or dense".into()),
                }
            }
            _ => return Err(format!("unknown flag {k}")),
        }
    }
    if !(2..=usize::from(proto::MAX_SEATS)).contains(&seats_n) {
        return Err("--seats must be 2..=6".into());
    }
    let (tables, _) = crate::play::content()?;
    let levels = content::builtin::levels().map_err(|e| format!("levels: {e:?}"))?;
    let level = levels
        .iter()
        .find(|(id, _)| *id == map)
        .ok_or(format!("unknown map {map}"))?
        .1
        .to_blob()
        .map_err(|e| format!("level blob: {e:?}"))?;
    let room = create_room(&url)?;
    let ws = ws_url(&url, &room);
    let mut seats: Vec<Seat> = (0..seats_n)
        .map(|i| {
            let cfg = SessionConfig::new(
                RoomCode(room.clone()),
                &format!("Probe{i}"),
                Role::Player,
                sim::sim_id(tables.content_hash),
                TransportKind::Relay,
            );
            let u = ws.clone();
            let factory = Factory {
                tables: tables.clone(),
                init: Rc::new(RefCell::new(None)),
            };
            Seat {
                session: Session::new(cfg, Box::new(move || WsNative::connect(&u)), factory),
                seat: None,
                probes: BTreeMap::new(),
                probe_no: 0,
                sent: None,
                messages: 0,
                scanned: 0,
                echo_ms: Vec::new(),
                arrivals: Vec::new(),
            }
        })
        .collect();
    let t0 = Instant::now();
    let now = || t0.elapsed().as_millis() as u64; // fits u64
    let mut setup = false;
    let mut last_ready = 0u64;
    let mut last_start = 0u64;
    let mut started_at: Option<u64> = None;
    let mut frame = 0u64;
    let mut next_frame = 0f64;
    loop {
        let t = now();
        if t > 60_000 && started_at.is_none() {
            let states: Vec<String> = seats
                .iter()
                .map(|p| {
                    format!(
                        "{:?} conn {:?} lobby {:?}",
                        p.session.state(),
                        p.session.conn(),
                        p.session.lobby().map(|l| (
                            l.config.mode,
                            l.level.is_some(),
                            l.seats
                                .iter()
                                .map(|s| (s.ready, s.owner, s.level_ack))
                                .collect::<Vec<_>>()
                        ))
                    )
                })
                .collect();
            return Err(format!("the match did not start within 60 s: {states:#?}"));
        }
        if let Some(s) = started_at
            && t >= s + secs * 1_000
        {
            break;
        }
        let tick_frame = (t as f64) >= next_frame;
        if tick_frame {
            next_frame = t as f64 + 1000.0 / 60.0;
            frame += 1;
        }
        for (i, p) in seats.iter_mut().enumerate() {
            p.session.pump(t);
            let _ = p.session.drain_events();
            if let SessionState::Failed(f) = p.session.state() {
                return Err(format!("seat {i}: session failed: {f:?}"));
            }
            if p.session.lockstep().is_none() {
                // Lobby: the admin sets the room up; everyone readies.
                let Some(l) = p.session.lobby().cloned() else {
                    continue;
                };
                // Whichever probe holds seat 1 administers the room.
                let admin = l.seats.first().is_some_and(|s| s.owner == p.session.conn());
                if admin && !setup {
                    setup = true;
                    let mut config = l.config.clone();
                    config.mode = MatchMode::Live;
                    let _ = p.session.lobby_op(LobbyOp::SetConfig(config));
                    let _ = p.session.set_level(level.clone());
                }
                let unready = p
                    .session
                    .owned_seats()
                    .iter()
                    .any(|s| l.seats.get(usize::from(s.0)).is_some_and(|x| !x.ready));
                if unready && t.saturating_sub(last_ready) >= 500 {
                    last_ready = t;
                    let _ = p.session.lobby_op(LobbyOp::SetReady(true));
                }
                if admin
                    && l.seats.len() >= seats_n
                    && l.level.is_some()
                    && l.seats
                        .iter()
                        .all(|s| s.ready && s.owner.is_some() && s.level_ack == proto::LevelAck::Ok)
                    && t.saturating_sub(last_start) >= 1_000
                {
                    last_start = t;
                    let _ = p.session.lobby_op(LobbyOp::Start);
                }
                p.session.flush();
                continue;
            }
            started_at.get_or_insert(t);
            if p.seat.is_none() {
                p.seat = p.session.owned_seats().first().copied();
            }
            let Some(seat) = p.seat else { continue };
            if tick_frame {
                let probe = (frame + i as u64).is_multiple_of(PROBE_FRAMES);
                let act = probe.then(|| {
                    p.probe_no += 1;
                    let id = (p.probe_no % 100 + 1) as u8; // 1..=100
                    p.probes.insert(id, t);
                    Act::Cast {
                        slot: 99,
                        power: id,
                    }
                });
                if let Some(ls) = p.session.lockstep_mut() {
                    let pressed = (frame + i as u64 * 11) / EDGE_FRAMES % 2 == 1;
                    let input = TickInput {
                        buttons: if pressed { buttons::DOWN } else { 0 },
                        act,
                        ..TickInput::default()
                    };
                    if sender == Sender::Dense || leaves(p.sent, t, &input) {
                        p.sent = Some((t, input.buttons));
                        p.messages += 1;
                        ls.push_live_input(seat, input);
                        ls.flush_live_inputs();
                    }
                    let budget = ls.live_buffered_ticks().min(8);
                    let mut ev = Vec::new();
                    let _ = ls.advance(budget, &mut ev);
                }
            }
            let Some(ls) = p.session.lockstep() else {
                continue;
            };
            let log = ls.log();
            let base = ls.next_seq() - u32::try_from(log.len()).unwrap_or(0);
            for e in log
                .iter()
                .skip(p.scanned.max(base).saturating_sub(base) as usize)
            {
                if let LogEntry::Bundle { inputs, .. } = e {
                    p.arrivals.push(t);
                    if let Some(f) = inputs.get(usize::from(seat.0)) {
                        for x in f.decode() {
                            if let Some(Act::Cast { slot: 99, power }) = x.act
                                && let Some(at) = p.probes.remove(&power)
                            {
                                p.echo_ms.push(t - at);
                            }
                        }
                    }
                }
            }
            p.scanned = ls.next_seq();
            p.session.flush();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let echo: Vec<u64> = seats
        .iter()
        .flat_map(|s| s.echo_ms.iter().copied())
        .collect();
    let gaps: Vec<u64> = seats
        .iter()
        .flat_map(|s| s.arrivals.windows(2).map(|w| w[1] - w[0]))
        .collect();
    let per10 = |ms: u64| {
        gaps.iter().filter(|&&g| g > ms).count() as f64 / (secs as f64 / 10.0) / seats_n as f64
    };
    let (long, stall) = (per10(67), per10(100));
    println!(
        "NETEM live-probe seats {seats_n} map {map} sender {} ({:.0}/s): echo p50 {} p95 {} p99 {} ms, bundle gaps p50 {} p95 {} p99 {} ms, gaps>67ms per 10 s per seat {long:.1}, gaps>100ms {stall:.1}, probes {}",
        if sender == Sender::Client {
            "client"
        } else {
            "dense"
        },
        seats.iter().map(|s| s.messages).sum::<u64>() as f64 / (secs * seats_n as u64) as f64,
        pct(&echo, 0.5),
        pct(&echo, 0.95),
        pct(&echo, 0.99),
        pct(&gaps, 0.5),
        pct(&gaps, 0.95),
        pct(&gaps, 0.99),
        echo.len()
    );
    for (i, s) in seats.iter().enumerate() {
        println!(
            "  seat {i}: echo p50 {} p95 {} ms, probes {}",
            pct(&s.echo_ms, 0.5),
            pct(&s.echo_ms, 0.95),
            s.echo_ms.len()
        );
    }
    for p in &mut seats {
        p.session.leave();
    }
    Ok(())
}

#[cfg(test)]
mod reload;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_client_sender_sends_changes_at_once_and_holds_every_50_ms() {
        let held = TickInput {
            buttons: buttons::DOWN,
            ..TickInput::default()
        };
        assert!(leaves(None, 0, &held));
        let last = Some((100, buttons::DOWN));
        assert!(!leaves(last, 149, &held));
        assert!(leaves(last, 150, &held));
        assert!(leaves(last, 101, &TickInput::default()), "a release");
        let cast = TickInput {
            act: Some(Act::Cast { slot: 99, power: 1 }),
            ..held
        };
        assert!(leaves(last, 101, &cast), "an action");
    }
}
