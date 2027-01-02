//! The UI core shared by the Bevy view and the browser bridge: the `ui` crate's shell (stub
//! services for now, tech §10.1), what the walkers need to see (bounds, option rects, canvas
//! sizes, coverage) and the bridge's JSON surface (`window.__artificers_ui`, tech §5.6, §10.2).
//!
//! It lives behind a process-wide mutex rather than in a Bevy resource because the bridge is
//! called synchronously from JavaScript, outside any system. On wasm there is one thread; natively
//! the lock is uncontended (systems take it briefly, in order).

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};

use serde_json::{Value, json};
use ui::shell::{HeadlessShell, RoomService, Storage};

use crate::party::ClientParty;
use crate::play::{ClientRooms, ClientSim, ClientStorage, Mode};
pub use crate::shell::SafeAreaInsets;

/// The shell over the client's services (real local rooms + sim + party, or the D1 stubs).
pub type Shell = HeadlessShell<ClientRooms, ClientStorage, ClientSim, ClientParty>;

/// A booted shell in `mode`; `relay_up` drives the scripted relay.
pub fn new_shell(mode: Mode, relay_up: bool) -> Shell {
    let storage = match mode {
        Mode::Real => ClientStorage::local(),
        Mode::Stub => ClientStorage::default(),
    };
    build_shell(mode, relay_up, storage)
}

thread_local! {
    static P2P_HOST_ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `?p2p_host=1`: the page offers hosting without a server though the game hides it
/// ([`ui::model::P2P_HOST_OFFERED`]), for the walk that tests it.
pub fn offer_p2p_host() {
    P2P_HOST_ASKED.set(true);
}

fn build_shell(mode: Mode, relay_up: bool, storage: ClientStorage) -> Shell {
    let cat = match mode {
        Mode::Real => crate::play::real_catalog(),
        Mode::Stub => std::sync::Arc::new(ui::catalog::Catalog::stub()),
    };
    let level = cat
        .arenas
        .first()
        .map_or(sim::BlobHash(0), |(_, d)| sim::BlobHash::of(&d.to_bytes()));
    let mut rooms = ClientRooms::new(mode, level);
    rooms.stub.relay_up = relay_up;
    rooms.saved_skin = storage.skin.clone();
    let mut sim = ClientSim::new(mode);
    sim.saved_skin = storage.skin.clone();
    let mut s = HeadlessShell {
        model: ui::UiModel::new(cat, storage.profile_seed()),
        rooms,
        storage,
        sim,
        party: ClientParty::new(mode),
        effects: Vec::new(),
        clipboard: None,
        external_clipboard: cfg!(target_arch = "wasm32") && mode == Mode::Real,
    };
    s.model
        .set_replay_file_support(mode == Mode::Stub || cfg!(target_arch = "wasm32"));
    // The scripted services serve tests only.
    if mode == Mode::Stub || P2P_HOST_ASKED.get() {
        s.model.offer_p2p_host(true);
    }
    #[cfg(target_arch = "wasm32")]
    if mode == Mode::Real {
        if let Some(tc) = crate::shell::load_touch_controls() {
            s.model.set_touch_controls(tc);
        }
        if let Some(raw) = crate::shell::load_keybinds_json() {
            s.model.load_keybinds_json(&raw);
        }
        if let Some(raw) = crate::shell::load_audio_json() {
            s.model.load_audio_json(&raw);
        }
        if let Some(raw) = crate::shell::load_visuals_json() {
            s.model.load_visuals_json(&raw);
        }
    }
    s.boot();
    // Desktop currently has a session store and no file picker. Find out
    // before the first editor opens, even if Profile has never been visited.
    #[cfg(not(target_arch = "wasm32"))]
    if mode == Mode::Real {
        for status in s.storage.profile(ui::ProfileOp::Inspect) {
            s.act(status);
        }
    }
    s.storage.sync_save_notice(&mut s.model);
    s
}
use ui::walk::{self, Coverage, Expect};
use ui::{QaId, Rect, UiAction, UiSnapshot};

/// The JS global the bridge installs (tech §5.6: one constant, so a retitle is one line).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub const BRIDGE_GLOBAL: &str = "__artificers_ui";

/// UI sound patches in `content/audio.ron` (G2 handoff).
pub const CUE_CLICK: &str = "ui_click";
pub const CUE_HOVER: &str = "ui_hover";
pub const CUE_PAGE: &str = "ui_page";
pub const CUE_ERROR: &str = "ui_error";

/// One selectable option of a select or slider, with its on-screen rect when it has one (an
/// open dropdown's rows, a slider's track segments).
#[derive(Clone, Debug, PartialEq)]
pub struct OptionRect {
    pub label: String,
    pub enabled: bool,
    pub rect: Option<Rect>,
}

/// Live renderer visual/a11y state mirrored from `crate::config::Config` for bridge inspection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RuntimeVisuals {
    pub bloom: bool,
    pub rain: bool,
    pub shake: f32,
    pub film_grain: bool,
    pub int_scale: bool,
    pub colorblind: u8,
    pub outline_width: u8,
    pub reduced_flash: bool,
    pub instant_movement: bool,
}

impl Default for RuntimeVisuals {
    fn default() -> Self {
        Self {
            bloom: true,
            rain: true,
            shake: 1.0,
            film_grain: true,
            int_scale: true,
            colorblind: 0,
            outline_width: 1,
            reduced_flash: false,
            instant_movement: true,
        }
    }
}

pub struct Core {
    pub hub: crate::hub::Status,
    /// The labels drawn over friends and ghosts in the Lab, for the walks. No names.
    pub hub_friends: Vec<serde_json::Value>,
    pub station_prompt: Option<(&'static str, Rect)>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) party_invite: Option<proto::PartyCode>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) queued_spell: Option<String>,
    #[cfg(target_arch = "wasm32")]
    pub(crate) visit_after_rejoin: bool,
    /// The browser has not said yet whether another tab plays in the stored seat.
    #[cfg(target_arch = "wasm32")]
    pub(crate) visit_waits: bool,
    /// The page stands in the Lab without a seat, and looks after the stored one.
    idle: bool,
    pub shell: Shell,
    /// Real services or the stubs (walker `cmd({reset: {real}})`).
    pub mode: Mode,
    pub coverage: Coverage,
    /// Walkers drive time with `advance` instead of the frame clock (deterministic suites).
    pub manual_clock: bool,
    /// The walker's elapsed time includes explicit advances while the
    /// simulated match is paused in Spellcraft.
    pub manual_elapsed_ms: u64,
    /// Frames the view has completed (layout measured).
    pub frame: u64,
    /// Node rects in viewport (CSS) px, from the last layout.
    pub bounds: BTreeMap<QaId, Rect>,
    /// Option rects of the open dropdown and of every visible slider.
    pub options: BTreeMap<QaId, Vec<OptionRect>>,
    /// Pixel size of each visible canvas node's own coordinate space.
    pub canvas_sizes: BTreeMap<QaId, (i32, i32)>,
    /// The view's entity tree matches the current snapshot and has been laid out.
    pub synced: bool,
    /// The select whose dropdown is open, if any (view state, exposed for walkers).
    pub open_select: Option<QaId>,
    /// Target (`UiNode::target`) of `open_select` when opened, so a row shift closes it.
    pub open_select_target: Option<String>,
    /// Highlighted option index inside `open_select` during keyboard navigation.
    pub open_select_idx: Option<usize>,
    pub(super) arena_grid: Option<super::view::arena_picker::Grid>,
    pub(super) solo_fights: BTreeMap<&'static str, Rect>,
    pub(super) arena_controls: BTreeMap<&'static str, Rect>,
    pub(super) arena_thumbs: BTreeMap<usize, Rect>,
    /// The widget (text input or keyboard-navigated control) with keyboard focus, if any.
    pub focus: Option<QaId>,
    /// True after Ctrl/Cmd+A on the focused text input: next edit or paste replaces the text.
    pub select_all: bool,
    /// Index into `shell.effects` up to which side effects were forwarded to browser APIs.
    effects_seen: usize,
    /// Bumped on reset/reload so the view drops its per-model state.
    pub generation: u64,
    /// UI sound cues (`audio.ron` patch names) for the audio director, drained each frame.
    pub cues: Vec<&'static str>,
    /// Explicit layout override (`?layout=` or `cmd({"layout": ...})`); `None` = auto-detect.
    pub layout_override: Option<ui::LayoutMode>,
    /// Safe-area insets in CSS px (`0..=64`), mirrored from `crate::shell::SafeAreaInsets`.
    pub safe_area: SafeAreaInsets,
    /// Set when `btn.hud.touch.cancel_cast` is clicked so `ui_view` clears `LocalInput.charging`
    /// and aborts any active slingshot.
    pub cancel_cast_pending: bool,
    /// Last tapped/inspected Spellforge module card for the CompactTouch tap-to-inspect bar (§2.5).
    pub inspected_module: Option<QaId>,
    /// A deliberate first click can inspect without a second mouse move.
    pub inspect_on_release: Option<QaId>,
    /// A rune being dragged, for the marker on the rail.
    pub rail_drag: Option<super::rail_drag::Shown>,
    /// Live floating virtual joystick state mirrored from `Pointer` for bridge inspection (Mob-Joystick).
    pub joystick_state: Option<crate::pointer::JoystickState>,
    /// Preserved vertical scroll offsets (UI logical px) per `ScrollClip` container key across rebuilds.
    pub scroll_offsets: BTreeMap<&'static str, f32>,
    /// A book was just opened: the lists of books have to show it.
    pub reveal_book: Option<usize>,
    /// Currently displayed universal tooltip (`"<qa_id>: <title>"`), mirrored for inspection.
    pub active_tooltip: Option<String>,
    /// Live renderer visuals & accessibility config mirrored each frame.
    pub runtime_visuals: RuntimeVisuals,
    /// Last snapshot observed for UI-2 coverage (skip repeated identical snapshots).
    last_observed: Option<std::sync::Arc<UiSnapshot>>,
}

static CORE: Mutex<Option<Core>> = Mutex::new(None);

fn lock() -> MutexGuard<'static, Option<Core>> {
    CORE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Runs `f` on the core, creating it on first use.
pub fn with<R>(f: impl FnOnce(&mut Core) -> R) -> R {
    let mut g = lock();
    let core = g.get_or_insert_with(Core::new);
    f(core)
}

/// [`with`] from outside a frame (a browser event or timer, `early_input.rs`): `None` while
/// the core is in use or not made yet, so an event dispatched mid-frame never re-enters it.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn try_with<R>(f: impl FnOnce(&mut Core) -> R) -> Option<R> {
    let mut g = match CORE.try_lock() {
        Ok(g) => g,
        Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return None,
    };
    g.as_mut().map(f)
}

// The JSON bridge half (`call` and what it reaches) only has a caller on wasm.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
impl Core {
    pub fn new() -> Core {
        Core::with_mode(Mode::Real)
    }

    pub fn with_mode(mode: Mode) -> Core {
        let shell = new_shell(mode, true);
        let effects_seen = shell.effects.len();
        let mut coverage = Coverage::default();
        coverage.observe(&shell.snapshot_arc());
        Core {
            hub: Default::default(),
            hub_friends: Vec::new(),
            station_prompt: None,
            #[cfg(target_arch = "wasm32")]
            party_invite: None,
            #[cfg(target_arch = "wasm32")]
            queued_spell: None,
            #[cfg(target_arch = "wasm32")]
            visit_after_rejoin: false,
            #[cfg(target_arch = "wasm32")]
            visit_waits: false,
            idle: false,
            shell,
            mode,
            coverage,
            manual_clock: false,
            manual_elapsed_ms: 0,
            frame: 0,
            bounds: BTreeMap::new(),
            options: BTreeMap::new(),
            canvas_sizes: BTreeMap::new(),
            synced: false,
            open_select: None,
            open_select_target: None,
            open_select_idx: None,
            arena_grid: None,
            solo_fights: BTreeMap::new(),
            arena_controls: BTreeMap::new(),
            arena_thumbs: BTreeMap::new(),
            focus: None,
            select_all: false,
            effects_seen,
            generation: 0,
            cues: Vec::new(),
            layout_override: None,
            safe_area: SafeAreaInsets::default(),
            cancel_cast_pending: false,
            inspected_module: None,
            inspect_on_release: None,
            rail_drag: None,
            joystick_state: None,
            scroll_offsets: BTreeMap::new(),
            reveal_book: None,
            active_tooltip: None,
            runtime_visuals: RuntimeVisuals::default(),
            last_observed: None,
        }
    }

    /// Only an interactive page boot runs this. Temporary QA resets and
    /// returns from an editor don't consume or create another invitation.
    pub(crate) fn begin_visit(&mut self) {
        let named = self.named_profile();
        #[cfg(target_arch = "wasm32")]
        let invite = {
            // Neither a tab that watched nor one with a direct invitation returns to a seat.
            let stored = (crate::p2p_link::url_p2p_invite().is_none())
                .then(|| crate::seat_storage::seat_to_take(crate::party::was_watching()))
                .flatten();
            // The one in the storage now: another tab may have taken a seat while this page loaded.
            let may = (stored.as_ref()).map(|(_, token)| crate::seat_storage::may_take(token));
            self.visit_waits = may == Some(None);
            if self.visit_waits {
                return;
            }
            self.party_invite = crate::party::take_new_invite();
            let free = may == Some(Some(true));
            if let Some((room, token)) = stored.filter(|_| free) {
                // Rejoining a match outranks an unrelated new invitation.
                // The latter cannot opt a returning seat into another party.
                self.visit_after_rejoin = !named || self.party_invite.is_some();
                self.rejoin_stored(&room, token);
                return;
            }
            crate::seat_storage::let_go();
            if may.is_some() && named && self.party_invite.is_none() {
                // To the Lab, with a word about the seat.
                self.act(UiAction::RoomReplacedInAnotherTab);
            }
            self.party_invite.is_some()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let invite = false;
        self.shell.model.begin_visit(named, invite);
        if self.shell.model.waiting_for_name() {
            if !named && self.shell.model.layout() == ui::LayoutMode::Desktop {
                self.focus = Some(ui::ids::INPUT_WELCOME_NAME.id());
            }
            self.observe();
        } else {
            #[cfg(target_arch = "wasm32")]
            self.resume_entry();
        }
    }

    fn named_profile(&self) -> bool {
        self.shell
            .storage
            .load(ui::model::keys::DISPLAY_NAME)
            .and_then(|raw| String::from_utf8(raw).ok())
            .is_some_and(|name| ui::model::usable_name(name.trim()))
    }

    /// Preserve the ordinary route priorities but wait for a deliberate
    /// name choice. Room and P2P inputs are prefilled, never submitted here.
    #[cfg(target_arch = "wasm32")]
    fn resume_entry(&mut self) {
        if self.party_invite.is_some() || self.mode != Mode::Real {
            self.queued_spell = None;
            return;
        }
        if let Some(invite) = crate::p2p_link::url_p2p_invite() {
            self.act(UiAction::Click(ui::ids::STATION_HUB_SIMULATOR.id()));
            self.act(UiAction::Click(ui::ids::BTN_TITLE_JOIN_ROOM.id()));
            self.act(UiAction::Click(ui::ids::BTN_JOIN_P2P_JOIN.id()));
            self.act(UiAction::Type {
                id: ui::ids::INPUT_P2P_INVITE_CODE.id(),
                text: invite,
            });
        } else if let Some(code) = crate::p2p_link::url_room_code() {
            self.act(UiAction::Click(ui::ids::STATION_HUB_SIMULATOR.id()));
            self.act(UiAction::Click(ui::ids::BTN_TITLE_JOIN_ROOM.id()));
            self.act(UiAction::Type {
                id: ui::ids::INPUT_JOIN_ROOM_CODE.id(),
                text: code,
            });
        } else if let Some(spell) = self.queued_spell.take() {
            self.act(UiAction::TrySpell(spell));
        }
        self.queued_spell = None;
    }

    /// Run the same synchronous local actions as Match Setup. On a bad
    /// book, unavailable map or room change, leave the normal lobby visible.
    pub(super) fn solo_fight(&mut self, live: bool) {
        use ui::ids::*;
        use ui::model::live_mode::LiveMode;
        let available =
            |s: &Shell, id: QaId| s.snapshot_arc().nodes.get(&id).is_some_and(|n| n.enabled);
        if self.shell.model.party().is_some()
            || self.shell.snapshot_arc().open_modals.last() != Some(&MODAL_HUB_SIMULATOR.id())
            || !available(&self.shell, BTN_TITLE_QUICK_DUEL.id())
        {
            return;
        }
        self.act(UiAction::Click(BTN_TITLE_QUICK_DUEL.id()));
        let Some(room) = self.shell.model.room() else {
            return;
        };
        if !room.quick
            || room.net != Some(ui::TransportState::Local)
            || room.lobby.seats.len() != 2
            || room.lobby.seats[1].kind != proto::SeatKind::Bot(proto::BotKind::Easy)
        {
            return;
        }
        if live {
            self.act(UiAction::Select {
                id: SELECT_LOBBY_PLAY_STYLE.id(),
                option: LiveMode::Standing.name().into(),
            });
        }
        let mode = if live {
            sim::MatchMode::Live
        } else {
            sim::MatchMode::Duel
        };
        if self
            .shell
            .model
            .room()
            .is_none_or(|r| r.lobby.config.mode != mode)
        {
            return;
        }
        for key in [BTN_LOBBY_TOGGLE_READY, BTN_LOBBY_START_MATCH] {
            if !available(&self.shell, key.id()) {
                break;
            }
            self.act(UiAction::Click(key.id()));
        }
    }

    /// Applies an action from real input or the bridge, counting activations as the headless
    /// walker does (UI-2).
    pub fn act(&mut self, action: UiAction) {
        let snap = self.shell.snapshot_arc();
        let usable = |id: &QaId| snap.nodes.get(id).is_some_and(|n| n.enabled);
        let activated = match &action {
            UiAction::Click(id) | UiAction::Type { id, .. } | UiAction::Select { id, .. } => {
                usable(id).then(|| id.clone())
            }
            UiAction::Hold { id, down: true } => usable(id).then(|| id.clone()),
            UiAction::Canvas { id, .. } => usable(id).then(|| id.clone()),
            UiAction::Drag { from, .. } => usable(from).then(|| from.clone()),
            UiAction::Unbind { action, slot } => {
                let fam = if *slot == 0 {
                    ui::ids::BTN_CONTROLS_BIND_0
                } else {
                    ui::ids::BTN_CONTROLS_BIND_1
                };
                fam.named(action.id()).filter(|id| usable(id))
            }
            UiAction::ResetBinds => {
                let id = ui::ids::BTN_CONTROLS_RESET_DEFAULTS.id();
                usable(&id).then_some(id)
            }
            UiAction::Key(k) => self.shell.model.key_target(k).filter(|id| usable(id)),
            _ => None,
        };
        let clicked = matches!(action, UiAction::Click(_)) && activated.is_some();
        // Add does the same as the second tap on the card.
        let choose_rune = clicked
            && activated.as_ref().is_some_and(|id| {
                id.as_str().starts_with("card.craft.rune.")
                    || *id == ui::ids::BTN_CRAFT_ADD_RUNE.id()
            });
        // Water does nobody any harm, and the choice below the rail is easy to miss.
        let liquid = ui::ids::CARD_CRAFT_RUNE.named("liquid");
        let added = if activated == Some(ui::ids::BTN_CRAFT_ADD_RUNE.id()) {
            self.shell.model.asked_card()
        } else {
            activated.as_ref()
        };
        let chooses_liquid = choose_rune && added == liquid.as_ref();
        let cancel_cast = matches!(&action, UiAction::Click(id) if id.as_str() == "btn.hud.touch.cancel_cast")
            && activated.is_some();
        if let UiAction::Click(id) | UiAction::Hover(id) = &action
            && id.as_str().starts_with("card.craft.rune.")
        {
            self.inspected_module = Some(id.clone());
        }
        if matches!(
            &action,
            UiAction::Click(id) if id.as_str().starts_with("filter.craft.category.")
        ) {
            self.scroll_offsets.remove("forge.library");
        }
        let screen = snap.active_screen.clone();
        let modals = snap.open_modals.clone();
        if let Some(id) = activated {
            self.coverage.activated.insert(id);
        }
        if cancel_cast {
            self.cancel_cast_pending = true;
        }
        let previous_selection = self.shell.model.selection_revision();
        let open_book = self.shell.model.open_book();
        let search = self.shell.model.book_search().to_owned();
        // Escape closes the explanation of a clicked card. The next Enter must not add it unseen.
        if matches!(&action, UiAction::Key(k) if k == "Escape")
            && self.focus.is_some()
            && self.focus.as_ref() == self.shell.model.asked_card()
        {
            self.focus = None;
        }
        self.shell.act(action);
        if self.mode == Mode::Real
            && self.shell.model.selection_revision() != previous_selection
            && matches!(self.shell.model.screen(), ui::model::Screen::Match { .. })
        {
            crate::play::cancel_queued_casts();
        }
        let next_snap = self.shell.snapshot_arc();
        if choose_rune
            && next_snap
                .nodes
                .contains_key(&ui::ids::SELECT_CRAFT_MAT_PARAM.id())
            && (chooses_liquid || self.shell.model.rune_menu().is_some())
        {
            self.open_dropdown(ui::ids::SELECT_CRAFT_MAT_PARAM.id(), None);
            self.synced = false;
        }
        #[cfg(target_arch = "wasm32")]
        if modals.contains(&ui::ids::MODAL_IMPORT_CODE.id()) && !self.shell.model.importing_replay()
        {
            crate::replay::cancel_picker();
        }
        if next_snap.active_screen != screen {
            self.scroll_offsets.clear();
        } else if next_snap.open_modals != modals {
            self.scroll_offsets.remove("modal.body");
        }
        let now_open = self.shell.model.open_book();
        if now_open != open_book {
            self.reveal_book = now_open;
        } else if self.shell.model.book_search() != search {
            // Fewer or more rows: back to the open one, or to the top if it is not among them.
            self.reveal_book = now_open;
        }
        self.flush_effects();
        if self.shell.model.last_rejection().is_some() {
            self.cue(CUE_ERROR);
        } else if next_snap.active_screen != screen {
            self.cue(CUE_PAGE);
        } else if clicked {
            self.cue(CUE_CLICK);
        }
        self.observe();
        if modals.contains(&ui::ids::MODAL_WELCOME.id()) && !self.shell.model.waiting_for_name() {
            self.focus = None;
            self.select_all = false;
            #[cfg(target_arch = "wasm32")]
            self.resume_entry();
        }
    }

    /// Moves the keyboard's focus. An explanation says "Add, Enter", which is true only while Enter is for
    /// that card.
    pub fn move_focus(&mut self, next: Option<QaId>) {
        self.focus = next;
        let add = ui::ids::BTN_CRAFT_ADD_RUNE.id();
        let asked = self.shell.model.asked_card();
        if asked.is_some() && self.focus.as_ref() != asked && self.focus.as_ref() != Some(&add) {
            self.act(UiAction::Inspect(None));
        }
    }

    /// Forwards newly emitted effects: World Canvas live physics (all targets) and browser
    /// clipboard/localStorage persistence (wasm32 `Mode::Real`).
    fn flush_effects(&mut self) {
        if self.effects_seen > self.shell.effects.len() {
            self.effects_seen = 0;
        }
        let back = self.shell.effects[self.effects_seen..].contains(&ui::UiEffect::ReturnToSeat);
        {
            let HeadlessShell {
                model,
                sim,
                effects,
                ..
            } = &mut self.shell;
            for eff in &effects[self.effects_seen..] {
                match eff {
                    #[cfg(target_arch = "wasm32")]
                    ui::UiEffect::OpenFeedback => crate::feedback::show(model),
                    #[cfg(target_arch = "wasm32")]
                    ui::UiEffect::ReloadPage => {
                        if let Some(page) = web_sys::window() {
                            let _ = page.location().reload();
                        }
                    }
                    ui::UiEffect::LevelPhysics { running: true } => {
                        sim.start_level_physics(model.level_doc(), model.catalog().tables.clone());
                    }
                    ui::UiEffect::LevelPhysics { running: false } => {
                        sim.stop_level_physics();
                    }
                    ui::UiEffect::Painted { canvas, cells }
                        if canvas.as_str() == "canvas.canvas.level"
                            && sim.level_physics_active() =>
                    {
                        sim.paint_level_physics(cells);
                    }
                    _ => {}
                }
            }
            if sim.level_physics_active() {
                let doc = model.level_doc();
                sim.sync_level_physics_env(doc.gravity, doc.wind);
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            for eff in &self.shell.effects[self.effects_seen..] {
                match eff {
                    ui::UiEffect::CopyToClipboard(text) if self.shell.external_clipboard => {
                        if let Some(code) = text.strip_prefix("#p=") {
                            let full = crate::party::invite_link(code);
                            crate::clipboard::write_text(&full);
                        } else if text.starts_with("#spell=1.") || text.starts_with("#spell=2.") {
                            // Never copy the page's existing room, party, query,
                            // replay or diagnostic context along with a spell.
                            let link = web_sys::window()
                                .and_then(|w| w.location().origin().ok())
                                .filter(|origin| {
                                    origin.starts_with("https://") || origin.starts_with("http://")
                                })
                                .map(|origin| format!("{origin}/{text}"));
                            crate::clipboard::write_text(link.as_deref().unwrap_or(text));
                        } else {
                            crate::clipboard::write_text(text);
                        }
                    }
                    ui::UiEffect::PasteFromClipboard(id) if self.shell.external_clipboard => {
                        crate::clipboard::read_text_into(id.clone());
                    }
                    ui::UiEffect::Storage(ui::StorageOp::Save { key, bytes })
                        if self.mode == Mode::Real && key == ui::model::keys::TOUCH_CONTROLS =>
                    {
                        if let Ok(raw) = std::str::from_utf8(bytes)
                            && let Some(mode) = crate::shell::parse_touch_controls(raw)
                        {
                            crate::shell::save_touch_controls(mode);
                        }
                    }
                    ui::UiEffect::Storage(ui::StorageOp::Save { key, bytes })
                        if self.mode == Mode::Real && key == ui::model::keys::KEYBINDS =>
                    {
                        if let Ok(raw) = std::str::from_utf8(bytes) {
                            crate::shell::save_keybinds_json(raw);
                        }
                    }
                    ui::UiEffect::Storage(ui::StorageOp::Save { key, bytes })
                        if self.mode == Mode::Real && key == ui::model::keys::AUDIO =>
                    {
                        if let Ok(raw) = std::str::from_utf8(bytes) {
                            crate::shell::save_audio_json(raw);
                        }
                    }
                    ui::UiEffect::Storage(ui::StorageOp::Save { key, bytes })
                        if self.mode == Mode::Real && key == ui::model::keys::VISUALS =>
                    {
                        if let Ok(raw) = std::str::from_utf8(bytes) {
                            crate::shell::save_visuals_json(raw);
                        }
                    }
                    _ => {}
                }
            }
        }
        self.effects_seen = self.shell.effects.len();
        if back {
            self.return_to_seat();
        }
    }

    /// Applies queued asynchronous browser clipboard replies (`writeText` failures, Paste button
    /// `readText`, and DOM `paste` events into the focused text input).
    pub fn apply_clipboard_replies(&mut self, replies: Vec<crate::clipboard::ClipboardReply>) {
        use crate::clipboard::ClipboardReply;
        for reply in replies {
            match reply {
                ClipboardReply::Replace { id, text } => {
                    self.select_all = false;
                    self.act(UiAction::Type { id, text });
                }
                ClipboardReply::InsertFocused { text } => {
                    let Some(fid) = self.focus.clone() else {
                        continue;
                    };
                    let cur = self
                        .shell
                        .snapshot_arc()
                        .nodes
                        .get(&fid)
                        .and_then(|n| n.value.clone())
                        .unwrap_or_default();
                    let next = if self.select_all || cur.is_empty() {
                        text
                    } else {
                        format!("{cur}{text}")
                    };
                    self.select_all = false;
                    self.act(UiAction::Type {
                        id: fid,
                        text: next,
                    });
                }
                ClipboardReply::Failed => {
                    self.act(UiAction::ClipboardFailed);
                }
            }
        }
    }

    /// Silently rejoins a relay room from a persisted seat token (`localStorage`).
    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    pub fn rejoin_stored(&mut self, room: &str, token: proto::SeatToken) {
        for a in self.shell.rooms.rejoin_stored(room, token) {
            self.act(a);
        }
    }

    /// The Lab says that there is a seat, as long as this page is not about to take it or any other. The storage is
    /// read only when the page comes to stand there, and when another tab changed the seat.
    fn look_for_seat(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if self.visit_waits {
            return;
        }
        if self.mode != Mode::Real {
            return;
        }
        let m = &self.shell.model;
        let free = m.screen() == ui::model::Screen::Title
            && m.room().is_none()
            && m.pending().is_none()
            && !m.waiting_for_name();
        let returning = self.shell.rooms.rejoining_seat();
        let idle = free && !returning;
        let came = idle && !self.idle;
        self.idle = idle;
        if !idle {
            let asked = free && self.shell.rooms.asked_back;
            self.shell.model.set_seat_open(asked.then_some(false));
        } else if crate::seat_storage::changed() || came {
            // Also for a tab that watched: its player's tab may be closed by now.
            let open = crate::seat_storage::can_return();
            self.shell.model.set_seat_open(open.then_some(true));
        }
    }

    fn return_to_seat(&mut self) {
        if let Some((room, token)) = crate::seat_storage::load() {
            self.shell.rooms.asked_back = true;
            #[cfg(test)]
            crate::seat_storage::TAKEN.set(crate::seat_storage::TAKEN.get() + 1);
            #[cfg(target_arch = "wasm32")]
            crate::seat_storage::take_now(&token);
            self.rejoin_stored(&room, token);
        } else {
            self.shell.model.set_seat_open(None);
            self.act(UiAction::ReturnFailed { over: true });
        }
    }

    /// Queues a UI sound cue (bounded, so a closed audio path cannot grow it).
    pub fn cue(&mut self, name: &'static str) {
        if self.cues.len() < 64 {
            self.cues.push(name);
        }
    }

    /// Time passes.
    pub fn tick(&mut self, dt_ms: u32) {
        if self.manual_clock {
            self.manual_elapsed_ms = self.manual_elapsed_ms.saturating_add(u64::from(dt_ms));
        }
        #[cfg(target_arch = "wasm32")]
        {
            if self.shell.model.feedback_active() && !crate::feedback::active() {
                self.shell.model.set_feedback_active(false);
            }
            if let Some(action) = self.shell.storage.poll_profile() {
                self.act(action);
            }
            self.shell.storage.sync_save_notice(&mut self.shell.model);
        }
        // A local match or Trial Lab holds still while the pause menu (or any modal, or
        // Spellcraft opened from Trial Lab) is open.
        #[cfg(target_arch = "wasm32")]
        if self.mode == Mode::Real
            && self.shell.model.importing_replay()
            && let Some(action) =
                crate::replay::poll_file(self.shell.model.layout() == ui::LayoutMode::CompactTouch)
        {
            self.act(action);
        }
        let modal = self.shell.model.feedback_active() || !self.shell.model.modals().is_empty();
        let in_match = matches!(self.shell.model.screen(), ui::model::Screen::Match { .. });
        crate::play::with_net(|n| {
            n.paused = modal || !in_match;
            n.editing_practice(matches!(
                self.shell.model.screen(),
                ui::model::Screen::Spellcraft
            ));
        });
        self.shell.sim.modal_paused = modal;
        self.shell.sim.is_mobile = self.shell.model.layout() == ui::LayoutMode::CompactTouch;
        self.shell.tick(dt_ms);
        #[cfg(target_arch = "wasm32")]
        if self.visit_waits {
            self.begin_visit();
        }
        #[cfg(target_arch = "wasm32")]
        if self.visit_after_rejoin
            && !self.shell.rooms.rejoining_seat()
            && self.shell.model.screen() == ui::model::Screen::Title
            && self.shell.model.modals().is_empty()
            && self.shell.model.pending().is_none()
        {
            self.visit_after_rejoin = false;
            self.shell
                .model
                .begin_visit(self.named_profile(), self.party_invite.is_some());
        }
        self.flush_effects();
        self.look_for_seat();
        self.observe();
    }

    fn observe(&mut self) {
        let snap = self.shell.snapshot_arc();
        if !self
            .last_observed
            .as_ref()
            .is_some_and(|prev| std::sync::Arc::ptr_eq(prev, &snap))
        {
            self.coverage.observe(&snap);
            self.last_observed = Some(snap);
        }
        self.synced = false;
    }

    /// The snapshot with `bounds` filled from the last layout.
    pub fn snapshot(&self) -> UiSnapshot {
        let mut s = (*self.shell.snapshot_arc()).clone();
        // Keep the setup action's stable ID for existing walks.
        if self.shell.model.party().is_none()
            && let Some(setup) = s.nodes.get_mut(&ui::ids::BTN_TITLE_QUICK_DUEL.id())
        {
            setup.label = "Match Setup".into();
        }
        for (id, n) in &mut s.nodes {
            n.bounds = self.bounds.get(id).copied();
        }
        s
    }

    fn reset(&mut self, relay_down: bool, mode: Mode, layout: Option<ui::LayoutMode>) {
        let prev_layout = layout.unwrap_or_else(|| self.shell.model.layout());
        crate::replay::close_active();
        crate::hub::shared::disconnect();
        crate::play::practice::disconnect();
        self.shell.rooms.leave();
        self.shell.party.leave();
        self.mode = mode;
        self.shell = new_shell(mode, !relay_down);
        self.shell.set_layout(prev_layout);
        if layout.is_some() {
            self.layout_override = layout;
        }
        self.after_swap();
    }

    fn reload(&mut self) {
        crate::replay::close_active();
        // As after a page reload (UI-9): a fresh model over the same storage.
        let storage = self.shell.storage.clone();
        let relay_up = self.shell.rooms.stub.relay_up;
        let layout = self.shell.model.layout();
        self.shell.rooms.leave();
        self.shell.party.leave();
        self.shell = build_shell(self.mode, relay_up, storage);
        self.shell.set_layout(layout);
        self.after_swap();
    }

    /// Opens a dropdown and remembers the select's row target so a shift closes it.
    pub fn open_dropdown(&mut self, id: QaId, target: Option<String>) {
        self.scroll_offsets.remove("dropdown");
        self.open_select = Some(id);
        self.open_select_target = target;
        self.open_select_idx = None;
    }

    /// Closes any open dropdown and resets its highlight and scroll state.
    pub fn close_dropdown(&mut self) -> bool {
        let was = self.open_select.take().is_some();
        if was {
            self.scroll_offsets.remove("dropdown");
        }
        self.open_select_target = None;
        self.open_select_idx = None;
        was
    }

    fn after_swap(&mut self) {
        #[cfg(target_arch = "wasm32")]
        crate::replay::cancel_picker();
        self.generation += 1;
        self.open_select = None;
        self.open_select_target = None;
        self.open_select_idx = None;
        self.arena_grid = None;
        self.solo_fights.clear();
        self.arena_controls.clear();
        self.arena_thumbs.clear();
        self.focus = None;
        self.select_all = false;
        self.cancel_cast_pending = false;
        self.inspected_module = None;
        self.inspect_on_release = None;
        self.joystick_state = None;
        self.scroll_offsets.clear();
        self.active_tooltip = None;
        self.effects_seen = self.shell.effects.len();
        self.observe();
    }

    /// One bridge call: `method` with a JSON (or plain string) argument, JSON back.
    pub fn call(&mut self, method: &str, arg: &str) -> String {
        let r: Result<Value, String> = match method {
            "snapshot" => serde_json::to_value(self.snapshot()).map_err(|e| e.to_string()),
            "view" => Ok(self.view_state()),
            "act" => serde_json::from_str::<UiAction>(arg)
                .map_err(|e| format!("bad action: {e}"))
                .map(|a| {
                    self.act(a);
                    json!(true)
                }),
            "check" => serde_json::from_str::<Expect>(arg)
                .map_err(|e| format!("bad expectation: {e}"))
                .map(|e| match walk::check(&self.shell, &e) {
                    Ok(()) => json!({"ok": true}),
                    Err(why) => json!({"ok": false, "error": why}),
                }),
            "settled" => Ok(json!(self.shell.settled())),
            "options" => QaId::parse(arg)
                .ok_or_else(|| format!("unknown id {arg}"))
                .map(|id| self.options_json(&id)),
            "coverage" => Ok(self.coverage_json()),
            "cmd" => serde_json::from_str::<Value>(arg)
                .map_err(|e| e.to_string())
                .and_then(|c| self.cmd(&c)),
            other => Err(format!("unknown bridge method {other}")),
        };
        match r {
            Ok(v) => v.to_string(),
            Err(e) => json!({"error": e}).to_string(),
        }
    }

    fn cmd(&mut self, c: &Value) -> Result<Value, String> {
        if let Some(r) = c.get("reset") {
            let down = r
                .get("relay_down")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let real = r.get("real").and_then(Value::as_bool).unwrap_or(false);
            let layout = match r.get("layout") {
                Some(v) if !v.is_null() => Some(
                    serde_json::from_value::<ui::LayoutMode>(v.clone())
                        .map_err(|e| format!("bad layout: {e}"))?,
                ),
                _ => None,
            };
            self.reset(down, if real { Mode::Real } else { Mode::Stub }, layout);
        } else if c.get("reload").is_some() {
            self.reload();
        } else if let Some(lv) = c.get("layout") {
            if lv.is_null() {
                self.layout_override = None;
                self.synced = false;
            } else {
                let mode: ui::LayoutMode =
                    serde_json::from_value(lv.clone()).map_err(|e| format!("bad layout: {e}"))?;
                self.layout_override = Some(mode);
                self.shell.set_layout(mode);
                self.observe();
            }
        } else if let Some(sa) = c.get("safe_area") {
            self.safe_area = SafeAreaInsets::from_json(sa)?;
            self.synced = false;
        } else if let Some(m) = c.get("manual_clock").and_then(Value::as_bool) {
            self.manual_clock = m;
        } else if let Some(ms) = c.get("advance").and_then(Value::as_u64) {
            let mut left = u32::try_from(ms).unwrap_or(u32::MAX);
            while left > 0 {
                let dt = left.min(walk::FRAME_MS);
                self.tick(dt);
                left -= dt;
            }
        } else if c.get("reset_coverage").is_some() {
            self.coverage = Coverage::default();
            self.observe();
        } else {
            return Err(format!("unknown command {c}"));
        }
        Ok(json!(true))
    }

    fn view_state(&self) -> Value {
        let sizes: BTreeMap<&str, (i32, i32)> = self
            .canvas_sizes
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect();
        let joystick = self.joystick_state.map(|j| {
            json!({
                "anchor": [j.anchor.x, j.anchor.y],
                "nub": [j.nub.x, j.nub.y],
                "axis": [j.axis.x, j.axis.y],
                "buttons": j.buttons,
            })
        });
        let capturing = self
            .shell
            .model
            .capturing()
            .map(|(act, slot)| json!({ "action": act.id(), "slot": slot }));
        json!({
            "hub": self.hub.report(),
            "hub_friends": self.hub_friends,
            "station_prompt": self.station_prompt,
            // Letters drawn so far, by font and size: a match should not have to draw many.
            "glyphs": crate::fonts::drawn_glyphs(),
            "frame": self.frame,
            "synced": self.synced,
            "settled": self.shell.settled(),
            "manual_clock": self.manual_clock,
            "layout": self.shell.model.layout(),
            "touch_controls": self.shell.model.touch_controls(),
            "capturing": capturing,
            "joystick": joystick,
            "safe_area": self.safe_area.to_json(),
            "held": self.shell.held(),
            "open_select": self.open_select.as_ref().map(QaId::as_str),
            "solo_fights": self.solo_fights,
            "arena_picker": self.arena_grid.map(|grid| json!({
                "focus": grid.cursor, "start": grid.start(), "page_size": grid.page_size(),
                "controls": self.arena_controls, "images": self.arena_thumbs,
            })),
            "focus": self.focus.as_ref().map(QaId::as_str),
            "canvas_sizes": sizes,
            "clipboard": self.shell.clipboard,
            "tooltip": self.active_tooltip,
            "visuals": {
                "bloom": self.runtime_visuals.bloom,
                "rain": self.runtime_visuals.rain,
                "shake": self.runtime_visuals.shake,
                "film_grain": self.runtime_visuals.film_grain,
                "int_scale": self.runtime_visuals.int_scale,
                "colorblind": self.runtime_visuals.colorblind,
                "outline_width": self.runtime_visuals.outline_width,
                "reduced_flash": self.runtime_visuals.reduced_flash,
                "instant_movement": self.runtime_visuals.instant_movement,
            },
        })
    }

    fn options_json(&self, id: &QaId) -> Value {
        let model = self.shell.model.options(id);
        let shown = self.options.get(id);
        let rows: Vec<Value> = model
            .iter()
            .map(|(label, enabled)| {
                let rect = shown
                    .and_then(|v| v.iter().find(|o| o.label == *label))
                    .and_then(|o| o.rect);
                json!({"label": label, "enabled": enabled, "rect": rect})
            })
            .collect();
        json!(rows)
    }

    fn coverage_json(&self) -> Value {
        let r = self.coverage.report_for(self.shell.model.layout());
        fn ids(v: &[QaId]) -> Vec<&str> {
            v.iter().map(QaId::as_str).collect()
        }
        json!({
            "summary": r.to_string(),
            "registry": r.registry,
            "exempt": r.exempt,
            "visible": r.visible,
            "actionable": r.actionable,
            "activated": r.activated,
            "unseen": ids(&r.unseen),
            "unactivated": ids(&r.unactivated),
        })
    }
}

/// Parses a trailing `W×H` from a canvas label (`"Level 512×288"`, `"robe 12×12"`).
pub fn label_dims(label: &str) -> Option<(i32, i32)> {
    let last = label.split_whitespace().last()?;
    let (w, h) = last.split_once('×')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// The coordinate space of a canvas node.
pub fn canvas_size(id: &QaId, label: &str) -> (i32, i32) {
    label_dims(label).unwrap_or(match id.as_str() {
        "canvas.craft.testbox" => (160, 120),
        _ => (i32::from(ui::docs::LEVEL_W), i32::from(ui::docs::LEVEL_H)),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn solo_portal_runs_the_real_local_lobby_for_both_fights() {
        use ui::ids::*;
        for live in [false, true] {
            let mut c = Core::with_mode(Mode::Real);
            c.solo_fight(live);
            assert!(c.shell.model.room().is_none());
            c.act(UiAction::Click(STATION_HUB_SIMULATOR.id()));
            assert_eq!(
                c.snapshot().nodes[&BTN_TITLE_QUICK_DUEL.id()].label,
                "Match Setup"
            );
            c.solo_fight(live);
            c.tick(16);
            let room = c.shell.model.room().unwrap();
            assert_eq!(
                room.lobby.seats[1].kind,
                proto::SeatKind::Bot(proto::BotKind::Easy)
            );
            assert_eq!(room.lobby.config.mode == sim::MatchMode::Live, live);
            assert_eq!(
                room.lobby.config.sudden_death.calamity,
                Some(sim::Calamity::LavaTide),
                "one tap never brings the optional finale"
            );
            assert_eq!(c.snapshot().active_screen.as_str(), "screen.match_hud");
        }
    }

    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_desktop_workshop_explains_that_edits_expire_before_the_first_save() {
        use ui::ids;
        let mut shell = new_shell(Mode::Real, true);
        let title = shell.snapshot();
        let badge = &title.nodes[&ids::BADGE_TITLE_PROFILE_PREVIEW.id()];
        assert_eq!(badge.label, "Session only");
        assert!(badge.value.as_deref().unwrap().contains("quit"));
        shell.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let editor = shell.snapshot();
        let notice = &editor.nodes[&ids::TOAST_PROFILE_NOTICE.id()].label;
        assert!(notice.contains("quit"));
        assert!(!notice.contains("Back up"));
    }

    #[test]
    fn label_dims_parse() {
        assert_eq!(label_dims("Level 512×288"), Some((512, 288)));
        assert_eq!(label_dims("robe 12×12"), Some((12, 12)));
        assert_eq!(label_dims("World"), None);
    }

    #[test]
    fn a_spell_link_can_round_trip_every_workshop_rune_and_material() {
        use ui::ids;
        let cat = crate::play::real_catalog();
        let mut m = ui::UiModel::new(cat.clone(), 123);
        let mut count = 0;
        for module in cat.tables.modules.iter().filter(|m| sim::workshop_rune(m)) {
            let mut forms = module
                .materials
                .iter()
                .map(|&mat| format!("-{}", cat.tables.mat(mat).unwrap().name))
                .collect::<Vec<_>>();
            if forms.is_empty() {
                forms.push(String::new());
            }
            for suffix in forms {
                // Always include a shot and put triggers between shots. The
                // imported rail should retain duplicate runes as well.
                let fragment = format!("#spell=1.ball.{}{suffix}.line", module.id);
                assert!(m.update(UiAction::TrySpell(fragment.clone())).is_empty());
                assert!(m.combo().is_some_and(|c| c.shared), "{fragment}");
                assert!(
                    m.update(UiAction::Click(ids::BTN_COMBO_USE.id()))
                        .iter()
                        .all(|e| matches!(e, ui::UiEffect::Testbox(_)))
                );
                m.update(UiAction::Click(ids::BTN_CRAFT_EXPORT.id()));
                assert_eq!(
                    m.update(UiAction::Click(ids::BTN_SHARE_SPELL.id())),
                    vec![ui::UiEffect::CopyToClipboard(fragment)]
                );
                m.update(UiAction::Click(ids::BTN_SHARE_CLOSE.id()));
                m.update(UiAction::Key("Escape".into()));
                m.update(UiAction::Click(ids::BTN_DISCARD_CONFIRM.id()));
                assert!(m.leaks().is_empty());
                count += 1;
            }
        }
        // 25 emitter bindings, 69 modifier/enhancement bindings and eight triggers.
        assert_eq!(count, 102);
    }

    #[test]
    fn bridge_round_trip() {
        let mut c = Core::new();
        let snap: Value = serde_json::from_str(&c.call("snapshot", "")).unwrap();
        assert_eq!(snap["active_screen"], "screen.title");
        c.act(UiAction::Key("Escape".into()));
        assert_eq!(c.call("act", r#"{"Click":"btn.title.settings"}"#), "true");
        let ok = c.call("check", r#"{"modals":["modal.settings"]}"#);
        assert!(ok.contains("\"ok\":true"), "{ok}");
        let bad = c.call("check", r#"{"modals":[]}"#);
        assert!(bad.contains("\"ok\":false"), "{bad}");
        let cov: Value = serde_json::from_str(&c.call("coverage", "")).unwrap();
        assert!(
            cov["activated"].as_u64().unwrap() >= 1,
            "click counted: {cov}"
        );
        let opts: Value =
            serde_json::from_str(&c.call("options", "slider.settings.master")).unwrap();
        assert_eq!(opts.as_array().unwrap().len(), 11);
        assert!(c.call("act", "{nope").contains("error"));
        assert_eq!(c.call("cmd", r#"{"advance": 40}"#), "true");
        assert_eq!(c.call("cmd", r#"{"reload": true}"#), "true");
        assert_eq!(c.generation, 1);
        // Clicks, rejections and page changes queue cues for the audio director.
        c.cues.clear();
        c.act(UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
        assert_eq!(c.cues, vec![CUE_PAGE]);
        c.act(UiAction::Click(ui::ids::BTN_CRAFT_SAVE_BACK.id()));
        c.cues.clear();
        c.act(UiAction::Click(ui::ids::STATION_HUB_SIMULATOR.id()));
        c.act(UiAction::Click(ui::ids::BTN_TITLE_JOIN_ROOM.id()));
        c.act(UiAction::Click(ui::ids::BTN_JOIN_CONFIRM.id()));
        assert_eq!(
            c.cues,
            vec![CUE_CLICK, CUE_CLICK, CUE_ERROR],
            "Simulator and Join each click, then an empty code is rejected"
        );
    }

    #[test]
    fn bridge_layout_and_safe_area_commands() {
        let mut c = Core::with_mode(Mode::Stub);
        assert_eq!(c.call("cmd", r#"{"layout": "compact_touch"}"#), "true");
        let v: Value = serde_json::from_str(&c.call("view", "")).unwrap();
        assert_eq!(v["layout"], "compact_touch");
        assert_eq!(
            c.call(
                "cmd",
                r#"{"safe_area": {"top": 0, "right": 44, "bottom": 10, "left": 99}}"#
            ),
            "true"
        );
        let v: Value = serde_json::from_str(&c.call("view", "")).unwrap();
        assert_eq!(v["safe_area"]["left"], 64.0);
        assert_eq!(v["safe_area"]["right"], 44.0);
        assert_eq!(c.call("cmd", r#"{"layout": null}"#), "true");
        assert_eq!(c.layout_override, None);
    }

    #[test]
    fn world_canvas_live_physics_moves_sand_water_and_ignites_gunpowder_and_restores_blueprint() {
        let mut c = Core::new();
        c.act(UiAction::Click(ui::ids::STATION_HUB_WORLDS.id()));

        let mat_id = |c: &Core, name: &str| {
            c.shell
                .model
                .catalog()
                .mat(name)
                .unwrap_or_else(|| panic!("missing material {name}"))
                .0
        };
        let sand = mat_id(&c, "Sand");
        let water = mat_id(&c, "Water");
        let gunpowder = mat_id(&c, "Gunpowder");
        let fire = mat_id(&c, "Fire");

        // Paint suspended Sand, suspended Water, and Gunpowder adjacent to Fire.
        c.act(UiAction::Select {
            id: ui::ids::SLIDER_CANVAS_BRUSH_SIZE.id(),
            option: "8".into(),
        });
        c.act(UiAction::Click(
            ui::ids::PALETTE_CANVAS_MAT.at(u16::from(sand)).unwrap(),
        ));
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
            op: ui::CanvasOp::Paint { x: 100, y: 60 },
        });
        c.act(UiAction::Click(
            ui::ids::PALETTE_CANVAS_MAT.at(u16::from(water)).unwrap(),
        ));
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
            op: ui::CanvasOp::Paint { x: 160, y: 60 },
        });
        c.act(UiAction::Click(
            ui::ids::PALETTE_CANVAS_MAT
                .at(u16::from(gunpowder))
                .unwrap(),
        ));
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
            op: ui::CanvasOp::Paint { x: 260, y: 120 },
        });
        c.act(UiAction::Click(
            ui::ids::PALETTE_CANVAS_MAT.at(u16::from(fire)).unwrap(),
        ));
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
            op: ui::CanvasOp::Paint { x: 265, y: 120 },
        });

        let before_bytes = c.shell.model.level_doc().to_bytes();
        let before_gp: usize = c
            .shell
            .model
            .level_doc()
            .cells
            .iter()
            .filter(|&&m| m == gunpowder)
            .count();
        assert!(before_gp >= 20, "expected painted gunpowder cluster");

        // Toggle Live Physics ON and advance 1000 ms (60 ticks).
        c.act(UiAction::Click(ui::ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert!(c.shell.sim.level_physics_active());
        assert_eq!(c.call("cmd", r#"{"advance": 1000}"#), "true");

        let snap = c.snapshot();
        let readout = snap
            .nodes
            .get(&ui::ids::CANVAS_CANVAS_LEVEL.id())
            .and_then(|n| n.value.as_deref())
            .unwrap_or("");
        assert!(
            readout.contains("physics ticks 60"),
            "expected 60 ticks readout, got {readout:?}"
        );

        let (sand_fell, water_fell, after_gp) = c
            .shell
            .sim
            .with_level_physics(|_, (w, h), cells| {
                let at = |x: u16, y: u16| {
                    cells[usize::from(y) * usize::from(w) + usize::from(x)]
                        .mat
                        .0
                };
                let sand_top_clear = at(100, 60) == 0;
                let sand_below = (75..h).any(|y| (92..=108).any(|x| at(x, y) == sand));
                let water_top_clear = at(160, 60) == 0;
                let water_below = (75..h).any(|y| (150..=170).any(|x| at(x, y) == water));
                let gp_left = cells.iter().filter(|cell| cell.mat.0 == gunpowder).count();
                (
                    sand_top_clear && sand_below,
                    water_top_clear && water_below,
                    gp_left,
                )
            })
            .expect("live physics sim active");

        assert!(sand_fell, "suspended Sand must fall under Live Physics");
        assert!(water_fell, "suspended Water must fall under Live Physics");
        assert!(
            after_gp < before_gp / 2,
            "Fire + Gunpowder must react and detonate (before={before_gp}, after={after_gp})"
        );

        // Toggling Live Physics OFF restores the exact pre-physics blueprint byte-for-byte.
        c.act(UiAction::Click(ui::ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert!(!c.shell.sim.level_physics_active());
        assert_eq!(
            c.shell.model.level_doc().to_bytes(),
            before_bytes,
            "toggling Live Physics OFF must restore exact blueprint"
        );

        // Toggle ON again, paint ephemeral cells, click Reset Blueprint -> byte-for-byte restore.
        c.act(UiAction::Click(ui::ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert_eq!(c.call("cmd", r#"{"advance": 250}"#), "true");
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
            op: ui::CanvasOp::Paint { x: 350, y: 100 },
        });
        c.act(UiAction::Click(ui::ids::BTN_CANVAS_RESET_BLUEPRINT.id()));
        assert!(!c.shell.sim.level_physics_active());
        assert_eq!(
            c.shell.model.level_doc().to_bytes(),
            before_bytes,
            "Reset Blueprint must restore exact blueprint"
        );

        // Exiting World Canvas while Live Physics is ON stops the sim cleanly with zero leaks.
        c.act(UiAction::Click(ui::ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert!(c.shell.sim.level_physics_active());
        c.act(UiAction::Click(ui::ids::BTN_CANVAS_EXIT.id()));
        c.act(UiAction::Click(ui::ids::BTN_DISCARD_CONFIRM.id()));
        assert!(!c.shell.sim.level_physics_active());
        assert!(
            c.shell.model.leaks().is_empty(),
            "{:?}",
            c.shell.model.leaks()
        );
    }

    #[test]
    fn world_canvas_prefab_stamps_real_materials_scale_and_stability() {
        let mut c = Core::new();
        c.act(UiAction::Click(ui::ids::STATION_HUB_WORLDS.id()));

        let mat_id = |c: &Core, name: &str| {
            c.shell
                .model
                .catalog()
                .mat(name)
                .unwrap_or_else(|| panic!("missing material {name}"))
                .0
        };
        let crystal = mat_id(&c, "Crystal");
        let ice = mat_id(&c, "Ice");
        let gunpowder = mat_id(&c, "Gunpowder");
        let oil = mat_id(&c, "Oil");
        let acid = mat_id(&c, "Acid");
        let shroom = mat_id(&c, "BouncyShroom");
        let slime = mat_id(&c, "Slime");
        let toxic = mat_id(&c, "ToxicGas");

        // Stamp all 5 prefabs across the canvas.
        let placements: &[(&str, i32, i32)] = &[
            ("gunpowder_keg", 80, 200),
            ("oil_lantern", 160, 120),
            ("acid_vat", 250, 200),
            ("crystal_chandelier", 340, 120),
            ("shroom_cluster", 430, 200),
        ];
        for &(name, x, y) in placements {
            let stamp_id = ui::ids::STAMP_CANVAS_PREFAB.named(name).unwrap();
            c.act(UiAction::Click(stamp_id));
            c.act(UiAction::Canvas {
                id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
                op: ui::CanvasOp::ClickAt { x, y },
            });
        }

        let doc = c.shell.model.level_doc();
        let count = |m: u8| doc.cells.iter().filter(|&&cell| cell == m).count();
        assert_eq!(count(ice), 0, "Crystal Chandelier must NEVER paint Ice");
        assert_eq!(
            count(slime),
            0,
            "Shroom Cluster must use BouncyShroom, not Slime"
        );
        assert!(
            count(crystal) >= 100,
            "Crystal stamps should place abundant Crystal"
        );
        assert!(
            count(gunpowder) >= 80,
            "Gunpowder Keg should hold rich Gunpowder payload"
        );
        assert!(count(oil) >= 60, "Oil Lantern should hold rich Oil payload");
        let acid_before = count(acid);
        assert!(acid_before >= 80, "Acid Vat should hold rich Acid payload");
        assert!(
            count(shroom) >= 50,
            "Shroom Cluster should place lush BouncyShroom caps"
        );

        // Untouched prefab stamps must remain intact under Live Physics (Crystal liner isolates
        // Acid from Metal so no premature ToxicGas reaction occurs).
        c.act(UiAction::Click(ui::ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert_eq!(c.call("cmd", r#"{"advance": 500}"#), "true");
        let (acid_after, toxic_after) = c
            .shell
            .sim
            .with_level_physics(|_, _, cells| {
                let a = cells.iter().filter(|cell| cell.mat.0 == acid).count();
                let t = cells.iter().filter(|cell| cell.mat.0 == toxic).count();
                (a, t)
            })
            .expect("live physics active");
        assert_eq!(
            acid_after, acid_before,
            "Acid Vat must stay sealed without corroding itself"
        );
        assert_eq!(
            toxic_after, 0,
            "Acid Vat must not emit ToxicGas while intact"
        );
    }

    #[test]
    fn world_canvas_live_drag_feeds_live_physics_sim_before_release() {
        let mut c = Core::new();
        c.act(UiAction::Click(ui::ids::STATION_HUB_WORLDS.id()));
        let sand = c.shell.model.catalog().mat("Sand").unwrap().0;
        c.act(UiAction::Click(
            ui::ids::PALETTE_CANVAS_MAT.at(u16::from(sand)).unwrap(),
        ));
        c.act(UiAction::Click(ui::ids::TOOL_CANVAS_PENCIL.id()));
        c.act(UiAction::Select {
            id: ui::ids::SLIDER_CANVAS_BRUSH_SIZE.id(),
            option: "8".to_owned(),
        });
        c.act(UiAction::Click(ui::ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert!(c.shell.sim.level_physics_active());

        // Drag Sand across the sky WITHOUT sending StrokeEnd -> cells must enter live Sim immediately!
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
            op: ui::CanvasOp::StrokeStart { x: 100, y: 40 },
        });
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
            op: ui::CanvasOp::StrokeMove { x: 160, y: 40 },
        });
        let sand_in_sim = c
            .shell
            .sim
            .with_level_physics(|_, _, cells| {
                cells.iter().filter(|cell| cell.mat.0 == sand).count()
            })
            .expect("live physics active");
        assert!(
            sand_in_sim >= 100,
            "live drag during Live Physics must feed Sim::paint_cell before release (got {sand_in_sim})"
        );
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_CANVAS_LEVEL.id(),
            op: ui::CanvasOp::StrokeEnd { x: 160, y: 40 },
        });
        // Live Physics toggle OFF restores blank blueprint cleanly.
        c.act(UiAction::Click(ui::ids::BTN_CANVAS_TEST_PHYSICS.id()));
        assert_eq!(c.shell.model.level_cell(130, 40), 0);
    }
}
