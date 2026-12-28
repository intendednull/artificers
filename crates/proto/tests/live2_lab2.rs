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
    LIVE_HASH_INTERVAL_TICKS, LIVE_LOG_RING_BUNDLES, LIVE_LOG_RING_TICKS, LIVE_REPLAY_PAGE_ENTRIES,
    LiveHash, LobbyOp, Lockstep, LockstepSim, LogEntry, MAX_MSG, MAX_SEAT_QUEUE_TICKS,
    MAX_SNAPSHOT_COMPRESSED_BYTES, MAX_SNAPSHOT_REJECTS_PER_CONN, MatchStart, Out, PROTO_VERSION,
    REPEAT_HOLD_TICKS, Role, RoomCode, RoomConfig, RoomCore, RoomKind, RoomPhase,
    SNAPSHOT_CHUNK_BYTES, SeatId, SeatStart, ServerMsg, decode_client, decode_server, encode,
};
use sim::{
    Act, MatId, MatchConfig, MatchMode, ModuleRef, SandboxOp, SpellRef, Spellbook, Stroke, TeamId,
    TickInput, TombstoneMask, buttons,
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
fn live_trial_late_refusal_retires_only_an_abandoned_seat_once() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.live_log_ring_ticks = 2;
    let (mut room, a, b, _) = start_live_trial_room(cfg);
    room.tick(300);
    let left = |out: Vec<Out>| {
        out.into_iter()
            .filter_map(|o| match o {
                Out::Send(
                    c,
                    ServerMsg::Log {
                        entry: LogEntry::Bundle { ctl, .. },
                        ..
                    },
                ) if c == a => Some(ctl),
                _ => None,
            })
            .flatten()
            .collect::<Vec<_>>()
    };
    let refuse = |r: &mut RoomCore, n| {
        let msg = hello("Bo", Role::Player, Some(proto::SeatToken([2; 16])), None);
        let c = ConnId(n);
        assert_eq!(
            r.handle(400, c, msg, [0; 16]),
            [
                Out::Send(
                    c,
                    ServerMsg::Error {
                        code: ErrorCode::InProgress
                    }
                ),
                Out::Close(c)
            ]
        );
    };
    refuse(&mut room, 3);
    assert_eq!(room.lobby().seats[1].owner, Some(b));
    assert!(left(room.tick(400)).is_empty());
    room.closed(400, b);
    let mut absent = room.clone();
    refuse(&mut room, 4);
    refuse(&mut room, 5);
    assert_eq!(left(room.tick(450)), [Ctl::SeatLeft(SeatId(1))]);
    assert!(left(room.tick(500)).is_empty());
    // A disconnect alone keeps the full relay grace.
    for r in [&mut absent, &mut room] {
        for now in (1400..120400).step_by(1000) {
            r.handle(now, a, ClientMsg::Ping, [0; 16]);
            assert!(left(r.tick(now)).is_empty());
        }
    }
    assert_eq!(left(absent.tick(120400)), [Ctl::SeatLeft(SeatId(1))]);
    assert!(left(room.tick(120400)).is_empty());
}

/// A page that reloads after giving up was told a bot's seat, or none. The same goes for somebody who was
/// away too long.
#[test]
fn whoever_is_out_of_a_live_trial_returns_to_their_own_seat() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.away_grace_ms = 1_000;
    let mut room = RoomCore::new(cfg);
    let (ada, bo, cy) = (ConnId(1), ConnId(2), ConnId(3));
    let level = BlobHash(0x1122_3344);
    let mut live = MatchConfig::duel();
    live.mode = MatchMode::Live;
    // Seats: Ada, her bot, Bo, another bot of hers, Cy.
    let easy = || ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy));
    let join = |name| hello(name, Role::Player, None, None);
    room.handle(0, ada, join("Ada"), [1; 16]);
    room.handle(1, ada, ClientMsg::Lobby(LobbyOp::SetConfig(live)), [9; 16]);
    room.handle(2, ada, easy(), [9; 16]);
    room.handle(3, bo, join("Bo"), [2; 16]);
    room.handle(4, ada, easy(), [9; 16]);
    room.handle(5, cy, join("Cy"), [3; 16]);
    room.handle(6, ada, ClientMsg::Lobby(LobbyOp::SetLevel(level)), [9; 16]);
    for c in [ada, bo, cy] {
        for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
            room.handle(7, c, ClientMsg::Lobby(op), [9; 16]);
        }
    }
    room.handle(8, ada, ClientMsg::Lobby(LobbyOp::Start), [9; 16]);
    assert!(matches!(room.phase(), RoomPhase::Live { .. }));
    let owners = |r: &RoomCore| r.lobby().seats.iter().map(|s| s.owner).collect::<Vec<_>>();
    assert_eq!(owners(&room), [ada, ada, bo, ada, cy].map(Some));

    let come_back = |r: &mut RoomCore, now, new, name, token: u8| {
        let msg = hello(
            name,
            Role::Player,
            Some(proto::SeatToken([token; 16])),
            None,
        );
        let out = r.handle(now, new, msg, [9; 16]);
        let seat = out.iter().find_map(|o| match o {
            Out::Send(c, ServerMsg::Welcome { seat, .. }) if *c == new => Some(*seat),
            _ => None,
        });
        seat.expect("welcomed")
    };

    // Ada gives up and closes the page. Bo drives her bots now, one of them in a seat before his.
    room.handle(100, ada, ClientMsg::Concede(SeatId(0)), [9; 16]);
    room.closed(110, ada);
    // Cy is gone for longer than the room waits. Then Bo, the last one, gives up as well and reloads.
    room.closed(200, cy);
    room.tick(1_300);
    room.handle(1_400, bo, ClientMsg::Concede(SeatId(2)), [9; 16]);
    room.tick(1_500);
    room.closed(1_600, bo);
    let again = ConnId(4);
    assert_eq!(come_back(&mut room, 1_610, again, "Bo", 2), Some(SeatId(2)));
    let bots_and_bo = [None, Some(again), Some(again), Some(again), None];
    assert_eq!(owners(&room), bots_and_bo);

    // The other two come back as themselves too.
    let seat = come_back(&mut room, 1_700, ConnId(5), "Ada", 1);
    assert_eq!(seat, Some(SeatId(0)));
    let seat = come_back(&mut room, 1_800, ConnId(6), "Cy", 3);
    assert_eq!(seat, Some(SeatId(4)));
}

/// Two players share a page. After one gave up, the page comes back as the one who still plays.
#[test]
fn a_shared_page_returns_to_the_seat_still_in_play() {
    let mut room = RoomCore::new(RoomConfig::new(code(), RoomKind::Relay));
    let page = ConnId(1);
    let level = BlobHash(0x1122_3344);
    let mut live = MatchConfig::duel();
    live.mode = MatchMode::Live;
    room.handle(0, page, hello("Ada", Role::Player, None, None), [1; 16]);
    for op in [
        LobbyOp::SetConfig(live),
        LobbyOp::AddLocalSeat,
        LobbyOp::AddBot(BotKind::Easy),
        LobbyOp::SetLevel(level),
        LobbyOp::BlobOk(level),
        LobbyOp::SetReady(true),
        LobbyOp::Start,
    ] {
        room.handle(1, page, ClientMsg::Lobby(op), [9; 16]);
    }
    assert!(matches!(room.phase(), RoomPhase::Live { .. }));
    let mut page = page;
    // Nobody gave up, then the first player, then both.
    for (gives_up, wanted) in [(None, 0), (Some(0), 1), (Some(1), 0)] {
        let now = 100 * u64::from(page.0);
        if let Some(seat) = gives_up {
            room.handle(now, page, ClientMsg::Concede(SeatId(seat)), [9; 16]);
        }
        room.closed(now + 10, page);
        page = ConnId(page.0 + 1);
        let msg = hello("Ada", Role::Player, Some(proto::SeatToken([1; 16])), None);
        let out = room.handle(now + 20, page, msg, [9; 16]);
        let seat = out.iter().find_map(|o| match o {
            Out::Send(_, ServerMsg::Welcome { seat, .. }) => Some(*seat),
            _ => None,
        });
        assert_eq!(seat, Some(Some(SeatId(wanted))), "after {gives_up:?}");
    }
}

#[test]
fn live_trial_split_is_reported_to_each_returning_player_only() {
    let (mut room, a, b, _) = start_live_trial_room(RoomConfig::new(code(), RoomKind::Relay));
    room.tick(2100);
    let tick = LIVE_HASH_INTERVAL_TICKS;
    for (c, hash) in [(a, 1), (b, 2)] {
        room.handle(
            2100,
            c,
            ClientMsg::LiveHash(LiveHash {
                tick,
                hash,
                ended: false,
                outcome: None,
                tally: None,
            }),
            [0; 16],
        );
    }
    assert_eq!(room.phase(), RoomPhase::Desynced { turn: tick });
    for (n, role, token) in [
        (3, Role::Player, Some(1)),
        (4, Role::Player, Some(2)),
        (5, Role::Spectator, None),
    ] {
        let c = ConnId(n);
        let msg = hello("Ada", role, token.map(|v| proto::SeatToken([v; 16])), None);
        let out = room.handle(2200, c, msg, [0; 16]);
        let notices: Vec<_> = out
            .iter()
            .filter(|o| matches!(o, Out::Send(_, ServerMsg::Desync { .. })))
            .collect();
        if role == Role::Player {
            assert_eq!(notices, [&Out::Send(c, ServerMsg::Desync { turn: tick })]);
            assert!(out.windows(2).any(|pair| matches!(
                pair,
                [
                    Out::Send(_, ServerMsg::Welcome { .. }),
                    Out::Send(_, ServerMsg::Desync { .. })
                ]
            )));
        } else {
            assert!(notices.is_empty());
        }
    }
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
            outcome: None,
            tally: None,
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
            outcome: None,
            tally: None,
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
            outcome: None,
            tally: None,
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
            outcome: Some(sim::Outcome::Draw),
            tally: None,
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
            outcome: Some(sim::Outcome::Draw),
            tally: None,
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

fn empty_open_room() -> RoomCore {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 3_600_000;
    let level_bytes = vec![1u8; 16];
    let level = BlobHash::of(&level_bytes);
    let start = MatchStart {
        seed: 5,
        config: sandbox_cfg(),
        level,
        seats: vec![],
    };
    RoomCore::new_open_session(cfg, start, vec![(level, level_bytes)], 0)
}

fn enter_seat_req(room: &mut RoomCore, now: u64, c: ConnId, team: u8) -> Vec<Out> {
    room.handle(
        now,
        c,
        ClientMsg::EnterSeat {
            start: Box::new(seat_start(team, "Ignis")),
            at: None,
        },
        [7; 16],
    )
}

/// Regression (B1): Non-voters must NEVER create `live_hash` buckets, off-checkpoint `ended: true`
/// is ignored for non-voters and in open sessions, and a minority cannot displace honest pending
/// checkpoints via bucket eviction.
#[test]
fn unseated_live_hash_cannot_evict_voter_checkpoint_and_off_checkpoint_ended_requires_live_trial_voter()
 {
    // 1. Open session: dissenter c3 is ejected in BOTH baseline (`attack = false`) and attack
    //    (`attack = true`, unseated sending 8 `ended: true` messages above tick 120 before and
    //    after tick 120 is emitted).
    for attack in [false, true] {
        let mut room = empty_open_room();
        let (c1, c2, c3, spec) = (ConnId(1), ConnId(2), ConnId(3), ConnId(9));
        for (i, c) in [c1, c2, c3].into_iter().enumerate() {
            let _ = room.handle(
                0,
                c,
                hello("P", Role::Player, None, None),
                [i as u8 + 1; 16],
            );
            let _ = enter_seat_req(&mut room, 5, c, i as u8);
        }
        let _ = room.handle(6, spec, hello("S", Role::Player, None, None), [9; 16]);
        let _ = room.tick(1_900);
        let mut all = Vec::new();
        if attack {
            for k in 1..=8u32 {
                all.extend(room.handle(
                    1_900,
                    spec,
                    ClientMsg::LiveHash(LiveHash {
                        tick: 120 + k,
                        hash: 0,
                        ended: true,
                        outcome: Some(sim::Outcome::Draw),
                        tally: None,
                    }),
                    [0; 16],
                ));
            }
        }
        all.extend(room.tick(2_100));
        if attack {
            for k in 1..=8u32 {
                all.extend(room.handle(
                    2_105,
                    spec,
                    ClientMsg::LiveHash(LiveHash {
                        tick: 120 + k,
                        hash: 0,
                        ended: true,
                        outcome: Some(sim::Outcome::Draw),
                        tally: None,
                    }),
                    [0; 16],
                ));
            }
        }
        for (c, h) in [(c1, 42u64), (c2, 42), (c3, 43)] {
            all.extend(room.handle(
                2_110,
                c,
                ClientMsg::LiveHash(LiveHash {
                    tick: 120,
                    hash: h,
                    ended: false,
                    outcome: None,
                    tally: None,
                }),
                [0; 16],
            ));
        }
        assert!(
            all.iter()
                .any(|o| matches!(o, Out::Send(c, ServerMsg::Desync { turn: 120 }) if *c == c3)),
            "attack={attack}: honest quorum at tick 120 must still eject dissenter c3"
        );
    }

    // 2. Live Trial: single rogue voter spamming off-checkpoint `ended: true` ticks can hold at
    //    most 1 off-checkpoint ended bucket and cannot displace honest checkpoint votes; meanwhile
    //    a genuine voter majority CAN end Live Trial at an off-checkpoint tick <= next_bundle_tick.
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 60_000;
    let (mut trial, a, b, _) = start_live_trial_room(cfg);
    let _ = trial.tick(2_200); // next_bundle_tick >= 120
    // Rogue voter `b` tries to park 10 off-checkpoint ended votes before `a` reports tick 120.
    for k in 1..=10u32 {
        let _ = trial.handle(
            2_205,
            b,
            ClientMsg::LiveHash(LiveHash {
                tick: 100 + k,
                hash: 0xBAD,
                ended: true,
                outcome: Some(sim::Outcome::Draw),
                tally: None,
            }),
            [0; 16],
        );
    }
    // Both voters agree on off-checkpoint end tick 115 -> Live Trial finishes cleanly.
    let _ = trial.handle(
        2_210,
        a,
        ClientMsg::LiveHash(LiveHash {
            tick: 115,
            hash: 0x7777,
            ended: true,
            outcome: Some(sim::Outcome::Draw),
            tally: None,
        }),
        [0; 16],
    );
    let _ = trial.handle(
        2_215,
        b,
        ClientMsg::LiveHash(LiveHash {
            tick: 101,
            hash: 0xBAD,
            ended: true,
            outcome: Some(sim::Outcome::Draw),
            tally: None,
        }),
        [0; 16],
    );
    // `a` and `b` agree on checkpoint tick 120 (not ended) -> quorum forms without eviction!
    let _ = trial.handle(
        2_220,
        a,
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 0xCAFE,
            ended: false,
            outcome: None,
            tally: None,
        }),
        [0; 16],
    );
    let _ = trial.handle(
        2_225,
        b,
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 0xCAFE,
            ended: false,
            outcome: None,
            tally: None,
        }),
        [0; 16],
    );
    assert!(matches!(trial.phase(), RoomPhase::Live { .. }));
}

/// Regression (B2): A joiner/unseated exhausting donors via `SnapshotReject` is CLOSED and NEVER
/// restarts the epoch. Genuine automatic epoch restarts (no visible donor at all) obey the 10 s
/// `epoch_restart_cooldown_ms` and close joiners needing one sooner.
#[test]
fn unseated_snapshot_reject_never_restarts_epoch_and_automatic_restart_obeys_10s_cooldown() {
    let mut room = empty_open_room();
    let c1 = ConnId(1);
    let _ = room.handle(0, c1, hello("Host", Role::Player, None, None), [1; 16]);
    let _ = enter_seat_req(&mut room, 5, c1, 0);
    let mut now = 0u64;
    while now < 40_000 {
        now += 500;
        let _ = room.tick(now);
    }
    for round in 0..4u8 {
        let s = ConnId(10 + u16::from(round));
        let outs = room.handle(now, s, hello("S", Role::Player, None, None), [9; 16]);
        let tid = outs
            .iter()
            .find_map(|o| match o {
                Out::Send(_, ServerMsg::SnapshotWanted { transfer_id, .. }) => Some(*transfer_id),
                _ => None,
            })
            .expect("honest donor requested");
        let r = room.handle(
            now + 1,
            s,
            ClientMsg::SnapshotReject { transfer_id: tid },
            [0; 16],
        );
        assert!(
            !r.iter().any(|o| matches!(
                o,
                Out::Send(
                    _,
                    ServerMsg::Log {
                        entry: LogEntry::OpenStart { .. },
                        ..
                    }
                )
            )),
            "unseated SnapshotReject must NEVER restart the epoch"
        );
        assert!(
            r.iter().any(|o| matches!(o, Out::Close(c) if *c == s)),
            "unseated exhausting donors via SnapshotReject must be closed"
        );
        assert!(matches!(room.phase(), RoomPhase::Live { epoch: 1, .. }));
        let until = now + 2_100;
        while now < until {
            now += 100;
            let _ = room.tick(now);
        }
    }

    // Now test genuine automatic epoch restart (all existing tabs hidden -> no visible donor):
    // 1st restart succeeds -> epoch 2; 2nd attempt within 10 s is refused with RateLimited + Close.
    let _ = room.handle(now, c1, ClientMsg::TabHidden(true), [0; 16]);
    now += 100;
    let j1 = ConnId(100);
    let o1 = room.handle(now, j1, hello("J1", Role::Player, None, None), [20; 16]);
    assert!(o1.iter().any(|o| matches!(
        o,
        Out::Send(
            _,
            ServerMsg::Log {
                entry: LogEntry::OpenStart { epoch: 2, .. },
                ..
            }
        )
    )));
    assert!(matches!(room.phase(), RoomPhase::Live { epoch: 2, .. }));

    // Hide j1 too and try to trigger another automatic epoch restart 3 s later (< 10 s cooldown)
    // via a stale resume_seq=0 that forces the snapshot path!
    let _ = room.handle(now + 10, j1, ClientMsg::TabHidden(true), [0; 16]);
    now += 3_000;
    let _ = room.tick(now);
    let j2 = ConnId(101);
    // Use resume_seq=0 with a small ring? No, advance past fast_forward? No, we want < 10 s!
    // Force snapshot path with a stale resume_seq? At epoch 2, ring starts at seq > 1000, so
    // `resume_seq: Some(0)` is strictly below `ring_first_seq()` and ALWAYS triggers snapshot!
    let o2 = room.handle(now, j2, hello("J2", Role::Player, None, Some(0)), [21; 16]);
    assert!(
        !o2.iter().any(|o| matches!(
            o,
            Out::Send(
                _,
                ServerMsg::Log {
                    entry: LogEntry::OpenStart { epoch: 3, .. },
                    ..
                }
            )
        )),
        "automatic epoch restart must obey 10 s cooldown"
    );
    assert!(o2.iter().any(
        |o| matches!(o, Out::Send(c, ServerMsg::Error { code: ErrorCode::RateLimited }) if *c == j2)
    ));
    assert!(o2.iter().any(|o| matches!(o, Out::Close(c) if *c == j2)));
    assert!(matches!(room.phase(), RoomPhase::Live { epoch: 2, .. }));
}

/// Regression (B3): `Ctl::SeatLeft` is NEVER dropped even when another connection fills all 6
/// `SeatJoined` slots in the same bundle window.
#[test]
fn seat_left_is_never_dropped_under_enter_leave_churn() {
    let mut room = empty_open_room();
    let (c1, c2, c3) = (ConnId(1), ConnId(2), ConnId(3));
    let _ = room.handle(0, c1, hello("A", Role::Player, None, None), [1; 16]);
    let _ = room.handle(0, c2, hello("B", Role::Player, None, None), [2; 16]);
    let _ = room.handle(0, c3, hello("W", Role::Player, None, None), [3; 16]);

    let mut all = Vec::new();
    all.extend(enter_seat_req(&mut room, 10, c2, 0)); // slot 0
    all.extend(room.tick(100));

    // c1 fills all 6 `SeatJoined` slots in one bundle window with 6 Enter/Leave pairs.
    for _ in 0..6 {
        all.extend(enter_seat_req(&mut room, 110, c1, 1));
        all.extend(room.handle(110, c1, ClientMsg::LeaveSeat(SeatId(1)), [0; 16]));
    }
    // A 7th EnterSeat in the same window IS rate-limited...
    let seventh_join = enter_seat_req(&mut room, 110, c1, 1);
    assert!(seventh_join.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Error { code: ErrorCode::RateLimited }) if *c == c1
    )));
    // ...but c2's LeaveSeat(0) MUST succeed and NEVER be dropped!
    let leave = room.handle(110, c2, ClientMsg::LeaveSeat(SeatId(0)), [0; 16]);
    assert!(
        !leave
            .iter()
            .any(|o| matches!(o, Out::Send(_, ServerMsg::Error { .. })))
    );
    all.extend(leave);
    all.extend(room.tick(200));
    all.extend(enter_seat_req(&mut room, 210, c2, 0));
    all.extend(room.tick(300));

    let mut seat0_events = Vec::new();
    for o in &all {
        if let Out::Send(
            c,
            ServerMsg::Log {
                entry: LogEntry::Bundle { ctl, .. },
                ..
            },
        ) = o
            && *c == c3
        {
            for k in ctl {
                match k {
                    Ctl::SeatJoined {
                        seat: SeatId(0), ..
                    } => seat0_events.push("joined"),
                    Ctl::SeatLeft(SeatId(0)) => seat0_events.push("left"),
                    _ => {}
                }
            }
        }
    }
    assert_eq!(
        seat0_events,
        vec!["joined", "left", "joined"],
        "seat 0 must show one SeatLeft(0) strictly between its two SeatJoined events"
    );
}

/// Regression (B4): In Live Trial, reconnecting with a departed seat's token closes older
/// connections holding that token and enforces the room connection cap.
#[test]
fn live_trial_departed_token_closes_older_conns_and_enforces_conn_cap() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 3_600_000;
    let mut room = RoomCore::new(cfg);
    let (c1, c2) = (ConnId(1), ConnId(2));
    let level = BlobHash(0x1122_3344);
    let mut live_cfg = MatchConfig::duel();
    live_cfg.mode = MatchMode::Live;

    let _ = room.handle(0, c1, hello("Ada", Role::Player, None, None), [1; 16]);
    let w2 = room.handle(5, c2, hello("Bo", Role::Player, None, None), [2; 16]);
    let tok2 = w2
        .iter()
        .find_map(|o| match o {
            Out::Send(c, ServerMsg::Welcome { token, .. }) if *c == c2 => token.clone(),
            _ => None,
        })
        .unwrap();
    let _ = room.handle(
        10,
        c1,
        ClientMsg::Lobby(LobbyOp::SetConfig(live_cfg)),
        [3; 16],
    );
    let _ = room.handle(15, c1, ClientMsg::Lobby(LobbyOp::SetLevel(level)), [5; 16]);
    let _ = room.handle(20, c1, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [6; 16]);
    let _ = room.handle(25, c2, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [7; 16]);
    let _ = room.handle(30, c1, ClientMsg::Lobby(LobbyOp::SetReady(true)), [8; 16]);
    let _ = room.handle(35, c2, ClientMsg::Lobby(LobbyOp::SetReady(true)), [9; 16]);
    let _ = room.handle(100, c1, ClientMsg::Lobby(LobbyOp::Start), [10; 16]);

    // Bo drops and stays away past the 120 s away grace so seat 1 is `out == true`.
    let _ = room.closed(200, c2);
    let mut now = 200u64;
    while now < 125_000 {
        now += 1_000;
        let _ = room.handle(now, c1, ClientMsg::Ping, [0; 16]);
        let _ = room.tick(now);
    }

    let mut welcomed = 0usize;
    let mut closed = 0usize;
    for k in 0..200u16 {
        let c = ConnId(100 + k);
        let o = room.handle(
            now,
            c,
            hello("Bo", Role::Player, Some(tok2.clone()), Some(u32::MAX - 1)),
            [11; 16],
        );
        if o.iter()
            .any(|x| matches!(x, Out::Send(t, ServerMsg::Welcome { .. }) if *t == c))
        {
            welcomed += 1;
        }
        closed += o.iter().filter(|x| matches!(x, Out::Close(_))).count();
    }
    assert_eq!(welcomed, 200);
    assert_eq!(closed, 199, "every superseded token conn must be closed");

    let outs = room.tick(now + 40);
    let fanout = outs
        .iter()
        .filter(|o| matches!(o, Out::Send(_, ServerMsg::Log { .. })))
        .count();
    assert_eq!(fanout, 2, "only c1 and the latest Bo conn should remain");
}

/// Regression (B5): Fresh join and resume bursts are paged to <= `LIVE_REPLAY_PAGE_ENTRIES` per
/// pump so they never overflow the relay's 256-frame socket queue, and subsequent ticks deliver
/// the complete tail in strict `Seq` order with zero gaps.
#[test]
fn live_hello_and_resume_bursts_are_paged_within_socket_queue_cap() {
    for (label, at_ms, resume) in [
        ("fresh join at 10 s", 10_000u64, None),
        ("fresh join at 29 s", 29_000, None),
        ("resume after missing 20 s", 60_000, Some(40u32 * 30)),
        ("resume from ring start at 170 s", 170_000, Some(1u32)),
    ] {
        let mut room = empty_open_room();
        let c1 = ConnId(1);
        let _ = room.handle(0, c1, hello("Host", Role::Player, None, None), [1; 16]);
        let _ = enter_seat_req(&mut room, 5, c1, 0);
        let mut now = 0u64;
        while now < at_ms {
            now += 500;
            let _ = room.tick(now);
        }
        let j = ConnId(2);
        let outs = room.handle(now, j, hello("J", Role::Player, None, resume), [2; 16]);
        let to_j = outs
            .iter()
            .filter(|o| matches!(o, Out::Send(c, _) if *c == j))
            .count();
        assert!(
            to_j <= LIVE_REPLAY_PAGE_ENTRIES + 8,
            "{label}: Hello burst {to_j} exceeded page cap"
        );
        // Pump remaining pages via `tick` (at the same `now` so no new bundles close while
        // checking the exact sequence continuity) and verify dense Seq delivery!
        let mut seqs: Vec<u32> = outs
            .iter()
            .filter_map(|o| match o {
                Out::Send(c, ServerMsg::Log { seq, .. }) if *c == j => Some(*seq),
                _ => None,
            })
            .collect();
        for _ in 0..200 {
            let page = room.tick(now);
            let page_logs: Vec<u32> = page
                .iter()
                .filter_map(|o| match o {
                    Out::Send(c, ServerMsg::Log { seq, .. }) if *c == j => Some(*seq),
                    _ => None,
                })
                .collect();
            assert!(
                page_logs.len() <= LIVE_REPLAY_PAGE_ENTRIES,
                "{label}: tick page {} exceeded cap",
                page_logs.len()
            );
            if page_logs.is_empty() {
                break;
            }
            seqs.extend(page_logs);
        }
        let expected_start = resume.map_or(0, |s| s + 1);
        assert_eq!(seqs.first().copied(), Some(expected_start), "{label}");
        for w in seqs.windows(2) {
            assert_eq!(w[1], w[0] + 1, "{label}: gap in paged seqs");
        }
        // Once caught up, the next live bundle broadcasts directly to `j`.
        let next_outs = room.tick(now + 40);
        assert!(
            next_outs
                .iter()
                .any(|o| matches!(o, Out::Send(c, ServerMsg::Log { .. }) if *c == j)),
            "{label}: joiner must receive live broadcasts once caught up"
        );
    }
}

/// Regression (M1): Away-grace evicts unowned seats in an open session both after `new_open_session`
/// and after a drain handoff (`export` -> `import`) so un-reconnected owners never leave ghost seats.
#[test]
fn open_session_away_grace_evicts_unowned_seats_after_handoff_and_new_open_session() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 600_000;
    cfg.away_grace_ms = 5_000;
    let level_bytes = vec![1u8; 16];
    let level = BlobHash::of(&level_bytes);
    let start = MatchStart {
        seed: 5,
        config: sandbox_cfg(),
        level,
        seats: vec![seat_start(0, "Ghost")],
    };
    let mut room = RoomCore::new_open_session(cfg.clone(), start, vec![(level, level_bytes)], 0);
    let observer = ConnId(1);
    let _ = room.handle(0, observer, hello("Obs", Role::Player, None, None), [1; 16]);

    // Unowned initial seat 0 is evicted once away_grace_ms (5 s) elapses.
    let _ = room.tick(4_900);
    assert!(!room.lobby().seats.is_empty());
    let evict_outs = room.tick(5_100);
    assert!(evict_outs.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Log { entry: LogEntry::Bundle { ctl, .. }, .. })
            if *c == observer && ctl.contains(&Ctl::SeatLeft(SeatId(0)))
    )));

    // Now seat 2 players, export -> import (drain handoff), reconnect only player 1 -> player 2's
    // orphaned seat is evicted after away_grace_ms while player 1 keeps their seat!
    let p2 = ConnId(2);
    let _ = room.handle(5_200, p2, hello("P2", Role::Player, None, None), [2; 16]);
    for _ in 0..4 {
        let _ = room.tick(5_200);
    }
    let _ = enter_seat_req(&mut room, 5_210, observer, 0);
    let _ = enter_seat_req(&mut room, 5_220, p2, 1);
    let tok1 = room.lobby();
    assert_eq!(tok1.seats[0].owner, Some(observer));
    assert_eq!(tok1.seats[1].owner, Some(p2));

    let exported = room.export(5_300);
    let mut imported = RoomCore::import(cfg, &exported, 6_000).expect("import open session");
    // Reconnect only observer (using original token [1; 16]); p2 never returns.
    let _ = imported.handle(
        6_100,
        ConnId(10),
        hello("Obs", Role::Player, Some(proto::SeatToken([1; 16])), None),
        [3; 16],
    );
    for _ in 0..4 {
        let _ = imported.tick(6_100);
    }
    assert_eq!(imported.lobby().seats[0].owner, Some(ConnId(10)));
    assert_eq!(imported.lobby().seats[1].owner, None);

    let after_grace = imported.tick(11_100);
    assert!(after_grace.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Log { entry: LogEntry::Bundle { ctl, .. }, .. })
            if *c == ConnId(10) && ctl.contains(&Ctl::SeatLeft(SeatId(1)))
    )));
    // Observer still owns seat 0; seat 1 is now vacated and reusable!
    assert_eq!(imported.lobby().seats[0].owner, Some(ConnId(10)));
    assert_eq!(imported.lobby().seats[1].owner, None);
}

/// Regression (M2): In an open session, a hash split with no majority restarts the epoch under the
/// 10 s cooldown instead of wedging in `RoomPhase::Desynced` (`hub-spec.md` §5.2).
#[test]
fn open_session_hash_split_restarts_epoch_under_10s_cooldown() {
    let mut room = empty_open_room();
    let (c1, c2) = (ConnId(1), ConnId(2));
    let _ = room.handle(0, c1, hello("A", Role::Player, None, None), [1; 16]);
    let _ = room.handle(0, c2, hello("B", Role::Player, None, None), [2; 16]);
    let _ = enter_seat_req(&mut room, 5, c1, 0);
    let _ = enter_seat_req(&mut room, 5, c2, 1);

    let _ = room.tick(2_100);
    let _ = room.handle(
        2_110,
        c1,
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 0xAAA,
            ended: false,
            outcome: None,
            tally: None,
        }),
        [0; 16],
    );
    let split1 = room.handle(
        2_120,
        c2,
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 0xBBB,
            ended: false,
            outcome: None,
            tally: None,
        }),
        [0; 16],
    );
    assert!(split1.iter().any(|o| matches!(
        o,
        Out::Send(
            _,
            ServerMsg::Log {
                entry: LogEntry::OpenStart { epoch: 2, .. },
                ..
            }
        )
    )));
    assert!(matches!(room.phase(), RoomPhase::Live { epoch: 2, .. }));

    // A second hash split 2.1 s later (< 10 s cooldown) must NOT restart immediately AND must NOT
    // wedge in `Desynced`; once the 10 s cooldown elapses, the room automatically restarts to epoch 3!
    let _ = room.tick(4_300);
    let _ = room.handle(
        4_310,
        c1,
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 0xCCC,
            ended: false,
            outcome: None,
            tally: None,
        }),
        [0; 16],
    );
    let split2 = room.handle(
        4_320,
        c2,
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 0xDDD,
            ended: false,
            outcome: None,
            tally: None,
        }),
        [0; 16],
    );
    assert!(!split2.iter().any(|o| matches!(
        o,
        Out::Send(
            _,
            ServerMsg::Log {
                entry: LogEntry::OpenStart { epoch: 3, .. },
                ..
            }
        )
    )));
    assert!(matches!(room.phase(), RoomPhase::Live { epoch: 2, .. }));

    // Once >= 10 s past t=2_120, tick automatically restarts epoch -> epoch 3.
    let deferred = room.tick(12_200);
    assert!(deferred.iter().any(|o| matches!(
        o,
        Out::Send(
            _,
            ServerMsg::Log {
                entry: LogEntry::OpenStart { epoch: 3, .. },
                ..
            }
        )
    )));
    assert!(matches!(room.phase(), RoomPhase::Live { epoch: 3, .. }));
}

/// Regression (M3 + frame size invariant): Worst-case valid `Bundle` (6 leaves + 6 joins + 12
/// stroke casts) and worst-case `OpenStart` fit inside `MAX_MSG` (4 KiB), and lobby `SetSpellbook`
/// rejects oversized books that would push `Start`/`OpenStart` over `MAX_MSG`.
#[test]
fn lobby_set_spellbook_rejects_oversized_book_and_worst_bundle_fits_max_msg() {
    let mut b = default_book(&"x".repeat(64));
    let big = SpellRef(vec![
        ModuleRef {
            module: 255,
            material: Some(MatId(255)),
        };
        5
    ]);
    for s in b.spells.iter_mut() {
        *s = big.clone();
    }
    for s in b.ultimates.iter_mut() {
        *s = big.clone();
    }
    let start = SeatStart {
        team: TeamId(5),
        artificers: 1,
        spellbook: b.clone(),
        tombstone: TombstoneMask([0xFF; 21]),
        skin: Some(BlobHash(u128::MAX)),
    };
    let mut ctl = Vec::new();
    for i in 0..6u8 {
        ctl.push(Ctl::SeatLeft(SeatId(i)));
        ctl.push(Ctl::SeatJoined {
            seat: SeatId(i),
            start: Box::new(start.clone()),
            at: Some((65_535, 65_535)),
        });
    }
    let stroke = Stroke {
        n: 16,
        pts: [(65_535, 65_535); 16],
    };
    let t1 = TickInput {
        buttons: 0xFF,
        aim: 65_535,
        act: Some(Act::CastStroke { slot: 6, stroke }),
    };
    let t2 = TickInput { aim: 65_534, ..t1 };
    let inputs: Vec<Frames> = (0..6).map(|_| Frames::encode(&[t1, t2])).collect();
    let bundle_bytes = encode(&ServerMsg::Log {
        seq: u32::MAX,
        entry: LogEntry::Bundle {
            first_tick: u32::MAX - 1,
            ctl,
            inputs,
        },
    });
    assert!(bundle_bytes.len() <= MAX_MSG as usize);
    assert!(decode_server(&bundle_bytes).is_ok());

    let open_bytes = encode(&ServerMsg::Log {
        seq: 0,
        entry: LogEntry::OpenStart {
            epoch: 1,
            start: MatchStart {
                seed: u64::MAX,
                config: sandbox_cfg(),
                level: BlobHash(u128::MAX),
                seats: vec![start; 6],
            },
        },
    });
    assert!(open_bytes.len() <= MAX_MSG as usize);
    assert!(decode_server(&open_bytes).is_ok());

    // Lobby SetSpellbook must reject an oversized 3,950-byte book name before it can bloat Start.
    let mut room = RoomCore::new(RoomConfig::new(code(), RoomKind::Relay));
    let c1 = ConnId(1);
    let _ = room.handle(0, c1, hello("Host", Role::Player, None, None), [1; 16]);
    let huge = default_book(&"y".repeat(3_950));
    let set_frame = encode(&ClientMsg::Lobby(LobbyOp::SetSpellbook {
        seat: SeatId(0),
        spellbook: huge.clone(),
    }));
    assert!(decode_client(&set_frame).is_ok());
    let outs = room.handle(
        10,
        c1,
        ClientMsg::Lobby(LobbyOp::SetSpellbook {
            seat: SeatId(0),
            spellbook: huge,
        }),
        [2; 16],
    );
    assert!(outs.iter().any(|o| matches!(
        o,
        Out::Send(c, ServerMsg::Error { code: ErrorCode::Malformed }) if *c == c1
    )));
    assert!(room.lobby().seats[0].spellbook.is_none());
}

/// Regression (Quick Low): A connection ejected by `LiveHash` desync is NEVER eligible as a
/// snapshot donor even while still connected and visible.
#[test]
fn ejected_desynced_conn_is_never_picked_as_snapshot_donor() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 600_000;
    cfg.fast_forward_max_ticks = 60;
    let level_bytes = vec![1u8; 16];
    let level = BlobHash::of(&level_bytes);
    let start = MatchStart {
        seed: 5,
        config: sandbox_cfg(),
        level,
        seats: vec![],
    };
    let mut room = RoomCore::new_open_session(cfg, start, vec![(level, level_bytes)], 0);
    let (c1, c2, c3) = (ConnId(1), ConnId(2), ConnId(3));
    for (i, c) in [c1, c2, c3].into_iter().enumerate() {
        let _ = room.handle(
            0,
            c,
            hello("P", Role::Player, None, None),
            [i as u8 + 1; 16],
        );
        let _ = enter_seat_req(&mut room, 5, c, i as u8);
    }
    let _ = room.tick(2_100);
    // c2 and c3 agree; c1 (the admin!) dissents and is ejected.
    let _ = room.handle(
        2_110,
        c1,
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 0xBAD,
            ended: false,
            outcome: None,
            tally: None,
        }),
        [0; 16],
    );
    let _ = room.handle(
        2_115,
        c2,
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 0x600D,
            ended: false,
            outcome: None,
            tally: None,
        }),
        [0; 16],
    );
    let _ = room.handle(
        2_120,
        c3,
        ClientMsg::LiveHash(LiveHash {
            tick: 120,
            hash: 0x600D,
            ended: false,
            outcome: None,
            tally: None,
        }),
        [0; 16],
    );
    // Even if c2 & c3 hide their tabs so only ejected c1 is visible, c1 MUST NOT be picked!
    let _ = room.handle(2_130, c2, ClientMsg::TabHidden(true), [0; 16]);
    let _ = room.handle(2_130, c3, ClientMsg::TabHidden(true), [0; 16]);
    let j = ConnId(4);
    let outs = room.handle(2_140, j, hello("Join", Role::Player, None, None), [4; 16]);
    assert!(
        !outs
            .iter()
            .any(|o| matches!(o, Out::Send(c, ServerMsg::SnapshotWanted { .. }) if *c == c1)),
        "ejected desynced connection must NEVER be selected as a snapshot donor"
    );
}

/// Regression (R1): Two colluding seated voters cannot displace honest votes for the current
/// checkpoint by filling old checkpoint buckets — pending hash keys are strictly bounded to the
/// last 4 checkpoints (480 ticks) and strictly newer than the newest agreed checkpoint.
#[test]
fn two_colluding_voters_cannot_evict_honest_checkpoint_votes() {
    for attack in [false, true] {
        let mut room = empty_open_room();
        let honest = [ConnId(1), ConnId(2), ConnId(3), ConnId(4)];
        let bad = [ConnId(5), ConnId(6)];
        let spec = ConnId(9);
        for (i, c) in honest.iter().chain(bad.iter()).enumerate() {
            let _ = room.handle(
                0,
                *c,
                hello("P", Role::Player, None, None),
                [i as u8 + 1; 16],
            );
            let _ = enter_seat_req(&mut room, 5 + i as u64, *c, i as u8);
            let _ = room.tick(40 + 40 * i as u64);
        }
        let _ = room.handle(300, spec, hello("S", Role::Player, None, None), [9; 16]);
        // Run to tick ~2400 (40 s) with nobody voting, so old checkpoints have no agreed hash.
        let mut now = 300u64;
        while now < 40_100 {
            now += 500;
            let _ = room.tick(now);
        }
        let RoomPhase::Live { tick, .. } = room.phase() else {
            panic!("expected live phase");
        };
        let c = (tick / LIVE_HASH_INTERVAL_TICKS) * LIVE_HASH_INTERVAL_TICKS;
        let mut all = Vec::new();
        let vote = |room: &mut RoomCore, conn: ConnId, tick: u32, hash: u64, all: &mut Vec<Out>| {
            all.extend(room.handle(
                now,
                conn,
                ClientMsg::LiveHash(LiveHash {
                    tick,
                    hash,
                    ended: false,
                    outcome: None,
                    tally: None,
                }),
                [0; 16],
            ));
        };
        if attack {
            for k in 1..=7u32 {
                for b in bad {
                    vote(&mut room, b, LIVE_HASH_INTERVAL_TICKS * k, 7, &mut all);
                }
            }
        }
        let w = LIVE_HASH_INTERVAL_TICKS * 8;
        for h in honest {
            vote(&mut room, h, c, 42, &mut all);
            if attack {
                vote(&mut room, bad[0], w, 7, &mut all);
            }
        }
        // A unseated with a wrong hash for `c` is ejected ONLY if the room agreed on a hash.
        vote(&mut room, spec, c, 43, &mut all);
        let agreed = all
            .iter()
            .any(|o| matches!(o, Out::Send(x, ServerMsg::Desync { .. }) if *x == spec));
        assert!(
            agreed,
            "attack={attack}: checkpoint {c} (room tick {tick}) must reach an agreed hash"
        );
    }
}

/// Regression (R2): An innocent joiner waiting in `waiting_snapshot` while another joiner rejects
/// is NEVER merged into the rejecter's failed-donor batch or closed with it; only the rejecter is
/// closed and a fresh donor request is issued for the innocent waiting joiner.
#[test]
fn reject_failover_closes_only_rejecter_and_serves_innocent_waiting_joiner() {
    let mut room = empty_open_room();
    let d = ConnId(1);
    let _ = room.handle(0, d, hello("Host", Role::Player, None, None), [1; 16]);
    let _ = enter_seat_req(&mut room, 5, d, 0);
    let mut now = 0u64;
    while now < 40_000 {
        now += 500;
        let _ = room.tick(now);
    }
    let a = ConnId(10);
    let j = ConnId(11);
    let o = room.handle(now, a, hello("A", Role::Player, None, None), [9; 16]);
    let (tid, t) = o
        .iter()
        .find_map(|x| match x {
            Out::Send(_, ServerMsg::SnapshotWanted { transfer_id, tick }) => {
                Some((*transfer_id, *tick))
            }
            _ => None,
        })
        .expect("wanted");
    // Run past target tick; donor begins streaming (1 of 2 chunks sent).
    while now < 43_000 {
        now += 100;
        let _ = room.tick(now);
    }
    let _ = room.handle(
        now,
        d,
        ClientMsg::SnapshotBegin {
            transfer_id: tid,
            tick: t,
            total_len: 100,
            hash: BlobHash(1),
        },
        [0; 16],
    );
    let _ = room.handle(
        now,
        d,
        ClientMsg::SnapshotChunk {
            transfer_id: tid,
            offset: 0,
            bytes: vec![1; 50],
        },
        [0; 16],
    );
    // Innocent player arrives mid-stream and waits for the next transfer.
    let oj = room.handle(now + 1, j, hello("J", Role::Player, None, None), [8; 16]);
    assert!(oj.iter().any(|x| matches!(
        x,
        Out::Send(c, ServerMsg::SnapshotPending { .. }) if *c == j
    )));
    // Spectator rejects -> ONLY connection 10 (the rejecter) is closed, and a fresh donor request
    // is immediately issued to `d` for innocent waiting joiner 11!
    let r = room.handle(
        now + 2,
        a,
        ClientMsg::SnapshotReject { transfer_id: tid },
        [0; 16],
    );
    let closed: Vec<u16> = r
        .iter()
        .filter_map(|x| match x {
            Out::Close(c) => Some(c.0),
            _ => None,
        })
        .collect();
    assert_eq!(closed, vec![10], "only the rejecter must be closed");
    assert!(
        r.iter()
            .any(|x| matches!(x, Out::Send(c, ServerMsg::SnapshotWanted { .. }) if *c == d)),
        "innocent waiting joiner must get a fresh SnapshotWanted to honest donor"
    );
    assert!(
        r.iter()
            .any(|x| matches!(x, Out::Send(c, ServerMsg::SnapshotPending { .. }) if *c == j)),
        "innocent waiting joiner must receive fresh SnapshotPending"
    );
    assert!(matches!(room.phase(), RoomPhase::Live { epoch: 1, .. }));
}

/// Regression (L1): A known-token reconnect rejected by `MAX_ROOM_CONNS` (e.g. post-handoff when
/// other connections filled the room first) must NOT mutate `seat.owner` to the refused conn.
#[test]
fn known_token_reconnect_refused_by_conn_cap_leaves_seat_owner_unchanged() {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 600_000;
    cfg.away_grace_ms = 600_000;
    let level_bytes = vec![1u8; 16];
    let level = BlobHash::of(&level_bytes);
    let start = MatchStart {
        seed: 5,
        config: sandbox_cfg(),
        level,
        seats: vec![],
    };
    let mut room = RoomCore::new_open_session(cfg.clone(), start, vec![(level, level_bytes)], 0);
    let orig = ConnId(1);
    let _ = room.handle(0, orig, hello("Orig", Role::Player, None, None), [1; 16]);
    let _ = enter_seat_req(&mut room, 5, orig, 0);
    assert_eq!(room.lobby().seats[0].owner, Some(orig));

    // Export -> import leaves seat 0 unowned with token `[1; 16]`.
    let exported = room.export(50);
    let mut imported = RoomCore::import(cfg, &exported, 100).expect("import");
    assert_eq!(imported.lobby().seats[0].owner, None);

    // Fill all MAX_ROOM_CONNS (6 + 8 = 14) slots with fresh open-session connections.
    for k in 0..14u16 {
        let c = ConnId(100 + k);
        let o = imported.handle(
            110,
            c,
            hello("Filler", Role::Player, None, None),
            [50 + k as u8; 16],
        );
        assert!(
            o.iter()
                .any(|x| matches!(x, Out::Send(to, ServerMsg::Welcome { .. }) if *to == c))
        );
    }

    // Known-token reconnect for seat 0 is refused with RoomFull -> seat 0 owner MUST remain None!
    let refused = ConnId(500);
    let outs = imported.handle(
        120,
        refused,
        hello("Orig", Role::Player, Some(proto::SeatToken([1; 16])), None),
        [99; 16],
    );
    assert!(outs.iter().any(|x| matches!(
        x,
        Out::Send(c, ServerMsg::Error { code: ErrorCode::RoomFull }) if *c == refused
    )));
    assert!(
        outs.iter()
            .any(|x| matches!(x, Out::Close(c) if *c == refused))
    );
    assert_eq!(
        imported.lobby().seats[0].owner,
        None,
        "refused known-token reconnect must never leave seat owned by a closed conn"
    );
}

/// Standard room timings, including the 30 s fast-forward cutoff, vote interval
/// and donor timeout. Leave at least one connection as a possible unseated donor.
fn scheduled_open_snapshot(voters: u8) -> (RoomCore, u32, u32) {
    let level = vec![3; 8];
    let start = MatchStart {
        seed: 19,
        config: sandbox_cfg(),
        level: BlobHash::of(&level),
        seats: vec![],
    };
    let mut room = RoomCore::new_open_session(
        RoomConfig::new(code(), RoomKind::Relay),
        start.clone(),
        vec![(start.level, level)],
        0,
    );
    for i in 1..=voters.max(1) {
        let c = ConnId(u16::from(i));
        let role = Role::Player;
        room.handle(0, c, hello("Donor", role, None, None), [i; 16]);
        if voters > 0 {
            let _ = enter_seat_req(&mut room, 0, c, i - 1);
        }
    }
    for now in (1000..=30_000).step_by(1000) {
        for i in 1..=voters.max(1) {
            room.handle(now, ConnId(u16::from(i)), ClientMsg::Ping, [0; 16]);
        }
        room.tick(now);
    }
    let outs = room.handle(
        30_000,
        ConnId(9),
        hello("Guest", Role::Player, None, None),
        [9; 16],
    );
    let (id, tick) = outs
        .iter()
        .find_map(|o| match o {
            Out::Send(ConnId(1), ServerMsg::SnapshotWanted { transfer_id, tick }) => {
                Some((*transfer_id, *tick))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(tick, 1920);
    (room, id, tick)
}

fn begin(id: u32, tick: u32) -> ClientMsg {
    ClientMsg::SnapshotBegin {
        transfer_id: id,
        tick,
        total_len: 1,
        hash: BlobHash::of(&[7]),
    }
}

fn checkpoint(tick: u32, hash: u64) -> ClientMsg {
    ClientMsg::LiveHash(LiveHash {
        tick,
        hash,
        ended: false,
        outcome: None,
        tally: None,
    })
}

#[test]
fn open_session_rejects_future_and_uncorroborated_headers_before_forwarding() {
    for (voters, now) in [(1, 31_900), (2, 32_000)] {
        let (mut room, id, tick) = scheduled_open_snapshot(voters);
        room.tick(now);
        let votes = room.handle(now, ConnId(1), checkpoint(tick, 22), [0; 16]);
        assert!(
            !votes
                .iter()
                .any(|o| matches!(o, Out::Send(_, ServerMsg::SnapshotWanted { .. })))
        );
        let outputs = room.handle(now, ConnId(1), begin(id, tick), [0; 16]);
        assert!(outputs.contains(&Out::Send(
            ConnId(1),
            ServerMsg::Error {
                code: ErrorCode::Malformed
            }
        )));
        assert!(outputs.contains(&Out::Send(
            ConnId(9),
            ServerMsg::SnapshotAbort { transfer_id: id }
        )));
        assert!(
            !outputs
                .iter()
                .any(|o| matches!(o, Out::Send(_, ServerMsg::SnapshotBegin { .. })))
        );
        if voters == 2 {
            assert!(outputs.iter().any(|o| matches!(o, Out::Send(ConnId(2), ServerMsg::SnapshotWanted { transfer_id, .. }) if *transfer_id != id)));
        }
    }
}

#[test]
fn slow_voter_releases_the_exact_capture_once_then_guest_gets_its_agreed_hash_and_tail() {
    let (mut room, id, tick) = scheduled_open_snapshot(2);
    room.tick(32_000);
    let wanted = Out::Send(
        ConnId(1),
        ServerMsg::SnapshotWanted {
            transfer_id: id,
            tick,
        },
    );
    assert!(
        !room
            .handle(32_000, ConnId(1), checkpoint(tick, 99), [0; 16])
            .contains(&wanted)
    );
    let wait = room.tick(33_000);
    assert!(!wait.contains(&wanted));
    let premature = enter_seat_req(&mut room, 33_001, ConnId(9), 2);
    assert!(premature.contains(&Out::Send(
        ConnId(9),
        ServerMsg::Error {
            code: ErrorCode::CannotStart
        }
    )));
    assert!(
        room.handle(33_002, ConnId(2), checkpoint(tick, 99), [0; 16])
            .contains(&wanted)
    );
    assert!(
        !room
            .handle(33_003, ConnId(2), checkpoint(tick, 99), [0; 16])
            .contains(&wanted)
    );
    let out = room.handle(33_004, ConnId(1), begin(id, tick), [0; 16]);
    let tail = out
        .iter()
        .find_map(|o| match o {
            Out::Send(
                ConnId(9),
                ServerMsg::SnapshotBegin {
                    transfer_id,
                    tick: actual,
                    state_hash: Some(99),
                    tail_from_seq,
                    ..
                },
            ) if (*transfer_id, *actual) == (id, tick) => Some(*tail_from_seq),
            _ => None,
        })
        .expect("approved snapshot header");
    let out = room.handle(
        33_005,
        ConnId(1),
        ClientMsg::SnapshotChunk {
            transfer_id: id,
            offset: 0,
            bytes: vec![7],
        },
        [0; 16],
    );
    let first = out.iter().find_map(|o| match o {
        Out::Send(
            ConnId(9),
            ServerMsg::Log {
                seq,
                entry: LogEntry::Bundle { first_tick, .. },
            },
        ) => Some((*seq, *first_tick)),
        _ => None,
    });
    assert_eq!(first, Some((tail, tick)));
}

#[test]
fn single_or_unseated_donor_can_still_serve_without_a_vote_at_the_exact_tick() {
    for voters in [0, 1] {
        let (mut room, id, tick) = scheduled_open_snapshot(voters);
        room.tick(32_000);
        let out = room.handle(32_000, ConnId(1), begin(id, tick), [0; 16]);
        assert!(out.iter().any(|o| matches!(o, Out::Send(ConnId(9),
            ServerMsg::SnapshotBegin { state_hash: None, tick: at, .. }) if *at == tick)));
    }
}

#[test]
fn vote_timeout_loss_and_split_abandon_the_old_transfer_without_releasing_it() {
    for case in ["timeout", "loss", "split", "dissent"] {
        let (mut room, id, tick) = scheduled_open_snapshot(if case == "dissent" { 3 } else { 2 });
        room.tick(32_000);
        room.handle(32_000, ConnId(1), checkpoint(tick, 42), [0; 16]);
        let out = match case {
            "timeout" => room.tick(35_001),
            "loss" => room.closed(32_050, ConnId(1)),
            "split" => room.handle(32_050, ConnId(2), checkpoint(tick, 43), [0; 16]),
            _ => {
                room.handle(32_040, ConnId(2), checkpoint(tick, 43), [0; 16]);
                room.handle(32_050, ConnId(3), checkpoint(tick, 43), [0; 16])
            }
        };
        assert!(!out.contains(&Out::Send(
            ConnId(1),
            ServerMsg::SnapshotWanted {
                transfer_id: id,
                tick
            }
        )));
        assert!(
            out.contains(&Out::Send(
                ConnId(9),
                ServerMsg::SnapshotAbort { transfer_id: id }
            )),
            "{case}"
        );
        if case == "split" {
            assert!(out.iter().any(|o| matches!(
                o,
                Out::Send(
                    ConnId(9),
                    ServerMsg::Log {
                        entry: LogEntry::OpenStart { epoch: 2, .. },
                        ..
                    }
                )
            )));
        } else {
            let replacements: Vec<_> = out
                .iter()
                .filter_map(|o| match o {
                    Out::Send(c, ServerMsg::SnapshotWanted { transfer_id, .. })
                        if *transfer_id != id =>
                    {
                        Some(*c)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(replacements, vec![ConnId(2)], "{case}");
        }
    }
}

fn ordering_driver(open: bool) -> Lockstep<FakeSim> {
    let mut config = sandbox_cfg();
    if !open {
        config.mode = MatchMode::Live;
    }
    let start = MatchStart {
        seed: 9,
        config,
        level: BlobHash(5),
        seats: vec![seat_start(0, "Host"), seat_start(1, "Peer")],
    };
    let mut world = FakeSim::from_start(
        &start,
        FakeRules {
            turn_limit: 1000,
            ..FakeRules::default()
        },
    );
    if open {
        world.enable_open_sandbox();
    }
    Lockstep::new(world, 0, vec![SeatId(0)])
}

fn ordered_bundle(first_tick: u32) -> LogEntry {
    LogEntry::Bundle {
        first_tick,
        ctl: vec![],
        inputs: vec![Frames::encode(&[TickInput::default(); BUNDLE_TICKS as usize]); 2],
    }
}

#[test]
fn snapshot_tick_checks_survive_duplicate_logs_partial_bundle_and_compaction() {
    let mut donor = ordering_driver(true);
    let mut events = vec![];
    for seq in 1..=60 {
        donor
            .on_log(seq, ordered_bundle((seq - 1) * BUNDLE_TICKS))
            .unwrap();
    }
    assert_eq!(donor.advance(120, &mut events), 120);
    let mut guest = Lockstep::from_snapshot(donor.sim().clone(), 901, vec![]);
    for tick in [118, 122] {
        assert_eq!(
            guest.on_log(901, ordered_bundle(tick)),
            Err(proto::LockstepError::BundleTick {
                expected: 120,
                got: tick
            })
        );
        assert_eq!(guest.next_seq(), 901);
        assert_eq!(guest.sim().tick_count(), 120);
    }
    guest.on_log(901, ordered_bundle(120)).unwrap();
    guest.on_log(901, ordered_bundle(120)).unwrap();
    assert_eq!(guest.advance(1, &mut events), 1);
    for k in 1..=256 {
        guest
            .on_log(901 + k, ordered_bundle(120 + k * BUNDLE_TICKS))
            .unwrap();
    }
    assert_eq!(guest.advance(511, &mut events), 511);
    assert_eq!(guest.log().len(), 1);
    assert_eq!(guest.sim().tick_count(), 632);
    assert_eq!(
        guest.on_log(1158, ordered_bundle(632)),
        Err(proto::LockstepError::BundleTick {
            expected: 634,
            got: 632
        })
    );
    guest.on_log(1158, ordered_bundle(634)).unwrap();
    assert_eq!(guest.advance(10, &mut events), 4);
    assert_eq!(guest.sim().tick_count(), 636);
}

#[test]
fn released_open_history_covers_the_ring_and_live_trial_keeps_the_full_trail() {
    let keep = proto::lockstep::OPEN_HASH_HISTORY;
    assert!(keep >= (LIVE_LOG_RING_TICKS / LIVE_HASH_INTERVAL_TICKS) as usize + 2);
    for open in [true, false] {
        let mut ls = ordering_driver(open);
        let mut events = vec![];
        let mut sent = vec![];
        let mut sequence = 0;
        for _ in 0..(keep + 10) {
            for _ in 0..(LIVE_HASH_INTERVAL_TICKS / BUNDLE_TICKS) {
                ls.on_log(sequence + 1, ordered_bundle(sequence * BUNDLE_TICKS))
                    .unwrap();
                sequence += 1;
            }
            assert_eq!(ls.advance(256, &mut events), LIVE_HASH_INTERVAL_TICKS);
            let mut out = vec![];
            ls.drain_outgoing(&mut out);
            assert_eq!(out.len(), 1);
            let ClientMsg::LiveHash(hash) = out[0] else {
                panic!("expected live checkpoint")
            };
            assert_eq!(hash.tick, sequence * BUNDLE_TICKS);
            sent.push(hash);
        }
        let retained = if open { &sent[10..] } else { &sent[..] };
        assert_eq!(ls.live_hash_trail(), retained);
        ls.resync();
        let mut resent = vec![];
        ls.drain_outgoing(&mut resent);
        assert_eq!(
            resent,
            sent[sent.len() - 2..]
                .iter()
                .copied()
                .map(ClientMsg::LiveHash)
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn connection_scoped_capture_is_forgotten_before_reusing_the_transfer_id() {
    let mut ls = ordering_driver(true);
    let mut events = vec![];
    ls.request_donation(1, 2);
    ls.resync();
    ls.on_log(1, ordered_bundle(0)).unwrap();
    ls.advance(2, &mut events);
    assert!(ls.take_ready_donation().is_none());
    ls.request_donation(1, 4);
    ls.on_log(2, ordered_bundle(2)).unwrap();
    ls.advance(2, &mut events);
    ls.resync();
    assert!(ls.take_ready_donation().is_none());
    ls.request_donation(1, 6);
    ls.on_log(3, ordered_bundle(4)).unwrap();
    ls.advance(2, &mut events);
    let (id, tick, world) = ls.take_ready_donation().unwrap();
    assert_eq!((id, tick, world.tick_count()), (1, 6, 6));
}

/// Verify the frame count *and* reassembly order. A byte cap alone allows more
/// tiny outfits than a bounded socket queue can hold.
fn assert_open_welcome(out: &[Out], guest: ConnId, map: &[u8], art: &[BlobHash], snapshot: bool) {
    let frames: Vec<_> = out
        .iter()
        .filter_map(|o| match o {
            Out::Send(to, msg) if *to == guest => Some(msg),
            _ => None,
        })
        .collect();
    assert!(matches!(frames[0], ServerMsg::Welcome { .. }));
    assert!(
        frames.len() <= 1 + LIVE_REPLAY_PAGE_ENTRIES,
        "queued {} frames",
        frames.len()
    );
    let mut received = vec![];
    let mut skins = vec![];
    let level = BlobHash::of(map);
    let mut began_replay = false;
    let mut pending = false;
    for frame in &frames[1..] {
        match frame {
            ServerMsg::Blob {
                hash,
                offset,
                bytes,
            } => {
                assert!(!began_replay);
                if *hash == level {
                    assert!(skins.is_empty());
                    assert_eq!(*offset as usize, received.len());
                    received.extend_from_slice(bytes);
                } else {
                    assert_eq!(received.len(), map.len());
                    assert_eq!(*offset, 0);
                    assert_eq!(BlobHash::of(bytes), *hash);
                    skins.push(*hash);
                }
            }
            ServerMsg::Log { .. } => began_replay = true,
            ServerMsg::SnapshotPending { .. } => {
                began_replay = true;
                pending = true;
            }
            _ => panic!("unexpected welcome frame"),
        }
    }
    assert_eq!(received, map);
    assert_eq!(skins, art);
    assert_eq!(pending, snapshot);
}

#[test]
fn six_changing_outfits_share_only_active_blobs_on_log_resume_and_snapshot_joins() {
    let map = vec![0x6d; proto::room::MAX_BLOB_BYTES];
    let level = BlobHash::of(&map);
    let mut room = RoomCore::new_open_session(
        RoomConfig::new(code(), RoomKind::Relay),
        MatchStart {
            level,
            config: sandbox_cfg(),
            seats: vec![],
            seed: 13,
        },
        vec![(level, map.clone())],
        0,
    );
    let mut current = vec![BlobHash(0); usize::from(proto::MAX_SEATS)];
    let equip = |i: u8, skin| ClientMsg::EnterSeat {
        start: Box::new(SeatStart {
            skin: Some(skin),
            ..seat_start(i, "Book")
        }),
        at: None,
    };
    let mut now = 0;
    let mut first = None;
    // At 30 messages/second per player these updates stay within ordinary limits.
    // 60 changes x 6 players would exceed the 256-frame socket queue on a fresh join.
    for round in 0..60u8 {
        for i in 0..proto::MAX_SEATS {
            let c = ConnId(u16::from(i) + 1);
            if round == 0 {
                room.handle(
                    now,
                    c,
                    hello("Player", Role::Player, None, None),
                    [i + 1; 16],
                );
            } else {
                room.handle(now, c, ClientMsg::LeaveSeat(SeatId(i)), [0; 16]);
            }
            let mut bytes = vec![i; 600];
            bytes[0] = round;
            let hash = BlobHash::of(&bytes);
            first.get_or_insert(hash);
            current[usize::from(i)] = hash;
            let upload = room.handle(
                now,
                c,
                ClientMsg::Blob {
                    hash,
                    offset: 0,
                    bytes,
                },
                [0; 16],
            );
            assert!(
                upload.is_empty(),
                "unannounced art must stay local to the sender"
            );
            let joined = room.handle(now, c, equip(i, hash), [0; 16]);
            assert!(
                !joined
                    .iter()
                    .any(|o| matches!(o, Out::Send(_, ServerMsg::Error { .. })))
            );
            assert_eq!(room.lobby().seats[usize::from(i)].skin, Some(hash));
        }
        now += 100;
        room.tick(now);
    }

    let watch = ConnId(10);
    let welcome = room.handle(
        now,
        watch,
        hello("Watcher", Role::Player, None, None),
        [10; 16],
    );
    assert_open_welcome(&welcome, watch, &map, &current, false);

    // No duplicate upload: both players reference an old skin the watcher has never had.
    let old = first.unwrap();
    for i in 0..2u8 {
        let c = ConnId(u16::from(i) + 1);
        room.handle(now, c, ClientMsg::LeaveSeat(SeatId(i)), [0; 16]);
        let change = room.handle(now, c, equip(i, old), [0; 16]);
        let art = change
            .iter()
            .position(|o| {
                matches!(o,
                    Out::Send(to, ServerMsg::Blob { hash, .. }) if *to == watch && *hash == old
                )
            })
            .unwrap();
        let seat = change
            .iter()
            .position(|o| {
                matches!(o,
                    Out::Send(to, ServerMsg::LobbyState(_)) if *to == watch
                )
            })
            .unwrap();
        assert!(art < seat);
    }
    current[0] = old;
    current.remove(1); // Only one copy of the shared artwork is needed.
    let resume = room.handle(
        now,
        ConnId(11),
        hello("Resume", Role::Player, None, Some(175)),
        [11; 16],
    );
    assert_open_welcome(&resume, ConnId(11), &map, &current, false);

    while now < 30_000 {
        now += 1000;
        for i in 1..=6 {
            room.handle(now, ConnId(i), ClientMsg::Ping, [0; 16]);
        }
        room.tick(now);
    }
    let late = room.handle(
        now,
        ConnId(12),
        hello("Late", Role::Player, None, None),
        [12; 16],
    );
    assert_open_welcome(&late, ConnId(12), &map, &current, true);
}

#[test]
fn fresh_and_impossible_future_cursors_replay_the_current_open_epoch_from_its_real_start() {
    let mut room = empty_open_room();
    let host = ConnId(1);
    room.handle(0, host, hello("Host", Role::Player, None, None), [1; 16]);
    enter_seat_req(&mut room, 1, host, 0);
    room.tick(1_000);
    let reset = room.handle(1_001, host, ClientMsg::ResetEpoch, [3; 16]);
    let start = reset
        .iter()
        .find_map(|o| match o {
            Out::Send(
                _,
                ServerMsg::Log {
                    seq,
                    entry: LogEntry::OpenStart { epoch: 2, .. },
                },
            ) => Some(*seq),
            _ => None,
        })
        .unwrap();
    assert!(start > 0);
    room.tick(1_501);
    for (id, cursor) in [(2, None), (3, Some(u32::MAX))] {
        let guest = ConnId(id);
        let out = room.handle(
            1_502,
            guest,
            hello("Guest", Role::Player, None, cursor),
            [4; 16],
        );
        assert!(out.iter().any(|o| matches!(o,
            Out::Send(c, ServerMsg::Welcome { log_from, .. }) if *c == guest && *log_from == start)));
        assert!(out.iter().any(|o| matches!(o,
            Out::Send(c, ServerMsg::Log { seq, entry: LogEntry::OpenStart { epoch:2, .. }}) if *c == guest && *seq == start)));
        assert!(!out.iter().any(|o| matches!(
            o,
            Out::Send(
                _,
                ServerMsg::SnapshotPending { .. } | ServerMsg::SnapshotWanted { .. }
            )
        )));
    }

    // At the same impossible cursor on a long-running epoch, an actual
    // SnapshotPending must follow Welcome. A clamped empty tail would stall.
    for second in 2..=32 {
        room.tick(1_001 + second * 1000);
    }
    let out = room.handle(
        33_002,
        ConnId(4),
        hello("Late", Role::Player, None, Some(u32::MAX)),
        [5; 16],
    );
    assert!(out.iter().any(|o| matches!(
        o,
        Out::Send(ConnId(4), ServerMsg::SnapshotPending { epoch: 2, .. })
    )));
    assert!(
        out.iter()
            .any(|o| matches!(o, Out::Send(_, ServerMsg::SnapshotWanted { .. })))
    );
}

#[test]
fn a_lab_with_shortened_history_still_offers_a_snapshot() {
    let mut r = empty_open_room();
    let pool = proto::history::Pool::default();
    r.account_history(pool.clone(), None);
    let donor = ConnId(1);
    r.handle(0, donor, hello("Donor", Role::Player, None, None), [1; 16]);
    enter_seat_req(&mut r, 0, donor, 0);
    r.tick(34);
    let shot = TickInput {
        act: Some(Act::CastStroke {
            slot: 1,
            stroke: Stroke {
                n: 16,
                pts: [(65535, 65535); 16],
            },
        }),
        ..Default::default()
    };
    let frames = Frames::encode(&[shot, TickInput { aim: 12, ..shot }]);
    for seq in 2..=4800u64 {
        let now = (seq * 1000).div_ceil(30);
        r.handle(
            now,
            donor,
            ClientMsg::LiveInput {
                seat: SeatId(0),
                frames: frames.clone(),
            },
            [0; 16],
        );
        r.tick(now);
    }
    assert!(r.live_ring_len() < 4800);
    assert_eq!(pool.bytes(), proto::history::ROOM_BYTES);
    let guest = ConnId(2);
    let out = r.handle(
        160_010,
        guest,
        hello("Late", Role::Player, None, Some(0)),
        [2; 16],
    );
    assert!(
        out.iter()
            .any(|o| matches!(o, Out::Send(c, ServerMsg::SnapshotPending { .. }) if *c==guest))
    );
    assert!(
        out.iter()
            .any(|o| matches!(o, Out::Send(c, ServerMsg::SnapshotWanted { .. }) if *c==donor))
    );
}
