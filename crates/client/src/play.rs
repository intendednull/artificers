//! Real local play behind the UI model (Integration 1, tech §4.2–§4.4, §10.1).
//!
//! The UI shell's service traits get real implementations here:
//!
//! - [`ClientRooms`]: local rooms (`RoomTransport::Local`: Quick Duel, hot-seat, versus bots) are
//!   a real [`proto::RoomCore`] served by [`net::RoomHost`] over [`net::Loopback`], joined by a
//!   [`net::Session`] whose [`proto::Lockstep`] runs the real [`Sim`] (`content::resolve` →
//!   `Sim::new` in [`Factory`]). Relay rooms (create, join by code) run the same session over
//!   a WebSocket to the relay ([`crate::relay_link`], Integration 2a), and P2P fallback rooms
//!   run over WebRTC (`net::P2pHost` / `net::RtcWeb`, [`crate::p2p_link`], Integration 2b-2):
//!   nothing in the lobby or match blocks on the network, so every online result arrives through
//!   [`RoomService::tick`].
//! - [`ClientSim`]: HUD facts from `sim::view`, local seats driven tick by tick: the active human
//!   seat from C2's input ([`HumanFrame`]), league books by [`agent::LeagueStrategy`],
//!   other bot books by [`agent::Bot`] through [`agent::Controller`], and any seat an
//!   LLM has given a plan through the game bridge
//!   ([`bridge_call`], `window.__artificers_game`). Spellcraft sends gestures to a separate
//!   practice simulation in the UI. Its casts never reach the live session.
//!
//! The room, session and lockstep use `Rc` and boxed closures, so they live in a thread-local
//! [`Net`]; every Bevy system that reaches it (through the UI core or directly) runs on the main
//! thread (`NonSendMarker`). On wasm there is one thread.
//!
//! The stub services are still selectable (`Mode::Stub`): the browser walker resets to them for
//! the scripted suites A–F, and to `Mode::Real` for the real-match suite.

mod catch_up;
pub(crate) mod credit;
pub(crate) mod live;
pub(crate) mod practice;
mod predict;
pub(crate) mod story;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::hub_session::{is_paint, join_paint, paint_strokes};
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
    Act, ArtificerId, BlobHash, MatchInit, MatchMode, Needs, Outcome, SeatId, Sim, SimEvent,
    Tables, TickInput, TickStats, TurnPhase,
};
use ui::catalog::Catalog;
use ui::docs::LevelDoc;
use ui::shell::{LoopbackRooms, MemStorage, RoomService, ScriptedSim, SimService, Storage};
use ui::{
    HudAim, HudArtificer, HudFacts, P2pError, P2pEvent, P2pOp, PaintedCell, PostMatchFacts,
    PostMatchRow, RoomTransport, SandboxOp as UiSandboxOp, TestboxOp, TransportState, UiAction,
};

/// The shell saves the editor document immediately before issuing SetSkin. Share only the
/// committed look with the room and Trial Lab, never drafts or the unsaved default preset.
#[derive(Clone, Debug, Default)]
pub(crate) struct SavedSkin(Arc<Mutex<Option<content::Skin>>>);

impl SavedSkin {
    pub(crate) fn get(&self) -> Option<content::Skin> {
        self.0.lock().ok()?.clone()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ClientStorage {
    memory: MemStorage,
    workshop: Option<crate::profile_store::Workshop>,
    pub(crate) skin: SavedSkin,
}

impl ClientStorage {
    pub(crate) fn local() -> Self {
        let mut store = Self {
            workshop: Some(crate::profile_store::Workshop::start()),
            ..Self::default()
        };
        store.restore_library();
        store
    }

    pub(crate) fn profile_seed(&self) -> u32 {
        self.workshop.as_ref().map_or(1234, |w| w.guest_seed())
    }

    fn restore_library(&mut self) {
        if let Some(doc) = &mut self.workshop {
            doc.populate(&mut self.memory);
            if let Ok(mut skin) = self.skin.0.lock() {
                *skin = self
                    .memory
                    .load(ui::model::keys::SKIN)
                    .as_deref()
                    .and_then(saved_skin);
            }
        }
    }

    pub(crate) fn sync_save_notice(&self, model: &mut ui::UiModel) {
        model.set_save_notice(
            self.workshop.as_ref().is_some_and(|doc| doc.session_only()),
            self.workshop.as_ref().is_some_and(|doc| doc.needs_update()),
        );
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn poll_profile(&mut self) -> Option<UiAction> {
        self.workshop.as_mut()?.poll().map(UiAction::Profile)
    }
}

impl Storage for ClientStorage {
    fn profile(&mut self, op: ui::ProfileOp) -> Vec<UiAction> {
        let Some(doc) = &mut self.workshop else {
            return self.memory.profile(op);
        };
        let updates = doc.operate(op);
        if updates.contains(&ui::ProfileEvent::Reload) {
            self.restore_library();
        }
        updates.into_iter().map(UiAction::Profile).collect()
    }

    fn save(&mut self, key: &str, bytes: &[u8]) {
        self.memory.save(key, bytes);
        if let Some(doc) = &mut self.workshop {
            doc.record(&mut self.memory, key, bytes);
        }
        if key == ui::model::keys::SKIN
            && let Ok(mut skin) = self.skin.0.lock()
        {
            *skin = saved_skin(bytes);
        }
    }

    fn load(&self, key: &str) -> Option<Vec<u8>> {
        self.memory.load(key)
    }

    fn delete(&mut self, key: &str) {
        self.memory.delete(key);
        if key == ui::model::keys::SKIN
            && let Ok(mut skin) = self.skin.0.lock()
        {
            *skin = None;
        }
    }
}

// Wardrobe and play share one coverage test, including transparent custom pixels.
fn saved_skin(bytes: &[u8]) -> Option<content::Skin> {
    ui::docs::SkinDoc::from_bytes(bytes)?.match_skin()
}

/// Automatic sharing only carries pigments that occur somewhere in the
/// drawing. A discarded colour and the local epitaph stay on this device.
fn shared_artwork(mut skin: content::Skin) -> content::Skin {
    skin.epitaph.clear();
    let mut used = [false; content::CUSTOM_SLOTS];
    for &index in skin.layers().into_iter().flatten() {
        if let Some(i) = index.checked_sub(content::CUSTOM_SLOT_START)
            && let Some(present) = used.get_mut(usize::from(i))
        {
            *present = true;
        }
    }
    for (paint, keep) in skin.custom.iter_mut().zip(used) {
        if !keep {
            *paint = [0; 3];
        }
    }
    skin
}

pub(crate) fn decode_skin(bytes: &[u8]) -> Option<content::Skin> {
    let skin = content::Skin::from_canonical(bytes).ok()?;
    skin.validate().ok()?;
    // The match renderer consumes art only. Leave the canonical blob untouched
    // so references held by the room and replay still match their content hash.
    Some(shared_artwork(skin))
}

/// Real (local rooms + real sim) or the D1 stubs (scripted suites).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Real,
    Stub,
}

/// Sim ticks per frame at most, and per `tick(dt)` call in total (a long manual-clock advance is
/// split by the caller into frame-sized calls).
const MAX_TICKS_PER_CALL: u32 = 8;
/// Fast-forward ticks per frame when catching up on canonical log entries (e.g. after page reload),
/// additionally bounded by a 12 ms wall-clock slice (tech §2.8, §2.9) so replaying 2 rounds finishes
/// in < 1 s without freezing the browser tab.
const MAX_CATCHUP_TICKS: u32 = 128;
const CATCHUP_SLICE_MS: u64 = 12;
/// Pump round trips per call while the lockstep waits on the room.
const MAX_PUMPS: u32 = 4;
/// Retained per-tick records for the renderer / audio (drained every frame).
const MAX_RECORDS: usize = 240;
/// Retained recent casts for browser CI verification (`window.__artificers_game.state()`).
const MAX_RECENT_CASTS: usize = 32;
/// Delay (ms) before Trial Lab auto-respawns a dead player so the KO beat reads.
const SANDBOX_RESPAWN_MS: u32 = 400;
/// Real-time cooldown preview duration per cooldown turn when `No Cooldowns` is toggled OFF in Trial Lab.
const SANDBOX_CD_TURN_MS: u32 = 2_000;
const ROOM: &str = "LOCAL";

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_generation() -> u64 {
    NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// Recent cast or swift event observed on the real sim (for bridge inspection / CI assertions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastRecord {
    pub shown: bool,
    pub tick: u32,
    pub artificer: ArtificerId,
    pub is_swift: bool,
    pub slot: u8,
    pub aim: u16,
    pub power: u8,
}

/// Latest rendered facing and staff angle per artificer (published by `sprites.rs` for CI checks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderedWand {
    pub id: ArtificerId,
    pub seat: Option<SeatId>,
    pub facing_left: bool,
    pub staff_angle_deg: f32,
    pub local_controlled: bool,
}

// ---------------------------------------------------------------------------------------------
// The real content catalog

/// The UI catalog from the shipped content: compiled tables, the pre-built spellbooks and the
/// starter arenas. Wardrobe presets and the provisional hazard list stay as D1 made them.
pub fn real_catalog() -> Arc<Catalog> {
    static CAT: OnceLock<Arc<Catalog>> = OnceLock::new();
    CAT.get_or_init(|| Arc::new(build_catalog().unwrap_or_else(|e| panic!("content: {e}"))))
        .clone()
}

/// The shipped maps, unpacked once for the first scene, the catalog and the rooms.
pub(crate) fn built_in_maps() -> &'static [(&'static str, content::LevelData)] {
    static MAPS: OnceLock<Vec<(&'static str, content::LevelData)>> = OnceLock::new();
    MAPS.get_or_init(|| content::builtin::levels().unwrap_or_else(|e| panic!("levels: {e:?}")))
}

fn build_catalog() -> Result<Catalog, String> {
    let data = crate::scene::GameData::load()?;
    let mut c = Catalog::stub();
    c.tables = data.tables.clone();
    c.presets.clear();
    c.spell_names.clear();
    if agent::league_bots_enabled() {
        c.presets = content::league_books(&c.tables);
        if c.presets.len() != 3 {
            return Err("Invalid league starters".into());
        }
        for book in &c.presets {
            for spell in book.spells.iter().chain(&book.ultimates) {
                c.spell_names.push((
                    spell.clone(),
                    Catalog::generated_spell_name(&c.tables, spell),
                ));
            }
        }
    }
    let skip = if agent::league_bots_enabled() { 3 } else { 0 };
    for (book, labels) in content::starter::books(&c.tables)?.into_iter().skip(skip) {
        c.spell_names.extend(
            book.spells
                .iter()
                .chain(&book.ultimates)
                .cloned()
                .zip(labels),
        );
        c.presets.push(book);
    }
    c.arenas = built_in_maps()
        .iter()
        .map(|(_, l)| (l.meta.title.clone(), level_doc(l)))
        .collect();
    c.hazards = ["Lava", "Acid"].iter().filter_map(|n| c.mat(n)).collect();
    c.with_former_names()
}

/// Give real damage and self-owns priority. Even a miss can light the
/// arena, so use the rollback-corrected cast log before declaring a quiet round.
fn highlight(rows: &[PostMatchRow], casts: &[ui::CastLogEntry]) -> String {
    let landed = PostMatchRow::total_damage;
    if let Some(r) = rows
        .iter()
        .max_by_key(|r| landed(r))
        .filter(|r| landed(r) > 0)
    {
        return format!("Heaviest Hand: {} · {} damage", r.name, landed(r));
    }
    if let Some(r) = rows
        .iter()
        .max_by_key(|r| r.self_damage)
        .filter(|r| r.self_damage >= 20)
    {
        return format!(
            "Own Worst Enemy: {} — {} self-damage",
            r.name, r.self_damage
        );
    }
    // The recorder counts explosions following a cast. Other material
    // reactions can contribute, so this describes timing without assigning KOs.
    if let Some(cast) = casts
        .iter()
        .filter(|c| c.seat != ui::CastLogEntry::STORM)
        .max_by_key(|c| c.chain)
        .filter(|c| c.chain >= 3)
    {
        return format!("{} blasts after {}", cast.chain, cast.spell_name);
    }
    "Cold Feet: nobody landed a blow".into()
}

/// Maximum cached custom level blobs kept per client session for lobby upload & rematch.
const MAX_CUSTOM_LEVELS: usize = 16;

fn level_doc(l: &content::LevelData) -> LevelDoc {
    LevelDoc::from_level_data(l)
}

/// The model hashes the editor document, while the room hashes its encoded
/// level. Compute both once and share immutable bytes between rematches.
#[derive(Clone, Debug)]
struct CustomLevel {
    doc: BlobHash,
    wire: BlobHash,
    blob: Arc<[u8]>,
}

fn cache_custom_level(cache: &mut Vec<CustomLevel>, incoming: CustomLevel) {
    if let Some(existing) = cache.iter_mut().find(|l| l.doc == incoming.doc) {
        *existing = incoming;
        return;
    }
    if cache.len() >= MAX_CUSTOM_LEVELS {
        cache.remove(0);
    }
    cache.push(incoming);
}

/// A remote custom selection used to rehash every built-in blob twice per
/// poll. These identifiers never change during a client's lifetime.
fn starter_doc_hash(wire: BlobHash) -> Option<BlobHash> {
    static IDS: OnceLock<Vec<(BlobHash, BlobHash)>> = OnceLock::new();
    IDS.get_or_init(|| {
        level_table()
            .iter()
            .map(|(doc, blob)| (BlobHash::of(blob), *doc))
            .collect()
    })
    .iter()
    .find(|(raw, _)| *raw == wire)
    .map(|(_, doc)| *doc)
}

/// `(doc hash the UI model knows, content level blob the room needs)` per starter arena.
pub(crate) fn level_table() -> &'static [(BlobHash, Vec<u8>)] {
    static T: OnceLock<Vec<(BlobHash, Vec<u8>)>> = OnceLock::new();
    T.get_or_init(|| {
        let cat = real_catalog();
        cat.arenas
            .iter()
            .zip(built_in_maps())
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
    /// See [`fix_bot_books`]. Tests ask for random books when they want them.
    static BOT_BOOKS_FIXED: std::cell::Cell<bool> = const { std::cell::Cell::new(cfg!(test)) };
    static LAST_BOT_BOOK: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    static HUMAN: RefCell<HumanFrame> = RefCell::new(HumanFrame::default());
    static RENDERED_WANDS: RefCell<Vec<RenderedWand>> = const { RefCell::new(Vec::new()) };
    #[cfg(target_arch = "wasm32")]
    static GUEST_HANDSHAKE: RefCell<Option<crate::p2p_link::GuestHandshake>> =
        const { RefCell::new(None) };
}

/// Records the latest rendered artificer facing/staff angles from `sprites.rs`.
pub fn set_rendered_wands(wands: Vec<RenderedWand>) {
    RENDERED_WANDS.with(|r| *r.borrow_mut() = wands);
}

/// Use the actual sprite decision for the Lab walk, including shared rooms.
pub(crate) fn rendered_facing_left(player: ArtificerId) -> Option<bool> {
    RENDERED_WANDS.with(|wands| {
        wands
            .borrow()
            .iter()
            .find(|w| w.id == player)
            .map(|w| w.facing_left)
    })
}

/// Called by the P2P host's 50 ms `setInterval` timer so a hidden host tab keeps pumping both
/// `P2pHost` and its own `Session` even when `requestAnimationFrame` is paused (handoff i2b), and
/// its bots keep playing: nobody else can take them over. (The relay gives a silent host's bots to
/// the next player after ten seconds.)
#[cfg(target_arch = "wasm32")]
fn pump_p2p_host_from_timer() {
    let _ = NET.try_with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut()
            && let Some(net) = guard.as_mut()
            && matches!(net.link, Link::P2pHost(_))
        {
            net.pump();
            let hidden = web_sys::window()
                .and_then(|w| w.document())
                .is_some_and(|d| d.hidden());
            if hidden {
                net.step_hidden(wall_ms().saturating_sub(net.stepped_at));
            }
        }
    });
}

/// Yields `t` once, then a closed loopback (P2P sessions never reconnect on a second transport).
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
fn once_transport(t: AnyTransport) -> Box<dyn FnMut() -> AnyTransport> {
    let mut t = Some(t);
    Box::new(move || {
        t.take().unwrap_or_else(|| {
            let (mut a, _b) = Loopback::pair();
            net::Transport::close(&mut a);
            AnyTransport(Box::new(a))
        })
    })
}

/// Runs `f` on the live local room, if any.
pub fn with_net<R>(f: impl FnOnce(&mut Net) -> R) -> Option<R> {
    NET.with(|n| n.borrow_mut().as_mut().map(f))
}

/// [`with_net`] from outside a frame (a browser event or timer): `None` while the net is in
/// use, so an event dispatched in the middle of a frame never re-enters it.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn try_with_net<R>(f: impl FnOnce(&mut Net) -> R) -> Option<R> {
    NET.with(|n| n.try_borrow_mut().ok()?.as_mut().map(f))
}

/// The last frame's buttons and aim for the local player (`early_input.rs`), and sets the aim
/// an early click cast with. `None` while a frame holds them.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn try_human_aim(aim: Option<u16>) -> Option<(u8, u16)> {
    HUMAN.with(|h| {
        let mut h = h.try_borrow_mut().ok()?;
        if let Some(a) = aim {
            h.aim = a;
        }
        Some((h.buttons, h.aim))
    })
}

pub(crate) fn creator_room(room: &RoomCode, ask: bool) -> bool {
    try_with_net(|n| {
        if n.session.watch_room() != room || n.session.watching() {
            return false;
        }
        if ask {
            let _ = n.session.want_watch_ticket();
        }
        n.session
            .lobby()
            .is_some_and(|l| l.started && l.config.mode != MatchMode::Sandbox)
    })
    .unwrap_or(false)
}
pub(crate) fn watch_busy() {
    try_with_net(|n| n.session.watch_busy());
}
pub(crate) fn watch_request_current(room: &RoomCode, nonce: [u8; 16]) -> bool {
    try_with_net(|n| n.session.watch_room() == room && n.session.watch_challenge() == Some(nonce))
        .unwrap_or(false)
}

/// The party may have cleared the game while its viewer was still playing
/// the last turn. A refused renewal is final, but the room can already have
/// sent every input. Let the room service read them before closing the link.
pub(crate) fn watch_refused(room: &RoomCode, nonce: [u8; 16]) -> bool {
    try_with_net(|n| {
        if !n.watching()
            || n.session.watch_room() != room
            || n.session.watch_challenge() != Some(nonce)
        {
            return true; // A reply for a page or room we already left.
        }
        if n.session.lockstep().is_none() {
            return false; // Initial admission failed.
        }
        n.watch_error = Some(ErrorCode::CannotWatch);
        true
    })
    .unwrap_or(true)
}

pub(crate) fn answer_watch(
    room: &RoomCode,
    nonce: [u8; 16],
    member: proto::MemberId,
    name: String,
    mac: proto::WatchMac,
) {
    try_with_net(|n| n.session.answer_watch(room, nonce, member, name, mac));
}
#[cfg(test)]
pub fn current_seat_token() -> Option<proto::SeatToken> {
    with_net(|n| n.session.token().cloned()).flatten()
}

/// The local human's controls this frame (C2 input), written before the UI clock ticks.
#[derive(Clone, Copy, Debug, Default)]
pub struct HumanFrame {
    pub buttons: u8,
    pub tap: crate::input::HoverTap,
    pub aim: u16,
    /// A scripted player ends the turn now. A real press goes through [`Net::pass_turn`].
    pub end_turn: bool,
    /// Charge-derived power for the next cast the model sends (world click release).
    pub power: Option<u8>,
    /// Charge fraction while charging, for the HUD aim readout.
    pub charge: Option<u8>,
    /// Freehand painted stroke ready to submit as `Act::CastStroke` (TF-2-ui).
    pub stroke: Option<(u8, sim::Stroke)>,
    /// Instant Movement is off: draw the player's own Artificer only where the room put it.
    pub own_confirmed: bool,
}

pub fn set_human(f: impl FnOnce(&mut HumanFrame)) {
    HUMAN.with(|h| f(&mut h.borrow_mut()));
}

/// Drop only unsent local casts. A tick already submitted to lockstep stays authoritative.
pub(crate) fn cancel_queued_casts() {
    set_human(|h| {
        h.buttons &= !sim::buttons::CHARGE;
        h.power = None;
        h.stroke = None;
        h.charge = None;
    });
    let cast = |a: &Act| {
        matches!(
            a,
            Act::Cast { .. } | Act::CastStroke { .. } | Act::Swift { .. }
        )
    };
    with_net(|n| {
        if let Some(m) = &mut n.m
            && m.pending.as_ref().is_some_and(cast)
        {
            m.pending = None;
        }
        if let Some(sb) = &mut n.sandbox {
            sb.queue.retain(|a| !cast(a));
        }
    });
}

/// A local match is running (the world shows it; C2's mouse cast goes through the model).
pub fn match_running() -> bool {
    with_net(|n| n.m.as_ref().is_some_and(|m| !m.over_sent)).unwrap_or(false)
}

/// A Live Trial is running: clicks cast at once and the HUD counts seconds.
pub fn live_match_running() -> bool {
    with_net(|n| n.is_live_match() && n.m.as_ref().is_some_and(|m| !m.over_sent)).unwrap_or(false)
}

/// Active sandbox, including the time spent in a Practice editor.
pub(crate) fn in_practice() -> bool {
    with_net(|n| n.sandbox.is_some()).unwrap_or(false)
}

/// Whether Sudden Death is currently active in the running match (for persistent HUD alerts).
pub fn sudden_death_active() -> bool {
    with_net(|n| n.sandbox.is_none() && n.sim().is_some_and(|s| s.turn().sudden_death))
        .unwrap_or(false)
}

/// Snapshot of the current room/match lifecycle state for `lifecycle.rs` (wake lock, context-lost
/// overlay copy).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionLifecycle {
    pub in_room: bool,
    pub in_match: bool,
    pub is_relay: bool,
    /// Looks on without a seat.
    pub watching: bool,
    /// The room has answered: only now is it known whether the stored seat is worth anything.
    pub welcomed: bool,
    /// The room whose trial lets nobody back after a while, and how long a reloaded page would still be let in.
    /// `None`: no limit. A page plays one match in a room.
    pub rejoin: Option<(u64, u32)>,
}

/// The relay keeps the inputs of a Live Trial's first three minutes. A reloaded page begins without any, so
/// after that it is refused and its seat given up. Watching begins from a picture of the world, at any time.
///
/// `tick` is the room's, as far as this page has heard: one that is catching up plays far behind.
fn rejoin_ms(tick: u32) -> u32 {
    proto::LIVE_LOG_RING_TICKS.saturating_sub(tick) * 1_000 / sim::TICKS_PER_SECOND
}

/// Recheck at the browser event as well as during ordinary frames. Rendering
/// can stop before another tab takes over the shared seat.
pub fn owns_saved_relay_seat() -> bool {
    try_with_net(|n| n.owns_saved_relay_seat()).unwrap_or(false)
}

pub fn lifecycle_info() -> SessionLifecycle {
    with_net(|n| {
        let in_match = n.m.as_ref().is_some_and(|m| !m.over_sent);
        let lobby = n.session.lobby();
        // From Welcome on, while the map and the start are still on their way.
        let trial = lobby.is_some_and(|l| l.started && l.config.mode == MatchMode::Live)
            && (in_match || n.m.is_none())
            && !n.session.watching();
        let heard = n.session.lockstep().map_or(0, |ls| {
            (ls.sim().tick_count()).saturating_add(ls.live_buffered_ticks())
        });
        let told = n.session.welcome_log_end().saturating_sub(1);
        let told = told.saturating_mul(proto::BUNDLE_TICKS);
        let code = n.session.watch_room().0.bytes();
        let room = code.fold(0, |id, b| (id << 8) | u64::from(b));
        SessionLifecycle {
            in_room: true,
            in_match,
            is_relay: n.transport_kind == TransportKind::Relay,
            watching: n.session.watching(),
            welcomed: lobby.is_some(),
            rejoin: trial.then(|| (room, rejoin_ms(heard.max(told)))),
        }
    })
    .unwrap_or_default()
}

/// Called when the browser tab becomes visible again (`visibilitychange -> visible`, Fable mobile
/// ruling §2): resets reconnect backoff and retries relay sessions immediately.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn on_page_visible() {
    with_net(|n| {
        let now = n.clock();
        n.session.on_visible(now);
        n.pump();
    });
}

/// Drains the peak single-tick sim duration (ns) recorded by `Net::step` since the last call.
pub fn take_max_tick_ns() -> u64 {
    with_net(|n| std::mem::take(&mut n.max_tick_ns)).unwrap_or(0)
}

/// The scorecard and cast history must follow the exact same snapshots as the
/// arena. A room can replace predicted ticks and re-run the end of a turn
/// without emitting those ticks to the renderer. Keep the display-only tally
/// beside the world inside the local lockstep driver. It never enters game
/// inputs, a state hash, network messages or a simulation snapshot.
struct RoomSim {
    world: Sim,
    score: Scorecard,
    owners: Arc<[Option<usize>]>,
    casts: crate::replay::CastLogRecorder,
    /// The last applied placement per Artificer for the local game bridge.
    /// Record even hidden catch-up ticks, independently of presentation.
    last_placement: Vec<Option<(u32, bool)>>,
    flags: RecordedTickFlags,
    /// A snapshot can share the current tick and no longer match the GPU.
    repaint: bool,
}

impl Clone for RoomSim {
    fn clone(&self) -> Self {
        // A clone is the speculative turn base. Only a restored copy reaches
        // the renderer. Invalidate the renderer's cache on that first frame
        // even if every dirty bit was drained before the checkpoint.
        Self {
            world: self.world.clone(),
            score: self.score.clone(),
            owners: self.owners.clone(),
            casts: self.casts.clone(),
            last_placement: self.last_placement.clone(),
            flags: self.flags,
            repaint: true,
        }
    }
}

impl std::ops::Deref for RoomSim {
    type Target = Sim;

    fn deref(&self) -> &Sim {
        &self.world
    }
}

impl RoomSim {
    fn new(world: Sim, init: &MatchInit) -> Self {
        let teams: Vec<_> = init.seats.iter().map(|s| s.team).collect();
        let (score, owners) = Scorecard::new(&world, teams.clone());
        let count = owners.len();
        let books = init.seats.iter().map(|s| s.spellbook.clone()).collect();
        let from = world.tick_count();
        let casts = crate::replay::CastLogRecorder::new(Vec::new(), books, Vec::new())
            .telling(&init.config, teams, from)
            .with_health(&score.artificer_hp);
        Self {
            world,
            score,
            owners: owners.into(),
            last_placement: vec![None; count],
            // Human ownership can move during a room migration. Resolve names
            // and local players when producing the final report.
            casts,
            flags: RecordedTickFlags::default(),
            repaint: true,
        }
    }

    fn record_tick(&mut self, events: &[SimEvent], active: Option<usize>) {
        if !events.is_empty() {
            self.casts.observe(self.world.tables(), &self.world, events);
        }
        self.flags = self
            .score
            .record_tick(&self.world, events, &self.owners, active);
        if !events.is_empty() {
            (self.casts).knocked_out(&self.score.knockouts, self.world.tick_count());
        }
    }

    /// With the names as they are, for the replay file.
    fn cast_log(&self, m: &Match) -> Vec<ui::CastLogEntry> {
        self.named_log(m, &m.names)
    }

    fn named_log(&self, m: &Match, names: &[String]) -> Vec<ui::CastLogEntry> {
        let mut log = self.casts.snapshot(self.world.tables());
        for row in &mut log {
            let idx = usize::from(row.seat.0);
            if let Some(name) = names.get(idx) {
                row.caster.clone_from(name);
            }
            row.is_local =
                m.local.contains(&row.seat) && m.kinds.get(idx) == Some(&SeatKind::Human);
        }
        log
    }
}

impl proto::LockstepSim for RoomSim {
    fn needs(&self) -> Needs {
        self.world.needs()
    }
    fn state_hash(&mut self) -> u64 {
        self.world.state_hash()
    }
    fn tick_count(&self) -> u32 {
        self.world.tick_count()
    }
    fn remove_seat(&mut self, seat: SeatId) {
        // A Live Trial takes the body away without a word, and turns do so only when the running one is over.
        if let Some(row) = self.score.stats.get_mut(usize::from(seat.0)) {
            row.out_at.get_or_insert(self.world.tick_count());
            row.left = true;
        }
        self.world.remove_seat(seat);
    }
    fn tick(&mut self, input: TickInput, events: &mut Vec<SimEvent>) {
        let first = events.len();
        let before = self.world.turn();
        self.world.tick(input, events);
        self.record_tick(
            &events[first..],
            self.world.turn().active_seat.map(|s| usize::from(s.0)),
        );
        self.flags.time_up = before
            .active_seat
            .filter(|_| ran_out(&before, &self.world.turn()));
    }

    fn is_live(&self) -> bool {
        self.world.is_live()
    }
    fn is_open_sandbox(&self) -> bool {
        self.world.is_open_sandbox()
    }
    fn tick_multi(&mut self, inputs: &[TickInput], out: &mut Vec<SimEvent>) {
        let first = out.len();
        self.world.tick_multi(inputs, out);
        // The open Lab keeps no score. A Live Trial keeps the same post-match card and cast
        // log as a turn-based match.
        self.flags = RecordedTickFlags::default();
        if !live::is_live_trial(&self.world) {
            return;
        }
        for e in &out[first..] {
            if let SimEvent::Respawned {
                artificer,
                fallback,
                ..
            } = e
                && let Some(slot) = self.last_placement.get_mut(usize::from(artificer.0))
            {
                *slot = Some((self.world.tick_count(), *fallback));
            }
        }
        // Only this tick's events enter the cast log and scorecard.
        self.record_tick(&out[first..], None);
    }
    fn enable_open_sandbox(&mut self) {
        let _ = self.world.enable_open_sandbox();
    }
    fn add_seat(
        &mut self,
        seat: SeatId,
        start: sim::SeatStart,
        at: Option<(u16, u16)>,
        out: &mut Vec<SimEvent>,
    ) -> bool {
        proto::LockstepSim::add_seat(&mut self.world, seat, start, at, out)
    }
}

/// Builds the sim for the room's logged `Start` (tech §4.4).
struct Factory {
    tables: Arc<Tables>,
    /// The resolved init of the last build, for `agent::MatchInfo`.
    init: Rc<RefCell<Option<MatchInit>>>,
    /// Captured `MatchStart` + referenced blobs for deterministic replay recording (`Replay-2`).
    recorded_start: Rc<RefCell<Option<crate::replay::RecordedStart>>>,
}

fn checked_level(hash: BlobHash, bytes: &[u8], tables: &Tables) -> Option<content::LevelData> {
    if BlobHash::of(bytes) != hash {
        return None;
    }
    let level = content::LevelData::from_blob(bytes).ok()?;
    (level.cells.iter().all(|m| tables.mat(*m).is_some()) && level.validate(tables).ok())
        .then_some(level)
}

fn verified_level_doc(hash: BlobHash, bytes: &[u8], tables: &Tables) -> Option<LevelDoc> {
    let level = checked_level(hash, bytes, tables)?;
    let mut doc = LevelDoc::from_level_data(&level);
    doc.name.retain(|ch| !ch.is_control());
    Some(doc)
}

impl MatchFactory<RoomSim> for Factory {
    fn check_level(&mut self, hash: BlobHash, bytes: &[u8]) -> bool {
        checked_level(hash, bytes, &self.tables).is_some()
    }

    fn level_spawns(&mut self, hash: BlobHash, bytes: &[u8]) -> Option<u8> {
        let level = checked_level(hash, bytes, &self.tables)?;
        Some(u8::try_from(level.meta.spawns.len()).unwrap_or(u8::MAX))
    }

    fn build(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<RoomSim, String> {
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
        let sim = RoomSim::new(sim, &init);
        *self.init.borrow_mut() = Some(init);
        let captured_blobs: Vec<(BlobHash, Vec<u8>)> = map.into_iter().collect();
        *self.recorded_start.borrow_mut() = Some(crate::replay::RecordedStart {
            start: start.clone(),
            blobs: captured_blobs,
        });
        Ok(sim)
    }
}

type Sess = Session<AnyTransport, RoomSim, Factory>;

/// Where the room runs.
enum Link {
    /// In this tab: the room host and the server ends of our loopback connections.
    Local {
        host: Box<RoomHost<Loopback>>,
        pending: Rc<RefCell<Vec<Loopback>>>,
    },
    /// Real-time local Trial Lab sandbox (`MatchMode::Sandbox`, direct `Sim` without lockstep).
    Sandbox,
    /// P2P host tab: `net::P2pHost` runs `RoomCore` over our loopback seat + guests' `RtcWeb`.
    #[cfg(target_arch = "wasm32")]
    P2pHost(crate::p2p_link::HostHandle),
    /// Elsewhere (the relay or a P2P host): only our session's transport.
    Remote,
}

/// Real-time Trial Lab sandbox runtime (zero network, no turns, instant respawn & reset).
struct SandboxRuntime {
    /// The player alone in here. A shared Practice brings its own names.
    name: String,
    shared: practice::Shared,
    init: MatchInit,
    sim: Sim,
    no_cooldowns: bool,
    paint_mat: sim::MatId,
    queue: VecDeque<Act>,
    respawn_ms: Option<u32>,
    cooldown_reset_ms: Option<u32>,
    dummy_seq: u32,
    paint_ops: u64,
}

/// Session events kept for [`ClientRooms`] between ticks (bounded).
const MAX_EVENTS: usize = 64;

/// One room (local or remote): our session and, once started, the match drivers.
pub struct Net {
    link: Link,
    transport_kind: TransportKind,
    session: Sess,
    saved_skin: SavedSkin,
    /// Validated artwork indexed by seat for this generation. Missing art is cosmetic.
    pub(crate) skins: Vec<Option<content::Skin>>,
    /// Session events the rooms service has not consumed yet (lobby, blob and ephemeral events
    /// are not kept: the lobby is compared as a whole).
    events: Vec<SessionEvent>,
    /// Report this only if the local log runs out before the result.
    watch_error: Option<ErrorCode>,
    /// Relay rooms: seats we asked a spellbook for and have not seen one on yet.
    asked_books: Vec<SeatId>,
    /// Reconnects completed (the game bridge's `state`, for e2e checks).
    reconnects: u32,
    /// Last message while playing, preserved across attempts to reopen the link.
    last_playing_ms: u64,
    /// When the last Live Trial frame stepped; the early input path's clock (`live.rs`).
    live_stepped_at: Option<Instant>,
    /// Live Trial: replaying a missed log after a reconnect (`live.rs`).
    live_sync: live::LiveSync,
    /// Live Trial: the local player's action echo delay (`live.rs`).
    input_echo: live::InputEcho,
    /// What the room said to the local player's respawn picks.
    pick_answers: live::PickAnswers,
    /// Live Trial: whether the knocked-out player does anything (`live.rs`).
    idle_drop: live::IdleDrop,
    /// Live Trial: the local player's controls the log has not shown yet (`predict.rs`).
    own_input: predict::OwnInput,
    /// Live Trial: where the local player's Artificer is drawn (`predict.rs`).
    own_body: predict::OwnBody,
    init: Rc<RefCell<Option<MatchInit>>>,
    recorded_start: Rc<RefCell<Option<crate::replay::RecordedStart>>>,
    tables: Arc<Tables>,
    now: u64,
    sub_ms: u32,
    /// The lobby as last reported to the model (doc level hash).
    pub m: Option<Match>,
    /// Live real-time Trial Lab sandbox runtime (when `link == Link::Sandbox`).
    sandbox: Option<SandboxRuntime>,
    /// Rebuilding a match on entry or reconnect. Brief frame stalls during play
    /// still use Held so a player sees the hit that just landed.
    replaying_history: bool,
    /// Ticks a turn-based match hurried through and has yet to show.
    held: catch_up::Held,
    /// Recent cast & swift events (for browser CI / game bridge inspection).
    recent_casts: VecDeque<CastRecord>,
    /// Monotonic count of recorded cast & swift events (never saturates at `MAX_RECENT_CASTS`).
    cast_seq: u64,
    /// Per-tick records since the renderer last drained them.
    pub records: Vec<(TickStats, Vec<SimEvent>)>,
    /// A world rebuild is needed (new match sim): the renderer re-uploads everything.
    pub generation: u64,
    pub paused: bool,
    /// The juice callout currently shown (C3 → `HudFacts.callout`), and its time left.
    pub callout: Option<String>,
    callout_ms: u32,
    /// Peak single-tick sim duration (ns) observed since `take_max_tick_ns` was last drained.
    max_tick_ns: u64,
    /// Custom levels registered by the UI model: `(LevelDoc hash, canonical LevelBlob)`.
    custom_levels: Vec<CustomLevel>,
    /// Wall clock of the last step.
    stepped_at: u64,
    /// Pieces of thought the bots get in a frame.
    #[cfg(test)]
    think_pieces: u32,
}

/// How long the bots may think in a frame that took `dt_ms`. Nobody can act meanwhile, so a match
/// that waits costs more than frames do: half of a frame on a page that keeps up, two fifths on
/// one that does not. No frame grows by more than 45 ms.
#[cfg_attr(test, allow(dead_code))]
fn think_slice(dt_ms: u32) -> std::time::Duration {
    std::time::Duration::from_micros(if dt_ms <= 20 {
        8_000
    } else {
        (u64::from(dt_ms) * 400).min(45_000)
    })
}

/// Replaces a mind whose turn has passed or changed hands.
fn refresh_mind(mind: &mut Option<agent::Mind>, bots: &[Option<Bot>], sim: &Sim, info: &MatchInfo) {
    let bots: Vec<Bot> = bots.iter().flatten().copied().collect();
    if mind.as_ref().is_some_and(|m| m.is_stale(sim, &bots)) {
        *mind = None;
    }
    if mind.is_none() {
        *mind = agent::Mind::new(bots, sim, info);
    }
}

/// Drivers of a running (or just finished) match.
pub struct Match {
    pub info: MatchInfo,
    names: Vec<String>,
    kinds: Vec<SeatKind>,
    local: Vec<SeatId>,
    ctls: Vec<Controller>,
    bots: Vec<Option<Bot>>,
    /// Works out the next bot turn a few milliseconds a frame.
    mind: Option<agent::Mind>,
    /// The seat follows an LLM's plan this turn (game bridge `act`).
    llm: Vec<Option<u32>>,
    pending: Option<Act>,
    /// The turn and seat that the player wants to pass. Too late for that turn, it is for none.
    pass: Option<(u32, SeatId)>,
    pub log: EventLog,
    /// Per-seat event-log cursor for "since your last observation".
    cursors: Vec<usize>,
    /// Configured Sudden Death calamity for callout copy.
    calamity: Option<sim::Calamity>,
    pub over_sent: bool,
    /// Local seat that initiated a continuing-match `concede_and_leave` (Q5-1).
    leaving_concede: Option<SeatId>,
    offered_watch: bool,
    /// The same before a reloaded page has caught up: that they gave up, without numbers.
    told_gave_up: bool,
    /// Sudden Death was announced. The lava of a Live Trial rises every three seconds, and each step
    /// is an event of its own.
    sudden_death_told: bool,
    /// Reactive bots for the bot seats this client drives in a Live Trial (`live.rs`).
    live_bots: Vec<Option<agent::LiveBot>>,
    /// Sub-tick remainder of the Live Trial input clock, in tick-milliseconds.
    live_units: u32,
    /// The jitter buffer's standing-excess tracker (`live.rs`).
    live_buffer: live::LiveBuffer,
    /// Client-side hold refresh for each owned Live Trial seat.
    live_controls: [live::SentControls; proto::MAX_SEATS as usize],
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scorecard {
    stats: Vec<RowStats>,
    /// Team per seat (indexed by `SeatId`) for opponent-only KO credit.
    teams: Vec<sim::TeamId>,
    /// Active seat for the currently resolving turn (updated on `TurnBegan` / `Cast`).
    turn_seat: Option<usize>,
    /// Whether the active seat has cast a spell or swift utility this turn.
    turn_cast: bool,
    /// Last known HP per `ArtificerId` (used to attribute remaining HP on `RingOut`).
    artificer_hp: Vec<u16>,
    full_tide: bool,
    /// A Live Trial has no turns, so damage without an owner in the
    /// simulation belongs to the arena and not to its victim.
    live: bool,
    // One bit per Artificer. In a turn match the KO can arrive many
    // ticks after the lethal pulse, in a different call to record_tick.
    weather_fatal: u16,
    /// The Storm strikes or the lava rises. From then on, harm without an owner counts for anybody only in a
    /// turn with a cast: whoever walks, passes or stands still does nothing to anybody.
    finale: bool,
    storm_damage: u32,
    storm_kos: u16,
    /// Who gets a knockout in a Live Trial. Turns go by `turn_seat` and `last_by` instead.
    credit: credit::LiveCredit,
    /// Turns: the seat that a falling piece counts for.
    last_cast: credit::LastCast<usize>,
    /// Turns: whom this tick knocked out, and whose knockout it is. The cast log goes by it.
    knockouts: Vec<(ArtificerId, SeatId)>,
}

impl Scorecard {
    fn new(world: &Sim, teams: Vec<sim::TeamId>) -> (Self, Vec<Option<usize>>) {
        let actors = world.artificers();
        let count = actors
            .iter()
            .map(|a| usize::from(a.id.0) + 1)
            .max()
            .unwrap_or(0);
        let mut owners = vec![None; count];
        let mut hp = vec![0; count];
        for actor in &actors {
            let i = usize::from(actor.id.0);
            owners[i] = actor.seat.map(|s| usize::from(s.0));
            hp[i] = actor.hp;
        }
        let score = Scorecard {
            stats: vec![RowStats::default(); teams.len()],
            teams,
            turn_seat: world.turn().active_seat.map(|s| usize::from(s.0)),
            turn_cast: false,
            artificer_hp: hp,
            live: live::is_live_trial(world),
            full_tide: world.full_lava_tide(),
            weather_fatal: 0,
            finale: false,
            storm_damage: 0,
            storm_kos: 0,
            credit: credit::LiveCredit::default(),
            last_cast: credit::LastCast::default(),
            knockouts: Vec::new(),
        };
        (score, owners)
    }

    fn knocked_out(&mut self, victim: ArtificerId, by: usize) {
        self.stats[by].kos = self.stats[by].kos.saturating_add(1);
        self.knockouts.push((victim, SeatId(by as u8))); // ≤ MAX_SEATS
    }

    fn record_tick(
        &mut self,
        world: &Sim,
        events: &[SimEvent],
        owners: &[Option<usize>],
        active: Option<usize>,
    ) -> RecordedTickFlags {
        // A rise can occur without an event: the warning preceded it.
        let full = world.full_lava_tide();
        let began = full && !self.full_tide;
        let strikes = |t| t >= Sim::STORM_WARNING;
        self.finale = world.lava_tide_px() > 0 || world.storm_ticks().is_some_and(strikes);
        let mut flags = RecordedTickFlags::default();
        if !events.is_empty() {
            flags = apply_match_events(self, events, owners, active, world.tick_count());
            if self.live {
                live::settle_lives(self, world, events);
            }
        }
        flags.full_tide_began = began;
        self.full_tide = full;
        flags
    }
}

/// The replay index sees ticks once, in order. Reuse the match's attribution and HP caps,
/// keeping only changes to the total shown above the casts.
pub(crate) struct ReplayScore {
    score: Scorecard,
    owners: Vec<Option<usize>>,
    indirect: Vec<(u32, u32)>,
}

impl ReplayScore {
    pub(crate) fn new(world: &Sim, teams: Vec<sim::TeamId>) -> Self {
        let (score, owners) = Scorecard::new(world, teams);
        Self {
            score,
            owners,
            indirect: Vec::new(),
        }
    }

    pub(crate) fn observe(&mut self, world: &Sim, events: &[SimEvent]) {
        let active = if self.score.live {
            None
        } else {
            world.turn().active_seat.map(|s| usize::from(s.0))
        };
        self.score.record_tick(world, events, &self.owners, active);
        if !events.is_empty() {
            let total = self.score.stats.iter().map(|s| s.env).sum::<u32>();
            if self.indirect.last().map_or(0, |&(_, n)| n) != total {
                self.indirect.push((world.tick_count(), total));
            }
        }
    }

    /// Of the last tick in which something happened.
    pub(crate) fn knockouts(&self) -> &[(ArtificerId, SeatId)] {
        &self.score.knockouts
    }

    pub(crate) fn indirect_at(&self, tick: u32) -> u32 {
        let end = self.indirect.partition_point(|&(at, _)| at <= tick);
        self.indirect[..end].last().map_or(0, |&(_, n)| n)
    }
}

/// Result of applying one tick's `SimEvent`s to match stats and turn tracking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RecordedTickFlags {
    turn_began: Option<SeatId>,
    sudden_death_began: bool,
    turn_warning: bool,
    full_tide_began: bool,
    /// Whose clock ran out before they cast or passed.
    time_up: Option<SeatId>,
}

/// The first seconds of a Live Trial, for whoever has never finished one.
const LIVE_BEGINS: &str = "Everyone plays at once";
/// After a pass of one's own.
pub(crate) const PASSED: &str = "Passed";
pub(crate) const FINAL_TIDE_ALERT: &str = "Final tide — everyone burns!";

/// Whether the time to cast ended with this tick and nothing else ended the turn. A pass in the very last tick
/// looks the same.
fn ran_out(before: &sim::TurnView, after: &sim::TurnView) -> bool {
    before.phase == TurnPhase::Action
        && after.phase == TurnPhase::TurnResolve
        && before.ticks_left.is_some_and(|left| left <= 1)
}

pub(crate) const TIME_UP: &str = "Time’s up!";

/// The callout one tick raises, and how long it shows in milliseconds. A frame that runs a
/// backlog skips the callouts of its older ticks, which are stale by the time it is drawn. The
/// full tide begins on a single tick and then lasts, so its alert is never skipped.
fn tick_callout(
    flags: &RecordedTickFlags,
    skipped: bool,
    calamity: Option<sim::Calamity>,
    your_turn: bool,
    your_time_up: bool,
) -> Option<(&'static str, u32)> {
    if flags.full_tide_began {
        Some((FINAL_TIDE_ALERT, 2_000))
    } else if skipped {
        None
    } else if flags.sudden_death_began {
        Some(match calamity {
            Some(sim::Calamity::LavaTide) => ("SUDDEN DEATH — LAVA TIDE RISING!", 3_000),
            Some(sim::Calamity::AlchemicalStorm) => (
                if flags.turn_warning {
                    crate::scene::ROUND_FORECASTS[0]
                } else {
                    crate::scene::LIVE_FORECASTS[0]
                },
                2_200,
            ),
            _ => ("SUDDEN DEATH!", 3_000),
        })
    } else {
        (your_turn.then_some(("Your Turn!", 900))).or(your_time_up.then_some((TIME_UP, 1_500)))
    }
}

/// Whether `by` may be credited with a KO of `victim`: never the victim, and in team
/// modes never a teammate.
fn credited_opponent(teams: &[sim::TeamId], by: usize, victim: usize) -> bool {
    by != victim
        && match (teams.get(by), teams.get(victim)) {
            (Some(a), Some(b)) => a != b,
            _ => true,
        }
}

/// Both score and cast log classify hits with a known owner by cause.
/// A discharge is an Arc even when it uses the world's damage clock.
pub(crate) fn direct_hit(cause: sim::DamageCause) -> bool {
    matches!(
        cause,
        sim::DamageCause::Hit | sim::DamageCause::Blast | sim::DamageCause::Arc
    )
}

/// Applies one tick's `SimEvent`s to `Match` combat stats (`dealt`, `env`, `self_dmg`, `kos`,
/// `out_at`) and turn-attribution state (`turn_seat`, `turn_cast`, `artificer_hp`).
fn apply_match_events(
    m: &mut Scorecard,
    ev: &[SimEvent],
    artificer_seats: &[Option<usize>],
    fallback_active_seat: Option<usize>,
    tick: u32,
) -> RecordedTickFlags {
    let mut flags = RecordedTickFlags::default();
    m.knockouts.clear();
    let n_seats = m.stats.len();
    let seat_of = |w: ArtificerId| {
        artificer_seats
            .get(usize::from(w.0))
            .copied()
            .flatten()
            .filter(|&s| s < n_seats)
    };
    let take_hp = |hp: &mut Vec<u16>, id: ArtificerId| -> u16 {
        let i = usize::from(id.0);
        if i < hp.len() {
            std::mem::take(&mut hp[i])
        } else {
            0
        }
    };
    if m.live {
        let teams = &m.teams;
        m.credit.note(ev, tick, |by, victim| {
            let by = usize::from(by.0);
            by < n_seats && seat_of(victim).is_some_and(|v| credited_opponent(teams, by, v))
        });
    }
    for e in ev {
        match *e {
            SimEvent::TurnBegan { seat, .. } => {
                let s = usize::from(seat.0);
                if s < m.stats.len() {
                    m.turn_seat = Some(s);
                }
                m.turn_cast = false;
                flags.turn_began = Some(seat);
            }
            SimEvent::Cast { artificer, .. } | SimEvent::SwiftCast { artificer, .. } => {
                if let Some(s) = seat_of(artificer) {
                    m.turn_seat = Some(s);
                    m.turn_cast = true;
                    m.stats[s].cast_at = Some(tick);
                    m.last_cast.cast(s);
                }
            }
            SimEvent::SuddenDeath { .. } => {
                flags.sudden_death_began = true;
                flags.turn_warning = !m.live;
            }
            SimEvent::Damage {
                artificer,
                amount,
                cause,
                by,
                ..
            } => {
                let ai = usize::from(artificer.0);
                // Credit only the HP the target actually had left before this hit/tick.
                let remaining = m.artificer_hp.get(ai).copied().unwrap_or(0);
                let credited = amount.min(remaining);
                if ai < m.artificer_hp.len() {
                    m.artificer_hp[ai] = m.artificer_hp[ai].saturating_sub(amount);
                }
                if credited == 0 {
                    continue;
                }
                if cause == sim::DamageCause::Storm {
                    m.storm_damage = m.storm_damage.saturating_add(u32::from(credited));
                    if credited == remaining {
                        if !m.live || m.credit.rival(artificer, tick).is_none() {
                            m.storm_kos = m.storm_kos.saturating_add(1);
                        }
                        // Turns normally give an unowned KO to the active player.
                        // Live still awards the five-second assist and any life transfer.
                        if !m.live {
                            m.weather_fatal |=
                                1u16.checked_shl(u32::from(artificer.0)).unwrap_or(0);
                        }
                    }
                    continue;
                }
                let idle = !m.live && m.finale && !m.turn_cast && cause != sim::DamageCause::Crush;
                if (idle || m.full_tide && cause == sim::DamageCause::Tide) && by.is_none() {
                    // The player who last landed a hit didn't cause the
                    // arena-wide heat. Neither did the victim.
                    if credited == remaining {
                        m.weather_fatal |= 1u16.checked_shl(u32::from(artificer.0)).unwrap_or(0);
                    }
                    continue;
                }
                if m.live && cause == sim::DamageCause::Tide && by.is_none() {
                    // The rising lava reaches everyone. An earlier hit or a
                    // cast on the same tick does not make it that player's.
                    continue;
                }
                if m.live && by.is_none() {
                    // What the simulation gives no owner goes to whoever a knockout would go to
                    // now, else to nobody. A cast by a bystander says nothing about it.
                    if let Some((b, _)) = m.credit.rival(artificer, tick) {
                        m.stats[usize::from(b.0)].env += u32::from(credited);
                    }
                    continue;
                }
                let victim = seat_of(artificer);
                if cause == sim::DamageCause::Crush && by.is_none() {
                    if credited == remaining {
                        m.last_cast.crushed(artificer);
                    }
                    if let Some(c) = m.last_cast.last() {
                        if victim == Some(c) {
                            m.stats[c].self_dmg += u32::from(credited);
                        } else {
                            m.stats[c].env += u32::from(credited);
                            if let Some(v) = victim {
                                m.stats[v].last_by = Some(c);
                            }
                        }
                    }
                    continue;
                }
                let explicit_by = by.map(|s| usize::from(s.0)).filter(|&b| b < m.stats.len());
                let active = m
                    .turn_seat
                    .or(fallback_active_seat)
                    .filter(|&b| b < m.stats.len());
                let last_attacker = victim
                    .and_then(|v| m.stats[v].last_by)
                    .filter(|&b| b < m.stats.len());
                let dmg = u32::from(credited);
                if let Some(b) = explicit_by {
                    if victim == Some(b) {
                        m.stats[b].self_dmg += dmg;
                    } else {
                        if let Some(v) = victim {
                            m.stats[v].last_by = Some(b);
                        }
                        if !direct_hit(cause) {
                            m.stats[b].env += dmg;
                        } else {
                            m.stats[b].dealt += dmg;
                        }
                    }
                } else {
                    // Environmental, chain-reaction blast, status DoT, Inferno, contact hazard,
                    // fall/slam, or Rising Lava Tide (`by: None`).
                    let attributed_opponent = match cause {
                        sim::DamageCause::Status { .. } => last_attacker
                            .filter(|&b| Some(b) != victim)
                            .or_else(|| active.filter(|&a| Some(a) != victim)),
                        sim::DamageCause::Tide => active
                            .filter(|&a| Some(a) != victim)
                            .or_else(|| last_attacker.filter(|&b| Some(b) != victim)),
                        _ => active.filter(|&a| Some(a) != victim).or_else(|| {
                            (!m.turn_cast)
                                .then_some(last_attacker)
                                .flatten()
                                .filter(|&b| Some(b) != victim)
                        }),
                    };
                    if let Some(b) = attributed_opponent {
                        m.stats[b].env += dmg;
                        if let Some(v) = victim {
                            m.stats[v].last_by = Some(b);
                        }
                    } else if let Some(v) = victim {
                        m.stats[v].self_dmg += dmg;
                    }
                }
            }
            SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. }
                if m.live =>
            {
                let left = u32::from(take_hp(&mut m.artificer_hp, artificer));
                // Only a fall out of the arena takes health nobody has counted yet.
                let lost = if matches!(e, SimEvent::RingOut { .. }) {
                    left
                } else {
                    0
                };
                m.weather_fatal &= !1u16.checked_shl(u32::from(artificer.0)).unwrap_or(0);
                let killer = m.credit.take(artificer, tick);
                if let Some(v) = seat_of(artificer) {
                    m.stats[v].out_at.get_or_insert(tick);
                    if let Some((by, _)) = killer {
                        let by = &mut m.stats[usize::from(by.0)];
                        by.env += lost;
                        by.kos = by.kos.saturating_add(1);
                    } else if !m.finale
                        || (m.stats[v].cast_at)
                            .is_some_and(|at| tick.wrapping_sub(at) <= sim::KNOCKOUT_CREDIT_TICKS)
                    {
                        m.stats[v].self_dmg += lost;
                    }
                }
            }
            SimEvent::LifeTaken { artificer, .. } => {
                if let Some(s) = seat_of(artificer) {
                    m.stats[s].stolen = m.stats[s].stolen.saturating_add(1);
                }
            }
            SimEvent::Knockout { artificer, .. } => {
                let _ = take_hp(&mut m.artificer_hp, artificer);
                let crushed = m.last_cast.take(artificer);
                if let Some(v) = seat_of(artificer) {
                    m.stats[v].out_at.get_or_insert(tick);
                    if let Some(caster) = crushed {
                        // Dropping it on yourself is nobody's knockout, whoever hit you before.
                        if let Some(c) = caster.filter(|&c| credited_opponent(&m.teams, c, v)) {
                            m.knocked_out(artificer, c);
                        }
                        continue;
                    }
                    let bit = 1u16.checked_shl(u32::from(artificer.0)).unwrap_or(0);
                    if m.weather_fatal & bit != 0 {
                        m.weather_fatal &= !bit;
                        m.stats[v].last_by = None;
                        continue;
                    }
                    let active = m
                        .turn_seat
                        .or(fallback_active_seat)
                        .filter(|&b| b < m.stats.len());
                    let killer = m.stats[v]
                        .last_by
                        .filter(|&b| b < m.stats.len() && credited_opponent(&m.teams, b, v))
                        .or_else(|| active.filter(|&a| credited_opponent(&m.teams, a, v)));
                    if let Some(by) = killer {
                        m.knocked_out(artificer, by);
                    }
                }
            }
            SimEvent::RingOut { artificer, .. } => {
                let lost = take_hp(&mut m.artificer_hp, artificer);
                let crushed = m.last_cast.take(artificer);
                if let Some(v) = seat_of(artificer) {
                    m.stats[v].out_at.get_or_insert(tick);
                    if let Some(caster) = crushed {
                        // The piece had finished them before they fell out.
                        if let Some(c) = caster.filter(|&c| credited_opponent(&m.teams, c, v)) {
                            m.knocked_out(artificer, c);
                        }
                        continue;
                    }
                    let bit = 1u16.checked_shl(u32::from(artificer.0)).unwrap_or(0);
                    if m.weather_fatal & bit != 0 || m.finale && !m.turn_cast {
                        m.weather_fatal &= !bit;
                        m.stats[v].last_by = None;
                        continue;
                    }
                    let active = m
                        .turn_seat
                        .or(fallback_active_seat)
                        .filter(|&b| b < m.stats.len());
                    let killer = active
                        .filter(|&a| credited_opponent(&m.teams, a, v))
                        .or_else(|| {
                            m.stats[v]
                                .last_by
                                .filter(|&b| b < m.stats.len() && credited_opponent(&m.teams, b, v))
                        });
                    if let Some(by) = killer {
                        m.stats[by].env += u32::from(lost);
                        m.knocked_out(artificer, by);
                    } else if lost > 0 {
                        m.stats[v].self_dmg += u32::from(lost);
                    }
                }
            }
            _ => {}
        }
    }
    flags
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RowStats {
    dealt: u32,
    env: u32,
    self_dmg: u32,
    kos: u8,
    /// Gave up or left the room: out for good, whatever lives are left.
    left: bool,
    /// Lives taken from a leader ([`SimEvent::LifeTaken`]).
    stolen: u8,
    out_at: Option<u32>,
    /// The seat that last damaged this one (`SimEvent::Damage::by`), credited with its KO.
    last_by: Option<usize>,
    /// The last cast.
    cast_at: Option<u32>,
}

fn entropy() -> Box<dyn FnMut() -> [u8; 16]> {
    static START: OnceLock<Instant> = OnceLock::new();
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let start = *START.get_or_init(Instant::now);
    let mut n: u64 = COUNTER
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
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

/// A number nobody can guess, for choices outside the sim.
fn luck() -> u64 {
    #[cfg(target_arch = "wasm32")]
    {
        let b = crate::p2p_link::crypto_entropy()();
        u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::hash::{BuildHasher, Hasher};
        std::hash::RandomState::new().build_hasher().finish()
    }
}

/// Which of `n` starter books a new bot brings: one that no other bot in the room holds and that
/// was not the last one given out, as long as there are enough.
fn bot_book(n: usize, held: &[usize], last: Option<usize>, luck: u64) -> usize {
    let free = |k: &usize| !held.contains(k);
    let mut choice: Vec<usize> = (0..n).filter(|k| free(k) && Some(*k) != last).collect();
    if choice.is_empty() {
        choice = (0..n).filter(free).collect();
    }
    if choice.is_empty() {
        choice = (0..n).collect();
    }
    choice[(luck % choice.len().max(1) as u64) as usize]
}

/// Bots bring the starter book of their seat number instead of a random one (`?bot_books=fixed`),
/// so that a walk or a benchmark meets the same rival every time.
pub fn fix_bot_books() {
    BOT_BOOKS_FIXED.set(true);
}

fn splitmix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
thread_local! {
    /// The emulated network's clock and what it started at: pings and timeouts run on it too.
    static EMULATED_CLOCK: RefCell<Option<(u64, Rc<std::cell::Cell<u64>>)>> =
        const { RefCell::new(None) };
}

/// Whether an emulated network drives the clock: no time passes on it within a frame, so that a
/// busy machine cannot change a measurement.
fn emulated_clock() -> bool {
    #[cfg(test)]
    return EMULATED_CLOCK.with_borrow(Option::is_some);
    #[cfg(not(test))]
    false
}

/// Milliseconds on the wall clock (remote sessions: pings, liveness and reconnect backoff run
/// in real time even when a walker drives the UI clock by hand).
pub(crate) fn wall_ms() -> u64 {
    #[cfg(test)]
    if let Some(ms) = EMULATED_CLOCK.with_borrow(|c| c.as_ref().map(|(base, t)| base + t.get())) {
        return ms;
    }
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Solo play and online hosts share the same archived opponents. Their
/// submitted books travel via SetSpellbook so a new host can recover the
/// strategy from the resolved match, including after a migration or rejoin.
fn league_roster() -> &'static [(sim::Spellbook, agent::LeagueStrategy)] {
    if !agent::league_bots_enabled() {
        return &[];
    }
    static ROSTER: OnceLock<Vec<(sim::Spellbook, agent::LeagueStrategy)>> = OnceLock::new();
    ROSTER.get_or_init(|| agent::league_entries(&real_catalog().tables))
}

fn league_name(s: &proto::LobbySeat) -> Option<String> {
    if !matches!(s.kind, SeatKind::Bot(BotKind::Easy | BotKind::Tactical)) {
        return None;
    }
    let equipped = s.spellbook.as_ref()?;
    let rank = league_roster()
        .iter()
        .position(|(book, _)| book == equipped)?;
    Some(format!("League #{}", rank + 1))
}

impl Net {
    pub(crate) fn arena(&self) -> crate::replay::Arena {
        let record = self.recorded_start.borrow();
        record.as_ref().map_or_else(Default::default, |start| {
            crate::replay::arena(start.start.level, &start.blobs)
        })
    }

    fn new(
        link: Link,
        room: &str,
        name: &str,
        kind: TransportKind,
        connect: Box<dyn FnMut() -> AnyTransport>,
    ) -> Net {
        Self::new_with_token(link, room, name, kind, None, connect)
    }

    fn new_with_token(
        link: Link,
        room: &str,
        name: &str,
        kind: TransportKind,
        token: Option<proto::SeatToken>,
        connect: Box<dyn FnMut() -> AnyTransport>,
    ) -> Net {
        let tables = real_catalog().tables.clone();
        let init = Rc::new(RefCell::new(None));
        let recorded_start = Rc::new(RefCell::new(None));
        let mut cfg = SessionConfig::new(
            RoomCode(room.into()),
            name,
            Role::Player,
            sim::sim_id(tables.content_hash),
            kind,
        );
        cfg.token = token;
        let session = Session::new(
            cfg,
            connect,
            Factory {
                tables: tables.clone(),
                init: Rc::clone(&init),
                recorded_start: Rc::clone(&recorded_start),
            },
        );
        Net {
            link,
            transport_kind: kind,
            session,
            saved_skin: SavedSkin::default(),
            skins: Vec::new(),
            events: Vec::new(),
            watch_error: None,
            asked_books: Vec::new(),
            reconnects: 0,
            last_playing_ms: 0,
            live_stepped_at: None,
            live_sync: live::LiveSync::default(),
            input_echo: live::InputEcho::default(),
            pick_answers: Default::default(),
            idle_drop: live::IdleDrop::default(),
            own_input: predict::OwnInput::default(),
            own_body: predict::OwnBody::default(),
            init,
            recorded_start,
            tables,
            now: 0,
            sub_ms: 0,
            m: None,
            sandbox: None,
            replaying_history: false,
            held: Default::default(),
            recent_casts: VecDeque::new(),
            cast_seq: 0,
            records: Vec::new(),
            generation: 0,
            paused: false,
            callout: None,
            callout_ms: 0,
            max_tick_ns: 0,
            custom_levels: Vec::new(),
            stepped_at: 0,
            #[cfg(test)]
            think_pieces: u32::MAX,
        }
    }

    /// Opens a real-time local Trial Lab sandbox (`MatchMode::Sandbox`) running directly on `Sim`
    /// with cooldowns OFF by default, instant respawn on death, and an initial target dummy.
    fn open_sandbox(start: &sim::MatchStart, blobs: &[Vec<u8>], name: &str) -> Result<Net, String> {
        let tables = real_catalog().tables.clone();
        let level_blob = crate::hub::sluice::level()
            .to_blob()
            .map_err(|e| format!("Practice level: {e:?}"))?;
        let level_hash = BlobHash::of(&level_blob);
        let mut resolved_start = start.clone();
        resolved_start.config.mode = MatchMode::Sandbox;
        resolved_start.level = level_hash;
        if resolved_start.seats.is_empty() {
            resolved_start.seats.push(sim::SeatStart {
                team: sim::TeamId(0),
                artificers: 1,
                spellbook: tables.default_spellbook.clone(),
                tombstone: sim::TombstoneMask::SOLID,
                skin: None,
            });
        }
        let mut map = content::Blobs::new();
        map.insert(level_hash, level_blob);
        for b in blobs {
            map.insert(BlobHash::of(b), b.clone());
        }
        let init = content::resolve(&resolved_start, &map, &tables)
            .map_err(|e| format!("sandbox resolve: {e:?}"))?;
        let sim = Self::build_sandbox_sim(&tables, &init, true, false)?;
        let dummy_connect = Box::new(|| {
            let (mut a, _b) = Loopback::pair();
            net::Transport::close(&mut a);
            AnyTransport(Box::new(a))
        });
        let mut net = Net::new(
            Link::Sandbox,
            "SANDBOX",
            name,
            TransportKind::Local,
            dummy_connect,
        );
        net.generation = next_generation();
        net.m = Some(Match {
            info: MatchInfo::from_init(&init),
            names: vec![name.to_owned()],
            kinds: vec![SeatKind::Human],
            local: vec![SeatId(0)],
            ctls: vec![Controller::new(SeatId(0))],
            bots: vec![None],
            mind: None,
            llm: vec![None],
            pending: None,
            pass: None,
            log: EventLog::for_match(&tables, &init),
            cursors: vec![0],
            calamity: None,
            over_sent: false,
            leaving_concede: None,
            offered_watch: false,
            told_gave_up: false,
            sudden_death_told: false,
            live_bots: vec![None],
            live_units: 0,
            live_buffer: live::LiveBuffer::default(),
            live_controls: Default::default(),
        });
        net.sandbox = Some(SandboxRuntime {
            name: name.to_owned(),
            shared: practice::Shared::default(),
            init,
            sim,
            no_cooldowns: true,
            paint_mat: sim::MatId(2),
            queue: VecDeque::new(),
            respawn_ms: None,
            cooldown_reset_ms: None,
            dummy_seq: 0,
            paint_ops: 0,
        });
        Ok(net)
    }

    fn build_sandbox_sim(
        tables: &Arc<Tables>,
        init: &MatchInit,
        no_cooldowns: bool,
        walk: bool,
    ) -> Result<Sim, String> {
        let mut sim = Sim::new(tables.clone(), init).map_err(|e| format!("Sim::new: {e:?}"))?;
        let mut ev = Vec::new();
        sim.tick(
            TickInput {
                act: Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(no_cooldowns))),
                ..TickInput::default()
            },
            &mut ev,
        );
        if walk {
            sim.tick(
                TickInput {
                    act: Some(Act::Sandbox(sim::SandboxOp::WalkDummies(true))),
                    ..TickInput::default()
                },
                &mut ev,
            );
        }
        if let Some(&(dx, dy)) = init.level.spawns.get(1) {
            ev.clear();
            sim.tick(
                TickInput {
                    act: Some(Act::Sandbox(sim::SandboxOp::SpawnDummy { x: dx, y: dy })),
                    ..TickInput::default()
                },
                &mut ev,
            );
        }
        Ok(sim)
    }

    fn reset_sandbox_sim(&mut self, callout: Option<&str>, respawn: bool) {
        let Some(sb) = &mut self.sandbox else {
            return;
        };
        // A knockout keeps the tools the player chose. Reset Terrain starts fresh.
        let walk = respawn && sb.sim.walking_dummies();
        if let Ok(fresh) = Self::build_sandbox_sim(&self.tables, &sb.init, sb.no_cooldowns, walk) {
            sb.sim = fresh;
            sb.queue.clear();
            sb.respawn_ms = None;
            sb.cooldown_reset_ms = None;
            sb.dummy_seq = 0;
            self.records.clear();
            self.generation = next_generation();
            if let Some(msg) = callout {
                self.show_callout(msg, 900);
            }
        }
    }

    fn sandbox_op(&mut self, op: UiSandboxOp) {
        match op {
            UiSandboxOp::NoCooldowns(on) => {
                if let Some(sb) = &mut self.sandbox {
                    sb.no_cooldowns = on;
                    sb.cooldown_reset_ms = None;
                    if let Some(session) = sb.shared.world.session_mut().filter(|s| s.is_ready()) {
                        session.set_no_cooldowns(on);
                    } else {
                        sb.queue
                            .push_back(Act::Sandbox(sim::SandboxOp::NoCooldowns(on)));
                    }
                }
            }
            UiSandboxOp::PaintMaterial(mat) => {
                if let Some(sb) = &mut self.sandbox {
                    sb.paint_mat = mat;
                }
            }
            UiSandboxOp::WalkDummies(on) => {
                if let Some(sb) = &mut self.sandbox {
                    sb.queue
                        .push_back(Act::Sandbox(sim::SandboxOp::WalkDummies(on)));
                }
            }
            UiSandboxOp::SpawnDummy => {
                if let Some(sb) = &mut self.sandbox {
                    let (w, h) = sb.live_sim().size();
                    let seq = sb.dummy_seq;
                    sb.dummy_seq = sb.dummy_seq.wrapping_add(1);
                    let (bx, by) = sb.spawn(seq).unwrap_or((w / 2, h / 2));
                    let jitter: i32 = match seq % 3 {
                        0 => 0,
                        1 => -18,
                        _ => 18,
                    };
                    let x =
                        (i32::from(bx) + jitter).clamp(16, i32::from(w.saturating_sub(16))) as u16;
                    let y = by.min(h.saturating_sub(16));
                    sb.queue
                        .push_back(Act::Sandbox(sim::SandboxOp::SpawnDummy { x, y }));
                }
            }
            UiSandboxOp::Reset => {
                if let Some(world) = self
                    .sandbox
                    .as_mut()
                    .and_then(|s| s.shared.world.session_mut())
                    .filter(|s| s.is_ready())
                {
                    let sent = world.reset();
                    self.show_callout(
                        if sent {
                            "Requested arena reset"
                        } else {
                            "Wait before resetting"
                        },
                        1000,
                    );
                } else {
                    self.reset_sandbox_sim(Some("Terrain Reset"), false);
                }
            }
        }
    }

    fn paint_world(&mut self, cells: &[PaintedCell]) {
        let Some(sb) = &mut self.sandbox else {
            return;
        };
        if cells.is_empty() {
            return;
        }
        let (w, h) = sb.live_sim().size();
        let pts: Vec<_> = (cells.iter().map(|c| (c.x, c.y)))
            .filter(|&(x, y)| x < w && y < h)
            .collect();
        for act in paint_strokes(&pts, sb.paint_mat) {
            if !(sb.queue.back_mut()).is_some_and(|last| join_paint(last, &act)) {
                sb.queue.push_back(act);
            }
        }
    }

    fn record_casts(&mut self, tick: u32, ev: &[SimEvent], shown: bool) {
        let shown = shown && self.records.len() < MAX_RECORDS;
        for e in ev {
            let rec = match *e {
                SimEvent::Cast {
                    artificer,
                    slot,
                    aim,
                    power,
                } => Some(CastRecord {
                    shown,
                    tick,
                    artificer,
                    is_swift: false,
                    slot,
                    aim,
                    power,
                }),
                SimEvent::SwiftCast { artificer, utility } => Some(CastRecord {
                    shown,
                    tick,
                    artificer,
                    is_swift: true,
                    slot: utility,
                    aim: 0,
                    power: 100,
                }),
                _ => None,
            };
            if let Some(r) = rec {
                self.cast_seq = self.cast_seq.saturating_add(1);
                if self.recent_casts.len() >= MAX_RECENT_CASTS {
                    self.recent_casts.pop_front();
                }
                self.recent_casts.push_back(r);
            }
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
        Self::connect_with_token(code, name, None)
    }

    /// Connects to room `code` on the relay, optionally presenting a stored seat token to reclaim
    /// seats and replay the canonical log (e.g. after a page reload).
    fn connect_with_token(code: &str, name: &str, token: Option<proto::SeatToken>) -> Net {
        let code_c = code.to_owned();
        let connect = Box::new(move || with_endpoint(|e| e.connect(&code_c)));
        Net::new_with_token(
            Link::Remote,
            code,
            name,
            TransportKind::Relay,
            token,
            connect,
        )
    }

    /// Hosts a serverless WebRTC P2P room in this tab (tech §4.6), ready with the first starter
    /// level and `pagehide` / `setInterval` lifecycle hooks.
    #[cfg(target_arch = "wasm32")]
    fn open_p2p_host(name: &str, mode: MatchMode) -> Net {
        let (handle, mine) =
            crate::p2p_link::HostHandle::new(crate::p2p_link::P2P_ROOM, pump_p2p_host_from_timer);
        let mut n = Net::new(
            Link::P2pHost(handle),
            crate::p2p_link::P2P_ROOM,
            name,
            TransportKind::P2p,
            once_transport(AnyTransport(Box::new(mine))),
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
        n.fill_spellbooks();
        n.pump();
        // Welcome was already handled synchronously here; later events go to `online_tick`.
        n.events.clear();
        n
    }

    /// Joins a P2P host over an already-open WebRTC link (created only after `RtcWeb::is_open`).
    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    fn connect_p2p_guest(room: &str, name: &str, link: AnyTransport) -> Net {
        Net::new(
            Link::Remote,
            room,
            name,
            TransportKind::P2p,
            once_transport(link),
        )
    }

    /// Closes all guest links immediately on a P2P host (before dropping the room).
    fn shutdown_host(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if let Link::P2pHost(h) = &mut self.link {
            h.shutdown();
        }
    }

    /// Online multiplayer room (relay, P2P host, or P2P guest): runs on wall clock, never pauses
    /// on modal open, and uses asynchronous lobby ops.
    pub fn is_remote(&self) -> bool {
        !matches!(self.link, Link::Local { .. } | Link::Sandbox)
    }

    /// How this room is set up, for the feedback form.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn room_config(&self) -> Option<sim::MatchConfig> {
        self.session.lobby().map(|l| l.config.clone())
    }

    /// Only this tab runs the match, so it holds still behind a panel or the feedback form.
    /// Everyone else's match goes on, and so does a Practice room shared with friends.
    pub(crate) fn pauses_here(&self) -> bool {
        !self.is_remote()
            && !self
                .sandbox
                .as_ref()
                .is_some_and(|s| s.shared.world.active())
    }

    /// The room runs on the wall clock (the relay, or a P2P host in this tab), so input sent
    /// between rendered frames reaches it sooner (`early_input.rs`). A local room's clock
    /// only moves with frames.
    fn early_link(&self) -> bool {
        self.is_remote()
    }

    /// The session's clock: the UI clock for a local room (deterministic tests), the wall clock
    /// for online rooms (relay and P2P).
    fn clock(&self) -> u64 {
        match self.link {
            Link::Local { .. } | Link::Sandbox => self.now,
            _ => wall_ms(),
        }
    }

    /// One round trip between our session and the room (for a remote room: read what has
    /// arrived and send what is queued).
    fn pump(&mut self) {
        if matches!(self.link, Link::Sandbox) {
            return;
        }
        let now = self.clock();
        self.session.flush();
        match &mut self.link {
            Link::Local { host, pending } => {
                for t in pending.borrow_mut().drain(..) {
                    let _ = host.accept(t);
                }
                host.pump(now);
            }
            Link::Sandbox => return,
            #[cfg(target_arch = "wasm32")]
            Link::P2pHost(h) => {
                h.pump(now);
            }
            Link::Remote => {}
        }
        self.session.pump(now);
        #[cfg(target_arch = "wasm32")]
        if let Link::P2pHost(h) = &mut self.link {
            // Answer our own Loopback messages in the same frame.
            h.pump(now);
        }
        for e in self.session.drain_events() {
            match &e {
                SessionEvent::WatchChallenge(nonce) => {
                    if let Link::Remote = self.link {
                        crate::party::challenge(self.session.watch_room().clone(), *nonce);
                    }
                    continue;
                }
                SessionEvent::Error(ErrorCode::CannotWatch) if !self.session.watching() => {
                    crate::party::ticket_refused(self.session.watch_room());
                    continue;
                }
                SessionEvent::WatchTicket(ticket) => {
                    crate::party::watch_ticket(self.session.watch_room().clone(), ticket.clone());
                    continue;
                }
                SessionEvent::Failed(f) => bevy::log::warn!("session failed: {f:?}"),
                SessionEvent::Reconnected => {
                    self.reconnects += 1;
                    // Treat a short interruption just like a frozen frame. Do
                    // not forget an ongoing history replay if its link blips.
                    if now.saturating_sub(self.last_playing_ms) > catch_up::FREEZE_MS {
                        self.replaying_history = self.session.lockstep().is_some_and(|ls| {
                            ls.next_seq() < self.session.welcome_log_end() || !ls.caught_up()
                        });
                        self.held = Default::default();
                        self.callout = None;
                        self.callout_ms = 0;
                    }
                    self.own_input.restart();
                    // Keep an unanswered human choice through the reconnect.
                    // The hands-off drop has its own retry timer.
                    self.idle_drop.pick_lost();
                    if let Some(m) = self.m.as_mut() {
                        m.live_controls.fill(live::SentControls::default());
                    }
                }
                SessionEvent::Lobby(_)
                | SessionEvent::BlobReady(_)
                | SessionEvent::Ephemeral { .. } => continue,
                _ => {}
            }
            if self.events.len() < MAX_EVENTS {
                self.events.push(e);
            }
        }
        if *self.session.state() == SessionState::Playing {
            self.last_playing_ms = self.session.last_heard_ms();
        }
        if self.is_remote() {
            self.fill_spellbooks();
        }
        self.sync_ownership();
    }

    /// Reconciles `Match` ownership (`m.local`, `m.bots`, `m.ctls`) with the session's live
    /// `owned_seats()` and `owned_bots()` after mid-match `LobbyState` updates (e.g., Relay
    /// admin/bot migration on Host forfeit or disconnect, Q5-1).
    fn sync_ownership(&mut self) {
        if self.m.is_none() {
            return;
        }
        let local = self.session.owned_seats();
        let owned_bots = if matches!(
            self.session.state(),
            SessionState::Ended | SessionState::Failed(_)
        ) {
            Vec::new()
        } else {
            self.session.owned_bots()
        };
        let Some(m) = &mut self.m else {
            return;
        };
        if m.local != local {
            m.live_controls.fill(live::SentControls::default());
            m.local = local;
            self.own_input.restart();
        }
        for (i, slot) in m.bots.iter_mut().enumerate() {
            let seat = SeatId(i as u8); // ≤ MAX_SEATS
            let kind = owned_bots
                .iter()
                .find_map(|&(s, k)| (s == seat).then_some(k))
                .and_then(agent_bot_kind);
            match kind {
                Some(ak) => {
                    if slot.is_none() {
                        *slot = Some(Bot::new(ak, seat));
                        if let Some(ctl) = m.ctls.get_mut(i) {
                            *ctl = Controller::new(seat);
                        }
                    }
                }
                None => {
                    *slot = None;
                }
            }
        }
        // Live Trial bots follow the same ownership, including after a host migration.
        if m.info.config.mode == MatchMode::Live {
            for (i, slot) in m.live_bots.iter_mut().enumerate() {
                let seat = SeatId(i as u8); // ≤ MAX_SEATS
                match owned_bots
                    .iter()
                    .find_map(|&(s, k)| (s == seat).then_some(k))
                    .and_then(agent_bot_kind)
                {
                    Some(kind) if slot.is_none() => *slot = Some(agent::LiveBot::new(kind, seat)),
                    Some(_) => {}
                    None => *slot = None,
                }
            }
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
        let Some(l) = self.session.lobby().filter(|l| !l.started).cloned() else {
            return;
        };
        let catalog = real_catalog();
        let presets = &catalog.presets;
        if presets.is_empty() || self.me().is_none() {
            return;
        }
        let remote = self.is_remote();
        self.asked_books.retain(|s| {
            l.seats
                .get(usize::from(s.0))
                .is_some_and(|x| x.spellbook.is_none())
        });
        let mut sent = false;
        let mut podium = league_roster().iter().cycle();
        // The starter books that bots in this room hold already.
        let mut held: Vec<usize> = (l.seats.iter())
            .filter(|s| matches!(s.kind, SeatKind::Bot(_)))
            .filter_map(|s| presets.iter().position(|b| Some(b) == s.spellbook.as_ref()))
            .collect();
        for (i, s) in l.seats.iter().enumerate() {
            let seat = SeatId(i as u8); // ≤ MAX_SEATS
            let entry = match s.kind {
                SeatKind::Bot(BotKind::Easy | BotKind::Tactical) => podium.next(),
                _ => None,
            };
            if s.spellbook.is_none() && s.owner == self.me() && !self.asked_books.contains(&seat) {
                let book = match (entry, s.kind) {
                    (Some((book, _)), _) => book,
                    (None, SeatKind::Bot(_)) if !BOT_BOOKS_FIXED.get() => {
                        let k = bot_book(presets.len(), &held, LAST_BOT_BOOK.get(), luck());
                        LAST_BOT_BOOK.set(Some(k));
                        held.push(k);
                        &presets[k]
                    }
                    // Another player on this device starts with the book that is equipped here.
                    (None, SeatKind::Human) => (l.seats.iter())
                        .filter(|o| o.kind == SeatKind::Human && o.owner == s.owner)
                        .find_map(|o| o.spellbook.as_ref())
                        .unwrap_or(&presets[i % presets.len()]),
                    _ => &presets[i % presets.len()],
                }
                .clone();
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

    fn level_blob(&self, doc_hash: BlobHash) -> Option<&[u8]> {
        level_table()
            .iter()
            .find(|(d, _)| *d == doc_hash)
            .map(|(_, b)| b.as_slice())
            .or_else(|| {
                self.custom_levels
                    .iter()
                    .find(|l| l.doc == doc_hash)
                    .map(|l| l.blob.as_ref())
            })
    }

    /// A host's announcement is a hash of a blob, never a direct index
    /// into the guest's private map documents. Treat it as pending until
    /// known locally by its wire hash or matched by a verified upload.
    fn model_level_hash(&self, wire: BlobHash) -> Option<BlobHash> {
        starter_doc_hash(wire).or_else(|| {
            self.custom_levels
                .iter()
                .find(|l| l.wire == wire)
                .map(|l| l.doc)
        })
    }

    fn lobby_for_model(
        &self,
        received: Option<&(BlobHash, BlobHash, LevelDoc)>,
    ) -> Option<LobbyState> {
        let mut l = self.session.lobby()?.clone();
        for seat in &mut l.seats {
            if let Some(name) = league_name(seat) {
                seat.name = name;
            }
        }
        l.level = l.level.and_then(|wire| {
            self.model_level_hash(wire).or_else(|| {
                received
                    .filter(|(raw, ..)| *raw == wire)
                    .map(|(_, doc, _)| *doc)
            })
        });
        Some(l)
    }

    /// Equip the primary human on a fresh join. Never overwrite a reclaimed seat or give
    /// its artwork to extra hot-seat players or bots owned by the same connection.
    fn equip_saved_skin(&mut self) {
        let Some(me) = self.me() else { return };
        let Some(lobby) = self.session.lobby().filter(|l| !l.started) else {
            return;
        };
        let Some((i, seat)) = lobby
            .seats
            .iter()
            .enumerate()
            .find(|(_, s)| s.owner == Some(me) && s.kind == SeatKind::Human)
        else {
            return;
        };
        if seat.skin.is_none()
            && let Some(skin) = self.saved_skin.get()
        {
            let tombstone = skin.tombstone_mask();
            self.send_skin(SeatId(i as u8), Some(skin), tombstone);
        }
    }

    fn send_skin(
        &mut self,
        seat: SeatId,
        skin: Option<content::Skin>,
        tombstone: sim::TombstoneMask,
    ) {
        // Upload before announcing the canonical hash and matching mask.
        let hash = skin
            .and_then(|artwork| shared_artwork(artwork).to_canonical().ok())
            .and_then(|bytes| self.session.upload_blob(bytes).ok());
        self.op(&LobbyOp::SetSkin {
            seat,
            skin: hash,
            tombstone,
        });
    }

    fn editor_op(&mut self, op: &LobbyOp) {
        if let LobbyOp::SetSkin {
            seat,
            skin: Some(_),
            tombstone,
        } = op
        {
            self.send_skin(*seat, self.saved_skin.get(), *tombstone);
        } else {
            self.op(op);
        }
    }

    fn op(&mut self, op: &LobbyOp) {
        let op = match op {
            LobbyOp::SetLevel(doc) => {
                match self.level_blob(*doc).map(<[u8]>::to_vec) {
                    // Re-selecting the current level would reset its acks, and the session
                    // acknowledges a hash only once (net backlog).
                    Some(blob)
                        if self.session.lobby().and_then(|l| l.level)
                            == Some(BlobHash::of(&blob)) => {}
                    Some(blob) => {
                        let _ = self.session.set_level(blob);
                        if !self.is_remote() {
                            self.pump_level();
                        } else {
                            self.session.flush();
                        }
                    }
                    None => {
                        bevy::log::warn!("SetLevel for unknown level hash {doc:?}");
                    }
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
        self.own_input = predict::OwnInput::default();
        self.own_body = predict::OwnBody::default();
        self.skins = l
            .seats
            .iter()
            .map(|s| {
                s.skin
                    .and_then(|h| self.session.blobs().get(h))
                    .and_then(decode_skin)
            })
            .collect();
        let n = l.seats.len();
        let seats: Vec<SeatId> = (0..n).map(|i| SeatId(i as u8)).collect(); // ≤ MAX_SEATS
        let bots = l
            .seats
            .iter()
            .zip(&seats)
            .map(|(s, &id)| match s.kind {
                SeatKind::Bot(k) if local.contains(&id) => {
                    agent_bot_kind(k).map(|ak| Bot::new(ak, id))
                }
                _ => None,
            })
            .collect();
        let calamity = init.config.sudden_death.calamity;
        let live_bots = live::bots_for(&init, &l, &local);
        let names: Vec<String> = l
            .seats
            .iter()
            .map(|s| league_name(s).unwrap_or_else(|| s.name.clone()))
            .collect();
        self.m = Some(Match {
            info: MatchInfo::from_init(&init),
            names,
            kinds: l.seats.iter().map(|s| s.kind).collect(),
            local,
            ctls: seats.iter().map(|&s| Controller::new(s)).collect(),
            bots,
            mind: None,
            llm: vec![None; n],
            pending: None,
            pass: None,
            log: EventLog::for_match(&self.tables, &init),
            cursors: vec![0; n],
            calamity,
            over_sent: false,
            leaving_concede: None,
            offered_watch: false,
            told_gave_up: false,
            sudden_death_told: false,
            live_bots,
            live_units: 0,
            live_buffer: live::LiveBuffer::default(),
            live_controls: Default::default(),
        });
        self.records.clear();
        self.held = Default::default();
        self.pick_answers = live::PickAnswers::default();
        self.replaying_history = self.session.welcome_log_end() > 1;
        self.recent_casts.clear();
        self.cast_seq = 0;
        self.generation = next_generation();
        self.callout = None;
        // Somebody who only knows turns waits for theirs. Said until this device has finished one.
        let begins = self
            .sim()
            .is_some_and(|s| s.tick_count() < sim::TICKS_PER_SECOND);
        if begins
            && !self.replaying_history
            && self.is_live_match()
            && self.local_human_seat().is_some()
            && !crate::first_visit::device_knows(crate::cast_hint::LIVE_DONE_KEY)
        {
            self.show_callout(LIVE_BEGINS, 3_000);
        }
        set_human(|h| {
            h.end_turn = false;
            h.power = None;
            h.charge = None;
        });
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

    /// The local human seat this client currently speaks for: the active seat when it is one of
    /// our owned human seats (hot-seat), else our first owned human seat (`None` for spectators). One that
    /// left its Live Trial speaks only when no other is left.
    pub fn local_human_seat(&self) -> Option<SeatId> {
        if let Some(sb) = &self.sandbox {
            return if sb.shared.world.active() {
                sb.shared.world.seat()
            } else {
                Some(SeatId(0))
            };
        }
        let m = self.m.as_ref()?;
        let is_local_human = |s: SeatId| {
            m.local.contains(&s) && m.kinds.get(usize::from(s.0)) == Some(&SeatKind::Human)
        };
        // A Live Trial names its first seat as active from start to end.
        let active = self.sim().and_then(|s| s.turn().active_seat);
        active
            .filter(|&s| is_local_human(s) && !self.left_trial(s))
            .or_else(|| {
                let mut ours = m.local.iter().copied().filter(|&s| is_local_human(s));
                let first = ours.clone().next();
                ours.find(|&s| !self.left_trial(s)).or(first)
            })
    }

    /// `true` while replaying queued canonical log entries behind live (e.g. after a mid-match
    /// reload). Suppresses local match input, intermediate audio/VFX, world uploads, and the
    /// `"Your Turn"` banner/callout.
    pub fn catching_up(&self) -> bool {
        if self.sandbox.is_some() {
            return false;
        }
        if self.is_live_match() {
            if self.replaying_history {
                return true;
            }
            // A jitter buffer always holds a few ticks. Only a long backlog counts (§2.1).
            return self.session.lockstep().is_some_and(|ls| {
                let n = ls.live_buffered_ticks();
                self.session
                    .closing_trial(n, 0)
                    .map_or(n > live::CATCHING_UP_TICKS, |(_, fast)| fast)
            });
        }
        self.session
            .lockstep()
            .is_some_and(|ls| !ls.caught_up() && !ls.is_speculating())
    }

    /// The active seat is a local human's (aim arc, mouse casts). Always `false` while replaying
    /// historical catch-up ticks so local input and wand tracking stay suppressed until live.
    /// In Practice, alone or with friends, and not in a match.
    pub(crate) fn practising(&self) -> bool {
        self.sandbox.is_some()
    }
    pub(crate) fn watching(&self) -> bool {
        self.session.watching()
    }
    pub fn human_turn(&self) -> bool {
        if self.sandbox.is_some() {
            return self.local_human_seat().is_some();
        }
        if self.catching_up() {
            return false;
        }
        if self.is_live_match() {
            // Everyone acts at once: aim and cast whenever our Artificer is standing.
            let Some(seat) = self.local_human_seat() else {
                return false;
            };
            if self.left_trial(seat) {
                return false;
            }
            return self.sim().is_some_and(|s| {
                s.artificers()
                    .iter()
                    .any(|w| w.seat == Some(seat) && w.alive && w.hp > 0)
            });
        }
        self.sim()
            .and_then(|s| s.turn().active_seat)
            .is_some_and(|s| self.human_seat(s))
    }

    pub fn sim(&self) -> Option<&Sim> {
        self.sandbox
            .as_ref()
            .map(SandboxRuntime::live_sim)
            .or_else(|| self.session.lockstep().map(|l| &l.sim().world))
    }

    /// Take the dirty list only when the renderer is ready. Catch-up frames
    /// leave both the replacement flag and accumulated rectangles intact.
    pub(crate) fn sync_view(
        &mut self,
        view: &mut crate::scene::MatchView,
        seat: Option<SeatId>,
    ) -> Option<()> {
        if let Some(sb) = &mut self.sandbox {
            sb.sync(view, seat);
        } else {
            let room = self.session.lockstep_mut()?.sim_mut();
            let repaint = std::mem::take(&mut room.repaint);
            view.sync(&mut room.world, seat, repaint);
            if live::is_live_trial(&room.world)
                && let Some(t) = &mut view.turn
            {
                crate::workshop::local_turn(t, &view.artificers, seat);
            }
        }
        Some(())
    }

    /// Resolved spellbooks of the current match's seats (for spell-tip and projectile colours).
    pub fn books(&self) -> Vec<sim::Spellbook> {
        if let Some(sb) = &self.sandbox {
            if let Some(session) = sb.shared.world.session().filter(|s| s.is_ready()) {
                return session.books().to_vec();
            }
            return sb.init.seats.iter().map(|s| s.spellbook.clone()).collect();
        }
        self.init
            .borrow()
            .as_ref()
            .map(|init| init.seats.iter().map(|s| s.spellbook.clone()).collect())
            .unwrap_or_default()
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
        if self.callout_ms > 0 && self.callout.as_deref() == Some(FINAL_TIDE_ALERT) {
            return;
        }
        // Once a match: shown again at every step, it lay over the arena until the end. The later
        // steps still shake the picture (`juice.rs`).
        if text.to_ascii_lowercase().contains("sudden death")
            && let Some(m) = &mut self.m
            && std::mem::replace(&mut m.sudden_death_told, true)
        {
            return;
        }
        // Never let a routine turn banner clobber an active Sudden Death alert.
        if self.callout_ms > 0
            && text.eq_ignore_ascii_case("Your Turn!")
            && self
                .callout
                .as_deref()
                .is_some_and(|c| c.to_ascii_lowercase().contains("sudden death"))
        {
            return;
        }
        self.callout = Some(text.to_owned());
        self.callout_ms = ms;
    }

    /// Runs a turn match on behind a hidden page after `elapsed_ms` without a frame, for the sake
    /// of the bots it drives. The player's own turn waits for them to come back, as it always
    /// did. Browsers call a hidden page about once a second, thus each call catches up.
    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    fn step_hidden(&mut self, elapsed_ms: u64) {
        const CHUNK_MS: u32 = 100;
        let ours = |n: &Net| {
            !n.is_live_match()
                && n.m
                    .as_ref()
                    .is_some_and(|m| !m.over_sent && m.bots.iter().any(Option::is_some))
                && n.session
                    .lockstep()
                    .is_some_and(|l| l.local_turn().is_none_or(|seat| !n.human_seat(seat)))
        };
        for _ in 0..(elapsed_ms / u64::from(CHUNK_MS)).min(20) {
            if !ours(self) {
                break;
            }
            self.step(CHUNK_MS, &mut HumanFrame::default());
            // Nobody saw it.
            self.records.clear();
        }
    }

    fn step(&mut self, dt_ms: u32, human: &mut HumanFrame) {
        self.stepped_at = wall_ms();
        self.now += u64::from(dt_ms);
        self.callout_ms = self.callout_ms.saturating_sub(dt_ms);
        if self.callout_ms == 0 {
            self.callout = None;
        }
        if self.m.is_none() || self.m.as_ref().is_some_and(|m| m.over_sent) {
            if let Some(m) = &mut self.m {
                m.mind = None;
            }
            self.pump();
            return;
        }
        // A shared Practice keeps simulating behind an editor. The player
        // steps out, while everyone else can still move and cast.
        if self.sandbox.is_some() && self.shared_practice_step(human) {
            return;
        }
        if self.is_live_match() {
            self.step_live(dt_ms, human);
            return;
        }
        // Only a room in this tab can hold still; a remote match runs on the room's clock.
        if self.paused && self.pauses_here() {
            self.pump();
            return;
        }
        if self.sandbox.is_some() {
            self.step_sandbox(dt_ms, human);
            return;
        }
        let catchup = self.catching_up();
        self.replaying_history &= catchup;
        if catchup {
            self.callout = None;
            self.callout_ms = 0;
        }
        let ticks = if catchup {
            MAX_CATCHUP_TICKS
        } else {
            let total = self.sub_ms + dt_ms.min(1_000) * sim::TICKS_PER_SECOND;
            let ticks = (total / 1000).min(MAX_TICKS_PER_CALL);
            self.sub_ms = total % 1000;
            // A disconnected watcher must try at least one canonical step
            // before no progress can mean a missing input.
            ticks.max(u32::from(self.watch_error.is_some()))
        };
        let slice_start = catchup.then(Instant::now);
        let mut pumps = 0;
        let mut done = 0;
        while done < ticks {
            let mut ev = Vec::new();
            let Some(ls) = self.session.lockstep_mut() else {
                break;
            };
            let turn_before = ls.sim().turn().turn;
            let tick_t0 = Instant::now();
            if ls.advance(1, &mut ev) > 0 {
                let tick_ns = tick_t0.elapsed().as_nanos() as u64;
                let still_behind = catchup && !ls.caught_up() && !ls.is_speculating();
                self.max_tick_ns = self.max_tick_ns.max(tick_ns);
                done += 1;
                self.record(turn_before, ev, still_behind);
                self.replaying_history &= still_behind;
                if let Some(t0) = slice_start
                    && (!still_behind || t0.elapsed().as_millis() >= u128::from(CATCHUP_SLICE_MS))
                {
                    break;
                }
                continue;
            }
            if catchup {
                break;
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
            let tick_t0 = Instant::now();
            if ls.push_local(input, &mut ev) {
                let tick_ns = tick_t0.elapsed().as_nanos() as u64;
                self.max_tick_ns = self.max_tick_ns.max(tick_ns);
                if let Some(m) = &mut self.m {
                    m.ctls[usize::from(seat.0)].observe(&ev);
                }
                done += 1;
                self.record(turn_before, ev, false);
            } else {
                break;
            }
        }
        self.pump();
        self.think(dt_ms);
    }

    fn step_sandbox(&mut self, dt_ms: u32, human: &mut HumanFrame) {
        // Auto-respawn cleanly after a brief beat if the player's Artificer died (self-own / drown).
        let player_dead = self
            .sandbox
            .as_ref()
            .and_then(|sb| {
                sb.sim
                    .artificers()
                    .into_iter()
                    .find(|w| w.seat == Some(SeatId(0)))
            })
            .is_none_or(|w| !w.alive || w.hp == 0);
        if player_dead {
            let should_respawn = if let Some(sb) = &mut self.sandbox {
                let left = sb.respawn_ms.get_or_insert(SANDBOX_RESPAWN_MS);
                *left = left.saturating_sub(dt_ms);
                *left == 0
            } else {
                false
            };
            if should_respawn {
                self.reset_sandbox_sim(Some("Respawned!"), true);
                return;
            }
        } else if let Some(sb) = &mut self.sandbox {
            sb.respawn_ms = None;
            // When testing real cooldowns (`no_cooldowns == false`), preview the real cooldown
            // numbers then auto-refresh after `cd * SANDBOX_CD_TURN_MS` so Trial Lab never softlocks.
            if !sb.no_cooldowns {
                let max_cd = sb
                    .sim
                    .artificers()
                    .into_iter()
                    .find(|w| w.seat == Some(SeatId(0)))
                    .map_or(0, |w| {
                        w.cooldowns
                            .iter()
                            .copied()
                            .max()
                            .unwrap_or(0)
                            .max(w.swift_cooldown)
                    });
                if max_cd > 0 {
                    let target = (u32::from(max_cd) * SANDBOX_CD_TURN_MS).min(6_000);
                    let left = sb.cooldown_reset_ms.get_or_insert(target);
                    *left = left.saturating_sub(dt_ms);
                    if *left == 0 {
                        sb.cooldown_reset_ms = None;
                        sb.queue
                            .push_back(Act::Sandbox(sim::SandboxOp::NoCooldowns(true)));
                        sb.queue
                            .push_back(Act::Sandbox(sim::SandboxOp::NoCooldowns(false)));
                    }
                } else {
                    sb.cooldown_reset_ms = None;
                }
            } else {
                sb.cooldown_reset_ms = None;
            }
        }

        let total = self.sub_ms + dt_ms.min(1_000) * sim::TICKS_PER_SECOND;
        let ticks = (total / 1000).min(MAX_TICKS_PER_CALL);
        self.sub_ms = total % 1000;
        for _ in 0..ticks {
            let mut act = self
                .sandbox
                .as_mut()
                .and_then(|sb| {
                    // Nothing waits behind paint.
                    let next = sb.queue.iter().position(|a| !is_paint(a));
                    sb.queue.remove(next.unwrap_or(0))
                })
                .or_else(|| self.m.as_mut().and_then(|m| m.pending.take()));
            if act.is_none()
                && let Some((slot, stroke)) = human.stroke.take()
            {
                act = Some(Act::CastStroke { slot, stroke });
            }
            if let (Some(Act::Cast { power, .. }), Some(p)) = (&mut act, human.power.take()) {
                *power = p;
            }
            let input = TickInput {
                buttons: human.tap.tick(human.buttons),
                aim: human.aim,
                act,
            };
            let tick_t0 = Instant::now();
            let mut ev = Vec::new();
            let (stats, tick_num) = {
                let Some(sb) = &mut self.sandbox else {
                    break;
                };
                if input.act.as_ref().is_some_and(is_paint) {
                    sb.paint_ops = sb.paint_ops.saturating_add(1);
                }
                sb.sim.tick(input, &mut ev);
                (*sb.sim.stats(), sb.sim.tick_count())
            };
            let tick_ns = tick_t0.elapsed().as_nanos() as u64;
            self.max_tick_ns = self.max_tick_ns.max(tick_ns);
            self.record_casts(tick_num, &ev, true);
            if let Some(m) = &mut self.m {
                m.log.push(&self.tables, 0, &ev);
            }
            if self.records.len() < MAX_RECORDS {
                self.records.push((stats, ev));
            }
        }
    }

    /// A tap on Pass or its key. Input for a turn waits until that player's next local tick, here and in a
    /// room: a pass in the last moment would otherwise end the next turn of this device as it begins.
    pub(crate) fn pass_turn(&mut self) {
        if self.sandbox.is_some() || self.is_live_match() || !self.human_turn() {
            return;
        }
        let Some(turn) = self.sim().map(Sim::turn) else {
            return;
        };
        if !matches!(turn.phase, TurnPhase::Action | TurnPhase::Retreat) {
            return;
        }
        if let (Some(m), Some(seat)) = (&mut self.m, turn.active_seat) {
            m.pass = Some((turn.turn, seat));
        }
        if turn.phase == TurnPhase::Action {
            // Otherwise a pass and a clock that ran out looked the same.
            self.show_callout(PASSED, 1_200);
        }
    }

    fn input_for(&mut self, seat: SeatId, human: &mut HumanFrame) -> TickInput {
        let i = usize::from(seat.0);
        let turn = self.sim().map(|s| s.turn().turn);
        if self.human_seat(seat) {
            let m = self.m.as_mut().expect("checked");
            let mut act = m.pending.take();
            if act.is_none()
                && let Some((slot, stroke)) = human.stroke.take()
            {
                act = Some(Act::CastStroke { slot, stroke });
            }
            let passes = act.is_none()
                && (m.pass.take()).is_some_and(|(of, who)| who == seat && Some(of) == turn);
            if act.is_none() && (std::mem::take(&mut human.end_turn) || passes) {
                act = Some(Act::EndTurn);
            }
            if let (Some(Act::Cast { power, .. }), Some(p)) = (&mut act, human.power.take()) {
                *power = p;
            }
            return TickInput {
                buttons: human.tap.tick(human.buttons),
                aim: human.aim,
                act,
            };
        }
        // Borrow the sim (`session` and `m` are separate fields). This used to clone the whole
        // sim, cells and all (2.4 MB on a Large map), on every bot-seat tick: up to 8 clones a
        // frame in bot matches.
        let Some(sim) = self.session.lockstep_mut().map(|l| &mut l.sim_mut().world) else {
            return TickInput::default();
        };
        let m = self.m.as_mut().expect("checked");
        // Match the runner's exact tick policy, including the immediate end
        // of retreat. Human seats and explicit bridge plans retain control.
        if agent::league_bots_enabled()
            && m.bots[i].is_some()
            && m.llm[i].is_none()
            && let Some(book) = m.info.book(seat)
            && let Some((_, strategy)) = league_roster().iter().find(|(entry, _)| entry == book)
        {
            return strategy.input(sim, book);
        }
        let ctl = &mut m.ctls[i];
        if ctl.wants_plan(sim) {
            let plan = if m.bots[i].is_some() && m.llm[i].is_none() {
                refresh_mind(&mut m.mind, &m.bots, sim, &m.info);
                // The bot stands still until it knows, and everyone else sees it do so.
                let Some(plan) = m.mind.as_mut().and_then(|mind| mind.decide(sim)) else {
                    return TickInput::default();
                };
                plan
            } else {
                TurnPlan {
                    steps: vec![agent::Step::EndTurn],
                }
            };
            ctl.set_plan(sim, &plan);
        }
        ctl.input(sim, &m.info)
    }

    /// Lets the bots of this client think about their next turn, for a small part of a frame.
    fn think(&mut self, dt_ms: u32) {
        if agent::league_bots_enabled() || self.catching_up() {
            return;
        }
        let (Some(ls), Some(m)) = (self.session.lockstep(), self.m.as_mut()) else {
            return;
        };
        refresh_mind(&mut m.mind, &m.bots, &ls.sim().world, &m.info);
        let Some(mind) = &mut m.mind else {
            return;
        };
        #[cfg(test)]
        {
            // Tests must not depend on the speed of the machine.
            let _ = dt_ms;
            let mut left = self.think_pieces;
            mind.work(|| {
                left = left.saturating_sub(1);
                left > 0
            });
        }
        #[cfg(not(test))]
        {
            let (start, slice) = (Instant::now(), think_slice(dt_ms));
            mind.work(|| start.elapsed() < slice);
        }
    }

    fn record(&mut self, turn_before: u32, ev: Vec<SimEvent>, catching_up: bool) {
        self.read_pick_answer(&ev);
        let Some(ls) = self.session.lockstep() else {
            return;
        };
        let sim = ls.sim();
        let t = sim.turn();
        let flags = sim.flags;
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
        }
        // The simulation already updated the scorecard. Keep both logs, but
        // send no old effects to the renderer, even on the last replay tick.
        if self.replaying_history {
            self.record_casts(sim.tick_count(), &ev, false);
            return;
        }
        let (tick, mut stats) = (sim.tick_count(), *sim.stats());
        catch_up::mark_walking_tick(&mut stats, t.phase, t.ticks_in_phase);
        let calamity = self.m.as_ref().and_then(|m| m.calamity);
        let mine = flags.turn_began.is_some_and(|s| self.human_seat(s));
        let late = flags.time_up.is_some_and(|s| self.human_seat(s));
        let now = tick_callout(&flags, catching_up, calamity, mine, late);
        if let Some((text, ms)) = now {
            self.show_callout(text, ms);
        }
        if !catching_up {
            for tick in self.held.release() {
                self.show_tick(tick);
            }
            self.show_tick(catch_up::Shown {
                tick,
                stats,
                events: ev,
                callout: None,
            });
        } else {
            let later = tick_callout(&flags, false, calamity, mine, late).filter(|_| now.is_none());
            self.held.push(catch_up::Shown {
                tick,
                stats,
                events: ev,
                callout: later,
            });
        }
    }

    /// Hands one tick to the renderer, the sound and the callouts.
    fn show_tick(&mut self, tick: catch_up::Shown) {
        if let Some((text, ms)) = tick.callout {
            self.show_callout(text, ms);
        }
        self.record_casts(tick.tick, &tick.events, true);
        if self.records.len() < MAX_RECORDS {
            self.records.push((tick.stats, tick.events));
        }
    }

    fn facts(&self, human: &HumanFrame) -> Option<HudFacts> {
        let sim = self.sim()?;
        let t = self.practice_turn(sim);
        let finished = self.finished();
        let artificers = sim.artificers();
        let active = t
            .active_artificer
            .and_then(|id| artificers.iter().find(|w| w.id == id));
        let catching_up = self.catching_up();
        let human_turn = self.human_turn();
        let local_seat = self.local_human_seat();
        // QM-2: the spell dock always reflects the local seat's own cooldowns (and never stamps
        // the active opponent's cooldowns or `swift_used` onto the local player's buttons).
        // Spectators (`local_seat == None`) follow the active artificer.
        let dock_artificer = match local_seat {
            Some(seat) => active
                .filter(|w| w.seat == Some(seat))
                .or_else(|| artificers.iter().find(|w| w.seat == Some(seat) && w.alive))
                .or_else(|| artificers.iter().find(|w| w.seat == Some(seat))),
            None if self.session.watching() => None,
            None => active,
        };
        let dock_turn = local_seat.is_none() || t.active_seat == local_seat;
        let names = self.m.as_ref().map(|m| m.names.as_slice()).unwrap_or(&[]);
        let is_sandbox = self.sandbox.is_some();
        let live = (!is_sandbox)
            .then(|| live::hud_live(sim, local_seat, dock_artificer.map(|w| w.id)))
            .flatten()
            .map(|l| ui::HudLive {
                dropping_in: self.dropping_in(),
                syncing: self.live_sync.syncing()
                    || catching_up
                    || self.session.watch_backlog().is_some(),
                catch_up_percent: self.live_progress(catching_up),
                input_delay_ms: self.input_echo.delay_ms(),
                stutters_10s: self.input_echo.stutters_10s(),
                left: local_seat.is_some_and(|s| self.left_trial(s)),
                ..l
            });
        let mut facts = HudFacts {
            walking_dummies: sim.walking_dummies(),
            full_tide: sim.full_lava_tide() && !finished,
            phase: Some(t.phase),
            turn: t.turn,
            round: t.round,
            ticks_left: if finished { None } else { t.ticks_left },
            wind_pct: t.wind,
            active_seat: t.active_seat,
            active_artificer: t.active_artificer,
            artificers: artificers
                .iter()
                .map(|w| {
                    let life = self.displayed_life(sim, w);
                    HudArtificer {
                        id: w.id,
                        team: w.team,
                        hp: if w.alive { w.hp } else { 0 },
                        hover: self
                            .own_walk()
                            .filter(|(id, _)| *id == w.id)
                            .map_or(w.hover, |(_, walk)| walk.hover),
                        stain: top_stain(&w.stains),
                        danger: !catching_up && agent::world::danger(sim, w).is_some(),
                        name: w
                            .seat
                            .and_then(|s| names.get(usize::from(s.0)))
                            .cloned()
                            .unwrap_or_else(|| {
                                if is_sandbox {
                                    "Dummy".to_owned()
                                } else {
                                    String::new()
                                }
                            }),
                        seat: w.seat,
                        is_local: local_seat.is_some() && w.seat == local_seat,
                        is_active: t.active_artificer == Some(w.id),
                        lives: life.map(|l| l.lives),
                        down: life.is_some_and(|l| l.down > 0),
                        // A player who is out of the room wears no crown either.
                        leads: life.is_some_and(|l| l.lives > 0) && sim.live_leads(w.id),
                    }
                })
                .collect(),
            spell_cooldowns: dock_artificer.map_or([0; sim::SLOTS], |w| w.cooldowns),
            swift_cooldown: dock_artificer.map_or(0, |w| w.swift_cooldown),
            swift_used: dock_turn && t.swift_used && t.phase != TurnPhase::Sandbox,
            aim: (!finished
                && !catching_up
                && human_turn
                && matches!(t.phase, TurnPhase::Action | TurnPhase::Sandbox))
            .then_some(HudAim {
                angle: human.aim,
                power: human.charge.unwrap_or(0),
            }),
            callout: if catching_up {
                None
            } else {
                crate::scene::forecast(sim)
                    .map(str::to_owned)
                    .or_else(|| self.callout.clone())
            },
            catching_up,
            live,
        };
        if let Some(l) = live {
            // The dock counts whole seconds in real time.
            facts.spell_cooldowns = l.slot_ticks.map(live::whole_seconds);
            facts.swift_cooldown = live::whole_seconds(l.swift_ticks);
        }
        Some(facts)
    }

    fn post_match(&self) -> Option<PostMatchFacts> {
        let ls = self.session.lockstep()?;
        let m = self.m.as_ref()?;
        let end = ls.sim().tick_count();
        let outcome = ls.outcome();
        let names = ls.sim().casts.shown_names(&m.names);
        let mut cast_log = ls.sim().named_log(m, &names);
        ls.sim().casts.tell_steals(&mut cast_log, &names);
        let why = ls.sim().casts.why(ls.sim().tables(), &names);
        let teams = &m.info;
        let rows: Vec<PostMatchRow> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let s = ls.sim().score.stats[i];
                PostMatchRow {
                    name: name.clone(),
                    team: teams.seats.get(i).map_or(sim::TeamId(i as u8), |x| x.team), // ≤ MAX_SEATS
                    survived_ticks: s.out_at.unwrap_or(end),
                    damage_dealt: s.dealt,
                    env_damage: s.env,
                    self_damage: s.self_dmg,
                    kos: s.kos,
                    stolen: s.stolen,
                }
            })
            .collect();
        // The stricter whole-and-finished rule is new, and applies to Live Trials only — the one
        // mode whose log is compacted and whose viewers/snapshots can hold a partial recording.
        // Turn-Based is unchanged: a match that ended in a desync stays saveable as it is today.
        // For Live: offer a replay only if the page holds the whole log (a player, or a viewer
        // who followed from the Start — not a snapshot restore or a run past the file's cap) AND
        // the match reached a real result (a desync — a slow viewer cut off at the delay
        // deadline, or a mid-trial minority ejection — has no outcome and is not offered).
        let has_replay = self.recorded_start.borrow().is_some()
            && self.session.lockstep().is_some_and(|l| {
                !l.is_live()
                    || (l.outcome().is_some() && l.desync().is_none() && l.recording_complete())
            });
        let score = &ls.sim().score;
        let highlight = Some(highlight(&rows, &cast_log));
        // Keep Usurp's explanation if it has one.
        let why = why.or_else(|| {
            (score.storm_kos > 0).then(|| {
                format!(
                    "{} KO by the Storm · {} damage",
                    score.storm_kos, score.storm_damage
                )
            })
        });
        Some(PostMatchFacts {
            gave_up: false,
            why,
            outcome,
            rows,
            highlight,
            cast_log,
            has_replay,
            knockout_without_line: ls.sim().casts.misses_a_knockout(u32::MAX),
        })
    }

    fn record_completed_replay(&mut self) {
        let Some(ls) = self.session.lockstep_mut() else {
            return;
        };
        // A correction can finish a turn during Session::pump, after the last
        // renderer tick. Publish already settled hashes before copying the log.
        // Zero budget cannot tick the world or consume another input. Lockstep
        // still withholds unconfirmed, speculative hashes.
        ls.advance(0, &mut Vec::new());
        // Live Trials only: save a replay only for a match that reached a real result with the
        // whole log from the Start — a desync (no trustworthy result) or a partial recording is
        // not a whole replay. Turn-Based is unchanged (a desync match stays saveable as today).
        if ls.is_live()
            && !(ls.outcome().is_some() && ls.desync().is_none() && ls.recording_complete())
        {
            return;
        }
        let Some(m) = self.m.as_ref() else {
            return;
        };
        let Some(recorded_start) = self.recorded_start.borrow().clone() else {
            return;
        };
        let end = ls.sim().tick_count();
        let rounds = ls.sim().turn().round;
        let outcome = ls.outcome();
        let cast_log = ls.sim().cast_log(m);
        let map_title = crate::replay::builtin_level_title(recorded_start.start.level)
            .unwrap_or_else(|| "Custom Arena".into());
        // A Live / Open-Session log is compacted during play; save the full recording log so
        // the replay keeps every tick from the start, not just the resident tail.
        let log = ls.recording_log();
        let file = crate::replay::build_replay_file(
            &self.tables,
            &recorded_start,
            &log,
            ls.hash_trail(),
            &map_title,
            &m.names,
            outcome,
            end,
            rounds,
            &cast_log,
        );
        let humans = m
            .local
            .iter()
            .copied()
            .filter(|s| m.kinds.get(usize::from(s.0)) == Some(&SeatKind::Human))
            .collect();
        crate::replay::store_latest_replay(file, humans);
    }

    fn finished(&self) -> bool {
        // Keep pumping the room while a predicted finish awaits its echo.
        // Showing post-match here would also save an incomplete replay.
        self.session
            .lockstep()
            .is_some_and(|l| l.outcome().is_some() || l.desync().is_some())
    }

    /// `true` when at least two distinct teams would still be playing after `seat`
    /// concedes, so conceding `seat` will not finish the match for everyone else.
    fn match_continues_after_concede(&self, seat: SeatId) -> bool {
        let Some(sim) = self.sim() else {
            return false;
        };
        let mut first_team: Option<sim::TeamId> = None;
        for w in sim.artificers() {
            // In a Live Trial somebody who is down comes back while they have a life left.
            let playing = (self.displayed_life(sim, &w)).map_or(w.alive, |life| life.lives > 0);
            if !playing {
                continue;
            }
            if w.seat == Some(seat) || w.seat.is_some_and(|s| self.session.has_conceded(s)) {
                continue;
            }
            match first_team {
                None => first_team = Some(w.team),
                Some(t) if t != w.team => return true,
                Some(_) => {}
            }
        }
        false
    }

    /// `true` once this client has conceded out of a continuing multi-player match and the room
    /// has canonically logged the concede (or `concede_and_leave`'s bounded wait ended the
    /// session). Never triggers for 2-team-remaining forfeits so they reach `finished() == true`.
    fn should_leave_after_concede(&self) -> bool {
        let Some(m) = &self.m else {
            return false;
        };
        if m.leaving_concede.is_some() && *self.session.state() == SessionState::Ended {
            return true;
        }
        self.local_human_seat()
            .is_some_and(|s| self.session.has_conceded(s) && self.match_continues_after_concede(s))
    }

    /// Every player on this page has given up, as the log says.
    fn all_gave_up(&self) -> bool {
        let Some(m) = &self.m else {
            return false;
        };
        let mut players = (m.local.iter())
            .filter(|s| m.kinds.get(usize::from(s.0)) == Some(&SeatKind::Human))
            .peekable();
        players.peek().is_some() && players.all(|s| self.session.has_conceded(*s))
    }

    /// The stored seat is the one this page plays in, not another tab's.
    fn owns_saved_relay_seat(&self) -> bool {
        self.transport_kind == TransportKind::Relay
            && crate::seat_storage::matches_session(
                &self.session.watch_room().0,
                self.session.token(),
                self.session.watching(),
            )
    }

    /// The page noted it before it was reloaded. In a long log it stands at the end.
    fn gave_up_before(&self) -> bool {
        self.transport_kind == TransportKind::Relay
            && (self.session.token()).is_some_and(crate::seat_storage::gave_up)
    }

    /// A reloaded page still replays a match that its players gave up. The log may already hold who gave
    /// up last, so this doesn't ask whether the match goes on.
    fn returns_after_giving_up(&self) -> bool {
        self.replaying_history && self.all_gave_up()
    }

    // --- The game bridge (tech §5.6): `window.__artificers_game`.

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
        let artificer = sim
            .artificers()
            .iter()
            .find(|w| w.seat == Some(seat) && w.alive)
            .map(|w| w.id);
        if let Some(w) = artificer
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
        let t = self.practice_turn(sim);
        let m = self.m.as_ref();
        let seat = t.active_seat;
        let driver = seat.and_then(|s| {
            let m = m?;
            let i = usize::from(s.0);
            Some(if self.sandbox.is_some() {
                "human"
            } else if !m.local.contains(&s) {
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
            .and_then(|s| {
                m?.ctls
                    .get(usize::from(s.0))
                    .map(|ctl| ctl.reports().to_vec())
            })
            .unwrap_or_default();
        let level_hash = self.session.lobby().and_then(|l| l.level);
        let level_title = level_hash
            .and_then(|h| self.session.blobs().get(h))
            .and_then(|b| content::LevelData::from_blob(b).ok())
            .map(|l| l.meta.title);
        let recent_casts: Vec<Value> = self
            .recent_casts
            .iter()
            .map(|c| {
                json!({
                    "tick": c.tick,
                    "shown": c.shown,
                    "artificer": c.artificer.0,
                    "kind": if c.is_swift { "swift" } else { "cast" },
                    "slot": c.slot,
                    "aim": c.aim,
                    "power": c.power,
                })
            })
            .collect();
        let rendered_wands: Vec<Value> = RENDERED_WANDS.with(|r| {
            r.borrow()
                .iter()
                .map(|w| {
                    json!({
                        "id": w.id.0,
                        "seat": w.seat.map(|s| s.0),
                        "facing_left": w.facing_left,
                        "staff_angle_deg": (w.staff_angle_deg * 10.0).round() / 10.0,
                        "local_controlled": w.local_controlled,
                    })
                })
                .collect()
        });
        let player_alive = t
            .active_artificer
            .and_then(|id| sim.artificers().into_iter().find(|w| w.id == id))
            .is_some_and(|w| w.alive && w.hp > 0);
        let mut state = json!({
            "running": true,
            "sandbox": self.sandbox.is_some(),
            "no_cooldowns": self.sandbox.as_ref().map(|s| s.no_cooldowns),
            "paint_ops": self.sandbox.as_ref().map(|s| s.paint_ops),
            "sluice_water": self.sandbox.as_ref().map(|s| s.live_sim().cells().iter().filter(|c| c.mat == sim::MatId(15)).count()),
            "sluice_sand": self.sandbox.as_ref().map(|s| s.live_sim().cells().iter().filter(|c| c.mat == sim::MatId(9)).count()),
            "paint_mat_cells": self.sandbox.as_ref().map(|s| {
                s.live_sim().cells().iter().filter(|c| c.mat == s.paint_mat).count()
            }),
            "player_alive": player_alive,
            "tick": sim.tick_count(),
            "phase": format!("{:?}", t.phase),
            "turn": t.turn,
            "round": t.round,
            "ticks_left": t.ticks_left,
            "active_seat": seat.map(|s| s.0),
            "active_wizard": t.active_artificer.map(|w| w.0),
            "driver": driver,
            "your_seats": if self.sandbox.is_some() {
                Some(self.local_human_seat().into_iter().map(|s|s.0).collect::<Vec<_>>())
            } else { m.map(|m| m.local.iter().map(|s| s.0).collect::<Vec<_>>()) },
            "outcome": self.session.lockstep().and_then(|ls| ls.outcome()).map(|o| match o {
                Outcome::Win(team) => json!({"win": team.0}),
                Outcome::Draw => json!("draw"),
            }),
            "reports": reports,
            "cast_seq": self.cast_seq,
            "recent_casts": recent_casts,
            "rendered_wands": rendered_wands,
            // Lockstep agreement (two-tab e2e): the last confirmed turn hash and its count.
            "hash": self.session.lockstep().and_then(|l| l.hash_trail().last()).map(|h| format!("{:016x}", h.hash)),
            "hashes": self.session.lockstep().map_or(0, |l| l.hash_trail().len()),
            "state_hash": format!("{:016x}", sim.clone().state_hash()),
            "level_hash": level_hash.map(|h| format!("{:032x}", h.0)),
            "level_title": level_title,
            "transport": format!("{:?}", self.session.badge()),
            "reconnects": self.reconnects,
            "catching_up": self.catching_up(),
            // Live Trial agreement (two-tab e2e): the last 120-tick live hash and its count.
            "live": self.is_live_match(),
            "live_hash": self.session.lockstep().and_then(|l| l.live_hash_trail().last()).map(|h| format!("{}:{:016x}", h.tick, h.hash)),
            "live_hashes": self.session.lockstep().map_or(0, |l| l.live_hash_trail().len()),
            "full_tide": sim.full_lava_tide(),
            "lives": sim.artificers().iter().map(|w| self.displayed_life(sim, w).map_or(0, |l| l.lives)).collect::<Vec<_>>(),
            "respawn": self.bridge_respawn(),
            "predict": self.bridge_predict(),
        });
        // Beside the macro, which is at its size limit.
        state["storm_ticks"] = json!(sim.storm_ticks());
        state["map"] = json!([sim.size().0, sim.size().1]);
        state["cast_hint"] = json!(crate::cast_hint::said().map(
            |(text, r)| json!({"text": text, "box": [r.min.x, r.min.y, r.width(), r.height()]})
        ));
        // Bot seats this page drives, which `your_seats` lists too.
        state["bot_seats"] = json!(
            self.session
                .owned_bots()
                .iter()
                .map(|(s, _)| s.0)
                .collect::<Vec<_>>()
        );
        state["view"] = crate::respawn_pick::pick_view().map_or(
            Value::Null,
            |(c, ppc, v)| json!({"center": [c.x, c.y], "ppc": ppc, "size": [v.x, v.y]}),
        );
        state
    }
}

/// A player-facing reason for a match the client could not build (`Factory::build`).
fn build_failure_reason(e: &str) -> &'static str {
    if e.contains("BadSeats") || e.contains("BadSpawns") {
        "this map does not fit every player. Pick a map with more spawn points"
    } else {
        "a map or spellbook file failed to load"
    }
}

fn agent_bot_kind(k: BotKind) -> Option<agent::BotKind> {
    match k {
        BotKind::Easy => Some(agent::BotKind::Easy),
        BotKind::Tactical => Some(agent::BotKind::Tactical),
        BotKind::LlmHarness => None,
    }
}

/// A finished lobby as the rematch screen shows it: not started, humans unready.
fn rematch_lobby(mut l: LobbyState, storm_offered: bool) -> LobbyState {
    l.started = false;
    l.config.sudden_death.calamity =
        proto::fallback_calamity(l.config.sudden_death.calamity, storm_offered);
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

/// One `window.__artificers_game` call (tech §5.6).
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

/// Rooms: real local, relay, and P2P rooms in [`Mode::Real`], the scripted stub otherwise.
#[derive(Clone, Debug)]
pub struct ClientRooms {
    pub(crate) saved_skin: SavedSkin,
    pub mode: Mode,
    pub stub: LoopbackRooms,
    /// The current room is a real one (local, relay, or P2P) in [`NET`].
    local: bool,
    /// The current room is online (relay or P2P): where its handshake is.
    online: Option<OnlineRoom>,
    /// Relay room code currently joining, rejoining, or active (for idempotent join guards).
    online_room: Option<String>,
    /// The lobby as last handed to the model.
    lobby: Option<LobbyState>,
    /// Replays a finished room's seats into a fresh one before the next lobby action.
    rematch: Option<(String, LobbyState)>,
    /// Keep `localStorage` seat token across the `LeaveRoom` effect triggered after another tab
    /// displaced this one, so the surviving tab does not lose its stored token.
    preserve_storage: bool,
    /// The server refused this page for its version. Whatever it tries until the reload, on its own or with
    /// the party, is refused too and must not cost the stored seat.
    outdated: bool,
    name: String,
    /// Cached custom levels (`doc_hash` → canonical `LevelBlob`) for uploads and local rematches.
    custom_levels: Vec<CustomLevel>,
    /// The current custom level already received for this lobby. Kept
    /// locally for the guest preview only, never added to the player's maps.
    received_level: Option<(BlobHash, BlobHash, LevelDoc)>,
    /// Failed checks on complete, immutable blobs in this room. Missing
    /// bytes are never cached since the upload can finish on a later poll.
    rejected_levels: VecDeque<BlobHash>,
}

/// Which online transport backs an [`OnlineRoom`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OnlineKind {
    Relay,
    #[cfg(target_arch = "wasm32")]
    P2pHost,
    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    P2pGuest,
}

impl OnlineKind {
    fn is_p2p(self) -> bool {
        !matches!(self, OnlineKind::Relay)
    }
}

/// An online room's progress (tech §4.5, §4.6): create, connect and `Welcome`.
#[derive(Clone, Debug)]
struct OnlineRoom {
    kind: OnlineKind,
    phase: OnlinePhase,
    /// The transport badge last sent to the model.
    shown: Option<TransportState>,
    /// A lobby request is in flight since this wall-clock ms (walkers wait for the answer).
    waiting_since: Option<u64>,
    /// When the lobby last changed (wall-clock ms).
    last_change: u64,
    /// LLM Harness Slot claim tokens last sent to the model (admin only).
    tokens: Vec<(SeatId, String)>,
    /// The match ended: the room's later lobby states no longer reach the model (no rematch on
    /// online rooms yet, F1 backlog 3).
    over: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OnlinePhase {
    /// Waiting for the relay to make a room.
    Creating {
        mode: MatchMode,
    },
    /// Connecting to it; `create` is set when we made the room (we then pick its level and
    /// mode once welcomed).
    Joining {
        create: Option<MatchMode>,
    },
    /// Silent auto-rejoin from a stored `localStorage` seat token on page load; on refusal,
    /// clears storage and stays on the title screen without popping a join error modal.
    Rejoining,
    InRoom,
}

/// How long a sent lobby request keeps [`RoomService::busy`] true without an answer.
const RELAY_ANSWER_MS: u64 = 3_000;
/// The room has answered once the lobby changed after the request and then stayed quiet this
/// long (requests are not acknowledged one by one, and a change may answer an earlier one).
const RELAY_QUIET_MS: u64 = 250;

fn transport_state(kind: OnlineKind, rtt: Option<u64>) -> TransportState {
    // `u16::MAX` means no pong has measured RTT yet; the UI renders it as `—`.
    let rtt_ms = rtt.map_or(u16::MAX, |r| r.min(u64::from(u16::MAX - 1)) as u16);
    if kind.is_p2p() {
        TransportState::P2p { rtt_ms }
    } else {
        TransportState::Relay { rtt_ms }
    }
}

impl ClientRooms {
    pub fn new(mode: Mode, level: BlobHash) -> ClientRooms {
        ClientRooms {
            saved_skin: SavedSkin::default(),
            mode,
            stub: LoopbackRooms::new(level),
            local: false,
            online: None,
            online_room: None,
            lobby: None,
            rematch: None,
            preserve_storage: false,
            outdated: false,
            name: String::new(),
            custom_levels: Vec::new(),
            received_level: None,
            rejected_levels: VecDeque::new(),
        }
    }

    fn clear_received_levels(&mut self) {
        self.received_level = None;
        self.rejected_levels.clear();
    }

    fn install_net(&mut self, mut net: Net) {
        self.clear_received_levels();
        net.custom_levels = self.custom_levels.clone();
        net.saved_skin = self.saved_skin.clone();
        // Local and P2P hosts have already received Welcome.
        net.equip_saved_skin();
        NET.with(|n| *n.borrow_mut() = Some(net));
    }

    /// An accepted custom map can arrive after the lobby's level hash.
    /// Associate it with the hash the UI sees. Never match a map by name.
    pub(crate) fn received_level(&self) -> Option<(BlobHash, &LevelDoc)> {
        self.received_level
            .as_ref()
            .map(|(_, ui_hash, doc)| (*ui_hash, doc))
    }

    fn level_name_action(&mut self) -> Option<UiAction> {
        with_net(|n| {
            let selected = n.session.lobby().and_then(|lobby| lobby.level);
            if self
                .received_level
                .as_ref()
                .is_some_and(|(raw, ..)| Some(*raw) != selected)
            {
                // Drop the old picture even if the next blob hasn't arrived.
                self.received_level = None;
            }
            let raw = selected?;
            if self.received_level.is_some()
                || self.rejected_levels.contains(&raw)
                || starter_doc_hash(raw).is_some()
            {
                return None;
            }
            let bytes = n.session.blobs().get(raw)?;
            let Some(doc) = verified_level_doc(raw, bytes, &n.tables) else {
                if self.rejected_levels.len() >= MAX_CUSTOM_LEVELS {
                    self.rejected_levels.pop_front();
                }
                self.rejected_levels.push_back(raw);
                return None;
            };
            let hash = n
                .model_level_hash(raw)
                .unwrap_or_else(|| BlobHash::of(&doc.to_bytes()));
            let name = doc.name.clone();
            self.received_level = Some((raw, hash, doc));
            Some(UiAction::LevelName { hash, name })
        })
        .flatten()
    }

    fn changed(&mut self) -> Vec<UiAction> {
        let announced = self.level_name_action();
        let now = with_net(|n| n.lobby_for_model(self.received_level.as_ref())).flatten();
        let mut out = Vec::new();
        if now != self.lobby {
            if let Some(l) = &now {
                out.push(UiAction::LobbyChanged(Box::new(l.clone())));
            }
            self.lobby = now;
        }
        if let Some(a) = announced {
            out.push(a);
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
        let l = rematch_lobby(self.lobby.clone()?, proto::ALCHEMICAL_STORM_OFFERED);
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
        self.install_net(net);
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
                    // A bot brings a new book to every match, unless its host picked one.
                    let new_book =
                        matches!(s.kind, SeatKind::Bot(_)) && !agent::league_bots_enabled();
                    if let Some(b) = s.spellbook.as_ref().filter(|_| !new_book) {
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

    /// Drops the current real room (and any pending P2P guest handshake) and clears this page's
    /// stored seat credentials. Tabs of one browser share the storage: another tab's seat stays.
    fn close_room(&mut self) {
        if !self.outdated && owns_saved_relay_seat() {
            crate::seat_storage::clear();
        }
        self.preserve_storage = false;
        if self.local {
            with_net(|n| n.session.leave_for_good());
        }
        self.close_room_keeping_storage();
    }

    /// Drops the current real room without clearing `localStorage` (used when another tab holds
    /// the same seat token so the surviving tab keeps its stored token).
    fn close_room_keeping_storage(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            GUEST_HANDSHAKE.with(|g| *g.borrow_mut() = None);
            crate::seat_storage::let_go();
        }
        if self.local {
            with_net(|n| {
                n.session.leave();
                n.shutdown_host();
            });
            NET.with(|n| *n.borrow_mut() = None);
        }
        self.local = false;
        self.online = None;
        self.online_room = None;
        self.lobby = None;
        self.rematch = None;
        self.clear_received_levels();
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn rejoining_seat(&self) -> bool {
        self.online
            .as_ref()
            .is_some_and(|r| matches!(r.phase, OnlinePhase::Rejoining))
    }

    /// Rejoins a relay room using a stored seat token (reloaded tab). Never opens a modal on
    /// refusal; if the room is gone or the token is rejected, clears storage silently.
    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    pub fn rejoin_stored(&mut self, code: &str, token: proto::SeatToken) -> Vec<UiAction> {
        if self.mode != Mode::Real {
            return Vec::new();
        }
        if self.local {
            with_net(|n| {
                n.session.leave();
                n.shutdown_host();
            });
            NET.with(|n| *n.borrow_mut() = None);
        }
        let net = Net::connect_with_token(code, "Player", Some(token));
        self.install_net(net);
        self.local = true;
        self.online_room = Some(code.to_owned());
        self.lobby = None;
        self.rematch = None;
        self.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Rejoining,
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });
        self.online_tick()
    }

    /// A relay handshake that ended before `Welcome`: the model's create or join error.
    fn relay_refused(&mut self, create: bool, code: ErrorCode) -> Vec<UiAction> {
        self.outdated |= code == ErrorCode::VersionMismatch;
        self.close_room();
        if create && code == ErrorCode::VersionMismatch {
            vec![UiAction::Outdated]
        } else if create {
            vec![UiAction::CreateFailed]
        } else {
            vec![UiAction::JoinFailed(code)]
        }
    }

    /// Advances a pending P2P guest handshake (gathering the answer code, waiting for
    /// `RtcWeb::is_open`, then creating the guest `Session`).
    #[cfg(target_arch = "wasm32")]
    fn poll_guest_handshake(&mut self) -> Vec<UiAction> {
        use crate::p2p_link::GuestPoll;
        let poll = GUEST_HANDSHAKE.with(|g| g.borrow_mut().as_mut().map(|hs| hs.poll(wall_ms())));
        match poll {
            None | Some(GuestPoll::Pending) => Vec::new(),
            Some(GuestPoll::Answer(code)) => vec![UiAction::P2p(P2pEvent::Answer(code))],
            Some(GuestPoll::Failed(why)) => {
                bevy::log::warn!("p2p guest handshake failed: {why}");
                GUEST_HANDSHAKE.with(|g| *g.borrow_mut() = None);
                vec![UiAction::P2p(P2pEvent::Failed(P2pError::IceFailed))]
            }
            Some(GuestPoll::Open) => {
                let Some(hs) = GUEST_HANDSHAKE.with(|g| g.borrow_mut().take()) else {
                    return Vec::new();
                };
                let (link, room, name) = hs.into_open();
                let net = Net::connect_p2p_guest(&room, &name, link);
                self.install_net(net);
                self.local = true;
                self.online = Some(OnlineRoom {
                    kind: OnlineKind::P2pGuest,
                    phase: OnlinePhase::Joining { create: None },
                    shown: None,
                    waiting_since: None,
                    last_change: 0,
                    tokens: Vec::new(),
                    over: false,
                });
                Vec::new()
            }
        }
    }

    /// Online rooms (relay and P2P): the create request, host/session events, lobby and badge.
    fn online_tick(&mut self) -> Vec<UiAction> {
        let Some(mut r) = self.online.clone() else {
            return Vec::new();
        };
        if let OnlinePhase::Creating { mode } = r.phase {
            match with_endpoint(|e| e.poll_create()) {
                None => return Vec::new(),
                Some(Err(why)) => {
                    bevy::log::warn!("relay: create failed: {why}");
                    return self.relay_refused(true, ErrorCode::RoomNotFound);
                }
                Some(Ok(code)) => {
                    let net = Net::connect(&code, &self.name);
                    self.install_net(net);
                    self.local = true;
                    self.online_room = Some(code);
                    r.phase = OnlinePhase::Joining { create: Some(mode) };
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let mut host_events = Vec::new();
        let Some((events, rtt, reconnecting, watching)) = with_net(|n| {
            n.pump();
            let watching = n.watching() && n.session.lockstep().is_some();
            if watching && n.watch_error.is_some() && *n.session.state() != SessionState::Ended {
                n.session.leave();
            }
            #[cfg(target_arch = "wasm32")]
            if let Link::P2pHost(h) = &n.link {
                host_events = h.drain_events();
            }
            let reconnecting = *n.session.state() == SessionState::Reconnecting;
            (
                std::mem::take(&mut n.events),
                n.session.rtt(),
                reconnecting,
                watching,
            )
        }) else {
            self.online = None;
            return Vec::new();
        };
        let mut out = Vec::new();
        #[cfg(target_arch = "wasm32")]
        for ev in host_events {
            match ev {
                net::HostEvent::Invite { code, .. } => {
                    out.push(UiAction::P2p(P2pEvent::Invite(
                        crate::p2p_link::invite_link(&code),
                    )));
                }
                net::HostEvent::GuestConnected { id } => {
                    bevy::log::info!("p2p host: guest invite {id} connected");
                }
                net::HostEvent::GuestOtherVersion { id } => {
                    bevy::log::warn!("p2p host: guest invite {id} has another version");
                    out.push(UiAction::P2p(P2pEvent::Failed(P2pError::OtherVersion)));
                }
                net::HostEvent::GuestFailed { id, why } => {
                    bevy::log::warn!("p2p host: guest invite {id} failed: {why}");
                    out.push(UiAction::P2p(P2pEvent::Failed(P2pError::IceFailed)));
                }
            }
        }
        // A reload can get the result before Welcome, or part way through the
        // history. Neither case has a complete sim, score sheet or replay.
        if let Some(outcome) = events.iter().find_map(|event| match event {
            SessionEvent::MatchEnded(outcome) => Some(*outcome),
            _ => None,
        }) {
            self.close_room();
            return vec![UiAction::TrialEnded(outcome)];
        }
        for e in events {
            match (r.phase, e) {
                (OnlinePhase::InRoom, SessionEvent::Failed(reason)) if watching => {
                    with_net(|n| {
                        n.watch_error = Some(match reason {
                            Failure::Refused(code) => code,
                            _ => ErrorCode::RoomNotFound,
                        });
                        n.session.leave();
                    });
                }
                (
                    OnlinePhase::Joining { .. } | OnlinePhase::Rejoining,
                    SessionEvent::Welcome { seat, .. },
                ) => {
                    let was_rejoining = matches!(r.phase, OnlinePhase::Rejoining);
                    if r.kind == OnlineKind::Relay {
                        self.outdated = false;
                    }
                    let create = match r.phase {
                        OnlinePhase::Joining { create } => create,
                        _ => None,
                    };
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
                    if !was_rejoining {
                        with_net(Net::equip_saved_skin);
                    }
                    r.phase = OnlinePhase::InRoom;
                    let announced = self.level_name_action();
                    self.lobby =
                        with_net(|n| n.lobby_for_model(self.received_level.as_ref())).flatten();
                    let Some(l) = self.lobby.clone() else {
                        if r.kind == OnlineKind::P2pGuest {
                            self.close_room();
                            return vec![UiAction::P2p(P2pEvent::Failed(P2pError::IceFailed))];
                        }
                        if was_rejoining {
                            self.close_room();
                            return Vec::new();
                        }
                        return self.relay_refused(create.is_some(), ErrorCode::RoomNotFound);
                    };
                    if r.kind == OnlineKind::Relay
                        && seat.is_some()
                        && let Some(token) = with_net(|n| n.session.token().cloned()).flatten()
                    {
                        crate::seat_storage::save(&l.room.0, &token);
                        #[cfg(target_arch = "wasm32")]
                        crate::party::forget_watch();
                    }
                    let returns_to_watch = was_rejoining
                        && l.started
                        && with_net(|n| n.gave_up_before()).unwrap_or(false);
                    out.push(UiAction::RoomJoined {
                        lobby: Box::new(l),
                        seat,
                    });
                    if returns_to_watch {
                        out.push(UiAction::ContinuingMatch(Box::new(still_catching_up())));
                    }
                    if let Some(a) = announced {
                        out.push(a);
                    }
                    let ts = transport_state(r.kind, rtt);
                    r.shown = Some(ts);
                    out.push(UiAction::Transport(ts));
                }
                (OnlinePhase::Rejoining, SessionEvent::Failed(Failure::ReplacedInAnotherTab)) => {
                    self.close_room_keeping_storage();
                    self.preserve_storage = true;
                    return vec![UiAction::RoomReplacedInAnotherTab];
                }
                // RQA-2: keep the stored seat token alive across transient reconnects while
                // `Session` retries inside `ROOM_IDLE_TTL_MS` / `away_grace_ms`.
                (OnlinePhase::Rejoining, SessionEvent::Reconnecting) => {
                    r.shown = Some(TransportState::Reconnecting);
                }
                (
                    OnlinePhase::Rejoining,
                    SessionEvent::Failed(Failure::Refused(ErrorCode::InProgress)),
                ) => {
                    self.close_room();
                    return vec![UiAction::LateReturn];
                }
                // The seat is still theirs, and the reloaded page may take it.
                (
                    OnlinePhase::Rejoining,
                    SessionEvent::Failed(Failure::Refused(ErrorCode::VersionMismatch)),
                ) => {
                    self.outdated = true;
                    self.close_room_keeping_storage();
                    return vec![UiAction::Outdated];
                }
                (OnlinePhase::Rejoining, SessionEvent::Failed(f)) => {
                    if should_clear_seat_on_rejoin_failure(&f) {
                        self.close_room();
                    } else {
                        self.close_room_keeping_storage();
                    }
                    return Vec::new();
                }
                (OnlinePhase::Joining { create }, SessionEvent::Failed(f)) => {
                    if r.kind == OnlineKind::P2pGuest {
                        self.close_room();
                        // The two pages reached each other, and one of them is older.
                        let why = match f {
                            Failure::Refused(ErrorCode::VersionMismatch) => P2pError::OtherVersion,
                            _ => P2pError::IceFailed,
                        };
                        return vec![UiAction::P2p(P2pEvent::Failed(why))];
                    }
                    let code = match f {
                        Failure::Refused(c) => c,
                        _ => ErrorCode::RoomNotFound,
                    };
                    return self.relay_refused(create.is_some(), code);
                }
                // Never welcomed and the connection is gone: unreachable or refused upgrade.
                (OnlinePhase::Joining { create }, SessionEvent::Reconnecting) => {
                    if r.kind == OnlineKind::P2pGuest {
                        self.close_room();
                        return vec![UiAction::P2p(P2pEvent::Failed(P2pError::IceFailed))];
                    }
                    return self.relay_refused(create.is_some(), ErrorCode::RoomNotFound);
                }
                // A returning page after a trial split receives Welcome and
                // Desync, but no Start. In-play desyncs have their own ending.
                (OnlinePhase::InRoom, SessionEvent::Desync(_)) => {
                    if let Some(lobby) = &self.lobby
                        && lobby.config.mode == MatchMode::Live
                        && with_net(|n| !n.session.watching() && n.session.lockstep().is_none())
                            == Some(true)
                    {
                        let room = lobby.room.clone();
                        self.close_room();
                        return vec![UiAction::TrialUnconfirmed(room)];
                    }
                }
                (OnlinePhase::InRoom, SessionEvent::Error(code)) => {
                    r.waiting_since = None;
                    if matches!(
                        code,
                        ErrorCode::NotAdmin | ErrorCode::CannotStart | ErrorCode::MapTooSmall
                    ) {
                        out.push(UiAction::JoinFailed(code));
                    } else {
                        bevy::log::warn!("online: room refused a request: {code:?}");
                    }
                }
                (OnlinePhase::InRoom, SessionEvent::Reconnecting) => {
                    r.shown = Some(TransportState::Reconnecting);
                    out.push(UiAction::Transport(TransportState::Reconnecting));
                }
                (OnlinePhase::InRoom, SessionEvent::Reconnected) => {
                    let ts = transport_state(r.kind, rtt);
                    r.shown = Some(ts);
                    out.push(UiAction::Transport(ts));
                }
                // Duplicate tab with the same seat token: stop ping-ponging and keep `localStorage`
                // intact for the surviving tab while showing `"Room is open in another tab"`.
                (OnlinePhase::InRoom, SessionEvent::Failed(Failure::ReplacedInAnotherTab)) => {
                    self.close_room_keeping_storage();
                    self.preserve_storage = true;
                    out.push(UiAction::RoomReplacedInAnotherTab);
                    return out;
                }
                // Kicked (the token no longer holds a seat), P2P host left (`Failure::HostLeft`),
                // the room is gone, or the relay stayed unreachable: back to the title with
                // `toast.lobby.host_left`.
                // The room started a match this client cannot build: say why, never sit stuck.
                (OnlinePhase::InRoom, SessionEvent::Failed(Failure::Resolve(e))) => {
                    self.close_room();
                    out.push(UiAction::MatchBuildFailed(build_failure_reason(&e).into()));
                    return out;
                }
                // The seat is still theirs: a reload joins again.
                (
                    OnlinePhase::InRoom,
                    SessionEvent::Failed(Failure::Refused(
                        code @ (ErrorCode::RateLimited | ErrorCode::VersionMismatch),
                    )),
                ) if r.kind == OnlineKind::Relay => {
                    self.outdated |= code == ErrorCode::VersionMismatch;
                    self.close_room_keeping_storage();
                    self.preserve_storage = true;
                    out.push(UiAction::JoinFailed(code));
                    return out;
                }
                (OnlinePhase::InRoom, SessionEvent::Failed(f)) => {
                    let code = match f {
                        Failure::Refused(c) => c,
                        Failure::HostLeft
                        | Failure::GaveUp
                        | Failure::Resolve(_)
                        | Failure::ReplacedInAnotherTab => ErrorCode::RoomNotFound,
                    };
                    self.close_room();
                    out.push(UiAction::JoinFailed(code));
                    return out;
                }
                // Read whole from the session below.
                (_, SessionEvent::Watchers(names)) => out.push(UiAction::Watchers(
                    names
                        .iter()
                        .map(|name| crate::hub::short_name(name))
                        .collect(),
                )),
                (_, SessionEvent::ClaimToken { .. }) => {}
                (_, e) => bevy::log::info!("online: {e:?}"),
            }
        }
        if r.phase == OnlinePhase::InRoom {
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
                if owns_saved_relay_seat() {
                    crate::seat_storage::clear();
                }
            }
            // The RTT read-out follows the pings once the badge is not "Reconnecting".
            let ts = transport_state(r.kind, rtt);
            if !reconnecting && r.shown != Some(TransportState::Reconnecting) && r.shown != Some(ts)
            {
                r.shown = Some(ts);
                out.push(UiAction::Transport(ts));
            }
        }
        if self.online.is_some() {
            self.online = Some(r);
        }
        out
    }
}

/// The summary of a player who gave up, until their page knows more.
fn still_catching_up() -> PostMatchFacts {
    PostMatchFacts {
        gave_up: true,
        why: None,
        outcome: None,
        rows: Vec::new(),
        highlight: Some("Catching up...".into()),
        cast_log: Vec::new(),
        has_replay: false,
        knockout_without_line: false,
    }
}

/// Whether a failed reload-rejoin attempt should clear the stored relay seat token.
///
/// Definitive terminal failures (explicit room/token refusal, host departure, level resolve
/// error) wipe storage. `Failure::GaveUp` (temporary unreachable relay / timeout without refusal)
/// and `Failure::ReplacedInAnotherTab` keep `artificers.seat.v1` intact.
fn should_clear_seat_on_rejoin_failure(f: &Failure) -> bool {
    !matches!(
        f,
        Failure::GaveUp
            | Failure::ReplacedInAnotherTab
            | Failure::Refused(ErrorCode::RateLimited | ErrorCode::VersionMismatch)
    )
}

impl RoomService for ClientRooms {
    fn create(&mut self, name: &str, mode: MatchMode, transport: RoomTransport) -> Vec<UiAction> {
        if self.mode == Mode::Stub {
            self.close_room();
            return self.stub.create(name, mode, transport);
        }
        self.close_room();
        self.name = name.to_owned();
        if transport == RoomTransport::Relay {
            with_endpoint(|e| e.create());
            self.online = Some(OnlineRoom {
                kind: OnlineKind::Relay,
                phase: OnlinePhase::Creating { mode },
                shown: None,
                waiting_since: None,
                last_change: 0,
                tokens: Vec::new(),
                over: false,
            });
            // A native endpoint answers at once; the browser's `fetch` on a later tick.
            return self.online_tick();
        }
        if transport == RoomTransport::P2pHost {
            #[cfg(target_arch = "wasm32")]
            {
                let net = Net::open_p2p_host(name, mode);
                let seat = net.session.owned_seats().first().copied();
                self.install_net(net);
                self.local = true;
                self.lobby = with_net(|n| n.lobby_for_model(None)).flatten();
                return match self.lobby.clone() {
                    Some(l) => {
                        let ts = TransportState::P2p { rtt_ms: u16::MAX };
                        self.online = Some(OnlineRoom {
                            kind: OnlineKind::P2pHost,
                            phase: OnlinePhase::InRoom,
                            shown: Some(ts),
                            waiting_since: None,
                            last_change: 0,
                            tokens: Vec::new(),
                            over: false,
                        });
                        vec![
                            UiAction::RoomJoined {
                                lobby: Box::new(l),
                                seat,
                            },
                            UiAction::Transport(ts),
                        ]
                    }
                    None => {
                        self.close_room();
                        vec![UiAction::CreateFailed]
                    }
                };
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                return vec![UiAction::CreateFailed];
            }
        }
        let net = Net::open(name, mode);
        let seat = net.session.owned_seats().first().copied();
        self.install_net(net);
        self.local = true;
        self.lobby = with_net(|n| n.lobby_for_model(None)).flatten();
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

    fn watch(&mut self, code: &RoomCode, name: &str) -> Vec<UiAction> {
        self.close_room();
        self.online_room = Some(code.0.clone());
        let mut net = Net::connect(&code.0, name);
        net.session.watch();
        self.install_net(net);
        self.local = true;
        self.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Joining { create: None },
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });
        self.online_tick()
    }

    fn join(&mut self, code: &RoomCode, name: &str) -> Vec<UiAction> {
        if self.mode == Mode::Stub {
            self.close_room();
            return self.stub.join(code, name);
        }
        // RQA-1: do not close an in-flight or active relay socket for the same room code and
        // dial a duplicate WebSocket (which strands a ghost disconnected seat on the relay).
        let already_targeting_room = self.online.as_ref().is_some_and(|r| {
            r.kind == OnlineKind::Relay
                && !r.over
                && matches!(
                    r.phase,
                    OnlinePhase::Joining { create: None }
                        | OnlinePhase::Rejoining
                        | OnlinePhase::InRoom
                )
        }) && self
            .online_room
            .as_deref()
            .is_some_and(|cur| cur.eq_ignore_ascii_case(&code.0));
        if already_targeting_room {
            return Vec::new();
        }
        self.close_room();
        self.name = name.to_owned();
        self.online_room = Some(code.0.clone());
        let net = Net::connect(&code.0, name);
        self.install_net(net);
        self.local = true;
        self.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Joining { create: None },
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });
        self.online_tick()
    }

    fn lobby(&mut self, op: &LobbyOp) -> Vec<UiAction> {
        if !self.local {
            return self.stub.lobby(op);
        }
        if let Some(r) = &mut self.online {
            if !r.over && r.phase == OnlinePhase::InRoom {
                with_net(|n| n.editor_op(op));
                r.waiting_since = Some(wall_ms());
            }
            return Vec::new();
        }
        self.prepare_rematch();
        self.rebuild();
        let before = with_net(|n| n.session.lobby().cloned()).flatten();
        with_net(|n| n.editor_op(op));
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

    fn register_level(&mut self, doc_hash: BlobHash, blob: Vec<u8>) {
        let entry = CustomLevel {
            doc: doc_hash,
            wire: BlobHash::of(&blob),
            blob: Arc::from(blob),
        };
        cache_custom_level(&mut self.custom_levels, entry.clone());
        with_net(|n| cache_custom_level(&mut n.custom_levels, entry));
    }

    fn leave(&mut self) {
        if std::mem::take(&mut self.preserve_storage) {
            self.close_room_keeping_storage();
        } else {
            self.close_room();
        }
        self.stub.leave();
    }

    fn p2p(&mut self, op: &P2pOp) -> Vec<UiAction> {
        if self.mode == Mode::Stub {
            self.close_room();
            return self.stub.p2p(op);
        }
        #[cfg(target_arch = "wasm32")]
        {
            match op {
                P2pOp::GenerateInvite => {
                    let res = with_net(|n| match &mut n.link {
                        Link::P2pHost(h) => Some(h.invite(wall_ms())),
                        _ => None,
                    })
                    .flatten();
                    match res {
                        Some(Ok(_)) => Vec::new(),
                        Some(Err(net::HostError::InvalidAnswer(_))) => {
                            vec![UiAction::P2p(P2pEvent::Failed(P2pError::InvalidAnswer))]
                        }
                        Some(Err(net::HostError::Busy)) | None => {
                            vec![UiAction::P2p(P2pEvent::Failed(P2pError::IceFailed))]
                        }
                    }
                }
                P2pOp::AcceptAnswer(answer) => {
                    let res = with_net(|n| match &mut n.link {
                        Link::P2pHost(h) => Some(h.accept(answer)),
                        _ => None,
                    })
                    .flatten();
                    match res {
                        Some(Ok(_)) => Vec::new(),
                        Some(Err(net::HostError::InvalidAnswer(_))) => {
                            vec![UiAction::P2p(P2pEvent::Failed(P2pError::InvalidAnswer))]
                        }
                        Some(Err(net::HostError::Busy)) | None => {
                            vec![UiAction::P2p(P2pEvent::Failed(P2pError::IceFailed))]
                        }
                    }
                }
                P2pOp::GenerateAnswer { invite, name } => {
                    self.close_room();
                    self.name = name.clone();
                    match crate::p2p_link::GuestHandshake::start(invite, name, wall_ms()) {
                        Ok(hs) => {
                            GUEST_HANDSHAKE.with(|g| *g.borrow_mut() = Some(hs));
                            Vec::new()
                        }
                        Err(_) => vec![UiAction::P2p(P2pEvent::Failed(P2pError::InvalidInvite))],
                    }
                }
                P2pOp::Abort => {
                    self.close_room();
                    Vec::new()
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            match op {
                P2pOp::Abort => {
                    self.close_room();
                    Vec::new()
                }
                P2pOp::GenerateAnswer { invite, .. } => {
                    if net::signal::Signal::decode(invite, net::signal::SignalKind::Invite).is_err()
                    {
                        vec![UiAction::P2p(P2pEvent::Failed(P2pError::InvalidInvite))]
                    } else {
                        vec![UiAction::P2p(P2pEvent::Failed(P2pError::IceFailed))]
                    }
                }
                P2pOp::AcceptAnswer(answer) => {
                    if net::signal::Signal::decode(answer, net::signal::SignalKind::Answer).is_err()
                    {
                        vec![UiAction::P2p(P2pEvent::Failed(P2pError::InvalidAnswer))]
                    } else {
                        vec![UiAction::P2p(P2pEvent::Failed(P2pError::IceFailed))]
                    }
                }
                P2pOp::GenerateInvite => {
                    vec![UiAction::P2p(P2pEvent::Failed(P2pError::IceFailed))]
                }
            }
        }
    }

    fn tick(&mut self) -> Vec<UiAction> {
        #[cfg(target_arch = "wasm32")]
        let mut out = self.poll_guest_handshake();
        #[cfg(not(target_arch = "wasm32"))]
        let mut out = Vec::new();
        if self.online.is_some() {
            out.extend(self.online_tick());
            return out;
        }
        if !out.is_empty() {
            return out;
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
        #[cfg(target_arch = "wasm32")]
        if GUEST_HANDSHAKE.with(|g| g.borrow().as_ref().is_some_and(|hs| hs.waiting_for_code())) {
            return true;
        }
        match &self.online {
            Some(r) => match r.phase {
                OnlinePhase::Creating { .. } | OnlinePhase::Joining { .. } => true,
                OnlinePhase::Rejoining => false,
                OnlinePhase::InRoom => {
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

/// Live falling-sand preview for World Canvas (`MM-3`): runs a real `sim::Sim` over the painted
/// grid with the bundled `Tables` so all materials and reactions step live, without touching audio.
struct LevelPhysics {
    sim: Sim,
    sub_ms: u32,
    ticks: u32,
    generation: u64,
    gravity: u8,
    wind: u8,
    events: Vec<SimEvent>,
}

/// `Send + Clone` wrapper so [`ClientSim`] stays compatible with [`ui::shell::HeadlessShell`]
/// while isolating each instance's live World Canvas preview.
#[derive(Default)]
struct LevelPhysicsSlot(Mutex<Option<LevelPhysics>>);

impl Clone for LevelPhysicsSlot {
    fn clone(&self) -> Self {
        LevelPhysicsSlot::default()
    }
}

impl std::fmt::Debug for LevelPhysicsSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let active = self.0.lock().ok().is_some_and(|g| g.is_some());
        f.debug_struct("LevelPhysicsSlot")
            .field("active", &active)
            .finish()
    }
}

fn gravity_preset(g: u8) -> sim::GravityPreset {
    match g {
        1 => sim::GravityPreset::Low,
        2 => sim::GravityPreset::Heavy,
        _ => sim::GravityPreset::Normal,
    }
}

fn wind_preset(w: u8) -> sim::WindPreset {
    match w {
        0 => sim::WindPreset::Calm,
        2 => sim::WindPreset::Gale,
        _ => sim::WindPreset::Gusty,
    }
}

/// The match: the real lockstep sim for local/online rooms, real-time `Sim` for Trial Lab in
/// [`Mode::Real`], and the scripted sim in [`Mode::Stub`].
#[derive(Clone, Debug)]
pub struct ClientSim {
    pub(crate) saved_skin: SavedSkin,
    pub mode: Mode,
    pub stub: ScriptedSim,
    pub modal_paused: bool,
    pub is_mobile: bool,
    real: bool,
    level_physics: LevelPhysicsSlot,
    /// Latest pointer gesture for the independent Spellcraft preview.
    pub(crate) preview_op: Option<TestboxOp>,
}

impl ClientSim {
    /// Starts (or restarts) World Canvas live physics from the current blueprint and tables.
    pub fn start_level_physics(&mut self, doc: &LevelDoc, tables: Arc<Tables>) {
        self.stub.level_physics(false);
        let mat_count = tables.materials.len();
        let mats: Vec<sim::MatId> = doc
            .cells
            .iter()
            .map(|&id| {
                if usize::from(id) < mat_count {
                    sim::MatId(id)
                } else {
                    sim::MatId::AIR
                }
            })
            .collect();
        let hash = BlobHash::of(&doc.to_bytes()).0;
        let seed = (hash as u64) ^ ((hash >> 64) as u64);
        if let Ok(sim) = Sim::preview_grid(
            tables,
            seed,
            doc.w,
            doc.h,
            &mats,
            gravity_preset(doc.gravity),
            wind_preset(doc.wind),
        ) {
            let mut g = self
                .level_physics
                .0
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            *g = Some(LevelPhysics {
                sim,
                sub_ms: 0,
                ticks: 0,
                generation: 1,
                gravity: doc.gravity,
                wind: doc.wind,
                events: Vec::new(),
            });
        }
    }

    /// Stops and drops the World Canvas live physics sim cleanly.
    pub fn stop_level_physics(&mut self) {
        self.stub.level_physics(false);
        let mut g = self
            .level_physics
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        *g = None;
    }

    /// Injects ephemeral painted cells into the running World Canvas live physics sim.
    pub fn paint_level_physics(&mut self, cells: &[ui::PaintedCell]) {
        if cells.is_empty() {
            return;
        }
        let mut g = self
            .level_physics
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(lp) = g.as_mut() {
            for c in cells {
                lp.sim.paint_cell(c.x, c.y, sim::MatId(c.v));
            }
            lp.generation = lp.generation.wrapping_add(1);
        }
    }

    /// Syncs gravity and wind preset changes into a running World Canvas live physics sim.
    pub fn sync_level_physics_env(&mut self, gravity: u8, wind: u8) {
        let mut g = self
            .level_physics
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(lp) = g.as_mut()
            && (lp.gravity != gravity || lp.wind != wind)
        {
            lp.gravity = gravity;
            lp.wind = wind;
            lp.sim
                .set_preview_env(gravity_preset(gravity), wind_preset(wind));
        }
    }

    /// Whether a real World Canvas live physics sim is currently active.
    pub fn level_physics_active(&self) -> bool {
        self.level_physics
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
    }

    /// Reads the live World Canvas sim's generation, dimensions and cell grid for rendering/tests.
    pub fn with_level_physics<R>(
        &self,
        f: impl FnOnce(u64, (u16, u16), &[sim::Cell]) -> R,
    ) -> Option<R> {
        let g = self
            .level_physics
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        g.as_ref()
            .map(|lp| f(lp.generation, lp.sim.size(), lp.sim.cells()))
    }

    fn tick_level_physics(&mut self, dt_ms: u32) -> Vec<UiAction> {
        let mut g = self
            .level_physics
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let Some(lp) = g.as_mut() else {
            return Vec::new();
        };
        let total = lp.sub_ms + dt_ms.min(60_000) * sim::TICKS_PER_SECOND;
        let ticks = (total / 1000).min(MAX_TICKS_PER_CALL);
        lp.sub_ms = total % 1000;
        for _ in 0..ticks {
            lp.events.clear();
            lp.sim.tick(TickInput::default(), &mut lp.events);
        }
        if ticks > 0 {
            lp.ticks = lp.ticks.saturating_add(ticks);
            lp.generation = lp.generation.wrapping_add(1);
            vec![UiAction::CanvasReadout {
                id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
                value: format!("physics ticks {}", lp.ticks),
            }]
        } else {
            Vec::new()
        }
    }
}

impl Default for ClientSim {
    fn default() -> Self {
        Self::new(Mode::Stub)
    }
}

impl ClientSim {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            stub: ScriptedSim::default(),
            saved_skin: SavedSkin::default(),
            modal_paused: false,
            is_mobile: false,
            real: false,
            level_physics: LevelPhysicsSlot::default(),
            preview_op: None,
        }
    }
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

    fn start_sandbox_local(&mut self, start: &sim::MatchStart, blobs: &[Vec<u8>], name: &str) {
        if self.mode == Mode::Stub {
            self.real = false;
            self.stub.start_sandbox();
            return;
        }
        if with_net(|n| {
            n.sandbox
                .as_mut()
                .is_some_and(|sb| sb.apply_save(start, self.saved_skin.get().as_ref()))
        })
        .unwrap_or(false)
        {
            return;
        }
        match Net::open_sandbox(start, blobs, name) {
            Ok(mut net) => {
                net.saved_skin = self.saved_skin.clone();
                net.skins = vec![self.saved_skin.get()];
                NET.with(|n| *n.borrow_mut() = Some(net));
                self.real = true;
            }
            Err(e) => {
                bevy::log::warn!("sandbox start failed, falling back to stub: {e}");
                self.real = false;
                self.stub.start_sandbox();
            }
        }
    }

    fn sandbox_op(&mut self, op: UiSandboxOp) {
        if !self.real {
            self.stub.sandbox_op(op);
            return;
        }
        with_net(|n| n.sandbox_op(op));
    }

    fn paint_world(&mut self, cells: &[PaintedCell]) {
        if !self.real {
            return;
        }
        with_net(|n| n.paint_world(cells));
    }

    fn act(&mut self, act: Act) {
        if !self.real {
            return self.stub.act(act);
        }
        with_net(|n| {
            if n.catching_up() {
                return;
            }
            if let Some(sb) = &mut n.sandbox {
                let waiting = sb.queue.iter().filter(|a| !is_paint(a)).count();
                if waiting < proto::MAX_SEAT_QUEUE_TICKS {
                    sb.queue.push_back(act);
                }
            } else if act == Act::EndTurn {
                n.pass_turn();
            } else if let Some(m) = &mut n.m {
                m.pending = Some(act);
                m.pass = None;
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
            let seat = active
                .filter(|&s| n.human_seat(s) && !n.left_trial(s))
                .or_else(|| {
                    m.local
                        .iter()
                        .copied()
                        .find(|&s| m.kinds[usize::from(s.0)] == SeatKind::Human && !n.left_trial(s))
                });
            if let Some(s) = seat {
                if n.match_continues_after_concede(s) && n.transport_kind != TransportKind::Relay {
                    if let Some(m) = &mut n.m {
                        m.leaving_concede = Some(s);
                    }
                    n.session.concede_and_leave(s);
                } else {
                    let _ = n.session.concede(s);
                }
                n.pump();
                n.pump();
            }
        });
        Vec::new()
    }

    fn testbox(&mut self, op: &TestboxOp) -> Vec<UiAction> {
        if self.mode == Mode::Stub {
            return self.stub.testbox(op);
        }
        self.preview_op = Some(op.clone());
        Vec::new()
    }

    fn level_physics(&mut self, running: bool) {
        if !running {
            self.stop_level_physics();
        }
    }

    fn stop(&mut self) {
        if with_net(|n| n.sandbox.is_some()).unwrap_or(false) {
            NET.with(|n| *n.borrow_mut() = None);
        }
        self.real = false;
        self.stop_level_physics();
        self.stub.stop();
    }

    fn tick(&mut self, dt_ms: u32) -> Vec<UiAction> {
        let mut out = self.tick_level_physics(dt_ms);
        if self.mode == Mode::Real && crate::replay::is_active() {
            return crate::replay::tick_active_replay(dt_ms, self.modal_paused);
        }
        if !self.real {
            out.extend(self.stub.tick(dt_ms));
            return out;
        }
        let human = HUMAN.with(|h| *h.borrow());
        let r = with_net(|n| {
            if n.m.is_none() && n.session.lockstep().is_some() {
                n.begin_match();
            }
            let mut h = human;
            let before = n.watch_error.and_then(|_| n.sim().map(Sim::tick_count));
            n.step(dt_ms, &mut h);
            HUMAN.with(|x| {
                let mut x = x.borrow_mut();
                x.end_turn = h.end_turn;
                x.power = h.power;
                x.stroke = h.stroke;
                x.tap = h.tap;
            });
            let mut out = Vec::new();
            if let Some(f) = n.facts(&h) {
                out.push(UiAction::HudFacts(Box::new(f)));
            }
            let not_sent = n.m.as_ref().is_some_and(|m| !m.over_sent);
            if not_sent && n.finished() {
                n.watch_error = None;
                n.record_completed_replay();
                if let Some(p) = n.post_match() {
                    out.push(UiAction::MatchOver(Box::new(p)));
                }
                // Local rooms rebuild on rematch; online rooms stay finished (`Phase::Over`) and
                // spin up a fresh room on `btn.post.rematch` ("New Room") for Relay (QM-3) or keep
                // rematch disabled for P2P rather than faking a zombie unstarted lobby.
                if !n.is_remote()
                    && let Some(l) = n.lobby_for_model(None)
                {
                    let next = rematch_lobby(l, proto::ALCHEMICAL_STORM_OFFERED);
                    out.push(UiAction::LobbyChanged(Box::new(next)));
                }
                if n.local_human_seat().is_some() {
                    crate::first_visit::count_match();
                    if n.is_live_match() {
                        crate::first_visit::device_learns(crate::cast_hint::LIVE_DONE_KEY);
                    }
                }
                if let Some(m) = &mut n.m {
                    m.over_sent = true;
                }
                // A duel in this page, or one watched, has no stored seat to forget. Another tab's stays.
                if n.owns_saved_relay_seat() {
                    crate::seat_storage::clear();
                }
            } else if not_sent
                && let Some(code) = n.watch_error
                // A resolving turn can continue without another input. Live
                // plays only its already released bundles at the usual pace.
                && n.session.lockstep().is_some_and(|ls| if ls.is_live() {
                    ls.live_buffered_ticks() == 0
                } else {
                    Some(ls.sim().tick_count()) == before
                })
            {
                n.watch_error = None;
                out.push(UiAction::JoinFailed(code));
            } else if not_sent
                && n.transport_kind == TransportKind::Relay
                && (n.should_leave_after_concede() || n.returns_after_giving_up())
            {
                // Stay subscribed on the player socket. This is a provisional
                // summary only. The real result and replay still arrive later.
                // A reloaded page has the numbers once it has caught up. That can take seconds, so it
                // says before what it knows: that its player gave up, not whether the
                // match goes on.
                let early = n.returns_after_giving_up();
                let ready = !n.catching_up() && n.should_leave_after_concede();
                let due = |m: &Match| !m.offered_watch && (ready || early && !m.told_gave_up);
                if n.m.as_ref().is_some_and(due)
                    && let Some(mut p) = n.post_match()
                {
                    if let Some(m) = &mut n.m {
                        m.offered_watch = ready;
                        m.told_gave_up = true;
                    }
                    if n.all_gave_up()
                        && let Some(token) = n.session.token()
                    {
                        crate::seat_storage::mark_gave_up(token);
                    }
                    if !ready {
                        p = still_catching_up();
                    }
                    p.has_replay = false;
                    p.gave_up = true;
                    out.push(UiAction::ContinuingMatch(Box::new(p)));
                }
            } else if not_sent && n.should_leave_after_concede() {
                // Continuing multi-player match (3+/4-player): leave cleanly once the room
                // canonically echoed our concede (or `concede_and_leave`'s bounded timeout
                // elapsed), opening `modal.post_match` immediately instead of hanging 10 s on
                // `Pending::Concede` (Q5-1).
                n.session.leave();
                n.record_completed_replay();
                if let Some(mut p) = n.post_match() {
                    if p.outcome.is_none() {
                        p.gave_up = true;
                    }
                    out.push(UiAction::MatchOver(Box::new(p)));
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

    fn replay(&mut self, op: &ui::ReplayOp) -> Vec<UiAction> {
        match self.mode {
            Mode::Real => crate::replay::handle_replay_op(op, self.is_mobile),
            Mode::Stub => self.stub.replay(op),
        }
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
/// model (which validates cooldown and owns the cast warning), aimed by C2 and powered by the
/// charge. A stale release can never reselect its old slot or cast the new selection.
fn forward_input(
    mut input: ResMut<crate::input::LocalInput>,
    mut paint: Option<ResMut<crate::paint::PaintState>>,
    windows: Query<&Window>,
    rig: Option<Res<crate::camera::CameraRig>>,
    actors: Res<crate::game::Actors>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    if !match_running() {
        return;
    }
    if with_net(|n| n.catching_up()).unwrap_or(false) {
        let _ = input.pending_take();
        set_human(|h| {
            h.buttons = 0;
            h.charge = None;
            h.end_turn = false;
            h.power = None;
            h.stroke = None;
        });
        return;
    }
    let (armed, _) = crate::ui_view::cast_selection();
    let pending = input.pending_take().filter(|act| match act {
        Act::Cast { slot, .. } | Act::CastStroke { slot, .. } => {
            armed == ui::CastSelection::Spell(*slot)
        }
        Act::Swift { .. } => armed == ui::CastSelection::Swift,
        _ => true,
    });
    let paint_commit = paint
        .as_mut()
        .and_then(|p| p.take_commit())
        .filter(|(slot, _)| armed == ui::CastSelection::Spell(*slot));
    let paint_charge = paint
        .as_ref()
        .filter(|p| p.drawing)
        .map(|p| p.ink_used_pct.max(1));
    let charge = paint_charge.or_else(|| {
        input
            .charge()
            .map(|c| (c * 100.0).round().clamp(1.0, 100.0) as u8)
    });
    let mut cast = false;
    let mut pass = false;
    set_human(|h| {
        h.buttons = input.buttons;
        h.tap.frame(input.buttons);
        h.aim = input.aim;
        h.charge = charge;
        if let Some(commit) = paint_commit {
            h.stroke = Some(commit);
        }
        match pending {
            Some(Act::EndTurn) => pass = true,
            Some(Act::Cast { power, .. }) => {
                h.power = Some(power);
                cast = true;
            }
            Some(Act::Swift { .. }) => {
                h.power = None;
                cast = true;
            }
            Some(Act::CastStroke { slot, stroke }) => {
                h.stroke = Some((slot, stroke));
            }
            // Sent by `respawn_pick.rs` straight to the match, never through the UI model.
            Some(Act::Sandbox(_) | Act::Respawn { .. }) | None => {}
        }
    });
    if pass {
        with_net(Net::pass_turn);
    }
    if cast {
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

    /// Installs `window.__artificers_game` (tech §5.6).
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
pub const GAME_BRIDGE: &str = "__artificers_game";

#[cfg(test)]
pub(crate) mod tests {
    mod finale_bots;
    mod finale_score;
    mod leader_replay;
    mod outdated_page;
    mod pick_delivery;
    mod two_tabs;
    mod watch_result;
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
    pub(crate) fn quick_duel(c: &mut Core, map: usize) {
        click(c, "station.hub.simulator");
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
    /// fires spell 1 at the enemy's bearing each turn. Returns the post-match facts' outcome.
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
                let bearing = obs["artificers"]
                    .as_array()
                    .and_then(|w| w.iter().find(|w| w["rel"].is_object()))
                    .and_then(|w| w["rel"]["bearing_deg"].as_f64())
                    .unwrap_or(0.0);
                let plan = json!({"steps": [{"cast": {"slot": 1, "aim_deg": bearing + 8.0, "power": 0.8, "retreat": "stay"}}]});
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
            stolen: 0,
        };
        let h = |rows: &[PostMatchRow]| highlight(rows, &[]);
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
    fn the_powder_mill_highlight_respects_a_damage_free_chain() {
        let mut rows = [PostMatchRow {
            name: "Ash".into(),
            team: sim::TeamId(0),
            survived_ticks: 800,
            damage_dealt: 0,
            env_damage: 0,
            self_damage: 0,
            kos: 0,
            stolen: 0,
        }];
        let cast = |chain, name: &str| ui::CastLogEntry {
            tick: 487,
            round: 1,
            turn: 2,
            seat: sim::SeatId(0),
            caster: "Ash".into(),
            slot: 0,
            spell_name: name.to_owned(),
            rune_chain: "".into(),
            damage: 0,
            self_damage: 0,
            chain,
            knockouts: 0,
            indirect: Some(Default::default()),
            is_archived: false,
            stolen_from: Vec::new(),
            is_ultimate: false,
            is_local: true,
            crushed_self: 0,
        };
        assert!(highlight(&rows, &[cast(2, "Spark Bolt")]).starts_with("Cold Feet"));
        let log = [
            cast(3, "First spark"),
            cast(164, "Ember Dart"),
            cast(42, "Last spark"),
        ];
        assert_eq!(highlight(&rows, &log), "164 blasts after Ember Dart");
        rows[0].self_damage = 40;
        assert!(highlight(&rows, &log).contains("40 self-damage"));
        rows[0].damage_dealt = 60;
        assert!(highlight(&rows, &log).contains("60 damage"));
    }

    #[test]
    fn catalog_names_the_shipped_spells() {
        let cat = real_catalog();
        if agent::league_bots_enabled() {
            assert_eq!(cat.presets[..3], content::league_books(&cat.tables));
        } else {
            assert_eq!(
                cat.spell_name(&cat.presets[0].spells[0]),
                Some("Ember Dart")
            );
        }
        assert_eq!(cat.spell_name_at(&cat.presets[3], 0), Some("Stone Brush"));
        assert_eq!(cat.spell_name(&sim::SpellRef(Vec::new())), None);
    }

    #[test]
    fn restored_room_repaints_even_when_ticks_and_dirty_bits_match() {
        let mut c = Core::new();
        quick_duel(&mut c, 0);
        with_net(|n| {
            let mut view =
                crate::scene::MatchView::new(n.generation, n.sim().unwrap(), n.books(), None);
            n.sync_view(&mut view, None).unwrap();
            view.dirty.clear();
            n.sync_view(&mut view, None).unwrap();
            assert!(view.dirty.is_empty());
            let driver = n.session.lockstep_mut().unwrap();
            let restored = driver.sim().clone();
            let tick = restored.tick_count();
            let m = if restored.cells()[0].mat == sim::MatId::AIR {
                sim::MatId(1)
            } else {
                sim::MatId::AIR
            };
            driver.sim_mut().world.paint_cell(0, 0, m);
            n.sync_view(&mut view, None).unwrap();
            assert_ne!(view.shadow[0], restored.cells()[0]);
            view.dirty.clear();
            let driver = n.session.lockstep_mut().unwrap();
            *driver.sim_mut() = restored;
            assert_eq!(driver.sim().tick_count(), tick);
            n.sync_view(&mut view, None).unwrap();
            assert!(view.shadow == n.sim().unwrap().cells());
            assert_eq!(
                view.dirty,
                vec![sim::DirtyRect {
                    x: 0,
                    y: 0,
                    w: view.size.0,
                    h: view.size.1
                }]
            );
            view.dirty.clear();
            n.sync_view(&mut view, None).unwrap();
            assert!(view.dirty.is_empty());
        })
        .unwrap();
    }

    #[test]
    fn a_predicted_draw_cannot_open_post_match_or_escape_to_the_bridge() {
        let mut c = Core::new();
        quick_duel(&mut c, 0);
        with_net(|n| {
            let mut init = MatchInit::duel(42, &n.tables);
            init.config.round_limit = 1;
            let sim = Sim::new(n.tables.clone(), &init).unwrap();
            let driver = n.session.lockstep_mut().unwrap();
            *driver = proto::Lockstep::new(RoomSim::new(sim, &init), 0, vec![SeatId(0), SeatId(1)]);
            let mut events = Vec::new();
            let pass = TickInput {
                act: Some(Act::EndTurn),
                ..Default::default()
            };
            driver.advance(600, &mut events);
            // Deliver the first seat's pass, then withhold the last pass
            // until the leader's predicted match has ended in a draw.
            let first = driver.local_turn().unwrap();
            driver
                .on_log(
                    1,
                    proto::LogEntry::Input {
                        seat: first,
                        turn: 0,
                        frames: proto::Frames::encode(&[pass]),
                    },
                )
                .unwrap();
            driver.advance(600, &mut events);
            let last = driver.local_turn().unwrap();
            assert_ne!(first, last);
            assert!(driver.push_local(pass, &mut events));
            driver.advance(600, &mut events);
            assert_eq!(driver.sim().needs(), Needs::Finished(Outcome::Draw));
            assert!(driver.is_speculating());
            assert_eq!(driver.hash_trail().len(), 1);
            assert!(!n.finished());
            assert_eq!(n.post_match().unwrap().outcome, None);
            assert!(n.state_json()["outcome"].is_null());

            // The room had accepted a concession before that last pass.
            let driver = n.session.lockstep_mut().unwrap();
            driver
                .on_log(2, proto::LogEntry::Ctl(proto::Ctl::Concede(first)))
                .unwrap();
            driver.advance(600, &mut events);
            assert!(!driver.is_speculating());
            assert_eq!(driver.hash_trail().len(), 2);
            let winner = init.seats[usize::from(last.0)].team;
            assert!(n.finished());
            assert_eq!(n.post_match().unwrap().outcome, Some(Outcome::Win(winner)));
            assert_eq!(n.state_json()["outcome"], json!({"win": winner.0}));
        })
        .unwrap();
    }

    #[test]
    fn replay_and_scorecard_discard_a_cast_rejected_by_the_room() {
        let mut c = Core::new();
        quick_duel(&mut c, 0);
        for _ in 0..1_200 {
            if with_net(|n| n.human_turn()).unwrap()
                && val(&c, "hud.phase").as_deref() == Some("action")
            {
                break;
            }
            c.tick(40);
        }
        with_net(|n| {
            let before = n.post_match().unwrap().cast_log;
            let driver = n.session.lockstep_mut().unwrap();
            let seat = driver.local_turn().expect("local turn");
            let turn = driver.sim().turn().turn;
            let mut ev = Vec::new();
            let act = Act::Cast { slot: 0, power: 88 };
            assert!(driver.push_local(
                TickInput {
                    act: Some(act),
                    ..TickInput::default()
                },
                &mut ev
            ));
            assert!(ev.iter().any(|e| matches!(e, SimEvent::Cast { .. })));
            n.record(turn, ev, false);
            assert_eq!(n.post_match().unwrap().cast_log.len(), before.len() + 1);
            let driver = n.session.lockstep_mut().unwrap();
            driver
                .on_log(
                    driver.next_seq(),
                    proto::LogEntry::Ctl(proto::Ctl::Concede(seat)),
                )
                .unwrap();
            assert!(driver.rollbacks() > 0);
            let end = driver.sim().tick_count();
            let hash = driver.sim_mut().world.state_hash();
            n.record_completed_replay();
            let driver = n.session.lockstep_mut().unwrap();
            assert_eq!(driver.sim().tick_count(), end);
            assert_eq!(driver.sim_mut().world.state_hash(), hash);
            let file = crate::replay::latest_for_test();
            assert_eq!(file.replay.turn_hashes, driver.hash_trail());
            let sim = crate::replay::build_sim_for_replay(&file.replay, &n.tables).unwrap();
            let mut viewer =
                net::replay::ReplayPlayer::new(file, sim, net::replay::KeyframeBudget::Phone);
            let progress = viewer.index_all();
            assert!(progress.done && progress.hash_mismatch.is_none());
            assert!(viewer.verified_hash_count() > 0);
            assert_eq!(viewer.verified_hash_count(), driver.hash_trail().len());
            assert_eq!(viewer.seek(end).unwrap(), end);
            assert_eq!(viewer.sim_mut().state_hash(), hash);
            assert_eq!(n.post_match().unwrap().cast_log, before);
        })
        .unwrap();
    }

    /// Feedback 6b3f45cf: a fast stroke is a handful of pointer samples far apart. The brush must
    /// cover everything between them, on the next tick.
    #[test]
    fn a_fast_stroke_in_practice_leaves_no_gaps() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.sandbox");
        c.tick(32);
        let stone = real_catalog().mat("Stone").expect("Stone");
        with_net(|n| n.sandbox.as_mut().unwrap().paint_mat = stone);
        let samples = [(60, 40), (190, 62), (330, 48)];
        for (k, (x, y)) in samples.into_iter().enumerate() {
            c.act(UiAction::Canvas {
                id: QaId::parse("canvas.hud.world").unwrap(),
                op: if k == 0 {
                    ui::CanvasOp::StrokeStart { x, y }
                } else {
                    ui::CanvasOp::StrokeMove { x, y }
                },
            });
        }
        // A cast goes ahead of the paint still waiting.
        with_net(|n| {
            let paint = n.sandbox.as_ref().unwrap().queue.len();
            assert_eq!(paint, 1, "all of it in one act");
        });
        let casts = with_net(|n| n.cast_seq).unwrap();
        click(&mut c, "btn.hud.spell.0");
        set_human(|h| h.power = Some(80));
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.hud.world").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 260, y: 120 },
        });
        c.tick(34);
        assert_eq!(with_net(|n| n.cast_seq), Some(casts + 1), "at once");
        c.tick(17);
        with_net(|n| {
            let sim = n.sim().unwrap();
            let w = usize::from(sim.size().0);
            for s in samples.windows(2) {
                for x in s[0].0..=s[1].0 {
                    let y = s[0].1 + (s[1].1 - s[0].1) * (x - s[0].0) / (s[1].0 - s[0].0);
                    let cell = sim.cells()[y as usize * w + x as usize];
                    assert_eq!(cell.mat, stone, "a gap at ({x}, {y})");
                }
            }
        });
    }

    #[test]
    fn a_new_bot_brings_a_book_nobody_has_and_not_the_last_one() {
        for luck in 0..60 {
            let k = bot_book(5, &[], Some(1), luck);
            assert!(k < 5 && k != 1);
            assert_eq!(bot_book(5, &[0, 2, 4], Some(1), luck), 3);
            // The last one again rather than one that another bot holds.
            assert_eq!(bot_book(5, &[0, 2, 3, 4], Some(1), luck), 1);
            assert!(bot_book(5, &[0, 1, 2, 3, 4], Some(1), luck) < 5);
        }
        let seen: std::collections::BTreeSet<_> =
            (0..60).map(|luck| bot_book(5, &[], None, luck)).collect();
        assert_eq!(seen.len(), 5);
    }

    /// Quick Duel after Quick Duel: the bot's book changes every time, on the rematch too, and the
    /// player's never does. More bots bring different books.
    #[test]
    fn every_bot_match_brings_another_starter_book() {
        if agent::league_bots_enabled() {
            return;
        }
        BOT_BOOKS_FIXED.set(false);
        let presets = &real_catalog().presets;
        let mut last = None;
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..24 {
            let mut n = Net::open("Player", MatchMode::Duel);
            let _ = n.session.lobby_op(LobbyOp::AddBot(BotKind::Easy));
            n.pump();
            n.fill_spellbooks();
            let book = |n: &Net, seat: usize| {
                let l = n.session.lobby().unwrap();
                let book = l.seats[seat].spellbook.clone();
                presets
                    .iter()
                    .position(|b| Some(b) == book.as_ref())
                    .unwrap()
            };
            let now = book(&n, 1);
            assert_eq!(book(&n, 0), 0, "the player's own");
            assert_ne!(Some(now), last, "twice in a row");
            // Filling again leaves it alone.
            n.fill_spellbooks();
            assert_eq!(book(&n, 1), now);
            seen.insert(now);
            let _ = n.session.lobby_op(LobbyOp::AddBot(BotKind::Tactical));
            n.pump();
            n.fill_spellbooks();
            assert_ne!(book(&n, 2), now, "two bots with one book");
            last = Some(book(&n, 2));
        }
        assert!(seen.len() >= 4, "{seen:?}");
    }

    #[test]
    fn a_rematch_brings_another_book_too() {
        if agent::league_bots_enabled() {
            return;
        }
        BOT_BOOKS_FIXED.set(false);
        let mut c = Core::with_mode(Mode::Real);
        quick_duel(&mut c, 0);
        let books = |c: &Core| {
            let l = &c.shell.model.room().unwrap().lobby;
            [0, 1].map(|i| l.seats[i].spellbook.clone().unwrap())
        };
        let [mine, first] = books(&c);
        for id in ["btn.hud.pause", "btn.pause.forfeit", "btn.forfeit.confirm"] {
            click(&mut c, id);
        }
        for _ in 0..200 {
            c.tick(16);
            if modals(&c).iter().any(|m| m == "modal.post_match") {
                break;
            }
        }
        click(&mut c, "btn.post.rematch");
        for _ in 0..10 {
            c.tick(16);
        }
        let [still, second] = books(&c);
        assert_eq!(still, mine, "the player keeps their own");
        assert_ne!(second, first, "the bot brings another");
    }

    #[test]
    fn league_opponents_require_a_deliberate_opt_in() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.quick_duel");
        c.tick(16);
        let l = c.shell.model.room().unwrap().lobby.clone();
        let roster = league_roster();
        let id = QaId::parse("select.lobby.spellbook.1").unwrap();
        if !agent::league_bots_enabled() {
            let catalog = real_catalog();
            let book = l.seats[1].spellbook.as_ref().unwrap();
            assert!(roster.is_empty());
            assert_eq!(l.seats[1].name, "Easy Bot");
            assert_eq!(book, &catalog.presets[1]);
            assert!(
                book.spells
                    .iter()
                    .any(|s| sim::uses_emitters(&catalog.tables, &s.0))
            );
            assert!(!c.shell.snapshot().nodes[&id].enabled);
            return;
        }
        assert_eq!(l.seats[1].name, "League #1");
        assert_eq!(l.seats[1].spellbook.as_ref(), Some(&roster[0].0));
        assert!(c.shell.snapshot().nodes[&id].enabled);
        let option = format!("{}{}", roster[2].0.name, ui::model::READY_MADE_TAG);
        c.act(UiAction::Select { id, option });
        c.tick(16);
        let updated = &c.shell.model.room().unwrap().lobby;
        assert_eq!(updated.seats[0].spellbook, l.seats[0].spellbook);
        assert_eq!(updated.seats[1].spellbook.as_ref(), Some(&roster[2].0));
        assert_eq!(updated.seats[1].name, "League #3");
        click(&mut c, "btn.lobby.toggle_ready");
        click(&mut c, "btn.lobby.start_match");
        c.tick(16);
        with_net(|n| {
            assert_eq!(n.m.as_ref().unwrap().names[1], "League #3");
            assert_eq!(n.books()[1], roster[2].0);
        })
        .unwrap();
    }

    /// Two taps pass and say so. One tap alone had looked the same as a pass: the clock just ran out.
    #[test]
    fn a_pass_says_that_it_passed_and_a_single_tap_does_not() {
        for taps in [1, 2] {
            let mut c = Core::with_mode(Mode::Real);
            quick_duel(&mut c, 0);
            c.shell.model.set_layout(ui::LayoutMode::CompactTouch);
            let action = |c: &Core| {
                with_net(|n| n.human_turn()).unwrap()
                    && c.shell.model.hud_facts().phase == Some(TurnPhase::Action)
            };
            for _ in 0..600 {
                if action(&c) {
                    break;
                }
                c.tick(16);
            }
            assert!(action(&c));
            for _ in 0..taps {
                click(&mut c, "btn.hud.touch.pass");
            }
            let mut told = false;
            for _ in 0..40 {
                c.tick(16);
                told |= c.shell.model.hud_facts().callout.as_deref() == Some(PASSED);
            }
            assert_eq!(told, taps == 2);
            assert_eq!(action(&c), taps == 1);
        }
    }

    #[test]
    fn quick_duel_vs_easy_bot_on_each_map_reaches_a_result_and_rematches() {
        for map in 0..2 {
            let mut c = Core::with_mode(Mode::Real);
            quick_duel(&mut c, map);
            // HUD facts come from the real sim.
            c.tick(100);
            assert_eq!(val(&c, "hud.net.transport").as_deref(), Some("Local"));
            assert!(val(&c, "hud.artificer.0.hp").is_some());
            // The dock names the spellbook's spells, not their delivery modules.
            let dock = c.shell.snapshot().nodes[&QaId::parse("btn.hud.spell.0").unwrap()]
                .label
                .clone();
            let named = real_catalog()
                .spell_names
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
                // Wait out the unsolicited post-match button pause, then 1 click rematches (MF-P1-3).
                c.tick(600);
                let gen_before = with_net(|n| n.generation).unwrap_or(0);
                let seed_before = with_net(|n| n.init.borrow().as_ref().map(|i| i.seed)).flatten();
                click(&mut c, "btn.post.rematch");
                c.tick(16);
                assert_eq!(screen(&c), "screen.match_hud", "rematch: {:?}", modals(&c));
                assert!(modals(&c).is_empty(), "rematch modals: {:?}", modals(&c));
                assert_eq!(state()["turn"], 0);
                assert_eq!(val(&c, "hud.artificer.0.hp").as_deref(), Some("120"));
                assert_eq!(val(&c, "hud.artificer.1.hp").as_deref(), Some("120"));
                let gen_after = with_net(|n| n.generation).unwrap_or(0);
                let seed_after = with_net(|n| n.init.borrow().as_ref().map(|i| i.seed)).flatten();
                assert!(
                    gen_after > gen_before,
                    "rematch must bump generation ({gen_before} -> {gen_after})"
                );
                assert_ne!(
                    seed_before, seed_after,
                    "rematch must generate a fresh seed"
                );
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
    fn review_second_local_player_sees_the_spellbook_the_sim_uses() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.crafting");
        click(&mut c, "tab.craft.book.1");
        click(&mut c, "btn.craft.duel");
        c.tick(16);
        click(&mut c, "btn.lobby.kick.1");
        click(&mut c, "btn.lobby.add_bot");
        let room = c.shell.model.room().unwrap();
        assert_eq!(room.lobby.seats[1].kind, SeatKind::Human);
        assert_eq!(room.lobby.seats[0].owner, room.lobby.seats[1].owner);
        assert_eq!(c.shell.model.lab_book().name, "Volta");
        let second = val(&c, "select.lobby.spellbook.1");
        click(&mut c, "btn.lobby.toggle_ready");
        click(&mut c, "btn.lobby.start_match");
        c.tick(16);
        let actual = with_net(|n| n.books()).unwrap();
        assert_eq!(actual.len(), 2);
        let mut seen = [false; 2];
        for _ in 0..4000 {
            c.tick(16);
            let s = state();
            if s["phase"] == "Action" {
                let i = s["active_seat"].as_u64().unwrap() as usize;
                assert_eq!(c.shell.model.hud_seat(), Some(SeatId(i as u8)));
                assert_eq!(
                    c.shell.model.hud_book_ref().name,
                    actual[i].name,
                    "seat {i}, second lobby label {second:?}"
                );
                assert_eq!(c.shell.model.hud_book_ref(), &actual[i]);
                seen[i] = true;
                if seen == [true, true] {
                    return;
                }
                set_human(|h| h.end_turn = true);
            }
        }
        panic!("no handoff {seen:?}");
    }

    #[test]
    fn review_a_later_local_seat_gets_the_equipped_book_instead_of_a_fixed_preset() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.crafting");
        click(&mut c, "tab.craft.book.2");
        click(&mut c, "btn.craft.duel");
        c.tick(16);
        click(&mut c, "btn.lobby.kick.1");
        click(&mut c, "btn.lobby.add_bot");
        c.tick(16);
        let lobby = c.shell.model.room().unwrap().lobby.clone();
        assert_eq!(lobby.seats[0].owner, lobby.seats[1].owner);
        assert_eq!(lobby.seats[1].kind, SeatKind::Human);
        let wanted = c.shell.model.lab_book().clone();
        assert_eq!(wanted.name, "Vial");
        let id = QaId::parse("select.lobby.spellbook.1").unwrap();
        let label = val(&c, id.as_str());
        let enabled = c.shell.snapshot().nodes[&id].enabled;
        click(&mut c, "btn.lobby.toggle_ready");
        click(&mut c, "btn.lobby.start_match");
        c.tick(16);
        let actual = with_net(|n| n.books()).unwrap();
        assert_eq!(actual[0], wanted);
        assert_eq!(
            actual[1].name, wanted.name,
            "second seat label={label:?} can choose={enabled}"
        );
    }

    #[test]
    fn review_choosing_the_second_identical_book_retains_its_lobby_label() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.crafting");
        for _ in 0..2 {
            click(&mut c, "btn.craft.add_book");
            c.act(UiAction::Type {
                id: ui::ids::INPUT_CRAFT_BOOK_NAME.id(),
                text: "Garden".into(),
            });
        }
        click(&mut c, "btn.craft.duel");
        c.tick(16);
        let id = QaId::parse("select.lobby.spellbook.0").unwrap();
        let label = "Garden (2)";
        assert!(
            c.shell
                .model
                .options(&id)
                .iter()
                .any(|(name, _)| name == label)
        );
        c.act(UiAction::Select {
            id: id.clone(),
            option: label.into(),
        });
        c.tick(16);
        assert_eq!(val(&c, id.as_str()).as_deref(), Some(label));
    }

    /// Two people on this device, in the first turn.
    fn hot_seat() -> (Core, LobbyState) {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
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
        (c, l)
    }

    /// Until somebody here may act, and who that is.
    fn next_action(c: &mut Core) -> sim::TurnView {
        for _ in 0..6_000 {
            c.tick(16);
            let turn = with_net(|n| n.sim().unwrap().turn()).unwrap();
            if turn.phase == TurnPhase::Action && with_net(|n| n.human_turn()).unwrap() {
                return turn;
            }
        }
        panic!("nobody's turn: {}", state());
    }

    #[test]
    fn the_first_tap_on_pass_is_for_one_player_only() {
        let (mut c, _) = hot_seat();
        c.shell.model.set_layout(ui::LayoutMode::CompactTouch);
        next_action(&mut c);
        let pass = QaId::parse("btn.hud.touch.pass").unwrap();
        let asks = |c: &Core| c.shell.snapshot().nodes[&pass].label == "Tap again";
        c.act(UiAction::Click(pass.clone()));
        assert!(asks(&c));
        // The next player's turn, without any of the phases between.
        let mut next = c.shell.model.hud_facts().clone();
        next.turn += 1;
        next.active_seat = Some(SeatId(1 - next.active_seat.unwrap().0));
        c.act(UiAction::HudFacts(Box::new(next)));
        assert!(c.shell.model.my_turn(), "the other one on this device");
        assert!(!asks(&c));
        c.act(UiAction::Click(pass.clone()));
        assert!(asks(&c), "their first tap asks, too");
    }

    /// Whoever passes in the last moment passes that turn or none: not the friend's who sits beside them,
    /// and not their own next one after a rival's.
    #[test]
    fn a_pass_that_comes_too_late_ends_no_other_turn() {
        for alone in [false, true] {
            let mut c = if alone {
                let mut c = Core::with_mode(Mode::Real);
                quick_duel(&mut c, 0);
                c
            } else {
                hot_seat().0
            };
            let of = next_action(&mut c);
            // Until the clock has run out. The button on screen doesn't know it yet.
            for _ in 0..3_000 {
                c.tick(16);
                if with_net(|n| n.sim().unwrap().turn().phase) != Some(TurnPhase::Action) {
                    break;
                }
            }
            c.shell.sim.act(Act::EndTurn);
            // And one pressed in time, but with no tick left to send it in.
            with_net(|n| n.m.as_mut().unwrap().pass = Some((of.turn, of.active_seat.unwrap())));
            let next = next_action(&mut c);
            assert_ne!(next.turn, of.turn);
            for _ in 0..30 {
                c.tick(16);
            }
            let now = with_net(|n| n.sim().unwrap().turn()).unwrap();
            assert_eq!(
                (now.turn, now.phase),
                (next.turn, TurnPhase::Action),
                "alone {alone}: the next turn was passed"
            );
        }
    }

    /// Enter passes through the same door as the button.
    #[test]
    fn a_pass_in_time_passes_and_says_so() {
        let (mut c, _) = hot_seat();
        let of = next_action(&mut c);
        with_net(Net::pass_turn);
        c.tick(16);
        assert_eq!(c.shell.model.hud_facts().callout.as_deref(), Some(PASSED));
        for _ in 0..4 {
            c.tick(16);
        }
        let now = with_net(|n| n.sim().unwrap().turn()).unwrap();
        assert!(now.turn > of.turn || now.phase != TurnPhase::Action);
    }

    #[test]
    fn hot_seat_passes_control_between_local_humans() {
        let (mut c, l) = hot_seat();
        // Each human turn names the seat whose colour frames the HUD. End it with Enter.
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..4000 {
            c.tick(16);
            let s = state();
            if s["phase"] == "Action" {
                assert_eq!(s["driver"], "human", "{s}");
                let active = s["active_seat"].as_u64().unwrap();
                let name = &l.seats[active as usize].name;
                assert_eq!(val(&c, "hud.banner.turn"), Some(format!("{name}'s Turn")));
                assert_eq!(c.shell.model.hud_seat(), Some(SeatId(active as u8)));
                seen.insert(active);
                set_human(|h| h.end_turn = true);
            }
            if seen.len() == 2 {
                return;
            }
        }
        panic!("control never passed: {seen:?} {}", state());
    }

    /// Suites F and G run on the scripted game: the page has to hand it the Practice tools too.
    #[test]
    fn the_scripted_practice_answers_the_walk_switch() {
        let mut c = Core::with_mode(Mode::Stub);
        let walk = QaId::parse("toggle.sandbox.walk_dummies").unwrap();
        let on = |c: &Core| c.shell.snapshot().nodes[&walk].selected;
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.sandbox");
        assert!(!on(&c));
        click(&mut c, "toggle.sandbox.walk_dummies");
        assert!(on(&c));
        click(&mut c, "btn.sandbox.reset");
        assert!(!on(&c));
    }

    #[test]
    fn p2p_modals_carry_privacy_copy_and_host_left_toasts_guest() {
        const PRIVACY: &str = "Share P2P codes only with people you trust — codes and direct play reveal your IP address.";
        // Stub mode: verify modal.p2p_join, modal.p2p_host privacy copy and host-tab visibility hint.
        let mut c = Core::with_mode(Mode::Stub);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.join_room");
        click(&mut c, "btn.join.p2p_join");
        assert_eq!(val(&c, "modal.p2p_join").as_deref(), Some(PRIVACY));
        click(&mut c, "btn.p2p.cancel");
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.create_room");
        click(&mut c, "btn.create.p2p_host");
        assert_eq!(val(&c, "modal.p2p_host").as_deref(), Some(PRIVACY));
        click(&mut c, "btn.p2p.close");
        assert_eq!(
            val(&c, "screen.lobby_room").as_deref(),
            Some("Keep this tab visible while hosting")
        );
        click(&mut c, "btn.lobby.leave");

        // Real mode: a P2P guest session whose host closes the link fails with Failure::HostLeft
        // and lands on screen.title with toast.lobby.host_left.
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.join_room");
        click(&mut c, "btn.join.p2p_join");
        let mut host = RoomHost::new(
            RoomConfig::new(RoomCode("P2PH05".into()), RoomKind::P2pHost),
            entropy(),
        );
        let (guest_end, host_end) = Loopback::pair();
        assert!(host.accept(host_end).is_some());
        let net = Net::connect_p2p_guest("P2PH05", "Guest", AnyTransport(Box::new(guest_end)));
        NET.with(|n| *n.borrow_mut() = Some(net));
        c.shell.rooms.local = true;
        c.shell.rooms.online = Some(OnlineRoom {
            kind: OnlineKind::P2pGuest,
            phase: OnlinePhase::Joining { create: None },
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });
        for _ in 0..16 {
            host.pump(wall_ms());
            c.tick(16);
            if screen(&c) == "screen.lobby_room" {
                break;
            }
        }
        assert_eq!(screen(&c), "screen.lobby_room");
        assert_eq!(
            val(&c, "badge.lobby.room_code").as_deref(),
            Some("P2P GUEST")
        );
        assert!(
            !c.shell
                .snapshot()
                .nodes
                .contains_key(&QaId::parse("btn.lobby.copy_link").unwrap()),
            "P2P guest lobby must omit permanently disabled Copy Link"
        );
        assert!(
            val(&c, "badge.lobby.transport").is_some_and(|v| v.contains("P2P Fallback")),
            "{:?}",
            val(&c, "badge.lobby.transport")
        );
        // Host closes all links (as `P2pHost::shutdown()` does on `pagehide`).
        host.close_all();
        for _ in 0..16 {
            c.tick(16);
            if screen(&c) == "screen.title" {
                break;
            }
        }
        assert_eq!(screen(&c), "screen.title");
        let snap = c.shell.snapshot();
        let toast = snap
            .nodes
            .get(&QaId::parse("toast.lobby.host_left").unwrap())
            .expect("toast.lobby.host_left");
        assert!(
            toast.label.contains("host left"),
            "unexpected toast: {toast:?}"
        );
    }

    fn connect_relay_peer(host: &mut RoomHost<Loopback>, room: &str, name: &str) -> Net {
        let (peer_end, host_end) = Loopback::pair();
        assert!(host.accept(host_end).is_some());
        Net::new(
            Link::Remote,
            room,
            name,
            TransportKind::Relay,
            once_transport(AnyTransport(Box::new(peer_end))),
        )
    }

    /// The feedback form says a match is paused exactly when this is true, and the same answer
    /// holds the match still. (The P2P host only exists in the browser build.)
    #[test]
    fn only_a_match_in_this_tab_pauses_for_the_feedback_form() {
        assert!(Net::open("Morgana", MatchMode::Duel).pauses_here());
        let (end, _far_end) = Loopback::pair();
        let p2p = Net::connect_p2p_guest("PAWSED", "Hecate", AnyTransport(Box::new(end)));
        assert!(!p2p.pauses_here());
        let (_room, host, guest) = live_trial_room("PAWSED");
        assert!(!host.pauses_here() && !guest.pauses_here());
    }

    fn pump_relay(host: &mut RoomHost<Loopback>, peers: &mut [&mut Net], rounds: usize) {
        for _ in 0..rounds {
            host.pump(wall_ms());
            for p in peers.iter_mut() {
                p.pump();
            }
        }
    }

    fn paint_robe(c: &mut Core, entry: &str) {
        click(c, entry);
        c.act(UiAction::Type {
            id: QaId::parse("input.wardrobe.hex").unwrap(),
            text: "#1234ab".into(),
        });
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.wardrobe.grid").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 4, y: 5 },
        });
        click(c, "btn.wardrobe.save_back");
    }

    #[test]
    fn painted_skin_from_title_or_room_reaches_only_the_local_human() {
        for from_title in [true, false] {
            let mut c = Core::with_mode(Mode::Real);
            if from_title {
                paint_robe(&mut c, "station.hub.customize");
                quick_duel(&mut c, 0);
            } else {
                click(&mut c, "station.hub.simulator");
                click(&mut c, "btn.title.quick_duel");
                c.tick(16);
                paint_robe(&mut c, "btn.lobby.open_wardrobe");
                click(&mut c, "btn.lobby.toggle_ready");
                click(&mut c, "btn.lobby.start_match");
                c.tick(16);
            }
            with_net(|n| {
                let skin = n.skins[0].as_ref().unwrap();
                assert_eq!(
                    skin.resolve_pixel(content::skin::Slot::Robe, 4, 5),
                    Some([0x12, 0x34, 0xab])
                );
                assert!(n.skins[1].is_none());
            })
            .unwrap();
            c.shell.rooms.leave();
        }
    }

    /// A saved figure used to hand the first ready-made book to the player while a room opened, and the
    /// lobby then took it for a choice. Every way into a match on this device brings the own book.
    #[test]
    fn the_own_book_reaches_every_match_after_saving_a_figure() {
        let mine = || with_net(|n| n.books()).unwrap()[0].clone();
        for painted in [false, true] {
            for way in ["Quick Duel", "Save + Duel", "Practice"] {
                let at = format!("{way}, painted {painted}");
                let mut c = Core::with_mode(Mode::Real);
                click(&mut c, "station.hub.crafting");
                click(&mut c, "btn.craft.add_book");
                c.act(UiAction::Type {
                    id: ui::ids::INPUT_CRAFT_BOOK_NAME.id(),
                    text: "Garden".into(),
                });
                click(&mut c, "btn.craft.save_back");
                if painted {
                    paint_robe(&mut c, "station.hub.customize");
                }
                let wanted = c.shell.model.lab_book().clone();
                assert_eq!(wanted.name, "Garden");
                match way {
                    "Quick Duel" => quick_duel(&mut c, 0),
                    "Save + Duel" => {
                        click(&mut c, "station.hub.crafting");
                        click(&mut c, "btn.craft.duel");
                        c.tick(16);
                        click(&mut c, "btn.lobby.toggle_ready");
                        click(&mut c, "btn.lobby.start_match");
                        c.tick(16);
                    }
                    _ => {
                        click(&mut c, "station.hub.simulator");
                        click(&mut c, "btn.title.sandbox");
                        c.tick(32);
                    }
                }
                assert_eq!(mine(), wanted, "{at}");
                if way == "Quick Duel" {
                    click(&mut c, "btn.hud.pause");
                    click(&mut c, "btn.pause.forfeit");
                    click(&mut c, "btn.forfeit.confirm");
                    for _ in 0..200 {
                        c.tick(16);
                        if modals(&c).iter().any(|m| m == "modal.post_match") {
                            break;
                        }
                    }
                    click(&mut c, "btn.post.rematch");
                    c.tick(16);
                    assert_eq!(screen(&c), "screen.match_hud");
                    assert_eq!(mine(), wanted, "{at}, rematch");
                }
                c.shell.rooms.leave();
            }
        }
    }

    #[test]
    fn painted_skin_reaches_trial_lab() {
        let mut c = Core::with_mode(Mode::Real);
        paint_robe(&mut c, "station.hub.customize");
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.sandbox");
        c.tick(32);
        with_net(|n| {
            assert_eq!(
                n.skins[0].as_ref().unwrap().robe[64],
                ui::docs::CUSTOM_COLOUR
            );
        })
        .unwrap();
    }

    #[test]
    fn painted_skin_relay_peers_agree_on_seat_art_and_bad_blobs_fall_back() {
        let mut room = RoomHost::new(
            RoomConfig::new(RoomCode("SKIN01".into()), RoomKind::Relay),
            entropy(),
        );
        let mut host = connect_relay_peer(&mut room, "SKIN01", "Host");
        let mut guest = connect_relay_peer(&mut room, "SKIN01", "Guest");
        pump_relay(&mut room, &mut [&mut host, &mut guest], 12);
        host.session.set_level(level_table()[0].1.clone()).unwrap();
        let mut storage = ClientStorage::default();
        let mut doc = ui::docs::SkinDoc::preset(2);
        doc.epitaph = "Local words only".into();
        doc.layers[3].fill(0);
        doc.layers[3][0] = 1;
        doc.layers[3][167] = 1;
        storage.save(ui::model::keys::SKIN, &doc.to_bytes());
        guest.saved_skin = storage.skin.clone();
        guest.equip_saved_skin();
        let bad = host.session.upload_blob(vec![2, 0]).unwrap();
        host.session
            .lobby_op(LobbyOp::SetSkin {
                seat: SeatId(0),
                skin: Some(bad),
                tombstone: sim::TombstoneMask::SOLID,
            })
            .unwrap();
        pump_relay(&mut room, &mut [&mut host, &mut guest], 16);
        for peer in [&mut host, &mut guest] {
            peer.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        }
        pump_relay(&mut room, &mut [&mut host, &mut guest], 8);
        host.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room, &mut [&mut host, &mut guest], 16);
        assert_eq!(storage.load(ui::model::keys::SKIN), Some(doc.to_bytes()));
        let mut artwork = storage.skin.get().unwrap();
        assert_eq!(artwork.epitaph, doc.epitaph);
        artwork.epitaph.clear();
        let expected = artwork.to_canonical().unwrap();
        for peer in [&mut host, &mut guest] {
            let seat = &peer.session.lobby().unwrap().seats[1];
            assert_eq!(seat.tombstone, artwork.tombstone_mask());
            assert_eq!((seat.tombstone.0[0], seat.tombstone.0[20]), (128, 1));
            let hash = seat.skin.unwrap();
            assert_eq!(peer.session.blobs().get(hash), Some(expected.as_slice()));
            peer.begin_match();
            assert_eq!(peer.skins, vec![None, Some(artwork.clone())]);
        }
    }

    #[test]
    fn painted_skin_display_discards_peer_text_without_mutating_the_blob() {
        let mut skin = saved_skin(&ui::docs::SkinDoc::preset(2).to_bytes()).unwrap();
        skin.epitaph = "peer text".to_owned();
        let bytes = skin.to_canonical().unwrap();
        let displayed = decode_skin(&bytes).unwrap();
        assert_eq!(content::Skin::from_canonical(&bytes).unwrap(), skin);
        skin.epitaph.clear();
        assert_eq!(displayed, skin);
    }

    #[test]
    fn painted_skin_roundtrip_only_shares_pigments_still_in_use() {
        let mut doc = ui::docs::SkinDoc::preset(1);
        let mut inks = [[0u8; 3]; 7];
        for (i, slot) in inks.iter_mut().enumerate() {
            *slot = [32, i as u8 + 1, 99];
        }
        doc.custom = inks;
        doc.epitaph = "Local".into();
        for i in [0, 2, 3, 4, 5, 6] {
            doc.layers[i % 4][i] = 25 + i as u8;
        }
        let stored = doc.to_bytes();
        let local = saved_skin(&stored).unwrap();
        let public = shared_artwork(local.clone());
        assert_eq!(local.custom, inks);
        assert_eq!(public.custom[1], [0; 3]);
        assert_eq!(public.custom[0], inks[0]);
        assert_eq!(&public.custom[2..], &inks[2..]);
        assert!(public.epitaph.is_empty());
        assert_eq!(decode_skin(&stored).unwrap(), public);
        assert_eq!(local.epitaph, "Local");
    }

    #[test]
    fn painted_skin_rejects_transparent_custom_core() {
        let mut doc = ui::docs::SkinDoc::preset(0);
        doc.layers[0].fill(0);
        doc.layers[1].fill(ui::docs::CUSTOM_COLOUR);
        let old = proto::encode(&(&doc.layers, [0u8; 4], &doc.epitaph));
        assert!(saved_skin(&old).is_none());
        assert!(decode_skin(&content::Skin::blank().to_canonical().unwrap()).is_none());
    }

    /// Two relay peers in a started Live Trial, the host driving an Easy and a Tactical bot.
    fn live_trial_room(code: &str) -> (RoomHost<Loopback>, Net, Net) {
        live_trial_room_with_hp(code, None)
    }

    /// [`live_trial_room`] with every Artificer starting at `hp` (a lobby config field), so a
    /// test can make a knockout certain without depending on a map or a spell.
    fn live_trial_room_with_hp(code: &str, hp: Option<u16>) -> (RoomHost<Loopback>, Net, Net) {
        live_trial_room_with(code, hp, &[BotKind::Easy, BotKind::Tactical], None)
    }

    /// The room's random bytes, from its name: the same match on every run. With fresh ones the fight of
    /// `a_four_player_fight` had no explosion at all now and then.
    fn same_every_run(code: &str) -> Box<dyn FnMut() -> [u8; 16]> {
        let mut n = (code.bytes()).fold(0u64, |n, b| n.wrapping_mul(31).wrapping_add(u64::from(b)));
        Box::new(move || {
            let mut out = [0; 16];
            for half in out.chunks_mut(8) {
                n = n.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mixed = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                half.copy_from_slice(&(mixed ^ (mixed >> 27)).to_le_bytes());
            }
            out
        })
    }

    /// The same with other bots, or none for a test that nobody may interrupt, and with a book of the
    /// test's own for the guest, so that no change to the ready-made ones moves it.
    fn live_trial_room_with(
        code: &str,
        hp: Option<u16>,
        bots: &[BotKind],
        book: Option<sim::Spellbook>,
    ) -> (RoomHost<Loopback>, Net, Net) {
        live_trial_room_set(code, bots, book, |cfg| cfg.hp = hp.unwrap_or(cfg.hp))
    }

    /// The same by rules that the host changes in the lobby.
    fn live_trial_room_set(
        code: &str,
        bots: &[BotKind],
        book: Option<sim::Spellbook>,
        change: impl FnOnce(&mut sim::MatchConfig),
    ) -> (RoomHost<Loopback>, Net, Net) {
        let mut room_host = RoomHost::new(
            RoomConfig::new(RoomCode(code.into()), RoomKind::Relay),
            same_every_run(code),
        );
        let mut host = connect_relay_peer(&mut room_host, code, "Morgana");
        let mut guest = connect_relay_peer(&mut room_host, code, "Hecate");
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        let (_, blob) = level_table().first().expect("starter level").clone();
        host.session.set_level(blob).unwrap();
        let mut cfg = host.session.lobby().unwrap().config.clone();
        cfg.mode = MatchMode::Live;
        change(&mut cfg);
        host.session.lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
        for bot in bots {
            host.session.lobby_op(LobbyOp::AddBot(*bot)).unwrap();
        }
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 16);
        if let Some(spellbook) = book {
            let seat = SeatId(1);
            let op = LobbyOp::SetSpellbook { seat, spellbook };
            guest.session.lobby_op(op).unwrap();
            pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        }
        host.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        guest.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        host.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 16);
        host.begin_match();
        guest.begin_match();
        assert!(host.is_live_match() && guest.is_live_match());
        (room_host, host, guest)
    }

    /// A real two-page Live Trial, saved through the actual client recording path and played
    /// back deterministically. Regression: a saved Live replay used to play back as zero ticks
    /// because the replay driver blocked on `Needs::All` instead of consuming its bundles.
    #[test]
    fn live_trial_replay_saves_and_plays_back_every_tick() {
        let (mut room_host, mut host, mut guest) =
            live_trial_room_with("RPLYLIVE", Some(900), &[], None);
        let mut now = wall_ms();
        let (mut a, mut b) = (HumanFrame::default(), HumanFrame::default());
        for _ in 0..300 {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut a);
            guest.step(16, &mut b);
            host.records.clear();
            guest.records.clear();
            if host.session.lockstep().map_or(0, |l| l.sim().tick_count()) >= 80 {
                break;
            }
        }
        assert!(host.session.lockstep().map_or(0, |l| l.sim().tick_count()) >= 40);
        // End the match for real: the guest concedes, so the host's team wins with an outcome.
        guest.session.concede(SeatId(1)).unwrap();
        for _ in 0..600 {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut a);
            guest.step(16, &mut b);
            host.records.clear();
            guest.records.clear();
            if host.finished() {
                break;
            }
        }
        assert!(host.finished(), "the conceded match must finish");
        let (end, hash) = {
            let ls = host.session.lockstep_mut().unwrap();
            assert!(
                ls.outcome().is_some() && ls.desync().is_none(),
                "a real result"
            );
            (ls.sim().tick_count(), ls.sim_mut().world.state_hash())
        };
        host.record_completed_replay();
        let file = crate::replay::latest_for_test();
        assert_eq!(file.summary.total_ticks, end);
        assert!(
            !file.replay.log.is_empty(),
            "the saved replay must carry the live bundle log"
        );
        // The player's way: save to a file, then re-open it through the real import path.
        let bytes = net::replay::encode_replay_file(&file).expect("encode replay file");
        let file = crate::replay::decode_replay_bytes(&bytes, &host.tables)
            .expect("re-open the downloaded replay file");
        let sim = crate::replay::build_sim_for_replay(&file.replay, &host.tables).unwrap();
        let mut viewer =
            net::replay::ReplayPlayer::new(file, sim, net::replay::KeyframeBudget::Desktop);
        assert!(viewer.index_all().done);
        assert_eq!(
            viewer.seek(end).unwrap(),
            end,
            "a saved Live replay must play every tick to the end, not stop at zero"
        );
        assert_eq!(
            viewer.sim_mut().state_hash(),
            hash,
            "replayed Live state must match the recorded match bit-for-bit"
        );

        // A tampered Live file is refused on the real import path, not played: a tick gap, and a
        // dynamic-roster (Open Session) join the viewer doesn't support.
        let base = crate::replay::latest_for_test();
        let mut gapped = base.clone();
        if let Some(proto::LogEntry::Bundle { first_tick, .. }) = gapped.replay.log.get_mut(1) {
            *first_tick = first_tick.saturating_add(100);
        }
        let gb = net::replay::encode_replay_file(&gapped).expect("encode gapped");
        assert!(
            crate::replay::decode_replay_bytes(&gb, &host.tables).is_err(),
            "a Live file with a tick gap must be refused on import"
        );
        let mut joined = base.clone();
        let seat_start = Box::new(joined.replay.start.seats[0].clone());
        if let Some(proto::LogEntry::Bundle { ctl, .. }) = joined.replay.log.get_mut(0) {
            ctl.push(proto::Ctl::SeatJoined {
                seat: SeatId(2),
                start: seat_start,
                at: None,
            });
        }
        let jb = net::replay::encode_replay_file(&joined).expect("encode joined");
        assert!(
            crate::replay::decode_replay_bytes(&jb, &host.tables).is_err(),
            "a Live file with a dynamic-roster join must be refused on import"
        );
    }

    /// A player who reloads mid Live Trial reconnects with its seat token and replays from the
    /// Start (the room gives a trial player the whole log, never a snapshot), so its recording is
    /// complete and saves a whole replay. Regression for Task 3 of the saved-replay fix.
    #[test]
    fn live_trial_reload_saves_a_complete_replay() {
        let (mut room_host, mut host, mut guest) =
            live_trial_room_with("RPLYRLD", Some(900), &[], None);
        let guest_token = guest.session.token().cloned().expect("guest seat token");
        let mut a = HumanFrame::default();
        let mut b = HumanFrame::default();
        let mut now = wall_ms();
        for _ in 0..200 {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut a);
            guest.step(16, &mut b);
            host.records.clear();
            guest.records.clear();
            if host.session.lockstep().map_or(0, |l| l.sim().tick_count()) >= 60 {
                break;
            }
        }

        // Reload the guest tab: a fresh page reconnecting with the stored seat token.
        let (peer_end, host_end) = Loopback::pair();
        assert!(room_host.accept(host_end).is_some());
        let mut reloaded = Net::new_with_token(
            Link::Remote,
            "RPLYRLD",
            "Hecate",
            TransportKind::Relay,
            Some(guest_token),
            once_transport(AnyTransport(Box::new(peer_end))),
        );
        pump_relay(&mut room_host, &mut [&mut host, &mut reloaded], 8);
        reloaded.begin_match();
        // Built from the replayed Start, the recording is already whole.
        assert!(
            reloaded
                .session
                .lockstep()
                .is_some_and(|l| l.recording_complete()),
            "a reloaded Live Trial player replays from Start, so its recording is complete"
        );

        // Catch up, then keep playing a little so it is live.
        for _ in 0..600 {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut a);
            reloaded.step(16, &mut b);
            host.records.clear();
            reloaded.records.clear();
            if !reloaded.catching_up()
                && reloaded
                    .session
                    .lockstep()
                    .map_or(0, |l| l.sim().tick_count())
                    >= 120
            {
                break;
            }
        }

        // End the match for real: the host concedes, so the reloaded player wins with an outcome
        // and saves its complete replay (a reload alone, with no result, is not saved).
        host.session.concede(SeatId(0)).unwrap();
        for _ in 0..600 {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut a);
            reloaded.step(16, &mut b);
            host.records.clear();
            reloaded.records.clear();
            if reloaded.finished() {
                break;
            }
        }
        assert!(
            reloaded.finished(),
            "the conceded match must finish for the reloaded player"
        );
        let ls = reloaded.session.lockstep().expect("reloaded lockstep");
        assert!(
            ls.outcome().is_some() && ls.desync().is_none(),
            "a real result"
        );
        assert!(
            ls.recording_complete(),
            "a reloaded Live Trial player replays from Start, so its recording is complete"
        );
        let end = ls.sim().tick_count();
        reloaded.record_completed_replay();
        assert!(
            crate::replay::has_latest_replay(),
            "a complete reload recording must be saved as a replay"
        );
        let file = crate::replay::latest_for_test();
        let bytes = net::replay::encode_replay_file(&file).expect("encode replay file");
        let file = crate::replay::decode_replay_bytes(&bytes, &reloaded.tables)
            .expect("re-open the downloaded replay file");
        let sim = crate::replay::build_sim_for_replay(&file.replay, &reloaded.tables).unwrap();
        let mut viewer =
            net::replay::ReplayPlayer::new(file, sim, net::replay::KeyframeBudget::Desktop);
        assert!(viewer.index_all().done);
        assert_eq!(
            viewer.seek(end).unwrap(),
            end,
            "the reloaded player's saved replay plays every tick to the end"
        );
    }

    /// A Live Trial that ends in a desync (no trustworthy result) is never offered or saved as a
    /// replay, even though the page holds the whole log from the Start.
    #[test]
    fn a_live_desync_is_not_offered_or_saved() {
        let (mut room_host, mut host, mut guest) =
            live_trial_room_with("RPLYDSY", Some(900), &[], None);
        let mut now = wall_ms();
        let (mut a, mut b) = (HumanFrame::default(), HumanFrame::default());
        for _ in 0..200 {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut a);
            guest.step(16, &mut b);
            host.records.clear();
            guest.records.clear();
            if host.session.lockstep().map_or(0, |l| l.sim().tick_count()) >= 40 {
                break;
            }
        }
        // The trial falls apart: a desync, with no outcome.
        host.session.lockstep_mut().unwrap().on_desync(0);
        assert!(host.finished(), "a desync finishes the match");
        assert!(
            host.session.lockstep().unwrap().outcome().is_none(),
            "a desync has no result"
        );
        assert!(
            host.session.lockstep().unwrap().recording_complete(),
            "the page still holds the whole log from the Start"
        );
        assert!(
            !host.post_match().is_some_and(|p| p.has_replay),
            "a Live desync must not be offered as a replay"
        );
        host.record_completed_replay();
        assert!(
            !crate::replay::has_latest_replay(),
            "a Live desync must not be saved"
        );
    }

    /// Turn-Based is untouched by the Live replay rules: a match that ended in a desync still
    /// saves and offers a replay, exactly as it does today.
    #[test]
    fn a_turn_based_desync_still_saves_a_replay() {
        let mut c = Core::new();
        quick_duel(&mut c, 0);
        for _ in 0..400 {
            c.tick(40);
            if with_net(|n| n.session.lockstep().map_or(0, |l| l.sim().tick_count())).unwrap_or(0)
                >= 30
            {
                break;
            }
        }
        with_net(|n| {
            assert!(!n.is_live_match(), "quick_duel is a Turn-Based match");
            n.session.lockstep_mut().unwrap().on_desync(0);
            assert!(n.session.lockstep().unwrap().desync().is_some());
            assert!(n.finished(), "a desync finishes the match");
            assert!(
                n.post_match().is_some_and(|p| p.has_replay),
                "a Turn-Based desync still offers a replay, as today"
            );
            n.record_completed_replay();
        })
        .unwrap();
        assert!(
            crate::replay::has_latest_replay(),
            "a Turn-Based desync replay is still saved, unchanged from today"
        );
    }

    /// Regression (Astra): a match too long to re-open (fits the 4 MiB file but not the 64 MiB
    /// decode budget — ~25 min, six seats) is not offered as a file or code; the share window
    /// opens to explain, and local Watch Replay still works. The log is built directly, not
    /// played, so the test stays fast.
    #[test]
    fn a_match_too_long_to_round_trip_is_not_offered_for_export() {
        let (mut room_host, mut host, mut guest) =
            live_trial_room_with("RPLYBIG", Some(900), &[], None);
        let mut a = HumanFrame::default();
        let mut b = HumanFrame::default();
        let mut now = wall_ms();
        for _ in 0..200 {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut a);
            guest.step(16, &mut b);
            host.records.clear();
            guest.records.clear();
            if host.session.lockstep().map_or(0, |l| l.sim().tick_count()) >= 40 {
                break;
            }
        }
        guest.session.concede(SeatId(1)).unwrap();
        for _ in 0..600 {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut a);
            guest.step(16, &mut b);
            host.records.clear();
            guest.records.clear();
            if host.finished() {
                break;
            }
        }
        host.record_completed_replay();
        // Pad the real recording directly to ~25 min of six-seat neutral bundles.
        let mut file = crate::replay::latest_for_test();
        let neutral = proto::Frames::encode(&[TickInput::default(); 2]);
        file.replay.log = (0..45_000u32)
            .map(|i| proto::LogEntry::Bundle {
                first_tick: i * 2,
                ctl: Vec::new(),
                inputs: vec![neutral.clone(); 6],
            })
            .collect();
        file.summary.total_ticks = 90_000;
        crate::replay::store_latest_replay(file, vec![SeatId(0)]);

        // Neither a code nor a file is offered; the share window opens to say why.
        let export = crate::replay::handle_replay_op(&ui::ReplayOp::ExportLatest, false);
        assert!(
            matches!(export.as_slice(), [UiAction::ReplayTooLongToShare]),
            "a match too long to re-open must not be exported: {export:?}"
        );
        let download = crate::replay::handle_replay_op(&ui::ReplayOp::DownloadFile, false);
        assert!(
            matches!(download.as_slice(), [UiAction::ReplayTooLongToShare]),
            "a match too long to re-open must not download a file: {download:?}"
        );
        // Local Watch Replay still works — it never needs to re-decode.
        let watch = crate::replay::handle_replay_op(&ui::ReplayOp::OpenLatest, false);
        assert!(
            matches!(watch.as_slice(), [UiAction::ReplayFacts(_)]),
            "Watch Replay must still open a too-long match locally: {watch:?}"
        );
    }

    /// A slow device (4 frames a second, found in a software-rendered P2P walk) keeps pace with
    /// the sequencer instead of drifting behind it: it never shows "catching up" and ends
    /// within a second of the room.
    #[test]
    fn live_trial_slow_frames_keep_pace_with_the_sequencer() {
        let (mut room_host, mut host, mut guest) = live_trial_room("LIVESLOW");
        let mut now = wall_ms();
        let (mut a, mut b) = (HumanFrame::default(), HumanFrame::default());
        for frame in 0..(30 * 4) {
            now += 250;
            room_host.pump(now);
            host.step(250, &mut a);
            guest.step(16, &mut b);
            host.records.clear();
            guest.records.clear();
            if host.finished() {
                break;
            }
            if frame > 8 {
                assert!(
                    !host.catching_up(),
                    "frame {frame}: the slow host fell behind"
                );
            }
        }
        let behind = host.session.lockstep().unwrap().live_buffered_ticks();
        assert!(
            behind <= sim::TICKS_PER_SECOND,
            "ticks behind the room: {behind}"
        );
    }

    /// The guest's jitter buffer drains back after a delivery hiccup instead of keeping the
    /// burst's depth as delay for the rest of the match (`live-netcode-options.md` P2a).
    #[test]
    fn live_trial_jitter_buffer_drains_after_a_hiccup() {
        let (mut room_host, mut host, mut guest) = live_trial_room("LIVEJIT");
        let mut now = wall_ms();
        let (mut a, mut b) = (HumanFrame::default(), HumanFrame::default());
        // Exactly 60 frames a second (17, 17, 16 ms): a buffer that plays one tick a frame
        // then neither grows nor shrinks on its own.
        let mut frame_no = 0usize;
        let mut depth = |frames: u32, stall_guest: bool, room_host: &mut RoomHost<Loopback>| {
            let mut sum = 0;
            for _ in 0..frames {
                let dt = [17, 17, 16][frame_no % 3];
                frame_no += 1;
                now += u64::from(dt);
                room_host.pump(now);
                host.step(dt, &mut a);
                if !stall_guest {
                    guest.step(dt, &mut b);
                }
                host.records.clear();
                guest.records.clear();
                sum += guest
                    .session
                    .lockstep()
                    .map_or(0, |l| l.live_buffered_ticks());
            }
            sum as f32 / frames as f32
        };
        let steady = depth(180, false, &mut room_host);
        // A 100 ms hiccup: the guest takes no frames while six ticks pile up behind it.
        let _ = depth(6, true, &mut room_host);
        let after = depth(60, false, &mut room_host);
        let settled = depth(120, false, &mut room_host);
        eprintln!(
            "JITTER buffer mean ticks: steady {steady:.2}, first second after {after:.2}, settled {settled:.2}"
        );
        assert!(
            settled <= steady + 0.75,
            "the buffer drains back: settled {settled:.2} vs steady {steady:.2} ticks"
        );
    }

    /// Live Trial on the real client driver (Live-3): two relay peers, the host driving an Easy
    /// and a Tactical bot. Bots move and cast through `LiveInput`, the post-match card records
    /// their damage, and both peers agree on every 120-tick live hash.
    #[test]
    fn live_trial_bots_move_cast_score_and_both_peers_agree() {
        let (mut room_host, mut host, mut guest) = live_trial_room("LIVEQA");
        {
            let hm = host.m.as_ref().unwrap();
            assert!(hm.live_bots[2].is_some() && hm.live_bots[3].is_some());
            assert!(hm.live_bots[0].is_none() && hm.live_bots[1].is_none());
            assert!(
                guest
                    .m
                    .as_ref()
                    .unwrap()
                    .live_bots
                    .iter()
                    .all(Option::is_none)
            );
        }
        let start_x = |sim: &Sim, seat: usize| {
            sim.artificers()
                .iter()
                .find(|w| w.seat == Some(SeatId(seat as u8)))
                .map(|w| w.pos.x)
        };
        let start: Vec<Option<i32>> = (0..4).map(|s| start_x(host.sim().unwrap(), s)).collect();
        let mut casts = [0u32; 4];
        // Damage the sim attributes to a bot seat, hitting someone else.
        let mut bot_hits = 0u32;
        let mut now = wall_ms();
        let mut human = HumanFrame::default();
        let mut guest_human = HumanFrame::default();
        let mut moved = [false; 4];
        // 40 s of 60 Hz frames on the room's clock.
        for _ in 0..(40 * 60) {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut human);
            guest.step(16, &mut guest_human);
            for net in [&host, &guest] {
                assert!(
                    !net.events
                        .iter()
                        .any(|e| matches!(e, SessionEvent::Error(proto::ErrorCode::RateLimited))),
                    "room refused Live Trial input"
                );
            }
            let sim = host.sim().unwrap();
            for seat in 0..4 {
                moved[seat] |= start_x(sim, seat) != start[seat];
            }
            let seats: Vec<Option<SeatId>> = sim.artificers().iter().map(|w| w.seat).collect();
            for (_, ev) in host.records.drain(..) {
                for e in ev {
                    if let SimEvent::Cast { artificer, .. } = e
                        && let Some(Some(seat)) = seats.get(usize::from(artificer.0))
                    {
                        casts[usize::from(seat.0)] += 1;
                    }
                    if let SimEvent::Damage {
                        artificer,
                        by: Some(by),
                        ..
                    } = e
                        && by.0 >= 2
                        && seats.get(usize::from(artificer.0)) != Some(&Some(by))
                    {
                        bot_hits += 1;
                    }
                }
            }
            guest.records.clear();
            if host.finished() {
                break;
            }
        }
        // The room's clock starts from real time, so exact outcomes vary run to run. Every bot
        // seat must act, and the bots must cast.
        for seat in [2, 3] {
            assert!(
                moved[seat] || casts[seat] > 0,
                "bot seat {seat} acts: {moved:?} {casts:?}"
            );
        }
        assert!(casts[2] + casts[3] > 0, "bots cast: {casts:?}");
        assert_eq!(casts[0] + casts[1], 0, "idle humans never cast");
        let score = &host.session.lockstep().unwrap().sim().score;
        let credited: u32 = [2, 3]
            .iter()
            .map(|&i| score.stats[i].dealt + score.stats[i].env)
            .sum();
        assert!(
            bot_hits == 0 || credited > 0,
            "the post-match card records bot damage ({bot_hits} hits): {:?}",
            score.stats
        );
        let (h, g) = (
            host.session.lockstep().unwrap().live_hash_trail().to_vec(),
            guest.session.lockstep().unwrap().live_hash_trail().to_vec(),
        );
        assert!(h.len() >= 10, "live hashes: {}", h.len());
        let n = h.len().min(g.len());
        assert_eq!(h[..n], g[..n], "peers agree on every live hash");
    }

    /// One host clicking a cast every so often while it renders a frame every `frame_ms`, the
    /// guest at 60 Hz, over a loopback relay. Each click's power tags it. With `early` the
    /// clicks and a 60 Hz timer go through the early input path (`early_input.rs`) between
    /// frames, and the frame path sees the same click at its next frame, as in a browser.
    /// Returns, per click, the ms from the click until the room's log reaches the guest, and
    /// how many casts with its tag the log holds. Clicks in the last second are left out.
    fn live_click_run(frame_ms: u64, early: bool) -> (Vec<u64>, Vec<u32>) {
        const RUN_MS: u64 = 12_000;
        let (mut room_host, mut host, mut guest) = live_trial_room_with_hp("EARLY1", Some(5_000));
        let base = wall_ms();
        let (mut a, mut b) = (HumanFrame::default(), HumanFrame::default());
        let seat = host.local_human_seat().unwrap();
        let (mut next_host, mut next_guest, mut last_step) = (0u64, 0u64, 0u64);
        let mut rng = 0x2545_F491u64;
        let mut next_click = 2_000u64;
        let mut clicks: Vec<(u8, u64)> = Vec::new(); // (tag, at)
        let mut unseen: Vec<u8> = Vec::new(); // clicked since the host's last frame
        let mut seen: Vec<Option<u64>> = Vec::new();
        let mut casts: Vec<u32> = Vec::new();
        let mut scanned = 0u32;
        crate::early_input::test_publish(true);
        for t in 0..RUN_MS {
            room_host.pump(base + t);
            if t == next_click && t < RUN_MS - 1_000 {
                let tag = clicks.len() as u8 + 1;
                clicks.push((tag, t));
                seen.push(None);
                casts.push(0);
                unseen.push(tag);
                if early {
                    // What the browser glue does: the UI model queues the cast, the early path
                    // marks the click taken and sends it with its power.
                    host.m.as_mut().unwrap().pending = Some(Act::Cast {
                        slot: 99,
                        power: 100,
                    });
                    crate::early_input::test_mark_click();
                    host.early_live(
                        Some((t - last_step) as u32),
                        live::EarlyInput {
                            power: Some(tag),
                            ..Default::default()
                        },
                    );
                }
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                // Every fourth click lands exactly as a frame starts.
                next_click = if clicks.len() % 4 == 3 {
                    next_host + frame_ms * 2
                } else {
                    t + frame_ms + 50 + rng % 200
                };
            }
            if early && t % 17 == 0 && t != last_step {
                host.early_live(Some((t - last_step) as u32), live::EarlyInput::default());
            }
            if t >= next_host {
                next_host = t + frame_ms;
                // The frame path sees each click once, at its next frame.
                for tag in unseen.drain(..) {
                    if crate::input::frame_casts_live_click() {
                        host.m.as_mut().unwrap().pending = Some(Act::Cast {
                            slot: 99,
                            power: tag,
                        });
                    }
                }
                crate::early_input::test_publish(true);
                host.step((t - last_step).max(1) as u32, &mut a);
                last_step = t;
                host.records.clear();
            }
            if t >= next_guest {
                next_guest = t + 17;
                guest.step(17, &mut b);
                guest.records.clear();
            }
            // Read what has arrived every millisecond: a step applies and compacts the log.
            guest.pump();
            let ls = guest.session.lockstep().unwrap();
            let log = ls.log();
            let base_seq = ls.next_seq() - log.len() as u32;
            for e in log
                .iter()
                .skip(scanned.max(base_seq).saturating_sub(base_seq) as usize)
            {
                if let proto::LogEntry::Bundle { inputs, .. } = e
                    && let Some(f) = inputs.get(usize::from(seat.0))
                {
                    for x in f.decode() {
                        if let Some(Act::Cast { slot: 99, power }) = x.act
                            && let Some(i) = clicks.iter().position(|c| c.0 == power)
                        {
                            casts[i] += 1;
                            seen[i].get_or_insert(t - clicks[i].1);
                        }
                    }
                }
            }
            scanned = ls.next_seq();
        }
        let delays = seen.iter().flatten().copied().collect();
        (delays, casts)
    }

    /// Live Trial input leaves between rendered frames (advisor, 2026-12-21): on a slow device
    /// a click reaches the room about as fast as on a 60 fps one, and every click casts exactly
    /// once, at every frame rate, including a click that lands as a frame starts. The room keeps
    /// its real per-connection limit.
    #[test]
    fn early_input_casts_each_click_once_and_sooner_on_slow_frames() {
        for frame_ms in [17u64, 100, 147] {
            let (early, casts) = live_click_run(frame_ms, true);
            assert!(
                casts.len() >= 25,
                "{frame_ms} ms frames: {} clicks",
                casts.len()
            );
            assert!(
                casts.iter().all(|&n| n == 1),
                "{frame_ms} ms frames: casts per click {casts:?}"
            );
            let p95 = pct(&early, 0.95);
            assert!(
                p95 <= 70,
                "{frame_ms} ms frames: click to room p95 {p95} ms"
            );
            if frame_ms >= 100 {
                // Measured (loopback relay): frame-only p50/p95 59/114 ms at 10 fps and 69/164
                // at 7 fps; early 22/32 and 15/31, as good as a 60 fps frame (22/40).
                let (late, _) = live_click_run(frame_ms, false);
                let (e50, l50) = (pct(&early, 0.5), pct(&late, 0.5));
                let l95 = pct(&late, 0.95);
                assert!(
                    e50 + 15 <= l50 && p95 + frame_ms / 3 <= l95,
                    "{frame_ms} ms frames: early p50/p95 {e50}/{p95} ms against frame-only {l50}/{l95}"
                );
            }
        }
    }

    /// Input delay against the render frame rate, with and without the early input path:
    /// prints click → room log at the guest, p50/p95, per frame rate (`live-netcode-options.md`
    /// §10).
    #[test]
    #[ignore = "measurement: run by hand with --run-ignored only --no-capture"]
    fn input_delay_against_frame_rate() {
        for frame_ms in [17u64, 55, 100, 147] {
            let (late, _) = live_click_run(frame_ms, false);
            let (early, _) = live_click_run(frame_ms, true);
            eprintln!(
                "FPS host frame {frame_ms} ms ({:.0} fps): click->room seen frame-only p50 {} p95 {} ms, early p50 {} p95 {} ms",
                1000.0 / frame_ms as f64,
                pct(&late, 0.5),
                pct(&late, 0.95),
                pct(&early, 0.5),
                pct(&early, 0.95),
            );
        }
    }

    /// Pick-anywhere respawn on the real client driver (SIM 32): when a human's Artificer is down
    /// with its window open, a queued pick travels as `Act::Respawn` through the relay, places
    /// it there long before the fallback would, and both peers agree on every live hash.
    #[test]
    fn live_trial_human_pick_drops_in_over_the_relay() {
        verify_live_pick(false);
    }

    #[test]
    fn live_trial_pick_leaves_even_on_a_frame_without_a_tick() {
        verify_live_pick(true);
    }

    /// Two pages in a Live Trial without bots, and the host just knocked out by its own spell. With one
    /// health each the first damage of any kind does it.
    fn host_knocked_out(code: &str) -> (RoomHost<Loopback>, Net, Net, Rc<std::cell::Cell<u64>>) {
        let clock = Rc::new(std::cell::Cell::new(0u64));
        EMULATED_CLOCK.set(Some((1_000_000, Rc::clone(&clock))));
        let (mut room, mut host, mut guest) = live_trial_room_with(code, Some(1), &[], None);
        let mut feet = HumanFrame {
            aim: 49_152,
            ..HumanFrame::default()
        };
        for frame in 0..1_800 {
            clock.set(clock.get() + 16);
            room.pump(wall_ms());
            if frame % 6 == 0
                && let Some(m) = host.m.as_mut()
            {
                m.pending = Some(Act::Cast { slot: 6, power: 20 });
            }
            host.step(16, &mut feet);
            guest.step(16, &mut HumanFrame::default());
            host.records.clear();
            guest.records.clear();
            if down_ticks(&host) > 0 {
                host.m.as_mut().unwrap().pending = None;
                return (room, host, guest, clock);
            }
        }
        panic!("the host never knocked itself out");
    }

    /// Ticks until the room places this page's own player, 0 while they stand.
    fn down_ticks(net: &Net) -> u16 {
        let seat = net.local_human_seat();
        let sim = net.sim().unwrap();
        (sim.artificers().iter())
            .find(|w| w.seat == seat)
            .and_then(|w| sim.live_life(w.id))
            .map_or(0, |l| l.down)
    }

    /// Plays on until the host stands again: how many ticks after the knockout, whether the room had
    /// to place them, and whether "Not safe there" was ever shown. `page` stands for what a
    /// drawn page does before each step.
    fn until_placed(
        (mut room, mut host, mut guest, clock): (
            RoomHost<Loopback>,
            Net,
            Net,
            Rc<std::cell::Cell<u64>>,
        ),
        mut page: impl FnMut(&mut Net, &mut Net, u32),
    ) -> (u32, bool, bool) {
        let out_at = host.sim().unwrap().tick_count() + u32::from(down_ticks(&host))
            - u32::from(sim::DOWN_TOTAL_TICKS);
        let me = host.local_human_seat().unwrap();
        let mut complained = false;
        for frame in 0..900 {
            clock.set(clock.get() + 16);
            room.pump(wall_ms());
            page(&mut host, &mut guest, frame);
            host.step(16, &mut HumanFrame::default());
            guest.step(16, &mut HumanFrame::default());
            guest.records.clear();
            complained |= host.refused_pick().is_some();
            for (_, events) in std::mem::take(&mut host.records) {
                for e in events {
                    if let SimEvent::Respawned {
                        artificer,
                        fallback,
                        ..
                    } = e
                        && artificer.0 == me.0
                    {
                        EMULATED_CLOCK.set(None);
                        let now = host.sim().unwrap().tick_count();
                        return (now - out_at, fallback, complained);
                    }
                }
            }
        }
        panic!("nobody was placed");
    }

    /// Five seconds after the knockout, give or take the way to the room and back.
    fn early(ticks: u32) -> bool {
        (300..340).contains(&ticks)
    }

    /// Ten seconds, as the room does it by itself.
    fn late(ticks: u32) -> bool {
        (598..=606).contains(&ticks)
    }

    /// Exercise the plugin, not just the candidate selection. Forgetting
    /// to schedule the draw system must fail this test.
    #[test]
    fn respawn_plugin_draws_one_touch_outline_and_retires_it_on_tap() {
        use crate::camera::CameraRig;
        use crate::pointer::Pointer;
        use crate::respawn_pick::{LandingOutline, RespawnPickPlugin};
        use bevy::prelude::{Assets, Font, Vec2};
        let mut c = Core::with_mode(Mode::Real);
        c.shell.set_layout(ui::LayoutMode::CompactTouch);
        crate::ui_view::core::with(|core| *core = c);
        let (mut room, mut host, mut guest, clock) = host_knocked_out("OUTLINES");
        for _ in 0..300 {
            if host.local_pick().is_some() {
                break;
            }
            clock.set(clock.get() + 16);
            room.pump(wall_ms());
            host.step(16, &mut HumanFrame::default());
            guest.step(16, &mut HumanFrame::default());
        }
        let me = host.local_pick().expect("open pick");
        let sim = host.sim().unwrap();
        let mut spots = Vec::new();
        sim.respawn_spots(me, &mut spots);
        assert!(!spots.is_empty());
        let mut actors = crate::game::Actors::default();
        actors.size = sim.size();
        actors.match_generation = host.generation;
        NET.with(|n| *n.borrow_mut() = Some(host));
        let mut app = App::new();
        app.init_resource::<Assets<Font>>();
        let fonts = crate::fonts::Fonts::add(&mut app.world_mut().resource_mut::<Assets<Font>>());
        app.add_plugins(bevy::input::InputPlugin)
            .init_resource::<crate::input::InputGate>()
            .init_resource::<Pointer>()
            .insert_resource(actors)
            .insert_resource(fonts)
            .insert_resource(CameraRig::for_test(Vec2::ZERO, 1., Vec2::new(667., 375.)))
            .add_plugins(RespawnPickPlugin);
        let count = |app: &mut App| {
            app.update();
            let world = app.world_mut();
            world.query::<&LandingOutline>().iter(world).count()
        };
        assert_eq!(count(&mut app), 1);
        app.world_mut().resource_mut::<Pointer>().arena_tap = Some(Vec2::new(333., 188.));
        assert_eq!(count(&mut app), 0);
        assert_eq!(count(&mut app), 0);
        NET.with(|n| *n.borrow_mut() = None);
        EMULATED_CLOCK.set(None);
    }

    #[test]
    fn live_trial_whoever_does_nothing_is_dropped_in_where_the_room_would() {
        let game = host_knocked_out("IDLEDROP");
        let mut sent = None;
        let (ticks, by_the_room, _) = until_placed(game, |host, _, _| {
            host.watch_idle(false);
            if let Some(Act::Respawn { x, y }) = host.m.as_ref().unwrap().pending {
                let sim = host.sim().unwrap();
                let me = host.local_pick().unwrap();
                assert_eq!((x, y), sim.respawn_fallback(me), "the safest place");
                assert!(sent.is_none(), "one pick is enough");
                sent = Some((x, y));
            }
            let due = host.dropping_in();
            assert_eq!(due.is_some(), host.local_pick().is_some());
            assert_eq!(due, due.map(|_| down_ticks(host).saturating_sub(300)));
            if let Some(at) = sent {
                assert_eq!(
                    host.drop_place().unwrap_or(at),
                    at,
                    "the marker stays there"
                );
            }
        });
        assert!(
            early(ticks) && !by_the_room,
            "after {ticks} ticks, by the room: {by_the_room}"
        );
        assert!(sent.is_some());
    }

    /// The marker stands where the page will put the player, wherever the mouse was left. As soon as they
    /// move it, it follows the mouse again. A phone has no marker before the first tap.
    #[test]
    fn live_trial_the_marker_shows_where_the_page_will_drop_the_player_in() {
        use crate::camera::CameraRig;
        use crate::pointer::Pointer;
        use crate::respawn_pick::Ghost;
        use bevy::prelude::*;
        for layout in [ui::LayoutMode::Desktop, ui::LayoutMode::CompactTouch] {
            let (mut room, mut host, mut guest, clock) = host_knocked_out("IDLEMARK");
            while host.local_pick().is_none() {
                clock.set(clock.get() + 16);
                room.pump(wall_ms());
                host.watch_idle(false);
                host.step(16, &mut HumanFrame::default());
                guest.step(16, &mut HumanFrame::default());
            }
            let me = host.local_pick().unwrap();
            let sim = host.sim().unwrap();
            let (size, place) = (sim.size(), sim.respawn_fallback(me));
            crate::ui_view::core::with(|c| c.shell.model.set_layout(layout));
            NET.with(|n| *n.borrow_mut() = Some(host));
            let mut app = App::new();
            let mut actors = crate::game::Actors::default();
            actors.size = size;
            let view = Vec2::new(1280., 720.);
            let mut pointer = Pointer::default();
            if layout == ui::LayoutMode::Desktop {
                pointer.mouse.pos = Some(Vec2::new(640., 360.));
            }
            app.insert_resource(actors)
                .insert_resource(CameraRig::for_test(Vec2::ZERO, 1., view))
                .insert_resource(pointer)
                .init_resource::<crate::input::InputGate>()
                .add_systems(Update, crate::respawn_pick::pick);
            let marker = |app: &mut App| {
                app.update();
                let world = app.world_mut();
                let mut ghosts = world.query_filtered::<(&Transform, &Visibility), With<Ghost>>();
                let (at, seen) = ghosts.iter(world).next()?;
                (*seen != Visibility::Hidden).then(|| {
                    // Back to the feet it stands for, to within a cell of rounding.
                    let x = at.translation.x + f32::from(size.0) / 2.;
                    let y = f32::from(size.1) / 2. - at.translation.y + 6.;
                    (x, y)
                })
            };
            let near = |(x, y): (f32, f32)| {
                (x - f32::from(place.0)).abs() <= 2. && (y - f32::from(place.1)).abs() <= 4.
            };
            let shown = marker(&mut app);
            match layout {
                ui::LayoutMode::Desktop => {
                    let at = shown.expect("a marker");
                    assert!(near(at), "at {at:?}, the page will use {place:?}");
                    // The player moves the mouse.
                    with_net(|n| n.watch_idle(true));
                    let at = marker(&mut app).expect("a marker");
                    assert!(!near(at), "still at {at:?}");
                }
                _ => assert_eq!(shown, None),
            }
            EMULATED_CLOCK.set(None);
            NET.with(|n| *n.borrow_mut() = None);
        }
    }

    /// One look around, or a key that is still down from before the knockout, and the player has all the
    /// time there is.
    #[test]
    fn live_trial_whoever_does_anything_keeps_the_whole_time_to_choose() {
        for (case, first, last) in [("moves once", 30, 30), ("holds a key", 0, 900)] {
            let game = host_knocked_out("IDLEMOVE");
            let (ticks, by_the_room, _) = until_placed(game, |host, _, frame| {
                host.watch_idle((first..=last).contains(&frame));
                assert!(
                    frame < 30 || host.dropping_in().is_none(),
                    "{case}: no such prompt"
                );
                assert!(host.m.as_ref().unwrap().pending.is_none(), "{case}");
            });
            assert!(
                late(ticks) && by_the_room,
                "{case}: placed after {ticks} ticks"
            );
        }
    }

    /// Moving at the very last moment still stops it.
    #[test]
    fn live_trial_a_late_move_stops_the_drop() {
        let game = host_knocked_out("IDLELATE");
        let (ticks, by_the_room, _) = until_placed(game, |host, _, _| {
            let down = down_ticks(host);
            host.watch_idle((301..=310).contains(&down));
        });
        assert!(late(ticks) && by_the_room, "placed after {ticks} ticks");
    }

    /// The place is taken when the pick arrives. The page tries again without a word.
    #[test]
    fn live_trial_a_refused_drop_is_tried_again_quietly() {
        let game = host_knocked_out("IDLETAKEN");
        let mut tries = 0;
        let (ticks, by_the_room, complained) = until_placed(game, |host, _, _| {
            host.watch_idle(false);
            let (_, bottom) = host.sim().unwrap().size();
            if let Some(Act::Respawn { x, y }) = host.m.as_mut().unwrap().pending.as_mut() {
                tries += 1;
                if tries == 1 {
                    // Nowhere to stand within reach of there.
                    (*x, *y) = (0, bottom - 1);
                }
            }
        });
        assert_eq!(tries, 2);
        assert!(
            (330..380).contains(&ticks) && !by_the_room,
            "after {ticks} ticks"
        );
        assert!(!complained, "the player did not pick anything");
    }

    /// Nobody draws a hidden page, so nothing watches its player, and the room places them as ever.
    #[test]
    fn live_trial_a_hidden_page_leaves_it_to_the_room() {
        let game = host_knocked_out("IDLEHIDDEN");
        let (ticks, by_the_room, _) = until_placed(game, |_, _, _| {});
        assert!(late(ticks) && by_the_room, "placed after {ticks} ticks");
    }

    /// Hidden at the knockout and shown again after more than five seconds: looking again counts as
    /// doing something, so the player isn't dropped in under their eyes.
    #[test]
    fn live_trial_whoever_comes_back_to_the_page_can_still_choose() {
        let game = host_knocked_out("IDLEBACK");
        let (ticks, by_the_room, _) = until_placed(game, |host, _, _| {
            if (1..=250).contains(&down_ticks(host)) {
                host.watch_idle(false);
                assert!(host.dropping_in().is_none());
            }
        });
        assert!(late(ticks) && by_the_room, "placed after {ticks} ticks");
    }

    /// Each page looks after its own player only: the other one doing nothing is no reason to drop
    /// this one in, and the other way round.
    #[test]
    fn live_trial_a_page_drops_in_nobody_but_its_own_player() {
        let game = host_knocked_out("IDLEOTHER");
        let (ticks, by_the_room, _) = until_placed(game, |host, guest, _| {
            host.watch_idle(true);
            guest.watch_idle(false);
            for net in [&*host, &*guest] {
                assert!(net.m.as_ref().unwrap().pending.is_none());
            }
            assert!(guest.dropping_in().is_none());
        });
        assert!(late(ticks) && by_the_room, "placed after {ticks} ticks");
    }

    /// A page without a player of its own in the match only watches.
    #[test]
    fn live_trial_a_watching_page_drops_nobody_in() {
        let (mut room, mut host, mut guest, clock) = host_knocked_out("IDLEWATCH");
        guest.m.as_mut().unwrap().local.clear();
        assert_eq!(guest.local_human_seat(), None);
        for _ in 0..420 {
            clock.set(clock.get() + 16);
            room.pump(wall_ms());
            guest.watch_idle(false);
            assert!(guest.m.as_ref().unwrap().pending.is_none() && guest.dropping_in().is_none());
            host.step(16, &mut HumanFrame::default());
            guest.step(16, &mut HumanFrame::default());
        }
        EMULATED_CLOCK.set(None);
    }

    fn verify_live_pick(on_zero_tick: bool) {
        // One HP each: the first damage of any kind is a knockout, on any map.
        let (mut room_host, mut host, mut guest) = live_trial_room_with_hp("LIVEPICK", Some(1));
        let mut now = wall_ms();
        let (mut a, mut b) = (HumanFrame::default(), HumanFrame::default());
        // (peer: 0 host / 1 guest, artificer, picked feet, frames since the pick)
        let mut picked: Option<(usize, sim::ArtificerId, (u16, u16), u32)> = None;
        let mut placed = None;
        let mut due = 0;
        // The host's human also casts at its own feet, so a knockout never waits on the bots.
        a.aim = 49_152;
        for frame in 0..(60 * 60) {
            now += 16;
            room_host.pump(now);
            if picked.is_none()
                && frame % 6 == 0
                && host.local_pick().is_none()
                && let Some(m) = host.m.as_mut()
            {
                m.pending = Some(Act::Cast { slot: 6, power: 20 });
            }
            host.step(16, &mut a);
            guest.step(16, &mut b);
            if picked.is_none() {
                for (peer, net) in [&mut host, &mut guest].into_iter().enumerate() {
                    let Some(me) = net.local_pick() else {
                        continue;
                    };
                    let sim = net.sim().unwrap();
                    let mut spots = Vec::new();
                    sim.respawn_spots(me, &mut spots);
                    let fallback = sim.respawn_fallback(me);
                    let spot = spots
                        .iter()
                        .rev()
                        .find(|s| (s.x, s.y) != fallback)
                        .copied()
                        .unwrap_or(spots[0]);
                    let remaining = sim.live_life(me).unwrap().down;
                    assert_eq!(net.bridge_respawn()["down"], remaining);
                    due = sim.tick_count() + u32::from(remaining);
                    net.queue_respawn(spot.x, spot.y);
                    if on_zero_tick {
                        // No ordinary input sample or elapsed time is available.
                        // The pending action still needs to leave on this frame.
                        net.step_live(0, &mut HumanFrame::default());
                        assert!(net.m.as_ref().unwrap().pending.is_none());
                    }
                    picked = Some((peer, me, (spot.x, spot.y), 0));
                    break;
                }
            } else if let Some((peer, me, _, frames)) = picked.as_mut() {
                *frames += 1;
                let net = if *peer == 0 { &host } else { &guest };
                for (_, ev) in &net.records {
                    for e in ev {
                        if let SimEvent::Respawned {
                            artificer,
                            fallback,
                            at,
                        } = *e
                            && artificer == *me
                        {
                            placed = Some((fallback, at, *frames));
                        }
                    }
                }
            }
            host.records.clear();
            guest.records.clear();
            if placed.is_some() || host.finished() {
                break;
            }
        }
        let diag = |net: &Net| {
            net.sim().map(|s| {
                (
                    s.tick_count(),
                    s.artificers()
                        .iter()
                        .map(|w| (w.seat, s.live_life(w.id)))
                        .collect::<Vec<_>>(),
                )
            })
        };
        let (seat, _, feet, _) = picked.unwrap_or_else(|| {
            panic!(
                "a human was knocked out and could pick: finished {}, host {:?}, guest {:?}, guest catching up {}",
                host.finished(),
                diag(&host),
                diag(&guest),
                guest.catching_up()
            )
        });
        let (fallback, at, frames) = placed.expect("the picked Artificer was placed");
        let state = if seat == 0 {
            host.bridge_respawn()
        } else {
            guest.bridge_respawn()
        };
        assert_eq!(state["placement"]["fallback"], fallback);
        assert!(
            state["placement"]["tick"]
                .as_u64()
                .is_some_and(|t| t > 0 && t <= u64::from(due))
        );
        assert_eq!(state["down"], 0);
        assert!(!fallback, "placed by the pick, not the fallback");
        assert!(
            frames < 2 * 60,
            "placed within 2 s of the pick, not after the window: {frames} frames"
        );
        assert!(
            (at.x - i32::from(feet.0)).abs() <= 16,
            "near the pick: {at:?} vs feet {feet:?}"
        );
        // Let both peers reach the next live hash, then compare.
        for _ in 0..(3 * 60) {
            now += 16;
            room_host.pump(now);
            host.step(16, &mut a);
            guest.step(16, &mut b);
            host.records.clear();
            guest.records.clear();
        }
        let (h, g) = (
            host.session.lockstep().unwrap().live_hash_trail().to_vec(),
            guest.session.lockstep().unwrap().live_hash_trail().to_vec(),
        );
        let n = h.len().min(g.len());
        assert!(n >= 2, "live hashes: {n}");
        assert_eq!(h[..n], g[..n], "peers agree on every live hash");
        for peer in [&host, &guest] {
            let count = peer
                .session
                .lockstep()
                .unwrap()
                .log()
                .iter()
                .filter_map(|entry| match entry {
                    proto::LogEntry::Bundle { inputs, .. } => inputs.get(seat),
                    _ => None,
                })
                .flat_map(|frames| frames.decode())
                .filter(|t| matches!(t.act, Some(Act::Respawn { .. })))
                .count();
            assert_eq!(count, 1, "one click must produce one logged action");
        }
    }

    /// The same tokens and the same match every time.
    fn fixed_entropy(seed: u64) -> Box<dyn FnMut() -> [u8; 16]> {
        let mut drawn = seed * 1_000;
        Box::new(move || {
            drawn += 1;
            let mut out = [0; 16];
            out[..8].copy_from_slice(&splitmix(drawn).to_le_bytes());
            out[8..].copy_from_slice(&splitmix(!drawn).to_le_bytes());
            out
        })
    }

    /// A page and a desktop build of one `sim_id` can ship different versions of a map. The host's bytes
    /// go to everybody, so all start from the same places, whoever joins and whoever comes back.
    #[test]
    fn a_match_is_played_on_the_hosts_version_of_a_map() {
        let mut room = RoomHost::new(
            RoomConfig::new(RoomCode("NEWMAP".into()), RoomKind::Relay),
            fixed_entropy(5),
        );
        let mut host = connect_relay_peer(&mut room, "NEWMAP", "Morgana");
        let mut guest = connect_relay_peer(&mut room, "NEWMAP", "Hecate");
        pump_relay(&mut room, &mut [&mut host, &mut guest], 8);
        // The host's build starts duels on a built-in map from two other places of it.
        let mut level = content::LevelData::from_blob(&level_table()[0].1).unwrap();
        level.meta.spawns.swap(0, 2);
        level.meta.spawns.swap(1, 3);
        let places = [level.meta.spawns[0], level.meta.spawns[1]];
        let theirs = level.to_blob().unwrap();
        assert!(level_table().iter().all(|(_, blob)| *blob != theirs));
        host.session.set_level(theirs).unwrap();
        pump_relay(&mut room, &mut [&mut host, &mut guest], 16);
        host.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        guest.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_relay(&mut room, &mut [&mut host, &mut guest], 8);
        host.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room, &mut [&mut host, &mut guest], 16);
        host.begin_match();
        guest.begin_match();
        for net in [&host, &guest] {
            for (it, place) in net.sim().unwrap().artificers().iter().zip(places) {
                assert!(
                    (it.pos.x - i32::from(place[0])).abs() <= 2,
                    "{it:?} {place:?}"
                );
            }
        }

        // Every tick that both have been at must be the same world. How many there were.
        let play = |room: &mut RoomHost<Loopback>, a: &mut Net, b: &mut Net| {
            let mut humans = [HumanFrame::default(), HumanFrame::default()];
            let mut seen = [const { std::collections::BTreeMap::new() }; 2];
            for n in 0..1_400 {
                room.pump(wall_ms());
                for (k, net) in [&mut *a, &mut *b].into_iter().enumerate() {
                    humans[k].buttons = if n % 90 < 45 { sim::buttons::RIGHT } else { 0 };
                    humans[k].end_turn = n % 120 == 119
                        && net.human_turn()
                        && net
                            .sim()
                            .is_some_and(|s| s.turn().phase == TurnPhase::Action);
                    net.step(16, &mut humans[k]);
                    let sim = net.sim().unwrap();
                    seen[k].insert(sim.tick_count(), sim.clone().state_hash());
                }
            }
            let both = seen[0].iter().filter(|(t, _)| seen[1].contains_key(t));
            both.inspect(|(t, hash)| assert_eq!(seen[1].get(t), Some(*hash), "tick {t}"))
                .count()
        };
        assert!(play(&mut room, &mut host, &mut guest) > 300);
        assert!(host.sim().unwrap().turn().turn >= 2, "a few turns");

        // Somebody who comes back with nothing but the seat gets the bytes and the log again.
        let token = guest.session.token().cloned().unwrap();
        drop(guest);
        let (end, far_end) = Loopback::pair();
        assert!(room.accept(far_end).is_some());
        let mut back = Net::new_with_token(
            Link::Remote,
            "NEWMAP",
            "Hecate",
            TransportKind::Relay,
            Some(token),
            once_transport(AnyTransport(Box::new(end))),
        );
        for _ in 0..40 {
            pump_relay(&mut room, &mut [&mut host, &mut back], 8);
        }
        back.begin_match();
        assert!(play(&mut room, &mut host, &mut back) > 300);
    }

    /// Two bots in a row think a little every frame: the match goes on for everybody meanwhile,
    /// and when their client leaves in the middle of a thought, the next owner's bot acts.
    #[test]
    fn thinking_bots_hold_nobody_up_and_survive_a_change_of_owner() {
        let clock = Rc::new(std::cell::Cell::new(0u64));
        EMULATED_CLOCK.set(Some((1_000_000, Rc::clone(&clock))));
        let mut room_host = RoomHost::new(
            RoomConfig::new(RoomCode("THINKS".into()), RoomKind::Relay),
            fixed_entropy(5),
        );
        let mut host = connect_relay_peer(&mut room_host, "THINKS", "Morgana");
        let mut guest = connect_relay_peer(&mut room_host, "THINKS", "Hecate");
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        let (_, blob) = level_table().first().expect("starter level").clone();
        host.session.set_level(blob).unwrap();
        let mut cfg = host.session.lobby().unwrap().config.clone();
        cfg.mode = MatchMode::FreeForAll;
        host.session.lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
        for _ in 0..2 {
            host.session
                .lobby_op(LobbyOp::AddBot(BotKind::Tactical))
                .unwrap();
        }
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 16);
        host.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        guest.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        host.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 16);
        host.begin_match();
        guest.begin_match();
        // Slow enough that no plan is ready on time.
        host.think_pieces = 8;
        guest.think_pieces = 200;

        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        let mut casts = [0; 4];
        let (mut stood, mut longest_gap, mut gap) = (0, 0, 0);
        let mut left_in_thought = false;
        let mut acted_after = false;
        for _ in 0..12_000 {
            clock.set(clock.get() + 16);
            room_host.pump(wall_ms());
            let before = guest.sim().map(Sim::tick_count);
            let mut peers = vec![(&mut guest, 1)];
            if !left_in_thought {
                peers.insert(0, (&mut host, 0));
            }
            for (net, i) in peers {
                humans[i].end_turn = net.human_turn()
                    && net
                        .sim()
                        .is_some_and(|s| s.turn().phase == TurnPhase::Action);
                net.step(16, &mut humans[i]);
            }
            let turn = guest.sim().unwrap().turn();
            let bots_turn =
                turn.phase == TurnPhase::Action && matches!(turn.active_seat, Some(SeatId(2 | 3)));
            if bots_turn && !left_in_thought {
                stood += 1;
                gap = if guest.sim().map(Sim::tick_count) == before {
                    gap + 1
                } else {
                    0
                };
                longest_gap = longest_gap.max(gap);
            }
            let seats: Vec<_> = guest
                .sim()
                .unwrap()
                .artificers()
                .iter()
                .map(|w| (w.id, w.seat))
                .collect();
            for (_, evs) in guest.records.drain(..) {
                for ev in evs {
                    if let SimEvent::Cast { artificer, .. } = ev
                        && let Some((_, Some(seat))) = seats.iter().find(|(id, _)| *id == artificer)
                    {
                        casts[usize::from(seat.0)] += 1;
                        acted_after |= left_in_thought && seat.0 >= 2;
                    }
                }
            }
            host.records.clear();
            let thinking = host.m.as_ref().and_then(|m| m.mind.as_ref());
            if !left_in_thought
                && casts[2] > 0
                && casts[3] > 0
                && bots_turn
                && thinking.is_some_and(|m| m.stage_name() == "planning")
            {
                host.session.concede(SeatId(0)).unwrap();
                pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
                assert!(
                    host.m.as_ref().unwrap().bots.iter().all(Option::is_none),
                    "the room gave the bots away"
                );
                host.session.leave();
                host.pump();
                left_in_thought = true;
            }
            if acted_after || guest.finished() {
                break;
            }
        }
        println!("casts {casts:?}, stood {stood} frames, longest gap {longest_gap}");
        assert!(
            left_in_thought,
            "both bots cast, then the host left: {casts:?}"
        );
        assert!(
            acted_after,
            "the new owner's bot acts: {}",
            guest.state_json()
        );
        // Inputs travel in batches of four ticks.
        assert!(
            longest_gap <= 8,
            "the other player's match stood still for {longest_gap} frames"
        );
    }

    /// The page is hidden, and the browser wakes it once a second.
    #[test]
    fn a_hidden_host_still_plays_its_bots_turn() {
        // The room allows so many messages a second, and a hidden page sends in bursts.
        let clock = Rc::new(std::cell::Cell::new(0u64));
        EMULATED_CLOCK.set(Some((1_000_000, Rc::clone(&clock))));
        let mut room_host = RoomHost::new(
            RoomConfig::new(RoomCode("HIDDEN".into()), RoomKind::Relay),
            fixed_entropy(5),
        );
        let mut host = connect_relay_peer(&mut room_host, "HIDDEN", "Morgana");
        let mut guest = connect_relay_peer(&mut room_host, "HIDDEN", "Hecate");
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        let (_, blob) = level_table().first().expect("starter level").clone();
        host.session.set_level(blob).unwrap();
        let mut cfg = host.session.lobby().unwrap().config.clone();
        cfg.mode = MatchMode::FreeForAll;
        host.session.lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
        host.session
            .lobby_op(LobbyOp::AddBot(BotKind::Tactical))
            .unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 16);
        host.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        guest.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        host.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 16);
        host.begin_match();
        guest.begin_match();
        // About what ten slices of 8 ms do in a second.
        host.think_pieces = 100;

        // Both players pass. The host's page is hidden as soon as its own turn is over.
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        let (mut hidden, mut hosts_turn_over) = (false, false);
        let (mut seen, mut bot_ms) = (Vec::new(), 0);
        for frame in 0..6_000 {
            clock.set(clock.get() + 16);
            room_host.pump(wall_ms());
            for (net, human) in [&mut host, &mut guest].into_iter().zip(&mut humans) {
                human.end_turn = net.human_turn()
                    && net
                        .sim()
                        .is_some_and(|s| s.turn().phase == TurnPhase::Action);
            }
            let turn = guest.sim().unwrap().turn();
            hosts_turn_over |= turn.active_seat == Some(SeatId(0));
            hidden |= hosts_turn_over && turn.active_seat != Some(SeatId(0));
            if !hidden {
                host.step(16, &mut humans[0]);
            } else if frame % 60 == 0 {
                host.step_hidden(1_000);
                assert!(host.records.is_empty());
            } else {
                host.pump();
            }
            guest.step(16, &mut humans[1]);
            if hidden && turn.active_seat == Some(SeatId(2)) && turn.phase == TurnPhase::Action {
                bot_ms += 16;
            }
            for (_, ev) in guest.records.drain(..) {
                seen.extend(ev);
            }
            if hidden && turn.turn >= 5 {
                break;
            }
        }
        assert!(
            seen.iter().any(|e| matches!(e, SimEvent::Cast { .. })),
            "the bot cast"
        );
        println!("the bot took {bot_ms} ms");
        assert!((1..15_000).contains(&bot_ms), "it took {bot_ms} ms");
    }

    #[test]
    fn dynamic_bot_ownership_sync_creates_and_clears_bots_on_migration() {
        let mut room_host = RoomHost::new(
            RoomConfig::new(RoomCode("Q5SYNC".into()), RoomKind::Relay),
            entropy(),
        );
        let mut host = connect_relay_peer(&mut room_host, "Q5SYNC", "Morgana");
        let mut guest = connect_relay_peer(&mut room_host, "Q5SYNC", "Hecate");
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);

        let (_, blob) = level_table().first().expect("starter level").clone();
        host.session.set_level(blob).unwrap();
        let mut cfg = host.session.lobby().unwrap().config.clone();
        cfg.mode = MatchMode::FreeForAll;
        host.session.lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
        host.session
            .lobby_op(LobbyOp::AddBot(BotKind::Easy))
            .unwrap();
        host.session
            .lobby_op(LobbyOp::AddBot(BotKind::Tactical))
            .unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 16);

        host.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        guest.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);

        host.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 16);

        assert!(host.session.lockstep().is_some());
        assert!(guest.session.lockstep().is_some());
        host.begin_match();
        guest.begin_match();

        // League order is independent of the number of human seats. The
        // canonical book is available on both peers before any migration.
        for net in [&host, &guest] {
            let books = net.books();
            for i in [2, 3] {
                let catalog = real_catalog();
                let expected = if agent::league_bots_enabled() {
                    &league_roster()[i - 2].0
                } else {
                    &catalog.presets[i % catalog.presets.len()]
                };
                assert_eq!(&books[i], expected);
            }
        }
        // Initially Host owns seats 0, 2, 3 and drives both bots; Guest owns only seat 1.
        {
            let hm = host.m.as_ref().unwrap();
            assert_eq!(hm.local, vec![SeatId(0), SeatId(2), SeatId(3)]);
            assert!(hm.bots[0].is_none() && hm.bots[1].is_none());
            assert!(hm.bots[2].is_some() && hm.bots[3].is_some());
        }
        {
            let gm = guest.m.as_mut().unwrap();
            assert_eq!(gm.local, vec![SeatId(1)]);
            assert!(gm.bots.iter().all(Option::is_none));
            // Pre-populate seat 2's controller with a stale EndTurn plan to confirm
            // `sync_ownership()` resets `m.ctls[2]` on lazy bot construction.
            let sim = guest.session.lockstep().unwrap().sim().world.clone();
            gm.ctls[2].set_plan(
                &sim,
                &TurnPlan {
                    steps: vec![agent::Step::EndTurn],
                },
            );
        }

        // Host concedes while still connected; room immediately migrates admin + bots to Guest
        // and broadcasts `LobbyState`. Verify live `sync_ownership()` clears Host's bots and
        // updates Host's `m.local` before Host closes its socket.
        host.session.concede(SeatId(0)).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);

        assert!(host.session.has_conceded(SeatId(0)));
        assert!(!host.session.is_admin());
        assert_eq!(host.m.as_ref().unwrap().local, vec![SeatId(0)]);
        assert!(
            host.m.as_ref().unwrap().bots.iter().all(Option::is_none),
            "host still holds bots after live admin migration"
        );
        host.session.leave();
        host.pump();
        assert_eq!(host.session.state(), &SessionState::Ended);

        // Guest dynamically synced `m.local`, lazily constructed both bots, and reset controllers.
        assert!(guest.session.is_admin());
        {
            let gm = guest.m.as_ref().unwrap();
            assert_eq!(gm.local, vec![SeatId(1), SeatId(2), SeatId(3)]);
            assert!(gm.bots[0].is_none() && gm.bots[1].is_none());
            assert!(gm.bots[2].is_some(), "Easy Bot must be instantiated");
            assert!(gm.bots[3].is_some(), "Tactical Bot must be instantiated");
            assert!(
                gm.ctls[2].reports().is_empty(),
                "inherited bot controller must be freshly reset"
            );
        }

        // Drive Guest's match forward (passing Guest's own turns) and verify an inherited bot
        // actually casts a real spell rather than collapsing into a 1-tick EndTurn no-op.
        let mut bot_cast = false;
        let mut human = HumanFrame::default();
        for _ in 0..3_000 {
            room_host.pump(wall_ms());
            if guest.human_turn()
                && guest
                    .sim()
                    .is_some_and(|s| s.turn().phase == TurnPhase::Action)
            {
                human.end_turn = true;
            }
            guest.step(16, &mut human);
            let artificers = guest.sim().map(|s| s.artificers()).unwrap_or_default();
            for (_, evs) in guest.records.drain(..) {
                for ev in evs {
                    if let SimEvent::Cast { artificer, .. } = ev
                        && artificers.iter().any(|w| {
                            w.id == artificer && matches!(w.seat, Some(SeatId(2) | SeatId(3)))
                        })
                    {
                        bot_cast = true;
                    }
                }
            }
            if bot_cast {
                break;
            }
        }
        assert!(
            bot_cast,
            "inherited bot never cast a spell post-migration: {}",
            guest.state_json()
        );
    }

    #[test]
    fn multiplayer_forfeit_offers_watching_promptly_while_duel_forfeit_finishes_normally() {
        // Part A: 4-player Relay FFA (Host + Guest + Easy Bot + Tactical Bot).
        // Host forfeits via the real UI flow and sees the result promptly (< 500 ms, never hanging 10 s).
        let mut c = Core::with_mode(Mode::Real);
        let mut room_host = RoomHost::new(
            RoomConfig::new(RoomCode("Q5FORF".into()), RoomKind::Relay),
            entropy(),
        );
        let host_net = connect_relay_peer(&mut room_host, "Q5FORF", "Morgana");
        let mut guest_net = connect_relay_peer(&mut room_host, "Q5FORF", "Hecate");

        NET.with(|n| *n.borrow_mut() = Some(host_net));
        c.shell.rooms.local = true;
        c.shell.rooms.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Joining {
                create: Some(MatchMode::FreeForAll),
            },
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });

        for _ in 0..32 {
            room_host.pump(wall_ms());
            c.tick(16);
            guest_net.pump();
            if screen(&c) == "screen.lobby_room"
                && guest_net.session.lobby().is_some_and(|l| l.level.is_some())
            {
                break;
            }
        }
        assert_eq!(screen(&c), "screen.lobby_room");

        // Add Easy + Tactical bots, ready both humans, and start the match.
        with_net(|n| {
            n.session.lobby_op(LobbyOp::AddBot(BotKind::Easy)).unwrap();
            n.session
                .lobby_op(LobbyOp::AddBot(BotKind::Tactical))
                .unwrap();
        });
        for _ in 0..32 {
            room_host.pump(wall_ms());
            c.tick(16);
            guest_net.pump();
        }
        click(&mut c, "btn.lobby.toggle_ready");
        guest_net.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        for _ in 0..16 {
            room_host.pump(wall_ms());
            c.tick(16);
            guest_net.pump();
        }
        click(&mut c, "btn.lobby.start_match");
        for _ in 0..32 {
            room_host.pump(wall_ms());
            c.tick(16);
            guest_net.pump();
            if screen(&c) == "screen.match_hud" && guest_net.session.lockstep().is_some() {
                break;
            }
        }
        assert_eq!(screen(&c), "screen.match_hud");
        guest_net.begin_match();

        // Host forfeits via Pause -> Forfeit -> Confirm.
        click(&mut c, "btn.hud.pause");
        click(&mut c, "btn.pause.forfeit");
        click(&mut c, "btn.forfeit.confirm");
        assert_eq!(c.shell.model.pending(), Some(ui::model::Pending::Concede));

        // Must resolve within 25 frames (400 ms), nowhere near PENDING_TIMEOUT_MS (10_000 ms).
        let mut waited_ms = 0u32;
        for _ in 0..25 {
            room_host.pump(wall_ms());
            c.tick(16);
            guest_net.pump();
            waited_ms += 16;
            if modals(&c).iter().any(|m| m == "modal.post_match") {
                break;
            }
        }
        assert!(
            modals(&c).iter().any(|m| m == "modal.post_match"),
            "multi-player forfeit hung without modal.post_match after {waited_ms} ms: modals={:?} pending={:?}",
            modals(&c),
            c.shell.model.pending()
        );
        assert!(
            waited_ms < 500,
            "multi-player forfeit took {waited_ms} ms (expected < 500 ms)"
        );
        assert_eq!(c.shell.model.pending(), None);
        assert_eq!(
            with_net(|n| n.session.state().clone()),
            Some(SessionState::Playing)
        );
        assert_eq!(
            val(&c, "readout.post.winner").as_deref(),
            Some("You gave up · the match goes on")
        );
        let snap = c.shell.snapshot();
        let button = &snap.nodes[&QaId::parse("btn.post.rematch").unwrap()];
        assert!(button.enabled);
        assert_eq!(button.label, "Keep watching");
        assert_eq!(
            snap.nodes[&QaId::parse("btn.post.main_menu").unwrap()].label,
            "Return to Lab"
        );
        let conn = with_net(|n| n.session.conn());
        click(&mut c, "btn.post.rematch");
        c.tick(16);
        assert!(modals(&c).is_empty());
        assert!(c.shell.model.watching());
        assert_eq!(with_net(|n| n.session.conn()), conn);
        assert!(
            !c.shell
                .snapshot()
                .nodes
                .contains_key(&ui::ids::HUD_DOCK_SPELLS.id())
        );

        // Guest immediately inherited admin + both bots.
        assert!(guest_net.session.is_admin());
        assert!(guest_net.m.as_ref().unwrap().bots[2].is_some());
        assert!(guest_net.m.as_ref().unwrap().bots[3].is_some());

        // Returning to main menu leaves zero UI leaks.
        click(&mut c, "btn.hud.leave");
        c.tick(16);
        assert_eq!(screen(&c), "screen.title");
        assert!(
            c.shell.model.leaks().is_empty(),
            "leaks after forfeit return: {:?}",
            c.shell.model.leaks()
        );

        // Part B: 2-player duel forfeit still finishes normally with opponent's win outcome.
        let mut c2 = Core::with_mode(Mode::Real);
        quick_duel(&mut c2, 0);
        click(&mut c2, "btn.hud.pause");
        click(&mut c2, "btn.pause.forfeit");
        click(&mut c2, "btn.forfeit.confirm");
        for _ in 0..200 {
            c2.tick(16);
            if modals(&c2).iter().any(|m| m == "modal.post_match") {
                break;
            }
        }
        assert!(
            modals(&c2).iter().any(|m| m == "modal.post_match"),
            "2-player forfeit did not reach modal.post_match: {:?}",
            modals(&c2)
        );
        assert_eq!(
            state()["outcome"],
            json!({"win": 1}),
            "2-player forfeit must still record opponent's win outcome: {}",
            state()
        );
        assert!(
            val(&c2, "readout.post.winner")
                .as_deref()
                .is_some_and(|w| w.contains("Last Artificer Standing")),
            "unexpected 2-player winner readout: {:?}",
            val(&c2, "readout.post.winner")
        );
        click(&mut c2, "btn.post.main_menu");
        c2.tick(16);
        assert_eq!(screen(&c2), "screen.title");
    }

    /// In a Live Trial the page left the room, and minutes after the end it still read that the match goes on.
    #[test]
    fn whoever_gives_up_online_hears_how_the_match_ends() {
        for (mode, code) in [
            (MatchMode::FreeForAll, "QUITFF"),
            (MatchMode::Live, "QUITLV"),
        ] {
            let mut c = Core::with_mode(Mode::Real);
            let mut room = RoomHost::new(
                RoomConfig::new(RoomCode(code.into()), RoomKind::Relay),
                same_every_run(code),
            );
            let me = connect_relay_peer(&mut room, code, "Morgana");
            let mut others =
                ["Hecate", "Circe"].map(|name| connect_relay_peer(&mut room, code, name));
            NET.with(|n| *n.borrow_mut() = Some(me));
            c.shell.rooms.local = true;
            c.shell.rooms.online = Some(OnlineRoom {
                kind: OnlineKind::Relay,
                phase: OnlinePhase::Joining {
                    create: Some(MatchMode::FreeForAll),
                },
                shown: None,
                waiting_since: None,
                last_change: 0,
                tokens: Vec::new(),
                over: false,
            });
            let mut now = wall_ms();
            let mut run =
                |c: &mut Core, others: &mut [Net; 2], done: &dyn Fn(&Core, &[Net; 2]) -> bool| {
                    for _ in 0..600 {
                        now += 16;
                        room.pump(now);
                        c.tick(16);
                        for n in others.iter_mut() {
                            if n.m.is_none() && n.session.lockstep().is_some() {
                                n.begin_match();
                            }
                            n.step(16, &mut HumanFrame::default());
                        }
                        if done(c, others) {
                            return true;
                        }
                    }
                    false
                };
            let has_map = |n: &Net| n.session.lobby().is_some_and(|l| l.level.is_some());
            assert!(run(&mut c, &mut others, &|c, o| {
                screen(c) == "screen.lobby_room" && o.iter().all(has_map)
            }));
            with_net(|n| {
                let mut cfg = n.session.lobby().unwrap().config.clone();
                cfg.mode = mode;
                n.session.lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
            });
            assert!(run(&mut c, &mut others, &|_, o| {
                (o.iter()).all(|n| n.session.lobby().is_some_and(|l| l.config.mode == mode))
            }));
            click(&mut c, "btn.lobby.toggle_ready");
            for n in &mut others {
                n.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
            }
            assert!(run(&mut c, &mut others, &|c, _| {
                c.shell.snapshot().nodes[&ui::ids::BTN_LOBBY_START_MATCH.id()].enabled
            }));
            click(&mut c, "btn.lobby.start_match");
            assert!(run(&mut c, &mut others, &|c, o| {
                screen(c) == "screen.match_hud" && o.iter().all(|n| n.m.is_some())
            }));
            assert_eq!(
                with_net(|n| n.is_live_match()),
                Some(mode == MatchMode::Live)
            );

            click(&mut c, "btn.hud.pause");
            click(&mut c, "btn.pause.forfeit");
            click(&mut c, "btn.forfeit.confirm");
            let summary = |c: &Core| modals(c).iter().any(|m| m == "modal.post_match");
            assert!(run(&mut c, &mut others, &|c, _| summary(c)), "{mode:?}");
            let rematch = |c: &Core| {
                let node = &c.shell.snapshot().nodes[&ui::ids::BTN_POST_REMATCH.id()];
                (node.label.clone(), node.enabled)
            };
            let winner = |c: &Core| val(c, "readout.post.winner").unwrap();
            assert_eq!(winner(&c), "You gave up · the match goes on", "{mode:?}");
            let token = with_net(|n| n.session.token().cloned()).flatten().unwrap();
            assert!(crate::seat_storage::gave_up(&token), "noted for a reload");
            assert_eq!(rematch(&c), ("Keep watching".to_owned(), true));
            // Still in the room, but out of the match: a Live Trial takes nothing more from this player.
            with_net(|n| {
                assert_eq!(*n.session.state(), SessionState::Playing);
                let acts = n.human_turn() || n.local_pick().is_some();
                assert!(mode != MatchMode::Live || !acts);
            });
            let still_on = |c: &Core| winner(c) == "You gave up · the match goes on";
            assert!(
                !run(&mut c, &mut others, &|c, _| !still_on(c)),
                "{mode:?} ended early"
            );

            // While they watch on, the bar names no turn where nobody has one, and no lives of theirs.
            click(&mut c, "btn.post.rematch");
            run(&mut c, &mut others, &|c, _| modals(c).is_empty());
            let nodes = c.shell.snapshot().nodes.clone();
            let bar = nodes[&ui::ids::HUD_BANNER_TURN.id()].value.clone().unwrap();
            assert!(bar.starts_with("Watching"), "{mode:?}: {bar}");
            if mode == MatchMode::Live {
                assert_eq!(bar, "Watching · Live Trial");
                assert!(!nodes.contains_key(&ui::ids::HUD_ROUND_COUNTER.id()));
            }

            others[0].session.concede(SeatId(1)).unwrap();
            assert!(
                run(&mut c, &mut others, &|c, _| summary(c)),
                "{mode:?} never ended"
            );
            assert_eq!(winner(&c), "Circe — Last Artificer Standing", "{mode:?}");
            // "Morgana: 0 damage · survived 1 s; …"
            let table = val(&c, "list.post.stats").unwrap();
            let survived = |name: &str| -> u32 {
                let row = table.split("; ").find(|row| row.starts_with(name)).unwrap();
                let (_, time) = row.rsplit_once("survived ").unwrap();
                time.trim_end_matches(" s").parse().unwrap()
            };
            assert!(
                survived("Morgana") + 5 < survived("Circe"),
                "{mode:?}: {table}"
            );
            assert_eq!(rematch(&c), ("New Room".to_owned(), false));
            c.tick(600);
            assert_eq!(rematch(&c), ("New Room".to_owned(), true));
            NET.with(|n| *n.borrow_mut() = None);
        }
    }

    /// The last player gives up while bots fight on, and reloads the page: they are still themselves, hear
    /// that the match goes on and can watch it. Never a bot's seat with the controls of a player.
    #[test]
    fn a_reload_after_giving_up_comes_back_to_watch() {
        let code = "QUITRE";
        let (mut room, mut host, mut guest) = live_trial_room(code);
        let mut now = wall_ms();
        let mut frame = HumanFrame::default();
        let mut run = |room: &mut RoomHost<Loopback>, pages: &mut [&mut Net]| {
            for _ in 0..40 {
                now += 16;
                room.pump(now);
                for page in pages.iter_mut() {
                    page.step(16, &mut frame);
                    page.records.clear();
                }
            }
        };
        run(&mut room, &mut [&mut host, &mut guest]);
        host.session.concede(SeatId(0)).unwrap();
        run(&mut room, &mut [&mut host, &mut guest]);
        // The host leaves too, so the guest's page drives the bots.
        host.session.leave();
        run(&mut room, &mut [&mut host, &mut guest]);
        guest.session.concede(SeatId(1)).unwrap();
        run(&mut room, &mut [&mut guest]);
        assert!(guest.should_leave_after_concede(), "the bots fight on");
        let token = guest.session.token().cloned().unwrap();
        drop(guest);

        let (page, room_end) = Loopback::pair();
        assert!(room.accept(room_end).is_some());
        let reloaded = Net::new_with_token(
            Link::Remote,
            code,
            "Hecate",
            TransportKind::Relay,
            Some(token),
            once_transport(AnyTransport(Box::new(page))),
        );
        let mut c = Core::with_mode(Mode::Real);
        NET.with(|n| *n.borrow_mut() = Some(reloaded));
        c.shell.rooms.local = true;
        c.shell.rooms.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Rejoining,
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });
        let summary = |c: &Core| modals(c).iter().any(|m| m == "modal.post_match");
        for _ in 0..600 {
            now += 16;
            room.pump(now);
            c.tick(16);
            assert_ne!(with_net(|n| n.human_turn()), Some(true));
            let says = val(&c, "readout.post.winner").unwrap_or_default();
            if summary(&c) && says != "You gave up" {
                break;
            }
        }
        assert!(summary(&c), "the reloaded page says nothing");
        assert_eq!(c.shell.model.room().unwrap().seat, Some(SeatId(1)));
        assert_eq!(
            val(&c, "readout.post.winner").unwrap(),
            "You gave up · the match goes on"
        );
        c.tick(600);
        click(&mut c, "btn.post.rematch");
        for _ in 0..4 {
            now += 16;
            room.pump(now);
            c.tick(16);
        }
        assert!(c.shell.model.watching());
        assert_eq!(val(&c, "hud.banner.turn").unwrap(), "Watching · Live Trial");
        assert_eq!(with_net(|n| n.local_pick().is_none()), Some(true));
        NET.with(|n| *n.borrow_mut() = None);
    }

    /// After giving up, a reloaded page showed the match rushing by with the spell bar, for seconds in a long
    /// match in turns, before it said again that they had given up. If the last rival gave up meanwhile, it
    /// never did.
    #[test]
    fn a_reload_after_giving_up_in_turns_says_so_at_once() {
        for end in [End::NotYet, End::BeforeTheReload, End::WhileCatchingUp] {
            // From the page's own note, and from the log alone.
            for noted in [true, false] {
                reload_after_giving_up(MatchMode::FreeForAll, end, noted);
            }
        }
    }

    #[test]
    fn a_reload_after_giving_up_in_a_live_trial_says_so_at_once() {
        for end in [End::NotYet, End::BeforeTheReload, End::WhileCatchingUp] {
            reload_after_giving_up(MatchMode::Live, end, true);
        }
    }

    /// When the last rival gives up as well, so that the match is over.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum End {
        NotYet,
        BeforeTheReload,
        WhileCatchingUp,
    }

    fn reload_after_giving_up(mode: MatchMode, end: End, noted: bool) {
        let at = format!("{mode:?} {end:?} noted {noted}");
        crate::seat_storage::clear();
        let code = "QUITTU";
        let mut room = RoomHost::new(
            RoomConfig::new(RoomCode(code.into()), RoomKind::Relay),
            same_every_run(code),
        );
        let mut pages =
            ["Morgana", "Hecate", "Circe"].map(|n| connect_relay_peer(&mut room, code, n));
        let mut now = wall_ms();
        let mut run = |room: &mut RoomHost<Loopback>, pages: &mut [Net], frames: u32| {
            for _ in 0..frames {
                now += 16;
                room.pump(now);
                for n in pages.iter_mut() {
                    if n.m.is_none() && n.session.lockstep().is_some() {
                        n.begin_match();
                    }
                    n.step(16, &mut HumanFrame::default());
                    n.records.clear();
                }
            }
        };
        run(&mut room, &mut pages, 10);
        let (_, blob) = level_table().first().expect("starter level").clone();
        pages[0].session.set_level(blob).unwrap();
        let mut cfg = pages[0].session.lobby().unwrap().config.clone();
        cfg.mode = mode;
        pages[0].session.lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
        run(&mut room, &mut pages, 20);
        for n in &mut pages {
            n.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        }
        run(&mut room, &mut pages, 20);
        pages[0].session.lobby_op(LobbyOp::Start).unwrap();
        // More than a page catches up with in one picture. After ten seconds without a word the room lets
        // go of a page, and nobody plays here.
        run(&mut room, &mut pages, 260);
        let [_, _, circe] = &mut pages;
        circe.session.concede(SeatId(2)).unwrap();
        run(&mut room, &mut pages, 40);
        let [mut morgana, mut hecate, circe] = pages;
        assert!(circe.should_leave_after_concede(), "the others play on");
        let token = circe.session.token().cloned().unwrap();
        if noted {
            crate::seat_storage::mark_gave_up(&token);
        }
        drop(circe);

        if end == End::BeforeTheReload {
            hecate.session.concede(SeatId(1)).unwrap();
            // A match in turns first settles the turn.
            for _ in 0..300 {
                if morgana.finished() {
                    break;
                }
                now += 16;
                room.pump(now);
                for n in [&mut morgana, &mut hecate] {
                    n.step(16, &mut HumanFrame::default());
                    n.records.clear();
                }
            }
            assert!(morgana.finished(), "nobody else is left");
        }

        let (page, room_end) = Loopback::pair();
        assert!(room.accept(room_end).is_some());
        let reloaded = Net::new_with_token(
            Link::Remote,
            code,
            "Circe",
            TransportKind::Relay,
            Some(token),
            once_transport(AnyTransport(Box::new(page))),
        );
        let mut c = Core::with_mode(Mode::Real);
        NET.with(|n| *n.borrow_mut() = Some(reloaded));
        c.shell.rooms.local = true;
        c.shell.rooms.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Rejoining,
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });
        let summary = |c: &Core| modals(c).iter().any(|m| m == "modal.post_match");
        let table = |c: &Core| val(c, "list.post.stats");
        let gave_up = || with_net(|n| n.session.has_conceded(SeatId(2))) == Some(true);
        let says = |c: &Core| val(c, "readout.post.winner").unwrap_or_default();
        let (mut before, mut ended) = (Vec::new(), end == End::BeforeTheReload);
        for _ in 0..900 {
            now += 16;
            room.pump(now);
            for n in [&mut morgana, &mut hecate] {
                n.step(16, &mut HumanFrame::default());
                n.records.clear();
            }
            c.tick(16);
            // From the moment the page knows, nothing but the summary.
            assert!(summary(&c) || !gave_up(), "{at}: the match rushes by");
            // With its note it knows from the first picture.
            let playing = noted && screen(&c) == "screen.match_hud";
            assert!(summary(&c) || !playing, "{at}: the match for a moment");
            if !summary(&c) {
                continue;
            }
            let now_says = says(&c);
            if before.last() != Some(&now_says) {
                before.push(now_says.clone());
            }
            if now_says == "You gave up" {
                assert_eq!(
                    table(&c),
                    None,
                    "{at}: numbers from the middle of the match"
                );
                if end == End::WhileCatchingUp && !ended {
                    hecate.session.concede(SeatId(1)).unwrap();
                    ended = true;
                }
            } else if !ended || !now_says.contains("goes on") {
                break;
            }
        }
        let last = before
            .pop()
            .unwrap_or_else(|| panic!("{at}: the page says nothing"));
        if ended {
            // A room whose trial is over hands on only the team.
            let real = last == "Morgana — Last Artificer Standing" || last == "Team 1 wins";
            assert!(real, "{at}: {before:?} {last}");
        } else {
            assert_eq!(last, "You gave up · the match goes on", "{at}: {before:?}");
        }
        // The room of a finished trial sends no history, so the result comes at once.
        let only_result = mode == MatchMode::Live && end == End::BeforeTheReload;
        assert_eq!(before.is_empty(), only_result, "{at}: {before:?} {last}");
        if end == End::BeforeTheReload {
            assert!(
                !before.iter().any(|b| b.contains("goes on")),
                "{at}: {before:?}"
            );
        }
        if !last.starts_with("Team") {
            assert!(
                table(&c).unwrap().contains("Circe"),
                "{at}: {:?}",
                table(&c)
            );
        }
        NET.with(|n| *n.borrow_mut() = None);
    }

    /// Two players share a page in a Live Trial. When the first gives up, the page speaks for the second,
    /// and giving up again means the second.
    #[test]
    fn a_shared_page_goes_on_with_the_player_who_is_left() {
        let code = "QUITTW";
        let mut room = RoomHost::new(
            RoomConfig::new(RoomCode(code.into()), RoomKind::Relay),
            same_every_run(code),
        );
        let mut page = connect_relay_peer(&mut room, code, "Morgana");
        pump_relay(&mut room, &mut [&mut page], 8);
        let (_, blob) = level_table().first().expect("starter level").clone();
        page.session.set_level(blob).unwrap();
        let mut cfg = page.session.lobby().unwrap().config.clone();
        cfg.mode = MatchMode::Live;
        for op in [
            LobbyOp::SetConfig(cfg),
            LobbyOp::AddLocalSeat,
            LobbyOp::AddBot(BotKind::Easy),
            LobbyOp::AddBot(BotKind::Easy),
        ] {
            page.session.lobby_op(op).unwrap();
        }
        pump_relay(&mut room, &mut [&mut page], 16);
        page.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_relay(&mut room, &mut [&mut page], 8);
        page.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room, &mut [&mut page], 16);
        page.begin_match();
        assert!(page.is_live_match());
        assert_eq!(page.local_human_seat(), Some(SeatId(0)));

        let mut client = ClientSim {
            real: true,
            ..ClientSim::default()
        };
        NET.with(|n| *n.borrow_mut() = Some(page));
        let mut now = wall_ms();
        for (next, watches) in [(1, false), (0, true)] {
            client.concede();
            for _ in 0..40 {
                now += 16;
                room.pump(now);
                with_net(|n| {
                    n.step(16, &mut HumanFrame::default());
                    n.records.clear();
                });
            }
            with_net(|n| {
                assert_eq!(n.local_human_seat(), Some(SeatId(next)));
                assert_eq!(n.left_trial(SeatId(next)), watches);
                assert_eq!(n.should_leave_after_concede(), watches);
            });
        }
        NET.with(|n| *n.borrow_mut() = None);
    }

    /// A rival who waits to come back is still in the match, so it goes on when a third player gives up.
    #[test]
    fn a_rival_who_is_down_still_plays_on() {
        let (mut room, mut host, mut guest) =
            live_trial_room_with("DOWNED", Some(5), &[BotKind::Tactical], None);
        let me = SeatId(1);
        let mut input = HumanFrame::default();
        let base = wall_ms();
        let mut seen = false;
        for frame in 1..=6_000 {
            room.pump(base + frame * 16);
            host.step(16, &mut input);
            guest.step(16, &mut input);
            if guest.finished() {
                break;
            }
            let sim = guest.sim().unwrap();
            let rivals: Vec<_> = (sim.artificers().into_iter())
                .filter(|w| w.seat != Some(me))
                .map(|w| (w.alive, sim.live_life(w.id).unwrap().lives))
                .collect();
            let still_in = rivals.iter().filter(|(_, lives)| *lives > 0).count();
            assert_eq!(
                guest.match_continues_after_concede(me),
                still_in == 2,
                "{rivals:?}"
            );
            seen |= still_in == 2 && rivals.iter().any(|(alive, _)| !alive);
            if seen {
                break;
            }
        }
        assert!(seen, "nobody was down with a life left");
    }

    #[test]
    fn hud_spell_cooldowns_reflect_local_seat_not_active_opponent() {
        // QM-2 regression: in a 2-seat Relay match, casting a cooldown spell & swift utility on
        // the active seat must NEVER stamp those cooldowns or `USED` onto the non-active local
        // seat's HUD dock, while the local seat's own cooldowns must remain visible during the
        // opponent's turn.
        let mut seed_counter: u64 = 42;
        let det_entropy: Box<dyn FnMut() -> [u8; 16]> = Box::new(move || {
            seed_counter = seed_counter.wrapping_add(1);
            let mut out = [0u8; 16];
            out[..8].copy_from_slice(&seed_counter.to_le_bytes());
            out[8..].copy_from_slice(&seed_counter.rotate_left(17).to_le_bytes());
            out
        });
        let mut room_host = RoomHost::new(
            RoomConfig::new(RoomCode("QM2CDS".into()), RoomKind::Relay),
            det_entropy,
        );
        let mut seat0 = connect_relay_peer(&mut room_host, "QM2CDS", "Morgana");
        let mut seat1 = connect_relay_peer(&mut room_host, "QM2CDS", "Hecate");
        pump_relay(&mut room_host, &mut [&mut seat0, &mut seat1], 12);

        let (_, blob) = level_table().first().expect("starter level").clone();
        seat0.session.set_level(blob).unwrap();
        pump_relay(&mut room_host, &mut [&mut seat0, &mut seat1], 16);

        seat0.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        seat1.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_relay(&mut room_host, &mut [&mut seat0, &mut seat1], 8);

        seat0.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room_host, &mut [&mut seat0, &mut seat1], 16);
        seat0.begin_match();
        seat1.begin_match();

        let mut h0 = HumanFrame::default();
        let mut h1 = HumanFrame::default();
        let mut sim_now_ms = wall_ms();
        let mut step_both = |host: &mut RoomHost<Loopback>,
                             a: &mut Net,
                             b: &mut Net,
                             ha: &mut HumanFrame,
                             hb: &mut HumanFrame| {
            sim_now_ms += 16;
            host.pump(sim_now_ms);
            a.step(16, ha);
            b.step(16, hb);
        };

        // Wait until Turn 0 enters Action phase so we know which seat opens.
        for _ in 0..300 {
            step_both(&mut room_host, &mut seat0, &mut seat1, &mut h0, &mut h1);
            if seat0
                .sim()
                .is_some_and(|s| s.turn().phase == TurnPhase::Action)
                && seat1
                    .sim()
                    .is_some_and(|s| s.turn().phase == TurnPhase::Action)
            {
                break;
            }
        }
        let opener = seat0.sim().unwrap().turn().active_seat.expect("opener");
        let (first, second) = if opener == SeatId(0) {
            (&mut seat0, &mut seat1)
        } else {
            (&mut seat1, &mut seat0)
        };
        let second_seat = if opener == SeatId(0) {
            SeatId(1)
        } else {
            SeatId(0)
        };

        // Pick a spell slot that puts the opener on a multi-turn cooldown (a Round-1 ready slot
        // whose derived cooldown > 0).
        let first_book = first.books()[usize::from(opener.0)].clone();
        sim::validate_spellbook(&first.tables, &first_book).expect("valid preset book");
        let cd_slot = (0..sim::SLOTS as u8)
            .find(|&slot| {
                let Some(art) = first
                    .sim()
                    .unwrap()
                    .artificers()
                    .into_iter()
                    .find(|w| w.seat == Some(opener))
                else {
                    return false;
                };
                art.cooldowns[usize::from(slot)] == 0
                    && sim::spell_cooldown_turns(&first.tables, &first_book.slot(slot).unwrap().0.0)
                        > 0
            })
            .expect("starter preset has a Round-1 ready spell with cooldown > 0");

        // Opener casts Swift utility first, then casts `cd_slot`.
        let second_cds_before = second
            .sim()
            .unwrap()
            .artificers()
            .into_iter()
            .find(|w| w.seat == Some(second_seat))
            .unwrap()
            .cooldowns;
        let second_swift_before = second
            .sim()
            .unwrap()
            .artificers()
            .into_iter()
            .find(|w| w.seat == Some(second_seat))
            .unwrap()
            .swift_cooldown;

        first.m.as_mut().unwrap().pending = Some(Act::Swift { power: 100 });
        for _ in 0..40 {
            step_both(&mut room_host, first, second, &mut h0, &mut h1);
            if first.sim().unwrap().turn().swift_used && second.sim().unwrap().turn().swift_used {
                break;
            }
        }
        assert!(
            first.sim().unwrap().turn().swift_used,
            "opener swift cast should succeed"
        );
        // On opener's turn after casting Swift:
        // - opener sees `swift_used == true`
        // - waiting seat MUST see `swift_used == false` and its own `swift_cooldown`!
        let f_first = first.facts(&h0).unwrap();
        let f_second = second.facts(&h1).unwrap();
        assert!(
            f_first.swift_used,
            "active seat must see its own swift USED"
        );
        assert!(
            !f_second.swift_used,
            "QM-2: waiting seat must NOT see opponent's swift USED"
        );
        assert_eq!(f_second.swift_cooldown, second_swift_before);

        // Now opener casts `cd_slot`, putting opener on cooldown on `cd_slot`.
        first.m.as_mut().unwrap().pending = Some(Act::Cast {
            slot: cd_slot,
            power: 60,
        });
        for _ in 0..60 {
            step_both(&mut room_host, first, second, &mut h0, &mut h1);
            if first.sim().unwrap().turn().phase == TurnPhase::Retreat
                && second.sim().unwrap().turn().phase == TurnPhase::Retreat
            {
                break;
            }
        }
        let f_first = first.facts(&h0).unwrap();
        let f_second = second.facts(&h1).unwrap();
        assert!(
            f_first.spell_cooldowns[usize::from(cd_slot)] > 0,
            "opener's slot {cd_slot} should be on cooldown: {:?}",
            f_first.spell_cooldowns
        );
        assert_eq!(
            f_second.spell_cooldowns, second_cds_before,
            "QM-2: waiting seat's dock cooldowns must match its own artificer, not active opponent's ({:?})",
            f_first.spell_cooldowns
        );

        // Advance until the second seat's turn begins (`Action`), and verify the FIRST seat
        // STILL sees its own cooldown on `cd_slot` during the second seat's turn (and still has
        // casting disabled via `UiModel`)!
        for _ in 0..1200 {
            step_both(&mut room_host, first, second, &mut h0, &mut h1);
            if first.sim().unwrap().turn().active_seat == Some(second_seat)
                && first.sim().unwrap().turn().phase == TurnPhase::Action
            {
                break;
            }
        }
        assert_eq!(first.sim().unwrap().turn().active_seat, Some(second_seat));
        let f_first_during_opp = first.facts(&h0).unwrap();
        let opener_real_cd = first
            .sim()
            .unwrap()
            .artificers()
            .into_iter()
            .find(|w| w.seat == Some(opener))
            .unwrap()
            .cooldowns;
        assert_eq!(
            f_first_during_opp.spell_cooldowns, opener_real_cd,
            "QM-2: local seat must keep seeing its own cooldowns during opponent's turn"
        );
        assert!(
            f_first_during_opp.spell_cooldowns[usize::from(cd_slot)] > 0,
            "opener's slot {cd_slot} must remain visibly on cooldown during opponent's turn"
        );

        // Verify UiModel stamps the local cooldown onto btn.hud.spell.<cd_slot> while disabling it.
        let mut model = ui::UiModel::new(real_catalog(), 1);
        model.update(UiAction::RoomJoined {
            lobby: Box::new(first.lobby_for_model(None).unwrap()),
            seat: Some(opener),
        });
        model.update(UiAction::HudFacts(Box::new(f_first_during_opp)));
        let snap = model.view();
        let slot_node = &snap.nodes[&QaId::parse(&format!("btn.hud.spell.{cd_slot}")).unwrap()];
        assert!(
            !slot_node.enabled,
            "spell buttons must remain disabled on opponent's turn"
        );
        let count = opener_real_cd[usize::from(cd_slot)];
        let unit = if count == 1 { "turn" } else { "turns" };
        assert_eq!(
            slot_node.value.as_deref(),
            Some(format!("{count} {unit}").as_str()),
            "local dock must display local seat's real cooldown"
        );
    }

    #[test]
    fn spellcraft_duel_equips_the_saved_order_for_the_local_human_only() {
        let mut c = Core::with_mode(Mode::Real);
        for id in [
            "station.hub.crafting",
            "btn.craft.add_book",
            "btn.craft.combos",
            "btn.combo.b",
            "btn.combo.use",
        ] {
            click(&mut c, id);
        }
        c.act(UiAction::Type {
            id: QaId::parse("input.craft.book_name").unwrap(),
            text: "Nightbird".into(),
        });
        let wanted = c.shell.model.forge_preview().0.clone();
        assert_eq!(wanted.name, "Nightbird");
        assert_eq!(wanted.spells[0].0.len(), 3);
        click(&mut c, "btn.craft.duel");
        c.tick(16);
        assert_eq!(screen(&c), "screen.lobby_room");
        let room = c.shell.model.room().unwrap();
        assert!(room.quick && !room.lobby.started);
        assert_eq!(room.lobby.seats[1].kind, SeatKind::Bot(BotKind::Easy));
        assert_eq!(room.lobby.seats[0].spellbook.as_ref(), Some(&wanted));
        assert!(!room.lobby.seats[0].ready);
        assert_eq!(c.shell.model.lab_book(), &wanted);
        assert!(c.shell.effects.iter().any(|effect| matches!(
            effect,
            ui::UiEffect::CreateRoom {
                transport: ui::RoomTransport::Local,
                ..
            }
        )));
        assert!(!c.shell.effects.iter().any(|effect| matches!(
            effect,
            ui::UiEffect::CreateRoom {
                transport: ui::RoomTransport::Relay,
                ..
            }
        )));
        click(&mut c, "btn.lobby.toggle_ready");
        click(&mut c, "btn.lobby.start_match");
        c.tick(16);
        assert!(match_running());
        let books = with_net(|n| n.books()).unwrap();
        assert_eq!(books[0], wanted);
        assert_ne!(books[1], wanted);
        click(&mut c, "btn.hud.pause");
        click(&mut c, "btn.pause.forfeit");
        click(&mut c, "btn.forfeit.confirm");
        c.tick(16);
        click(&mut c, "btn.post.rematch");
        c.tick(16);
        assert!(match_running());
        assert_eq!(with_net(|n| n.books()).unwrap()[0], wanted);
    }

    #[test]
    fn the_workshop_the_lobby_and_the_next_duel_agree_on_the_book() {
        let mut c = Core::with_mode(Mode::Real);
        let seat = |c: &Core| {
            c.shell.model.room().unwrap().lobby.seats[0]
                .spellbook
                .clone()
                .unwrap()
        };
        click(&mut c, "station.hub.crafting");
        click(&mut c, "tab.craft.book.1");
        let volta = c.shell.model.forge_preview().0.clone();
        click(&mut c, "btn.craft.duel");
        c.tick(16);
        assert_eq!(seat(&c), volta);
        assert_eq!(c.shell.model.lab_book(), &volta);
        c.act(UiAction::Select {
            id: QaId::parse("select.lobby.spellbook.0").unwrap(),
            option: "Vial · ready-made".into(),
        });
        c.tick(16);
        let vial = seat(&c);
        assert_eq!(vial.name, "Vial");
        assert_eq!(c.shell.model.lab_book(), &vial);
        click(&mut c, "btn.lobby.open_craft");
        assert!(
            !c.shell
                .snapshot()
                .nodes
                .contains_key(&ui::ids::BTN_CRAFT_DUEL.id())
        );
        assert_eq!(c.shell.model.forge_preview().0, &vial);
        click(&mut c, "btn.craft.save_back");
        click(&mut c, "btn.lobby.leave");
        c.tick(16);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.quick_duel");
        c.tick(16);
        assert_eq!(seat(&c), vial);
    }

    /// More seats than the map has spawns: the host's lobby says so and keeps Start disabled,
    /// instead of starting a room that no client can build (`MatchMode::fits_map`, the rule the
    /// match build applies). Choosing a map that fits re-enables Start.
    #[test]
    fn a_lobby_with_more_seats_than_the_map_holds_says_so_and_cannot_start() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.quick_duel");
        c.tick(16);
        c.act(UiAction::Select {
            id: QaId::parse("select.lobby.map").unwrap(),
            option: "Gallows Bridges".into(),
        });
        c.act(UiAction::Select {
            id: QaId::parse("select.lobby.play_style").unwrap(),
            option: "Live Trial".into(),
        });
        for _ in 0..3 {
            click(&mut c, "btn.lobby.add_bot");
            c.tick(16);
        }
        click(&mut c, "btn.lobby.toggle_ready");
        c.tick(16);
        let snap = c.shell.snapshot();
        let seats = snap
            .nodes
            .keys()
            .filter(|k| k.as_str().starts_with("btn.lobby.team."))
            .count();
        assert_eq!(seats, 5, "five seats on a four-spawn map");
        assert!(!snap.nodes[&QaId::parse("btn.lobby.start_match").unwrap()].enabled);
        let why = snap.nodes[&QaId::parse("err.lobby.cannot_start").unwrap()]
            .error_text
            .clone()
            .unwrap_or_default();
        assert!(
            why.contains("This map fits up to 4 players") && why.contains("Remove 1 seat"),
            "{why}"
        );
        let recommendation = c
            .shell
            .model
            .catalog()
            .arenas
            .iter()
            .find(|(_, map)| map.spawns.len() >= seats)
            .unwrap();
        assert!(why.contains(&recommendation.0), "{why}");

        c.act(UiAction::Select {
            id: QaId::parse("select.lobby.map").unwrap(),
            option: "The Powder Mill".into(),
        });
        for _ in 0..10 {
            c.tick(16);
        }
        let snap = c.shell.snapshot();
        let err = snap
            .nodes
            .get(&QaId::parse("err.lobby.cannot_start").unwrap())
            .and_then(|n| n.error_text.clone())
            .unwrap_or_default();
        assert!(!err.contains("fits up to"), "a six-spawn map fits: {err}");
    }

    /// PROTO 8: real clients acknowledge a level with its spawn count, so the relay itself refuses
    /// a start the map cannot hold, even if a lobby gate were bypassed.
    #[test]
    fn the_relay_refuses_more_seats_than_the_map_holds_from_real_acks() {
        let mut room_host = RoomHost::new(
            RoomConfig::new(RoomCode("CAP8".into()), RoomKind::Relay),
            entropy(),
        );
        let mut host = connect_relay_peer(&mut room_host, "CAP8", "Morgana");
        let mut guest = connect_relay_peer(&mut room_host, "CAP8", "Hecate");
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        let index = content::builtin::levels()
            .unwrap()
            .iter()
            .position(|(id, _)| *id == "gallows_bridges")
            .unwrap();
        let (_, blob) = level_table()[index].clone();
        host.session.set_level(blob).unwrap();
        for _ in 0..3 {
            host.session
                .lobby_op(LobbyOp::AddBot(BotKind::Easy))
                .unwrap();
        }
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 16);
        host.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        guest.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        let lobby = host.session.lobby().unwrap().clone();
        assert_eq!(lobby.seats.len(), 5);
        assert!(
            lobby
                .seats
                .iter()
                .all(|s| s.level_ack == proto::LevelAck::Ok)
        );
        host.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        assert!(!lobby.started && !host.session.lobby().unwrap().started);
        assert!(
            host.events
                .iter()
                .any(|e| matches!(e, SessionEvent::Error(ErrorCode::MapTooSmall))),
            "{:?}",
            host.events
        );
    }

    /// If a room ever starts a match this client cannot build, it leaves with the real reason
    /// instead of sitting on a lobby or a black match screen.
    #[test]
    fn a_match_build_failure_names_the_reason() {
        assert!(build_failure_reason("resolve: BadSeats").contains("does not fit every player"));
        assert!(build_failure_reason("Sim::new: BadSpawns").contains("does not fit every player"));
        assert!(build_failure_reason("resolve: BadBlob").contains("failed to load"));
    }

    /// The running match, the room and the HUD all have to agree, on the second rematch as well.
    #[test]
    fn a_local_rematch_keeps_the_way_a_live_trial_is_played() {
        use ui::model::live_mode::{LiveMode, WORDS, lives};
        for w in &WORDS {
            let mut c = Core::with_mode(Mode::Real);
            click(&mut c, "station.hub.simulator");
            click(&mut c, "btn.title.quick_duel");
            c.tick(16);
            c.act(UiAction::Select {
                id: QaId::parse("select.lobby.play_style").unwrap(),
                option: w.name.into(),
            });
            click(&mut c, "btn.lobby.toggle_ready");
            click(&mut c, "btn.lobby.start_match");
            c.tick(16);
            let mut seeds = Vec::new();
            for round in 0..3 {
                let what = format!("{} match {round}", w.name);
                assert_eq!(screen(&c), "screen.match_hud", "{what}");
                let (config, seed) = with_net(|n| {
                    let init = n.init.borrow();
                    init.as_ref().map(|i| (i.config.clone(), i.seed))
                })
                .flatten()
                .expect("a running match");
                assert_eq!(LiveMode::of(&config), Some(w.mode), "{what}");
                let room = &c.shell.model.room().expect("the room").lobby.config;
                assert_eq!(LiveMode::of(room), Some(w.mode), "{what}");
                let each: Vec<_> = with_net(|n| {
                    let sim = n.sim().expect("a world");
                    let all = sim.artificers();
                    all.iter()
                        .map(|a| sim.live_life(a.id).unwrap().lives)
                        .collect()
                })
                .unwrap();
                assert_eq!(each, vec![lives(&config); 2], "{what}");
                let shown = val(&c, "hud.round.counter");
                assert_eq!(shown, Some(format!("{} lives", lives(&config))), "{what}");
                seeds.push(seed);

                click(&mut c, "btn.hud.pause");
                click(&mut c, "btn.pause.forfeit");
                click(&mut c, "btn.forfeit.confirm");
                for _ in 0..200 {
                    c.tick(16);
                    if modals(&c).iter().any(|m| m == "modal.post_match") {
                        break;
                    }
                }
                click(&mut c, "btn.post.rematch");
                c.tick(16);
            }
            seeds.dedup();
            assert_eq!(seeds.len(), 3, "every match is a new one");
        }
    }

    #[test]
    fn local_quick_duel_rematch_starts_fresh_match_in_one_click() {
        // MF-P1-3 regression: Quick Duel with custom rules (Unlimited timer) & non-default map
        // (Gallows Bridges) -> forfeit -> 1 click on btn.post.rematch immediately launches a fresh
        // match with 120/120 HP, new seed, preserved Unlimited timer & map, and zero Not-Ready
        // lobby detour or red error.
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.quick_duel");
        c.tick(16);
        assert_eq!(screen(&c), "screen.lobby_room");
        c.act(UiAction::Select {
            id: QaId::parse("select.lobby.map").unwrap(),
            option: "Gallows Bridges".into(),
        });
        click(&mut c, "btn.lobby.toggle_rules");
        c.act(UiAction::Select {
            id: QaId::parse("select.lobby.turn_timer").unwrap(),
            option: "Unlimited".into(),
        });
        click(&mut c, "btn.lobby.toggle_ready");
        click(&mut c, "btn.lobby.start_match");
        c.tick(16);
        assert_eq!(screen(&c), "screen.match_hud");
        let seed_1 = with_net(|n| n.init.borrow().as_ref().map(|i| i.seed)).flatten();
        let gen_1 = with_net(|n| n.generation).unwrap();

        click(&mut c, "btn.hud.pause");
        click(&mut c, "btn.pause.forfeit");
        click(&mut c, "btn.forfeit.confirm");
        for _ in 0..200 {
            c.tick(16);
            if modals(&c).iter().any(|m| m == "modal.post_match") {
                break;
            }
        }
        assert!(modals(&c).iter().any(|m| m == "modal.post_match"));

        // Single click on Rematch must immediately launch Match 2!
        click(&mut c, "btn.post.rematch");
        c.tick(16);
        assert_eq!(screen(&c), "screen.match_hud");
        assert!(modals(&c).is_empty());
        assert!(
            !c.shell
                .snapshot()
                .nodes
                .contains_key(&QaId::parse("err.lobby.cannot_start").unwrap()),
            "must never show red Not Ready error on Quick Duel rematch"
        );
        assert_eq!(state()["turn"], 0);
        assert_eq!(val(&c, "hud.artificer.0.hp").as_deref(), Some("120"));
        assert_eq!(val(&c, "hud.artificer.1.hp").as_deref(), Some("120"));
        assert_eq!(
            c.shell
                .model
                .room()
                .and_then(|r| r.lobby.config.phase_ticks.action),
            None,
            "rematch must preserve Unlimited turn timer config"
        );
        // Advance past the 1s TurnIntro banner into Action phase and verify the HUD renders ∞.
        for _ in 0..120 {
            c.tick(16);
            if val(&c, "hud.phase").as_deref() == Some("action") {
                break;
            }
        }
        assert_eq!(val(&c, "hud.phase").as_deref(), Some("action"));
        assert_eq!(
            val(&c, "hud.timer.turn").as_deref(),
            Some("∞"),
            "rematch must preserve Unlimited turn timer in Action phase"
        );
        assert_eq!(
            c.shell.model.room().map(|r| r.map_name.as_str()),
            Some("Gallows Bridges"),
            "rematch must preserve selected map"
        );
        let seed_2 = with_net(|n| n.init.borrow().as_ref().map(|i| i.seed)).flatten();
        let gen_2 = with_net(|n| n.generation).unwrap();
        assert_ne!(seed_1, seed_2, "rematch must use a fresh seed");
        assert!(gen_2 > gen_1, "rematch must increment world generation");

        click(&mut c, "btn.hud.pause");
        click(&mut c, "btn.pause.forfeit");
        click(&mut c, "btn.forfeit.confirm");
        for _ in 0..200 {
            c.tick(16);
            if modals(&c).iter().any(|m| m == "modal.post_match") {
                break;
            }
        }
        click(&mut c, "btn.post.main_menu");
        c.tick(16);
        assert_eq!(screen(&c), "screen.title");
        assert!(c.shell.model.leaks().is_empty());
    }

    #[test]
    fn trial_lab_realtime_7_slots_swift_respawn_reset_pause_and_exit() {
        let mut c = Core::with_mode(Mode::Real);

        // Put a digging Line first, and a plain Ball on the last key.
        click(&mut c, "station.hub.crafting");
        let before_slot0 = c.shell.model.hud_book().spells[0].clone();
        let before_ult1 = c.shell.model.hud_book().ultimates[1].clone();
        click(&mut c, "btn.craft.clear_spell");
        click(&mut c, "card.craft.rune.line");
        click(&mut c, "card.craft.rune.dig");
        click(&mut c, "tab.craft.spell.6");
        click(&mut c, "btn.craft.clear_spell");
        click(&mut c, "card.craft.rune.ball");
        click(&mut c, "btn.craft.save_back");
        assert_eq!(screen(&c), "screen.title");

        // Enter Trial Lab: starts real-time (`TurnPhase::Sandbox`), no_cooldowns = true, active book.
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.sandbox");
        c.tick(32);
        assert_eq!(screen(&c), "screen.match_hud");
        assert!(match_running(), "Trial Lab must run a real Sim");
        assert_eq!(val(&c, "hud.phase").as_deref(), Some("sandbox"));
        let roster = &c.shell.snapshot().nodes[&QaId::parse("hud.artificer.0.hp").unwrap()].label;
        assert!(
            roster.starts_with("Artificer-") && roster.ends_with(" (You)"),
            "the card in Practice has the guest's own name, not {roster:?}"
        );
        assert!(
            c.shell.snapshot().nodes[&QaId::parse("toggle.sandbox.no_cooldowns").unwrap()].selected,
            "No Cooldowns must default ON"
        );
        let books = with_net(|n| n.books()).unwrap();
        let catalog = real_catalog();
        let runes = |spell: &sim::SpellRef| {
            spell
                .0
                .iter()
                .map(|r| catalog.tables.modules[usize::from(r.module)].id.as_str())
                .collect::<Vec<_>>()
        };
        assert_ne!(books[0].spells[0], before_slot0);
        assert_eq!(runes(&books[0].spells[0]), ["line", "dig"]);
        assert_eq!(runes(&books[0].ultimates[1]), ["ball"]);
        assert_ne!(books[0].ultimates[1], before_ult1);

        // Cast all 7 spell slots (0..=6) + Swift in exact order and assert exact SimEvent slots.
        set_human(|h| {
            h.aim = 4096; // up-right
            h.power = Some(75);
        });
        for slot in 0..sim::SLOTS as u8 {
            click(&mut c, &format!("btn.hud.spell.{slot}"));
            c.act(UiAction::Canvas {
                id: QaId::parse("canvas.hud.world").unwrap(),
                op: ui::CanvasOp::ClickAt { x: 260, y: 120 },
            });
            c.tick(32);
        }
        let arena = || UiAction::Canvas {
            id: QaId::parse("canvas.hud.world").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 260, y: 120 },
        };
        let before_swift = state()["cast_seq"].clone();
        click(&mut c, "btn.hud.utility");
        c.tick(32);
        assert_eq!(state()["cast_seq"], before_swift);
        assert_eq!(c.shell.model.cast_selection(), ui::CastSelection::Swift);
        c.act(arena());
        c.tick(32);
        // Swift stays enabled and ready in Trial Lab so repeated KeyQ casts never lock on USED.
        let util_after_1 =
            c.shell.snapshot().nodes[&QaId::parse("btn.hud.utility").unwrap()].clone();
        assert!(
            util_after_1.enabled && util_after_1.value.as_deref() == Some("ready"),
            "Trial Lab Swift must stay enabled & ready after casting: {util_after_1:?}"
        );
        click(&mut c, "btn.hud.spell.0");
        let before_key = state()["cast_seq"].clone();
        c.act(UiAction::Key("KeyQ".into()));
        c.tick(32);
        assert_eq!(state()["cast_seq"], before_key);
        c.act(arena());
        c.tick(32);

        let st = state();
        let casts = st["recent_casts"].as_array().expect("recent_casts array");
        let spell_slots: Vec<u64> = casts
            .iter()
            .filter(|r| r["kind"] == "cast")
            .map(|r| r["slot"].as_u64().unwrap())
            .collect();
        assert_eq!(
            spell_slots,
            vec![0, 1, 2, 3, 4, 5, 6],
            "every slot 0..=6 must emit its exact SimEvent::Cast slot: {casts:?}"
        );
        let swift_count = casts.iter().filter(|r| r["kind"] == "swift").count();
        assert_eq!(
            swift_count, 2,
            "repeated Swift (click + KeyQ) must emit 2 SimEvent::SwiftCast events: {casts:?}"
        );

        // Pause freezes Trial Lab ticks completely while modal.pause is open.
        click(&mut c, "btn.hud.pause");
        assert!(modals(&c).iter().any(|m| m == "modal.pause"));
        let tick_paused = state()["tick"].as_u64().unwrap();
        for _ in 0..10 {
            c.tick(32);
        }
        assert_eq!(
            state()["tick"].as_u64().unwrap(),
            tick_paused,
            "Trial Lab must not tick while modal.pause is open"
        );
        click(&mut c, "btn.pause.resume");
        c.tick(32);
        assert!(
            state()["tick"].as_u64().unwrap() > tick_paused,
            "Trial Lab must resume ticking after Resume"
        );

        // Reset Terrain rebuilds cleanly with a bumped generation and full HP.
        let gen_before = with_net(|n| n.generation).unwrap();
        click(&mut c, "btn.sandbox.reset");
        c.tick(32);
        let gen_after = with_net(|n| n.generation).unwrap();
        assert!(gen_after > gen_before, "Reset Terrain must bump generation");

        // Exiting Trial Lab stops the sim cleanly so nothing ticks in the background.
        click(&mut c, "btn.hud.pause");
        click(&mut c, "btn.pause.forfeit");
        click(&mut c, "btn.forfeit.confirm");
        c.tick(32);
        assert_eq!(screen(&c), "screen.title");
        assert!(
            !match_running(),
            "leaving Trial Lab must tear down the Sandbox sim immediately"
        );
        assert!(
            c.shell.model.leaks().is_empty(),
            "leaks after Trial Lab exit: {:?}",
            c.shell.model.leaks()
        );
    }

    #[test]
    fn practice_switch_follows_the_real_dummy_and_arena_reset() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.sandbox");
        c.tick(64);
        let id = "toggle.sandbox.walk_dummies";
        let selected = |c: &Core| c.shell.snapshot().nodes[&QaId::parse(id).unwrap()].selected;
        let x = || with_net(|n| n.sim().unwrap().artificers()[1].pos.x).unwrap();
        assert!(!selected(&c));
        let start = x();
        click(&mut c, id);
        for _ in 0..20 {
            c.tick(32);
        }
        assert!(selected(&c));
        assert_ne!(x(), start, "the shipped Practice target needs room to walk");
        click(&mut c, "btn.sandbox.reset");
        c.tick(64);
        assert!(!selected(&c));
        assert_eq!(x(), start);
    }

    #[test]
    fn trial_lab_cooldown_preview_auto_refreshes_and_respawns_on_death() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.sandbox");
        c.tick(32);
        assert!(match_running());

        // Cast Crater Fan with No Cooldowns off. The timer should become visible and recover.
        click(&mut c, "toggle.sandbox.no_cooldowns");
        c.tick(32);
        click(&mut c, "btn.hud.spell.5");
        set_human(|h| {
            h.aim = 4096;
            h.power = Some(80);
        });
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.hud.world").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 260, y: 120 },
        });
        c.tick(32);
        assert!(
            c.shell.model.hud_facts().spell_cooldowns[5] > 0,
            "toggling No Cooldowns OFF must show the real cooldown on Crater Fan"
        );
        // Disarming also supersedes input waiting for a 60 Hz sample.
        let before = state()["cast_seq"].clone();
        click(&mut c, "btn.hud.spell.0");
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.hud.world").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 266, y: 120 },
        });
        set_human(|h| {
            h.power = Some(80);
            h.stroke = Some((0, sim::Stroke::from_slice(&[(10, 20), (20, 20)]).unwrap()));
        });
        click(&mut c, "btn.hud.spell.5");
        assert_eq!(c.shell.model.cast_selection(), ui::CastSelection::Disarmed);
        HUMAN.with(|h| {
            assert!(h.borrow().stroke.is_none() && h.borrow().power.is_none());
        });
        c.tick(32);
        assert_eq!(state()["cast_seq"], before);
        for _ in 0..420 {
            c.tick(16);
            if c.shell.model.hud_facts().spell_cooldowns[5] == 0 {
                break;
            }
        }
        assert_eq!(
            c.shell.model.hud_facts().spell_cooldowns[5],
            0,
            "Trial Lab preview cooldown must auto-refresh so players never softlock"
        );

        // Start the death check on an intact platform. The wide Split
        // above can remove the floor and let a pool drain before contact.
        with_net(|n| n.reset_sandbox_sim(None, false));
        click(&mut c, "toggle.sandbox.walk_dummies");
        c.tick(32);
        let lava = real_catalog().mat("Lava").expect("Lava material");
        let (px, py) = with_net(|n| {
            let w = n
                .sim()
                .unwrap()
                .artificers()
                .into_iter()
                .find(|w| w.seat == Some(SeatId(0)))
                .unwrap();
            (w.pos.x as u16, w.pos.y as u16)
        })
        .unwrap();
        let gen_before_death = with_net(|n| n.generation).unwrap();
        with_net(|n| {
            if let Some(sb) = &mut n.sandbox {
                sb.queue.push_back(Act::Sandbox(sim::SandboxOp::Paint {
                    x: px,
                    y: py,
                    mat: lava,
                    radius: 8,
                }));
            }
        });
        let mut saw_respawn = false;
        for _ in 0..500 {
            c.tick(32);
            let cur_gen = with_net(|n| n.generation).unwrap_or(0);
            if cur_gen > gen_before_death {
                saw_respawn = true;
                break;
            }
        }
        assert!(
            saw_respawn,
            "player dying in Trial Lab Lava must auto-respawn cleanly"
        );
        c.tick(32);
        assert!(c.shell.model.hud_facts().walking_dummies);
        let hp = with_net(|n| {
            n.sim()
                .unwrap()
                .artificers()
                .into_iter()
                .find(|w| w.seat == Some(SeatId(0)))
                .map(|w| (w.alive, w.hp))
        })
        .flatten();
        assert_eq!(hp, Some((true, 120)), "respawned player must have full HP");

        click(&mut c, "btn.hud.pause");
        click(&mut c, "btn.pause.forfeit");
        click(&mut c, "btn.forfeit.confirm");
        c.tick(32);
        assert!(!match_running());
    }

    /// Casts, damage, knockouts and all other events, as one page's effects and sounds get them.
    /// Damage counts points, because older hits are added up into one number.
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct Show {
        casts: u32,
        damage: u32,
        kos: u32,
        other: u32,
        /// The most ticks handed over in one frame.
        burst: usize,
    }

    impl Show {
        fn add(&mut self, e: &SimEvent) {
            match *e {
                SimEvent::Cast { .. } => self.casts += 1,
                SimEvent::Damage { amount, .. } => self.damage += u32::from(amount),
                SimEvent::Knockout { .. } | SimEvent::RingOut { .. } => self.kos += 1,
                _ => self.other += 1,
            }
        }
    }

    /// A connection as the watching page sees it.
    #[derive(Clone, Copy, Debug)]
    struct Lag {
        live: bool,
        /// The page stops for this long, starting before the cast.
        frozen: u32,
        frame_ms: u32,
        /// The room's messages arrive this far apart.
        deliver: u32,
    }

    /// One player casts at their own feet while another watches. Returns what happened and what
    /// the watcher was shown, up to the tick the watcher has reached. `run` of 8 moves the cast
    /// through the freeze. `None` if the caster was knocked out first, as can happen in a Live Trial.
    fn watch_a_cast(lag: Lag, run: u32) -> Option<(Show, Show)> {
        let (mut room, a, b) = if lag.live {
            live_trial_room("LAGCAST")
        } else {
            duel_room("LAGCAST")
        };
        let (mut caster, mut watcher) = (a, b);
        let mut now = wall_ms();
        let mut down = HumanFrame {
            aim: 16_384,
            ..Default::default()
        };
        let mut idle = HumanFrame::default();
        let mut happened: Vec<(u32, SimEvent)> = Vec::new();
        let mut seen = Show::default();
        let tick = |net: &Net| net.sim().unwrap().tick_count();
        let mut counted_from = 0;
        let (mut frozen_at, mut cast, mut owed, mut since) = (None, false, 0, 0);
        for f in 0..420u32 {
            now += 16;
            since += 16;
            if since >= lag.deliver {
                room.pump(now);
                since = 0;
            }
            if f == 4 && !lag.live && !caster.human_turn() {
                // The other player goes first. Count from here, or the first ticks count twice.
                std::mem::swap(&mut caster, &mut watcher);
                happened.clear();
                seen = Show::default();
                counted_from = tick(&watcher);
            }
            let ready = lag.live
                || caster.human_turn() && caster.sim().unwrap().turn().phase == TurnPhase::Action;
            if frozen_at.is_none() && f >= 60 + run && ready {
                frozen_at = Some(f);
            }
            let since_freeze = frozen_at.map(|at| f - at);
            if !cast && ready && since_freeze.is_some_and(|n| n >= lag.frozen / 16 * run / 8) {
                caster.m.as_mut().unwrap().pending = Some(Act::Cast { slot: 5, power: 30 });
                cast = true;
            }
            caster.step(16, &mut down);
            // The caster's own page never lags, so its records are its latest ticks.
            let first = tick(&caster) + 1 - caster.records.len() as u32;
            for (at, (_, ev)) in (first..).zip(caster.records.drain(..)) {
                happened.extend(ev.into_iter().map(|e| (at, e)));
            }
            owed += 16;
            let settling = f >= 380; // both pages smooth at the end, so that nothing is in flight
            if since_freeze.is_none_or(|n| n * 16 >= lag.frozen)
                && (owed >= lag.frame_ms || settling)
            {
                watcher.step(owed.min(1_000), &mut idle);
                seen.burst = seen.burst.max(watcher.records.len());
                for (_, ev) in watcher.records.drain(..) {
                    ev.iter().for_each(|e| seen.add(e));
                }
                owed = 0;
            }
        }
        assert!(
            !watcher.catching_up() || watcher.held.is_empty(),
            "still holding ticks"
        );
        let mut truth = Show::default();
        for (_, e) in happened
            .iter()
            .filter(|(at, _)| (counted_from + 1..=tick(&watcher)).contains(at))
        {
            truth.add(e);
        }
        (truth.casts >= 1 && truth.damage >= 1).then_some((truth, seen))
    }

    /// Two relay players in a started turn-based duel.
    fn duel_room(code: &str) -> (RoomHost<Loopback>, Net, Net) {
        let mut room = RoomHost::new(
            RoomConfig::new(RoomCode(code.into()), RoomKind::Relay),
            entropy(),
        );
        let mut host = connect_relay_peer(&mut room, code, "Morgana");
        let mut guest = connect_relay_peer(&mut room, code, "Hecate");
        pump_relay(&mut room, &mut [&mut host, &mut guest], 8);
        let (_, blob) = level_table().first().expect("starter level").clone();
        host.session.set_level(blob).unwrap();
        pump_relay(&mut room, &mut [&mut host, &mut guest], 8);
        host.fill_spellbooks();
        guest.fill_spellbooks();
        pump_relay(&mut room, &mut [&mut host, &mut guest], 8);
        host.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        guest.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        pump_relay(&mut room, &mut [&mut host, &mut guest], 8);
        host.session.lobby_op(LobbyOp::Start).unwrap();
        pump_relay(&mut room, &mut [&mut host, &mut guest], 8);
        host.begin_match();
        guest.begin_match();
        (room, host, guest)
    }

    /// Someone who watches another player's turn on a slow page, over a bursty connection or
    /// through a freeze still sees the cast, all of its damage and the knockouts, each once.
    #[test]
    fn a_lagging_watcher_still_sees_what_was_cast_and_what_it_did() {
        a_lagging_watcher(false);
    }

    #[test]
    fn a_lagging_watcher_of_a_live_trial_still_sees_what_was_cast_and_what_it_did() {
        a_lagging_watcher(true);
    }

    fn a_lagging_watcher(live: bool) {
        let smooth = Lag {
            live,
            frozen: 0,
            frame_ms: 16,
            deliver: 16,
        };
        let mut cases = vec![smooth];
        cases.extend([256, 512, 1024, 2048].map(|frozen| Lag { frozen, ..smooth }));
        cases.extend([96, 256].map(|frame_ms| Lag { frame_ms, ..smooth }));
        cases.extend([96, 256].map(|deliver| Lag { deliver, ..smooth }));
        for lag in cases {
            for run in [0, 2, 5, 7] {
                let (truth, seen) = watch_a_cast(lag, run).expect("a cast that hits");
                let main = |s: Show| (s.casts, s.damage, s.kos);
                assert_eq!(main(seen), main(truth), "{lag:?}, run {run}");
                // Never more than half a second in one go: then nothing at all is left out.
                if seen.burst <= 30 {
                    assert_eq!(seen.other, truth.other, "{lag:?}, run {run}");
                }
                assert!(seen.other <= truth.other && seen.burst <= 60, "{seen:?}");
            }
        }
    }

    /// A Live Trial player's own page freezes as their cast, throw and landing are on the way to
    /// the room. Each is still shown, once, and the page goes on drawing their body.
    #[test]
    fn live_trial_a_frozen_players_own_cast_is_shown_once() {
        // Nothing here depends on the ready-made books: no bots that could hit the player as they come
        // down, and a spell and a Swift of the test's own.
        const ACT: u32 = 32;
        let tables = real_catalog().tables.clone();
        let mut book = tables.default_spellbook.clone();
        for spell in book.spells.iter_mut().chain(&mut book.ultimates) {
            spell.0.clear();
        }
        book.spells[0] = content::starter::recipe(
            &tables,
            0,
            "ball bounce on_bounce line element:Electricity range_up line element:Electricity range_up",
        )
        .unwrap();
        let blink = tables.utilities.iter().position(|u| u.id == "blink_step");
        book.swift = sim::UtilityId(blink.unwrap() as u8);
        // The longest freeze ends when the room has the player on the ground, half a second at most.
        const MOST: u32 = 30;
        for frozen in [0, 200, 400] {
            for act in [Act::Cast { slot: 0, power: 30 }, Act::Swift { power: 60 }] {
                let (mut room, mut host, mut me) =
                    live_trial_room_with("OWNCAST", None, &[], Some(book.clone()));
                let mut now = wall_ms();
                let (mut other, mut mine) = (HumanFrame::default(), HumanFrame::default());
                let tick = |net: &Net| net.sim().unwrap().tick_count();
                let (mut truth, mut shown) = (Vec::new(), Vec::new());
                let (mut owed, mut grounded) = (0, Vec::new());
                let mut thaw = ACT + 1 + frozen / 16;
                for f in 0..240u32 {
                    now += 16;
                    room.pump(now);
                    host.step(16, &mut other);
                    let first = tick(&host) + 1 - host.records.len() as u32;
                    for (at, (_, ev)) in (first..).zip(host.records.drain(..)) {
                        truth.extend(ev.into_iter().map(|e| (at, e)));
                    }
                    // Jump, act in the air, then freeze until after the landing. Only a tap: the room repeats
                    // a frozen player's last input, and a held jump would keep them up.
                    mine.buttons = if (8..13).contains(&f) {
                        sim::buttons::HOVER
                    } else {
                        0
                    };
                    if f == ACT {
                        me.m.as_mut().unwrap().pending = Some(act);
                    }
                    owed += 16;
                    let seat = me.local_human_seat();
                    let lands = |net: &Net| {
                        let all = net.sim().unwrap().artificers();
                        all.iter().any(|w| w.seat == seat && w.grounded)
                    };
                    if frozen == 400 && f == thaw && f < ACT + MOST && !lands(&host) {
                        thaw += 1;
                    }
                    if (ACT + 1..thaw).contains(&f) {
                        continue;
                    }
                    me.step(owed, &mut mine);
                    owed = 0;
                    if f == ACT || f == thaw {
                        grounded.push(lands(&me));
                    }
                    if !me.records.is_empty() && f > ACT + 1 && f < ACT + 60 {
                        let sim = me.sim().unwrap();
                        let id = sim
                            .artificers()
                            .iter()
                            .find(|w| w.seat == me.local_human_seat() && w.alive)
                            .map(|w| w.id);
                        // Cast effects start at the body in this list, so it has to be drawn.
                        let mut views = sim.artificers();
                        me.draw_own(&mut views);
                        assert!(id.is_none_or(|id| views.iter().any(|w| w.id == id && w.alive)));
                    }
                    shown.extend(me.records.drain(..).flat_map(|(_, ev)| ev));
                }
                let end = tick(&me);
                let truth: Vec<_> = (truth.into_iter())
                    .filter(|(at, _)| *at <= end)
                    .map(|(_, e)| e)
                    .collect();
                let seat = me.local_human_seat();
                let id = (me.sim().unwrap().artificers().iter())
                    .find(|w| w.seat == seat)
                    .map(|w| w.id)
                    .unwrap();
                let acted = |list: &[SimEvent]| {
                    list.iter()
                        .filter(|e| {
                            matches!(e, SimEvent::Cast { artificer, .. } | SimEvent::SwiftCast { artificer, .. } if *artificer == id)
                        })
                        .count()
                };
                assert_eq!(
                    grounded,
                    [false, frozen == 400],
                    "{act:?}: in the air, then landed"
                );
                assert_eq!(acted(&truth), 1, "{act:?} reached the room");
                assert_eq!(
                    shown, truth,
                    "{act:?}, frozen {frozen} ms: the same, in order, once"
                );
            }
        }
    }

    /// A page frozen across its player's own knockout, or across their drop-in, comes back to the
    /// state the room is in: the pick prompt, the body and "Not safe there" all follow the sim.
    #[test]
    fn live_trial_a_freeze_across_a_knockout_or_a_drop_in_leaves_the_pick_right() {
        for (at_knockout, at_pick) in [(0, 0), (500, 0), (1500, 0), (2500, 0), (0, 500), (0, 1500)]
        {
            let (mut room, mut host, mut me) = live_trial_room_with_hp("LAGKO", Some(5));
            let mut now = wall_ms();
            let mut other = HumanFrame::default();
            let mut mine = HumanFrame {
                aim: 16_384,
                ..Default::default()
            };
            let seat = me.local_human_seat();
            let life = |net: &Net| {
                let sim = net.sim().unwrap();
                let w = (sim.artificers().into_iter())
                    .find(|w| w.seat == seat)
                    .unwrap();
                (w.alive, sim.live_life(w.id).unwrap().down)
            };
            let tick = |net: &Net| net.sim().unwrap().tick_count();
            let case = format!("frozen {at_knockout} ms at the knockout, {at_pick} ms at the pick");
            let mut rooms_view = std::collections::BTreeMap::new();
            let (mut frozen_until, mut cast, mut picked, mut kos, mut owed) =
                (0, false, None, 0, 0);
            let mut back = false;
            for f in 0..900u32 {
                now += 16;
                room.pump(now);
                host.step(16, &mut other);
                host.records.clear();
                rooms_view.insert(tick(&host), life(&host));
                if host.finished() {
                    break;
                }
                owed += 16;
                if f < frozen_until {
                    continue;
                }
                if f >= 60 && !cast {
                    me.m.as_mut().unwrap().pending = Some(Act::Cast { slot: 5, power: 30 });
                    cast = true;
                    frozen_until = f + 1 + at_knockout / 16;
                }
                if let (Some(id), None) = (me.local_pick(), picked) {
                    let mut spots = Vec::new();
                    me.sim().unwrap().respawn_spots(id, &mut spots);
                    me.queue_respawn(spots[0].x, spots[0].y);
                    picked = Some(f);
                    frozen_until = f + 1 + at_pick / 16;
                }
                me.step(owed.min(1_000), &mut mine);
                owed = 0;
                let (alive, down) = life(&me);
                if let Some(room) = rooms_view.get(&tick(&me)) {
                    assert_eq!((alive, down), *room, "{case}, frame {f}");
                }
                let open = (1..=sim::RESPAWN_PICK_TICKS).contains(&down);
                assert_eq!(
                    me.local_pick().is_some(),
                    open,
                    "{case}, frame {f}: the prompt"
                );
                assert_eq!(
                    me.refused_pick(),
                    None,
                    "{case}, frame {f}: nothing was refused"
                );
                let id = (me.sim().unwrap().artificers().iter())
                    .find(|w| w.seat == seat)
                    .map(|w| w.id)
                    .unwrap();
                kos += (me.records.drain(..).flat_map(|(_, ev)| ev))
                    .filter(|e| {
                        matches!(e, SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. } if *artificer == id)
                    })
                    .count();
                if alive && picked.is_some() {
                    back = true;
                    break;
                }
            }
            assert!(cast && back, "{case}: knocked out and back in");
            assert_eq!(kos, 1, "{case}: the knockout is shown once");
        }
    }

    /// Twenty seconds of a Live Trial between two players and two bots, who all cast: each tick's
    /// stats and events, and the sim at the end.
    ///
    /// On an emulated clock, so that it is the same fight on every machine. Two things in a page go by
    /// real time: its pings, and how many ticks it runs in one frame to catch up. So its bots, which only
    /// look at the match, saw another moment of it on a busy machine, and the fight went differently.
    pub(crate) fn a_four_player_fight() -> (Sim, Vec<(sim::TickStats, Vec<SimEvent>)>) {
        let clock = Rc::new(std::cell::Cell::new(0u64));
        EMULATED_CLOCK.set(Some((1_000_000, Rc::clone(&clock))));
        let (mut room, mut a, mut b) = live_trial_room("BUSYFOUR");
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        let mut ticks = Vec::new();
        for f in 0..1_200u32 {
            clock.set(clock.get() + 16);
            room.pump(wall_ms());
            for (i, (net, human)) in [&mut a, &mut b].into_iter().zip(&mut humans).enumerate() {
                // 20 degrees up, at each other.
                human.aim = if i == 0 { 3_640 } else { 29_127 };
                if f % 15 == 0 {
                    let slot = [5, 6, 0, 2, 3][(f / 15) as usize % 5];
                    net.m.as_mut().unwrap().pending = Some(Act::Cast { slot, power: 70 });
                }
                net.step(16, human);
            }
            ticks.append(&mut a.records);
            b.records.clear();
        }
        let mut sim = a.sim().unwrap().clone();
        EMULATED_CLOCK.set(None);
        println!(
            "FIGHT {} ticks, {} explosions, state {:016x}",
            ticks.len(),
            (ticks.iter().flat_map(|t| &t.1))
                .filter(|e| matches!(e, SimEvent::Explosion { .. }))
                .count(),
            sim.state_hash()
        );
        (sim, ticks)
    }

    /// The fight does not depend on how fast this machine is.
    #[test]
    fn a_four_player_fight_is_the_same_every_time() {
        let (mut first, ticks) = a_four_player_fight();
        // What went before, such as a cold cache, must not matter either.
        let (mut again, more) = a_four_player_fight();
        assert_eq!(first.state_hash(), again.state_hash());
        assert_eq!(ticks.len(), more.len());
    }

    #[test]
    #[ignore = "prints how much of a cast a lagging watcher is shown in turns"]
    fn measure_what_a_lagging_watcher_is_shown_in_turns() {
        measure_lag(false);
    }

    #[test]
    #[ignore = "prints how much of a cast a lagging watcher is shown in a Live Trial"]
    fn measure_what_a_lagging_watcher_is_shown_in_a_live_trial() {
        measure_lag(true);
    }

    fn measure_lag(live: bool) {
        {
            let smooth = Lag {
                live,
                frozen: 0,
                frame_ms: 16,
                deliver: 16,
            };
            let mut cases = vec![smooth];
            cases.extend(
                [128, 192, 256, 512, 1024, 1600, 2500].map(|frozen| Lag { frozen, ..smooth }),
            );
            cases.extend([48, 96, 128, 192, 256].map(|frame_ms| Lag { frame_ms, ..smooth }));
            cases.extend([96, 128, 192, 256, 400].map(|deliver| Lag { deliver, ..smooth }));
            for lag in cases {
                #[rustfmt::skip]
                let (mut runs, mut cast, mut hurt, mut lost, mut all, mut other, mut others, mut burst) =
                    (0, 0, 0, 0, 0, 0, 0, 0);
                for run in 0..8 {
                    let Some((truth, seen)) = watch_a_cast(lag, run) else {
                        continue;
                    };
                    runs += 1;
                    cast += u32::from(seen.casts < truth.casts);
                    hurt += u32::from(seen.damage < truth.damage);
                    lost += truth.damage.saturating_sub(seen.damage);
                    all += truth.damage;
                    other += truth.other.saturating_sub(seen.other);
                    others += truth.other;
                    burst = burst.max(seen.burst);
                    assert!(
                        seen.casts <= truth.casts && seen.damage <= truth.damage,
                        "shown twice"
                    );
                }
                println!(
                    "LAG {} frozen {:4} frame {:3} delivery {:3}: a cast missed {cast}/{runs}, damage missed {hurt}/{runs} ({}% of it), other events {}%, most ticks in a frame {burst}",
                    if live { "live " } else { "turns" },
                    lag.frozen,
                    lag.frame_ms,
                    lag.deliver,
                    lost * 100 / all.max(1),
                    other * 100 / others.max(1),
                );
            }
        }
    }

    #[test]
    fn reconnect_catchup_burst_steps_and_suppresses_your_turn_and_vfx() {
        let mut room_host = RoomHost::new(
            RoomConfig::new(RoomCode("CATCH2".into()), RoomKind::Relay),
            entropy(),
        );
        let mut host = connect_relay_peer(&mut room_host, "CATCH2", "Aria");
        let mut guest = connect_relay_peer(&mut room_host, "CATCH2", "Bram");
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);

        let guest_token = guest.session.token().cloned().expect("guest seat token");
        if let Some((_, blob)) = level_table().first() {
            let _ = host.session.set_level(blob.clone());
        }
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        host.fill_spellbooks();
        guest.fill_spellbooks();
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        let _ = host.session.lobby_op(LobbyOp::SetReady(true));
        let _ = guest.session.lobby_op(LobbyOp::SetReady(true));
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        let _ = host.session.lobby_op(LobbyOp::Start);
        pump_relay(&mut room_host, &mut [&mut host, &mut guest], 8);
        host.begin_match();
        guest.begin_match();

        // Play past 2 full turns on both peers so there is a substantial canonical log (~320+ ticks
        // including historical turns where Guest was active).
        let mut h_frame = HumanFrame::default();
        let mut g_frame = HumanFrame::default();
        let mut turns_passed = 0u32;
        for _ in 0..800 {
            room_host.pump(wall_ms());
            if host.human_turn()
                && host
                    .sim()
                    .is_some_and(|s| s.turn().phase == TurnPhase::Action)
                && host.sim().unwrap().tick_count().is_multiple_of(24)
            {
                h_frame.end_turn = true;
                turns_passed += 1;
            }
            if guest.human_turn()
                && guest
                    .sim()
                    .is_some_and(|s| s.turn().phase == TurnPhase::Action)
                && guest.sim().unwrap().tick_count().is_multiple_of(24)
            {
                g_frame.end_turn = true;
                turns_passed += 1;
            }
            host.step(16, &mut h_frame);
            guest.step(16, &mut g_frame);
            if turns_passed >= 4 && host.sim().unwrap().tick_count() >= 320 {
                break;
            }
        }
        let live_ticks = host.sim().unwrap().tick_count();
        assert!(
            live_ticks >= 320,
            "expected >= 320 ticks of match history, got {live_ticks}"
        );

        // Simulate a reloaded Guest tab reconnecting with its stored `SeatToken`.
        let (peer_end, host_end) = Loopback::pair();
        assert!(room_host.accept(host_end).is_some());
        let mut reloaded = Net::new_with_token(
            Link::Remote,
            "CATCH2",
            "Bram",
            TransportKind::Relay,
            Some(guest_token),
            once_transport(AnyTransport(Box::new(peer_end))),
        );
        pump_relay(&mut room_host, &mut [&mut reloaded], 8);
        reloaded.begin_match();

        assert!(
            reloaded.catching_up(),
            "reloaded client must enter catching_up mode with queued historical log"
        );
        assert!(
            !reloaded.human_turn(),
            "human_turn must be false while catching up"
        );
        let pre_facts = reloaded
            .facts(&HumanFrame::default())
            .expect("hud facts while catching up");
        assert!(pre_facts.catching_up);
        assert!(pre_facts.aim.is_none());
        assert!(pre_facts.callout.is_none());

        // Burst-step frames until caught up: intermediate catch-up frames must skip VFX/audio
        // records and suppress "Your Turn!" callouts, and converge in far fewer frames than 1x.
        let mut frames = 0u32;
        let mut saw_burst = false;
        let mut r_frame = HumanFrame::default();
        while reloaded.catching_up() && frames < 120 {
            let before = reloaded.sim().unwrap().tick_count();
            reloaded.records.clear();
            reloaded.step(16, &mut r_frame);
            let after = reloaded.sim().unwrap().tick_count();
            if after.saturating_sub(before) > MAX_TICKS_PER_CALL {
                saw_burst = true;
            }
            assert!(reloaded.records.is_empty(), "old effects on frame {frames}");
            assert!(reloaded.held.is_empty());
            assert!(reloaded.callout.is_none());
            if reloaded.catching_up() {
                assert!(!reloaded.human_turn());
            }
            frames += 1;
        }

        assert!(
            !reloaded.catching_up(),
            "reloaded client failed to catch up within 120 frames"
        );
        assert!(
            saw_burst,
            "catch-up must burst-step more than MAX_TICKS_PER_CALL ({MAX_TICKS_PER_CALL}) ticks/frame"
        );
        assert!(
            frames * MAX_TICKS_PER_CALL < live_ticks,
            "catch-up took {frames} frames for {live_ticks} ticks (expected fast burst)"
        );
        let live_facts = reloaded
            .facts(&HumanFrame::default())
            .expect("hud facts once live");
        assert!(!live_facts.catching_up);
        // Deterministic convergence on HP after catch-up.
        let host_hps: Vec<u16> = host
            .sim()
            .unwrap()
            .artificers()
            .iter()
            .map(|w| w.hp)
            .collect();
        let reloaded_hps: Vec<u16> = reloaded
            .sim()
            .unwrap()
            .artificers()
            .iter()
            .map(|w| w.hp)
            .collect();
        assert_eq!(reloaded_hps, host_hps);
    }

    #[test]
    fn live_trial_departure_shows_out_while_others_play() {
        let (mut room, mut host, mut guest) = live_trial_room("EXIT01");
        let mut input = HumanFrame::default();
        let seat = SeatId(1);
        guest.session.concede(seat).unwrap();
        let base = wall_ms();
        for frame in 1..=30 {
            room.pump(base + frame * 16);
            host.step(16, &mut input);
        }
        assert!(!host.finished());
        let facts = host.facts(&input).unwrap();
        let player = facts
            .artificers
            .iter()
            .find(|w| w.seat == Some(seat))
            .unwrap();
        assert_eq!((player.hp, player.lives, player.down), (0, Some(0), false));
        assert_eq!(host.state_json()["lives"][1], 0);
    }

    #[test]
    fn live_trial_return_after_a_split_explains_the_ending_once() {
        let mut c = Core::with_mode(Mode::Real);
        let (host, a, b) = live_trial_room_with("SPLIT1", None, &[], None);
        let mut room = host.room().clone();
        let now = wall_ms() + 2100;
        room.tick(now);
        let tick = proto::LIVE_HASH_INTERVAL_TICKS;
        for (peer, hash) in [(&a, 1), (&b, 2)] {
            let vote = proto::LiveHash {
                tick,
                hash,
                ended: false,
                outcome: None,
                tally: None,
            };
            room.handle(
                now,
                peer.me().unwrap(),
                proto::ClientMsg::LiveHash(vote),
                [0; 16],
            );
        }
        assert_eq!(room.phase(), proto::RoomPhase::Desynced { turn: tick });
        for peer in [&a, &b] {
            room.closed(now, peer.me().unwrap());
        }
        let mut relay = RoomHost::from_room(room, entropy());
        let (page, socket) = Loopback::pair();
        relay.accept(socket).unwrap();
        let net = Net::new_with_token(
            Link::Remote,
            "SPLIT1",
            "Hecate",
            TransportKind::Relay,
            b.session.token().cloned(),
            once_transport(AnyTransport(Box::new(page))),
        );
        c.shell.rooms.install_net(net);
        c.shell.rooms.local = true;
        c.shell.rooms.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Rejoining,
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });
        for _ in 0..12 {
            relay.pump(now);
            c.tick(16);
        }
        assert_eq!(screen(&c), "screen.title");
        let notice = ui::ids::TOAST_LOBBY_UNCONFIRMED.id();
        assert_eq!(
            c.shell.snapshot().nodes[&notice].label,
            "This match couldn't be confirmed and ended without a result."
        );
        assert!(c.shell.rooms.online.is_none());
        for _ in 0..320 {
            c.tick(16);
        }
        assert!(!c.shell.snapshot().nodes.contains_key(&notice));
    }

    /// The dialog of a lost picture goes by this. The relay's own rule is in its `history_tests.rs`.
    #[test]
    fn a_live_trial_lets_a_reloaded_page_back_for_three_minutes() {
        assert_eq!(super::rejoin_ms(0), 180_000);
        assert_eq!(super::rejoin_ms(proto::LIVE_LOG_RING_TICKS - 60), 1_000);
        assert_eq!(super::rejoin_ms(proto::LIVE_LOG_RING_TICKS), 0);
        assert_eq!(super::rejoin_ms(u32::MAX), 0);
    }

    #[test]
    fn only_a_late_seat_refusal_gives_one_notice() {
        for code in [
            ErrorCode::InProgress,
            ErrorCode::BadToken,
            ErrorCode::RoomNotFound,
            ErrorCode::RateLimited,
        ] {
            let mut c = Core::with_mode(Mode::Real);
            let mut host = RoomHost::new(
                RoomConfig::new(RoomCode("RETURN".into()), RoomKind::Relay),
                entropy(),
            );
            let mut net = connect_relay_peer(&mut host, "RETURN", "Ada");
            net.events
                .push(SessionEvent::Failed(Failure::Refused(code)));
            NET.with(|n| *n.borrow_mut() = Some(net));
            c.shell.rooms.local = true;
            c.shell.rooms.online = Some(OnlineRoom {
                kind: OnlineKind::Relay,
                phase: OnlinePhase::Rejoining,
                shown: None,
                waiting_since: None,
                last_change: 0,
                tokens: Vec::new(),
                over: false,
            });
            c.tick(16);
            let notice = ui::ids::TOAST_LOBBY_LATE_RETURN.id();
            let snap = c.shell.snapshot();
            assert_eq!(
                snap.nodes.get(&notice).map(|n| n.label.as_str()),
                (code == ErrorCode::InProgress).then_some("It's too late to rejoin this match.")
            );
            for _ in 0..320 {
                c.tick(16);
            }
            assert!(!c.shell.snapshot().nodes.contains_key(&notice));
        }
    }

    #[test]
    fn duplicate_tab_replaced_event_surfaces_another_tab_toast_on_title() {
        assert_eq!(
            toast_after(Failure::ReplacedInAnotherTab),
            "Room is open in another tab"
        );
    }

    #[test]
    fn a_page_that_sends_too_much_is_told_to_reload() {
        assert_eq!(
            toast_after(Failure::Refused(ErrorCode::RateLimited)),
            "Your connection could not keep up. Reload the page to rejoin the match"
        );
    }

    /// Ends the session of a page in a relay room, and reads what the title then says.
    fn toast_after(why: Failure) -> String {
        let mut c = Core::with_mode(Mode::Real);
        let mut host = RoomHost::new(
            RoomConfig::new(RoomCode("DUPTAB".into()), RoomKind::Relay),
            entropy(),
        );
        let net = connect_relay_peer(&mut host, "DUPTAB", "Aria");
        NET.with(|n| *n.borrow_mut() = Some(net));
        c.shell.rooms.local = true;
        c.shell.rooms.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Joining { create: None },
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });
        for _ in 0..16 {
            host.pump(wall_ms());
            c.tick(16);
            if screen(&c) == "screen.lobby_room" {
                break;
            }
        }
        assert_eq!(screen(&c), "screen.lobby_room");

        with_net(|n| n.events.push(SessionEvent::Failed(why)));
        c.tick(16);

        assert_eq!(screen(&c), "screen.title");
        let snap = c.shell.snapshot();
        let toast = snap
            .nodes
            .get(&QaId::parse("toast.lobby.host_left").unwrap())
            .expect("toast.lobby.host_left");
        toast.label.clone()
    }

    #[test]
    fn join_ignores_duplicate_request_while_connecting_same_room() {
        let mut c = Core::with_mode(Mode::Real);
        let mut host = RoomHost::new(
            RoomConfig::new(RoomCode("DUPJ01".into()), RoomKind::Relay),
            entropy(),
        );
        let net = connect_relay_peer(&mut host, "DUPJ01", "Aria");
        NET.with(|n| *n.borrow_mut() = Some(net));
        c.shell.rooms.local = true;
        c.shell.rooms.online_room = Some("DUPJ01".into());
        c.shell.rooms.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Joining { create: None },
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });

        let out = c.shell.rooms.join(&RoomCode("dupj01".into()), "Aria");
        assert!(out.is_empty(), "duplicate join must be an idempotent no-op");
        assert!(c.shell.rooms.local);
        assert!(matches!(
            c.shell.rooms.online.as_ref().map(|r| r.phase),
            Some(OnlinePhase::Joining { create: None })
        ));
        // Original handshake still completes normally into the room with no ghost seat.
        for _ in 0..16 {
            host.pump(wall_ms());
            c.tick(16);
            if screen(&c) == "screen.lobby_room" {
                break;
            }
        }
        assert_eq!(screen(&c), "screen.lobby_room");
        assert_eq!(
            c.shell.model.room().map(|r| r.lobby.seats.len()),
            Some(1),
            "only one seat should exist after duplicate join attempt"
        );
    }

    /// Refused for its version, the page says so whatever it was doing, and never stays in a dead room.
    #[test]
    fn an_outdated_page_reads_that_it_must_reload() {
        let create = OnlinePhase::Joining {
            create: Some(MatchMode::Duel),
        };
        let ways = [
            ("create", create, "err.create.server_failed"),
            ("rejoin", OnlinePhase::Rejoining, "toast.lobby.outdated"),
            ("in the lobby", create, "toast.lobby.outdated"),
            (
                "a player directly",
                OnlinePhase::Joining { create: None },
                "err.p2p.ice_failed",
            ),
        ];
        for (way, phase, id) in ways {
            let direct = way == "a player directly";
            let mut c = Core::with_mode(Mode::Real);
            let mut host = RoomHost::new(
                RoomConfig::new(RoomCode("OLDPG1".into()), RoomKind::Relay),
                entropy(),
            );
            if way == "create" {
                // The window that made the room waits for the answer.
                click(&mut c, "station.hub.simulator");
                click(&mut c, "btn.title.create_room");
                c.shell
                    .model
                    .update(UiAction::Click(ui::ids::BTN_CREATE_CONFIRM.id()));
            }
            NET.with(|n| *n.borrow_mut() = Some(connect_relay_peer(&mut host, "OLDPG1", "Aria")));
            c.shell.rooms.local = true;
            c.shell.rooms.online_room = Some("OLDPG1".into());
            c.shell.rooms.online = Some(OnlineRoom {
                kind: if direct {
                    OnlineKind::P2pGuest
                } else {
                    OnlineKind::Relay
                },
                phase,
                shown: None,
                waiting_since: None,
                last_change: 0,
                tokens: Vec::new(),
                over: false,
            });
            if way == "in the lobby" {
                for _ in 0..16 {
                    host.pump(wall_ms());
                    c.tick(16);
                }
                assert_eq!(screen(&c), "screen.lobby_room");
            }
            let refused = Failure::Refused(ErrorCode::VersionMismatch);
            with_net(|n| n.events.push(SessionEvent::Failed(refused)));
            c.tick(16);
            let nodes = c.shell.snapshot().nodes.clone();
            let node = (nodes.get(&QaId::parse(id).unwrap()))
                .unwrap_or_else(|| panic!("{way}: nothing says so, on {}", screen(&c)));
            let text = node.error_text.as_ref().unwrap_or(&node.label);
            let says = if direct {
                "different versions"
            } else {
                "out of date"
            };
            assert!(text.contains(says), "{way}: {text}");
            // The next room this page leaves clears its stored seat as usual.
            assert!(!c.shell.rooms.preserve_storage, "{way}");
            assert_eq!(screen(&c), "screen.title", "{way}");
            assert!(!c.shell.rooms.local, "{way}: the room is still open");
            NET.with(|n| *n.borrow_mut() = None);
        }
    }

    /// An outdated page in a party is taken along right after its own refusal, and refused again. That second
    /// time cost it the seat, and after the reload it sat in the lobby twice.
    #[test]
    fn a_page_refused_for_its_version_keeps_its_seat_until_the_reload() {
        let stored = || crate::seat_storage::load().map(|(room, _)| room);
        let enter = |c: &mut Core, phase| {
            let mut host = RoomHost::new(
                RoomConfig::new(RoomCode("OLDPG2".into()), RoomKind::Relay),
                entropy(),
            );
            let net = connect_relay_peer(&mut host, "OLDPG2", "Aria");
            NET.with(|n| *n.borrow_mut() = Some(net));
            c.shell.rooms.local = true;
            c.shell.rooms.online_room = Some("OLDPG2".into());
            c.shell.rooms.online = Some(OnlineRoom {
                kind: OnlineKind::Relay,
                phase,
                shown: None,
                waiting_since: None,
                last_change: 0,
                tokens: Vec::new(),
                over: false,
            });
            host
        };
        let welcome = |c: &mut Core, host: &mut RoomHost<Loopback>| {
            for _ in 0..16 {
                host.pump(wall_ms());
                c.tick(16);
            }
            assert_eq!(screen(c), "screen.lobby_room");
            assert_eq!(stored().as_deref(), Some("OLDPG2"));
        };
        let refuse = |c: &mut Core| {
            let refused = Failure::Refused(ErrorCode::VersionMismatch);
            with_net(|n| n.events.push(SessionEvent::Failed(refused)));
            c.tick(16);
            assert_eq!(stored().as_deref(), Some("OLDPG2"));
        };
        // Refused in the lobby, or on the way back to it.
        for first in [OnlinePhase::InRoom, OnlinePhase::Rejoining] {
            let mut c = Core::with_mode(Mode::Real);
            let join = OnlinePhase::Joining { create: None };
            let mut host = enter(&mut c, join);
            welcome(&mut c, &mut host);
            if first == OnlinePhase::Rejoining {
                c.shell.rooms.close_room_keeping_storage();
                host = enter(&mut c, first);
            }
            refuse(&mut c);
            drop(host);
            // Every join begins with this, and is refused as well.
            c.shell.rooms.close_room();
            assert_eq!(stored().as_deref(), Some("OLDPG2"), "{first:?}");
            let _host = enter(&mut c, join);
            refuse(&mut c);
            // Once a server lets the page in, leaving a room forgets the seat as always.
            c.shell.rooms.close_room();
            let mut host = enter(&mut c, join);
            welcome(&mut c, &mut host);
            c.shell.rooms.close_room();
            assert_eq!(stored(), None, "{first:?}");
        }
    }

    #[test]
    fn rejoin_keeps_seat_alive_on_transient_reconnect_and_only_clears_on_terminal_failure() {
        assert!(!should_clear_seat_on_rejoin_failure(&Failure::GaveUp));
        assert!(!should_clear_seat_on_rejoin_failure(&Failure::Refused(
            ErrorCode::RateLimited
        )));
        assert!(!should_clear_seat_on_rejoin_failure(&Failure::Refused(
            ErrorCode::VersionMismatch
        )));
        assert!(!should_clear_seat_on_rejoin_failure(
            &Failure::ReplacedInAnotherTab
        ));
        assert!(should_clear_seat_on_rejoin_failure(&Failure::Refused(
            ErrorCode::RoomNotFound
        )));
        assert!(should_clear_seat_on_rejoin_failure(&Failure::Refused(
            ErrorCode::BadToken
        )));
        assert!(should_clear_seat_on_rejoin_failure(&Failure::HostLeft));

        let mut c = Core::with_mode(Mode::Real);
        let mut host = RoomHost::new(
            RoomConfig::new(RoomCode("REJN02".into()), RoomKind::Relay),
            entropy(),
        );
        let net = connect_relay_peer(&mut host, "REJN02", "Aria");
        NET.with(|n| *n.borrow_mut() = Some(net));
        c.shell.rooms.local = true;
        c.shell.rooms.online_room = Some("REJN02".into());
        c.shell.rooms.online = Some(OnlineRoom {
            kind: OnlineKind::Relay,
            phase: OnlinePhase::Rejoining,
            shown: None,
            waiting_since: None,
            last_change: 0,
            tokens: Vec::new(),
            over: false,
        });

        // A transient Reconnecting event must keep the room handle alive in Rejoining state.
        with_net(|n| n.events.push(SessionEvent::Reconnecting));
        c.tick(16);
        assert!(c.shell.rooms.local);
        let r = c
            .shell
            .rooms
            .online
            .as_ref()
            .expect("rejoining room must remain open on Reconnecting");
        assert_eq!(r.phase, OnlinePhase::Rejoining);
        assert_eq!(r.shown, Some(TransportState::Reconnecting));

        // The same connection still completes its Welcome cleanly into the lobby.
        for _ in 0..16 {
            host.pump(wall_ms());
            c.tick(16);
            if screen(&c) == "screen.lobby_room" {
                break;
            }
        }
        assert_eq!(screen(&c), "screen.lobby_room");
    }

    fn test_match(names: &[&str], hp: u16) -> Scorecard {
        Scorecard {
            stats: vec![RowStats::default(); names.len()],
            teams: (0..names.len())
                .map(|i| sim::TeamId(u8::try_from(i).unwrap_or(u8::MAX)))
                .collect(),
            turn_seat: Some(0),
            turn_cast: false,
            artificer_hp: vec![hp; names.len()],
            live: false,
            full_tide: false,
            weather_fatal: 0,
            finale: false,
            storm_damage: 0,
            storm_kos: 0,
            credit: credit::LiveCredit::default(),
            last_cast: credit::LastCast::default(),
            knockouts: Vec::new(),
        }
    }

    fn rows_of(m: &Scorecard, end_tick: u32) -> Vec<PostMatchRow> {
        ["Player".to_owned(), "Easy Bot".to_owned()]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let s = m.stats[i];
                PostMatchRow {
                    name: name.clone(),
                    team: sim::TeamId(i as u8),
                    survived_ticks: s.out_at.unwrap_or(end_tick),
                    damage_dealt: s.dealt,
                    env_damage: s.env,
                    self_damage: s.self_dmg,
                    kos: s.kos,
                    stolen: s.stolen,
                }
            })
            .collect()
    }

    #[test]
    fn storm_credit_counts_a_fatal_assist_only_once() {
        let at = sim::Px { x: 100, y: 100 };
        let victim = ArtificerId(0);
        let events = [
            SimEvent::Cast {
                artificer: ArtificerId(1),
                slot: 0,
                aim: 0,
                power: 80,
            },
            SimEvent::Damage {
                artificer: victim,
                amount: 1,
                kind: sim::DamageKind::Impact,
                at,
                cause: sim::DamageCause::Hit,
                by: Some(SeatId(1)),
                ticked: false,
            },
            SimEvent::Damage {
                artificer: victim,
                amount: 20,
                kind: sim::DamageKind::Shock,
                at,
                cause: sim::DamageCause::Storm,
                by: None,
                ticked: false,
            },
            SimEvent::Knockout {
                artificer: victim,
                at,
            },
        ];
        let mut score = test_match(&["Leader", "Rival"], 15);
        score.live = true;
        apply_match_events(&mut score, &events, &[Some(0), Some(1)], None, 12);
        assert_eq!(
            (score.storm_damage, score.storm_kos, score.stats[1].kos),
            (14, 0, 1)
        );
        let t = real_catalog().tables.clone();
        let mut init = sim::MatchInit::duel(42, &t);
        init.config.mode = MatchMode::Live;
        let world = Sim::new(t.clone(), &init).unwrap();
        let mut log =
            crate::replay::CastLogRecorder::new(vec![], vec![], vec![]).with_health(&[15, 15]);
        log.observe(&t, &world, &events);
        let rows = log.snapshot(&t);
        assert_eq!(rows.iter().map(|r| r.knockouts).sum::<u8>(), 1);
        let weather = rows.iter().find(|r| r.caster == "the Storm").unwrap();
        assert_eq!((weather.damage, weather.knockouts), (14, 0));
    }

    #[test]
    fn a_live_crush_credits_the_same_rival_as_the_stolen_life() {
        let mut score = test_match(&["Leader", "Rival", "Bystander"], 15);
        score.live = true;
        score.turn_seat = None;
        let owners = [Some(0), Some(1), Some(2)];
        let at = sim::Px { x: 100, y: 100 };
        let victim = ArtificerId(0);
        apply_match_events(
            &mut score,
            &[SimEvent::Damage {
                artificer: victim,
                amount: 1,
                kind: sim::DamageKind::Impact,
                at,
                cause: sim::DamageCause::Hit,
                by: Some(SeatId(1)),
                ticked: false,
            }],
            &owners,
            None,
            90,
        );
        score.turn_seat = None;
        apply_match_events(
            &mut score,
            &[
                SimEvent::Cast {
                    artificer: ArtificerId(2),
                    slot: 0,
                    aim: 0,
                    power: 80,
                },
                SimEvent::Damage {
                    artificer: victim,
                    amount: 20,
                    kind: sim::DamageKind::Impact,
                    at,
                    cause: sim::DamageCause::Crush,
                    by: None,
                    ticked: false,
                },
                SimEvent::Knockout {
                    artificer: victim,
                    at,
                },
                SimEvent::LifeTaken {
                    artificer: ArtificerId(1),
                    from: victim,
                    at,
                },
            ],
            &owners,
            None,
            100,
        );
        assert_eq!((score.stats[1].kos, score.stats[2].kos), (1, 0));
    }

    /// Whole matches of bots in both Live modes: the summary, the cast log and the simulation must
    /// name the same player for every knockout and every stolen life.
    #[test]
    fn summary_cast_log_and_rules_agree_on_every_live_knockout() {
        let data = crate::scene::GameData::load().unwrap();
        let (mut knockouts, mut stolen) = (0, 0);
        for (rules, seed) in [
            (sim::LiveRules::Leader, 1),
            (sim::LiveRules::Leader, 2),
            (sim::LiveRules::Leader, 3),
            (sim::LiveRules::Standard, 4),
            (sim::LiveRules::Standard, 5),
        ] {
            let mut init = MatchInit::duel(seed, &data.tables);
            init.config.mode = MatchMode::Live;
            init.config.live_rules = rules;
            init.config.hp = 40;
            init.seats[1].team = sim::TeamId(1);
            let mut third = init.seats[0].clone();
            third.team = sim::TeamId(2);
            init.seats.push(third);
            init.level.spawns.push((384, 200));
            let info = agent::MatchInfo::from_init(&init);
            let world = Sim::new(data.tables.clone(), &init).unwrap();
            let mut room = RoomSim::new(world, &init);
            let mut bots: Vec<_> = (0..3)
                .map(|i| agent::LiveBot::new(agent::BotKind::Tactical, SeatId(i)))
                .collect();
            let mut rule = credit::LiveCredit::default();
            let mut kos = [0u8; 3];
            let mut lives = [0u8; 3];
            let mut events = Vec::new();
            while !matches!(room.world.needs(), Needs::Finished(_)) {
                let inputs: Vec<_> = bots.iter_mut().map(|b| b.input(&room, &info)).collect();
                events.clear();
                proto::LockstepSim::tick_multi(&mut room, &inputs, &mut events);
                let tick = room.world.tick_count();
                // Everybody stands alone here, and an Artificer has its seat's number.
                rule.note(&events, tick, |by, victim| by.0 != victim.0);
                let mut credited = Vec::new();
                for e in &events {
                    match *e {
                        SimEvent::Knockout { artificer, .. }
                        | SimEvent::RingOut { artificer, .. } => {
                            if let Some((by, _)) = rule.take(artificer, tick) {
                                kos[usize::from(by.0)] += 1;
                                credited.push((by.0, artificer));
                            }
                        }
                        SimEvent::LifeTaken {
                            artificer, from, ..
                        } => {
                            assert!(credited.contains(&(artificer.0, from)), "tick {tick}");
                            lives[usize::from(artificer.0)] += 1;
                        }
                        _ => {}
                    }
                }
            }
            let stats = &room.score.stats;
            assert_eq!([0, 1, 2].map(|i| stats[i].kos), kos, "{rules:?} {seed}");
            assert_eq!([0, 1, 2].map(|i| stats[i].stolen), lives);
            let mut log = room.casts.snapshot(&data.tables);
            let names = ["Same", "Same", "Nina"].map(String::from);
            let names = room.casts.shown_names(&names);
            room.casts.tell_steals(&mut log, &names);
            // Every stolen life stands with a cast of the thief, and nowhere in the standard rules.
            let told = |s: &u8| {
                let mine = log.iter().filter(|e| e.seat == SeatId(*s));
                mine.map(|e| e.stolen_from.len() as u8).sum::<u8>()
            };
            assert_eq!([0, 1, 2].map(|i| told(&i)), lives, "{rules:?} {seed}");
            let why = room.casts.why(&data.tables, &names);
            println!("{rules:?} {seed}: {why:?}");
            if rules == sim::LiveRules::Leader {
                assert_eq!(names, ["P1 Same", "P2 Same", "Nina"]);
                let won = matches!(room.world.needs(), Needs::Finished(Outcome::Win(_)));
                assert_eq!(why.is_some(), won);
            } else {
                assert_eq!((why, &names[0]), (None, &"Same".to_owned()));
            }
            assert!(log.is_sorted_by_key(|e| e.tick));
            for seat in 0..3u8 {
                let mine = log.iter().filter(|e| e.seat == SeatId(seat));
                let in_log: u32 = mine.map(|e| u32::from(e.knockouts)).sum();
                assert_eq!(in_log, u32::from(kos[usize::from(seat)]), "log of {seat}");
            }
            knockouts += kos.iter().map(|&k| u32::from(k)).sum::<u32>();
            stolen += lives.iter().map(|&k| u32::from(k)).sum::<u32>();
        }
        println!("{knockouts} knockouts, {stolen} lives stolen");
        assert!(knockouts >= 8 && stolen >= 1, "{knockouts} {stolen}");
    }

    /// One of three does nothing. The line under the winner must say what the score sheet says: "hit nobody" only
    /// of a winner without any damage, and a knockout only if somebody got it.
    #[test]
    fn the_line_under_the_winner_agrees_with_the_score_of_whole_matches() {
        let data = crate::scene::GameData::load().unwrap();
        let names = ["Mara", "Theo", "Nina"].map(String::from);
        let (mut waited, mut fought) = (0, 0);
        for seed in 1..=24 {
            if waited > 0 && fought > 2 {
                break;
            }
            let mut init = MatchInit::duel(seed, &data.tables);
            init.config.mode = MatchMode::Live;
            init.config.live_rules = sim::LiveRules::Leader;
            init.config.hp = 40;
            init.seats[1].team = sim::TeamId(1);
            let mut third = init.seats[0].clone();
            third.team = sim::TeamId(2);
            init.seats.push(third);
            init.level.spawns.push((384, 200));
            let info = agent::MatchInfo::from_init(&init);
            let world = Sim::new(data.tables.clone(), &init).unwrap();
            let mut room = RoomSim::new(world, &init);
            let mut bots: Vec<_> = (1..3)
                .map(|i| agent::LiveBot::new(agent::BotKind::Tactical, SeatId(i)))
                .collect();
            let mut events = Vec::new();
            let mut before = [0u8; 3];
            while !matches!(room.world.needs(), Needs::Finished(_)) {
                let mut inputs = vec![TickInput::default()];
                inputs.extend(bots.iter_mut().map(|b| b.input(&room, &info)));
                before = [0, 1, 2].map(|i| room.score.stats[i].kos);
                events.clear();
                proto::LockstepSim::tick_multi(&mut room, &inputs, &mut events);
            }
            let why = room.casts.why(&data.tables, &names);
            println!("{seed}: {why:?}");
            let Needs::Finished(Outcome::Win(team)) = room.world.needs() else {
                assert_eq!(why, None);
                continue;
            };
            let why = why.expect("a last fall");
            let stats = &room.score.stats;
            let won = &stats[usize::from(team.0)];
            let nothing = won.dealt + won.env == 0 && won.kos == 0;
            assert_eq!(why.starts_with("The Art of Waiting"), nothing, "{why}");
            if nothing {
                waited += 1;
                continue;
            }
            fought += 1;
            // Whoever got a knockout in the last tick is the one named.
            let got: Vec<_> = (0..3).filter(|&i| stats[i].kos > before[i]).collect();
            for (i, name) in names.iter().enumerate() {
                let named = why.contains(&format!("· {name} knocked out"));
                assert!(!named || got == [i], "{why}: {got:?}");
            }
            assert_eq!(
                why.contains("knocked out"),
                got.len() == 1,
                "{why}: {got:?}"
            );
        }
        assert!(waited > 0 && fought > 2, "{waited} waited, {fought} fought");
    }

    /// In turns a falling piece counts for the last cast, in the summary and in the cast log alike.
    #[test]
    fn a_crush_in_turns_counts_for_the_last_cast_in_both_views() {
        let t = real_catalog().tables.clone();
        let mut init = MatchInit::duel(42, &t);
        init.config.hp = 120;
        let mut third = init.seats[0].clone();
        third.team = sim::TeamId(2);
        init.seats.push(third);
        init.level.spawns.push((384, 200));
        let sim = Sim::new(t.clone(), &init).unwrap();
        let at = sim::Px { x: 1, y: 1 };
        let hurt = |who, by, amount, cause| SimEvent::Damage {
            artificer: ArtificerId(who),
            amount,
            kind: sim::DamageKind::Impact,
            at,
            cause,
            by,
            ticked: false,
        };
        // More than anybody has: both views count what was left.
        let crush = |who| {
            vec![
                hurt(who, None, 300, sim::DamageCause::Crush),
                SimEvent::Knockout {
                    artificer: ArtificerId(who),
                    at,
                },
            ]
        };
        let begin = |who: u8| {
            vec![
                SimEvent::PhaseChanged {
                    phase: TurnPhase::TurnIntro,
                    turn: u32::from(who),
                    round: 1,
                },
                SimEvent::TurnBegan {
                    seat: SeatId(who),
                    artificer: ArtificerId(who),
                },
            ]
        };
        let cast = |who| {
            vec![SimEvent::Cast {
                artificer: ArtificerId(who),
                slot: 0,
                aim: 0,
                power: 80,
            }]
        };
        let swift = |who| {
            vec![SimEvent::SwiftCast {
                artificer: ArtificerId(who),
                utility: 0,
            }]
        };
        let graze = |who| vec![hurt(who, Some(SeatId(0)), 5, sim::DamageCause::Hit)];
        // Per player: indirect, self-damage, KOs. Per line: seat, indirect to others, the
        // caster's own crush, KOs.
        type Rows = [(u32, u32, u8); 3];
        type Lines = &'static [(u8, u32, u32, u8)];
        let none = (0, 0, 0);
        let cases: [(&str, Vec<Vec<SimEvent>>, Rows, Lines); 9] = [
            (
                "cut loose onto a rival",
                vec![begin(0), cast(0), crush(1)],
                [(120, 0, 1), none, none],
                &[(0, 120, 0, 1)],
            ),
            (
                "onto the third player, as the next turn has begun",
                vec![begin(0), cast(0), begin(1), crush(2)],
                [(120, 0, 1), none, none],
                &[(0, 120, 0, 1)],
            ),
            (
                "onto the player whose turn has begun",
                vec![begin(0), cast(0), begin(1), crush(1)],
                [(120, 0, 1), none, none],
                &[(0, 120, 0, 1)],
            ),
            (
                "onto the same player, hurt a turn ago by somebody else than the caster",
                vec![
                    begin(0),
                    cast(0),
                    graze(1),
                    begin(2),
                    cast(2),
                    begin(1),
                    crush(1),
                ],
                [none, none, (115, 0, 1)],
                &[(0, 0, 0, 0), (2, 115, 0, 1)],
            ),
            (
                "onto the caster, whom a rival had hurt",
                vec![begin(0), cast(0), graze(1), begin(1), cast(1), crush(1)],
                [none, (0, 115, 0), none],
                &[(0, 0, 0, 0), (1, 0, 115, 0)],
            ),
            (
                "onto the caster of the turn before",
                vec![begin(0), cast(0), begin(1), crush(0)],
                [(0, 120, 0), none, none],
                &[(0, 0, 120, 0)],
            ),
            (
                "before anybody has cast",
                vec![begin(0), crush(1)],
                [none; 3],
                &[],
            ),
            (
                "by a Swift spell, which has no line of its own",
                vec![begin(0), cast(0), begin(1), swift(1), crush(2)],
                [none, (120, 0, 1), none],
                &[(0, 0, 0, 0)],
            ),
            (
                "by a Swift spell after the same player's cast",
                vec![begin(0), cast(0), swift(0), crush(2)],
                [(120, 0, 1), none, none],
                &[(0, 120, 0, 1)],
            ),
        ];
        for (what, ticks, rows, lines) in cases {
            let mut m = test_match(&["A", "B", "C"], 120);
            let books = init.seats.iter().map(|s| s.spellbook.clone()).collect();
            let mut log = crate::replay::CastLogRecorder::new(vec![], books, vec![]);
            // The room observes from its first tick on.
            log.observe(&t, &sim, &[]);
            let mut active = 0;
            for (i, ev) in ticks.iter().enumerate() {
                for e in ev {
                    if let SimEvent::TurnBegan { seat, .. } = e {
                        active = usize::from(seat.0);
                    }
                }
                let owners = [Some(0), Some(1), Some(2)];
                apply_match_events(&mut m, ev, &owners, Some(active), i as u32);
                log.observe(&t, &sim, ev);
                log.knocked_out(&m.knockouts, sim.tick_count());
            }
            let got = [0, 1, 2].map(|i| (m.stats[i].env, m.stats[i].self_dmg, m.stats[i].kos));
            assert_eq!(got, rows, "summary, {what}");
            let log = log.snapshot(&t);
            let got: Vec<_> = (log.iter())
                .map(|e| {
                    let others = e.indirect.unwrap().others;
                    (e.seat.0, others, e.crushed_self, e.knockouts)
                })
                .collect();
            // The test's world stands still, so to the log the graze has healed by the next tick.
            let full = |l: &(u8, u32, u32, u8)| {
                let up = |n: u32| if n == 115 { 120 } else { n };
                (l.0, up(l.1), up(l.2), l.3)
            };
            assert_eq!(
                got,
                lines.iter().map(full).collect::<Vec<_>>(),
                "log, {what}"
            );
        }
    }

    /// The same with nothing staged but the cuts: a turn match on a shipped map, where the brazier
    /// falls on somebody the world has already hurt, and the knockout follows on a later tick.
    #[test]
    fn a_real_crush_after_earlier_damage_reads_the_same_in_both_views() {
        let t = real_catalog().tables.clone();
        let (_, map) = (built_in_maps().iter())
            .find(|(id, _)| *id == "frozen_reliquary")
            .unwrap();
        let acid = real_catalog().mat("Acid").unwrap();
        let seats = [0, 1].map(|i| content::LocalSeat {
            team: sim::TeamId(i),
            spellbook: t.default_spellbook.clone(),
            skin: None,
        });
        let config = sim::MatchConfig::duel();
        let (start, blobs) = content::local_start(4, config, map, &seats).unwrap();
        // Whoever doesn't begin stands under the brazier.
        let (mut room, caster, victim) = (0..2)
            .find_map(|under| {
                let mut init = content::resolve(&start, &blobs, &t).unwrap();
                init.level.spawns[under] = (82, 172);
                let mut world = Sim::new(t.clone(), &init).unwrap();
                for x in 70..94 {
                    world.paint_cell(x, 173, sim::MatId(2));
                }
                let mut room = RoomSim::new(world, &init);
                for _ in 0..600 {
                    if room.world.turn().phase == TurnPhase::Action {
                        break;
                    }
                    let idle = TickInput::default();
                    proto::LockstepSim::tick(&mut room, idle, &mut Vec::new());
                }
                let caster = room.world.turn().active_seat?;
                let all = room.world.artificers();
                let victim = all.iter().find(|a| a.seat != Some(caster))?;
                ((victim.pos.x - 82).abs() < 8).then_some((room, caster, victim.id))
            })
            .expect("the waiting player stands under the brazier");
        let me = |room: &RoomSim| {
            let all = room.world.artificers();
            *all.iter().find(|a| a.id == victim).unwrap()
        };
        let full = me(&room).hp;
        let (mut cast, mut cut) = (false, false);
        // Tick, health left and the piece's damage.
        let mut crush = None;
        let mut out = None;
        for _ in 0..1_500 {
            let before = me(&room);
            if cast && !cut {
                let hurt = before.hp < full;
                for y in before.pos.y - 4..=before.pos.y + 4 {
                    for x in before.pos.x - 2..=before.pos.x + 2 {
                        let (x, y) = (x as u16, y as u16);
                        let mat = room.world.cells()
                            [usize::from(y) * usize::from(room.world.size().0) + usize::from(x)]
                        .mat;
                        if hurt && mat == acid {
                            room.world.paint_cell(x, y, sim::MatId::AIR);
                        } else if !hurt && mat == sim::MatId::AIR {
                            room.world.paint_cell(x, y, acid);
                        }
                    }
                }
                if hurt {
                    for (x, y) in [(68, 88), (69, 88), (92, 86), (93, 86)] {
                        room.world.paint_cell(x, y, sim::MatId::AIR);
                    }
                    cut = true;
                }
            }
            let input = TickInput {
                act: (!cast).then_some(sim::Act::Cast { slot: 0, power: 80 }),
                ..TickInput::default()
            };
            let mut events = Vec::new();
            proto::LockstepSim::tick(&mut room, input, &mut events);
            let tick = room.world.tick_count();
            let mut left = before.hp;
            for e in &events {
                match *e {
                    SimEvent::Cast { .. } => cast = true,
                    SimEvent::Damage {
                        artificer,
                        amount,
                        cause,
                        ..
                    } if artificer == victim => {
                        if cause == sim::DamageCause::Crush && crush.is_none() {
                            crush = Some((tick, left, amount));
                        }
                        left = left.saturating_sub(amount);
                    }
                    SimEvent::Knockout { artificer, .. } if artificer == victim => {
                        out = Some(tick);
                    }
                    _ => {}
                }
            }
            if out.is_some() {
                break;
            }
        }
        let (at, left, amount) = crush.expect("the brazier hits");
        let out = out.expect("a knockout");
        println!("{left} of {full} left, crushed for {amount} at {at}, out at {out}");
        assert!(
            (1..full).contains(&left) && amount > left,
            "{left} {amount}"
        );
        assert!(out > at, "the knockout follows later: {at} {out}");
        let stats = room.score.stats[usize::from(caster.0)];
        assert_eq!((stats.kos, stats.env), (1, u32::from(full)));
        let log = room.casts.snapshot(&t);
        let [line] = log.as_slice() else {
            panic!("one cast: {log:?}");
        };
        assert_eq!((line.seat, line.knockouts), (caster, 1));
        // The acid has no line. The piece counts for what was left, not for its whole force.
        assert_eq!(line.indirect.unwrap().others, u32::from(left));
    }

    #[test]
    fn a_live_claim_lasts_five_seconds_and_one_life() {
        let at = sim::Px { x: 1, y: 1 };
        let victim = ArtificerId(0);
        let hit = |by, amount| SimEvent::Damage {
            artificer: victim,
            amount,
            kind: sim::DamageKind::Impact,
            at,
            cause: sim::DamageCause::Hit,
            by: Some(SeatId(by)),
            ticked: false,
        };
        let out = SimEvent::RingOut {
            artificer: victim,
            at,
        };
        let owners = [Some(0), Some(1), Some(2)];
        let kos = |ticks: &[(u32, SimEvent)]| {
            let mut m = test_match(&["Leader", "Rival", "Other"], 100);
            m.live = true;
            m.turn_seat = None;
            for (tick, e) in ticks {
                apply_match_events(&mut m, std::slice::from_ref(e), &owners, None, *tick);
            }
            [0, 1, 2].map(|i| m.stats[i].kos)
        };
        let last = sim::KNOCKOUT_CREDIT_TICKS;
        assert_eq!(kos(&[(10, hit(1, 5)), (10 + last, out.clone())]), [0, 1, 0]);
        assert_eq!(kos(&[(10, hit(1, 5)), (11 + last, out.clone())]), [0, 0, 0]);
        // The last rival counts. A hit on oneself or one that did nothing changes nothing.
        let hits = [
            (10, hit(1, 5)),
            (20, hit(2, 5)),
            (30, hit(0, 5)),
            (40, hit(1, 0)),
        ];
        assert_eq!(kos(&[&hits[..], &[(50, out.clone())]].concat()), [0, 0, 1]);
        // A cast of the same tick is no claim, with or without an older hit by somebody else.
        let cast = SimEvent::Cast {
            artificer: ArtificerId(2),
            slot: 0,
            aim: 0,
            power: 80,
        };
        assert_eq!(kos(&[(50, cast.clone()), (50, out.clone())]), [0, 0, 0]);
        let late = [(10, hit(1, 5)), (50, cast), (50, out.clone())];
        assert_eq!(kos(&late), [0, 1, 0]);
        // Nor does what burns somebody during a cast become a claim for later.
        let burn = SimEvent::Damage {
            artificer: victim,
            amount: 5,
            kind: sim::DamageKind::Burn,
            at,
            cause: sim::DamageCause::Contact {
                mat: sim::MatId(17),
            },
            by: None,
            ticked: true,
        };
        let cast = SimEvent::SwiftCast {
            artificer: ArtificerId(2),
            utility: 0,
        };
        let during = [(50, cast), (50, burn)];
        assert_eq!(
            kos(&[&during[..], &[(80, out.clone())]].concat()),
            [0, 0, 0]
        );
        let hurt = [&[(10, hit(1, 5))], &during[..], &[(80, out.clone())]].concat();
        assert_eq!(kos(&hurt), [0, 1, 0]);
        // The next life starts without a claim.
        assert_eq!(
            kos(&[(10, hit(1, 5)), (20, out.clone()), (30, out)]),
            [0, 1, 0]
        );
    }

    #[test]
    fn full_tide_cannot_pay_a_player_for_ambient_burn_or_ko() {
        let mut score = test_match(&["Ash", "Cinder"], 15);
        score.full_tide = true;
        score.stats[1].last_by = Some(0);
        let owners = [Some(0), Some(1)];
        let at = sim::Px { x: 100, y: 100 };
        let artificer = ArtificerId(1);
        apply_match_events(
            &mut score,
            &[SimEvent::Damage {
                artificer,
                amount: 15,
                kind: sim::DamageKind::Burn,
                at,
                cause: sim::DamageCause::Tide,
                by: None,
                ticked: false,
            }],
            &owners,
            Some(0),
            100,
        );
        apply_match_events(
            &mut score,
            &[SimEvent::Knockout { artificer, at }],
            &owners,
            Some(0),
            160,
        );
        assert_eq!(score.artificer_hp, [15, 0]);
        assert_eq!(score.stats[1].out_at, Some(160));
        assert_eq!(score.stats[1].last_by, None);
        assert_eq!(score.stats[1].self_dmg, 0);
        assert_eq!(score.stats[0], RowStats::default());
    }

    /// A Live Trial where nobody cast used to end with 360 "self-damage" and
    /// "Own Worst Enemy", because the lava rises before the full tide.
    #[test]
    fn rising_lava_in_a_live_trial_is_nobodys_damage() {
        let owners = [Some(0), Some(1)];
        let at = sim::Px { x: 100, y: 100 };
        let burn = |cause, by| SimEvent::Damage {
            artificer: ArtificerId(1),
            amount: 40,
            kind: sim::DamageKind::Burn,
            at,
            cause,
            by,
            ticked: false,
        };
        let arena = [
            burn(sim::DamageCause::Tide, None),
            burn(
                sim::DamageCause::Contact {
                    mat: sim::MatId(18),
                },
                None,
            ),
            burn(sim::DamageCause::Status { stain: 2 }, None),
        ];
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        m.live = true;
        m.turn_seat = None;
        apply_match_events(&mut m, &arena, &owners, None, 100);
        assert_eq!(m.artificer_hp, [120, 0]);
        assert_eq!(m.stats, [RowStats::default(); 2]);
        assert!(highlight(&rows_of(&m, 200), &[]).starts_with("Cold Feet"));

        // The tide stays unowned after a hit. Damage the simulation does
        // give an owner still counts, including your own.
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        m.live = true;
        m.turn_seat = None;
        let owned = [
            burn(sim::DamageCause::Hit, Some(SeatId(0))),
            burn(sim::DamageCause::Tide, None),
            burn(sim::DamageCause::Blast, Some(SeatId(1))),
        ];
        apply_match_events(&mut m, &owned, &owners, None, 100);
        assert_eq!((m.stats[0].dealt, m.stats[0].env), (40, 0));
        assert_eq!(m.stats[1].self_dmg, 40);

        // In a duel, walking into lava on your own turn is still your doing.
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        m.turn_seat = Some(1);
        apply_match_events(&mut m, &arena[1..2], &owners, Some(1), 100);
        assert_eq!(m.stats[1].self_dmg, 40);
    }

    #[test]
    fn env_chain_blast_lava_tide_and_ringout_credit_stats_and_kos() {
        let seat_map = [Some(0usize), Some(1usize)];
        let px = sim::Px { x: 100, y: 100 };

        // (a) CT-4: 120-HP gunpowder-shelf chain blast (`by: None`) on Easy Bot's turn.
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        let ev = vec![
            SimEvent::TurnBegan {
                seat: SeatId(1),
                artificer: ArtificerId(1),
            },
            SimEvent::Cast {
                artificer: ArtificerId(1),
                slot: 0,
                aim: 0,
                power: 80,
            },
            SimEvent::Damage {
                artificer: ArtificerId(0),
                amount: 120,
                kind: sim::DamageKind::Blast,
                at: px,
                cause: sim::DamageCause::Blast,
                by: None,
                ticked: false,
            },
            SimEvent::Knockout {
                artificer: ArtificerId(0),
                at: px,
            },
        ];
        apply_match_events(&mut m, &ev, &seat_map, Some(1), 240);
        assert_eq!(m.stats[1].env, 120);
        assert_eq!(m.stats[1].kos, 1);
        assert_eq!(m.stats[0].out_at, Some(240));
        let hl = highlight(&rows_of(&m, 240), &[]);
        assert!(
            !hl.contains("Cold Feet") && hl.contains("Easy Bot") && hl.contains("120"),
            "chain-blast KO must celebrate the killer, got: {hl}"
        );

        // (b) Direct hit + Rising Lava Tide KO (`DamageCause::Tide, by: None`).
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        let ev = vec![
            SimEvent::TurnBegan {
                seat: SeatId(0),
                artificer: ArtificerId(0),
            },
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 35,
                kind: sim::DamageKind::Impact,
                at: px,
                cause: sim::DamageCause::Hit,
                by: Some(SeatId(0)),
                ticked: false,
            },
            SimEvent::SuddenDeath { round: 6 },
            SimEvent::TurnBegan {
                seat: SeatId(1),
                artificer: ArtificerId(1),
            },
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 85,
                kind: sim::DamageKind::Burn,
                at: px,
                cause: sim::DamageCause::Tide,
                by: None,
                ticked: false,
            },
            SimEvent::Knockout {
                artificer: ArtificerId(1),
                at: px,
            },
        ];
        let flags = apply_match_events(&mut m, &ev, &seat_map, Some(1), 600);
        assert!(flags.sudden_death_began);
        assert_eq!(m.stats[0].dealt, 35);
        assert_eq!(m.stats[0].env, 85);
        assert_eq!(m.stats[0].kos, 1);
        let hl = highlight(&rows_of(&m, 600), &[]);
        assert_eq!(hl, "Heaviest Hand: Player · 120 damage");

        // (c) Self-plunge into Rising Lava Tide with zero prior opponent hits -> self_dmg (not Cold Feet).
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        let ev = vec![
            SimEvent::TurnBegan {
                seat: SeatId(0),
                artificer: ArtificerId(0),
            },
            SimEvent::Damage {
                artificer: ArtificerId(0),
                amount: 120,
                kind: sim::DamageKind::Burn,
                at: px,
                cause: sim::DamageCause::Tide,
                by: None,
                ticked: false,
            },
            SimEvent::Knockout {
                artificer: ArtificerId(0),
                at: px,
            },
        ];
        apply_match_events(&mut m, &ev, &seat_map, Some(0), 700);
        assert_eq!(m.stats[0].self_dmg, 120);
        assert_eq!(m.stats[1].kos, 0);
        let hl = highlight(&rows_of(&m, 700), &[]);
        assert!(
            !hl.contains("Cold Feet") && hl.contains("120 self-damage"),
            "lava self-plunge must not report Cold Feet, got: {hl}"
        );

        // (d) Ring-out KO with zero prior damage credits env damage + KO to the active opponent.
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        let ev = vec![
            SimEvent::TurnBegan {
                seat: SeatId(0),
                artificer: ArtificerId(0),
            },
            SimEvent::RingOut {
                artificer: ArtificerId(1),
                at: px,
            },
        ];
        apply_match_events(&mut m, &ev, &seat_map, Some(0), 300);
        assert_eq!(m.stats[0].env, 120);
        assert_eq!(m.stats[0].kos, 1);
        assert_eq!(
            highlight(&rows_of(&m, 300), &[]),
            "Heaviest Hand: Player · 120 damage"
        );
    }

    #[test]
    fn overkill_and_post_ko_damage_credit_only_remaining_hp() {
        let seat_map = [Some(0usize), Some(1usize)];
        let px = sim::Px { x: 100, y: 100 };

        let mut m = test_match(&["Player", "Easy Bot"], 120);
        let ev = vec![
            SimEvent::TurnBegan {
                seat: SeatId(0),
                artificer: ArtificerId(0),
            },
            // 39 direct damage leaves Easy Bot at 81 HP.
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 39,
                kind: sim::DamageKind::Impact,
                at: px,
                cause: sim::DamageCause::Hit,
                by: Some(SeatId(0)),
                ticked: false,
            },
            // An overkill Burn tick credits only the 81 HP left, not 391.
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 391,
                kind: sim::DamageKind::Burn,
                at: px,
                cause: sim::DamageCause::Status { stain: 0 },
                by: None,
                ticked: false,
            },
            SimEvent::Knockout {
                artificer: ArtificerId(1),
                at: px,
            },
            // Repeated post-KO hits and self-damage credit zero and never move last_by.
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 60,
                kind: sim::DamageKind::Impact,
                at: px,
                cause: sim::DamageCause::Contact { mat: sim::MatId(0) },
                by: None,
                ticked: false,
            },
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 25,
                kind: sim::DamageKind::Impact,
                at: px,
                cause: sim::DamageCause::Hit,
                by: Some(SeatId(0)),
                ticked: false,
            },
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 50,
                kind: sim::DamageKind::Impact,
                at: px,
                cause: sim::DamageCause::Hit,
                by: Some(SeatId(1)),
                ticked: false,
            },
        ];
        apply_match_events(&mut m, &ev, &seat_map, Some(0), 400);
        assert_eq!(m.stats[0].dealt, 39);
        assert_eq!(m.stats[0].env, 81);
        assert_eq!(m.stats[0].self_dmg, 0);
        assert_eq!(m.stats[0].kos, 1);
        assert_eq!(m.stats[1].self_dmg, 0);
        assert_eq!(m.stats[1].last_by, Some(0));
        assert_eq!(m.stats[1].out_at, Some(400));
        assert_eq!(m.artificer_hp[1], 0);
        assert_eq!(
            highlight(&rows_of(&m, 400), &[]),
            "Heaviest Hand: Player · 120 damage"
        );

        // RingOut already credits remaining HP; later damage in the same tick credits zero.
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        let ev = vec![
            SimEvent::TurnBegan {
                seat: SeatId(0),
                artificer: ArtificerId(0),
            },
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 20,
                kind: sim::DamageKind::Impact,
                at: px,
                cause: sim::DamageCause::Hit,
                by: Some(SeatId(0)),
                ticked: false,
            },
            SimEvent::RingOut {
                artificer: ArtificerId(1),
                at: px,
            },
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 391,
                kind: sim::DamageKind::Burn,
                at: px,
                cause: sim::DamageCause::Status { stain: 0 },
                by: None,
                ticked: false,
            },
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount: 15,
                kind: sim::DamageKind::Impact,
                at: px,
                cause: sim::DamageCause::Hit,
                by: Some(SeatId(0)),
                ticked: false,
            },
        ];
        apply_match_events(&mut m, &ev, &seat_map, Some(0), 500);
        assert_eq!(m.stats[0].dealt, 20);
        assert_eq!(m.stats[0].env, 100);
        assert_eq!(m.stats[0].kos, 1);
        assert_eq!(m.artificer_hp[1], 0);
    }

    #[test]
    fn self_and_teammate_kos_are_not_credited() {
        let seat_map = [Some(0usize), Some(1usize), Some(2usize)];
        let duel_map = [Some(0usize), Some(1usize)];
        let px = sim::Px { x: 100, y: 100 };

        // Duel self-ring-out: no opponent killer, victim takes the fall as self-damage.
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        apply_match_events(
            &mut m,
            &[
                SimEvent::TurnBegan {
                    seat: SeatId(0),
                    artificer: ArtificerId(0),
                },
                SimEvent::RingOut {
                    artificer: ArtificerId(0),
                    at: px,
                },
            ],
            &duel_map,
            Some(0),
            100,
        );
        assert_eq!(m.stats[0].self_dmg, 120);
        assert_eq!(m.stats[0].kos, 0);
        assert_eq!(m.stats[1].kos, 0);

        // Self-inflicted knockout (e.g. own Alchemical Singularity) is not a KO for the caster.
        let mut m = test_match(&["Player", "Easy Bot"], 120);
        apply_match_events(
            &mut m,
            &[
                SimEvent::TurnBegan {
                    seat: SeatId(0),
                    artificer: ArtificerId(0),
                },
                SimEvent::Damage {
                    artificer: ArtificerId(0),
                    amount: 120,
                    kind: sim::DamageKind::Blast,
                    at: px,
                    cause: sim::DamageCause::Blast,
                    by: Some(SeatId(0)),
                    ticked: false,
                },
                SimEvent::Knockout {
                    artificer: ArtificerId(0),
                    at: px,
                },
            ],
            &duel_map,
            Some(0),
            200,
        );
        assert_eq!(m.stats[0].self_dmg, 120);
        assert_eq!(m.stats[0].kos, 0);
        assert_eq!(m.stats[1].kos, 0);

        // 3-seat match: seats 0 and 2 share team 0, seat 1 is team 1.
        let mut m = test_match(&["Player", "Rival", "Ally"], 120);
        m.teams = vec![sim::TeamId(0), sim::TeamId(1), sim::TeamId(0)];
        m.turn_seat = Some(0);
        apply_match_events(
            &mut m,
            &[
                SimEvent::Damage {
                    artificer: ArtificerId(2),
                    amount: 120,
                    kind: sim::DamageKind::Blast,
                    at: px,
                    cause: sim::DamageCause::Blast,
                    by: Some(SeatId(0)),
                    ticked: false,
                },
                SimEvent::Knockout {
                    artificer: ArtificerId(2),
                    at: px,
                },
            ],
            &seat_map,
            Some(0),
            300,
        );
        assert_eq!(m.stats[0].dealt, 120);
        assert_eq!(m.stats[0].kos, 0, "friendly-fire KO must not count");
        assert_eq!(m.stats[2].out_at, Some(300));

        // Killing an opponent still credits the KO.
        apply_match_events(
            &mut m,
            &[
                SimEvent::Damage {
                    artificer: ArtificerId(1),
                    amount: 120,
                    kind: sim::DamageKind::Blast,
                    at: px,
                    cause: sim::DamageCause::Blast,
                    by: Some(SeatId(0)),
                    ticked: false,
                },
                SimEvent::Knockout {
                    artificer: ArtificerId(1),
                    at: px,
                },
            ],
            &seat_map,
            Some(0),
            400,
        );
        assert_eq!(m.stats[0].dealt, 240);
        assert_eq!(m.stats[0].kos, 1);
        assert_eq!(m.stats[1].out_at, Some(400));

        // Environmental RingOut of a teammate with no enemy killer credits no KO.
        let mut m = test_match(&["Player", "Rival", "Ally"], 120);
        m.teams = vec![sim::TeamId(0), sim::TeamId(1), sim::TeamId(0)];
        m.turn_seat = Some(0);
        apply_match_events(
            &mut m,
            &[SimEvent::RingOut {
                artificer: ArtificerId(2),
                at: px,
            }],
            &seat_map,
            Some(0),
            500,
        );
        assert_eq!(m.stats[0].kos, 0);
        assert_eq!(m.stats[2].self_dmg, 120);
        assert_eq!(m.stats[2].out_at, Some(500));

        // Ring-out of an opponent by the active player still credits env + KO.
        let mut m = test_match(&["Player", "Rival", "Ally"], 120);
        m.teams = vec![sim::TeamId(0), sim::TeamId(1), sim::TeamId(0)];
        m.turn_seat = Some(0);
        apply_match_events(
            &mut m,
            &[SimEvent::RingOut {
                artificer: ArtificerId(1),
                at: px,
            }],
            &seat_map,
            Some(0),
            600,
        );
        assert_eq!(m.stats[0].env, 120);
        assert_eq!(m.stats[0].kos, 1);
        assert_eq!(m.stats[1].out_at, Some(600));
    }

    /// The clock ran out while somebody was still aiming, and all they read was "Resolving...". Passing says nothing.
    #[test]
    fn the_screen_says_when_time_is_up_but_not_after_a_pass() {
        for passes in [false, true] {
            let mut c = Core::with_mode(Mode::Real);
            quick_duel(&mut c, 0);
            let human = with_net(|n| n.local_human_seat()).flatten();
            let mut told = false;
            let mut ended = false;
            for _ in 0..4_000 {
                c.tick(16);
                let facts = c.shell.model.hud_facts().clone();
                if facts.active_seat != human {
                    continue;
                }
                if passes && facts.phase == Some(TurnPhase::Action) {
                    set_human(|h| h.end_turn = true);
                }
                told |= facts.callout.as_deref() == Some(TIME_UP);
                if facts.phase == Some(TurnPhase::TurnResolve) {
                    ended = true;
                    if told || facts.ticks_left == Some(0) {
                        break;
                    }
                }
            }
            assert!(ended, "the turn never ended, passes {passes}");
            assert_eq!(told, !passes, "passes {passes}");
        }
    }

    #[test]
    fn a_slow_page_still_gets_the_final_tide_alert() {
        // A phone a few frames behind ran the tick that began the full tide in the middle of a
        // 13 tick batch, and kept showing the older Sudden Death banner.
        let tide = Some(sim::Calamity::LavaTide);
        let began = RecordedTickFlags {
            full_tide_began: true,
            ..Default::default()
        };
        let rising = RecordedTickFlags {
            sudden_death_began: true,
            ..Default::default()
        };
        for skipped in [false, true] {
            let (text, ms) = tick_callout(&began, skipped, tide, false, false).unwrap();
            assert_eq!((text, ms), (FINAL_TIDE_ALERT, 2_000));
        }
        // Everything else goes stale, so a backlog never bursts old banners.
        assert!(tick_callout(&rising, false, tide, true, false).is_some());
        assert!(tick_callout(&rising, true, tide, true, false).is_none());
        let quiet = RecordedTickFlags::default();
        assert!(tick_callout(&quiet, false, tide, true, false).is_some());
        assert!(tick_callout(&quiet, true, tide, true, false).is_none());
        // It also replaces the Sudden Death banner that is still showing.
        let mut c = Core::with_mode(Mode::Real);
        quick_duel(&mut c, 0);
        c.tick(100);
        let shown = with_net(|n| {
            n.show_callout("SUDDEN DEATH — LAVA TIDE RISING!", 3_000);
            n.show_callout(FINAL_TIDE_ALERT, 2_000);
            n.callout.clone()
        });
        assert_eq!(shown.flatten().as_deref(), Some(FINAL_TIDE_ALERT));
    }

    #[test]
    fn a_first_live_trial_says_that_everybody_plays_at_once() {
        let begins = |code| {
            let (mut room, mut host, mut guest) = live_trial_room_with(code, None, &[], None);
            let mut now = wall_ms();
            let mut shown_ms = 0;
            for _ in 0..50 {
                now += 100;
                room.pump(now);
                shown_ms += 100 * u32::from(host.callout.as_deref() == Some(LIVE_BEGINS));
                for net in [&mut host, &mut guest] {
                    net.step(100, &mut HumanFrame::default());
                    net.records.clear();
                }
            }
            shown_ms
        };
        assert!((2_800..=3_100).contains(&begins("LIVEFIRST")));
        // Until this device has finished one.
        crate::first_visit::device_learns(crate::cast_hint::LIVE_DONE_KEY);
        assert_eq!(begins("LIVEAGAIN"), 0);
    }

    #[test]
    fn a_match_in_turns_does_not_say_that_everybody_plays_at_once() {
        let mut c = Core::with_mode(Mode::Real);
        quick_duel(&mut c, 0);
        c.tick(100);
        let said = with_net(|n| n.callout.clone()).flatten();
        assert_ne!(said.as_deref(), Some(LIVE_BEGINS));
    }

    /// The lava of a Live Trial rises every three seconds and says so each time. The plate stayed for
    /// three seconds each time, thus until the end, over the upper half of a phone's arena.
    #[test]
    fn live_trial_sudden_death_is_announced_once() {
        let (mut room, mut host, mut guest) = live_trial_room_with("TIDEONCE", None, &[], None);
        let mut now = wall_ms();
        let (mut shown_ms, mut steps, mut since) = (0, 0, None);
        for _ in 0..1_300 {
            now += 100;
            room.pump(now);
            for net in [&mut host, &mut guest] {
                net.step(100, &mut HumanFrame::default());
            }
            guest.records.clear();
            for (_, events) in std::mem::take(&mut host.records) {
                let step = |e: &&SimEvent| matches!(e, SimEvent::SuddenDeath { .. });
                steps += events.iter().filter(step).count();
            }
            let plate = |c: &String| c.contains("SUDDEN DEATH");
            if host.callout.as_ref().is_some_and(plate) {
                shown_ms += 100;
                since.get_or_insert(now);
            }
            if steps >= 5 {
                break;
            }
        }
        assert!(steps >= 5, "only {steps} steps of the lava");
        assert!(since.is_some() && now - since.unwrap() > 10_000);
        assert!(
            (2_000..=3_200).contains(&shown_ms),
            "the plate was shown for {shown_ms} ms"
        );
    }

    #[test]
    fn sudden_death_callout_is_not_clobbered_by_your_turn() {
        let mut c = Core::with_mode(Mode::Real);
        quick_duel(&mut c, 0);
        c.tick(100);
        with_net(|n| {
            n.show_callout("SUDDEN DEATH — LAVA TIDE RISING!", 3_000);
            n.show_callout("Your Turn!", 900);
        });
        let callout = with_net(|n| n.callout.clone()).flatten();
        assert_eq!(
            callout.as_deref(),
            Some("SUDDEN DEATH — LAVA TIDE RISING!"),
            "Sudden Death banner must survive same-tick Your Turn! callout"
        );
    }

    #[test]
    fn unlimited_quick_duel_ko_flushes_zero_hp_and_never_shows_crimson_1s() {
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.quick_duel");
        c.tick(16);
        click(&mut c, "btn.lobby.toggle_rules");
        c.act(UiAction::Select {
            id: QaId::parse("select.lobby.turn_timer").unwrap(),
            option: "Unlimited".into(),
        });
        c.tick(16);
        click(&mut c, "btn.lobby.toggle_ready");
        click(&mut c, "btn.lobby.start_match");
        c.tick(16);

        // Unlimited match must show ∞ (never 1s) even during TurnIntro and never trigger crimson.
        let hud_now = c.shell.model.view_screen();
        assert_eq!(
            hud_now.nodes[&ui::ids::HUD_TIMER_TURN.id()]
                .value
                .as_deref(),
            Some("∞"),
            "Unlimited turn timer must show ∞ even in TurnIntro"
        );
        assert!(!crate::ui_view::view::hud_timer_low(
            c.shell.model.hud_facts(),
            false
        ));

        // Play the real match to a natural KO.
        let _ = play_out(&mut c, 600_000);

        // Backdrop HUD behind modal.post_match must have flushed 0 HP for the KO'd artificer
        // and show ∞ (never crimson 1s).
        let backdrop = c.shell.model.view_screen();
        let hps: Vec<u16> = (0..2)
            .filter_map(|i| {
                backdrop
                    .nodes
                    .get(&ui::ids::HUD_ARTIFICER_HP.at(i).unwrap())
                    .and_then(|n| n.value.as_deref()?.parse::<u16>().ok())
            })
            .collect();
        assert!(
            hps.contains(&0),
            "dead artificer's HUD HP behind modal.post_match must be flushed to 0, got: {hps:?}"
        );
        assert_eq!(
            backdrop.nodes[&ui::ids::HUD_TIMER_TURN.id()]
                .value
                .as_deref(),
            Some("∞"),
            "Unlimited match behind modal.post_match must render ∞, never 1s"
        );
        assert!(
            !crate::ui_view::view::hud_timer_low(c.shell.model.hud_facts(), true),
            "post-match timer must never trigger crimson low-time styling"
        );
        let hl = c
            .snapshot()
            .nodes
            .get(&ui::ids::BADGE_POST_HIGHLIGHT.id())
            .map(|n| n.label.clone())
            .unwrap_or_default();
        assert!(
            !hl.contains("Cold Feet"),
            "KO match must never claim Cold Feet, got: {hl}"
        );
    }

    #[test]
    fn lobby_preview_accepts_late_uploads_and_forgets_rejections_on_room_change() {
        let mut room = RoomHost::new(
            RoomConfig::new(RoomCode("LEVEL1".into()), RoomKind::Relay),
            entropy(),
        );
        let mut host = connect_relay_peer(&mut room, "LEVEL1", "Host");
        let mut guest = connect_relay_peer(&mut room, "LEVEL1", "Guest");
        pump_relay(&mut room, &mut [&mut host, &mut guest], 12);
        let mut service = ClientRooms::new(Mode::Real, level_table()[0].0);
        service.install_net(guest);
        service.local = true;
        let pump = |room: &mut RoomHost<Loopback>, host: &mut Net| {
            with_net(|guest| pump_relay(room, &mut [host, guest], 16)).unwrap();
        };
        let mut first = real_catalog().arenas[0].1.clone();
        first.name = "Blue chamber".into();
        let hash = host
            .session
            .set_level(first.to_level_blob().unwrap())
            .unwrap();
        pump(&mut room, &mut host);
        let changes = service.changed();
        let doc_id = BlobHash::of(&first.to_bytes());
        assert!(changes.iter().any(|action| matches!(action,
            UiAction::LevelName{hash: h, name} if *h==doc_id && *name==first.name)));
        assert_eq!(service.received_level(), Some((doc_id, &first)));
        assert!(service.level_name_action().is_none());

        // A room announcement that equals a document id MUST NOT resolve
        // to a local starter, a private map, its title or its opening advice.
        let private_id = BlobHash(197);
        service.register_level(
            private_id,
            real_catalog().arenas[2].1.to_level_blob().unwrap(),
        );
        for alias in [level_table()[0].0, private_id] {
            host.session.lobby_op(LobbyOp::SetLevel(alias)).unwrap();
            pump(&mut room, &mut host);
            let updates = service.changed();
            assert!(
                updates
                    .iter()
                    .all(|a| !matches!(a, UiAction::LevelName { .. }))
            );
            assert_eq!(service.lobby.as_ref().unwrap().level, None);
            assert!(service.received_level().is_none());
        }
        // A fresh hash with the same title is pending until the bytes arrive.
        let mut next = real_catalog().arenas[1].1.clone();
        next.name = first.name.clone();
        let bytes = next.to_level_blob().unwrap();
        let pending = BlobHash::of(&bytes);
        host.session.lobby_op(LobbyOp::SetLevel(pending)).unwrap();
        pump(&mut room, &mut host);
        service.changed();
        assert_eq!(service.lobby.as_ref().unwrap().level, None);
        let mut view = ui::shell::HeadlessShell::with_catalog(real_catalog());
        view.act(UiAction::RoomJoined {
            lobby: Box::new(service.lobby.clone().unwrap()),
            seat: Some(SeatId(1)),
        });
        let pending_ui = view.snapshot();
        let syncing = ui::ids::BADGE_LOBBY_MAP_SYNCING.id();
        assert_eq!(pending_ui.nodes[&syncing].label, "Map syncing to peers…");
        view.set_layout(ui::LayoutMode::CompactTouch);
        let compact = view.snapshot();
        assert_eq!(compact.nodes[&syncing].label, "Map sync…");
        assert_eq!(
            compact.nodes[&syncing].tooltip.as_ref().unwrap().summary,
            "Waiting for everyone to load this map."
        );
        assert!(
            !pending_ui
                .nodes
                .contains_key(&ui::ids::PANEL_LOBBY_ARENA.id())
        );
        assert!(service.received_level().is_none());
        assert!(service.rejected_levels.is_empty());
        assert_eq!(host.session.upload_blob(bytes).unwrap(), pending);
        pump(&mut room, &mut host);
        service.changed();
        assert_eq!(
            service.received_level(),
            Some((BlobHash::of(&next.to_bytes()), &next))
        );

        // A complete but unplayable map must not keep being decoded on
        // successive frame polls, or after alternating between two bad maps.
        next.spawns.clear();
        let broken = host
            .session
            .set_level(next.to_level_blob().unwrap())
            .unwrap();
        pump(&mut room, &mut host);
        service.changed();
        assert!(service.received_level().is_none());
        let other = host.session.set_level(vec![1, 2, 3]).unwrap();
        pump(&mut room, &mut host);
        service.changed();
        host.session.lobby_op(LobbyOp::SetLevel(broken)).unwrap();
        pump(&mut room, &mut host);
        for _ in 0..120 {
            assert!(service.level_name_action().is_none());
        }
        assert_eq!(service.rejected_levels, [broken, other]);
        host.session.lobby_op(LobbyOp::SetLevel(hash)).unwrap();
        pump(&mut room, &mut host);
        service.changed();
        assert_eq!(service.received_level(), Some((doc_id, &first)));

        // A direct switch, including rejoin, does not have to call Leave first.
        service.install_net(Net::open("Second", MatchMode::Duel));
        assert!(service.received_level().is_none());
        assert!(service.rejected_levels.is_empty());
        assert!(service.level_name_action().is_none());
        service.leave();
    }

    #[test]
    fn lobby_preview_uses_precomputed_starter_and_custom_hashes() {
        let mut net = Net::open("Aster", MatchMode::Duel);
        for (doc, blob) in level_table() {
            assert_eq!(net.model_level_hash(BlobHash::of(blob)), Some(*doc));
            assert_eq!(net.level_blob(*doc), Some(blob.as_slice()));
        }
        for n in 0..=MAX_CUSTOM_LEVELS {
            let doc = BlobHash(n as u128);
            let bytes = vec![n as u8, 42];
            let wire = BlobHash::of(&bytes);
            cache_custom_level(
                &mut net.custom_levels,
                CustomLevel {
                    doc,
                    wire,
                    blob: Arc::from(bytes.clone()),
                },
            );
            assert_eq!(net.model_level_hash(wire), Some(doc));
            assert_eq!(net.level_blob(doc), Some(bytes.as_slice()));
        }
        assert_eq!(net.custom_levels.len(), MAX_CUSTOM_LEVELS);
        assert!(net.level_blob(BlobHash(0)).is_none());
        let wire = BlobHash::of(&[1, 42]);
        assert_eq!(net.model_level_hash(wire), Some(BlobHash(1)));
        let blob = vec![197; 4];
        let changed = BlobHash::of(&blob);
        cache_custom_level(
            &mut net.custom_levels,
            CustomLevel {
                doc: BlobHash(1),
                wire: changed,
                blob: Arc::from(blob),
            },
        );
        assert_eq!(net.model_level_hash(wire), None);
        assert_eq!(net.model_level_hash(changed), Some(BlobHash(1)));
    }

    #[test]
    fn lobby_preview_uses_the_validated_map_and_never_a_matching_name() {
        let cat = real_catalog();
        let original = &cat.arenas[0].1;
        let bytes = original.to_level_blob().unwrap();
        let hash = BlobHash::of(&bytes);
        assert!(verified_level_doc(BlobHash(0), &bytes, &cat.tables).is_none());
        assert_eq!(
            verified_level_doc(hash, &bytes, &cat.tables).as_ref(),
            Some(original)
        );
        let mut variant = original.clone();
        variant.spawns.clear();
        let bad = variant.to_level_blob().unwrap();
        assert!(verified_level_doc(BlobHash::of(&bad), &bad, &cat.tables).is_none());
        let mut variant = original.clone();
        variant.set(0, 0, cat.material_count());
        let unknown = variant.to_level_blob().unwrap();
        assert!(verified_level_doc(BlobHash::of(&unknown), &unknown, &cat.tables).is_none());
        let raw = b"not a map";
        assert!(verified_level_doc(BlobHash::of(raw), raw, &cat.tables).is_none());
    }

    #[test]
    fn custom_world_canvas_map_loads_in_local_quick_duel_and_rematch() {
        let mut c = Core::with_mode(Mode::Real);
        let cat = real_catalog();
        let stone = cat.mat("Stone").expect("Stone");
        let gunpowder = cat.mat("Gunpowder").expect("Gunpowder");

        // Build a distinctive custom arena in World Canvas.
        click(&mut c, "station.hub.worlds");
        assert_eq!(screen(&c), "screen.world_canvas");
        click(&mut c, "toggle.canvas.mirror_x");
        click(&mut c, &format!("palette.canvas.mat.{}", stone.0));
        click(&mut c, "tool.canvas.line");
        c.act(UiAction::Select {
            id: QaId::parse("slider.canvas.brush_size").unwrap(),
            option: "32".into(),
        });
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::DragPath(vec![(0, 240), (255, 240)]),
        });
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::DragPath(vec![(0, 272), (255, 272)]),
        });
        // Stamp a Gunpowder Keg centered at (256, 223).
        click(&mut c, "toggle.canvas.mirror_x");
        click(&mut c, "stamp.canvas.prefab.gunpowder_keg");
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 256, y: 223 },
        });
        // Place two Spawn Pedestals using Q5-4 vertical surface snapping:
        // (100, 211) is 12 px above the y=224 floor; (411, 231) is 7 px inside the floor.
        click(&mut c, "tool.canvas.spawn");
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 100, y: 211 },
        });
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 411, y: 231 },
        });
        assert_eq!(
            val(&c, "badge.canvas.validator").as_deref(),
            Some("pass"),
            "snapped spawns must pass canonical validation: {:?}",
            c.shell.model.level_doc().spawns
        );
        assert_eq!(
            c.shell.model.level_doc().spawns,
            vec![(100, 223), (411, 223)]
        );
        c.act(UiAction::Select {
            id: QaId::parse("select.canvas.gravity").unwrap(),
            option: "Low-G (0.65×)".into(),
        });
        c.act(UiAction::Select {
            id: QaId::parse("select.canvas.wind").unwrap(),
            option: "Gale".into(),
        });
        click(&mut c, "btn.canvas.save");
        assert_eq!(c.shell.model.last_rejection(), None);
        click(&mut c, "btn.canvas.exit");
        assert_eq!(screen(&c), "screen.title");

        // Quick Duel must auto-equip the newly saved custom map and boot Sim with it.
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.quick_duel");
        c.tick(16);
        assert_eq!(screen(&c), "screen.lobby_room");
        assert_eq!(
            val(&c, "select.lobby.map").as_deref(),
            Some("Custom 1: Custom Map 1")
        );
        click(&mut c, "btn.lobby.toggle_ready");
        click(&mut c, "btn.lobby.start_match");
        c.tick(16);
        assert_eq!(screen(&c), "screen.match_hud");
        assert!(match_running());

        let st = state();
        assert_eq!(st["level_title"], "Custom Map 1", "state: {st}");
        let (cell_stone, cell_keg, cell_sky, cfg) = with_net(|n| {
            let sim = n.sim().expect("running sim");
            let (w, _) = sim.size();
            let at =
                |x: u16, y: u16| sim.cells()[usize::from(y) * usize::from(w) + usize::from(x)].mat;
            let cfg = n.init.borrow().as_ref().expect("init").config.clone();
            // MM-5 16×16 Gunpowder Keg bottom-aligned at y=223: y=216 is inside the Gunpowder core
            // (y=220 is the lower Metal hoop).
            (at(100, 250), at(256, 216), at(256, 150), cfg)
        })
        .expect("live net");
        assert_eq!(cell_stone, stone, "custom stone slab must be in Sim");
        assert_eq!(cell_keg, gunpowder, "custom gunpowder keg must be in Sim");
        assert_eq!(cell_sky, sim::MatId::AIR, "sky above slab must be Air");
        assert_eq!(cfg.gravity, sim::GravityPreset::Low);
        assert_eq!(cfg.wind, sim::WindPreset::Gale);

        // Forfeit and Rematch must preserve the custom map too.
        click(&mut c, "btn.hud.pause");
        click(&mut c, "btn.pause.forfeit");
        click(&mut c, "btn.forfeit.confirm");
        for _ in 0..200 {
            c.tick(16);
            if modals(&c).iter().any(|m| m == "modal.post_match") {
                break;
            }
        }
        assert!(modals(&c).iter().any(|m| m == "modal.post_match"));
        // Fix-RematchCD: local Quick Duel Rematch launches Match 2 in one click (no lobby stop);
        // the custom map must carry over into it.
        click(&mut c, "btn.post.rematch");
        c.tick(16);
        assert_eq!(screen(&c), "screen.match_hud");
        assert_eq!(state()["level_title"], "Custom Map 1");
        let rematch_keg = with_net(|n| {
            let sim = n.sim().expect("rematch sim");
            let (w, _) = sim.size();
            sim.cells()[216 * usize::from(w) + 256].mat
        })
        .expect("live net");
        assert_eq!(rematch_keg, gunpowder);
    }

    #[test]
    fn trial_lab_freehand_cast_stroke_commits_in_sandbox() {
        let mut c = Core::with_mode(Mode::Real);
        // Equip Geoclast (preset 3; Slot 0 = Runic Painter freehand Stone paint spell).
        click(&mut c, "station.hub.crafting");
        click(&mut c, "tab.craft.book.3");
        click(&mut c, "btn.craft.save_back");
        assert_eq!(screen(&c), "screen.title");

        // Enter Trial Lab (`Link::Sandbox`).
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.sandbox");
        c.tick(32);
        assert_eq!(screen(&c), "screen.match_hud");
        assert!(match_running(), "Trial Lab must run a real Sim");
        assert_eq!(state()["sandbox"], true);

        let stone = real_catalog().mat("Stone").expect("Stone material");
        let (x0, y0, x1, y1, stone_before) = with_net(|n| {
            let sim = n.sim().expect("sandbox sim");
            let (w, h) = sim.size();
            let me = sim.artificers()[0].pos;
            let x0 = (me.x + 24).clamp(16, i32::from(w) - 16) as u16;
            let y0 = (me.y - 24).clamp(16, i32::from(h) - 16) as u16;
            let x1 = (me.x + 76).clamp(16, i32::from(w) - 16) as u16;
            let y1 = (me.y - 24).clamp(16, i32::from(h) - 16) as u16;
            let count = sim.cells().iter().filter(|cell| cell.mat == stone).count();
            (x0, y0, x1, y1, count)
        })
        .expect("live sandbox net");
        let casts_before = state()["cast_seq"].as_u64().unwrap_or(0);

        // Queue a freehand `human.stroke` on Slot 0 — the exact path used by desktop and mobile
        // `paint_input` -> `pump_real` -> `Net::step_sandbox`.
        let stroke = sim::Stroke::from_slice(&[(x0, y0), (x1, y1)]).expect("valid stroke");
        set_human(|h| {
            h.stroke = Some((0, stroke));
        });
        c.tick(32);

        let stroke_remaining = HUMAN.with(|h| h.borrow().stroke.is_some());
        assert!(
            !stroke_remaining,
            "Net::step_sandbox must consume human.stroke into Act::CastStroke"
        );
        let st = state();
        let casts_after = st["cast_seq"].as_u64().unwrap_or(0);
        assert!(
            casts_after > casts_before,
            "Trial Lab freehand CastStroke must emit SimEvent::Cast ({casts_before} -> {casts_after}, state={st})"
        );
        let casts = st["recent_casts"].as_array().expect("recent_casts array");
        assert!(
            casts
                .iter()
                .any(|r| r["kind"] == "cast" && r["slot"].as_u64() == Some(0)),
            "expected slot 0 Cast event for Runic Painter in Trial Lab: {casts:?}"
        );
        let stone_after = with_net(|n| {
            n.sim()
                .expect("sandbox sim")
                .cells()
                .iter()
                .filter(|cell| cell.mat == stone)
                .count()
        })
        .expect("live sandbox net");
        assert!(
            stone_after > stone_before,
            "Runic Painter CastStroke must place Stone cells in Trial Lab ({stone_before} -> {stone_after})"
        );

        // Clean up Trial Lab thread-local state.
        click(&mut c, "btn.hud.pause");
        click(&mut c, "btn.pause.forfeit");
        click(&mut c, "btn.forfeit.confirm");
        c.tick(32);
        assert!(!match_running());
    }

    // ------------------------------------------------------------------ netem measurements
    //
    // A latency matrix for the Live Trial input path over an emulated network
    // (`live-netcode-options.md` §6, §7): one relay room, N human peers, each link with a one-way
    // delay of RTT/2, ±jitter, and TCP-like loss (a lost frame holds itself and everything after
    // it on that link back by one retransmission timeout, head-of-line). Every 333 ms each peer
    // sends a probe action (an invalid cast the sim rejects but the sequencer logs) and times its
    // echo in the peer's own log: the confirmed input delay. Run with
    // `cargo nextest run -p client -E 'test(netem_matrix)' --run-ignored only --no-capture`.

    #[derive(Default)]
    struct NetemPipe {
        /// Per direction (0: client to room, 1: room to client): (deliver at, event).
        queues: [VecDeque<(u64, net::TransportEvent)>; 2],
        last_at: [u64; 2],
        rng: u64,
        /// Bundle arrival times at the client (ms).
        bundle_arrivals: Vec<u64>,
        /// Gilbert-Elliott state per direction: in a loss burst.
        bursting: [bool; 2],
        /// Redundant recovery: frames lost per direction, waiting for the next one to carry them.
        held: [Vec<net::TransportEvent>; 2],
        /// Redundant recovery: losses deeper than the redundancy covers (counted, still delivered).
        beyond_redundancy: u32,
        /// [`Recovery::Tcp`]: the unread segments of each direction.
        tcp: [TcpDir; 2],
        /// [`Recovery::Tcp`]: lose the first transmission of the next `LiveInput`.
        drop_next_input: bool,
        upstream_until: u64,
        omit_input: bool,
        /// Every bundle the room sent on this link: (sent at, each seat's inputs).
        bundles_sent: Vec<(u64, Vec<proto::Frames>)>,
        /// `LiveInput` messages the client sent on this link.
        inputs_sent: u64,
        /// The connection is gone, and whether each end has heard.
        cut: Option<[bool; 2]>,
    }

    /// One message in flight on a [`Recovery::Tcp`] link.
    struct TcpSeg {
        ev: net::TransportEvent,
        /// Order of its latest transmission among all of this direction's.
        tx: u64,
        lost: bool,
        arrives: u64,
        rto_ms: u64,
        rto_at: u64,
    }

    #[derive(Default)]
    struct TcpDir {
        segs: VecDeque<TcpSeg>,
        next_tx: u64,
        /// (back at the sender, transmission) of delivered transmissions not yet acknowledged.
        acks: Vec<(u64, u64)>,
        /// The latest transmission the sender knows arrived.
        acked_tx: Option<u64>,
    }

    impl NetemPipe {
        fn roll(&mut self) -> u64 {
            self.rng ^= self.rng << 13;
            self.rng ^= self.rng >> 7;
            self.rng ^= self.rng << 17;
            self.rng
        }

        /// Transmits (or retransmits) `seg` now.
        fn tcp_transmit(&mut self, l: &NetemLink, dir: usize, seg: &mut TcpSeg, force_loss: bool) {
            let now = l.clock.get();
            let jitter = self.roll() % (2 * l.jitter_ms + 1);
            seg.lost = self.roll() % 1_000_000 < l.loss_ppm.get() || force_loss;
            seg.arrives = (now + l.one_way_ms + jitter).saturating_sub(l.jitter_ms);
            seg.rto_at = now + seg.rto_ms;
            let d = &mut self.tcp[dir];
            seg.tx = d.next_tx;
            d.next_tx += 1;
            if !seg.lost {
                d.acks.push((seg.arrives + l.one_way_ms, seg.tx));
            }
        }

        /// The senders' loss recovery up to now: a lost segment is sent again once a later
        /// transmission is acknowledged (RACK), or at its retransmission timeout.
        fn tcp_recover(&mut self, l: &NetemLink) {
            let now = l.clock.get();
            for dir in 0..2 {
                let d = &mut self.tcp[dir];
                let newest = d.acks.iter().filter(|a| a.0 <= now).map(|a| a.1).max();
                d.acks.retain(|a| a.0 > now);
                d.acked_tx = d.acked_tx.max(newest);
                let acked = d.acked_tx;
                let mut segs = std::mem::take(&mut d.segs);
                for seg in segs.iter_mut().filter(|s| s.lost) {
                    if acked.is_some_and(|a| a > seg.tx) {
                        self.tcp_transmit(l, dir, seg, false);
                    } else if now >= seg.rto_at {
                        seg.rto_ms *= 2;
                        self.tcp_transmit(l, dir, seg, false);
                    }
                }
                self.tcp[dir].segs = segs;
            }
        }
    }

    /// How a lost frame is recovered.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Recovery {
        /// TCP by retransmission timeout: the frame and everything after it wait `rto_ms`.
        Rto,
        /// A TCP sender, segment by segment, for a sparse stream: a lost message (or a lost
        /// retransmission) goes out again one round trip after the *next* message is sent, or
        /// at a doubling timeout of RTT + 200 ms, and everything behind it waits. So the stall
        /// depends on how often the sender sends, as on the kernel
        /// (`docs/handoff/live-netcode-options.md` §10). Acknowledgements are never lost, and
        /// tail-loss probes and the congestion window are not modelled.
        Tcp,
        /// TCP fast recovery (RACK/TLP): the stall is max(1.25 RTT + 33 ms, 60 ms), in order.
        Fast,
        /// An unreliable channel with redundancy: a lost input batch rides the next one (each
        /// carries the last 8 ticks) and a lost bundle rides the next (each repeats the last
        /// two). Nothing waits behind a loss. Other messages are reliable and never lost.
        Redundant,
    }

    struct NetemLink {
        clock: Rc<std::cell::Cell<u64>>,
        one_way_ms: u64,
        jitter_ms: u64,
        /// Set once play begins: the lobby is not measured.
        loss_ppm: std::cell::Cell<u64>,
        rto_ms: u64,
        rtt_ms: u64,
        recovery: Recovery,
        /// Gilbert-Elliott bursts: mean burst length in frames (`None`: independent losses).
        burst: Option<u32>,
        /// Nothing arrives at either end before this time.
        stalled_until: std::cell::Cell<u64>,
    }

    struct NetemEnd {
        pipe: Rc<RefCell<NetemPipe>>,
        link: Rc<NetemLink>,
        /// 0: the client end (sends direction 0), 1: the room end.
        end: usize,
    }

    impl NetemEnd {
        fn pair(link: Rc<NetemLink>, seed: u64) -> (NetemEnd, NetemEnd, Rc<RefCell<NetemPipe>>) {
            let pipe = Rc::new(RefCell::new(NetemPipe {
                rng: seed | 1,
                ..NetemPipe::default()
            }));
            for q in &mut pipe.borrow_mut().queues {
                q.push_back((0, net::TransportEvent::Open));
            }
            (
                NetemEnd {
                    pipe: Rc::clone(&pipe),
                    link: Rc::clone(&link),
                    end: 0,
                },
                NetemEnd {
                    pipe: Rc::clone(&pipe),
                    link,
                    end: 1,
                },
                pipe,
            )
        }
    }

    impl net::Transport for NetemEnd {
        fn send(&mut self, bytes: &[u8]) -> Result<(), net::SendError> {
            let l = &self.link;
            let now = l.clock.get();
            let mut p = self.pipe.borrow_mut();
            if p.cut.is_some() {
                return Err(net::SendError);
            }
            let dir = self.end; // client end sends on 0, room end on 1
            // Redundancy only covers the input stream (up) and logged bundles (down).
            let carried = if dir == 0 {
                let input = matches!(
                    proto::decode_client(bytes),
                    Ok(proto::ClientMsg::LiveInput { .. })
                );
                p.inputs_sent += u64::from(input);
                if input && std::mem::take(&mut p.omit_input) {
                    return Ok(());
                }
                input
            } else if let Ok(proto::ServerMsg::Log {
                entry: proto::LogEntry::Bundle { inputs, .. },
                ..
            }) = proto::decode_server(bytes)
            {
                p.bundles_sent.push((now, inputs));
                true
            } else {
                false
            };
            if l.recovery == Recovery::Tcp {
                p.tcp_recover(l);
                let rto_ms = l.rtt_ms + 200;
                let mut seg = TcpSeg {
                    ev: net::TransportEvent::Message(bytes.to_vec()),
                    tx: 0,
                    lost: false,
                    arrives: 0,
                    rto_ms,
                    rto_at: 0,
                };
                let drop = dir == 0 && carried && std::mem::take(&mut p.drop_next_input);
                p.tcp_transmit(l, dir, &mut seg, drop);
                p.tcp[dir].segs.push_back(seg);
                return Ok(());
            }
            let jitter = if l.jitter_ms > 0 {
                p.roll() % (2 * l.jitter_ms + 1)
            } else {
                0
            };
            let roll = p.roll() % 1_000_000;
            let leave_burst = p.roll() % 1_000_000;
            let lossy = l.recovery != Recovery::Redundant || carried;
            let lost = lossy
                && match l.burst {
                    None => roll < l.loss_ppm.get(),
                    Some(len) => {
                        // Enter a burst so the long-run loss rate is `loss_ppm`; leave it after
                        // `len` frames on average.
                        let leave = 1_000_000 / u64::from(len.max(1));
                        let loss = l.loss_ppm.get();
                        let enter = loss * leave / (1_000_000 - loss).max(1);
                        if p.bursting[dir] {
                            if leave_burst < leave {
                                p.bursting[dir] = false;
                            }
                        } else if roll < enter {
                            p.bursting[dir] = true;
                        }
                        p.bursting[dir]
                    }
                };
            let mut at = (now + l.one_way_ms + jitter).saturating_sub(l.jitter_ms);
            let ev = net::TransportEvent::Message(bytes.to_vec());
            match l.recovery {
                Recovery::Tcp => unreachable!("returned above"),
                Recovery::Redundant => {
                    if lost {
                        p.held[dir].push(ev);
                        let cap = if dir == 0 { 4 } else { 2 };
                        if p.held[dir].len() > cap {
                            p.beyond_redundancy += 1;
                        }
                        return Ok(());
                    }
                    at = at.max(p.last_at[dir]);
                    p.last_at[dir] = at;
                    for held in std::mem::take(&mut p.held[dir]) {
                        p.queues[dir].push_back((at, held));
                    }
                }
                Recovery::Rto | Recovery::Fast => {
                    if lost {
                        at += if l.recovery == Recovery::Rto {
                            l.rto_ms
                        } else {
                            (l.rtt_ms * 5 / 4 + 33).max(60)
                        };
                    }
                    // TCP keeps order: nothing overtakes a held-back frame.
                    at = at.max(p.last_at[dir]);
                    p.last_at[dir] = at;
                }
            }
            p.queues[dir].push_back((at, ev));
            Ok(())
        }

        fn poll(&mut self) -> Option<net::TransportEvent> {
            let now = self.link.clock.get();
            if now < self.link.stalled_until.get() {
                return None;
            }
            let mut p = self.pipe.borrow_mut();
            if let Some(heard) = p.cut.as_mut() {
                let first = !std::mem::replace(&mut heard[self.end], true);
                return first.then_some(net::TransportEvent::Closed(net::CloseReason::Remote));
            }
            let dir = 1 - self.end;
            if dir == 0 && now < p.upstream_until {
                return None;
            }
            if self.link.recovery == Recovery::Tcp {
                p.tcp_recover(&self.link);
                // In order: nothing is read past a segment still missing.
                let ready = |s: &TcpSeg| !s.lost && s.arrives <= now;
                if p.queues[dir].is_empty() && p.tcp[dir].segs.front().is_some_and(ready) {
                    let seg = p.tcp[dir].segs.pop_front()?;
                    p.queues[dir].push_back((now, seg.ev));
                }
            }
            if p.queues[dir].front().is_some_and(|(at, _)| *at <= now) {
                let (_, ev) = p.queues[dir].pop_front()?;
                if self.end == 0
                    && let net::TransportEvent::Message(bytes) = &ev
                    && matches!(
                        proto::decode_server(bytes),
                        Ok(proto::ServerMsg::Log {
                            entry: proto::LogEntry::Bundle { .. },
                            ..
                        })
                    )
                {
                    p.bundle_arrivals.push(now);
                }
                return Some(ev);
            }
            None
        }

        fn close(&mut self) {
            // The other end hears of it, as of a closed socket.
            let mut p = self.pipe.borrow_mut();
            p.cut.get_or_insert([false; 2])[self.end] = true;
        }
    }

    /// Per-peer results of one session.
    struct NetemSeat {
        echo_ms: Vec<u64>,
        bundle_gaps: Vec<u64>,
        buffered: Vec<u32>,
    }

    fn pct(xs: &[u64], p: f64) -> u64 {
        let mut v = xs.to_vec();
        v.sort_unstable();
        if v.is_empty() {
            return 0;
        }
        v[((v.len() - 1) as f64 * p).round() as usize]
    }

    /// One emulated session: `seats` human peers over a relay room for `secs` seconds.
    fn netem_session(
        seats: usize,
        rtt_ms: u64,
        loss_ppm: u64,
        jitter_ms: u64,
        secs: u64,
    ) -> Vec<NetemSeat> {
        netem_session_with(
            seats,
            rtt_ms,
            loss_ppm,
            jitter_ms,
            secs,
            Recovery::Rto,
            None,
        )
    }

    #[test]
    fn short_and_long_returns_in_turns_and_live_play() {
        for mode in [MatchMode::Duel, MatchMode::Live] {
            for gap in [1_000, 10_000] {
                return_during_a_hit(mode, gap, false);
            }
        }
    }

    #[test]
    fn a_fresh_live_page_stays_quiet_through_a_second_drop() {
        return_during_a_hit(MatchMode::Live, 10_000, true);
    }

    fn return_during_a_hit(mode: MatchMode, gap: u64, fresh: bool) {
        let NetemRoom {
            link,
            mut room,
            mut peers,
            pipes,
            dials,
            base,
            mut t,
        } = netem_match(mode, 2, 0, 0, 0, 0, Recovery::Tcp, None, 23, Some(5000));
        let mut idle = HumanFrame::default();
        for _ in 0..100 {
            t += 16;
            link.clock.set(t);
            room.pump(base + t);
            for p in &mut peers {
                p.step(16, &mut idle);
                p.records.clear();
            }
        }
        let live = mode == MatchMode::Live;
        let caster = if live || peers[0].human_turn() { 0 } else { 1 };
        let away = 1 - caster;
        let mut down = HumanFrame {
            aim: 16_384,
            ..Default::default()
        };
        let token = peers[away].session.token().cloned();
        pipes[away].borrow_mut().cut = Some([false; 2]);
        let mut truth = Show::default();
        let mut elapsed = 0;
        while elapsed < gap {
            t += 16;
            link.clock.set(t);
            room.pump(base + t);
            if elapsed == 128 {
                peers[caster].m.as_mut().unwrap().pending = Some(Act::Cast { slot: 5, power: 30 });
            }
            peers[caster].step(16, &mut down);
            for (_, ev) in peers[caster].records.drain(..) {
                ev.iter().for_each(|e| truth.add(e));
            }
            elapsed += 16;
        }
        assert_eq!(truth.casts, 1, "{mode:?} gap={gap}");
        assert!(truth.damage > 0, "{mode:?} gap={gap}");

        // Stop the room clock here. Let the page finish the exact same log.
        let (client, server, pipe) = NetemEnd::pair(link.clone(), 99);
        room.accept(server).unwrap();
        let dial = dials[away].clone();
        dial.borrow_mut().push_back(AnyTransport(Box::new(client)));
        if fresh {
            peers[away] = Net::new_with_token(
                Link::Remote,
                "NETEM1",
                "Ada",
                TransportKind::Relay,
                token,
                Box::new(move || dial.borrow_mut().pop_front().unwrap()),
            );
        }
        let read = |room: &mut RoomHost<NetemEnd>, p: &mut Net| {
            for _ in 0..16 {
                room.pump(base + link.clock.get());
                p.pump();
            }
        };
        let reference = fresh.then(|| {
            let other = &mut peers[caster];
            read(&mut room, other);
            other.step(100, &mut idle);
            (
                other.session.lockstep().unwrap().sim().score.clone(),
                other.m.as_ref().unwrap().log.clone(),
            )
        });
        let p = &mut peers[away];
        read(&mut room, p);
        if fresh {
            p.begin_match();
            p.step(16, &mut idle);
            assert!(p.replaying_history && p.records.is_empty());
            let progress = p.live_progress(true).unwrap();
            assert!(progress > 0 && progress < 100);
            pipe.borrow_mut().cut = Some([false; 2]);
            let (client, server, _) = NetemEnd::pair(link.clone(), 100);
            room.accept(server).unwrap();
            dials[away]
                .borrow_mut()
                .push_back(AnyTransport(Box::new(client)));
            link.clock.set(t + 50);
            read(&mut room, p);
            assert!(p.replaying_history);
            assert!(p.live_progress(true).unwrap().abs_diff(progress) <= 1);
        }
        assert_eq!(p.reconnects, 1);
        let mut shown = Show::default();
        for _ in 0..60 {
            p.step(16, &mut idle);
            for (_, ev) in p.records.drain(..) {
                ev.iter().for_each(|e| shown.add(e));
            }
            if !p.catching_up() && p.held.is_empty() {
                break;
            }
        }
        assert!(!p.catching_up());
        assert_eq!(p.live_progress(false), None);
        let short = gap <= catch_up::FREEZE_MS;
        assert_eq!(shown.casts, u32::from(short));
        assert_eq!(shown.damage, if short { truth.damage } else { 0 });
        assert_eq!(p.cast_seq, 1);
        assert_eq!(p.recent_casts.back().unwrap().shown, short);
        assert!(!p.m.as_ref().unwrap().log.is_empty());
        if !short {
            assert!(p.callout.is_none() && p.held.is_empty());
        }
        if let Some((score, log)) = reference {
            assert_eq!(p.session.lockstep().unwrap().sim().score, score);
            assert_eq!(p.m.as_ref().unwrap().log, log);
            // A later live cast should be shown exactly once.
            let before = p.cast_seq;
            for f in 0..80 {
                t += 16;
                link.clock.set(t + 50);
                room.pump(base + link.clock.get());
                if f == 3 {
                    p.m.as_mut().unwrap().pending = Some(Act::Cast { slot: 5, power: 30 });
                }
                p.step(16, &mut down);
                for (_, ev) in p.records.drain(..) {
                    ev.iter().for_each(|e| shown.add(e));
                }
            }
            assert_eq!(p.cast_seq, before + 1);
            assert_eq!(shown.casts, 1);
            assert!(shown.damage > 0 && p.recent_casts.back().unwrap().shown);
        }
        EMULATED_CLOCK.set(None);
    }

    /// A match just started over emulated links, one human peer per seat.
    struct NetemRoom {
        link: Rc<NetemLink>,
        room: RoomHost<NetemEnd>,
        peers: Vec<Net>,
        pipes: Vec<Rc<RefCell<NetemPipe>>>,
        /// Per peer: the connections it gets when it next dials.
        dials: Vec<Rc<RefCell<VecDeque<AnyTransport>>>>,
        /// Wall clock at `t == 0`, ms.
        base: u64,
        /// The virtual clock, ms.
        t: u64,
    }

    #[allow(clippy::too_many_arguments)]
    fn netem_room(
        seats: usize,
        rtt_ms: u64,
        loss_ppm: u64,
        jitter_ms: u64,
        recovery: Recovery,
        burst: Option<u32>,
        seed: u64,
        hp: Option<u16>,
    ) -> NetemRoom {
        netem_match(
            MatchMode::Live,
            seats,
            0,
            rtt_ms,
            loss_ppm,
            jitter_ms,
            recovery,
            burst,
            seed,
            hp,
        )
    }

    /// [`netem_room`] with `bots` Tactical bots, driven by the first peer.
    #[allow(clippy::too_many_arguments)]
    fn netem_match(
        mode: MatchMode,
        seats: usize,
        bots: usize,
        rtt_ms: u64,
        loss_ppm: u64,
        jitter_ms: u64,
        recovery: Recovery,
        burst: Option<u32>,
        seed: u64,
        hp: Option<u16>,
    ) -> NetemRoom {
        let clock = Rc::new(std::cell::Cell::new(0u64));
        let link = Rc::new(NetemLink {
            clock: Rc::clone(&clock),
            one_way_ms: rtt_ms / 2,
            jitter_ms,
            loss_ppm: std::cell::Cell::new(0),
            rto_ms: (2 * rtt_ms).max(200),
            rtt_ms,
            recovery,
            burst,
            stalled_until: std::cell::Cell::new(0),
        });
        let base = 1_000_000;
        EMULATED_CLOCK.set(Some((base, Rc::clone(&clock))));
        // The same seed plays the same match.
        let mut drawn = seed;
        let entropy = Box::new(move || {
            drawn += 1;
            let mut out = [0; 16];
            out[..8].copy_from_slice(&splitmix(drawn).to_le_bytes());
            out[8..].copy_from_slice(&splitmix(!drawn).to_le_bytes());
            out
        });
        let mut room: RoomHost<NetemEnd> = RoomHost::new(
            RoomConfig::new(RoomCode("NETEM1".into()), RoomKind::Relay),
            entropy,
        );
        let mut peers = Vec::new();
        let mut pipes = Vec::new();
        let mut dials = Vec::new();
        let mut t = 0u64;
        let settle = |room: &mut RoomHost<NetemEnd>, peers: &mut Vec<Net>, ms: u64, t: &mut u64| {
            for _ in 0..ms {
                *t += 1;
                clock.set(*t);
                room.pump(base + *t);
                for p in peers.iter_mut() {
                    p.pump();
                }
            }
        };
        for i in 0..seats {
            let (client, server, pipe) = NetemEnd::pair(Rc::clone(&link), seed + i as u64);
            assert!(room.accept(server).is_some());
            let dial = Rc::new(RefCell::new(VecDeque::from([AnyTransport(Box::new(
                client,
            ))])));
            dials.push(Rc::clone(&dial));
            peers.push(Net::new(
                Link::Remote,
                "NETEM1",
                &format!("P{i}"),
                TransportKind::Relay,
                Box::new(move || {
                    let next = dial.borrow_mut().pop_front();
                    next.unwrap_or_else(|| {
                        let (mut refused, _) = Loopback::pair();
                        net::Transport::close(&mut refused);
                        AnyTransport(Box::new(refused))
                    })
                }),
            ));
            pipes.push(pipe);
            // One at a time, or jitter decides who joins first and runs the lobby.
            settle(&mut room, &mut peers, 2 * rtt_ms + 50, &mut t);
        }
        settle(&mut room, &mut peers, 1_000, &mut t);
        // Crystal Conduit seats six (the headless 6-seat Live Trials ran there).
        let index = content::builtin::levels()
            .expect("levels")
            .iter()
            .position(|(id, _)| *id == "crystal_conduit")
            .expect("crystal_conduit");
        let (_, blob) = level_table()[index].clone();
        peers[0].session.set_level(blob).unwrap();
        let mut cfg = peers[0].session.lobby().unwrap().config.clone();
        cfg.mode = mode;
        if let Some(hp) = hp {
            cfg.hp = hp;
        }
        peers[0].session.lobby_op(LobbyOp::SetConfig(cfg)).unwrap();
        for _ in 0..bots {
            peers[0]
                .session
                .lobby_op(LobbyOp::AddBot(BotKind::Tactical))
                .unwrap();
        }
        settle(&mut room, &mut peers, 1_000, &mut t);
        for p in peers.iter_mut() {
            p.session.lobby_op(LobbyOp::SetReady(true)).unwrap();
        }
        settle(&mut room, &mut peers, 2_000, &mut t);
        let seated = peers[0].session.lobby().map_or(0, |l| l.seats.len());
        assert_eq!(seated, seats + bots, "every peer and bot has a seat");
        peers[0].session.lobby_op(LobbyOp::Start).unwrap();
        settle(&mut room, &mut peers, 2_000, &mut t);
        for (i, p) in peers.iter_mut().enumerate() {
            p.begin_match();
            assert_eq!(p.is_live_match(), mode == MatchMode::Live, "peer {i}");
        }
        for pipe in &pipes {
            pipe.borrow_mut().bundle_arrivals.clear();
        }
        link.loss_ppm.set(loss_ppm);
        NetemRoom {
            link,
            room,
            peers,
            pipes,
            dials,
            base,
            t,
        }
    }

    fn netem_session_with(
        seats: usize,
        rtt_ms: u64,
        loss_ppm: u64,
        jitter_ms: u64,
        secs: u64,
        recovery: Recovery,
        burst: Option<u32>,
    ) -> Vec<NetemSeat> {
        let NetemRoom {
            link,
            mut room,
            mut peers,
            pipes,
            base,
            mut t,
            ..
        } = netem_room(
            seats,
            rtt_ms,
            loss_ppm,
            jitter_ms,
            recovery,
            burst,
            0x9E37_79B9,
            None,
        );
        let clock = Rc::clone(&link.clock);
        let mut humans: Vec<HumanFrame> = (0..seats).map(|_| HumanFrame::default()).collect();
        let mut out: Vec<NetemSeat> = (0..seats)
            .map(|_| NetemSeat {
                echo_ms: Vec::new(),
                bundle_gaps: Vec::new(),
                buffered: Vec::new(),
            })
            .collect();
        // Probe `k` is a cast with power `k % 100 + 1`, so each echo is matched to its own send
        // even if a probe never leaves (it is overwritten before a sample takes it).
        let mut probes: Vec<std::collections::BTreeMap<u8, u64>> = vec![Default::default(); seats];
        let mut probe_no = 0u32;
        let seat_of: Vec<Option<SeatId>> = peers.iter().map(Net::local_human_seat).collect();
        assert!(
            seat_of.iter().all(Option::is_some),
            "every peer holds a human seat"
        );
        let mut scanned: Vec<u32> = vec![0; seats];
        let mut next_frame = 0f64;
        let mut frame = 0u64;
        let end = t + secs * 1_000;
        while t < end {
            t += 1;
            clock.set(t);
            room.pump(base + t);
            if (t as f64) < next_frame {
                continue;
            }
            next_frame = t as f64 + 1000.0 / 60.0;
            frame += 1;
            for (i, p) in peers.iter_mut().enumerate() {
                if frame % 20 == (i as u64) % 20
                    && let Some(m) = p.m.as_mut()
                {
                    probe_no += 1;
                    let id = (probe_no % 100 + 1) as u8;
                    m.pending = Some(Act::Cast {
                        slot: 99,
                        power: id,
                    });
                    probes[i].insert(id, t);
                }
                p.step(17, &mut humans[i]);
                p.records.clear();
                let Some(ls) = p.session.lockstep() else {
                    continue;
                };
                out[i].buffered.push(ls.live_buffered_ticks());
                let log = ls.log();
                let base_seq = ls.next_seq() - log.len() as u32;
                let from = scanned[i].max(base_seq);
                for e in log.iter().skip((from - base_seq) as usize) {
                    if let proto::LogEntry::Bundle { inputs, .. } = e
                        && let Some(f) = seat_of[i].and_then(|seat| inputs.get(usize::from(seat.0)))
                    {
                        for x in f.decode() {
                            if let Some(Act::Cast { slot: 99, power }) = x.act
                                && let Some(at) = probes[i].remove(&power)
                            {
                                out[i].echo_ms.push(t - at);
                            }
                        }
                    }
                }
                scanned[i] = ls.next_seq();
            }
        }
        for (i, pipe) in pipes.iter().enumerate() {
            let a = &pipe.borrow().bundle_arrivals;
            out[i].bundle_gaps = a.windows(2).map(|w| w[1] - w[0]).collect();
        }
        out
    }

    fn netem_report(label: &str, r: &[NetemSeat], secs: u64) {
        let seats = r.len().max(1);
        let echo: Vec<u64> = r.iter().flat_map(|s| s.echo_ms.iter().copied()).collect();
        let gaps: Vec<u64> = r
            .iter()
            .flat_map(|s| s.bundle_gaps.iter().copied())
            .collect();
        let per10 = |ms: u64| {
            gaps.iter().filter(|&&g| g > ms).count() as f64 / (secs as f64 / 10.0) / seats as f64
        };
        let (long_gaps, stalls) = (per10(67), per10(100));
        let buf: f64 = r
            .iter()
            .flat_map(|s| s.buffered.iter())
            .map(|&b| f64::from(b))
            .sum::<f64>()
            / r.iter().map(|s| s.buffered.len()).sum::<usize>().max(1) as f64;
        let worst = r.iter().map(|s| pct(&s.echo_ms, 0.5)).max().unwrap_or(0);
        let best = r.iter().map(|s| pct(&s.echo_ms, 0.5)).min().unwrap_or(0);
        eprintln!(
            "NETEM {label}: echo p50 {} p95 {} p99 {} ms (seat p50 {best}..{worst}), \
             bundle gaps p50 {} p95 {} p99 {} ms, gaps>67ms per 10 s per seat {long_gaps:.1}, gaps>100ms {stalls:.1}, client buffer mean {buf:.2} ticks, probes {}",
            pct(&echo, 0.5),
            pct(&echo, 0.95),
            pct(&echo, 0.99),
            pct(&gaps, 0.5),
            pct(&gaps, 0.95),
            pct(&gaps, 0.99),
            echo.len(),
        );
    }

    fn netem_secs() -> u64 {
        std::env::var("NETEM_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(20)
    }

    #[test]
    #[ignore = "measurement: run by hand with --run-ignored only --no-capture"]
    fn netem_matrix() {
        let secs = netem_secs();
        for seats in [2usize, 4, 6] {
            for rtt in [40u64, 90, 160] {
                for loss in [0u64, 7_500, 25_000] {
                    let r = netem_session(seats, rtt, loss, 5, secs);
                    let label = format!(
                        "seats {seats} rtt {rtt} loss {:.2}%",
                        loss as f64 / 10_000.0
                    );
                    netem_report(&label, &r, secs);
                }
            }
        }
    }

    /// The researcher's bracket (`live-netcode-options.md`): TCP by RTO, TCP with fast recovery
    /// and an unreliable redundant channel, with independent and bursty (Gilbert-Elliott, mean
    /// burst 3) loss.
    #[test]
    #[ignore = "measurement: run by hand with --run-ignored only --no-capture"]
    fn netem_bracket() {
        let secs = netem_secs();
        for recovery in [Recovery::Rto, Recovery::Fast, Recovery::Redundant] {
            for rtt in [40u64, 160] {
                for (loss, burst) in [(7_500u64, None), (25_000, None), (7_500, Some(3u32))] {
                    let r = netem_session_with(2, rtt, loss, 5, secs, recovery, burst);
                    let label = format!(
                        "{recovery:?} rtt {rtt} loss {:.2}%{}",
                        loss as f64 / 10_000.0,
                        if burst.is_some() { " bursty(3)" } else { "" }
                    );
                    netem_report(&label, &r, secs);
                }
            }
        }
    }

    // Held controls under loss (`docs/handoff/live-trial.md` "Held controls under packet loss").
    // Seat 0 holds a direction for the whole run. Seat 1 taps it: 0.4-1.5 s down, 0.4-1 s up.
    // The room's own log says when each walk stopped.

    /// How a seat's controls reach the link.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum HeldDriver {
        /// The seat's real `SentControls`, link and room, without simulating the match: hours
        /// of play in seconds.
        Sender,
        /// The whole client: `Net::step` on each frame and `Net::early_live` between them.
        Client,
    }

    #[derive(Clone, Copy, Debug)]
    struct HeldCase {
        rtt_ms: u64,
        loss_ppm: u64,
        frame_ms: u64,
        /// Edges and a 17 ms timer send between frames, as in a browser.
        early: bool,
        secs: u64,
        seed: u64,
        driver: HeldDriver,
        /// Lose the first copy of one refresh in each second of the hold, and of each release.
        scripted_loss: bool,
    }

    #[derive(Default)]
    struct HeldResult {
        /// Lengths of the neutral stretches inside the continuous hold, ticks.
        lapses: Vec<u64>,
        /// Per release: how long the room kept walking after the release could first have
        /// arrived, ms.
        late_ms: Vec<u64>,
        hold_secs: u64,
        /// Input messages a second from the holding seat.
        hold_rate: f64,
    }

    fn held_run(c: HeldCase) -> HeldResult {
        const HELD: u8 = sim::buttons::LEFT;
        let NetemRoom {
            link,
            mut room,
            mut peers,
            pipes,
            base,
            mut t,
            ..
        } = netem_room(
            2,
            c.rtt_ms,
            c.loss_ppm,
            5,
            Recovery::Tcp,
            None,
            c.seed,
            Some(5_000),
        );
        let seats: Vec<SeatId> = peers
            .iter()
            .map(|p| p.local_human_seat().unwrap())
            .collect();
        let mut raw: Vec<NetemEnd> = pipes
            .iter()
            .map(|p| NetemEnd {
                pipe: Rc::clone(p),
                link: Rc::clone(&link),
                end: 0,
            })
            .collect();
        for p in &pipes {
            let mut p = p.borrow_mut();
            p.bundles_sent.clear();
            p.inputs_sent = 0;
        }
        let mut sent = [live::SentControls::default(); 2];
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        let mut edges: Vec<(u64, bool)> = Vec::new();
        let mut rng = c.seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1;
        let start = t;
        let end = t + c.secs * 1_000;
        let (mut next_edge, mut next_frame, mut last_frame) = (t + 1_000, t + 1, t);
        humans[0].buttons = HELD;
        while t < end {
            t += 1;
            link.clock.set(t);
            room.pump(base + t);
            let edge = t >= next_edge;
            if edge {
                let down = humans[1].buttons == 0;
                humans[1].buttons = if down { HELD } else { 0 };
                edges.push((t, down));
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                next_edge = t + 400 + rng % if down { 1_100 } else { 600 };
                if c.scripted_loss && !down {
                    pipes[1].borrow_mut().drop_next_input = true;
                }
            }
            if c.scripted_loss && (t - start).is_multiple_of(1_000) {
                pipes[0].borrow_mut().drop_next_input = true;
            }
            let frame = t >= next_frame;
            for i in 0..2 {
                let between = c.early && ((edge && i == 1) || t.is_multiple_of(17));
                match c.driver {
                    HeldDriver::Sender => {
                        let input = TickInput {
                            buttons: humans[i].buttons,
                            ..TickInput::default()
                        };
                        if (between || frame) && sent[i].update(t, &input, false) {
                            let msg = proto::ClientMsg::LiveInput {
                                seat: seats[i],
                                frames: proto::Frames::encode(&[input]),
                            };
                            net::Transport::send(&mut raw[i], &proto::encode(&msg)).unwrap();
                        }
                        if t.is_multiple_of(33) {
                            peers[i].pump();
                        }
                    }
                    HeldDriver::Client => {
                        if between {
                            peers[i].early_live(
                                Some((t - last_frame) as u32),
                                live::EarlyInput {
                                    buttons: humans[i].buttons,
                                    ..Default::default()
                                },
                            );
                        }
                        if frame {
                            peers[i].step((t - last_frame) as u32, &mut humans[i]);
                            peers[i].records.clear();
                        }
                    }
                }
            }
            if frame {
                last_frame = t;
                next_frame = t + c.frame_ms;
            }
        }
        let walked = |i: usize| -> Vec<(u64, bool)> {
            let p = pipes[i].borrow();
            p.bundles_sent
                .iter()
                .flat_map(|(at, inputs)| {
                    inputs[usize::from(seats[i].0)]
                        .decode()
                        .map(|x| (*at, x.buttons & HELD != 0))
                        .collect::<Vec<_>>()
                })
                .collect()
        };
        let mut r = HeldResult {
            hold_secs: c.secs - 1,
            hold_rate: pipes[0].borrow().inputs_sent as f64 / c.secs as f64,
            ..Default::default()
        };
        let mut gap = 0;
        for (_, on) in walked(0).into_iter().filter(|x| x.0 > start + 1_000) {
            if on && gap > 0 {
                r.lapses.push(gap);
            }
            gap = if on { 0 } else { gap + 1 };
        }
        let taps = walked(1);
        for w in edges.windows(2).filter(|w| !w[0].1) {
            let (from, to) = (w[0].0, w[1].0 + c.rtt_ms / 2 - 5);
            let a = taps.partition_point(|x| x.0 < from);
            let b = taps.partition_point(|x| x.0 < to);
            let last = taps[a..b]
                .iter()
                .rev()
                .find(|x| x.1)
                .map_or(0, |x| x.0 + 17);
            r.late_ms.push(last.saturating_sub(from + c.rtt_ms / 2));
        }
        r
    }

    fn held_report(c: &HeldCase, r: &HeldResult) {
        eprintln!(
            "HELD {:?} rtt {} loss {:.2}% frame {} ms{}: lapses/min {:.2} ticks p50 {} p95 {} max {}, \
             release late p50 {} p95 {} p99 {} max {} ms, >100 ms {:.2}% of {}, {:.1} msg/s",
            c.driver,
            c.rtt_ms,
            c.loss_ppm as f64 / 10_000.0,
            c.frame_ms,
            if c.early { " + timer" } else { "" },
            r.lapses.len() as f64 * 60.0 / r.hold_secs as f64,
            pct(&r.lapses, 0.5),
            pct(&r.lapses, 0.95),
            pct(&r.lapses, 1.0),
            pct(&r.late_ms, 0.5),
            pct(&r.late_ms, 0.95),
            pct(&r.late_ms, 0.99),
            pct(&r.late_ms, 1.0),
            r.late_ms.iter().filter(|&&x| x > 100).count() as f64 * 100.0
                / r.late_ms.len().max(1) as f64,
            r.late_ms.len(),
            r.hold_rate,
        );
    }

    /// Runs `cases` on up to `NETEM_JOBS` (default 3) threads, `seeds` seeds each, and prints
    /// one pooled line per case, in order.
    fn held_table(cases: &[HeldCase], seeds: u64) {
        let jobs = std::env::var("NETEM_JOBS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(3usize);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let done = std::sync::Mutex::new(std::collections::BTreeMap::new());
        std::thread::scope(|s| {
            for _ in 0..jobs {
                s.spawn(|| {
                    loop {
                        let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&c) = cases.get(n) else { break };
                        let mut pooled = HeldResult::default();
                        for k in 0..seeds {
                            let seed = c.seed + 1_000 * k;
                            let r = held_run(HeldCase { seed, ..c });
                            pooled.lapses.extend(r.lapses);
                            pooled.late_ms.extend(r.late_ms);
                            pooled.hold_secs += r.hold_secs;
                            pooled.hold_rate += r.hold_rate / seeds as f64;
                        }
                        done.lock().unwrap().insert(n, pooled);
                    }
                });
            }
        });
        for (n, r) in done.into_inner().unwrap() {
            held_report(&cases[n], &r);
        }
    }

    /// How often a held walk lapses and how late a release lands, against loss, RTT and frame
    /// rate: 4 seeds of `HELD_SECS` (default 900) each per row, on the sender rig.
    #[test]
    #[ignore = "measurement: run by hand with --run-ignored only --no-capture"]
    fn netem_held_matrix() {
        let secs = std::env::var("HELD_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(900);
        let mut cases = Vec::new();
        for (frame_ms, early) in [(17, true), (147, true), (147, false)] {
            for rtt_ms in [40, 100] {
                for loss_ppm in [0, 7_500, 10_000, 25_000] {
                    cases.push(HeldCase {
                        rtt_ms,
                        loss_ppm,
                        frame_ms,
                        early,
                        secs,
                        seed: 0x9E37_79B9,
                        driver: HeldDriver::Sender,
                        scripted_loss: false,
                    });
                }
            }
        }
        held_table(&cases, 4);
    }

    /// The same on the whole client, to check the sender rig: fewer rows, less time.
    #[test]
    #[ignore = "measurement: run by hand with --run-ignored only --no-capture"]
    fn netem_held_client_check() {
        let mut cases = Vec::new();
        for (frame_ms, early) in [(17, true), (147, true)] {
            for rtt_ms in [40, 100] {
                cases.push(HeldCase {
                    rtt_ms,
                    loss_ppm: 25_000,
                    frame_ms,
                    early,
                    secs: 120,
                    seed: 0x9E37_79B9,
                    driver: HeldDriver::Client,
                    scripted_loss: false,
                });
            }
        }
        held_table(&cases, 3);
    }

    /// The link model stalls a sparse stream as the kernel does (measured with `tc netem` on
    /// Linux 6.18): a lost message waits for the next one's acknowledgement, so its extra delay
    /// is the send interval plus one round trip; the message behind it waits with it.
    #[test]
    fn netem_tcp_stall_is_the_send_interval_plus_a_round_trip() {
        for (every, rtt, extra) in [(166u64, 40u64, 206u64), (50, 40, 90), (100, 100, 200)] {
            let link = Rc::new(NetemLink {
                clock: Rc::new(std::cell::Cell::new(0)),
                one_way_ms: rtt / 2,
                jitter_ms: 0,
                loss_ppm: std::cell::Cell::new(0),
                rto_ms: 0,
                rtt_ms: rtt,
                recovery: Recovery::Tcp,
                burst: None,
                stalled_until: std::cell::Cell::new(0),
            });
            let (mut up, mut down, pipe) = NetemEnd::pair(Rc::clone(&link), 1);
            let input = proto::encode(&proto::ClientMsg::LiveInput {
                seat: SeatId(0),
                frames: proto::Frames::encode(&[TickInput::default()]),
            });
            let mut got = Vec::new();
            for t in 0..every * 6 {
                link.clock.set(t);
                if t.is_multiple_of(every) {
                    pipe.borrow_mut().drop_next_input = t == every * 2;
                    net::Transport::send(&mut up, &input).unwrap();
                }
                while let Some(ev) = net::Transport::poll(&mut down) {
                    if matches!(ev, net::TransportEvent::Message(_)) {
                        let sent = got.len() as u64 * every;
                        got.push(t - sent - rtt / 2);
                    }
                }
            }
            assert_eq!(got[..2], [0, 0], "{every} ms apart, {rtt} ms RTT: {got:?}");
            assert_eq!(got[2], extra, "{every} ms apart, {rtt} ms RTT: {got:?}");
            assert_eq!(got[3], extra - every, "the next message waits behind it");
        }
    }

    /// One lost message never interrupts a held walk, and a lost release stops the walk
    /// within a few ticks of a clean one, on the whole client at 60 and 7 frames a second. The client's
    /// refresh keeps the TCP stall itself short (`SentControls`).
    #[test]
    fn live_trial_held_walk_survives_a_lost_refresh_and_a_lost_release() {
        for (rtt_ms, frame_ms) in [(40, 17), (100, 17), (40, 147), (100, 147)] {
            let c = HeldCase {
                rtt_ms,
                loss_ppm: 0,
                frame_ms,
                early: true,
                secs: 12,
                seed: 7,
                driver: HeldDriver::Client,
                scripted_loss: true,
            };
            let r = held_run(c);
            held_report(&c, &r);
            assert!(r.late_ms.len() >= 5, "releases: {}", r.late_ms.len());
            assert!(
                r.lapses.is_empty(),
                "RTT {rtt_ms} ms, {frame_ms} ms frames: the held walk stopped for {:?} ticks",
                r.lapses
            );
            // The stall (refresh + timer step + RTT) plus a bundle interval and jitter.
            let worst = pct(&r.late_ms, 1.0);
            assert!(
                worst <= 50 + 17 + rtt_ms + 50,
                "RTT {rtt_ms} ms, {frame_ms} ms frames: a lost release ran on {worst} ms"
            );
        }
    }
    /// Every button change and action the client sends shows up in its own log once and in
    /// order, and `OwnInput` sees it land, on the whole client: through jitter, lost messages
    /// and a 300 ms stall that outlasts the room's hold.
    #[test]
    fn live_trial_own_changes_all_land_in_order() {
        use sim::buttons::{HOVER, LEFT, RIGHT};
        for (rtt_ms, stall) in [(40, false), (100, false), (100, true)] {
            let NetemRoom {
                link,
                mut room,
                mut peers,
                pipes,
                base,
                mut t,
                ..
            } = netem_room(2, rtt_ms, 0, 10, Recovery::Tcp, None, 11, Some(5_000));
            let seat = usize::from(peers[1].local_human_seat().unwrap().0);
            pipes[1].borrow_mut().bundles_sent.clear();
            let mut humans = [HumanFrame::default(), HumanFrame::default()];
            // One peer predicts and the other does not.
            humans[0].own_confirmed = true;
            let mut pressed = vec![0u8];
            let mut casts = Vec::new();
            let mut rng = 0x2545_F491_4F6C_DD1Du64;
            let mut ahead = 0u32;
            let (from, play) = (t, 10_000);
            let (mut next_change, mut next_frame) = (t + 200, t + 1);
            // The last second sends no changes, so that everything can land.
            while t < from + play + 1_000 {
                t += 1;
                link.clock.set(t);
                room.pump(base + t);
                if stall && (t - from).is_multiple_of(3_000) {
                    link.stalled_until.set(t + 300);
                }
                if t >= next_change && t < from + play {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    let was = humans[1].buttons;
                    let choices = [0, LEFT, RIGHT, LEFT | HOVER, RIGHT | HOVER];
                    let i = (rng >> 8) as usize % choices.len();
                    let to = if choices[i] == was {
                        choices[(i + 1) % choices.len()]
                    } else {
                        choices[i]
                    };
                    humans[1].buttons = to;
                    pressed.push(to);
                    if pressed.len().is_multiple_of(5) {
                        // Slot 99 is refused by the sim but logged by the room.
                        let power = casts.len() as u8 + 1; // well under 100 in ten seconds
                        casts.push(power);
                        peers[1].m.as_mut().unwrap().pending = Some(Act::Cast { slot: 99, power });
                    }
                    if pressed.len().is_multiple_of(7) {
                        pipes[1].borrow_mut().drop_next_input = true;
                    }
                    next_change = t + 60 + (rng >> 32) % 300;
                }
                if t >= next_frame {
                    for (peer, human) in peers.iter_mut().zip(&mut humans) {
                        peer.step(17, human);
                        peer.records.clear();
                    }
                    next_frame = t + 17;
                    let sims = peers[0].sim().unwrap().artificers();
                    let mut views = sims.clone();
                    peers[0].draw_own(&mut views);
                    assert_eq!(views, sims, "with the setting off, nothing moves");
                    let sims = peers[1].sim().unwrap().artificers();
                    let mut views = sims.clone();
                    peers[1].draw_own(&mut views);
                    ahead += u32::from(views != sims);
                    for (view, sim) in views.iter().zip(&sims) {
                        assert!(view == sim || usize::from(sim.seat.unwrap().0) == seat);
                    }
                }
            }
            assert!(ahead > 100, "the body is drawn ahead of the sim: {ahead}");
            let trails: Vec<_> = peers
                .iter()
                .map(|p| p.session.lockstep().unwrap().live_hash_trail().to_vec())
                .collect();
            let both = trails[0].len().min(trails[1].len());
            assert!(both >= 4, "live hashes: {both}");
            assert_eq!(
                trails[0][..both],
                trails[1][..both],
                "drawing ahead never changes the state"
            );
            let pipe = pipes[1].borrow();
            let logged: Vec<TickInput> = pipe
                .bundles_sent
                .iter()
                .flat_map(|(_, inputs)| inputs[seat].decode().collect::<Vec<_>>())
                .collect();
            let acts: Vec<u8> = logged
                .iter()
                .filter_map(|x| match x.act {
                    Some(Act::Cast { slot: 99, power }) => Some(power),
                    _ => None,
                })
                .collect();
            assert_eq!(acts, casts, "RTT {rtt_ms} ms, stall {stall}");
            let own = &peers[1].own_input;
            assert!(own.settled(), "RTT {rtt_ms} ms, stall {stall}: {own:?}");
            assert_eq!(own.counts.lost, 0, "RTT {rtt_ms} ms, stall {stall}");
            assert_eq!(own.counts.sent, own.counts.landed);
            assert!(own.counts.sent as usize >= pressed.len() - 1);
            if !stall {
                // Without a lapsed hold the log is exactly what was pressed.
                let mut changes = vec![0u8];
                changes.extend(logged.iter().map(|x| x.buttons));
                changes.dedup();
                assert_eq!(changes, pressed, "RTT {rtt_ms} ms");
            }
        }
    }

    /// Every tick of `seat`'s controls that the room has logged, from the match's first bundle,
    /// as sent on `pipe`. (A client's own log keeps only the newest part.)
    fn logged_inputs(pipe: &Rc<RefCell<NetemPipe>>, seat: SeatId) -> Vec<(u32, TickInput)> {
        let pipe = pipe.borrow();
        pipe.bundles_sent
            .iter()
            .flat_map(|(_, inputs)| inputs[usize::from(seat.0)].decode().collect::<Vec<_>>())
            .zip(0..)
            .map(|(input, tick)| (tick, input))
            .collect()
    }

    /// The button changes in `inputs`, in order, after neutral.
    fn button_changes(inputs: &[(u32, TickInput)]) -> Vec<u8> {
        let mut changes = vec![0u8];
        changes.extend(inputs.iter().map(|(_, x)| x.buttons));
        changes.dedup();
        changes
    }

    fn same_live_hashes(peers: &[Net], at_least: usize) {
        let [a, b] = [0, 1].map(|i| peers[i].session.lockstep().unwrap().live_hash_trail());
        let both = a.len().min(b.len());
        assert!(both >= at_least, "live hashes: {both}");
        assert_eq!(a[..both], b[..both], "peers agree on every live hash");
    }

    /// The connection drops with a change on its way and the client dials again: prediction
    /// stops, starts afresh from the log, and every later change lands once and in order.
    #[test]
    fn live_trial_own_changes_land_again_after_a_reconnect() {
        use sim::buttons::{LEFT, RIGHT};
        let NetemRoom {
            link,
            mut room,
            mut peers,
            pipes,
            dials,
            base,
            mut t,
        } = netem_room(2, 100, 0, 5, Recovery::Tcp, None, 23, Some(5_000));
        let seat = peers[1].local_human_seat().unwrap();
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        let from = t;
        let (mut next_change, mut next_frame) = (t + 200, t + 1);
        let mut cut_at = None;
        // Changes made once the client is back, and frames drawn ahead before and after.
        let mut pressed = Vec::new();
        let mut ahead = [0u32; 2];
        let mut away = 0u32;
        while t < from + 9_000 {
            t += 1;
            link.clock.set(t);
            room.pump(base + t);
            let back = peers[1].reconnects > 0;
            if t >= next_change && t < from + 8_000 {
                humans[1].buttons = match humans[1].buttons {
                    0 => RIGHT,
                    RIGHT => LEFT,
                    _ => 0,
                };
                if back {
                    pressed.push(humans[1].buttons);
                }
                next_change = t + 130;
            }
            if t < next_frame {
                continue;
            }
            for (peer, human) in peers.iter_mut().zip(&mut humans) {
                peer.step(17, human);
                peer.records.clear();
            }
            next_frame = t + 17;
            let playing = *peers[1].session.state() == net::SessionState::Playing;
            if playing {
                ahead[usize::from(back)] += u32::from(peers[1].own_body.tally.ahead > 0);
            } else {
                away += 1;
                assert_eq!(
                    peers[1].own_body.tally.ahead, 0,
                    "nothing predicted offline"
                );
            }
            let c = peers[1].own_input.counts;
            if cut_at.is_none() && t > from + 3_000 && c.sent > c.landed + c.lost {
                // With a change in flight. The next connection is ready when the client dials.
                cut_at = Some(t);
                pipes[1].borrow_mut().cut = Some([false; 2]);
                let (client, server, _) = NetemEnd::pair(Rc::clone(&link), 99);
                assert!(room.accept(server).is_some());
                dials[1]
                    .borrow_mut()
                    .push_back(AnyTransport(Box::new(client)));
            }
        }
        assert!(cut_at.is_some(), "a change was in flight");
        assert_eq!(peers[1].reconnects, 1);
        assert!(away > 0, "the client noticed");
        assert!(ahead[0] > 60 && ahead[1] > 60, "drawn ahead: {ahead:?}");
        let own = &peers[1].own_input;
        assert!(own.settled(), "{own:?}");
        let c = own.counts;
        assert!(c.lost >= 1, "the change in flight died with the connection");
        assert_eq!(c.sent, c.landed + c.lost);
        assert!(pressed.len() > 10);
        let logged = button_changes(&logged_inputs(&pipes[0], seat));
        assert!(
            logged.ends_with(&pressed),
            "every change after the reconnect, once and in order: {logged:?} vs {pressed:?}"
        );
        same_live_hashes(&peers, 3);
    }

    /// Knocks the guest out, drops its connection while it is down and rejoins, then sends one
    /// respawn pick `delay_ms` after the first frame that is back with its window open.
    /// `cut_open` drops the connection once the window is open instead of at the knockout.
    /// Returns the ticks from the pick to its placement on the host's sim.
    fn pick_after_rejoin(rtt_ms: u64, cut_open: bool, delay_ms: u64, seed: u64) -> u32 {
        let case = format!("rtt {rtt_ms}, cut in the window {cut_open}, {delay_ms} ms");
        // One HP: the guest's own cast at its feet knocks it out. No bots: nobody else moves.
        let NetemRoom {
            link,
            mut room,
            mut peers,
            pipes,
            dials,
            base,
            mut t,
        } = netem_room(2, rtt_ms, 0, 5, Recovery::Tcp, None, seed, Some(1));
        let seat = peers[1].local_human_seat().unwrap();
        let me = {
            let all = peers[1].sim().unwrap().artificers();
            all.iter().find(|w| w.seat == Some(seat)).unwrap().id
        };
        let down = |n: &Net| n.sim().unwrap().live_life(me).unwrap().down;
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        humans[1].aim = 49_152;
        let (mut next_frame, mut frame, end) = (t + 1, 0u32, t + 40_000);
        let (mut cut, mut send_at) = (false, None);
        // The host's tick when the pick left, and the picked feet.
        let mut picked: Option<(u32, (u16, u16))> = None;
        loop {
            assert!(t < end, "{case}: no placement, picked {picked:?}");
            t += 1;
            link.clock.set(t);
            room.pump(base + t);
            if t < next_frame {
                continue;
            }
            next_frame = t + 17;
            frame += 1;
            if down(&peers[1]) == 0 && !cut && frame.is_multiple_of(6) {
                peers[1].m.as_mut().unwrap().pending = Some(Act::Cast { slot: 6, power: 20 });
            }
            for (peer, human) in peers.iter_mut().zip(&mut humans) {
                peer.step(17, human);
                peer.records.clear();
            }
            if !cut && down(&peers[1]) > 0 && (!cut_open || peers[1].local_pick().is_some()) {
                cut = true;
                pipes[1].borrow_mut().cut = Some([false; 2]);
                let (client, server, _) = NetemEnd::pair(Rc::clone(&link), seed + 99);
                assert!(room.accept(server).is_some());
                dials[1]
                    .borrow_mut()
                    .push_back(AnyTransport(Box::new(client)));
            }
            if send_at.is_none() && peers[1].reconnects == 1 && peers[1].local_pick().is_some() {
                send_at = Some(t + delay_ms);
            }
            if picked.is_none() && send_at.is_some_and(|at| t >= at) {
                let mut spots = Vec::new();
                let sim = peers[1].sim().unwrap();
                sim.respawn_spots(me, &mut spots);
                let fallback = sim.respawn_fallback(me);
                // The farthest from the enemy that the fallback would not also choose.
                let spot = spots.iter().find(|s| (s.x, s.y) != fallback).unwrap();
                let feet = (spot.x, spot.y);
                peers[1].queue_respawn(feet.0, feet.1);
                picked = Some((peers[0].sim().unwrap().tick_count(), feet));
            }
            let Some((from, feet)) = picked else {
                continue;
            };
            let sim = peers[0].sim().unwrap();
            if down(&peers[0]) > 0 {
                assert_eq!(
                    sim.respawn_snap(me, feet.0, feet.1),
                    Some(feet),
                    "{case}: the spot stays safe"
                );
                continue;
            }
            let placed = &peers[0].session.lockstep().unwrap().sim().last_placement;
            let (tick, fallback) = placed[usize::from(me.0)].unwrap();
            assert!(!fallback, "{case}: the first pick was lost");
            let picks = logged_inputs(&pipes[0], seat)
                .iter()
                .filter(|(_, i)| matches!(i.act, Some(Act::Respawn { .. })))
                .count();
            assert_eq!(picks, 1, "{case}: one click, one logged pick");
            return tick.saturating_sub(from);
        }
    }

    /// A pick refused while the player can still choose says so where they clicked, and the next
    /// pick lands. A pick that comes after the drop, or too late, gets no message.
    #[test]
    fn live_trial_only_a_refused_pick_with_time_left_says_not_safe() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Case {
            Unsafe,
            Twice,
            Late,
        }
        let mut seen = Vec::new();
        for case in [Case::Unsafe, Case::Twice, Case::Late] {
            let NetemRoom {
                link,
                mut room,
                mut peers,
                base,
                mut t,
                ..
            } = netem_room(2, 100, 0, 5, Recovery::Tcp, None, 23, Some(1));
            let seat = peers[1].local_human_seat().unwrap();
            let all = peers[1].sim().unwrap().artificers();
            let me = all.iter().find(|w| w.seat == Some(seat)).unwrap().id;
            let rival = all.iter().find(|w| w.id != me).unwrap().pos;
            let unsafe_cell = (rival.x as u16, rival.y as u16);
            let mut humans = [HumanFrame::default(), HumanFrame::default()];
            humans[1].aim = 49_152;
            let (mut next_frame, mut frame, end) = (t + 1, 0u32, t + 30_000);
            let (mut picks, mut refusals, mut shown, mut placed) = (0, 0, 0u32, None);
            // Knock the player out, pick by case, and watch for two seconds after the drop.
            while t < end && placed.is_none_or(|at| t < at + 2_000) {
                t += 1;
                link.clock.set(t);
                room.pump(base + t);
                if t < next_frame {
                    continue;
                }
                next_frame = t + 17;
                frame += 1;
                let life = peers[1].sim().unwrap().live_life(me).unwrap();
                if picks == 0 && life.down == 0 && frame.is_multiple_of(6) {
                    let cast = Act::Cast { slot: 6, power: 20 };
                    peers[1].m.as_mut().unwrap().pending = Some(cast);
                }
                if let Some(id) = peers[1].local_pick() {
                    let sim = peers[1].sim().unwrap();
                    let mut spots = Vec::new();
                    sim.respawn_spots(id, &mut spots);
                    let safe = (spots[0].x, spots[0].y);
                    let next = match (case, picks) {
                        (Case::Unsafe, 0) => {
                            assert_eq!(sim.respawn_snap(id, unsafe_cell.0, unsafe_cell.1), None);
                            Some(unsafe_cell)
                        }
                        // The message is up and the prompt still open: pick again.
                        (Case::Unsafe, 1) if shown == 20 => Some(safe),
                        (Case::Twice, 0 | 1) => Some(safe),
                        // The room has placed them before this arrives.
                        (Case::Late, 0) if life.down <= 3 => Some(safe),
                        _ => None,
                    };
                    if let Some((x, y)) = next {
                        peers[1].queue_respawn(x, y);
                        picks += 1;
                    }
                }
                for (peer, human) in peers.iter_mut().zip(&mut humans) {
                    peer.step(17, human);
                }
                let refused = |e: &SimEvent| {
                    matches!(e, SimEvent::InputRejected { seat: s, reason: sim::RejectReason::BadRespawn }
                        if *s == seat)
                };
                let events = peers[1].records.iter().flat_map(|(_, ev)| ev);
                refusals += events.filter(|e| refused(e)).count();
                peers.iter_mut().for_each(|p| p.records.clear());
                if let Some(at) = peers[1].refused_pick() {
                    assert_eq!(at, unsafe_cell, "{case:?}: where they clicked");
                    assert!(peers[1].local_pick().is_some(), "{case:?}: still open");
                    shown += 1;
                }
                let life = peers[1].sim().unwrap().live_life(me).unwrap();
                if picks > 0 && life.down == 0 && placed.is_none() {
                    placed = Some(t);
                }
            }
            assert!(placed.is_some(), "{case:?}: the player stands again");
            assert_eq!(refusals, 1, "{case:?}: the sim refused one pick");
            seen.push((case, picks, shown > 0));
        }
        let expect = [
            (Case::Unsafe, 2, true),
            (Case::Twice, 2, false),
            (Case::Late, 1, false),
        ];
        assert_eq!(seen, expect);
    }

    /// The first respawn pick after a rejoin is never lost, however soon it leaves.
    #[test]
    fn live_trial_first_pick_after_a_rejoin_is_placed() {
        for rtt_ms in [40, 190] {
            for cut_open in [false, true] {
                let took = [0, 17, 50, 100, 200, 400, 800, 1_600]
                    .map(|delay_ms| pick_after_rejoin(rtt_ms, cut_open, delay_ms, 41 + delay_ms));
                println!("rtt {rtt_ms} ms, cut in the window {cut_open}: ticks {took:?}");
                // A round trip, the room's bundle and the jitter buffer.
                assert!(took.iter().all(|&n| n < 45), "placed late: {took:?}");
            }
        }
    }

    /// Changes sent just before a knockout and while down still reach the log, once and in
    /// order, and are neither dropped nor drawn while the Artificer is down.
    #[test]
    fn live_trial_own_changes_land_through_a_knockout() {
        use sim::buttons::{LEFT, RIGHT};
        // One HP: the player's own cast at its feet knocks it out.
        let NetemRoom {
            link,
            mut room,
            mut peers,
            pipes,
            base,
            mut t,
            ..
        } = netem_room(2, 100, 0, 5, Recovery::Tcp, None, 31, Some(1));
        let seat = peers[1].local_human_seat().unwrap();
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        humans[1].aim = 49_152;
        let mut pressed = vec![0u8];
        let (mut next_change, mut next_frame, mut frame) = (t + 100, t + 1, 0u32);
        // (first tick seen down, changes then in flight), and the first tick seen standing again.
        let mut knocked: Option<(u32, u32)> = None;
        let mut risen = None;
        let mut end = t + 60_000;
        while t < end {
            t += 1;
            link.clock.set(t);
            room.pump(base + t);
            if t >= next_change && end - t > 1_000 {
                humans[1].buttons = match humans[1].buttons {
                    0 => RIGHT,
                    RIGHT => LEFT,
                    _ => 0,
                };
                pressed.push(humans[1].buttons);
                next_change = t + 70;
            }
            if t < next_frame {
                continue;
            }
            frame += 1;
            if knocked.is_none() && frame.is_multiple_of(6) {
                peers[1].m.as_mut().unwrap().pending = Some(Act::Cast { slot: 6, power: 20 });
            }
            for (peer, human) in peers.iter_mut().zip(&mut humans) {
                peer.step(17, human);
                peer.records.clear();
            }
            next_frame = t + 17;
            assert!(!peers[1].finished(), "the match goes on");
            let sim = peers[1].sim().unwrap();
            let me = sim
                .artificers()
                .into_iter()
                .find(|w| w.seat == Some(seat))
                .unwrap();
            let down = !me.alive || sim.live_life(me.id).is_some_and(|l| l.down > 0);
            let tick = sim.tick_count();
            if down {
                assert_eq!(
                    peers[1].own_walk(),
                    None,
                    "a body that is down is the sim's"
                );
                if knocked.is_none() {
                    let c = peers[1].own_input.counts;
                    knocked = Some((tick, c.sent - c.landed - c.lost));
                    // The knockout beat and the whole pick window take ten seconds.
                    end = t + 12_000;
                }
            } else {
                if knocked.is_some() && risen.is_none() {
                    risen = Some(tick);
                }
                let at = peers[1].own_walk().map_or(me.pos, |(_, w)| w.pos);
                let off = (at.x - me.pos.x).abs().max((at.y - me.pos.y).abs());
                assert!(
                    off <= predict::LEAD_PX,
                    "{off} px from the room's at tick {tick}"
                );
            }
        }
        let (fell, in_flight) = knocked.expect("the player's own cast knocked it out");
        let rose = risen.expect("it stood up again");
        assert!(in_flight >= 1, "a change was on its way at the knockout");
        let own = &peers[1].own_input;
        assert!(own.settled(), "{own:?}");
        assert_eq!(own.counts.lost, 0);
        assert_eq!(own.counts.sent, own.counts.landed);
        let logged = logged_inputs(&pipes[0], seat);
        assert_eq!(button_changes(&logged), pressed);
        let while_down: Vec<_> = logged
            .iter()
            .filter(|(tick, _)| (fell..rose).contains(tick))
            .copied()
            .collect();
        assert!(
            button_changes(&while_down).len() > in_flight as usize + 2,
            "changes sent before and during the knockout landed during it"
        );
        same_live_hashes(&peers, 3);
    }

    /// What prediction does for, and to, one player who keeps changing direction among three
    /// Tactical bots.
    #[derive(Default)]
    struct OwnResult {
        /// Press after standing still → the drawn body moves, and the sim's body moves, ms.
        drawn_ms: Vec<u64>,
        sim_ms: Vec<u64>,
        /// The same press → the drawn body moves, in rendered frames (not saved).
        drawn_frames: Vec<u64>,
        tally: predict::Tally,
        /// Hits by another seat whose shot could be measured, and those of a Ball that had been
        /// in the air at least as long as the drawn body was ahead.
        hits: u32,
        flown: u32,
        /// Hits without a path to measure.
        unmeasured: u32,
        /// Every hit on the local player: (tick, amount, seat). The same with prediction off.
        damage: Vec<(u32, u16, Option<u8>)>,
        /// Pixels from the sim's body to the drawn one, on frames where the sim's walks.
        lead: Vec<u64>,
        /// Frames after the first second that drew the sim's body for want of a prediction.
        unpredicted: u32,
        /// Frames after the first second with a prediction no ticks ahead of the sim.
        empty: u32,
        /// When those frames were: ms into the match, and whether the prediction was lost.
        gaps: Vec<(u64, bool)>,
        views: [OwnView; VIEWS.len()],
        /// Presses the drawn body answered after its first frame, by cause: (all, among the
        /// first three of a match).
        slow: std::collections::BTreeMap<String, (u32, u32)>,
        secs: u64,
    }

    /// What one way of drawing the match shows.
    #[derive(Clone, Default)]
    struct OwnView {
        /// Pixels by which the drawn body was clear of a shot that hit, for the hits where it was.
        clear: Vec<u64>,
        /// Random straight shots, one per frame: (shots, those over 2 px clear) through the sim's
        /// body and measured to the drawn one, over every frame and where the sim's body walks.
        missed: [(u32, u32); 2],
        /// The reverse: through the drawn body and measured to the sim's.
        ghosts: [(u32, u32); 2],
        /// Rival Balls that crossed the drawn body in flight, and those that then did no harm.
        crossed: (u32, u32),
        /// Press after standing still → the drawn body moves, ms.
        moved: Vec<u64>,
        /// The longest it then stood still while the sim's body caught up, ms.
        pause: Vec<u64>,
        /// Release while walking → the drawn body stands still, ms, and how far it went, px.
        stopped: Vec<u64>,
        glide: Vec<u64>,
        /// Press the other way while walking → the drawn body moves that way, ms.
        turned: Vec<u64>,
    }

    /// Ways of drawing the local player. The first is the one the game draws; the others are
    /// worked out in the same match, with the lead on each axis limited to so many pixels (0 is
    /// prediction off). The last is the whole lead with Balls drawn as far ahead as the body. It
    /// takes their flight as known exactly, and random shots as in the air for at least the lead.
    const VIEWS: [(&str, i32); 5] = [
        ("as built", predict::LEAD_PX),
        ("whole lead", i32::MAX),
        ("6 px, no soft start", predict::LEAD_PX),
        ("off", 0),
        ("whole lead, Balls ahead too", i32::MAX),
    ];
    const AHEAD: usize = VIEWS.len() - 1;

    /// Pixels between the 8 × 14 body centred on `c` and the nearest point of `from`..`to`.
    fn body_gap(c: sim::Px, from: sim::Px, to: sim::Px) -> u64 {
        let n = (to.x - from.x).abs().max((to.y - from.y).abs()).max(1);
        (0..=n)
            .map(|i| {
                let x = from.x + (to.x - from.x) * i / n;
                let y = from.y + (to.y - from.y) * i / n;
                let dx = (c.x - 4 - x).max(x - (c.x + 3)).max(0);
                let dy = (c.y - 7 - y).max(y - (c.y + 6)).max(0);
                dx.max(dy) as u64
            })
            .min()
            .unwrap_or(0)
    }

    fn own_run(
        rtt_ms: u64,
        loss_ppm: u64,
        secs: u64,
        seed: u64,
        bots: usize,
        predict: bool,
        uneven: bool,
    ) -> OwnResult {
        use sim::buttons::{HOVER, LEFT, RIGHT};
        let NetemRoom {
            link,
            mut room,
            mut peers,
            base,
            mut t,
            ..
        } = netem_match(
            MatchMode::Live,
            2,
            bots,
            rtt_ms,
            loss_ppm,
            5,
            Recovery::Tcp,
            None,
            seed,
            Some(5_000),
        );
        let seat = peers[1].local_human_seat().unwrap();
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        humans[1].own_confirmed = !predict;
        let mut r = OwnResult {
            secs,
            ..OwnResult::default()
        };
        // Where the body was drawn, by the tick it was drawn for.
        let mut poses: VecDeque<(u32, sim::Px)> = VecDeque::new();
        // Balls in the air: id → (seat, first tick seen, position, velocity).
        let mut flying = std::collections::BTreeMap::new();
        // Balls that crossed the drawn body: (view, id) → (seat, tick).
        let mut crossed = std::collections::BTreeMap::new();
        // Since the last press from rest or release: (at, pressed, sim moved at, and for each
        // view its x, first and last move and longest pause, and its x then).
        type Moves = [(i32, Option<u64>, u64, u64, i32); VIEWS.len()];
        let mut moves: Option<(u64, bool, Option<u64>, Moves)> = None;
        // Since the last turn: (at, 1 or -1, each view's x until it has moved that way).
        type Turn = (u64, i32, [Option<i32>; VIEWS.len()]);
        let mut turning: Option<Turn> = None;
        let mut rng = seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1;
        let end = t + secs * 1_000;
        let (mut next_change, mut last_frame) = (t + 500, t);
        // `uneven`: a 150 ms frame every second, and every tenth of them 400 ms.
        let (mut frame_ms, mut next_long, mut longs) = (17, t + 1_000, 0u32);
        let mut press_frames = 0u32; // since the last press
        // (pressed at, drawn x, sim x) until each has moved.
        let mut press: Option<(u64, Option<i32>, Option<i32>)> = None;
        // Casts of the last two seconds: (tick, caster, from, aim).
        let mut casts = VecDeque::new();
        // Presses so far, where the prediction was before the last one, and why the body stood
        // still on its first frame.
        let (mut presses, mut predicted, mut still) = (0u32, None, None::<&str>);
        while t < end {
            t += 1;
            link.clock.set(t);
            room.pump(base + t);
            let me = |p: &Net| {
                p.sim()?
                    .artificers()
                    .into_iter()
                    .find(|w| w.seat == Some(seat) && w.alive && w.hp > 0)
            };
            // Where it would be without the limit: each view limits it for itself.
            let whole = |p: &Net| p.own_body.whole.filter(|_| p.own_walk().is_some());
            if t >= next_change {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                let resting = humans[1].buttons == 0;
                humans[1].buttons = if resting {
                    let way = if (rng >> 20) & 1 == 0 { LEFT } else { RIGHT };
                    way | if (rng >> 21) & 3 == 0 { HOVER } else { 0 }
                } else if (rng >> 22) & 1 == 0 {
                    0
                } else {
                    (humans[1].buttons & !HOVER) ^ (LEFT | RIGHT)
                };
                if let Some((at, pressed, sim_moved, views)) = moves.take()
                    && let Some(sim_moved) = sim_moved
                {
                    for (v, (x, first, last, pause, x0)) in r.views.iter_mut().zip(views) {
                        match first {
                            Some(first) if pressed => {
                                v.moved.push(first - at);
                                v.pause.push(pause);
                            }
                            // Never moved again: it stood still at once.
                            _ if !pressed && sim_moved < t => {
                                v.stopped.push(last - at);
                                v.glide.push((x - x0).unsigned_abs().into());
                            }
                            _ => {}
                        }
                    }
                }
                let hover = humans[1].buttons & HOVER != 0;
                moves = me(&peers[1])
                    .filter(|w| {
                        let from_rest = resting && w.vx == 0;
                        let release = !resting && humans[1].buttons == 0 && w.vx != 0;
                        w.grounded && !hover && (from_rest || release)
                    })
                    .map(|w| {
                        let at = whole(&peers[1]).unwrap_or(w.pos);
                        let views = VIEWS.map(|(_, most)| {
                            let x = w.pos.x + (at.x - w.pos.x).clamp(-most, most);
                            (x, None, t, 0, x)
                        });
                        (t, resting, None, views)
                    });
                turning = me(&peers[1])
                    .filter(|w| !resting && humans[1].buttons != 0 && w.grounded && w.vx != 0)
                    .map(|w| {
                        let at = whole(&peers[1]).unwrap_or(w.pos);
                        let way = if humans[1].buttons & RIGHT != 0 {
                            1
                        } else {
                            -1
                        };
                        let views = VIEWS
                            .map(|(_, most)| Some(w.pos.x + (at.x - w.pos.x).clamp(-most, most)));
                        (t, way, views)
                    });
                press = me(&peers[1])
                    .filter(|w| resting && w.grounded && w.vx == 0)
                    .map(|w| {
                        let at = whole(&peers[1]).unwrap_or(w.pos);
                        (t, Some(at.x), Some(w.pos.x))
                    });
                presses += u32::from(press.is_some());
                press_frames = 0;
                predicted = peers[1].own_body.predicted().map(|(_, p)| p.x);
                still = None;
                next_change = t + 350 + (rng >> 32) % 600;
            }
            if t < last_frame + frame_ms {
                continue;
            }
            // The page hands over at most 100 ms a frame.
            let dt = (t - last_frame).min(100) as u32;
            frame_ms = 17;
            if uneven && t >= next_long {
                longs += 1;
                frame_ms = if longs % 10 == 0 { 400 } else { 150 };
                next_long = t + 1_000;
            }
            last_frame = t;
            press_frames += 1;
            let tick_before = peers[1].sim().map_or(0, Sim::tick_count);
            for (peer, human) in peers.iter_mut().zip(&mut humans) {
                peer.step(dt, human);
            }
            peers[0].records.clear();
            let records = std::mem::take(&mut peers[1].records);
            let mine = peers[1].sim().and_then(|s| {
                let all = s.artificers();
                Some((
                    all.iter().find(|w| w.seat == Some(seat))?.id,
                    s.tick_count(),
                ))
            });
            for (n, (_, events)) in records.iter().rev().enumerate() {
                for e in events {
                    if let (
                        Some((id, tick)),
                        &SimEvent::Damage {
                            artificer,
                            amount,
                            by,
                            ..
                        },
                    ) = (mine, e)
                        && artificer == id
                    {
                        r.damage.push((tick - n as u32, amount, by.map(|s| s.0)));
                    }
                }
            }
            let Some(w) = me(&peers[1]) else {
                press = None;
                continue;
            };
            let shown = whole(&peers[1]).unwrap_or(w.pos);
            // A shot that would hit now: through a random point of the sim's body, at a random
            // angle. Does it touch the body on screen?
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let turn = (rng >> 40) as f64 / f64::from(1u32 << 24) * std::f64::consts::TAU;
            let (dx, dy) = ((turn.cos() * 80.0) as i32, (turn.sin() * 80.0) as i32);
            let (x, y) = (
                w.pos.x - 4 + (rng & 7) as i32,
                w.pos.y - 7 + ((rng >> 8) % 14) as i32,
            );
            let (from, to) = (
                sim::Px {
                    x: x - dx,
                    y: y - dy,
                },
                sim::Px {
                    x: x + dx,
                    y: y + dy,
                },
            );
            if peers[1].own_body.tally.ahead == 0 && predict {
                // An empty plan still predicts: the clock thinks the sim is already up to date.
                let lost = peers[1].own_body.predicted().is_none();
                r.unpredicted += u32::from(lost);
                r.empty += u32::from(!lost);
                r.gaps.push((t + secs * 1_000 - end, lost));
            }
            let walking = w.vx != 0;
            let off = (shown.x - w.pos.x, shown.y - w.pos.y);
            if walking {
                r.lead.push(off.0.abs().max(off.1.abs()) as u64);
            }
            let sim = peers[1].sim().unwrap();
            let (now, ran) = (sim.tick_count(), sim.tick_count() - tick_before);
            let ahead = peers[1].own_body.tally.ahead;
            poses.push_back((now + ahead, shown));
            while poses.len() > 1 && poses[1].0 <= now {
                poses.pop_front();
            }
            // What the screen showed of this tick when Balls were drawn there too.
            let then = poses.front().filter(|p| p.0 <= now).map_or(shown, |p| p.1);
            let on_screen = peers[1].own_walk().map_or(w.pos, |(_, w)| w.pos);
            let views = std::array::from_fn::<_, { VIEWS.len() }, _>(|i| {
                if i == AHEAD {
                    return then;
                }
                // The start of a jump is softer than the limit alone.
                if i == 0 {
                    return on_screen;
                }
                let most = VIEWS[i].1;
                sim::Px {
                    x: w.pos.x + off.0.clamp(-most, most),
                    y: w.pos.y + off.1.clamp(-most, most),
                }
            });
            let near = |a: i32, b: i32| (a - b).abs() <= predict::LEAD_PX;
            assert!(near(on_screen.x, w.pos.x) && near(on_screen.y, w.pos.y));
            for (v, body) in r.views.iter_mut().zip(views) {
                let shift = |p: sim::Px| sim::Px {
                    x: p.x + body.x - w.pos.x,
                    y: p.y + body.y - w.pos.y,
                };
                let missed = body_gap(body, from, to) > 2;
                let ghost = body_gap(w.pos, shift(from), shift(to)) > 2;
                for (count, i) in [(true, 0), (walking, 1)] {
                    v.missed[i].0 += u32::from(count);
                    v.missed[i].1 += u32::from(count && missed);
                    v.ghosts[i].0 += u32::from(count);
                    v.ghosts[i].1 += u32::from(count && ghost);
                }
            }
            if let Some((at, way, all)) = turning.as_mut() {
                for (i, was) in all.iter_mut().enumerate() {
                    let x = if i == AHEAD { shown.x } else { views[i].x };
                    if let Some(from) = *was {
                        if (x - from) * *way > 0 {
                            r.views[i].turned.push(t - *at);
                            *was = None;
                        } else {
                            *was = Some(x);
                        }
                    }
                }
            }
            if let Some((_, pressed, sim_moved, all)) = moves.as_mut() {
                if sim_moved.is_none() && if *pressed { w.vx != 0 } else { w.vx == 0 } {
                    *sim_moved = Some(t);
                }
                for (i, m) in all.iter_mut().enumerate() {
                    // Drawn now, not `then`: the last view draws the body as the first does.
                    let x = if i == AHEAD { shown.x } else { views[i].x };
                    // Once the sim's body walks too, nothing holds the drawn one back.
                    let holding = sim_moved.is_none_or(|at| t <= at + 100);
                    if x != m.0 {
                        if m.1.is_some() && holding {
                            m.3 = m.3.max(t - m.2);
                        }
                        m.0 = x;
                        m.1 = m.1.or(Some(t));
                        m.2 = t;
                    }
                }
            }
            let owners = sim.artificers();
            let bodies = sim.bodies();
            for b in &bodies {
                let seat_of = owners.iter().find(|a| a.id == b.owner).and_then(|a| a.seat);
                let (_, _, was, _) =
                    *flying
                        .entry(b.id)
                        .or_insert((seat_of, now, b.pos, (b.vx, b.vy)));
                if was != b.pos && seat_of.is_some_and(|s| s != seat) {
                    for (i, body) in views.into_iter().enumerate() {
                        if body_gap(body, was, b.pos) == 0 {
                            crossed.entry((i, b.id)).or_insert((seat_of, now));
                        }
                    }
                }
            }
            if let Some((at, d, s)) = press.as_mut() {
                if d.is_some_and(|x| x != shown.x) {
                    r.drawn_ms.push(t - *at);
                    r.drawn_frames.push(u64::from(press_frames));
                    if let Some(why) = still {
                        let slow = r.slow.entry(why.to_owned()).or_default();
                        slow.0 += 1;
                        slow.1 += u32::from(presses <= 3);
                    }
                    *d = None;
                }
                if d.is_some() && still.is_none() {
                    let now = peers[1].own_body.predicted().map(|(_, p)| p.x);
                    still = Some(if now.is_none() {
                        "no prediction"
                    } else if peers[1].own_input.planned() != Some(humans[1].buttons) {
                        "press not in the plan"
                    } else if now == predicted && humans[1].buttons & HOVER != 0 {
                        "planned with a hover, but the predicted body did not move yet"
                    } else if now == predicted {
                        "planned, but the predicted body did not move"
                    } else {
                        "moved, but a slide hid it"
                    });
                }
                if s.is_some_and(|x| x != w.pos.x) {
                    r.sim_ms.push(t - *at);
                    *s = None;
                }
            }
            for (_, events) in &records {
                for e in events {
                    if let SimEvent::Cast { artificer, aim, .. } = *e
                        && let Some(from) = sim.artificers().iter().find(|a| a.id == artificer)
                    {
                        casts.push_back((now, artificer, from.pos, aim));
                    }
                }
            }
            casts.retain(|c| c.0 + 120 >= now);
            for (_, events) in &records {
                for e in events {
                    let SimEvent::Damage {
                        artificer,
                        at,
                        cause,
                        by: Some(by),
                        ..
                    } = *e
                    else {
                        continue;
                    };
                    if artificer != w.id || by == seat {
                        continue;
                    }
                    // A Ball seen in the air: where its last step passed the body, and its age.
                    let ball = flying
                        .values()
                        .filter(|b| b.0 == Some(by) && cause == sim::DamageCause::Hit)
                        .map(|&(_, first, from, (vx, vy))| {
                            let ran = ran as i32; // a frame's ticks
                            let to = sim::Px {
                                x: from.x + vx * ran / sim::FX_ONE,
                                y: from.y + vy * ran / sim::FX_ONE,
                            };
                            (body_gap(at, from, to), from, to, now - first)
                        })
                        .min_by_key(|b| b.0)
                        .filter(|b| b.0 <= 6);
                    let flown = ball.is_some_and(|b| b.3 >= ahead);
                    // The shot's nearest path this frame and how far it reaches from it.
                    let shot = match cause {
                        sim::DamageCause::Hit if ball.is_some() => ball.map(|b| (b.0, b.1, b.2)),
                        sim::DamageCause::Hit => sim
                            .recent_ball_traces()
                            .filter(|s| u32::from(s.age) < ran)
                            .map(|s| (body_gap(at, s.from, s.to), s.from, s.to))
                            .min_by_key(|s| s.0)
                            .filter(|s| s.0 <= 12)
                            // A Line, stream or Brush leaves no trace: its path is the straight
                            // line of the newest cast by that player that passes the body.
                            .or_else(|| {
                                casts.iter().rev().find_map(|&(_, id, from, aim)| {
                                    let owner = owners.iter().find(|a| a.id == id)?;
                                    let turn = f64::from(aim) / 65_536.0 * std::f64::consts::TAU;
                                    let to = sim::Px {
                                        x: from.x + (turn.cos() * 400.0) as i32,
                                        y: from.y - (turn.sin() * 400.0) as i32,
                                    };
                                    let gap = body_gap(at, from, to);
                                    (owner.seat == Some(by) && gap <= 6).then_some((gap, from, to))
                                })
                            }),
                        sim::DamageCause::Blast => events
                            .iter()
                            .filter_map(|e| match *e {
                                SimEvent::Explosion { at: c, radius } => {
                                    let gap = body_gap(at, c, c);
                                    Some((gap.max(u64::from(radius)), c, c))
                                }
                                _ => None,
                            })
                            .filter(|s| body_gap(at, s.1, s.1) <= s.0)
                            .min_by_key(|s| body_gap(at, s.1, s.1)),
                        _ => continue,
                    };
                    let Some((reach, from, to)) = shot else {
                        r.unmeasured += 1;
                        continue;
                    };
                    r.hits += 1;
                    r.flown += u32::from(flown);
                    for (i, v) in r.views.iter_mut().enumerate() {
                        // A shot younger than the lead first shows where it already is.
                        let body = if i == AHEAD && !flown {
                            shown
                        } else {
                            views[i]
                        };
                        let gap = body_gap(body, from, to);
                        if gap > reach {
                            v.clear.push(gap - reach);
                        }
                    }
                }
            }
            flying.retain(|id, _| bodies.iter().any(|b| b.id == *id));
            for b in &bodies {
                if let Some(f) = flying.get_mut(&b.id) {
                    (f.2, f.3) = (b.pos, (b.vx, b.vy));
                }
            }
        }
        for ((i, _), (by, tick)) in crossed {
            // Harm by its caster within half a second counts as the Ball's.
            let harm = r.damage.iter().any(|&(at, _, from)| {
                from == by.map(|s| s.0) && (tick.saturating_sub(4)..=tick + 30).contains(&at)
            });
            let c = &mut r.views[i].crossed;
            c.0 += 1;
            c.1 += u32::from(!harm);
        }
        r.tally = peers[1].own_body.tally;
        r
    }

    impl OwnResult {
        fn save(&self) -> serde_json::Value {
            let t = |c: predict::Corrections| [c.count, c.over_4px, c.max_px];
            let views: Vec<_> = self
                .views
                .iter()
                .map(|v| {
                    serde_json::json!([
                        v.clear, v.missed, v.ghosts, v.crossed, v.moved, v.pause, v.stopped,
                        v.glide, v.turned
                    ])
                })
                .collect();
            serde_json::json!([
                self.drawn_ms,
                self.sim_ms,
                [self.hits, self.flown, self.unmeasured],
                self.damage,
                self.lead,
                [self.unpredicted, self.empty],
                self.gaps,
                views,
                self.slow,
                self.secs,
                [t(self.tally.own_timing), t(self.tally.outside)]
            ])
        }

        fn load(v: serde_json::Value) -> Option<Self> {
            use serde_json::from_value as get;
            let mut v = get::<Vec<serde_json::Value>>(v).ok()?.into_iter();
            let mut next = || v.next();
            let (drawn_ms, sim_ms) = (get(next()?).ok()?, get(next()?).ok()?);
            let [hits, flown, unmeasured] = get(next()?).ok()?;
            let (damage, lead) = (get(next()?).ok()?, get(next()?).ok()?);
            let [unpredicted, empty] = get(next()?).ok()?;
            let gaps = get(next()?).ok()?;
            let views = get::<Vec<_>>(next()?)
                .ok()?
                .into_iter()
                .map(|v| {
                    let (clear, missed, ghosts, crossed, moved, pause, stopped, glide, turned) =
                        get(v).ok()?;
                    Some(OwnView {
                        clear,
                        missed,
                        ghosts,
                        crossed,
                        moved,
                        pause,
                        stopped,
                        glide,
                        turned,
                    })
                })
                .collect::<Option<Vec<_>>>()?
                .try_into()
                .ok()?;
            let (slow, secs) = (get(next()?).ok()?, get(next()?).ok()?);
            let [own_timing, outside] =
                get::<[[u32; 3]; 2]>(next()?)
                    .ok()?
                    .map(|[count, over_4px, max_px]| predict::Corrections {
                        count,
                        over_4px,
                        max_px,
                    });
            let tally = predict::Tally {
                ahead: 0,
                own_timing,
                outside,
            };
            Some(Self {
                drawn_frames: Vec::new(),
                drawn_ms,
                sim_ms,
                hits,
                flown,
                unmeasured,
                damage,
                lead,
                unpredicted,
                empty,
                gaps,
                views,
                slow,
                secs,
                tally,
            })
        }
    }

    fn own_report(label: &str, r: &OwnResult) {
        let per_10s = |n: u32| f64::from(n) * 10.0 / r.secs as f64;
        let (own, out) = (r.tally.own_timing, r.tally.outside);
        eprintln!(
            "OWN {label}: press → drawn p50 {} p95 {} ms, → sim p50 {} p95 {} ms ({} presses); \
             corrections per 10 s: own timing {:.2} ({:.2} over 4 px, max {}), outside {:.2} \
             ({:.2} over 4 px, max {}); hits {} ({} by a Ball in the air for the whole lead, \
             +{} without a path); all damage {}",
            pct(&r.drawn_ms, 0.5),
            pct(&r.drawn_ms, 0.95),
            pct(&r.sim_ms, 0.5),
            pct(&r.sim_ms, 0.95),
            r.drawn_ms.len(),
            per_10s(own.count),
            per_10s(own.over_4px),
            own.max_px,
            per_10s(out.count),
            per_10s(out.over_4px),
            out.max_px,
            r.hits,
            r.flown,
            r.unmeasured,
            r.damage.len(),
        );
        eprintln!(
            "  frames without a prediction {}, no ticks ahead {}; walking, drawn body ahead of the sim's by p50 {} p95 {} px",
            r.unpredicted,
            r.empty,
            pct(&r.lead, 0.5),
            pct(&r.lead, 0.95),
        );
        for ((name, _), v) in VIEWS.iter().zip(&r.views) {
            let share = |(shots, n): (u32, u32)| {
                format!("{:.1}%", f64::from(n) * 100.0 / f64::from(shots.max(1)))
            };
            eprintln!(
                "  {name}: hit but over 2 px clear: random {} (walking {}), real {} of {}, any gap \
                 {}; crossed it but missed: random {} (walking {}), Balls {} of {}; press → moves \
                 p50 {} p95 {}, then pauses p50 {} p95 {}, release → stands p50 {} p95 {} ms after \
                 {:.1} px, turn → moves back p50 {} p95 {} ms ({}, {}, {})",
                share(v.missed[0]),
                share(v.missed[1]),
                v.clear.iter().filter(|&&px| px > 2).count(),
                r.hits,
                v.clear.len(),
                share(v.ghosts[0]),
                share(v.ghosts[1]),
                v.crossed.1,
                v.crossed.0,
                pct(&v.moved, 0.5),
                pct(&v.moved, 0.95),
                pct(&v.pause, 0.5),
                pct(&v.pause, 0.95),
                pct(&v.stopped, 0.5),
                pct(&v.stopped, 0.95),
                v.glide.iter().sum::<u64>() as f64 / v.glide.len().max(1) as f64,
                pct(&v.turned, 0.5),
                pct(&v.turned, 0.95),
                v.moved.len(),
                v.stopped.len(),
                v.turned.len(),
            );
        }
        for (why, (all, early)) in &r.slow {
            eprintln!(
                "  answered after the first frame: {all} ({early} in the first three): {why}"
            );
        }
    }

    /// Felt delay, corrections and near misses that hit, against RTT and loss, with three
    /// Tactical bots shooting: `OWN_SEEDS` (default 4) runs of `OWN_SECS` (default 60) a row.
    /// The sim's own body is what the player sees with prediction off, so each hit is judged
    /// both ways in the same run.
    ///
    /// The clock is emulated, so a busy machine only makes this slower. That is checked: the
    /// first run of every row is made twice, and the limit is no difference in any number. With `OWN_OUT`, a directory, every
    /// finished run is kept there and not made again. `OWN_UNEVEN=1` adds the long frames of
    /// `live_trial_own_body_holds_through_uneven_frames` (use another `OWN_OUT`).
    #[test]
    #[ignore = "measurement: run by hand with --run-ignored only --no-capture"]
    fn netem_own_matrix() {
        let env = |k: &str, d: u64| {
            std::env::var(k)
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(d)
        };
        let (secs, seeds, jobs) = (
            env("OWN_SECS", 60),
            env("OWN_SEEDS", 4),
            env("NETEM_JOBS", 3),
        );
        let uneven = env("OWN_UNEVEN", 0) != 0;
        let mut runs = Vec::new();
        for bots in [0, 3] {
            for rtt_ms in [40, 100] {
                for loss_ppm in [0, 10_000, 25_000] {
                    // Few hits in a match: twice the matches with bots.
                    let seeds = if bots > 0 { 2 * seeds } else { seeds };
                    runs.extend((0..seeds).map(|k| (bots, rtt_ms, loss_ppm, 7 + 1_000 * k)));
                }
            }
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let rows = std::sync::Mutex::new(std::collections::BTreeMap::new());
        let dir = std::env::var_os("OWN_OUT").map(std::path::PathBuf::from);
        let kept_or_made = |(bots, rtt, loss, seed)| {
            let name = format!("{bots}-{rtt}-{loss}-{seed}-{secs}.json");
            let file = dir.as_ref().map(|d| d.join(name));
            let kept = file.as_ref().and_then(|f| std::fs::read(f).ok());
            if let Some(r) = kept
                .and_then(|b| serde_json::from_slice(&b).ok())
                .and_then(OwnResult::load)
            {
                return r;
            }
            let began = Instant::now();
            let r = own_run(rtt, loss, secs, seed, bots, true, uneven);
            if bots > 0 {
                let off = own_run(rtt, loss, secs, seed, bots, false, uneven);
                assert_eq!(r.damage, off.damage, "the same hits either way");
            }
            if seed == 7 {
                let again = own_run(rtt, loss, secs, seed, bots, true, uneven);
                assert!(r.save() == again.save(), "{bots} {rtt} {loss}: not steady");
            }
            if let Some(f) = file {
                // Whole or not at all: an interrupted write must not count as a run.
                let part = f.with_extension("part");
                std::fs::write(&part, r.save().to_string()).unwrap();
                std::fs::rename(part, f).unwrap();
            }
            eprintln!(
                "{bots} bots {rtt} ms {loss} ppm seed {seed}: {:?}",
                began.elapsed()
            );
            r
        };
        std::thread::scope(|s| {
            for _ in 0..jobs {
                s.spawn(|| {
                    loop {
                        let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(&run) = runs.get(n) else {
                            break;
                        };
                        let (bots, rtt, loss, _) = run;
                        let r = kept_or_made(run);
                        let mut rows = rows.lock().unwrap();
                        let row: &mut OwnResult = rows.entry((bots, rtt, loss)).or_default();
                        row.drawn_ms.extend(r.drawn_ms);
                        row.sim_ms.extend(r.sim_ms);
                        row.hits += r.hits;
                        row.flown += r.flown;
                        row.damage.extend(r.damage);
                        row.unmeasured += r.unmeasured;
                        row.secs += r.secs;
                        row.unpredicted += r.unpredicted;
                        row.empty += r.empty;
                        row.lead.extend(r.lead);
                        for (all, one) in row.views.iter_mut().zip(r.views) {
                            all.clear.extend(one.clear);
                            all.moved.extend(one.moved);
                            all.pause.extend(one.pause);
                            all.stopped.extend(one.stopped);
                            all.glide.extend(one.glide);
                            all.turned.extend(one.turned);
                            let counts = all.missed.iter_mut().chain(&mut all.ghosts);
                            for (a, b) in counts.chain([&mut all.crossed]).zip(
                                one.missed
                                    .into_iter()
                                    .chain(one.ghosts)
                                    .chain([one.crossed]),
                            ) {
                                *a = (a.0 + b.0, a.1 + b.1);
                            }
                        }
                        for (why, (all, early)) in r.slow {
                            let slow = row.slow.entry(why).or_default();
                            slow.0 += all;
                            slow.1 += early;
                        }
                        for (all, one) in [
                            (&mut row.tally.own_timing, r.tally.own_timing),
                            (&mut row.tally.outside, r.tally.outside),
                        ] {
                            all.count += one.count;
                            all.over_4px += one.over_4px;
                            all.max_px = all.max_px.max(one.max_px);
                        }
                    }
                });
            }
        });
        for ((bots, rtt, loss), r) in rows.into_inner().unwrap() {
            let label = format!("{bots} bots, RTT {rtt} ms, loss {:.1}%", loss as f64 / 1e4);
            own_report(&label, &r);
        }
    }

    /// While the player walks and hovers, the aim guide starts inside the body on screen, and a
    /// level Ball lands where the guide showed it.
    #[test]
    fn live_trial_aim_guide_starts_at_the_predicted_body() {
        use sim::buttons::{HOVER, LEFT, RIGHT};
        for rtt_ms in [40, 100] {
            let NetemRoom {
                link,
                mut room,
                mut peers,
                base,
                mut t,
                ..
            } = netem_room(2, rtt_ms, 0, 5, Recovery::Tcp, None, 7, Some(5_000));
            let seat = peers[1].local_human_seat().unwrap();
            let mut humans = [HumanFrame::default(), HumanFrame::default()];
            let guide = |p: &Net, slot, aim, from| {
                let (sim, mut shot) = (p.sim()?, sim::ShotPreview::default());
                let me = sim
                    .artificers()
                    .into_iter()
                    .find(|w| w.seat == Some(seat))?;
                sim.preview_guide_from(me.id, slot, aim, 100, 600, from, &mut shot)
                    .ok()?;
                Some(shot)
            };
            // Every spell in the book that flies to its landing.
            let slots: Vec<u8> = (0..sim::SLOTS as u8)
                .filter(|&slot| {
                    guide(&peers[1], slot, 0, None)
                        .is_some_and(|s| !s.instant && s.impact.is_some())
                })
                .collect();
            assert!(!slots.is_empty(), "a Ball in the starter book");
            let (mut slot, mut tries) = (slots[0], 0);
            let (start, mut next_frame) = (t, t);
            let (mut lead, mut slid, mut dots) = (Vec::new(), Vec::new(), 0u32);
            let (mut same, mut step, mut old_step) = (0u32, 0, 0);
            // Guides from the pose, from one at most 6 and 4 px from the room's body and from that
            // body (0). The truth is the guide from where the room has the body on the tick the
            // cast starts: real casts land where that one says.
            const LEADS: [i32; 4] = [i32::MAX, 6, 4, 0];
            struct Probe {
                tick: u32,
                slot: u8,
                aim: u16,
                guided: [Option<sim::Px>; LEADS.len()],
            }
            let mut probes: std::collections::VecDeque<Probe> = Default::default();
            let mut missed: [Vec<u64>; LEADS.len()] = Default::default();
            let far = |a: sim::Px, b: sim::Px| (a.x - b.x).abs().max((a.y - b.y).abs()) as u64;
            // A shot that comes back at its walking caster lands wherever they are by then, which
            // no guide knows.
            let wall = |shot: Option<sim::ShotPreview>| {
                let i = shot?.impact?;
                matches!(i.hit, sim::PreviewHit::Terrain(_)).then_some(i.at)
            };
            #[derive(Default)]
            struct Flight {
                guided: Option<sim::Px>,
                /// The guide from where the shot really started, on the frame it did.
                exact: Option<sim::Px>,
                shots: Vec<sim::BodyId>,
                landed: Vec<sim::Px>,
                pose: sim::Px,
                launch: Option<sim::Pose>,
                began: Option<sim::Px>,
            }
            let mut flight: Option<Flight> = None;
            let (mut casts, mut started): (Vec<u64>, Vec<u64>) = Default::default();
            for frame in 0u32..7_200 {
                while t < next_frame {
                    t += 1;
                    link.clock.set(t);
                    room.pump(base + t);
                }
                next_frame = t + 17;
                // Two seconds each way, hovering for part of it.
                let way = if frame % 240 < 120 { RIGHT } else { LEFT };
                let hover =
                    (60..90).contains(&(frame % 240)) || (150..165).contains(&(frame % 240));
                humans[1].buttons = way | if hover { HOVER } else { 0 };
                humans[1].aim = if way == RIGHT { 0 } else { 32_768 };
                let me = peers[1]
                    .sim()
                    .and_then(|s| s.artificers().into_iter().find(|w| w.seat == Some(seat)));
                if let Some(w) = me.filter(|w| w.alive && t > start + 1_000) {
                    let launch = peers[1].own_launch(w.id).expect("a predicted pose");
                    let pose = launch.at;
                    let moving = |at| sim::Pose { at, ..launch };
                    let real = sim::Pose {
                        at: w.pos,
                        vx: w.vx,
                        vy: w.vy,
                    };
                    let drawn = peers[1].own_body.whole.unwrap();
                    lead.push((pose.x - w.pos.x).unsigned_abs().into());
                    // The first dot keeps the place by the predicted body that it has by the
                    // room's without a pose, unless a wall cuts one of the two first steps short.
                    let first = |from: Option<sim::Pose>, body: sim::Px| {
                        let shot = guide(&peers[1], slot, humans[1].aim, from)?;
                        let dot = shot.path.first().filter(|_| shot.path.len() > 2)?;
                        Some((dot.x - body.x, dot.y - body.y))
                    };
                    if let (Some(a), Some(b)) =
                        (first(Some(launch), pose), first(Some(moving(w.pos)), w.pos))
                    {
                        dots += 1;
                        same += u32::from(a == b);
                        step = step.max(a.0.abs()).max(a.1.abs());
                        let old = (w.pos.x + b.0 - pose.x).abs();
                        old_step = old_step.max(old);
                    }
                    // The slide may still be hiding a correction.
                    slid.push(body_gap(drawn, pose, pose));
                    let tick = peers[1].sim().unwrap().tick_count();
                    while probes.front().is_some_and(|p| p.tick <= tick) {
                        let p = probes.pop_front().unwrap();
                        let truth = wall(guide(&peers[1], p.slot, p.aim, Some(real)));
                        if let (Some(at), true) = (truth, p.guided.iter().all(Option::is_some)) {
                            for (all, g) in missed.iter_mut().zip(p.guided.into_iter().flatten()) {
                                all.push(far(g, at));
                            }
                        }
                    }
                    if frame % 6 == 0 {
                        // Every spell in turn, all the way round.
                        let n = frame / 6;
                        let slot = slots[n as usize % slots.len()];
                        let aim = (n * 2_521 % 65_536) as u16;
                        let guided = LEADS.map(|most| {
                            let at = sim::Px {
                                x: w.pos.x + (pose.x - w.pos.x).clamp(-most, most),
                                y: w.pos.y + (pose.y - w.pos.y).clamp(-most, most),
                            };
                            guide(&peers[1], slot, aim, Some(moving(at)))
                                .and_then(|s| Some(s.impact?.at))
                        });
                        // The room moves the body once more before it casts.
                        let tick = tick + peers[1].own_body.tally.ahead + 1;
                        probes.push_back(Probe {
                            tick,
                            slot,
                            aim,
                            guided,
                        });
                    }
                    if frame % 240 == 45 || frame % 240 == 200 {
                        slot = slots[tries % slots.len()];
                        tries += 1;
                        // The last one has landed: a spell that splits as it bounces lands more
                        // than once, and the guide draws one of its branches.
                        if let Some(f) = flight.take()
                            && let (Some(exact), Some(began)) = (f.exact, f.began)
                        {
                            let at = f.landed.into_iter().min_by_key(|&at| far(at, exact));
                            if let (Some(at), Some(guided)) = (at, f.guided) {
                                started.push(far(f.pose, began));
                                casts.push(far(guided, at));
                            }
                        }
                        flight = Some(Flight {
                            guided: guide(&peers[1], slot, humans[1].aim, Some(launch))
                                .and_then(|s| Some(s.impact?.at)),
                            pose,
                            launch: Some(launch),
                            ..Flight::default()
                        });
                        peers[1].m.as_mut().unwrap().pending = Some(Act::Cast { slot, power: 100 });
                    }
                }
                for (peer, human) in peers.iter_mut().zip(&mut humans) {
                    peer.step(17, human);
                }
                peers[0].records.clear();
                let records = std::mem::take(&mut peers[1].records);
                // Nobody else casts in this match.
                for e in records.iter().flat_map(|(_, events)| events) {
                    let Some(f) = flight.as_mut() else {
                        break;
                    };
                    match *e {
                        SimEvent::BodySpawned { body, at } => {
                            f.shots.push(body);
                            if f.began.is_none() {
                                f.began = Some(at);
                                // Walking at a steady speed on the cast's tick.
                                let from = f.launch.map(|p| sim::Pose { at, ..p });
                                f.exact = wall(guide(&peers[1], slot, humans[1].aim, from));
                            }
                        }
                        SimEvent::Impact { body, at, .. } if f.shots.contains(&body) => {
                            f.landed.push(at);
                        }
                        _ => {}
                    }
                }
            }
            let mean = |v: &[u64]| v.iter().sum::<u64>() as f64 / v.len() as f64;
            eprintln!(
                "GUIDE RTT {rtt_ms} ms, slots {slots:?}: body ahead p50 {} p95 {} px; {} casts",
                pct(&lead, 0.5),
                pct(&lead, 0.95),
                casts.len(),
            );
            eprintln!(
                "  casts started p50 {} p95 {} px from the pose; each guide's miss {casts:?}",
                pct(&started, 0.5),
                pct(&started, 0.95),
            );
            for (most, off) in LEADS.iter().zip(&missed) {
                eprintln!(
                    "  lead up to {most} px: {} guides off by {:.1} px on average, {:.0} % by over 8, \
                     p50 {} p95 {}",
                    off.len(),
                    mean(off),
                    100.0 * off.iter().filter(|&&d| d > 8).count() as f64 / off.len() as f64,
                    pct(off, 0.5),
                    pct(off, 0.95)
                );
            }
            eprintln!(
                "  first dot at most {step} px from the predicted body, {old_step} px without the \
                 pose; the same offset as today's in {same} of {dots} frames"
            );
            assert!(dots > 1_000, "first dots compared: {dots}");
            assert!(same * 100 >= dots * 90, "{same} of {dots}");
            // The dot is where the Ball is after one tick: 8.5 px, or 10.2 for a Thunderhead with a level
            // of Range, plus the pixel its caster runs.
            assert!(step <= 11 && old_step > step, "{step} {old_step}");
            // A knockback slides the body for a moment; the guide does not wait for it.
            assert_eq!(pct(&slid, 0.95), 0, "the pose is inside the body on screen");
            let [on, .., off] = &missed;
            assert!(casts.len() >= 8, "casts that landed: {}", casts.len());
            assert!(pct(&casts, 0.5) <= 1, "{casts:?}");
            assert!(on.len() > 200, "guides compared: {}", on.len());
            // Many shots meet the same wall either way, so compare means, not medians.
            assert!(2.0 * mean(on) < mean(off), "{} {}", mean(on), mean(off));
        }
    }

    /// Six short jumps from rest over an emulated link: what the picture shows in each 17 ms
    /// frame from the press on, how far the body has risen in it, as (drawn, without the 6 px
    /// limit, in the room), and how often the room saw the body leave the ground.
    /// `uneven`: frames of 17 to 100 ms.
    fn jump_frames(
        rtt_ms: u64,
        jitter_ms: u64,
        loss_ppm: u64,
        uneven: bool,
        seed: u64,
    ) -> (Vec<Vec<[i32; 3]>>, u32) {
        let NetemRoom {
            link,
            mut room,
            mut peers,
            base,
            mut t,
            ..
        } = netem_room(
            2,
            rtt_ms,
            loss_ppm,
            jitter_ms,
            Recovery::Tcp,
            None,
            seed,
            Some(5_000),
        );
        let seat = peers[1].local_human_seat().unwrap();
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        let mut frame_ms = [17, 17, 50, 17, 33, 17, 17, 100, 17, 25].iter().cycle();
        let (mut last_frame, mut next_frame) = (t, t + 17);
        let (from, mut jumps, mut left, mut grounded) = (t + 2_000, Vec::new(), 0, true);
        while t + 1 < from + 6 * 1_500 {
            t += 1;
            link.clock.set(t);
            room.pump(base + t);
            if t < next_frame {
                continue;
            }
            let dt = (t - last_frame) as u32; // at most 100
            last_frame = t;
            next_frame = t + if uneven {
                *frame_ms.next().unwrap()
            } else {
                17
            };
            // Pressed for 100 ms, once every 1.5 s.
            let at = t.checked_sub(from).map(|ms| ms % 1_500);
            let down = at.is_some_and(|ms| ms < 100);
            let was = humans[1].buttons != 0;
            humans[1].buttons = if down { sim::buttons::HOVER } else { 0 };
            for (peer, human) in peers.iter_mut().zip(&mut humans) {
                peer.step(dt, human);
                peer.records.clear();
            }
            let me = peers[1].sim().unwrap().artificers();
            let me = *me.iter().find(|w| w.seat == Some(seat)).unwrap();
            left += u32::from(grounded && !me.grounded && t > from);
            grounded = me.grounded;
            if down && !was {
                jumps.push((me.pos.y, Vec::new()));
            }
            if let Some((y, frames)) = jumps.last_mut() {
                let drawn = peers[1].own_walk().map_or(me.pos, |(_, w)| w.pos);
                let whole = peers[1].own_body.whole.unwrap_or(me.pos);
                frames.push([drawn, whole, me.pos].map(|p| *y - p.y));
            }
        }
        (jumps.into_iter().map(|j| j.1).collect(), left)
    }

    /// A jump starts in the frame after the press at any round trip, and none is lost or
    /// played twice.
    #[test]
    fn live_trial_a_jump_starts_at_once_and_lands_once() {
        for (rtt_ms, jitter, loss, uneven) in [
            (0, 5, 0, false),
            (40, 5, 0, false),
            (100, 5, 0, false),
            (0, 5, 0, true),
            (40, 5, 0, true),
            (100, 5, 0, true),
            (100, 60, 0, false),
            (100, 5, 20_000, false),
        ] {
            let what =
                format!("{rtt_ms} ms, jitter {jitter}, loss {loss} ppm, uneven frames {uneven}");
            let (jumps, left) = jump_frames(rtt_ms, jitter, loss, uneven, 5);
            println!("JUMP {what}");
            for (name, i) in [("drawn", 0), ("no limit", 1), ("room", 2)] {
                let rise: Vec<_> = jumps[1].iter().take(26).map(|f| f[i]).collect();
                println!("JUMP   {name:8} {rise:?}");
            }
            assert_eq!((jumps.len(), left), (6, 6), "{what}");
            let mut hangs = Vec::new();
            for (n, frames) in jumps.iter().enumerate() {
                let first = frames.iter().position(|f| f[0] > 0).unwrap();
                assert!(first <= 1, "{what}, jump {n}: first moved in frame {first}");
                let top = frames.iter().map(|f| f[0]).max().unwrap();
                assert!((30..=37).contains(&top), "{what}, jump {n}: rose {top} px");
                let (mut run, mut most) = (0, 0);
                let up = frames.iter().take_while(|f| f[0] < 30).map(|f| f[0]);
                for (a, b) in up.clone().zip(up.skip(1)) {
                    assert!(b >= a, "{what}, jump {n}: a step back from {a} to {b} px");
                    run = if a == b { run + 1 } else { 0 };
                    most = most.max(run);
                }
                assert!(
                    frames
                        .iter()
                        .all(|f| (f[0] - f[2]).abs() <= predict::LEAD_PX)
                );
                hangs.push(most);
            }
            println!("JUMP   frames without a move on the way up, per jump: {hangs:?}");
            if jitter + loss < 10 && !uneven {
                assert!(hangs.iter().all(|&n| n <= 3), "{what}: hangs {hangs:?}");
            }
        }
    }

    /// The local player's body answers a press in the next frame at any round trip, and one's
    /// own timing rarely moves it.
    #[test]
    fn live_trial_own_body_answers_in_one_frame() {
        for rtt_ms in [40, 100] {
            let r = own_run(rtt_ms, 0, 30, 7, 0, true, false);
            own_report(&format!("RTT {rtt_ms} ms"), &r);
            assert!(r.drawn_ms.len() >= 10, "presses: {}", r.drawn_ms.len());
            // One 17 ms frame to sample the press and draw it, one more to cross a pixel.
            let worst = pct(&r.drawn_ms, 0.95);
            assert!(worst <= 34, "RTT {rtt_ms} ms: moved after {worst} ms");
            // The client drops played bundles from its log every 256: read before that.
            assert_eq!(r.unpredicted, 0, "frames without a prediction");
            assert!(
                pct(&r.sim_ms, 0.5) >= rtt_ms,
                "the sim still waits for the room"
            );
            eprintln!("  frames without a tick predicted (ms, lost): {:?}", r.gaps);
            assert!(
                r.tally.own_timing.over_4px <= 3,
                "RTT {rtt_ms} ms, 30 s: {:?}",
                r.tally
            );
        }
    }

    /// Prediction changes only the picture: with the same controls, the same hits land on the
    /// same ticks for the same damage.
    #[test]
    fn live_trial_drawing_ahead_changes_no_hit() {
        let compared: usize = std::thread::scope(|s| {
            let runs = [7, 1_007].map(|seed| {
                s.spawn(move || {
                    let hits =
                        [true, false].map(|on| own_run(100, 0, 40, seed, 3, on, false).damage);
                    assert_eq!(hits[0], hits[1], "seed {seed}");
                    hits[0].len()
                })
            });
            runs.map(|r| r.join().unwrap()).into_iter().sum()
        });
        assert!(compared >= 5, "hits to compare: {compared}");
    }

    /// The page hands the match at most 100 ms a frame (`ui_view::clock`), while the room runs in
    /// real time. Neither one long frame nor a slow renderer may set the prediction back.
    #[test]
    fn live_trial_long_frames_do_not_set_prediction_back() {
        use sim::buttons::{LEFT, RIGHT};
        for (frame_ms, hitch_ms) in [(17, 400), (164, 0)] {
            let NetemRoom {
                link,
                mut room,
                mut peers,
                base,
                mut t,
                ..
            } = netem_room(2, 100, 0, 5, Recovery::Tcp, None, 7, Some(5_000));
            let mut humans = [HumanFrame::default(), HumanFrame::default()];
            let from = t;
            let (mut last, mut next_frame, mut next_change) = (t, t + 1, t + 1_000);
            let mut hitch_at = from + 4_000;
            // Ticks drawn ahead of the sim, on each frame once a few changes have landed.
            let mut ahead = Vec::new();
            while t < from + 8_000 {
                t += 1;
                link.clock.set(t);
                room.pump(base + t);
                if t >= next_change {
                    humans[1].buttons = if humans[1].buttons == RIGHT {
                        LEFT
                    } else {
                        RIGHT
                    };
                    next_change = t + 610;
                }
                if t < next_frame {
                    continue;
                }
                let gap = t - last;
                last = t;
                for (peer, human) in peers.iter_mut().zip(&mut humans) {
                    peer.step(gap.min(100) as u32, human);
                    peer.records.clear();
                }
                next_frame = t + frame_ms;
                if hitch_ms > 0 && t >= hitch_at {
                    next_frame = t + hitch_ms;
                    hitch_at = u64::MAX;
                }
                // The frame after the hitch still has a backlog to play.
                if t > from + 3_500 && gap <= frame_ms {
                    ahead.push(peers[1].own_body.tally.ahead);
                }
            }
            let least = ahead.iter().min().unwrap();
            // A 100 ms round trip is six ticks.
            assert!(
                *least >= 5,
                "{frame_ms} ms frames, one of {hitch_ms} ms: {ahead:?}"
            );
        }
    }

    /// A 150 ms frame every second and a 400 ms one every ten: a press still shows within a
    /// frame or two, the body stays within the limit, and the same hits land.
    #[test]
    fn live_trial_own_body_holds_through_uneven_frames() {
        std::thread::scope(|s| {
            for rtt_ms in [40, 100] {
                s.spawn(move || {
                    let r = own_run(rtt_ms, 0, 40, 7, 0, true, true);
                    own_report(&format!("uneven, RTT {rtt_ms} ms"), &r);
                    assert!(r.drawn_frames.len() >= 10, "{:?}", r.drawn_frames);
                    let worst = pct(&r.drawn_frames, 0.95);
                    assert!(worst <= 2, "RTT {rtt_ms} ms: {:?}", r.drawn_frames);
                    assert!(pct(&r.sim_ms, 0.5) >= rtt_ms);
                });
            }
            s.spawn(|| {
                let hits = [true, false].map(|on| own_run(100, 0, 40, 7, 3, on, true).damage);
                assert_eq!(hits[0], hits[1], "the same hits either way");
            });
        });
    }

    /// The page is hidden for 30 s: no frames at all, while the room plays on, and drops the
    /// silent page after ten seconds. Back in view it reconnects. The backlog plays off quickly, and then the body is predicted as before.
    #[test]
    fn live_trial_a_hidden_tab_comes_back_predicted() {
        use sim::buttons::{LEFT, RIGHT};
        let NetemRoom {
            link,
            mut room,
            mut peers,
            dials,
            base,
            mut t,
            ..
        } = netem_room(2, 100, 0, 5, Recovery::Tcp, None, 7, Some(5_000));
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        let from = t;
        let back = from + 34_000;
        let (mut last, mut next) = ([t; 2], [t + 1; 2]);
        let mut next_change = t + 1_000;
        // On the hidden page after it is back: (ms since, ticks behind the other page, ticks
        // predicted, px from the room's body, corrections so far).
        let mut seen = Vec::new();
        while t < back + 6_000 {
            t += 1;
            link.clock.set(t);
            room.pump(base + t);
            let hidden = t >= back - 30_000 && t < back;
            if t == back {
                // The room dropped the silent page after ten seconds: it dials again.
                let (client, server, _) = NetemEnd::pair(Rc::clone(&link), 99);
                assert!(room.accept(server).is_some());
                dials[1]
                    .borrow_mut()
                    .push_back(AnyTransport(Box::new(client)));
            }
            if t >= next_change && !hidden {
                humans[1].buttons = if humans[1].buttons == RIGHT {
                    LEFT
                } else {
                    RIGHT
                };
                next_change = t + 610;
            }
            for i in 0..2 {
                if t < next[i] || (i == 1 && hidden) {
                    continue;
                }
                peers[i].step((t - last[i]).min(100) as u32, &mut humans[i]);
                peers[i].records.clear();
                last[i] = t;
                next[i] = t + 17;
                if i == 1 && t >= back {
                    let tick = |p: &Net| p.sim().unwrap().tick_count();
                    let seat = peers[1].local_human_seat();
                    let all = peers[1].sim().unwrap().artificers();
                    let at = all.iter().find(|w| w.seat == seat).unwrap().pos;
                    let drawn = peers[1].own_walk().map_or(at, |(_, w)| w.pos);
                    let body = &peers[1].own_body.tally;
                    seen.push((
                        t - back,
                        tick(&peers[0]).saturating_sub(tick(&peers[1])),
                        body.ahead,
                        (drawn.x - at.x).abs().max((drawn.y - at.y).abs()),
                        body.own_timing.over_4px + body.outside.over_4px,
                    ));
                }
            }
        }
        let caught = seen.iter().position(|s| s.1 <= 12).expect("caught up");
        let steady = seen.iter().rposition(|s| s.2 < 5).map_or(0, |i| i + 1);
        eprintln!(
            "hidden 30 s: reconnects {}, first frames {:?}, caught up after {} ms, predicted \
             from {} ms on",
            peers[1].reconnects,
            &seen[..20],
            seen[caught].0,
            seen[steady].0
        );
        assert!(seen.iter().all(|s| s.3 <= 6), "the limit holds: {seen:?}");
        assert!(
            seen[caught].0 <= 1_000,
            "caught up after {} ms",
            seen[caught].0
        );
        assert!(
            seen[steady].0 <= 600,
            "predicted after {} ms",
            seen[steady].0
        );
        same_live_hashes(&peers, 3);
    }

    /// Every page builds its match from the start that the room sends, and from nothing its lobby says. So a desktop
    /// game of version 0.47.0, which knows the storm but doesn't offer it, plays the host's storm tick for tick.
    /// (What its lobby shows: `a_guest_without_the_storm_shows_the_tide_and_leaves_the_rules_alone`.)
    #[test]
    fn a_hosts_storm_reaches_every_page_of_a_room_and_their_hashes_agree() {
        let storm = Some(sim::Calamity::AlchemicalStorm);
        let (mut room, mut host, mut guest) = live_trial_room_set("STORM1", &[], None, |cfg| {
            cfg.sudden_death.calamity = storm;
        });
        for page in [&host, &guest] {
            let init = page.init.borrow();
            assert_eq!(init.as_ref().unwrap().config.sudden_death.calamity, storm);
            assert_eq!(page.m.as_ref().unwrap().calamity, storm);
        }
        let mut humans = [HumanFrame::default(), HumanFrame::default()];
        let mut now = wall_ms();
        let age = |page: &Net| page.sim().unwrap().storm_ticks();
        // The first rain falls after a minute. Ten seconds reach into the oil and the lightning.
        for _ in 0..90 * 60 {
            now += 16;
            room.pump(now);
            host.step(16, &mut humans[0]);
            guest.step(16, &mut humans[1]);
            if [&host, &guest].iter().all(|p| age(p) >= Some(600)) {
                break;
            }
        }
        assert!(age(&host) >= Some(600) && age(&guest) >= Some(600));
        for page in [&host, &guest] {
            assert!(page.session.lockstep().unwrap().desync().is_none());
        }
        same_live_hashes(&[host, guest], 30);
    }

    #[test]
    fn a_rematch_keeps_the_finale_unless_the_storm_is_switched_off() {
        let mut lobby = LobbyState {
            room: RoomCode("LOCAL".into()),
            seats: Vec::new(),
            config: sim::MatchConfig::duel(),
            level: None,
            admin: SeatId(0),
            started: true,
            llm_think_s: proto::DEFAULT_LLM_THINK_S,
        };
        let lava = Some(sim::Calamity::LavaTide);
        let storm = Some(sim::Calamity::AlchemicalStorm);
        for (chosen, offered, next) in [
            (storm, true, storm),
            (storm, false, lava),
            (lava, true, lava),
            (None, true, None),
        ] {
            lobby.config.sudden_death.calamity = chosen;
            let lobby = rematch_lobby(lobby.clone(), offered);
            assert!(!lobby.started);
            assert_eq!(lobby.config.sudden_death.calamity, next);
        }
    }
}
