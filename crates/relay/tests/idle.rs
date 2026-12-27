//! The relay stops itself when nobody plays (`relay::idle`): what holds it, what does not, and
//! that no room can appear while it closes.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use net::{Transport, WsNative};
use relay::siblings::Siblings;
use relay::{Config, Relay};

const AFTER: Duration = Duration::from_millis(400);
const AFTER_RACE: Duration = Duration::from_millis(150);

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

/// A page folder with a file far larger than any socket buffer.
fn page(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("relay-idle-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("index.html"), "<!doctype html>").unwrap();
    std::fs::File::create(d.join("big.wasm"))
        .unwrap()
        .set_len(64 << 20)
        .unwrap();
    d
}

fn start(rt: &tokio::runtime::Runtime, tag: &str) -> Arc<Relay> {
    Arc::new(
        rt.block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: page(tag),
            machine_id: format!("m-{tag}"),
            siblings: Siblings::None,
            max_rooms: 1_000,
        }))
        .unwrap(),
    )
}

struct Sleep {
    after: Duration,
    task: tokio::task::JoinHandle<Duration>,
    began: Instant,
}

fn sleep_when_idle(rt: &tokio::runtime::Runtime, relay: &Arc<Relay>, after: Duration) -> Sleep {
    let relay = Arc::clone(relay);
    Sleep {
        after,
        task: rt.spawn(async move { relay.sleep_when_idle(Some(after)).await }),
        began: Instant::now(),
    }
}

impl Sleep {
    fn awake_for(&self, d: Duration, why: &str) {
        let end = Instant::now() + d;
        while Instant::now() < end {
            assert!(!self.task.is_finished(), "stopped although {why}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn stops_within(self, rt: &tokio::runtime::Runtime, d: Duration) -> Duration {
        let idle = rt
            .block_on(async { tokio::time::timeout(d, self.task).await })
            .expect("still awake")
            .unwrap();
        assert!(idle >= self.after);
        self.began.elapsed()
    }
}

fn request(addr: SocketAddr, method: &str, path: &str) -> std::io::Result<String> {
    let mut s = TcpStream::connect(addr)?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    )?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    Ok(out)
}

fn field(relay: &Relay, name: &str) -> u64 {
    let res = request(relay.addr, "GET", "/healthz").unwrap();
    let body = res.split("\r\n\r\n").nth(1).unwrap().trim().to_string();
    body.split(' ')
        .find_map(|kv| kv.strip_prefix(name)?.strip_prefix('='))
        .unwrap_or_else(|| panic!("no {name} in {body:?}"))
        .parse()
        .unwrap()
}

#[test]
fn page_loads_do_not_keep_it_awake_and_it_then_takes_no_connections() {
    let rt = runtime();
    let relay = start(&rt, "page");
    let sleep = sleep_when_idle(&rt, &relay, AFTER);
    while !sleep.task.is_finished() {
        assert!(
            sleep.began.elapsed() < Duration::from_secs(5),
            "still awake"
        );
        let _ = request(relay.addr, "GET", "/");
    }
    sleep.stops_within(&rt, Duration::from_secs(1));
    assert!(TcpStream::connect(relay.addr).is_err(), "still accepting");
}

#[test]
fn a_room_a_party_or_a_socket_keeps_it_awake() {
    let rt = runtime();
    let relay = start(&rt, "used");
    relay.set_party_unjoined_ttl_ms(1_500);
    relay.set_party_hello_timeout_ms(1_500);
    // A party nobody has joined yet, until it expires.
    assert!(
        request(relay.addr, "POST", "/api/parties")
            .unwrap()
            .starts_with("HTTP/1.1 201")
    );
    let sleep = sleep_when_idle(&rt, &relay, AFTER);
    sleep.awake_for(Duration::from_millis(1_200), "a party is open");
    // A socket that belongs to nothing, until it is closed for saying nothing.
    let mut ws = WsNative::connect(&format!("ws://{}/ws/party", relay.addr));
    let until = Instant::now() + Duration::from_secs(5);
    while relay.sockets() == 0 {
        assert!(Instant::now() < until, "no socket");
        let _ = ws.poll();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(field(&relay, "sockets"), 1);
    sleep.awake_for(Duration::from_millis(1_200), "a socket is open");
    // A room nobody is in: it has 150 s for its players to come back.
    assert!(
        request(relay.addr, "POST", "/api/rooms")
            .unwrap()
            .starts_with("HTTP/1.1 201")
    );
    drop(ws);
    sleep.awake_for(Duration::from_millis(2_500), "a room is open");
    assert_eq!(
        ["rooms", "parties", "sockets", "idle_s"].map(|f| field(&relay, f)),
        [1, 0, 0, 0]
    );
    sleep.task.abort();
}

#[test]
fn a_download_under_way_is_not_cut_off() {
    let rt = runtime();
    let relay = start(&rt, "download");
    let mut s = TcpStream::connect(relay.addr).unwrap();
    write!(s, "GET /big.wasm HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut some = [0; 1024];
    assert!(s.read(&mut some).unwrap() > 0);
    let sleep = sleep_when_idle(&rt, &relay, AFTER);
    sleep.awake_for(Duration::from_millis(1_500), "a download is under way");
    drop(s);
    sleep.stops_within(&rt, Duration::from_secs(3));
}

/// Rooms and parties are asked for all through the moment the relay closes. Whoever got one must
/// find the relay awake: it may only stop when there is none.
#[test]
fn nobody_gets_a_room_from_a_relay_that_stops() {
    let rt = runtime();
    let mut stopped_first = 0;
    for round in 0..20u64 {
        let relay = start(&rt, "race");
        let sleep = sleep_when_idle(&rt, &relay, AFTER_RACE);
        let made = AtomicUsize::new(0);
        std::thread::scope(|s| {
            for i in 0..4u64 {
                let (relay, made) = (&relay, &made);
                s.spawn(move || {
                    std::thread::sleep(
                        AFTER_RACE - Duration::from_millis(8)
                            + Duration::from_micros(round * 1_800 + i * 200),
                    );
                    let path = ["/api/rooms", "/api/parties"][i as usize % 2];
                    if request(relay.addr, "POST", path)
                        .is_ok_and(|r| r.starts_with("HTTP/1.1 201"))
                    {
                        made.fetch_add(1, Ordering::SeqCst);
                    }
                });
            }
        });
        std::thread::sleep(Duration::from_millis(60));
        let made = made.load(Ordering::SeqCst);
        assert_eq!(relay.rooms().0 + relay.parties(), made);
        if made > 0 {
            assert!(
                !sleep.task.is_finished(),
                "round {round}: stopped with {made} open"
            );
            sleep.task.abort();
        } else {
            stopped_first += 1;
            sleep.stops_within(&rt, Duration::from_secs(3));
        }
    }
    println!("the relay stopped first in {stopped_first} of 20 rounds");
    assert!((1..20).contains(&stopped_first), "the race was never close");
}

/// The binary: exits 0 with one line saying why, and never without the setting.
#[test]
fn the_process_says_why_it_exits() {
    let run = |secs: Option<&str>| {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_relay"));
        c.env("RELAY_ADDR", "127.0.0.1:0")
            .env("RELAY_INTERNAL_ADDR", "127.0.0.1:0")
            .env("RELAY_STATIC_DIR", page("process"))
            .env_remove("RELAY_IDLE_EXIT_SECS")
            .stdout(std::process::Stdio::piped());
        if let Some(s) = secs {
            c.env("RELAY_IDLE_EXIT_SECS", s);
        }
        c.spawn().unwrap()
    };
    let mut never = run(None);
    let out = run(Some("1")).wait_with_output().unwrap();
    let log = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success());
    assert!(log.contains("relay: idle exit after 1 s\n"), "{log}");
    assert!(log.ends_with("relay: idle for 1 s, exiting\n"), "{log}");
    std::thread::sleep(Duration::from_secs(1));
    let running = never.try_wait().unwrap().is_none();
    let _ = never.kill();
    let log = String::from_utf8(never.wait_with_output().unwrap().stdout).unwrap();
    assert!(running, "{log}");
    assert!(log.contains("relay: idle exit never\n"), "{log}");
}

#[test]
fn room_capacity_shared_address_and_reconnects() {
    let rt = runtime();
    let relay = start(&rt, "shared");
    let mut codes = Vec::new();
    for _ in 0..48 {
        let reply = request(relay.addr, "POST", "/api/rooms").unwrap();
        assert!(reply.starts_with("HTTP/1.1 201"));
        codes.push(reply.split("\"room\":\"").nth(1).unwrap()[..6].to_owned());
    }
    assert!(
        request(relay.addr, "POST", "/api/rooms")
            .unwrap()
            .starts_with("HTTP/1.1 429")
    );
}
#[test]
fn room_capacity_socket_slots_return_after_close() {
    let rt = runtime();
    let r = start(&rt, "slots");
    let mut codes = Vec::new();
    for _ in 0..30 {
        let reply = request(r.addr, "POST", "/api/rooms").unwrap();
        codes.push(reply.split("\"room\":\"").nth(1).unwrap()[..6].to_owned());
    }
    let connect = |code: &str| {
        let mut stream = TcpStream::connect(r.addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(4)))
            .unwrap();
        write!(stream,"GET /ws?room={code} HTTP/1.1\r\nHost: {}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",r.addr).unwrap();
        let mut response = [0u8; 12];
        stream.read_exact(&mut response).unwrap();
        (String::from_utf8(response.to_vec()).unwrap(), stream)
    };
    let mut sockets = Vec::new();
    for i in 0..128 {
        let (head, s) = connect(&codes[i % codes.len()]);
        assert_eq!(head, "HTTP/1.1 101");
        sockets.push(s);
    }
    assert_eq!(connect("AAAAAA").0, "HTTP/1.1 429");
    assert_eq!(connect(&codes[0]).0, "HTTP/1.1 429");
    drop(sockets.pop());
    let deadline = Instant::now() + Duration::from_secs(4);
    while r.sockets() >= 128 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(connect(&codes[0]).0, "HTTP/1.1 101");
}

#[test]
fn room_capacity_friends_reclaim_their_seats_together() {
    use net::TransportEvent;
    use proto::{
        ClientMsg, PROTO_VERSION, Role, RoomCode, SeatToken, ServerMsg, decode_server, encode,
    };
    let rt = runtime();
    let relay = start(&rt, "returning");
    let codes: Vec<_> = (0..30)
        .map(|_| {
            let reply = request(relay.addr, "POST", "/api/rooms").unwrap();
            reply.split("\"room\":\"").nth(1).unwrap()[..6].to_owned()
        })
        .collect();
    let join = |tokens: &[SeatToken]| {
        let mut peers: Vec<_> = codes
            .iter()
            .enumerate()
            .map(|(i, code)| {
                let mut s = WsNative::connect(&format!("ws://{}/ws?room={code}", relay.addr));
                s.send(&encode(&ClientMsg::Hello {
                    proto: PROTO_VERSION,
                    sim_id: 1,
                    room: RoomCode(code.clone()),
                    name: "Ada".into(),
                    role: Role::Player,
                    token: tokens.get(i).cloned(),
                    resume_seq: None,
                }))
                .unwrap();
                s
            })
            .collect();
        let mut joined = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(8);
        for s in &mut peers {
            loop {
                assert!(Instant::now() < deadline);
                match s.poll() {
                    Some(TransportEvent::Message(b)) => {
                        if let ServerMsg::Welcome {
                            token: Some(token),
                            seat: Some(proto::SeatId(0)),
                            ..
                        } = decode_server(&b).unwrap()
                        {
                            joined.push(token);
                            break;
                        }
                    }
                    Some(TransportEvent::Closed(_)) => panic!("join interrupted"),
                    _ => std::thread::sleep(Duration::from_millis(1)),
                }
            }
        }
        (peers, joined)
    };
    let (_old, tokens) = join(&[]);
    let (_back, reclaimed) = join(&tokens);
    assert!(tokens == reclaimed);
}
