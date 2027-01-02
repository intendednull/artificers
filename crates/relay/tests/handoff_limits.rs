//! Integration tests for byte-bounded concurrent room handoffs, body timeouts, and memory use.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use net::{Transport, TransportEvent, WsNative};
use proto::{
    BlobHash, ClientMsg, ConnId, Frames, LobbyOp, MatchConfig, MatchMode, PROTO_VERSION, Role,
    RoomCode, RoomConfig, RoomCore, RoomKind, SeatId, SeatToken, ServerMsg, TickInput,
    decode_server, encode,
};
use relay::siblings::Siblings;
use relay::{Config, Relay};

const SIM_ID: u64 = 1;
const HANDOFF_BUDGET_BYTES: usize = 16 << 20;
const CHILD_ROLE_ENV: &str = "ARTIFICERS_HANDOFF_MEM_ROLE";
const CHILD_PEER_ENV: &str = "ARTIFICERS_HANDOFF_MEM_PEER";

fn runtime(workers: usize) -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-handoff-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn export_room_with_blobs(code: &str, seed: u8, blobs_mib: usize) -> Vec<u8> {
    let mut r = RoomCore::new(RoomConfig::new(RoomCode(code.into()), RoomKind::Relay));
    r.handle(
        0,
        ConnId(1),
        ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: SIM_ID,
            room: RoomCode(code.into()),
            role: Role::Player,
            name: "Ada".into(),
            token: None,
            resume_seq: None,
        },
        [seed.wrapping_add(1); 16],
    );
    for idx in 0..blobs_mib {
        let mut bytes = vec![seed.wrapping_mul(31).wrapping_add(idx as u8); 1 << 20];
        bytes[0] = seed;
        bytes[1] = idx as u8;
        let out = r.handle(
            0,
            ConnId(1),
            ClientMsg::Blob {
                hash: BlobHash::of(&bytes),
                offset: 0,
                bytes,
            },
            [2; 16],
        );
        assert!(
            !out.iter()
                .any(|o| matches!(o, proto::Out::Send(_, ServerMsg::Error { .. })))
        );
    }
    r.export(0)
}

fn post_adopt_raw(internal_addr: SocketAddr, code: &str, body: &[u8]) -> u16 {
    let mut s = TcpStream::connect(internal_addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(12))).unwrap();
    let head = format!(
        "POST /internal/adopt?room={code} HTTP/1.1\r\nHost: {internal_addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).unwrap();
    let _ = s.write_all(body);
    let mut resp = Vec::new();
    let _ = s.read_to_end(&mut resp);
    String::from_utf8_lossy(&resp)
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0)
}

#[cfg(target_os = "linux")]
fn proc_mem_kib() -> (usize, usize) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let parse = |prefix: &str| -> usize {
        status
            .lines()
            .find(|l| l.starts_with(prefix))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap()
    };
    (parse("VmRSS:"), parse("VmHWM:"))
}

fn spawn_delayed_adopt_sibling(
    delay: Duration,
    status_line: &'static str,
) -> (
    SocketAddr,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let sibling_addr = listener.local_addr().unwrap();

    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let completed = Arc::new(AtomicUsize::new(0));

    let in_flight_srv = Arc::clone(&in_flight);
    let peak_srv = Arc::clone(&peak);
    let completed_srv = Arc::clone(&completed);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let in_flight = Arc::clone(&in_flight_srv);
            let peak = Arc::clone(&peak_srv);
            let completed = Arc::clone(&completed_srv);
            std::thread::spawn(move || {
                let mut stream = stream;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let cur = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(cur, Ordering::SeqCst);

                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let head_end = loop {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                    match stream.read(&mut tmp) {
                        Ok(0) | Err(_) => {
                            in_flight.fetch_sub(1, Ordering::SeqCst);
                            return;
                        }
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                };
                let head = String::from_utf8_lossy(&buf[..head_end]);
                let content_len: usize = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                let mut body_read = buf.len() - head_end;
                while body_read < content_len {
                    match stream.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => body_read += n,
                    }
                }
                std::thread::sleep(delay);
                let _ = stream.write_all(status_line.as_bytes());
                in_flight.fetch_sub(1, Ordering::SeqCst);
                completed.fetch_add(1, Ordering::SeqCst);
            });
        }
    });

    (sibling_addr, in_flight, peak, completed)
}

#[test]
fn sender_large_handoffs_respect_byte_budget_and_keep_deferred_room_responsive() {
    let rt = runtime(2);
    let (sibling_addr, _in_flight, peak, completed) = spawn_delayed_adopt_sibling(
        Duration::from_millis(600),
        "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nm-rx",
    );

    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("sender-cap"),
            machine_id: "m-tx".into(),
            siblings: Siblings::Static(vec![sibling_addr.to_string()]),
            max_rooms: 100,
        }))
        .unwrap();

    // Load 4 rooms x 8 MiB (32 MiB shared pool) + 1 small room (32 KiB floor, 64 KiB handoff
    // weight). With a 16 MiB outgoing budget, at most 2 can export simultaneously while the others
    // defer and keep serving their connected players.
    let total_rooms = 5usize;
    let mut players = Vec::new();
    for i in 0..total_rooms {
        let code = format!("T{i:05}");
        let blobs_mib = if i < 4 { 8 } else { 0 };
        let body = export_room_with_blobs(&code, i as u8, blobs_mib);
        assert_eq!(post_adopt_raw(relay.internal_addr, &code, &body), 200);
        let mut ws = WsNative::connect(&format!("ws://{}/ws?room={code}", relay.addr));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches!(ws.poll(), Some(TransportEvent::Open)) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        ws.send(&encode(&ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: SIM_ID,
            room: RoomCode(code),
            role: Role::Player,
            name: "Ada".into(),
            token: Some(SeatToken([(i as u8).wrapping_add(1); 16])),
            resume_seq: None,
        }))
        .unwrap();
        let mut welcomed = false;
        while !welcomed {
            assert!(Instant::now() < deadline);
            if let Some(TransportEvent::Message(b)) = ws.poll()
                && matches!(decode_server(&b), Ok(ServerMsg::Welcome { .. }))
            {
                welcomed = true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        players.push((ws, 0usize));
    }
    assert_eq!(relay.rooms().0, total_rooms);

    relay.drain();

    // Ping all 5 players while the first 2 hand off (600 ms); the deferred rooms must answer
    // Pong promptly instead of waiting behind the first wave.
    let ping = encode(&ClientMsg::Ping);
    let mut last_ping = Instant::now() - Duration::from_secs(1);
    let deadline = Instant::now() + Duration::from_secs(10);
    while completed.load(Ordering::SeqCst) < total_rooms || relay.rooms().0 > 0 {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for handoffs (completed={}, remaining={})",
            completed.load(Ordering::SeqCst),
            relay.rooms().0
        );
        let send_ping = last_ping.elapsed() >= Duration::from_millis(50);
        if send_ping {
            last_ping = Instant::now();
        }
        for (ws, pongs) in &mut players {
            if send_ping {
                let _ = ws.send(&ping);
            }
            while let Some(ev) = ws.poll() {
                if let TransportEvent::Message(b) = ev
                    && matches!(decode_server(&b), Ok(ServerMsg::Pong))
                {
                    *pongs += 1;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let observed_peak = peak.load(Ordering::SeqCst);
    assert!(
        observed_peak <= 2,
        "sending handoffs exceeded 16 MiB byte budget: peak={observed_peak}"
    );
    assert_eq!(
        observed_peak, 2,
        "expected 2 parallel handoffs within 16 MiB"
    );
    assert!(
        players.iter().any(|(_, pongs)| *pongs >= 2),
        "deferred room should continue answering pings while waiting for handoff budget: {pongs:?}",
        pongs = players.iter().map(|(_, p)| *p).collect::<Vec<_>>()
    );
}

#[test]
fn deferred_room_answers_without_pause_before_its_handoff_starts() {
    let rt = runtime(2);
    let sibling_delay = Duration::from_secs(3);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let sibling_addr = listener.local_addr().unwrap();

    let started_at: Arc<Mutex<BTreeMap<String, Instant>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let completed = Arc::new(AtomicUsize::new(0));
    let started_srv = Arc::clone(&started_at);
    let completed_srv = Arc::clone(&completed);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let started_srv = Arc::clone(&started_srv);
            let completed_srv = Arc::clone(&completed_srv);
            std::thread::spawn(move || {
                let mut stream = stream;
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                let head_end = loop {
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                    match stream.read(&mut tmp) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => buf.extend_from_slice(&tmp[..n]),
                    }
                };
                let arrived = Instant::now();
                let head = String::from_utf8_lossy(&buf[..head_end]);
                if let Some(code) = head
                    .lines()
                    .next()
                    .and_then(|l| l.split("room=").nth(1))
                    .and_then(|s| s.split_whitespace().next())
                {
                    started_srv
                        .lock()
                        .unwrap()
                        .insert(code.to_string(), arrived);
                }
                let content_len: usize = head
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                let mut body_read = buf.len() - head_end;
                while body_read < content_len {
                    match stream.read(&mut tmp) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => body_read += n,
                    }
                }
                std::thread::sleep(sibling_delay);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nm-rx",
                );
                completed_srv.fetch_add(1, Ordering::SeqCst);
            });
        }
    });

    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("deferred-gap"),
            machine_id: "m-tx-gap".into(),
            siblings: Siblings::Static(vec![sibling_addr.to_string()]),
            max_rooms: 100,
        }))
        .unwrap();

    // 4 x 8 MiB (32 MiB) + 1 small room (64 KiB handoff weight) exceeds the 16 MiB budget, so
    // 2 rooms start handoff in wave 1 (3 s) while the others are deferred to waves 2 and 3.
    let total_rooms = 5usize;
    let mut players: Vec<(String, WsNative, Vec<Instant>)> = Vec::new();
    for i in 0..total_rooms {
        let code = format!("D{i:05}");
        let blobs_mib = if i < 4 { 8 } else { 0 };
        let body = export_room_with_blobs(&code, 20 + i as u8, blobs_mib);
        assert_eq!(post_adopt_raw(relay.internal_addr, &code, &body), 200);
        let mut ws = WsNative::connect(&format!("ws://{}/ws?room={code}", relay.addr));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches!(ws.poll(), Some(TransportEvent::Open)) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        ws.send(&encode(&ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: SIM_ID,
            room: RoomCode(code.clone()),
            role: Role::Player,
            name: "Ada".into(),
            token: Some(SeatToken([20 + (i as u8) + 1; 16])),
            resume_seq: None,
        }))
        .unwrap();
        let mut welcomed = false;
        while !welcomed {
            assert!(Instant::now() < deadline);
            if let Some(TransportEvent::Message(b)) = ws.poll()
                && matches!(decode_server(&b), Ok(ServerMsg::Welcome { .. }))
            {
                welcomed = true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        players.push((code, ws, Vec::new()));
    }

    let drain_at = Instant::now();
    relay.drain();

    let ping = encode(&ClientMsg::Ping);
    let mut last_ping = Instant::now() - Duration::from_secs(1);
    let deadline = Instant::now() + Duration::from_secs(15);
    while completed.load(Ordering::SeqCst) < total_rooms || relay.rooms().0 > 0 {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for deferred handoff (completed={}, remaining={})",
            completed.load(Ordering::SeqCst),
            relay.rooms().0
        );
        let send_ping = last_ping.elapsed() >= Duration::from_millis(100);
        if send_ping {
            last_ping = Instant::now();
        }
        for (_, ws, pongs) in &mut players {
            if send_ping {
                let _ = ws.send(&ping);
            }
            while let Some(ev) = ws.poll() {
                if let TransportEvent::Message(b) = ev
                    && matches!(decode_server(&b), Ok(ServerMsg::Pong))
                {
                    pongs.push(Instant::now());
                }
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let started = started_at.lock().unwrap();
    let mut deferred_checked = 0usize;
    for (code, _, pongs) in &players {
        let handoff_start = *started
            .get(code)
            .unwrap_or_else(|| panic!("missing handoff timestamp for {code}"));
        if handoff_start.saturating_duration_since(drain_at) < Duration::from_millis(2_500) {
            continue;
        }
        deferred_checked += 1;
        let before: Vec<Instant> = pongs
            .iter()
            .copied()
            .filter(|&t| t >= drain_at && t <= handoff_start)
            .collect();
        let mut prev = drain_at;
        let mut max_gap = Duration::ZERO;
        for t in &before {
            max_gap = max_gap.max(t.saturating_duration_since(prev));
            prev = *t;
        }
        max_gap = max_gap.max(handoff_start.saturating_duration_since(prev));
        eprintln!(
            "DEFERRED_GAP room={code} wait_ms={} pongs_before={} max_gap_ms={}",
            handoff_start
                .saturating_duration_since(drain_at)
                .as_millis(),
            before.len(),
            max_gap.as_millis()
        );
        assert!(
            max_gap < Duration::from_secs(1),
            "deferred room {code} paused for {} ms before its handoff started",
            max_gap.as_millis()
        );
    }
    assert!(
        deferred_checked >= 1,
        "expected at least one room to be deferred to wave 2"
    );
}

fn export_live_room_with_history_and_blobs(code: &str, seed: u8, blobs_mib: usize) -> Vec<u8> {
    let mut cfg = RoomConfig::new(RoomCode(code.into()), RoomKind::Relay);
    cfg.away_grace_ms = u64::MAX / 4;
    let mut r = RoomCore::new(cfg);
    for i in 1..=6u16 {
        r.handle(
            0,
            ConnId(i),
            ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: SIM_ID,
                room: RoomCode(code.into()),
                role: Role::Player,
                name: "Ada".into(),
                token: None,
                resume_seq: None,
            },
            [seed.wrapping_add(i as u8); 16],
        );
    }
    let mut level = BlobHash(9);
    for idx in 0..blobs_mib {
        let mut bytes = vec![seed.wrapping_mul(31).wrapping_add(idx as u8); 1 << 20];
        bytes[0] = seed;
        bytes[1] = idx as u8;
        let hash = BlobHash::of(&bytes);
        if idx == 0 {
            level = hash;
        }
        let out = r.handle(
            0,
            ConnId(1),
            ClientMsg::Blob {
                hash,
                offset: 0,
                bytes,
            },
            [2; 16],
        );
        assert!(
            !out.iter()
                .any(|o| matches!(o, proto::Out::Send(_, ServerMsg::Error { .. })))
        );
    }
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::Live;
    for op in [LobbyOp::SetConfig(config), LobbyOp::SetLevel(level)] {
        r.handle(0, ConnId(1), ClientMsg::Lobby(op), [0; 16]);
    }
    for i in 1..=6u16 {
        for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
            r.handle(5_000, ConnId(i), ClientMsg::Lobby(op), [0; 16]);
        }
    }
    r.handle(5_000, ConnId(1), ClientMsg::Lobby(LobbyOp::Start), [0; 16]);
    assert!(r.is_live());
    for t in (0..180_001u64).step_by(33).chain([180_001]) {
        let now = 5_000 + t;
        for i in 1..=6u16 {
            if t % 990 == 0 {
                r.handle(now, ConnId(i), ClientMsg::Ping, [0; 16]);
            }
            let f = |a: u64| TickInput {
                aim: ((t + a) % 900) as _,
                ..Default::default()
            };
            r.handle(
                now,
                ConnId(i),
                ClientMsg::LiveInput {
                    seat: SeatId(i as u8 - 1),
                    frames: Frames::encode(&[f(0), f(1)]),
                },
                [0; 16],
            );
        }
        r.tick(now);
    }
    assert!(
        r.history_bytes() >= 400 << 10,
        "expected substantial live history, got {} bytes",
        r.history_bytes()
    );
    r.export(185_000)
}

#[test]
fn sender_handoff_budget_includes_live_history_bytes() {
    let rt = runtime(2);
    let (sibling_addr, _in_flight, peak, completed) = spawn_delayed_adopt_sibling(
        Duration::from_millis(600),
        "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nm-rx",
    );

    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("history-weight"),
            machine_id: "m-tx-hist".into(),
            siblings: Siblings::Static(vec![sibling_addr.to_string()]),
            max_rooms: 100,
        }))
        .unwrap();

    // 2 live rooms x (7 MiB files + 768 KiB history = 7.75 MiB each) + 1 lobby room x 1 MiB files:
    // files alone = 15 MiB (fits in 16 MiB), files + history = 16.5 MiB (exceeds 16 MiB budget).
    for i in 0..2usize {
        let code = format!("K{i:05}");
        let body = export_live_room_with_history_and_blobs(&code, i as u8 + 1, 7);
        assert_eq!(post_adopt_raw(relay.internal_addr, &code, &body), 200);
    }
    let extra = export_room_with_blobs("K00004", 9, 1);
    assert_eq!(post_adopt_raw(relay.internal_addr, "K00004", &extra), 200);
    assert_eq!(relay.rooms().0, 3);

    relay.drain();

    let deadline = Instant::now() + Duration::from_secs(10);
    while completed.load(Ordering::SeqCst) < 3 || relay.rooms().0 > 0 {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for history-weighted handoffs (completed={}, remaining={})",
            completed.load(Ordering::SeqCst),
            relay.rooms().0
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    let observed_peak = peak.load(Ordering::SeqCst);
    assert!(
        observed_peak <= 2,
        "live history bytes should count toward the 16 MiB outgoing handoff budget: peak={observed_peak}"
    );
}

#[test]
fn three_hundred_small_rooms_hand_off_together_with_slow_sibling() {
    let rt = runtime(4);
    let answer_delay = Duration::from_millis(1200);
    let (sibling_addr, _in_flight, peak, completed) = spawn_delayed_adopt_sibling(
        answer_delay,
        "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nm-rx",
    );

    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("small-300"),
            machine_id: "m-300".into(),
            siblings: Siblings::Static(vec![sibling_addr.to_string()]),
            max_rooms: 300,
        }))
        .unwrap();

    // 300 small rooms (0 blobs -> 64 KiB minimum handoff weight each = 18.75 MiB: two waves of 16 MiB).
    let total_rooms = 300usize;
    for i in 0..total_rooms {
        let code = format!("Z{i:05}");
        let body = export_room_with_blobs(&code, (i % 250) as u8, 0);
        assert_eq!(post_adopt_raw(relay.internal_addr, &code, &body), 200);
    }
    assert_eq!(relay.rooms().0, total_rooms);

    let t0 = Instant::now();
    relay.drain();

    let deadline = Instant::now() + Duration::from_secs(10);
    while completed.load(Ordering::SeqCst) < total_rooms || relay.rooms().0 > 0 {
        assert!(
            Instant::now() < deadline,
            "300 small rooms timed out (completed={}, remaining={})",
            completed.load(Ordering::SeqCst),
            relay.rooms().0
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let elapsed = t0.elapsed();
    let observed_peak = peak.load(Ordering::SeqCst);
    eprintln!(
        "SMALL_300 elapsed_ms={} peak={}",
        elapsed.as_millis(),
        observed_peak
    );
    // All 300 small rooms should finish in two sibling delays, not dozens.
    assert!(
        elapsed < answer_delay * 3,
        "300 small rooms took too long: {elapsed:?} (peak={observed_peak})"
    );
    assert!(
        observed_peak > 50,
        "small rooms should hand off concurrently: peak={observed_peak}"
    );
}

/// A match of two in turns with so many MiB in its log, and maybe files.
fn export_turn_match(code: &str, seed: u8, log: usize, blobs_mib: usize) -> Vec<u8> {
    let mut r = RoomCore::new(RoomConfig::new(RoomCode(code.into()), RoomKind::Relay));
    let level = BlobHash::of(&[seed]);
    let mut now = 0;
    let mut say = |r: &mut RoomCore, conn: u16, msg| {
        now += 20;
        r.handle(now, ConnId(conn), msg, [seed.wrapping_add(conn as u8); 16]);
    };
    for conn in [1, 2] {
        let hello = ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: SIM_ID,
            room: RoomCode(code.into()),
            role: Role::Player,
            name: "Ada".into(),
            token: None,
            resume_seq: None,
        };
        say(&mut r, conn, hello);
    }
    for i in 0..blobs_mib {
        let mut bytes = vec![seed ^ i as u8; 1 << 20];
        bytes[..2].copy_from_slice(&[seed, i as u8]);
        for (n, chunk) in bytes.chunks(proto::room::BLOB_CHUNK).enumerate() {
            let msg = ClientMsg::Blob {
                hash: BlobHash::of(&bytes),
                offset: (n * proto::room::BLOB_CHUNK) as u32,
                bytes: chunk.to_vec(),
            };
            say(&mut r, 1, msg);
        }
    }
    say(&mut r, 1, ClientMsg::Lobby(LobbyOp::SetLevel(level)));
    for conn in [1, 2] {
        say(&mut r, conn, ClientMsg::Lobby(LobbyOp::BlobOk(level)));
        say(&mut r, conn, ClientMsg::Lobby(LobbyOp::SetReady(true)));
    }
    say(&mut r, 1, ClientMsg::Lobby(LobbyOp::Start));
    let tick = |aim| TickInput {
        aim,
        ..TickInput::default()
    };
    let frames = Frames::encode(&[50_001, 50_002, 50_003, 50_004].map(tick));
    for n in 1u32.. {
        let proto::RoomPhase::Playing { turn, active } = r.phase() else {
            panic!()
        };
        if r.turn_log_bytes() >= log {
            break;
        }
        let msg = ClientMsg::Input {
            seat: active,
            turn,
            frames: frames.clone(),
        };
        say(&mut r, u16::from(active.0) + 1, msg);
        if n.is_multiple_of(300) {
            for conn in [1, 2] {
                let hash = proto::TurnHash {
                    turn,
                    tick: turn,
                    hash: 7,
                    next_seat: Some(SeatId(1 - active.0)),
                };
                say(&mut r, conn, ClientMsg::TurnHash(hash));
            }
        }
    }
    r.export(now)
}

/// A server with everything it may hold closes. All its rooms are on the next one long before a deploy
/// stops waiting for them (`kill_timeout`, 300 s).
#[test]
fn everything_a_server_may_hold_moves_in_time() {
    let rt = runtime(2);
    let start = |id: &str, siblings| {
        rt.block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir(id),
            machine_id: id.into(),
            siblings,
            max_rooms: 300,
        }))
        .unwrap()
    };
    let to = start("m-full-rx", Siblings::None);
    let from = start(
        "m-full-tx",
        Siblings::Static(vec![to.internal_addr.to_string()]),
    );
    let put = |code: String, body: &[u8]| {
        assert_eq!(
            post_adopt_raw(from.internal_addr, &code, body),
            200,
            "{code}"
        );
    };
    // Three matches with 8 MiB of files and a log of almost 4 MiB, the largest rooms there are, two more
    // with such a log, 16 with the history of real-time rooms, and many small ones.
    for i in 0..3u8 {
        let code = format!("F0000{i}");
        put(
            code.clone(),
            &export_turn_match(&code, i * 9 + 1, 60 << 16, 8),
        );
    }
    for i in 3..5u8 {
        let code = format!("F0000{i}");
        put(
            code.clone(),
            &export_turn_match(&code, i * 9 + 1, 60 << 16, 0),
        );
    }
    for i in 0..16u8 {
        let code = format!("M000{i:02}").replace('0', "A");
        put(
            code.clone(),
            &export_live_room_with_history_and_blobs(&code, i + 60, 0),
        );
    }
    for i in 0..270u32 {
        let code = format!("S00{i:03}");
        put(
            code.clone(),
            &export_room_with_blobs(&code, (i % 250) as u8, 0),
        );
    }
    let rooms = from.rooms().0;
    let (_, before) = proc_mem_kib();
    let begin = Instant::now();
    from.drain();
    while from.rooms().0 > 0 {
        assert!(
            begin.elapsed() < Duration::from_secs(60),
            "{:?}",
            from.rooms()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let (_, after) = proc_mem_kib();
    println!(
        "{rooms} rooms moved in {:?}, peak KiB {before} then {after}",
        begin.elapsed()
    );
    assert_eq!(to.rooms().0, rooms);
    assert!(begin.elapsed() < Duration::from_secs(30));
}

#[test]
fn receiver_adopts_limited_by_byte_budget() {
    let rt = runtime(4);
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("receiver-cap"),
            machine_id: "m-rx".into(),
            siblings: Siblings::None,
            max_rooms: 100,
        }))
        .unwrap();
    let internal_addr = relay.internal_addr;

    // 6 rooms x 7 MiB: 2 x 7 MiB = 14 MiB fits in 16 MiB, while 3 x 7 MiB = 21 MiB does not.
    let total_rooms = 6usize;
    let payloads: Vec<(String, Vec<u8>)> = (0..total_rooms)
        .map(|i| {
            let code = format!("R{i:05}");
            let body = export_room_with_blobs(&code, i as u8, 7);
            (code, body)
        })
        .collect();

    let active_bytes = Arc::new(AtomicUsize::new(0));
    let peak_bytes = Arc::new(AtomicUsize::new(0));
    let active_reads = Arc::new(AtomicUsize::new(0));
    let peak_reads = Arc::new(AtomicUsize::new(0));
    let busy_429 = Arc::new(AtomicUsize::new(0));
    let accepted_200 = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(std::sync::Barrier::new(total_rooms));

    let mut handles = Vec::new();
    for (code, body) in payloads {
        let active_bytes = Arc::clone(&active_bytes);
        let peak_bytes = Arc::clone(&peak_bytes);
        let active_reads = Arc::clone(&active_reads);
        let peak_reads = Arc::clone(&peak_reads);
        let busy_429 = Arc::clone(&busy_429);
        let accepted_200 = Arc::clone(&accepted_200);
        let barrier = Arc::clone(&barrier);
        handles.push(std::thread::spawn(move || {
            let mut stream = TcpStream::connect(internal_addr).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            barrier.wait();
            // Send Expect: 100-continue; hyper emits 100 Continue only when the handler accepts
            // the incoming byte budget and begins polling the body, or answers 429 immediately.
            let head = format!(
                "POST /internal/adopt?room={code} HTTP/1.1\r\nHost: {internal_addr}\r\nExpect: 100-continue\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            stream.write_all(head.as_bytes()).unwrap();

            let mut resp = Vec::new();
            let mut tmp = [0u8; 256];
            let first_end = loop {
                if let Some(pos) = resp.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos + 4;
                }
                let n = stream.read(&mut tmp).unwrap();
                assert!(n > 0, "EOF before response header for {code}");
                resp.extend_from_slice(&tmp[..n]);
            };
            let first = String::from_utf8_lossy(&resp[..first_end]).to_string();
            if first.starts_with("HTTP/1.1 429") {
                busy_429.fetch_add(1, Ordering::SeqCst);
                return;
            }
            assert!(
                first.starts_with("HTTP/1.1 100"),
                "expected 100 Continue or 429 for {code}, got: {first}"
            );
            resp.drain(..first_end);

            let cur_reads = active_reads.fetch_add(1, Ordering::SeqCst) + 1;
            peak_reads.fetch_max(cur_reads, Ordering::SeqCst);
            let cur_bytes = active_bytes.fetch_add(body.len(), Ordering::SeqCst) + body.len();
            peak_bytes.fetch_max(cur_bytes, Ordering::SeqCst);

            let split = body.len() - 1;
            stream.write_all(&body[..split]).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            active_bytes.fetch_sub(body.len(), Ordering::SeqCst);
            active_reads.fetch_sub(1, Ordering::SeqCst);
            stream.write_all(&body[split..]).unwrap();

            let _ = stream.read_to_end(&mut resp);
            let final_head = String::from_utf8_lossy(&resp);
            assert!(
                final_head.starts_with("HTTP/1.1 200") || final_head.starts_with("HTTP/1.1 503"),
                "unexpected adopt response for {code}: {final_head}"
            );
            if final_head.starts_with("HTTP/1.1 200") {
                accepted_200.fetch_add(1, Ordering::SeqCst);
            }
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let observed_peak_bytes = peak_bytes.load(Ordering::SeqCst);
    let observed_peak_reads = peak_reads.load(Ordering::SeqCst);
    let observed_busy = busy_429.load(Ordering::SeqCst);
    let observed_ok = accepted_200.load(Ordering::SeqCst);
    assert!(
        observed_peak_bytes <= HANDOFF_BUDGET_BYTES,
        "receiving handoffs exceeded byte budget: peak_bytes={observed_peak_bytes} (max {HANDOFF_BUDGET_BYTES})"
    );
    assert!(
        observed_peak_reads <= 2,
        "receiving 7 MiB handoffs exceeded 2 concurrent: peak={observed_peak_reads}"
    );
    assert!(observed_ok >= 2, "expected parallel adopts up to cap");
    assert!(
        observed_busy >= 2,
        "expected excess concurrent adopts to receive immediate 429, got {observed_busy}"
    );
}

#[test]
fn receiver_times_out_incomplete_handoff_body_and_frees_budget() {
    let rt = runtime(4);
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("incomplete-body"),
            machine_id: "m-rx-timeout".into(),
            siblings: Siblings::None,
            max_rooms: 100,
        }))
        .unwrap();
    let internal_addr = relay.internal_addr;

    // Two senders each declare an 8 MiB body (= 16 MiB total, filling the receiving budget),
    // send only 4 KiB, and then stop writing while keeping their TCP sockets open.
    let mut incomplete = Vec::new();
    for i in 0..2usize {
        let mut stream = TcpStream::connect(internal_addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let head = format!(
            "POST /internal/adopt?room=H0000{i} HTTP/1.1\r\nHost: {internal_addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            8usize << 20
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&vec![0xAB; 4096]).unwrap();
        incomplete.push(stream);
    }

    // Give the 2 incomplete requests a moment to acquire the full 16 MiB budget.
    std::thread::sleep(Duration::from_millis(150));

    // While the budget is full, a new 8 MiB adopt is answered 429 immediately before reading body.
    let valid_body = export_room_with_blobs("H00099", 99, 8);
    let busy_start = Instant::now();
    assert_eq!(
        post_adopt_raw(internal_addr, "H00099", &valid_body),
        429,
        "busy receiver should answer 429 immediately"
    );
    assert!(
        busy_start.elapsed() < Duration::from_secs(1),
        "429 reply should be immediate, took {:?}",
        busy_start.elapsed()
    );

    // Wait for the 2 incomplete bodies to time out (~5 s) and release their budget.
    for mut stream in incomplete {
        let mut resp = Vec::new();
        let _ = stream.read_to_end(&mut resp);
        let head = String::from_utf8_lossy(&resp);
        assert!(
            head.starts_with("HTTP/1.1 408"),
            "incomplete sender should receive 408 Request Timeout, got: {head}"
        );
    }

    // Once the incomplete bodies timed out, the valid 8 MiB handoff succeeds immediately.
    assert_eq!(
        post_adopt_raw(internal_addr, "H00099", &valid_body),
        200,
        "valid handoff should succeed once incomplete senders time out"
    );
    assert_eq!(relay.rooms().0, 1);
}

#[cfg(target_os = "linux")]
#[test]
fn handoff_32_mib_measures_memory_on_both_sides() {
    match std::env::var(CHILD_ROLE_ENV).as_deref() {
        Ok("receiver") => {
            run_receiver_child();
            return;
        }
        Ok("sender") => {
            run_sender_child();
            return;
        }
        _ => {}
    }

    let exe = std::env::current_exe().unwrap();
    let mut rx_child = Command::new(&exe)
        .args([
            "--exact",
            "handoff_32_mib_measures_memory_on_both_sides",
            "--nocapture",
        ])
        .env(CHILD_ROLE_ENV, "receiver")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();

    let mut rx_stdout = BufReader::new(rx_child.stdout.take().unwrap());
    let mut ready_line = String::new();
    let rx_internal_addr = loop {
        ready_line.clear();
        let n = rx_stdout.read_line(&mut ready_line).unwrap();
        assert!(
            n > 0,
            "receiver child exited before reporting internal addr"
        );
        if let Some(addr) = ready_line.trim().strip_prefix("READY ") {
            break addr.to_string();
        }
    };

    let tx_output = Command::new(&exe)
        .args([
            "--exact",
            "handoff_32_mib_measures_memory_on_both_sides",
            "--nocapture",
        ])
        .env(CHILD_ROLE_ENV, "sender")
        .env(CHILD_PEER_ENV, &rx_internal_addr)
        .output()
        .unwrap();
    let tx_stdout = String::from_utf8_lossy(&tx_output.stdout);
    let tx_stderr = String::from_utf8_lossy(&tx_output.stderr);
    assert!(
        tx_output.status.success(),
        "sender child failed:\nstdout: {tx_stdout}\nstderr: {tx_stderr}"
    );

    let mut rx_rest = String::new();
    rx_stdout.read_to_string(&mut rx_rest).unwrap();
    let rx_status = rx_child.wait().unwrap();
    assert!(rx_status.success(), "receiver child failed:\n{rx_rest}");

    let tx_mem = tx_stdout
        .lines()
        .find(|l| l.starts_with("SENDER_MEM "))
        .expect("sender memory report");
    let rx_mem = rx_rest
        .lines()
        .find(|l| l.starts_with("RECEIVER_MEM "))
        .expect("receiver memory report");
    eprintln!("{tx_mem}");
    eprintln!("{rx_mem}");
}

#[cfg(target_os = "linux")]
fn run_receiver_child() {
    let rt = runtime(2);
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("mem-rx"),
            machine_id: "m-mem-rx".into(),
            siblings: Siblings::None,
            max_rooms: 100,
        }))
        .unwrap();
    let (rss_before, _) = proc_mem_kib();
    println!("READY {}", relay.internal_addr);
    let _ = std::io::stdout().flush();

    let deadline = Instant::now() + Duration::from_secs(20);
    while relay.rooms().0 < 8 {
        assert!(
            Instant::now() < deadline,
            "receiver timed out waiting for 8 rooms (got {})",
            relay.rooms().0
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let (rss_after, hwm_peak) = proc_mem_kib();
    println!(
        "RECEIVER_MEM rooms={} rss_before_kib={} peak_hwm_kib={} rss_after_kib={}",
        relay.rooms().0,
        rss_before,
        hwm_peak,
        rss_after
    );
    let _ = std::io::stdout().flush();
    assert!(
        hwm_peak <= 150 * 1024,
        "receiver peak VmHWM too high: {hwm_peak} KiB"
    );
}

#[cfg(target_os = "linux")]
fn run_sender_child() {
    let peer = std::env::var(CHILD_PEER_ENV).unwrap();
    let rt = runtime(2);
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir("mem-tx"),
            machine_id: "m-mem-tx".into(),
            siblings: Siblings::Static(vec![peer]),
            max_rooms: 100,
        }))
        .unwrap();

    for i in 0..8usize {
        let code = format!("M{i:05}");
        let body = export_room_with_blobs(&code, i as u8, 4);
        assert_eq!(post_adopt_raw(relay.internal_addr, &code, &body), 200);
    }
    assert_eq!(relay.rooms().0, 8);
    let (rss_before, _) = proc_mem_kib();

    relay.drain();
    let deadline = Instant::now() + Duration::from_secs(20);
    while relay.rooms().0 > 0 {
        assert!(
            Instant::now() < deadline,
            "sender timed out draining rooms (remaining={})",
            relay.rooms().0
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let (rss_after, hwm_peak) = proc_mem_kib();
    println!(
        "SENDER_MEM remaining={} rss_before_kib={} peak_hwm_kib={} rss_after_kib={}",
        relay.rooms().0,
        rss_before,
        hwm_peak,
        rss_after
    );
    let _ = std::io::stdout().flush();
    assert!(
        hwm_peak <= 150 * 1024,
        "sender peak VmHWM too high: {hwm_peak} KiB"
    );
}
