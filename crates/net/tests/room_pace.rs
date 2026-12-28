//! A room host over transports whose free space the test decides.
use net::{CloseReason, RoomHost, SendError, Transport, TransportEvent};
use proto::*;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

#[derive(Default)]
struct Line {
    inbound: VecDeque<TransportEvent>,
    sent: Vec<Vec<u8>>,
    closed: bool,
    /// Free space that this connection shares with others.
    shared: usize,
}
#[derive(Clone)]
struct Fake(Rc<RefCell<Line>>);
impl Fake {
    fn new(shared: usize) -> Fake {
        Fake(Rc::new(RefCell::new(Line {
            shared,
            ..Line::default()
        })))
    }
    fn say(&self, m: &ClientMsg) {
        self.0
            .borrow_mut()
            .inbound
            .push_back(TransportEvent::Message(encode(m)));
    }
    fn heard(&self) -> Vec<ServerMsg> {
        self.0
            .borrow()
            .sent
            .iter()
            .map(|b| decode_server(b).unwrap())
            .collect()
    }
    fn logs(&self) -> Vec<Seq> {
        self.heard()
            .into_iter()
            .filter_map(|m| match m {
                ServerMsg::Log { seq, .. } => Some(seq),
                _ => None,
            })
            .collect()
    }
    fn closed(&self) -> bool {
        self.0.borrow().closed
    }
    fn share(&self, n: usize) {
        self.0.borrow_mut().shared = n;
    }
}
impl Transport for Fake {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        self.0.borrow_mut().sent.push(bytes.to_vec());
        Ok(())
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        self.0.borrow_mut().inbound.pop_front()
    }
    fn close(&mut self) {
        self.0.borrow_mut().closed = true;
    }
    fn send_spare_capacity(&self) -> usize {
        256
    }
    fn send_spare_bytes(&self) -> usize {
        self.0.borrow().shared.min(512 * 1024)
    }
    fn shared_spare_bytes(&self) -> usize {
        self.0.borrow().shared
    }
}

const MUCH: usize = 40 << 20;
fn code() -> RoomCode {
    RoomCode("ABC234".into())
}
fn hello(token: Option<SeatToken>) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: code(),
        token,
        name: "Ada".into(),
        role: Role::Player,
        resume_seq: None,
    }
}
fn token(f: &Fake) -> SeatToken {
    f.heard()
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::Welcome { token, .. } => token,
            _ => None,
        })
        .unwrap()
}
struct Table {
    host: RoomHost<Fake>,
    tokens: [SeatToken; 2],
    now: u64,
}
/// Two players, a map of some size and a match with `entries` moves. Then both are gone.
fn table(map: usize, entries: u32) -> Table {
    let mut n = 0u8;
    let mut host = RoomHost::new(
        RoomConfig::new(code(), RoomKind::Relay),
        Box::new(move || {
            n = n.wrapping_add(1);
            [n; 16]
        }),
    );
    let players = [Fake::new(MUCH), Fake::new(MUCH)];
    for p in &players {
        host.accept(p.clone()).unwrap();
        p.say(&hello(None));
        host.pump(0);
    }
    let bytes = vec![7u8; map];
    let level = BlobHash::of(&bytes);
    for (i, piece) in bytes.chunks(60 * 1024).enumerate() {
        players[0].say(&ClientMsg::Blob {
            hash: level,
            offset: (i * 60 * 1024) as u32,
            bytes: piece.to_vec(),
        });
    }
    players[0].say(&ClientMsg::Lobby(LobbyOp::SetLevel(level)));
    for t in 1..=40 {
        host.pump(t);
    }
    for p in &players {
        p.say(&ClientMsg::Lobby(LobbyOp::BlobOk(level)));
        p.say(&ClientMsg::Lobby(LobbyOp::SetReady(true)));
    }
    host.pump(41);
    players[0].say(&ClientMsg::Lobby(LobbyOp::Start));
    host.pump(42);
    let RoomPhase::Playing { active, turn } = host.room().phase() else {
        panic!("{:?}", host.room().phase())
    };
    let mut now = 42;
    for _ in 0..entries {
        now += 20;
        players[usize::from(active.0)].say(&ClientMsg::Input {
            seat: active,
            turn,
            frames: Frames::encode(&[TickInput::default()]),
        });
        players[1 - usize::from(active.0)].say(&ClientMsg::Ping);
        host.pump(now);
    }
    assert_eq!(host.room().log().len(), entries as usize + 1);
    let tokens = [token(&players[0]), token(&players[1])];
    for p in &players {
        p.0.borrow_mut()
            .inbound
            .push_back(TransportEvent::Closed(CloseReason::Remote));
    }
    host.pump(now);
    Table { host, tokens, now }
}
impl Table {
    fn back(&mut self, i: usize, shared: usize) -> Fake {
        let f = Fake::new(shared);
        self.host.accept(f.clone()).unwrap();
        f.say(&hello(Some(self.tokens[i].clone())));
        f
    }
    fn run(&mut self, ms: u64, awake: &[&Fake]) {
        let end = self.now + ms;
        while self.now < end {
            self.now += 50;
            for f in awake {
                if self.now % 1000 < 50 {
                    f.say(&ClientMsg::Ping);
                }
            }
            self.host.pump(self.now);
        }
    }
}

#[test]
fn a_neighbour_without_space_costs_nobody_else() {
    let mut t = table(1000, 400);
    // It has the map and part of the history, and then no space.
    let full = t.back(0, MUCH);
    t.host.pump(t.now);
    let some = full.logs().len();
    assert!(some > 0 && some < 401, "{some}");
    full.share(0);
    let other = t.back(1, MUCH);
    t.run(5_000, &[&full, &other]);
    assert!(!other.closed());
    assert_eq!(other.logs(), (0..401).collect::<Vec<_>>());
}

#[test]
fn waiting_for_shared_space_is_not_standing_still() {
    for map in [1000, 900 * 1024] {
        let mut t = table(map, 400);
        let f = t.back(0, 0);
        t.run(15_000, &[&f]);
        assert!(!f.closed(), "map of {map}");
        f.share(MUCH);
        t.run(5_000, &[&f]);
        // The other seat is still away and may have forfeited its turn.
        let log = t.host.room().log();
        assert!(log.len() >= 401);
        assert!(
            log[401..]
                .iter()
                .all(|entry| matches!(entry, LogEntry::Ctl(Ctl::Forfeit(_))))
        );
        assert_eq!(
            f.logs(),
            (0..log.len() as u32).collect::<Vec<_>>(),
            "map of {map}"
        );
    }
}

#[test]
fn moves_during_the_files_arrive_once_and_in_order() {
    let mut t = table(900 * 1024, 300);
    let a = t.back(0, MUCH);
    let b = t.back(1, 200 * 1024);
    let RoomPhase::Playing { active, turn } = t.host.room().phase() else {
        panic!()
    };
    for _ in 0..100 {
        [&a, &b][usize::from(active.0)].say(&ClientMsg::Input {
            seat: active,
            turn,
            frames: Frames::encode(&[TickInput::default()]),
        });
        t.run(50, &[&a, &b]);
    }
    t.run(3_000, &[&a, &b]);
    let all: Vec<Seq> = (0..t.host.room().log().len() as Seq).collect();
    assert!(all.len() > 301);
    for f in [&a, &b] {
        assert!(!f.closed());
        assert_eq!(f.logs(), all);
        let files: usize = f
            .heard()
            .iter()
            .map(|m| match m {
                ServerMsg::Blob { bytes, .. } => bytes.len(),
                _ => 0,
            })
            .sum();
        assert_eq!(files, 900 * 1024);
    }
}

fn received(f: &Fake) -> (usize, usize) {
    f.heard().iter().fold((0, 0), |(files, snap), m| match m {
        ServerMsg::Blob { bytes, .. } => (files + bytes.len(), snap),
        ServerMsg::SnapshotChunk { bytes, .. } => (files, snap + bytes.len()),
        _ => (files, snap),
    })
}

/// Space for one portion at a time: the rest follows as soon as something was written, with no pass of the
/// room and no time in between.
#[test]
fn written_frames_bring_the_rest_of_the_files_and_the_history() {
    const MAP: usize = 900 * 1024;
    let mut t = table(MAP, 400);
    let f = t.back(0, 200 * 1024);
    t.host.pump(t.now);
    let first = received(&f).0;
    assert!(first > 0 && first < MAP / 2, "{first}");
    for _ in 0..100 {
        t.host.deliver_waiting(t.now, MUCH, 0);
    }
    assert_eq!(received(&f).0, MAP);
    assert_eq!(f.logs(), (0..401).collect::<Vec<_>>());
    // With nothing left to send, writing changes nothing.
    let heard = f.heard().len();
    t.host.deliver_waiting(t.now, MUCH, 0);
    assert_eq!(f.heard().len(), heard);
}

#[test]
fn written_frames_bring_the_rest_of_a_snapshot() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.fast_forward_max_ticks = 0;
    let mut host = RoomHost::new(cfg, Box::new(|| [5; 16]));
    let donor = Fake::new(MUCH);
    host.accept(donor.clone()).unwrap();
    donor.say(&hello(None));
    let map = vec![7u8; 1000];
    let level = BlobHash::of(&map);
    donor.say(&ClientMsg::Blob {
        hash: level,
        offset: 0,
        bytes: map,
    });
    let config = MatchConfig {
        mode: MatchMode::Sandbox,
        ..MatchConfig::duel()
    };
    for op in [
        LobbyOp::SetConfig(config),
        LobbyOp::SetLevel(level),
        LobbyOp::BlobOk(level),
        LobbyOp::StartOpenSession,
    ] {
        donor.say(&ClientMsg::Lobby(op));
    }
    host.pump(1);
    assert!(host.room().is_open_session());
    let guest = Fake::new(200 * 1024);
    host.accept(guest.clone()).unwrap();
    guest.say(&hello(None));
    let mut now = 1;
    let wanted = |f: &Fake| {
        f.heard().into_iter().find_map(|m| match m {
            ServerMsg::SnapshotWanted { transfer_id, tick } => Some((transfer_id, tick)),
            _ => None,
        })
    };
    // Until the session has reached the tick that the snapshot is of.
    while now < 3_000 {
        now += 50;
        host.pump(now);
    }
    let (transfer_id, tick) = wanted(&donor).expect("the donor is asked");
    let data = vec![4u8; MAX_SNAPSHOT_COMPRESSED_BYTES];
    donor.say(&ClientMsg::SnapshotBegin {
        transfer_id,
        tick,
        total_len: data.len() as u32,
        hash: BlobHash::of(&data),
    });
    for (i, piece) in data.chunks(SNAPSHOT_CHUNK_BYTES).enumerate() {
        donor.say(&ClientMsg::SnapshotChunk {
            transfer_id,
            offset: (i * SNAPSHOT_CHUNK_BYTES) as u32,
            bytes: piece.to_vec(),
        });
    }
    host.pump(now);
    let start = received(&guest).1;
    assert!(start < data.len(), "{start}");
    for _ in 0..100 {
        host.deliver_waiting(now, MUCH, MUCH);
    }
    assert_eq!(received(&guest).1, data.len());
}
