//! `Session` over `Loopback` against a `RoomHost` (relay-kind room): lobby, level upload and
//! acknowledgement, start, play, a dropped connection resumed with its token, a reloaded tab,
//! draining, and refusals.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use net::testkit::{BAD_LEVEL, FakeFactory, play_frame};
use net::{
    Badge, CloseReason, Failure, Loopback, P2P_LEAVE_GRACE_MS, RoomHost, SendError, Session,
    SessionConfig, SessionEvent, SessionState, Transport, TransportEvent, TransportKind,
};
use proto::testkit::{FakeRules, FakeSim, Gen};
use proto::{
    BlobHash, ClientMsg, ConnId, Frames, LockstepSim, LogEntry, MatchConfig, MatchMode, MatchStart,
    RoomCore, SeatId, SeatStart, ServerMsg, TeamId, TickInput, TombstoneMask, decode_client,
    encode,
};
use proto::{ErrorCode, LevelAck, LobbyOp, Role, RoomCode, RoomConfig, RoomKind, RoomPhase};

/// A transport whose connection can be cut from outside (a dropped socket).
struct Cut {
    inner: Loopback,
    cut: Rc<Cell<bool>>,
}

impl Transport for Cut {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        if self.cut.get() {
            return Err(SendError);
        }
        self.inner.send(bytes)
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        if self.cut.get() {
            return Some(TransportEvent::Closed(CloseReason::Error("cut".into())));
        }
        self.inner.poll()
    }
    fn close(&mut self) {
        self.inner.close();
    }
}

type Sess = Session<Cut, FakeSim, FakeFactory>;
/// The cut switch of a client's current connection.
type CutSwitch = Rc<RefCell<Rc<Cell<bool>>>>;

struct World {
    host: RoomHost<Loopback>,
    pending: Rc<RefCell<Vec<Loopback>>>,
    now: u64,
    clients: Vec<(Sess, CutSwitch, Gen, Vec<SessionEvent>)>,
}

const ROOM: &str = "ABC123";

impl World {
    fn new() -> World {
        Self::with_kind(RoomKind::Relay)
    }
    fn with_kind(kind: RoomKind) -> World {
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
            clients: Vec::new(),
        }
    }

    fn join_cfg(&mut self, cfg: SessionConfig) -> usize {
        let pending = Rc::clone(&self.pending);
        let cut: CutSwitch = Rc::default();
        let cut2 = Rc::clone(&cut);
        let connect = Box::new(move || {
            let (a, b) = Loopback::pair();
            pending.borrow_mut().push(b);
            let flag = Rc::new(Cell::new(false));
            *cut2.borrow_mut() = Rc::clone(&flag);
            Cut {
                inner: a,
                cut: flag,
            }
        });
        let s = Session::new(
            cfg,
            connect,
            FakeFactory {
                rules: FakeRules {
                    turn_limit: 40,
                    ..FakeRules::default()
                },
            },
        );
        let seed = self.clients.len() as u64 + 1;
        self.clients.push((s, cut, Gen(seed), Vec::new()));
        self.clients.len() - 1
    }

    fn join(&mut self, name: &str, role: Role) -> usize {
        self.join_cfg(SessionConfig::new(
            RoomCode(ROOM.into()),
            name,
            role,
            7,
            TransportKind::Relay,
        ))
    }

    fn step(&mut self) {
        self.step_holding(None);
    }

    fn step_holding(&mut self, held: Option<usize>) {
        self.now += 16;
        for t in self.pending.borrow_mut().drain(..) {
            self.host.accept(t).unwrap();
        }
        self.host.pump(self.now);
        for (i, (s, _, rng, evs)) in self.clients.iter_mut().enumerate() {
            s.pump(self.now);
            if Some(i) != held {
                play_frame(s, rng);
            }
            evs.extend(s.drain_events());
        }
    }

    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.step();
        }
    }

    fn s(&mut self, i: usize) -> &mut Sess {
        &mut self.clients[i].0
    }

    fn events(&self, i: usize) -> &[SessionEvent] {
        &self.clients[i].3
    }

    fn cut(&mut self, i: usize) {
        self.clients[i].1.borrow().set(true);
    }

    fn lobby_ready(&mut self) {
        self.s(0).set_level(vec![1, 2, 3, 4]).unwrap();
        self.steps(3);
        for i in 0..self.clients.len() {
            let _ = self.s(i).lobby_op(LobbyOp::SetReady(true));
        }
        self.steps(3);
    }

    fn play_until_over(&mut self, max: usize) {
        let mut n = 0;
        while self.host.room().phase() != RoomPhase::Over && n < max {
            self.step();
            n += 1;
        }
        self.steps(10);
        assert_eq!(
            self.host.room().phase(),
            RoomPhase::Over,
            "after {n} frames"
        );
    }

    fn assert_converged(&self) {
        let ls0 = self.clients[0].0.lockstep().unwrap();
        assert!(!ls0.hash_trail().is_empty());
        assert!(ls0.outcome().is_some());
        for (i, (s, ..)) in self.clients.iter().enumerate() {
            let ls = s.lockstep().unwrap();
            assert_eq!(ls.hash_trail(), ls0.hash_trail(), "client {i}");
            assert_eq!(ls.outcome(), ls0.outcome(), "client {i}");
        }
    }
}

#[test]
fn lobby_start_play_reconnect_and_converge() {
    let mut w = World::with_kind(RoomKind::Local);
    let a = w.join("Ada", Role::Player);
    let b = w.join("Bo", Role::Player);
    let c = w.join("Cy", Role::Player);
    let spec = w.join("Eve", Role::Spectator);
    w.steps(3);
    assert_eq!(w.s(a).state(), &SessionState::Lobby);
    assert_eq!(w.s(spec).state(), &SessionState::Lobby);
    assert!(w.s(b).token().is_some());
    assert!(matches!(w.events(a)[0], SessionEvent::Welcome { .. }));
    assert_eq!(w.s(a).badge(), Badge::Relay);

    w.lobby_ready();
    // Every seat acknowledged the level automatically (the joiners got the blob forwarded).
    let lobby = w.s(spec).lobby().unwrap().clone();
    assert_eq!(lobby.seats.len(), 3);
    assert!(
        lobby
            .seats
            .iter()
            .all(|s| s.level_ack == LevelAck::Ok && s.ready)
    );
    assert!(
        w.events(b)
            .iter()
            .any(|e| matches!(e, SessionEvent::BlobReady(_)))
    );
    // Non-admin start is refused, non-fatally.
    w.s(b).lobby_op(LobbyOp::Start).unwrap();
    w.steps(2);
    assert!(
        w.events(b)
            .contains(&SessionEvent::Error(ErrorCode::NotAdmin))
    );
    assert_eq!(w.s(b).state(), &SessionState::Lobby);

    w.s(a).lobby_op(LobbyOp::Start).unwrap();
    w.steps(3);
    for i in [a, b, c, spec] {
        assert_eq!(w.s(i).state(), &SessionState::Playing, "client {i}");
        assert!(w.events(i).contains(&SessionEvent::Started));
    }
    w.steps(60);
    assert!(matches!(w.host.room().phase(), RoomPhase::Playing { .. }));

    // Bo's socket drops mid-match; it reconnects with its token and resumes.
    w.cut(b);
    w.step();
    assert_eq!(w.s(b).state(), &SessionState::Reconnecting);
    assert_eq!(w.s(b).badge(), Badge::Reconnecting);
    w.steps(5);
    assert_eq!(w.s(b).state(), &SessionState::Playing);
    assert!(w.events(b).contains(&SessionEvent::Reconnected));
    // And the spectator too (spectators resume without a token).
    w.cut(spec);
    w.steps(6);
    assert_eq!(w.s(spec).state(), &SessionState::Playing);

    w.play_until_over(50_000);
    w.assert_converged();
    assert!(w.s(a).rtt().is_some());
}

#[test]
fn lost_echo_of_the_last_input_still_requires_a_reconnect() {
    let mut w = World::new();
    w.join("Ada", Role::Player);
    w.join("Bo", Role::Player);
    w.steps(3);
    w.lobby_ready();
    w.s(0).lobby_op(LobbyOp::Start).unwrap();
    // The fixture plays 40 turns. play_frame has already run the local
    // resolve, but the next pump has not yet echoed the input batch.
    let leader = (0..50_000)
        .find_map(|_| {
            w.step();
            w.clients.iter().position(|(s, ..)| {
                s.lockstep().is_some_and(|ls| {
                    // A prediction from turn 38 can already display 39.
                    // Wait until the previous turn has actually settled.
                    ls.hash_trail().len() == 39 && ls.is_speculating() && ls.local_turn().is_none()
                })
            })
        })
        .expect("a locally predicted final turn");
    let ls = w.s(leader).lockstep().unwrap();
    assert_eq!(ls.turn(), 39);
    assert_eq!(ls.outcome(), None);
    w.cut(leader);
    w.step();
    assert_eq!(w.s(leader).state(), &SessionState::Reconnecting);
    w.play_until_over(50_000);
    assert!(w.events(leader).contains(&SessionEvent::Reconnected));
    w.assert_converged();
    assert_eq!(w.s(leader).lockstep().unwrap().hash_trail().len(), 40);
}

#[test]
fn reloaded_tab_reclaims_its_seat_and_replays_the_log() {
    let mut w = World::new();
    let a = w.join("Ada", Role::Player);
    let b = w.join("Bo", Role::Player);
    w.steps(3);
    w.lobby_ready();
    w.s(a).lobby_op(LobbyOp::Start).unwrap();
    w.steps(200);
    // Bo's tab reloads: the old session is gone; a new one presents the stored token.
    let token = w.s(b).token().cloned();
    w.s(b).leave();
    let mut cfg = SessionConfig::new(
        RoomCode(ROOM.into()),
        "Bo",
        Role::Player,
        7,
        TransportKind::Relay,
    );
    cfg.token = token;
    let b2 = w.join_cfg(cfg);
    w.steps(5);
    assert_eq!(w.s(b2).state(), &SessionState::Playing);
    assert_eq!(w.s(b2).owned_seats(), vec![proto::SeatId(1)]);
    w.clients.swap_remove(b);
    w.play_until_over(50_000);
    w.assert_converged();
}

#[test]
fn draining_is_announced_to_current_and_later_connections() {
    let mut w = World::new();
    let a = w.join("Ada", Role::Player);
    w.steps(3);
    w.host.set_draining(w.now);
    w.steps(2);
    assert!(w.s(a).draining());
    let b = w.join("Bo", Role::Player);
    w.steps(3);
    assert!(w.events(b).contains(&SessionEvent::Draining));
    assert_eq!(w.s(b).state(), &SessionState::Lobby);
}

#[test]
fn refusals_are_final() {
    let mut w = World::new();
    let wrong = w.join_cfg(SessionConfig::new(
        RoomCode("ZZZZZZ".into()),
        "Ada",
        Role::Player,
        7,
        TransportKind::Relay,
    ));
    w.steps(5);
    assert_eq!(
        w.s(wrong).state(),
        &SessionState::Failed(Failure::Refused(ErrorCode::RoomNotFound))
    );
    let ok = w.join("Bo", Role::Player);
    w.steps(3);
    // A different sim build in the same room: reload.
    let old = w.join_cfg(SessionConfig::new(
        RoomCode(ROOM.into()),
        "Cy",
        Role::Player,
        8,
        TransportKind::Relay,
    ));
    w.steps(5);
    assert_eq!(
        w.s(old).state(),
        &SessionState::Failed(Failure::Refused(ErrorCode::VersionMismatch))
    );
    assert_eq!(w.s(ok).state(), &SessionState::Lobby);
}

#[test]
fn bad_level_is_reported_and_blocks_the_start() {
    let mut w = World::new();
    let a = w.join("Ada", Role::Player);
    let b = w.join("Bo", Role::Player);
    w.steps(3);
    w.s(a).set_level(vec![BAD_LEVEL, 1]).unwrap();
    w.steps(3);
    for i in [a, b] {
        w.s(i).lobby_op(LobbyOp::SetReady(true)).unwrap();
    }
    w.steps(3);
    let lobby = w.s(a).lobby().unwrap().clone();
    assert!(lobby.seats.iter().all(|s| s.level_ack == LevelAck::Bad));
    w.s(a).lobby_op(LobbyOp::Start).unwrap();
    w.steps(2);
    assert!(
        w.events(a)
            .contains(&SessionEvent::Error(ErrorCode::CannotStart))
    );
    assert_eq!(w.s(a).state(), &SessionState::Lobby);
}

#[test]
fn silence_is_detected_and_the_session_gives_up() {
    let mut w = World::new();
    let a = w.join("Ada", Role::Player);
    w.steps(3);
    assert_eq!(w.s(a).state(), &SessionState::Lobby);
    // The host stops answering (never pumped again) and refuses new connections (their server
    // ends are dropped): the session notices the silence, retries, and gives up.
    let mut n = 0;
    while !matches!(w.s(a).state(), SessionState::Failed(_)) && n < 12_000 {
        w.now += 16;
        w.pending.borrow_mut().clear();
        let now = w.now;
        w.s(a).pump(now);
        n += 1;
    }
    let evs = w.s(a).drain_events();
    assert!(evs.contains(&SessionEvent::Reconnecting));
    assert_eq!(w.s(a).state(), &SessionState::Failed(Failure::GaveUp));
    // dead_ms (8 s) to notice, then relay give_up_ms (130 s) of retries.
    assert!(w.now >= 138_000, "{}", w.now);
}

#[test]
fn visibility_visible_retries_at_once_with_backoff_reset() {
    let mut w = World::new();
    let a = w.join("Ada", Role::Player);
    w.steps(3);
    assert_eq!(w.s(a).state(), &SessionState::Lobby);

    // Cut the socket and fail enough attempts to hit max backoff (2 000 ms).
    w.cut(a);
    let mut failed_opens = 0usize;
    let t_cut = w.now;
    while w.now - t_cut < 6_000 {
        w.now += 16;
        let now = w.now;
        if !w.pending.borrow().is_empty() {
            failed_opens += w.pending.borrow().len();
            // Refuse each retry by dropping the server end.
            w.pending.borrow_mut().clear();
        }
        w.s(a).pump(now);
    }
    assert_eq!(w.s(a).state(), &SessionState::Reconnecting);
    assert!(
        failed_opens >= 4,
        "expected backed-off attempts, got {failed_opens}"
    );

    // Wait until a fresh failed attempt puts us in the 2 000 ms backoff window with no pending socket.
    while !w.pending.borrow().is_empty() {
        w.pending.borrow_mut().clear();
        w.now += 16;
        let now = w.now;
        w.s(a).pump(now);
    }
    // Advance only 100 ms (far short of the 2 000 ms backoff) and fire `on_visible`:
    // it must open a fresh transport IMMEDIATELY without waiting for the 2 s timer.
    w.now += 100;
    let now = w.now;
    w.s(a).on_visible(now);
    assert_eq!(
        w.pending.borrow().len(),
        1,
        "on_visible must retry immediately"
    );

    // Verify backoff was reset: if that attempt also fails immediately, the next retry happens
    // at 0 ms delay (on the very next pump), not 2 000 ms later.
    w.pending.borrow_mut().clear();
    w.cut(a);
    w.now += 16;
    let now = w.now;
    w.s(a).pump(now);
    w.now += 16;
    let now = w.now;
    w.s(a).pump(now);
    assert_eq!(
        w.pending.borrow().len(),
        1,
        "backoff must have reset to 0 ms after on_visible"
    );

    // Now let the host accept and verify clean reconnect.
    w.steps(5);
    assert_eq!(w.s(a).state(), &SessionState::Lobby);
    assert!(w.events(a).contains(&SessionEvent::Reconnected));
}

#[test]
fn away_guest_forfeits_turns_for_60s_then_resumes_and_converges() {
    let mut w = World::new();
    let a = w.join("Ada", Role::Player);
    let b = w.join("Bo", Role::Player);
    w.steps(3);
    w.lobby_ready();
    w.s(a).lobby_op(LobbyOp::Start).unwrap();
    w.steps(100);
    assert!(matches!(w.host.room().phase(), RoomPhase::Playing { .. }));

    // Simulate Bo's tab being backgrounded for 60 s: cut Bo's socket and drop Bo's reconnects
    // while Ada keeps playing on the room's clock.
    w.cut(b);
    let away_start = w.now;
    while w.now - away_start < 60_000 {
        w.now += 16;
        // Drop any reconnect attempts from Bo while hidden, but accept nothing else.
        w.pending.borrow_mut().clear();
        w.host.pump(w.now);
        // Only Ada runs normally; Bo's tab is frozen/offline.
        let now = w.now;
        {
            let (s, _, rng, evs) = &mut w.clients[a];
            s.pump(now);
            play_frame(s, rng);
            evs.extend(s.drain_events());
        }
        // Pump Bo only enough to notice the drop once, then stay frozen like a mobile tab.
        if w.s(b).state() != &SessionState::Reconnecting {
            w.s(b).pump(now);
        }
        if w.host.room().phase() == RoomPhase::Over {
            break;
        }
    }
    assert!(
        !w.host
            .room()
            .log()
            .contains(&proto::LogEntry::Ctl(proto::Ctl::SeatLeft(proto::SeatId(
                1
            )))),
        "Bo must keep its seat during 60 s away (< 120 s away_grace_ms)"
    );
    assert!(
        w.host
            .room()
            .log()
            .contains(&proto::LogEntry::Ctl(proto::Ctl::Forfeit(proto::SeatId(1)))),
        "Bo must forfeit its turns while away"
    );

    // Bo returns at 60 s (`visibilitychange -> visible`): retries at once, keeps seat, finishes.
    let now = w.now;
    w.s(b).on_visible(now);
    w.steps(10);
    assert_eq!(w.s(b).state(), &SessionState::Playing);
    assert_eq!(w.s(b).owned_seats(), vec![proto::SeatId(1)]);
    w.play_until_over(50_000);
    w.assert_converged();
}

#[test]
fn p2p_guest_fails_with_host_left_at_once_and_never_reconnects() {
    let mut w = World::new();
    let p2p = |name: &str| {
        SessionConfig::new(
            RoomCode(ROOM.into()),
            name,
            Role::Player,
            7,
            TransportKind::P2p,
        )
    };
    let a = w.join_cfg(p2p("Ada"));
    let b = w.join_cfg(p2p("Bo"));
    w.steps(3);
    assert_eq!(w.s(a).state(), &SessionState::Lobby);
    assert_eq!(w.s(a).badge(), Badge::P2p);
    // The link closes (the host tab closed its channels on pagehide).
    w.cut(a);
    w.step();
    assert_eq!(w.s(a).state(), &SessionState::Failed(Failure::HostLeft));
    assert!(!w.events(a).contains(&SessionEvent::Reconnecting));
    assert!(w.pending.borrow().is_empty(), "no reconnect attempt");
    // A host that goes silent without closing (crashed tab): `Reconnecting` on the same link at
    // dead_ms (8 s), `HostLeft` at the leave grace (10 s), never a second transport.
    let mut saw_reconnecting_at = None;
    while !matches!(w.s(b).state(), SessionState::Failed(_)) && w.now < 20_000 {
        w.now += 16;
        let now = w.now;
        w.s(b).pump(now);
        if saw_reconnecting_at.is_none() && w.s(b).state() == &SessionState::Reconnecting {
            saw_reconnecting_at = Some(now);
        }
    }
    assert_eq!(w.s(b).state(), &SessionState::Failed(Failure::HostLeft));
    assert!(w.pending.borrow().is_empty(), "no reconnect attempt");
    let quiet_from = w.now - P2P_LEAVE_GRACE_MS;
    let r = saw_reconnecting_at.unwrap() - quiet_from;
    assert!((7_950..8_100).contains(&r), "Reconnecting after {r} ms");
}

#[test]
fn p2p_quiet_link_that_recovers_restores_the_state() {
    let mut w = World::new();
    let a = w.join_cfg(SessionConfig::new(
        RoomCode(ROOM.into()),
        "Ada",
        Role::Player,
        7,
        TransportKind::P2p,
    ));
    w.steps(3);
    // 9 s of silence (ICE trouble), then the host speaks again on the same link.
    let until = w.now + 9_000;
    while w.now < until {
        w.now += 16;
        let now = w.now;
        w.s(a).pump(now);
    }
    assert_eq!(w.s(a).state(), &SessionState::Reconnecting);
    w.steps(3);
    assert_eq!(w.s(a).state(), &SessionState::Lobby);
    let evs = w.events(a);
    assert!(evs.contains(&SessionEvent::Reconnecting));
    assert!(evs.contains(&SessionEvent::Reconnected));
    assert!(w.pending.borrow().is_empty(), "no reconnect attempt");
}

/// A transport that replays fixed events and refuses every send (the peer already closed).
struct Scripted(std::collections::VecDeque<TransportEvent>);

impl Transport for Scripted {
    fn send(&mut self, _: &[u8]) -> Result<(), SendError> {
        Err(SendError)
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        self.0.pop_front()
    }
    fn close(&mut self) {}
}

/// Regression: the room refused us and closed before our `Hello` went out. The failed send
/// must not discard the queued `Error`, or the client retries forever instead of showing
/// `err.join.not_found`.
#[test]
fn an_error_queued_before_a_close_survives_a_failed_send() {
    let connect = Box::new(|| {
        Scripted(
            [
                TransportEvent::Open,
                TransportEvent::Message(proto::encode(&proto::ServerMsg::Error {
                    code: ErrorCode::RoomNotFound,
                })),
                TransportEvent::Closed(CloseReason::Remote),
            ]
            .into(),
        )
    });
    let mut s: Session<Scripted, FakeSim, FakeFactory> = Session::new(
        SessionConfig::new(
            RoomCode(ROOM.into()),
            "Ada",
            Role::Player,
            7,
            TransportKind::Relay,
        ),
        connect,
        FakeFactory::default(),
    );
    s.pump(0);
    s.pump(16);
    assert_eq!(
        s.state(),
        &SessionState::Failed(Failure::Refused(ErrorCode::RoomNotFound))
    );
}

/// First-join reliability (Item 4): transient transport errors before the first `Welcome` (e.g.
/// cold Machine start / 502) are retried with backoff while staying in `Connecting` (never
/// emitting `Reconnecting`), and the eventual `Welcome` emits `SessionEvent::Welcome` rather
/// than `SessionEvent::Reconnected`.
#[test]
fn initial_join_retries_transient_close_and_welcomes() {
    let mut w = World::new();
    let tries = Rc::new(Cell::new(0usize));
    let tries2 = Rc::clone(&tries);
    let pending = Rc::clone(&w.pending);
    let connect = Box::new(move || {
        let n = tries2.get();
        tries2.set(n + 1);
        let (a, b) = Loopback::pair();
        let cut = Rc::new(Cell::new(n < 2));
        if n >= 2 {
            pending.borrow_mut().push(b);
        }
        Cut { inner: a, cut }
    });
    let mut s: Sess = Session::new(
        SessionConfig::new(
            RoomCode(ROOM.into()),
            "Hecate",
            Role::Player,
            7,
            TransportKind::Relay,
        ),
        connect,
        FakeFactory::default(),
    );
    let mut events = Vec::new();
    while s.state() == &SessionState::Connecting && w.now < 5_000 {
        w.now += 16;
        for t in w.pending.borrow_mut().drain(..) {
            w.host.accept(t).unwrap();
        }
        w.host.pump(w.now);
        s.pump(w.now);
        events.extend(s.drain_events());
    }
    assert_eq!(tries.get(), 3, "expected 2 failed attempts + 1 success");
    assert_eq!(s.state(), &SessionState::Lobby);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SessionEvent::Welcome { .. })),
        "expected SessionEvent::Welcome, got {events:?}"
    );
    assert!(
        !events.contains(&SessionEvent::Reconnecting),
        "initial join must not emit Reconnecting: {events:?}"
    );
    assert!(
        !events.contains(&SessionEvent::Reconnected),
        "first welcome must not emit Reconnected: {events:?}"
    );
}

/// When the relay is genuinely unreachable on initial join, the session retries with bounded
/// backoff and gives up promptly (well inside the UI's 10 s join timeout).
#[test]
fn initial_join_gives_up_promptly_when_unreachable() {
    let tries = Rc::new(Cell::new(0usize));
    let tries2 = Rc::clone(&tries);
    let connect = Box::new(move || {
        tries2.set(tries2.get() + 1);
        Scripted([TransportEvent::Closed(CloseReason::Error("502".into()))].into())
    });
    let mut s: Session<Scripted, FakeSim, FakeFactory> = Session::new(
        SessionConfig::new(
            RoomCode(ROOM.into()),
            "Hecate",
            Role::Player,
            7,
            TransportKind::Relay,
        ),
        connect,
        FakeFactory::default(),
    );
    let mut now = 0u64;
    let mut events = Vec::new();
    while !matches!(s.state(), SessionState::Failed(_)) && now < 10_000 {
        s.pump(now);
        events.extend(s.drain_events());
        now += 16;
    }
    assert_eq!(s.state(), &SessionState::Failed(Failure::GaveUp));
    assert!(tries.get() >= 3, "expected retries, got {}", tries.get());
    assert!(
        now <= 4_500,
        "initial join took too long to give up: {now} ms"
    );
    assert!(!events.contains(&SessionEvent::Reconnecting), "{events:?}");
}

#[test]
fn production_open_room_waits_for_a_late_second_vote_before_admitting_the_guest() {
    let mut w = World::new();
    w.join("Host", Role::Player);
    w.join("Peer", Role::Player);
    w.steps(4);
    w.s(0)
        .lobby_op(LobbyOp::SetConfig(MatchConfig {
            mode: MatchMode::Sandbox,
            ..MatchConfig::duel()
        }))
        .unwrap();
    w.lobby_ready();
    w.s(0).start_open_session().unwrap();
    w.steps(1950); // 31.2 s, beyond the production fast-forward limit
    assert!(w.s(0).lockstep().unwrap().sim().tick_count() > proto::FAST_FORWARD_LOG_TICKS);
    let guest = w.join("Late", Role::Player);
    w.steps(3);
    let target = w
        .events(guest)
        .iter()
        .find_map(|e| match e {
            SessionEvent::SnapshotPending { target_tick, .. } => Some(*target_tick),
            _ => None,
        })
        .unwrap();

    // The second voter stays connected, but lags the checkpoint by several frames.
    let slow = w.clients.remove(1);
    w.steps(130);
    assert!(w.s(0).lockstep().unwrap().sim().tick_count() > target);
    assert!(w.s(1).is_awaiting_snapshot());
    assert!(w.s(1).lockstep().is_none());
    assert!(w.s(1).enter_seat(open_player(2), None).is_err());
    assert!(w.s(1).upload_blob(vec![1]).is_err());
    assert!(!w.events(1).iter().any(|e| matches!(
        e,
        SessionEvent::Started | SessionEvent::SnapshotRestored { .. }
    )));

    w.clients.insert(1, slow);
    w.steps(20);
    assert!(w.events(guest).contains(&SessionEvent::SnapshotRestored {
        epoch: 1,
        tick: target
    }));
    assert!(!w.s(guest).is_awaiting_snapshot());
    w.s(guest).enter_seat(open_player(2), None).unwrap();
    w.steps(180);
    assert_eq!(w.s(guest).owned_seats(), vec![SeatId(2)]);
    let last = |i: usize| {
        *w.clients[i]
            .0
            .lockstep()
            .unwrap()
            .live_hash_trail()
            .last()
            .unwrap()
    };
    assert!(last(0).tick > target);
    assert_eq!(last(0), last(guest));
    assert_eq!(last(0), last(1));
    assert!(w.host.room().desyncs().is_empty());
}

fn open_player(team: u8) -> SeatStart {
    SeatStart {
        team: TeamId(team),
        artificers: 1,
        spellbook: proto::testkit::default_spellbook("Book"),
        tombstone: TombstoneMask::SOLID,
        skin: None,
    }
}

/// Scripted relay-side frames for hostile or interrupted transfers. Inspect only
/// gameplay messages, never record a Hello or its resume token.
struct SnapshotEndpoint {
    server: Rc<RefCell<Option<Loopback>>>,
    session: Session<Loopback, FakeSim, FakeFactory>,
    start: MatchStart,
}

impl SnapshotEndpoint {
    fn new(owners: u8, donor: bool) -> Self {
        let mut s = Self::connected(owners);
        s.welcome(donor);
        s.session.pump(1);
        s.drain();
        s
    }

    fn connected(owners: u8) -> Self {
        let server = Rc::new(RefCell::new(None));
        let connection = server.clone();
        let cfg = SessionConfig::new(
            RoomCode(ROOM.into()),
            "Tester",
            Role::Player,
            7,
            TransportKind::Relay,
        );
        let session = Session::new(
            cfg,
            Box::new(move || {
                let (a, b) = Loopback::pair();
                *connection.borrow_mut() = Some(b);
                a
            }),
            FakeFactory::default(),
        );
        let start = MatchStart {
            seed: 6,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                ..MatchConfig::duel()
            },
            level: BlobHash::of(&[1]),
            seats: (0..owners).map(open_player).collect(),
        };
        let mut s = Self {
            server,
            session,
            start,
        };
        s.session.pump(0);
        s
    }

    fn welcome(&self, donor: bool) {
        let cfg = RoomConfig::new(RoomCode(ROOM.into()), RoomKind::Relay);
        let mut lobby = RoomCore::new_open_session(cfg, self.start.clone(), vec![], 0).lobby();
        for (i, seat) in lobby.seats.iter_mut().enumerate() {
            seat.owner = Some(ConnId(i as u16 + 1));
        }
        self.send(ServerMsg::Welcome {
            conn: ConnId(if donor { 1 } else { 9 }),
            seat: donor.then_some(SeatId(0)),
            token: None,
            lobby,
            log_end: u32::MAX,
            log_from: self.session.lockstep().map_or(0, |ls| ls.next_seq()),
        });
        self.send(ServerMsg::Blob {
            hash: self.start.level,
            offset: 0,
            bytes: vec![1],
        });
        if donor && self.session.lockstep().is_none() {
            self.send(ServerMsg::Log {
                seq: 0,
                entry: LogEntry::OpenStart {
                    epoch: 1,
                    start: self.start.clone(),
                },
            });
        } else if !donor {
            self.send(ServerMsg::SnapshotPending {
                epoch: 1,
                target_tick: 120,
            });
        }
    }

    fn send(&self, msg: ServerMsg) {
        self.server
            .borrow_mut()
            .as_mut()
            .unwrap()
            .send(&encode(&msg))
            .unwrap();
    }

    fn drain(&mut self) -> Vec<ClientMsg> {
        let mut messages = vec![];
        let mut server = self.server.borrow_mut();
        let wire = server.as_mut().unwrap();
        while let Some(ev) = wire.poll() {
            if let TransportEvent::Message(bytes) = ev {
                match decode_client(&bytes).unwrap() {
                    ClientMsg::Hello { .. } | ClientMsg::Ping => {}
                    msg => messages.push(msg),
                }
            }
        }
        messages
    }

    fn bundle(&self, seq: u32, first_tick: u32) {
        self.send(ServerMsg::Log {
            seq,
            entry: LogEntry::Bundle {
                first_tick,
                ctl: vec![],
                inputs: vec![Frames::encode(&[TickInput::default(); 2])],
            },
        });
    }

    fn capture(&mut self) -> Vec<ClientMsg> {
        self.send(ServerMsg::SnapshotWanted {
            transfer_id: 1,
            tick: 120,
        });
        for i in 0..60 {
            self.bundle(i + 1, i * 2);
        }
        self.session.pump(2_000);
        assert_eq!(
            self.session
                .lockstep_mut()
                .unwrap()
                .advance(120, &mut vec![]),
            120
        );
        self.session.flush();
        self.drain()
    }

    fn serve(&self, id: u32, with_hash: bool, poison: bool) {
        let mut world = FakeSim::from_start(&self.start, FakeRules::default());
        world.enable_open_sandbox();
        for _ in 0..120 {
            world.tick_multi(&[], &mut vec![]);
        }
        let agreed = world.state_hash();
        if poison {
            world.poison(1);
        }
        let bytes = world.snapshot();
        assert!(FakeSim::restore(&bytes).is_ok());
        self.send(ServerMsg::SnapshotBegin {
            transfer_id: id,
            epoch: 1,
            tick: 120,
            tail_from_seq: 61,
            total_len: bytes.len() as u32,
            hash: BlobHash::of(&bytes),
            state_hash: with_hash.then_some(agreed),
        });
        self.send(ServerMsg::SnapshotChunk {
            transfer_id: id,
            offset: 0,
            bytes,
        });
    }
}

#[test]
fn open_donor_sends_the_vote_first_and_waits_only_when_a_second_owner_exists() {
    let mut single = SnapshotEndpoint::new(1, true);
    assert!(matches!(
        single.capture().as_slice(),
        [
            ClientMsg::LiveHash(_),
            ClientMsg::SnapshotBegin { tick: 120, .. },
            ClientMsg::SnapshotChunk { .. }
        ]
    ));
    let mut pair = SnapshotEndpoint::new(2, true);
    assert!(matches!(
        pair.capture().as_slice(),
        [ClientMsg::LiveHash(_)]
    ));
    // The release is late. The donor must use its capture at 120, not the current world.
    pair.bundle(61, 120);
    pair.session.pump(2_034);
    pair.session.lockstep_mut().unwrap().advance(2, &mut vec![]);
    pair.send(ServerMsg::SnapshotWanted {
        transfer_id: 1,
        tick: 120,
    });
    pair.session.pump(2_045);
    let out = pair.drain();
    let [
        ClientMsg::SnapshotBegin {
            transfer_id: 1,
            tick: 120,
            ..
        },
        ClientMsg::SnapshotChunk { bytes, .. },
    ] = out.as_slice()
    else {
        panic!("missing approved upload")
    };
    assert_eq!(FakeSim::restore(bytes).unwrap().tick_count(), 120);
    pair.send(ServerMsg::SnapshotWanted {
        transfer_id: 1,
        tick: 120,
    });
    pair.session.pump(2_046);
    assert!(pair.drain().is_empty(), "late approval must not retransmit");
}

#[test]
fn unapproved_or_expired_open_capture_is_not_uploaded_after_cancel_drop_or_reset() {
    for scenario in ["cancel", "drop", "reset", "expired"] {
        let mut peer = SnapshotEndpoint::new(2, true);
        assert!(matches!(
            peer.capture().as_slice(),
            [ClientMsg::LiveHash(_)]
        ));
        match scenario {
            "cancel" => peer.send(ServerMsg::SnapshotAbort { transfer_id: 1 }),
            "drop" => {
                peer.server.borrow_mut().as_mut().unwrap().close();
                peer.session.pump(2_001);
                peer.session.pump(2_002);
                peer.welcome(true);
            }
            "reset" => peer.send(ServerMsg::Log {
                seq: 61,
                entry: LogEntry::OpenStart {
                    epoch: 2,
                    start: peer.start.clone(),
                },
            }),
            "expired" => {
                // A pre-gate relay cannot approve this capture. Keep the link
                // alive long enough to exercise the donor's own memory bound.
                peer.send(ServerMsg::Pong);
                peer.session.pump(7_000);
                peer.send(ServerMsg::Pong);
                peer.session.pump(11_001);
            }
            _ => unreachable!(),
        }
        let now = if scenario == "expired" { 11_002 } else { 2_003 };
        peer.session.pump(now);
        peer.send(ServerMsg::SnapshotWanted {
            transfer_id: 1,
            tick: 120,
        });
        peer.session.pump(now + 1);
        assert!(
            !peer.drain().iter().any(|msg| matches!(
                msg,
                ClientMsg::SnapshotBegin { .. } | ClientMsg::SnapshotChunk { .. }
            )),
            "{scenario}"
        );
        assert!(
            peer.session
                .lockstep_mut()
                .unwrap()
                .take_ready_donation()
                .is_none()
        );
    }
}

#[test]
fn open_guest_requires_agreement_and_an_aligned_first_tail_before_ready() {
    for scenario in ["no_hash", "changed_state", "tick_gap", "seq_gap", "timeout"] {
        let mut peer = SnapshotEndpoint::new(2, false);
        peer.serve(1, scenario != "no_hash", scenario == "changed_state");
        peer.session.pump(50);
        assert!(peer.session.is_awaiting_snapshot());
        assert!(peer.session.lockstep().is_none());
        assert!(peer.session.enter_seat(open_player(2), None).is_err());
        assert!(peer.session.upload_blob(vec![4]).is_err());
        match scenario {
            "tick_gap" => peer.bundle(61, 122),
            "seq_gap" => peer.bundle(62, 120),
            "timeout" => {}
            _ => peer.bundle(61, 120), // a tail following a bad snapshot is ignored
        }
        let now = if scenario == "timeout" { 3_051 } else { 51 };
        peer.session.pump(now);
        assert_eq!(
            peer.drain(),
            [ClientMsg::SnapshotReject { transfer_id: 1 }],
            "{scenario}"
        );
        assert!(peer.session.lockstep().is_none());
        let events = peer.session.drain_events();
        assert!(!events.iter().any(|e| matches!(
            e,
            SessionEvent::Started | SessionEvent::SnapshotRestored { .. }
        )));
        assert!(events.contains(&SessionEvent::SnapshotRejected { transfer_id: 1 }));

        // A new valid transfer after rejection starts exactly once.
        peer.serve(2, true, false);
        peer.bundle(61, 120);
        peer.session.pump(now + 1);
        assert!(!peer.session.is_awaiting_snapshot());
        let ls = peer.session.lockstep_mut().unwrap();
        assert_eq!(ls.sim().tick_count(), 120);
        assert_eq!(ls.advance(2, &mut vec![]), 2);
        assert_eq!(ls.sim().tick_count(), 122);
        let events = peer.session.drain_events();
        assert!(events.contains(&SessionEvent::SnapshotRestored {
            epoch: 1,
            tick: 120
        }));
        assert_eq!(
            events
                .iter()
                .filter(|e| **e == SessionEvent::Started)
                .count(),
            1
        );
    }
}

#[test]
fn reconnect_drops_only_partial_open_blobs_and_keeps_verified_artwork() {
    let mut peer = SnapshotEndpoint::new(2, true);
    let bytes = vec![1, 2, 3, 4, 5];
    let hash = BlobHash::of(&bytes);
    peer.send(ServerMsg::Blob {
        hash,
        offset: 0,
        bytes: bytes[..3].to_vec(),
    });
    peer.session.pump(8);
    assert!(peer.session.blobs().get(hash).is_none());
    peer.server.borrow_mut().as_mut().unwrap().close();
    peer.session.pump(10);
    peer.session.pump(11);
    assert_eq!(
        peer.session.blobs().get(peer.start.level),
        Some([1u8].as_slice())
    );
    peer.welcome(true);
    peer.send(ServerMsg::Blob {
        hash,
        offset: 0,
        bytes: bytes.clone(),
    });
    peer.session.pump(12);
    assert_eq!(peer.session.blobs().get(hash), Some(bytes.as_slice()));
}

#[test]
fn waiting_capture_releases_if_the_other_voter_steps_out_and_still_checks_late_owners() {
    let mut donor = SnapshotEndpoint::new(2, true);
    assert!(matches!(
        donor.capture().as_slice(),
        [ClientMsg::LiveHash(_)]
    ));
    let mut lobby = donor.session.lobby().unwrap().clone();
    lobby.seats[1].owner = None;
    donor.send(ServerMsg::LobbyState(lobby));
    donor.session.pump(2_020);
    assert!(matches!(
        donor.drain().as_slice(),
        [
            ClientMsg::SnapshotBegin { tick: 120, .. },
            ClientMsg::SnapshotChunk { .. }
        ]
    ));

    let mut guest = SnapshotEndpoint::new(1, false);
    guest.serve(1, false, false);
    guest.session.pump(1_000);
    assert!(guest.session.is_awaiting_snapshot());
    guest.bundle(61, 120);
    guest.session.pump(1_034);
    assert_eq!(guest.session.lockstep().unwrap().sim().tick_count(), 120);
    assert!(!guest.session.is_awaiting_snapshot());

    // A second owner can arrive between the final chunk and the first bundle.
    let mut race = SnapshotEndpoint::new(1, false);
    race.serve(2, false, false);
    race.session.pump(1_000);
    let two = SnapshotEndpoint::new(2, false);
    race.send(ServerMsg::LobbyState(two.session.lobby().unwrap().clone()));
    race.bundle(61, 120);
    race.session.pump(1_034);
    assert_eq!(race.drain(), [ClientMsg::SnapshotReject { transfer_id: 2 }]);
    assert!(race.session.lockstep().is_none());
}

#[test]
fn open_reconnect_beyond_ring_gates_the_old_world_as_soon_as_welcome_arrives() {
    let mut peer = SnapshotEndpoint::new(1, true);
    peer.bundle(1, 0);
    peer.session.pump(10);
    let prior = peer.session.lockstep_mut().unwrap();
    assert_eq!(prior.advance(2, &mut vec![]), 2);
    let next = prior.next_seq();
    peer.server.borrow_mut().as_mut().unwrap().close();
    peer.session.pump(20);
    peer.session.pump(21);
    let mut lobby = peer.session.lobby().unwrap().clone();
    lobby.seats[0].owner = Some(ConnId(2));
    peer.send(ServerMsg::Welcome {
        conn: ConnId(9),
        seat: None,
        token: None,
        lobby,
        log_end: u32::MAX,
        log_from: next + proto::LIVE_LOG_RING_BUNDLES as u32 + 1,
    });
    // A Welcome by itself is a legal WebSocket poll. No map or SnapshotPending yet.
    peer.session.pump(22);
    assert!(peer.session.is_awaiting_snapshot());
    assert!(peer.session.enter_seat(open_player(1), None).is_err());
    assert!(peer.session.upload_blob(vec![7; 512]).is_err());
    assert!(peer.drain().is_empty());
    peer.send(ServerMsg::SnapshotPending {
        epoch: 1,
        target_tick: proto::LIVE_LOG_RING_TICKS + proto::LIVE_HASH_INTERVAL_TICKS,
    });
    peer.session.pump(23);
    assert!(peer.session.is_awaiting_snapshot());
    let mut renewed = peer.start.clone();
    renewed.seed = 9001;
    peer.send(ServerMsg::Log {
        seq: next + proto::LIVE_LOG_RING_BUNDLES as u32 + 2,
        entry: LogEntry::OpenStart {
            epoch: 2,
            start: renewed,
        },
    });
    peer.session.pump(24);
    assert!(!peer.session.is_awaiting_snapshot());
    assert_eq!(peer.session.epoch(), 2);
    assert_eq!(peer.session.lockstep().unwrap().sim().tick_count(), 0);
}

#[test]
fn open_map_interrupted_before_start_reassembles_from_offset_zero_after_reconnect() {
    let mut peer = SnapshotEndpoint::connected(1);
    let chunk = proto::room::BLOB_CHUNK;
    let bytes = vec![42; chunk + 720];
    let hash = BlobHash::of(&bytes);
    peer.start.level = hash;
    let lobby = RoomCore::new_open_session(
        RoomConfig::new(RoomCode(ROOM.into()), RoomKind::Relay),
        peer.start.clone(),
        vec![],
        0,
    )
    .lobby();
    let welcome = |conn| ServerMsg::Welcome {
        conn: ConnId(conn),
        seat: None,
        token: None,
        lobby: lobby.clone(),
        log_from: 0,
        log_end: u32::MAX,
    };
    let prefix = ServerMsg::Blob {
        hash,
        offset: 0,
        bytes: bytes[..chunk].to_vec(),
    };
    peer.send(welcome(1));
    peer.send(prefix.clone());
    peer.session.pump(1);
    assert!(peer.session.blobs().get(hash).is_none());
    assert!(peer.session.lockstep().is_none());
    peer.server.borrow_mut().as_mut().unwrap().close();
    peer.session.pump(2);
    peer.session.pump(3);
    peer.send(welcome(2));
    peer.send(prefix);
    peer.session.pump(4);
    peer.send(ServerMsg::Blob {
        hash,
        offset: chunk as u32,
        bytes: bytes[chunk..].to_vec(),
    });
    peer.send(ServerMsg::Log {
        seq: 0,
        entry: LogEntry::OpenStart {
            epoch: 1,
            start: peer.start.clone(),
        },
    });
    peer.session.pump(5);
    assert_eq!(peer.session.blobs().get(hash), Some(bytes.as_slice()));
    assert!(peer.session.lockstep().unwrap().sim().is_open_sandbox());
    assert!(peer.session.drain_events().contains(&SessionEvent::Started));
}

#[test]
fn open_in_ring_resume_updates_art_and_re_equipping_a_pruned_skin_restores_it() {
    let mut w = World::new();
    let owner = w.join("Host", Role::Player);
    w.steps(4);
    w.s(owner)
        .lobby_op(LobbyOp::SetConfig(MatchConfig {
            mode: MatchMode::Sandbox,
            ..MatchConfig::duel()
        }))
        .unwrap();
    w.lobby_ready();
    let selected = w.s(owner).lobby().unwrap().level.unwrap();
    let old = w.s(owner).upload_blob(vec![55; 600]).unwrap();
    w.s(owner)
        .lobby_op(LobbyOp::SetSkin {
            seat: SeatId(0),
            skin: Some(old),
            tombstone: TombstoneMask::SOLID,
        })
        .unwrap();
    w.s(owner).start_open_session().unwrap();
    w.steps(8);
    let watcher = w.join("Observer", Role::Player);
    w.steps(60);
    assert!(w.s(watcher).blobs().get(old).is_some());

    // Drop the watcher before the host's new outfit is broadcast.
    w.cut(watcher);
    let newer = w.s(owner).upload_blob(vec![22; 600]).unwrap();
    // The owner relies on the same activation echo as every other peer.
    assert!(w.s(owner).blobs().get(newer).is_none());
    let equip = |world: &mut World, hash| {
        world.s(owner).leave_seat(SeatId(0)).unwrap();
        world
            .s(owner)
            .enter_seat(
                SeatStart {
                    skin: Some(hash),
                    ..open_player(0)
                },
                None,
            )
            .unwrap();
        world.steps(20);
    };
    equip(&mut w, newer);
    assert!(w.events(watcher).contains(&SessionEvent::Reconnected));
    assert!(
        !w.events(watcher)
            .iter()
            .any(|e| matches!(e, SessionEvent::SnapshotPending { .. }))
    );
    for id in [owner, watcher] {
        assert!(w.s(id).blobs().get(selected).is_some());
        assert!(w.s(id).blobs().get(old).is_none());
        assert_eq!(w.s(id).blobs().get(newer), Some([22u8; 600].as_slice()));
    }

    // No re-upload. Both peers now rely on the stored, verified room copy.
    equip(&mut w, old);
    for id in [owner, watcher] {
        assert!(w.s(id).blobs().get(selected).is_some());
        assert_eq!(w.s(id).blobs().get(old), Some([55u8; 600].as_slice()));
        assert!(w.s(id).blobs().get(newer).is_none());
    }
    assert!(w.host.room().desyncs().is_empty());
}

#[test]
fn local_upload_between_a_peer_skin_and_its_roster_keeps_the_pending_skin() {
    let mut peer = SnapshotEndpoint::new(2, true);
    let art = vec![128; 600];
    let remote = BlobHash::of(&art);
    peer.send(ServerMsg::Blob {
        hash: remote,
        offset: 0,
        bytes: art.clone(),
    });
    peer.session.pump(2);
    let mut roster = peer.session.lobby().unwrap().clone();
    assert!(roster.seats[1].skin.is_none());
    assert_eq!(peer.session.blobs().get(remote), Some(art.as_slice()));

    // Local wardrobe changes can race the next poll. None has been activated.
    for i in 0..64u8 {
        let local = peer.session.upload_blob(vec![i; 600]).unwrap();
        assert!(peer.session.blobs().get(local).is_none());
    }
    roster.seats[1].skin = Some(remote);
    peer.send(ServerMsg::LobbyState(roster.clone()));
    peer.session.pump(3);
    assert_eq!(peer.session.blobs().get(remote), Some(art.as_slice()));

    let local = vec![63; 600];
    let hash = BlobHash::of(&local);
    peer.send(ServerMsg::Blob {
        hash,
        offset: 0,
        bytes: local.clone(),
    });
    roster.seats[0].skin = Some(hash);
    peer.send(ServerMsg::LobbyState(roster));
    peer.session.pump(4);
    assert_eq!(peer.session.blobs().get(hash), Some(local.as_slice()));
    assert_eq!(peer.session.blobs().get(remote), Some(art.as_slice()));
    assert!(peer.session.blobs().get(peer.start.level).is_some());
}

#[test]
fn open_receiver_keeps_the_level_but_bounds_art_without_a_roster_update() {
    let mut peer = SnapshotEndpoint::new(1, true);
    let too_big = vec![22; proto::room::MAX_OPEN_SKIN_BYTES + 1];
    let oversized = BlobHash::of(&too_big);
    peer.send(ServerMsg::Blob {
        hash: oversized,
        offset: 0,
        bytes: too_big,
    });
    let mut sent = vec![];
    for i in 0..60u8 {
        let bytes = vec![i; 512];
        let hash = BlobHash::of(&bytes);
        peer.send(ServerMsg::Blob {
            hash,
            offset: 0,
            bytes,
        });
        sent.push(hash);
    }
    peer.session.pump(2);
    let blobs = peer.session.blobs();
    assert!(blobs.get(peer.start.level).is_some());
    assert!(blobs.get(oversized).is_none());
    assert!(blobs.get(*sent.last().unwrap()).is_some());
    assert!(
        sent.iter().filter(|&&h| blobs.get(h).is_some()).count()
            <= usize::from(proto::MAX_SEATS) + 1
    );
}

#[test]
fn a_live_match_ends_during_catch_up_and_the_last_seconds_play_normally() {
    let mut w = World::new();
    w.join("Ada", Role::Player);
    w.join("Bo", Role::Player);
    w.steps(3);
    let mut cfg = MatchConfig::duel();
    cfg.mode = MatchMode::Live;
    w.s(0).lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
    w.steps(3);
    w.lobby_ready();
    w.s(0).want_watch_ticket().unwrap();
    w.s(0).lobby_op(LobbyOp::Start).unwrap();
    w.steps(1950);
    let ticket = w
        .events(0)
        .iter()
        .find_map(|e| match e {
            SessionEvent::WatchTicket(k) => Some(k.clone()),
            _ => None,
        })
        .unwrap();
    let key = proto::WatchKey([7; 16]);
    assert_eq!(w.host.set_watch_key(&ticket, key.clone()), 200);
    let viewer = w.join("Mara", Role::Spectator);
    w.s(viewer).watch();
    w.steps(4);
    let code = RoomCode(ROOM.into());
    let nonce = w.s(viewer).watch_challenge().unwrap();
    let member = proto::MemberId(1);
    w.s(viewer).answer_watch(
        &code,
        nonce,
        member,
        "Mara".into(),
        key.sign(&code, nonce, member, "Mara").unwrap(),
    );
    // Keep draining the socket but give playback no CPU until the room is gone.
    for _ in 0..1800 {
        w.step_holding(Some(viewer));
    }
    assert_eq!(w.host.room().phase(), RoomPhase::Over);
    assert_eq!(w.s(viewer).state(), &SessionState::Ended);
    assert!(w.s(viewer).watch_backlog().is_some());
    let mut normal = 0;
    let mut fast = 0;
    for _ in 0..500 {
        let s = w.s(viewer);
        let ls = s.lockstep().unwrap();
        if ls.outcome().is_some() {
            break;
        }
        let (ticks, catchup) = s.closing_trial(ls.live_buffered_ticks(), 1).unwrap();
        if catchup {
            fast += 1;
        } else {
            assert_eq!(ticks, 1);
            assert!(s.watch_backlog().is_none());
            normal += 1;
        }
        s.lockstep_mut()
            .unwrap()
            .advance(ticks.min(128), &mut vec![]);
    }
    assert!(fast > 0);
    assert!(
        (178..=180).contains(&normal),
        "{normal} ticks at normal speed"
    );
    let expected = w.s(0).lockstep().unwrap().live_hash_trail().to_vec();
    let ls = w.s(viewer).lockstep().unwrap();
    assert!(ls.outcome().is_some());
    assert_eq!(ls.live_hash_trail(), expected);
}

#[test]
fn a_live_viewer_resumes_once_after_a_move_reages_the_ring() {
    let mut w = World::new();
    w.join("Ada", Role::Player);
    w.join("Bo", Role::Player);
    w.steps(3);
    let mut cfg = MatchConfig::duel();
    cfg.mode = MatchMode::Live;
    w.s(0).lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
    w.steps(3);
    w.lobby_ready();
    w.s(0).want_watch_ticket().unwrap();
    w.s(0).lobby_op(LobbyOp::Start).unwrap();
    w.steps(4);
    let ticket = w
        .events(0)
        .iter()
        .find_map(|e| match e {
            SessionEvent::WatchTicket(k) => Some(k.clone()),
            _ => None,
        })
        .unwrap();
    let key = proto::WatchKey([7; 16]);
    assert_eq!(w.host.set_watch_key(&ticket, key.clone()), 200);
    let viewer = w.join("Mara", Role::Spectator);
    w.s(viewer).watch();
    let code = RoomCode(ROOM.into());
    let prove = |w: &mut World| {
        let nonce = w.s(viewer).watch_challenge().unwrap();
        let member = proto::MemberId(1);
        w.s(viewer).answer_watch(
            &code,
            nonce,
            member,
            "Mara".into(),
            key.sign(&code, nonce, member, "Mara").unwrap(),
        );
        w.steps(4);
        assert_eq!(w.s(viewer).state(), &SessionState::Playing);
    };
    w.steps(4);
    prove(&mut w);
    w.steps(500);
    let tick = |w: &mut World| w.s(viewer).lockstep().unwrap().sim().tick_count();
    let before = tick(&mut w);
    assert!(before > 120);
    let room = RoomCore::import(
        RoomConfig::new(code.clone(), RoomKind::Relay),
        &w.host.room().export(w.now),
        w.now,
    )
    .unwrap();
    w.host.close_all();
    w.host = RoomHost::from_room(room, Box::new(|| [91; 16]));
    w.steps(130);
    prove(&mut w);
    w.steps(150);
    assert_eq!(tick(&mut w), before);
    w.steps(200);
    assert!(tick(&mut w) > before);
    let hashes = w.s(viewer).lockstep().unwrap().live_hash_trail().to_vec();
    assert!(hashes.len() >= 3);
    assert!(
        w.s(0)
            .lockstep()
            .unwrap()
            .live_hash_trail()
            .starts_with(&hashes)
    );
    assert_eq!(
        w.events(viewer)
            .iter()
            .filter(|e| matches!(e, SessionEvent::Started))
            .count(),
        1
    );
}

#[test]
fn proved_watcher_reconnects_without_casting_a_vote() {
    let mut w = World::new();
    w.join("Ada", Role::Player);
    w.join("Bo", Role::Player);
    w.steps(3);
    w.lobby_ready();
    w.s(0).want_watch_ticket().unwrap();
    w.s(0).lobby_op(LobbyOp::Start).unwrap();
    w.steps(4);
    let ticket = w
        .events(0)
        .iter()
        .find_map(|e| {
            if let SessionEvent::WatchTicket(k) = e {
                Some(k.clone())
            } else {
                None
            }
        })
        .unwrap();
    let key = proto::WatchKey([7; 16]);
    assert_eq!(w.host.set_watch_key(&ticket, key.clone()), 200);
    let id = w.join("Mara", Role::Spectator);
    w.s(id).watch();
    let room = RoomCode(ROOM.into());
    let member = proto::MemberId(1);
    for retry in [false, true] {
        if retry {
            w.cut(id);
            w.steps(130);
        }
        w.steps(4);
        let nonce = w
            .events(id)
            .iter()
            .rev()
            .find_map(|e| {
                if let SessionEvent::WatchChallenge(n) = e {
                    Some(*n)
                } else {
                    None
                }
            })
            .unwrap();
        w.s(id).answer_watch(
            &room,
            nonce,
            member,
            "Mara".into(),
            key.sign(&room, nonce, member, "Mara").unwrap(),
        );
        w.steps(10);
        assert_eq!(w.s(id).state(), &SessionState::Playing);
        assert!(w.s(id).token().is_none());
        assert!(w.s(id).lobby_op(LobbyOp::Start).is_err());
    }
    w.play_until_over(50_000);
    w.assert_converged();
}

/// Somebody who didn't open the room asks for the ticket. The refusal costs them nothing.
#[test]
fn a_refused_ticket_does_not_end_the_match_for_a_player() {
    let mut w = World::new();
    w.join("Ada", Role::Player);
    let b = w.join("Bo", Role::Player);
    w.steps(3);
    w.lobby_ready();
    w.s(0).lobby_op(LobbyOp::Start).unwrap();
    w.steps(4);
    w.s(b).want_watch_ticket().unwrap();
    w.steps(4);
    assert!(
        w.events(b)
            .contains(&SessionEvent::Error(ErrorCode::CannotWatch))
    );
    w.cut(b);
    w.steps(130);
    assert_eq!(w.s(b).state(), &SessionState::Playing);
}

/// The party asked for patience, then the room can't be reached for a while.
#[test]
fn a_waiting_friend_does_not_connect_without_a_pause() {
    let tries = Rc::new(Cell::new(0usize));
    let tries2 = Rc::clone(&tries);
    let connect = Box::new(move || {
        tries2.set(tries2.get() + 1);
        let gone = TransportEvent::Closed(CloseReason::Error("502".into()));
        if tries2.get() == 1 {
            let nonce =
                TransportEvent::Message(encode(&ServerMsg::WatchChallenge { nonce: [1; 16] }));
            Scripted([TransportEvent::Open, nonce].into())
        } else {
            Scripted([gone].into())
        }
    });
    let mut s: Session<Scripted, FakeSim, FakeFactory> = Session::new(
        SessionConfig::new(
            RoomCode(ROOM.into()),
            "Mara",
            Role::Spectator,
            7,
            TransportKind::Relay,
        ),
        connect,
        FakeFactory::default(),
    );
    s.watch();
    let mut now = 0;
    while now < 14_000 {
        s.pump(now);
        if now == 160 {
            assert!(s.watch_challenge().is_some());
            s.watch_busy();
        }
        now += 16;
    }
    assert!(tries.get() < 10, "{} connections in 14 s", tries.get());
}

#[test]
fn a_busy_watch_queue_retries_at_two_four_and_eight_seconds() {
    let attempts = Rc::new(Cell::new(0));
    let calls = Rc::clone(&attempts);
    let connector = Box::new(move || {
        calls.set(calls.get() + 1);
        Scripted(
            [
                TransportEvent::Open,
                TransportEvent::Message(encode(&ServerMsg::Error {
                    code: ErrorCode::RateLimited,
                })),
                TransportEvent::Closed(CloseReason::Remote),
            ]
            .into(),
        )
    });
    let mut s: Session<Scripted, FakeSim, FakeFactory> = Session::new(
        SessionConfig::new(
            RoomCode(ROOM.into()),
            "Mara",
            Role::Spectator,
            7,
            TransportKind::Relay,
        ),
        connector,
        FakeFactory::default(),
    );
    s.watch();
    for (now, n) in [
        (0, 1),
        (1999, 1),
        (2000, 2),
        (5999, 2),
        (6000, 3),
        (13999, 3),
        (14000, 4),
        (18000, 4),
    ] {
        s.pump(now);
        assert_eq!(attempts.get(), n);
    }
    assert_eq!(
        s.state(),
        &SessionState::Failed(Failure::Refused(ErrorCode::RateLimited))
    );
}
