//! A page older than the server, played against real rooms: it is refused, tries again with the party or by
//! code, and is reloaded. The player must then sit in the room exactly once.

use std::cell::Cell;
use std::collections::BTreeMap;

use super::*;
use crate::relay_link::{Endpoint, set_endpoint};
use proto::ClientMsg;

const ROOM: &str = "HERE22";
const OTHER: &str = "ELSE22";
type Rooms = Rc<RefCell<BTreeMap<&'static str, RoomHost<Loopback>>>>;

/// Sends what an older page would: its `Hello` names the protocol before this one.
struct Older(Loopback);

impl net::Transport for Older {
    fn send(&mut self, bytes: &[u8]) -> Result<(), net::SendError> {
        let mut msg = proto::decode_client(bytes);
        if let Ok(ClientMsg::Hello { proto: sent, .. }) = &mut msg {
            *sent -= 1;
        }
        match msg {
            Ok(msg) => self.0.send(&proto::encode(&msg)),
            Err(_) => self.0.send(bytes),
        }
    }
    fn poll(&mut self) -> Option<net::TransportEvent> {
        self.0.poll()
    }
    fn close(&mut self) {
        self.0.close();
    }
}

struct Server {
    rooms: Rooms,
    outdated: Rc<Cell<bool>>,
}

impl Endpoint for Server {
    fn create(&mut self) {}
    fn poll_create(&mut self) -> Option<Result<String, String>> {
        Some(Ok(OTHER.into()))
    }
    fn connect(&mut self, code: &str) -> AnyTransport {
        let (page, end) = Loopback::pair();
        let mut rooms = self.rooms.borrow_mut();
        let room = rooms.get_mut(code).expect("a room of this test");
        assert!(room.accept(end).is_some());
        if self.outdated.get() {
            AnyTransport(Box::new(Older(page)))
        } else {
            AnyTransport(Box::new(page))
        }
    }
}

/// Mara's room with her in it, and Theo's page.
struct Evening {
    rooms: Rooms,
    outdated: Rc<Cell<bool>>,
    mara: Net,
    theo: Core,
    now: u64,
}

fn stored() -> Option<(String, String)> {
    crate::seat_storage::load().map(|(room, token)| (room, token.to_hex()))
}

impl Evening {
    /// Theo sits in Mara's lobby, or in the match she has started.
    fn new(started: Option<MatchMode>) -> Evening {
        crate::seat_storage::clear();
        NET.with(|n| *n.borrow_mut() = None);
        let open = |code: &str| {
            let cfg = RoomConfig::new(RoomCode(code.into()), RoomKind::Relay);
            RoomHost::new(cfg, same_every_run(code))
        };
        let mut here = open(ROOM);
        let mara = connect_relay_peer(&mut here, ROOM, "Mara");
        let other = open(OTHER);
        let rooms: Rooms = Rc::new(RefCell::new(BTreeMap::from([(ROOM, here), (OTHER, other)])));
        let outdated = Rc::new(Cell::new(false));
        set_endpoint(Box::new(Server {
            rooms: Rc::clone(&rooms),
            outdated: Rc::clone(&outdated),
        }));
        let mut e = Evening {
            rooms,
            outdated,
            mara,
            theo: Core::with_mode(Mode::Real),
            now: wall_ms(),
        };
        e.run(20);
        let (_, blob) = level_table().first().expect("starter level").clone();
        e.mara.session.set_level(blob).unwrap();
        e.join(ROOM);
        assert_eq!(screen(&e.theo), "screen.lobby_room");
        if let Some(mode) = started {
            let mut cfg = e.mara.session.lobby().unwrap().config.clone();
            cfg.mode = mode;
            e.mara.session.lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
            e.run(20);
            e.mara.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
            with_net(|n| n.session.lobby_op(LobbyOp::SetReady(true)).unwrap());
            e.run(20);
            e.mara.session.lobby_op(LobbyOp::Start).unwrap();
            e.run(40);
            assert_eq!(screen(&e.theo), "screen.match_hud");
        }
        assert_eq!(stored().unwrap().0, ROOM);
        e.theo_sits_here_once();
        e
    }

    fn run(&mut self, frames: u32) {
        for _ in 0..frames {
            self.now += 16;
            for room in self.rooms.borrow_mut().values_mut() {
                room.pump(self.now);
            }
            if self.mara.m.is_none() && self.mara.session.lockstep().is_some() {
                self.mara.begin_match();
            }
            self.mara.step(16, &mut HumanFrame::default());
            self.mara.records.clear();
            self.theo.tick(16);
        }
    }

    /// By code or link, or with the party.
    fn join(&mut self, code: &str) {
        for a in (self.theo.shell.rooms).join(&RoomCode(code.into()), "Theo") {
            self.theo.act(a);
        }
        self.run(20);
    }

    fn make_a_room(&mut self) {
        let rooms = &mut self.theo.shell.rooms;
        for a in rooms.create("Theo", MatchMode::Duel, RoomTransport::Relay) {
            self.theo.act(a);
        }
        self.run(20);
    }

    /// The connection closes without a word, and the new page takes up the stored seat.
    fn reload(&mut self, outdated: bool) {
        with_net(|n| n.session.leave());
        NET.with(|n| *n.borrow_mut() = None);
        self.outdated.set(outdated);
        self.theo = Core::with_mode(Mode::Real);
        self.run(2);
        if let Some((room, token)) = crate::seat_storage::load() {
            self.theo.rejoin_stored(&room, token);
        }
        self.run(20);
    }

    fn theo_sits_here_once(&self) {
        let lobby = self.mara.session.lobby().unwrap();
        let seats: Vec<_> = (lobby.seats.iter())
            .map(|s| (s.name.as_str(), s.owner.is_some()))
            .collect();
        assert_eq!(seats, [("Mara", true), ("Theo", true)]);
        assert_eq!(self.theo.shell.model.room().unwrap().seat, Some(SeatId(1)));
    }
}

#[test]
fn whatever_an_outdated_page_tries_its_player_returns_once() {
    for started in [None, Some(MatchMode::Duel), Some(MatchMode::Live)] {
        let mut e = Evening::new(started);
        let seat = stored();
        e.reload(true);
        assert_eq!(screen(&e.theo), "screen.title", "{started:?}");
        assert_eq!(stored(), seat, "{started:?}: refused");
        // The party takes them along, or they type the code. Then another room, and one of their own.
        for again in [ROOM, OTHER] {
            e.join(again);
            assert_eq!(screen(&e.theo), "screen.title", "{started:?} {again}");
            assert_eq!(stored(), seat, "{started:?}: joining {again}");
        }
        e.make_a_room();
        assert_eq!(screen(&e.theo), "screen.title", "{started:?}");
        assert_eq!(stored(), seat, "{started:?}: making a room");
        // They pass the time with a duel against a bot, and give it up.
        e.reload(true);
        quick_duel(&mut e.theo, 0);
        for id in ["btn.hud.pause", "btn.pause.forfeit", "btn.forfeit.confirm"] {
            click(&mut e.theo, id);
        }
        e.run(120);
        let over = modals(&e.theo).iter().any(|m| m == "modal.post_match");
        assert!(over, "{started:?}: the duel goes on");
        assert_eq!(stored(), seat, "{started:?}: a duel in the page");
        // Reloading into the old page again changes nothing either.
        e.reload(true);
        e.join(ROOM);
        assert_eq!(stored(), seat, "{started:?}: the second old page");

        e.reload(false);
        let back = if started.is_some() {
            "screen.match_hud"
        } else {
            "screen.lobby_room"
        };
        assert_eq!(screen(&e.theo), back, "{started:?}");
        e.theo_sits_here_once();
        // The party's countdown for the room they are in already.
        e.join(ROOM);
        e.theo_sits_here_once();
        e.theo.shell.rooms.leave();
        assert_eq!(stored(), None, "{started:?}: left on purpose");
    }
}

#[test]
fn an_outdated_second_page_leaves_the_first_one_alone() {
    let mut e = Evening::new(None);
    let seat = stored();
    let owner = |e: &Evening| e.mara.session.lobby().unwrap().seats[1].owner;
    let first = owner(&e);
    // The first page stays open and connected beside the second.
    let net = NET.with(|n| n.borrow_mut().take()).unwrap();
    let page = std::mem::replace(&mut e.theo, Core::with_mode(Mode::Real));
    e.outdated.set(true);
    let (room, token) = crate::seat_storage::load().unwrap();
    e.theo.rejoin_stored(&room, token);
    e.run(20);
    e.join(ROOM);
    assert_eq!(stored(), seat);
    with_net(|n| n.session.leave());
    NET.with(|n| *n.borrow_mut() = Some(net));
    e.theo = page;
    e.run(20);
    assert_eq!(screen(&e.theo), "screen.lobby_room");
    assert_eq!(owner(&e), first);
    e.theo_sits_here_once();
}

#[test]
fn a_seat_that_is_gone_is_forgotten() {
    for outdated_first in [false, true] {
        let mut e = Evening::new(None);
        if outdated_first {
            e.reload(true);
            e.join(ROOM);
        } else {
            with_net(|n| n.session.leave());
            NET.with(|n| *n.borrow_mut() = None);
            e.theo = Core::with_mode(Mode::Real);
            e.run(2);
        }
        e.mara.session.lobby_op(LobbyOp::Kick(SeatId(1))).unwrap();
        e.run(20);
        assert_eq!(e.mara.session.lobby().unwrap().seats.len(), 1);
        assert!(stored().is_some());
        e.reload(false);
        assert_eq!(screen(&e.theo), "screen.title", "{outdated_first}");
        assert_eq!(stored(), None, "{outdated_first}");
        e.join(ROOM);
        assert_eq!(stored().unwrap().0, ROOM);
        e.theo_sits_here_once();
    }
}

/// Two tabs of one browser share the stored seat. Opening a match to watch, or a duel against bots, used to wipe
/// it, and the playing tab could not come back after a reload.
#[test]
fn a_second_tab_leaves_the_playing_tabs_stored_seat_alone() {
    let mut e = Evening::new(Some(MatchMode::Live));
    let seat = stored();
    let playing = NET.with(|n| n.borrow_mut().take());

    let mut tab = Core::with_mode(Mode::Real);
    tab.shell.rooms.watch(&RoomCode(ROOM.into()), "Theo");
    assert_eq!(stored(), seat, "watching");
    tab.shell.rooms.leave();
    assert_eq!(stored(), seat, "no longer watching");
    tab.shell.rooms.join(&RoomCode(OTHER.into()), "Theo");
    tab.shell.rooms.leave();
    assert_eq!(stored(), seat, "never let into another room");

    NET.with(|n| *n.borrow_mut() = playing);
    e.theo.shell.rooms.leave();
    assert_eq!(stored(), None, "the player's own tab forgets it on leaving");
}
