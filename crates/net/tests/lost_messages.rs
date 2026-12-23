//! What a stalled connection, a frozen page, a reload and a crowd of local seats do to a room that
//! refuses messages over its rate limit: real `Session`s against a `RoomHost`, on one clock.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use net::testkit::FakeFactory;
use net::{
    Failure, Loopback, RoomHost, SendError, Session, SessionConfig, SessionEvent, SessionState,
    Transport, TransportEvent, TransportKind,
};
use proto::testkit::{FakeRules, FakeSim};
use proto::{
    Act, BotKind, ClientMsg, ErrorCode, LobbyOp, LockstepSim, LogEntry, MatchMode, Role, RoomCode,
    RoomConfig, RoomKind, RoomPhase, SeatId, TickInput,
};

const ROOM: &str = "ABC123";
/// On the way to the room. The way back takes a frame.
const DELAY_MS: u64 = 100;

/// Messages on their way, with the time each arrives.
type Held = Rc<RefCell<VecDeque<(u64, Vec<u8>)>>>;

/// A link that can hold everything back, as a mobile network does, and lose nothing: once it
/// moves again, all of it arrives together.
struct Link {
    inner: Loopback,
    stalled: Rc<Cell<bool>>,
    /// Sent, with the time each arrives.
    held: Held,
    clock: Rc<Cell<u64>>,
    before: Rc<RefCell<Option<Junk>>>,
}

/// Which message to have refused: what is sent just before it uses up the room's allowance.
struct Junk {
    before: fn(&ClientMsg) -> bool,
    again: bool,
}

impl Link {
    fn release(&mut self) {
        while !self.stalled.get()
            && self
                .held
                .borrow()
                .front()
                .is_some_and(|(at, _)| *at <= self.clock.get())
        {
            let (_, m) = self.held.borrow_mut().pop_front().unwrap();
            let _ = self.inner.send(&m);
        }
    }
}

impl Transport for Link {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        self.release();
        let mut junk = self.before.borrow_mut();
        let msg = proto::decode_client(bytes).unwrap();
        if junk.as_ref().is_some_and(|j| (j.before)(&msg)) {
            for _ in 0..200 {
                let junk = proto::encode(&ClientMsg::Ephemeral(vec![1]));
                self.held
                    .borrow_mut()
                    .push_back((self.clock.get() + DELAY_MS, junk));
            }
            if !junk.as_ref().is_some_and(|j| j.again) {
                *junk = None;
            }
        }
        self.held
            .borrow_mut()
            .push_back((self.clock.get() + DELAY_MS, bytes.to_vec()));
        Ok(())
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        self.release();
        if self.stalled.get() {
            return None;
        }
        self.inner.poll()
    }
    fn close(&mut self) {
        self.inner.close();
    }
}

type Sess = Session<Link, FakeSim, FakeFactory>;

struct Client {
    s: Sess,
    stalled: Rc<Cell<bool>>,
    junk: Rc<RefCell<Option<Junk>>>,
    held: Held,
    events: Vec<SessionEvent>,
    /// Milliseconds of play owed, as the page counts them (`Net::step`).
    owed: u64,
    /// The next local tick casts.
    cast: bool,
    frozen: bool,
}

struct World {
    host: RoomHost<Loopback>,
    pending: Rc<RefCell<Vec<Loopback>>>,
    now: u64,
    clock: Rc<Cell<u64>>,
    c: Vec<Client>,
    rules: FakeRules,
}

/// Turns of the length the game has: 20 s to act.
fn long_turns() -> FakeRules {
    FakeRules {
        intro: 60,
        action: 1200,
        retreat: 180,
        chaos: 90,
        resolve: 60,
        turn_limit: 6,
    }
}

impl World {
    fn new(kind: RoomKind, rules: FakeRules) -> World {
        let mut n = 0u8;
        World {
            host: RoomHost::new(
                RoomConfig::new(RoomCode(ROOM.into()), kind),
                Box::new(move || {
                    n = n.wrapping_add(1);
                    [n; 16]
                }),
            ),
            pending: Rc::default(),
            now: 0,
            clock: Rc::default(),
            c: Vec::new(),
            rules,
        }
    }

    fn join(&mut self, kind: TransportKind) -> usize {
        let cfg = SessionConfig::new(RoomCode(ROOM.into()), "Ada", Role::Player, 7, kind);
        self.join_cfg(cfg)
    }

    fn join_cfg(&mut self, cfg: SessionConfig) -> usize {
        let stalled = Rc::<Cell<bool>>::default();
        let junk = Rc::<RefCell<Option<Junk>>>::default();
        let (pending, st, ju) = (
            Rc::clone(&self.pending),
            Rc::clone(&stalled),
            Rc::clone(&junk),
        );
        let clock = Rc::clone(&self.clock);
        let held: Held = Rc::default();
        let way = Rc::clone(&held);
        let connect = Box::new(move || {
            let (inner, far) = Loopback::pair();
            pending.borrow_mut().push(far);
            Link {
                inner,
                stalled: Rc::clone(&st),
                held: {
                    // A new connection: what the old one still held is gone.
                    way.borrow_mut().clear();
                    Rc::clone(&way)
                },
                clock: Rc::clone(&clock),
                before: Rc::clone(&ju),
            }
        });
        let s = Session::new(cfg, connect, FakeFactory { rules: self.rules });
        self.c.push(Client {
            s,
            stalled,
            junk,
            held,
            events: Vec::new(),
            owed: 0,
            cast: false,
            frozen: false,
        });
        self.c.len() - 1
    }

    /// One 60 Hz frame of every page and the room.
    fn step(&mut self) {
        self.now += 16;
        self.clock.set(self.now);
        for t in self.pending.borrow_mut().drain(..) {
            self.host.accept(t).unwrap();
        }
        self.host.pump(self.now);
        for c in &mut self.c {
            // Time owed is capped at a second, and at most 8 ticks are played a frame.
            c.owed = (c.owed + 16 * 60).min(60_000);
            if c.frozen {
                continue;
            }
            c.s.pump(self.now);
            let ticks = (c.owed / 1000).min(8);
            c.owed -= ticks * 1000;
            let live = c.s.lockstep().is_some_and(proto::Lockstep::is_live);
            let seats = c.s.owned_seats();
            if let Some(ls) = c.s.lockstep_mut() {
                let mut ev = Vec::new();
                ls.advance(128, &mut ev);
                for _ in 0..ticks {
                    if live {
                        for &seat in &seats {
                            ls.push_live_input(seat, TickInput::default());
                        }
                    } else if ls.local_turn().is_some() {
                        let act =
                            std::mem::take(&mut c.cast).then_some(Act::Cast { slot: 0, power: 99 });
                        ls.push_local(
                            TickInput {
                                act,
                                ..TickInput::default()
                            },
                            &mut ev,
                        );
                    }
                }
                ls.advance(128, &mut ev);
            }
            c.s.flush();
            c.events.extend(c.s.drain_events());
        }
    }

    fn run(&mut self, ms: u64) {
        let until = self.now + ms;
        while self.now < until {
            self.step();
        }
    }

    fn start(&mut self, mode: MatchMode, bots: usize) {
        self.run(400);
        for _ in 0..bots {
            self.c[0]
                .s
                .lobby_op(LobbyOp::AddBot(BotKind::Easy))
                .unwrap();
        }
        self.run(400);
        let mut config = self.c[0].s.lobby().unwrap().config.clone();
        config.mode = mode;
        self.c[0].s.lobby_op(LobbyOp::SetConfig(config)).unwrap();
        self.c[0].s.set_level(vec![1, 2, 3, 4]).unwrap();
        self.run(400);
        for c in &mut self.c {
            c.s.lobby_op(LobbyOp::SetReady(true)).unwrap();
        }
        self.run(400);
        self.c[0].s.lobby_op(LobbyOp::Start).unwrap();
        self.run(400);
        assert!(self.c.iter().all(|c| c.s.state() == &SessionState::Playing));
    }

    /// Runs until it is client `i`'s turn to act.
    fn until_turn_of(&mut self, i: usize) {
        for _ in 0..10_000 {
            if self.c[i].s.lockstep().unwrap().local_turn().is_some() {
                return;
            }
            self.step();
        }
        panic!("client {i} never got a turn");
    }

    fn refused(&self, i: usize) -> usize {
        let limited = SessionEvent::Error(ErrorCode::RateLimited);
        self.c[i].events.iter().filter(|e| **e == limited).count()
    }

    fn turns(&self) -> usize {
        self.c
            .iter()
            .map(|c| c.s.lockstep().unwrap().hash_trail().len())
            .min()
            .unwrap()
    }

    fn casts(&self) -> usize {
        let log = self.c[0].s.lockstep().unwrap().log();
        let cast = |e: &LogEntry| match e {
            LogEntry::Input { frames, .. } => frames
                .decode()
                .filter(|t| matches!(t.act, Some(Act::Cast { .. })))
                .count(),
            _ => 0,
        };
        log.iter().map(cast).sum()
    }
}

fn duel(kind: TransportKind) -> World {
    let room = match kind {
        TransportKind::P2p => RoomKind::P2pHost,
        _ => RoomKind::Relay,
    };
    let mut w = World::new(room, long_turns());
    w.join(kind);
    w.join(kind);
    w.start(MatchMode::Duel, 0);
    w
}

/// Every client has the same turn hashes and log.
fn assert_agree(w: &World) {
    let all: Vec<_> = w.c.iter().map(|c| c.s.lockstep().unwrap()).collect();
    let n = w.turns();
    if all[0].is_live() {
        let n = all.iter().map(|l| l.live_hash_trail().len()).min().unwrap();
        assert!(n >= 2);
        for l in &all {
            assert_eq!(l.live_hash_trail()[..n], all[0].live_hash_trail()[..n]);
        }
        return;
    }
    for l in &all {
        assert_eq!(l.hash_trail()[..n], all[0].hash_trail()[..n]);
        let short = l.log().len().min(all[0].log().len());
        assert_eq!(l.log()[..short], all[0].log()[..short]);
    }
}

/// The network of the player whose turn it is stands still, up to the longest silence a connection
/// survives. Everything arrives at once, and the room refuses none of it. The player acts again
/// the moment the network is back, and a cast happens once, or not at all if the turn starts over.
#[test]
fn a_stalled_network_costs_no_turn() {
    for kind in [TransportKind::Relay, TransportKind::P2p] {
        for stall in [3_000, 7_000, 7_800, 7_950, 9_000, 9_900] {
            for cast_at in [None, Some(100), Some(stall - 400), Some(stall + 1_000)] {
                let case = format!("{kind:?}, {stall} ms, cast at {cast_at:?}");
                let mut w = duel(kind);
                w.until_turn_of(1);
                w.run(500);
                w.c[1].stalled.set(true);
                let back = w.now + stall;
                let mut cast_at = cast_at.map(|at| back - stall + at);
                let pressed = cast_at.is_some();
                let mut dead = 0;
                while w.now < back + 25_000 {
                    if cast_at.is_some_and(|at| w.now >= at) {
                        cast_at = None;
                        w.c[1].cast = true;
                    }
                    w.c[1].stalled.set(w.now < back);
                    w.step();
                    let ls = w.c[1].s.lockstep().unwrap();
                    let acting =
                        ls.local_turn().is_some() || format!("{:?}", ls.sim().needs()) == "Nothing";
                    dead += u32::from(w.now > back && ls.hash_trail().len() < 2 && !acting);
                }
                assert_eq!(w.refused(1), 0, "{case}");
                assert!(dead <= 20, "{case}: stood still for {dead} frames");
                assert!(w.turns() >= 2, "{case}: the turn ended");
                // Relay: 8 s of silence replace the connection, and the turn starts over.
                let kept = kind == TransportKind::P2p || stall < 7_900;
                assert!(w.casts() <= usize::from(pressed), "{case}");
                if kept {
                    assert_eq!(w.casts(), usize::from(pressed), "{case}");
                }
                assert_agree(&w);
            }
        }
    }
}

/// A page that stood still plays on without a burst, and so does the host of four bots.
#[test]
fn a_frozen_page_and_a_host_of_bots_stay_within_the_allowance() {
    for mode in [MatchMode::Duel, MatchMode::Live] {
        for frozen in [2_000, 5_000, 9_000] {
            // `turn_limit` seconds, for the fixture's Live match.
            let rules = FakeRules {
                turn_limit: 100,
                ..long_turns()
            };
            let mut w = World::new(RoomKind::Relay, rules);
            w.join(TransportKind::Relay);
            w.join(TransportKind::Relay);
            w.start(mode, if mode == MatchMode::Live { 4 } else { 0 });
            if mode == MatchMode::Duel {
                w.until_turn_of(0);
            }
            w.run(1_000);
            w.c[0].frozen = true;
            w.run(frozen);
            w.c[0].frozen = false;
            w.run(5_000);
            assert_eq!(w.refused(0), 0, "{mode:?}, {frozen} ms");
            assert_agree(&w);
        }
    }
    let mut w = World::new(RoomKind::Relay, long_turns());
    w.join(TransportKind::Relay);
    w.join(TransportKind::Relay);
    w.start(MatchMode::FreeForAll, 4);
    w.run(150_000);
    assert_eq!(w.refused(0), 0);
    assert!(w.turns() >= 5);
}

fn is_hash(m: &ClientMsg) -> bool {
    matches!(m, ClientMsg::TurnHash(_))
}

fn is_cast(m: &ClientMsg) -> bool {
    matches!(m, ClientMsg::Input { frames, .. }
        if frames.decode().any(|t| matches!(t.act, Some(Act::Cast { .. }))))
}

fn is_input(m: &ClientMsg) -> bool {
    matches!(m, ClientMsg::Input { .. })
}

/// Whatever the room refuses, the match goes on at once and on the same connection. Without a
/// turn hash the room used to wait for ever.
#[test]
fn a_refused_message_does_not_stop_the_match() {
    for kind in [TransportKind::Relay, TransportKind::P2p] {
        for (what, before) in [
            ("hash", is_hash as fn(&ClientMsg) -> bool),
            ("input", is_input),
            ("cast", is_cast),
        ] {
            // Pings go out every two seconds: with one under way or not, and at each step of it.
            for (who, wait) in (0..2).flat_map(|who| (0..42).map(move |k| (who, 300 + 48 * k))) {
                let case = format!("{kind:?}, {what} of {who} after {wait} ms");
                let mut w = duel(kind);
                w.until_turn_of(who);
                w.run(wait);
                *w.c[who].junk.borrow_mut() = Some(Junk {
                    before,
                    again: false,
                });
                w.c[who].cast = true;
                let from = w.turns();
                // Play stops at the refusal. When it goes on, nothing sent before is on its way:
                // a cast the room has yet to read could otherwise come on top of a new one.
                let (until, mut stopped, mut stops) = (w.now + 1_000, false, 0);
                while w.now < until {
                    w.step();
                    let going = w.c[who].s.lockstep().unwrap().local_turn().is_some();
                    if stopped && going {
                        let held = w.c[who].held.borrow();
                        let old = held.iter().filter(|(at, m)| {
                            *at < w.now + DELAY_MS && is_input(&proto::decode_client(m).unwrap())
                        });
                        assert_eq!(old.count(), 0, "{case}");
                    }
                    stopped = w.refused(who) > 0 && !going;
                    stops += u32::from(stopped);
                }
                // A refused cast never happened: the turn is still there to cast in.
                if what != "hash" {
                    assert!(stops > 0, "{case}: play stops");
                    assert!(w.casts() <= 1, "{case}");
                    if w.casts() == 0 {
                        assert_eq!(
                            w.c[who].s.lockstep().unwrap().local_turn(),
                            Some(SeatId(who as u8)),
                            "{case}"
                        );
                        w.c[who].cast = true;
                    }
                }
                w.run(9_000);
                // Perhaps the first ping after it as well.
                assert!(w.refused(who) >= 1, "{case}: the message was refused");
                assert!(w.c[who].junk.borrow().is_none());
                assert_eq!(w.casts(), 1, "{case}");
                assert!(w.turns() > from, "{case}: the match goes on");
                let gone = [SessionEvent::Reconnecting, SessionEvent::Reconnected];
                assert!(!w.c[who].events.iter().any(|e| gone.contains(e)), "{case}");
                w.run(60_000);
                assert!(w.turns() > from + 2, "{case}: and on");
                assert_agree(&w);
            }
        }
    }
}

/// A client that keeps sending too much waits longer each time, then stops and says why. The room
/// is as strict as before, and the others play on.
#[test]
fn a_client_that_never_stops_flooding_is_told_so() {
    for kind in [TransportKind::Relay, TransportKind::P2p] {
        let mut w = duel(kind);
        w.until_turn_of(1);
        *w.c[1].junk.borrow_mut() = Some(Junk {
            before: is_input,
            again: true,
        });
        let from = w.now;
        while w.c[1].s.state() == &SessionState::Playing && w.now < from + 60_000 {
            w.step();
        }
        let why = Failure::Refused(ErrorCode::RateLimited);
        assert_eq!(w.c[1].s.state(), &SessionState::Failed(why.clone()));
        let told = w.c[1]
            .events
            .iter()
            .filter(|e| **e == SessionEvent::Failed(why.clone()));
        assert_eq!(told.count(), 1);
        assert!(w.now - from > 3_000, "gave up after {} ms", w.now - from);
        w.run(120_000 + 60_000);
        assert_eq!(w.host.room().phase(), RoomPhase::Over);
    }
}
