use proto::*;

fn hello(name: &str) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: RoomCode("ABC123".into()),
        role: Role::Player,
        name: name.into(),
        token: None,
        resume_seq: None,
    }
}
fn room() -> RoomCore {
    let mut r = RoomCore::new(RoomConfig::new(RoomCode("ABC123".into()), RoomKind::Relay));
    for i in 1..=3 {
        r.handle(0, ConnId(i), hello("Ada"), [i as u8; 16]);
    }
    r
}

#[test]
fn room_capacity_departing_humans_pass_bots_to_the_admin() {
    for bots in 0..=2 {
        for (sender, seat) in [(1, 0), (2, 1), (1, 1)] {
            let mut r = room();
            for _ in 0..bots {
                r.handle(
                    1,
                    ConnId(1),
                    ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy)),
                    [0; 16],
                );
            }
            let owner = ConnId(u16::from(seat) + 1);
            let out = r.handle(
                2,
                ConnId(sender),
                ClientMsg::Lobby(LobbyOp::Kick(SeatId(seat))),
                [0; 16],
            );
            assert!(out.contains(&Out::Close(owner)));
            let lobby = r.lobby();
            let admin = lobby.seats[usize::from(lobby.admin.0)].owner.unwrap();
            assert_ne!(admin, owner);
            assert!(
                lobby.seats.iter().all(|s| s.owner != Some(owner)
                    && (s.kind == SeatKind::Human || s.owner == Some(admin)))
            );
            let level = BlobHash(2);
            r.handle(
                3,
                admin,
                ClientMsg::Lobby(LobbyOp::SetLevel(level)),
                [0; 16],
            );
            for id in [ConnId(1), ConnId(2), ConnId(3)] {
                if id == owner {
                    continue;
                }
                for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
                    r.handle(4, id, ClientMsg::Lobby(op), [0; 16]);
                }
            }
            r.handle(5, admin, ClientMsg::Lobby(LobbyOp::Start), [0; 16]);
            assert!(r.lobby().started);
        }
    }
}

#[test]
fn room_capacity_counts_partial_and_complete_files() {
    let mut r = room();
    let upload = |i: u8| ClientMsg::Blob {
        hash: BlobHash::of(&[i]),
        offset: 0,
        bytes: vec![i],
    };
    let refused = Out::Send(
        ConnId(1),
        ServerMsg::Error {
            code: ErrorCode::TooLarge,
        },
    );
    for i in 0..63 {
        assert!(
            !r.handle(0, ConnId(1), upload(i), [0; 16])
                .contains(&refused)
        );
    }
    let piece = ClientMsg::Blob {
        hash: BlobHash::of(&[1, 2]),
        offset: 0,
        bytes: vec![1],
    };
    r.handle(1, ConnId(2), piece, [0; 16]);
    assert_eq!(
        r.handle(1, ConnId(1), upload(63), [0; 16]),
        std::slice::from_ref(&refused)
    );
    r.closed(2, ConnId(2));
    assert!(
        !r.handle(3, ConnId(1), upload(63), [0; 16])
            .contains(&refused)
    );
    assert_eq!(r.handle(4, ConnId(1), upload(64), [0; 16]), [refused]);
    assert!(
        r.handle(5, ConnId(4), hello("Bo"), [4; 16])
            .iter()
            .any(|o| matches!(o, Out::Send(_, ServerMsg::Welcome { .. })))
    );
}

#[test]
fn room_share_only_human_seats_reconnect_after_leaving() {
    for op in [LobbyOp::Kick(SeatId(0)), LobbyOp::Kick(SeatId(0))]
        .into_iter()
        .enumerate()
    {
        let mut r = room();
        r.handle(
            1,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy)),
            [4; 16],
        );
        r.closed(2, ConnId(2));
        r.closed(2, ConnId(3));
        let msg = if op.0 == 0 {
            ClientMsg::Lobby(op.1)
        } else {
            ClientMsg::LeaveSeat(SeatId(0))
        };
        r.handle(3, ConnId(1), msg, [0; 16]);
        let mut back = hello("Ada");
        if let ClientMsg::Hello { token, .. } = &mut back {
            *token = Some(SeatToken([1; 16]));
        }
        let reply = r.handle(4, ConnId(4), back, [5; 16]);
        assert!(reply.contains(&Out::Send(
            ConnId(4),
            ServerMsg::Error {
                code: ErrorCode::BadToken
            }
        )));
        // The bot waits for whoever is host now, and they are away.
        let l = r.lobby();
        assert_eq!(l.seats[usize::from(l.admin.0)].kind, SeatKind::Human);
        assert!(l.seats.iter().all(|s| s.owner.is_none()));
    }
}
