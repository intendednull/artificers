//! A player who comes back too late to replay a Live Trial is refused and their seat retires. That
//! may happen just as the others' last votes come in: everybody must still learn one ending.

use proto::{
    BlobHash, ClientMsg, ConnId, ErrorCode, LIVE_HASH_INTERVAL_TICKS, LiveHash, LobbyOp, Out,
    PROTO_VERSION, Role, RoomCode, RoomConfig, RoomCore, RoomKind, RoomPhase, SeatToken, ServerMsg,
};
use sim::{MatchConfig, MatchMode, Outcome, TeamId};

const TICK: u32 = LIVE_HASH_INTERVAL_TICKS;
const LATE: SeatToken = SeatToken([3; 16]);

fn hello(token: Option<SeatToken>) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 99,
        room: RoomCode("ENDING".into()),
        token,
        name: "Ada".into(),
        role: Role::Player,
        resume_seq: None,
    }
}

/// Three players two seconds into a trial of which the room keeps only the last ticks. The third
/// has just lost the connection.
fn trial() -> RoomCore {
    let mut cfg = RoomConfig::new(RoomCode("ENDING".into()), RoomKind::Relay);
    cfg.live_log_ring_ticks = 2;
    let mut room = RoomCore::new(cfg);
    let level = BlobHash(7);
    let lobby = |room: &mut RoomCore, c, op| {
        room.handle(10, ConnId(c), ClientMsg::Lobby(op), [9; 16]);
    };
    for c in 1..=3 {
        room.handle(0, ConnId(c), hello(None), [c as u8; 16]);
    }
    let mode = MatchMode::Live;
    let config = MatchConfig {
        mode,
        ..MatchConfig::duel()
    };
    lobby(&mut room, 1, LobbyOp::SetConfig(config));
    lobby(&mut room, 1, LobbyOp::SetLevel(level));
    for c in 1..=3 {
        lobby(&mut room, c, LobbyOp::BlobOk(level));
        lobby(&mut room, c, LobbyOp::SetReady(true));
    }
    lobby(&mut room, 1, LobbyOp::Start);
    room.tick(2100);
    assert!(matches!(room.phase(), RoomPhase::Live { tick, .. } if tick >= TICK));
    room.closed(2100, ConnId(3));
    room
}

fn vote(room: &mut RoomCore, c: u16, hash: u64, outcome: Option<Outcome>) -> Vec<Out> {
    let vote = LiveHash {
        tick: TICK,
        hash,
        ended: outcome.is_some(),
        outcome,
        tally: None,
    };
    room.handle(2100, ConnId(c), ClientMsg::LiveHash(vote), [0; 16])
}

fn refused(c: u16) -> Vec<Out> {
    let code = ErrorCode::InProgress;
    vec![
        Out::Send(ConnId(c), ServerMsg::Error { code }),
        Out::Close(ConnId(c)),
    ]
}

/// Endings told to anybody, results and splits alike.
fn endings(out: &[Out]) -> Vec<&Out> {
    out.iter()
        .filter(|o| {
            matches!(
                o,
                Out::Send(_, ServerMsg::MatchEnded { .. } | ServerMsg::Desync { .. })
            )
        })
        .collect()
}

#[test]
fn a_refusal_among_the_last_votes_leaves_one_result_for_all() {
    let win = Outcome::Win(TeamId(0));
    let result = |c| {
        vec![
            Out::Send(ConnId(c), ServerMsg::MatchEnded { outcome: win }),
            Out::Close(ConnId(c)),
        ]
    };
    for refused_after in 0..=2 {
        let mut room = trial();
        let mut told = Vec::new();
        for votes in 0..=2 {
            if votes > 0 {
                told.extend(vote(&mut room, votes, 5, Some(win)));
            }
            if votes == refused_after {
                let answer = room.handle(2100, ConnId(4), hello(Some(LATE)), [0; 16]);
                // Once the last vote is in there is a result to give.
                let expected = if votes < 2 { refused(4) } else { result(4) };
                assert_eq!(answer, expected, "after {refused_after} votes");
            }
        }
        // The two who played on know the result from their own game.
        assert!(endings(&told).is_empty(), "{told:?}");
        assert_eq!(room.phase(), RoomPhase::Over);
        assert!(endings(&room.tick(2200)).is_empty());
        let again = room.handle(2300, ConnId(5), hello(Some(LATE)), [0; 16]);
        assert_eq!(again, result(5));
    }
}

#[test]
fn a_refusal_before_a_split_never_turns_into_a_result() {
    for refused_after in 0..=1 {
        let mut room = trial();
        for votes in 0..=1 {
            if votes > 0 {
                assert!(endings(&vote(&mut room, votes, 1, None)).is_empty());
            }
            if votes == refused_after {
                let answer = room.handle(2100, ConnId(4), hello(Some(LATE)), [0; 16]);
                assert_eq!(answer, refused(4));
            }
        }
        let split = |c| Out::Send(ConnId(c), ServerMsg::Desync { turn: TICK });
        let told = vote(&mut room, 2, 2, None);
        assert_eq!(endings(&told), [&split(1), &split(2)]);
        assert_eq!(room.phase(), RoomPhase::Desynced { turn: TICK });
        let again = room.handle(2300, ConnId(5), hello(Some(LATE)), [0; 16]);
        assert_eq!(endings(&again), [&split(5)]);
    }
}
