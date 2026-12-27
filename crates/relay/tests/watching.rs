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

fn live_trial(r: &Relay) -> (RoomCode, Vec<WsNative>, SeatToken, WatchTicket) {
    let code = RoomCode(
        post(r, "rooms")
            .trim_start_matches("{\"room\":\"")
            .trim_end_matches("\"}")
            .into(),
    );
    let mut players = vec![];
    let mut tokens = vec![];
    for _ in 0..6 {
        let (s, token) = player(r, &code, None);
        players.push(s);
        tokens.push(token);
    }
    let mut cfg = MatchConfig::duel();
    cfg.mode = MatchMode::Live;
    let level = BlobHash(9);
    lobby(&mut players[0], LobbyOp::SetConfig(cfg));
    lobby(&mut players[0], LobbyOp::SetLevel(level));
    for p in &mut players {
        room(p, |m| {
            matches!(m,ServerMsg::LobbyState(l) if l.level==Some(level)&&l.config.mode==MatchMode::Live).then_some(())
        });
        lobby(p, LobbyOp::BlobOk(level));
        lobby(p, LobbyOp::SetReady(true));
    }
    let a = &mut players[0];
    room(a, |m| {
        matches!(m,ServerMsg::LobbyState(l) if l.seats.len()==6&&l.seats.iter().all(|s|s.ready && s.level_ack==LevelAck::Ok)).then_some(())
    });
    lobby(a, LobbyOp::Start);
    room(a, |m| matches!(m, ServerMsg::Log { .. }).then_some(()));
    a.send(&encode(&ClientMsg::WantWatchTicket)).unwrap();
    let ticket = room(a, |m| {
        if let ServerMsg::WatchTicket(k) = m {
            Some(k)
        } else {
            None
        }
    });
    (code, players, tokens.pop().unwrap(), ticket)
}

#[test]
fn live_viewers_keep_their_delay_across_two_servers() {
    let rt = runtime();
    let r = start(&rt, "trial");
    let p = start_with(
        &rt,
        "party",
        Siblings::Static(vec![r.internal_addr.to_string()]),
    );
    let (code, mut players, _, ticket) = live_trial(&r);
    let party = new_party(&p);
    let (mut host, _, _) = member(&p, &party, None, "Ada");
    let (mut friend, _, _) = member(&p, &party, None, "Mara");
    offer(&mut host, &code, ticket);
    wait(&mut friend, |b| {
        matches!(decode_party_server(b).unwrap(),PartyServerMsg::State(s) if s.live_watch==Some(LiveWatch::All)).then_some(())
    });
    let mut w = view(&r, &mut friend, &code);
    let input = ClientMsg::LiveInput {
        seat: SeatId(0),
        frames: Frames::encode(&[TickInput {
            aim: 77,
            ..Default::default()
        }]),
    };
    let sent = Instant::now();
    players[0].send(&encode(&input)).unwrap();
    let marker = |m: ServerMsg| match m {
        ServerMsg::Log {
            seq,
            entry: LogEntry::Bundle { inputs, .. },
        } if inputs[0].decode().any(|t| t.aim == 77) => Some(seq),
        _ => None,
    };
    let seq = room(&mut players[1], marker);
    // Bound the wait helper separately from the five seconds on the wire.
    std::thread::sleep(Duration::from_millis(500));
    assert!(matches!(w.poll(), None | Some(TransportEvent::Message(_))));
    let received = room(&mut w, marker);
    assert_eq!(received, seq);
    assert!(sent.elapsed() >= Duration::from_secs(5));
}

#[test]
fn six_seats_keep_playing_through_two_fresh_page_reloads() {
    let rt = runtime();
    let r = start(&rt, "trial");
    let (code, mut peers, token, _) = live_trial(&r);
    // The first seat already read Start and the ticket.
    let mut next = [Some(0); 6];
    next[0] = None;
    fn receive(peer: &mut WsNative, next: &mut Option<Seq>, goal: Seq, aim: Option<u16>) -> Seq {
        wait(peer, |b| match decode_server(b).unwrap() {
            ServerMsg::Log { seq, entry } => {
                if let Some(want) = *next {
                    assert_eq!(seq, want);
                }
                *next = Some(seq + 1);
                let arrived = aim.is_none_or(|a| {
                    matches!(entry, LogEntry::Bundle { inputs, .. }
                        if inputs[0].decode().any(|t| t.aim == a))
                });
                (seq >= goal && arrived).then_some(seq)
            }
            ServerMsg::SnapshotPending { .. }
            | ServerMsg::SnapshotWanted { .. }
            | ServerMsg::Error { .. } => panic!("expected trial log"),
            _ => None,
        })
    }
    for second in 1..=170 {
        r.advance_rooms_for_test(1000);
        for p in &mut peers {
            p.send(&encode(&ClientMsg::Ping)).unwrap();
        }
        let through = second * 30;
        for (i, p) in peers.iter_mut().enumerate() {
            receive(p, &mut next[i], through, None);
        }
        if !matches!(second, 60 | 170) {
            continue;
        }
        let start = Instant::now();
        let (back, returned) = player(&r, &code, Some(token.clone()));
        assert_eq!(returned, token);
        peers[5] = back;
        next[5] = Some(0);
        // Put a new input in the stream while the relay is sending the first portions.
        peers[0]
            .send(&encode(&ClientMsg::LiveInput {
                seat: SeatId(0),
                frames: Frames::encode(&[TickInput {
                    aim: second as u16,
                    ..Default::default()
                }]),
            }))
            .unwrap();
        let mut marker = None;
        for (i, peer) in peers.iter_mut().enumerate() {
            let seq = receive(peer, &mut next[i], through, Some(second as u16));
            assert_eq!(*marker.get_or_insert(seq), seq);
            if i == 4 {
                eprintln!(
                    "at {second}s all five peers saw new input after {:?}",
                    start.elapsed()
                );
            }
        }
        eprintln!(
            "at {second}s fresh page through {} after {:?}",
            marker.unwrap(),
            start.elapsed()
        );
    }
}

#[test]
fn six_players_can_return_while_eight_watch_a_live_trial() {
    let rt = runtime();
    let r = start(&rt, "trial");
    let (code, mut players, token, ticket) = live_trial(&r);
    let key = WatchKey([73; 16]);
    let mut body = ticket.0.to_vec();
    body.extend(key.0);
    assert_eq!(registration::post(r.internal_addr, &code.0, &body), 202);
    let _viewers: Vec<_> = (1..=8).map(|i| watcher(&r, &code, &key, i)).collect();
    let mut asked: Vec<_> = (0..16).map(|_| ask(&r, &code).0).collect();
    let (mut back, t) = player(&r, &code, Some(token.clone()));
    assert_eq!(t, token);
    room(&mut back, |m| {
        matches!(m,ServerMsg::Watchers(n) if n.len()==8).then_some(())
    });
    ping(&mut players[0]);
    ping(&mut asked[0]);
}

#[test]
#[ignore = "input echo on a quiet host"]
fn live_input_echo_with_zero_and_eight_watchers() {
    let rt = runtime();
    for n in [0, 8, 8, 0] {
        let r = start(&rt, "trial");
        let (code, mut players, _, ticket) = live_trial(&r);
        let key = WatchKey([73; 16]);
        let mut body = ticket.0.to_vec();
        body.extend(key.0);
        assert_eq!(registration::post(r.internal_addr, &code.0, &body), 202);
        let mut viewers: Vec<_> = (1..=n).map(|i| watcher(&r, &code, &key, i)).collect();
        let mut times = vec![];
        for aim in 1..=300 {
            let start = Instant::now();
            for (i, p) in players.iter_mut().enumerate() {
                p.send(&encode(&ClientMsg::LiveInput {
                    seat: SeatId(i as u8),
                    frames: Frames::encode(&[TickInput {
                        aim,
                        ..Default::default()
                    }]),
                }))
                .unwrap();
            }
            for p in &mut players {
                room(p, |m| {
                    matches!(m,ServerMsg::Log{entry:LogEntry::Bundle{inputs,..},..} if inputs[0].decode().any(|t|t.aim==aim)).then_some(())
                });
            }
            if aim > 180 {
                times.push(start.elapsed().as_micros());
            }
            // These viewers never poll the game stream.
            if aim % 60 == 0 {
                for w in &mut viewers {
                    w.send(&encode(&ClientMsg::Ping)).unwrap();
                }
            }
        }
        times.sort_unstable();
        println!(
            "watchers={n} samples={} us median={} p95={} p99={}",
            times.len(),
            times[60],
            times[113],
            times[118]
        );
    }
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

fn new_party(p: &Relay) -> PartyCode {
    relay::parties::parse_revive_json(post(p, "parties").as_bytes())
        .unwrap()
        .0
}
fn member(
    p: &Relay,
    code: &PartyCode,
    token: Option<MemberToken>,
    name: &str,
) -> (WsNative, MemberToken, bool) {
    let mut s = connect(p, &format!("party={}", code.0));
    s.send(&encode(&PartyClientMsg::Hello {
        proto: PARTY_PROTO_VERSION,
        code: code.clone(),
        token,
        secret: None,
        name: name.into(),
    }))
    .unwrap();
    let (token, ready) = wait(&mut s, |bytes| match decode_party_server(bytes).unwrap() {
        PartyServerMsg::Welcome { token, state, .. } => Some((token, state.watchable)),
        _ => None,
    });
    (s, token, ready)
}
fn offer(s: &mut WsNative, room: &RoomCode, ticket: WatchTicket) {
    s.send(&encode(&PartyClientMsg::AnnounceActivity {
        kind: ActivityKind::Game,
        room: room.clone(),
        replacing: None,
    }))
    .unwrap();
    s.send(&encode(&PartyClientMsg::OfferWatch {
        room: room.clone(),
        ticket,
    }))
    .unwrap();
    s.send(&encode(&PartyClientMsg::Ping)).unwrap();
    wait(s, |bytes| {
        matches!(decode_party_server(bytes).unwrap(), PartyServerMsg::Pong).then_some(())
    });
}
fn ready(s: &mut WsNative) {
    wait(s, |bytes| {
        matches!(decode_party_server(bytes).unwrap(),PartyServerMsg::State(state) if state.watchable).then_some(())
    });
}
fn sign(s: &mut WsNative, code: &RoomCode, nonce: [u8; 16]) -> ClientMsg {
    s.send(&encode(&PartyClientMsg::SignWatch {
        room: code.clone(),
        nonce,
    }))
    .unwrap();
    wait(s, |bytes| match decode_party_server(bytes).unwrap() {
        PartyServerMsg::WatchProof {
            member,
            name,
            mac,
            nonce: n,
            room,
        } if n == nonce && room == *code => Some(ClientMsg::WatchProof { member, name, mac }),
        _ => None,
    })
}
fn view(r: &Relay, s: &mut WsNative, code: &RoomCode) -> WsNative {
    let (mut w, n) = ask(r, code);
    let ClientMsg::WatchProof { member, name, mac } = sign(s, code, n) else {
        unreachable!()
    };
    admit(&mut w, member, name, mac);
    w
}
fn drain(rt: &tokio::runtime::Runtime, r: &Relay) {
    r.set_handoff_deadline_ms(0);
    r.drain();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_secs(6), r.drained())
            .await
            .unwrap()
    });
}

#[test]
fn both_servers_move_and_a_watcher_returns() {
    let rt = runtime();
    let dest = start(&rt, "destination");
    let src = start_with(
        &rt,
        "origin",
        Siblings::Static(vec![dest.internal_addr.to_string()]),
    );
    let (code, _a, _b, token, ticket) = game(&src);
    let group = new_party(&src);
    let (mut host, _, _) = member(&src, &group, None, "Ada");
    let (mut friend, credential, _) = member(&src, &group, None, "Mara");
    offer(&mut host, &code, ticket);
    ready(&mut friend);
    let mut old = view(&src, &mut friend, &code);
    ping(&mut old);
    drain(&rt, &src);
    let (mut returned, _) = player(&dest, &code, Some(token));
    let (mut friend, _, available) = member(&dest, &group, Some(credential), "Mara");
    assert!(available);
    let mut viewer = view(&dest, &mut friend, &code);
    ping(&mut viewer);
    room(&mut returned, |m| {
        matches!(m,ServerMsg::Watchers(n) if n==["Mara"]).then_some(())
    });
}

#[test]
fn the_room_moves_while_the_party_waits() {
    for move_party in [false, true] {
        let rt = runtime();
        let dest = start(&rt, "destination");
        let siblings = Siblings::Static(vec![dest.internal_addr.to_string()]);
        let src = start_with(&rt, "source", siblings.clone());
        let p = start_with(&rt, "party", siblings);
        let (code, _a, _b, token, ticket) = game(&src);
        let party = new_party(&p);
        let (mut host, credential, _) = member(&p, &party, None, "Ada");
        offer(&mut host, &code, ticket);
        if move_party {
            drain(&rt, &p);
            let (back, _, available) = member(&dest, &party, Some(credential), "Ada");
            assert!(!available);
            host = back;
        }
        drain(&rt, &src);
        let (_back, _) = player(&dest, &code, Some(token));
        ready(&mut host);
        let mut viewer = view(&dest, &mut host, &code);
        ping(&mut viewer);
    }
}

#[test]
fn four_friends_who_start_at_once_are_still_there_after_five_minutes() {
    let rt = runtime();
    let r = start(&rt, "room");
    let p = start_with(
        &rt,
        "party",
        Siblings::Static(vec![r.internal_addr.to_string()]),
    );
    let (code, mut a, mut b, _, ticket) = game(&r);
    let party = new_party(&p);
    let (mut host, _, _) = member(&p, &party, None, "Ada");
    let mut friends: Vec<_> = (0..4)
        .map(|i| member(&p, &party, None, &format!("Mara{i}")).0)
        .collect();
    let start = Instant::now();
    offer(&mut host, &code, ticket);
    ready(&mut friends[0]);
    let mut viewers: Vec<_> = friends.iter_mut().map(|f| view(&r, f, &code)).collect();
    assert!(start.elapsed() < Duration::from_secs(2));
    for step in 1..=60 {
        p.advance_party_for_test(5000);
        r.advance_rooms_for_test(5000);
        ping(&mut a);
        ping(&mut b);
        host.send(&encode(&PartyClientMsg::Ping)).unwrap();
        wait(&mut host, |b| {
            matches!(decode_party_server(b).unwrap(), PartyServerMsg::Pong).then_some(())
        });
        for (f, v) in friends.iter_mut().zip(&mut viewers) {
            f.send(&encode(&PartyClientMsg::Ping)).unwrap();
            wait(f, |b| {
                matches!(decode_party_server(b).unwrap(), PartyServerMsg::Pong).then_some(())
            });
            v.send(&encode(&ClientMsg::Ping)).unwrap();
            if step % 12 == 0 {
                let n = room(v, |m| match m {
                    ServerMsg::WatchChallenge { nonce } => Some(nonce),
                    _ => None,
                });
                v.send(&encode(&sign(f, &code, n))).unwrap();
            }
            room(v, |m| matches!(m, ServerMsg::Pong).then_some(()));
        }
    }
    for v in &mut viewers {
        ping(v);
    }
}

#[test]
fn a_kicked_creator_cannot_admit_anyone() {
    let rt = runtime();
    let r = start(&rt, "room");
    let (code, mut a, _b, _, ticket) = game(&r);
    let party = new_party(&r);
    let (mut creator, _, _) = member(&r, &party, None, "Ada");
    let (mut friend, _, _) = member(&r, &party, None, "Mara");
    offer(&mut creator, &code, ticket.clone());
    ready(&mut friend);
    let mut w = view(&r, &mut friend, &code);
    creator
        .send(&encode(&PartyClientMsg::TransferLeader(MemberId(2))))
        .unwrap();
    wait(&mut friend, |b| {
        matches!(decode_party_server(b).unwrap(),PartyServerMsg::State(s) if s.leader==MemberId(2))
            .then_some(())
    });
    friend
        .send(&encode(&PartyClientMsg::Kick(MemberId(1))))
        .unwrap();
    wait(&mut creator, |b| {
        matches!(decode_party_server(b).unwrap(), PartyServerMsg::Kicked).then_some(())
    });
    for id in [2, 9] {
        let (mut attempt, nonce) = ask(&r, &code);
        let member = MemberId(id);
        let mac = WatchKey(ticket.0)
            .sign(&code, nonce, member, "Mara")
            .unwrap();
        attempt
            .send(&encode(&ClientMsg::WatchProof {
                member,
                name: "Mara".into(),
                mac,
            }))
            .unwrap();
        room(&mut attempt, |m| {
            matches!(
                m,
                ServerMsg::Error {
                    code: ErrorCode::CannotWatch
                }
            )
            .then_some(())
        });
        ping(&mut w);
    }
    ping(&mut a);
}

#[test]
fn a_silent_room_server_does_not_delay_the_party() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let rt = runtime();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let peer = rt.spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") && head.len() < 2048 {
                let Ok(b) = s.read_u8().await else {
                    break;
                };
                head.push(b);
            }
            if head.starts_with(b"GET /internal/owns?room=") {
                let _ = s
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 6\r\n\r\nremote",
                    )
                    .await;
            } else if head.starts_with(b"POST /internal/watch-key?") {
                let _ = tx.try_send(());
                tokio::time::sleep(Duration::from_secs(3)).await;
                drop(s);
            } else {
                let _ = s
                    .write_all(
                        b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
                    )
                    .await;
            }
        }
    });
    let p = start_with(&rt, "party", Siblings::Static(vec![addr.to_string()]));
    let party = new_party(&p);
    let (mut host, _, _) = member(&p, &party, None, "Ada");
    offer(&mut host, &RoomCode("ABC123".into()), WatchTicket([7; 16]));
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    let t = Instant::now();
    host.send(&encode(&PartyClientMsg::Ping)).unwrap();
    wait(&mut host, |b| {
        matches!(decode_party_server(b).unwrap(), PartyServerMsg::Pong).then_some(())
    });
    assert!(t.elapsed() < Duration::from_secs(1));
    peer.abort();
}
