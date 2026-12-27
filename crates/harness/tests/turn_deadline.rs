//! Pins `RoomCore::turn_deadline` against real SIM 43 turns: shortest legal phases, a pass, and a
//! cast at the last moment with a shot still in flight when `Chaos` ends.
use std::sync::Arc;

use proto::{
    BlobHash, BotKind, ClientMsg, ConnId, LobbyOp, Out, PROTO_VERSION, Role, RoomCode, RoomConfig,
    RoomCore, RoomKind, RoomPhase, SeatKind, ServerMsg,
};
use sim::{
    Act, GravityPreset, Level, MatId, MatchConfig, MatchInit, PhaseTicks, SeatInit, Sim,
    SuddenDeath, Tables, TeamId, TickInput, TombstoneMask, TurnPhase, WindPreset,
};

fn tables() -> Arc<Tables> {
    Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
}

/// Walled 512x288 bedrock box so a slow weightless bouncing Ball stays in flight through `Chaos`
/// without leaving the map or hitting either artificer.
fn walled_init(t: &Tables, phase_ticks: PhaseTicks) -> MatchInit {
    let mut level = Level::flat(512, 288);
    let bedrock = MatId(1);
    for x in 0..512usize {
        level.cells[x] = bedrock;
    }
    for y in 0..288usize {
        level.cells[y * 512] = bedrock;
        level.cells[y * 512 + 511] = bedrock;
    }
    level.spawns = vec![(120, 286), (392, 286)];

    let mut book = t.default_spellbook.clone();
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    let slow_flier = content::starter::recipe(
        t,
        0,
        "ball weightless on_impact ball weightless bounce bounce bounce bounce bounce bounce bounce bounce bounce bounce bounce bounce",
    )
    .expect("valid long-flight recipe");
    *book.slot_mut(0).unwrap().0 = slow_flier;

    let mut config = MatchConfig::duel();
    config.phase_ticks = phase_ticks;
    config.gravity = GravityPreset::Low;
    config.wind = WindPreset::Calm;
    config.sudden_death = SuddenDeath {
        calamity: None,
        start_round: 8,
    };

    MatchInit {
        seed: 7,
        config,
        level,
        seats: vec![
            SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: book.clone(),
                tombstone: TombstoneMask::SOLID,
            },
            SeatInit {
                team: TeamId(1),
                artificers: 1,
                spellbook: book,
                tombstone: TombstoneMask::SOLID,
            },
        ],
    }
}

/// Runs turn 0 to completion when the active player never casts and `Action` times out into a pass.
fn run_timeout_pass(t: &Arc<Tables>, phase_ticks: PhaseTicks) -> u64 {
    let init = walled_init(t, phase_ticks);
    let mut sim = Sim::new(t.clone(), &init).expect("valid config");
    // Confirm the config passes full restore validation too.
    Sim::restore(t.clone(), &sim.snapshot()).expect("config accepted by restore");
    let mut ticks = 0u64;
    let mut events = Vec::new();
    while sim.turn().turn == 0 {
        events.clear();
        sim.tick(TickInput::default(), &mut events);
        ticks += 1;
        assert!(ticks < 20_000, "pass turn did not end");
    }
    ticks
}

/// Runs turn 0 to completion when the active player sends `Act::EndTurn` on the last tick of
/// `Action`.
fn run_explicit_pass(t: &Arc<Tables>, phase_ticks: PhaseTicks) -> u64 {
    let init = walled_init(t, phase_ticks);
    let action = phase_ticks.action.expect("timed action");
    let mut sim = Sim::new(t.clone(), &init).expect("valid config");
    let mut ticks = 0u64;
    let mut action_ticks = 0u32;
    let mut passed = false;
    let mut events = Vec::new();
    while sim.turn().turn == 0 {
        let mut input = TickInput::default();
        if sim.turn().phase == TurnPhase::Action && !passed {
            if action_ticks + 1 == action {
                input.act = Some(Act::EndTurn);
                passed = true;
            }
            action_ticks += 1;
        }
        events.clear();
        sim.tick(input, &mut events);
        ticks += 1;
        assert!(ticks < 20_000, "explicit pass turn did not end");
    }
    assert!(passed);
    ticks
}

/// Runs turn 0 to completion when the active player casts on the very last tick of `Action` and
/// the projectile stays in flight through the end of `Chaos` (late landing).
fn run_last_moment_late_cast(t: &Arc<Tables>, phase_ticks: PhaseTicks) -> u64 {
    let init = walled_init(t, phase_ticks);
    let action = phase_ticks.action.expect("timed action");
    let mut sim = Sim::new(t.clone(), &init).expect("valid config");
    let mut ticks = 0u64;
    let mut action_ticks = 0u32;
    let mut cast = false;
    let mut saw_late_flight_at_resolve = false;
    let mut events = Vec::new();
    while sim.turn().turn == 0 {
        let mut input = TickInput::default();
        if sim.turn().phase == TurnPhase::Action && !cast {
            if action_ticks + 1 == action {
                // Aim slightly angled upward at low power so the bouncing two-stage weightless
                // Ball misses both artificers and stays in flight through all of Retreat and Chaos.
                input.aim = 15_000;
                input.act = Some(Act::Cast { slot: 0, power: 10 });
                cast = true;
            }
            action_ticks += 1;
        }
        let prev_phase = sim.turn().phase;
        events.clear();
        sim.tick(input, &mut events);
        ticks += 1;
        if prev_phase == TurnPhase::Chaos
            && sim.turn().phase == TurnPhase::TurnResolve
            && !sim.bodies().is_empty()
        {
            saw_late_flight_at_resolve = true;
        }
        assert!(ticks < 20_000, "cast turn did not end");
    }
    assert!(cast, "expected a cast on the last tick of Action");
    assert!(
        saw_late_flight_at_resolve,
        "expected projectile still in flight at Chaos -> TurnResolve (phase_ticks={phase_ticks:?})"
    );
    ticks
}

/// Starts a two-human `RoomCore` with `phase_ticks` and returns `(start_now, deadline, active_kind)`.
fn start_human_room(phase_ticks: PhaseTicks) -> (u64, u64, SeatKind) {
    let cfg = RoomConfig::new(RoomCode("DLN043".into()), RoomKind::Relay);
    let mut room = RoomCore::new(cfg);
    let level = BlobHash(0xA5A5);
    let hello = |name: &str| ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 43,
        room: RoomCode("DLN043".into()),
        token: None,
        name: name.into(),
        role: Role::Player,
        resume_seq: None,
    };
    let _ = room.handle(0, ConnId(1), hello("Ada"), [1; 16]);
    let _ = room.handle(10, ConnId(2), hello("Bo"), [2; 16]);
    let mut match_cfg = MatchConfig::duel();
    match_cfg.phase_ticks = phase_ticks;
    let _ = room.handle(
        20,
        ConnId(1),
        ClientMsg::Lobby(LobbyOp::SetConfig(match_cfg)),
        [3; 16],
    );
    let _ = room.handle(
        30,
        ConnId(1),
        ClientMsg::Lobby(LobbyOp::SetLevel(level)),
        [5; 16],
    );
    for cid in [ConnId(1), ConnId(2)] {
        let _ = room.handle(35, cid, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [6; 16]);
        let _ = room.handle(40, cid, ClientMsg::Lobby(LobbyOp::SetReady(true)), [7; 16]);
    }
    let start_now = 1_000;
    let _ = room.handle(
        start_now,
        ConnId(1),
        ClientMsg::Lobby(LobbyOp::Start),
        [7; 16],
    );
    let RoomPhase::Playing { active, .. } = room.phase() else {
        panic!("room failed to start: {:?}", room.phase());
    };
    let active_kind = room.lobby().seats[usize::from(active.0)].kind;
    let deadline = room.deadline().expect("timed turn must have a deadline");
    (start_now, deadline, active_kind)
}

/// Starts a two-seat room where seat 1 is an `LlmHarness` seat and ensures seat 1 acts first.
fn start_room_for_seat1(
    phase_ticks: PhaseTicks,
    bot: BotKind,
    llm_think_s: u16,
) -> (u64, u64, SeatKind, RoomConfig, u16) {
    for seed_byte in 0u8..=255 {
        let cfg = RoomConfig::new(RoomCode("DLN043".into()), RoomKind::Relay);
        let mut room = RoomCore::new(cfg.clone());
        let level = BlobHash(0xA5A5);
        let _ = room.handle(
            0,
            ConnId(1),
            ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: 43,
                room: RoomCode("DLN043".into()),
                token: None,
                name: "Ada".into(),
                role: Role::Player,
                resume_seq: None,
            },
            [1; 16],
        );
        let add_out = room.handle(
            10,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::AddBot(bot)),
            [2; 16],
        );
        if bot == BotKind::LlmHarness {
            let token = add_out
                .into_iter()
                .find_map(|o| match o {
                    Out::Send(_, ServerMsg::ClaimToken { token, .. }) => Some(token),
                    _ => None,
                })
                .expect("claim token for LLM seat");
            let _ = room.handle(
                15,
                ConnId(2),
                ClientMsg::Hello {
                    proto: PROTO_VERSION,
                    sim_id: 43,
                    room: RoomCode("DLN043".into()),
                    token: Some(token),
                    name: "Llm".into(),
                    role: Role::Player,
                    resume_seq: None,
                },
                [3; 16],
            );
        }
        let mut match_cfg = MatchConfig::duel();
        match_cfg.phase_ticks = phase_ticks;
        let _ = room.handle(
            20,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::SetConfig(match_cfg)),
            [4; 16],
        );
        let _ = room.handle(
            25,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::SetLlmThink(llm_think_s)),
            [5; 16],
        );
        let _ = room.handle(
            30,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::SetLevel(level)),
            [6; 16],
        );
        let _ = room.handle(
            35,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::BlobOk(level)),
            [7; 16],
        );
        let _ = room.handle(
            40,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::SetReady(true)),
            [8; 16],
        );
        if bot == BotKind::LlmHarness {
            let _ = room.handle(
                35,
                ConnId(2),
                ClientMsg::Lobby(LobbyOp::BlobOk(level)),
                [9; 16],
            );
            let _ = room.handle(
                40,
                ConnId(2),
                ClientMsg::Lobby(LobbyOp::SetReady(true)),
                [10; 16],
            );
        }
        let start_now = 1_000;
        let _ = room.handle(
            start_now,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::Start),
            [seed_byte; 16],
        );
        let RoomPhase::Playing { active, .. } = room.phase() else {
            panic!("room failed to start: {:?}", room.phase());
        };
        if active.0 == 1 {
            let active_kind = room.lobby().seats[1].kind;
            let deadline = room.deadline().expect("timed turn must have a deadline");
            let actual_llm = room.lobby().llm_think_s;
            return (start_now, deadline, active_kind, cfg, actual_llm);
        }
    }
    panic!("no seed selected seat 1 first");
}

#[test]
fn turn_deadline_matches_longest_sim43_turn_plus_think_and_5s() {
    let t = tables();

    let cases: &[(&str, PhaseTicks)] = &[
        (
            "shortest legal phases (0/1/0/0/0/0)",
            PhaseTicks {
                intro: 0,
                action: Some(1),
                retreat: 0,
                chaos_min: 0,
                chaos_cap: 0,
                resolve: 0,
            },
        ),
        (
            "minimal 1-tick phases (1/1/1/0/1/1)",
            PhaseTicks {
                intro: 1,
                action: Some(1),
                retreat: 1,
                chaos_min: 0,
                chaos_cap: 1,
                resolve: 1,
            },
        ),
        (
            "short resolve extended by late landing (1/10/60/0/260/1)",
            PhaseTicks {
                intro: 1,
                action: Some(10),
                retreat: 60,
                chaos_min: 0,
                chaos_cap: 260,
                resolve: 1,
            },
        ),
        (
            "zero intro/retreat/resolve with late landing (0/1/0/0/300/0)",
            PhaseTicks {
                intro: 0,
                action: Some(1),
                retreat: 0,
                chaos_min: 0,
                chaos_cap: 300,
                resolve: 0,
            },
        ),
        (
            "shortest lobby preset (60/900/120/90/480/60)",
            PhaseTicks {
                intro: 60,
                action: Some(900),
                retreat: 120,
                chaos_min: 90,
                chaos_cap: 480,
                resolve: 60,
            },
        ),
        ("default duel preset", PhaseTicks::default()),
    ];

    for &(label, pt) in cases {
        let timeout_pass_ticks = run_timeout_pass(&t, pt);
        let explicit_pass_ticks = run_explicit_pass(&t, pt);
        let late_cast_ticks = run_last_moment_late_cast(&t, pt);
        let longest_ticks = timeout_pass_ticks
            .max(explicit_pass_ticks)
            .max(late_cast_ticks);
        let longest_ms = longest_ticks * 1000 / u64::from(sim::TICKS_PER_SECOND);

        // 1. Human seat (think = 0).
        let (start_now, deadline, kind) = start_human_room(pt);
        assert_eq!(kind, SeatKind::Human, "{label}");
        assert!(
            longest_ms < deadline - start_now,
            "{label}: longest sim turn {longest_ms} ms must end before deadline {} ms",
            deadline - start_now
        );
        assert_eq!(
            deadline,
            start_now + longest_ms + 5_000,
            "{label}: human deadline must equal longest possible turn ({longest_ticks} ticks: \
             timeout_pass={timeout_pass_ticks}, explicit_pass={explicit_pass_ticks}, \
             late_cast={late_cast_ticks}) + 5 s"
        );

        // 2. Built-in Tactical bot seat (think = cfg.bot_think_ms).
        let (start_now, deadline, kind, cfg, _) = start_room_for_seat1(pt, BotKind::Tactical, 120);
        assert_eq!(kind, SeatKind::Bot(BotKind::Tactical), "{label}");
        assert_eq!(
            deadline,
            start_now + longest_ms + cfg.bot_think_ms + 5_000,
            "{label}: tactical bot deadline must include bot_think_ms + 5 s"
        );

        // 3. LLM Harness seat (think = llm_think_s * 1000).
        let (start_now, deadline, kind, _, llm_s) =
            start_room_for_seat1(pt, BotKind::LlmHarness, 45);
        assert_eq!(kind, SeatKind::Bot(BotKind::LlmHarness), "{label}");
        assert_eq!(
            deadline,
            start_now + longest_ms + u64::from(llm_s) * 1000 + 5_000,
            "{label}: LLM harness deadline must include llm_think_s + 5 s"
        );
    }
}
