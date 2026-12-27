//! Real-socket regression tests for joining or reloading late into a long turn-based match
//! whose canonical log exceeds the relay's 256-frame per-socket outbound queue.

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
    ClientMsg, LevelAck, LobbyOp, PROTO_VERSION, Role, RoomCode, SeatToken, Seq, ServerMsg,
    TickInput, decode_server, encode,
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
    clients: Vec<Client>,
    t0: Instant,
}

impl Table {
    fn new() -> Self {
        Self {
            clients: Vec::new(),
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
        let mut cfg = SessionConfig::new(RoomCode(room.into()), name, role, SIM_ID, TransportKind::Relay);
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
        let now = self.t0.elapsed().as_millis() as u64;
        for c in &mut self.clients {
            c.s.pump(now);
            if let Some(ls) = c.s.lockstep_mut() {
                let mut ev = Vec::new();
                ls.advance(256, &mut ev);
                if play && ls.local_turn().is_some() {
                    for _ in 0..4 {
                        if !ls.push_local(TickInput::default(), &mut ev) {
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

    fn until(&mut self, secs: u64, what: &str, play: bool, sleep: Duration, done: impl Fn(&Table) -> bool) {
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

    fn admin(&self) -> usize {
        (0..self.clients.len())
            .find(|&i| {
                let s = &self.clients[i].s;
                s.lobby()
                    .is_some_and(|l| s.owned_seats().contains(&l.admin))
            })
            .expect("an admin")
    }

    fn start_three_player_match(&mut self, addr: SocketAddr, code: &str) {
        self.join(addr, code, "Ada", Role::Player, None);
        self.join(addr, code, "Bo", Role::Player, None);
        self.join(addr, code, "Cy", Role::Player, None);
        self.until(10, "everyone in lobby", false, Duration::from_millis(2), |t| {
            t.clients.iter().all(|c| {
                c.s.state() == &SessionState::Lobby
                    && c.s.lobby().is_some_and(|l| l.seats.len() == 3)
            })
        });
        let admin = self.admin();
        self.clients[admin].s.set_level(vec![7; 100_000]).unwrap();
        self.until(10, "level acks", false, Duration::from_millis(2), |t| {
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
        self.until(10, "everyone ready", false, Duration::from_millis(2), |t| {
            t.clients[admin]
                .s
                .lobby()
                .is_some_and(|l| l.seats.iter().all(|s| s.ready))
        });
        self.clients[admin].s.lobby_op(LobbyOp::Start).unwrap();
        self.until(10, "match started", false, Duration::from_millis(2), |t| {
            t.clients.iter().all(|c| c.s.state() == &SessionState::Playing)
        });
    }

    fn play_until_log_len(&mut self, target_seq: Seq) {
        self.until(
            30,
            "long turn-based history",
            true,
            Duration::from_millis(7),
            |t| {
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
            },
        );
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
fn turn_based_long_match_player_reload_catches_up_without_drop() {
    let rt = runtime(1);
    let relay = start_relay(&rt, "reload");
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = Table::new();
    t.start_three_player_match(addr, &code);
    t.play_until_log_len(800);

    let bo_token = t.clients[1].s.token().cloned().expect("Bo seat token");
    let target_seq = t.clients[0].s.lockstep().unwrap().next_seq();
    assert!(target_seq >= 800, "expected >= 800 log entries, got {target_seq}");

    // Drop Bo's old session (browser reload) and open a fresh session with only the saved token.
    t.clients.remove(1);
    let reloaded = t.join(addr, &code, "Bo", Role::Player, Some(bo_token));

    t.until(20, "reloaded player catches up", false, Duration::from_millis(5), |t| {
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
                .is_some_and(|l| l.next_seq() >= target_seq)
    });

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
    t.until(20, "two turns after reload", true, Duration::from_millis(7), |t| {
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
    t.start_three_player_match(addr, &code);
    t.play_until_log_len(800);

    let target_seq = t.clients[0].s.lockstep().unwrap().next_seq();
    assert!(target_seq >= 800, "expected >= 800 log entries, got {target_seq}");

    let proxy_addr = start_slow_read_proxy(&rt, addr, 2048, Duration::from_millis(10));
    let mut ws = WsNative::connect(&format!("ws://{proxy_addr}/ws?room={code}"));

    // Wait for WebSocket open, then send Hello as a fresh spectator (resume_seq: None).
    let open_deadline = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < open_deadline, "slow client failed to open");
        match ws.poll() {
            Some(TransportEvent::Open) => break,
            Some(TransportEvent::Closed(r)) => panic!("slow client closed before open: {r:?}"),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    ws.send(&encode(&ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: SIM_ID,
        room: RoomCode(code.clone()),
        token: None,
        name: "SlowEye".into(),
        role: Role::Spectator,
        resume_seq: None,
    }))
    .unwrap();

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
    assert_eq!(seqs, expected, "slow client log sequence must be complete and gapless");
}
