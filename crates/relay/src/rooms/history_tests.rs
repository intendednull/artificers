//! What a room keeps of a long real-time match, in memory and in a transfer.
use super::history_origin;
use proto::history::{ADDRESS_BYTES, Origin, Pool, SERVER_BYTES};
use proto::*;

fn trial(pool: &Pool, source: Option<Origin>, seats: u16, moving: bool, duration: u64) -> RoomCore {
    let code = RoomCode("ABC123".into());
    let mut cfg = RoomConfig::new(code.clone(), RoomKind::Relay);
    cfg.away_grace_ms = u64::MAX / 4;
    let mut r = RoomCore::new(cfg);
    r.account_history(pool.clone(), source);
    for i in 1..=seats {
        let hello = ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: 1,
            room: code.clone(),
            role: Role::Player,
            name: "Ada".into(),
            token: None,
            resume_seq: None,
        };
        r.handle(0, ConnId(i), hello, [i as u8; 16]);
    }
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::Live;
    let level = BlobHash(9);
    for op in [LobbyOp::SetConfig(config), LobbyOp::SetLevel(level)] {
        r.handle(0, ConnId(1), ClientMsg::Lobby(op), [0; 16]);
    }
    for i in 1..=seats {
        for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
            r.handle(5_000, ConnId(i), ClientMsg::Lobby(op), [0; 16]);
        }
    }
    r.handle(5_000, ConnId(1), ClientMsg::Lobby(LobbyOp::Start), [0; 16]);
    assert!(r.is_live());
    for t in (0..duration).step_by(33).chain([duration]) {
        let now = 5_000 + t;
        for i in 1..=seats {
            if t % 990 == 0 {
                r.handle(now, ConnId(i), ClientMsg::Ping, [0; 16]);
            }
            if moving {
                let f = |a: u64| TickInput {
                    aim: ((t + a) % 900) as _,
                    ..Default::default()
                };
                let frames = Frames::encode(&[f(0), f(1)]);
                r.handle(
                    now,
                    ConnId(i),
                    ClientMsg::LiveInput {
                        seat: SeatId(i as u8 - 1),
                        frames,
                    },
                    [0; 16],
                );
            }
        }
        r.tick(now);
    }

    r
}

fn owner(n: u8) -> Option<Origin> {
    Some(history_origin(std::net::Ipv4Addr::new(192, 0, 2, n).into()))
}

fn imported(data: &[u8], pool: &Pool, origin: Option<Origin>) -> RoomCore {
    let cfg = RoomConfig::new(RoomCode("ABC123".into()), RoomKind::Relay);
    let mut r = RoomCore::import(cfg, data, 200_000).unwrap();
    r.account_history(pool.clone(), origin);
    r
}

#[test]
fn history_for_many_rooms_and_a_neighbour() {
    let pool = Pool::default();
    let neighbour = trial(&pool, owner(2), 6, true, 180_000);
    let saved = neighbour.export(185_000);
    let full = neighbour.history_bytes();
    eprintln!(
        "full six-seat trial: {full} bytes, {} per address, {} per server",
        ADDRESS_BYTES / full,
        SERVER_BYTES / full
    );
    assert_eq!(neighbour.live_ring_len(), LIVE_LOG_RING_BUNDLES + 1);
    let mut group = vec![];
    for _ in 0..48 {
        group.push(trial(&pool, owner(1), 6, true, 180_000));
        assert!(pool.bytes() <= full + ADDRESS_BYTES);
    }
    assert_eq!(pool.bytes(), ADDRESS_BYTES + full);
    assert_eq!(saved, neighbour.export(185_000));
    assert!(group.iter().all(|r| r.is_live()
        && r.live_ring_len() > 0
        && r.live_ring_len() < LIVE_LOG_RING_BUNDLES));
    drop(group);
    assert_eq!(pool.bytes(), full);
    drop(neighbour);
    assert_eq!(pool.bytes(), 0);
}

#[test]
fn history_is_shared_by_ipv6_prefix() {
    let pool = Pool::default();
    let data = trial(&Pool::default(), None, 6, true, 180_001).export(185_000);
    let mut rooms = Vec::new();
    for i in 1..=16 {
        let addr = std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, i, 0, 0, 0, 1);
        rooms.push(imported(&data, &pool, Some(history_origin(addr.into()))));
    }
    assert_eq!(pool.bytes(), ADDRESS_BYTES);
    let outside = std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 256, 0, 0, 0, 1);
    rooms.push(imported(&data, &pool, Some(history_origin(outside.into()))));
    assert!(pool.bytes() > ADDRESS_BYTES);
    assert_eq!(
        rooms.last().unwrap().live_ring_len(),
        LIVE_LOG_RING_BUNDLES + 1
    );
}

/// Builds a live room with a 32 KiB map floor and 180 s of six-seat moving history,
/// ready to export and adopt into a relay's shared history pool.
pub(crate) fn live_room_with_map(code: &str, seed: u32, map_bytes: usize) -> RoomCore {
    let mut cfg = RoomConfig::new(RoomCode(code.into()), RoomKind::Relay);
    cfg.away_grace_ms = u64::MAX / 4;
    let mut r = RoomCore::new(cfg);
    for i in 1..=6u16 {
        let hello = ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: 1,
            room: RoomCode(code.into()),
            role: Role::Player,
            name: "Ada".into(),
            token: None,
            resume_seq: None,
        };
        r.handle(0, ConnId(i), hello, [i as u8; 16]);
    }
    let mut bytes = vec![7u8; map_bytes];
    bytes[..4].copy_from_slice(&seed.to_le_bytes());
    let level = BlobHash::of(&bytes);
    for (n, part) in bytes.chunks(proto::room::BLOB_CHUNK).enumerate() {
        r.handle(
            0,
            ConnId(1),
            ClientMsg::Blob {
                hash: level,
                offset: (n * proto::room::BLOB_CHUNK) as u32,
                bytes: part.to_vec(),
            },
            [1; 16],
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
            let frames = Frames::encode(&[f(0), f(1)]);
            r.handle(
                now,
                ConnId(i),
                ClientMsg::LiveInput {
                    seat: SeatId(i as u8 - 1),
                    frames,
                },
                [0; 16],
            );
        }
        r.tick(now);
    }
    assert_eq!(r.file_bytes(), map_bytes);
    r
}

/// Exercise the same admission path used after a move, including the last partial page.
pub(crate) fn full_pool(pool: &Pool) -> Vec<RoomCore> {
    let saved = trial(&Pool::default(), None, 6, true, 180_001).export(185_000);
    let mut rooms = Vec::new();
    for _ in 0..48 {
        rooms.push(imported(&saved, pool, None));
        assert!(pool.bytes() <= SERVER_BYTES);
    }
    assert_eq!(pool.bytes(), SERVER_BYTES);
    rooms
}

#[test]
fn adopted_live_rooms_attach_history_before_returning() {
    use super::{Clock, Entropy, Rooms};
    use crate::siblings::Siblings;

    let rooms = Rooms::start(
        Entropy::open().unwrap(),
        Clock::new(),
        Siblings::None,
        "m-hist".into(),
    )
    .unwrap();
    let template = live_room_with_map("ABC123", 1, crate::shares::ROOM_MAP_FLOOR);
    let expected = template.history_bytes();
    assert!(expected > 0);
    let exported = template.export(185_000);

    for i in 0..48usize {
        let code = format!("H{i:05}");
        let room =
            RoomCore::import(rooms.room_config("ABC123".into()), &exported, 200_000).unwrap();
        rooms.adopt(&code, room, 100).unwrap();
        assert!(rooms.history.bytes() > 0);
        assert!(rooms.history.bytes() <= SERVER_BYTES);
        if i == 0 {
            assert_eq!(rooms.history.bytes(), expected);
        }
    }
    assert_eq!(rooms.history.bytes(), SERVER_BYTES);
}

#[test]
fn history_after_a_move() {
    let pool = Pool::default();
    let rooms = full_pool(&pool);
    assert_eq!(
        rooms.iter().map(RoomCore::history_bytes).sum::<usize>(),
        SERVER_BYTES
    );
    assert!(rooms.iter().all(|r| r.live_ring_len() > 0));
    drop(rooms);
    assert_eq!(pool.bytes(), 0);
}

#[cfg(target_os = "linux")]
fn kib() -> usize {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    s.lines()
        .find(|l| l.starts_with("VmRSS:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

#[cfg(target_os = "linux")]
fn measure(seats: u16, moving: bool) {
    const ROOMS: usize = 10;
    let pool = Pool::default();
    let before = kib();
    let rooms: Vec<_> = (0..ROOMS)
        .map(|i| trial(&pool, owner(i as u8), seats, moving, 189_981))
        .collect();
    let per = kib().saturating_sub(before) / ROOMS;
    let first = &rooms[0];
    let export = first.export(200_000);
    eprintln!(
        "seats={seats} moving={moving} count={} resident_kib={per} charged={} bytes={} digest={:?}",
        first.live_ring_len(),
        first.history_bytes(),
        export.len(),
        BlobHash::of(&export)
    );
    assert_eq!(first.live_ring_len(), LIVE_LOG_RING_BUNDLES);
    assert!(first.history_bytes() < export.len() * 2);
    assert_eq!(pool.bytes(), first.history_bytes() * ROOMS);
}

#[cfg(target_os = "linux")]
#[test]
fn history_two_idle() {
    measure(2, false);
}
#[cfg(target_os = "linux")]
#[test]
fn history_two_moving() {
    measure(2, true);
}
#[cfg(target_os = "linux")]
#[test]
fn history_six_moving() {
    measure(6, true);
}
