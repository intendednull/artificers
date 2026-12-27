use proto::*;

fn hello(token: Option<SeatToken>) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: RoomCode("ABC234".into()),
        role: Role::Player,
        name: "Ada".into(),
        token,
        resume_seq: None,
    }
}

/// The other player is away for a moment while the admin with bots gives up the seat.
#[test]
fn a_given_up_seat_is_gone_with_its_bots() {
    for op in [
        ClientMsg::Lobby(LobbyOp::Kick(SeatId(0))),
        ClientMsg::LeaveSeat(SeatId(0)),
    ] {
        let mut r = RoomCore::new(RoomConfig::new(RoomCode("ABC234".into()), RoomKind::Relay));
        for i in 1..=2 {
            r.handle(0, ConnId(i), hello(None), [i as u8; 16]);
        }
        r.handle(
            1,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy)),
            [9; 16],
        );
        r.closed(2, ConnId(2));
        assert!(
            r.handle(3, ConnId(1), op.clone(), [0; 16])
                .contains(&Out::Close(ConnId(1)))
        );
        r.closed(3, ConnId(1));
        let out = r.handle(4, ConnId(3), hello(Some(SeatToken([1; 16]))), [0; 16]);
        assert!(out.contains(&Out::Close(ConnId(3))), "{op:?}: {out:?}");
        // The one who was away gets everything.
        let out = r.handle(5, ConnId(4), hello(Some(SeatToken([2; 16]))), [0; 16]);
        assert!(!out.contains(&Out::Close(ConnId(4))));
        assert!(r.lobby().seats.iter().all(|s| s.owner == Some(ConnId(4))));
    }
}
