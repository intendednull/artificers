//! Who holds the host role, and drives the built-in bots, once players have given up.

use proto::{
    BlobHash, BotKind, ClientMsg, ConnId, Ctl, Frames, LobbyOp, LogEntry, MatchConfig, MatchMode,
    Out, PROTO_VERSION, Role, RoomCode, RoomConfig, RoomCore, RoomKind, RoomPhase, SeatId,
    SeatToken, ServerMsg, TickInput, TurnHash,
};

const LEVEL: BlobHash = BlobHash(0xBEEF);

fn config() -> RoomConfig {
    RoomConfig::new(RoomCode("H0STRL".into()), RoomKind::Relay)
}

/// The token of the `n`th player is made of the bytes that came with their `Hello`.
fn token(n: u8) -> SeatToken {
    SeatToken([n; 16])
}

fn hello(room: &mut RoomCore, now: u64, conn: ConnId, name: &str, token: Option<SeatToken>) {
    let fresh = [conn.0 as u8; 16];
    let msg = ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 42,
        room: RoomCode("H0STRL".into()),
        token,
        name: name.into(),
        role: Role::Player,
        resume_seq: None,
    };
    let out = room.handle(now, conn, msg, fresh);
    let welcomed = |o: &Out| matches!(o, Out::Send(c, ServerMsg::Welcome { .. }) if *c == conn);
    assert!(out.iter().any(welcomed), "{name} is let in: {out:?}");
}

/// Players sit in the first seats, on connections 1 and up. Then come the first one's `extra` seats
/// on the same connection, then their bots.
fn started(mode: MatchMode, players: u16, extra: usize, bots: usize) -> RoomCore {
    let mut room = RoomCore::new(config());
    let host = ConnId(1);
    for n in 1..=players {
        hello(&mut room, 0, ConnId(n), &format!("P{n}"), None);
    }
    let lobby = |room: &mut RoomCore, conn, op| {
        room.handle(1, conn, ClientMsg::Lobby(op), [9; 16]);
    };
    let config = MatchConfig {
        mode,
        ..MatchConfig::duel()
    };
    lobby(&mut room, host, LobbyOp::SetConfig(config));
    for _ in 0..extra {
        lobby(&mut room, host, LobbyOp::AddLocalSeat);
    }
    for _ in 0..bots {
        lobby(&mut room, host, LobbyOp::AddBot(BotKind::Easy));
    }
    lobby(&mut room, host, LobbyOp::SetLevel(LEVEL));
    for n in 1..=players {
        lobby(&mut room, ConnId(n), LobbyOp::BlobOk(LEVEL));
        lobby(&mut room, ConnId(n), LobbyOp::SetReady(true));
    }
    lobby(&mut room, host, LobbyOp::Start);
    assert!(room.lobby().started);
    assert_eq!(
        room.lobby().seats.len(),
        usize::from(players) + extra + bots
    );
    room
}

fn give_up(room: &mut RoomCore, now: u64, conn: u16, seat: u8) {
    room.handle(now, ConnId(conn), ClientMsg::Concede(SeatId(seat)), [9; 16]);
}

/// The host's seat, and who drives the bots.
fn role(room: &RoomCore) -> (u8, Vec<Option<u16>>) {
    let l = room.lobby();
    let bots = l
        .seats
        .iter()
        .filter(|s| s.kind == proto::SeatKind::Bot(BotKind::Easy));
    (l.admin.0, bots.map(|s| s.owner.map(|c| c.0)).collect())
}

/// Five seconds in which these connections only say that they are there. Nothing about the lobby
/// changes, so nobody hears of it. Returns the time after it.
fn all_quiet(room: &mut RoomCore, from: u64, conns: &[u16]) -> u64 {
    let before = room.lobby();
    for step in 1..=50 {
        let now = from + step * 100;
        let mut out = room.tick(now);
        for c in conns {
            out.extend(room.handle(now, ConnId(*c), ClientMsg::Ping, [9; 16]));
        }
        let lobby = |o: &Out| matches!(o, Out::Send(_, ServerMsg::LobbyState(_)));
        assert!(!out.iter().any(lobby), "the lobby again after {step} ticks");
        assert_eq!(room.lobby(), before);
    }
    from + 5_000
}

#[test]
fn the_host_role_stays_with_whoever_gave_up_last_until_they_leave() {
    for mode in [MatchMode::FreeForAll, MatchMode::Live] {
        for (first, last) in [(1, 2), (2, 1)] {
            let mut room = started(mode, 2, 0, 1);
            give_up(&mut room, 100, first, first as u8 - 1);
            assert_eq!(role(&room), (last as u8 - 1, vec![Some(last)]));
            give_up(&mut room, 200, last, last as u8 - 1);
            assert_eq!(role(&room), (last as u8 - 1, vec![Some(last)]));
            let now = all_quiet(&mut room, 200, &[1, 2]);
            // The other one is still there to take over.
            room.closed(now, ConnId(last));
            assert_eq!(role(&room), (first as u8 - 1, vec![Some(first)]));
            all_quiet(&mut room, now, &[first]);
        }
    }
}

#[test]
fn a_player_whose_connection_is_back_takes_over_from_a_host_who_gave_up() {
    let mut room = started(MatchMode::FreeForAll, 3, 0, 1);
    room.closed(50, ConnId(3));
    give_up(&mut room, 100, 1, 0);
    give_up(&mut room, 200, 2, 1);
    assert_eq!(role(&room), (1, vec![Some(2)]));
    let now = all_quiet(&mut room, 200, &[1, 2]);
    hello(&mut room, now, ConnId(4), "P3", Some(token(3)));
    room.tick(now + 1);
    assert_eq!(role(&room), (2, vec![Some(4)]));
    let now = all_quiet(&mut room, now, &[1, 2, 4]);
    // Lost again: one of the two who watch steps in, once.
    room.closed(now, ConnId(4));
    assert_eq!(role(&room), (0, vec![Some(1)]));
    all_quiet(&mut room, now, &[1, 2]);
}

#[test]
fn a_host_who_gave_up_and_comes_back_is_no_longer_the_host() {
    let mut room = started(MatchMode::FreeForAll, 2, 0, 2);
    give_up(&mut room, 100, 2, 1);
    give_up(&mut room, 200, 1, 0);
    room.closed(300, ConnId(1));
    assert_eq!(role(&room), (1, vec![Some(2), Some(2)]));
    hello(&mut room, 400, ConnId(3), "P1", Some(token(1)));
    assert_eq!(room.lobby().seats[0].owner, Some(ConnId(3)));
    all_quiet(&mut room, 400, &[2, 3]);
    assert_eq!(role(&room), (1, vec![Some(2), Some(2)]));
}

#[test]
fn one_connection_with_two_seats_is_in_play_until_both_gave_up() {
    // Seats: the host, the guest, the host's second one, a bot.
    let mut room = started(MatchMode::FreeForAll, 2, 1, 1);
    give_up(&mut room, 100, 2, 1);
    give_up(&mut room, 200, 1, 0);
    assert_eq!(role(&room), (2, vec![Some(1)]));
    let now = all_quiet(&mut room, 200, &[1, 2]);
    give_up(&mut room, now, 1, 2);
    assert_eq!(role(&room), (2, vec![Some(1)]));
    let now = all_quiet(&mut room, now, &[1, 2]);
    room.closed(now, ConnId(1));
    assert_eq!(role(&room), (1, vec![Some(2)]));
    all_quiet(&mut room, now, &[2]);
}

#[test]
fn bots_play_on_to_the_end_after_everybody_gave_up() {
    let mut room = started(MatchMode::FreeForAll, 2, 0, 2);
    give_up(&mut room, 100, 1, 0);
    give_up(&mut room, 200, 2, 1);
    let mut now = 200;
    let hash = |turn, next: Option<u8>| {
        ClientMsg::TurnHash(TurnHash {
            turn,
            tick: 100 * (turn + 1),
            hash: 7,
            next_seat: next.map(SeatId),
        })
    };
    // The guest drives both bots and is the only one with a say.
    for (turn, next) in [(0, Some(2)), (1, Some(3))] {
        room.handle(now, ConnId(2), hash(turn, next), [9; 16]);
        let active = SeatId(next.unwrap());
        let turn = turn + 1;
        assert_eq!(room.phase(), RoomPhase::Playing { turn, active });
        let limit = room.deadline().expect("a bot's turn has a limit");
        now = all_quiet(&mut room, now, &[1, 2]);
        assert_eq!(room.deadline(), Some(limit), "the limit stays put");
        let input = ClientMsg::Input {
            seat: active,
            turn,
            frames: Frames(vec![(TickInput::default(), 4)]),
        };
        let log = room.log().len();
        room.handle(now, ConnId(2), input, [9; 16]);
        assert_eq!(room.log().len(), log + 1, "the bot plays");
    }
    room.handle(now, ConnId(2), hash(2, None), [9; 16]);
    assert_eq!(room.phase(), RoomPhase::Over);
    all_quiet(&mut room, now, &[1, 2]);
}

#[test]
fn a_bot_nobody_moves_still_runs_out_of_time() {
    let mut room = started(MatchMode::FreeForAll, 2, 0, 1);
    give_up(&mut room, 100, 1, 0);
    give_up(&mut room, 200, 2, 1);
    let bot = SeatId(2);
    let th = TurnHash {
        turn: 0,
        tick: 100,
        hash: 7,
        next_seat: Some(bot),
    };
    room.handle(300, ConnId(2), ClientMsg::TurnHash(th), [9; 16]);
    let limit = room.deadline().expect("a bot's turn has a limit");
    let mut now = 300;
    while now <= limit {
        now = all_quiet(&mut room, now, &[1, 2]);
    }
    let forfeit = LogEntry::Ctl(Ctl::Forfeit(bot));
    assert!(room.log().contains(&forfeit), "{:?}", room.log().last());
}

/// In a Live Trial a second page takes over the bots and the seat of a player who gave up. Nothing names
/// the first page's connection any more.
#[test]
fn a_replaced_connection_does_not_hold_on_to_the_role() {
    let mut room = started(MatchMode::Live, 2, 0, 1);
    give_up(&mut room, 100, 1, 0);
    give_up(&mut room, 200, 2, 1);
    hello(&mut room, 300, ConnId(3), "P2", Some(token(2)));
    assert_eq!(role(&room).1, [Some(3)]);
    let now = all_quiet(&mut room, 300, &[1, 3]);
    room.closed(now, ConnId(3));
    assert_eq!(role(&room), (0, vec![Some(1)]));
    all_quiet(&mut room, now, &[1]);
}

/// The host gave up last and reloads: the role and the bots stay with them. Both go to a player who gave up
/// earlier once that page leaves too.
#[test]
fn a_host_who_gave_up_keeps_the_role_through_a_reload() {
    let mut room = started(MatchMode::Live, 3, 0, 1);
    for (conn, seat) in [(1, 0), (3, 2), (2, 1)] {
        give_up(&mut room, 100, conn, seat);
    }
    assert_eq!(role(&room), (1, vec![Some(2)]));
    hello(&mut room, 200, ConnId(4), "P2", Some(token(2)));
    room.closed(300, ConnId(3));
    assert_eq!(role(&room), (1, vec![Some(4)]));
    room.closed(400, ConnId(4));
    assert_eq!(role(&room), (0, vec![Some(1)]));
    all_quiet(&mut room, 400, &[1]);
}

/// The host left one of their two seats in the lobby: the role moved on, and the bots stayed with their
/// page.
#[test]
fn a_host_who_gave_up_takes_bots_that_lost_their_driver() {
    for mode in [MatchMode::FreeForAll, MatchMode::Live] {
        let mut room = RoomCore::new(config());
        hello(&mut room, 0, ConnId(1), "P1", None);
        hello(&mut room, 0, ConnId(2), "P2", None);
        let lobby = |room: &mut RoomCore, conn, op| {
            room.handle(1, ConnId(conn), ClientMsg::Lobby(op), [9; 16]);
        };
        let config = MatchConfig {
            mode,
            ..MatchConfig::duel()
        };
        for op in [
            LobbyOp::SetConfig(config),
            LobbyOp::AddLocalSeat,
            LobbyOp::AddBot(BotKind::Easy),
            LobbyOp::SetLevel(LEVEL),
        ] {
            lobby(&mut room, 1, op);
        }
        room.handle(2, ConnId(1), ClientMsg::LeaveSeat(SeatId(0)), [9; 16]);
        assert_eq!(role(&room), (0, vec![Some(1)]));
        for conn in [1, 2] {
            lobby(&mut room, conn, LobbyOp::BlobOk(LEVEL));
            lobby(&mut room, conn, LobbyOp::SetReady(true));
        }
        lobby(&mut room, 2, LobbyOp::Start);
        assert!(room.lobby().started);
        give_up(&mut room, 100, 1, 1);
        give_up(&mut room, 200, 2, 0);
        assert_eq!(role(&room), (0, vec![Some(1)]));
        let now = all_quiet(&mut room, 200, &[1, 2]);
        room.closed(now, ConnId(1));
        assert_eq!(role(&room), (0, vec![Some(2)]));
        all_quiet(&mut room, now, &[2]);
    }
}

#[test]
fn the_role_settles_once_after_the_room_moved_to_another_server() {
    for mode in [MatchMode::FreeForAll, MatchMode::Live] {
        for (first, second) in [(1u8, 2u8), (2, 1)] {
            let mut room = started(mode, 2, 0, 1);
            give_up(&mut room, 100, 1, 0);
            give_up(&mut room, 200, 2, 1);
            let bytes = room.export(300);
            let mut room = RoomCore::import(config(), &bytes, 300).expect("moves");
            assert_eq!(role(&room), (1, vec![None]));
            hello(&mut room, 400, ConnId(11), "Back", Some(token(first)));
            room.tick(500);
            if mode == MatchMode::FreeForAll {
                // The first to be back drives the bots, whoever was the host.
                assert_eq!(role(&room), (first - 1, vec![Some(11)]));
            }
            hello(&mut room, 600, ConnId(12), "Too", Some(token(second)));
            room.tick(700);
            all_quiet(&mut room, 700, &[11, 12]);
        }
    }
}

#[test]
fn in_the_lobby_the_role_waits_for_the_host_and_moves_once() {
    let mut room = RoomCore::new(config());
    for n in 1..=3 {
        hello(&mut room, 0, ConnId(n), &format!("P{n}"), None);
    }
    let bot = LobbyOp::AddBot(BotKind::Easy);
    room.handle(1, ConnId(1), ClientMsg::Lobby(bot), [9; 16]);
    assert_eq!(role(&room), (0, vec![Some(1)]));
    let gone = all_quiet(&mut room, 1, &[1, 2, 3]);
    room.closed(gone, ConnId(1));
    assert_eq!(role(&room), (0, vec![None]));
    let mut now = gone;
    while now < gone + 115_000 {
        now = all_quiet(&mut room, now, &[2, 3]);
    }
    room.tick(gone + 120_000);
    assert_eq!(role(&room), (0, vec![Some(2)]));
    let now = all_quiet(&mut room, gone + 120_000, &[2, 3]);
    hello(&mut room, now, ConnId(4), "P1", Some(token(1)));
    assert_eq!(role(&room), (0, vec![Some(4)]));
    all_quiet(&mut room, now, &[2, 3, 4]);
}
