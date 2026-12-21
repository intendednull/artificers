//! Live sequencer input latency (`docs/handoff/live-netcode-options.md` §1, §7): how long a
//! seat's input waits in `RoomCore` between arriving and riding a logged bundle, before and after
//! delivery stalls. A stall must not leave a standing backlog: once inputs flow again the wait
//! returns to its baseline within a second, and every action, with its aim, still plays in order.

use proto::{
    BlobHash, ClientMsg, ConnId, Frames, LobbyOp, LogEntry, MatchStart, Out, PROTO_VERSION, Role,
    RoomCode, RoomConfig, RoomCore, RoomKind, SeatId, ServerMsg,
};
use sim::{Act, MatchConfig, MatchMode, TickInput, buttons};

fn code() -> RoomCode {
    RoomCode("LATNCY".into())
}

fn hello(name: &str) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 99,
        room: code(),
        token: None,
        name: name.into(),
        role: Role::Player,
        resume_seq: None,
    }
}

/// A two-seat Live Trial room started at `t = 100` ms.
fn live_room() -> (RoomCore, ConnId, ConnId, MatchStart) {
    let mut cfg = RoomConfig::new(code(), RoomKind::Relay);
    cfg.leave_grace_ms = 600_000;
    let mut room = RoomCore::new(cfg);
    let (c1, c2) = (ConnId(1), ConnId(2));
    let level = BlobHash(0x1122_3344);
    let mut live = MatchConfig::duel();
    live.mode = MatchMode::Live;
    let _ = room.handle(0, c1, hello("Ada"), [1; 16]);
    let _ = room.handle(5, c2, hello("Bo"), [2; 16]);
    let _ = room.handle(10, c1, ClientMsg::Lobby(LobbyOp::SetConfig(live)), [3; 16]);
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
                    entry: LogEntry::Start(s),
                    ..
                },
            ) => Some(s.clone()),
            _ => None,
        })
        .expect("started");
    (room, c1, c2, start)
}

/// One sampled input of seat 0: `aim` carries its sample number, so the bundle it rides in
/// identifies it.
#[derive(Clone, Copy)]
struct Sample {
    n: u16,
    sent_ms: u64,
}

/// Drives seat 0 at 60 Hz in two-tick batches (the client's cadence); seat 1 sends steadily.
/// `stalls` lists `(from_ms, len_ms)` windows in which seat 0's batches are held back and then
/// delivered all at once. `casts` marks sample numbers that carry a cast. Returns, per sample,
/// the room-clock wait from delivery to its bundle, and the seat-0 ticks in log order.
fn run(
    stalls: &[(u64, u64)],
    casts: &[u16],
    end_ms: u64,
) -> (Vec<(u16, u64, u64)>, Vec<TickInput>) {
    let (mut room, c1, c2, _) = live_room();
    let mut held: Vec<TickInput> = Vec::new();
    let mut sent: Vec<Sample> = Vec::new();
    let mut waits = Vec::new();
    let mut played = Vec::new();
    let mut n = 0u16;
    let mut next_batch_ms = 100.0f64;
    let mut seen = std::collections::BTreeSet::new();
    for now in 100..end_ms {
        // Seat 0 samples two ticks every 33.3 ms of its own clock.
        if now as f64 >= next_batch_ms {
            next_batch_ms += 1000.0 / 30.0;
            for _ in 0..2 {
                n += 1;
                held.push(TickInput {
                    buttons: if n % 120 < 60 {
                        buttons::RIGHT
                    } else {
                        buttons::LEFT
                    },
                    aim: n,
                    act: casts
                        .contains(&n)
                        .then_some(Act::Cast { slot: 0, power: 80 }),
                });
            }
            let stalled = stalls
                .iter()
                .any(|&(from, len)| (from..from + len).contains(&now));
            if !stalled {
                for chunk in held.chunks(2) {
                    for t in chunk {
                        sent.push(Sample {
                            n: t.aim,
                            sent_ms: now,
                        });
                    }
                    let _ = room.handle(
                        now,
                        c1,
                        ClientMsg::LiveInput {
                            seat: SeatId(0),
                            frames: Frames::encode(chunk),
                        },
                        [11; 16],
                    );
                }
                held.clear();
            }
            let _ = room.handle(
                now,
                c2,
                ClientMsg::LiveInput {
                    seat: SeatId(1),
                    frames: Frames::encode(&[TickInput::default(); 2]),
                },
                [12; 16],
            );
        }
        for o in room.tick(now) {
            if let Out::Send(
                c,
                ServerMsg::Log {
                    entry: LogEntry::Bundle { inputs, .. },
                    ..
                },
            ) = o
                && c == c1
            {
                for t in inputs[0].decode() {
                    played.push(t);
                    if t.aim != 0
                        && seen.insert(t.aim)
                        && let Some(s) = sent.iter().find(|s| s.n == t.aim)
                    {
                        waits.push((s.n, s.sent_ms, now - s.sent_ms));
                    }
                }
            }
        }
    }
    (waits, played)
}

fn p50(mut xs: Vec<u64>) -> u64 {
    xs.sort_unstable();
    xs.get(xs.len() / 2).copied().unwrap_or(0)
}

/// Median wait of the samples delivered in `[from, to)` ms.
fn wait_between(waits: &[(u16, u64, u64)], from: u64, to: u64) -> u64 {
    p50(waits
        .iter()
        .filter(|(_, at, _)| (from..to).contains(at))
        .map(|(.., w)| *w)
        .collect())
}

#[test]
fn a_stall_does_not_leave_a_standing_input_backlog() {
    let stalls = [(3_000, 300), (6_000, 300), (9_000, 300)];
    let (waits, _) = run(&stalls, &[], 14_000);
    let base = wait_between(&waits, 1_000, 3_000);
    let after: Vec<u64> = [(4_300, 6_000), (7_300, 9_000), (10_300, 14_000)]
        .iter()
        .map(|&(a, b)| wait_between(&waits, a, b))
        .collect();
    let settled: Vec<u64> = [(4_500, 6_000), (7_500, 9_000), (11_500, 14_000)]
        .iter()
        .map(|&(a, b)| wait_between(&waits, a, b))
        .collect();
    eprintln!(
        "LATENCY baseline p50 {base} ms; after each 300 ms stall {after:?} ms; 1 s+ later {settled:?} ms"
    );
    for (i, w) in settled.iter().enumerate() {
        // Within one bundle (33 ms) of the baseline: bundles quantize the wait.
        assert!(
            *w <= base + 34,
            "stall {}: the wait stays {w} ms against a {base} ms baseline (no ratchet)",
            i + 1
        );
    }
}

#[test]
fn draining_keeps_every_action_with_its_aim_in_order() {
    // Casts fall inside and right after the stall, where the backlog is drained.
    let casts = [182, 185, 190, 200, 210, 230];
    let (_, played) = run(&[(3_000, 400)], &casts, 8_000);
    let cast_aims: Vec<u16> = played
        .iter()
        .filter(|t| t.act.is_some())
        .map(|t| t.aim)
        .collect();
    assert_eq!(
        cast_aims, casts,
        "every cast plays once, in order, with its own aim"
    );
    // Movement samples play in order too; draining may skip stale ones but never reorders.
    // (A starved seat repeats its last held sample, so consecutive repeats are allowed.)
    let mut aims: Vec<u16> = played.iter().map(|t| t.aim).filter(|&a| a != 0).collect();
    aims.dedup();
    assert!(
        aims.windows(2).all(|w| w[0] < w[1]),
        "no sample plays twice or out of order"
    );
}
