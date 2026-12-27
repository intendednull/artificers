//! The whole way of a ticket, with servers that move, answers that get lost or come late, and
//! members who offer what they like.
use proto::*;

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
    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
    fn bytes(&mut self) -> [u8; 16] {
        let mut b = [0; 16];
        b[..8].copy_from_slice(&self.next().to_le_bytes());
        b[8..].copy_from_slice(&self.next().to_le_bytes());
        b
    }
}
fn code(s: &str) -> RoomCode {
    RoomCode(s.into())
}
const GAME: &str = "ABC234";
const OTHER: &str = "BCD345";
const NAMES: [&str; 5] = ["Ada", "Mara", "Zed", "Yan", "Xim"];

struct World {
    g: Rng,
    now: u64,
    room: RoomCore,
    /// Each server has a clock of its own.
    room_clock: u64,
    room_conn: u16,
    party: PartyCore,
    party_clock: u64,
    party_conn: u16,
    tokens: Vec<Option<MemberToken>>,
    conns: Vec<ConnId>,
    ids: Vec<MemberId>,
    ticket: Option<WatchTicket>,
    last_offer: u64,
    /// The one call under way: when it ends and with what.
    call: Option<(u64, WatchOffer, u16)>,
    key: Option<WatchKey>,
    calls: Vec<u64>,
    moves: u32,
}

impl World {
    fn new(seed: u64) -> World {
        let mut room = RoomCore::new(RoomConfig::new(code(GAME), RoomKind::Relay));
        for i in 1..=2u8 {
            room.handle(0, ConnId(i.into()), hello(Some(i), true), [i; 16]);
        }
        let level = BlobHash(17);
        room.handle(
            0,
            ConnId(1),
            ClientMsg::Lobby(LobbyOp::SetLevel(level)),
            [0; 16],
        );
        for i in 1..=2 {
            for op in [LobbyOp::BlobOk(level), LobbyOp::SetReady(true)] {
                room.handle(0, ConnId(i), ClientMsg::Lobby(op), [0; 16]);
            }
        }
        room.handle(0, ConnId(1), ClientMsg::Lobby(LobbyOp::Start), [0; 16]);
        assert!(matches!(room.phase(), RoomPhase::Playing { .. }));
        let mut w = World {
            g: Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
            now: 0,
            room,
            room_clock: 1000,
            room_conn: 10,
            party: PartyCore::new(PartyConfig::from_secret(PartySecret([5; 16]))),
            party_clock: 77,
            party_conn: 1,
            tokens: vec![None; NAMES.len()],
            conns: vec![ConnId(0); NAMES.len()],
            ids: vec![MemberId(0); NAMES.len()],
            ticket: None,
            last_offer: 0,
            call: None,
            key: None,
            calls: Vec::new(),
            moves: 0,
        };
        w.room.tick(w.room_clock);
        w.players_return();
        for i in 0..NAMES.len() {
            w.member_joins(i);
        }
        w.announce(0, GAME);
        w
    }
    fn page(&self, bytes: &[u8]) {
        if let Some(k) = &self.key {
            assert!(!bytes.windows(16).any(|b| b == k.0), "a page got the key");
        }
    }
    fn send_to_room(&mut self, id: ConnId, m: ClientMsg) -> Vec<Out> {
        let fresh = self.g.bytes();
        let out = self.room.handle(self.now + self.room_clock, id, m, fresh);
        for o in &out {
            if let Out::Send(_, m) = o {
                self.page(&encode(m));
            }
        }
        out
    }
    fn send_to_party(&mut self, i: usize, m: PartyClientMsg) -> Vec<PartyOut> {
        let fresh = self.g.bytes();
        let id = self.conns[i];
        let out = self.party.handle(self.now + self.party_clock, id, m, fresh);
        self.heard(&out);
        out
    }
    fn heard(&self, out: &[PartyOut]) {
        for o in out {
            if let PartyOut::Send(_, m) = o {
                self.page(&encode(m));
            }
        }
    }
    fn players_return(&mut self) {
        for i in 1..=2u8 {
            self.room_conn += 1;
            let id = ConnId(self.room_conn);
            let out = self.send_to_room(id, hello(Some(i), false));
            // A token takeover can first close the older socket.
            assert!(
                out.iter()
                    .any(|o| matches!(o, Out::Send(c, ServerMsg::Welcome { .. }) if *c == id))
            );
            if i == 1 {
                let out = self.send_to_room(id, ClientMsg::WantWatchTicket);
                let Out::Send(_, ServerMsg::WatchTicket(t)) = &out[0] else {
                    panic!("{out:?}")
                };
                assert!(self.ticket.as_ref().is_none_or(|old| old == t));
                self.ticket = Some(t.clone());
            }
        }
    }
    fn member_joins(&mut self, i: usize) {
        self.conns[i] = ConnId(self.party_conn);
        self.party_conn += 1;
        let m = PartyClientMsg::Hello {
            proto: PARTY_PROTO_VERSION,
            code: self.party.code().clone(),
            token: self.tokens[i].clone(),
            secret: None,
            name: NAMES[i].into(),
        };
        let out = self.send_to_party(i, m);
        let welcome = out.iter().find_map(|o| match o {
            PartyOut::Send(
                _,
                PartyServerMsg::Welcome {
                    token, member_id, ..
                },
            ) => Some((token.clone(), *member_id)),
            _ => None,
        });
        let (token, id) = welcome.expect("member did not receive Welcome");
        self.tokens[i] = Some(token);
        self.ids[i] = id;
    }
    fn announce(&mut self, i: usize, room: &str) {
        let replacing = self.party.state().game;
        self.send_to_party(
            i,
            PartyClientMsg::AnnounceActivity {
                kind: ActivityKind::Game,
                room: code(room),
                replacing,
            },
        );
    }
    fn awake(&mut self) {
        let out = self.room.tick(self.now + self.room_clock);
        drop(out);
        let t = self.now + self.party_clock;
        let out = self.party.tick(t);
        self.heard(&out);
        for i in 0..NAMES.len() {
            if self.tokens[i].is_some() {
                self.send_to_party(i, PartyClientMsg::Ping);
            }
        }
        for k in [1, 0] {
            let id = ConnId(self.room_conn - k);
            self.send_to_room(id, ClientMsg::Ping);
        }
    }
    fn room_moves(&mut self) {
        self.moves += 1;
        let bytes = self.room.export(self.now + self.room_clock);
        self.room_clock = self.g.below(1_000_000);
        let t = self.now + self.room_clock;
        let cfg = RoomConfig::new(code(GAME), RoomKind::Relay);
        self.room = RoomCore::import(cfg, &bytes, t).unwrap();
        self.players_return();
    }
    fn party_moves(&mut self) {
        self.moves += 1;
        let bytes = self.party.export(self.now + self.party_clock);
        self.party_clock = self.g.below(1_000_000);
        let cfg = PartyConfig::new(self.party.code().clone(), self.party.secret().clone());
        self.party = PartyCore::import(cfg, &bytes, self.now + self.party_clock).unwrap();
        // The answer to a call under way never arrives.
        self.call = None;
        for i in 0..NAMES.len() {
            if self.tokens[i].is_some() {
                self.member_joins(i);
            }
        }
    }
    /// The party's server: one call at a time.
    fn server(&mut self, rough: bool) {
        let t = self.now + self.party_clock;
        if let Some((at, offer, status)) = self.call.clone()
            && self.now >= at
        {
            self.call = None;
            let out = self.party.watch_result(&offer, status);
            self.heard(&out);
        }
        if self.call.is_some() {
            return;
        }
        let Some(offer) = self.party.next_watch_offer(t) else {
            return;
        };
        self.calls.push(self.now);
        let mut status = 503;
        if offer.room == code(GAME) {
            let same = self.key.get_or_insert(offer.key.clone());
            assert_eq!(*same, offer.key, "one room, one key");
            if !(rough && self.g.one_in(3)) {
                status = self.room.set_watch_key(&offer.ticket, offer.key.clone());
                let right = Some(&offer.ticket) == self.ticket.as_ref();
                assert_eq!(status, if right { 200 } else { 403 });
                if rough && self.g.one_in(3) {
                    status = 503;
                }
            }
        } else if self.g.one_in(2) {
            // Somebody's own room, with the right ticket.
            status = 200;
        }
        let wait = if rough { self.g.below(1500) } else { 20 };
        self.call = Some((self.now + wait, offer, status));
    }
    /// The page of the room's creator.
    fn creator_page(&mut self) {
        let s = self.party.state();
        if self.tokens[0].is_some()
            && s.game == Some(code(GAME))
            && !s.watchable
            && self.now >= self.last_offer + 10_000
        {
            self.last_offer = self.now;
            let ticket = self.ticket.clone().unwrap();
            self.send_to_party(
                0,
                PartyClientMsg::OfferWatch {
                    room: code(GAME),
                    ticket,
                },
            );
        }
    }
    /// A friend asks the room, the party signs, the room decides.
    fn watch(&mut self, i: usize) -> bool {
        self.room_conn += 1;
        let id = ConnId(self.room_conn);
        let out = self.send_to_room(
            id,
            ClientMsg::Watch {
                proto: PROTO_VERSION,
                sim_id: 1,
                room: code(GAME),
                resume_seq: None,
            },
        );
        let Out::Send(_, ServerMsg::WatchChallenge { nonce }) = out[0].clone() else {
            panic!("{out:?}")
        };
        let signed = self.send_to_party(
            i,
            PartyClientMsg::SignWatch {
                room: code(GAME),
                nonce,
            },
        );
        let proof = signed.into_iter().find_map(|o| match o {
            PartyOut::Send(
                _,
                PartyServerMsg::WatchProof {
                    member, name, mac, ..
                },
            ) => Some(ClientMsg::WatchProof { member, name, mac }),
            _ => None,
        });
        let inside = match proof {
            Some(m) => {
                let out = self.send_to_room(id, m);
                out.iter()
                    .any(|o| matches!(o, Out::Send(c, ServerMsg::Welcome { .. }) if *c == id))
            }
            None => false,
        };
        self.room.closed(self.now + self.room_clock, id);
        self.room_conn -= 1;
        inside
    }
}
fn hello(who: Option<u8>, first: bool) -> ClientMsg {
    ClientMsg::Hello {
        proto: PROTO_VERSION,
        sim_id: 1,
        room: code(GAME),
        token: who.filter(|_| !first).map(|i| SeatToken([i; 16])),
        name: "Ada".into(),
        role: Role::Player,
        resume_seq: None,
    }
}

fn journey(seed: u64) -> (u32, usize, bool) {
    let mut w = World::new(seed);
    let mut early = false;
    // Everything happens, in any order.
    while w.now < 150_000 {
        w.now += [50, 300, 900, 1700][w.g.below(4) as usize];
        w.awake();
        w.creator_page();
        if w.g.one_in(60) {
            w.room_moves();
        }
        if w.g.one_in(60) {
            w.party_moves();
        }
        for i in 2..NAMES.len() {
            match w.g.below(30) {
                0..=8 => {
                    let room = w.party.state().game.unwrap_or(code(GAME));
                    let ticket = WatchTicket(w.g.bytes());
                    w.send_to_party(i, PartyClientMsg::OfferWatch { room, ticket });
                }
                9 => w.announce(i, OTHER),
                10..=11 => w.announce(i, GAME),
                12 => {
                    let room = w.party.state().game.unwrap_or(code(GAME));
                    let kind = ActivityKind::Game;
                    w.send_to_party(i, PartyClientMsg::ClearActivity { kind, room });
                }
                _ => {}
            }
        }
        w.server(true);
        early |= w.party.state().watchable && w.party.state().game == Some(code(GAME));
    }
    // Calm again, but wrong tickets keep coming.
    w.announce(1, GAME);
    let end = w.now + 60_000;
    while w.now < end {
        w.now += 500;
        w.awake();
        w.creator_page();
        for i in 2..NAMES.len() {
            let ticket = WatchTicket(w.g.bytes());
            w.send_to_party(
                i,
                PartyClientMsg::OfferWatch {
                    room: code(GAME),
                    ticket,
                },
            );
        }
        w.server(false);
    }
    assert!(w.party.state().watchable, "seed {seed}: never ready");
    assert!(w.watch(1), "seed {seed}: the friend stays outside");
    for pair in w.calls.windows(2) {
        assert!(pair[1] - pair[0] >= 900, "{pair:?}");
    }
    // Without the creator it goes on, and the creator has nothing left.
    let gone = w.ids[0];
    let leader = w.party.state().leader;
    let l = w.ids.iter().position(|id| *id == leader).unwrap();
    if l == 0 {
        w.send_to_party(0, PartyClientMsg::TransferLeader(w.ids[1]));
        w.send_to_party(1, PartyClientMsg::Kick(gone));
    } else {
        w.send_to_party(l, PartyClientMsg::Kick(gone));
    }
    assert!(!w.watch(0));
    w.tokens[0] = None;
    w.party_moves();
    w.room_moves();
    w.now += 6_000;
    assert!(w.watch(1), "seed {seed}: after the creator is gone");
    (w.moves, w.calls.len(), early)
}

#[test]
fn a_ticket_arrives_whatever_moves() {
    let (mut moves, mut calls, mut early) = (0, 0, 0);
    for seed in 1..=300 {
        let (m, c, e) = journey(seed);
        moves += m;
        calls += c;
        early += u32::from(e);
    }
    println!("{moves} moves, {calls} calls, {early} of 300 ready in between");
    assert!(moves > 600 && calls > 3000 && early > 100);
}
