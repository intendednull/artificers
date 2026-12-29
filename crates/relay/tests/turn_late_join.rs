//! Real-socket regression tests for joining or reloading late into a long turn-based match
//! whose canonical log exceeds the relay's 256-frame per-socket outbound queue.

#[path = "common/registration.rs"]
mod registration;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use net::testkit::FakeFactory;
use net::{
    Session, SessionConfig, SessionEvent, SessionState, Transport, TransportEvent, TransportKind,
    WsNative,
};
use proto::testkit::{FakeRules, FakeSim};
use proto::{
    ClientMsg, LevelAck, LobbyOp, LogEntry, PROTO_VERSION, Role, RoomCode, SeatToken, Seq,
    ServerMsg, TickInput, decode_server, encode,
};
use relay::siblings::Siblings;
use relay::{Config, Relay};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const SIM_ID: u64 = 7;

fn runtime(workers: usize) -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-turn-late-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start_relay(rt: &tokio::runtime::Runtime, tag: &str) -> Relay {
    rt.block_on(Relay::start(Config {
        addr: "127.0.0.1:0".into(),
        internal_addr: "127.0.0.1:0".into(),
        static_dir: static_dir(tag),
        machine_id: format!("m-{tag}"),
        siblings: Siblings::None,
        max_rooms: 100,
    }))
    .unwrap()
}

fn create_room(addr: SocketAddr) -> String {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "POST /api/rooms HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("HTTP response head");
    let body = String::from_utf8(buf[end + 4..].to_vec()).unwrap();
    let code = body
        .trim_start_matches("{\"room\":\"")
        .trim_end_matches("\"}")
        .to_string();
    assert_eq!(code.len(), 6, "{body}");
    code
}

/// Rules with 200 action ticks per turn (50 four-tick `LogEntry::Input` batches per turn), so
/// 16 turns produce 801 log entries (> 3x the relay's 256-frame socket queue).
fn long_match_rules() -> FakeRules {
    FakeRules {
        intro: 1,
        action: 200,
        retreat: 1,
        chaos: 1,
        resolve: 1,
        turn_limit: 40,
    }
}

type Sess = Session<WsNative, FakeSim, FakeFactory>;

struct Client {
    s: Sess,
    role: Role,
    events: Vec<SessionEvent>,
}

struct Table {
    watch_key: Option<proto::WatchKey>,
    clients: Vec<Client>,
    t0: Instant,
}

impl Table {
    fn new() -> Self {
        Self {
            clients: Vec::new(),
            watch_key: None,
            t0: Instant::now(),
        }
    }

    fn join(
        &mut self,
        addr: SocketAddr,
        room: &str,
        name: &str,
        role: Role,
        token: Option<SeatToken>,
    ) -> usize {
        let url = format!("ws://{addr}/ws?room={room}");
        let connect = Box::new(move || WsNative::connect(&url));
        let mut cfg = SessionConfig::new(
            RoomCode(room.into()),
            name,
            role,
            SIM_ID,
            TransportKind::Relay,
        );
        cfg.token = token;
        let factory = FakeFactory {
            rules: long_match_rules(),
        };
        self.clients.push(Client {
            s: Session::new(cfg, connect, factory),
            role,
            events: Vec::new(),
        });
        self.clients.len() - 1
    }

    fn step(&mut self, play: bool, sleep: Duration) {
        self.step_with_input(play, TickInput::default(), sleep);
    }

    fn step_with_input(&mut self, play: bool, input: TickInput, sleep: Duration) {
        let now = self.t0.elapsed().as_millis() as u64;
        for c in &mut self.clients {
            c.s.pump(now);
            if let Some(ls) = c.s.lockstep_mut() {
                let mut ev = Vec::new();
                ls.advance(256, &mut ev);
                if play && ls.local_turn().is_some() {
                    for _ in 0..4 {
                        if !ls.push_local(input, &mut ev) {
                            break;
                        }
                    }
                    ls.advance(256, &mut ev);
                }
            }
            c.s.flush();
            c.events.extend(c.s.drain_events());
        }
        if !sleep.is_zero() {
            std::thread::sleep(sleep);
        }
    }

    fn until(
        &mut self,
        secs: u64,
        what: &str,
        play: bool,
        sleep: Duration,
        done: impl Fn(&Table) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while !done(self) {
            if Instant::now() >= deadline {
                let states: Vec<_> = self
                    .clients
                    .iter()
                    .map(|c| {
                        (
                            c.s.state().clone(),
                            c.s.lockstep().map(|l| (l.turn(), l.next_seq())),
                            c.events.clone(),
                        )
                    })
                    .collect();
                panic!("timed out waiting for {what}: {states:?}");
            }
            self.step(play, sleep);
        }
    }

    fn until_idle(&mut self, secs: u64, what: &str, done: impl Fn(&Table) -> bool) {
        self.until(secs, what, false, Duration::from_millis(5), done);
    }

    fn until_play(&mut self, secs: u64, what: &str, done: impl Fn(&Table) -> bool) {
        let sleep = if self.clients.len() <= 2 {
            Duration::from_millis(10)
        } else {
            Duration::from_millis(7)
        };
        self.until(secs, what, true, sleep, done);
    }

    fn admin(&self) -> usize {
        (0..self.clients.len())
            .find(|&i| {
                let s = &self.clients[i].s;
                s.lobby()
                    .is_some_and(|l| s.owned_seats().contains(&l.admin))
            })
            .expect("an admin")
    }

    fn start_players_match(&mut self, relay: &Relay, code: &str, names: &[&str]) {
        let addr = relay.addr;
        for name in names {
            self.join(addr, code, name, Role::Player, None);
        }
        let n = names.len();
        self.until_idle(10, "everyone in lobby", |t| {
            t.clients.iter().all(|c| {
                c.s.state() == &SessionState::Lobby
                    && c.s.lobby().is_some_and(|l| l.seats.len() == n)
            })
        });
        let admin = self.admin();
        self.clients[admin].s.want_watch_ticket().unwrap();
        self.until_idle(10, "creator key", |t| {
            t.clients[admin]
                .events
                .iter()
                .any(|e| matches!(e, SessionEvent::WatchTicket(_)))
        });
        self.clients[admin].s.set_level(vec![7; 100_000]).unwrap();
        self.until_idle(10, "level acks", |t| {
            t.clients[admin]
                .s
                .lobby()
                .is_some_and(|l| l.seats.iter().all(|s| s.level_ack == LevelAck::Ok))
        });
        for c in &mut self.clients {
            if c.role == Role::Player {
                c.s.lobby_op(LobbyOp::SetReady(true)).unwrap();
            }
        }
        self.until_idle(10, "everyone ready", |t| {
            t.clients[admin]
                .s
                .lobby()
                .is_some_and(|l| l.seats.iter().all(|s| s.ready))
        });
        self.clients[admin].s.lobby_op(LobbyOp::Start).unwrap();
        self.until_idle(10, "match started", |t| {
            t.clients
                .iter()
                .all(|c| c.s.state() == &SessionState::Playing)
        });
        self.watch_key = self.clients[admin].events.iter().find_map(|e| match e {
            SessionEvent::WatchTicket(ticket) => {
                Some(registration::install(relay.internal_addr, code, ticket))
            }
            _ => None,
        });
    }

    fn start_three_player_match(&mut self, relay: &Relay, code: &str) {
        self.start_players_match(relay, code, &["Ada", "Bo", "Cy"]);
    }

    fn play_until_log_len(&mut self, target_seq: Seq) {
        self.until_play(30, "long turn-based history", |t| {
            for (i, c) in t.clients.iter().enumerate() {
                assert_eq!(
                    c.s.state(),
                    &SessionState::Playing,
                    "client {i} left Playing while building history (events: {:?})",
                    c.events
                );
            }
            t.clients
                .iter()
                .all(|c| c.s.lockstep().is_some_and(|l| l.next_seq() >= target_seq))
        });
    }
}

/// Starts a local TCP proxy in front of `target` that reads `chunk_bytes` at a time from the
/// server and waits `chunk_delay` before pulling the next chunk, simulating a slow reader.
fn start_slow_read_proxy(
    rt: &tokio::runtime::Runtime,
    target: SocketAddr,
    chunk_bytes: usize,
    chunk_delay: Duration,
) -> SocketAddr {
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    rt.spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            tokio::spawn(async move {
                let Ok(server) = tokio::net::TcpStream::connect(target).await else {
                    return;
                };
                let _ = client.set_nodelay(true);
                let _ = server.set_nodelay(true);
                let (mut cr, mut cw) = client.into_split();
                let (mut sr, mut sw) = server.into_split();
                let c2s = tokio::spawn(async move {
                    let _ = tokio::io::copy(&mut cr, &mut sw).await;
                    let _ = sw.shutdown().await;
                });
                let mut buf = vec![0u8; chunk_bytes];
                loop {
                    match sr.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if cw.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                            tokio::time::sleep(chunk_delay).await;
                        }
                    }
                }
                let _ = cw.shutdown().await;
                c2s.abort();
            });
        }
    });
    addr
}

/// (a) A player reloads into a long turn-based match (> 3x the relay's 256-frame socket queue).
/// The reload must catch up cleanly with zero mid-history drops/reconnects and converge with the
/// rest of the room.
#[test]
fn turn_based_long_match_player_reload_on_their_turn_catches_up_without_drop() {
    let rt = runtime(1);
    let relay = start_relay(&rt, "reload");
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = Table::new();
    t.start_three_player_match(&relay, &code);
    t.play_until_log_len(800);

    t.until_idle(5, "active seat with all echoes", |t| {
        t.clients
            .iter()
            .all(|c| c.s.lockstep().unwrap().caught_up())
            && t.clients
                .iter()
                .any(|c| c.s.lockstep().unwrap().local_turn().is_some())
    });
    let owner = t
        .clients
        .iter()
        .position(|c| c.s.lockstep().unwrap().local_turn().is_some())
        .unwrap();
    let token = t.clients[owner].s.token().cloned().unwrap();
    let target_seq = t.clients[0].s.lockstep().unwrap().next_seq();
    assert!(
        target_seq >= 800,
        "expected >= 800 log entries, got {target_seq}"
    );

    t.clients.remove(owner);
    let proxy = start_slow_read_proxy(&rt, addr, 1024, Duration::from_millis(5));
    let reloaded = t.join(proxy, &code, "Returning", Role::Player, Some(token));
    let saw_gap = std::cell::Cell::new(false);

    t.until_idle(20, "reloaded player catches up", |t| {
        let c = &t.clients[reloaded];
        assert!(
            !matches!(c.s.state(), SessionState::Failed(_)),
            "reloaded player failed: {:?} (events: {:?})",
            c.s.state(),
            c.events
        );
        c.s.state() == &SessionState::Playing
            && c.s.lockstep().is_some_and(|l| {
                if l.next_seq() < target_seq {
                    saw_gap.set(true);
                    assert_eq!(l.local_turn(), None);
                    assert!(!l.caught_up());
                    false
                } else {
                    l.caught_up() && l.local_turn().is_some()
                }
            })
    });
    assert!(saw_gap.get());

    let reconnects = t.clients[reloaded]
        .events
        .iter()
        .filter(|e| matches!(e, SessionEvent::Reconnecting))
        .count();
    assert_eq!(
        reconnects, 0,
        "reloaded player dropped mid-history (events: {:?})",
        t.clients[reloaded].events
    );

    // Continue playing two more turns so the reloaded player participates and hashes converge.
    let turn_after = t.clients[0].s.lockstep().unwrap().turn() + 2;
    t.until_play(20, "two turns after reload", |t| {
        t.clients
            .iter()
            .all(|c| c.s.lockstep().is_some_and(|l| l.turn() >= turn_after))
    });
    let expected_hashes = t.clients[0].s.lockstep().unwrap().hash_trail().to_vec();
    let reloaded_hashes = t.clients[reloaded].s.lockstep().unwrap().hash_trail();
    assert!(
        reloaded_hashes.len() >= expected_hashes.len().min(turn_after as usize),
        "reloaded hash trail too short: {} vs {}",
        reloaded_hashes.len(),
        expected_hashes.len()
    );
    let common = expected_hashes.len().min(reloaded_hashes.len());
    assert_eq!(
        &reloaded_hashes[..common],
        &expected_hashes[..common],
        "reloaded player diverged from room history"
    );
}

/// (b) A slow client that reads with delay joins a long turn-based match (> 3x the relay's
/// 256-frame socket queue). It must receive every log entry in order without being closed.
#[test]
fn turn_based_long_match_slow_client_catches_up_without_drop() {
    let rt = runtime(1);
    let relay = start_relay(&rt, "slow");
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = Table::new();
    t.start_three_player_match(&relay, &code);
    t.play_until_log_len(800);

    let target_seq = t.clients[0].s.lockstep().unwrap().next_seq();
    assert!(
        target_seq >= 800,
        "expected >= 800 log entries, got {target_seq}"
    );

    let proxy_addr = start_slow_read_proxy(&rt, addr, 2048, Duration::from_millis(10));
    let mut ws = open_watcher(&t, proxy_addr, &code, "SlowEye");

    // Pause before starting to drain, simulating a slow client reading with delay.
    std::thread::sleep(Duration::from_millis(200));

    let mut welcomed = false;
    let mut seqs: Vec<Seq> = Vec::new();
    let mut last_ping = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(20);
    while seqs.len() < target_seq as usize {
        assert!(
            Instant::now() < deadline,
            "slow client timed out with {}/{target_seq} log entries (welcomed={welcomed})",
            seqs.len()
        );
        t.step(false, Duration::ZERO);
        if last_ping.elapsed() >= Duration::from_secs(1) {
            let _ = ws.send(&encode(&ClientMsg::Ping));
            last_ping = Instant::now();
        }
        // Read slowly: at most a few frames per pause.
        let mut drained = 0;
        while drained < 8 {
            match ws.poll() {
                Some(TransportEvent::Message(bytes)) => {
                    drained += 1;
                    match decode_server(&bytes).expect("valid ServerMsg") {
                        ServerMsg::Welcome { log_from, .. } => {
                            assert_eq!(log_from, 0);
                            welcomed = true;
                        }
                        ServerMsg::Log { seq, .. } => {
                            seqs.push(seq);
                        }
                        ServerMsg::Error { code } => {
                            panic!("unexpected server error: {code:?}");
                        }
                        _ => {}
                    }
                }
                Some(TransportEvent::Closed(reason)) => {
                    panic!(
                        "slow client closed prematurely ({reason:?}) after receiving {}/{target_seq} log entries",
                        seqs.len()
                    );
                }
                Some(TransportEvent::Open) => {}
                None => break,
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    assert!(welcomed, "never received Welcome");
    let expected: Vec<Seq> = (0..target_seq).collect();
    assert_eq!(
        seqs, expected,
        "slow client log sequence must be complete and gapless"
    );
}

fn open_watcher(t: &Table, addr: SocketAddr, code: &str, name: &str) -> WsNative {
    let mut ws = WsNative::connect(&format!("ws://{addr}/ws?room={code}"));
    let open_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < open_deadline, "{name} failed to open");
        match ws.poll() {
            Some(TransportEvent::Open) => break,
            Some(TransportEvent::Closed(r)) => panic!("{name} closed before open: {r:?}"),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    let room = RoomCode(code.into());
    ws.send(&encode(&ClientMsg::Watch {
        proto: PROTO_VERSION,
        sim_id: SIM_ID,
        room: room.clone(),
        resume_seq: None,
    }))
    .unwrap();
    let nonce = loop {
        assert!(Instant::now() < open_deadline, "missing challenge");
        match ws.poll() {
            Some(TransportEvent::Message(bytes)) => {
                if let ServerMsg::WatchChallenge { nonce } = decode_server(&bytes).unwrap() {
                    break nonce;
                }
            }
            Some(TransportEvent::Closed(_)) => panic!("closed before proof"),
            _ => std::thread::sleep(Duration::from_millis(2)),
        }
    };
    let member = proto::MemberId(4);
    let mac = t
        .watch_key
        .as_ref()
        .unwrap()
        .sign(&room, nonce, member, name)
        .unwrap();
    ws.send(&encode(&ClientMsg::WatchProof {
        member,
        name: name.into(),
        mac,
    }))
    .unwrap();
    ws
}

/// A move made while history is actively streaming to a slow joiner must arrive once, in place,
/// and never overtake older entries.
#[test]
fn turn_based_move_during_history_replay_arrives_once_and_in_place() {
    let rt = runtime(1);
    let relay = start_relay(&rt, "interleave");
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = Table::new();
    t.start_three_player_match(&relay, &code);
    t.play_until_log_len(800);
    // Let any in-flight input echo settle so every client agrees on the exact pre-join seq.
    for _ in 0..15 {
        t.step(false, Duration::from_millis(5));
    }

    let before_seq = t.clients[0].s.lockstep().unwrap().next_seq();
    assert!(before_seq >= 800);
    assert!(
        t.clients
            .iter()
            .all(|c| c.s.lockstep().unwrap().next_seq() == before_seq)
    );

    let proxy_addr = start_slow_read_proxy(&rt, addr, 2048, Duration::from_millis(12));
    let mut ws = open_watcher(&t, proxy_addr, &code, "MidJoin");

    // Wait until the joiner has received Welcome and is partway through history, then play new
    // moves with a distinctive aim marker while the rest of history is still streaming.
    let marker_aim: u16 = 12_345;
    let marker_input = TickInput {
        buttons: 0,
        aim: marker_aim,
        act: None,
    };
    let mut welcomed = false;
    let mut entries: Vec<(Seq, LogEntry)> = Vec::new();
    let mut started_live_moves = false;
    let mut live_moves_done = false;
    let mut settled_final_seq: Option<Seq> = None;
    let mut settle_steps = 0u32;
    let target_after = before_seq + 25;
    let mut last_ping = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(25);

    loop {
        if let Some(final_seq) = settled_final_seq
            && entries.len() >= final_seq as usize
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out: received {}/{} entries (welcomed={welcomed}, live_done={live_moves_done})",
            entries.len(),
            t.clients[0].s.lockstep().unwrap().next_seq()
        );

        let should_play = started_live_moves && !live_moves_done;
        t.step_with_input(should_play, marker_input, Duration::ZERO);
        if should_play && t.clients[0].s.lockstep().unwrap().next_seq() >= target_after {
            live_moves_done = true;
        } else if live_moves_done && settled_final_seq.is_none() {
            settle_steps += 1;
            if settle_steps >= 15 {
                let s = t.clients[0].s.lockstep().unwrap().next_seq();
                if t.clients
                    .iter()
                    .all(|c| c.s.lockstep().unwrap().next_seq() == s)
                {
                    settled_final_seq = Some(s);
                }
            }
        }

        if last_ping.elapsed() >= Duration::from_secs(1) {
            let _ = ws.send(&encode(&ClientMsg::Ping));
            last_ping = Instant::now();
        }

        let mut drained = 0;
        while drained < 16 {
            match ws.poll() {
                Some(TransportEvent::Message(bytes)) => {
                    drained += 1;
                    match decode_server(&bytes).expect("valid ServerMsg") {
                        ServerMsg::Welcome { log_from, .. } => {
                            assert_eq!(log_from, 0);
                            welcomed = true;
                        }
                        ServerMsg::Log { seq, entry } => {
                            entries.push((seq, entry));
                            if !started_live_moves && entries.len() >= 20 {
                                assert!(
                                    entries.len() < before_seq as usize,
                                    "expected joiner to be mid-replay when live moves start"
                                );
                                started_live_moves = true;
                            }
                        }
                        ServerMsg::Error { code } => panic!("unexpected error: {code:?}"),
                        _ => {}
                    }
                }
                Some(TransportEvent::Closed(reason)) => {
                    panic!(
                        "joiner closed prematurely ({reason:?}) after {} entries",
                        entries.len()
                    );
                }
                Some(TransportEvent::Open) => {}
                None => break,
            }
        }
        std::thread::sleep(Duration::from_millis(7));
    }

    assert!(welcomed);
    let final_seq = settled_final_seq.expect("settled final seq");
    assert!(final_seq >= target_after);
    // Briefly poll to ensure no duplicate Log frames trail after catch-up.
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(5));
        while let Some(ev) = ws.poll() {
            if let TransportEvent::Message(bytes) = ev
                && let ServerMsg::Log { seq, .. } = decode_server(&bytes).expect("valid ServerMsg")
            {
                panic!(
                    "unexpected duplicate or trailing Log seq={seq} after final_seq={final_seq}"
                );
            }
        }
    }
    assert_eq!(entries.len(), final_seq as usize);
    for (i, (seq, entry)) in entries.iter().enumerate() {
        assert_eq!(
            *seq, i as Seq,
            "out-of-order, duplicate, or gap at index {i}"
        );
        if *seq >= before_seq {
            match entry {
                LogEntry::Input { frames, .. } => {
                    assert!(
                        frames.decode().all(|ti| ti.aim == marker_aim),
                        "live move at seq {seq} did not carry marker aim"
                    );
                }
                other => panic!("expected marked Input at seq {seq}, got {other:?}"),
            }
        } else if let LogEntry::Input { frames, .. } = entry {
            assert!(
                frames.decode().all(|ti| ti.aim == 0),
                "pre-replay entry at seq {seq} should not have post-join marker"
            );
        }
    }
}

/// Two late joiners at once (a reloading player and a slow-reading spectator) both catch up
/// completely and gaplessly without drops.
#[test]
fn turn_based_two_joiners_at_once_both_catch_up_gapless() {
    let rt = runtime(1);
    let relay = start_relay(&rt, "two-joiners");
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = Table::new();
    t.start_three_player_match(&relay, &code);
    t.play_until_log_len(800);

    let bo_token = t.clients[1].s.token().cloned().expect("Bo seat token");
    let target_seq = t.clients[0].s.lockstep().unwrap().next_seq();
    assert!(target_seq >= 800);

    // Drop Bo and start BOTH a reloading player and a slow spectator simultaneously.
    t.clients.remove(1);
    let reloaded = t.join(addr, &code, "Bo", Role::Player, Some(bo_token));
    let proxy_addr = start_slow_read_proxy(&rt, addr, 2048, Duration::from_millis(8));
    let mut spec = open_watcher(&t, proxy_addr, &code, "SpecTwo");

    let mut spec_seqs: Vec<Seq> = Vec::new();
    let mut last_ping = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(25);
    loop {
        let bo_done = t.clients[reloaded].s.state() == &SessionState::Playing
            && t.clients[reloaded]
                .s
                .lockstep()
                .is_some_and(|l| l.next_seq() >= target_seq);
        if bo_done && spec_seqs.len() >= target_seq as usize && (spec_seqs.len()>800 || deadline.saturating_duration_since(Instant::now()) < Duration::from_secs(23)) { eprintln!("PROBE target {target_seq} received {} host next {}", spec_seqs.len(), t.clients[0].s.lockstep().unwrap().next_seq());
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for both joiners: bo_done={bo_done}, spec={}/{target_seq}",
            spec_seqs.len()
        );
        t.step(false, Duration::ZERO);
        assert!(
            !matches!(t.clients[reloaded].s.state(), SessionState::Failed(_)),
            "reloaded player failed: {:?} (events: {:?})",
            t.clients[reloaded].s.state(),
            t.clients[reloaded].events
        );
        if last_ping.elapsed() >= Duration::from_secs(1) {
            let _ = spec.send(&encode(&ClientMsg::Ping));
            last_ping = Instant::now();
        }
        for _ in 0..16 {
            match spec.poll() {
                Some(TransportEvent::Message(bytes)) => {
                    match decode_server(&bytes).expect("valid ServerMsg") {
                        ServerMsg::Log { seq, entry } => {
                            if seq == 800 {
                                if let LogEntry::Input { turn, frames, .. } = entry {
                                    eprintln!("PROBE seq 800: Input turn {turn}, {} frames, target {target_seq}",frames.decode().count());
                                    assert!(frames.decode().all(|f| f==TickInput::default()));
                                }else{panic!("expected input at seq 800");}
                            }
                            spec_seqs.push(seq)
                        },
                        ServerMsg::Error { code } => panic!("spectator error: {code:?}"),
                        _ => {}
                    }
                }
                Some(TransportEvent::Closed(r)) => {
                    panic!(
                        "spectator closed prematurely ({r:?}) after {}/{target_seq} entries",
                        spec_seqs.len()
                    );
                }
                Some(TransportEvent::Open) => {}
                None => break,
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    let reconnects = t.clients[reloaded]
        .events
        .iter()
        .filter(|e| matches!(e, SessionEvent::Reconnecting))
        .count();
    assert_eq!(
        reconnects, 0,
        "reloaded player dropped during dual join (events: {:?})",
        t.clients[reloaded].events
    );
    let expected: Vec<Seq> = (0..target_seq).collect();
    assert_eq!(
        spec_seqs[..target_seq as usize], expected,
        "spectator sequence must be complete and gapless"
    );
}

/// A joiner who leaves halfway through receiving history must not disturb the running match or
/// subsequent joiners, and its socket must be cleaned up.
#[test]
fn turn_based_joiner_leaves_halfway_without_affecting_room() {
    let rt = runtime(1);
    let relay = start_relay(&rt, "leave-halfway");
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = Table::new();
    t.start_three_player_match(&relay, &code);
    t.play_until_log_len(800);

    let target_seq = t.clients[0].s.lockstep().unwrap().next_seq();
    let proxy_addr = start_slow_read_proxy(&rt, addr, 1024, Duration::from_millis(10));
    let mut quitter = open_watcher(&t, proxy_addr, &code, "Quitter");

    let mut seen = 0usize;
    let deadline = Instant::now() + Duration::from_secs(15);
    while seen < 100 {
        assert!(Instant::now() < deadline, "quitter only saw {seen} entries");
        t.step(false, Duration::ZERO);
        match quitter.poll() {
            Some(TransportEvent::Message(bytes)) => {
                if let ServerMsg::Log { seq, .. } = decode_server(&bytes).expect("valid ServerMsg")
                {
                    assert_eq!(seq, seen as Seq);
                    seen += 1;
                }
            }
            Some(TransportEvent::Closed(r)) => {
                panic!("quitter closed unexpectedly ({r:?}) at {seen}");
            }
            Some(TransportEvent::Open) => {}
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    assert!(seen < target_seq as usize);

    // Leave abruptly halfway through history.
    quitter.close();
    drop(quitter);

    // Relay cleans up the departed socket while the 3 players keep playing cleanly.
    t.until_idle(10, "departed joiner socket closed", |_| {
        relay.sockets() == 3
    });

    let turn_after = t.clients[0].s.lockstep().unwrap().turn() + 2;
    t.until_play(20, "players continue two turns", |t| {
        for (i, c) in t.clients.iter().enumerate() {
            assert_eq!(
                c.s.state(),
                &SessionState::Playing,
                "player {i} disturbed after joiner left: {:?}",
                c.events
            );
        }
        t.clients
            .iter()
            .all(|c| c.s.lockstep().is_some_and(|l| l.turn() >= turn_after))
    });

    // A fresh spectator joining afterward receives the full updated log gaplessly.
    let final_seq = t.clients[0].s.lockstep().unwrap().next_seq();
    let mut fresh = open_watcher(&t, addr, &code, "AfterQuitter");
    let mut fresh_seqs: Vec<Seq> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(15);
    while fresh_seqs.len() < final_seq as usize {
        assert!(
            Instant::now() < deadline,
            "follow-up joiner timed out at {}/{final_seq}",
            fresh_seqs.len()
        );
        t.step(false, Duration::ZERO);
        match fresh.poll() {
            Some(TransportEvent::Message(bytes)) => {
                if let ServerMsg::Log { seq, .. } = decode_server(&bytes).expect("valid ServerMsg")
                {
                    fresh_seqs.push(seq);
                }
            }
            Some(TransportEvent::Closed(r)) => {
                panic!(
                    "follow-up joiner closed prematurely ({r:?}) at {}/{final_seq}",
                    fresh_seqs.len()
                );
            }
            Some(TransportEvent::Open) => {}
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    let expected: Vec<Seq> = (0..final_seq).collect();
    assert_eq!(fresh_seqs, expected);
}

/// A client that connects and stops reading completely must still be dropped by the relay after
/// its grace limit while the rest of the room stays healthy.
#[test]
fn turn_based_stopped_reader_is_dropped() {
    let rt = runtime(1);
    let relay = start_relay(&rt, "stopped");
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = Table::new();
    t.start_three_player_match(&relay, &code);
    t.play_until_log_len(800);

    let mut stopped = open_watcher(&t, addr, &code, "Stopped");
    t.until_idle(5, "stopped reader registered", |_| relay.sockets() == 4);

    // Stop reading and sending completely; the relay must drop this connection after leave_grace.
    t.until_idle(18, "stopped reader dropped by relay", |_| {
        relay.sockets() == 3
    });

    // All three players stay healthy.
    for (i, c) in t.clients.iter().enumerate() {
        assert_eq!(
            c.s.state(),
            &SessionState::Playing,
            "player {i} affected by stopped reader: {:?}",
            c.events
        );
    }

    // Draining the stopped socket now observes remote close.
    let close_deadline = Instant::now() + Duration::from_secs(5);
    let mut closed = false;
    while !closed && Instant::now() < close_deadline {
        match stopped.poll() {
            Some(TransportEvent::Closed(_)) => closed = true,
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    assert!(closed, "stopped reader socket was not closed by relay");
}

fn open_raw_player(addr: SocketAddr, code: &str, name: &str, token: SeatToken) -> WsNative {
    let mut ws = WsNative::connect(&format!("ws://{addr}/ws?room={code}"));
    let open_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < open_deadline, "{name} failed to open");
        match ws.poll() {
            Some(TransportEvent::Open) => break,
            Some(TransportEvent::Closed(r)) => panic!("{name} closed before open: {r:?}"),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    ws.send(&encode(&ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: SIM_ID,
        room: RoomCode(code.into()),
        token: Some(token),
        name: name.into(),
        role: Role::Player,
        resume_seq: None,
    }))
    .unwrap();
    ws
}

/// A player who reloads during their own turn in a long turn-based match catches up without
/// dropping and completes their turn with no forfeit.
#[test]
fn turn_based_long_match_reload_during_own_turn_finishes_turn() {
    let rt = runtime(1);
    let relay = start_relay(&rt, "own-turn-reload");
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = Table::new();
    t.start_three_player_match(&relay, &code);
    t.play_until_log_len(800);

    // Advance to the start of a fresh Bo turn so Bo has the full action phase remaining.
    t.until_play(20, "leave current Bo turn", |t| {
        t.clients[1]
            .s
            .lockstep()
            .is_some_and(|l| l.local_turn().is_none())
    });
    t.until_play(20, "Bo turn begins", |t| {
        t.clients[1]
            .s
            .lockstep()
            .is_some_and(|l| l.local_turn().is_some())
    });

    let bo_turn = t.clients[1].s.lockstep().unwrap().turn();
    let bo_token = t.clients[1].s.token().cloned().expect("Bo seat token");
    let target_seq = t.clients[1].s.lockstep().unwrap().next_seq();
    assert!(target_seq >= 800);

    // Reload Bo mid-turn using only the saved seat token.
    t.clients.remove(1);
    let reloaded = t.join(addr, &code, "Bo", Role::Player, Some(bo_token));

    t.until_idle(20, "Bo catches up on own turn", |t| {
        let c = &t.clients[reloaded];
        assert!(
            !matches!(c.s.state(), SessionState::Failed(_)),
            "reloaded player failed: {:?} (events: {:?})",
            c.s.state(),
            c.events
        );
        c.s.state() == &SessionState::Playing
            && c.s
                .lockstep()
                .is_some_and(|l| l.next_seq() >= target_seq && l.turn() == bo_turn)
    });
    assert_eq!(t.clients[reloaded].s.lockstep().unwrap().turn(), bo_turn);

    // Let Bo finish its own turn and advance into the following turn.
    t.until_play(20, "Bo finishes own turn and next turn runs", |t| {
        t.clients
            .iter()
            .all(|c| c.s.lockstep().is_some_and(|l| l.turn() >= bo_turn + 2))
    });

    let reconnects = t.clients[reloaded]
        .events
        .iter()
        .filter(|e| matches!(e, SessionEvent::Reconnecting))
        .count();
    assert_eq!(reconnects, 0);

    let ada_hashes = t.clients[0].s.lockstep().unwrap().hash_trail().to_vec();
    let bo_hashes = t.clients[reloaded].s.lockstep().unwrap().hash_trail();
    let common = ada_hashes.len().min(bo_hashes.len());
    assert!(common > bo_turn as usize);
    assert_eq!(&bo_hashes[..common], &ada_hashes[..common]);
    // Completing the 200-tick action phase advances tick by >= 200; a forfeit ends early.
    let prev_tick = ada_hashes[bo_turn as usize - 1].tick;
    let turn_tick = ada_hashes[bo_turn as usize].tick;
    assert!(
        turn_tick.saturating_sub(prev_tick) >= 200,
        "expected full turn completion without forfeit (prev={prev_tick}, end={turn_tick})"
    );
}

/// In a two-player duel, an active player whose socket stops reading during replay is closed after
/// the grace window, forfeits their turn, and can return before the away limit so the match goes
/// on cleanly.
#[test]
fn turn_based_duel_unreading_player_drops_forfeits_and_resumes_in_time() {
    let rt = runtime(1);
    let relay = start_relay(&rt, "duel-resume");
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = Table::new();
    t.start_players_match(&relay, &code, &["Ada", "Bo"]);
    t.play_until_log_len(800);

    // Wait for the start of a fresh Bo turn, then replace Bo with an unreading socket.
    t.until_play(20, "leave current Bo duel turn", |t| {
        t.clients[1]
            .s
            .lockstep()
            .is_some_and(|l| l.local_turn().is_none())
    });
    t.until_play(20, "Bo duel turn begins", |t| {
        t.clients[1]
            .s
            .lockstep()
            .is_some_and(|l| l.local_turn().is_some())
    });
    let bo_turn = t.clients[1].s.lockstep().unwrap().turn();
    let bo_token = t.clients[1].s.token().cloned().expect("Bo seat token");
    t.clients.remove(1);

    let _silent = open_raw_player(addr, &code, "Bo", bo_token.clone());
    t.until_idle(5, "raw duel player connected", |_| relay.sockets() == 2);

    // Relay drops the unreading player after leave_grace_ms, and Bo's turn forfeits to Ada.
    t.until_idle(18, "unreading duel player closed", |_| relay.sockets() == 1);
    t.until_idle(15, "forfeited turn advances to Ada", |t| {
        t.clients[0]
            .s
            .lockstep()
            .is_some_and(|l| l.turn() > bo_turn)
    });

    let ada_hashes = t.clients[0].s.lockstep().unwrap().hash_trail();
    let prev_tick = ada_hashes[bo_turn as usize - 1].tick;
    let forfeited_tick = ada_hashes[bo_turn as usize].tick;
    assert!(
        forfeited_tick.saturating_sub(prev_tick) < 50,
        "expected Bo's turn to forfeit early (prev={prev_tick}, end={forfeited_tick})"
    );

    // Bo returns in time (well under 120 s away_grace_ms) and the duel continues cleanly.
    let target_seq = t.clients[0].s.lockstep().unwrap().next_seq();
    let resumed = t.join(addr, &code, "Bo", Role::Player, Some(bo_token));
    t.until_idle(20, "resumed duel player catches up", |t| {
        let c = &t.clients[resumed];
        assert!(
            !matches!(c.s.state(), SessionState::Failed(_)),
            "resumed player failed: {:?} (events: {:?})",
            c.s.state(),
            c.events
        );
        c.s.state() == &SessionState::Playing
            && c.s.lockstep().is_some_and(|l| l.next_seq() >= target_seq)
    });
    let reconnects = t.clients[resumed]
        .events
        .iter()
        .filter(|e| matches!(e, SessionEvent::Reconnecting))
        .count();
    assert_eq!(reconnects, 0);

    let target_turn = t.clients[0].s.lockstep().unwrap().turn() + 2;
    t.until_play(25, "duel continues two turns after return", |t| {
        t.clients
            .iter()
            .all(|c| c.s.lockstep().is_some_and(|l| l.turn() >= target_turn))
    });
    let ada_hashes = t.clients[0].s.lockstep().unwrap().hash_trail().to_vec();
    let bo_hashes = t.clients[resumed].s.lockstep().unwrap().hash_trail();
    let common = ada_hashes.len().min(bo_hashes.len());
    assert!(common >= target_turn as usize);
    assert_eq!(&bo_hashes[..common], &ada_hashes[..common]);
}
