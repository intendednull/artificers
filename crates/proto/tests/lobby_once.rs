//! Nobody is sent a lobby state they already have.

use proto::{
    BlobHash, BotKind, ClientMsg, ConnId, LobbyOp, LobbyState, Out, PROTO_VERSION, Role, RoomCode,
    RoomConfig, RoomCore, RoomKind, SeatId, SeatToken, ServerMsg, TeamId,
};

const LEVEL: BlobHash = BlobHash(0xBEEF);

fn hello(conn: ConnId, token: Option<SeatToken>, room: &mut RoomCore, now: u64) -> Vec<Out> {
    let msg = ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 42,
        room: RoomCode("L0BBY1".into()),
        token,
        name: format!("P{}", conn.0),
        role: Role::Player,
        resume_seq: None,
    };
    room.handle(now, conn, msg, [conn.0 as u8; 16])
}

fn lobby_of(players: u16) -> RoomCore {
    let mut room = RoomCore::new(RoomConfig::new(RoomCode("L0BBY1".into()), RoomKind::Relay));
    for n in 1..=players {
        hello(ConnId(n), None, &mut room, 0);
    }
    room
}

fn press(room: &mut RoomCore, now: u64, conn: u16, op: LobbyOp) -> Vec<Out> {
    room.handle(now, ConnId(conn), ClientMsg::Lobby(op), [9; 16])
}

/// Who is sent a lobby state, and that it is the room's.
fn told(room: &RoomCore, out: &[Out]) -> Vec<u16> {
    let state = |o: &Out| match o {
        Out::Send(c, ServerMsg::LobbyState(l)) => Some((c.0, l.clone())),
        _ => None,
    };
    let now: LobbyState = room.lobby();
    let sent = out.iter().filter_map(state);
    sent.map(|(c, l)| {
        assert_eq!(l, now);
        c
    })
    .collect()
}

#[test]
fn only_a_change_is_sent_and_every_change_is() {
    let mut room = lobby_of(3);
    for (ready, wanted) in [
        (true, vec![1, 2, 3]),
        (true, vec![]),
        (false, vec![1, 2, 3]),
        // Back to a state everybody had before, but not last.
        (true, vec![1, 2, 3]),
        (true, vec![]),
    ] {
        let out = press(&mut room, 10, 2, LobbyOp::SetReady(ready));
        assert_eq!(told(&room, &out), wanted, "ready: {ready}");
    }
    let same = room.lobby().config;
    let out = press(&mut room, 11, 1, LobbyOp::SetConfig(same));
    assert_eq!(told(&room, &out), []);
}

#[test]
fn whoever_joins_or_returns_has_it_from_the_welcome() {
    let mut room = lobby_of(2);
    let out = hello(ConnId(3), None, &mut room, 10);
    let welcome = out.iter().find_map(|o| match o {
        Out::Send(ConnId(3), ServerMsg::Welcome { lobby, .. }) => Some(lobby.clone()),
        _ => None,
    });
    assert_eq!(welcome, Some(room.lobby()));
    assert_eq!(told(&room, &out), [1, 2]);
    // The newcomer hears of the next change like everybody else.
    let out = press(&mut room, 11, 1, LobbyOp::AddBot(BotKind::Easy));
    assert_eq!(told(&room, &out), [1, 2, 3]);
    let out = room.closed(12, ConnId(2));
    assert_eq!(told(&room, &out), [1, 3]);
    let out = hello(ConnId(4), Some(SeatToken([2; 16])), &mut room, 13);
    assert_eq!(told(&room, &out), [1, 3]);
    let out = press(&mut room, 14, 1, LobbyOp::SetLevel(LEVEL));
    assert_eq!(told(&room, &out), [1, 3, 4]);
}

#[test]
fn a_press_on_a_row_that_just_moved_is_answered_every_time() {
    let mut room = lobby_of(4);
    let out = room.handle(10, ConnId(2), ClientMsg::LeaveSeat(SeatId(1)), [9; 16]);
    assert_eq!(told(&room, &out).last(), Some(&4));
    let ops = [
        LobbyOp::Kick(SeatId(2)),
        LobbyOp::SetTeam {
            seat: SeatId(2),
            team: TeamId(0),
        },
    ];
    for op in ops.iter().chain(&ops) {
        let out = press(&mut room, 20, 1, op.clone());
        assert_eq!(told(&room, &out), [1], "{op:?}");
    }
}
