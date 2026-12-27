//! Actual WebSockets. Advance only the room machine's clock, leaving the
//! party machine on real time. No common clock or shared room registry.
use net::{Transport, TransportEvent, WsNative};
use proto::*;
use relay::{Config, Relay, siblings::Siblings};
#[path = "common/registration.rs"]
mod registration;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}
fn start(rt: &tokio::runtime::Runtime, id: &str) -> Relay {
    start_with(rt, id, Siblings::None)
}
fn start_with(rt: &tokio::runtime::Runtime, id: &str, siblings: Siblings) -> Relay {
    rt.block_on(Relay::start(Config {
        addr: "127.0.0.1:0".into(),
        internal_addr: "127.0.0.1:0".into(),
        static_dir: std::env::temp_dir().join("watch-test-empty"),
        machine_id: id.into(),
        siblings,
        max_rooms: 8,
    }))
    .unwrap()
}
fn post(r: &Relay, path: &str) -> String {
    let mut s = TcpStream::connect(r.addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "POST /api/{path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        r.addr
    )
    .unwrap();
    let mut text = String::new();
    s.read_to_string(&mut text).unwrap();
    assert!(text.starts_with("HTTP/1.1 201"));
    text.split_once("\r\n\r\n").unwrap().1.into()
}
fn connect(r: &Relay, query: &str) -> WsNative {
    let mut s = WsNative::connect(&format!("ws://{}/ws?{query}", r.addr));
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if matches!(s.poll(), Some(TransportEvent::Open)) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("no open")
}
fn wait<T>(s: &mut WsNative, mut read: impl FnMut(&[u8]) -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        match s.poll() {
            Some(TransportEvent::Message(b)) => {
                if let Some(t) = read(&b) {
                    return t;
                }
            }
            Some(TransportEvent::Closed(_)) => panic!("unexpected close"),
            _ => std::thread::sleep(Duration::from_millis(2)),
        }
    }
    panic!("missing reply")
}
fn room<T>(s: &mut WsNative, f: impl Fn(ServerMsg) -> Option<T>) -> T {
    wait(s, |b| f(decode_server(b).unwrap()))
}
fn player(r: &Relay, code: &RoomCode, token: Option<SeatToken>) -> (WsNative, SeatToken) {
    let mut s = connect(r, &format!("room={}", code.0));
    s.send(&encode(&ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: code.clone(),
        role: Role::Player,
        name: "Ada".into(),
        token,
        resume_seq: None,
    }))
    .unwrap();
    let t = room(&mut s, |m| match m {
        ServerMsg::Welcome { token, .. } => token,
        _ => None,
    });
    (s, t)
}
fn lobby(s: &mut WsNative, op: LobbyOp) {
    s.send(&encode(&ClientMsg::Lobby(op))).unwrap();
}
fn game(r: &Relay) -> (RoomCode, WsNative, WsNative, SeatToken, WatchTicket) {
    let code = RoomCode(
        post(r, "rooms")
            .trim_start_matches("{\"room\":\"")
            .trim_end_matches("\"}")
            .into(),
    );
    let (mut a, _) = player(r, &code, None);
    let (mut b, token) = player(r, &code, None);
    let level = BlobHash(9);
    lobby(&mut a, LobbyOp::SetLevel(level));
    room(&mut b, |m| {
        matches!(m,ServerMsg::LobbyState(l) if l.level==Some(level)).then_some(())
    });
    for s in [&mut a, &mut b] {
        lobby(s, LobbyOp::BlobOk(level));
        lobby(s, LobbyOp::SetReady(true));
    }
    room(&mut a, |m| {
        matches!(m,ServerMsg::LobbyState(l) if l.seats.iter().all(|s|s.ready && s.level_ack==LevelAck::Ok)).then_some(())
    });
    lobby(&mut a, LobbyOp::Start);
    room(&mut a, |m| matches!(m, ServerMsg::Log { .. }).then_some(()));
    a.send(&encode(&ClientMsg::WantWatchTicket)).unwrap();
    let k = room(&mut a, |m| match m {
        ServerMsg::WatchTicket(k) => Some(k),
        _ => None,
    });
    (code, a, b, token, k)
}
fn ask(r: &Relay, code: &RoomCode) -> (WsNative, [u8; 16]) {
    let mut w = connect(r, &format!("room={}", code.0));
    w.send(&encode(&ClientMsg::Watch {
        room: code.clone(),
        proto: PROTO_VERSION,
        sim_id: 1,
        resume_seq: None,
    }))
    .unwrap();
    let nonce = room(&mut w, |m| match m {
        ServerMsg::WatchChallenge { nonce } => Some(nonce),
        _ => None,
    });
    (w, nonce)
}
fn admit(w: &mut WsNative, member: MemberId, name: String, mac: WatchMac) {
    w.send(&encode(&ClientMsg::WatchProof { member, name, mac }))
        .unwrap();
    room(w, |m| {
        matches!(
            m,
            ServerMsg::Welcome {
                seat: None,
                token: None,
                ..
            }
        )
        .then_some(())
    });
}
fn watcher(r: &Relay, code: &RoomCode, k: &WatchKey, i: u16) -> WsNative {
    let (mut w, n) = ask(r, code);
    let id = MemberId(i);
    admit(
        &mut w,
        id,
        "Mara".into(),
        k.sign(code, n, id, "Mara").unwrap(),
    );
    w
}
fn ping(s: &mut WsNative) {
    s.send(&encode(&ClientMsg::Ping)).unwrap();
    room(s, |m| matches!(m, ServerMsg::Pong).then_some(()));
}

#[test]
fn a_player_returns_with_eight_watchers_and_sixteen_asked() {
    let rt = runtime();
    let r = start(&rt, "m-room");
    let (code, _a, mut b, token, ticket) = game(&r);
    let k = registration::install(r.internal_addr, &code.0, &ticket);
    b.close();
    let mut sockets: Vec<_> = (1..=8).map(|i| watcher(&r, &code, &k, i)).collect();
    sockets.extend((0..16).map(|_| ask(&r, &code).0));
    let (mut back, t) = player(&r, &code, Some(token.clone()));
    assert_eq!(t, token);
    room(&mut back, |m| {
        matches!(m,ServerMsg::Watchers(n) if n.len()==8).then_some(())
    });
}
#[test]
fn a_kicked_member_is_out_within_two_minutes() {
    let rt = runtime();
    let r = start(&rt, "m-room");
    let p = start_with(
        &rt,
        "m-party",
        Siblings::Static(vec![r.internal_addr.to_string()]),
    );
    let (code, mut a, mut b, _, ticket) = game(&r);
    let (party, _) = relay::parties::parse_revive_json(post(&p, "parties").as_bytes()).unwrap();
    let join = |name: &str| {
        let mut s = connect(&p, &format!("party={}", party.0));
        s.send(&encode(&PartyClientMsg::Hello {
            proto: PARTY_PROTO_VERSION,
            code: party.clone(),
            token: None,
            secret: None,
            name: name.into(),
        }))
        .unwrap();
        wait(&mut s, |b| {
            matches!(
                decode_party_server(b).unwrap(),
                PartyServerMsg::Welcome { .. }
            )
            .then_some(())
        });
        s
    };
    let mut host = join("Ada");
    let mut friend = join("Mara");
    host.send(&encode(&PartyClientMsg::AnnounceActivity {
        kind: ActivityKind::Game,
        room: code.clone(),
        replacing: None,
    }))
    .unwrap();
    host.send(&encode(&PartyClientMsg::OfferWatch {
        room: code.clone(),
        ticket: ticket.clone(),
    }))
    .unwrap();
    wait(&mut friend, |b| {
        assert!(!b.windows(16).any(|v| v == ticket.0));
        matches!(decode_party_server(b).unwrap(),PartyServerMsg::State(state) if state.watchable)
            .then_some(())
    });
    let (mut w, nonce) = ask(&r, &code);
    friend
        .send(&encode(&PartyClientMsg::SignWatch { room: code, nonce }))
        .unwrap();
    let (member, name, mac) = wait(&mut friend, |b| match decode_party_server(b).unwrap() {
        PartyServerMsg::WatchProof {
            member, name, mac, ..
        } => Some((member, name, mac)),
        _ => None,
    });
    admit(&mut w, member, name, mac);
    host.send(&encode(&PartyClientMsg::Kick(member))).unwrap();
    wait(&mut friend, |b| {
        matches!(decode_party_server(b).unwrap(), PartyServerMsg::Kicked).then_some(())
    });
    for _ in 0..23 {
        r.advance_rooms_for_test(5000);
        ping(&mut a);
        ping(&mut b);
        ping(&mut w);
    }
    r.advance_rooms_for_test(5000);
    let expired = |m| {
        matches!(
            m,
            ServerMsg::Error {
                code: ErrorCode::CannotWatch
            }
        )
        .then_some(())
    };
    assert!(expired(ServerMsg::Pong).is_none());
    room(&mut w, expired);
    room(&mut a, |m| {
        matches!(m,ServerMsg::Watchers(n) if n.is_empty()).then_some(())
    });
}
#[test]
fn a_room_with_only_watchers_closes() {
    let rt = runtime();
    let r = start(&rt, "m-room");
    let (code, mut a, mut b, _, ticket) = game(&r);
    let k = registration::install(r.internal_addr, &code.0, &ticket);
    let mut w = watcher(&r, &code, &k, 1);
    a.close();
    b.close();
    room(&mut w, |m| {
        matches!(m,ServerMsg::LobbyState(l) if l.seats.iter().all(|s|s.owner.is_none()))
            .then_some(())
    });
    for i in 1..30 {
        r.advance_rooms_for_test(5000);
        w.send(&encode(&ClientMsg::Ping)).unwrap();
        if i % 12 == 0 {
            let n = room(&mut w, |m| match m {
                ServerMsg::WatchChallenge { nonce } => Some(nonce),
                _ => None,
            });
            let member = MemberId(1);
            w.send(&encode(&ClientMsg::WatchProof {
                member,
                name: "Mara".into(),
                mac: k.sign(&code, n, member, "Mara").unwrap(),
            }))
            .unwrap();
        }
        room(&mut w, |m| matches!(m, ServerMsg::Pong).then_some(()));
    }
    assert_eq!(r.rooms().0, 1);
    r.advance_rooms_for_test(5000);
    let idle = rt
        .block_on(async {
            tokio::time::timeout(
                Duration::from_secs(5),
                r.sleep_when_idle(Some(Duration::from_millis(150))),
            )
            .await
        })
        .expect("watcher kept relay up");
    let asleep = |rooms, elapsed| rooms == 0usize && elapsed >= Duration::from_millis(150);
    assert!(!asleep(1, idle));
    assert!(!asleep(0, Duration::ZERO));
    assert!(asleep(r.rooms().0, idle));
}

/// The socket is open before the room's time is up, the Hello comes right after it.
#[test]
fn an_open_socket_at_the_end_of_the_empty_time() {
    let rt = runtime();
    let r = start(&rt, "m-room");
    let (code, mut a, mut b, token, _) = game(&r);
    a.close();
    b.close();
    std::thread::sleep(Duration::from_millis(500));
    r.advance_rooms_for_test(149_000);
    let mut s = connect(&r, &format!("room={}", code.0));
    std::thread::sleep(Duration::from_millis(1500));
    s.send(&encode(&ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: code,
        role: Role::Player,
        name: "Ada".into(),
        token: Some(token),
        resume_seq: None,
    }))
    .unwrap();
    room(&mut s, |m| {
        matches!(m, ServerMsg::Welcome { .. }).then_some(())
    });
}

#[test]
fn the_key_route_is_private() {
    let rt = runtime();
    let r = start(&rt, "room");
    let (code, _a, _b, _, ticket) = game(&r);
    assert_ne!(registration::post(r.addr, &code.0, &[0; 32]), 200);
    for n in [0, 31, 33] {
        assert_eq!(
            registration::post(r.internal_addr, &code.0, &vec![0; n]),
            400
        );
    }
    assert_eq!(registration::post(r.internal_addr, &code.0, &[0; 32]), 403);
    let _ = registration::install(r.internal_addr, &code.0, &ticket);
    let mut conflict = ticket.0.to_vec();
    conflict.extend([5; 16]);
    assert_eq!(registration::post(r.internal_addr, &code.0, &conflict), 409);
}

#[test]
fn asked_sockets_retire_before_the_next_challenge() {
    let rt = runtime();
    let r = start(&rt, "room");
    let (code, _a, _b, _, _) = game(&r);
    let mut waiting: Vec<_> = (0..16).map(|_| ask(&r, &code).0).collect();
    let mut silent: Vec<_> = (0..12)
        .map(|_| connect(&r, &format!("room={}", code.0)))
        .collect();
    let another = ask(&r, &code).0;
    let limited = |s: &mut WsNative| {
        room(s, |m| {
            matches!(
                m,
                ServerMsg::Error {
                    code: ErrorCode::RateLimited
                }
            )
            .then_some(())
        })
    };
    limited(&mut waiting[0]);
    waiting.push(another);
    silent.extend((0..18).map(|_| connect(&r, &format!("room={}", code.0))));
    for s in waiting.iter_mut().skip(1).take(15) {
        limited(s);
    }
    let fresh: Vec<_> = (0..16).map(|_| ask(&r, &code).0).collect();
    assert_eq!(fresh.len(), 16);
}

#[test]
fn silent_sockets_cannot_keep_an_empty_room() {
    let rt = runtime();
    let r = start(&rt, "room");
    let (code, mut a, mut b, _, _) = game(&r);
    a.close();
    b.close();
    std::thread::sleep(Duration::from_millis(300));
    let mut silent = Vec::new();
    for _ in 0..16 {
        silent.push(connect(&r, &format!("room={}", code.0)));
        r.advance_rooms_for_test(10_000);
        std::thread::sleep(Duration::from_millis(120));
    }
    let end = Instant::now() + Duration::from_secs(2);
    while r.rooms().0 != 0 {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
}
