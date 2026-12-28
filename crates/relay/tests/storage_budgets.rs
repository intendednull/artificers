//! Integration tests for independent file, map floor, and late-join snapshot budgets.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use net::{
    BlobStore, MatchFactory, Session, SessionConfig, SessionEvent, SessionState, Transport,
    TransportEvent, TransportKind, WsNative,
};
use proto::room::BLOB_CHUNK;
use proto::testkit::{FakeRules, FakeSim};
use proto::{
    BlobHash, ClientMsg, ConnId, ErrorCode, LevelAck, LobbyOp, LockstepSim, MatchConfig, MatchMode,
    MatchStart, PROTO_VERSION, Role, RoomCode, RoomConfig, RoomCore, RoomKind, ServerMsg,
    decode_server, encode,
};
use relay::siblings::Siblings;
use relay::{Config, Relay};

const SIM_ID: u64 = 1;
const SNAP_MAGIC: [u8; 4] = *b"SBOK";

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-storage-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start_relay(rt: &tokio::runtime::Runtime, tag: &str) -> Relay {
    let relay = rt
        .block_on(Relay::start(Config {
            addr: "127.0.0.1:0".into(),
            internal_addr: "127.0.0.1:0".into(),
            static_dir: static_dir(tag),
            machine_id: format!("m-{tag}"),
            siblings: Siblings::None,
            max_rooms: 100,
        }))
        .unwrap();
    relay.set_trust_fly_client_ip(true);
    relay
}

fn create_room_for_ip(addr: SocketAddr, client_ip: &str) -> String {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "POST /api/rooms HTTP/1.1\r\nHost: {addr}\r\nFly-Client-IP: {client_ip}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let body = String::from_utf8(buf[end + 4..].to_vec()).unwrap();
    let code = body
        .trim_start_matches("{\"room\":\"")
        .trim_end_matches("\"}")
        .to_string();
    assert_eq!(code.len(), 6, "{body}");
    code
}

struct SnapFactory;

impl MatchFactory<FakeSim> for SnapFactory {
    fn check_level(&mut self, _hash: BlobHash, bytes: &[u8]) -> bool {
        !bytes.is_empty()
    }

    fn build(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<FakeSim, String> {
        if blobs.get(start.level).is_none() {
            return Err("missing level".into());
        }
        Ok(FakeSim::from_start(start, FakeRules::default()))
    }

    fn encode_snapshot(&mut self, sim: &FakeSim) -> Option<Vec<u8>> {
        let mut raw = Vec::with_capacity(64);
        raw.extend_from_slice(&SNAP_MAGIC);
        raw.extend_from_slice(&sim.snapshot());
        Some(raw)
    }

    fn restore_snapshot(&mut self, compressed: &[u8]) -> Result<FakeSim, String> {
        if compressed.len() < 4 || compressed[..4] != SNAP_MAGIC {
            return Err("bad snapshot header".into());
        }
        FakeSim::restore(&compressed[4..])
    }
}

fn connect_raw(addr: SocketAddr, room: &str, name: &str) -> WsNative {
    let mut ws = WsNative::connect(&format!("ws://{addr}/ws?room={room}"));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match ws.poll() {
            Some(TransportEvent::Open) => break,
            Some(TransportEvent::Closed(why)) => panic!("closed before open: {why:?}"),
            _ => {
                assert!(Instant::now() < deadline, "ws open timeout");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
    ws.send(&encode(&ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: SIM_ID,
        room: RoomCode(room.into()),
        token: None,
        name: name.into(),
        role: Role::Player,
        resume_seq: None,
    }))
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match ws.poll() {
            Some(TransportEvent::Message(b)) => {
                if matches!(decode_server(&b), Ok(ServerMsg::Welcome { .. })) {
                    return ws;
                }
            }
            Some(TransportEvent::Closed(why)) => panic!("closed before welcome: {why:?}"),
            _ => {
                assert!(Instant::now() < deadline, "welcome timeout");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

/// Uploads one blob on `ws` and fences with `Ping`/`Pong`. Returns `Ok(())` if accepted,
/// or `Err(code)` if the room answered with an error.
fn upload_blob_fenced(ws: &mut WsNative, bytes: &[u8]) -> Result<(), ErrorCode> {
    let hash = BlobHash::of(bytes);
    let mut offset = 0u32;
    for chunk in bytes.chunks(BLOB_CHUNK) {
        ws.send(&encode(&ClientMsg::Blob {
            hash,
            offset,
            bytes: chunk.to_vec(),
        }))
        .unwrap();
        offset += chunk.len() as u32;
    }
    ws.send(&encode(&ClientMsg::Ping)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut err = None;
    loop {
        match ws.poll() {
            Some(TransportEvent::Message(b)) => match decode_server(&b).unwrap() {
                ServerMsg::Error { code } => err = Some(code),
                ServerMsg::Pong => {
                    return match err {
                        Some(code) => Err(code),
                        None => Ok(()),
                    };
                }
                _ => {}
            },
            Some(TransportEvent::Closed(why)) => panic!("closed during upload: {why:?}"),
            _ => {
                assert!(Instant::now() < deadline, "upload pong timeout");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

fn adopt_room(internal_addr: SocketAddr, code: &str, body: &[u8]) -> u16 {
    let mut s = TcpStream::connect(internal_addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let head = format!(
        "POST /internal/adopt?room={code} HTTP/1.1\r\nHost: {internal_addr}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).unwrap();
    s.write_all(body).unwrap();
    let mut resp = Vec::new();
    let _ = s.read_to_end(&mut resp);
    let line = String::from_utf8_lossy(&resp);
    line.lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0)
}

fn export_room_with_blobs(code: &str, seed: u8, sizes: &[usize]) -> Vec<u8> {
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
    for (idx, &len) in sizes.iter().enumerate() {
        let mut bytes = vec![seed.wrapping_mul(17).wrapping_add(idx as u8); len];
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

fn fill_shared_file_budget(internal_addr: SocketAddr) {
    let mut hit_limit = false;
    for room_idx in 0..8u8 {
        let code = format!("F{room_idx:05}");
        let body = export_room_with_blobs(&code, room_idx, &[1 << 20; 8]);
        let status = adopt_room(internal_addr, &code, &body);
        if status == 503 {
            // Fill any remaining shared pool below 8 MiB down to < 16 KiB.
            for (step_idx, (size, max_tries)) in [
                (1 << 20, 8u8),
                (512 << 10, 4),
                (256 << 10, 4),
                (128 << 10, 8),
                (64 << 10, 2),
                (32 << 10, 2),
                (16 << 10, 2),
            ]
            .into_iter()
            .enumerate()
            {
                for sub in 0..max_tries {
                    let sub_code = format!("S{step_idx}{sub:04}");
                    let sub_body = export_room_with_blobs(
                        &sub_code,
                        100 + (step_idx as u8) * 16 + sub,
                        &[size],
                    );
                    if adopt_room(internal_addr, &sub_code, &sub_body) != 200 {
                        break;
                    }
                }
            }
            hit_limit = true;
            break;
        }
        assert_eq!(status, 200, "unexpected adopt status {status} for {code}");
    }
    assert!(hit_limit, "shared file budget should reach capacity");
}

fn make_session(
    addr: SocketAddr,
    room: &str,
    name: &str,
    token: Option<proto::SeatToken>,
) -> Session<WsNative, FakeSim, SnapFactory> {
    let mut cfg = SessionConfig::new(
        RoomCode(room.into()),
        name,
        Role::Player,
        SIM_ID,
        TransportKind::Relay,
    );
    cfg.token = token;
    let url = format!("ws://{addr}/ws?room={room}");
    Session::new(cfg, Box::new(move || WsNative::connect(&url)), SnapFactory)
}

fn pump_until(
    t0: Instant,
    sessions: &mut [&mut Session<WsNative, FakeSim, SnapFactory>],
    timeout: Duration,
    mut done: impl FnMut(&mut [&mut Session<WsNative, FakeSim, SnapFactory>]) -> bool,
) {
    let deadline = Instant::now() + timeout;
    loop {
        let now = t0.elapsed().as_millis() as u64;
        for s in sessions.iter_mut() {
            s.pump(now);
            if let Some(ls) = s.lockstep_mut() {
                ls.advance(256, &mut Vec::new());
            }
            s.flush();
        }
        if done(sessions) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for condition");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn live_reconnect_succeeds_when_shared_files_are_full() {
    let rt = runtime();
    let relay = start_relay(&rt, "live-full");
    // Require donor snapshots after 6 live ticks so a late/reloading Lab player uses snapshot sync.
    relay.set_live_timings(6, 2_000, 10_000, 30_000);
    let addr = relay.addr;
    let t0 = Instant::now();

    let live_code = create_room_for_ip(addr, "192.0.2.1");
    let mut p1 = make_session(addr, &live_code, "Ada", None);
    let mut p2 = make_session(addr, &live_code, "Bo", None);

    pump_until(t0, &mut [&mut p1, &mut p2], Duration::from_secs(5), |ss| {
        ss[0].state() == &SessionState::Lobby
            && ss[1].state() == &SessionState::Lobby
            && ss[0].lobby().is_some_and(|l| l.seats.len() == 2)
    });

    let live_map = vec![0x2A; 16 << 10];
    let live_hash = p1.set_level(live_map).unwrap();
    p1.lobby_op(LobbyOp::SetConfig(MatchConfig {
        mode: MatchMode::Sandbox,
        ..MatchConfig::duel()
    }))
    .unwrap();

    pump_until(t0, &mut [&mut p1, &mut p2], Duration::from_secs(5), |ss| {
        ss[0].blobs().get(live_hash).is_some()
            && ss[1].blobs().get(live_hash).is_some()
            && ss[0].lobby().is_some_and(|l| {
                l.level == Some(live_hash)
                    && l.seats.iter().all(|s| s.level_ack == LevelAck::Ok)
                    && l.config.mode == MatchMode::Sandbox
            })
    });
    p1.start_open_session().unwrap();

    pump_until(t0, &mut [&mut p1, &mut p2], Duration::from_secs(10), |ss| {
        ss[0]
            .lockstep()
            .is_some_and(|ls| ls.sim().tick_count() >= 20)
            && ss[1]
                .lockstep()
                .is_some_and(|ls| ls.sim().tick_count() >= 20)
    });

    let p2_token = p2.token().cloned().expect("p2 seat token");
    drop(p2);

    pump_until(t0, &mut [&mut p1], Duration::from_secs(5), |ss| {
        ss[0]
            .lockstep()
            .is_some_and(|ls| ls.sim().tick_count() >= 30)
    });

    fill_shared_file_budget(relay.internal_addr);

    let mut p2_back = make_session(addr, &live_code, "Bo", Some(p2_token));
    let mut restored = false;
    pump_until(
        t0,
        &mut [&mut p1, &mut p2_back],
        Duration::from_secs(6),
        |ss| {
            for ev in ss[1].drain_events() {
                if matches!(ev, SessionEvent::SnapshotRestored { .. }) {
                    restored = true;
                }
            }
            restored
                && ss[1]
                    .lockstep()
                    .is_some_and(|ls| ls.sim().tick_count() >= 30)
        },
    );
    assert!(restored, "returning player should restore via snapshot");
}

#[test]
fn new_room_uploads_normal_map_when_shared_files_are_full() {
    let rt = runtime();
    let relay = start_relay(&rt, "map-full");
    let addr = relay.addr;

    fill_shared_file_budget(relay.internal_addr);

    let map_code = create_room_for_ip(addr, "192.0.2.99");
    let mut host = connect_raw(addr, &map_code, "Host");
    let mut guest = connect_raw(addr, &map_code, "Guest");
    let normal_map = vec![0x5C; 32 << 10];
    let normal_hash = BlobHash::of(&normal_map);
    upload_blob_fenced(&mut host, &normal_map)
        .expect("new room should still upload a normal map within its floor");
    host.send(&encode(&ClientMsg::Lobby(LobbyOp::SetLevel(normal_hash))))
        .unwrap();

    let mut received = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match guest.poll() {
            Some(TransportEvent::Message(b)) => {
                if let Ok(ServerMsg::Blob {
                    hash,
                    offset,
                    bytes,
                }) = decode_server(&b)
                    && hash == normal_hash
                {
                    assert_eq!(offset as usize, received.len());
                    received.extend_from_slice(&bytes);
                    if received.len() == normal_map.len() {
                        break;
                    }
                }
            }
            Some(TransportEvent::Closed(why)) => panic!("guest closed: {why:?}"),
            _ => {
                assert!(Instant::now() < deadline, "guest map delivery timeout");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    assert_eq!(BlobHash::of(&received), normal_hash);

    // Uploads beyond the per-room floor are still bounded while shared storage is full.
    let large_extra = vec![0x7E; 128 << 10];
    assert_eq!(
        upload_blob_fenced(&mut host, &large_extra),
        Err(ErrorCode::TooLarge)
    );
}

fn look(what: &str, t: Instant, ss: &[&mut Session<WsNative, FakeSim, SnapFactory>], level: Option<BlobHash>) -> String {
    let mut out = format!("{what} after {:?}", t.elapsed());
    for s in ss {
        out += &format!("\n  state {:?} blob {:?} lobby {:?}", s.state(), level.map(|h| s.blobs().get(h).is_some()), s.lobby());
    }
    out
}

/// The opening of the test above, again and again, each on a fresh relay.
fn openings(tag: &str, rounds: usize) {
    let rt = runtime();
    let (mut slow, mut worst, mut stuck) = (0, [Duration::ZERO; 2], 0);
    for k in 0..rounds {
        let relay = start_relay(&rt, &format!("{tag}-{k}"));
        relay.set_live_timings(6, 2_000, 10_000, 30_000);
        let addr = relay.addr;
        let t0 = Instant::now();
        let code = create_room_for_ip(addr, "192.0.2.1");
        let mut p1 = make_session(addr, &code, "Ada", None);
        let mut p2 = make_session(addr, &code, "Bo", None);
        let mut events: Vec<String> = vec![];
        let mut wait = |ss: &mut [&mut Session<WsNative, FakeSim, SnapFactory>], done: &dyn Fn(&[&mut Session<WsNative, FakeSim, SnapFactory>]) -> bool| -> bool {
            let t = Instant::now();
            loop {
                let now = t0.elapsed().as_millis() as u64;
                for (n, s) in ss.iter_mut().enumerate() {
                    s.pump(now);
                    s.flush();
                    for e in s.drain_events() { if events.len() < 60 { events.push(format!("{now} p{} {}", n + 1, format!("{e:?}").chars().take(160).collect::<String>())); } }
                }
                if done(ss) { return true; }
                if t.elapsed() > Duration::from_secs(20) { return false; }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let a = Instant::now();
        let mut ss = [&mut p1, &mut p2];
        let joined = wait(&mut ss, &|ss| ss[0].state() == &SessionState::Lobby && ss[1].state() == &SessionState::Lobby && ss[0].lobby().is_some_and(|l| l.seats.len() == 2));
        worst[0] = worst[0].max(a.elapsed());
        if a.elapsed() > Duration::from_secs(1) { slow += 1; println!("{tag} {k} {}", look("JOIN slow", a, &ss, None)); }
        if !joined { stuck += 1; println!("{tag} {k} STUCK in join\n{events:#?}"); continue; }
        let hash = ss[0].set_level(vec![0x2A; 16 << 10]).unwrap();
        ss[0].lobby_op(LobbyOp::SetConfig(MatchConfig { mode: MatchMode::Sandbox, ..MatchConfig::duel() })).unwrap();
        let b = Instant::now();
        let ok = wait(&mut ss, &|ss| ss[0].blobs().get(hash).is_some() && ss[1].blobs().get(hash).is_some() && ss[0].lobby().is_some_and(|l| l.level == Some(hash) && l.seats.iter().all(|s| s.level_ack == LevelAck::Ok) && l.config.mode == MatchMode::Sandbox));
        worst[1] = worst[1].max(b.elapsed());
        if b.elapsed() > Duration::from_secs(1) { slow += 1; println!("{tag} {k} {}", look("MAP slow", b, &ss, Some(hash))); }
        if !ok { stuck += 1; println!("{tag} {k} STUCK with the map\n{events:#?}"); }
        if stuck > 2 { break; }
    }
    println!("RESULT {tag}: {rounds} rounds, slow {slow}, stuck {stuck}, longest join {:?}, longest map {:?}", worst[0], worst[1]);
}
#[test]
fn openings_0() { openings("o0", 1500); }
#[test]
fn openings_1() { openings("o1", 1500); }
#[test]
fn openings_2() { openings("o2", 1500); }
#[test]
fn openings_3() { openings("o3", 1500); }
#[test]
fn openings_4() { openings("o4", 1500); }
#[test]
fn openings_5() { openings("o5", 1500); }
#[test]
fn openings_6() { openings("o6", 1500); }
#[test]
fn openings_7() { openings("o7", 1500); }
#[test]
fn openings_8() { openings("o8", 1500); }
#[test]
fn openings_9() { openings("o9", 1500); }
#[test]
fn openings_10() { openings("o10", 1500); }
#[test]
fn openings_11() { openings("o11", 1500); }
#[test]
fn whole_0() { for k in 0..60 { println!("whole 0 {k}"); live_reconnect_succeeds_when_shared_files_are_full(); } }
#[test]
fn whole_1() { for k in 0..60 { println!("whole 1 {k}"); live_reconnect_succeeds_when_shared_files_are_full(); } }
#[test]
fn whole_2() { for k in 0..60 { println!("whole 2 {k}"); live_reconnect_succeeds_when_shared_files_are_full(); } }
#[test]
fn whole_3() { for k in 0..60 { println!("whole 3 {k}"); live_reconnect_succeeds_when_shared_files_are_full(); } }
#[test]
fn whole_4() { for k in 0..60 { println!("whole 4 {k}"); live_reconnect_succeeds_when_shared_files_are_full(); } }
#[test]
fn whole_5() { for k in 0..60 { println!("whole 5 {k}"); live_reconnect_succeeds_when_shared_files_are_full(); } }
#[test]
fn whole_6() { for k in 0..60 { println!("whole 6 {k}"); live_reconnect_succeeds_when_shared_files_are_full(); } }
#[test]
fn whole_7() { for k in 0..60 { println!("whole 7 {k}"); live_reconnect_succeeds_when_shared_files_are_full(); } }
