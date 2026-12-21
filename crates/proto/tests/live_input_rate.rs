//! Live input against the room's rate limits (`docs/handoff/live-netcode-options.md` §10).
//!
//! A Live Trial or open-session client sends one `LiveInput` per seat it drives on every frame
//! with a tick, and a host drives its bots' seats too. Those used to share the connection's
//! general bucket (60 a second, burst 120), so a host at 60 fps with two bots lost about 97 % of
//! its bots' inputs and now and then one of its own casts. Each active seat a connection drives
//! now has its own `LiveInput` bucket (`RoomConfig::live_rate`); everything else, including
//! `LiveInput` the room would refuse anyway, still spends the general one.

use proto::{
    BlobHash, BotKind, ClientMsg, ConnId, ErrorCode, Frames, LobbyOp, LogEntry, MatchStart, Out,
    PROTO_VERSION, Role, RoomCode, RoomConfig, RoomCore, RoomKind, SeatId, SeatStart, SeatToken,
    ServerMsg,
};
use sim::{Act, MatchConfig, MatchMode, TeamId, TickInput, TombstoneMask};

fn code() -> RoomCode {
    RoomCode("RATELM".into())
}

fn hello(name: &str, token: Option<SeatToken>, resume_seq: Option<u32>) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 99,
        room: code(),
        token,
        name: name.into(),
        role: Role::Player,
        resume_seq,
    }
}

fn token_of(outs: &[Out]) -> Option<SeatToken> {
    outs.iter().find_map(|o| match o {
        Out::Send(_, ServerMsg::Welcome { token, .. }) => token.clone(),
        _ => None,
    })
}

fn limited(outs: &[Out], to: ConnId) -> usize {
    outs.iter()
        .filter(|o| {
            matches!(o, Out::Send(c, ServerMsg::Error { code: ErrorCode::RateLimited }) if *c == to)
        })
        .count()
}

/// A match with the real default limits, started at `t = 100` ms: the host `c1` on seat 0
/// with two bots it drives on seats 2 and 3, and a guest `c2` on seat 1. `mode` Live or a
/// turn-based duel. Returns the players' seat tokens too.
fn room_with_bots(mode: MatchMode) -> (RoomCore, ConnId, ConnId, [SeatToken; 2]) {
    let mut room = RoomCore::new(RoomConfig::new(code(), RoomKind::Relay));
    let (c1, c2) = (ConnId(1), ConnId(2));
    let level = BlobHash(0x1122_3344);
    let config = MatchConfig {
        mode,
        ..MatchConfig::duel()
    };
    let t1 = token_of(&room.handle(0, c1, hello("Ada", None, None), [1; 16])).unwrap();
    let t2 = token_of(&room.handle(5, c2, hello("Bo", None, None), [2; 16])).unwrap();
    let _ = room.handle(
        10,
        c1,
        ClientMsg::Lobby(LobbyOp::SetConfig(config)),
        [3; 16],
    );
    let _ = room.handle(
        12,
        c1,
        ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy)),
        [4; 16],
    );
    let _ = room.handle(
        14,
        c1,
        ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy)),
        [4; 16],
    );
    let _ = room.handle(15, c1, ClientMsg::Lobby(LobbyOp::SetLevel(level)), [5; 16]);
    let _ = room.handle(20, c1, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [6; 16]);
    let _ = room.handle(25, c2, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [7; 16]);
    let _ = room.handle(30, c1, ClientMsg::Lobby(LobbyOp::SetReady(true)), [8; 16]);
    let _ = room.handle(35, c2, ClientMsg::Lobby(LobbyOp::SetReady(true)), [9; 16]);
    let outs = room.handle(100, c1, ClientMsg::Lobby(LobbyOp::Start), [10; 16]);
    assert!(
        outs.iter()
            .any(|o| matches!(o, Out::Send(_, ServerMsg::Log { .. }))),
        "started"
    );
    assert_eq!(room.lobby().seats.len(), 4, "two players and two bots");
    for s in 2..4 {
        assert_eq!(
            room.lobby().seats[s].owner,
            Some(c1),
            "the host drives the bots"
        );
    }
    (room, c1, c2, [t1, t2])
}

/// Seats driven at 60 Hz (or `hz`), one single-tick `LiveInput` per seat per frame as a 60 fps
/// client sends; every 30th frame's input carries a cast tagged with its frame. Keeps the casts sent
/// and the casts the bundles to an observer play, per seat.
struct Run {
    sent: [Vec<u8>; 8],
    played: [Vec<u8>; 8],
    frame: u32,
    /// When frame 0 was due.
    origin: Option<u64>,
    /// Inputs per seat per second.
    hz: u64,
}

impl Run {
    fn new() -> Run {
        Run {
            sent: Default::default(),
            played: Default::default(),
            frame: 0,
            origin: None,
            hz: 60,
        }
    }

    fn collect(&mut self, outs: &[Out], observer: ConnId) {
        for o in outs {
            if let Out::Send(
                c,
                ServerMsg::Log {
                    entry: LogEntry::Bundle { inputs, .. },
                    ..
                },
            ) = o
                && *c == observer
            {
                for (seat, f) in inputs.iter().enumerate().take(8) {
                    for t in f.decode() {
                        if let Some(Act::Cast { power, .. }) = t.act {
                            self.played[seat].push(power);
                        }
                    }
                }
            }
        }
    }

    /// Drives `senders` (connection, seat) from `from` to `to` ms; returns the `RateLimited`
    /// refusals each sender heard.
    fn drive(
        &mut self,
        room: &mut RoomCore,
        senders: &[(ConnId, u8)],
        observer: ConnId,
        from: u64,
        to: u64,
    ) -> Vec<(ConnId, usize)> {
        let mut refusals: Vec<(ConnId, usize)> = Vec::new();
        let origin = *self.origin.get_or_insert(from);
        for now in from..to {
            let due = u32::try_from((now - origin) * self.hz / 1000).unwrap();
            while self.frame < due {
                self.frame += 1;
                let cast = self.frame.is_multiple_of(30);
                let tag = (self.frame / 30 % 250) as u8 + 1;
                for &(conn, seat) in senders {
                    if cast {
                        self.sent[usize::from(seat)].push(tag);
                    }
                    let input = TickInput {
                        act: cast.then_some(Act::Cast {
                            slot: 0,
                            power: tag,
                        }),
                        ..TickInput::default()
                    };
                    let outs = room.handle(
                        now,
                        conn,
                        ClientMsg::LiveInput {
                            seat: SeatId(seat),
                            frames: Frames::encode(&[input]),
                        },
                        [11; 16],
                    );
                    let n = limited(&outs, conn);
                    if n > 0 {
                        refusals.push((conn, n));
                    }
                    self.collect(&outs, observer);
                }
            }
            let outs = room.tick(now);
            self.collect(&outs, observer);
        }
        refusals
    }

    /// Plays out what is queued, then checks every seat in `seats` played every cast it sent.
    fn settle_and_check(&mut self, room: &mut RoomCore, observer: ConnId, at: u64, seats: &[u8]) {
        for k in 0..30 {
            let outs = room.tick(at + k * 17);
            self.collect(&outs, observer);
        }
        for &s in seats {
            let s = usize::from(s);
            assert!(!self.sent[s].is_empty(), "seat {s} sent casts");
            assert_eq!(
                self.played[s], self.sent[s],
                "seat {s}: every cast plays, in order"
            );
        }
    }
}

fn every(now: u64, from: u64, per_sec: u64) -> bool {
    (now - from) * per_sec / 1000 != (now + 1 - from) * per_sec / 1000
}

/// The real default limits: a host at 60 Hz driving its seat and two bots, and a guest, for a
/// minute. Nobody is refused and every seat's every cast plays. (Before the per-seat limit the
/// bots lost about 97 % of their inputs.)
#[test]
fn a_host_driving_bots_at_60_hz_loses_no_input_for_a_minute() {
    let (mut room, c1, c2, _) = room_with_bots(MatchMode::Live);
    let mut run = Run::new();
    let senders = [(c1, 0), (c1, 2), (c1, 3), (c2, 1)];
    let refused = run.drive(&mut room, &senders, c2, 100, 60_100);
    assert!(refused.is_empty(), "refused: {refused:?}");
    run.settle_and_check(&mut room, c2, 60_100, &[0, 1, 2, 3]);
    assert!(
        run.sent[2].len() >= 119,
        "a minute of casts: {}",
        run.sent[2].len()
    );
}

/// Over its limit a seat is refused, and nothing else is: a seat sending 240 inputs a second
/// spends its burst (240) at 120 a second net, so the first refusal comes about 2 s in. The
/// same connection's bot seats, its pings (the general bucket) and the other player's seat
/// lose nothing. Under its limit (110 a second for 10 s) a seat is never refused.
#[test]
fn over_its_limit_a_seat_is_refused_and_nothing_else_is() {
    let (mut room, c1, c2, _) = room_with_bots(MatchMode::Live);
    let mut run = Run::new();
    let mut first_refusal = None;
    let (mut pings, mut pongs) = (0, 0);
    for now in 100..6_100u64 {
        if every(now, 100, 240) {
            let outs = room.handle(
                now,
                c1,
                ClientMsg::LiveInput {
                    seat: SeatId(0),
                    frames: Frames::encode(&[TickInput::default()]),
                },
                [12; 16],
            );
            if limited(&outs, c1) > 0 {
                first_refusal.get_or_insert(now - 100);
            }
        }
        if now % 500 == 0 {
            pings += 1;
            let outs = room.handle(now, c1, ClientMsg::Ping, [13; 16]);
            pongs += outs
                .iter()
                .filter(|o| matches!(o, Out::Send(c, ServerMsg::Pong) if *c == c1))
                .count();
        }
        let refused = run.drive(&mut room, &[(c1, 2), (c1, 3), (c2, 1)], c2, now, now + 1);
        assert!(
            refused.is_empty(),
            "the other seats are never refused: {refused:?}"
        );
    }
    let first = first_refusal.expect("the flooding seat is refused");
    assert!(
        (1_800..=2_300).contains(&first),
        "first refusal at {first} ms"
    );
    assert_eq!(pongs, pings, "the general bucket is untouched");
    run.settle_and_check(&mut room, c2, 6_100, &[1, 2, 3]);

    let (mut room, c1, _, _) = room_with_bots(MatchMode::Live);
    for now in 100..10_100u64 {
        if every(now, 100, 110) {
            let outs = room.handle(
                now,
                c1,
                ClientMsg::LiveInput {
                    seat: SeatId(0),
                    frames: Frames::encode(&[TickInput::default()]),
                },
                [12; 16],
            );
            assert_eq!(
                limited(&outs, c1),
                0,
                "110 a second is never refused ({now} ms)"
            );
        }
        let _ = room.tick(now);
    }
}

/// `LiveInput` the per-seat limit does not cover spends the connection's general bucket as
/// before: for a seat the sender does not drive, for a seat that does not exist, a malformed
/// batch, and any `LiveInput` outside live play (a turn-based match). At 100 a second each is
/// refused once the general burst (120) is spent at 40 a second net, about 3 s in, and the
/// real owner of the seat it named loses nothing.
#[test]
fn input_the_seat_limit_does_not_cover_spends_the_connection_budget() {
    let malformed = Frames(vec![(TickInput::default(), 0)]);
    let one = Frames::encode(&[TickInput::default()]);
    let cases: [(&str, MatchMode, SeatId, &Frames); 4] = [
        ("someone else's seat", MatchMode::Live, SeatId(0), &one),
        ("no such seat", MatchMode::Live, SeatId(9), &one),
        ("a malformed batch", MatchMode::Live, SeatId(1), &malformed),
        ("a turn-based match", MatchMode::FreeForAll, SeatId(1), &one),
    ];
    for (what, mode, seat, frames) in cases {
        let live = mode == MatchMode::Live;
        let (mut room, c1, c2, _) = room_with_bots(mode);
        let mut run = Run::new();
        let mut first = None;
        for now in 100..5_100u64 {
            if every(now, 100, 100) {
                let outs = room.handle(
                    now,
                    c2,
                    ClientMsg::LiveInput {
                        seat,
                        frames: frames.clone(),
                    },
                    [12; 16],
                );
                if limited(&outs, c2) > 0 {
                    first.get_or_insert(now - 100);
                }
            }
            if live {
                let refused = run.drive(&mut room, &[(c1, 0)], c1, now, now + 1);
                assert!(refused.is_empty(), "{what}: the owner is never refused");
            } else {
                let _ = room.tick(now);
            }
        }
        let first = first.unwrap_or_else(|| panic!("{what}: never refused"));
        assert!(
            (2_700..=3_300).contains(&first),
            "{what}: first refusal at {first} ms"
        );
        if live {
            run.settle_and_check(&mut room, c1, 5_100, &[0]);
        }
    }
}

fn seat_start(team: u8) -> SeatStart {
    let mut spellbook = sim::Tables::minimal().default_spellbook.clone();
    spellbook.name = "Ignis".into();
    SeatStart {
        team: TeamId(team),
        artificers: 1,
        spellbook,
        tombstone: TombstoneMask::SOLID,
        skin: None,
    }
}

/// A host change: the admin leaves and the guest takes over both bots, then drives its seat
/// and theirs at 60 Hz without a refusal or a lost cast.
#[test]
fn the_seat_limit_follows_a_host_change() {
    let (mut room, c1, c2, _) = room_with_bots(MatchMode::Live);
    let mut run = Run::new();
    let all = [(c1, 0), (c1, 2), (c1, 3), (c2, 1)];
    assert!(run.drive(&mut room, &all, c2, 100, 2_100).is_empty());
    let _ = room.closed(2_100, c1);
    for s in 2..4 {
        assert_eq!(
            room.lobby().seats[s].owner,
            Some(c2),
            "the guest drives the bots now"
        );
    }
    let refused = run.drive(&mut room, &[(c2, 1), (c2, 2), (c2, 3)], c2, 2_101, 12_101);
    assert!(refused.is_empty(), "host change: {refused:?}");
    run.settle_and_check(&mut room, c2, 12_101, &[2, 3]);
}

/// A relay handoff: a new relay imports the room mid-match and both players rejoin with their
/// tokens; the host's seat and bots and the guest's seat run at 60 Hz with nothing refused.
#[test]
fn the_seat_limit_follows_a_relay_handoff() {
    let (mut room, c1, c2, [t1, t2]) = room_with_bots(MatchMode::Live);
    let mut run = Run::new();
    let all = [(c1, 0), (c1, 2), (c1, 3), (c2, 1)];
    assert!(run.drive(&mut room, &all, c2, 100, 2_100).is_empty());
    let bytes = room.export(2_100);
    let mut room =
        RoomCore::import(RoomConfig::new(code(), RoomKind::Relay), &bytes, 2_200).expect("import");
    let (d1, d2) = (ConnId(11), ConnId(12));
    let _ = room.handle(2_210, d1, hello("Ada", Some(t1), Some(0)), [21; 16]);
    let _ = room.handle(2_220, d2, hello("Bo", Some(t2), Some(0)), [22; 16]);
    for (s, owner) in [(0, d1), (1, d2), (2, d1), (3, d1)] {
        assert_eq!(
            room.lobby().seats[s].owner,
            Some(owner),
            "seat {s} rejoined"
        );
    }
    let mut run = Run::new();
    let all = [(d1, 0), (d1, 2), (d1, 3), (d2, 1)];
    let refused = run.drive(&mut room, &all, d2, 2_300, 12_300);
    assert!(refused.is_empty(), "handoff: {refused:?}");
    run.settle_and_check(&mut room, d2, 12_300, &[0, 1, 2, 3]);
}

/// An open session: two players drive their seats at 100 inputs a second (a client that also
/// sends between frames), the epoch resets, and they drive the seats they then hold again,
/// never refused and never losing a cast. (The general bucket alone allows 60 a second.)
#[test]
fn the_seat_limit_covers_open_sessions_across_an_epoch_reset() {
    let level = BlobHash(0xCAFE);
    let start = MatchStart {
        seed: 1,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
            ..MatchConfig::duel()
        },
        level,
        seats: vec![seat_start(0)],
    };
    let cfg = RoomConfig::new(code(), RoomKind::Relay);
    let mut room = RoomCore::new_open_session(cfg, start, vec![(level, vec![9; 32])], 0);
    let (e1, e2) = (ConnId(1), ConnId(2));
    let _ = room.handle(0, e1, hello("P1", None, None), [1; 16]);
    let _ = room.handle(10, e2, hello("P2", None, None), [2; 16]);
    for (c, team, at) in [(e1, 1u8, 20u64), (e2, 2, 30)] {
        let _ = room.handle(
            at,
            c,
            ClientMsg::EnterSeat {
                start: Box::new(seat_start(team)),
                at: Some((100, 100)),
            },
            [3; 16],
        );
    }
    let owned = |room: &RoomCore| -> Vec<(ConnId, u8)> {
        room.lobby()
            .seats
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.owner.map(|c| (c, i as u8)))
            .collect()
    };
    let before = owned(&room);
    assert_eq!(before.len(), 2, "both players hold a seat: {before:?}");
    let mut run = Run {
        hz: 100,
        ..Run::new()
    };
    let refused = run.drive(&mut room, &before, e2, 100, 10_100);
    assert!(refused.is_empty(), "open session: {refused:?}");
    let seats: Vec<u8> = before.iter().map(|&(_, s)| s).collect();
    run.settle_and_check(&mut room, e2, 10_100, &seats);

    let outs = room.handle(10_700, e1, ClientMsg::ResetEpoch, [4; 16]);
    assert!(
        outs.iter().any(|o| matches!(
            o,
            Out::Send(
                _,
                ServerMsg::Log {
                    entry: LogEntry::OpenStart { .. },
                    ..
                }
            )
        )),
        "the epoch restarts"
    );
    let after = owned(&room);
    assert_eq!(after.len(), 2, "both players keep a seat: {after:?}");
    let mut run = Run {
        hz: 100,
        ..Run::new()
    };
    let refused = run.drive(&mut room, &after, e2, 10_800, 20_800);
    assert!(refused.is_empty(), "after the reset: {refused:?}");
    let seats: Vec<u8> = after.iter().map(|&(_, s)| s).collect();
    run.settle_and_check(&mut room, e2, 20_800, &seats);
}

/// A host driving its own seat and five bots (advisor, 2026-12-21): every input of every seat
/// carries a cast, the bots at one message per 60 Hz frame, the player in early-input bursts
/// (three messages at once every third frame, still 60 ticks a second). Over a minute at the
/// real defaults nobody is refused and every seat's every cast plays, in order.
#[test]
fn a_host_driving_five_bots_spamming_casts_loses_none() {
    let mut room = RoomCore::new(RoomConfig::new(code(), RoomKind::Relay));
    let c1 = ConnId(1);
    let level = BlobHash(0x1122_3344);
    let config = MatchConfig {
        mode: MatchMode::Live,
        ..MatchConfig::duel()
    };
    let _ = room.handle(0, c1, hello("Ada", None, None), [1; 16]);
    let _ = room.handle(
        10,
        c1,
        ClientMsg::Lobby(LobbyOp::SetConfig(config)),
        [3; 16],
    );
    for k in 0..5u64 {
        let _ = room.handle(
            12 + k,
            c1,
            ClientMsg::Lobby(LobbyOp::AddBot(BotKind::Easy)),
            [4; 16],
        );
    }
    let _ = room.handle(20, c1, ClientMsg::Lobby(LobbyOp::SetLevel(level)), [5; 16]);
    let _ = room.handle(25, c1, ClientMsg::Lobby(LobbyOp::BlobOk(level)), [6; 16]);
    let _ = room.handle(30, c1, ClientMsg::Lobby(LobbyOp::SetReady(true)), [8; 16]);
    let _ = room.handle(100, c1, ClientMsg::Lobby(LobbyOp::Start), [10; 16]);
    assert_eq!(room.lobby().seats.len(), 6, "a player and five bots");
    assert!(
        room.lobby().seats.iter().all(|s| s.owner == Some(c1)),
        "the host drives every seat"
    );
    let mut sent: [Vec<u8>; 6] = Default::default();
    let mut played: [Vec<u8>; 6] = Default::default();
    let mut refused = 0;
    let mut frame = 0u32;
    let mut tag = 0u8;
    let collect = |outs: &[Out], played: &mut [Vec<u8>; 6]| {
        for o in outs {
            if let Out::Send(
                c,
                ServerMsg::Log {
                    entry: LogEntry::Bundle { inputs, .. },
                    ..
                },
            ) = o
                && *c == c1
            {
                for (seat, f) in inputs.iter().enumerate().take(6) {
                    for t in f.decode() {
                        if let Some(Act::Cast { power, .. }) = t.act {
                            played[seat].push(power);
                        }
                    }
                }
            }
        }
    };
    let mut cast = |now: u64, seat: u8, room: &mut RoomCore, sent: &mut [Vec<u8>; 6]| {
        tag = tag % 250 + 1;
        sent[usize::from(seat)].push(tag);
        let input = TickInput {
            act: Some(Act::Cast {
                slot: 0,
                power: tag,
            }),
            ..TickInput::default()
        };
        room.handle(
            now,
            c1,
            ClientMsg::LiveInput {
                seat: SeatId(seat),
                frames: Frames::encode(&[input]),
            },
            [11; 16],
        )
    };
    for now in 100..60_100u64 {
        while u64::from(frame) * 1000 / 60 + 100 <= now {
            frame += 1;
            for seat in 1..6u8 {
                let outs = cast(now, seat, &mut room, &mut sent);
                refused += limited(&outs, c1);
                collect(&outs, &mut played);
            }
            if frame.is_multiple_of(3) {
                for _ in 0..3 {
                    let outs = cast(now, 0, &mut room, &mut sent);
                    refused += limited(&outs, c1);
                    collect(&outs, &mut played);
                }
            }
        }
        let outs = room.tick(now);
        collect(&outs, &mut played);
    }
    for k in 0..30 {
        let outs = room.tick(60_100 + k * 17);
        collect(&outs, &mut played);
    }
    assert_eq!(refused, 0, "nothing refused");
    for seat in 0..6 {
        assert!(
            sent[seat].len() >= 3_500,
            "seat {seat}: {} casts",
            sent[seat].len()
        );
        assert_eq!(
            played[seat], sent[seat],
            "seat {seat}: every cast plays, in order"
        );
    }
}
