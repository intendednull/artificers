//! Real sockets from several addresses, as the proxy in front would name them.
use proto::*;
use relay::siblings::Siblings;
use relay::{Config, Relay};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use tokio::time::timeout;

const S: fn(u64) -> Duration = Duration::from_secs;

async fn relay() -> Relay {
    let r = Relay::start(Config {
        addr: "127.0.0.1:0".into(),
        internal_addr: "127.0.0.1:0".into(),
        static_dir: std::env::temp_dir().join("room-addresses-empty"),
        machine_id: "m-a".into(),
        siblings: Siblings::None,
        max_rooms: 300,
    })
    .await
    .unwrap();
    r.set_trust_fly_client_ip(true);
    r
}
async fn tcp(addr: SocketAddr, small: bool) -> TcpStream {
    let s = TcpSocket::new_v4().unwrap();
    if small {
        s.set_recv_buffer_size(4096).unwrap();
    }
    s.connect(addr).await.unwrap()
}
async fn new_room(addr: SocketAddr, ip: &str) -> String {
    let mut s = tcp(addr, false).await;
    let head = format!(
        "POST /api/rooms HTTP/1.1\r\nHost: x\r\nFly-Client-IP: {ip}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    );
    s.write_all(head.as_bytes()).await.unwrap();
    let mut text = String::new();
    s.read_to_string(&mut text).await.unwrap();
    text.split("\"room\":\"")
        .nth(1)
        .unwrap_or_else(|| panic!("{text}"))[..6]
        .into()
}
struct Peer(TcpStream);
/// `None` when the server refuses the upgrade.
async fn open(addr: SocketAddr, ip: &str, room: &str, small: bool) -> Option<Peer> {
    let mut s = tcp(addr, small).await;
    let head = format!(
        "GET /ws?room={room} HTTP/1.1\r\nHost: x\r\nFly-Client-IP: {ip}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
    );
    s.write_all(head.as_bytes()).await.ok()?;
    let mut got = Vec::new();
    while !got.ends_with(b"\r\n\r\n") {
        got.push(s.read_u8().await.ok()?);
    }
    got.starts_with(b"HTTP/1.1 101").then_some(Peer(s))
}
impl Peer {
    async fn say(&mut self, m: &ClientMsg) -> bool {
        let body = encode(m);
        let mut f = vec![0x82];
        if body.len() < 126 {
            f.push(0x80 | body.len() as u8);
        } else {
            f.push(0x80 | 126);
            f.extend((body.len() as u16).to_be_bytes());
        }
        f.extend([0; 4]);
        f.extend(&body);
        self.0.write_all(&f).await.is_ok()
    }
    /// The next message, `None` when the connection is over.
    async fn hear(&mut self) -> Option<ServerMsg> {
        loop {
            let head = self.0.read_u16().await.ok()?;
            let len = match head & 127 {
                126 => usize::from(self.0.read_u16().await.ok()?),
                127 => self.0.read_u64().await.ok()? as usize,
                n => usize::from(n),
            };
            let mut body = vec![0; len];
            self.0.read_exact(&mut body).await.ok()?;
            match (head >> 8) & 15 {
                2 => return Some(decode_server(&body).unwrap()),
                8 => return None,
                _ => {}
            }
        }
    }
    async fn until(&mut self, what: &str, f: impl Fn(&ServerMsg) -> bool) -> ServerMsg {
        timeout(S(10), async {
            loop {
                let m = self
                    .hear()
                    .await
                    .unwrap_or_else(|| panic!("closed before {what}"));
                if f(&m) {
                    return m;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no {what}"))
    }
}
fn hello(room: &str, role: Role, token: Option<SeatToken>) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: RoomCode(room.into()),
        token,
        name: "Ada".into(),
        role,
        resume_seq: None,
    }
}
async fn player(
    addr: SocketAddr,
    ip: &str,
    room: &str,
    token: Option<SeatToken>,
) -> (Peer, SeatToken) {
    let mut p = open(addr, ip, room, false).await.unwrap();
    p.say(&hello(room, Role::Player, token)).await;
    let ServerMsg::Welcome { token, .. } = p
        .until("welcome", |m| matches!(m, ServerMsg::Welcome { .. }))
        .await
    else {
        unreachable!()
    };
    (p, token.unwrap())
}
async fn upload(p: &mut Peer, fill: u8, len: usize) {
    let bytes: Vec<u8> = (0..len).map(|i| fill ^ (i as u8)).collect();
    let hash = BlobHash::of(&bytes);
    for (i, piece) in bytes.chunks(60 * 1024).enumerate() {
        let offset = (i * 60 * 1024) as u32;
        p.say(&ClientMsg::Blob {
            hash,
            offset,
            bytes: piece.to_vec(),
        })
        .await;
    }
    p.say(&ClientMsg::Ping).await;
    p.until("pong", |m| matches!(m, ServerMsg::Pong)).await;
}

/// One household, by its old and its new kind of address, takes all it can get. The others go on.
#[test]
fn others_play_on_while_one_household_takes_all_it_can() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let r = relay().await;
        let addr = r.addr;
        let room = new_room(addr, "203.0.113.7").await;
        let (mut a, _) = player(addr, "203.0.113.7", &room, None).await;
        let (mut b, _) = player(addr, "203.0.113.8", &room, None).await;
        upload(&mut a, 3, 200 * 1024).await;
        b.until("file", |m| matches!(m, ServerMsg::Blob { .. }))
            .await;

        let mut hosts = Vec::new();
        let mut held = Vec::new();
        for ip in [
            "192.0.2.1",
            "2001:db8::1",
            "2001:db8:0:1::1",
            "2001:db8:0:2::1",
        ] {
            for k in 0..6u8 {
                let code = new_room(addr, ip).await;
                let (mut h, _) = player(addr, ip, &code, None).await;
                for f in 0..2 {
                    upload(&mut h, k * 8 + f + 1, 1 << 20).await;
                }
                for _ in 0..4 {
                    if let Some(mut s) = open(addr, ip, &code, true).await {
                        s.say(&hello(&code, Role::Player, None)).await;
                        held.push(s);
                    }
                }
                hosts.push(h);
                for p in [&mut a, &mut b] {
                    p.say(&ClientMsg::Ping).await;
                }
            }
        }
        assert!(held.len() > 60, "{}", held.len());
        let end = Instant::now() + S(15);
        let mut joined = 0;
        while Instant::now() < end {
            for p in [&mut a, &mut b] {
                assert!(p.say(&ClientMsg::Ping).await);
                p.until("pong", |m| matches!(m, ServerMsg::Pong)).await;
            }
            // Somebody new gets the whole file.
            let mut c = open(addr, "203.0.113.9", &room, false).await.unwrap();
            c.say(&hello(&room, Role::Player, None)).await;
            let mut size = 0;
            while size < 200 * 1024 {
                if let ServerMsg::Blob { bytes, .. } = c
                    .until("the new one's file", |m| {
                        matches!(m, ServerMsg::Blob { .. })
                    })
                    .await
                {
                    size += bytes.len();
                }
            }
            c.say(&ClientMsg::LeaveSeat(SeatId(2))).await;
            joined += 1;
            drop(c);
            for p in held.iter_mut().chain(&mut hosts) {
                p.say(&ClientMsg::Ping).await;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        println!("held {}, joined {joined}", held.len());
        assert!(joined > 10);
    });
}

#[path = "common/registration.rs"]
mod registration;

async fn challenge(s: &mut Peer, code: &str) -> [u8; 16] {
    assert!(
        s.say(&ClientMsg::Watch {
            proto: PROTO_VERSION,
            sim_id: 1,
            room: RoomCode(code.into()),
            resume_seq: None
        })
        .await
    );
    let ServerMsg::WatchChallenge { nonce } = s
        .until("challenge", |m| {
            matches!(m, ServerMsg::WatchChallenge { .. })
        })
        .await
    else {
        unreachable!()
    };
    nonce
}

async fn prove(s: &mut Peer, code: &str, nonce: [u8; 16], key: &WatchKey, id: u16) {
    let member = MemberId(id);
    let name = format!("Friend {id}");
    let mac = key
        .sign(&RoomCode(code.into()), nonce, member, &name)
        .unwrap();
    assert!(s.say(&ClientMsg::WatchProof { member, name, mac }).await);
    s.until("viewer welcome", |m| {
        matches!(
            m,
            ServerMsg::Welcome {
                seat: None,
                token: None,
                ..
            }
        )
    })
    .await;
}

#[test]
fn a_returning_player_gets_in_whatever_else_connects() {
    for groups in [1, 4] {
        arrival(false, groups);
    }
}
#[test]
fn a_friend_gets_in_whatever_else_connects() {
    for groups in [1, 4] {
        arrival(true, groups);
    }
}

fn arrival(watching: bool, groups: u8) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let r = relay().await;
        let addr = r.addr;
        let room = new_room(addr, "203.0.113.7").await;
        let (mut a, token) = player(addr, "203.0.113.7", &room, None).await;
        let (mut b, _) = player(addr, "203.0.113.8", &room, None).await;
        let level = BlobHash(17);
        a.say(&ClientMsg::Lobby(LobbyOp::SetLevel(level))).await;
        b.until(
            "map",
            |m| matches!(m,ServerMsg::LobbyState(l) if l.level==Some(level)),
        )
        .await;
        for s in [&mut a, &mut b] {
            for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
                s.say(&ClientMsg::Lobby(op)).await;
            }
        }
        a.until(
            "ready",
            |m| matches!(m,ServerMsg::LobbyState(l) if l.seats.iter().all(|s|s.ready)),
        )
        .await;
        a.say(&ClientMsg::Lobby(LobbyOp::Start)).await;
        a.until("started", |m| matches!(m, ServerMsg::Log { .. }))
            .await;
        a.say(&ClientMsg::WantWatchTicket).await;
        let ServerMsg::WatchTicket(ticket) = a
            .until("ticket", |m| matches!(m, ServerMsg::WatchTicket(_)))
            .await
        else {
            unreachable!()
        };
        let key = registration::install(r.internal_addr, &room, &ticket);
        let mut friends = Vec::new();
        for id in 1..=if watching { 7 } else { 8 } {
            let mut s = open(addr, "203.0.113.12", &room, false).await.unwrap();
            let nonce = challenge(&mut s, &room).await;
            prove(&mut s, &room, nonce, &key, id).await;
            friends.push(s);
        }
        if !watching {
            drop(a);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let opened = Arc::new(AtomicU32::new(0));
        for index in 0..60u8 {
            let (stop, opened, room) = (stop.clone(), opened.clone(), room.clone());
            tokio::spawn(async move {
                let ip = format!("192.0.2.{}", 1 + index % groups);
                while !stop.load(Ordering::Relaxed) {
                    if let Some(mut s) = open(addr, &ip, &room, false).await {
                        opened.fetch_add(1, Ordering::Relaxed);
                        if (index / groups).is_multiple_of(2) {
                            s.say(&ClientMsg::Watch {
                                proto: PROTO_VERSION,
                                sim_id: 1,
                                room: RoomCode(room.clone()),
                                resume_seq: None,
                            })
                            .await;
                            let _ = timeout(S(1), s.hear()).await;
                        }
                        let _ = timeout(S(5), s.hear()).await;
                    }
                }
            });
        }
        tokio::time::sleep(S(1)).await;
        for _ in 0..5 {
            let mut p = open(addr, "203.0.113.7", &room, false).await.unwrap();
            if watching {
                let nonce = challenge(&mut p, &room).await;
                tokio::time::sleep(Duration::from_millis(300)).await;
                prove(&mut p, &room, nonce, &key, 8).await;
            } else {
                tokio::time::sleep(Duration::from_millis(300)).await;
                p.say(&hello(&room, Role::Player, Some(token.clone())))
                    .await;
                p.until("welcome", |m| {
                    matches!(m, ServerMsg::Welcome { seat: Some(_), .. })
                })
                .await;
            }
            assert!(b.say(&ClientMsg::Ping).await);
            b.until("pong", |m| matches!(m, ServerMsg::Pong)).await;
        }
        stop.store(true, Ordering::Relaxed);
        assert!(opened.load(Ordering::Relaxed) > 200);
    });
}
#[cfg(target_os = "linux")]
#[test]
fn room_share_idle_connections() {
    fn resident() -> usize {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        status
            .lines()
            .find(|l| l.starts_with("VmRSS:"))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap()
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let r = relay().await;
        let mut codes = Vec::new();
        for i in 1..=75 {
            codes.push(new_room(r.addr, &format!("192.0.2.{i}")).await);
        }
        let before = resident();
        let mut peers = Vec::new();
        for (i, code) in codes.iter().enumerate() {
            for _ in 0..20 {
                peers.push(
                    open(r.addr, &format!("192.0.2.{}", i + 1), code, false)
                        .await
                        .unwrap(),
                );
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(r.sockets(), 1500);
        let after = resident();
        eprintln!(
            "idle resident KiB before={before} after={after} additional={}",
            after.saturating_sub(before)
        );
        drop(peers);
    });
}
