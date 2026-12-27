use proto::*;

const A: ConnId = ConnId(1);
const B: ConnId = ConnId(2);
const W: ConnId = ConnId(3);
const TICKET: WatchTicket = WatchTicket([36; 16]);
const KEY: WatchKey = WatchKey([73; 16]);
fn code() -> RoomCode {
    RoomCode("ABC123".into())
}
fn hello(token: Option<SeatToken>, role: Role) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: code(),
        token,
        name: "Ada".into(),
        role,
        resume_seq: None,
    }
}
fn watch() -> ClientMsg {
    ClientMsg::Watch {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: code(),
        resume_seq: None,
    }
}
fn proof(n: u8, m: u16) -> ClientMsg {
    let member = MemberId(m);
    ClientMsg::WatchProof {
        member,
        name: "Mara".into(),
        mac: KEY.sign(&code(), [n; 16], member, "Mara").unwrap(),
    }
}
fn ask(r: &mut RoomCore, id: ConnId, n: u8) {
    assert_eq!(
        r.handle(0, id, watch(), [n; 16]),
        [Out::Send(id, ServerMsg::WatchChallenge { nonce: [n; 16] })]
    );
}
fn join(r: &mut RoomCore, id: ConnId, m: u16) -> Vec<Out> {
    ask(r, id, id.0 as u8);
    r.handle(0, id, proof(id.0 as u8, m), [0; 16])
}
fn lobby() -> RoomCore {
    let mut r = RoomCore::new(RoomConfig::new(code(), RoomKind::Relay));
    for c in [A, B] {
        r.handle(0, c, hello(None, Role::Player), [c.0 as u8; 16]);
    }
    assert_eq!(
        r.handle(0, A, ClientMsg::WantWatchTicket, TICKET.0),
        [Out::Send(A, ServerMsg::WatchTicket(TICKET))]
    );
    assert_eq!(r.set_watch_key(&TICKET, KEY), 200);
    r
}
fn playing() -> RoomCore {
    let mut r = lobby();
    let level = BlobHash(17);
    r.handle(0, A, ClientMsg::Lobby(LobbyOp::SetLevel(level)), [0; 16]);
    for c in [A, B] {
        for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
            r.handle(0, c, ClientMsg::Lobby(op), [0; 16]);
        }
    }
    r.handle(0, A, ClientMsg::Lobby(LobbyOp::Start), [0; 16]);
    assert!(matches!(r.phase(), RoomPhase::Playing { .. }));
    r
}
fn denied(id: ConnId, code: ErrorCode) -> [Out; 2] {
    [Out::Send(id, ServerMsg::Error { code }), Out::Close(id)]
}
#[test]
fn a_wrong_proof_is_refused_with_one_answer() {
    let mut room = playing();
    ask(&mut room, W, 1);
    ask(&mut room, ConnId(4), 2);
    for (key, room_code, n, m, name) in [
        (WatchKey([0; 16]), code(), 1, 1, "Mara"),
        (KEY, RoomCode("XYZ123".into()), 1, 1, "Mara"),
        (KEY, code(), 2, 1, "Mara"),
        (KEY, code(), 1, 2, "Mara"),
        (KEY, code(), 1, 1, "Marz"),
    ] {
        let mac = key.sign(&room_code, [n; 16], MemberId(m), name).unwrap();
        let msg = ClientMsg::WatchProof {
            member: MemberId(1),
            name: "Mara".into(),
            mac,
        };
        assert!(refused(&room.clone().handle(0, W, msg, [0; 16])));
    }
    room.handle(0, W, proof(1, 1), [0; 16]);
    assert!(
        room.handle(0, W, proof(1, 1), [0; 16])
            .contains(&Out::Close(W))
    );
    assert_eq!(
        room.handle(0, ConnId(4), proof(1, 1), [0; 16]),
        denied(ConnId(4), ErrorCode::CannotWatch)
    );
    assert_eq!(join(&mut lobby(), W, 1), denied(W, ErrorCode::InProgress));
}
#[test]
fn a_spectator_hello_is_refused_outside_local_rooms() {
    for kind in [RoomKind::Relay, RoomKind::P2pHost, RoomKind::Local] {
        let mut r = RoomCore::new(RoomConfig::new(code(), kind));
        assert_eq!(
            closed(&r.handle(0, W, hello(None, Role::Spectator), [0; 16]), W),
            kind != RoomKind::Local
        );
    }
}
fn vote() -> ClientMsg {
    ClientMsg::TurnHash(TurnHash {
        turn: 0,
        tick: 1,
        hash: 1,
        next_seat: None,
    })
}
#[test]
fn every_message_of_a_watcher_leaves_the_match_untouched() {
    let twin = playing();
    let LogEntry::Start(start) = &twin.log()[0] else {
        panic!()
    };
    let seat = SeatId(0);
    let hash = BlobHash(0);
    let frames = Frames(vec![(TickInput::default(), 1)]);
    use ClientMsg::*;
    // The same list supplies an exhaustive match and one frame per tag.
    macro_rules! cases {
        ($($pattern:pat => $example:expr),+ $(,)?) => {{
            let samples = vec![$($example),+];
            for msg in &samples {
                match msg { $($pattern => ()),+ }
            }
            samples
        }};
    }
    for msg in cases!(
        Hello { .. } => hello(None, Role::Player),
        Lobby(_) => Lobby(LobbyOp::Start),
        Blob { .. } => Blob { hash, offset: 0, bytes: vec![1] },
        Input { .. } => Input { seat, turn: 0, frames: frames.clone() },
        TurnHash(_) => vote(),
        Concede(_) => Concede(seat),
        Ephemeral(_) => Ephemeral(vec![1]),
        Ping => Ping,
        LiveInput { .. } => LiveInput { seat, frames },
        LiveHash(_) => LiveHash(proto::LiveHash { tick: 0, hash: 1, ended: true }),
        EnterSeat { .. } => EnterSeat { start: Box::new(start.seats[0].clone()), at: None },
        LeaveSeat(_) => LeaveSeat(seat),
        SnapshotBegin { .. } => SnapshotBegin { transfer_id: 1, tick: 1, total_len: 1, hash },
        SnapshotChunk { .. } => SnapshotChunk { transfer_id: 1, offset: 0, bytes: vec![1] },
        SnapshotReject { .. } => SnapshotReject { transfer_id: 1 },
        ResetEpoch => ResetEpoch,
        TabHidden(_) => TabHidden(true),
        WantWatchTicket => WantWatchTicket,
        Watch { .. } => watch(),
        WatchProof { .. } => proof(0, 1),
    ) {
        for admitted in [false, true] {
            let mut r = twin.clone();
            if admitted {
                join(&mut r, W, 1);
            } else {
                ask(&mut r, W, 3);
            }
            let out = r.handle_bytes(0, W, &encode(&msg), [0; 16]);
            assert_eq!(out.contains(&Out::Close(W)), msg != Ping, "{msg:?}");
            assert!(control_only(&out));
            assert_eq!(r.export(0), twin.export(0));
            assert_eq!(r.lobby(), twin.lobby());
            assert_eq!(r.deadline(), twin.deadline());
        }
    }
}
#[test]
fn a_watcher_is_welcomed_without_seat_or_token() {
    let mut r = playing();
    for id in [W, ConnId(4)] {
        let out = join(&mut r, id, 1);
        assert!(unseated(&out));
        assert!(
            !r.handle(0, A, ClientMsg::Ephemeral(vec![1]), [0; 16])
                .iter()
                .any(|o| matches!(o,Out::Send(to,_) if *to==id))
        );
        let bytes = r.export(0);
        r = RoomCore::import(RoomConfig::new(code(), RoomKind::Relay), &bytes, 0).unwrap();
        assert!(r.is_empty());
    }
}
#[test]
fn the_last_player_leaving_makes_no_watcher_admin() {
    let mut r = playing();
    join(&mut r, W, 1);
    r.closed(0, A);
    r.closed(0, B);
    assert_eq!(r.player_connections(), 0);
    assert!(no_owners(&r.lobby()));
}
#[test]
fn watchers_never_complete_a_quorum() {
    let mut r = playing();
    join(&mut r, W, 1);
    r.handle(0, A, vote(), [0; 16]);
    assert!(r.handle(0, W, vote(), [0; 16]).contains(&Out::Close(W)));
    assert!(still_playing(r.phase()));
    r.handle(0, B, vote(), [0; 16]);
    assert_eq!(r.phase(), RoomPhase::Over);
}
#[test]
fn players_hear_of_every_watcher_that_comes_and_goes() {
    let mut r = playing();
    let added = join(&mut r, W, 1);
    let removed = r.closed(0, W);
    for id in [A, B] {
        assert!(listed(&added, id));
        assert!(removed.contains(&Out::Send(id, ServerMsg::Watchers(vec![]))));
    }
}
#[test]
fn a_player_who_gives_up_the_seat_does_not_stay() {
    let mut r = lobby();
    assert!(closed(
        &r.handle(0, B, ClientMsg::Lobby(LobbyOp::Kick(SeatId(1))), [0; 16]),
        B
    ));
    assert_eq!(r.player_connections(), 1);
}
#[test]
fn a_player_returns_with_eight_watchers_and_sixteen_asked() {
    let mut r = playing();
    r.closed(0, B);
    for i in 3..11 {
        assert!(!join(&mut r, ConnId(i), i).contains(&Out::Close(ConnId(i))));
    }
    assert_eq!(
        join(&mut r, ConnId(11), 11),
        denied(ConnId(11), ErrorCode::RoomFull)
    );
    for i in 12..28 {
        ask(&mut r, ConnId(i), i as u8);
    }
    assert_eq!(
        r.handle(0, ConnId(28), watch(), [0; 16]),
        denied(ConnId(28), ErrorCode::RateLimited)
    );
    let out = r.handle(
        0,
        ConnId(29),
        hello(Some(SeatToken([2; 16])), Role::Player),
        [0; 16],
    );
    assert!(seat_returned(&out));
    assert!(out.contains(&Out::Send(
        ConnId(29),
        ServerMsg::Watchers(vec!["Mara".into(); 8])
    )));
}
#[test]
fn a_second_connection_of_a_member_replaces_the_first() {
    let mut r = playing();
    join(&mut r, W, 1);
    let out = join(&mut r, ConnId(4), 1);
    assert!(closed(&out, W));
    assert!(!out.contains(&Out::Close(ConnId(4))));
}
#[test]
fn no_page_ever_receives_the_key() {
    let mut r = playing();
    let out = r.handle(0, A, ClientMsg::WantWatchTicket, [0; 16]);
    assert_eq!(out, [Out::Send(A, ServerMsg::WatchTicket(TICKET))]);
    assert!(!format!("{out:?} {r:?}").contains("73, 73, 73"));
    assert!(no_key(&encode(&r.lobby())));
    assert_eq!(
        r.handle(0, B, ClientMsg::WantWatchTicket, [0; 16]),
        [Out::Send(
            B,
            ServerMsg::Error {
                code: ErrorCode::CannotWatch
            }
        )]
    );
}
#[test]
fn watch_expiry_boundaries() {
    let mut r = playing();
    ask(&mut r, W, 1);
    assert!(!r.tick(9999).contains(&Out::Close(W)));
    assert!(r.tick(10000).contains(&Out::Close(W)));
    let mut r = playing();
    join(&mut r, W, 1);
    assert!(!r.clone().tick(9999).contains(&Out::Close(W)));
    assert!(r.clone().tick(10000).contains(&Out::Close(W)));
    let mut over = r.clone();
    for c in [A, B] {
        over.handle(0, c, vote(), [0; 16]);
    }
    over.handle(9000, W, ClientMsg::Ping, [0; 16]);
    assert!(!over.tick(9999).contains(&Out::Close(W)));
    assert!(over.tick(10000).contains(&Out::Close(W)));
    for t in (5000..120000).step_by(5000) {
        let out = r.handle(t, W, ClientMsg::Ping, [7; 16]);
        assert_eq!(
            out.contains(&Out::Send(W, ServerMsg::WatchChallenge { nonce: [7; 16] })),
            t == 60000
        );
    }
    assert!(!r.tick(119999).contains(&Out::Close(W)));
    assert!(closed(&r.tick(120000), W));
}

// Observation checks shared by the real room tests and their negative controls.
fn closed(out: &[Out], id: ConnId) -> bool {
    out.contains(&Out::Close(id))
}
fn refused(out: &[Out]) -> bool {
    out == denied(W, ErrorCode::CannotWatch)
}
fn unseated(out: &[Out]) -> bool {
    matches!(
        out.first(),
        Some(Out::Send(
            _,
            ServerMsg::Welcome {
                seat: None,
                token: None,
                ..
            }
        ))
    ) && !out
        .iter()
        .any(|o| matches!(o, Out::Send(_, ServerMsg::ClaimToken { .. })))
}
fn seat_returned(out: &[Out]) -> bool {
    matches!(
        out.first(),
        Some(Out::Send(
            _,
            ServerMsg::Welcome {
                seat: Some(SeatId(1)),
                ..
            }
        ))
    )
}
fn control_only(out: &[Out]) -> bool {
    out.iter().all(|o| {
        matches!(
            o,
            Out::Close(_)
                | Out::Send(
                    _,
                    ServerMsg::Error { .. } | ServerMsg::Pong | ServerMsg::Watchers(_)
                )
        )
    })
}
fn no_owners(lobby: &LobbyState) -> bool {
    lobby.seats.iter().all(|s| s.owner.is_none())
}
fn still_playing(phase: RoomPhase) -> bool {
    matches!(phase, RoomPhase::Playing { .. })
}
fn listed(out: &[Out], id: ConnId) -> bool {
    out.contains(&Out::Send(id, ServerMsg::Watchers(vec!["Mara".into()])))
}
fn no_key(bytes: &[u8]) -> bool {
    !bytes.windows(16).any(|w| w == KEY.0)
}

#[test]
fn negative_controls_detect_bad_room_observations() {
    let mut r = playing();
    let mut admitted = join(&mut r, W, 1);
    assert!(!refused(&admitted));
    assert!(!refused(&denied(W, ErrorCode::RoomFull)));
    assert!(!closed(&admitted, W));
    let mut hidden = admitted.clone();
    hidden.retain(|o| !matches!(o, Out::Send(A, ServerMsg::Watchers(_))));
    assert!(!listed(&hidden, A));
    assert!(!closed(&hidden, B));
    let mut leaked = admitted.clone();
    if let Out::Send(_, ServerMsg::Welcome { token, .. }) = &mut leaked[0] {
        *token = Some(SeatToken([1; 16]));
    }
    assert!(!unseated(&leaked));
    if let Out::Send(_, ServerMsg::Welcome { seat, .. }) = &mut admitted[0] {
        *seat = Some(SeatId(0));
    }
    assert!(!unseated(&admitted));
    assert!(!control_only(&[Out::Send(
        A,
        ServerMsg::Ephemeral {
            from: W,
            bytes: vec![1]
        }
    )]));
    let mut changed = r.lobby();
    changed.seats[0].owner = Some(W);
    changed.seats[1].owner = None;
    assert!(!no_owners(&changed));
    assert!(!still_playing(RoomPhase::Over));
    assert!(!seat_returned(&denied(B, ErrorCode::RoomFull)));
    assert!(!no_key(&encode(&KEY)));
}

#[test]
fn held_proofs_cannot_extend_access_and_renewals_update_names() {
    let mut r = playing();
    ask(&mut r, W, 1);
    let first = r.handle(9_999, W, proof(1, 1), [0; 16]);
    assert!(unseated(&first));
    for t in (10_000..60_000).step_by(5_000) {
        assert_eq!(
            r.handle(t, W, ClientMsg::Ping, [6; 16]),
            [Out::Send(W, ServerMsg::Pong)]
        );
    }
    let challenge = r.handle(60_000, W, ClientMsg::Ping, [7; 16]);
    assert!(challenge.contains(&Out::Send(W, ServerMsg::WatchChallenge { nonce: [7; 16] })));
    for t in (65_000..120_000).step_by(5_000) {
        r.handle(t, W, ClientMsg::Ping, [8; 16]);
    }
    assert!(closed(
        &r.clone().handle(119_999, W, proof(7, 2), [0; 16]),
        W
    ));
    assert!(closed(
        &r.clone().handle(120_000, W, proof(7, 1), [0; 16]),
        W
    ));
    let name = "🔥".repeat(16);
    let member = MemberId(1);
    let mac = KEY.sign(&code(), [7; 16], member, &name).unwrap();
    assert!(
        KEY.sign(&code(), [7; 16], member, &format!("{name}a"))
            .is_none()
    );
    assert!(
        KEY.sign(&code(), [7; 16], member, "12345678901234567")
            .is_none()
    );
    let proof = ClientMsg::WatchProof {
        member,
        name: name.clone(),
        mac,
    };
    let update = r.handle(119_999, W, proof.clone(), [0; 16]);
    for id in [A, B, W] {
        assert!(update.contains(&Out::Send(id, ServerMsg::Watchers(vec![name.clone()]))));
    }
    assert!(closed(&r.clone().handle(119_999, W, proof, [0; 16]), W));
    for t in (120_000..180_000).step_by(5_000) {
        r.handle(t, W, ClientMsg::Ping, [9; 16]);
    }
    assert!(!closed(&r.tick(179_999), W));
    assert!(closed(&r.tick(180_000), W));
}

#[test]
fn old_handoffs_and_clients_are_refused_before_any_roster() {
    let mut r = playing();
    let mut bytes = r.export(0);
    bytes[4..6].copy_from_slice(&1_u16.to_le_bytes());
    assert!(matches!(
        RoomCore::import(RoomConfig::new(code(), RoomKind::Relay), &bytes, 0),
        Err(ImportError::VersionMismatch)
    ));
    for (proto, sim_id) in [(8, 1), (PROTO_VERSION, 2)] {
        let msg = ClientMsg::Watch {
            proto,
            sim_id,
            room: code(),
            resume_seq: None,
        };
        assert_eq!(
            r.handle(0, W, msg, [1; 16]),
            denied(W, ErrorCode::VersionMismatch)
        );
    }
}

#[test]
fn a_ticket_sets_one_key() {
    let mut r = RoomCore::new(RoomConfig::new(code(), RoomKind::Relay));
    r.handle(0, A, hello(None, Role::Player), [1; 16]);
    assert_eq!(r.set_watch_key(&TICKET, KEY), 403);
    r.handle(0, A, ClientMsg::WantWatchTicket, TICKET.0);
    assert_eq!(r.set_watch_key(&WatchTicket([37; 16]), KEY), 403);
    assert_eq!(r.set_watch_key(&TICKET, KEY), 200);
    assert_eq!(r.set_watch_key(&TICKET, KEY), 200);
    assert_eq!(r.set_watch_key(&TICKET, WatchKey([53; 16])), 409);
    let mut adopted =
        RoomCore::import(RoomConfig::new(code(), RoomKind::Relay), &r.export(0), 100).unwrap();
    assert_eq!(adopted.set_watch_key(&TICKET, KEY), 200);
    adopted.handle(
        101,
        W,
        hello(Some(SeatToken([1; 16])), Role::Player),
        [3; 16],
    );
    assert_eq!(
        adopted.handle(102, W, ClientMsg::WantWatchTicket, [9; 16]),
        [Out::Send(W, ServerMsg::WatchTicket(TICKET))]
    );
}
#[test]
fn a_live_trial_cannot_be_watched_yet() {
    let mut r = lobby();
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::Live;
    let level = BlobHash(17);
    for op in [LobbyOp::SetConfig(config), LobbyOp::SetLevel(level)] {
        r.handle(0, A, ClientMsg::Lobby(op), [0; 16]);
    }
    for c in [A, B] {
        for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
            r.handle(0, c, ClientMsg::Lobby(op), [0; 16]);
        }
    }
    r.handle(0, A, ClientMsg::Lobby(LobbyOp::Start), [0; 16]);
    assert!(r.is_live());
    assert_eq!(join(&mut r, W, 1), denied(W, ErrorCode::CannotWatch));
}
