//! Live Lab and Practice sessions. The party chooses a room, the caller supplies the
//! approved map and committed equipment, and this driver owns the open Sandbox socket.
//! Solo sessions run exactly the same protocol against a private in-process RoomHost.
//!
//! Pass a monotonic millisecond clock to `step`, even with a panel open. The wall clock
//! starts at the first call. The relay owns the simulation clock. Do not tick the displayed
//! sim directly or advance it through editor tools.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use bevy::platform::time::Instant;
use content::Skin;
use net::{
    Failure, Loopback, RoomHost, Session, SessionConfig, SessionEvent, SessionState, TransportKind,
};
use proto::{
    BlobHash, ErrorCode, LevelAck, LiveHash, LobbyOp, LobbySeat, Role, RoomCode, RoomConfig,
    RoomKind, SeatId, SeatStart,
};
use sim::{
    Act, SandboxOp, Sim, SimEvent, Spellbook, Tables, TeamId, TickInput, TickStats, TombstoneMask,
};

use crate::hub_net::{HubMap, HubMatchFactory, sandbox_config};
use crate::relay_link::AnyTransport;

const MAX_RECORDS: usize = 240;
const MAX_EVENTS: usize = 64;
const MAX_ACTIONS: usize = proto::MAX_SEAT_QUEUE_TICKS;
/// Radius of the practice brush.
const BRUSH: u8 = 4;

pub(crate) fn is_paint(act: &Act) -> bool {
    matches!(
        act,
        Act::Sandbox(SandboxOp::Paint { .. } | SandboxOp::PaintStroke { .. })
    )
}

fn paint_len(pts: &[(u16, u16)]) -> u32 {
    pts.windows(2)
        .map(|s| u32::from(s[0].0.abs_diff(s[1].0).max(s[0].1.abs_diff(s[1].1))))
        .sum()
}

/// The brush through `pts`, in as few acts as the sim takes.
pub(crate) fn paint_strokes(pts: &[(u16, u16)], mat: sim::MatId) -> Vec<Act> {
    let act = |pts: &[(u16, u16)]| {
        sim::Stroke::from_slice(pts).map(|stroke| {
            Act::Sandbox(SandboxOp::PaintStroke {
                stroke,
                mat,
                radius: BRUSH,
            })
        })
    };
    let mut out: Vec<Act> = Vec::new();
    out.extend(pts.first().and_then(|p| act(&[*p])));
    for s in pts.windows(2) {
        // A jump longer than an act may be goes in equal parts.
        let parts = paint_len(s).div_ceil(sim::PAINT_MAX_LEN).max(1);
        let at = |k: u32| {
            let mid = |a: u16, b: u16| {
                ((u32::from(a) * (parts - k) + u32::from(b) * k) / parts) as u16 // between a and b
            };
            (mid(s[0].0, s[1].0), mid(s[0].1, s[1].1))
        };
        for k in 0..parts {
            let Some(next) = act(&[at(k), at(k + 1)]) else {
                continue;
            };
            if !out.last_mut().is_some_and(|last| join_paint(last, &next)) {
                out.push(next);
            }
        }
    }
    out
}

/// Adds `next` to `last` when it goes on from where that one ends and both fit in one act. Each
/// act takes a tick, so this is what keeps the paint at the pointer on a fast display.
pub(crate) fn join_paint(last: &mut Act, next: &Act) -> bool {
    let stroke = |act: &Act| match act {
        Act::Sandbox(SandboxOp::PaintStroke {
            stroke,
            mat,
            radius,
        }) => Some((*stroke, *mat, *radius)),
        _ => None,
    };
    let (Some((a, mat, radius)), Some((b, m, r))) = (stroke(last), stroke(next)) else {
        return false;
    };
    let mut pts = a.pts[..usize::from(a.n)].to_vec();
    let more = &b.pts[..usize::from(b.n)];
    if (mat, radius) != (m, r) || pts.last() != more.first() {
        return false;
    }
    pts.extend(&more[1..]);
    pts.dedup();
    let Some(stroke) =
        sim::Stroke::from_slice(&pts).filter(|_| paint_len(&pts) <= sim::PAINT_MAX_LEN)
    else {
        return false;
    };
    *last = Act::Sandbox(SandboxOp::PaintStroke {
        stroke,
        mat,
        radius,
    });
    true
}

const CATCHUP_TICKS: u32 = 64;
const CATCHUP_SLICE_MS: u128 = 10;
const REQUEST_TIMEOUT_MS: u64 = 3_000;

type LiveSession = Session<AnyTransport, Sim, HubMatchFactory>;
type LocalHost = Rc<RefCell<RoomHost<Loopback>>>;
type Spot = (u16, u16);

#[derive(Clone)]
pub struct HubConfig {
    pub lab_walk: bool,
    pub tables: Arc<Tables>,
    /// A trusted canonical `LevelData::to_blob` with six valid spawn points.
    pub level_blob: Vec<u8>,
    pub name: String,
    pub loadout: HubLoadout,
    pub spawn_at: Option<Spot>,
    /// The session admin initializes this practice target once per new epoch.
    pub dummy_at: Option<Spot>,
    pub no_cooldowns: bool,
}

/// Only the saved loadout belongs here. Never populate this from a comparison or draft.
#[derive(Clone, PartialEq, Eq)]
pub struct HubLoadout {
    pub book: Spellbook,
    pub skin: Option<Skin>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubError {
    InvalidLevel,
    InvalidName,
    InvalidRoom,
    InvalidSpellbook,
    InvalidSkin,
    Startup,
}

impl std::fmt::Display for HubError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidLevel => "The open session needs a valid S or M map with six spawns",
            Self::InvalidName => "Invalid display name",
            Self::InvalidRoom => "Invalid open session code",
            Self::InvalidSpellbook => "Invalid spellbook",
            Self::InvalidSkin => "Invalid Artificer artwork",
            Self::Startup => "Local open session failed to start",
        })
    }
}

impl std::error::Error for HubError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubEvent {
    /// The approved world has caught up. The seat appears after the relay accepts EnterSeat.
    Ready,
    SnapshotRestored(u32),
    EpochRestarted(u32),
    /// All six seats are taken. Keep spectating until the next vacancy.
    RoomFull,
    Reconnecting,
    Reconnected,
    Desync(u32),
    Error(ErrorCode),
    Failed(Failure),
}

/// Keep only the representation that can leave the device. A skin is sent as a
/// content-addressed blob ahead of any lobby operation or seat referencing it.
#[derive(PartialEq, Eq)]
struct Equipment {
    start: SeatStart,
    artwork: Option<Vec<u8>>,
}

impl Equipment {
    fn prepare(loadout: HubLoadout, tables: &Tables) -> Result<Self, HubError> {
        let mut book = loadout.book;
        if content::upgrade_workshop_book(tables, &mut book).is_err() {
            return Err(HubError::InvalidSpellbook);
        }
        // The same scalar limit applies to a local draft and a shared session.
        // A valid 20-character UTF-8 name can occupy up to 80 bytes.
        if !sim::Spellbook::display_name_ok(&book.name) || !book.spell_names_ok() {
            return Err(HubError::InvalidSpellbook);
        }
        let (artwork, tombstone) = match loadout.skin {
            Some(skin) => {
                // Apply the same coverage and privacy filters as the normal match path.
                // Both the outgoing bytes and the hash omit epitaph and unused pigments.
                let public = skin
                    .to_canonical()
                    .ok()
                    .and_then(|bytes| crate::play::decode_skin(&bytes))
                    .ok_or(HubError::InvalidSkin)?;
                let bytes = public.to_canonical().map_err(|_| HubError::InvalidSkin)?;
                (Some(bytes), public.tombstone_mask())
            }
            None => (None, TombstoneMask::SOLID),
        };
        Ok(Self {
            start: SeatStart {
                // The open sequencer replaces an unassigned team with the allocated slot.
                // Simultaneous joiners cannot predict which free slot each one will get.
                team: TeamId(proto::MAX_SEATS),
                artificers: 1,
                spellbook: book,
                skin: artwork.as_deref().map(BlobHash::of),
                tombstone,
            },
            artwork,
        })
    }

    fn upload(&self, session: &mut LiveSession) -> Result<(), net::NotConnected> {
        if let Some(bytes) = &self.artwork {
            session.upload_blob(bytes.clone())?;
        }
        Ok(())
    }
}

fn equipped(seat: &LobbySeat, start: &SeatStart) -> bool {
    seat.spellbook.as_ref() == Some(&start.spellbook)
        && seat.skin == start.skin
        && seat.tombstone == start.tombstone
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Setup {
    Configure,
    Acknowledge,
    Starting,
    Running,
}

struct PendingSeat {
    /// None means a deliberate step-out. A swap can take two separate lobby updates,
    /// first empty and then occupied again by the same player.
    target: Option<SeatStart>,
    deadline: u64,
}

#[derive(Default)]
struct Controls {
    phase: u32,
    actions: VecDeque<(Act, Option<sim::Angle>)>,
    cooldown_pending: bool,
    dummy_pending: Option<Spot>,
}

/// Cells between two bodies in the Lab for the room to accept an arrival: `sim::respawn` asks
/// for 40, and a friend may take a step while the request is on its way.
const ELBOW_ROOM: i32 = 44;

/// Nearest x to `x` with elbow room from all of `others`, still inside the Lab's doors.
fn nearest_clear(x: i32, others: &[i32]) -> Option<u16> {
    (0..512)
        .flat_map(|d| [x - d, x + d])
        .find(|&x| {
            (14..crate::hub::DOOR).contains(&x)
                && others.iter().all(|o| (x - o).abs() >= ELBOW_ROOM)
        })
        .and_then(|x| u16::try_from(x).ok())
}

pub struct HubSession {
    session: LiveSession,
    /// The Lab's room, not Practice's.
    lab_walk: bool,
    local: Option<LocalHost>,
    tables: Arc<Tables>,
    room: RoomCode,
    map: HubMap,
    setup: Setup,
    setup_deadline: Option<u64>,
    equipment: Equipment,
    spawn_at: Option<Spot>,
    dummy_at: Option<Spot>,
    no_cooldowns: bool,
    controls: Controls,
    pending: Option<PendingSeat>,
    next_request: u64,
    full: bool,
    crafting: bool,
    crafting_spot: Option<Spot>,
    hidden: bool,
    ready: bool,
    repaint: bool,
    now: u64,
    last_ms: Option<u64>,
    books: Vec<Spellbook>,
    skins: Vec<Option<Skin>>,
    names: Vec<String>,
    events: VecDeque<HubEvent>,
    observed_casts: u64,
    records: Vec<(TickStats, Vec<SimEvent>)>,
}

impl HubSession {
    /// Starts a local session synchronously. No relay or party connection is opened.
    pub fn new_local(config: HubConfig) -> Result<Self, HubError> {
        let room = RoomCode("LOCAL".into());
        let mut n = 0u128;
        let host = Rc::new(RefCell::new(RoomHost::new(
            RoomConfig::new(room.clone(), RoomKind::Local),
            Box::new(move || {
                n = n.wrapping_add(1);
                n.to_le_bytes()
            }),
        )));
        let server = host.clone();
        let connect = Box::new(move || {
            let (peer, transport) = Loopback::pair();
            let _ = server.borrow_mut().accept(transport);
            AnyTransport(Box::new(peer))
        });
        let mut hub = Self::open(config, room, connect, Some(host), Setup::Configure)?;
        for _ in 0..16 {
            hub.step(0, None);
            if hub.is_ready() && hub.local_seat().is_some() {
                hub.last_ms = None;
                return Ok(hub);
            }
        }
        Err(HubError::Startup)
    }

    /// Connect to a freshly allocated room. Only announce it after Ready.
    pub fn create_remote(
        config: HubConfig,
        room: RoomCode,
        connect: Box<dyn FnMut() -> AnyTransport>,
    ) -> Result<Self, HubError> {
        Self::open(config, room, connect, None, Setup::Configure)
    }

    /// Join a running session as an unseated player. No match token is read or persisted.
    pub fn join_remote(
        config: HubConfig,
        room: RoomCode,
        connect: Box<dyn FnMut() -> AnyTransport>,
    ) -> Result<Self, HubError> {
        Self::open(config, room, connect, None, Setup::Running)
    }

    fn open(
        config: HubConfig,
        room: RoomCode,
        connect: Box<dyn FnMut() -> AnyTransport>,
        local: Option<LocalHost>,
        setup: Setup,
    ) -> Result<Self, HubError> {
        let HubConfig {
            lab_walk,
            tables,
            level_blob,
            name,
            loadout,
            spawn_at,
            dummy_at,
            no_cooldowns,
        } = config;
        if !proto::valid_party_name(&name) {
            return Err(HubError::InvalidName);
        }
        if local.is_none() && proto::normalize_activity_room_code(&room.0).as_ref() != Some(&room) {
            return Err(HubError::InvalidRoom);
        }
        let map = HubMap::new(level_blob, &tables).ok_or(HubError::InvalidLevel)?;
        let equipment = Equipment::prepare(loadout, &tables)?;
        let kind = if local.is_some() {
            TransportKind::Local
        } else {
            TransportKind::Relay
        };
        let cfg = SessionConfig::new(
            room.clone(),
            &name,
            Role::Player,
            sim::sim_id(tables.content_hash),
            kind,
        );
        let factory = HubMatchFactory {
            lab_walk,
            tables: tables.clone(),
            map: map.clone(),
        };
        Ok(Self {
            session: Session::new(cfg, connect, factory),
            lab_walk,
            local,
            tables,
            room,
            map,
            setup,
            setup_deadline: None,
            equipment,
            spawn_at,
            dummy_at,
            no_cooldowns,
            controls: Controls::default(),
            pending: None,
            next_request: 0,
            full: false,
            crafting: false,
            crafting_spot: None,
            hidden: false,
            ready: false,
            repaint: false,
            now: 0,
            last_ms: None,
            books: Vec::new(),
            skins: Vec::new(),
            names: Vec::new(),
            events: VecDeque::new(),
            observed_casts: 0,
            records: Vec::new(),
        })
    }
}

impl HubSession {
    pub fn is_ready(&self) -> bool {
        self.ready
            && self.session.state() == &SessionState::Playing
            && !self.session.is_awaiting_snapshot()
    }

    pub fn epoch(&self) -> u32 {
        self.session.epoch()
    }

    pub fn live_tick(&self) -> Option<u32> {
        Some(self.sim()?.tick_count())
    }

    /// A small QA window into the canonical trail. Never expose the transport or its token.
    pub fn hash_samples(&self) -> &[LiveHash] {
        let Some(ls) = self.session.lockstep() else {
            return &[];
        };
        let hashes = ls.live_hash_trail();
        &hashes[hashes.len().saturating_sub(8)..]
    }

    pub fn sim(&self) -> Option<&Sim> {
        if !self.is_ready() {
            return None;
        }
        Some(self.session.lockstep()?.sim())
    }

    /// For `MatchView::sync` to drain renderer-only dirty rectangles.
    pub fn sim_mut(&mut self) -> Option<&mut Sim> {
        if !self.is_ready() {
            return None;
        }
        Some(self.session.lockstep_mut()?.sim_mut())
    }

    pub fn take_repaint(&mut self) -> bool {
        std::mem::take(&mut self.repaint)
    }

    pub fn books(&self) -> &[Spellbook] {
        &self.books
    }

    pub fn skins(&self) -> &[Option<Skin>] {
        &self.skins
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// Count committed casts independently of the rendering and audio
    /// budget. A slow display may drain more than eight ticks in a frame.
    pub fn observed_casts(&self) -> u64 {
        self.observed_casts
    }

    pub fn drain_records(&mut self) -> Vec<(TickStats, Vec<SimEvent>)> {
        std::mem::take(&mut self.records)
    }

    pub fn drain_events(&mut self) -> Vec<HubEvent> {
        self.events.drain(..).collect()
    }

    fn emit(&mut self, event: HubEvent) {
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    fn owned(&self) -> Option<SeatId> {
        let me = self.session.conn()?;
        self.session
            .lobby()?
            .seats
            .iter()
            .position(|s| s.owner == Some(me))
            .map(|index| SeatId(index as u8))
    }

    /// The lobby owns the seat before its first bundle inserts the Artificer.
    pub fn local_seat(&self) -> Option<SeatId> {
        if !self.is_ready() || self.crafting {
            return None;
        }
        self.owned()
    }

    pub fn local_artificer_feet(&self) -> Option<Spot> {
        let seat = self.local_seat()?;
        let world = self.sim()?;
        let art = world
            .artificers()
            .into_iter()
            .find(|a| a.alive && a.seat == Some(seat))?;
        let (w, h) = world.size();
        let feet = i32::from(sim::ARTIFICER_H) - 1 - i32::from(sim::ARTIFICER_H) / 2;
        Some((
            art.pos.x.clamp(0, i32::from(w) - 1) as u16,
            (art.pos.y + feet).clamp(0, i32::from(h) - 1) as u16,
        ))
    }

    /// Keep the local Lab playable while a remote world catches up. Only an upcoming
    /// first seat entry may be repositioned. Repeated calls cannot move a seated player.
    pub fn set_spawn_at(&mut self, at: Option<Spot>) {
        if !self.is_ready() && !self.crafting && self.pending.is_none() {
            self.spawn_at = at;
        }
    }

    /// The room keeps an arrival [`ELBOW_ROOM`] from everyone else. It only nudges a spot
    /// that is too close, and otherwise drops the player as far away as it can, at the other end
    /// of the Lab. So on the Lab's level floor, ask for the nearest spot it will accept.
    fn clear_of_others(&self, at: Spot, me: Option<SeatId>) -> Spot {
        let Some(sim) = self.sim().filter(|_| self.lab_walk) else {
            return at;
        };
        let others: Vec<i32> = sim
            .artificers()
            .iter()
            .filter(|a| a.alive && (a.seat.is_none() || a.seat != me))
            .map(|a| a.pos.x)
            .collect();
        nearest_clear(i32::from(at.0), &others).map_or(at, |x| (x, at.1))
    }

    pub fn crafting_spot(&self) -> Option<Spot> {
        self.crafting_spot
    }

    /// Validate a committed change before giving up the old seat. Reconciliation on the
    /// next pump coalesces edits and also works if a reconnect is already in flight.
    pub fn update_loadout(&mut self, loadout: HubLoadout) -> Result<(), HubError> {
        let equipment = Equipment::prepare(loadout, &self.tables)?;
        if self.equipment != equipment {
            self.equipment = equipment;
            self.controls.actions.clear();
        }
        Ok(())
    }

    /// Practice only. In the Lab, simply supply neutral input while a panel is open.
    pub fn step_out_for_crafting(&mut self) {
        if self.crafting {
            return;
        }
        self.crafting_spot = self.local_artificer_feet().or(self.spawn_at);
        self.crafting = true;
        self.controls.actions.clear();
        self.reconcile_seat();
    }

    /// Call on both Save and Discard. Supply any newly saved equipment before this.
    pub fn return_from_crafting(&mut self) {
        if self.crafting {
            self.crafting = false;
            self.spawn_at = self.crafting_spot.take();
            self.reconcile_seat();
        }
    }

    pub fn set_no_cooldowns(&mut self, on: bool) {
        if self.no_cooldowns != on {
            self.no_cooldowns = on;
            self.controls.cooldown_pending = true;
        }
    }

    pub fn set_tab_hidden(&mut self, hidden: bool) {
        if self.hidden == hidden {
            return;
        }
        self.hidden = hidden;
        if hidden {
            self.controls.actions.clear();
            self.stop_movement();
        } else {
            self.session.on_visible(self.now);
        }
        let _ = self.session.set_tab_hidden(hidden);
    }

    fn stop_movement(&mut self) {
        if let Some(seat) = self.local_seat()
            && let Some(ls) = self.session.lockstep_mut()
        {
            // Drop input buffered for a partial bundle before sending a neutral release.
            ls.set_local_seats(Vec::new());
            ls.set_local_seats(vec![seat]);
            ls.push_live_input(seat, TickInput::default());
            ls.flush_live_inputs();
            self.session.flush();
        }
    }

    pub fn reset(&mut self) -> bool {
        !self.hidden && self.local_seat().is_some() && self.session.reset_epoch().is_ok()
    }

    pub fn leave(&mut self) {
        if let Some(seat) = self.local_seat() {
            let _ = self.session.leave_seat(seat);
        }
        self.session.leave();
        self.ready = false;
        self.controls = Controls::default();
        self.records.clear();
        self.books.clear();
        self.skins.clear();
        self.names.clear();
    }

    /// Queue a discrete action once. The next 60 Hz sample supplies its current aim.
    pub fn queue_act(&mut self, action: Act) -> bool {
        self.enqueue(action, None)
    }

    fn enqueue(&mut self, action: Act, aim: Option<sim::Angle>) -> bool {
        if self.hidden
            || self.crafting
            || self.full
            || matches!(
                self.session.state(),
                SessionState::Ended | SessionState::Failed(_) | SessionState::Reconnecting
            )
        {
            return false;
        }
        match action {
            Act::EndTurn | Act::Sandbox(SandboxOp::Control { .. }) => return false,
            Act::Sandbox(SandboxOp::NoCooldowns(on)) => {
                self.set_no_cooldowns(on);
                return true;
            }
            _ => {}
        }
        let queue = &mut self.controls.actions;
        if (queue.back_mut()).is_some_and(|(last, _)| join_paint(last, &action)) {
            return true;
        }
        if queue.len() == MAX_ACTIONS {
            // A stream of brush points must not crowd a cast out of the queue.
            let Some(index) = queue.iter().position(|(act, _)| is_paint(act)) else {
                return false;
            };
            queue.remove(index);
        }
        // Paint can wait a second for its ticks. Nothing else waits behind it.
        let at = if is_paint(&action) {
            queue.len()
        } else {
            (queue.iter().position(|(act, _)| is_paint(act))).unwrap_or(queue.len())
        };
        queue.insert(at, (action, aim));
        true
    }
}

impl HubSession {
    /// Advance an absolute millisecond clock. Each action in `input` is a one-shot event,
    /// even on displays producing zero or multiple 60 Hz samples in a frame.
    pub fn step(&mut self, now_ms: u64, input: Option<TickInput>) -> u32 {
        if matches!(
            self.session.state(),
            SessionState::Ended | SessionState::Failed(_)
        ) {
            return 0;
        }
        let previous = self.last_ms.get_or_insert(now_ms);
        let elapsed = now_ms.saturating_sub(*previous);
        *previous = now_ms.max(*previous);
        // A suspended local tab has no peers to catch up to. Never simulate a long freeze.
        self.now = self.now.saturating_add(if self.local.is_some() {
            elapsed.min(250)
        } else {
            elapsed
        });
        let units = self.controls.phase + elapsed.min(250) as u32 * sim::TICKS_PER_SECOND;
        self.controls.phase = units % 1000;
        let samples = (units / 1000).min(4);
        let mut input = input.unwrap_or_default();
        if let Some(action) = input.act.take() {
            self.enqueue(action, Some(input.aim));
        }

        self.pump_host();
        self.session.pump(self.now);
        self.receive_events();
        let ticks = if self.validate_world() {
            let ticks = self.advance(samples);
            if !self.ready && self.session.lockstep().is_some_and(|ls| ls.caught_up()) {
                self.ready = true;
                self.repaint = true;
                self.emit(HubEvent::Ready);
            }
            self.reconcile_seat();
            self.sample_inputs(input, samples);
            ticks
        } else {
            0
        };
        self.session.flush();
        self.pump_host();
        ticks
    }

    fn pump_host(&self) {
        if let Some(host) = &self.local {
            host.borrow_mut().pump(self.now);
        }
    }

    fn receive_events(&mut self) {
        let mut refresh = false;
        for event in self.session.drain_events() {
            match event {
                SessionEvent::Welcome { .. } | SessionEvent::Reconnected => {
                    if self.hidden {
                        let _ = self.session.set_tab_hidden(true);
                    }
                    if event == SessionEvent::Reconnected {
                        if self.setup != Setup::Running {
                            self.setup = Setup::Configure;
                        }
                        self.emit(HubEvent::Reconnected);
                    }
                    self.setup_deadline = Some(self.now.saturating_add(10_000));
                    refresh = true;
                }
                SessionEvent::Started | SessionEvent::EpochRestarted { .. } => {
                    self.ready = false;
                    self.pending = None;
                    self.controls.cooldown_pending = true;
                    // Only the current admin initializes the target. A late joiner sees
                    // the existing arena, including any changes to the target.
                    let fresh = self
                        .session
                        .lockstep()
                        .is_some_and(|ls| ls.sim().tick_count() == 0);
                    let empty = self.session.lobby().is_some_and(|l| l.seats.is_empty());
                    self.controls.dummy_pending = self
                        .dummy_at
                        .filter(|_| fresh && (empty || self.session.is_admin()));
                    if let SessionEvent::EpochRestarted { epoch } = event {
                        self.controls.actions.clear();
                        self.records.clear();
                        self.emit(HubEvent::EpochRestarted(epoch));
                    }
                    refresh = true;
                }
                SessionEvent::Lobby(lobby) => {
                    if let Some(pending) = &self.pending {
                        let owned = lobby
                            .seats
                            .iter()
                            .find(|s| s.owner.is_some() && s.owner == self.session.conn());
                        let accepted = match (&pending.target, owned) {
                            (None, None) => true,
                            (Some(target), Some(seat)) => equipped(seat, target),
                            _ => false,
                        };
                        if accepted {
                            if pending.target.is_some() {
                                self.spawn_at = None;
                            }
                            self.pending = None;
                        }
                    }
                    refresh = true;
                }
                SessionEvent::BlobReady(_) => refresh = true,
                SessionEvent::SnapshotPending { .. } => {
                    self.ready = false;
                    self.pending = None;
                }
                SessionEvent::SnapshotRestored { tick, .. } => {
                    self.ready = false;
                    self.records.clear();
                    self.emit(HubEvent::SnapshotRestored(tick));
                    refresh = true;
                }
                SessionEvent::Reconnecting => {
                    self.ready = false;
                    self.pending = None;
                    self.controls = Controls::default();
                    self.controls.cooldown_pending = true;
                    self.emit(HubEvent::Reconnecting);
                }
                SessionEvent::Desync(tick) => self.emit(HubEvent::Desync(tick)),
                SessionEvent::Failed(reason) => self.emit(HubEvent::Failed(reason)),
                SessionEvent::Error(code) => {
                    // Only the terminal Failed event may authorize replacing an expired
                    // party announcement. A version mismatch needs a different remedy.
                    if matches!(code, ErrorCode::RoomNotFound | ErrorCode::VersionMismatch) {
                        continue;
                    }
                    let joining = self.pending.is_some();
                    if joining
                        && matches!(
                            code,
                            ErrorCode::RoomFull
                                | ErrorCode::CannotStart
                                | ErrorCode::RateLimited
                                | ErrorCode::Malformed
                        )
                    {
                        self.pending = None;
                        self.next_request = self.now.saturating_add(250);
                    }
                    // A paged log can pause while a late joiner's local queue is
                    // empty. The room refuses entry until it has sent its last page.
                    if code == ErrorCode::RoomFull && self.is_ready() {
                        self.mark_full();
                    } else if !(joining && code == ErrorCode::CannotStart) {
                        self.emit(HubEvent::Error(code));
                    }
                }
                SessionEvent::MatchEnded(_)
                | SessionEvent::WatchTicket(_)
                | SessionEvent::WatchChallenge(_)
                | SessionEvent::Watchers(_)
                | SessionEvent::Ephemeral { .. }
                | SessionEvent::Draining
                | SessionEvent::ClaimToken { .. }
                | SessionEvent::SnapshotRejected { .. } => {}
            }
        }
        if refresh && self.session.state() == &SessionState::Playing {
            self.refresh_roster();
        }
    }

    fn refresh_roster(&mut self) {
        let Some(lobby) = self.session.lobby() else {
            return;
        };
        self.names.clear();
        self.books.clear();
        self.skins.clear();
        // Preserve sparse seat indices. A departed seat must not lend its name, artwork
        // or book to the next free slot.
        for seat in lobby.seats.iter().take(usize::from(proto::MAX_SEATS)) {
            let occupied = seat.owner.is_some();
            let name = if !occupied {
                ""
            } else if proto::valid_party_name(&seat.name) {
                &seat.name
            } else {
                "Artificer"
            };
            let book = seat
                .spellbook
                .as_ref()
                .filter(|_| occupied)
                .map(|book| sim::match_book(&self.tables, book))
                .unwrap_or(&self.tables.default_spellbook);
            let skin = seat
                .skin
                .filter(|_| occupied)
                .and_then(|hash| self.session.blobs().get(hash))
                .and_then(crate::play::decode_skin);
            self.names.push(name.to_owned());
            self.books.push(book.clone());
            self.skins.push(skin);
        }
    }

    fn reject_world(&mut self) -> bool {
        self.leave();
        self.emit(HubEvent::Failed(Failure::Resolve(
            "Unexpected open session".into(),
        )));
        false
    }

    /// Snapshot joins may have no OpenStart at all. Validate the Welcome level, the
    /// actual received blob and the factory-restored world before entering a seat.
    fn validate_world(&mut self) -> bool {
        if !matches!(
            self.session.state(),
            SessionState::Lobby | SessionState::Playing
        ) {
            return false;
        }
        if self
            .setup_deadline
            .is_some_and(|deadline| self.now >= deadline)
        {
            return self.reject_world();
        }
        let Some(lobby) = self.session.lobby() else {
            return false;
        };
        if lobby.room != self.room {
            return self.reject_world();
        }
        if !lobby.started {
            if self.setup == Setup::Running || !self.session.is_admin() || lobby.seats.len() != 1 {
                return self.reject_world();
            }
            // A failed send is handled by Session's transport recovery.
            let _ = self.configure_creator();
            return false;
        }
        if !self.map.matches_lobby(lobby) {
            return self.reject_world();
        }
        if !self.map.matches_blob(self.session.blobs()) {
            // The level may still be in flight. The relay sends it before any log or snapshot.
            if self.session.lockstep().is_some() || self.session.is_awaiting_snapshot() {
                return self.reject_world();
            }
            return false;
        }
        self.setup_deadline = None;
        self.setup = Setup::Running;
        !self.session.is_awaiting_snapshot() && self.session.lockstep().is_some()
    }

    fn configure_creator(&mut self) -> Result<(), net::NotConnected> {
        let seat = self.owned().ok_or(net::NotConnected)?;
        let lobby = self.session.lobby().ok_or(net::NotConnected)?;
        match self.setup {
            Setup::Configure => {
                let start = &self.equipment.start;
                let needs_level = lobby.level != Some(self.map.hash);
                self.session
                    .lobby_op(LobbyOp::SetConfig(sandbox_config()))?;
                self.session.lobby_op(LobbyOp::SetSpellbook {
                    seat,
                    spellbook: start.spellbook.clone(),
                })?;
                self.equipment.upload(&mut self.session)?;
                self.session.lobby_op(LobbyOp::SetSkin {
                    seat,
                    skin: start.skin,
                    tombstone: start.tombstone,
                })?;
                // On reconnect Welcome may already have re-acknowledged this map.
                // Selecting it again would invalidate that acknowledgement.
                if needs_level {
                    self.session.set_level(self.map.blob.to_vec())?;
                }
                self.setup = Setup::Acknowledge;
            }
            Setup::Acknowledge => {
                if lobby.level == Some(self.map.hash)
                    && lobby.config == sandbox_config()
                    && lobby
                        .seats
                        .get(usize::from(seat.0))
                        .is_some_and(|s| s.level_ack == LevelAck::Ok && s.spellbook.is_some())
                {
                    self.session.start_open_session()?;
                    self.setup = Setup::Starting;
                }
            }
            Setup::Starting | Setup::Running => {}
        }
        Ok(())
    }
}

impl HubSession {
    fn mark_full(&mut self) {
        if !self.full {
            self.full = true;
            self.controls.actions.clear();
            self.emit(HubEvent::RoomFull);
        }
    }

    fn reconcile_seat(&mut self) {
        if !self.is_ready() || self.now < self.next_request {
            return;
        }
        if let Some(pending) = &self.pending {
            if self.now < pending.deadline {
                return;
            }
            self.pending = None;
        }
        let owned = self.owned();
        let deadline = self.now.saturating_add(REQUEST_TIMEOUT_MS);
        if self.crafting {
            if let Some(seat) = owned
                && self.session.leave_seat(seat).is_ok()
            {
                self.pending = Some(PendingSeat {
                    target: None,
                    deadline,
                });
            }
            return;
        }
        if self.hidden {
            return;
        }
        let Some(lobby) = self.session.lobby() else {
            return;
        };
        if let Some(seat) = owned {
            if self.spawn_at.is_none()
                && equipped(&lobby.seats[usize::from(seat.0)], &self.equipment.start)
            {
                self.full = false;
                return;
            }
        } else {
            if lobby.seats.len() >= usize::from(proto::MAX_SEATS)
                && lobby.seats.iter().all(|s| s.owner.is_some())
            {
                self.mark_full();
                return;
            }
            if !self.session.lockstep().is_some_and(|ls| ls.caught_up()) {
                return;
            }
        }
        self.full = false;
        if self.equipment.upload(&mut self.session).is_err() {
            return;
        }
        let at = self.spawn_at.or_else(|| self.local_artificer_feet());
        let at = at.map(|at| self.clear_of_others(at, owned));
        // A replacement is always sequenced through LeaveSeat + EnterSeat. Both
        // messages go out together, but the relay can acknowledge them separately.
        if let Some(seat) = owned
            && self.session.leave_seat(seat).is_err()
        {
            return;
        }
        let start = self.equipment.start.clone();
        if self.session.enter_seat(start.clone(), at).is_ok() {
            self.pending = Some(PendingSeat {
                target: Some(start),
                deadline,
            });
            self.controls.cooldown_pending = true;
        }
    }

    fn sample_inputs(&mut self, input: TickInput, samples: u32) {
        if self.hidden || self.pending.is_some() {
            return;
        }
        let Some(seat) = self.local_seat() else {
            return;
        };
        // An epoch may have started while everyone was crafting. Only the first
        // returning admin supplies a target, even if several players return together.
        if self.controls.dummy_pending.is_some() && !self.session.is_admin() {
            self.controls.dummy_pending = None;
        }
        let Some(ls) = self.session.lockstep_mut() else {
            return;
        };
        for _ in 0..samples {
            let mut frame = input;
            frame.act = if std::mem::take(&mut self.controls.cooldown_pending) {
                Some(Act::Sandbox(SandboxOp::NoCooldowns(self.no_cooldowns)))
            } else if let Some((x, y)) = self.controls.dummy_pending.take() {
                Some(Act::Sandbox(SandboxOp::SpawnDummy { x, y }))
            } else if let Some((action, aim)) = self.controls.actions.pop_front() {
                frame.aim = aim.unwrap_or(frame.aim);
                Some(action)
            } else {
                None
            };
            // Lockstep pairs two input samples per outbound message. A 120 Hz display
            // still sends only 30 messages/s, leaving room for pings, hashes and donations.
            ls.push_live_input(seat, frame);
        }
    }

    fn advance(&mut self, samples: u32) -> u32 {
        // A first join or return from Crafting must drain the last partial bundle before
        // requesting a seat. Keeping the normal jitter buffer here can starve entry forever.
        let drain = !self.ready || self.owned().is_none();
        let Some(ls) = self.session.lockstep_mut() else {
            return 0;
        };
        let buffered = ls.live_buffered_ticks();
        if buffered == 0 {
            return 0;
        }
        let catch_up = buffered > 8 || !self.ready;
        let budget = if drain || catch_up {
            buffered.min(CATCHUP_TICKS)
        } else {
            ls.recommended_live_step(3).max(samples).min(buffered)
        };
        let start = Instant::now();
        let mut ran = 0;
        while ran < budget {
            let mut events = Vec::new();
            if ls.advance(1, &mut events) == 0 {
                break;
            }
            ran += 1;
            if self.ready {
                self.observed_casts = self.observed_casts.saturating_add(
                    events
                        .iter()
                        .filter(|ev| matches!(ev, SimEvent::Cast { .. }))
                        .count() as u64,
                );
                // Skip the old effects, but present the freshest eight ticks
                // even at low frame rates. Never burst-play an entire backlog.
                if !self.hidden
                    && buffered.saturating_sub(ran) < 8
                    && self.records.len() < MAX_RECORDS
                {
                    self.records.push((*ls.sim().stats(), events));
                }
            }
            if catch_up && start.elapsed().as_millis() >= CATCHUP_SLICE_MS {
                break;
            }
        }
        ran
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use net::{SendError, Transport, TransportEvent};
    use proto::ClientMsg;
    use sim::MatId;
    use std::sync::OnceLock;

    fn config() -> HubConfig {
        static CONFIG: OnceLock<HubConfig> = OnceLock::new();
        CONFIG
            .get_or_init(|| {
                let set = content::load(&content::builtin::files()).unwrap();
                let tables = Arc::new(content::compile(&set).unwrap());
                let (w, h) = content::MAP_SIZE_SMALL;
                let mut cells = vec![MatId::AIR; usize::from(w) * usize::from(h)];
                cells[236 * usize::from(w)..].fill(MatId(1));
                let level = content::LevelData {
                    meta: content::LevelMeta {
                        format: content::level::LEVEL_FORMAT,
                        title: "Training Hall".into(),
                        author: "Artificers".into(),
                        theme: content::level::LevelTheme::CopperFoundry,
                        wind_profile: content::level::WindProfile::Calm,
                        gravity_pct: 100,
                        sudden_death: content::level::SuddenDeathDefault::Off,
                        spawns: vec![
                            [92, 235],
                            [152, 235],
                            [212, 235],
                            [272, 235],
                            [332, 235],
                            [392, 235],
                        ],
                    },
                    w,
                    h,
                    cells,
                };
                assert!(level.validate(&tables).ok());
                HubConfig {
                    lab_walk: false,
                    level_blob: level.to_blob().unwrap(),
                    name: "Artificer".into(),
                    loadout: HubLoadout {
                        book: tables.default_spellbook.clone(),
                        skin: ui::docs::SkinDoc::preset(1).match_skin(),
                    },
                    tables,
                    spawn_at: None,
                    dummy_at: Some((458, 235)),
                    no_cooldowns: true,
                }
            })
            .clone()
    }

    #[test]
    fn local_first_frame_and_real_clock_epoch_with_crafting_stepout() {
        let cfg = config();
        let mut hub = HubSession::new_local(cfg.clone()).unwrap();
        assert!(hub.is_ready());
        assert_eq!(hub.local_seat(), Some(SeatId(0)));
        assert_eq!(hub.local_artificer_feet(), Some((92, 235)));
        assert_eq!(hub.live_tick(), Some(0));
        assert!(hub.take_repaint());
        assert!(!hub.take_repaint());
        let boot = 1_780_000_000_000u64;
        for i in 0..=60 {
            hub.step(boot + i * 1000 / 60, None);
        }
        assert!((58..=60).contains(&hub.live_tick().unwrap()));
        assert_eq!(hub.sim().unwrap().artificers().len(), 2);
        let spot = hub.local_artificer_feet();
        hub.step_out_for_crafting();
        for i in 61..=90 {
            hub.step(boot + i * 1000 / 60, None);
        }
        assert_eq!(hub.crafting_spot(), spot);
        assert_eq!(hub.local_seat(), None);
        assert!((88..=90).contains(&hub.live_tick().unwrap()));
        assert!(
            hub.sim()
                .unwrap()
                .artificers()
                .iter()
                .all(|a| a.seat.is_none())
        );
        let mut edited = cfg.loadout;
        edited.book.name = "Reforged".into();
        hub.update_loadout(edited.clone()).unwrap();
        hub.return_from_crafting();
        for i in 91..=120 {
            hub.step(boot + i * 1000 / 60, None);
        }
        assert_eq!(hub.local_artificer_feet(), spot);
        assert_eq!(hub.books()[0], edited.book);
        assert!(hub.reset());
        for i in 121..=140 {
            hub.step(boot + i * 1000 / 60, None);
        }
        assert_eq!(hub.epoch(), 2);
        assert!(hub.take_repaint());
        assert_eq!(hub.sim().unwrap().artificers().len(), 2);
        assert!(hub.drain_events().contains(&HubEvent::EpochRestarted(2)));
        hub.leave();
        assert!(!hub.is_ready());
        assert!(hub.sim().is_none());
    }

    #[test]
    fn rejects_broken_or_undersized_spawn_sets_before_connecting() {
        let cfg = config();
        let initial = content::LevelData::from_blob(&cfg.level_blob).unwrap();
        for case in 0..5 {
            let mut level = initial.clone();
            match case {
                0 => level.meta.spawns.truncate(4),
                1 => level.meta.spawns[0][1] -= 1,
                2 => level.cells[0] = MatId(63),
                3 => {
                    (level.w, level.h) = content::MAP_SIZE_LARGE;
                    level
                        .cells
                        .resize(usize::from(level.w) * usize::from(level.h), MatId::AIR);
                }
                _ => level.cells.fill(MatId::AIR),
            }
            let mut bad = cfg.clone();
            bad.level_blob = level.to_blob().unwrap();
            assert!(matches!(
                HubSession::join_remote(
                    bad,
                    RoomCode("ABC234".into()),
                    Box::new(|| panic!("invalid map opened a transport")),
                ),
                Err(HubError::InvalidLevel)
            ));
        }
        let mut bad = cfg.clone();
        bad.loadout.book.spells[0].0[0].module = u8::MAX;
        assert!(matches!(
            HubSession::new_local(bad),
            Err(HubError::InvalidSpellbook)
        ));
        let mut bad = cfg;
        bad.loadout.skin = Some(Skin::blank());
        assert!(matches!(
            HubSession::new_local(bad),
            Err(HubError::InvalidSkin)
        ));
    }

    #[derive(Default)]
    struct Trace {
        connects: u32,
        enters: u32,
        leaves: u32,
        world_uploads: u32,
        input_messages: u32,
        samples: u32,
        actions: Vec<TickInput>,
        interrupt: bool,
    }

    /// Count only gameplay traffic. No diagnostic holds a Hello, Welcome or token.
    struct Traced {
        wire: Loopback,
        trace: Rc<RefCell<Trace>>,
    }

    impl Transport for Traced {
        fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
            let mut trace = self.trace.borrow_mut();
            match proto::decode_client(bytes).unwrap() {
                ClientMsg::LiveInput { frames, .. } => {
                    trace.input_messages += 1;
                    for frame in frames.decode() {
                        trace.samples += 1;
                        if frame.act.is_some() {
                            trace.actions.push(frame);
                        }
                    }
                }
                ClientMsg::EnterSeat { .. } => trace.enters += 1,
                ClientMsg::LeaveSeat(_) => trace.leaves += 1,
                ClientMsg::Blob { .. } => trace.world_uploads += 1,
                _ => {}
            }
            self.wire.send(bytes)
        }

        fn poll(&mut self) -> Option<TransportEvent> {
            if std::mem::take(&mut self.trace.borrow_mut().interrupt) {
                self.wire.close();
            }
            self.wire.poll()
        }

        fn close(&mut self) {
            self.wire.close();
        }
    }

    /// A virtual 120 Hz timeline, with independent display rates. The server runs
    /// production relay limits and no wall-clock sleeps are needed.
    struct Room {
        host: LocalHost,
        peers: Vec<HubSession>,
        periods: Vec<u64>,
        traces: Vec<Rc<RefCell<Trace>>>,
        frame: u64,
    }

    impl Room {
        fn new() -> Self {
            let mut n = 0u128;
            let host = RoomHost::new(
                RoomConfig::new(RoomCode("ABC234".into()), RoomKind::Relay),
                Box::new(move || {
                    n += 1;
                    n.to_le_bytes()
                }),
            );
            Self {
                host: Rc::new(RefCell::new(host)),
                peers: Vec::new(),
                periods: Vec::new(),
                traces: Vec::new(),
                frame: 0,
            }
        }

        fn add(&mut self, rate: u64, mut cfg: HubConfig) {
            let id = self.peers.len();
            cfg.name = format!("Player {id}");
            let host = self.host.clone();
            let trace = Rc::new(RefCell::new(Trace::default()));
            self.traces.push(trace.clone());
            let connect = Box::new(move || {
                let (wire, server) = Loopback::pair();
                host.borrow_mut().accept(server).unwrap();
                trace.borrow_mut().connects += 1;
                AnyTransport(Box::new(Traced {
                    wire,
                    trace: trace.clone(),
                }))
            });
            let code = RoomCode("ABC234".into());
            let peer = if id == 0 {
                HubSession::create_remote(cfg, code, connect)
            } else {
                HubSession::join_remote(cfg, code, connect)
            }
            .unwrap();
            self.peers.push(peer);
            self.periods.push(120 / rate);
        }

        fn run(&mut self, frames: u64) {
            self.with_input(frames, |_, _| None);
        }

        fn with_input(&mut self, frames: u64, f: impl Fn(usize, u64) -> Option<TickInput>) {
            for _ in 0..frames {
                self.frame += 1;
                let now = self.frame * 1000 / 120;
                self.host.borrow_mut().pump(now);
                for (i, peer) in self.peers.iter_mut().enumerate() {
                    if self.frame.is_multiple_of(self.periods[i]) {
                        peer.step(now, f(i, self.frame));
                    }
                }
                self.host.borrow_mut().pump(now);
            }
        }

        fn assert_agree(&self, ids: &[usize], after: u32) {
            let common = self.peers[ids[0]]
                .hash_samples()
                .iter()
                .rev()
                .find(|h| {
                    h.tick >= after
                        && ids.iter().all(|&id| {
                            self.peers[id]
                                .hash_samples()
                                .iter()
                                .any(|x| x.tick == h.tick)
                        })
                })
                .expect("common live checkpoint");
            for &id in ids {
                let peer = &self.peers[id];
                assert!(peer.is_ready(), "peer {id} failed: {:?}", peer.events);
                assert!(peer.hash_samples().contains(common));
                assert!(
                    !peer.events.iter().any(|e| matches!(
                        e,
                        HubEvent::Error(_) | HubEvent::Failed(_) | HubEvent::Desync(_)
                    )),
                    "unexpected peer {id} events: {:?}",
                    peer.events
                );
            }
            assert!(self.host.borrow().room().desyncs().is_empty());
        }
    }

    #[test]
    fn slow_displays_still_observe_each_committed_cast_once() {
        let mut room = Room::new();
        room.add(60, config());
        room.run(120);
        room.add(30, config());
        room.run(240);
        room.periods[0] = 24;
        room.periods[1] = 30;
        assert!(room.peers[1].queue_act(Act::Cast { slot: 0, power: 72 }));
        room.run(360);
        for peer in &room.peers {
            assert_eq!(peer.observed_casts(), 1);
        }
    }

    #[test]
    fn a_crowded_door_moves_the_arrival_no_further_than_it_must() {
        assert_eq!(nearest_clear(474, &[]), Some(474));
        assert_eq!(nearest_clear(474, &[300]), Some(474));
        assert_eq!(nearest_clear(474, &[474]), Some(430));
        assert_eq!(nearest_clear(474, &[474, 430]), Some(386));
        assert_eq!(
            nearest_clear(474, &[440]),
            Some(484),
            "still inside the doorway"
        );
        // Six bodies spread out so that no gap is left: the room decides.
        let full: Vec<i32> = (0..12).map(|i| i * 44).collect();
        assert_eq!(nearest_clear(474, &full), None);
    }

    /// A shared room puts a player who walks out of Practice by the door, or next to the friends
    /// already standing there. The relay is only told the spot in the usual seat request.
    #[test]
    fn a_shared_lab_places_arrivals_by_its_door() {
        let data = crate::scene::GameData::load().unwrap();
        let blob = crate::hub::map(&data).to_blob().unwrap();
        let lab = |spawn_at| HubConfig {
            lab_walk: true,
            level_blob: blob.clone(),
            dummy_at: None,
            spawn_at,
            ..config()
        };
        let mut room = Room::new();
        for _ in 0..3 {
            room.add(60, lab(Some(crate::hub::INSIDE_DOOR)));
            room.run(180);
        }
        let at: Vec<_> = (room.peers.iter())
            .map(|p| p.local_artificer_feet().unwrap())
            .collect();
        assert_eq!(at, [crate::hub::INSIDE_DOOR, (430, 235), (386, 235)]);
    }

    #[test]
    fn production_rates_at_30_60_and_120_hz_include_a_log_join_and_ordered_actions() {
        let mut room = Room::new();
        room.add(60, config());
        room.run(240);
        let mut second = config();
        second.spawn_at = Some((305, 235));
        room.add(30, second);
        room.run(120);
        room.add(120, config());
        room.peers[2].set_spawn_at(Some((180, 235)));
        room.run(120);
        for (idx, peer) in room.peers.iter().enumerate() {
            assert_eq!(peer.local_seat(), Some(SeatId(idx as u8)));
            assert_eq!(peer.sim().unwrap().artificers().len(), 4);
            assert_eq!(peer.names(), &["Player 0", "Player 1", "Player 2"]);
            assert!(
                !peer
                    .events
                    .iter()
                    .any(|e| matches!(e, HubEvent::SnapshotRestored(_)))
            );
        }
        assert_eq!(room.peers[1].local_artificer_feet(), Some((305, 235)));
        assert_eq!(room.peers[2].local_artificer_feet(), Some((180, 235)));
        let initial: Vec<_> = room
            .traces
            .iter()
            .map(|trace| {
                let mut t = trace.borrow_mut();
                t.actions.clear();
                (t.input_messages, t.samples)
            })
            .collect();
        let actions = [
            Act::Sandbox(SandboxOp::Paint {
                x: 40,
                y: 100,
                radius: 4,
                mat: MatId(2),
            }),
            Act::Cast { slot: 0, power: 71 },
            Act::Swift { power: 75 },
        ];
        for peer in &mut room.peers {
            assert!(peer.queue_act(actions[0]));
            assert!(peer.queue_act(actions[1]));
        }
        let first = room.frame;
        room.with_input(600, |i, frame| {
            Some(TickInput {
                buttons: if frame < first + 24 {
                    sim::buttons::RIGHT
                } else {
                    0
                },
                aim: if frame == first + [2, 4, 1][i] {
                    7100
                } else {
                    2200
                },
                act: (frame == first + [2, 4, 1][i]).then_some(actions[2]),
            })
        });
        for (i, trace) in room.traces.iter().enumerate() {
            let t = trace.borrow();
            assert_eq!(t.input_messages - initial[i].0, 150);
            assert_eq!(t.samples - initial[i].1, 300);
            let sent: Vec<_> = t.actions.iter().filter_map(|x| x.act).collect();
            assert_eq!(sent.len(), 3, "each one once");
            assert_eq!(sent[0], actions[1], "the cast goes ahead of the paint");
            assert!(sent.contains(&actions[0]));
            let swift = t.actions.iter().find(|x| x.act == Some(actions[2]));
            assert_eq!(swift.map(|x| x.aim), Some(7100));
            assert_eq!(t.enters, u32::from(i != 0));
            assert_eq!(t.connects, 1);
        }
        room.assert_agree(&[0, 1, 2], 360);
    }

    #[test]
    fn six_seats_keep_distinct_owners_with_guests_at_different_frame_rates() {
        let mut room = Room::new();
        room.add(60, config());
        room.run(60);
        for rate in [10, 60, 30, 60, 30, 60, 60] {
            room.add(rate, config());
        }
        room.run(480);

        // Joining the room does not reserve a seat until the guest catches up.
        // Each seat must have exactly one owner, whichever guests got there first.
        let mut occupied = [false; 6];
        let mut waiting = 0;
        for (i, peer) in room.peers.iter().enumerate() {
            assert!(peer.is_ready());
            if let Some(seat) = peer.local_seat() {
                let slot = usize::from(seat.0);
                assert!(!occupied[slot]);
                occupied[slot] = true;
                assert_eq!(room.peers[0].names()[slot], format!("Player {i}"));
            } else {
                assert!(peer.full);
                waiting += 1;
            }
        }
        assert!(occupied.into_iter().all(|taken| taken));
        assert_eq!(waiting, 2);
        room.assert_agree(&[0, 1, 2, 3, 4, 5, 6, 7], 120);
    }

    #[test]
    fn six_seats_full_guests_wait_for_vacancies_and_survive_reset_and_admin_exit() {
        let mut room = Room::new();
        room.add(60, config());
        room.run(60);
        for _ in 1..8 {
            room.add(60, config());
        }
        // Catch-up yields after a wall-clock slice. Keep the seven guests
        // in Spellcraft until they can all request seats on the same frame.
        for guest in &mut room.peers[1..] {
            guest.step_out_for_crafting();
        }
        room.run(180);
        for guest in &mut room.peers[1..] {
            assert!(guest.is_ready());
            guest.return_from_crafting();
        }
        room.run(180);
        for i in 0..6 {
            assert_eq!(room.peers[i].local_seat(), Some(SeatId(i as u8)));
        }
        for i in [6, 7] {
            assert_eq!(room.peers[i].local_seat(), None);
            assert!(!room.peers[i].queue_act(Act::Swift { power: 80 }));
            assert_eq!(room.traces[i].borrow().enters, 1);
            assert_eq!(
                room.peers[i]
                    .events
                    .iter()
                    .filter(|e| **e == HubEvent::RoomFull)
                    .count(),
                1
            );
        }
        let walk = Act::Sandbox(SandboxOp::WalkDummies(true));
        assert!(!room.peers[6].queue_act(walk));
        assert!(room.peers[5].queue_act(walk));
        room.run(120);
        for peer in &room.peers {
            let sim = peer.sim().unwrap();
            assert!(sim.walking_dummies());
            assert_eq!(sim.artificers().len(), 7);
        }
        room.peers[1].leave();
        room.run(180);
        assert_eq!(room.peers[6].local_seat(), Some(SeatId(1)));
        assert_eq!(room.peers[7].local_seat(), None);
        room.peers[0].leave();
        room.run(180);
        assert_eq!(room.peers[7].local_seat(), Some(SeatId(0)));
        assert_eq!(room.peers[7].epoch(), 1);
        assert!(room.peers[7].reset());
        room.run(360);
        for peer in &room.peers[2..] {
            assert_eq!(peer.epoch(), 2);
            assert_eq!(peer.sim().unwrap().artificers().len(), 7);
            assert!(!peer.sim().unwrap().walking_dummies());
            assert_eq!(peer.names()[0], "Player 7");
            assert_eq!(peer.names()[1], "Player 6");
        }
        room.assert_agree(&[2, 3, 4, 5, 6, 7], 120);
    }

    #[test]
    fn real_snapshot_guest_rejects_an_unapproved_same_size_map_and_rejoins_after_disconnect() {
        let mut room = Room::new();
        let mut other = config();
        let mut level = content::LevelData::from_blob(&other.level_blob).unwrap();
        level.meta.title = "Other arena".into();
        other.level_blob = level.to_blob().unwrap();
        let mut named_host = config();
        named_host.loadout.book.spell_names[6] = "Hightide".into();
        room.add(60, named_host);
        room.run(60);
        room.add(60, other.clone());
        room.run(60);
        room.peers[0].queue_act(Act::Sandbox(SandboxOp::Paint {
            x: 40,
            y: 150,
            radius: 4,
            mat: MatId(2),
        }));
        assert!(room.peers[0].queue_act(Act::Sandbox(SandboxOp::WalkDummies(true))));
        // Use the production 1,800-tick threshold so late peers skip the original OpenStart.
        room.run(3720);
        assert!(room.peers[0].live_tick().unwrap() > proto::FAST_FORWARD_LOG_TICKS);
        assert_eq!(room.peers[0].hash_samples().len(), 8);
        room.add(120, other);
        room.run(90);
        for i in [1, 2] {
            let guest = &room.peers[i];
            assert!(!guest.is_ready());
            assert!(guest.sim().is_none());
            assert!(
                guest
                    .events
                    .iter()
                    .any(|e| matches!(e, HubEvent::Failed(Failure::Resolve(_))))
            );
            assert_eq!(room.traces[i].borrow().world_uploads, 0);
            assert_eq!(room.traces[i].borrow().enters, 0);
        }

        let mut named_guest = config();
        named_guest.loadout.book.spell_names[0] = "Ripple".into();
        room.add(30, named_guest);
        room.run(840);
        let guest = &mut room.peers[3];
        let tick = guest
            .events
            .iter()
            .find_map(|e| match e {
                HubEvent::SnapshotRestored(t) => Some(*t),
                _ => None,
            })
            .expect("late join must restore a snapshot");
        assert!(guest.take_repaint());
        assert_eq!(guest.local_seat(), Some(SeatId(1)));
        assert_eq!(guest.sim().unwrap().artificers().len(), 3);
        assert!(guest.sim().unwrap().walking_dummies());
        // Hash agreement below includes the position and direction after the join.
        // Snapshot bytes contain physics only. The roster restores titles
        // even for a host whose OpenStart predates the log window.
        assert_eq!(guest.books()[0].spell_names[6], "Hightide");
        assert_eq!(guest.books()[1].spell_names[0], "Ripple");
        room.assert_agree(&[0, 3], tick + 120);
        room.traces[3].borrow_mut().interrupt = true;
        room.run(480);
        let guest = &room.peers[3];
        assert_eq!(room.traces[3].borrow().connects, 2);
        assert_eq!(guest.local_seat(), Some(SeatId(1)));
        assert!(guest.events.contains(&HubEvent::Reconnected));
        assert_eq!(guest.epoch(), 1);
        for p in [0, 3] {
            assert_eq!(room.peers[p].books()[0].spell_names[6], "Hightide");
            assert_eq!(room.peers[p].books()[1].spell_names[0], "Ripple");
        }
        room.assert_agree(&[0, 3], tick + 360);
    }

    #[test]
    fn saved_loadout_reseats_and_only_sanitized_artwork_reaches_peers() {
        let mut room = Room::new();
        let mut host = config();
        let art = host.loadout.skin.as_mut().unwrap();
        art.epitaph = "local note".into();
        art.custom[0] = [13, 55, 97];
        art.custom[1] = [99, 22, 77];
        art.robe[0] = content::CUSTOM_SLOT_START;
        room.add(60, host.clone());
        room.run(120);
        room.add(60, config());
        room.run(120);
        let guest = &room.peers[1];
        let seat = &guest.session.lobby().unwrap().seats[0];
        let blob = guest.session.blobs().get(seat.skin.unwrap()).unwrap();
        let public = Skin::from_canonical(blob).unwrap();
        assert_eq!(seat.tombstone, public.tombstone_mask());
        assert!(public.epitaph.is_empty());
        assert_eq!(public.custom[0], [13, 55, 97]);
        assert_eq!(public.custom[1], [0; 3]);
        assert_eq!(guest.skins()[0].as_ref(), Some(&public));

        let before = room.peers[0].local_artificer_feet();
        let mut damaged = host.loadout.clone();
        damaged.book.spells[0].0[0].module = u8::MAX;
        assert_eq!(
            room.peers[0].update_loadout(damaged),
            Err(HubError::InvalidSpellbook)
        );
        room.peers[0].update_loadout(host.loadout.clone()).unwrap();
        room.run(30);
        assert_eq!(room.traces[0].borrow().leaves, 0);
        let mut next = host.loadout;
        next.skin = ui::docs::SkinDoc::preset(2).match_skin();
        next.book.name = "Edited Lab book".into();
        room.peers[0].update_loadout(next.clone()).unwrap();
        room.run(120);
        assert_eq!(room.traces[0].borrow().leaves, 1);
        assert_eq!(room.traces[0].borrow().enters, 1);
        assert_eq!(room.peers[0].local_artificer_feet(), before);
        for peer in &room.peers {
            assert_eq!(peer.books()[0], next.book);
            assert_eq!(peer.skins()[0], next.skin);
        }

        let spot = room.peers[1].local_artificer_feet();
        room.peers[1].step_out_for_crafting();
        assert_eq!(room.peers[1].crafting_spot(), spot);
        room.run(180);
        assert!(room.peers[1].is_ready());
        assert!(room.peers[1].local_seat().is_none());
        assert!(room.peers[0].skins()[1].is_none());
        assert_eq!(room.peers[0].sim().unwrap().artificers().len(), 2);
        next.book.name = "Practice book".into();
        room.peers[1].update_loadout(next.clone()).unwrap();
        room.peers[1].return_from_crafting();
        room.run(360);
        assert_eq!(room.peers[1].local_artificer_feet(), spot);
        assert_eq!(room.peers[0].books()[1], next.book);
        assert_eq!(room.peers[0].epoch(), 1);
        assert_eq!(room.peers[1].epoch(), 1);
        // Fast cancel, before the server even confirms LeaveSeat.
        room.peers[1].step_out_for_crafting();
        room.peers[1].return_from_crafting();
        room.run(360);
        assert_eq!(room.peers[1].local_artificer_feet(), spot);
        assert_eq!(room.traces[1].borrow().leaves, 2);
        assert_eq!(room.traces[1].borrow().enters, 3);
        for trace in &room.traces {
            let trace = trace.borrow();
            assert_eq!(
                trace
                    .actions
                    .iter()
                    .filter(|frame| {
                        frame.act == Some(Act::Sandbox(SandboxOp::NoCooldowns(true)))
                    })
                    .count(),
                1 + trace.leaves as usize
            );
        }
        room.assert_agree(&[0, 1], 480);
    }

    #[test]
    fn hidden_release_stays_unseated_until_visible_then_enters_once() {
        let mut room = Room::new();
        room.add(60, config());
        room.run(60);
        room.add(30, config());
        room.run(120);
        assert_eq!(room.peers[1].local_seat(), Some(SeatId(1)));
        room.peers[1].set_tab_hidden(true);
        // The browser's hidden worker runs every 250 ms. It must keep the
        // seat past the relay's 10 s heartbeat deadline without sending acts.
        let sent = room.traces[1].borrow().samples;
        room.periods[1] = 30;
        room.run(120 * 12);
        assert_eq!(room.peers[1].local_seat(), Some(SeatId(1)));
        assert_eq!(room.traces[1].borrow().samples, sent);
        room.run(120 * 17);
        assert_eq!(room.peers[1].local_seat(), Some(SeatId(1)));
        room.peers[1].set_tab_hidden(true);
        room.run(120 * 2);
        assert!(room.peers[1].local_seat().is_none());
        assert_eq!(room.peers[0].sim().unwrap().artificers().len(), 2);
        assert_eq!(room.traces[1].borrow().enters, 1);
        assert!(!room.peers[1].queue_act(Act::Swift { power: 60 }));
        room.periods[1] = 4;
        room.peers[1].set_tab_hidden(false);
        room.run(360);
        assert_eq!(room.peers[1].local_seat(), Some(SeatId(1)));
        assert_eq!(room.traces[1].borrow().enters, 2);
        assert_eq!(room.peers[0].sim().unwrap().artificers().len(), 3);
        room.assert_agree(&[0, 1], 2040);
    }

    /// Pointer samples between two ticks travel in one act, and a flick from corner to corner in
    /// as few as fit, with nothing missing between them.
    #[test]
    fn paint_waits_in_as_few_acts_as_fit() {
        let mut room = Room::new();
        room.add(120, config());
        room.run(120);
        let player = &mut room.peers[0];
        let samples: Vec<_> = (0..10u16).map(|k| (40 + 9 * k, 100 + k * k)).collect();
        for s in samples.windows(2) {
            for act in paint_strokes(s, MatId(2)) {
                assert!(player.queue_act(act));
            }
        }
        let path = |player: &HubSession| -> Vec<Vec<(u16, u16)>> {
            let acts = player.controls.actions.iter();
            acts.map(|(act, _)| match act {
                Act::Sandbox(SandboxOp::PaintStroke { stroke, .. }) => {
                    stroke.pts[..usize::from(stroke.n)].to_vec()
                }
                _ => vec![],
            })
            .collect()
        };
        assert_eq!(path(player), [samples]);

        // A new stroke elsewhere is not joined to it, and a long jump is cut in two.
        let (w, _) = player.sim().unwrap().size();
        assert!(w > 511);
        for act in paint_strokes(&[(0, 0), (1023, 90)], MatId(2)) {
            assert!(player.queue_act(act));
        }
        let path = path(player);
        assert_eq!(path.len(), 3);
        assert_eq!((path[1][0], path[2].last()), ((0, 0), Some(&(1023, 90))));
        assert_eq!(path[1].last(), path[2].first());
        assert!(path.iter().all(|p| paint_len(p) <= sim::PAINT_MAX_LEN));
    }

    #[test]
    fn bounded_action_queue_keeps_casts_and_clears_stale_paint() {
        let mut room = Room::new();
        room.add(120, config());
        room.run(120);
        let player = &mut room.peers[0];
        let brush = Act::Sandbox(SandboxOp::Paint {
            x: 30,
            y: 225,
            mat: MatId(2),
            radius: 3,
        });
        let cast = Act::Cast { slot: 0, power: 72 };
        assert!(!player.queue_act(Act::Sandbox(SandboxOp::Control {
            artificer: sim::ArtificerId(0)
        })));
        for _ in 0..MAX_ACTIONS * 2 {
            assert!(player.queue_act(brush));
        }
        assert!(player.queue_act(cast));
        assert_eq!(player.controls.actions.len(), MAX_ACTIONS);
        assert_eq!(
            player.controls.actions.front(),
            Some(&(cast, None)),
            "a cast does not wait behind paint"
        );
        player.step_out_for_crafting();
        assert!(player.controls.actions.is_empty());
        assert!(!player.queue_act(cast));
        player.return_from_crafting();
        room.run(120);
        assert!(
            room.traces[0]
                .borrow()
                .actions
                .iter()
                .all(|frame| { frame.act != Some(cast) && frame.act != Some(brush) })
        );
    }

    #[test]
    fn guest_hidden_during_join_sends_no_art_or_input_until_visible() {
        let mut room = Room::new();
        room.add(60, config());
        room.run(120);
        room.add(30, config());
        room.peers[1].set_tab_hidden(true);
        room.run(360);
        assert!(room.peers[1].is_ready());
        assert_eq!(room.peers[1].local_seat(), None);
        assert_eq!(room.traces[1].borrow().enters, 0);
        assert_eq!(room.traces[1].borrow().world_uploads, 0);
        assert_eq!(room.traces[1].borrow().samples, 0);
        room.peers[1].set_tab_hidden(false);
        room.run(360);
        assert_eq!(room.peers[1].local_seat(), Some(SeatId(1)));
        assert_eq!(room.traces[1].borrow().enters, 1);
        room.assert_agree(&[0, 1], 240);
    }

    #[test]
    fn empty_epoch_restart_allows_two_crafters_to_return_and_arms_just_one_target() {
        let mut room = Room::new();
        room.add(60, config());
        room.run(120);
        room.add(30, config());
        room.run(120);
        for player in &mut room.peers {
            player.step_out_for_crafting();
        }
        room.run(60);
        // The relay can restart an epoch while there are no seated players.
        room.peers[0].session.reset_epoch().unwrap();
        room.run(60);
        for player in &mut room.peers {
            assert_eq!(player.epoch(), 2);
            assert!(player.sim().unwrap().artificers().is_empty());
            player.return_from_crafting();
        }
        room.run(360);
        for player in &room.peers {
            assert!(player.local_seat().is_some());
            assert_eq!(player.sim().unwrap().artificers().len(), 3);
        }
        room.assert_agree(&[0, 1], 120);
    }

    #[test]
    fn automatic_hand_off_uses_the_last_spot_and_cannot_teleport_after_entry() {
        let mut room = Room::new();
        let mut sender = config();
        sender.spawn_at = Some((118, 235));
        room.add(60, sender);
        room.peers[0].set_spawn_at(Some((298, 235)));
        room.run(120);
        assert_eq!(room.peers[0].local_artificer_feet(), Some((298, 235)));
        room.peers[0].set_spawn_at(Some((160, 235)));
        room.run(120);
        assert_eq!(room.peers[0].local_artificer_feet(), Some((298, 235)));
        assert_eq!(room.traces[0].borrow().leaves, 1);
        assert_eq!(room.traces[0].borrow().enters, 1);
        assert_eq!(room.peers[0].sim().unwrap().artificers().len(), 2);
    }

    #[test]
    fn only_expired_rooms_report_room_not_found_and_never_publish_equipment() {
        let code = RoomCode("ABC234".into());
        let cfg = config();
        assert!(matches!(
            HubSession::join_remote(
                cfg.clone(),
                RoomCode("BAD?".into()),
                Box::new(|| panic!("invalid remote code"))
            ),
            Err(HubError::InvalidRoom)
        ));
        for expected in [
            Some(ErrorCode::RoomNotFound),
            Some(ErrorCode::VersionMismatch),
            None,
        ] {
            let mut room_cfg = RoomConfig::new(code.clone(), RoomKind::Relay);
            match expected {
                Some(ErrorCode::RoomNotFound) => room_cfg.room = RoomCode("DEF678".into()),
                Some(ErrorCode::VersionMismatch) => {
                    room_cfg.sim_id = Some(sim::sim_id(cfg.tables.content_hash) ^ 1)
                }
                _ => {} // This is still an ordinary unstarted lobby.
            }
            let host = Rc::new(RefCell::new(RoomHost::new(room_cfg, Box::new(|| [9; 16]))));
            let server = host.clone();
            let trace = Rc::new(RefCell::new(Trace::default()));
            let observed = trace.clone();
            let mut guest = HubSession::join_remote(
                cfg.clone(),
                code.clone(),
                Box::new(move || {
                    let (wire, remote) = Loopback::pair();
                    server.borrow_mut().accept(remote).unwrap();
                    AnyTransport(Box::new(Traced {
                        wire,
                        trace: observed.clone(),
                    }))
                }),
            )
            .unwrap();
            for now in [0, 17, 34, 51, 1000] {
                guest.step(now, None);
                host.borrow_mut().pump(now);
            }
            let events = guest.drain_events();
            match expected {
                Some(code) => assert_eq!(events, [HubEvent::Failed(Failure::Refused(code))]),
                None => assert!(matches!(
                    events.as_slice(),
                    [HubEvent::Failed(Failure::Resolve(_))]
                )),
            }
            assert!(guest.sim().is_none());
            assert_eq!(trace.borrow().world_uploads, 0);
            assert_eq!(trace.borrow().enters, 0);
            assert_eq!(trace.borrow().leaves, 0);
        }
    }
}
