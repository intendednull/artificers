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
    /// Frames that Mara's page spent in each turn, with the seat and the phase.
    waits: BTreeMap<(u32, u8, String), u32>,
    /// Turns in which Mara's page saw the seat cast.
    casts: Vec<(u32, u8)>,
    /// How much of a bot's thinking fits into a frame.
    think_pieces: u32,
    /// Theo's page draws nothing for so many frames, but its connection stays.
    frozen: u32,
    /// Mara stands for so many frames of her turn before she passes.
    mara_waits: u32,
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
    /// Another match.
    seed: u64,
}

const DUEL_OF_THREE: Setup = Setup {
    mode: MatchMode::FreeForAll,
    hp: 1,
    people: 2,
    bots: None,
    away_ms: None,
    seed: 0,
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
            RoomHost::new(cfg, same_every_run(&format!("{code}{}", setup.seed)))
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
            waits: BTreeMap::new(),
            casts: Vec::new(),
            think_pieces: u32::MAX,
            frozen: 0,
            mara_waits: 0,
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
                    && n.sim().is_some_and(|s| {
                        let t = s.turn();
                        // Of the twenty seconds of a turn.
                        let waited = t.ticks_left.map_or(0, |left| 1_200 - left.min(1_200));
                        t.phase == TurnPhase::Action && waited >= self.mara_waits
                    });
                let mut hands = HumanFrame {
                    end_turn,
                    ..HumanFrame::default()
                };
                n.think_pieces = self.think_pieces;
                n.step(16, &mut hands);
                let turn = n.sim().map(|s| s.turn());
                for (_, events) in n.records.drain(..) {
                    for e in events {
                        if let (SimEvent::Cast { artificer, .. }, Some(t)) = (e, &turn)
                            && t.active_artificer == Some(artificer)
                            && let Some(seat) = t.active_seat
                        {
                            self.casts.push((t.turn, seat.0));
                        }
                    }
                }
            }
            if let Some(t) = (self.others.first()).and_then(|n| Some(n.sim()?.turn())) {
                let seat = t.active_seat.map_or(u8::MAX, |s| s.0);
                let at = (t.turn, seat, format!("{:?}", t.phase));
                *self.waits.entry(at).or_default() += 1;
            }
            with_net(|n| n.think_pieces = self.think_pieces);
            if self.frozen > 0 {
                self.frozen -= 1;
            } else {
                self.theo.tick(16);
            }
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

/// Where in the turn of the bot its page goes away.
#[derive(Clone, Copy, Debug)]
enum Moment {
    /// So many frames into the turn before it.
    Before(u32),
    /// So many frames into its own.
    Into(u32),
}

/// What became of one turn of a bot.
#[derive(Clone, Debug)]
struct BotTurn {
    /// The longest turn from then on, on Mara's page.
    longest_ms: u32,
    /// Its page went while the turn was still to be decided: before its action, or in it without a cast.
    undecided: bool,
    cast: bool,
}

/// Theo's page, which plays the bot, goes away for `gone` frames at `moment`, or stays for comparison.
fn a_turn_of_a_bot(seed: u64, moment: Moment, gone: Option<u32>, pieces: u32) -> BotTurn {
    let mut t = Table::new(Setup {
        hp: 120,
        people: 2,
        bots: Some(1),
        seed,
        ..DUEL_OF_THREE
    });
    t.think_pieces = pieces;
    let at = format!("seed {seed} {moment:?} gone {gone:?} pieces {pieces}");
    let bot = 3;
    let turn = |t: &Table| t.others[0].sim().unwrap().turn();
    let active = |t: &Table| turn(t).active_seat.unwrap().0;
    let theo_passes = |t: &Table| {
        if active(t) == t.seat.0 {
            bridge_call("act", r#"{"steps":["end_turn"]}"#);
        }
    };
    let (seat, frames) = match moment {
        Moment::Before(n) => (bot - 1, n),
        Moment::Into(n) => (bot, n),
    };
    for _ in 0..4_000 {
        if active(&t) == seat {
            break;
        }
        theo_passes(&t);
        t.run(1);
    }
    assert_eq!(active(&t), seat, "{at}");
    // The next turn is the bot's, if this one is not.
    let its = turn(&t).turn + u32::from(seat != bot);
    t.run(frames);
    t.waits.clear();
    let now = turn(&t);
    let undecided = now.turn < its
        || now.turn == its
            && matches!(now.phase, TurnPhase::TurnIntro | TurnPhase::Action)
            && !t.casts.contains(&(its, bot));
    if let Some(gone) = gone {
        t.reload(gone);
    }
    for _ in 0..12_000 {
        if turn(&t).turn >= its + 5 || t.others[0].finished() {
            break;
        }
        theo_passes(&t);
        t.run(1);
    }
    assert!(
        turn(&t).turn >= its + 5 || t.others[0].finished(),
        "{at}: the match stands still: {:?}",
        t.waits
    );
    let forfeits = |e: &proto::LogEntry| matches!(e, proto::LogEntry::Ctl(proto::Ctl::Forfeit(s)) if s.0 == bot);
    let log = t.others[0].session.lockstep().unwrap().log();
    assert!(!log.iter().any(forfeits), "{at}: the room ended its turn");
    let mut turns = BTreeMap::new();
    for ((turn, _, _), frames) in &t.waits {
        *turns.entry(*turn).or_insert(0) += frames * 16;
    }
    BotTurn {
        longest_ms: turns.values().copied().max().unwrap(),
        undecided,
        cast: t.casts.contains(&(its, bot)),
    }
}

const MOMENTS: [Moment; 7] = [
    Moment::Before(20),
    Moment::Into(5),
    Moment::Into(40),
    Moment::Into(100),
    Moment::Into(200),
    Moment::Into(350),
    Moment::Into(500),
];

/// Bots whose page goes away are played on by another one, whatever they were doing: no turn stands still or runs
/// into the room's deadline, and the bot casts in it if it would have done so anyway. The new page has not
/// thought ahead, and a slow one used to give up with nothing: 2 casts in 12 turns instead of 11.
#[test]
fn a_bot_keeps_its_turn_when_its_page_goes_away() {
    // What a slow page thinks in a frame, and one that keeps up.
    for (pieces, moments) in [(2, &MOMENTS[1..4]), (10, &MOMENTS[1..3])] {
        for (k, moment) in moments.iter().enumerate() {
            let seed = k as u64;
            let stays = a_turn_of_a_bot(seed, *moment, None, pieces);
            let goes = a_turn_of_a_bot(seed, *moment, Some([2, 90, 400][k % 3]), pieces);
            assert_eq!(goes.cast, stays.cast, "{pieces} {moment:?}: {goes:?}");
            assert!(goes.longest_ms < 40_000, "{pieces} {moment:?}: {goes:?}");
        }
    }
}

/// A page that is seconds late with its turn hash, as while it catches up after a reload, holds up the turn that
/// the others have gone on to play. The room kept the first 4.3 s of it and lost the rest, and everybody waited
/// for the deadline: 94 s in a walk.
#[test]
fn a_late_turn_hash_loses_nothing_of_the_next_turn() {
    for (mara_waits, next) in [(0, 2), (330, 1)] {
        let mut t = Table::new(Setup {
            hp: 120,
            people: 1,
            bots: Some(1),
            ..DUEL_OF_THREE
        });
        // After this Mara's page plays the bot, too.
        t.reload(2);
        t.think_pieces = 2;
        t.mara_waits = mara_waits;
        let turn = |t: &Table| t.others[0].sim().unwrap().turn();
        // Mara's page is about to go on to her own turn, or to the bot's. Theo's has not sent its hash yet.
        for _ in 0..12_000 {
            let now = turn(&t);
            let before = if next == 1 { 0 } else { 1 };
            if now.turn > 2
                && now.active_seat == Some(SeatId(before))
                && now.phase == TurnPhase::TurnResolve
                && now.ticks_left.is_some_and(|left| left < 30)
            {
                break;
            }
            if now.active_seat == Some(t.seat) {
                bridge_call("act", r#"{"steps":["end_turn"]}"#);
            }
            t.run(1);
        }
        let first = turn(&t).turn;
        t.waits.clear();
        // Short of the ten seconds after which the room lets go of a page.
        t.frozen = 560;
        for _ in 0..12_000 {
            if turn(&t).turn >= first + 4 {
                break;
            }
            if turn(&t).active_seat == Some(t.seat) {
                bridge_call("act", r#"{"steps":["end_turn"]}"#);
            }
            t.run(1);
        }
        let mut turns = BTreeMap::new();
        for ((turn, seat, _), frames) in &t.waits {
            *turns.entry((*turn, *seat)).or_insert(0) += frames * 16;
        }
        println!("before the turn of seat {next}: {turns:?}");
        let longest = turns.values().copied().max().unwrap();
        assert!(longest < 40_000, "seat {next}: {turns:?}");
        let log = t.others[0].session.lockstep().unwrap().log();
        let forfeit =
            |e: &proto::LogEntry| matches!(e, proto::LogEntry::Ctl(proto::Ctl::Forfeit(_)));
        assert!(
            !log.iter().any(forfeit),
            "seat {next}: a turn was taken away"
        );
    }
}

/// A tab that stayed in the Lab beside the one that plays, or after it was closed.
#[test]
fn the_lab_offers_the_way_back_to_a_stored_seat() {
    use crate::seat_storage::{CHANGED, TAKEN, save};
    use ui::ids::{BTN_SEAT_RETURN, PANEL_SEAT_OPEN, TOAST_LOBBY_HOST_LEFT};
    let shown = |t: &Table| {
        let snap = t.theo.shell.snapshot();
        let line = snap.nodes.contains_key(&PANEL_SEAT_OPEN.id());
        let button = snap.nodes.get(&BTN_SEAT_RETURN.id()).map(|n| n.enabled);
        assert_eq!(line, button.is_some());
        button
    };
    let said = |t: &Table| {
        let snap = t.theo.shell.snapshot();
        let toast = snap.nodes.get(&TOAST_LOBBY_HOST_LEFT.id());
        toast.map(|n| n.label.clone())
    };
    let press = |t: &mut Table| t.theo.act(UiAction::Click(BTN_SEAT_RETURN.id()));
    let mut t = Table::new(DUEL_OF_THREE);
    t.run(5);
    assert_eq!(shown(&t), None, "this page plays");
    let (room, token) = load().unwrap();
    // The playing tab keeps its connection to the room.
    let first = NET.with(|n| n.borrow_mut().take());
    t.theo = Core::with_mode(Mode::Real);
    t.run(2);
    assert_eq!(shown(&t), Some(true));

    // The other tab's match ends, and then it sits down in a new room.
    crate::seat_storage::clear();
    t.run(2);
    assert_eq!(
        shown(&t),
        Some(true),
        "the storage is not read on every frame"
    );
    CHANGED.set(true);
    t.run(1);
    assert_eq!(shown(&t), None);
    save(&room, &token, false);
    CHANGED.set(true);
    t.run(1);
    assert_eq!(shown(&t), Some(true));

    // Not under the question for a name.
    t.theo.shell.model.begin_visit(false, false);
    t.run(1);
    assert_eq!(shown(&t), None);
    t.theo = Core::with_mode(Mode::Real);
    t.run(2);

    // Forgotten a moment ago, and the line still stands.
    crate::seat_storage::clear();
    press(&mut t);
    t.theo.tick(16);
    assert_eq!(said(&t).as_deref(), Some("That game is over"));
    assert_eq!(shown(&t), None);
    save(&room, &token, false);
    CHANGED.set(true);
    t.run(1);

    // The server does not answer, and then the room has gone.
    TAKEN.set(0);
    for (why, says, after) in [
        (
            Failure::GaveUp,
            "Couldn't get back in. Try again.",
            Some(true),
        ),
        (
            Failure::Refused(ErrorCode::RoomNotFound),
            "That game is over",
            None,
        ),
    ] {
        press(&mut t);
        t.theo.tick(0);
        assert_eq!(shown(&t), Some(false), "pressed once");
        with_net(|n| n.events.push(SessionEvent::Failed(why)));
        t.theo.tick(16);
        t.theo.tick(16);
        assert_eq!((said(&t).as_deref(), shown(&t)), (Some(says), after));
        assert!(!t.theo.shell.rooms.asked_back);
    }
    assert_eq!(TAKEN.get(), 0, "the tab that plays keeps what it has");
    assert!(
        load().is_none(),
        "a seat in a room that has gone is forgotten"
    );

    save(&room, &token, false);
    CHANGED.set(true);
    t.run(1);
    press(&mut t);
    t.run(60);
    assert_eq!(shown(&t), None);
    assert_eq!(TAKEN.get(), 1);
    assert!(!t.theo.shell.rooms.asked_back);
    t.theo_sits_in_his_seat("played here");
    drop(first);
}

/// The server is slow to answer, and the player does something else meanwhile. The other tab is still playing.
#[test]
fn doing_something_else_on_the_way_back_keeps_the_other_tabs_seat() {
    let other = RoomCode(OTHER.into());
    for way in ["create", "join", "watch", "leave"] {
        let mut t = Table::new(DUEL_OF_THREE);
        let seat = load();
        let first = NET.with(|n| n.borrow_mut().take());
        t.theo = Core::with_mode(Mode::Real);
        t.run(2);
        t.theo.act(UiAction::Click(ui::ids::BTN_SEAT_RETURN.id()));
        let rooms = &mut t.theo.shell.rooms;
        assert!(rooms.rejoining_seat(), "{way}");
        match way {
            "create" => drop(rooms.create("Theo", MatchMode::Duel, RoomTransport::Relay)),
            "join" => drop(rooms.join(&other, "Theo")),
            "watch" => drop(rooms.watch(&other, "Theo")),
            _ => rooms.leave(),
        }
        assert!(seat.is_some() && load() == seat, "{way}");
        drop(first);
    }
}

/// Two pages with one seat throw each other out, until the one that was asked for gives up.
#[test]
fn a_page_whose_seat_was_taken_on_purpose_does_not_take_it_back() {
    use crate::seat_storage::STOLEN;
    let mut t = Table::new(DUEL_OF_THREE);
    let (room, token) = load().unwrap();
    // A page that is thrown out soon after it came gives up first. One that has played for a while does not.
    t.run(250);
    let other = Net::connect_with_token(&room, "Theo", Some(token.clone()));
    t.others.push(other);
    while t.others.last().unwrap().session.conn().is_none() {
        t.run(1);
    }
    STOLEN.set(true);
    t.run(400);
    let owner = |t: &Table| {
        let lobby = t.others[0].session.lobby().unwrap();
        lobby.seats[usize::from(t.seat.0)].owner
    };
    let other = t.others.last().unwrap().session.conn();
    assert_eq!(screen(&t.theo), "screen.title");
    assert!(
        other.is_some() && owner(&t) == other,
        "the other page plays on"
    );
    assert_eq!(load(), Some((room, token)), "the seat stays stored");
    let snap = t.theo.shell.snapshot();
    assert!(snap.nodes.contains_key(&ui::ids::PANEL_SEAT_OPEN.id()));
    STOLEN.set(false);
}

/// Two tabs take the seat at nearly the same time. The one that lost the lock stops wherever it is on its way.
#[test]
fn a_page_on_its_way_to_its_seat_gives_way_to_another_tab() {
    use crate::seat_storage::STOLEN;
    for frames in [0, 1, 2, 3, 5, 8, 60] {
        let mut t = Table::new(DUEL_OF_THREE);
        let (room, token) = load().unwrap();
        with_net(|n| n.session.leave());
        NET.with(|n| *n.borrow_mut() = None);
        t.theo = Core::with_mode(Mode::Real);
        t.run(2);
        t.theo.rejoin_stored(&room, token);
        t.run(frames);
        STOLEN.set(true);
        t.run(100);
        STOLEN.set(false);
        assert_eq!(screen(&t.theo), "screen.title", "after {frames} frames");
        assert!(!t.theo.shell.rooms.rejoining_seat(), "{frames}");
        assert!(load().is_some(), "the seat stays stored, {frames}");
    }
}

/// How often a bot casts in the turn in which its page changes, against the same turn without.
fn compare(seeds: std::ops::Range<u64>, pieces: u32) {
    for moment in MOMENTS {
        for gone in [None, Some(2), Some(400)] {
            let all: Vec<BotTurn> = (seeds.clone())
                .map(|seed| a_turn_of_a_bot(seed, moment, gone, pieces))
                .collect();
            let open: Vec<_> = all.iter().filter(|t| t.undecided).collect();
            println!(
                "pieces {pieces} {moment:?} gone {gone:?}: undecided {}, of them cast {}, all cast {}/{}, longest turn {} ms",
                open.len(),
                open.iter().filter(|t| t.cast).count(),
                all.iter().filter(|t| t.cast).count(),
                all.len(),
                all.iter().map(|t| t.longest_ms).max().unwrap()
            );
        }
    }
}

#[test]
#[ignore = "by hand: a table, 252 matches"]
fn measure_bot_turns_across_a_change_of_page_slow() {
    compare(0..12, 2);
}

#[test]
#[ignore = "by hand: a table, 252 matches"]
fn measure_bot_turns_across_a_change_of_page_middling() {
    compare(0..12, 5);
}

#[test]
#[ignore = "by hand: a table, 252 matches"]
fn measure_bot_turns_across_a_change_of_page_usual() {
    compare(0..12, 10);
}
