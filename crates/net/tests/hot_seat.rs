//! Local hot-seat: `RoomCore` in-process behind `RoomHost<Loopback>`; one client owns two seats
//! and a bot; a second client spectates. The match runs to the end and both agree.

use net::{Loopback, RoomHost, Transport, TransportEvent};
use proto::testkit::{FakeRules, FakeSim, Gen};
use proto::{
    BlobHash, ClientMsg, LobbyOp, Lockstep, LogEntry, PROTO_VERSION, Role, RoomCode, RoomConfig,
    RoomKind, RoomPhase, ServerMsg, decode_server, encode,
};

struct Client {
    t: Loopback,
    conn: Option<proto::ConnId>,
    lobby: Option<proto::LobbyState>,
    ls: Option<Lockstep<FakeSim>>,
    rng: Gen,
}

impl Client {
    fn connect(host: &mut RoomHost<Loopback>, name: &str, role: Role, seed: u64) -> Client {
        let (a, b) = Loopback::pair();
        host.accept(b).unwrap();
        let mut c = Client {
            t: a,
            conn: None,
            lobby: None,
            ls: None,
            rng: Gen(seed),
        };
        c.send(&ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: 1,
            room: RoomCode("LOCAL".into()),
            token: None,
            name: name.into(),
            role,
            resume_seq: None,
        });
        c
    }

    fn send(&mut self, msg: &ClientMsg) {
        self.t.send(&encode(msg)).unwrap();
    }

    fn owned(&self) -> Vec<proto::SeatId> {
        let Some(l) = &self.lobby else {
            return Vec::new();
        };
        l.seats
            .iter()
            .enumerate()
            .filter(|(_, s)| s.owner.is_some() && s.owner == self.conn)
            .map(|(i, _)| proto::SeatId(i as u8))
            .collect()
    }

    /// Reads everything, advances, plays, sends.
    fn frame(&mut self) {
        while let Some(ev) = self.t.poll() {
            let TransportEvent::Message(bytes) = ev else {
                continue;
            };
            match decode_server(&bytes).unwrap() {
                ServerMsg::Welcome { conn, lobby, .. } => {
                    self.conn = Some(conn);
                    self.lobby = Some(lobby);
                }
                ServerMsg::LobbyState(l) => self.lobby = Some(l),
                ServerMsg::Log {
                    seq,
                    entry: LogEntry::Start(start),
                } => {
                    let sim = FakeSim::from_start(&start, FakeRules::default());
                    self.ls = Some(Lockstep::new(sim, seq, self.owned()));
                }
                ServerMsg::Log { seq, entry } => {
                    self.ls.as_mut().unwrap().on_log(seq, entry).unwrap();
                }
                _ => {}
            }
        }
        let Some(ls) = &mut self.ls else { return };
        let mut ev = Vec::new();
        ls.advance(200, &mut ev);
        if ls.local_turn().is_some() {
            ls.push_local(self.rng.input(), &mut ev);
        }
        let mut out = Vec::new();
        ls.drain_outgoing(&mut out);
        for m in out {
            self.send(&m);
        }
    }
}

#[test]
fn hot_seat_match_over_loopback() {
    let mut counter = 0u8;
    let entropy = Box::new(move || {
        counter = counter.wrapping_add(1);
        [counter; 16]
    });
    let mut host: RoomHost<Loopback> = RoomHost::new(
        RoomConfig::new(RoomCode("LOCAL".into()), RoomKind::Local),
        entropy,
    );
    let mut now = 0u64;
    let mut me = Client::connect(&mut host, "Ada", Role::Player, 1);
    let mut watcher = Client::connect(&mut host, "Eve", Role::Spectator, 2);
    let level = BlobHash(42);
    let step = |host: &mut RoomHost<Loopback>, clients: [&mut Client; 2], now: &mut u64| {
        *now += 16;
        host.pump(*now);
        for c in clients {
            c.frame();
        }
        // Liveness for the silence check.
        host.pump(*now);
    };
    step(&mut host, [&mut me, &mut watcher], &mut now);
    for op in [
        LobbyOp::AddLocalSeat,
        LobbyOp::AddBot(proto::BotKind::Easy),
        LobbyOp::SetLevel(level),
        LobbyOp::BlobOk(level),
        LobbyOp::SetReady(true),
        LobbyOp::Start,
    ] {
        me.send(&ClientMsg::Lobby(op));
        step(&mut host, [&mut me, &mut watcher], &mut now);
    }
    assert!(matches!(host.room().phase(), RoomPhase::Playing { .. }));
    assert_eq!(me.owned().len(), 3);
    let mut frames = 0;
    while host.room().phase() != RoomPhase::Over && frames < 100_000 {
        if frames % 60 == 0 {
            me.send(&ClientMsg::Ping);
            watcher.send(&ClientMsg::Ping);
        }
        step(&mut host, [&mut me, &mut watcher], &mut now);
        frames += 1;
    }
    for _ in 0..10 {
        step(&mut host, [&mut me, &mut watcher], &mut now);
    }
    assert_eq!(host.room().phase(), RoomPhase::Over);
    let (a, b) = (me.ls.as_ref().unwrap(), watcher.ls.as_ref().unwrap());
    assert!(!a.hash_trail().is_empty());
    assert_eq!(a.hash_trail(), b.hash_trail());
    assert_eq!(a.outcome(), b.outcome());
    assert!(a.outcome().is_some());
}
