//! Two rooms get the same players. One of them also gets extra connections that send whatever
//! they like. The players' room must come out the same.
use proto::*;
use std::collections::BTreeMap;

const TICKET: WatchTicket = WatchTicket([73; 16]);
fn key() -> WatchKey {
    let mut material = vec![0u8; 16];
    material.extend_from_slice(code().0.as_bytes());
    let hash = blake3::derive_key("artificers 2026 watch key v1", &material);
    WatchKey(hash[..16].try_into().unwrap())
}
const A: ConnId = ConnId(1);
const B: ConnId = ConnId(2);

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn bytes(&mut self) -> [u8; 16] {
        let mut b = [0; 16];
        b[..8].copy_from_slice(&self.next().to_le_bytes());
        b[8..].copy_from_slice(&self.next().to_le_bytes());
        b
    }
}
fn code() -> RoomCode {
    RoomCode("ABC234".into())
}
fn cfg() -> RoomConfig {
    RoomConfig::new(code(), RoomKind::Relay)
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
fn watch(resume_seq: Option<Seq>) -> ClientMsg {
    ClientMsg::Watch {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: code(),
        resume_seq,
    }
}
fn proof(nonce: [u8; 16], member: u16, name: &str) -> ClientMsg {
    let member = MemberId(member);
    ClientMsg::WatchProof {
        member,
        name: name.into(),
        mac: key().sign(&code(), nonce, member, name).unwrap(),
    }
}
fn playing() -> RoomCore {
    let mut r = RoomCore::new(cfg());
    for c in [A, B] {
        r.handle(0, c, hello(None, Role::Player), [c.0 as u8; 16]);
    }
    r.handle(0, A, ClientMsg::WantWatchTicket, TICKET.0);
    assert_eq!(r.set_watch_key(&TICKET, key()), 200);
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
fn any_message(g: &mut Rng, start: &SeatStart) -> ClientMsg {
    use ClientMsg::*;
    let seat = SeatId(g.below(4) as u8);
    let hash = BlobHash(u128::from(g.next()));
    let frames = Frames(vec![(TickInput::default(), 1 + g.below(4) as u16)]);
    match g.below(24) {
        0 => hello(None, Role::Player),
        1 => hello(Some(SeatToken(g.bytes())), Role::Player),
        2 => hello(None, Role::Spectator),
        3 => Lobby(LobbyOp::Start),
        4 => Lobby(LobbyOp::Kick(seat)),
        5 => Lobby(LobbyOp::AddLocalSeat),
        6 => Blob {
            hash,
            offset: g.next() as u32,
            bytes: vec![1; 40],
        },
        7 => Input {
            seat,
            turn: g.below(4) as u32,
            frames,
        },
        8 => TurnHash(proto::TurnHash {
            turn: g.below(4) as u32,
            tick: 1,
            hash: 9,
            next_seat: None,
        }),
        9 => Concede(seat),
        10 => Ephemeral(vec![1]),
        11 => LiveInput { seat, frames },
        12 => LiveHash(proto::LiveHash {
            tick: g.next() as u32,
            hash: 1,
            ended: true,
            outcome: Some(sim::Outcome::Draw),
            tally: None,
        }),
        13 => EnterSeat {
            start: Box::new(start.clone()),
            at: None,
        },
        14 => LeaveSeat(seat),
        15 => SnapshotBegin {
            transfer_id: 1,
            tick: 1,
            total_len: u32::MAX,
            hash,
        },
        16 => SnapshotChunk {
            transfer_id: 1,
            offset: u32::MAX,
            bytes: vec![1],
        },
        17 => SnapshotReject { transfer_id: 1 },
        18 => ResetEpoch,
        19 => TabHidden(true),
        20 => WantWatchTicket,
        21 => Lobby(LobbyOp::SetName("Bo".into())),
        22 => watch(Some(u32::MAX)),
        _ => proof(g.bytes(), 1 + g.below(12) as u16, "Mara"),
    }
}
/// What the players hear, without the list of names.
fn heard(out: &[Out], players: &[ConnId]) -> Vec<Out> {
    out.iter()
        .filter(|o| match o {
            Out::Send(_, ServerMsg::Watchers(_)) => false,
            Out::Send(c, _) | Out::Close(c) => players.contains(c),
        })
        .cloned()
        .collect()
}

fn member_of(c: ConnId) -> u16 {
    1 + c.0 % 11
}

#[derive(Default)]
struct Extras {
    /// The last nonce of each, answered or not.
    nonce: BTreeMap<ConnId, [u8; 16]>,
    /// Proofs that were signed and not yet used.
    held: BTreeMap<ConnId, ClientMsg>,
    inside: BTreeMap<ConnId, ()>,
    names: usize,
    most: usize,
    joined: u32,
}
impl Extras {
    fn see(&mut self, out: &[Out], players: &[ConnId]) {
        for o in out {
            match o {
                Out::Send(c, m) if !players.contains(c) => match m {
                    ServerMsg::WatchChallenge { nonce } => {
                        self.nonce.insert(*c, *nonce);
                    }
                    ServerMsg::Welcome { seat, token, .. } => {
                        assert!(seat.is_none() && token.is_none());
                        // One place for each member.
                        let member = member_of(*c);
                        assert!(self.inside.keys().all(|o| member_of(*o) != member));
                        self.inside.insert(*c, ());
                        self.nonce.remove(c);
                        self.joined += 1;
                    }
                    ServerMsg::Ephemeral { .. }
                    | ServerMsg::ClaimToken { .. }
                    | ServerMsg::WatchTicket(_) => panic!("{m:?}"),
                    ServerMsg::Error { .. } | ServerMsg::Pong => {}
                    _ => assert!(self.inside.contains_key(c), "{c:?} heard {m:?}"),
                },
                Out::Close(c) => {
                    self.nonce.remove(c);
                    self.held.remove(c);
                    self.inside.remove(c);
                }
                Out::Send(_, ServerMsg::Watchers(n)) => self.names = n.len(),
                Out::Send(..) => {}
            }
        }
        self.most = self.most.max(self.inside.len());
        assert!(self.inside.len() <= 8);
    }
}

fn run(seed: u64) -> (u32, usize) {
    let mut g = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut plain = playing();
    let mut busy = plain.clone();
    let LogEntry::Start(start) = plain.log()[0].clone() else {
        panic!()
    };
    let mut ids = [A, B];
    let mut next = 100u16;
    let mut now = 0u64;
    let mut x = Extras::default();
    let mut extras: Vec<ConnId> = Vec::new();
    // From here on nobody signs any more.
    let last_signature = 200_000 + g.below(60_000);
    while now < last_signature + 130_000 {
        now += [0, 1, 40, 700, 2_500][g.below(5) as usize];
        // The players, the same in both rooms.
        let p = g.below(2) as usize;
        let id = ids[p];
        let fresh = g.bytes();
        let msg = match g.below(14) {
            0..=4 => match plain.phase() {
                RoomPhase::Playing { turn, active } => ClientMsg::Input {
                    seat: active,
                    turn,
                    frames: Frames(vec![(TickInput::default(), 4)]),
                },
                _ => ClientMsg::Ping,
            },
            5..=8 => match plain.phase() {
                RoomPhase::Playing { turn, active } => ClientMsg::TurnHash(TurnHash {
                    turn,
                    tick: 1,
                    hash: 7,
                    next_seat: Some(SeatId(1 - active.0)),
                }),
                _ => ClientMsg::Ping,
            },
            9 => ClientMsg::Ephemeral(vec![7]),
            10 => ClientMsg::WantWatchTicket,
            _ => ClientMsg::Ping,
        };
        for (k, id) in ids.into_iter().enumerate() {
            let m = if id == ids[p] && k == p {
                msg.clone()
            } else {
                ClientMsg::Ping
            };
            let one = plain.handle(now, id, m.clone(), fresh);
            let two = busy.handle(now, id, m, fresh);
            assert_eq!(heard(&one, &ids), heard(&two, &ids));
            x.see(&two, &ids);
        }
        if g.below(60) == 0 {
            // A reload.
            let new = ConnId(next);
            next += 1;
            let again = hello(Some(SeatToken([p as u8 + 1; 16])), Role::Player);
            for closed_first in [true, false] {
                let (one, two) = if closed_first {
                    (plain.closed(now, id), busy.closed(now, id))
                } else {
                    ids[p] = new;
                    (
                        plain.handle(now, new, again.clone(), fresh),
                        busy.handle(now, new, again.clone(), fresh),
                    )
                };
                assert_eq!(heard(&one, &ids), heard(&two, &ids));
                x.see(&two, &ids);
            }
        }
        // The others, in one room only.
        for _ in 0..g.below(12) {
            extras.retain(|e| x.nonce.contains_key(e) || x.inside.contains_key(e));
            if extras.len() < 24 {
                extras.push(ConnId(next));
                next += 1;
            }
            let i = g.below(extras.len() as u64) as usize;
            let id = extras[i];
            let member = member_of(id);
            let fresh = g.bytes();
            let inside = x.inside.contains_key(&id);
            let known = inside || x.nonce.contains_key(&id);
            // Those inside rarely do something that throws them out.
            let roll = match g.below(40) {
                r @ 0..=3 if inside && g.below(12) > 0 => r + 30,
                r => r,
            };
            let out = match roll {
                0 => {
                    let out = busy.closed(now, id);
                    x.see(&out, &ids);
                    x.see(&[Out::Close(id)], &ids);
                    Vec::new()
                }
                1 => busy.handle_bytes(now, id, &g.bytes()[..g.0 as usize % 16], fresh),
                2 => busy.handle(now, id, any_message(&mut g, &start.seats[0]), fresh),
                3 => {
                    // Somebody else's proof.
                    let other = x.held.values().next().cloned().unwrap_or(ClientMsg::Ping);
                    busy.handle(now, id, other, fresh)
                }
                4..=16 if known => {
                    if let Some(n) = x.nonce.get(&id)
                        && now <= last_signature
                    {
                        x.held.insert(id, proof(*n, member, "Mara"));
                    }
                    Vec::new()
                }
                17..=20 if known => match x.held.remove(&id) {
                    Some(m) => {
                        x.nonce.remove(&id);
                        busy.handle(now, id, m, fresh)
                    }
                    None => Vec::new(),
                },
                _ if known => busy.handle(now, id, ClientMsg::Ping, fresh),
                _ => {
                    let resume = (g.below(2) == 0).then(|| g.next() as u32 % 600);
                    busy.handle(now, id, watch(resume), fresh)
                }
            };
            x.see(&out, &ids);
        }
        // Everybody inside stays awake.
        for id in x.inside.keys().copied().collect::<Vec<_>>() {
            let out = busy.handle(now, id, ClientMsg::Ping, g.bytes());
            x.see(&out, &ids);
        }
        let one = plain.tick(now);
        let budget = g.below(65) as usize;
        let two = busy.tick_with_replay_budget(now, |c| {
            if ids.contains(&c) {
                LIVE_REPLAY_PAGE_ENTRIES
            } else {
                budget
            }
        });
        assert_eq!(heard(&one, &ids), heard(&two, &ids));
        x.see(&two, &ids);
        assert_eq!(plain.export(now), busy.export(now));
        assert_eq!(plain.lobby(), busy.lobby());
        assert_eq!(plain.deadline(), busy.deadline());
        assert_eq!(busy.player_connections(), plain.player_connections());
        assert_eq!(x.names, x.inside.len(), "every one is listed");
        if now >= last_signature + 120_000 {
            // Nobody signs any more, so nobody may be left.
            assert!(x.inside.is_empty(), "{now} {last_signature}");
        }
    }
    (x.joined, x.most)
}

#[test]
fn the_players_room_is_the_same_with_and_without_others() {
    let (mut joined, mut most) = (0, 0);
    for seed in 1..=150 {
        let (j, m) = run(seed);
        joined += j;
        most = most.max(m);
    }
    println!("joined {joined}, at most {most} at once");
    assert!(joined > 1000 && most == 8);
}

#[test]
fn altered_handoffs_are_refused_or_usable() {
    let mut g = Rng(77);
    let room = playing().export(0);
    let (mut taken, mut refused) = (0, 0);
    for _ in 0..30_000 {
        let mut b = room.clone();
        for _ in 0..1 + g.below(3) {
            let i = 8 + g.below(b.len() as u64 - 8) as usize;
            b[i] = g.next() as u8;
        }
        if g.below(10) == 0 {
            b.truncate(g.below(b.len() as u64) as usize);
        }
        let now = 5;
        let Ok(mut r) = RoomCore::import(cfg(), &b, now) else {
            refused += 1;
            continue;
        };
        taken += 1;
        let t = now + 3;
        r.handle(t, A, hello(Some(SeatToken([1; 16])), Role::Player), [1; 16]);
        r.handle(
            t,
            B,
            ClientMsg::Watch {
                proto: PROTO_VERSION,
                sim_id: 1,
                room: code(),
                resume_seq: Some(u32::MAX),
            },
            [2; 16],
        );
        r.handle(t, B, proof([2; 16], u16::MAX, "Mara"), [3; 16]);
        r.handle(t, A, ClientMsg::WantWatchTicket, [4; 16]);
        r.tick(t);
        r.tick(1_000_000_000);
        let _ = r.export(t);
    }
    println!("taken {taken}, refused {refused}");
    assert!(taken > 100 && refused > 100);
}

#[test]
fn a_friend_gets_a_place_in_the_end() {
    let mut r = playing();
    let mut next = 100u16;
    let mut others = Vec::new();
    let mut inside = false;
    for now in (0..300_000u64).step_by(100) {
        for c in [A, B] {
            r.handle(now, c, ClientMsg::Ping, [0; 16]);
        }
        let out = r.tick(now);
        others.retain(|c| !out.contains(&Out::Close(*c)));
        while others.len() < 4 {
            let id = ConnId(next);
            next += 1;
            if r.handle(now, id, watch(None), [1; 16])
                .contains(&Out::Close(id))
            {
                break;
            }
            others.push(id);
        }
        if now % 2_000 == 500 {
            let id = ConnId(next);
            next += 1;
            r.handle(now, id, watch(None), [2; 16]);
            let out = r.handle(now, id, proof([2; 16], 1, "Mara"), [0; 16]);
            inside |= !out.contains(&Out::Close(id));
        }
    }
    assert!(
        inside,
        "none of 150 tries, against {} connections",
        next - 250
    );
}

fn party(p: &mut PartyCore, now: u64, id: u16, msg: PartyClientMsg, n: u8) -> Vec<PartyOut> {
    p.handle(now, ConnId(id), msg, [n; 16])
}
fn party_with_a_match() -> PartyCore {
    let mut p = PartyCore::new(PartyConfig::from_secret(PartySecret([5; 16])));
    for (id, name) in [(1, "Ada"), (2, "Mara")] {
        let hello = join(&p, name);
        party(&mut p, 0, id, hello, id as u8);
    }
    let room = code();
    let kind = ActivityKind::Game;
    party(
        &mut p,
        0,
        1,
        PartyClientMsg::AnnounceActivity {
            kind,
            room: room.clone(),
            replacing: None,
        },
        0,
    );
    party(
        &mut p,
        0,
        1,
        PartyClientMsg::OfferWatch {
            room,
            ticket: TICKET,
        },
        0,
    );
    let call = p.next_watch_offer(0).unwrap();
    assert_eq!(call.key, key());
    p.watch_result(&call, 200);
    assert!(p.state().watchable);
    p
}
fn join(p: &PartyCore, name: &str) -> PartyClientMsg {
    PartyClientMsg::Hello {
        proto: PARTY_PROTO_VERSION,
        code: p.code().clone(),
        token: None,
        secret: None,
        name: name.into(),
    }
}
fn signed(p: &mut PartyCore, now: u64, id: u16, nonce: [u8; 16]) -> Option<ClientMsg> {
    party(
        p,
        now,
        id,
        PartyClientMsg::SignWatch {
            room: code(),
            nonce,
        },
        0,
    )
    .into_iter()
    .find_map(|o| match o {
        PartyOut::Send(
            _,
            PartyServerMsg::WatchProof {
                member, name, mac, ..
            },
        ) => Some(ClientMsg::WatchProof { member, name, mac }),
        _ => None,
    })
}

#[test]
fn four_new_members_get_in_at_once() {
    let mut p = party_with_a_match();
    let mut r = playing();
    let mut live = Vec::new();
    let mut memberships = 0;
    let mut proofs = 0;
    for i in 0..10u16 {
        let guest = 10 + i;
        let msg = join(&p, "Zed");
        party(&mut p, 0, guest, msg, 50 + i as u8);
        let mut n = 0;
        for k in 0..5u16 {
            let id = ConnId(100 + 5 * i + k);
            let nonce = [id.0 as u8; 16];
            if let Some(proof) = signed(&mut p, 0, guest, nonce) {
                r.handle(0, id, watch(None), nonce);
                let out = r.handle(0, id, proof, [0; 16]);
                assert!(
                    out.iter()
                        .any(|o| matches!(o, Out::Send(_, ServerMsg::Welcome { .. })))
                );
                live.retain(|c| !out.contains(&Out::Close(*c)));
                live.push(id);
                n += 1;
            }
        }
        if n != 0 {
            assert_eq!(n, 4);
            memberships += 1;
        }
        proofs += n;
        if i < 9 {
            party(&mut p, 0, guest, PartyClientMsg::Leave, 0);
        }
    }
    assert_eq!((memberships, proofs, live.len()), (4, 16, 4));
    assert!(signed(&mut p, 59_999, 19, [91; 16]).is_none());
    for _ in 0..4 {
        assert!(signed(&mut p, 60_000, 19, [92; 16]).is_some());
    }
    assert!(signed(&mut p, 60_000, 19, [93; 16]).is_none());
}
#[test]
fn one_guest_takes_at_most_six_places() {
    let mut p = party_with_a_match();
    let mut r = playing();
    let mut admitted = 0;
    for i in 0..=120u16 {
        let now = u64::from(i) * 1000;
        for id in 100..100 + i {
            r.handle(now, ConnId(id), ClientMsg::Ping, [1; 16]);
        }
        let guest = 100 + i;
        let msg = join(&p, "Zed");
        party(&mut p, now, guest, msg, 20 + i as u8);
        let nonce = [i as u8; 16];
        if let Some(proof) = signed(&mut p, now, guest, nonce) {
            let c = ConnId(guest);
            r.handle(now, c, watch(None), nonce);
            let out = r.handle(now, c, proof, [0; 16]);
            assert!(
                out.iter()
                    .any(|m| matches!(m, Out::Send(_, ServerMsg::Welcome { .. })))
            );
            admitted += 1;
        }
        party(&mut p, now, guest, PartyClientMsg::Leave, 0);
    }
    assert_eq!(admitted, 6);
}

/// The creator leaves the party by the leader's hand.
#[test]
fn a_kicked_creator_cannot_admit_anyone() {
    let mut p = party_with_a_match();
    party(&mut p, 0, 1, PartyClientMsg::TransferLeader(MemberId(2)), 0);
    let mut r = playing();
    let friend = ConnId(100);
    r.handle(0, friend, watch(None), [1; 16]);
    let m = signed(&mut p, 0, 2, [1; 16]).unwrap();
    assert!(
        !r.handle(0, friend, m, [0; 16])
            .contains(&Out::Close(friend))
    );
    party(&mut p, 0, 2, PartyClientMsg::Kick(MemberId(1)), 9);
    assert!(signed(&mut p, 1, 1, [2; 16]).is_none());
    let other = ConnId(101);
    r.handle(1, other, watch(None), [2; 16]);
    let out = r.handle(
        1,
        other,
        ClientMsg::WatchProof {
            member: MemberId(2),
            name: "Mara".into(),
            mac: WatchKey(TICKET.0)
                .sign(&code(), [2; 16], MemberId(2), "Mara")
                .unwrap(),
        },
        [0; 16],
    );
    let (let_in, friend_out) = (
        !out.contains(&Out::Close(other)),
        out.contains(&Out::Close(friend)),
    );
    assert_eq!((let_in, friend_out), (false, false), "let in, friend out");
}
