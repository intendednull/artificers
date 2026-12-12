//! Real local play behind the UI model (Integration 1, tech §4.2–§4.4, §10.1).
//!
//! The UI shell's service traits get real implementations here:
//!
//! - [`ClientRooms`]: local rooms (`RoomTransport::Local`: Quick Duel, hot-seat, versus bots) are
//!   a real [`proto::RoomCore`] served by [`net::RoomHost`] over [`net::Loopback`], joined by a
//!   [`net::Session`] whose [`proto::Lockstep`] runs the real [`Sim`] (`content::resolve` →
//!   `Sim::new` in [`Factory`]). Relay rooms (create, join by code) run the same session over
//!   a WebSocket to the relay ([`crate::relay_link`], Integration 2): nothing in the lobby or
//!   the match blocks on the network, so every relay result arrives through
//!   [`RoomService::tick`]. P2P stays on the scripted stub (I2b).
//! - [`ClientSim`]: HUD facts from `sim::view`, local seats driven tick by tick: the active human
//!   seat from C2's input ([`HumanFrame`]), bot seats by [`agent::Bot`] through
//!   [`agent::Controller`], and any seat an LLM has given a plan through the game bridge
//!   ([`bridge_call`], `window.__brimstroke_game`). Sandbox, testbox and level physics stay
//!   scripted (backlog).
//!
//! The room, session and lockstep use `Rc` and boxed closures, so they live in a thread-local
//! [`Net`]; every Bevy system that reaches it (through the UI core or directly) runs on the main
//! thread (`NonSendMarker`). On wasm there is one thread.
//!
//! The stub services are still selectable (`Mode::Stub`): the browser walker resets to them for
//! the scripted suites A–F, and to `Mode::Real` for the real-match suite.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use crate::relay_link::{AnyTransport, with_endpoint};
use agent::{Bot, Controller, Detail, EventLog, MatchInfo, TurnPlan};
use bevy::platform::time::Instant;
use bevy::prelude::{
    App, IntoScheduleConfigs, Plugin, Query, Res, ResMut, SystemSet, Update, Window,
};
use net::{
    BlobStore, Failure, Loopback, MatchFactory, RoomHost, Session, SessionConfig, SessionEvent,
    SessionState, TransportKind,
};
use proto::{
    BotKind, ErrorCode, LobbyOp, LobbyState, MatchStart, Role, RoomCode, RoomConfig, RoomKind,
    SeatKind,
};
use serde_json::{Value, json};
use sim::tables::StatusKind;
use sim::{
    Act, BlobHash, MatchInit, MatchMode, Needs, Outcome, SeatId, Sim, SimEvent, Tables, TickInput,
    TickStats, TurnPhase, WizardId,
};
use ui::catalog::Catalog;
use ui::docs::LevelDoc;
use ui::shell::{LoopbackRooms, RoomService, ScriptedSim, SimService};
use ui::{
    HudAim, HudFacts, HudWizard, P2pOp, PostMatchFacts, PostMatchRow, RoomTransport, TestboxOp,
    TransportState, UiAction,
};

/// Real (local rooms + real sim) or the D1 stubs (scripted suites).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Real,
    Stub,
}

/// Sim ticks per frame at most, and per `tick(dt)` call in total (a long manual-clock advance is
/// split by the caller into frame-sized calls).
const MAX_TICKS_PER_CALL: u32 = 8;
/// Pump round trips per call while the lockstep waits on the room.
const MAX_PUMPS: u32 = 4;
/// Retained per-tick records for the renderer / audio (drained every frame).
const MAX_RECORDS: usize = 240;
const ROOM: &str = "LOCAL";

// ---------------------------------------------------------------------------------------------
// The real content catalog

/// The UI catalog from the shipped content: compiled tables, the pre-built spellbooks and the
/// starter arenas. Wardrobe presets and the provisional hazard list stay as D1 made them.
pub fn real_catalog() -> Arc<Catalog> {
    static CAT: OnceLock<Arc<Catalog>> = OnceLock::new();
    CAT.get_or_init(|| Arc::new(build_catalog().unwrap_or_else(|e| panic!("content: {e}"))))
        .clone()
}

fn build_catalog() -> Result<Catalog, String> {
    let data = crate::scene::GameData::load()?;
    let mut c = Catalog::stub();
    c.tables = data.tables.clone();
    c.presets =
        content::spellbooks(&data.set, &data.tables).map_err(|e| format!("spellbooks: {e:?}"))?;
    // `spellbooks` compiles every def in order (or fails), so books and defs line up.
    c.wand_names = c
        .presets
        .iter()
        .zip(&data.set.spellbooks)
        .flat_map(|(b, def)| {
            b.wands
                .iter()
                .cloned()
                .zip(def.wands.iter().map(|w| w.name.clone()))
        })
        .collect();
    let levels = content::builtin::levels().map_err(|e| format!("levels: {e:?}"))?;
    c.arenas = levels
        .iter()
        .map(|(_, l)| (l.meta.title.clone(), level_doc(l)))
        .collect();
    c.hazards = ["Lava", "Acid"].iter().filter_map(|n| c.mat(n)).collect();
    Ok(c)
}

/// The post-match highlight line: the heaviest hand; else whoever hurt themselves most (≥ 20);
/// else cold feet.
fn highlight(rows: &[PostMatchRow]) -> String {
    let landed = |r: &PostMatchRow| r.damage_dealt + r.env_damage;
    if let Some(r) = rows
        .iter()
        .max_by_key(|r| landed(r))
        .filter(|r| landed(r) > 0)
    {
        return format!("Heaviest Hand: {} · {} damage", r.name, landed(r));
    }
    rows.iter()
        .max_by_key(|r| r.self_damage)
        .filter(|r| r.self_damage >= 20)
        .map_or_else(
            || "Cold Feet: nobody landed a blow".into(),
            |r| {
                format!(
                    "Own Worst Enemy: {} — {} self-damage",
                    r.name, r.self_damage
                )
            },
        )
}

fn level_doc(l: &content::LevelData) -> LevelDoc {
    LevelDoc {
        name: l.meta.title.clone(),
        w: l.w,
        h: l.h,
        cells: Arc::new(l.cells.iter().map(|m| m.0).collect()),
        spawns: l.meta.spawns.iter().map(|&[x, y]| (x, y)).collect(),
        ..LevelDoc::empty()
    }
}

/// `(doc hash the UI model knows, content level blob the room needs)` per starter arena.
fn level_table() -> &'static [(BlobHash, Vec<u8>)] {
    static T: OnceLock<Vec<(BlobHash, Vec<u8>)>> = OnceLock::new();
    T.get_or_init(|| {
        let cat = real_catalog();
        let levels = content::builtin::levels().unwrap_or_default();
        cat.arenas
            .iter()
            .zip(levels.iter())
            .filter_map(|((_, doc), (_, l))| {
                Some((BlobHash::of(&doc.to_bytes()), l.to_blob().ok()?))
            })
            .collect()
    })
}

// ---------------------------------------------------------------------------------------------
// The thread-local room + match

thread_local! {
    static NET: RefCell<Option<Net>> = const { RefCell::new(None) };
    static HUMAN: RefCell<HumanFrame> = RefCell::new(HumanFrame::default());
}

/// Runs `f` on the live local room, if any.
pub fn with_net<R>(f: impl FnOnce(&mut Net) -> R) -> Option<R> {
    NET.with(|n| n.borrow_mut().as_mut().map(f))
}

/// The local human's controls this frame (C2 input), written before the UI clock ticks.
#[derive(Clone, Copy, Debug, Default)]
pub struct HumanFrame {
    pub buttons: u8,
    pub aim: u16,
    /// Enter: end the turn now.
    pub end_turn: bool,
    /// Charge-derived power for the next cast the model sends (world click release).
    pub power: Option<u8>,
    /// Charge fraction while charging, for the HUD aim readout.
    pub charge: Option<u8>,
}

pub fn set_human(f: impl FnOnce(&mut HumanFrame)) {
    HUMAN.with(|h| f(&mut h.borrow_mut()));
}

/// A local match is running (the world shows it; C2's mouse cast goes through the model).
pub fn match_running() -> bool {
    with_net(|n| n.m.as_ref().is_some_and(|m| !m.over_sent)).unwrap_or(false)
}

/// Builds the sim for the room's logged `Start` (tech §4.4).
struct Factory {
    tables: Arc<Tables>,
    /// The resolved init of the last build, for `agent::MatchInfo`.
    init: Rc<RefCell<Option<MatchInit>>>,
}

impl MatchFactory<Sim> for Factory {
    fn check_level(&mut self, _hash: BlobHash, bytes: &[u8]) -> bool {
        content::LevelData::from_blob(bytes).is_ok()
    }

    fn build(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<Sim, String> {
        let mut map = content::Blobs::new();
        let mut want = vec![start.level];
        want.extend(start.seats.iter().filter_map(|s| s.skin));
        for h in want {
            if let Some(b) = blobs.get(h) {
                map.insert(h, b.to_vec());
            }
        }
        let init =
            content::resolve(start, &map, &self.tables).map_err(|e| format!("resolve: {e:?}"))?;
        let sim = Sim::new(self.tables.clone(), &init).map_err(|e| format!("Sim::new: {e:?}"))?;
        *self.init.borrow_mut() = Some(init);
        Ok(sim)
    }
}

type Sess = Session<AnyTransport, Sim, Factory>;

/// Where the room runs.
enum Link {
    /// In this tab: the room host and the server ends of our loopback connections.
    Local {
        host: Box<RoomHost<Loopback>>,
        pending: Rc<RefCell<Vec<Loopback>>>,
    },
    /// Elsewhere (the relay; later a P2P host): only our session's transport.
    Remote,
}

/// Session events kept for [`ClientRooms`] between ticks (bounded).
const MAX_EVENTS: usize = 64;

/// One room (local or remote): our session and, once started, the match drivers.
pub struct Net {
    link: Link,
    session: Sess,
    /// Session events the rooms service has not consumed yet (lobby, blob and ephemeral events
    /// are not kept: the lobby is compared as a whole).
    events: Vec<SessionEvent>,
    /// Relay rooms: seats we asked a spellbook for and have not seen one on yet.
    asked_books: Vec<SeatId>,
    /// Reconnects completed (the game bridge's `state`, for e2e checks).
    reconnects: u32,
    init: Rc<RefCell<Option<MatchInit>>>,
    tables: Arc<Tables>,
    now: u64,
    sub_ms: u32,
    /// The lobby as last reported to the model (doc level hash).
    pub m: Option<Match>,
    /// Per-tick records since the renderer last drained them.
    pub records: Vec<(TickStats, Vec<SimEvent>)>,
    /// A world rebuild is needed (new match sim): the renderer re-uploads everything.
    pub generation: u64,
    pub paused: bool,
    /// The juice callout currently shown (C3 → `HudFacts.callout`), and its time left.
    pub callout: Option<String>,
    callout_ms: u32,
}

/// Drivers of a running (or just finished) match.
pub struct Match {
    pub info: MatchInfo,
    names: Vec<String>,
    kinds: Vec<SeatKind>,
    local: Vec<SeatId>,
    ctls: Vec<Controller>,
    bots: Vec<Option<Bot>>,
    /// The seat follows an LLM's plan this turn (game bridge `act`).
    llm: Vec<Option<u32>>,
    pending: Option<Act>,
    pub log: EventLog,
    /// Per-seat event-log cursor for "since your last observation".
    cursors: Vec<usize>,
    stats: Vec<RowStats>,
    pub over_sent: bool,
}

#[derive(Clone, Copy, Debug, Default)]
struct RowStats {
    dealt: u32,
    env: u32,
    self_dmg: u32,
    kos: u8,
    out_at: Option<u32>,
    /// The seat that last damaged this one (`SimEvent::Damage::by`), credited with its KO.
    last_by: Option<usize>,
}

fn entropy() -> Box<dyn FnMut() -> [u8; 16]> {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = *START.get_or_init(Instant::now);
    let mut n: u64 = 0x9E37_79B9_7F4A_7C15;
    Box::new(move || {
        n = n
            .wrapping_add(start.elapsed().as_nanos() as u64)
            .wrapping_add(0x9E37_79B9_7F4A_7C15);
        let a = splitmix(n);
        let b = splitmix(a);
        let mut out = [0; 16];
        out[..8].copy_from_slice(&a.to_le_bytes());
        out[8..].copy_from_slice(&b.to_le_bytes());
        out
    })
}

fn splitmix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Milliseconds on the wall clock (remote sessions: pings, liveness and reconnect backoff run
/// in real time even when a walker drives the UI clock by hand).
fn wall_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

impl Net {
    fn new(
        link: Link,
        room: &str,
        name: &str,
        kind: TransportKind,
        connect: Box<dyn FnMut() -> AnyTransport>,
    ) -> Net {
        let tables = real_catalog().tables.clone();
        let init = Rc::new(RefCell::new(None));
        let session = Session::new(
            SessionConfig::new(
                RoomCode(room.into()),
                name,
                Role::Player,
                sim::sim_id(tables.content_hash),
                kind,
            ),
            connect,
            Factory {
                tables: tables.clone(),
                init: Rc::clone(&init),
            },
        );
        Net {
            link,
            session,
            events: Vec::new(),
            asked_books: Vec::new(),
            reconnects: 0,
            init,
            tables,
            now: 0,
            sub_ms: 0,
            m: None,
            records: Vec::new(),
            generation: 0,
            paused: false,
            callout: None,
            callout_ms: 0,
        }
    }

    /// A room in this tab (hot-seat, versus bots), ready with the first starter level.
    fn open(name: &str, mode: MatchMode) -> Net {
        let host = RoomHost::new(
            RoomConfig::new(RoomCode(ROOM.into()), RoomKind::Local),
            entropy(),
        );
        let pending: Rc<RefCell<Vec<Loopback>>> = Rc::default();
        let p2 = Rc::clone(&pending);
        let connect = Box::new(move || {
            let (a, b) = Loopback::pair();
            p2.borrow_mut().push(b);
            AnyTransport(Box::new(a))
        });
        let mut n = Net::new(
            Link::Local {
                host: Box::new(host),
                pending,
            },
            ROOM,
            name,
            TransportKind::Local,
            connect,
        );
        n.pump_until(|s| s.lobby().is_some());
        if let Some((_, blob)) = level_table().first() {
            let _ = n.session.set_level(blob.clone());
            n.pump_level();
        }
        if mode != MatchMode::Duel
            && let Some(mut c) = n.session.lobby().map(|l| l.config.clone())
        {
            c.mode = mode;
            let _ = n.session.lobby_op(LobbyOp::SetConfig(c));
            n.pump();
        }
        n
    }

    /// Connects to room `code` on the relay. Nothing is waited for: the welcome, the lobby and
    /// every refusal arrive as session events on later pumps.
    fn connect(code: &str, name: &str) -> Net {
        let code_c = code.to_owned();
        let connect = Box::new(move || with_endpoint(|e| e.connect(&code_c)));
        Net::new(Link::Remote, code, name, TransportKind::Relay, connect)
    }

    pub fn is_remote(&self) -> bool {
        matches!(self.link, Link::Remote)
    }

    /// The session's clock: the UI clock for a room in this tab (deterministic tests), the
    /// wall clock for a remote one.
    fn clock(&self) -> u64 {
        match self.link {
            Link::Local { .. } => self.now,
            Link::Remote => wall_ms(),
        }
    }

    /// One round trip between our session and the room (for a remote room: read what has
    /// arrived and send what is queued).
    fn pump(&mut self) {
        let now = self.clock();
        self.session.flush();
        if let Link::Local { host, pending } = &mut self.link {
            for t in pending.borrow_mut().drain(..) {
                let _ = host.accept(t);
            }
            host.pump(now);
        }
        self.session.pump(now);
        for e in self.session.drain_events() {
            match &e {
                SessionEvent::Failed(f) => bevy::log::warn!("session failed: {f:?}"),
                SessionEvent::Reconnected => self.reconnects += 1,
                SessionEvent::Lobby(_)
                | SessionEvent::BlobReady(_)
                | SessionEvent::Ephemeral { .. } => continue,
                _ => {}
            }
            if self.events.len() < MAX_EVENTS {
                self.events.push(e);
            }
        }
        if self.is_remote() {
            self.fill_spellbooks();
        }
    }

    fn pump_until(&mut self, done: impl Fn(&Sess) -> bool) {
        for _ in 0..64 {
            self.pump();
            if done(&self.session) {
                break;
            }
        }
    }

    /// Pumps until no owned seat's level acknowledgement is pending (the blob arrives in chunks).
    fn pump_level(&mut self) {
        let me = self.me();
        self.pump_until(|s| {
            s.lobby().is_some_and(|l| {
                l.level.is_some()
                    && l.seats
                        .iter()
                        .filter(|x| x.owner == me)
                        .all(|x| x.level_ack != proto::LevelAck::Pending)
            })
        });
    }

    /// Some seat of ours has not acknowledged the room's level yet.
    fn own_level_pending(&self) -> bool {
        let me = self.me();
        self.session.lobby().is_some_and(|l| {
            l.level.is_some()
                && l.seats
                    .iter()
                    .any(|x| x.owner == me && x.level_ack == proto::LevelAck::Pending)
        })
    }

    fn me(&self) -> Option<proto::ConnId> {
        self.session.conn()
    }

    /// Gives every seat this client owns a spellbook (a room starts with none: the empty book).
    ///
    /// A remote room answers later, so each seat is asked once until the lobby shows its book
    /// (or the seats change).
    fn fill_spellbooks(&mut self) {
        let presets = real_catalog().presets.clone();
        let Some(l) = self.session.lobby().cloned() else {
            return;
        };
        if l.started || presets.is_empty() || self.me().is_none() {
            return;
        }
        let remote = self.is_remote();
        self.asked_books.retain(|s| {
            l.seats
                .get(usize::from(s.0))
                .is_some_and(|x| x.spellbook.is_none())
        });
        let mut sent = false;
        for (i, s) in l.seats.iter().enumerate() {
            let seat = SeatId(i as u8); // ≤ MAX_SEATS
            if s.spellbook.is_none() && s.owner == self.me() && !self.asked_books.contains(&seat) {
                let book = presets[i % presets.len()].clone();
                if self
                    .session
                    .lobby_op(LobbyOp::SetSpellbook {
                        seat,
                        spellbook: book,
                    })
                    .is_ok()
                    && remote
                {
                    self.asked_books.push(seat);
                }
                sent = true;
            }
        }
        if sent && !remote {
            self.pump();
        }
    }

    /// The lobby as the model knows it: the level as its doc hash.
    fn lobby_for_model(&self) -> Option<LobbyState> {
        let mut l = self.session.lobby()?.clone();
        if let Some(h) = l.level {
            l.level = level_table()
                .iter()
                .find(|(_, b)| BlobHash::of(b) == h)
                .map_or(Some(h), |(d, _)| Some(*d));
        }
        Some(l)
    }

    fn op(&mut self, op: &LobbyOp) {
        let op = match op {
            LobbyOp::SetLevel(doc) => {
                match level_table().iter().find(|(d, _)| d == doc) {
                    // Re-selecting the current level would reset its acks, and the session
                    // acknowledges a hash only once (net backlog).
                    Some((_, blob))
                        if self.session.lobby().and_then(|l| l.level)
                            == Some(BlobHash::of(blob)) => {}
                    Some((_, blob)) => {
                        let _ = self.session.set_level(blob.clone());
                        if !self.is_remote() {
                            self.pump_level();
                        }
                    }
                    None => bevy::log::warn!("custom levels are not uploaded yet (backlog)"),
                }
                return;
            }
            LobbyOp::BlobOk(_) | LobbyOp::BlobBad(_) => return,
            LobbyOp::Start => {
                self.fill_spellbooks();
                LobbyOp::Start
            }
            o => o.clone(),
        };
        let _ = self.session.lobby_op(op);
        if self.is_remote() {
            // The relay answers on a later pump.
            self.session.flush();
            return;
        }
        self.pump();
        self.pump();
        self.fill_spellbooks();
        if self.session.lockstep().is_some() && self.m.is_none() {
            self.begin_match();
        }
    }

    fn begin_match(&mut self) {
        let Some(init) = self.init.borrow().clone() else {
            return;
        };
        let Some(l) = self.session.lobby().cloned() else {
            return;
        };
        let local = self.session.owned_seats();
        let n = l.seats.len();
        let seats: Vec<SeatId> = (0..n).map(|i| SeatId(i as u8)).collect(); // ≤ MAX_SEATS
        let bots = l
            .seats
            .iter()
            .zip(&seats)
            .map(|(s, &id)| match s.kind {
                SeatKind::Bot(BotKind::Easy) if local.contains(&id) => {
                    Some(Bot::new(agent::BotKind::Easy, id))
                }
                SeatKind::Bot(BotKind::Tactical) if local.contains(&id) => {
                    Some(Bot::new(agent::BotKind::Tactical, id))
                }
                _ => None,
            })
            .collect();
        self.m = Some(Match {
            info: MatchInfo::from_init(&init),
            names: l.seats.iter().map(|s| s.name.clone()).collect(),
            kinds: l.seats.iter().map(|s| s.kind).collect(),
            local,
            ctls: seats.iter().map(|&s| Controller::new(s)).collect(),
            bots,
            llm: vec![None; n],
            pending: None,
            log: EventLog::new(),
            cursors: vec![0; n],
            stats: vec![RowStats::default(); n],
            over_sent: false,
        });
        self.records.clear();
        self.generation += 1;
        self.callout = None;
    }

    /// The one local human team in a match against bots (victory/defeat stings); `None` for
    /// hot-seat (any win plays the victory chord).
    pub fn local_team(&self) -> Option<sim::TeamId> {
        let m = self.m.as_ref()?;
        let mut teams = m
            .local
            .iter()
            .filter(|s| m.kinds.get(usize::from(s.0)) == Some(&SeatKind::Human))
            .filter_map(|s| m.info.seats.get(usize::from(s.0)).map(|x| x.team));
        let first = teams.next()?;
        teams.all(|t| t == first).then_some(first)
    }

    /// The active seat is a local human's (aim arc, mouse casts).
    pub fn human_turn(&self) -> bool {
        self.sim()
            .and_then(|s| s.turn().active_seat)
            .is_some_and(|s| self.human_seat(s))
    }

    pub fn sim(&self) -> Option<&Sim> {
        self.session.lockstep().map(|l| l.sim())
    }

    fn human_seat(&self, seat: SeatId) -> bool {
        self.m.as_ref().is_some_and(|m| {
            m.local.contains(&seat)
                && m.kinds.get(usize::from(seat.0)) == Some(&SeatKind::Human)
                && m.llm.get(usize::from(seat.0)).is_some_and(Option::is_none)
        })
    }

    /// Advances the match by `dt_ms` of (possibly manual) time.
    /// Shows a C3 highlight callout in `hud.toast.callout` for `ms`.
    pub fn show_callout(&mut self, text: &str, ms: u32) {
        self.callout = Some(text.to_owned());
        self.callout_ms = ms;
    }

    fn step(&mut self, dt_ms: u32, human: &mut HumanFrame) {
        self.now += u64::from(dt_ms);
        self.callout_ms = self.callout_ms.saturating_sub(dt_ms);
        if self.callout_ms == 0 {
            self.callout = None;
        }
        if self.m.is_none() {
            self.pump();
            return;
        }
        // Only a room in this tab can hold still; a remote match runs on the room's clock.
        if self.paused && !self.is_remote() {
            self.pump();
            return;
        }
        let total = self.sub_ms + dt_ms.min(1_000) * sim::TICKS_PER_SECOND;
        let ticks = (total / 1000).min(MAX_TICKS_PER_CALL);
        self.sub_ms = total % 1000;
        let mut pumps = 0;
        let mut done = 0;
        while done < ticks {
            let mut ev = Vec::new();
            let Some(ls) = self.session.lockstep_mut() else {
                break;
            };
            let turn_before = ls.sim().turn().turn;
            if ls.advance(1, &mut ev) > 0 {
                done += 1;
                self.record(turn_before, ev);
                continue;
            }
            let Some(seat) = ls.local_turn() else {
                if pumps >= MAX_PUMPS {
                    break;
                }
                pumps += 1;
                self.pump();
                continue;
            };
            let input = self.input_for(seat, human);
            let Some(ls) = self.session.lockstep_mut() else {
                break;
            };
            if ls.push_local(input, &mut ev) {
                if let Some(m) = &mut self.m {
                    m.ctls[usize::from(seat.0)].observe(&ev);
                }
                done += 1;
                self.record(turn_before, ev);
            } else {
                break;
            }
        }
        self.pump();
    }

    fn input_for(&mut self, seat: SeatId, human: &mut HumanFrame) -> TickInput {
        let i = usize::from(seat.0);
        if self.human_seat(seat) {
            let m = self.m.as_mut().expect("checked");
            let mut act = m.pending.take();
            if act.is_none() && std::mem::take(&mut human.end_turn) {
                act = Some(Act::EndTurn);
            }
            if let (Some(Act::Cast { power, .. }), Some(p)) = (&mut act, human.power.take()) {
                *power = p;
            }
            return TickInput {
                buttons: human.buttons,
                aim: human.aim,
                act,
            };
        }
        let Some(sim) = self.session.lockstep().map(|l| l.sim().clone()) else {
            return TickInput::default();
        };
        let m = self.m.as_mut().expect("checked");
        let ctl = &mut m.ctls[i];
        if ctl.wants_plan(&sim) {
            let plan = match (m.bots[i], m.llm[i]) {
                (_, Some(_)) => TurnPlan {
                    steps: vec![agent::Step::EndTurn],
                },
                (Some(b), None) => b.plan(&sim, &m.info),
                (None, None) => TurnPlan {
                    steps: vec![agent::Step::EndTurn],
                },
            };
            ctl.set_plan(&sim, &plan);
        }
        ctl.input(&sim, &m.info)
    }

    fn record(&mut self, turn_before: u32, ev: Vec<SimEvent>) {
        let Some(ls) = self.session.lockstep() else {
            return;
        };
        let sim = ls.sim();
        let t = sim.turn();
        if let Some(m) = &mut self.m {
            m.log.push(&self.tables, turn_before, &ev);
            if t.turn != turn_before {
                // A new turn: LLM control lasts one turn of that seat.
                for l in &mut m.llm {
                    if l.is_some_and(|at| at != t.turn) {
                        *l = None;
                    }
                }
            }
            let wizards = sim.wizards();
            let seat_of = |w: WizardId| {
                wizards
                    .iter()
                    .find(|v| v.id == w)
                    .and_then(|v| v.seat)
                    .map(|s| usize::from(s.0))
            };
            for e in &ev {
                match *e {
                    SimEvent::Damage {
                        wizard,
                        amount,
                        cause,
                        by,
                        ..
                    } => {
                        // Credit the seat the sim names; hazards, the tide, reaction chains and
                        // falls (`by: None`) are nobody's.
                        let victim = seat_of(wizard);
                        let by = by.map(|s| usize::from(s.0));
                        let env = !matches!(
                            cause,
                            sim::DamageCause::Hit | sim::DamageCause::Blast | sim::DamageCause::Arc
                        );
                        if let Some(v) = victim.filter(|v| *v < m.stats.len())
                            && by.is_some_and(|b| b != v)
                        {
                            m.stats[v].last_by = by;
                        }
                        if let Some(by) = by.filter(|b| *b < m.stats.len()) {
                            if victim == Some(by) {
                                m.stats[by].self_dmg += u32::from(amount);
                            } else if env {
                                m.stats[by].env += u32::from(amount);
                            } else {
                                m.stats[by].dealt += u32::from(amount);
                            }
                        }
                    }
                    SimEvent::Knockout { wizard, .. } | SimEvent::RingOut { wizard, .. } => {
                        if let Some(v) = seat_of(wizard).filter(|v| *v < m.stats.len()) {
                            m.stats[v].out_at.get_or_insert(sim.tick_count());
                            if let Some(by) = m.stats[v].last_by
                                && by != v
                                && by < m.stats.len()
                            {
                                m.stats[by].kos = m.stats[by].kos.saturating_add(1);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if self.records.len() < MAX_RECORDS {
            self.records.push((*sim.stats(), ev));
        }
    }

    fn facts(&self, human: &HumanFrame) -> Option<HudFacts> {
        let sim = self.sim()?;
        let t = sim.turn();
        let wizards = sim.wizards();
        let active = t
            .active_wizard
            .and_then(|id| wizards.iter().find(|w| w.id == id));
        let human_turn = t.active_seat.is_some_and(|s| self.human_seat(s));
        Some(HudFacts {
            phase: Some(t.phase),
            turn: t.turn,
            round: t.round,
            ticks_left: t.ticks_left,
            wind_pct: t.wind,
            active_seat: t.active_seat,
            active_wizard: t.active_wizard,
            wizards: wizards
                .iter()
                .map(|w| HudWizard {
                    id: w.id,
                    team: w.team,
                    hp: w.hp,
                    mana: w.mana,
                    hover: w.hover,
                    stain: top_stain(&w.stains),
                    danger: agent::world::danger(sim, w).is_some(),
                })
                .collect(),
            wand_cooldowns: active.map_or([0; 4], |w| w.cooldowns),
            swift_cooldown: active.map_or(0, |w| w.swift_cooldown),
            swift_used: t.swift_used,
            aim: (human_turn && matches!(t.phase, TurnPhase::Action)).then_some(HudAim {
                angle: human.aim,
                power: human.charge.unwrap_or(0),
            }),
            callout: self.callout.clone(),
        })
    }

    fn post_match(&self) -> Option<PostMatchFacts> {
        let ls = self.session.lockstep()?;
        let m = self.m.as_ref()?;
        let end = ls.sim().tick_count();
        let teams = &m.info;
        let rows: Vec<PostMatchRow> = m
            .names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let s = m.stats[i];
                PostMatchRow {
                    name: name.clone(),
                    team: teams.seats.get(i).map_or(sim::TeamId(i as u8), |x| x.team), // ≤ MAX_SEATS
                    survived_ticks: s.out_at.unwrap_or(end),
                    damage_dealt: s.dealt,
                    env_damage: s.env,
                    self_damage: s.self_dmg,
                    kos: s.kos,
                }
            })
            .collect();
        let highlight = Some(highlight(&rows));
        Some(PostMatchFacts {
            outcome: ls.outcome().or(match ls.sim().needs() {
                Needs::Finished(o) => Some(o),
                _ => None,
            }),
            rows,
            highlight,
        })
    }

    fn finished(&self) -> bool {
        self.session
            .lockstep()
            .is_some_and(|l| l.outcome().is_some() || matches!(l.sim().needs(), Needs::Finished(_)))
            || self
                .session
                .lockstep()
                .is_some_and(|l| l.desync().is_some())
    }

    // --- The game bridge (tech §5.6): `window.__brimstroke_game`.

    /// The seat an agent would act for: the active seat if it is ours, else our first seat.
    fn agent_seat(&self) -> Option<SeatId> {
        let m = self.m.as_ref()?;
        let t = self.sim()?.turn();
        t.active_seat
            .filter(|s| m.local.contains(s))
            .or_else(|| m.local.first().copied())
    }

    fn observe_json(&mut self, detail: &str) -> Result<Value, String> {
        let detail = match detail.trim().trim_matches('"') {
            "" | "brief" => Detail::Brief,
            "standard" => Detail::Standard,
            "full" => Detail::Full,
            d => return Err(format!("unknown detail {d:?}: brief | standard | full")),
        };
        let seat = self.agent_seat().ok_or("no match running")?;
        let sim = self.sim().ok_or("no match running")?.clone();
        let m = self.m.as_mut().ok_or("no match running")?;
        let i = usize::from(seat.0);
        let lines = m.log.since(m.cursors[i]);
        m.cursors[i] = m.log.len();
        let obs = agent::obs::observe(&sim, &m.info, seat, detail, &lines);
        serde_json::to_value(obs).map_err(|e| e.to_string())
    }

    fn act_json(&mut self, plan: &str) -> Result<Value, String> {
        let sim = self.sim().ok_or("no match running")?.clone();
        let t = sim.turn();
        let seat = t
            .active_seat
            .filter(|s| self.m.as_ref().is_some_and(|m| m.local.contains(s)))
            .ok_or("not your turn: the active seat is not driven by this client")?;
        if t.phase != TurnPhase::Action && t.phase != TurnPhase::TurnIntro {
            return Err(format!("too late this turn: phase is {:?}", t.phase));
        }
        let plan = TurnPlan::from_json(plan).map_err(|e| format!("{e:?}"))?;
        let m = self.m.as_mut().ok_or("no match running")?;
        let wizard = sim
            .wizards()
            .iter()
            .find(|w| w.seat == Some(seat) && w.alive)
            .map(|w| w.id);
        if let Some(w) = wizard
            && let Err(e) = plan.check(&sim, &m.info, w)
        {
            return Err(format!("{e:?}"));
        }
        let i = usize::from(seat.0);
        m.llm[i] = Some(t.turn);
        m.ctls[i].set_plan(&sim, &plan);
        Ok(json!({"ok": true, "seat": seat.0, "turn": t.turn, "steps": plan.steps.len()}))
    }

    fn state_json(&self) -> Value {
        let Some(sim) = self.sim() else {
            let l = self.session.lobby();
            return json!({"running": false, "lobby": l.map(|l| l.seats.len())});
        };
        let t = sim.turn();
        let m = self.m.as_ref();
        let seat = t.active_seat;
        let driver = seat.and_then(|s| {
            let m = m?;
            let i = usize::from(s.0);
            Some(if !m.local.contains(&s) {
                "remote"
            } else if m.llm[i].is_some() {
                "llm"
            } else if m.bots[i].is_some() {
                "bot"
            } else {
                "human"
            })
        });
        let reports = seat
            .and_then(|s| m.map(|m| m.ctls[usize::from(s.0)].reports().to_vec()))
            .unwrap_or_default();
        json!({
            "running": true,
            "tick": sim.tick_count(),
            "phase": format!("{:?}", t.phase),
            "turn": t.turn,
            "round": t.round,
            "ticks_left": t.ticks_left,
            "active_seat": seat.map(|s| s.0),
            "active_wizard": t.active_wizard.map(|w| w.0),
            "driver": driver,
            "your_seats": m.map(|m| m.local.iter().map(|s| s.0).collect::<Vec<_>>()),
            "outcome": self.post_match().and_then(|p| p.outcome).map(|o| match o {
                Outcome::Win(team) => json!({"win": team.0}),
                Outcome::Draw => json!("draw"),
            }),
            "reports": reports,
            // Lockstep agreement (two-tab e2e): the last confirmed turn hash and its count.
            "hash": self.session.lockstep().and_then(|l| l.hash_trail().last()).map(|h| format!("{:016x}", h.hash)),
            "hashes": self.session.lockstep().map_or(0, |l| l.hash_trail().len()),
            "transport": format!("{:?}", self.session.badge()),
            "reconnects": self.reconnects,
        })
    }
}

/// A finished lobby as the rematch screen shows it: not started, humans unready.
fn rematch_lobby(mut l: LobbyState) -> LobbyState {
    l.started = false;
    for s in l.seats.iter_mut().filter(|s| s.kind == SeatKind::Human) {
        s.ready = false;
    }
    l
}

fn top_stain(stains: &[u8; sim::view::STATUS_KINDS]) -> Option<(StatusKind, u8)> {
    const KINDS: [StatusKind; sim::view::STATUS_KINDS] = [
        StatusKind::Wet,
        StatusKind::Oiled,
        StatusKind::Burning,
        StatusKind::Corroding,
        StatusKind::Slimed,
        StatusKind::Choking,
        StatusKind::Chilled,
        StatusKind::Shocked,
        StatusKind::Polymorphed,
    ];
    stains
        .iter()
        .zip(KINDS)
        .filter(|(g, _)| **g > 0)
        .max_by_key(|(g, _)| **g)
        .map(|(g, k)| (k, *g))
}

/// One `window.__brimstroke_game` call (tech §5.6).
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn bridge_call(method: &str, arg: &str) -> String {
    let r: Result<Value, String> = with_net(|n| match method {
        "observe" => n.observe_json(arg),
        "act" => n.act_json(arg),
        "state" => Ok(n.state_json()),
        other => Err(format!("unknown game bridge method {other}")),
    })
    .unwrap_or_else(|| match method {
        "state" => Ok(json!({"running": false})),
        _ => Err("no local room: start a Quick Duel or a local room first".into()),
    });
    match r {
        Ok(v) => v.to_string(),
        Err(e) => json!({"error": e}).to_string(),
    }
}

// ---------------------------------------------------------------------------------------------
// The UI services

/// Rooms: real local and relay rooms in [`Mode::Real`], the scripted stub otherwise (and for
/// P2P until I2b wires `RtcWeb` in).
#[derive(Clone, Debug)]
pub struct ClientRooms {
    pub mode: Mode,
    pub stub: LoopbackRooms,
    /// The current room is a real one (local or relay) in [`NET`].
    local: bool,
    /// The current room is on the relay: where its handshake is.
    relay: Option<RelayRoom>,
    /// The lobby as last handed to the model.
    lobby: Option<LobbyState>,
    /// Replays a finished room's seats into a fresh one before the next lobby action.
    rematch: Option<(String, LobbyState)>,
    name: String,
}

/// A relay room's progress (tech §4.5): create (`POST /api/rooms`), connect and `Welcome`.
#[derive(Clone, Debug)]
struct RelayRoom {
    phase: RelayPhase,
    /// The transport badge last sent to the model.
    shown: Option<TransportState>,
    /// A lobby request is in flight since this wall-clock ms (walkers wait for the answer).
    waiting_since: Option<u64>,
    /// When the lobby last changed (wall-clock ms).
    last_change: u64,
    /// LLM Harness Slot claim tokens last sent to the model (admin only).
    tokens: Vec<(SeatId, String)>,
    /// The match ended: the room's later lobby states no longer reach the model (no rematch on
    /// the relay yet, F1 backlog 3).
    over: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RelayPhase {
    /// Waiting for the relay to make a room.
    Creating {
        mode: MatchMode,
    },
    /// Connecting to it; `create` is set when we made the room (we then pick its level and
    /// mode once welcomed).
    Joining {
        create: Option<MatchMode>,
    },
    InRoom,
}

/// How long a sent lobby request keeps [`RoomService::busy`] true without an answer.
const RELAY_ANSWER_MS: u64 = 3_000;
/// The room has answered once the lobby changed after the request and then stayed quiet this
/// long (requests are not acknowledged one by one, and a change may answer an earlier one).
const RELAY_QUIET_MS: u64 = 250;

fn rtt_state(rtt: Option<u64>) -> TransportState {
    TransportState::Relay {
        rtt_ms: rtt.map_or(0, |r| r.min(u64::from(u16::MAX)) as u16),
    }
}

impl ClientRooms {
    pub fn new(mode: Mode, level: BlobHash) -> ClientRooms {
        ClientRooms {
            mode,
            stub: LoopbackRooms::new(level),
            local: false,
            relay: None,
            lobby: None,
            rematch: None,
            name: String::new(),
        }
    }

    fn changed(&mut self) -> Vec<UiAction> {
        let now = with_net(|n| n.lobby_for_model()).flatten();
        let mut out = Vec::new();
        if now != self.lobby {
            if let Some(l) = &now {
                out.push(UiAction::LobbyChanged(Box::new(l.clone())));
            }
            self.lobby = now;
        }
        out
    }

    /// Once the match has ended: the lobby as the rematch screen shows it (not started, humans
    /// unready), remembered for [`ClientRooms::rebuild`]. `Some` the first time only.
    fn prepare_rematch(&mut self) -> Option<LobbyState> {
        if self.rematch.is_some()
            || !with_net(|n| n.m.as_ref().is_some_and(|m| m.over_sent)).unwrap_or(false)
        {
            return None;
        }
        let l = rematch_lobby(self.lobby.clone()?);
        self.rematch = Some((self.name.clone(), l.clone()));
        self.lobby = Some(l.clone());
        Some(l)
    }

    /// A finished room cannot start again (F1 backlog 3): a fresh room with the same seats.
    fn rebuild(&mut self) {
        let Some((name, old)) = self.rematch.take() else {
            return;
        };
        let net = Net::open(&name, old.config.mode);
        NET.with(|n| *n.borrow_mut() = Some(net));
        with_net(|n| {
            let me = n.me();
            for s in old.seats.iter().skip(1) {
                let op = match s.kind {
                    SeatKind::Bot(k) => LobbyOp::AddBot(k),
                    SeatKind::Human if s.owner.is_some() => LobbyOp::AddLocalSeat,
                    _ => continue,
                };
                let _ = n.session.lobby_op(op);
                n.pump();
            }
            let _ = n.session.lobby_op(LobbyOp::SetConfig(old.config.clone()));
            n.pump();
            if let Some(cur) = n.session.lobby().cloned() {
                for (i, (s, c)) in old.seats.iter().zip(&cur.seats).enumerate() {
                    let seat = SeatId(i as u8); // ≤ MAX_SEATS
                    if c.owner != me {
                        continue;
                    }
                    if let Some(b) = &s.spellbook {
                        let _ = n.session.lobby_op(LobbyOp::SetSpellbook {
                            seat,
                            spellbook: b.clone(),
                        });
                    }
                    if s.team != c.team {
                        let _ = n.session.lobby_op(LobbyOp::SetTeam { seat, team: s.team });
                    }
                }
                n.pump();
            }
            if let Some(h) = old.level {
                n.op(&LobbyOp::SetLevel(h));
            }
            n.fill_spellbooks();
        });
    }

    /// Drops the current real room, if any.
    fn close_room(&mut self) {
        if self.local {
            with_net(|n| n.session.leave());
            NET.with(|n| *n.borrow_mut() = None);
        }
        self.local = false;
        self.relay = None;
        self.lobby = None;
        self.rematch = None;
    }

    /// A relay handshake that ended before `Welcome`: the model's create or join error.
    fn relay_refused(&mut self, create: bool, code: ErrorCode) -> Vec<UiAction> {
        self.close_room();
        if create {
            vec![UiAction::CreateFailed]
        } else {
            vec![UiAction::JoinFailed(code)]
        }
    }

    /// Relay rooms: the create request, the session's events, the lobby and the badge.
    fn relay_tick(&mut self) -> Vec<UiAction> {
        let Some(mut r) = self.relay.clone() else {
            return Vec::new();
        };
        if let RelayPhase::Creating { mode } = r.phase {
            match with_endpoint(|e| e.poll_create()) {
                None => return Vec::new(),
                Some(Err(why)) => {
                    bevy::log::warn!("relay: create failed: {why}");
                    return self.relay_refused(true, ErrorCode::RoomNotFound);
                }
                Some(Ok(code)) => {
                    let net = Net::connect(&code, &self.name);
                    NET.with(|n| *n.borrow_mut() = Some(net));
                    self.local = true;
                    r.phase = RelayPhase::Joining { create: Some(mode) };
                }
            }
        }
        let Some((events, rtt, reconnecting)) = with_net(|n| {
            n.pump();
            let reconnecting = *n.session.state() == SessionState::Reconnecting;
            (std::mem::take(&mut n.events), n.session.rtt(), reconnecting)
        }) else {
            self.relay = None;
            return Vec::new();
        };
        let mut out = Vec::new();
        for e in events {
            match (r.phase, e) {
                (RelayPhase::Joining { create }, SessionEvent::Welcome { seat, .. }) => {
                    if let Some(mode) = create {
                        with_net(|n| {
                            if let Some((_, blob)) = level_table().first() {
                                let _ = n.session.set_level(blob.clone());
                            }
                            if let Some(mut c) = n.session.lobby().map(|l| l.config.clone())
                                && c.mode != mode
                            {
                                c.mode = mode;
                                let _ = n.session.lobby_op(LobbyOp::SetConfig(c));
                            }
                            n.session.flush();
                        });
                        r.waiting_since = Some(wall_ms());
                    }
                    r.phase = RelayPhase::InRoom;
                    self.lobby = with_net(|n| n.lobby_for_model()).flatten();
                    let Some(l) = self.lobby.clone() else {
                        return self.relay_refused(create.is_some(), ErrorCode::RoomNotFound);
                    };
                    out.push(UiAction::RoomJoined {
                        lobby: Box::new(l),
                        seat,
                    });
                    r.shown = Some(rtt_state(rtt));
                    out.push(UiAction::Transport(rtt_state(rtt)));
                }
                (RelayPhase::Joining { create }, SessionEvent::Failed(f)) => {
                    let code = match f {
                        Failure::Refused(c) => c,
                        _ => ErrorCode::RoomNotFound,
                    };
                    return self.relay_refused(create.is_some(), code);
                }
                // Never welcomed and the connection is gone: the relay is unreachable or
                // refused the upgrade.
                (RelayPhase::Joining { create }, SessionEvent::Reconnecting) => {
                    return self.relay_refused(create.is_some(), ErrorCode::RoomNotFound);
                }
                (RelayPhase::InRoom, SessionEvent::Error(code)) => {
                    r.waiting_since = None;
                    if matches!(code, ErrorCode::NotAdmin | ErrorCode::CannotStart) {
                        out.push(UiAction::JoinFailed(code));
                    } else {
                        bevy::log::warn!("relay: room refused a request: {code:?}");
                    }
                }
                (RelayPhase::InRoom, SessionEvent::Reconnecting) => {
                    r.shown = Some(TransportState::Reconnecting);
                    out.push(UiAction::Transport(TransportState::Reconnecting));
                }
                (RelayPhase::InRoom, SessionEvent::Reconnected) => {
                    r.shown = Some(rtt_state(rtt));
                    out.push(UiAction::Transport(rtt_state(rtt)));
                }
                // Kicked (the token no longer holds a seat), the room is gone, or the relay
                // stayed unreachable: back to the title (the model says why).
                (RelayPhase::InRoom, SessionEvent::Failed(f)) => {
                    let code = match f {
                        Failure::Refused(c) => c,
                        _ => ErrorCode::RoomNotFound,
                    };
                    self.close_room();
                    out.push(UiAction::JoinFailed(code));
                    return out;
                }
                // Read whole from the session below.
                (_, SessionEvent::ClaimToken { .. }) => {}
                (_, e) => bevy::log::info!("relay: {e:?}"),
            }
        }
        if r.phase == RelayPhase::InRoom {
            if !r.over {
                let changed = self.changed();
                if !changed.is_empty() {
                    r.last_change = wall_ms();
                }
                out.extend(changed);
            }
            let tokens: Vec<(SeatId, String)> = with_net(|n| {
                n.session
                    .claim_tokens()
                    .into_iter()
                    .map(|(s, t)| (s, t.to_hex()))
                    .collect()
            })
            .unwrap_or_default();
            if tokens != r.tokens {
                r.tokens = tokens.clone();
                out.push(UiAction::ClaimTokens(tokens));
            }
            if !r.over && with_net(|n| n.m.as_ref().is_some_and(|m| m.over_sent)).unwrap_or(false) {
                r.over = true;
            }
            // The RTT read-out follows the pings once the badge is not "Reconnecting".
            if !reconnecting
                && r.shown != Some(TransportState::Reconnecting)
                && r.shown != Some(rtt_state(rtt))
            {
                r.shown = Some(rtt_state(rtt));
                out.push(UiAction::Transport(rtt_state(rtt)));
            }
        }
        if self.relay.is_some() {
            self.relay = Some(r);
        }
        out
    }
}

impl RoomService for ClientRooms {
    fn create(&mut self, name: &str, mode: MatchMode, transport: RoomTransport) -> Vec<UiAction> {
        if self.mode == Mode::Stub || transport == RoomTransport::P2pHost {
            self.close_room();
            return self.stub.create(name, mode, transport);
        }
        self.close_room();
        self.name = name.to_owned();
        if transport == RoomTransport::Relay {
            with_endpoint(|e| e.create());
            self.relay = Some(RelayRoom {
                phase: RelayPhase::Creating { mode },
                shown: None,
                waiting_since: None,
                last_change: 0,
                tokens: Vec::new(),
                over: false,
            });
            // A native endpoint answers at once; the browser's `fetch` on a later tick.
            return self.relay_tick();
        }
        let net = Net::open(name, mode);
        let seat = net.session.owned_seats().first().copied();
        NET.with(|n| *n.borrow_mut() = Some(net));
        self.local = true;
        self.lobby = with_net(|n| n.lobby_for_model()).flatten();
        match &self.lobby {
            Some(l) => vec![
                UiAction::RoomJoined {
                    lobby: Box::new(l.clone()),
                    seat,
                },
                UiAction::Transport(TransportState::Local),
            ],
            None => vec![UiAction::CreateFailed],
        }
    }

    fn join(&mut self, code: &RoomCode, name: &str) -> Vec<UiAction> {
        self.close_room();
        if self.mode == Mode::Stub {
            return self.stub.join(code, name);
        }
        self.name = name.to_owned();
        let net = Net::connect(&code.0, name);
        NET.with(|n| *n.borrow_mut() = Some(net));
        self.local = true;
        self.relay = Some(RelayRoom {
            phase: RelayPhase::Joining { create: None },
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });
        self.relay_tick()
    }

    fn lobby(&mut self, op: &LobbyOp) -> Vec<UiAction> {
        if !self.local {
            return self.stub.lobby(op);
        }
        if let Some(r) = &mut self.relay {
            if r.phase == RelayPhase::InRoom {
                with_net(|n| n.op(op));
                r.waiting_since = Some(wall_ms());
            }
            return Vec::new();
        }
        self.prepare_rematch();
        self.rebuild();
        let before = with_net(|n| n.session.lobby().cloned()).flatten();
        with_net(|n| n.op(op));
        let after = with_net(|n| n.session.lobby().cloned()).flatten();
        let mut out = self.changed();
        // The room refused it (not admin, full, cannot start): say so like the stub does.
        if before == after && !matches!(op, LobbyOp::SetName(_) | LobbyOp::SetReady(_)) {
            let code = match op {
                LobbyOp::AddBot(_) | LobbyOp::AddLocalSeat => Some(ErrorCode::RoomFull),
                LobbyOp::Start => Some(ErrorCode::CannotStart),
                _ => None,
            };
            if let Some(c) = code {
                out.push(UiAction::JoinFailed(c));
            }
        }
        out
    }

    fn leave(&mut self) {
        self.close_room();
        self.stub.leave();
    }

    fn p2p(&mut self, op: &P2pOp) -> Vec<UiAction> {
        self.close_room();
        self.stub.p2p(op)
    }

    fn tick(&mut self) -> Vec<UiAction> {
        if self.relay.is_some() {
            return self.relay_tick();
        }
        if !self.local {
            return self.stub.tick();
        }
        if let Some(l) = self.prepare_rematch() {
            return vec![UiAction::LobbyChanged(Box::new(l))];
        }
        if self.rematch.is_some() {
            return Vec::new();
        }
        self.changed()
    }

    fn state(&self) -> Option<&LobbyState> {
        if self.local {
            self.lobby.as_ref()
        } else {
            self.stub.state()
        }
    }

    fn busy(&self) -> bool {
        match &self.relay {
            Some(r) => match r.phase {
                RelayPhase::Creating { .. } | RelayPhase::Joining { .. } => true,
                RelayPhase::InRoom => {
                    let now = wall_ms();
                    let awaiting = r.waiting_since.is_some_and(|t| {
                        now.saturating_sub(t) < RELAY_ANSWER_MS
                            && (r.last_change < t
                                || now.saturating_sub(r.last_change) < RELAY_QUIET_MS)
                    });
                    // An answer is due, or a level is still reaching our own seats.
                    awaiting
                        || (r
                            .waiting_since
                            .is_none_or(|t| now.saturating_sub(t) < 2 * RELAY_ANSWER_MS)
                            && with_net(|n| n.own_level_pending()).unwrap_or(false))
                }
            },
            None => !self.local && self.stub.busy(),
        }
    }

    fn match_ended(&mut self) {
        if !self.local {
            self.stub.match_ended();
        }
    }
}

/// The match: the real lockstep sim for local rooms, the scripted sim otherwise.
#[derive(Clone, Debug, Default)]
pub struct ClientSim {
    pub stub: ScriptedSim,
    real: bool,
}

impl SimService for ClientSim {
    fn start_match(&mut self, lobby: &LobbyState, local: Option<SeatId>) {
        self.real = with_net(|n| {
            if n.m.is_none() && n.session.lockstep().is_some() {
                n.begin_match();
            }
            // A remote room's `Start` may still be on its way: the match begins on a later tick.
            n.m.is_some() || n.is_remote()
        })
        .unwrap_or(false);
        if !self.real {
            self.stub.start_match(lobby, local);
        }
    }

    fn start_sandbox(&mut self) {
        self.real = false;
        self.stub.start_sandbox();
    }

    fn act(&mut self, act: Act) {
        if !self.real {
            return self.stub.act(act);
        }
        with_net(|n| {
            if let Some(m) = &mut n.m {
                m.pending = Some(act);
            }
        });
    }

    fn concede(&mut self) -> Vec<UiAction> {
        if !self.real {
            return self.stub.concede();
        }
        with_net(|n| {
            let Some(m) = &n.m else { return };
            let active = n.sim().and_then(|s| s.turn().active_seat);
            let seat = active.filter(|s| n.human_seat(*s)).or_else(|| {
                m.local
                    .iter()
                    .copied()
                    .find(|s| m.kinds[usize::from(s.0)] == SeatKind::Human)
            });
            if let Some(s) = seat {
                let _ = n.session.concede(s);
                n.pump();
                n.pump();
            }
        });
        Vec::new()
    }

    fn testbox(&mut self, op: &TestboxOp) -> Vec<UiAction> {
        self.stub.testbox(op)
    }

    fn level_physics(&mut self, running: bool) {
        self.stub.level_physics(running);
    }

    fn stop(&mut self) {
        self.real = false;
        self.stub.stop();
    }

    fn tick(&mut self, dt_ms: u32) -> Vec<UiAction> {
        if !self.real {
            return self.stub.tick(dt_ms);
        }
        let mut out = self.stub.tick(dt_ms); // level physics read-outs
        let human = HUMAN.with(|h| *h.borrow());
        let r = with_net(|n| {
            if n.m.is_none() && n.session.lockstep().is_some() {
                n.begin_match();
            }
            let mut h = human;
            n.step(dt_ms, &mut h);
            HUMAN.with(|x| {
                let mut x = x.borrow_mut();
                x.end_turn = h.end_turn;
                x.power = h.power;
            });
            let mut out = Vec::new();
            if let Some(f) = n.facts(&h) {
                out.push(UiAction::HudFacts(Box::new(f)));
            }
            if n.finished() && n.m.as_ref().is_some_and(|m| !m.over_sent) {
                if let Some(p) = n.post_match() {
                    out.push(UiAction::MatchOver(Box::new(p)));
                }
                // The rematch screen's lobby, before any click can reach the finished room.
                if let Some(l) = n.lobby_for_model() {
                    out.push(UiAction::LobbyChanged(Box::new(rematch_lobby(l))));
                }
                if let Some(m) = &mut n.m {
                    m.over_sent = true;
                }
            }
            out
        });
        match r {
            Some(v) => out.extend(v),
            None => self.real = false,
        }
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Bevy side

/// Routes C2's world input into the local match and installs the game bridge.
pub struct PlayPlugin;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ForwardInput;

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            forward_input
                .in_set(ForwardInput)
                .after(crate::game::GameSet::Input)
                .before(crate::game::GameSet::Tick),
        )
        .add_systems(Update, route_callouts.after(crate::game::GameSet::Sprites));
        #[cfg(target_arch = "wasm32")]
        app.add_systems(
            bevy::prelude::Startup,
            |_main: bevy::ecs::system::NonSendMarker| bridge::install_bridge(),
        );
    }
}

/// C2's controls → [`HumanFrame`]; a released charge becomes a world click through the UI
/// model (which validates cooldown and mana and owns the overcast warning), aimed by C2 and
/// powered by the charge. Q / 1–4 reach the model as keys already.
fn forward_input(
    mut input: ResMut<crate::input::LocalInput>,
    windows: Query<&Window>,
    rig: Option<Res<crate::camera::CameraRig>>,
    actors: Res<crate::game::Actors>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    if !match_running() {
        return;
    }
    // The dock's selected wand (button or 1–4) is the one C2 previews and casts.
    if let Some(w) = crate::ui_view::selected_wand() {
        input.wand = w;
    }
    let pending = input.pending_take();
    let charge = input
        .charge()
        .map(|c| (c * 100.0).round().clamp(1.0, 100.0) as u8);
    let mut click = None;
    set_human(|h| {
        h.buttons = input.buttons;
        h.aim = input.aim;
        h.charge = charge;
        match pending {
            Some(Act::EndTurn) => h.end_turn = true,
            Some(Act::Cast { power, .. }) => {
                h.power = Some(power);
                click = Some(());
            }
            _ => {}
        }
    });
    if click.is_some() {
        let cell = windows
            .iter()
            .next()
            .and_then(Window::cursor_position)
            .zip(rig)
            .and_then(|(c, rig)| rig.screen_to_cell(c, actors.size));
        let (x, y) = cell.map_or((0, 0), |c| (c.x, c.y));
        crate::ui_view::world_click(x, y);
    }
}

/// C3's callouts become `HudFacts.callout` (D2's `hud.toast.callout` is the one renderer).
fn route_callouts(
    mut callouts: bevy::prelude::MessageReader<crate::juice::Callout>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    // TUNE(neon): matches C3's banner time (`callout_ms`).
    const SHOW_MS: u32 = 1_800;
    for c in callouts.read() {
        with_net(|n| n.show_callout(c.text, SHOW_MS));
    }
}

#[cfg(target_arch = "wasm32")]
mod bridge {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
export function install_game(name, call) {
  const c = (m, a) => JSON.parse(call(m, a === undefined ? '' : (typeof a === 'string' ? a : JSON.stringify(a))));
  window[name] = {
    observe: (detail) => c('observe', detail ?? 'brief'),
    act: (plan) => c('act', plan),
    state: () => c('state'),
  };
  console.log('game bridge: window.' + name + ' ready');
}
"#)]
    extern "C" {
        fn install_game(name: &str, call: &Closure<dyn FnMut(String, String) -> String>);
    }

    /// Installs `window.__brimstroke_game` (tech §5.6).
    pub fn install_bridge() {
        let call = Closure::<dyn FnMut(String, String) -> String>::new(|m: String, a: String| {
            super::bridge_call(&m, &a)
        });
        install_game(super::GAME_BRIDGE, &call);
        call.forget();
    }
}

/// The game bridge's JS global (tech §5.6).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub const GAME_BRIDGE: &str = "__brimstroke_game";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_view::core::Core;
    use ui::QaId;

    fn click(c: &mut Core, id: &str) {
        c.act(UiAction::Click(
            QaId::parse(id).unwrap_or_else(|| panic!("{id}")),
        ));
    }

    fn screen(c: &Core) -> String {
        c.shell.snapshot().active_screen.as_str().to_owned()
    }

    fn modals(c: &Core) -> Vec<String> {
        c.shell
            .snapshot()
            .open_modals
            .iter()
            .map(|m| m.as_str().to_owned())
            .collect()
    }

    fn val(c: &Core, id: &str) -> Option<String> {
        c.shell
            .snapshot()
            .nodes
            .get(&QaId::parse(id)?)
            .and_then(|n| n.value.clone())
    }

    fn state() -> Value {
        serde_json::from_str(&bridge_call("state", "")).unwrap()
    }

    /// From the title: Quick Duel → map `map` → ready → start.
    fn quick_duel(c: &mut Core, map: usize) {
        click(c, "btn.title.quick_duel");
        c.tick(16);
        assert_eq!(screen(c), "screen.lobby_room");
        let l = c.shell.model.room().expect("room").lobby.clone();
        assert_eq!(l.seats.len(), 2, "{l:?}");
        assert_eq!(l.seats[1].kind, SeatKind::Bot(BotKind::Easy));
        let id = QaId::parse("select.lobby.map").unwrap();
        let opts = c.shell.model.options(&id);
        let (name, _) = opts[map].clone();
        c.act(UiAction::Select { id, option: name });
        click(c, "btn.lobby.toggle_ready");
        click(c, "btn.lobby.start_match");
        c.tick(16);
        assert_eq!(
            screen(c),
            "screen.match_hud",
            "modals {:?} rej {:?} lobby {:?}",
            modals(c),
            c.shell.model.last_rejection(),
            with_net(|n| n.session.lobby().cloned())
        );
        assert!(match_running());
    }

    /// Plays until the post-match modal: the human seat (via the game bridge, as an LLM would)
    /// fires wand 1 at the enemy's bearing each turn. Returns the post-match facts' outcome.
    fn play_out(c: &mut Core, max_ms: u32) -> Value {
        let mut t = 0;
        let mut planned = None;
        while t < max_ms {
            c.tick(16);
            t += 16;
            if modals(c).iter().any(|m| m == "modal.post_match") {
                eprintln!(
                    "result after {t} ms: {} {:?}",
                    state(),
                    c.shell
                        .snapshot()
                        .nodes
                        .get(&QaId::parse("readout.post.winner").unwrap())
                        .map(|n| n.value.clone())
                );
                return state();
            }
            let s = state();
            if s["driver"] == "human"
                && s["phase"] == "Action"
                && planned != Some(s["turn"].clone())
            {
                planned = Some(s["turn"].clone());
                let obs: Value = serde_json::from_str(&bridge_call("observe", "brief")).unwrap();
                let bearing = obs["wizards"]
                    .as_array()
                    .and_then(|w| w.iter().find(|w| w["rel"].is_object()))
                    .and_then(|w| w["rel"]["bearing_deg"].as_f64())
                    .unwrap_or(0.0);
                let plan = json!({"steps": [{"cast": {"wand": 1, "aim_deg": bearing + 8.0, "power": 0.8, "retreat": "stay"}}]});
                let r: Value =
                    serde_json::from_str(&bridge_call("act", &plan.to_string())).unwrap();
                if r.get("error").is_some() {
                    eprintln!("turn {}: plan refused: {r}", s["turn"]);
                }
            }
        }
        panic!("no result after {max_ms} ms: {}", state());
    }

    #[test]
    fn highlight_prefers_damage_then_self_harm_then_cold_feet() {
        let row = |name: &str, dealt, self_damage| PostMatchRow {
            name: name.into(),
            team: sim::TeamId(0),
            survived_ticks: 0,
            damage_dealt: dealt,
            env_damage: 0,
            self_damage,
            kos: 0,
        };
        let h = |rows: &[PostMatchRow]| highlight(rows);
        assert_eq!(
            h(&[row("Ash", 30, 50), row("Bo", 0, 0)]),
            "Heaviest Hand: Ash · 30 damage"
        );
        assert_eq!(
            h(&[row("Ash", 0, 124), row("Bo", 0, 20)]),
            "Own Worst Enemy: Ash — 124 self-damage"
        );
        assert_eq!(
            h(&[row("Ash", 0, 19), row("Bo", 0, 0)]),
            "Cold Feet: nobody landed a blow"
        );
    }

    #[test]
    fn catalog_names_the_shipped_wands() {
        let cat = real_catalog();
        let ignis = cat
            .presets
            .iter()
            .find(|b| b.name == "Ignis")
            .expect("Ignis");
        assert_eq!(cat.wand_name(&ignis.wands[0]), Some("Ember Dart"));
        assert_eq!(cat.wand_name(&sim::WandRef(Vec::new())), None);
    }

    #[test]
    fn quick_duel_vs_easy_bot_on_each_map_reaches_a_result_and_rematches() {
        for map in 0..2 {
            let mut c = Core::with_mode(Mode::Real);
            quick_duel(&mut c, map);
            // HUD facts come from the real sim.
            c.tick(100);
            assert_eq!(val(&c, "hud.net.transport").as_deref(), Some("Local"));
            assert!(val(&c, "hud.wizard.0.hp").is_some());
            // The dock names the spellbook's wands, not their delivery modules.
            let dock = c.shell.snapshot().nodes[&QaId::parse("btn.hud.wand.0").unwrap()]
                .label
                .clone();
            let named = real_catalog()
                .wand_names
                .iter()
                .any(|(_, n)| dock == format!("[1] {n}"));
            assert!(named, "dock label {dock:?}");
            let end = play_out(&mut c, 45 * 60 * 1000);
            assert!(
                end["outcome"].is_object() || end["outcome"] == "draw",
                "{end}"
            );
            assert!(
                val(&c, "readout.post.winner").is_some(),
                "post-match winner readout"
            );
            if map == 0 {
                // Rematch: a fresh room with the same seats, a second match starts.
                click(&mut c, "btn.post.rematch");
                c.tick(16);
                assert_eq!(screen(&c), "screen.lobby_room");
                click(&mut c, "btn.lobby.toggle_ready");
                click(&mut c, "btn.lobby.start_match");
                c.tick(16);
                assert_eq!(screen(&c), "screen.match_hud", "rematch: {:?}", modals(&c));
                assert_eq!(state()["turn"], 0);
                // Forfeit ends it for the bot's team.
                click(&mut c, "btn.hud.pause");
                click(&mut c, "btn.pause.forfeit");
                click(&mut c, "btn.forfeit.confirm");
                for _ in 0..200 {
                    c.tick(16);
                }
                assert!(
                    modals(&c).iter().any(|m| m == "modal.post_match"),
                    "{:?} {}",
                    modals(&c),
                    state()
                );
                click(&mut c, "btn.post.main_menu");
                c.tick(16);
                assert_eq!(screen(&c), "screen.title");
            }
        }
    }

    #[test]
    fn hot_seat_passes_control_between_local_humans() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "btn.title.quick_duel");
        c.tick(16);
        click(&mut c, "btn.lobby.kick.1");
        assert_eq!(val(&c, "btn.lobby.add_bot"), None);
        let label = c.shell.snapshot().nodes[&QaId::parse("btn.lobby.add_bot").unwrap()]
            .label
            .clone();
        assert_eq!(label, "Add Local Player");
        click(&mut c, "btn.lobby.add_bot");
        let l = c.shell.model.room().unwrap().lobby.clone();
        assert_eq!(l.seats.len(), 2, "{l:?}");
        assert_eq!(l.seats[1].kind, SeatKind::Human);
        assert_eq!(l.seats[1].owner, l.seats[0].owner);
        click(&mut c, "btn.lobby.toggle_ready");
        click(&mut c, "btn.lobby.start_match");
        c.tick(16);
        assert_eq!(screen(&c), "screen.match_hud");
        // Each human turn: "Your Turn" for whichever seat is active; end it with Enter.
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..4000 {
            c.tick(16);
            let s = state();
            if s["phase"] == "Action" {
                assert_eq!(s["driver"], "human", "{s}");
                assert_eq!(val(&c, "hud.banner.turn").as_deref(), Some("Your Turn"));
                seen.insert(s["active_seat"].as_u64().unwrap());
                set_human(|h| h.end_turn = true);
            }
            if seen.len() == 2 {
                return;
            }
        }
        panic!("control never passed: {seen:?} {}", state());
    }
}
