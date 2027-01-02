//! What a room keeps in memory for a turn-based match, whatever its players send.
//!
//! A counting global allocator, for this test binary only.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use proto::lockstep::{BATCH_TICKS, MAX_UNCONFIRMED_TICKS};
use proto::room::{MAX_TURN_LOG_BYTES, TURN_LOG_RESERVE};
use proto::{
    Act, BlobHash, ClientMsg, ConnId, ErrorCode, Frames, LobbyOp, LogEntry, MatId, Out,
    PROTO_VERSION, Role, RoomCode, RoomConfig, RoomCore, RoomKind, RoomPhase, SandboxOp, SeatId,
    ServerMsg, TickInput, TurnHash, encode,
};

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards every call unchanged to `System`; only adds relaxed counters.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CURRENT.fetch_add(layout.size(), Ordering::Relaxed);
        // SAFETY: same contract as the caller's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        CURRENT.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: `ptr` came from `System.alloc` with this `layout`.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// One measurement at a time when tests share a process.
static MEASURE: Mutex<()> = Mutex::new(());

const LEVEL: BlobHash = BlobHash(0xBEEF);

struct Table {
    room: RoomCore,
    now: u64,
}

impl Table {
    /// Two or more players, each on a connection of their own.
    fn lobby(players: u16) -> Table {
        let code = RoomCode("MEM0RY".into());
        let mut t = Table {
            room: RoomCore::new(RoomConfig::new(code.clone(), RoomKind::Relay)),
            now: 0,
        };
        for n in 1..=players {
            let hello = ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: 42,
                room: code.clone(),
                token: None,
                name: format!("P{n}"),
                role: Role::Player,
                resume_seq: None,
            };
            t.say(n, &hello);
        }
        t.say(1, &ClientMsg::Lobby(LobbyOp::SetLevel(LEVEL)));
        for n in 1..=players {
            t.say(n, &ClientMsg::Lobby(LobbyOp::BlobOk(LEVEL)));
            t.say(n, &ClientMsg::Lobby(LobbyOp::SetReady(true)));
        }
        t
    }

    fn started(players: u16) -> Table {
        let mut t = Table::lobby(players);
        t.say(1, &ClientMsg::Lobby(LobbyOp::Start));
        assert!(matches!(t.room.phase(), RoomPhase::Playing { .. }));
        t
    }

    /// As it comes from a socket. Returns what the room sends.
    fn say(&mut self, conn: u16, msg: &ClientMsg) -> Vec<Out> {
        self.now += 17;
        let fresh = [conn as u8; 16];
        (self.room).handle_bytes(self.now, ConnId(conn), &encode(msg), fresh)
    }

    /// Everybody has finished this turn.
    fn end_turn(&mut self, players: u16) {
        let RoomPhase::Playing { turn, active } = self.room.phase() else {
            return;
        };
        for n in 1..=players {
            let hash = TurnHash {
                turn,
                tick: turn,
                hash: 7,
                next_seat: Some(SeatId((active.0 + 1) % players as u8)),
            };
            self.say(n, &ClientMsg::TurnHash(hash));
        }
    }
}

/// Short on the wire, or as long as input can be.
fn batch(long: bool) -> Frames {
    let stroke = sim::Stroke {
        n: 16,
        pts: [(u16::MAX, u16::MAX); 16],
    };
    let paint = SandboxOp::PaintStroke {
        stroke,
        mat: MatId(200),
        radius: 9,
    };
    let tick = |i: usize| TickInput {
        buttons: (i % 2) as u8,
        aim: if long { u16::MAX } else { 0 },
        act: long.then_some(Act::Sandbox(paint)),
    };
    Frames::encode(&(0..BATCH_TICKS).map(tick).collect::<Vec<_>>())
}

#[test]
fn a_match_without_an_end_stops_at_its_limit() {
    let _one = MEASURE.lock().unwrap();
    for (long, limit) in [
        (true, MAX_TURN_LOG_BYTES),
        (false, MAX_TURN_LOG_BYTES),
        (false, TURN_LOG_RESERVE),
    ] {
        let mut t = Table::started(2);
        t.room.set_turn_log_limit(limit);
        let frames = batch(long);
        let base = CURRENT.load(Ordering::Relaxed);
        let (mut most, mut sent, mut ended) = (0, 0u32, Vec::new());
        while let RoomPhase::Playing { turn, active } = t.room.phase() {
            let msg = ClientMsg::Input {
                seat: active,
                turn,
                frames: frames.clone(),
            };
            t.say(u16::from(active.0) + 1, &msg);
            sent += 1;
            if sent.is_multiple_of(300) {
                t.end_turn(2);
            }
            ended = t.room.tick(t.now);
            most = most.max(CURRENT.load(Ordering::Relaxed).saturating_sub(base));
            assert!(t.room.turn_bytes() <= limit + (16 << 10));
        }
        println!("long {long}: {most} bytes after {sent} messages, limit {limit}");
        assert!(most <= limit + (128 << 10), "{most} bytes");
        // Everybody hears that it is over, and nothing more is kept.
        assert!(matches!(t.room.phase(), RoomPhase::Desynced { .. }));
        for n in 1..=2 {
            let over = |o: &Out| matches!(o, Out::Send(c, ServerMsg::Desync { .. }) if c.0 == n);
            assert!(ended.iter().any(over), "{ended:?}");
        }
        let entries = t.room.log().len();
        for turn in [0, 1, sent / 300] {
            for seat in [SeatId(0), SeatId(1)] {
                let msg = ClientMsg::Input {
                    seat,
                    turn,
                    frames: frames.clone(),
                };
                t.say(u16::from(seat.0) + 1, &msg);
            }
        }
        assert_eq!(t.room.log().len(), entries);
    }
}

#[test]
fn input_ahead_of_its_turn_is_small_and_counted() {
    let _one = MEASURE.lock().unwrap();
    let mut t = Table::started(6);
    let before = (t.room.turn_bytes(), CURRENT.load(Ordering::Relaxed));
    let frames = batch(true);
    // With four who disagree the match would be over.
    for conn in 1..=3u16 {
        let seat = SeatId(conn as u8 - 1);
        let hash = TurnHash {
            turn: 0,
            tick: 1,
            hash: 7,
            next_seat: Some(seat),
        };
        t.say(conn, &ClientMsg::TurnHash(hash));
        let msg = ClientMsg::Input {
            seat,
            turn: 1,
            frames: frames.clone(),
        };
        for _ in 0..400 {
            t.say(conn, &msg);
        }
    }
    let counted = t.room.turn_bytes() - before.0;
    let real = CURRENT.load(Ordering::Relaxed) - before.1;
    println!("{counted} bytes counted, {real} in use");
    let ticks = 3 * MAX_UNCONFIRMED_TICKS;
    assert!(counted >= ticks * size_of::<(TickInput, u16)>());
    assert!(counted <= 128 << 10 && real <= 128 << 10);
    // A room at its limit takes no more of it, and says so.
    t.room.set_turn_log_limit(t.room.turn_bytes() - 1);
    let hash = TurnHash {
        turn: 0,
        tick: 1,
        hash: 7,
        next_seat: Some(SeatId(0)),
    };
    t.say(1, &ClientMsg::TurnHash(hash));
    let input = |turn| ClientMsg::Input {
        seat: SeatId(0),
        turn,
        frames: batch(true),
    };
    let refused = |out: Vec<Out>| {
        let code = ErrorCode::RateLimited;
        out.contains(&Out::Send(ConnId(1), ServerMsg::Error { code }))
    };
    let taken = (0..100)
        .take_while(|_| !refused(t.say(1, &input(1))))
        .count();
    assert!((90..100).contains(&taken), "{taken} messages");
}

#[test]
fn a_match_starts_only_with_space_of_its_own() {
    let mut t = Table::lobby(2);
    assert_eq!(t.room.turn_reserve(), 0);
    t.room.set_turn_log_limit(TURN_LOG_RESERVE - 1);
    let out = t.say(1, &ClientMsg::Lobby(LobbyOp::Start));
    let code = ErrorCode::CannotStart;
    assert_eq!(out, [Out::Send(ConnId(1), ServerMsg::Error { code })]);
    assert_eq!(t.room.phase(), RoomPhase::Lobby);
    t.room.set_turn_log_limit(TURN_LOG_RESERVE);
    t.say(1, &ClientMsg::Lobby(LobbyOp::Start));
    assert!(matches!(t.room.phase(), RoomPhase::Playing { .. }));
    assert_eq!(t.room.turn_reserve(), TURN_LOG_RESERVE);
    assert!(matches!(t.room.log()[..], [LogEntry::Start(_)]));
}
