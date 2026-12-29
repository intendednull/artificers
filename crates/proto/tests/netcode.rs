//! F1 netcode properties: a `RoomCore` and N `Lockstep<FakeSim>` clients exchanging encoded
//! frames over FIFO channels, with seeded random interleavings (no `proptest` dependency).

use std::collections::VecDeque;

use proto::testkit::{FakeRules, FakeSim, Gen};
use proto::{
    BlobHash, ClientMsg, ConnId, Ctl, ErrorCode, HANDOFF_VERSION, ImportError, LevelAck, LobbyOp,
    LobbyState, Lockstep, LockstepSim, LogEntry, Out, PROTO_VERSION, Role, RoomCode, RoomConfig,
    RoomCore, RoomKind, RoomPhase, SeatToken, ServerMsg, Turn, decode_client, decode_server,
    encode,
};
use sim::{Needs, Outcome, SeatId, TeamId};

const SIM_ID: u64 = 0x51_4D1D;
const LEVEL: BlobHash = BlobHash(0x1E7E1);

fn room_code() -> RoomCode {
    RoomCode("ABC123".into())
}

fn local(seed: u64) -> Net {
    let mut net = Net::new(seed);
    net.room = RoomCore::new(RoomConfig::new(room_code(), RoomKind::Local));
    net
}
fn new_room() -> RoomCore {
    RoomCore::new(RoomConfig::new(room_code(), RoomKind::Relay))
}

fn hello(name: &str, role: Role, token: Option<SeatToken>, resume: Option<u32>) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: SIM_ID,
        room: room_code(),
        token,
        name: name.into(),
        role,
        resume_seq: resume,
    }
}

struct Client {
    conn: ConnId,
    name: String,
    role: Role,
    token: Option<SeatToken>,
    connected: bool,
    inbox: VecDeque<ServerMsg>,
    outbox: VecDeque<ClientMsg>,
    lobby: Option<LobbyState>,
    ls: Option<Lockstep<FakeSim>>,
    rng: Gen,
    /// Stops producing local input (a frozen tab).
    stall: bool,
    poison: Option<Turn>,
    desync: Option<Turn>,
    errors: Vec<ErrorCode>,
    /// `ServerMsg::ClaimToken`s received (admin only).
    claims: Vec<(SeatId, SeatToken)>,
}

impl Client {
    fn owned(&self) -> Vec<SeatId> {
        self.lobby.as_ref().map_or(Vec::new(), |l| {
            l.seats
                .iter()
                .enumerate()
                .filter(|(_, s)| s.owner == Some(self.conn))
                .map(|(i, _)| SeatId(i as u8))
                .collect()
        })
    }

    fn receive(&mut self, msg: ServerMsg) {
        match msg {
            ServerMsg::Welcome {
                conn, token, lobby, ..
            } => {
                self.conn = conn;
                self.token = token;
                self.lobby = Some(lobby);
            }
            ServerMsg::LobbyState(l) => {
                self.lobby = Some(l);
                let owned = self.owned();
                if let Some(ls) = &mut self.ls {
                    ls.set_local_seats(owned);
                }
            }
            ServerMsg::Log { seq, entry } => match entry {
                LogEntry::Start(start) => {
                    let mut sim = FakeSim::from_start(&start, FakeRules::default());
                    if let Some(t) = self.poison {
                        sim.poison(t);
                    }
                    let owned = if self.role == Role::Player {
                        self.owned()
                    } else {
                        Vec::new()
                    };
                    self.ls = Some(Lockstep::new(sim, seq, owned));
                }
                entry => {
                    let ls = self.ls.as_mut().expect("log before start");
                    ls.on_log(seq, entry).expect("log in order");
                }
            },
            ServerMsg::Desync { turn } => {
                self.desync = Some(turn);
                if let Some(ls) = &mut self.ls {
                    ls.on_desync(turn);
                }
            }
            ServerMsg::Error { code } => self.errors.push(code),
            ServerMsg::ClaimToken { seat, token } => self.claims.push((seat, token)),
            _ => {}
        }
    }

    /// One "frame": advance, maybe play, send.
    fn frame(&mut self) {
        let Some(ls) = &mut self.ls else { return };
        let mut ev = Vec::new();
        ls.advance(64, &mut ev);
        if !self.stall {
            for _ in 0..1 + self.rng.below(4) {
                if ls.local_turn().is_none() {
                    break;
                }
                let input = self.rng.input();
                ls.push_local(input, &mut ev);
                ls.advance(64, &mut ev);
            }
        }
        let mut out = Vec::new();
        ls.drain_outgoing(&mut out);
        if self.connected {
            self.outbox.extend(out);
        }
    }
}

struct Net {
    room: RoomCore,
    clients: Vec<Client>,
    now: u64,
    rng: Gen,
    next_conn: u16,
}

impl Net {
    fn new(seed: u64) -> Net {
        Net {
            room: new_room(),
            clients: Vec::new(),
            now: 1_000,
            rng: Gen(seed),
            next_conn: 1,
        }
    }

    /// Host entropy: seeded, so runs reproduce.
    fn fresh(&mut self) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[..8].copy_from_slice(&self.rng.next_u64().to_le_bytes());
        b[8..].copy_from_slice(&self.rng.next_u64().to_le_bytes());
        b
    }

    fn route(&mut self, outs: Vec<Out>) {
        for o in outs {
            match o {
                Out::Send(to, msg) => {
                    // Through the codec, as on the wire.
                    let bytes = encode(&msg);
                    let msg = decode_server(&bytes).expect("server frame decodes");
                    if let Some(c) = self
                        .clients
                        .iter_mut()
                        .find(|c| c.conn == to && c.connected)
                    {
                        c.inbox.push_back(msg);
                    }
                }
                Out::Close(id) => {
                    if let Some(c) = self.clients.iter_mut().find(|c| c.conn == id) {
                        c.connected = false;
                        c.outbox.clear();
                    }
                }
            }
        }
    }

    fn send(&mut self, i: usize, msg: ClientMsg) {
        let conn = self.clients[i].conn;
        let bytes = encode(&msg);
        let fresh = self.fresh();
        let outs = self.room.handle_bytes(self.now, conn, &bytes, fresh);
        self.route(outs);
    }

    fn join(&mut self, name: &str, role: Role) -> usize {
        self.join_with(name, role, None)
    }

    /// Joins presenting `token` (an `artificers-cli join` client with a claim token).
    fn join_with(&mut self, name: &str, role: Role, token: Option<SeatToken>) -> usize {
        let conn = ConnId(self.next_conn);
        self.next_conn += 1;
        self.clients.push(Client {
            conn,
            name: name.into(),
            role,
            token: None,
            connected: true,
            inbox: VecDeque::new(),
            outbox: VecDeque::new(),
            lobby: None,
            ls: None,
            rng: Gen(self.rng.next_u64()),
            stall: false,
            poison: None,
            desync: None,
            errors: Vec::new(),
            claims: Vec::new(),
        });
        let i = self.clients.len() - 1;
        self.send(i, hello(name, role, token, None));
        self.settle();
        i
    }

    /// Drops client `i`'s connection (a fresh tab when `fresh`) and reconnects with its token.
    fn reconnect(&mut self, i: usize, fresh: bool) {
        let outs = self.room.closed(self.now, self.clients[i].conn);
        self.route(outs);
        let c = &mut self.clients[i];
        c.connected = true;
        c.inbox.clear();
        c.outbox.clear();
        c.conn = ConnId(self.next_conn);
        self.next_conn += 1;
        let resume = if fresh {
            c.ls = None;
            None
        } else {
            let ls = c.ls.as_mut().unwrap();
            ls.resync();
            Some(ls.next_seq() - 1)
        };
        let msg = hello(&c.name.clone(), c.role, c.token.clone(), resume);
        self.send(i, msg);
    }

    /// Delivers every queued message, both ways, until quiet (no client frames).
    fn settle(&mut self) {
        loop {
            let mut any = false;
            for i in 0..self.clients.len() {
                while let Some(m) = self.clients[i].inbox.pop_front() {
                    self.clients[i].receive(m);
                    any = true;
                }
                while let Some(m) = self.clients[i].outbox.pop_front() {
                    self.send(i, m);
                    any = true;
                }
            }
            if !any {
                break;
            }
        }
    }

    fn lobby_op(&mut self, i: usize, op: LobbyOp) {
        self.send(i, ClientMsg::Lobby(op));
        self.settle();
    }

    /// Level, acks, ready, start.
    fn start(&mut self) {
        self.lobby_op(0, LobbyOp::SetLevel(LEVEL));
        for i in 0..self.clients.len() {
            if self.clients[i].role == Role::Player {
                self.lobby_op(i, LobbyOp::BlobOk(LEVEL));
                self.lobby_op(i, LobbyOp::SetReady(true));
            }
        }
        self.lobby_op(0, LobbyOp::Start);
        assert!(
            matches!(self.room.phase(), RoomPhase::Playing { .. }),
            "{:#?} {:?}",
            self.room.lobby(),
            self.clients.iter().map(|c| &c.errors).collect::<Vec<_>>()
        );
    }

    /// One random event: deliver one message somewhere, run a client frame, or let time pass.
    fn step(&mut self) {
        let n = self.clients.len() as u64;
        let i = self.rng.below(n) as usize;
        match self.rng.below(10) {
            0..=2 => {
                if let Some(m) = self.clients[i].inbox.pop_front() {
                    self.clients[i].receive(m);
                }
            }
            3..=5 => {
                if let Some(m) = self.clients[i].outbox.pop_front() {
                    self.send(i, m);
                }
            }
            6..=8 => self.clients[i].frame(),
            _ => {
                self.now += self.rng.below(40);
                // Keep connections alive like a real client's ping.
                for i in 0..self.clients.len() {
                    if self.clients[i].connected && self.rng.chance(100) {
                        self.clients[i].outbox.push_back(ClientMsg::Ping);
                    }
                }
                let outs = self.room.tick(self.now);
                self.route(outs);
            }
        }
    }

    /// Time jumps to `t`; every connected client pings at `t` (so only the jump is tested,
    /// not silence), then the room ticks.
    fn jump_to(&mut self, t: u64) {
        self.now = t;
        for i in 0..self.clients.len() {
            if self.clients[i].connected {
                self.send(i, ClientMsg::Ping);
            }
        }
        let outs = self.room.tick(self.now);
        self.route(outs);
    }

    /// The active seat and its owner's client index (players joined in seat order).
    fn leader(&self) -> (SeatId, usize) {
        match self.room.phase() {
            RoomPhase::Playing { active, .. } => (active, usize::from(active.0)),
            p => panic!("not playing: {p:?}"),
        }
    }

    fn done(&self) -> bool {
        matches!(
            self.room.phase(),
            RoomPhase::Over | RoomPhase::Desynced { .. }
        )
    }

    /// Random steps until the room ends, then everything drains.
    fn play(&mut self, max_steps: u32) {
        let mut steps = 0;
        while !self.done() && steps < max_steps {
            self.step();
            steps += 1;
        }
        for _ in 0..200 {
            self.settle();
            for c in &mut self.clients {
                c.frame();
            }
        }
        self.settle();
    }

    fn trails(&self) -> Vec<Vec<proto::TurnHash>> {
        self.clients
            .iter()
            .filter_map(|c| c.ls.as_ref())
            .map(|ls| ls.hash_trail().to_vec())
            .collect()
    }
}

/// An observer that never plays, fed the room's whole log in one go: the replay.
fn replay(room: &RoomCore) -> Lockstep<FakeSim> {
    let log = room.log();
    let LogEntry::Start(start) = &log[0] else {
        panic!("log starts with Start")
    };
    let mut ls = Lockstep::new(
        FakeSim::from_start(start, FakeRules::default()),
        0,
        Vec::new(),
    );
    for (seq, e) in log.iter().enumerate().skip(1) {
        ls.on_log(seq as u32, e.clone()).unwrap();
    }
    ls.advance(1_000_000, &mut Vec::new());
    ls
}

fn assert_converged(net: &Net) {
    assert_converged_except(net, &[]);
}

/// Every client but `except` (ejected dissenters) matches a replay of the canonical log.
fn assert_converged_except(net: &Net, except: &[usize]) {
    assert_eq!(
        net.room.phase(),
        RoomPhase::Over,
        "match should end by quorum"
    );
    let reference = replay(&net.room);
    assert!(!reference.hash_trail().is_empty());
    for (i, c) in net.clients.iter().enumerate() {
        if except.contains(&i) {
            continue;
        }
        if let Some(ls) = &c.ls {
            assert_eq!(ls.hash_trail(), reference.hash_trail(), "client {i}");
            assert!(ls.caught_up());
            assert_eq!(ls.outcome(), reference.outcome());
            assert_eq!(ls.verify_trail(reference.hash_trail()), Ok(()));
        }
    }
}

/// N clients (with hot-seat, a bot and a spectator) converge to identical hashes, equal to a
/// replay of the canonical log, for many random interleavings.
#[test]
fn clients_converge_under_random_interleavings() {
    for seed in 0..60 {
        let mut net = local(seed);
        net.join("Ada", Role::Player);
        net.join("Bo", Role::Player);
        let c = net.join("Cy", Role::Player);
        if seed % 2 == 0 {
            net.lobby_op(c, LobbyOp::AddLocalSeat);
        }
        if seed % 3 == 0 {
            net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::Easy));
        }
        net.join("Watcher", Role::Spectator);
        net.start();
        net.play(200_000);
        assert_converged(&net);
        // Every turn reached quorum in order and the log is dense from Start.
        let trail = &net.trails()[0];
        for (i, th) in trail.iter().enumerate() {
            assert_eq!(th.turn, i as u32);
        }
        assert_eq!(trail.last().unwrap().next_seat, None);
    }
}

#[test]
fn non_owner_and_out_of_turn_input_is_not_logged() {
    let mut net = local(1);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    let spec = net.join("Eve", Role::Spectator);
    net.start();
    // `a` owns the active seat, `o` the other one.
    let (seat, a) = net.leader();
    let (other, o) = (SeatId(1 - seat.0), 1 - a);
    let frames = proto::Frames::encode(&[sim::TickInput::default(); 4]);
    let before = net.room.log().len();
    // `o` sends input for the active seat: not the owner.
    net.send(
        o,
        ClientMsg::Input {
            seat,
            turn: 0,
            frames: frames.clone(),
        },
    );
    // `o` sends for its own seat, which is not active.
    net.send(
        o,
        ClientMsg::Input {
            seat: other,
            turn: 0,
            frames: frames.clone(),
        },
    );
    // A spectator sends for the active seat.
    net.send(
        spec,
        ClientMsg::Input {
            seat,
            turn: 0,
            frames: frames.clone(),
        },
    );
    // The owner, for a past/future turn far away.
    net.send(
        a,
        ClientMsg::Input {
            seat,
            turn: 7,
            frames: frames.clone(),
        },
    );
    // Empty runs are malformed.
    net.send(
        a,
        ClientMsg::Input {
            seat,
            turn: 0,
            frames: proto::Frames(vec![(sim::TickInput::default(), 0)]),
        },
    );
    assert_eq!(net.room.log().len(), before);
    // The owner of the active seat, this turn: logged.
    net.send(
        a,
        ClientMsg::Input {
            seat,
            turn: 0,
            frames,
        },
    );
    assert_eq!(net.room.log().len(), before + 1);
    // Concede for someone else's seat is refused.
    net.send(o, ClientMsg::Concede(seat));
    assert_eq!(net.room.log().len(), before + 1);
}

#[test]
fn deadline_expiry_forfeits_and_advances_the_turn() {
    let mut net = Net::new(5);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.start();
    // The active player freezes but stays connected (their pings still arrive).
    let (seat, a) = net.leader();
    net.clients[a].stall = true;
    for _ in 0..50 {
        net.settle();
        for c in &mut net.clients {
            c.frame();
        }
    }
    assert_eq!(
        net.room.phase(),
        RoomPhase::Playing {
            turn: 0,
            active: seat
        }
    );
    let deadline = net.room.deadline().expect("timed turn");
    net.now = deadline;
    for i in 0..2 {
        net.send(i, ClientMsg::Ping);
    }
    let outs = net.room.tick(net.now);
    net.route(outs);
    assert!(net.room.log().contains(&LogEntry::Ctl(Ctl::Forfeit(seat))));
    net.clients[a].stall = false;
    for _ in 0..50 {
        net.settle();
        for c in &mut net.clients {
            c.frame();
        }
    }
    match net.room.phase() {
        RoomPhase::Playing { turn, .. } => assert!(turn >= 1),
        RoomPhase::Over => {}
        p => panic!("{p:?}"),
    }
    net.play(200_000);
    assert_converged(&net);
}

#[test]
fn turn_leader_rolls_back_on_forfeit_mid_turn() {
    let mut rolled_back = 0;
    for seed in 0..20 {
        let mut net = Net::new(100 + seed);
        net.join("Ada", Role::Player);
        net.join("Bo", Role::Player);
        net.start();
        let (seat, a) = net.leader();
        // The leader plays a little; her echoes arrive, then a deadline forfeit lands while she has
        // unconfirmed ticks in flight.
        for _ in 0..3 {
            net.clients[a].frame();
            net.settle();
        }
        net.clients[a].frame();
        net.clients[a].frame();
        let leader_speculating = net.clients[a].ls.as_ref().unwrap().is_speculating();
        let deadline = net.room.deadline().unwrap();
        net.jump_to(deadline);
        assert!(net.room.log().contains(&LogEntry::Ctl(Ctl::Forfeit(seat))));
        net.play(200_000);
        assert_converged(&net);
        if leader_speculating {
            rolled_back += 1;
            assert!(net.clients[a].ls.as_ref().unwrap().rollbacks() >= 1);
        }
    }
    assert!(
        rolled_back >= 10,
        "only {rolled_back} seeds exercised a rollback"
    );
}

/// Fable's ruling: a dissenting minority is ejected (Desync to it, its seat leaves) and the
/// match goes on.
#[test]
fn dissenting_minority_is_ejected_and_the_match_continues() {
    for seed in 0..10 {
        let mut net = Net::new(300 + seed);
        net.join("Ada", Role::Player);
        net.join("Bo", Role::Player);
        net.join("Cy", Role::Player);
        let bad = (seed % 3) as usize;
        net.clients[bad].poison = Some(1);
        net.start();
        net.play(400_000);
        assert_converged_except(&net, &[bad]);
        let conn = net.clients[bad].conn;
        assert!(
            net.room.desyncs().contains(&(1, conn)),
            "{:?}",
            net.room.desyncs()
        );
        assert_eq!(net.clients[bad].desync, Some(1));
        let seat = SeatId(bad as u8);
        assert!(net.room.log().contains(&LogEntry::Ctl(Ctl::SeatLeft(seat))));
        for (i, c) in net.clients.iter().enumerate() {
            if i != bad {
                assert_eq!(c.desync, None);
            }
        }
    }
}

/// A spectator's hash is checked but never counted; a dissenting spectator is dropped.
#[test]
fn dissenting_spectator_is_dropped() {
    let mut net = local(17);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    let w = net.join("Watch", Role::Spectator);
    net.clients[w].poison = Some(0);
    net.start();
    net.play(400_000);
    assert_converged_except(&net, &[w]);
    assert!(!net.clients[w].connected);
    assert_eq!(net.clients[w].desync, Some(0));
    assert!(
        !net.room
            .log()
            .iter()
            .any(|e| matches!(e, LogEntry::Ctl(Ctl::SeatLeft(_))))
    );
}

/// With no strict majority possible (a 1v1 disagreement), the match is no-contest.
#[test]
fn desync_is_detected_and_ends_the_match() {
    let mut net = Net::new(9);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.clients[1].poison = Some(2);
    net.start();
    net.play(200_000);
    assert_eq!(net.room.phase(), RoomPhase::Desynced { turn: 2 });
    for c in &net.clients {
        assert_eq!(c.desync, Some(2));
        assert_eq!(c.ls.as_ref().unwrap().desync(), Some(2));
    }
    // A replay's trail exposes the poisoned peer too.
    let reference = replay(&net.room);
    let bo = net.clients[1].ls.as_ref().unwrap();
    assert_eq!(bo.verify_trail(reference.hash_trail()), Err(2));
}

#[test]
fn reconnect_mid_match_reproduces_state() {
    for seed in 0..30 {
        let mut net = Net::new(200 + seed);
        net.join("Ada", Role::Player);
        net.join("Bo", Role::Player);
        // Two-player rooms need both votes for quorum, so a vote lost in the drop would stall.
        let players = if seed % 4 < 2 { 2 } else { 3 };
        if players == 3 {
            net.join("Cy", Role::Player);
        }
        net.start();
        for _ in 0..3000 {
            net.step();
        }
        let who = (seed % players) as usize;
        // Even seeds: a reloaded tab (whole log). Odd: resume from the last applied seq.
        net.reconnect(who, seed % 2 == 0);
        net.play(200_000);
        assert_converged(&net);
        assert!(
            net.clients[who].errors.is_empty(),
            "{:?}",
            net.clients[who].errors
        );
    }
}

#[test]
fn concede_ends_the_match() {
    let mut net = Net::new(11);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.start();
    for _ in 0..500 {
        net.step();
    }
    net.send(1, ClientMsg::Concede(SeatId(1)));
    assert!(
        net.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::Concede(SeatId(1))))
    );
    net.play(200_000);
    assert_converged(&net);
    let ls = net.clients[0].ls.as_ref().unwrap();
    assert_eq!(ls.outcome(), Some(Outcome::Win(TeamId(0))));
    // Well before the turn limit.
    assert!(ls.hash_trail().len() < FakeRules::default().turn_limit as usize);
}

#[test]
fn silent_seat_leaves_and_the_rest_finish() {
    let mut net = Net::new(13);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.join("Cy", Role::Player);
    net.start();
    for _ in 0..1000 {
        net.step();
    }
    // Cy's tab dies without a close: at leave_grace_ms (10 s) the silent socket closes and Cy
    // becomes ownerless, but `SeatLeft` is only logged after away_grace_ms (120 s).
    net.clients[2].connected = false;
    net.clients[2].ls = None;
    net.now += 11_000;
    for i in 0..2 {
        net.send(i, ClientMsg::Ping);
    }
    let outs = net.room.tick(net.now);
    net.route(outs);
    assert_eq!(net.room.lobby().seats[2].owner, None);
    assert!(
        !net.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::SeatLeft(SeatId(2))))
    );
    // Past away_grace_ms (120 s): Cy is logged as SeatLeft and the remaining players finish.
    net.now += 120_000;
    for i in 0..2 {
        net.send(i, ClientMsg::Ping);
    }
    let outs = net.room.tick(net.now);
    net.route(outs);
    assert!(
        net.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::SeatLeft(SeatId(2))))
    );
    net.play(400_000);
    assert_converged(&net);
}

#[test]
fn away_active_seat_forfeits_at_leave_grace_and_resumes_within_away_grace() {
    let mut net = Net::new(41);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.start();
    let (active_seat, away_idx) = net.leader();
    let other_idx = 1 - away_idx;

    // Close the active seat's transport immediately (mobile app switch).
    let drop_at = net.now;
    let outs = net.room.closed(drop_at, net.clients[away_idx].conn);
    net.route(outs);
    net.clients[away_idx].connected = false;
    net.clients[away_idx].outbox.clear();
    assert_eq!(
        net.room.lobby().seats[usize::from(active_seat.0)].owner,
        None
    );

    // 1 ms before leave_grace_ms (10 s): neither Forfeit nor SeatLeft yet.
    net.jump_to(drop_at + 9_999);
    assert!(
        !net.room
            .log()
            .iter()
            .any(|e| matches!(e, LogEntry::Ctl(Ctl::Forfeit(_) | Ctl::SeatLeft(_))))
    );

    // At leave_grace_ms (10 s): active seat forfeits its turn, still NOT SeatLeft.
    net.jump_to(drop_at + 10_000);
    assert!(
        net.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::Forfeit(active_seat)))
    );
    assert!(
        !net.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::SeatLeft(active_seat)))
    );

    // Connected opponent plays its turn and reaches quorum; turn passes back to the away seat.
    let mut turns_seen = 0u32;
    let mut steps = 0;
    while steps < 50_000 {
        net.settle();
        if let RoomPhase::Playing { turn, active } = net.room.phase() {
            turns_seen = turns_seen.max(turn);
            // Stop right when the away seat's NEXT turn starts, before the next room tick.
            if turn >= 2 && active == active_seat {
                break;
            }
        }
        net.clients[other_idx].frame();
        net.now += 16;
        if steps % 60 == 0 {
            net.send(other_idx, ClientMsg::Ping);
        }
        let outs = net.room.tick(net.now);
        net.route(outs);
        steps += 1;
    }
    assert!(turns_seen >= 2, "match should advance while seat is away");
    assert_eq!(
        net.room.phase(),
        RoomPhase::Playing {
            turn: turns_seen,
            active: active_seat,
        }
    );

    // A seat already away when its turn starts forfeits on the VERY NEXT room tick (no 10 s wait).
    let forfeits_before = net
        .room
        .log()
        .iter()
        .filter(|e| *e == &LogEntry::Ctl(Ctl::Forfeit(active_seat)))
        .count();
    net.now += 100;
    net.send(other_idx, ClientMsg::Ping);
    let outs = net.room.tick(net.now);
    net.route(outs);
    let forfeits_after = net
        .room
        .log()
        .iter()
        .filter(|e| *e == &LogEntry::Ctl(Ctl::Forfeit(active_seat)))
        .count();
    assert_eq!(
        forfeits_after,
        forfeits_before + 1,
        "already-away seat must forfeit on the next room tick"
    );
    assert!(
        !net.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::SeatLeft(active_seat)))
    );

    // Jump to 60 s after drop (< 120 s away_grace_ms): seat still exists, reconnects and resumes!
    net.jump_to(drop_at + 60_000);
    assert!(
        !net.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::SeatLeft(active_seat)))
    );
    net.reconnect(away_idx, false);
    net.settle();
    assert_eq!(
        net.room.lobby().seats[usize::from(active_seat.0)].owner,
        Some(net.clients[away_idx].conn)
    );

    // Finish the match: both players converge with identical hash trails.
    net.play(200_000);
    assert_converged(&net);
}

#[test]
fn away_seat_leaves_after_away_grace_and_p2p_keeps_leave_grace() {
    // 1. Relay room: ownerless seat is logged SeatLeft at away_grace_ms (120 s), not before.
    let mut net = Net::new(53);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.start();
    let (active_seat, active_idx) = net.leader();
    let away_idx = 1 - active_idx;
    let away_seat = SeatId(away_idx as u8);
    assert_ne!(active_seat, away_seat);

    let drop_at = net.now;
    let outs = net.room.closed(drop_at, net.clients[away_idx].conn);
    net.route(outs);
    net.clients[away_idx].connected = false;
    net.clients[away_idx].ls = None;

    // 1 ms before away_grace_ms (120 s): still no SeatLeft.
    net.jump_to(drop_at + 119_999);
    assert!(
        !net.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::SeatLeft(away_seat)))
    );
    // At away_grace_ms (120 s): SeatLeft is logged.
    net.jump_to(drop_at + 120_000);
    assert!(
        net.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::SeatLeft(away_seat)))
    );

    // 2. P2P host room: links cannot reconnect, so away_grace_ms == leave_grace_ms (10 s).
    let p2p_cfg = RoomConfig::new(room_code(), RoomKind::P2pHost);
    assert_eq!(p2p_cfg.leave_grace_ms, 10_000);
    assert_eq!(p2p_cfg.away_grace_ms, 10_000);
    let mut p2p = Net::new(54);
    p2p.room = RoomCore::new(p2p_cfg);
    p2p.join("Host", Role::Player);
    p2p.join("Guest", Role::Player);
    p2p.start();
    let t0 = p2p.now;
    let outs = p2p.room.closed(t0, p2p.clients[1].conn);
    p2p.route(outs);
    p2p.clients[1].connected = false;
    p2p.clients[1].ls = None;
    p2p.jump_to(t0 + 9_999);
    assert!(
        !p2p.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::SeatLeft(SeatId(1))))
    );
    p2p.jump_to(t0 + 10_000);
    assert!(
        p2p.room
            .log()
            .contains(&LogEntry::Ctl(Ctl::SeatLeft(SeatId(1))))
    );
}

// ---------------------------------------------------------------------------------------------
// Lobby

fn ok_lobby() -> Net {
    let mut net = Net::new(3);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net
}

fn last_error(net: &Net, i: usize) -> Option<ErrorCode> {
    net.clients[i].errors.last().copied()
}

#[test]
fn start_needs_ready_seats_and_level_acks() {
    let mut net = ok_lobby();
    net.lobby_op(1, LobbyOp::Start);
    assert_eq!(last_error(&net, 1), Some(ErrorCode::NotAdmin));
    net.lobby_op(0, LobbyOp::Start);
    assert_eq!(last_error(&net, 0), Some(ErrorCode::CannotStart));
    net.lobby_op(0, LobbyOp::SetLevel(LEVEL));
    for i in 0..2 {
        net.lobby_op(i, LobbyOp::SetReady(true));
    }
    net.lobby_op(0, LobbyOp::BlobOk(LEVEL));
    net.lobby_op(1, LobbyOp::BlobBad(LEVEL));
    let l = net.room.lobby();
    assert_eq!(l.seats[0].level_ack, LevelAck::Ok);
    assert_eq!(l.seats[1].level_ack, LevelAck::Bad);
    net.clients[0].errors.clear();
    net.lobby_op(0, LobbyOp::Start);
    assert_eq!(last_error(&net, 0), Some(ErrorCode::CannotStart));
    // A stale ack for another level changes nothing.
    net.lobby_op(1, LobbyOp::BlobOk(BlobHash(1)));
    assert_eq!(net.room.lobby().seats[1].level_ack, LevelAck::Bad);
    net.lobby_op(1, LobbyOp::BlobOk(LEVEL));
    // A new level resets every ack.
    net.lobby_op(0, LobbyOp::SetLevel(BlobHash(2)));
    assert!(
        net.room
            .lobby()
            .seats
            .iter()
            .all(|s| s.level_ack == LevelAck::Pending)
    );
    for i in 0..2 {
        net.lobby_op(i, LobbyOp::BlobOk(BlobHash(2)));
    }
    net.lobby_op(
        1,
        LobbyOp::SetSkin {
            seat: SeatId(1),
            skin: None,
            tombstone: sim::TombstoneMask([0x0F; 21]),
        },
    );
    net.clients[0].errors.clear();
    net.lobby_op(0, LobbyOp::Start);
    assert_eq!(last_error(&net, 0), None);
    let LogEntry::Start(start) = &net.room.log()[0] else {
        panic!()
    };
    assert_eq!(start.level, BlobHash(2));
    // The tombstone mask chosen with the skin reaches the start (seat 0 kept the default).
    assert_eq!(start.seats[1].tombstone, sim::TombstoneMask([0x0F; 21]));
    assert_eq!(start.seats[0].tombstone, sim::TombstoneMask::SOLID);
    assert_eq!(start.seats.len(), 2);
    assert!(net.room.lobby().started);
    // Lobby ops are refused once started; new players too.
    net.lobby_op(0, LobbyOp::SetReady(false));
    assert_eq!(last_error(&net, 0), Some(ErrorCode::InProgress));
    let late = net.join("Late", Role::Player);
    assert_eq!(last_error(&net, late), Some(ErrorCode::InProgress));
    assert!(!net.clients[late].connected);
    let s = net.join("Watch", Role::Spectator);
    assert_eq!(last_error(&net, s), Some(ErrorCode::CannotWatch));
}

#[test]
fn hot_seat_bots_kick_and_admin_migration() {
    let mut net = ok_lobby();
    net.lobby_op(1, LobbyOp::AddLocalSeat);
    net.lobby_op(1, LobbyOp::AddBot(proto::BotKind::Easy));
    assert_eq!(last_error(&net, 1), Some(ErrorCode::NotAdmin));
    net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::Tactical));
    net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::LlmHarness));
    let l = net.room.lobby();
    let (a, b) = (net.clients[0].conn, net.clients[1].conn);
    let owners: Vec<_> = l.seats.iter().map(|s| s.owner).collect();
    assert_eq!(owners, vec![Some(a), Some(b), Some(b), Some(a), None]);
    // An `artificers-cli join` client claims the LLM slot with the token only the admin was sent.
    assert_eq!(net.clients[0].claims.len(), 1);
    assert!(net.clients[1].claims.is_empty());
    let (slot, claim) = net.clients[0].claims[0].clone();
    assert_eq!(slot, SeatId(4));
    let llm = net.join_with("Claude", Role::Player, Some(claim));
    assert_eq!(net.room.lobby().seats[4].owner, Some(net.clients[llm].conn));
    // Full room.
    let full = net.join("Six", Role::Player);
    assert_eq!(net.room.lobby().seats.len(), 6);
    let seventh = net.join("Seven", Role::Player);
    assert_eq!(last_error(&net, seventh), Some(ErrorCode::RoomFull));
    // Bo removes his own hot-seat; Bo cannot kick Ada's seat; the admin kicks "Six".
    net.lobby_op(1, LobbyOp::Kick(SeatId(2)));
    net.lobby_op(1, LobbyOp::Kick(SeatId(0)));
    assert_eq!(last_error(&net, 1), Some(ErrorCode::NotAdmin));
    let six_seat = net
        .room
        .lobby()
        .seats
        .iter()
        .position(|s| s.owner == Some(net.clients[full].conn))
        .unwrap();
    // Bo's seat just went: once the rows have settled, a press on one means that one.
    net.now += 1_500;
    net.lobby_op(0, LobbyOp::Kick(SeatId(six_seat as u8)));
    assert!(!net.clients[full].connected);
    assert_eq!(net.room.lobby().seats.len(), 4);
    // The admin leaves: the lowest owned human seat becomes admin and inherits the bot.
    let outs = net.room.closed(net.now, a);
    net.route(outs);
    net.settle();
    let l = net.room.lobby();
    assert_eq!(l.seats[0].owner, None);
    assert_eq!(l.admin, SeatId(1));
    assert_eq!(l.seats[2].owner, Some(b));
    // Ada comes back with her token and gets her seat (not the admin role) back.
    let token = net.clients[0].token.clone();
    net.clients[0].connected = true;
    net.clients[0].conn = ConnId(900);
    net.send(0, hello("Ada", Role::Player, token, None));
    net.settle();
    assert_eq!(net.room.lobby().seats[0].owner, Some(ConnId(900)));
    assert_eq!(net.room.lobby().admin, SeatId(1));
}

#[test]
fn hello_is_checked() {
    let mut room = new_room();
    let mut h = hello("Ada", Role::Player, None, None);
    let outs = room.handle(0, ConnId(1), h.clone(), [2; 16]);
    assert!(matches!(outs[0], Out::Send(_, ServerMsg::Welcome { .. })));
    // Before Hello, anything else closes.
    let outs = room.handle(0, ConnId(2), ClientMsg::Ping, [3; 16]);
    assert!(outs.contains(&Out::Close(ConnId(2))));
    // Wrong sim_id once the room has one.
    if let ClientMsg::Hello { sim_id, .. } = &mut h {
        *sim_id += 1;
    }
    let outs = room.handle(0, ConnId(3), h, [4; 16]);
    assert_eq!(
        outs[0],
        Out::Send(
            ConnId(3),
            ServerMsg::Error {
                code: ErrorCode::VersionMismatch
            }
        )
    );
    // Unknown token, empty name, wrong room.
    let outs = room.handle(
        0,
        ConnId(4),
        hello("X", Role::Player, Some(SeatToken([0; 16])), None),
        [5; 16],
    );
    assert!(outs.contains(&Out::Send(
        ConnId(4),
        ServerMsg::Error {
            code: ErrorCode::BadToken
        }
    )));
    let outs = room.handle(0, ConnId(5), hello("", Role::Player, None, None), [6; 16]);
    assert!(outs.contains(&Out::Close(ConnId(5))));
    let mut wrong = hello("X", Role::Player, None, None);
    if let ClientMsg::Hello { room: r, .. } = &mut wrong {
        *r = RoomCode("ZZZZZZ".into());
    }
    let outs = room.handle(0, ConnId(6), wrong, [7; 16]);
    assert!(outs.contains(&Out::Send(
        ConnId(6),
        ServerMsg::Error {
            code: ErrorCode::RoomNotFound
        }
    )));
    assert_eq!(room.lobby().seats.len(), 1);
}

#[test]
fn blobs_are_checked_and_forwarded() {
    let mut net = ok_lobby();
    let bytes: Vec<u8> = (0..150_000u32).map(|i| (i * 7) as u8).collect();
    let hash = BlobHash::of(&bytes);
    for (k, chunk) in bytes.chunks(50_000).enumerate() {
        net.send(
            0,
            ClientMsg::Blob {
                hash,
                offset: (k * 50_000) as u32,
                bytes: chunk.to_vec(),
            },
        );
    }
    // Bo received it in chunks that reassemble to the same bytes.
    let mut got = Vec::new();
    for m in &net.clients[1].inbox {
        if let ServerMsg::Blob {
            hash: h,
            offset,
            bytes,
        } = m
        {
            assert_eq!(*h, hash);
            assert_eq!(*offset as usize, got.len());
            got.extend_from_slice(bytes);
        }
    }
    assert_eq!(got, bytes);
    // A late joiner gets it after Welcome.
    let c = net.join("Cy", Role::Player);
    let _ = c;
    // A chunk at the wrong offset is refused.
    net.send(
        1,
        ClientMsg::Blob {
            hash: BlobHash(5),
            offset: 10,
            bytes: vec![1, 2, 3],
        },
    );
    net.settle();
    assert_eq!(last_error(&net, 1), Some(ErrorCode::TooLarge));
}

// ---------------------------------------------------------------------------------------------
// Fuzz

fn fresh(g: &mut Gen) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&g.next_u64().to_le_bytes());
    b[8..].copy_from_slice(&g.next_u64().to_le_bytes());
    b
}

fn random_msg(g: &mut Gen) -> ClientMsg {
    let seat = SeatId(g.below(8) as u8);
    match g.below(15) {
        12 => ClientMsg::WantWatchTicket,
        13 => ClientMsg::Watch {
            room: room_code(),
            proto: PROTO_VERSION,
            sim_id: SIM_ID,
            resume_seq: None,
        },
        14 => ClientMsg::WatchProof {
            member: proto::MemberId(1),
            name: "Mara".into(),
            mac: proto::WatchMac([0; 32]),
        },
        0 => hello(
            ["Ada", "", "Bo", "a-very-long-name-indeed"][g.below(4) as usize],
            if g.chance(500) {
                Role::Player
            } else {
                Role::Spectator
            },
            if g.chance(200) {
                Some(SeatToken([g.below(3) as u8; 16]))
            } else {
                None
            },
            if g.chance(300) {
                Some(g.below(50) as u32)
            } else {
                None
            },
        ),
        1 => ClientMsg::Lobby(match g.below(14) {
            0 => LobbyOp::SetReady(g.chance(500)),
            1 => LobbyOp::SetName("Zed".into()),
            2 => LobbyOp::SetTeam {
                seat,
                team: TeamId(g.below(9) as u8),
            },
            3 => LobbyOp::AddBot(proto::BotKind::Easy),
            4 => LobbyOp::AddLocalSeat,
            5 => LobbyOp::Kick(seat),
            6 => LobbyOp::SetLevel(LEVEL),
            7 | 8 => LobbyOp::Start,
            9 | 10 => LobbyOp::BlobOk(LEVEL),
            11 => LobbyOp::BlobBad(LEVEL),
            12 => LobbyOp::SetSkin {
                seat,
                skin: None,
                tombstone: sim::TombstoneMask([g.below(256) as u8; 21]),
            },
            _ => LobbyOp::AddBot(proto::BotKind::LlmHarness),
        }),
        2 => ClientMsg::Blob {
            hash: BlobHash(g.below(4).into()),
            offset: g.below(10) as u32,
            bytes: vec![0; g.below(100) as usize],
        },
        3..=5 => ClientMsg::Input {
            seat,
            turn: g.below(4) as u32,
            frames: proto::Frames(
                (0..g.below(4))
                    .map(|_| (g.input(), g.below(5) as u16))
                    .collect(),
            ),
        },
        6 | 7 => ClientMsg::TurnHash(proto::TurnHash {
            turn: g.below(4) as u32,
            tick: g.below(3) as u32,
            hash: g.below(3),
            next_seat: if g.chance(300) { None } else { Some(seat) },
        }),
        8 => ClientMsg::Concede(seat),
        9 => ClientMsg::Ephemeral(vec![1; g.below(10) as usize]),
        _ => ClientMsg::Ping,
    }
}

/// Random well-formed and garbage frames from random connections, with closes and time jumps,
/// never panic `RoomCore`, and the room's invariants hold throughout.
#[test]
fn fuzzed_message_streams_never_panic_room_core() {
    for seed in 0..300 {
        let mut g = Gen(seed * 7919);
        let mut room = new_room();
        let mut now = 0u64;
        for _ in 0..400 {
            let conn = ConnId(g.below(6) as u16);
            let outs = match g.below(10) {
                0 => {
                    let mut bytes = encode(&random_msg(&mut g));
                    // Mutate, truncate or extend.
                    match g.below(3) {
                        0 if !bytes.is_empty() => {
                            let i = g.below(bytes.len() as u64) as usize;
                            bytes[i] = g.below(256) as u8;
                        }
                        1 => bytes.truncate(g.below(bytes.len() as u64 + 1) as usize),
                        _ => bytes.extend((0..g.below(8)).map(|_| g.below(256) as u8)),
                    }
                    room.handle_bytes(now, conn, &bytes, fresh(&mut g))
                }
                1 => {
                    let bytes: Vec<u8> = (0..g.below(64)).map(|_| g.below(256) as u8).collect();
                    room.handle_bytes(now, conn, &bytes, fresh(&mut g))
                }
                2 => room.closed(now, conn),
                3 => {
                    now += g.below(20_000);
                    room.tick(now)
                }
                _ => room.handle(now, conn, random_msg(&mut g), fresh(&mut g)),
            };
            for o in &outs {
                if let Out::Send(_, msg) = o {
                    let n = encode(msg).len();
                    assert!(n <= proto::MAX_BLOB_MSG as usize);
                    assert_eq!(decode_server(&encode(msg)).as_ref(), Ok(msg));
                }
            }
            let l = room.lobby();
            assert!(l.seats.len() <= usize::from(proto::MAX_SEATS));
            assert!(l.seats.is_empty() || usize::from(l.admin.0) < l.seats.len());
            if let Some(LogEntry::Start(_)) = room.log().first() {
            } else {
                assert!(room.log().is_empty());
            }
        }
    }
}

/// Random log streams never panic `Lockstep`.
#[test]
fn fuzzed_logs_never_panic_lockstep() {
    for seed in 0..200 {
        let mut g = Gen(seed);
        let start = sim::MatchStart {
            seed,
            config: sim::MatchConfig::duel(),
            level: LEVEL,
            seats: vec![
                sim::SeatStart {
                    team: TeamId(0),
                    artificers: 1,
                    spellbook: sim::Tables::minimal().default_spellbook.clone(),
                    tombstone: sim::TombstoneMask::SOLID,
                    skin: None,
                };
                3
            ],
        };
        let mut ls = Lockstep::new(
            FakeSim::from_start(&start, FakeRules::default()),
            0,
            vec![SeatId(g.below(3) as u8)],
        );
        let mut seq = 1;
        for _ in 0..500 {
            match g.below(4) {
                0 => {
                    let entry = match g.below(5) {
                        0 => LogEntry::Ctl(Ctl::Forfeit(SeatId(g.below(4) as u8))),
                        1 => LogEntry::Ctl(Ctl::SeatLeft(SeatId(g.below(4) as u8))),
                        2 => LogEntry::Ctl(Ctl::Concede(SeatId(g.below(4) as u8))),
                        _ => LogEntry::Input {
                            seat: SeatId(g.below(3) as u8),
                            turn: g.below(6) as u32,
                            frames: proto::Frames(
                                (0..1 + g.below(3))
                                    .map(|_| (g.input(), 1 + g.below(9) as u16))
                                    .collect(),
                            ),
                        },
                    };
                    let _ = ls.on_log(seq, entry);
                    seq += 1;
                }
                1 => {
                    let _ = ls.push_local(g.input(), &mut Vec::new());
                }
                2 => {
                    ls.drain_outgoing(&mut Vec::new());
                }
                _ => {
                    ls.advance(g.below(200) as u32, &mut Vec::new());
                }
            }
        }
        // Gaps and a second Start are errors, not panics.
        assert!(
            ls.on_log(seq + 5, LogEntry::Ctl(Ctl::Forfeit(SeatId(0))))
                .is_err()
        );
        assert!(ls.on_log(seq, LogEntry::Start(start.clone())).is_err());
    }
}

#[test]
fn codec_caps_and_garbage() {
    // Oversized non-blob frame.
    let big = ClientMsg::Ephemeral(vec![0; proto::MAX_MSG as usize]);
    assert_eq!(decode_client(&encode(&big)), Err(ErrorCode::TooLarge));
    // Blob frames may use the larger cap, but not beyond it.
    let blob = ClientMsg::Blob {
        hash: LEVEL,
        offset: 0,
        bytes: vec![0; 60_000],
    };
    assert!(decode_client(&encode(&blob)).is_ok());
    let blob = ClientMsg::Blob {
        hash: LEVEL,
        offset: 0,
        bytes: vec![0; proto::MAX_BLOB_MSG as usize],
    };
    assert_eq!(decode_client(&encode(&blob)), Err(ErrorCode::TooLarge));
    // Unknown tag, empty frame, a huge length prefix with nothing behind it.
    assert_eq!(decode_client(&[200]), Err(ErrorCode::Malformed));
    assert_eq!(decode_client(&[]), Err(ErrorCode::Malformed));
    assert_eq!(
        decode_client(&[8, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]),
        Err(ErrorCode::Malformed)
    );
    // Random bytes never panic either decoder.
    let mut g = Gen(42);
    for _ in 0..20_000 {
        let bytes: Vec<u8> = (0..g.below(40)).map(|_| g.below(256) as u8).collect();
        let _ = decode_client(&bytes);
        let _ = decode_server(&bytes);
    }
}

/// `Lockstep` also drives the real `sim::Sim` (whatever its internals are): local input is
/// simulated at once and confirmed by the echo.
#[test]
fn lockstep_drives_the_real_sim() {
    let tables = std::sync::Arc::new(sim::Tables::minimal());
    let init = sim::MatchInit::duel(3, &tables);
    let s = sim::Sim::new(tables, &init).unwrap();
    let mut ls = Lockstep::new(s, 0, vec![SeatId(0), SeatId(1)]);
    let mut ev = Vec::new();
    ls.advance(100, &mut ev);
    if let Needs::Input(seat) = LockstepSim::needs(ls.sim()) {
        assert!(ls.push_local(sim::TickInput::default(), &mut ev));
        assert_eq!(ls.local_turn(), Some(seat));
    }
}

/// F2/E2 backlog: the `LLM Harness Slot` is taken only by a client presenting its claim token,
/// which only the admin receives; the token also reconnects the seat mid-match.
#[test]
fn llm_harness_slot_is_claimed_by_token_only_and_reconnects() {
    let mut net = ok_lobby();
    net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::LlmHarness));
    let l = net.room.lobby();
    assert_eq!(l.seats.len(), 3);
    assert_eq!(l.seats[2].owner, None);
    assert!(!l.seats[2].ready);
    // Only the admin hears the token; it is not in the broadcast lobby.
    let (slot, claim) = net.clients[0]
        .claims
        .last()
        .cloned()
        .expect("admin got the claim");
    assert_eq!(slot, SeatId(2));
    assert!(net.clients[1].claims.is_empty());
    assert!(!format!("{l:?}").contains(&format!("{:?}", claim.0)));
    // A tokenless player gets a seat of their own, never the slot.
    let walk_in = net.join("Mallory", Role::Player);
    let l = net.room.lobby();
    assert_eq!(l.seats.len(), 4);
    assert_eq!(l.seats[2].owner, None);
    assert_eq!(l.seats[3].owner, Some(net.clients[walk_in].conn));
    // A wrong token is refused outright.
    let mut wrong = claim.clone();
    wrong.0[0] ^= 1;
    let liar = net.join_with("Liar", Role::Player, Some(wrong));
    assert_eq!(last_error(&net, liar), Some(ErrorCode::BadToken));
    assert!(!net.clients[liar].connected);
    // The admin kicks the walk-in; the claim holder takes the slot and names it.
    net.lobby_op(0, LobbyOp::Kick(SeatId(3)));
    let llm = net.join_with("Claude", Role::Player, Some(claim.clone()));
    let l = net.room.lobby();
    assert_eq!(l.seats.len(), 3);
    assert_eq!(l.seats[2].owner, Some(net.clients[llm].conn));
    assert_eq!(l.seats[2].name, "Claude");
    assert_eq!(
        l.seats[2].kind,
        proto::SeatKind::Bot(proto::BotKind::LlmHarness)
    );
    assert_eq!(net.clients[llm].token.as_ref(), Some(&claim));
    assert!(net.clients[llm].claims.is_empty());
    // Bot think time applies to the slot; play, drop the LLM's socket mid-match, resume by token.
    net.start();
    for _ in 0..3000 {
        net.step();
    }
    net.reconnect(llm, false);
    net.play(400_000);
    assert_converged(&net);
    assert!(
        net.clients[llm].errors.is_empty(),
        "{:?}",
        net.clients[llm].errors
    );
    let played = net
        .room
        .log()
        .iter()
        .any(|e| matches!(e, LogEntry::Input { seat, .. } if *seat == SeatId(2)));
    assert!(played, "the claimed seat played");
    // A second client with the same token takes the seat over (the old connection closes).
    let again = net.join_with("Claude2", Role::Player, Some(claim));
    assert!(!net.clients[llm].connected);
    assert_eq!(
        net.room.lobby().seats[2].owner,
        Some(net.clients[again].conn)
    );
}

/// The claim token follows the admin role, and a kick that renumbers seats re-announces it.
#[test]
fn claim_tokens_follow_the_admin() {
    let mut net = Net::new(5);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.join("Cy", Role::Player);
    net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::LlmHarness));
    let (_, claim) = net.clients[0].claims[0].clone();
    // Ada closes her tab: Bo becomes admin and is told the token.
    let outs = net.room.closed(net.now, net.clients[0].conn);
    net.route(outs);
    net.settle();
    assert_eq!(net.room.lobby().admin, SeatId(1));
    assert_eq!(net.clients[1].claims, vec![(SeatId(3), claim.clone())]);
    assert!(net.clients[2].claims.is_empty());
    // Bo kicks Ada's empty seat: the slot is now seat 2 and Bo hears it again.
    net.lobby_op(1, LobbyOp::Kick(SeatId(0)));
    assert_eq!(net.room.lobby().admin, SeatId(0));
    assert_eq!(
        net.clients[1].claims.last(),
        Some(&(SeatId(2), claim.clone()))
    );
    // Bo's socket drops: Cy (the lowest owned human seat) becomes admin and hears the token;
    // Bo comes back with his seat but not the admin role, so he is not told again.
    let n = net.clients[1].claims.len();
    net.reconnect(1, true);
    net.settle();
    assert_eq!(net.room.lobby().admin, SeatId(1));
    assert_eq!(net.clients[2].claims, vec![(SeatId(2), claim)]);
    assert_eq!(net.clients[1].claims.len(), n);
}

/// Tech §4.3 (Fable's ruling): `LobbyState.llm_think_s`, set by the admin in the lobby with
/// `SetLlmThink`, clamped to 15..=`llm_think_max_s`.
#[test]
fn llm_think_is_admin_only_lobby_only_and_clamped() {
    let mut net = ok_lobby();
    assert_eq!(net.room.lobby().llm_think_s, proto::DEFAULT_LLM_THINK_S);
    assert_eq!(proto::DEFAULT_LLM_THINK_S, 120);
    net.lobby_op(1, LobbyOp::SetLlmThink(300));
    assert_eq!(last_error(&net, 1), Some(ErrorCode::NotAdmin));
    assert_eq!(net.room.lobby().llm_think_s, 120);
    for (asked, got) in [
        (300, 300),
        (5, 15),
        (0, 15),
        (15, 15),
        (600, 600),
        (601, 600),
        (u16::MAX, 600),
    ] {
        net.lobby_op(0, LobbyOp::SetLlmThink(asked));
        assert_eq!(net.room.lobby().llm_think_s, got, "asked {asked}");
        // Everyone sees it in the lobby.
        assert_eq!(net.clients[1].lobby.as_ref().unwrap().llm_think_s, got);
    }
    // The host's cap.
    let mut cfg = RoomConfig::new(room_code(), RoomKind::Relay);
    cfg.llm_think_max_s = 200;
    net.room = RoomCore::new(cfg);
    net.clients.clear();
    net.join("Ada", Role::Player);
    net.lobby_op(0, LobbyOp::SetLlmThink(500));
    assert_eq!(net.room.lobby().llm_think_s, 200);
    // Lobby only.
    net.join("Bo", Role::Player);
    net.start();
    net.lobby_op(0, LobbyOp::SetLlmThink(60));
    assert_eq!(last_error(&net, 0), Some(ErrorCode::InProgress));
    assert_eq!(net.room.lobby().llm_think_s, 200);
}

/// Ada (human) and a claimed LLM slot; `think` seconds for the slot.
fn llm_duel(think: u16) -> Net {
    let mut net = Net::new(31);
    net.join("Ada", Role::Player);
    net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::LlmHarness));
    net.lobby_op(0, LobbyOp::SetLlmThink(think));
    let (_, claim) = net.clients[0].claims[0].clone();
    net.join_with("Claude", Role::Player, Some(claim));
    net.start();
    net
}

/// The LLM slot's turn deadline carries `llm_think_s`; the human's carries none.
#[test]
fn llm_turn_deadline_uses_llm_think() {
    let (mut a, mut b) = (llm_duel(100), llm_duel(250));
    let active = |n: &Net| match n.room.phase() {
        RoomPhase::Playing { active, .. } => Some(active),
        _ => None,
    };
    // Turn 1 is Ada's: same deadline whatever the LLM allowance.
    assert_eq!(active(&a), Some(SeatId(0)));
    assert_eq!(a.room.deadline(), b.room.deadline());
    let human_slack = a.room.deadline().unwrap() - a.now;
    let mut steps = 0;
    while active(&a) != Some(SeatId(1)) {
        a.step();
        b.step();
        steps += 1;
        assert!(steps < 200_000, "the LLM seat never got a turn");
    }
    assert_eq!(active(&b), Some(SeatId(1)));
    let (da, db) = (a.room.deadline().unwrap(), b.room.deadline().unwrap());
    assert_eq!(db - da, 150_000);
    // Turn start + the same phase budget as the human's turn + 100 s.
    assert!(
        da >= a.now + 100_000 && da <= a.now + human_slack + 100_000,
        "{da} {}",
        a.now
    );
}

// ---------------------------------------------------------------------------------------------
// Room handoff: RoomCore::export / RoomCore::import (tech §4.5)

/// Lobby export/import preserves seats, tokens (including admin bots and unclaimed LLM claim
/// tokens), blobs, config and llm_think_s; clears all owners; reconnected clients resume and
/// start the match normally.
#[test]
fn handoff_lobby_round_trip_preserves_state_and_resumes() {
    let mut net = Net::new(71);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::Tactical));
    net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::LlmHarness));
    net.lobby_op(0, LobbyOp::SetLlmThink(240));
    let (_, claim) = net.clients[0].claims[0].clone();

    let level_bytes = vec![0x5Au8; 70_000];
    let level_hash = BlobHash::of(&level_bytes);
    for (i, chunk) in level_bytes.chunks(proto::room::BLOB_CHUNK).enumerate() {
        net.send(
            0,
            ClientMsg::Blob {
                hash: level_hash,
                offset: (i * proto::room::BLOB_CHUNK) as u32,
                bytes: chunk.to_vec(),
            },
        );
    }
    net.lobby_op(0, LobbyOp::SetLevel(level_hash));
    net.lobby_op(0, LobbyOp::BlobOk(level_hash));
    net.lobby_op(1, LobbyOp::BlobOk(level_hash));
    net.lobby_op(0, LobbyOp::SetReady(true));
    net.settle();

    let before = net.room.lobby();
    let exported = net.room.export(net.now);

    // Import on a fresh host with a completely different monotonic clock.
    let imported = RoomCore::import(RoomConfig::new(room_code(), RoomKind::Relay), &exported, 42)
        .expect("import lobby");
    assert!(imported.is_empty());
    assert_eq!(imported.phase(), RoomPhase::Lobby);
    let after = imported.lobby();
    assert_eq!(after.room, before.room);
    assert_eq!(after.config, before.config);
    assert_eq!(after.level, Some(level_hash));
    assert_eq!(after.admin, before.admin);
    assert_eq!(after.llm_think_s, 240);
    assert_eq!(after.seats.len(), 4);
    for (a, b) in after.seats.iter().zip(&before.seats) {
        assert_eq!(a.owner, None);
        assert_eq!(a.name, b.name);
        assert_eq!(a.team, b.team);
        assert_eq!(a.kind, b.kind);
        assert_eq!(a.ready, b.ready);
        assert_eq!(a.level_ack, b.level_ack);
    }

    // Move the room onto the new host; Ada & Bo reconnect by token, LLM claims with its token.
    net.room = imported;
    net.now = 42;
    net.clients[0].claims.clear();
    for i in [1, 0] {
        // Non-admin reconnects first: admin stays Ada (seat 0).
        let c = &mut net.clients[i];
        c.connected = true;
        c.inbox.clear();
        c.outbox.clear();
        c.conn = ConnId(net.next_conn);
        net.next_conn += 1;
        let msg = hello(&c.name.clone(), c.role, c.token.clone(), None);
        net.send(i, msg);
    }
    net.settle();
    assert_eq!(net.room.lobby().admin, SeatId(0));
    // Admin reclaimed her human seat + Tactical bot seat and re-received the LLM claim token.
    assert_eq!(net.clients[0].owned(), vec![SeatId(0), SeatId(2)]);
    assert_eq!(net.clients[0].claims, vec![(SeatId(3), claim.clone())]);
    // LLM client claims the slot, acks the level (which was forwarded from imported blobs), readies.
    let llm = net.join_with("Claude", Role::Player, Some(claim));
    net.lobby_op(llm, LobbyOp::BlobOk(level_hash));
    net.lobby_op(llm, LobbyOp::SetReady(true));
    net.lobby_op(1, LobbyOp::SetReady(true));
    net.lobby_op(0, LobbyOp::Start);
    assert!(matches!(net.room.phase(), RoomPhase::Playing { .. }));
}

/// Mid-match export/import stores the turn deadline as time remaining, restarts both the leave
/// grace and turn deadline from the new `now`, preserves log/hashes/canon, and lets reconnected
/// clients finish the match with identical trails.
#[test]
fn handoff_playing_restarts_deadlines_and_finishes_match() {
    let mut net = Net::new(88);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.start();

    // Advance into turn 2 so canon, log and turn state are non-trivial.
    let mut steps = 0;
    while !matches!(net.room.phase(), RoomPhase::Playing { turn, .. } if turn >= 2) {
        net.step();
        steps += 1;
        assert!(steps < 200_000, "match never reached turn 2");
    }
    net.settle();

    // Export at a high monotonic timestamp on the old Machine.
    net.now = 90_000;
    let old_deadline = net.room.deadline().expect("active turn deadline");
    // Give ourselves a known remaining budget by stepping if needed.
    let export_now = old_deadline.saturating_sub(12_345);
    let expected_remaining = old_deadline.saturating_sub(export_now);
    let old_phase = net.room.phase();
    let old_log = net.room.log().to_vec();
    let bytes = net.room.export(export_now);

    // Import on a fresh Machine whose clock is only at 500 ms.
    let import_now = 500;
    let cfg = RoomConfig::new(room_code(), RoomKind::Relay);
    let leave_grace = cfg.leave_grace_ms;
    let away_grace = cfg.away_grace_ms;
    let imported = RoomCore::import(cfg, &bytes, import_now).expect("import playing");
    assert!(imported.is_empty());
    assert_eq!(imported.phase(), old_phase);
    assert_eq!(imported.log(), old_log.as_slice());
    assert_eq!(imported.deadline(), Some(import_now + expected_remaining));
    assert!(imported.lobby().seats.iter().all(|s| s.owner.is_none()));

    // Verify both graces restarted at `import_now`: 1 ms before leave_grace, no Forfeit or
    // SeatLeft; at `import_now + leave_grace`, the active seat forfeits (no SeatLeft yet);
    // at `import_now + away_grace`, both ownerless seats log SeatLeft.
    let active_seat = match old_phase {
        RoomPhase::Playing { active, .. } => active,
        _ => panic!("expected playing"),
    };
    let mut grace_check = imported.clone();
    assert!(grace_check.tick(import_now + leave_grace - 1).is_empty());
    assert_eq!(grace_check.log().len(), old_log.len());
    let outs = grace_check.tick(import_now + leave_grace);
    assert!(outs.is_empty()); // no conns to broadcast to
    assert_eq!(
        grace_check.log()[old_log.len()..],
        [LogEntry::Ctl(Ctl::Forfeit(active_seat))]
    );
    assert!(grace_check.tick(import_now + away_grace - 1).is_empty());
    assert_eq!(grace_check.log().len(), old_log.len() + 1);
    let outs = grace_check.tick(import_now + away_grace);
    assert!(outs.is_empty());
    let left_count = grace_check
        .log()
        .iter()
        .skip(old_log.len())
        .filter(|e| matches!(e, LogEntry::Ctl(Ctl::SeatLeft(_))))
        .count();
    assert_eq!(left_count, 2);

    // Swap in the imported room and reconnect both players via the ordinary resume path.
    net.room = imported;
    net.now = import_now + 200;
    for i in 0..net.clients.len() {
        let c = &mut net.clients[i];
        c.connected = true;
        c.inbox.clear();
        c.outbox.clear();
        c.conn = ConnId(net.next_conn);
        net.next_conn += 1;
        let ls = c.ls.as_mut().unwrap();
        ls.resync();
        let resume = Some(ls.next_seq() - 1);
        let msg = hello(&c.name.clone(), c.role, c.token.clone(), resume);
        net.send(i, msg);
    }
    net.settle();

    // Finish the match and confirm all clients converge with identical trails and zero desyncs.
    let mut steps = 0;
    while !net.done() {
        net.step();
        steps += 1;
        assert!(steps < 500_000, "match never finished after handoff");
    }
    net.settle();
    for c in &mut net.clients {
        c.frame();
    }
    assert_eq!(net.room.phase(), RoomPhase::Over);
    assert!(net.room.desyncs().is_empty());
    let l0 = net.clients[0].ls.as_ref().unwrap();
    assert!(l0.outcome().is_some());
    for c in &net.clients[1..] {
        let l = c.ls.as_ref().unwrap();
        assert_eq!(l.outcome(), l0.outcome());
        assert_eq!(l.hash_trail(), l0.hash_trail());
    }
}

/// Export/import refuses version mismatches (handoff version, PROTO_VERSION, sim_id), wrong room
/// code, corrupt blobs, truncation, trailing bytes, and arbitrary fuzz bytes without panicking.
#[test]
fn handoff_import_refuses_version_mismatch_and_malformed_bytes() {
    // Protocol 8 carries display labels and level capacity in the room handoff.
    assert_eq!(PROTO_VERSION, 12);
    assert_eq!(HANDOFF_VERSION, 2);

    let mut net = Net::new(19);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.start();
    let valid = net.room.export(net.now);

    // Wrong handoff version -> VersionMismatch.
    let mut bad_hv = valid.clone();
    bad_hv[4..6].copy_from_slice(&(HANDOFF_VERSION + 1).to_le_bytes());
    assert_eq!(
        RoomCore::import(RoomConfig::new(room_code(), RoomKind::Relay), &bad_hv, 0).unwrap_err(),
        ImportError::VersionMismatch
    );

    // Wrong PROTO_VERSION, newer or older (a PROTO 6 room from before `Act::Respawn`).
    for pv in [PROTO_VERSION + 1, PROTO_VERSION - 1] {
        let mut bad_pv = valid.clone();
        bad_pv[6..8].copy_from_slice(&pv.to_le_bytes());
        assert_eq!(
            RoomCore::import(RoomConfig::new(room_code(), RoomKind::Relay), &bad_pv, 0)
                .unwrap_err(),
            ImportError::VersionMismatch
        );
    }

    // Mismatched sim_id -> VersionMismatch.
    let mut wrong_sim = RoomConfig::new(room_code(), RoomKind::Relay);
    wrong_sim.sim_id = Some(SIM_ID ^ 1);
    assert_eq!(
        RoomCore::import(wrong_sim, &valid, 0).unwrap_err(),
        ImportError::VersionMismatch
    );

    // Wrong room code -> Malformed.
    assert_eq!(
        RoomCore::import(
            RoomConfig::new(RoomCode("ZZZZZZ".into()), RoomKind::Relay),
            &valid,
            0
        )
        .unwrap_err(),
        ImportError::Malformed
    );

    // Bad magic, truncated, trailing bytes -> Malformed.
    let mut bad_magic = valid.clone();
    bad_magic[0] ^= 0xff;
    assert_eq!(
        RoomCore::import(RoomConfig::new(room_code(), RoomKind::Relay), &bad_magic, 0).unwrap_err(),
        ImportError::Malformed
    );
    assert_eq!(
        RoomCore::import(
            RoomConfig::new(room_code(), RoomKind::Relay),
            &valid[..valid.len() - 1],
            0
        )
        .unwrap_err(),
        ImportError::Malformed
    );
    let mut trailing = valid.clone();
    trailing.push(0);
    assert_eq!(
        RoomCore::import(RoomConfig::new(room_code(), RoomKind::Relay), &trailing, 0).unwrap_err(),
        ImportError::Malformed
    );

    // Random and mutated inputs never panic.
    let mut g = Gen(12345);
    for _ in 0..200 {
        let len = g.below(128) as usize;
        let junk: Vec<u8> = (0..len).map(|_| g.next_u64() as u8).collect();
        let _ = RoomCore::import(RoomConfig::new(room_code(), RoomKind::Relay), &junk, 0);
        let mut mutated = valid.clone();
        let at = g.below(mutated.len() as u64) as usize;
        mutated[at] ^= 1 << g.below(8);
        let _ = RoomCore::import(RoomConfig::new(room_code(), RoomKind::Relay), &mutated, 0);
    }
}

/// Partial `TurnHash` votes and recent canonical turn hashes survive export/import.
#[test]
fn handoff_preserves_partial_hash_votes_and_canon_desync_check() {
    let mut net = Net::new(44);
    net.join("Ada", Role::Player);
    net.join("Bo", Role::Player);
    net.join("Cy", Role::Player);
    net.start();

    // Advance past turn 0 so turn 0 is in `canon`.
    let mut steps = 0;
    while !matches!(net.room.phase(), RoomPhase::Playing { turn, .. } if turn >= 1) {
        net.step();
        steps += 1;
        assert!(steps < 200_000);
    }
    net.settle();
    let RoomPhase::Playing { turn: cur_turn, .. } = net.room.phase() else {
        panic!("expected playing");
    };
    let turn0_hash = net.clients[0].ls.as_ref().unwrap().hash_trail()[0];

    // Record one vote for `cur_turn` from Ada before export (1 of 3 -> no quorum yet).
    let vote = proto::TurnHash {
        turn: cur_turn,
        tick: 999,
        hash: 0xDEAD_BEEF,
        next_seat: Some(SeatId(1)),
    };
    net.send(0, ClientMsg::TurnHash(vote));
    assert!(matches!(net.room.phase(), RoomPhase::Playing { turn, .. } if turn == cur_turn));

    let bytes = net.room.export(net.now);
    let mut imported =
        RoomCore::import(RoomConfig::new(room_code(), RoomKind::Relay), &bytes, 1000)
            .expect("import");
    let mut next_conn = 50u16;
    let mut reconn = |i: usize, room: &mut RoomCore| -> ConnId {
        let id = ConnId(next_conn);
        next_conn += 1;
        let c = &net.clients[i];
        let _ = room.handle(
            1000,
            id,
            hello(&c.name, c.role, c.token.clone(), Some(0)),
            [0u8; 16],
        );
        id
    };
    let _c0 = reconn(0, &mut imported);
    let c1 = reconn(1, &mut imported);
    let c2 = reconn(2, &mut imported);

    // Late dissenting hash for turn 0 (in `canon`) from Cy still triggers Desync.
    let mut wrong_turn0 = turn0_hash;
    wrong_turn0.hash ^= 1;
    let outs = imported.handle(1010, c2, ClientMsg::TurnHash(wrong_turn0), [0u8; 16]);
    assert!(
        outs.iter()
            .any(|o| matches!(o, Out::Send(c, ServerMsg::Desync { turn: 0 }) if *c == c2))
    );

    // Bo's matching vote combines with Ada's pre-handoff vote (2 of 2 remaining) -> quorum!
    let _ = imported.handle(1020, c1, ClientMsg::TurnHash(vote), [0u8; 16]);
    assert_eq!(
        imported.phase(),
        RoomPhase::Playing {
            turn: cur_turn + 1,
            active: SeatId(1),
        }
    );
}

#[test]
fn a_peer_without_named_books_and_level_capacity_is_refused_at_hello() {
    let mut room = new_room();
    let mut old = hello("Previous", Role::Player, None, None);
    if let ClientMsg::Hello { proto, .. } = &mut old {
        *proto = 7;
    }
    let outs = room.handle(0, ConnId(1), old, [2; 16]);
    assert!(outs.contains(&Out::Send(
        ConnId(1),
        ServerMsg::Error {
            code: ErrorCode::VersionMismatch
        }
    )));
    assert!(outs.contains(&Out::Close(ConnId(1))));
    assert!(room.lobby().seats.iter().all(|s| s.owner.is_none()));
}

#[test]
fn a_room_with_walking_dummies_requires_protocol_ten() {
    let mut room = new_room();
    let mut old = hello("Old", Role::Player, None, None);
    if let ClientMsg::Hello { proto, .. } = &mut old {
        *proto = 9;
    }
    let outs = room.handle(0, ConnId(1), old, [2; 16]);
    assert!(outs.contains(&Out::Send(
        ConnId(1),
        ServerMsg::Error {
            code: ErrorCode::VersionMismatch
        }
    )));
    assert!(outs.contains(&Out::Close(ConnId(1))));
    for on in [false, true] {
        let op = sim::SandboxOp::WalkDummies(on);
        assert_eq!(encode(&op), [5, u8::from(on)]);
        let input = sim::TickInput {
            act: Some(sim::Act::Sandbox(op)),
            ..Default::default()
        };
        assert_eq!(
            proto::decode::<sim::TickInput>(&encode(&input)).ok(),
            Some(input)
        );
    }
}

#[test]
fn a_peer_from_before_act_respawn_is_refused_at_hello() {
    // PROTO 7 appended `Act::Respawn` (Live Trial pick-anywhere respawn). A PROTO 6 peer cannot
    // decode it, so the room refuses that peer before it joins.
    assert_eq!(PROTO_VERSION, 12);
    let mut room = new_room();
    let mut old = hello("Old", Role::Player, None, None);
    if let ClientMsg::Hello { proto, .. } = &mut old {
        *proto = 6;
    }
    let outs = room.handle(0, ConnId(1), old, [2; 16]);
    assert_eq!(
        outs[0],
        Out::Send(
            ConnId(1),
            ServerMsg::Error {
                code: ErrorCode::VersionMismatch
            }
        )
    );
    assert!(outs.contains(&Out::Close(ConnId(1))));
    assert!(room.lobby().seats.iter().all(|s| s.owner.is_none()));

    // Appended last: earlier actions keep their wire tags, and the pick round-trips.
    assert_eq!(encode(&sim::Act::EndTurn), [2]);
    let pick = sim::TickInput {
        act: Some(sim::Act::Respawn { x: 300, y: 120 }),
        ..sim::TickInput::default()
    };
    let bytes = encode(&pick);
    assert_eq!(proto::decode::<sim::TickInput>(&bytes).ok(), Some(pick));
    assert_eq!(encode(&sim::Act::Respawn { x: 1, y: 2 })[0], 5);
}

/// `PROTO_VERSION` can stay the same while a sim release appends an act that older clients cannot
/// decode, because the room compares `sim_id` in the same breath. A tab from before the release
/// gets the "reload" answer and nothing else: not on joining, not on coming back with its token in
/// the middle of a match, and not after the room moved to another machine.
#[test]
fn a_client_of_the_previous_sim_is_told_to_reload_before_it_sees_any_act() {
    let content = 0xC0FFEE;
    let (now, before) = (
        proto::replay_file::compute_sim_id(sim::SIM_VERSION, content),
        proto::replay_file::compute_sim_id(sim::SIM_VERSION - 1, content),
    );
    assert_ne!(now, before);
    let say = |name: &str, id: u64, token: Option<SeatToken>| {
        let mut h = hello(name, Role::Player, token, Some(0));
        if let ClientMsg::Hello { sim_id, .. } = &mut h {
            *sim_id = id;
        }
        h
    };
    let told_to_reload = |outs: &[Out], conn: ConnId| {
        assert_eq!(
            outs,
            [
                Out::Send(
                    conn,
                    ServerMsg::Error {
                        code: ErrorCode::VersionMismatch
                    }
                ),
                Out::Close(conn)
            ]
        );
    };
    for live in [false, true] {
        let mut room = new_room();
        let mut token = None;
        for (i, name) in ["Ada", "Bo"].into_iter().enumerate() {
            let conn = ConnId(i as u16 + 1);
            for out in room.handle(0, conn, say(name, now, None), [i as u8 + 1; 16]) {
                if let Out::Send(_, ServerMsg::Welcome { token: t, .. }) = out
                    && i == 0
                {
                    token = t;
                }
            }
        }
        let token = token.expect("Ada was welcomed");
        // In the lobby, and again once the match runs and its log has acts.
        told_to_reload(
            &room.handle(1, ConnId(9), say("Cy", before, None), [9; 16]),
            ConnId(9),
        );
        let op = |room: &mut RoomCore, conn: u16, op: LobbyOp| {
            room.handle(2, ConnId(conn), ClientMsg::Lobby(op), [0; 16])
        };
        if live {
            let mut cfg = room.lobby().config.clone();
            cfg.mode = sim::MatchMode::Live;
            op(&mut room, 1, LobbyOp::SetConfig(cfg));
        }
        op(&mut room, 1, LobbyOp::SetLevel(LEVEL));
        for conn in [1, 2] {
            op(&mut room, conn, LobbyOp::BlobOk(LEVEL));
            op(&mut room, conn, LobbyOp::SetReady(true));
        }
        op(&mut room, 1, LobbyOp::Start);
        assert_ne!(room.phase(), RoomPhase::Lobby, "live {live}: it started");
        told_to_reload(
            &room.handle(
                3,
                ConnId(8),
                say("Ada", before, Some(token.clone())),
                [8; 16],
            ),
            ConnId(8),
        );
        assert!(
            room.lobby().seats[0].owner == Some(ConnId(1)),
            "the refused tab takes nothing over"
        );
        // The current build comes back with the same token.
        let outs = room.handle(4, ConnId(7), say("Ada", now, Some(token)), [7; 16]);
        assert!(matches!(
            outs.iter().find(|o| matches!(o, Out::Send(ConnId(7), _))),
            Some(Out::Send(_, ServerMsg::Welcome { .. }))
        ));
    }
}

/// `SandboxOp::PaintStroke` came with SIM 39, last in its list. What older logs hold keeps its
/// bytes, and the longest stroke fits easily in a message with a full bundle of them.
#[test]
fn a_paint_stroke_leaves_older_actions_as_they_were() {
    use sim::{Act, MatId, SandboxOp};
    let wire = |op| encode(&Act::Sandbox(op));
    let paint = SandboxOp::Paint {
        x: 1,
        y: 2,
        mat: MatId(3),
        radius: 4,
    };
    assert_eq!(wire(paint), [3, 0, 1, 2, 3, 4]);
    assert_eq!(wire(SandboxOp::SpawnDummy { x: 1, y: 2 }), [3, 1, 1, 2]);
    assert_eq!(wire(SandboxOp::NoCooldowns(true)), [3, 2, 1]);
    let artificer = sim::ArtificerId(5);
    assert_eq!(wire(SandboxOp::Control { artificer }), [3, 3, 5]);

    let far = [(1023, 511); sim::STROKE_MAX_PTS];
    let input = sim::TickInput {
        act: Some(Act::Sandbox(SandboxOp::PaintStroke {
            stroke: sim::Stroke::from_slice(&far).unwrap(),
            mat: MatId(3),
            radius: 4,
        })),
        ..sim::TickInput::default()
    };
    let bytes = encode(&input);
    assert_eq!(bytes[bytes.len() - 67 - 2..][..2], [3, 4]);
    assert!(bytes.len() * proto::MAX_SEAT_QUEUE_TICKS < proto::MAX_MSG as usize);
    assert_eq!(proto::decode::<sim::TickInput>(&bytes).ok(), Some(input));
}

/// Lobby `[Ada, Bo, Cy]` with a level, everyone's page connected.
fn three_in_a_lobby() -> Net {
    let mut net = ok_lobby();
    net.join("Cy", Role::Player);
    net.lobby_op(0, LobbyOp::SetLevel(LEVEL));
    for i in 0..3 {
        net.lobby_op(i, LobbyOp::BlobOk(LEVEL));
        net.lobby_op(i, LobbyOp::SetReady(true));
    }
    net
}

fn names(net: &Net) -> Vec<String> {
    let seats = net.room.lobby().seats;
    seats.into_iter().map(|s| s.name).collect()
}

/// Client `i`'s page is gone. The others stay connected through `ms`, then the room ticks.
fn away(net: &mut Net, i: usize, ms: u64) {
    let conn = net.clients[i].conn;
    let outs = net.room.closed(net.now, conn);
    net.clients[i].connected = false;
    net.route(outs);
    net.settle();
    hold(net, ms);
}

fn hold(net: &mut Net, ms: u64) {
    let until = net.now + ms;
    while net.now < until {
        net.now = (net.now + 5_000).min(until);
        for i in 0..net.clients.len() {
            if net.clients[i].connected {
                net.send(i, ClientMsg::Ping);
            }
        }
        let outs = net.room.tick(net.now);
        net.route(outs);
        net.settle();
    }
}

fn return_with_token(net: &mut Net, i: usize) {
    let (name, token) = (net.clients[i].name.clone(), net.clients[i].token.clone());
    net.clients[i].conn = ConnId(net.next_conn);
    net.next_conn += 1;
    net.clients[i].connected = true;
    net.clients[i].errors.clear();
    net.send(i, hello(&name, Role::Player, token, None));
    net.settle();
}

#[test]
fn leaving_the_lobby_frees_the_seat_and_hands_on_the_host_and_bots() {
    let mut net = three_in_a_lobby();
    net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::Tactical));
    net.send(0, ClientMsg::LeaveSeat(SeatId(0)));
    net.settle();
    assert!(!net.clients[0].connected, "the room closes the connection");
    assert_eq!(names(&net), ["Bo", "Cy", "Tactical Bot"]);
    let l = net.room.lobby();
    let bo = Some(net.clients[1].conn);
    assert_eq!((l.admin, l.seats[2].owner), (SeatId(0), bo));
    // Nobody has to be removed before the others can play.
    net.lobby_op(1, LobbyOp::Start);
    assert!(net.room.lobby().started);
}

#[test]
fn nobody_can_free_another_players_seat_and_a_match_keeps_every_seat() {
    let mut net = three_in_a_lobby();
    net.lobby_op(0, LobbyOp::AddBot(proto::BotKind::Easy));
    for (from, seat) in [(1, 0), (1, 2), (0, 1), (0, 3), (1, 9), (1, 255)] {
        net.send(from, ClientMsg::LeaveSeat(SeatId(seat)));
        net.settle();
        assert_eq!(last_error(&net, from), Some(ErrorCode::NotAdmin));
        assert_eq!(names(&net), ["Ada", "Bo", "Cy", "Easy Bot"]);
    }
    let watcher = net.join("Eve", Role::Spectator);
    assert!(!net.clients[watcher].connected);
    net.settle();
    assert_eq!(net.room.lobby().seats.len(), 4);
    net.lobby_op(0, LobbyOp::Start);
    net.send(1, ClientMsg::LeaveSeat(SeatId(1)));
    net.settle();
    assert_eq!(last_error(&net, 1), Some(ErrorCode::InProgress));
    let l = net.room.lobby();
    assert_eq!(l.seats[1].owner, Some(net.clients[1].conn));
}

#[test]
fn an_absent_player_gives_up_the_lobby_seat_after_two_minutes() {
    // A page from before `LeaveSeat` only closes its connection: the same rule.
    let mut net = three_in_a_lobby();
    let book = net.room.lobby().seats[2].clone();
    away(&mut net, 2, 119_999);
    assert_eq!(names(&net), ["Ada", "Bo", "Cy"]);
    net.lobby_op(0, LobbyOp::Start);
    assert_eq!(last_error(&net, 0), Some(ErrorCode::CannotStart));
    hold(&mut net, 1);
    assert_eq!(names(&net), ["Ada", "Bo"]);
    // Long after: the next free seat, as they left it, and they say Ready again.
    let dee = net.join("Dee", Role::Player);
    hold(&mut net, 600_000);
    return_with_token(&mut net, 2);
    assert_eq!(names(&net), ["Ada", "Bo", "Dee", "Cy"]);
    let l = net.room.lobby();
    assert_eq!(l.seats[3].level_ack, book.level_ack);
    assert!(!l.seats[3].ready);
    let mut teams: Vec<_> = l.seats.iter().map(|s| s.team).collect();
    teams.sort_unstable();
    teams.dedup();
    assert_eq!(teams.len(), 4, "nobody lands on a stranger's team");
    assert!(net.clients[dee].errors.is_empty());
    // Once the others have begun, the seat is gone and the room says why.
    away(&mut net, 2, 120_000);
    net.lobby_op(dee, LobbyOp::BlobOk(LEVEL));
    net.lobby_op(dee, LobbyOp::SetReady(true));
    net.lobby_op(0, LobbyOp::Start);
    assert!(net.room.lobby().started);
    return_with_token(&mut net, 2);
    assert_eq!(last_error(&net, 2), Some(ErrorCode::InProgress));
}

#[test]
fn a_return_in_the_second_the_seat_is_freed_never_fails() {
    for tick_first in [false, true] {
        let mut net = three_in_a_lobby();
        away(&mut net, 1, 119_999);
        net.now += 1;
        if tick_first {
            let outs = net.room.tick(net.now);
            net.route(outs);
        }
        return_with_token(&mut net, 1);
        let outs = net.room.tick(net.now);
        net.route(outs);
        net.settle();
        hold(&mut net, 300_000);
        assert_eq!(net.clients[1].errors, []);
        let l = net.room.lobby();
        let mine: Vec<_> = l
            .seats
            .iter()
            .filter(|s| s.owner == Some(net.clients[1].conn))
            .collect();
        assert_eq!(
            (l.seats.len(), mine.len()),
            (3, 1),
            "tick first: {tick_first}"
        );
        assert_eq!(mine[0].name, "Bo");
    }
}

#[test]
fn a_lobby_nobody_waits_in_keeps_its_seats_and_a_kick_is_final() {
    let mut net = three_in_a_lobby();
    for i in 0..3 {
        away(&mut net, i, 0);
    }
    hold(&mut net, 140_000);
    assert_eq!(names(&net), ["Ada", "Bo", "Cy"]);
    // The first one back is the host, whoever was it before.
    return_with_token(&mut net, 0);
    assert_eq!(net.clients[0].errors, []);
    hold(&mut net, 1);
    assert_eq!(net.room.lobby().admin, SeatId(0));
    return_with_token(&mut net, 1);
    assert_eq!(names(&net), ["Ada", "Bo"]);
    hold(&mut net, 1_500);
    net.lobby_op(0, LobbyOp::Kick(SeatId(1)));
    return_with_token(&mut net, 1);
    assert_eq!(last_error(&net, 1), Some(ErrorCode::BadToken));
}

#[test]
fn a_flood_of_joins_and_leaves_leaves_nothing_behind() {
    let mut room = new_room();
    let keep = |n: u16| {
        let mut b = [0; 16];
        b[..2].copy_from_slice(&n.to_le_bytes());
        b
    };
    room.handle(
        0,
        ConnId(1),
        hello("Ada", Role::Player, None, None),
        keep(1),
    );
    let size = room.export(0).len();
    let mut now = 0;
    for n in 2..3_000 {
        let c = ConnId(n);
        room.handle(now, c, hello("Bo", Role::Player, None, None), keep(n));
        assert_eq!(room.lobby().seats.len(), 2);
        // Half leave properly, half just vanish.
        if n % 2 == 0 {
            let outs = room.handle(now, c, ClientMsg::LeaveSeat(SeatId(1)), keep(n));
            assert!(outs.contains(&Out::Close(c)));
            // A closed connection has no seat to give up and no second message.
            room.handle(now, c, ClientMsg::LeaveSeat(SeatId(0)), keep(n));
        } else {
            room.closed(now, c);
            for _ in 0..24 {
                now += 5_000;
                room.handle(now, ConnId(1), ClientMsg::Ping, keep(n));
                room.tick(now);
            }
        }
        assert_eq!(room.lobby().seats.len(), 1);
    }
    // At most a full room of freed seats is remembered.
    let grown = room.export(now).len() - size;
    assert!(grown < 6 * size.max(100), "{grown} bytes over {size}");
}

#[test]
fn a_freed_seat_survives_the_move_to_a_new_server() {
    let mut net = three_in_a_lobby();
    away(&mut net, 2, 120_000);
    let bytes = net.room.export(net.now);
    let cfg = RoomConfig::new(room_code(), RoomKind::Relay);
    net.room = RoomCore::import(cfg, &bytes, net.now).unwrap();
    for i in 0..2 {
        return_with_token(&mut net, i);
    }
    // Cy still does not come: the new server frees the seat in its own time.
    hold(&mut net, 120_000);
    assert_eq!(names(&net), ["Ada", "Bo"]);
    return_with_token(&mut net, 2);
    assert_eq!(net.clients[2].errors, []);
    assert_eq!(names(&net), ["Ada", "Bo", "Cy"]);
}

#[test]
fn a_press_on_a_row_that_just_moved_never_hits_somebody_else() {
    // Ada presses Kick on Cy's row 2 (or changes their team) while Bo leaves: row 2 is Dee now.
    let ops = [
        LobbyOp::Kick(SeatId(2)),
        LobbyOp::SetTeam {
            seat: SeatId(2),
            team: TeamId(0),
        },
    ];
    for op in ops {
        let mut net = three_in_a_lobby();
        let dee = net.join("Dee", Role::Player);
        net.send(1, ClientMsg::LeaveSeat(SeatId(1)));
        net.settle();
        let before = net.room.lobby();
        net.now += 1_499;
        net.lobby_op(0, op.clone());
        assert_eq!(net.room.lobby(), before, "{op:?}");
        assert!(net.clients[dee].connected);
        assert!(net.clients[0].errors.is_empty(), "the press does nothing");
        // Rows above the gap never moved, and a moment later every row means itself again.
        net.lobby_op(
            0,
            LobbyOp::SetTeam {
                seat: SeatId(0),
                team: TeamId(5),
            },
        );
        assert_eq!(net.room.lobby().seats[0].team, TeamId(5));
        net.now += 1;
        net.lobby_op(0, op);
        assert_ne!(net.room.lobby().seats, before.seats);
    }
    // The host's own kick moves the rows too, and the host saw to that: two in a row work.
    let mut net = three_in_a_lobby();
    net.lobby_op(0, LobbyOp::Kick(SeatId(1)));
    net.lobby_op(0, LobbyOp::Kick(SeatId(1)));
    assert_eq!(names(&net), ["Ada"]);
}

#[test]
fn a_book_chosen_while_the_rows_move_reaches_its_owner() {
    let book = |name: &str| sim::Spellbook {
        name: name.into(),
        spell_names: Default::default(),
        spells: core::array::from_fn(|_| sim::SpellRef(Vec::new())),
        ultimates: core::array::from_fn(|_| sim::SpellRef(Vec::new())),
        swift: sim::UtilityId(0),
    };
    let mut net = three_in_a_lobby();
    net.join("Dee", Role::Player);
    // Cy still believes to sit on 2, and Dee on 3, when Bo leaves.
    net.send(1, ClientMsg::LeaveSeat(SeatId(1)));
    net.settle();
    for (i, old, name) in [(2, 2, "Cy's"), (3, 3, "Dee's")] {
        let spellbook = book(name);
        let seat = SeatId(old);
        net.lobby_op(i, LobbyOp::SetSpellbook { seat, spellbook });
        assert!(net.clients[i].errors.is_empty());
    }
    let books = |net: &Net| -> Vec<Option<String>> {
        let seats = net.room.lobby().seats;
        let name = |s: proto::LobbySeat| s.spellbook.map(|b| b.name);
        seats.into_iter().map(name).collect()
    };
    let want = [None, Some("Cy's".to_owned()), Some("Dee's".to_owned())];
    assert_eq!(books(&net), want);
    // Cy has seen the move and says 1, Dee's seat stays Dee's.
    let (seat, spellbook) = (SeatId(1), book("New"));
    net.lobby_op(2, LobbyOp::SetSpellbook { seat, spellbook });
    assert_eq!(books(&net)[1].as_deref(), Some("New"));
    // Without a move, someone else's seat is refused as ever.
    net.now += 1_500;
    let (seat, spellbook) = (SeatId(2), book("Mine"));
    net.lobby_op(2, LobbyOp::SetSpellbook { seat, spellbook });
    assert_eq!(last_error(&net, 2), Some(ErrorCode::NotAdmin));
    assert_eq!(books(&net)[2].as_deref(), Some("Dee's"));
}
