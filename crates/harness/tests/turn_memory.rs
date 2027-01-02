//! What a room keeps in memory for a turn-based match, whatever its players send.
//!
//! A counting global allocator, for this test binary only.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use proto::lockstep::{BATCH_TICKS, MAX_UNCONFIRMED_TICKS};
use proto::room::{
    HELD_INPUT_BYTES, MAX_MOVED_TURN_LOG_BYTES, MAX_TURN_LOG_BYTES, TURN_LOG_RESERVE,
};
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

fn hash(next: SeatId) -> TurnHash {
    TurnHash {
        turn: 0,
        tick: 1,
        hash: 7,
        next_seat: Some(next),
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
        (false, TURN_LOG_RESERVE - HELD_INPUT_BYTES),
    ] {
        let mut t = Table::started(2);
        t.room.set_turn_space(limit + HELD_INPUT_BYTES);
        let frames = batch(long);
        let base = CURRENT.load(Ordering::Relaxed);
        let (mut most, mut sent, mut ended) = (0, 0u32, Vec::new());
        while let RoomPhase::Playing { turn, active } = t.room.phase() {
            let msg = ClientMsg::Input {
                seat: active,
                turn,
                frames: frames.clone(),
            };
            ended = t.say(u16::from(active.0) + 1, &msg);
            sent += 1;
            if sent.is_multiple_of(300) {
                t.end_turn(2);
            }
            t.room.tick(t.now);
            most = most.max(CURRENT.load(Ordering::Relaxed).saturating_sub(base));
            assert!(t.room.turn_log_bytes() <= limit);
        }
        println!("long {long}: {most} bytes after {sent} messages, limit {limit}");
        // Beside the log: a few messages and hashes.
        assert!(most <= limit + (16 << 10), "{most} bytes");
        assert!(most > limit - limit / 16 - (32 << 10), "{most} bytes");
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
fn input_ahead_of_its_turn_fits_the_space_kept_for_it() {
    let _one = MEASURE.lock().unwrap();
    let mut t = Table::started(6);
    let before = CURRENT.load(Ordering::Relaxed);
    let frames = batch(true);
    // With four who disagree the match would be over.
    for conn in 1..=3u16 {
        let seat = SeatId(conn as u8 - 1);
        t.say(conn, &ClientMsg::TurnHash(hash(seat)));
        let msg = ClientMsg::Input {
            seat,
            turn: 1,
            frames: frames.clone(),
        };
        for _ in 0..400 {
            t.say(conn, &msg);
        }
    }
    let real = CURRENT.load(Ordering::Relaxed) - before;
    println!("{real} bytes in use");
    let ticks = 3 * MAX_UNCONFIRMED_TICKS;
    assert!(real >= ticks * size_of::<(TickInput, u16)>());
    assert!(real <= HELD_INPUT_BYTES, "{real}");
    // One more who disagrees, and the match is over.
    t.say(4, &ClientMsg::TurnHash(hash(SeatId(3))));
    assert!(matches!(t.room.phase(), RoomPhase::Desynced { .. }));
    let left = CURRENT.load(Ordering::Relaxed) - before;
    assert!(left < 8 << 10, "{left}");
}

/// Input ahead of its turn is taken even if the log has no space for it. A page that is refused time and
/// again would leave the match, and only the late one decides whether there is a next turn.
#[test]
fn a_full_log_ends_the_match_for_everybody_and_refuses_nobody() {
    let _one = MEASURE.lock().unwrap();
    let mut t = Table::started(3);
    t.room.set_turn_space((16 << 10) + HELD_INPUT_BYTES);
    let input = |turn| ClientMsg::Input {
        seat: SeatId(1),
        turn,
        frames: batch(true),
    };
    let hash = ClientMsg::TurnHash(hash(SeatId(1)));
    t.say(2, &hash);
    for n in 0..MAX_UNCONFIRMED_TICKS / BATCH_TICKS {
        assert!(t.say(2, &input(1)).is_empty(), "message {n}");
    }
    let out = t.say(1, &hash);
    for n in 1..=3 {
        let over = |o: &&Out| matches!(o, Out::Send(c, ServerMsg::Desync { .. }) if c.0 == n);
        assert_eq!(out.iter().filter(over).count(), 1);
        // What was logged before that arrived whole and in order, and nothing of the rest.
        let logged = out.iter().filter_map(|o| match o {
            Out::Send(c, ServerMsg::Log { seq, .. }) if c.0 == n => Some(*seq as usize),
            _ => None,
        });
        assert!(logged.eq(1..t.room.log().len()));
    }
    assert!(
        !out.iter()
            .any(|o| matches!(o, Out::Send(_, ServerMsg::Error { .. })))
    );
    assert!(t.room.turn_log_bytes() <= 16 << 10);
}

/// A server of an earlier version has no limit for its logs. A match that comes with a longer one goes on
/// with what it has, and ends where it would need more. No match comes with any amount.
#[test]
fn a_match_from_another_server_goes_on_with_a_longer_log() {
    let _one = MEASURE.lock().unwrap();
    for (mib, comes) in [(3, true), (5, true), (9, false)] {
        let t = Table::started(2);
        let mut bytes = t.room.export(t.now);
        // The log is the sequence before the last one (files: none), and begins with its length.
        let start = encode(&t.room.log()[0]);
        assert_eq!(bytes.pop(), Some(0));
        bytes.truncate(bytes.len() - start.len());
        assert_eq!(bytes.pop(), Some(1));
        let entry = encode(&LogEntry::Input {
            seat: SeatId(0),
            turn: 1,
            frames: batch(false),
        });
        let many = (mib << 20) / (entry.len() + 2);
        bytes.extend(encode(&(many as u32 + 1)));
        bytes.extend(&start);
        for _ in 0..many {
            bytes.extend(&entry);
        }
        bytes.push(0);
        let cfg = RoomConfig::new(RoomCode("MEM0RY".into()), RoomKind::Relay);
        let room = RoomCore::import(cfg, &bytes, 0);
        assert_eq!(room.is_ok(), comes, "{mib} MiB");
        let Ok(mut room) = room else {
            continue;
        };
        assert!(room.export(0)[8..].ends_with(&bytes[bytes.len() - 1000..]));
        let brought = room.turn_log_bytes();
        assert!(brought > mib << 20 && brought <= MAX_MOVED_TURN_LOG_BYTES);
        let most = brought.max(MAX_TURN_LOG_BYTES);
        assert_eq!(room.max_turn_space(), most + HELD_INPUT_BYTES);
        assert_eq!(room.turn_reserve(), brought + HELD_INPUT_BYTES);
        // As the relay does on every pass.
        room.set_turn_space(room.max_turn_space());
        let mut t = Table { room, now: 1_000 };
        for n in 1..=2u16 {
            let hello = ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: 42,
                room: RoomCode("MEM0RY".into()),
                token: Some(proto::SeatToken([n as u8; 16])),
                name: format!("P{n}"),
                role: Role::Player,
                resume_seq: Some(many as u32),
            };
            t.say(n, &hello);
        }
        t.room.tick(t.now);
        let mut played = 0;
        while let RoomPhase::Playing { turn, active } = t.room.phase() {
            let msg = ClientMsg::Input {
                seat: active,
                turn,
                frames: batch(false),
            };
            t.say(u16::from(active.0) + 1, &msg);
            played += 1;
            if played % 300 == 0 {
                t.end_turn(2);
            }
            assert!(t.room.turn_log_bytes() <= most);
        }
        println!("{mib} MiB: {played} more messages");
        assert!(played > 10);
    }
}

#[test]
fn a_match_starts_only_with_space_of_its_own() {
    let mut t = Table::lobby(2);
    assert_eq!(t.room.turn_reserve(), 0);
    t.room.set_turn_space(TURN_LOG_RESERVE - 1);
    let out = t.say(1, &ClientMsg::Lobby(LobbyOp::Start));
    let code = ErrorCode::CannotStart;
    assert_eq!(out, [Out::Send(ConnId(1), ServerMsg::Error { code })]);
    assert_eq!(t.room.phase(), RoomPhase::Lobby);
    t.room.set_turn_space(TURN_LOG_RESERVE);
    t.say(1, &ClientMsg::Lobby(LobbyOp::Start));
    assert!(matches!(t.room.phase(), RoomPhase::Playing { .. }));
    assert_eq!(t.room.turn_reserve(), TURN_LOG_RESERVE);
    assert!(matches!(t.room.log()[..], [LogEntry::Start(_)]));
}
