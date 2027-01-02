//! Tabs of one browser share the stored seat. Who takes it after a reload, and who may forget it: a player
//! returns to their own seat in whatever state they left, and a tab that only watches never takes another's.

use std::cell::Cell;
use std::collections::BTreeMap;

use super::outdated_page::{OTHER, ROOM, Rooms, Server};
use super::*;
use crate::relay_link::{AnyTransport, Endpoint, set_endpoint};
use crate::seat_storage::{gave_up, load, seat_to_take};

/// What the room sends after Welcome stays on its way while `held`, as a map does that takes long to load.
struct SlowLoad {
    server: Server,
    held: Rc<Cell<bool>>,
}

struct Slow {
    link: AnyTransport,
    held: Rc<Cell<bool>>,
    welcomed: bool,
}

impl Endpoint for SlowLoad {
    fn create(&mut self) {}
    fn poll_create(&mut self) -> Option<Result<String, String>> {
        None
    }
    fn connect(&mut self, code: &str) -> AnyTransport {
        AnyTransport(Box::new(Slow {
            link: self.server.connect(code),
            held: Rc::clone(&self.held),
            welcomed: false,
        }))
    }
}

impl net::Transport for Slow {
    fn send(&mut self, bytes: &[u8]) -> Result<(), net::SendError> {
        self.link.send(bytes)
    }
    fn poll(&mut self) -> Option<net::TransportEvent> {
        if self.welcomed && self.held.get() {
            return None;
        }
        let event = self.link.poll();
        if let Some(net::TransportEvent::Message(bytes)) = &event {
            let msg = proto::decode::<proto::ServerMsg>(bytes);
            self.welcomed |= matches!(msg, Ok(proto::ServerMsg::Welcome { .. }));
        }
        event
    }
    fn close(&mut self) {
        self.link.close();
    }
}

/// Theo's page in a match with other people's pages and bots. Nobody else acts.
struct Table {
    rooms: Rooms,
    clock: Rc<Cell<u64>>,
    others: Vec<Net>,
    theo: Core,
    seat: SeatId,
}

struct Setup {
    mode: MatchMode,
    hp: u16,
    /// Other people beside Theo.
    people: usize,
    /// Theo made the room, and this many bots play on his page.
    bots: Option<usize>,
    /// How long a seat waits for a player who is gone.
    away_ms: Option<u64>,
}

const DUEL_OF_THREE: Setup = Setup {
    mode: MatchMode::FreeForAll,
    hp: 1,
    people: 2,
    bots: None,
    away_ms: None,
};

impl Drop for Table {
    fn drop(&mut self) {
        NET.with(|n| *n.borrow_mut() = None);
        crate::seat_storage::clear();
        EMULATED_CLOCK.set(None);
        set_human(|h| *h = HumanFrame::default());
    }
}

impl Table {
    fn new(setup: Setup) -> Table {
        crate::seat_storage::clear();
        NET.with(|n| *n.borrow_mut() = None);
        let clock = Rc::new(Cell::new(0u64));
        EMULATED_CLOCK.set(Some((1_000_000, Rc::clone(&clock))));
        let open = |code: &str| {
            let mut cfg = RoomConfig::new(RoomCode(code.into()), RoomKind::Relay);
            cfg.away_grace_ms = setup.away_ms.unwrap_or(cfg.away_grace_ms);
            RoomHost::new(cfg, same_every_run(code))
        };
        let rooms: Rooms = Rc::new(RefCell::new(BTreeMap::from([
            (ROOM, open(ROOM)),
            (OTHER, open(OTHER)),
        ])));
        set_endpoint(Box::new(Server {
            rooms: Rc::clone(&rooms),
            outdated: Rc::new(Cell::new(false)),
        }));
        let mut t = Table {
            rooms,
            clock,
            others: Vec::new(),
            theo: Core::with_mode(Mode::Real),
            seat: SeatId(0),
        };
        if setup.bots.is_some() {
            t.theo_joins(ROOM);
        }
        for name in ["Mara", "Circe"].into_iter().take(setup.people) {
            let net = connect_relay_peer(t.rooms.borrow_mut().get_mut(ROOM).unwrap(), ROOM, name);
            t.others.push(net);
            t.run(10);
        }
        if setup.bots.is_none() {
            t.theo_joins(ROOM);
        }
        t.seat = t.theo.shell.model.room().unwrap().seat.expect("a seat");
        let bots = setup.bots.unwrap_or(0);
        let prepare = |n: &mut Net| {
            let (_, blob) = level_table().first().expect("starter level").clone();
            n.session.set_level(blob).unwrap();
            let mut cfg = n.session.lobby().unwrap().config.clone();
            (cfg.mode, cfg.hp) = (setup.mode, setup.hp);
            n.session.lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
            for _ in 0..bots {
                n.session.lobby_op(LobbyOp::AddBot(BotKind::Easy)).unwrap();
            }
        };
        t.as_admin(&setup, prepare);
        t.run(20);
        for n in &mut t.others {
            n.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        }
        with_net(|n| n.session.lobby_op(LobbyOp::SetReady(true)).unwrap());
        t.run(20);
        t.as_admin(&setup, |n| n.session.lobby_op(LobbyOp::Start).unwrap());
        t.run(40);
        assert_eq!(screen(&t.theo), "screen.match_hud");
        t
    }

    fn as_admin(&mut self, setup: &Setup, f: impl FnOnce(&mut Net)) {
        if setup.bots.is_some() {
            with_net(f);
        } else {
            f(&mut self.others[0]);
        }
    }

    fn theo_joins(&mut self, code: &str) {
        for a in (self.theo.shell.rooms).join(&RoomCode(code.into()), "Theo") {
            self.theo.act(a);
        }
        self.run(20);
        assert_eq!(screen(&self.theo), "screen.lobby_room");
        assert_eq!(load().unwrap().0, code);
    }

    fn run(&mut self, frames: u32) {
        for _ in 0..frames {
            self.clock.set(self.clock.get() + 16);
            for room in self.rooms.borrow_mut().values_mut() {
                room.pump(wall_ms());
            }
            for n in &mut self.others {
                if n.m.is_none() && n.session.lockstep().is_some() {
                    n.begin_match();
                }
                let end_turn = n.human_turn()
                    && !n.is_live_match()
                    && n.sim().is_some_and(|s| s.turn().phase == TurnPhase::Action);
                let mut hands = HumanFrame {
                    end_turn,
                    ..HumanFrame::default()
                };
                n.step(16, &mut hands);
                n.records.clear();
            }
            self.theo.tick(16);
        }
    }

    /// The page goes without a word, `gone` frames pass, and a new one starts as in a browser: with what
    /// the old one noted for its own tab, and what all tabs share.
    fn reload(&mut self, gone: u32) {
        let watched = self.theo.shell.model.room_watched_without_seat().is_some();
        with_net(|n| n.session.leave());
        NET.with(|n| *n.borrow_mut() = None);
        self.theo = Core::with_mode(Mode::Real);
        self.run(gone);
        if let Some((room, token)) = seat_to_take(watched) {
            self.theo.rejoin_stored(&room, token);
        }
        self.run(60);
    }

    fn theo_has(&self) -> (u16, Option<sim::LiveLife>) {
        with_net(|n| {
            let sim = n.sim().unwrap();
            let all = sim.artificers();
            let me = all.iter().find(|w| w.seat == Some(self.seat)).unwrap();
            (me.hp, sim.live_life(me.id))
        })
        .unwrap()
    }

    /// On his own turns Theo casts at his feet until he is out. One HP, so the first damage does it.
    fn theo_is_out(&mut self) {
        let mut slot = 0;
        for _ in 0..12_000 {
            if self.theo_has().0 == 0 {
                self.run(30);
                assert!(self.theo.shell.model.watching(), "he looks on from now on");
                return;
            }
            if state()["phase"] == "Action" && state()["active_seat"] == self.seat.0 {
                let plan = json!({"steps": [{"cast": {"slot": slot % 7, "aim_deg": -90, "power": 0.3, "retreat": "stay"}}]});
                bridge_call("act", &plan.to_string());
                slot += 1;
                self.run(60);
            }
            self.run(1);
        }
        panic!("still standing: {}", state());
    }

    /// The same player, with the room's word for it, and the match goes on for everybody.
    fn theo_sits_in_his_seat(&mut self, why: &str) {
        assert_eq!(screen(&self.theo), "screen.match_hud", "{why}");
        let room = self.theo.shell.model.room().unwrap();
        assert_eq!(room.seat, Some(self.seat), "{why}");
        let here = with_net(|n| (n.session.watching(), n.session.conn())).unwrap();
        assert!(!here.0, "{why}: a watcher");
        let lobby = self.others[0].session.lobby().unwrap();
        let owner = lobby.seats[usize::from(self.seat.0)].owner;
        assert!(owner.is_some() && owner == here.1, "{why}: {owner:?}");
        assert!(crate::play::owns_saved_relay_seat(), "{why}");
        let reached = |n: &Net| {
            let ls = n.session.lockstep().unwrap();
            (
                ls.hash_trail().len(),
                ls.sim().tick_count(),
                ls.outcome().is_some(),
            )
        };
        let before = reached(&self.others[0]);
        for _ in 0..6_000 {
            self.run(1);
            let now = reached(&self.others[0]);
            let live = self.others[0].is_live_match();
            // A whole round of everybody left, or the end: with one HP each the bots may get there first.
            if (live && now.1 > before.1 + 60) || now.0 > before.0 + 3 || now.2 {
                return;
            }
        }
        panic!("{why}: the match stands still at {before:?}");
    }
}

/// The next frame casts straight down.
fn at_the_feet() {
    set_human(|h| h.aim = 49_152);
    with_net(|n| {
        if let Some(m) = n.m.as_mut() {
            m.pending = Some(Act::Cast { slot: 6, power: 20 });
        }
    });
}

#[test]
fn a_player_who_is_out_of_a_match_in_turns_returns_to_their_seat() {
    let mut t = Table::new(DUEL_OF_THREE);
    t.theo_is_out();
    t.reload(2);
    t.theo_sits_in_his_seat("out");
}

/// The bots of a page that goes pass at once to somebody who is still there, and stay with them. Only if the
/// new page is there before the room has noticed that the old one went does it take them over with the seat.
/// Either way one connected page plays them all, and the match goes on through their turns.
#[test]
fn a_player_who_is_out_returns_and_somebody_plays_the_bots() {
    for old_connection_lingers in [false, true] {
        let mut t = Table::new(Setup {
            people: 1,
            bots: Some(2),
            ..DUEL_OF_THREE
        });
        t.theo_is_out();
        let bots_here = || with_net(|n| n.session.owned_bots().len()).unwrap();
        assert_eq!(bots_here(), 2, "his page made them");
        let old = old_connection_lingers.then(|| NET.with(|n| n.borrow_mut().take()));
        // Two frames are enough for the room to see a closed connection.
        t.reload(if old_connection_lingers { 0 } else { 2 });
        let why = format!("out, with bots, lingering: {old_connection_lingers}");
        let mara = &t.others[0].session;
        let (his, hers) = if old_connection_lingers {
            (2, 0)
        } else {
            (0, 2)
        };
        assert_eq!((bots_here(), mara.owned_bots().len()), (his, hers), "{why}");
        t.theo_sits_in_his_seat(&why);
        drop(old);
    }
}

#[test]
fn a_player_who_waits_to_drop_in_again_returns_to_their_seat() {
    let mut t = Table::new(Setup {
        mode: MatchMode::Live,
        ..DUEL_OF_THREE
    });
    for _ in 0..1_800 {
        if t.theo_has().1.is_some_and(|l| l.down > 0) {
            break;
        }
        at_the_feet();
        t.run(1);
    }
    let life = t.theo_has().1.unwrap();
    assert!(life.down > 0 && life.lives > 0, "{life:?}");
    t.reload(2);
    t.theo_sits_in_his_seat("down");
}

/// The dialog of a lost picture goes by this. A new page builds the match from its beginning, but the relay's
/// three minutes don't start again with it.
#[test]
fn a_page_that_is_catching_up_knows_how_long_the_relay_lets_it_back() {
    let mut t = Table::new(Setup {
        mode: MatchMode::Live,
        hp: 120,
        ..DUEL_OF_THREE
    });
    t.run(1_800);
    let ticks = |n: &Net| n.session.lockstep().map_or(0, |ls| ls.sim().tick_count());
    let gone = ticks(&t.others[0]);
    assert!(gone > 1_200, "the trial has to be under way: {gone}");
    with_net(|n| n.session.leave());
    NET.with(|n| *n.borrow_mut() = None);
    t.theo = Core::with_mode(Mode::Real);
    t.run(2);
    let held = Rc::new(Cell::new(true));
    set_endpoint(Box::new(SlowLoad {
        server: Server {
            rooms: Rc::clone(&t.rooms),
            outdated: Rc::new(Cell::new(false)),
        },
        held: Rc::clone(&held),
    }));
    let (room, token) = load().unwrap();
    t.theo.rejoin_stored(&room, token);
    let most = (proto::LIVE_LOG_RING_TICKS - gone) * 1_000 / sim::TICKS_PER_SECOND;
    assert!(!crate::play::lifecycle_info().welcomed);
    let (mut behind, mut early) = (0, 0);
    for frame in 0..230 {
        held.set(frame < 30);
        t.run(1);
        let info = crate::play::lifecycle_info();
        if !info.welcomed {
            continue;
        }
        let here = with_net(|n| ticks(n)).unwrap();
        early += u32::from(!info.in_match);
        let (_, left) = (info.rejoin).unwrap_or_else(|| panic!("no limit at tick {here}"));
        assert!(
            left <= most,
            "{left} ms at tick {here}, the room was at {gone}"
        );
        behind += u32::from(info.in_match && here + 300 < gone);
    }
    assert!(
        early > 10,
        "only {early} frames between Welcome and the match"
    );
    assert!(behind > 0, "the page was never behind");
}

#[test]
fn a_player_taken_out_of_a_live_trial_returns_to_their_seat() {
    let mut t = Table::new(Setup {
        mode: MatchMode::Live,
        hp: 120,
        away_ms: Some(1_000),
        ..DUEL_OF_THREE
    });
    // Away for longer than the room waits. The seat is out of the match but still theirs.
    t.reload(100);
    let seat = t.seat;
    let removed = with_net(|n| (n.left_trial(seat), n.session.has_conceded(seat))).unwrap();
    assert_eq!(removed, (true, false));
    assert!(t.theo.shell.model.watching());
    t.reload(2);
    t.theo_sits_in_his_seat("taken out");
}

#[test]
fn whoever_gave_up_and_looks_on_keeps_their_place_and_a_watching_tab_leaves_it_alone() {
    for mode in [MatchMode::FreeForAll, MatchMode::Live] {
        let mut t = Table::new(Setup {
            mode,
            hp: 120,
            ..DUEL_OF_THREE
        });
        let seat = t.seat;
        with_net(|n| n.session.concede(seat).unwrap());
        t.run(120);
        let (_, token) = load().unwrap();
        assert!(gave_up(&token), "{mode:?}");
        // The second tab asks first. Whatever it finds, it must not present Theo's token.
        assert_eq!(seat_to_take(true), None, "{mode:?}: the watching tab");
        t.reload(2);
        t.theo_sits_in_his_seat(&format!("{mode:?}: gave up"));
    }
}

/// Opening a match to watch, or a room that lets nobody in, used to wipe the seat of the tab that plays.
#[test]
fn a_second_tab_leaves_the_playing_tabs_stored_seat_alone() {
    let mut t = Table::new(Setup {
        mode: MatchMode::Live,
        hp: 120,
        ..DUEL_OF_THREE
    });
    let seat = load();
    let playing = NET.with(|n| n.borrow_mut().take());

    let mut tab = Core::with_mode(Mode::Real);
    tab.shell.rooms.watch(&RoomCode(ROOM.into()), "Theo");
    assert_eq!(load(), seat, "watching");
    tab.shell.rooms.leave();
    assert_eq!(load(), seat, "no longer watching");
    tab.shell.rooms.join(&RoomCode(OTHER.into()), "Theo");
    tab.shell.rooms.leave();
    assert_eq!(load(), seat, "never let into another room");

    NET.with(|n| *n.borrow_mut() = playing);
    t.theo.shell.rooms.leave();
    assert_eq!(load(), None, "the player's own tab forgets it on leaving");
}

/// The tab that took a seat last is the one that is stored. The end of the other tab's match, or leaving it,
/// must not forget that.
#[test]
fn the_end_of_one_tabs_match_leaves_the_other_tabs_seat() {
    for ends in [true, false] {
        let mut t = Table::new(Setup {
            hp: 120,
            ..DUEL_OF_THREE
        });
        let playing = NET.with(|n| n.borrow_mut().take());
        let first = std::mem::replace(&mut t.theo, Core::with_mode(Mode::Real));
        t.theo_joins(OTHER);
        let second = load();
        let other = NET.with(|n| n.borrow_mut().take());

        NET.with(|n| *n.borrow_mut() = playing);
        t.theo = first;
        if ends {
            for (n, seat) in t.others.iter_mut().zip([SeatId(0), SeatId(1)]) {
                n.session.concede(seat).unwrap();
            }
            for _ in 0..1_200 {
                t.run(1);
                if modals(&t.theo).iter().any(|m| m == "modal.post_match") {
                    break;
                }
            }
            t.run(5);
            assert!(with_net(|n| n.finished()).unwrap(), "nobody else is left");
            assert_eq!(load(), second, "the match is over");
        }
        t.theo.shell.rooms.leave();
        assert_eq!(load(), second, "left the finished room, ended: {ends}");
        drop(other);
    }
}
