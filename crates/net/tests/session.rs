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
        let mut n = 0u8;
        World {
            host: RoomHost::new(
                RoomConfig::new(RoomCode(ROOM.into()), RoomKind::Relay),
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
        self.now += 16;
        for t in self.pending.borrow_mut().drain(..) {
            self.host.accept(t).unwrap();
        }
        self.host.pump(self.now);
        for (s, _, rng, evs) in &mut self.clients {
            s.pump(self.now);
            play_frame(s, rng);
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
    let mut w = World::new();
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
