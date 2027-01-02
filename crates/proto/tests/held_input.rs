//! Input that comes ahead of its turn: a page has finished the turn before, another one's hash is late.

use proto::lockstep::{BATCH_TICKS, MAX_UNCONFIRMED_TICKS};
use proto::{
    BlobHash, BotKind, ClientMsg, ConnId, ErrorCode, Frames, LobbyOp, LogEntry, Out, PROTO_VERSION,
    Role, RoomCode, RoomConfig, RoomCore, RoomKind, RoomPhase, SeatId, SeatToken, ServerMsg,
    TickInput, TurnHash,
};

const LEVEL: BlobHash = BlobHash(0xBEEF);
/// Everything a page sends before it waits for the room.
const BATCHES: u16 = (MAX_UNCONFIRMED_TICKS / BATCH_TICKS) as u16;

struct Table {
    room: RoomCore,
    now: u64,
}

impl Table {
    /// Three players on connections 1 to 3 and, if asked for, a bot that the first one drives.
    fn new(bot: bool) -> Table {
        let code = RoomCode("HE1D1N".into());
        let mut t = Table {
            room: RoomCore::new(RoomConfig::new(code, RoomKind::Relay)),
            now: 0,
        };
        for n in 1..=3 {
            t.hello(n, None);
        }
        if bot {
            t.say(1, ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy)));
        }
        t.say(1, ClientMsg::Lobby(LobbyOp::SetLevel(LEVEL)));
        for n in 1..=3 {
            t.say(n, ClientMsg::Lobby(LobbyOp::BlobOk(LEVEL)));
            t.say(n, ClientMsg::Lobby(LobbyOp::SetReady(true)));
        }
        t.say(1, ClientMsg::Lobby(LobbyOp::Start));
        assert!(matches!(t.room.phase(), RoomPhase::Playing { turn: 0, .. }));
        t
    }

    fn hello(&mut self, conn: u16, token: Option<u8>) {
        let msg = ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id: 42,
            room: RoomCode("HE1D1N".into()),
            token: token.map(|n| SeatToken([n; 16])),
            name: format!("P{conn}"),
            role: Role::Player,
            resume_seq: None,
        };
        self.say(conn, msg);
    }

    /// What the room answers to this connection, if it is an error.
    fn say(&mut self, conn: u16, msg: ClientMsg) -> Option<ErrorCode> {
        self.now += 20;
        let out = self
            .room
            .handle(self.now, ConnId(conn), msg, [conn as u8; 16]);
        out.iter().find_map(|o| match o {
            Out::Send(c, ServerMsg::Error { code }) if c.0 == conn => Some(*code),
            _ => None,
        })
    }

    fn hash(&mut self, conn: u16, next: u8) {
        let hash = TurnHash {
            turn: 0,
            tick: 100,
            hash: 7,
            next_seat: Some(SeatId(next)),
        };
        assert_eq!(self.say(conn, ClientMsg::TurnHash(hash)), None);
    }

    fn input(&mut self, conn: u16, seat: u8, turn: u32, frames: Frames) -> Option<ErrorCode> {
        let seat = SeatId(seat);
        self.say(conn, ClientMsg::Input { seat, turn, frames })
    }

    /// The `n`th batch of somebody who turns as they go: no two ticks are alike.
    fn batch(n: u16) -> Frames {
        let tick = |i| TickInput {
            aim: n * BATCH_TICKS as u16 + i,
            ..TickInput::default()
        };
        Frames::encode(&(0..BATCH_TICKS as u16).map(tick).collect::<Vec<_>>())
    }

    /// All that a page sends ahead for turn 1.
    fn ahead(&mut self, conn: u16, seat: u8) {
        for n in 0..BATCHES {
            let refused = self.input(conn, seat, 1, Self::batch(n));
            assert_eq!(refused, None, "batch {n}");
        }
    }

    /// Everything logged for turn 1.
    fn played(&self) -> Vec<(SeatId, Frames)> {
        let log = self.room.log();
        let of_turn = |e: &LogEntry| match e {
            LogEntry::Input { seat, turn, frames } if *turn == 1 => Some((*seat, frames.clone())),
            _ => None,
        };
        log.iter().filter_map(of_turn).collect()
    }

    /// Turn 1 has begun, and the log has the whole turn of `seat` once, in order.
    fn all_once(&self, seat: u8) {
        assert!(matches!(
            self.room.phase(),
            RoomPhase::Playing { turn: 1, .. }
        ));
        let all: Vec<_> = (0..BATCHES)
            .map(|n| (SeatId(seat), Self::batch(n)))
            .collect();
        assert!(self.played() == all, "{} entries", self.played().len());
    }
}

#[test]
fn a_message_holds_one_batch() {
    let mut t = Table::new(false);
    let RoomPhase::Playing { active, .. } = t.room.phase() else {
        panic!()
    };
    let conn = u16::from(active.0) + 1;
    let runs = |n: u16| {
        let run = |aim| {
            (
                TickInput {
                    aim,
                    ..TickInput::default()
                },
                1,
            )
        };
        Frames((0..n).map(run).collect())
    };
    let before = t.room.log().len();
    let most = BATCH_TICKS as u16;
    for turn in [0, 1] {
        let refused = t.input(conn, active.0, turn, runs(most + 1));
        assert_eq!(refused, Some(ErrorCode::Malformed));
    }
    assert_eq!(t.room.log().len(), before);
    assert_eq!(t.input(conn, active.0, 0, runs(most)), None);
    assert_eq!(t.room.log().len(), before + 1);
}

#[test]
fn only_the_player_whose_turn_is_next_sends_ahead() {
    let mut t = Table::new(false);
    let late = Some(ErrorCode::RateLimited);
    // Before its own hash a page has not finished the turn.
    assert_eq!(t.input(2, 1, 1, Table::batch(0)), late);
    t.hash(2, 1);
    assert_eq!(t.input(2, 1, 1, Table::batch(0)), None);
    // The others can't take its place.
    let mut t = Table::new(false);
    t.hash(2, 1);
    for n in 0..BATCHES {
        assert_eq!(t.input(3, 2, 1, Table::batch(n)), late);
    }
    t.ahead(2, 1);
    t.hash(1, 1);
    t.all_once(1);
}

#[test]
fn two_players_who_disagree_about_the_next_turn_have_space_of_their_own() {
    let mut t = Table::new(false);
    t.hash(3, 2);
    t.ahead(3, 2);
    t.hash(2, 1);
    t.ahead(2, 1);
    t.hash(1, 1);
    t.all_once(1);
}

#[test]
fn what_does_not_fit_is_refused_aloud_and_comes_again() {
    for small in [false, true] {
        let mut t = Table::new(false);
        t.hash(2, 1);
        let one = Frames::encode(&[TickInput::default()]);
        let (frames, room) = if small {
            (one.clone(), BATCHES + 20)
        } else {
            (Table::batch(0), BATCHES)
        };
        for n in 0..room {
            assert_eq!(t.input(2, 1, 1, frames.clone()), None, "message {n}");
        }
        assert_eq!(t.input(2, 1, 1, one), Some(ErrorCode::RateLimited));
        // The page goes back to what the room has confirmed: its last hash, then everything again.
        t.hash(2, 1);
        t.ahead(2, 1);
        t.hash(1, 1);
        t.all_once(1);
    }
}

#[test]
fn a_new_page_sends_its_turn_from_the_start() {
    // The connection closes first, or the new one replaces it.
    for closes in [true, false] {
        let mut t = Table::new(false);
        t.hash(2, 1);
        t.ahead(2, 1);
        if closes {
            t.room.closed(t.now, ConnId(2));
            assert!(!t.room.references_connection(ConnId(2)));
        }
        t.hello(9, Some(2));
        assert!(!t.room.references_connection(ConnId(2)));
        t.hash(9, 1);
        t.ahead(9, 1);
        t.hash(1, 1);
        t.all_once(1);
    }
}

#[test]
fn whoever_takes_over_a_bot_plays_its_turn_from_the_start() {
    for gives_up in [true, false] {
        let mut t = Table::new(true);
        t.hash(1, 3);
        t.ahead(1, 3);
        if gives_up {
            t.say(1, ClientMsg::Concede(SeatId(0)));
        } else {
            t.room.closed(t.now, ConnId(1));
        }
        assert_eq!(t.room.lobby().seats[3].owner, Some(ConnId(2)));
        // The old driver's page doesn't know yet.
        if gives_up {
            assert_eq!(t.input(1, 3, 1, Table::batch(0)), None);
        }
        t.hash(2, 3);
        t.ahead(2, 3);
        t.hash(3, 3);
        t.all_once(3);
    }
}
