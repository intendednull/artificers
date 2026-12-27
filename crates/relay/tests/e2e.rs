//! End to end over real sockets (tech §4.5 local verification): relays on ephemeral ports,
//! `net::Session` clients over `WsNative`, `FakeSim` bots.
//!
//! - a 3-player + spectator match: create, join, level upload and acks, ready, start, play,
//!   one client's socket dropped mid-match and resumed, everyone converges;
//! - two relays and the dev proxy: a join that lands on the relay that does not own the room
//!   is replayed (`fly-replay: instance=`) to the one that does; creation on a draining relay
//!   is replayed elsewhere; unknown rooms are refused;
//! - malformed traffic never takes the relay down;
//! - draining announces itself and the relay reports drained once no match is running;
//! - static files.

use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use net::testkit::{FakeFactory, play_frame};
use net::{
    CloseReason, SendError, Session, SessionConfig, SessionEvent, SessionState, Transport,
    TransportEvent, TransportKind, WsNative,
};
use proto::testkit::{FakeRules, FakeSim, Gen};
use proto::{ClientMsg, ErrorCode, LobbyOp, Role, RoomCode, encode};
use relay::devproxy::DevProxy;
use relay::siblings::Siblings;
use relay::{Config, Relay};

// ---------------------------------------------------------------------------------------------
// Harness

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("index.html"),
        "<!doctype html><title>artificers</title>",
    )
    .unwrap();
    std::fs::write(d.join("client-0123456789abcdef.js"), "plain js").unwrap();
    std::fs::write(d.join("client-0123456789abcdef.js.br"), "brotli bytes").unwrap();
    d
}

fn start(rt: &tokio::runtime::Runtime, id: &str, siblings: Siblings) -> Relay {
    rt.block_on(Relay::start(Config {
        addr: "127.0.0.1:0".into(),
        internal_addr: "127.0.0.1:0".into(),
        static_dir: static_dir(),
        machine_id: id.into(),
        siblings,
        max_rooms: 300,
    }))
    .unwrap()
}

/// A blocking HTTP/1.1 request: `(status, raw head, body)`.
fn http(addr: SocketAddr, method: &str, path: &str, extra: &str) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let conn = if extra.contains("Connection:") {
        ""
    } else {
        "Connection: close\r\n"
    };
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{conn}Content-Length: 0\r\n{extra}\r\n"
    )
    .unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("response head");
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, head, buf[end + 4..].to_vec())
}

fn create_room(addr: SocketAddr) -> String {
    let (status, _, body) = http(addr, "POST", "/api/rooms", "");
    assert_eq!(status, 201, "{}", String::from_utf8_lossy(&body));
    let body = String::from_utf8(body).unwrap();
    let code = body
        .trim_start_matches("{\"room\":\"")
        .trim_end_matches("\"}")
        .to_string();
    assert_eq!(code.len(), 6, "{body}");
    code
}

/// A transport whose connection can be cut from outside (a dropped socket).
struct Cut {
    inner: WsNative,
    cut: Rc<Cell<bool>>,
}

impl Transport for Cut {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        if self.cut.get() {
            return Err(SendError);
        }
        self.inner.send(bytes)
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        if self.cut.get() {
            return Some(TransportEvent::Closed(CloseReason::Error("cut".into())));
        }
        self.inner.poll()
    }
    fn close(&mut self) {
        self.inner.close();
    }
}

type Sess = Session<Cut, FakeSim, FakeFactory>;

struct Client {
    s: Sess,
    role: Role,
    cut: Rc<RefCell<Rc<Cell<bool>>>>,
    rng: Gen,
    events: Vec<SessionEvent>,
}

struct Table {
    clients: Vec<Client>,
    t0: Instant,
}

impl Table {
    fn new() -> Table {
        Table {
            clients: Vec::new(),
            t0: Instant::now(),
        }
    }

    fn join(&mut self, base: SocketAddr, room: &str, name: &str, role: Role) -> usize {
        self.join_url(format!("ws://{base}/ws?room={room}"), room, name, role, 16)
    }

    fn join_url(
        &mut self,
        url: String,
        room: &str,
        name: &str,
        role: Role,
        turn_limit: u32,
    ) -> usize {
        let cut: Rc<RefCell<Rc<Cell<bool>>>> = Rc::default();
        let cut2 = Rc::clone(&cut);
        let connect = Box::new(move || {
            let flag = Rc::new(Cell::new(false));
            *cut2.borrow_mut() = Rc::clone(&flag);
            Cut {
                inner: WsNative::connect(&url),
                cut: flag,
            }
        });
        let cfg = SessionConfig::new(RoomCode(room.into()), name, role, 7, TransportKind::Relay);
        let factory = FakeFactory {
            rules: FakeRules {
                turn_limit,
                ..FakeRules::default()
            },
        };
        let seed = self.clients.len() as u64 + 11;
        self.clients.push(Client {
            s: Session::new(cfg, connect, factory),
            role,
            cut,
            rng: Gen(seed),
            events: Vec::new(),
        });
        self.clients.len() - 1
    }

    fn step(&mut self) {
        let now = self.t0.elapsed().as_millis() as u64;
        for c in &mut self.clients {
            c.s.pump(now);
            play_frame(&mut c.s, &mut c.rng);
            c.events.extend(c.s.drain_events());
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    /// Steps until `done` or panics after `secs`.
    fn until(&mut self, secs: u64, what: &str, done: impl Fn(&Table) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while !done(self) {
            if Instant::now() >= deadline {
                let seen: Vec<_> = self
                    .clients
                    .iter()
                    .map(|c| (c.s.state().clone(), c.events.clone()))
                    .collect();
                panic!("timed out waiting for {what}: {seen:?}");
            }
            self.step();
        }
    }

    fn state(&self, i: usize) -> &SessionState {
        self.clients[i].s.state()
    }

    fn all_in(&self, st: &SessionState) -> bool {
        self.clients.iter().all(|c| c.s.state() == st)
    }

    /// Every client has finished and all agree.
    fn converged(&self) -> bool {
        let Some(l0) = self.clients[0].s.lockstep() else {
            return false;
        };
        l0.outcome().is_some()
            && self.clients.iter().all(|c| {
                c.s.lockstep().is_some_and(|l| {
                    l.outcome() == l0.outcome() && l.hash_trail() == l0.hash_trail()
                })
            })
    }

    /// The client that owns the admin seat (join order over real sockets is not fixed).
    fn admin(&self) -> usize {
        (0..self.clients.len())
            .find(|&i| {
                let s = &self.clients[i].s;
                s.lobby()
                    .is_some_and(|l| s.owned_seats().contains(&l.admin))
            })
            .expect("an admin")
    }

    fn lobby_and_start(&mut self) {
        let players = self
            .clients
            .iter()
            .filter(|c| c.role == Role::Player)
            .count();
        self.until(10, "everyone seated", |t| {
            t.all_in(&SessionState::Lobby)
                && t.clients
                    .iter()
                    .all(|c| c.s.lobby().is_some_and(|l| l.seats.len() == players))
        });
        let admin = self.admin();
        self.clients[admin].s.set_level(vec![7; 100_000]).unwrap(); // two chunks
        self.until(10, "level acks", |t| {
            t.clients[admin]
                .s
                .lobby()
                .is_some_and(|l| l.seats.iter().all(|s| s.level_ack == proto::LevelAck::Ok))
        });
        for c in &mut self.clients {
            if c.role == Role::Player {
                c.s.lobby_op(LobbyOp::SetReady(true)).unwrap();
            }
        }
        self.until(10, "ready", |t| {
            t.clients[admin]
                .s
                .lobby()
                .is_some_and(|l| l.seats.iter().all(|s| s.ready))
        });
        self.clients[admin].s.lobby_op(LobbyOp::Start).unwrap();
        self.until(10, "start", |t| t.all_in(&SessionState::Playing));
    }
}

// ---------------------------------------------------------------------------------------------
// Tests

#[test]
fn three_players_and_a_spectator_play_reconnect_and_converge() {
    let rt = runtime();
    let relay = start(&rt, "m-solo", Siblings::None);
    let code = create_room(relay.addr);
    let mut t = Table::new();
    t.join(relay.addr, &code, "Ada", Role::Player);
    t.join(relay.addr, &code, "Bo", Role::Player);
    t.join(relay.addr, &code, "Cy", Role::Player);
    t.join(relay.addr, &code, "Eve", Role::Spectator);
    t.lobby_and_start();
    // A few turns in, Bo's socket drops; the session reconnects with its token and resumes.
    t.until(20, "turn 2", |t| {
        t.clients[0].s.lockstep().is_some_and(|l| l.turn() >= 2)
    });
    assert!(!t.converged());
    t.clients[1].cut.borrow().set(true);
    t.step();
    assert_eq!(t.state(1), &SessionState::Reconnecting);
    t.until(10, "Bo back", |t| t.state(1) == &SessionState::Playing);
    assert!(t.clients[1].events.contains(&SessionEvent::Reconnected));
    t.until(60, "convergence", Table::converged);
    let ls = t.clients[0].s.lockstep().unwrap();
    assert!(ls.hash_trail().len() >= 3);
    for c in &t.clients {
        assert!(c.s.rtt().is_some());
    }
    // The clients agree as soon as each has its outcome, but the relay ends the match only once
    // its room task has read a quorum of the final `TurnHash`es, which can lag under load (the
    // P2a flake: (1, 1) here). Keep pumping until it has.
    t.until(10, "the relay to see the match over", |_| {
        relay.rooms() == (1, 0)
    });
}

#[test]
fn joins_are_routed_to_the_relay_that_owns_the_room() {
    let rt = runtime();
    let a = start(&rt, "m-a", Siblings::None);
    let b = start(
        &rt,
        "m-b",
        Siblings::Static(vec![a.internal_addr.to_string()]),
    );
    let proxy = DevProxy::new(vec![("m-b".into(), b.addr), ("m-a".into(), a.addr)]);
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let proxy_addr = listener.local_addr().unwrap();
    rt.spawn(Arc::clone(&proxy).run(listener));

    // The room lives on A.
    let code = create_room(a.addr);
    // B, asked directly, answers without upgrading and names A.
    let (status, head, _) = http(
        b.addr,
        "GET",
        &format!("/ws?room={code}"),
        "Upgrade: websocket\r\nConnection: close, Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
    );
    assert_eq!(status, 409, "{head}");
    assert!(
        head.to_ascii_lowercase()
            .contains("fly-replay: instance=m-a"),
        "{head}"
    );

    // Through the proxy (round-robin starting at B) both players end up in A's room.
    let mut t = Table::new();
    t.join(proxy_addr, &code, "Ada", Role::Player);
    t.join(proxy_addr, &code, "Bo", Role::Player);
    t.lobby_and_start();
    assert!(proxy.stats.replays.load(Ordering::Relaxed) >= 1);
    assert_eq!(a.rooms().0, 1);
    assert_eq!(b.rooms().0, 0);
    t.until(60, "convergence", Table::converged);

    // Nobody owns this code: refused with RoomNotFound, no retry loop.
    let mut lost = Table::new();
    lost.join(proxy_addr, "ZZZZZZ", "Cy", Role::Player);
    lost.until(10, "refusal", |t| {
        matches!(t.state(0), SessionState::Failed(_))
    });
    assert_eq!(
        lost.state(0),
        &SessionState::Failed(net::Failure::Refused(ErrorCode::RoomNotFound))
    );

    // A drains: creation through the proxy lands on B (directly or replayed elsewhere).
    a.drain();
    for _ in 0..2 {
        let (status, _, body) = http(proxy_addr, "POST", "/api/rooms", "");
        assert_eq!(status, 201);
        let body = String::from_utf8(body).unwrap();
        let code = &body[9..15];
        let owner = rt.block_on(relay::siblings::get(
            b.internal_addr,
            &format!("/internal/owns?room={code}"),
        ));
        assert_eq!(owner, Some((200, "m-b".to_string())), "{body}");
    }
}

/// Reproduces a cold sibling lookup on a freshly started Machine: the sibling's private
/// `/internal/owns` endpoint fails the first two attempts (closing the connection before answering)
/// and succeeds on the third. With join-path retry/backoff, `m-b` recovers, replays the join to
/// `m-a`, and the guest enters the lobby instead of receiving `RoomNotFound`.
#[test]
fn cold_sibling_lookup_retries_and_replays_join() {
    let rt = runtime();
    let a = start(&rt, "m-a", Siblings::None);
    let code = create_room(a.addr);

    // A TCP gate in front of A's internal listener: drops the first 2 probes (cold 6PN / starting
    // sibling), then forwards every subsequent probe cleanly to A.
    let gate_listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let gate_addr = gate_listener.local_addr().unwrap();
    let probes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let probes_bg = Arc::clone(&probes);
    let a_internal = a.internal_addr;
    rt.spawn(async move {
        while let Ok((mut client, _)) = gate_listener.accept().await {
            let n = probes_bg.fetch_add(1, Ordering::Relaxed);
            if n < 2 {
                drop(client);
                continue;
            }
            tokio::spawn(async move {
                if let Ok(mut target) = tokio::net::TcpStream::connect(a_internal).await {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut target).await;
                }
            });
        }
    });

    let b = start(&rt, "m-b", Siblings::Static(vec![gate_addr.to_string()]));
    let proxy = DevProxy::new(vec![("m-b".into(), b.addr), ("m-a".into(), a.addr)]);
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let proxy_addr = listener.local_addr().unwrap();
    rt.spawn(Arc::clone(&proxy).run(listener));

    // Join lands on B first; B sees 2 failed probes then succeeds on attempt 3 and replays to A.
    let mut t = Table::new();
    t.join(proxy_addr, &code, "Hecate", Role::Player);
    t.until(10, "welcomed after sibling retry", |t| {
        t.state(0) == &SessionState::Lobby
    });
    assert!(probes.load(Ordering::Relaxed) >= 3);
    assert!(proxy.stats.replays.load(Ordering::Relaxed) >= 1);

    // Once the sibling answers cleanly (404), unknown rooms on B still fail fast without retrying.
    let before = probes.load(Ordering::Relaxed);
    let mut lost = Table::new();
    lost.join(b.addr, "ZZZZZZ", "Ghost", Role::Player);
    lost.until(5, "fast refusal", |t| {
        matches!(t.state(0), SessionState::Failed(_))
    });
    assert_eq!(
        lost.state(0),
        &SessionState::Failed(net::Failure::Refused(ErrorCode::RoomNotFound))
    );
    assert_eq!(probes.load(Ordering::Relaxed), before + 1);
}

#[test]
fn malformed_traffic_never_takes_the_relay_down() {
    let rt = runtime();
    let relay = start(&rt, "m-fuzz", Siblings::None);
    let code = create_room(relay.addr);
    // Raw TCP garbage and truncated HTTP.
    for junk in [
        &b"\x00\xff\x13garbage\r\n\r\n"[..],
        b"GET /ws?room=",
        b"POST /api/rooms HTTP/1.1\r\nContent-Length: 99999999\r\n\r\nx",
    ] {
        let mut s = TcpStream::connect(relay.addr).unwrap();
        let _ = s.write_all(junk);
    }
    // Bad and missing room codes are refused over the socket.
    for q in [
        "",
        "?room=",
        "?room=%00%00",
        "?room=AAAAAAAAAAAAAAAAAAAA",
        "?x=1",
    ] {
        let mut ws = WsNative::connect(&format!("ws://{}/ws{q}", relay.addr));
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut closed = false;
        while !closed && Instant::now() < deadline {
            match ws.poll() {
                Some(TransportEvent::Closed(_)) => closed = true,
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(2)),
            }
        }
        assert!(closed, "{q}");
    }
    // Sockets in a real room sending random bytes, mutated messages, oversized frames and
    // messages before Hello.
    let mut g = Gen(99);
    let mut socks = Vec::new();
    for i in 0..24 {
        let mut ws = WsNative::connect(&format!("ws://{}/ws?room={code}", relay.addr));
        let mut frames: Vec<Vec<u8>> = Vec::new();
        if i % 3 == 0 {
            frames.push(encode(&ClientMsg::Hello {
                proto: proto::PROTO_VERSION,
                sim_id: 7,
                room: RoomCode(code.clone()),
                token: None,
                name: format!("f{i}"),
                role: Role::Spectator,
                resume_seq: None,
            }));
        }
        for _ in 0..40 {
            let f = match g.below(4) {
                0 => (0..g.below(64)).map(|_| g.next_u64() as u8).collect(),
                1 => {
                    let mut m = encode(&ClientMsg::Lobby(LobbyOp::SetName("x".repeat(40))));
                    let at = g.below(m.len() as u64) as usize;
                    m[at] ^= 1 << g.below(8);
                    m
                }
                2 => vec![g.next_u64() as u8; 70_000],
                _ => encode(&ClientMsg::Ping),
            };
            frames.push(f);
        }
        for f in &frames {
            let _ = ws.send(f);
        }
        socks.push(ws);
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        for s in &mut socks {
            while s.poll().is_some() {}
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(socks);
    // Still healthy, and the room still works.
    let (status, _, body) = http(relay.addr, "GET", "/healthz", "");
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let mut t = Table::new();
    t.join(relay.addr, &code, "Ada", Role::Player);
    t.join(relay.addr, &code, "Bo", Role::Player);
    t.lobby_and_start();
}

#[test]
fn draining_is_announced_and_waits_for_running_matches() {
    let rt = runtime();
    let relay = start(&rt, "m-drain", Siblings::None);
    let code = create_room(relay.addr);
    let mut t = Table::new();
    t.join(relay.addr, &code, "Ada", Role::Player);
    t.join(relay.addr, &code, "Bo", Role::Player);
    t.lobby_and_start();
    relay.drain();
    t.until(5, "Draining", |t| t.clients.iter().all(|c| c.s.draining()));
    // No new rooms here.
    let (status, head, _) = http(relay.addr, "POST", "/api/rooms", "");
    assert_eq!(status, 409);
    assert!(
        head.to_ascii_lowercase()
            .contains("fly-replay: elsewhere=true"),
        "{head}"
    );
    // A replayed request is not bounced again.
    let (status, _, _) = http(
        relay.addr,
        "POST",
        "/api/rooms",
        "fly-replay-src: instance=x\r\n",
    );
    assert_eq!(status, 503);
    // Not drained while the match runs; drained after it ends.
    assert_eq!(relay.rooms().1, 1);
    t.until(60, "convergence", Table::converged);
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), relay.drained())
            .await
            .expect("drained after the match")
    });
}

#[test]
fn static_files_are_served_safely() {
    let rt = runtime();
    let relay = start(&rt, "m-static", Siblings::None);
    let (status, head, body) = http(relay.addr, "GET", "/", "");
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&body).contains("artificers"));
    assert!(
        head.to_ascii_lowercase()
            .contains("cache-control: no-cache")
    );
    let (status, head, body) = http(
        relay.addr,
        "GET",
        "/client-0123456789abcdef.js",
        "Accept-Encoding: gzip, br\r\n",
    );
    assert_eq!(status, 200);
    assert_eq!(body, b"brotli bytes");
    let lower = head.to_ascii_lowercase();
    assert!(lower.contains("content-encoding: br"), "{head}");
    assert!(lower.contains("immutable"), "{head}");
    let (_, _, body) = http(relay.addr, "GET", "/client-0123456789abcdef.js", "");
    assert_eq!(body, b"plain js");
    for bad in [
        "/../Cargo.toml",
        "/%2e%2e/Cargo.toml",
        "/.hidden",
        "/missing.js",
    ] {
        assert_eq!(http(relay.addr, "GET", bad, "").0, 404, "{bad}");
    }
    let (status, body_head, _) = http(relay.addr, "GET", "/healthz", "");
    assert_eq!(status, 200, "{body_head}");
}

/// Blocking HTTP/1.1 POST with a binary body: `(status, raw head, body)`.
fn http_post_bytes(addr: SocketAddr, path: &str, body: &[u8]) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .unwrap();
    s.write_all(body).unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("response head");
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, head, buf[end + 4..].to_vec())
}

/// A port for a process this test starts. Not one from the system (port 0): that one is free again until
/// the process binds it, and meanwhile another test or any outgoing connection can be given it. The
/// system hands out ports from 32768 up, so each test process takes 16 of its own from below.
fn free_port() -> u16 {
    static NEXT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);
    let own = 10_000 + (std::process::id() % 1_300) as u16 * 16;
    (0..16)
        .map(|_| own + NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 16)
        .find(|&port| std::net::TcpListener::bind(("127.0.0.1", port)).is_ok())
        .expect("a free port")
}

fn wait_tcp(addr: SocketAddr) {
    let t0 = Instant::now();
    while TcpStream::connect(addr).is_err() {
        assert!(t0.elapsed() < Duration::from_secs(15), "{addr} never bound");
        std::thread::sleep(Duration::from_millis(25));
    }
}

struct ChildGuard(Vec<std::process::Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Tech §4.5 room handoff end-to-end with real relay processes + `DevProxy`:
/// start a match on A, send real OS `SIGTERM` to A, A hands off at the next turn-hash quorum
/// and exits cleanly, both clients reconnect through `DevProxy` and finish on B with an
/// identical hash trail, and neither relay log leaks seat tokens.
#[test]
fn sigterm_hands_off_running_match_to_sibling_and_converges() {
    let rt = runtime();
    let bin = env!("CARGO_BIN_EXE_relay");
    let dir = std::env::temp_dir().join(format!("relay-sigterm-handoff-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let [pa, pb, ia, ib] = [(); 4].map(|()| free_port());
    let addr_a: SocketAddr = format!("127.0.0.1:{pa}").parse().unwrap();
    let addr_b: SocketAddr = format!("127.0.0.1:{pb}").parse().unwrap();
    let int_b: SocketAddr = format!("127.0.0.1:{ib}").parse().unwrap();

    let mut procs = ChildGuard(Vec::new());
    let spawn_relay = |procs: &mut ChildGuard, id: &str, port: u16, internal: u16, sib: u16| {
        let log = std::fs::File::create(dir.join(format!("relay-{id}.log"))).unwrap();
        let child = std::process::Command::new(bin)
            .env("RELAY_MACHINE_ID", id)
            .env("RELAY_ADDR", format!("127.0.0.1:{port}"))
            .env("RELAY_INTERNAL_ADDR", format!("127.0.0.1:{internal}"))
            .env("RELAY_SIBLINGS", format!("127.0.0.1:{sib}"))
            .env("RELAY_STATIC_DIR", &dir)
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .expect("spawn relay");
        procs.0.push(child);
    };
    spawn_relay(&mut procs, "m-a", pa, ia, ib);
    spawn_relay(&mut procs, "m-b", pb, ib, ia);
    wait_tcp(addr_a);
    wait_tcp(addr_b);

    let proxy = DevProxy::new(vec![("m-a".into(), addr_a), ("m-b".into(), addr_b)]);
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let proxy_addr = listener.local_addr().unwrap();
    rt.spawn(Arc::clone(&proxy).run(listener));

    // Create the room on A and play through the proxy until turn >= 2.
    let code = create_room(addr_a);
    let mut t = Table::new();
    t.join(proxy_addr, &code, "Ada", Role::Player);
    t.join(proxy_addr, &code, "Bo", Role::Player);
    t.lobby_and_start();
    t.until(20, "turn 2 on A", |t| {
        t.clients[0].s.lockstep().is_some_and(|l| l.turn() >= 2)
    });
    assert!(!t.converged());

    // Capture both seat tokens to verify they are never logged.
    let tokens: Vec<String> = t
        .clients
        .iter()
        .map(|c| c.s.token().expect("seat token").to_hex())
        .collect();

    // Send real OS SIGTERM to relay A while the match is running.
    let pid_a = procs.0[0].id();
    let kill_status = std::process::Command::new("kill")
        .args(["-TERM", &pid_a.to_string()])
        .status()
        .expect("kill -TERM");
    assert!(kill_status.success());

    // Pump clients while A hands off at the next turn-hash quorum, exits cleanly, and both
    // clients reconnect via the proxy and finish the match on B.
    let mut a_exited = None;
    let deadline = Instant::now() + Duration::from_secs(60);
    while !t.converged() || a_exited.is_none() {
        assert!(Instant::now() < deadline, "timed out finishing match on B");
        t.step();
        if a_exited.is_none()
            && let Some(status) = procs.0[0].try_wait().unwrap()
        {
            a_exited = Some(status);
        }
    }
    assert!(
        a_exited.unwrap().success(),
        "relay A did not exit 0 cleanly after SIGTERM"
    );

    // B now owns the room, both clients saw Reconnected, and both agree on outcome & hash trail.
    let owner = rt.block_on(relay::siblings::get(
        int_b,
        &format!("/internal/owns?room={code}"),
    ));
    assert_eq!(owner, Some((200, "m-b".to_string())));
    for c in &t.clients {
        assert!(
            c.events.contains(&SessionEvent::Reconnected),
            "client did not reconnect onto B: {:?}",
            c.events
        );
    }
    let ls = t.clients[0].s.lockstep().unwrap();
    assert!(ls.hash_trail().len() >= 4);

    // Neither relay log may contain any seat token.
    let log_a = std::fs::read_to_string(dir.join("relay-m-a.log")).unwrap();
    let log_b = std::fs::read_to_string(dir.join("relay-m-b.log")).unwrap();
    assert!(
        log_a.contains("outcome=handed_off"),
        "missing handoff event"
    );
    assert!(log_b.contains("outcome=adopted"), "missing adoption event");
    assert!(
        !log_a.contains(&code) && !log_b.contains(&code),
        "room address in handoff logs"
    );
    for tok in &tokens {
        assert!(!log_a.contains(tok), "relay A log leaked seat token!");
        assert!(!log_b.contains(tok), "relay B log leaked seat token!");
    }
}

/// Lobby rooms are handed off immediately on drain; reconnected clients finish setup and play
/// to convergence on B.
#[test]
fn handoff_lobby_room_moves_at_once_on_drain() {
    let rt = runtime();
    let [ia, ib] = [(); 2].map(|()| free_port());
    let a = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: format!("127.0.0.1:{ia}"),
            static_dir: static_dir(),
            machine_id: "m-a".into(),
            siblings: Siblings::Static(vec![format!("127.0.0.1:{ib}")]),
            max_rooms: 300,
        }))
        .unwrap();
    let b = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: format!("127.0.0.1:{ib}"),
            static_dir: static_dir(),
            machine_id: "m-b".into(),
            siblings: Siblings::Static(vec![format!("127.0.0.1:{ia}")]),
            max_rooms: 300,
        }))
        .unwrap();
    let proxy = DevProxy::new(vec![("m-a".into(), a.addr), ("m-b".into(), b.addr)]);
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let proxy_addr = listener.local_addr().unwrap();
    rt.spawn(Arc::clone(&proxy).run(listener));

    let code = create_room(a.addr);
    let mut t = Table::new();
    t.join(proxy_addr, &code, "Ada", Role::Player);
    t.join(proxy_addr, &code, "Bo", Role::Player);
    t.until(10, "both seated in lobby on A", |t| {
        t.all_in(&SessionState::Lobby)
            && t.clients
                .iter()
                .all(|c| c.s.lobby().is_some_and(|l| l.seats.len() == 2))
    });
    let admin = t.admin();
    t.clients[admin].s.set_level(vec![9; 70_000]).unwrap();
    t.until(10, "level acked on A", |t| {
        t.clients[admin]
            .s
            .lobby()
            .is_some_and(|l| l.seats.iter().all(|s| s.level_ack == proto::LevelAck::Ok))
    });

    // Drain A: lobby room hands off at once to B.
    a.drain();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), a.drained())
            .await
            .expect("A drained after lobby handoff")
    });
    assert_eq!(a.rooms(), (0, 0));
    assert_eq!(b.rooms(), (1, 0));

    // Clients reconnect onto B, ready up, start, and converge.
    t.until(10, "both reconnected to lobby on B", |t| {
        t.all_in(&SessionState::Lobby)
            && t.clients
                .iter()
                .all(|c| c.events.contains(&SessionEvent::Reconnected))
    });
    for c in &mut t.clients {
        c.s.lobby_op(LobbyOp::SetReady(true)).unwrap();
    }
    t.until(10, "ready on B", |t| {
        t.clients[admin]
            .s
            .lobby()
            .is_some_and(|l| l.seats.iter().all(|s| s.ready))
    });
    t.clients[admin].s.lobby_op(LobbyOp::Start).unwrap();
    t.until(10, "match started on B", |t| {
        t.all_in(&SessionState::Playing)
    });
    t.until(60, "convergence on B", Table::converged);
}

/// Refused handoff (draining sibling, over-cap sibling, version mismatch, public listener
/// rejection) falls back cleanly to today's behaviour (A runs the match to completion).
#[test]
fn handoff_refused_falls_back_to_local_completion() {
    let rt = runtime();
    // Sibling B is draining -> refuses `/internal/adopt` with 503.
    let b = start(&rt, "m-b", Siblings::None);
    b.drain();
    // Sibling C is at capacity (max_rooms = 0) -> refuses `/internal/adopt` with 503.
    let c = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir(),
            machine_id: "m-c".into(),
            siblings: Siblings::None,
            max_rooms: 0,
        }))
        .unwrap();
    // Healthy sibling D for direct `/internal/adopt` validation checks.
    let d = start(&rt, "m-d", Siblings::None);

    // `/internal/adopt` MUST NOT be served on the public listener.
    let (pub_status, _, _) = http_post_bytes(d.addr, "/internal/adopt?room=ABC234", b"ARHO");
    assert!(
        pub_status == 404 || pub_status == 405,
        "public listener must not serve /internal/adopt: {pub_status}"
    );
    // Version mismatch on private listener -> 422.
    let mut bad_ver = proto::RoomCore::new(proto::RoomConfig::new(
        RoomCode("ABC234".into()),
        proto::RoomKind::Relay,
    ))
    .export(0);
    bad_ver[6..8].copy_from_slice(&(proto::PROTO_VERSION + 1).to_le_bytes());
    assert_eq!(
        http_post_bytes(d.internal_addr, "/internal/adopt?room=ABC234", &bad_ver).0,
        422
    );
    // Draining sibling -> 503; over-cap sibling -> 503.
    let good = proto::RoomCore::new(proto::RoomConfig::new(
        RoomCode("ABC234".into()),
        proto::RoomKind::Relay,
    ))
    .export(0);
    assert_eq!(
        http_post_bytes(b.internal_addr, "/internal/adopt?room=ABC234", &good).0,
        503
    );
    assert_eq!(
        http_post_bytes(c.internal_addr, "/internal/adopt?room=ABC234", &good).0,
        503
    );

    // Now start a match on A whose siblings are B (draining) and C (at capacity).
    let a = start(
        &rt,
        "m-a",
        Siblings::Static(vec![
            b.internal_addr.to_string(),
            c.internal_addr.to_string(),
        ]),
    );
    let code = create_room(a.addr);
    let mut t = Table::new();
    t.join(a.addr, &code, "Ada", Role::Player);
    t.join(a.addr, &code, "Bo", Role::Player);
    t.lobby_and_start();

    a.drain();
    t.until(5, "Draining announced", |t| {
        t.clients.iter().all(|c| c.s.draining())
    });
    // Wait for at least one turn boundary so handoff is attempted and refused, then finish on A.
    t.until(
        60,
        "match finishes on A after refused handoff",
        Table::converged,
    );
    // Neither B nor C adopted the room, and neither client dropped.
    assert_eq!(b.rooms(), (0, 0));
    assert_eq!(c.rooms(), (0, 0));
    for c in &t.clients {
        assert!(!c.events.contains(&SessionEvent::Reconnected));
    }
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), a.drained())
            .await
            .expect("A drains once fallback match completes")
    });
}

/// On an ambiguous handoff result (timeout after sending to a sibling), the draining Machine
/// still deletes the room and closes its sockets so two Machines cannot both own it.
#[test]
fn handoff_ambiguous_timeout_deletes_room_anyway() {
    let rt = runtime();
    // Mock sibling that accepts TCP, reads the adopt request, and hangs without responding.
    let hang_listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let hang_addr = hang_listener.local_addr().unwrap();
    rt.spawn(async move {
        use tokio::io::AsyncReadExt;
        while let Ok((mut s, _)) = hang_listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf).await;
                tokio::time::sleep(Duration::from_secs(30)).await;
            });
        }
    });

    let a = start(&rt, "m-a", Siblings::Static(vec![hang_addr.to_string()]));
    a.set_handoff_deadline_ms(150);
    a.set_adopt_timeout_ms(250);
    let code = create_room(a.addr);
    let mut t = Table::new();
    t.join(a.addr, &code, "Ada", Role::Player);
    t.join(a.addr, &code, "Bo", Role::Player);
    t.lobby_and_start();

    a.drain();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), a.drained())
            .await
            .expect("A deletes room and drains on ambiguous timeout")
    });
    assert_eq!(a.rooms(), (0, 0));
}

/// Tech §4.5 owner-cache confirmation: a Machine that cached A as the room's owner confirms with
/// one `/internal/owns` probe before replaying, and after A hands the room off to B, invalidates
/// its cache and replays to B instead of stale A.
#[test]
fn owner_cache_confirms_before_fly_replay_after_handoff() {
    let rt = runtime();
    let b = start(&rt, "m-b", Siblings::None);
    let a = start(
        &rt,
        "m-a",
        Siblings::Static(vec![b.internal_addr.to_string()]),
    );

    // Put counting TCP forwarders in front of A's and B's internal listeners for C's probes.
    let wrap = |target: SocketAddr| {
        let listener = rt
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count_bg = Arc::clone(&count);
        rt.spawn(async move {
            while let Ok((mut client, _)) = listener.accept().await {
                count_bg.fetch_add(1, Ordering::Relaxed);
                tokio::spawn(async move {
                    if let Ok(mut upstream) = tokio::net::TcpStream::connect(target).await {
                        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                    }
                });
            }
        });
        (addr, count)
    };
    let (a_gate, a_probes) = wrap(a.internal_addr);
    let (b_gate, b_probes) = wrap(b.internal_addr);

    let c = start(
        &rt,
        "m-c",
        Siblings::Static(vec![a_gate.to_string(), b_gate.to_string()]),
    );
    let code = create_room(a.addr);
    // Seat one player on A so A hands the lobby room off on drain.
    let mut t = Table::new();
    t.join(a.addr, &code, "Ada", Role::Player);
    t.until(10, "Ada seated on A", |t| t.all_in(&SessionState::Lobby));

    let ws_hdrs = "Upgrade: websocket\r\nConnection: close, Upgrade\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n";

    // 1. First join hitting C discovers m-a and caches (m-a, a_gate).
    let (status, head, _) = http(c.addr, "GET", &format!("/ws?room={code}"), ws_hdrs);
    assert_eq!(status, 409, "{head}");
    assert!(
        head.to_ascii_lowercase()
            .contains("fly-replay: instance=m-a"),
        "{head}"
    );

    // 2. Second join hitting C confirms cached m-a with ONE probe to A (0 new probes to B).
    let a_before = a_probes.load(Ordering::Relaxed);
    let b_before = b_probes.load(Ordering::Relaxed);
    let (status, head, _) = http(c.addr, "GET", &format!("/ws?room={code}"), ws_hdrs);
    assert_eq!(status, 409, "{head}");
    assert!(
        head.to_ascii_lowercase()
            .contains("fly-replay: instance=m-a"),
        "{head}"
    );
    assert_eq!(a_probes.load(Ordering::Relaxed), a_before + 1);
    assert_eq!(b_probes.load(Ordering::Relaxed), b_before);

    // 3. A drains and hands the room off to B (A is still listening, answering 404 for the room).
    a.drain();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), a.drained())
            .await
            .expect("A handed off to B")
    });
    assert_eq!(a.rooms(), (0, 0));
    assert_eq!(b.rooms(), (1, 0));

    // 4. Third join hitting C probes stale cached A (404), invalidates cache, scans siblings,
    // and replays to B (never stale A).
    let (status, head, _) = http(c.addr, "GET", &format!("/ws?room={code}"), ws_hdrs);
    assert_eq!(status, 409, "{head}");
    assert!(
        head.to_ascii_lowercase()
            .contains("fly-replay: instance=m-b"),
        "expected fly-replay to m-b after handoff, got:\n{head}"
    );
}

/// Generates one deterministic `Cast` tick input without depending directly on `sim`.
fn sample_cast_input() -> impl Fn() -> proto::Frames {
    let mut g = Gen(1);
    let cast = loop {
        let inp = g.input();
        if format!("{:?}", inp.act).starts_with("Some(Cast") {
            break inp;
        }
    };
    move || proto::Frames::encode(&[cast])
}

/// Steps all clients in `t`, driving human seats with `rng.input()` and driving bot seats with a
/// real `Cast` input ONLY when `Session::owned_bots()` says that client owns the bot seat.
fn step_with_dynamic_bots(t: &mut Table) {
    let cast = sample_cast_input()().decode().next().unwrap();
    let now = t.t0.elapsed().as_millis() as u64;
    for c in &mut t.clients {
        c.s.pump(now);
        let owned_bots = c.s.owned_bots();
        if let Some(ls) = c.s.lockstep_mut() {
            let mut ev = Vec::new();
            ls.advance(256, &mut ev);
            if let Some(seat) = ls.local_turn() {
                let is_bot = owned_bots.iter().any(|(s, _)| *s == seat);
                let input = if is_bot { cast } else { c.rng.input() };
                ls.push_local(input, &mut ev);
                ls.advance(256, &mut ev);
            }
        }
        c.s.flush();
        c.events.extend(c.s.drain_events());
    }
    std::thread::sleep(Duration::from_millis(1));
}

fn until_dynamic_bots(t: &mut Table, secs: u64, what: &str, done: impl Fn(&Table) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !done(t) {
        if Instant::now() >= deadline {
            let seen: Vec<_> = t
                .clients
                .iter()
                .map(|c| {
                    (
                        c.s.state().clone(),
                        c.s.is_admin(),
                        c.s.owned_bots(),
                        c.s.lockstep().map(|l| (l.turn(), l.outcome())),
                        c.events.clone(),
                    )
                })
                .collect();
            panic!("timed out waiting for {what}: {seen:?}");
        }
        step_with_dynamic_bots(t);
    }
}

/// Sets up a 3-seat Relay room (Host + Guest + Bot), starts the match, and returns
/// `(host_idx, guest_idx, host_seat, bot_seat)`.
fn start_three_seat_bot_match(
    t: &mut Table,
    addr: SocketAddr,
    code: &str,
    bot_kind: proto::BotKind,
) -> (usize, usize, proto::SeatId, proto::SeatId) {
    start_bot_match(t, addr, code, bot_kind, proto::MatchConfig::duel())
}

fn start_bot_match(
    t: &mut Table,
    addr: SocketAddr,
    code: &str,
    bot_kind: proto::BotKind,
    config: proto::MatchConfig,
) -> (usize, usize, proto::SeatId, proto::SeatId) {
    t.join(addr, code, "Ada", Role::Player);
    t.join(addr, code, "Bo", Role::Player);
    until_dynamic_bots(t, 10, "both humans seated", |t| {
        t.all_in(&SessionState::Lobby)
            && t.clients
                .iter()
                .all(|c| c.s.lobby().is_some_and(|l| l.seats.len() == 2))
    });
    let host_idx = t.admin();
    let guest_idx = 1 - host_idx;
    t.clients[host_idx]
        .s
        .lobby_op(LobbyOp::AddBot(bot_kind))
        .unwrap();
    until_dynamic_bots(t, 10, "bot added", |t| {
        t.clients
            .iter()
            .all(|c| c.s.lobby().is_some_and(|l| l.seats.len() == 3))
    });
    if config != proto::MatchConfig::duel() {
        t.clients[host_idx]
            .s
            .lobby_op(LobbyOp::SetConfig(config))
            .unwrap();
    }
    t.clients[host_idx].s.set_level(vec![7; 4_096]).unwrap();
    until_dynamic_bots(t, 10, "level acked", |t| {
        t.clients[host_idx]
            .s
            .lobby()
            .is_some_and(|l| l.seats.iter().all(|s| s.level_ack == proto::LevelAck::Ok))
    });
    for c in &mut t.clients {
        c.s.lobby_op(LobbyOp::SetReady(true)).unwrap();
    }
    until_dynamic_bots(t, 10, "all ready", |t| {
        t.clients[host_idx]
            .s
            .lobby()
            .is_some_and(|l| l.seats.iter().all(|s| s.ready))
    });
    t.clients[host_idx].s.lobby_op(LobbyOp::Start).unwrap();
    until_dynamic_bots(t, 10, "match started", |t| t.all_in(&SessionState::Playing));

    let lobby = t.clients[host_idx].s.lobby().unwrap().clone();
    let host_seat = lobby.admin;
    let bot_seat = lobby
        .seats
        .iter()
        .enumerate()
        .find(|(_, s)| s.kind == proto::SeatKind::Bot(bot_kind))
        .map(|(i, _)| proto::SeatId(i as u8))
        .expect("bot seat");
    (host_idx, guest_idx, host_seat, bot_seat)
}

/// Regression for Q5-1: in a 3-seat Relay room (Host + Guest + Bot), when the Host forfeits and
/// leaves mid-match, the departing Host ends cleanly in ~1 RTT (no 10 s hang), Guest is promoted
/// to admin and takes over bot driving, the Bot casts a real spell on its next turn (NOT a no-op
/// or forfeit timeout), and the match finishes cleanly with zero desyncs or errors.
#[test]
fn host_forfeit_migrates_bots_to_guest_and_bot_casts_real_turn() {
    let rt = runtime();
    let relay = start(&rt, "m-q51-forfeit", Siblings::None);
    let code = create_room(relay.addr);
    let mut t = Table::new();
    let (host_idx, guest_idx, host_seat, bot_seat) =
        start_three_seat_bot_match(&mut t, relay.addr, &code, proto::BotKind::Easy);

    assert!(t.clients[host_idx].s.is_admin());
    assert!(t.clients[host_idx].s.drives_bots());
    assert_eq!(
        t.clients[host_idx].s.owned_bots(),
        vec![(bot_seat, proto::BotKind::Easy)]
    );
    assert!(!t.clients[guest_idx].s.is_admin());
    assert!(!t.clients[guest_idx].s.drives_bots());

    // Play at least 1 turn so we are genuinely mid-match.
    until_dynamic_bots(&mut t, 15, "turn >= 1", |t| {
        t.clients[guest_idx]
            .s
            .lockstep()
            .is_some_and(|l| l.turn() >= 1)
    });
    let log_before = t.clients[guest_idx].s.lockstep().unwrap().log().len();

    // Host forfeits and leaves cleanly.
    let forfeit_at = Instant::now();
    t.clients[host_idx].s.concede_and_leave(host_seat);
    until_dynamic_bots(&mut t, 5, "host ended and guest promoted", |t| {
        t.state(host_idx) == &SessionState::Ended
            && t.clients[guest_idx].s.is_admin()
            && t.clients[guest_idx].s.drives_bots()
    });
    assert!(
        forfeit_at.elapsed() < Duration::from_secs(2),
        "departing host hung for {:?}",
        forfeit_at.elapsed()
    );
    assert_eq!(
        t.clients[guest_idx].s.owned_bots(),
        vec![(bot_seat, proto::BotKind::Easy)]
    );
    assert!(t.clients[guest_idx].s.has_conceded(host_seat));

    // Remaining peer (Guest) drives both itself and the migrated Bot to match completion.
    until_dynamic_bots(&mut t, 45, "guest finishes match with migrated bot", |t| {
        t.clients[guest_idx]
            .s
            .lockstep()
            .is_some_and(|l| l.outcome().is_some())
    });
    until_dynamic_bots(&mut t, 10, "relay sees match over", |_| {
        relay.rooms() == (1, 0)
    });

    let ls = t.clients[guest_idx].s.lockstep().unwrap();
    assert_eq!(ls.desync(), None);
    let post_forfeit_log = &ls.log()[log_before..];
    let bot_cast_after_migration = post_forfeit_log.iter().any(|entry| {
        matches!(
            entry,
            proto::LogEntry::Input { seat, frames, .. }
                if *seat == bot_seat
                    && frames
                        .decode()
                        .any(|inp| format!("{:?}", inp.act).starts_with("Some(Cast"))
        )
    });
    assert!(
        bot_cast_after_migration,
        "migrated bot must cast a real spell after host leaves; log={post_forfeit_log:?}"
    );
    assert!(
        !ls.log()
            .contains(&proto::LogEntry::Ctl(proto::Ctl::Forfeit(bot_seat))),
        "bot must not time out / forfeit after admin migration"
    );
    assert!(
        !t.clients[guest_idx].events.iter().any(|e| matches!(
            e,
            SessionEvent::Desync(_) | SessionEvent::Error(_) | SessionEvent::Failed(_)
        )),
        "unexpected guest errors: {:?}",
        t.clients[guest_idx].events
    );
}

/// Regression for Q5-1 (mid-turn handover): when the Host drops mid-turn while a Bot is currently
/// active, Guest takes over bot ownership immediately and finishes that exact turn with a real
/// cast (zero forfeit, zero desync).
#[test]
fn host_disconnect_mid_bot_turn_migrates_bot_to_guest() {
    let rt = runtime();
    let relay = start(&rt, "m-q51-midturn", Siblings::None);
    let code = create_room(relay.addr);
    let mut t = Table::new();
    let (host_idx, guest_idx, _host_seat, bot_seat) =
        start_three_seat_bot_match(&mut t, relay.addr, &code, proto::BotKind::Tactical);

    // Step ONLY non-bot turns until the Bot's turn begins on Host (before Host pushes bot input).
    let deadline = Instant::now() + Duration::from_secs(20);
    let bot_turn = loop {
        assert!(Instant::now() < deadline, "bot never became active");
        let now = t.t0.elapsed().as_millis() as u64;
        for c in &mut t.clients {
            c.s.pump(now);
        }
        if let Some(ls) = t.clients[host_idx].s.lockstep_mut() {
            let mut ev = Vec::new();
            ls.advance(256, &mut ev);
            if ls.local_turn() == Some(bot_seat) {
                break ls.turn();
            }
        }
        for c in &mut t.clients {
            if let Some(ls) = c.s.lockstep_mut() {
                let mut ev = Vec::new();
                ls.advance(256, &mut ev);
                if let Some(seat) = ls.local_turn()
                    && seat != bot_seat
                {
                    ls.push_local(c.rng.input(), &mut ev);
                    ls.advance(256, &mut ev);
                }
            }
            c.s.flush();
            c.events.extend(c.s.drain_events());
        }
        std::thread::sleep(Duration::from_millis(1));
    };

    // Host drops abruptly mid-bot-turn without sending any bot input or Concede.
    t.clients[host_idx].s.leave();
    until_dynamic_bots(&mut t, 5, "guest inherits active bot mid-turn", |t| {
        t.clients[guest_idx].s.is_admin()
            && t.clients[guest_idx].s.owned_bots() == vec![(bot_seat, proto::BotKind::Tactical)]
    });

    // Wait for that exact bot turn to finish with a real Cast from Guest.
    until_dynamic_bots(&mut t, 15, "guest finishes migrated bot turn", |t| {
        t.clients[guest_idx]
            .s
            .lockstep()
            .is_some_and(|l| l.turn() > bot_turn || l.outcome().is_some())
    });

    let ls = t.clients[guest_idx].s.lockstep().unwrap();
    let cast_on_same_turn = ls.log().iter().any(|entry| {
        matches!(
            entry,
            proto::LogEntry::Input { seat, turn, frames }
                if *seat == bot_seat
                    && *turn == bot_turn
                    && frames
                        .decode()
                        .any(|inp| format!("{:?}", inp.act).starts_with("Some(Cast"))
        )
    });
    assert!(
        cast_on_same_turn,
        "guest must cast for bot on the exact active turn {bot_turn}; log={:?}",
        ls.log()
    );
    assert!(
        !ls.log()
            .contains(&proto::LogEntry::Ctl(proto::Ctl::Forfeit(bot_seat))),
        "active bot must not forfeit on mid-turn host disconnect"
    );
    assert_eq!(ls.desync(), None);
}

/// The one client that drives the bot, if exactly one does.
fn bot_driver(t: &Table) -> Option<usize> {
    let mut d = (0..t.clients.len()).filter(|&i| t.clients[i].s.drives_bots());
    d.next().filter(|_| d.next().is_none())
}

fn reconnects(t: &Table, i: usize) -> usize {
    t.clients[i]
        .events
        .iter()
        .filter(|e| **e == SessionEvent::Reconnected)
        .count()
}

/// Fly's proxy closed the host's and the guest's connection in the same moment, mid-match
/// (2026-12-22). Both must come back to their own seats, one of them must drive the bot, and the
/// match must go on. Then the bot moves to the other player and the match still ends in agreement.
fn both_connections_drop_at_once(id: &str, config: proto::MatchConfig) {
    let live = config.mode == proto::MatchMode::Live;
    let rt = runtime();
    let relay = start(&rt, id, Siblings::None);
    let code = create_room(relay.addr);
    let mut t = Table::new();
    let (host, _, _, bot_seat) =
        start_bot_match(&mut t, relay.addr, &code, proto::BotKind::Easy, config);
    assert_eq!(bot_driver(&t), Some(host));
    let human = |t: &Table, i: usize| -> Vec<proto::SeatId> {
        let mut seats = t.clients[i].s.owned_seats();
        seats.retain(|s| *s != bot_seat);
        seats
    };
    let own = [human(&t, 0), human(&t, 1)];
    let at = |t: &Table| {
        t.clients
            .iter()
            .map(|c| {
                let l = c.s.lockstep().unwrap();
                if live {
                    l.live_hash_trail().len() as u32
                } else {
                    l.turn()
                }
            })
            .min()
            .unwrap()
    };
    until_dynamic_bots(&mut t, 20, "the match under way", |t| at(t) >= 1);

    for c in &t.clients {
        c.cut.borrow().set(true);
    }
    step_with_dynamic_bots(&mut t);
    assert!(t.all_in(&SessionState::Reconnecting));
    let back = Instant::now();
    until_dynamic_bots(&mut t, 10, "both back with one bot driver", |t| {
        t.all_in(&SessionState::Playing) && bot_driver(t).is_some()
    });
    assert!(
        back.elapsed() < Duration::from_secs(5),
        "{:?}",
        back.elapsed()
    );
    assert_eq!(
        [human(&t, 0), human(&t, 1)],
        own,
        "each has its own seat again"
    );
    let mark = at(&t);
    until_dynamic_bots(&mut t, 20, "the match to go on", |t| at(t) > mark);

    // The bot's driver drops alone: the bot moves to the other player, and stays there.
    let first = bot_driver(&t).unwrap();
    t.clients[first].cut.borrow().set(true);
    until_dynamic_bots(&mut t, 10, "the bot to move over", |t| {
        reconnects(t, first) == 2
            && t.all_in(&SessionState::Playing)
            && bot_driver(t) == Some(1 - first)
    });
    // And back again, when that one drops.
    t.clients[1 - first].cut.borrow().set(true);
    until_dynamic_bots(&mut t, 10, "the bot to move back", |t| {
        reconnects(t, 1 - first) == 2
            && t.all_in(&SessionState::Playing)
            && bot_driver(t) == Some(first)
    });
    assert_eq!([human(&t, 0), human(&t, 1)], own);

    until_dynamic_bots(&mut t, 60, "the end of the match", |t| {
        let l = |i: usize| t.clients[i].s.lockstep().unwrap();
        l(0).outcome().is_some()
            && l(0).outcome() == l(1).outcome()
            && l(0).hash_trail() == l(1).hash_trail()
            && l(0).live_hash_trail() == l(1).live_hash_trail()
    });
    for c in &t.clients {
        let ls = c.s.lockstep().unwrap();
        assert_eq!(ls.desync(), None);
        assert!(
            !ls.log().iter().any(|e| matches!(
                e,
                proto::LogEntry::Ctl(proto::Ctl::Forfeit(_) | proto::Ctl::SeatLeft(_))
            )),
            "nobody lost a turn or a seat"
        );
        assert!(!c.events.iter().any(|e| matches!(
            e,
            SessionEvent::Desync(_) | SessionEvent::Error(_) | SessionEvent::Failed(_)
        )));
    }
}

#[test]
fn both_connections_drop_at_once_in_a_turn_based_match() {
    both_connections_drop_at_once("m-both-turns", proto::MatchConfig::duel());
}

#[test]
fn both_connections_drop_at_once_in_a_live_trial() {
    both_connections_drop_at_once(
        "m-both-live",
        proto::MatchConfig {
            mode: proto::MatchMode::Live,
            ..proto::MatchConfig::duel()
        },
    );
}

/// A quiet turn-based match on a real relay: two players who take their time, one input every ten
/// seconds, for `QUIET_SECS` (default 20 minutes). Neither connection may drop even once.
/// `scripts/idle-proof.sh` runs it on the live site and watches the Machines beside it.
/// `RELAY_URL=http://127.0.0.1:18080 cargo nextest run -p relay --run-ignored only quiet_match`
#[test]
#[ignore = "needs RELAY_URL=http(s)://host of a running relay, and takes 20 minutes"]
fn quiet_match_never_loses_a_connection() {
    let base = std::env::var("RELAY_URL").expect("RELAY_URL=http(s)://host");
    let base = base.trim_end_matches('/');
    let secs = std::env::var("QUIET_SECS").map_or(1_200, |s| s.parse().expect("QUIET_SECS"));
    let (status, body) = net::http_post(&format!("{base}/api/rooms")).unwrap();
    assert_eq!(status, 201, "{body}");
    let code = body
        .trim()
        .trim_start_matches("{\"room\":\"")
        .trim_end_matches("\"}")
        .to_string();
    let ws = format!(
        "ws{}/ws?room={code}",
        base.strip_prefix("http").expect("http(s)://")
    );
    let mut t = Table::new();
    t.join_url(ws.clone(), &code, "Ada", Role::Player, u32::MAX);
    t.join_url(ws, &code, "Bo", Role::Player, u32::MAX);
    t.lobby_and_start();
    println!("quiet match under way");
    let began = Instant::now();
    let (mut next, mut said) = (Duration::from_secs(10), 0);
    while began.elapsed() < Duration::from_secs(secs) {
        let now = t.t0.elapsed().as_millis() as u64;
        let play = began.elapsed() >= next;
        let mut played = false;
        for c in &mut t.clients {
            c.s.pump(now);
            if let Some(ls) = c.s.lockstep_mut() {
                let mut ev = Vec::new();
                ls.advance(256, &mut ev);
                if play && !played && ls.local_turn().is_some() {
                    ls.push_local(c.rng.input(), &mut ev);
                    ls.advance(256, &mut ev);
                    played = true;
                }
            }
            c.s.flush();
            c.events.extend(c.s.drain_events());
            assert!(
                c.s.state() == &SessionState::Playing
                    && !c.events.contains(&SessionEvent::Reconnecting),
                "a connection dropped after {} s: {:?} {:?}",
                began.elapsed().as_secs(),
                c.s.state(),
                c.events
            );
        }
        if played {
            next = began.elapsed() + Duration::from_secs(10);
        }
        if began.elapsed().as_secs() / 60 > said {
            said = began.elapsed().as_secs() / 60;
            println!(
                "{said} min, turn {}",
                t.clients[0].s.lockstep().unwrap().turn()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let l = |i: usize| t.clients[i].s.lockstep().unwrap();
    let (a, b) = (l(0).hash_trail(), l(1).hash_trail());
    let n = a.len().min(b.len());
    // A turn takes a handful of inputs, so about a minute.
    assert!(
        n as u64 >= (secs / 150).max(1),
        "only {n} turns agreed in {secs} s"
    );
    assert_eq!(a[..n], b[..n]);
    println!("no connection dropped in {secs} s, {n} turns agree");
    for c in &mut t.clients {
        c.s.leave();
    }
}

/// Two players through an already-running relay (the deploy image under `docker run`; see
/// `scripts/stage-deploy.sh --smoke`): create, join, level, ready, start, play to convergence.
/// `RELAY_EXTERNAL=127.0.0.1:18480 cargo nextest run -p relay --run-ignored only external_relay`
#[test]
#[ignore = "needs RELAY_EXTERNAL=host:port of a running relay"]
fn external_relay_two_players_converge() {
    let addr: SocketAddr = std::env::var("RELAY_EXTERNAL")
        .expect("RELAY_EXTERNAL=host:port")
        .parse()
        .expect("RELAY_EXTERNAL is host:port");
    let code = create_room(addr);
    let mut t = Table::new();
    t.join(addr, &code, "Ada", Role::Player);
    t.join(addr, &code, "Bo", Role::Player);
    t.lobby_and_start();
    t.until(60, "convergence", Table::converged);
    let ls = t.clients[0].s.lockstep().unwrap();
    println!(
        "external relay {addr}: room {code}, {} turns, outcome {:?}, {} trail hashes agree",
        ls.turn(),
        ls.outcome(),
        ls.hash_trail().len()
    );
}
