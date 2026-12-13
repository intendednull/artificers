//! `Live-2 + Lab-2` unit & adversarial security tests for `RoomCore` + `Lockstep`:
//! - Live sequencer `BUNDLE_TICKS = 2` cadence, queue overflow (casts preserved), 15-tick hold repeat -> neutral
//! - Bounded 10,800-tick input log ring & reconnect past the ring -> Donor Snapshot Join
//! - Periodic 120-tick `LiveHash` cross-check, dissenter ejection, Live Trial completion & LLM refusal
//! - Open Session dynamic `SeatJoined` / `SeatLeft`, slot reuse, atomic book swap, 30 s hidden-tab leave
//! - Donor Snapshot Join: coalescing (`MAX_CONCURRENT_SNAPSHOTS = 1`), begin/finish timeout failover,
//!   all-donors-failed -> epoch restart, `ResetEpoch` 10 s cooldown, anti-DoS / bounds checks
//! - Live / Open-Session handoff `export` / `import` round-trip

use proto::testkit::{FakeRules, FakeSim};
use proto::{
    BUNDLE_TICKS, BlobHash, BotKind, ClientMsg, ConnId, Ctl, ErrorCode, Frames,
    LIVE_HASH_INTERVAL_TICKS, LIVE_LOG_RING_BUNDLES, LIVE_LOG_RING_TICKS, LiveHash, LobbyOp,
    Lockstep, LockstepSim, LogEntry, MAX_SEAT_QUEUE_TICKS, MAX_SNAPSHOT_COMPRESSED_BYTES,
    MAX_SNAPSHOT_REJECTS_PER_CONN, MatchStart, Out, PROTO_VERSION, REPEAT_HOLD_TICKS, Role,
    RoomCode, RoomConfig, RoomCore, RoomKind, RoomPhase, SNAPSHOT_CHUNK_BYTES, SeatId, SeatStart,
    ServerMsg,
};
use sim::{
    Act, MatchConfig, MatchMode, SandboxOp, Spellbook, TeamId, TickInput, TombstoneMask, buttons,
};

fn sandbox_cfg() -> MatchConfig {
    MatchConfig {
        mode: MatchMode::Sandbox,
        ..MatchConfig::duel()
    }
}

fn code() -> RoomCode {
    RoomCode("L2LAB2".into())
}

fn hello(
    name: &str,
    role: Role,
    token: Option<proto::SeatToken>,
    resume_seq: Option<u32>,
) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 99,
        room: code(),
        token,
        name: name.into(),
        role,
        resume_seq,
    }
}

fn default_book(name: &str) -> Spellbook {
    let mut b = sim::Tables::minimal().default_spellbook.clone();
    b.name = name.into();
    b
}

fn seat_start(team: u8, book_name: &str) -> SeatStart {
    SeatStart {
        team: TeamId(team),
        artificers: 1,
        spellbook: default_book(book_name),
        tombstone: TombstoneMask::SOLID,
        skin: None,
    }
}

fn start_live_trial_room(cfg: RoomConfig) -> (RoomCore, ConnId, ConnId, MatchStart) {
    let mut room = RoomCore::new(cfg);
    let c1 = ConnId(1);
    let c2 = ConnId(2);
    let level = BlobHash(0x1122_3344);
    let mut live_cfg = MatchConfig::duel();
    live_cfg.mode = MatchMode::Live;

    let _ = room.handle(0, c1, hello("Ada", Role::Player, None, None), [1; 16]);
    let _ = room.handle(5, c2, hello("Bo", Role::Player, None, None), [2; 16]);
    let _ = room.handle(
        10,
        c1,
        ClientMsg::Lobby(LobbyOp::SetConfig(live_cfg)),
        [3; 16],
    );
    // LLM seats are refused in Live Trial (`live-and-wego-spec.md` §2.4).
    let llm_out = room.handle(
        12,
        c1,
        ClientMsg::Lobby(LobbyOp::AddBot(BotKind::LlmHarness)),
        [4; 16],
    );
    assert!(llm_out.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Error { code: ErrorCode::CannotStart }) if *c == c1
    )));

    let _ = room.handle(15, c1, ClientMsg::Lobby(LobbyOp::SetLevel(level)), [5; 16]);
    let _ = room.handle(20, c1, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [6; 16]);
    let _ = room.handle(25, c2, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [7; 16]);
    let _ = room.handle(30, c1, ClientMsg::Lobby(LobbyOp::SetReady(true)), [8; 16]);
    let _ = room.handle(35, c2, ClientMsg::Lobby(LobbyOp::SetReady(true)), [9; 16]);
    let outs = room.handle(100, c1, ClientMsg::Lobby(LobbyOp::Start), [10; 16]);

    let start = outs
        .iter()
        .find_map(|o| match o {
            Out::Send(
                _,
                ServerMsg::Log {
                    seq: 0,
                    entry: LogEntry::Start(s),
                },
            ) => Some(s.clone()),
            _ => None,
        })
        .expect("LogEntry::Start logged");
    assert_eq!(
        room.phase(),
        RoomPhase::Live {
            tick: 0,
            epoch: 1,
            open_session: false
        }
    );
    (room, c1, c2, start)
}

#[test]
fn live_sequencer_bundle_cadence_queue_overflow_and_hold_repeat_to_neutral() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 60_000;
    let (mut room, c1, c2, start) = start_live_trial_room(cfg);
    assert_eq!(start.config.mode, MatchMode::Live);

    // 1. Overflow seat 0's 30-tick queue with 29 non-action ticks, 1 Cast, then 5 more non-action
    // ticks: oldest non-action ticks are dropped first so the Cast is NEVER silently lost.
    let walk = TickInput {
        buttons: buttons::RIGHT,
        aim: 1234,
        act: None,
    };
    let cast = TickInput {
        buttons: buttons::RIGHT,
        aim: 1234,
        act: Some(Act::Cast { slot: 0, power: 80 }),
    };
    let mut batch1 = vec![walk; 29];
    batch1.push(cast);
    let _ = room.handle(
        105,
        c1,
        ClientMsg::LiveInput {
            seat: SeatId(0),
            frames: Frames::encode(&batch1),
        },
        [11; 16],
    );
    let batch2 = vec![walk; 5];
    let _ = room.handle(
        110,
        c1,
        ClientMsg::LiveInput {
            seat: SeatId(0),
            frames: Frames::encode(&batch2),
        },
        [12; 16],
    );

    // Oversized LiveInput (> MAX_SEAT_QUEUE_TICKS = 30) is rejected as Malformed.
    let bad = room.handle(
        112,
        c1,
        ClientMsg::LiveInput {
            seat: SeatId(0),
            frames: Frames::encode(&vec![walk; MAX_SEAT_QUEUE_TICKS + 1]),
        },
        [13; 16],
    );
    assert!(bad.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Error { code: ErrorCode::Malformed }) if *c == c1
    )));

    // 2. Seat 1 submits 1 tick with buttons::LEFT + Cast, then goes quiet: it must repeat
    // buttons::LEFT (with act: None!) for 15 ticks, then revert to TickInput::default() neutral.
    let s1_first = TickInput {
        buttons: buttons::LEFT,
        aim: 9000,
        act: Some(Act::Cast { slot: 1, power: 50 }),
    };
    let _ = room.handle(
        115,
        c2,
        ClientMsg::LiveInput {
            seat: SeatId(1),
            frames: Frames::encode(&[s1_first]),
        },
        [14; 16],
    );

    // Advance 60 ticks (30 bundles of BUNDLE_TICKS = 2 = 1000 ms from start_ms=100).
    let mut seat0_ticks = Vec::new();
    let mut seat1_ticks = Vec::new();
    let mut bundle_count = 0u32;
    let mut now = 100u64;
    for _ in 0..35 {
        now += 34;
        for o in room.tick(now) {
            if let Out::Send(
                c,
                ServerMsg::Log {
                    entry:
                        LogEntry::Bundle {
                            first_tick, inputs, ..
                        },
                    ..
                },
            ) = o
                && c == c1
            {
                assert_eq!(first_tick, bundle_count * BUNDLE_TICKS);
                assert_eq!(inputs[0].ticks(), BUNDLE_TICKS);
                assert_eq!(inputs[1].ticks(), BUNDLE_TICKS);
                seat0_ticks.extend(inputs[0].decode());
                seat1_ticks.extend(inputs[1].decode());
                bundle_count += 1;
            }
        }
    }
    assert!(bundle_count >= 30);

    // Seat 0's Cast survived overflow!
    assert!(
        seat0_ticks.iter().any(|t| t.act == cast.act),
        "cast must not be dropped on queue overflow"
    );
    // Seat 1: tick 0 = s1_first (with cast), ticks 1..=15 = held buttons/aim with act=None,
    // tick 16+ = neutral TickInput::default()!
    assert_eq!(seat1_ticks[0], s1_first);
    let expected_hold = TickInput {
        buttons: buttons::LEFT,
        aim: 9000,
        act: None,
    };
    for (t, tick_in) in seat1_ticks
        .iter()
        .enumerate()
        .take(REPEAT_HOLD_TICKS as usize + 1)
        .skip(1)
    {
        assert_eq!(*tick_in, expected_hold, "tick {t} should repeat hold");
    }
    assert_eq!(
        seat1_ticks[REPEAT_HOLD_TICKS as usize + 1],
        TickInput::default(),
        "tick after 15-tick hold must revert to neutral"
    );
}

#[test]
fn bounded_10800_tick_log_ring_evicts_old_entries_and_triggers_snapshot_on_old_reconnect() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 600_000;
    cfg.away_grace_ms = 600_000;
    let level = BlobHash(0xAAAA);
    let start = MatchStart {
        seed: 77,
        config: sandbox_cfg(),
        level,
        seats: vec![seat_start(0, "Ignis")],
    };
    let mut room = RoomCore::new_open_session(cfg, start, vec![(level, vec![1, 2, 3])], 0);
    let c1 = ConnId(1);
    let c2 = ConnId(2);
    let _ = room.handle(0, c1, hello("Donor", Role::Player, None, None), [1; 16]);
    let w2 = room.handle(10, c2, hello("Late", Role::Player, None, None), [2; 16]);
    let tok2 = w2
        .iter()
        .find_map(|o| match o {
            Out::Send(c, ServerMsg::Welcome { token, .. }) if *c == c2 => token.clone(),
            _ => None,
        })
        .unwrap();

    // Advance 12,000 ticks (200 seconds at 60 Hz) in 1-second steps (60 ticks = 30 bundles/step).
    let mut now = 0u64;
    for _ in 0..200 {
        now += 1_000;
        // Keep donor alive with a ping.
        let _ = room.handle(now, c1, ClientMsg::Ping, [3; 16]);
        let _ = room.tick(now);
    }
    let RoomPhase::Live { tick, .. } = room.phase() else {
        panic!("expected Live phase");
    };
    assert!(tick >= 12_000, "tick={tick}");
    assert!(
        room.live_ring_len() <= LIVE_LOG_RING_BUNDLES,
        "ring len {} exceeded cap {LIVE_LOG_RING_BUNDLES} ({LIVE_LOG_RING_TICKS} ticks)",
        room.live_ring_len()
    );

    // Reconnect c2 with resume_seq=5 (long since evicted from the 10,800-tick ring!):
    // room must switch c2 to Donor Snapshot Join and send SnapshotWanted to c1!
    let _ = room.closed(now, c2);
    let c2_new = ConnId(3);
    let outs = room.handle(
        now + 10,
        c2_new,
        hello("Late", Role::Player, Some(tok2), Some(5)),
        [4; 16],
    );
    assert!(outs.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::SnapshotPending { .. }) if *c == c2_new
    )));
    assert!(outs.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::SnapshotWanted { .. }) if *c == c1
    )));

    // Reconnect c3 with a RECENT resume_seq inside the ring -> replays tail directly (no snapshot!).
    let recent_seq = match room.phase() {
        RoomPhase::Live { tick, .. } => (tick / BUNDLE_TICKS) - 10,
        _ => unreachable!(),
    };
    let c3 = ConnId(4);
    let outs_recent = room.handle(
        now + 20,
        c3,
        hello("Recent", Role::Player, None, Some(recent_seq)),
        [5; 16],
    );
    assert!(!outs_recent.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::SnapshotPending { .. }) if *c == c3
    )));
    assert!(outs_recent.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Log { seq, .. }) if *c == c3 && *seq == recent_seq + 1
    )));
}

#[test]
fn live_hash_quorum_ejects_dissenter_and_ends_live_trial() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 60_000;
    let mut room = RoomCore::new(cfg);
    let (c1, c2, c3) = (ConnId(1), ConnId(2), ConnId(3));
    let level = BlobHash(0xBEEF);
    let mut live_cfg = MatchConfig::duel();
    live_cfg.mode = MatchMode::Live;

    for (c, n, f) in [(c1, "A", 1u8), (c2, "B", 2), (c3, "C", 3)] {
        let _ = room.handle(0, c, hello(n, Role::Player, None, None), [f; 16]);
    }
    let _ = room.handle(
        5,
        c1,
        ClientMsg::Lobby(LobbyOp::SetConfig(live_cfg)),
        [4; 16],
    );
    let _ = room.handle(10, c1, ClientMsg::Lobby(LobbyOp::SetLevel(level)), [5; 16]);
    for c in [c1, c2, c3] {
        let _ = room.handle(15, c, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [6; 16]);
        let _ = room.handle(20, c, ClientMsg::Lobby(LobbyOp::SetReady(true)), [7; 16]);
    }
    let _ = room.handle(100, c1, ClientMsg::Lobby(LobbyOp::Start), [8; 16]);

    // Advance past tick 120.
    let _ = room.tick(2_200);
    // c1 and c2 agree on hash 0x1234; c3 dissents with 0x9999 -> c3 is ejected with Desync!
    let _ = room.handle(
        2_210,
        c1,
        ClientMsg::LiveHash(LiveHash {
            tick: LIVE_HASH_INTERVAL_TICKS,
            hash: 0x1234,
            ended: false,
        }),
        [9; 16],
    );
    let _ = room.handle(
        2_220,
        c3,
        ClientMsg::LiveHash(LiveHash {
            tick: LIVE_HASH_INTERVAL_TICKS,
            hash: 0x9999,
            ended: false,
        }),
        [10; 16],
    );
    let outs = room.handle(
        2_230,
        c2,
        ClientMsg::LiveHash(LiveHash {
            tick: LIVE_HASH_INTERVAL_TICKS,
            hash: 0x1234,
            ended: false,
        }),
        [11; 16],
    );
    assert!(outs.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Desync { turn }) if *c == c3 && *turn == LIVE_HASH_INTERVAL_TICKS
    )));
    assert_eq!(room.desyncs(), &[(LIVE_HASH_INTERVAL_TICKS, c3)]);

    // At tick 240, c1 and c2 both report ended=true -> room transitions to RoomPhase::Over!
    let _ = room.tick(4_200);
    let _ = room.handle(
        4_210,
        c1,
        ClientMsg::LiveHash(LiveHash {
            tick: 240,
            hash: 0x5678,
            ended: true,
        }),
        [12; 16],
    );
    let _ = room.handle(
        4_220,
        c2,
        ClientMsg::LiveHash(LiveHash {
            tick: 240,
            hash: 0x5678,
            ended: true,
        }),
        [13; 16],
    );
    assert_eq!(room.phase(), RoomPhase::Over);
}

#[test]
fn open_session_dynamic_seats_book_swap_hidden_tab_leave_and_epoch_cooldown() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 120_000;
    cfg.hidden_tab_leave_ms = 30_000;
    cfg.epoch_restart_cooldown_ms = 10_000;
    let level = BlobHash(0xCAFE);
    let start = MatchStart {
        seed: 1,
        config: sandbox_cfg(),
        level,
        seats: vec![seat_start(0, "Ignis")],
    };
    let mut room = RoomCore::new_open_session(cfg, start, vec![(level, vec![9; 32])], 0);
    let (c1, c2) = (ConnId(1), ConnId(2));
    let _ = room.handle(0, c1, hello("P1", Role::Player, None, None), [1; 16]);
    let _ = room.handle(10, c2, hello("P2", Role::Player, None, None), [2; 16]);

    // P1 and P2 enter seats -> occupy slots 1 and 2 (slot 0 was initial unowned seat, wait: in
    // new_open_session initial seat 0 is active; let's enter P1 into slot 1 and P2 into slot 2).
    let _ = room.handle(
        20,
        c1,
        ClientMsg::EnterSeat {
            start: Box::new(seat_start(1, "Ignis")),
            at: Some((100, 100)),
        },
        [3; 16],
    );
    // Single-connection seat hoarding is refused!
    let hoard = room.handle(
        25,
        c1,
        ClientMsg::EnterSeat {
            start: Box::new(seat_start(2, "Ignis")),
            at: None,
        },
        [4; 16],
    );
    assert!(hoard.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Error { code: ErrorCode::Malformed }) if *c == c1
    )));

    // Atomic book swap: LeaveSeat(1) + EnterSeat("Caelum") -> reuses slot 1 in the SAME bundle!
    let _ = room.handle(30, c1, ClientMsg::LeaveSeat(SeatId(1)), [5; 16]);
    let _ = room.handle(
        31,
        c1,
        ClientMsg::EnterSeat {
            start: Box::new(seat_start(1, "Caelum")),
            at: Some((100, 100)),
        },
        [6; 16],
    );
    let bundle_outs = room.tick(40);
    let ctls = bundle_outs
        .iter()
        .find_map(|o| match o {
            Out::Send(
                c,
                ServerMsg::Log {
                    entry: LogEntry::Bundle { ctl, .. },
                    ..
                },
            ) if *c == c1 => Some(ctl.clone()),
            _ => None,
        })
        .expect("bundle emitted");
    assert_eq!(ctls.len(), 3);
    assert!(matches!(
        ctls[0],
        Ctl::SeatJoined {
            seat: SeatId(1),
            ..
        }
    ));
    assert!(matches!(ctls[1], Ctl::SeatLeft(SeatId(1))));
    assert!(matches!(
        &ctls[2],
        Ctl::SeatJoined { seat: SeatId(1), start, .. } if start.spellbook.name == "Caelum"
    ));

    // 30 s hidden-tab seat leave: P1 hides tab at t=1000, still seated at t=30_500, leaves at 31_000.
    let _ = room.handle(1_000, c1, ClientMsg::TabHidden(true), [7; 16]);
    let _ = room.tick(30_500);
    assert_eq!(room.lobby().seats[1].owner, Some(c1));
    let _ = room.tick(31_000);
    assert_eq!(room.lobby().seats[1].owner, None);

    // ResetEpoch succeeds once, then is rate-limited within 10 s (`EPOCH_RESTART_COOLDOWN_MS`).
    let r1 = room.handle(32_000, c1, ClientMsg::ResetEpoch, [8; 16]);
    assert!(r1.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Log { entry: LogEntry::OpenStart { epoch: 2, .. }, .. }) if *c == c1
    )));
    let r2 = room.handle(35_000, c1, ClientMsg::ResetEpoch, [9; 16]);
    assert!(r2.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Error { code: ErrorCode::RateLimited }) if *c == c1
    )));
    let r3 = room.handle(42_500, c1, ClientMsg::ResetEpoch, [10; 16]);
    assert!(r3.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Log { entry: LogEntry::OpenStart { epoch: 3, .. }, .. }) if *c == c1
    )));
}

#[test]
fn donor_coalescing_timeouts_adversarial_bounds_epoch_fallback_and_handoff() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 120_000;
    cfg.fast_forward_max_ticks = 60;
    cfg.donor_begin_timeout_ms = 3_000;
    cfg.donor_finish_timeout_ms = 15_000;
    cfg.snapshot_coalesce_ms = 5_000;
    let level_bytes = vec![1u8; 16];
    let level = BlobHash::of(&level_bytes);
    let start = MatchStart {
        seed: 5,
        config: sandbox_cfg(),
        level,
        seats: vec![seat_start(0, "Ignis")],
    };
    let mut room = RoomCore::new_open_session(cfg.clone(), start, vec![(level, level_bytes)], 0);
    let (d1, d2, j1, j2) = (ConnId(1), ConnId(2), ConnId(3), ConnId(4));
    let _ = room.handle(0, d1, hello("Donor1", Role::Player, None, None), [1; 16]);
    let _ = room.handle(10, d2, hello("Donor2", Role::Player, None, None), [2; 16]);
    let _ = room.handle(
        20,
        d1,
        ClientMsg::EnterSeat {
            start: Box::new(seat_start(1, "Ignis")),
            at: None,
        },
        [3; 16],
    );

    // Advance past fast_forward_max_ticks (60 ticks = 1000 ms).
    let _ = room.tick(1_200);

    // Two joiners arrive within 5 s -> coalesce into ONE transfer (MAX_CONCURRENT_SNAPSHOTS = 1)!
    let o1 = room.handle(1_250, j1, hello("Join1", Role::Player, None, None), [4; 16]);
    let o2 = room.handle(1_300, j2, hello("Join2", Role::Player, None, None), [5; 16]);
    let wanted_calls: Vec<(ConnId, u32, u32)> = o1
        .iter()
        .chain(&o2)
        .filter_map(|o| match o {
            Out::Send(c, ServerMsg::SnapshotWanted { transfer_id, tick }) => {
                Some((*c, *transfer_id, *tick))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        wanted_calls.len(),
        1,
        "joiners must coalesce into 1 donor request"
    );
    let (first_donor, tid1, target_tick) = wanted_calls[0];
    assert_eq!(target_tick, 120);

    // Non-donor sending unsolicited SnapshotBegin is refused without aborting transfer.
    let rogue = if first_donor == d1 { d2 } else { d1 };
    let bad_rogue = room.handle(
        1_310,
        rogue,
        ClientMsg::SnapshotBegin {
            transfer_id: tid1,
            tick: target_tick,
            total_len: 100,
            hash: BlobHash(1),
        },
        [6; 16],
    );
    assert!(bad_rogue.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Error { code: ErrorCode::Malformed }) if *c == rogue
    )));

    // First donor sends oversized SnapshotBegin (> 1 MiB) -> immediately refused & fails over!
    let failover = room.handle(
        1_320,
        first_donor,
        ClientMsg::SnapshotBegin {
            transfer_id: tid1,
            tick: target_tick,
            total_len: (MAX_SNAPSHOT_COMPRESSED_BYTES as u32) + 1,
            hash: BlobHash(2),
        },
        [7; 16],
    );
    assert!(failover.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Error { code: ErrorCode::TooLarge }) if *c == first_donor
    )));
    let (second_donor, tid2, _tick2) = failover
        .iter()
        .find_map(|o| match o {
            Out::Send(c, ServerMsg::SnapshotWanted { transfer_id, tick }) => {
                Some((*c, *transfer_id, *tick))
            }
            _ => None,
        })
        .expect("must fail over to second donor immediately");
    assert_ne!(second_donor, first_donor);

    // Advance past tick2 so target_reached_at is stamped, then stall second_donor past
    // donor_begin_timeout_ms (3 s) -> no donors left -> automatic Epoch Restart!
    let _ = room.tick(2_100); // reaches tick 120
    let epoch_outs = room.tick(5_200); // > 3,000 ms after target reached
    assert!(epoch_outs.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Log { entry: LogEntry::OpenStart { epoch: 2, .. }, .. })
            if *c == j1
    )));
    assert!(epoch_outs.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Log { entry: LogEntry::OpenStart { epoch: 2, .. }, .. })
            if *c == j2
    )));

    // Repeated forged SnapshotReject from a connection closes it after MAX_SNAPSHOT_REJECTS_PER_CONN.
    let mut closed_spammer = false;
    for k in 0..=(MAX_SNAPSHOT_REJECTS_PER_CONN + 1) {
        let r = room.handle(
            5_300 + u64::from(k) * 10,
            j2,
            ClientMsg::SnapshotReject { transfer_id: tid2 },
            [20 + k; 16],
        );
        if r.iter().any(|o| matches!(o, Out::Close(c) if *c == j2)) {
            closed_spammer = true;
            break;
        }
    }
    assert!(closed_spammer, "SnapshotReject flooder must be closed");

    // Live / Open-Session export -> import handoff round-trip preserves epoch, tick, and ring.
    let exported = room.export(5_500);
    let imported = RoomCore::import(cfg, &exported, 6_000).expect("live handoff import");
    assert_eq!(imported.phase(), room.phase());
    assert!(imported.is_open_session());
    assert_eq!(imported.live_ring_len(), room.live_ring_len());
}

#[test]
fn lockstep_from_snapshot_and_chunk_size_constants_stay_within_wire_caps() {
    // Verify SNAPSHOT_CHUNK_BYTES + postcard header fits cleanly inside MAX_BLOB_MSG (64 KiB).
    let frame = proto::encode(&ClientMsg::SnapshotChunk {
        transfer_id: u32::MAX,
        offset: u32::MAX,
        bytes: vec![0u8; SNAPSHOT_CHUNK_BYTES],
    });
    assert!(frame.len() <= proto::MAX_BLOB_MSG as usize);

    // Quick FakeSim Lockstep live bundle + snapshot clone sanity check.
    let start = MatchStart {
        seed: 42,
        config: sandbox_cfg(),
        level: BlobHash(1),
        seats: vec![seat_start(0, "Ignis")],
    };
    let mut sim_a = FakeSim::from_start(&start, FakeRules::default());
    sim_a.enable_open_sandbox();
    let mut ls_a = Lockstep::new(sim_a, 0, vec![SeatId(0)]);
    ls_a.request_donation(1, 4);
    let paint = TickInput {
        buttons: 0,
        aim: 0,
        act: Some(Act::Sandbox(SandboxOp::Paint {
            x: 10,
            y: 10,
            radius: 3,
            mat: sim::MatId(1),
        })),
    };
    ls_a.on_log(
        1,
        LogEntry::Bundle {
            first_tick: 0,
            ctl: vec![],
            inputs: vec![Frames::encode(&[paint, TickInput::default()])],
        },
    )
    .unwrap();
    ls_a.on_log(
        2,
        LogEntry::Bundle {
            first_tick: 2,
            ctl: vec![],
            inputs: vec![Frames::encode(&[TickInput::default(); 2])],
        },
    )
    .unwrap();
    let mut ev = Vec::new();
    assert_eq!(ls_a.advance(10, &mut ev), 4);
    let (tid, tick, cloned) = ls_a
        .take_ready_donation()
        .expect("donation captured at tick 4");
    assert_eq!((tid, tick), (1, 4));
    assert_eq!(cloned.tick_count(), 4);
    assert_eq!(cloned.paint_ops(), 1);
}
