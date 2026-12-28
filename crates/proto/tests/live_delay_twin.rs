//! A viewer receives nothing about a Live Trial earlier than five seconds after
//! the players, and the players never notice a viewer.
use proto::*;
use std::collections::BTreeMap;

const A: ConnId = ConnId(1);
const B: ConnId = ConnId(2);
const TICKET: WatchTicket = WatchTicket([36; 16]);
const KEY: WatchKey = WatchKey([73; 16]);
const DELAY: u64 = 5_000;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}
fn code() -> RoomCode {
    RoomCode("ABC123".into())
}
fn hello(token: Option<SeatToken>, resume_seq: Option<Seq>) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: code(),
        token,
        name: "Ada".into(),
        role: Role::Player,
        resume_seq,
    }
}
fn cfg() -> RoomConfig {
    RoomConfig::new(code(), RoomKind::Relay)
}
fn live() -> RoomCore {
    let mut r = RoomCore::new(cfg());
    r.pace_delivery(64 << 20);
    for c in [A, B] {
        r.handle(0, c, hello(None, None), [c.0 as u8; 16]);
    }
    r.handle(0, A, ClientMsg::WantWatchTicket, TICKET.0);
    assert_eq!(r.set_watch_key(&TICKET, KEY), 200);
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::Live;
    r.handle(0, A, ClientMsg::Lobby(LobbyOp::SetConfig(config)), [0; 16]);
    let level = BlobHash(9);
    r.handle(0, A, ClientMsg::Lobby(LobbyOp::SetLevel(level)), [0; 16]);
    for c in [A, B] {
        for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
            r.handle(0, c, ClientMsg::Lobby(op), [0; 16]);
        }
    }
    r
}

struct Viewer {
    id: ConnId,
    member: u16,
    next: Seq,
    open: bool,
}

/// What the players received, for the comparison with the room without viewers.
fn players(out: &[Out]) -> Vec<Out> {
    out.iter()
        .filter(|o| match o {
            Out::Send(c, m) => (*c == A || *c == B) && !matches!(m, ServerMsg::Watchers(_)),
            Out::Close(c) => *c == A || *c == B,
        })
        .cloned()
        .collect()
}

struct Run {
    created: BTreeMap<Seq, (u64, Vec<u8>)>,
    first_lobby: Option<LobbyState>,
    finished_at: Option<u64>,
    completed: Vec<ConnId>,
    viewers: Vec<Viewer>,
    logs: usize,
    refused: usize,
    returned: usize,
}
impl Run {
    fn source(&mut self, now: u64, out: &[Out]) {
        for o in out {
            if let Out::Send(A | B, m @ ServerMsg::Log { seq, .. }) = o {
                self.created.entry(*seq).or_insert((now, encode(m)));
            }
        }
    }
    fn check(&mut self, now: u64, out: &[Out]) {
        self.source(now, out);
        for o in out {
            let id = match o {
                Out::Send(c, _) | Out::Close(c) => *c,
            };
            let Some(v) = self.viewers.iter_mut().find(|v| v.id == id) else {
                continue;
            };
            let Out::Send(_, m) = o else {
                v.open = false;
                self.refused += 1;
                continue;
            };
            match m {
                ServerMsg::Welcome {
                    seat,
                    token,
                    lobby,
                    log_from,
                    log_end,
                    ..
                } => {
                    assert!(seat.is_none() && token.is_none());
                    let public = self
                        .created
                        .values()
                        .take_while(|(t, _)| t + DELAY <= now)
                        .count() as Seq;
                    assert!(*log_end <= public, "log_end {log_end} public {public}");
                    assert!(*log_from <= v.next, "gap: {log_from} after {}", v.next);
                    // Whatever happened to the players since, a Welcome says the same.
                    let first = self.first_lobby.get_or_insert_with(|| lobby.clone());
                    assert_eq!(first, lobby);
                }
                ServerMsg::LobbyState(setup) => {
                    assert!(self.finished_at.is_some_and(|at| now >= at + DELAY));
                    assert_eq!(Some(setup), self.first_lobby.as_ref());
                    assert_eq!(v.next, self.created.len() as Seq);
                    assert!(!self.completed.contains(&v.id));
                    self.completed.push(v.id);
                }
                ServerMsg::Log { seq, .. } => {
                    assert!(!self.completed.contains(&v.id));
                    assert!(*seq <= v.next, "gap: {seq} after {}", v.next);
                    let (at, bytes) = &self.created[seq];
                    assert!(now >= at + DELAY, "seq {seq} made {at} sent {now}");
                    assert_eq!(bytes, &encode(m));
                    v.next = v.next.max(seq + 1);
                    self.logs += 1;
                }
                ServerMsg::Watchers(_)
                | ServerMsg::WatchChallenge { .. }
                | ServerMsg::Pong
                | ServerMsg::Error {
                    code: ErrorCode::CannotWatch,
                } => {}
                other => panic!("a viewer received {other:?}"),
            }
        }
    }
}

fn journey(seed: u64) -> (usize, usize, bool, usize) {
    let mut g = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut room = live();
    let mut twin = live();
    let mut run = Run {
        created: BTreeMap::new(),
        first_lobby: None,
        finished_at: None,
        completed: vec![],
        viewers: vec![],
        logs: 0,
        refused: 0,
        returned: 0,
    };
    // `now` is the wall clock; each server adds its own offset to it.
    let (mut now, mut shift) = (0u64, 0u64);
    let mut next_id = 10u16;
    let mut b_here = true;
    let mut conceded = false;
    let mut moves = 0;
    macro_rules! both {
        ($id:expr, $msg:expr, $fresh:expr) => {{
            let msg = $msg;
            let a = room.handle(now + shift, $id, msg.clone(), $fresh);
            let b = twin.handle(now + shift, $id, msg, $fresh);
            assert_eq!(players(&a), players(&b), "seed {seed} at {now}");
            run.check(now, &a);
        }};
    }
    both!(A, ClientMsg::Lobby(LobbyOp::Start), [7; 16]);
    assert!(room.is_live());
    let end = 20_000 + g.below(90_000);
    while now < end {
        now += match g.below(40) {
            0 => 1_000 + g.below(2_500),
            _ => 1 + g.below(120),
        };
        both!(A, ClientMsg::Ping, [1; 16]);
        if b_here {
            both!(B, ClientMsg::Ping, [1; 16]);
        }
        if g.below(3) == 0 {
            let input = TickInput {
                aim: g.below(900) as _,
                ..Default::default()
            };
            both!(
                A,
                ClientMsg::LiveInput {
                    seat: SeatId(0),
                    frames: Frames::encode(&[input]),
                },
                [0; 16]
            );
        }
        if b_here && g.below(300) == 0 {
            let a = room.closed(now + shift, B);
            let b = twin.closed(now + shift, B);
            assert_eq!(players(&a), players(&b));
            run.check(now, &a);
            b_here = false;
        }
        if b_here && !conceded && now > end / 2 && g.below(200) == 0 {
            conceded = true;
            both!(B, ClientMsg::Concede(SeatId(1)), [0; 16]);
        }
        // A viewer arrives, or comes back with or without its place in the log.
        if g.below(25) == 0 {
            let member = 1 + g.below(4) as u16;
            let old = run.viewers.iter().position(|v| v.member == member);
            let next = match old {
                Some(i) if g.below(3) > 0 => run.viewers[i].next,
                _ => 0,
            };
            if let Some(i) = old
                && g.below(2) == 0
            {
                let id = run.viewers[i].id;
                let out = room.closed(now + shift, id);
                run.check(now, &out);
            }
            let id = ConnId(next_id);
            next_id += 1;
            let resume_seq = match g.below(12) {
                0 => Some(Seq::MAX),
                _ => next.checked_sub(1),
            };
            let n = [next_id as u8; 16];
            let ask = ClientMsg::Watch {
                proto: PROTO_VERSION,
                sim_id: 1,
                room: code(),
                resume_seq,
            };
            let out = room.handle(now + shift, id, ask, n);
            assert!(matches!(
                &out[..],
                [Out::Send(_, ServerMsg::WatchChallenge { .. })]
            ));
            let next = if resume_seq == Some(Seq::MAX) {
                Seq::MAX
            } else {
                next
            };
            run.viewers.push(Viewer {
                id,
                member,
                next,
                open: true,
            });
            let m = MemberId(member);
            let proof = ClientMsg::WatchProof {
                member: m,
                name: "Mara".into(),
                mac: KEY.sign(&code(), n, m, "Mara").unwrap(),
            };
            let out = room.handle(now + shift, id, proof, [0; 16]);
            run.check(now, &out);
            if let Some(i) = old {
                run.viewers.remove(i);
            }
            // A cursor from nowhere waits for its own number: it tests the start only.
            if next == Seq::MAX {
                let out = room.closed(now + shift, id);
                run.check(now, &out);
                run.viewers.retain(|v| v.id != id);
            }
        }
        for k in 0..run.viewers.len() {
            let (id, member) = (run.viewers[k].id, run.viewers[k].member);
            if !run.viewers[k].open {
                continue;
            }
            let n = [g.below(200) as u8; 16];
            let out = room.handle(now + shift, id, ClientMsg::Ping, n);
            let asked = out
                .iter()
                .any(|o| matches!(o, Out::Send(_, ServerMsg::WatchChallenge { .. })));
            run.check(now, &out);
            if asked {
                let m = MemberId(member);
                let mac = KEY.sign(&code(), n, m, "Mara").unwrap();
                let proof = ClientMsg::WatchProof {
                    member: m,
                    name: "Mara".into(),
                    mac,
                };
                let out = room.handle(now + shift, id, proof, [0; 16]);
                run.check(now, &out);
            }
        }
        // The server moves: another clock, and everybody comes back.
        if g.below(400) == 0 {
            moves += 1;
            let there = g.below(1 << 30);
            let bytes = room.export(now + shift);
            let bare = twin.export(now + shift);
            shift = there;
            room = RoomCore::import(cfg(), &bytes, now + shift).unwrap();
            twin = RoomCore::import(cfg(), &bare, now + shift).unwrap();
            room.pace_delivery(64 << 20);
            twin.pace_delivery(64 << 20);
            for v in &mut run.viewers {
                v.open = false;
            }
            let resume = run.created.keys().last().copied();
            both!(A, hello(Some(SeatToken([1; 16])), resume), [0; 16]);
            if b_here {
                both!(B, hello(Some(SeatToken([2; 16])), resume), [0; 16]);
            }
        }
        let a = room.tick(now + shift);
        let b = twin.tick(now + shift);
        assert_eq!(players(&a), players(&b), "seed {seed} at {now}");
        run.check(now, &a);
        for k in 0..run.viewers.len() {
            let id = run.viewers[k].id;
            let frames = [0, 1, 8, 256][g.below(4) as usize];
            let out = room.delivery_portion(now + shift, id, frames, 448 << 10, 8 << 20);
            run.check(now, &out);
        }
    }
    // The result, and then the last five seconds for whoever is still there.
    let tick = (run.created.len() as u32 - 1) * BUNDLE_TICKS;
    for c in [A, B] {
        if c == A || b_here {
            both!(
                c,
                ClientMsg::LiveHash(LiveHash {
                    tick,
                    hash: 17,
                    ended: true,
                    outcome: Some(sim::Outcome::Draw),
                    tally: None,
                }),
                [0; 16]
            );
        }
    }
    let over = room.phase() == RoomPhase::Over;
    let total = run.created.len() as Seq;
    let stop = now + DELAY + 1_500;
    let frozen = now;
    run.finished_at = over.then_some(frozen);
    while now < stop {
        now += 20;
        // Before the tail has run out, a viewer's line drops and they come back. A
        // member who wasn't watching at the end gets nothing.
        if over && now < frozen + DELAY - 100 && g.below(60) == 0 {
            let open: Vec<usize> = (0..run.viewers.len())
                .filter(|&k| run.viewers[k].open)
                .collect();
            if !open.is_empty() {
                let k = open[g.below(open.len() as u64) as usize];
                let (gone, member, next) = {
                    let v = &run.viewers[k];
                    (v.id, v.member, v.next)
                };
                let out = room.closed(now + shift, gone);
                run.check(now, &out);
                run.viewers.remove(k);
                let out = room.tick(now + shift);
                run.check(now, &out);
                for (m, known) in [(99, false), (member, true)] {
                    let id = ConnId(next_id);
                    next_id += 1;
                    let n = [next_id as u8; 16];
                    let ask = ClientMsg::Watch {
                        proto: PROTO_VERSION,
                        sim_id: 1,
                        room: code(),
                        resume_seq: next.checked_sub(1),
                    };
                    room.handle(now + shift, id, ask, n);
                    run.viewers.push(Viewer {
                        id,
                        member: m,
                        next,
                        open: true,
                    });
                    let mac = KEY.sign(&code(), n, MemberId(m), "Mara").unwrap();
                    let proof = ClientMsg::WatchProof {
                        member: MemberId(m),
                        name: "Mara".into(),
                        mac,
                    };
                    let out = room.handle(now + shift, id, proof, [0; 16]);
                    run.check(now, &out);
                    let v = run.viewers.last().unwrap();
                    assert_eq!(v.open, known, "seed {seed}: member {m} at the end");
                    if known {
                        run.returned += 1;
                    } else {
                        run.viewers.pop();
                    }
                }
            }
        }
        for k in 0..run.viewers.len() {
            let id = run.viewers[k].id;
            if run.viewers[k].open {
                if now % 500 < 20 {
                    let out = room.handle(now + shift, id, ClientMsg::Ping, [9; 16]);
                    run.check(now, &out);
                }
                let out = room.delivery_portion(now + shift, id, 512, 448 << 10, 8 << 20);
                run.check(now, &out);
            }
        }
        let out = room.tick(now + shift);
        run.check(now, &out);
    }
    if over {
        for v in run.viewers.iter().filter(|v| v.open) {
            assert!(run.completed.contains(&v.id));
            assert_eq!(v.next, total, "seed {seed}: a viewer missed the end");
        }
    }
    (run.logs, moves, over, run.returned)
}

#[test]
fn three_hundred_journeys_keep_the_delay() {
    let (mut logs, mut moves, mut ends, mut returned) = (0, 0, 0, 0);
    for seed in 1..=300 {
        let (l, m, over, back) = journey(seed);
        returned += back;
        logs += l;
        moves += m;
        ends += usize::from(over);
    }
    println!(
        "entries to viewers {logs}, server moves {moves}, results {ends}, returned in the last five seconds {returned}"
    );
    assert!(logs > 100_000 && moves > 100 && ends > 200 && returned > 200);
}

fn party() -> PartyCore {
    use PartyClientMsg::*;
    let mut p = PartyCore::new(PartyConfig::from_secret(PartySecret([3; 16])));
    for i in 1..=3u16 {
        let code = p.code().clone();
        p.handle(
            0,
            ConnId(i),
            Hello {
                proto: PARTY_PROTO_VERSION,
                code,
                token: None,
                secret: None,
                name: "Mara".into(),
            },
            [i as u8; 16],
        );
    }
    p.handle(
        0,
        A,
        AnnounceActivity {
            kind: ActivityKind::Game,
            room: code(),
            replacing: None,
        },
        [0; 16],
    );
    p.handle(
        0,
        A,
        OfferWatch {
            room: code(),
            ticket: TICKET,
        },
        [8; 16],
    );
    let call = p.next_watch_offer(1).unwrap();
    p.watch_confirmation(1, &call, 200, Some(0));
    for c in [A, B] {
        p.handle(10, c, SetPresence(Presence::InMatch), [0; 16]);
    }
    assert!(p.state().watchable && p.state().live_watch.is_some());
    p
}
fn told(out: &[PartyOut], to: ConnId) -> bool {
    out.iter()
        .any(|o| matches!(o, PartyOut::Send(c, PartyServerMsg::State(_)) if *c == to))
}

/// The page of a player sends these two at the result, in this order.
#[test]
fn the_party_does_not_tell_the_end_early() {
    use PartyClientMsg::*;
    let mut p = party();
    let mut out = p.handle(9_000, A, SetPresence(Presence::ReadingSummary), [0; 16]);
    out.extend(p.handle(
        9_000,
        A,
        ClearActivity {
            kind: ActivityKind::Game,
            room: code(),
        },
        [0; 16],
    ));
    assert!(
        !told(&out, ConnId(3)),
        "the viewer's party state changed at the result"
    );
}

#[test]
fn the_second_player_does_not_tell_the_end_early() {
    use PartyClientMsg::*;
    let mut p = party();
    p.handle(
        9_000,
        A,
        ClearActivity {
            kind: ActivityKind::Game,
            room: code(),
        },
        [0; 16],
    );
    p.handle(9_020, B, SetPresence(Presence::ReadingSummary), [0; 16]);
    assert_eq!(p.state().members[1].presence, Presence::InMatch);
}

#[test]
fn a_quick_way_back_to_the_lab_does_not_tell_the_end_early() {
    use PartyClientMsg::*;
    let mut p = party();
    p.handle(9_000, B, SetPresence(Presence::ReadingSummary), [0; 16]);
    p.handle(10_000, B, SetPresence(Presence::InLab), [0; 16]);
    assert_eq!(p.state().members[1].presence, Presence::InMatch);
}

/// The proof that lets a viewer return for the last five seconds.
#[test]
fn a_viewer_can_still_return_in_the_last_five_seconds() {
    use PartyClientMsg::*;
    let mut p = party();
    p.handle(
        9_000,
        A,
        ClearActivity {
            kind: ActivityKind::Game,
            room: code(),
        },
        [0; 16],
    );
    let out = p.handle(
        9_500,
        ConnId(3),
        SignWatch {
            room: code(),
            nonce: [1; 16],
        },
        [0; 16],
    );
    assert!(
        out.iter()
            .any(|o| matches!(o, PartyOut::Send(_, PartyServerMsg::WatchProof { .. })))
    );
}

fn clear() -> PartyClientMsg {
    PartyClientMsg::ClearActivity {
        kind: ActivityKind::Game,
        room: code(),
    }
}
fn sign() -> PartyClientMsg {
    PartyClientMsg::SignWatch {
        room: code(),
        nonce: [1; 16],
    }
}
fn signed(out: &[PartyOut]) -> bool {
    out.iter()
        .any(|o| matches!(o, PartyOut::Send(_, PartyServerMsg::WatchProof { .. })))
}

#[test]
fn a_party_that_moves_while_it_waits_still_clears_the_match() {
    let mut p = party();
    p.handle(9_000, A, clear(), [0; 16]);
    let bytes = p.export(11_000);
    let mut q = PartyCore::import(
        PartyConfig::from_secret(PartySecret([3; 16])),
        &bytes,
        500_000,
    )
    .unwrap();
    q.tick(502_999);
    assert_eq!(q.state().game, Some(code()));
    q.tick(503_000);
    assert_eq!(q.state().game, None);
}

#[test]
fn a_kicked_viewer_cannot_return_for_the_end() {
    let mut p = party();
    p.handle(9_000, A, clear(), [0; 16]);
    p.handle(9_100, A, PartyClientMsg::Kick(MemberId(3)), [5; 16]);
    assert!(!signed(&p.handle(9_200, ConnId(3), sign(), [0; 16])));
}

#[test]
fn a_new_room_during_the_wait_stays() {
    let mut p = party();
    p.handle(9_000, A, clear(), [0; 16]);
    let next = RoomCode("ABC234".into());
    let announce = PartyClientMsg::AnnounceActivity {
        kind: ActivityKind::Game,
        room: next.clone(),
        replacing: Some(code()),
    };
    p.handle(10_000, B, announce, [0; 16]);
    // A late clear of the old match, and time.
    p.handle(10_100, A, clear(), [0; 16]);
    p.tick(14_001);
    p.tick(16_000);
    assert_eq!(p.state().game, Some(next));
    assert!(!signed(&p.handle(16_001, ConnId(3), sign(), [0; 16])));
}

#[test]
fn a_new_match_within_the_wait_is_the_last_word() {
    use PartyClientMsg::*;
    let mut p = party();
    for (t, v) in [
        (9_000, Presence::ReadingSummary),
        (10_000, Presence::InLab),
        (11_000, Presence::InMatch),
    ] {
        p.handle(t, B, SetPresence(v), [0; 16]);
    }
    p.handle(13_000, B, Ping, [0; 16]);
    p.tick(14_500);
    assert_eq!(p.state().members[1].presence, Presence::InMatch);
}

fn viewer(r: &mut RoomCore, now: u64) -> ConnId {
    let id = ConnId(50);
    let ask = ClientMsg::Watch {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: code(),
        resume_seq: None,
    };
    r.handle(now, id, ask, [5; 16]);
    let mac = KEY.sign(&code(), [5; 16], MemberId(1), "Mara").unwrap();
    let proof = ClientMsg::WatchProof {
        member: MemberId(1),
        name: "Mara".into(),
        mac,
    };
    let out = r.handle(now, id, proof, [0; 16]);
    assert!(
        out.iter()
            .any(|o| matches!(o, Out::Send(c, ServerMsg::Welcome { .. }) if *c == id))
    );
    id
}
/// Everything the viewer receives from the last entry on, with its time. The
/// two hashes arrive 1.5 s after the room last closed a bundle.
fn ending(hashes: [u64; 2], page_first: bool) -> (u64, Vec<(u64, ServerMsg)>) {
    let mut r = live();
    r.handle(0, A, ClientMsg::Lobby(LobbyOp::Start), [7; 16]);
    let id = viewer(&mut r, 0);
    let mut got = vec![];
    for now in (50..=3_000).step_by(50) {
        for c in [A, B, id] {
            r.handle(now, c, ClientMsg::Ping, [1; 16]);
        }
        r.tick(now);
    }
    let end = 4_500;
    for (c, hash) in [A, B].into_iter().zip(hashes) {
        let h = LiveHash {
            tick: 180,
            hash,
            ended: true,
            outcome: Some(sim::Outcome::Draw),
            tally: None,
        };
        r.handle(end, c, ClientMsg::LiveHash(h), [0; 16]);
    }
    for now in (end..end + 8_000).step_by(10) {
        let mut out = vec![];
        if now % 1_000 == 0 {
            out = r.handle(now, id, ClientMsg::Ping, [1; 16]);
        }
        if page_first {
            out.extend(r.delivery_portion(now, id, 512, 448 << 10, 8 << 20));
        }
        out.extend(r.tick(now));
        out.extend(r.delivery_portion(now, id, 512, 448 << 10, 8 << 20));
        got.extend(out.into_iter().filter_map(|o| match o {
            Out::Send(c, m) if c == id && !matches!(m, ServerMsg::Pong) => Some((now, m)),
            _ => None,
        }));
    }
    (end, got)
}

#[test]
fn a_late_result_still_waits_five_seconds() {
    for page_first in [false, true] {
        let (end, got) = ending([17, 17], page_first);
        let last = got
            .iter()
            .rfind(|(_, m)| matches!(m, ServerMsg::Log { .. }))
            .unwrap()
            .0;
        assert!(last < end + 4_000, "the log ended long before the result");
        let setup: Vec<u64> = got
            .iter()
            .filter(|(_, m)| matches!(m, ServerMsg::LobbyState(_)))
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(setup.len(), 1);
        assert!(
            setup[0] >= end + DELAY,
            "result at {end}, told at {}",
            setup[0]
        );
    }
}

#[test]
fn a_split_is_never_shown_as_a_result() {
    for page_first in [false, true] {
        let (end, got) = ending([17, 18], page_first);
        assert!(
            !got.iter()
                .any(|(_, m)| matches!(m, ServerMsg::LobbyState(_)))
        );
        let split: Vec<u64> = got
            .iter()
            .filter(|(_, m)| matches!(m, ServerMsg::Desync { .. }))
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(split.len(), 1);
        assert!(split[0] >= end + DELAY);
    }
}
