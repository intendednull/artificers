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
        "<!doctype html><title>brimstroke</title>",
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
        let url = format!("ws://{base}/ws?room={room}");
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
                turn_limit: 16,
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
    assert!(String::from_utf8_lossy(&body).contains("brimstroke"));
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
