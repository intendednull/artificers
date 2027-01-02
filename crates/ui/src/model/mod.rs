//! `UiModel` (tech §10.1): the whole interface as plain data. `update` is the only way state
//! changes; `view` is pure. Each screen lives in its own submodule as an `impl UiModel` block.
//!
//! Conventions:
//! - Input actions (`Click`, `Type`, `Select`, `Drag`, `Canvas`, `Key`) only act on nodes that
//!   are visible and enabled in the current [`UiModel::view`]; anything else is ignored, as in a
//!   real UI.
//! - A **rejected** action (empty name, invalid spellbook on save, failed validator …) records
//!   the `err.*` id it surfaced in [`UiModel::last_rejection`]; the crawler checks that id is
//!   visible afterwards (UI-3).
//! - While a modal is open, only its nodes (plus toasts) are visible: the screen beneath does
//!   not take input.

pub mod anvil;
mod canvas;
mod comparison;
mod forge;
mod hub;
mod hud;
pub mod live_mode;
mod lobby;
pub mod party;
mod profile;
mod replay;
pub mod status;
mod wardrobe;
mod welcome;
pub use welcome::usable_name;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::catalog::Catalog;
use crate::codex::Codex;
use crate::docs::{self, Settings, SkinDoc};
use crate::ids::{self, FamilyId, FixedId, QaId};
use crate::keys::{
    ACTION_REGISTRY, BindError, KeyAction, KeyBinds, parse_bind_qa_id, short_input_label,
};
use crate::{Role, UiAction, UiEffect, UiNode, UiSnapshot};

pub use anvil::{
    AnvilState, AnvilTool, ItemArt, ItemArtCodeError, decode_item_art_code, encode_item_art_code,
};
pub use canvas::{CanvasState, CanvasTool, LevelLinePreview};
pub use comparison::{Hazard, lasting as lasting_damage, spell_card_lines};
pub use forge::{
    Combo, ForgeState, Ingredient, RuneMenu, RuneOption, spell_pair_hint, variant_name,
    workshop_card, workshop_card_id, workshop_warnings,
};
pub use hud::{CastSelection, DockCooldowns, HudState};
pub use lobby::RoomState;
pub use lobby::{OpeningMove, READY_MADE_TAG};
pub use party::{FollowPrompt, PartyUiState};
pub use replay::{
    MAX_CAST_LOG_ENTRIES, ReplayState, format_cast_log_panel, format_tick_mmss,
    parse_timeline_target, push_bounded_cast_log, timeline_bucket_label,
};
pub use wardrobe::WardrobeState;

/// Storage keys (tech §10.1 persistence).
pub mod keys {
    pub const PORTABLE_SETTINGS: &str = "portable_settings";
    pub const DISPLAY_NAME: &str = "display_name";
    pub const SETTINGS: &str = "settings";
    /// Device-local mobile touch control preference (`Joystick` | `Buttons`); never synced in profiles.
    pub const TOUCH_CONTROLS: &str = "touch_controls";
    /// Device-local keybind overrides (`artificers.keys.v1`); never synced in profiles.
    pub const KEYBINDS: &str = "keybinds";
    /// Device-local audio mixer preferences (`artificers.audio.v1`); never synced in profiles.
    pub const AUDIO: &str = "audio";
    /// Device-local visuals & accessibility preferences (`artificers.visuals.v1`); never synced in profiles.
    pub const VISUALS: &str = "visuals";
    /// The whole list of spellbooks with their icons ([`crate::codex::Wire`]).
    pub const CODEX: &str = "codex";
    /// `map.0` …: saved World Canvas maps.
    pub const MAP_PREFIX: &str = "map.";
    pub const SKIN: &str = "skin";
}

/// How long a toast stays up.
pub const TOAST_MS: u32 = 2000;
/// Someone landing back in the Lab needs time to read why.
const LANDING_MS: u32 = 5000;
/// A pending service request with no answer after this long fails visibly.
pub const PENDING_TIMEOUT_MS: u32 = 10_000;

/// Top-level screens (tech §10.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Title,
    LobbyRoom,
    Spellcraft,
    WorldCanvas,
    PixelWardrobe,
    Match { sandbox: bool },
    Replay,
}

impl Screen {
    pub fn id(self) -> FixedId {
        match self {
            Screen::Title => ids::SCREEN_TITLE,
            Screen::LobbyRoom => ids::SCREEN_LOBBY_ROOM,
            Screen::Spellcraft => ids::SCREEN_SPELLCRAFT,
            Screen::WorldCanvas => ids::SCREEN_WORLD_CANVAS,
            Screen::PixelWardrobe => ids::SCREEN_PIXEL_WARDROBE,
            Screen::Match { .. } => ids::SCREEN_MATCH_HUD,
            Screen::Replay => ids::SCREEN_REPLAY,
        }
    }
}

/// Modals, stacked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modal {
    LobbyCreate,
    LobbyJoin,
    P2pHost,
    P2pJoin,
    Pause,
    Settings,
    PostMatch,
    ShareCode,
    ImportCode,
    ConfirmDiscard,
    ConfirmForfeit,
    Party,
    Anvil,
    Stamp,
    CanvasReplace,
    CanvasLibrary,
    CanvasSize,
    HubSimulator,
    HubMenu,
    Welcome,
    Codex,
}

/// What shows a message, and hides it when it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    Screen(Screen),
    Modal(Modal),
}

/// How long an error or a notice may be, in characters. The layout tests draw one of this length wherever it belongs, so a
/// longer one has not been seen to fit.
pub fn message_limit(id: &str) -> usize {
    match id {
        "err.lobby.cannot_start" => 112,
        "err.controls.conflict" => 120,
        "err.canvas.safe_footing" => 104,
        // Eight names.
        "toast.party.notice" => 152,
        // Not an error, but as long as names and spells make it.
        "readout.post.why" => 152,
        _ if id.starts_with("toast.") => 112,
        _ if id.starts_with("err.import.") => 124,
        _ if id.starts_with("err.p2p.") || id.starts_with("err.canvas.") => 96,
        _ if id.starts_with("err.craft.") => 72,
        "err.wardrobe.too_transparent" => 68,
        "err.anvil.too_transparent" => 44,
        _ => 80,
    }
}

/// A text from outside, such as a browser's own words, can be of any length. This is what fits of it.
fn fitted(id: &str, text: &str) -> String {
    let most = message_limit(id);
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let start: String = text.chars().take(most - 1).collect();
    format!("{}…", start.trim_end())
}

/// Where an error belongs, or where a notice is most likely. One that belongs nowhere is never seen, and the layout tests say so.
fn message_owners(id: &str) -> &'static [Owner] {
    use Owner::{Modal as M, Screen as S};
    match id {
        "err.canvas.import_failed" | "err.wardrobe.import_failed" | "err.anvil.import_failed" => {
            return &[M(Modal::ImportCode)];
        }
        "err.canvas.dimensions" => {
            return &[M(Modal::CanvasSize)];
        }
        "readout.post.why" => return &[M(Modal::PostMatch)],
        _ => {}
    }
    if id.starts_with("toast.") {
        return &[
            S(Screen::Title),
            S(Screen::LobbyRoom),
            S(Screen::Spellcraft),
            M(Modal::Party),
        ];
    }
    match id.split('.').nth(1).unwrap_or("") {
        "create" => &[M(Modal::LobbyCreate)],
        "join" => &[M(Modal::LobbyJoin)],
        "p2p" => &[M(Modal::P2pHost), M(Modal::P2pJoin)],
        "import" => &[M(Modal::ImportCode)],
        "lobby" => &[S(Screen::LobbyRoom)],
        "canvas" => &[S(Screen::WorldCanvas)],
        "wardrobe" => &[S(Screen::PixelWardrobe)],
        "anvil" => &[M(Modal::Anvil)],
        "craft" => &[S(Screen::Spellcraft)],
        "party" => &[M(Modal::Party)],
        "controls" => &[M(Modal::Settings)],
        _ => &[],
    }
}

impl Modal {
    pub fn id(self) -> FixedId {
        match self {
            Modal::LobbyCreate => ids::MODAL_LOBBY_CREATE,
            Modal::LobbyJoin => ids::MODAL_LOBBY_JOIN,
            Modal::P2pHost => ids::MODAL_P2P_HOST,
            Modal::P2pJoin => ids::MODAL_P2P_JOIN,
            Modal::Pause => ids::MODAL_PAUSE,
            Modal::Settings => ids::MODAL_SETTINGS,
            Modal::PostMatch => ids::MODAL_POST_MATCH,
            Modal::ShareCode => ids::MODAL_SHARE_CODE,
            Modal::ImportCode => ids::MODAL_IMPORT_CODE,
            Modal::ConfirmDiscard => ids::MODAL_CONFIRM_DISCARD,
            Modal::ConfirmForfeit => ids::MODAL_CONFIRM_FORFEIT,
            Modal::Party => ids::MODAL_PARTY,
            Modal::Anvil => ids::MODAL_ANVIL,
            Modal::Stamp => ids::MODAL_STAMP,
            Modal::CanvasReplace => ids::MODAL_CANVAS_REPLACE,
            Modal::CanvasLibrary => ids::MODAL_CANVAS_LIBRARY,
            Modal::CanvasSize => ids::MODAL_CANVAS_SIZE,
            Modal::HubSimulator => ids::MODAL_HUB_SIMULATOR,
            Modal::HubMenu => ids::MODAL_HUB_MENU,
            Modal::Welcome => ids::MODAL_WELCOME,
            Modal::Codex => ids::MODAL_CODEX,
        }
    }

    /// The control `Escape` activates.
    fn escape(self) -> FixedId {
        match self {
            Modal::LobbyCreate => ids::BTN_CREATE_CANCEL,
            Modal::LobbyJoin => ids::BTN_JOIN_CANCEL,
            Modal::P2pHost => ids::BTN_P2P_CLOSE,
            Modal::P2pJoin => ids::BTN_P2P_CANCEL,
            Modal::Pause => ids::BTN_PAUSE_RESUME,
            Modal::Settings => ids::BTN_SETTINGS_CLOSE,
            Modal::PostMatch => ids::BTN_POST_MAIN_MENU,
            Modal::ShareCode => ids::BTN_SHARE_CLOSE,
            Modal::ImportCode => ids::BTN_IMPORT_CANCEL,
            Modal::ConfirmDiscard => ids::BTN_DISCARD_CANCEL,
            Modal::ConfirmForfeit => ids::BTN_FORFEIT_CANCEL,
            Modal::Party => ids::BTN_PARTY_CLOSE,
            Modal::Anvil => ids::BTN_ANVIL_CANCEL,
            Modal::Stamp => ids::BTN_STAMP_CANCEL,
            Modal::CanvasReplace => ids::BTN_CANVAS_REPLACE_CANCEL,
            Modal::CanvasLibrary => ids::BTN_CANVAS_LIBRARY_CANCEL,
            Modal::CanvasSize => ids::BTN_CANVAS_SIZE_CANCEL,
            Modal::HubSimulator | Modal::HubMenu => ids::BTN_HUB_BACK,
            Modal::Welcome => ids::BTN_WELCOME_SOLO,
            Modal::Codex => ids::BTN_CODEX_CLOSE,
        }
    }
}

/// A service request the model is waiting on (drives `settled`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending {
    Create,
    QuickDuel,
    CraftDuel,
    Join,
    P2pInvite,
    P2pAnswer,
    P2pAccept,
    Concede,
    Start,
    PartyCreate,
    PartyJoin,
}

/// Which editor a share/import/discard modal belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocKind {
    Spellbook,
    Level,
    Skin,
    ItemArt,
    Replay,
}

/// The last clipboard operation requested, so `UiAction::ClipboardFailed` gives honest feedback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClipboardOp {
    Copy(FixedId),
    Paste(FixedId),
}

/// The UI model. Plain data, `Clone`; see the module docs.
#[derive(Clone, Debug)]
pub struct UiModel {
    layout: crate::LayoutMode,
    /// Device-local touch movement mode in `CompactTouch` (`Joystick` default, or classic `Buttons`).
    touch_controls: crate::TouchControlMode,
    /// `sim::buttons` bits currently held via `Role::Hold` touch pads (`CompactTouch` `Buttons` mode).
    holds: u8,
    cat: Arc<Catalog>,
    // Immutable for the catalog's lifetime. Lookup must not re-encode each
    // material grid every time a lobby hint is drawn.
    arena_hashes: Arc<std::sync::OnceLock<Vec<sim::BlobHash>>>,
    screen: Screen,
    modals: Vec<Modal>,
    settings: Settings,
    keybinds: KeyBinds,
    /// Active keybind capture slot (`(action, 0 | 1)`) while waiting for the next input.
    capturing: Option<(KeyAction, u8)>,
    settings_tab: u8,
    profile_name: String,
    profile: profile::Panel,
    visit: welcome::Visit,
    toasts: Vec<(QaId, String, u32)>,
    /// A message that a layout test asked for ([`UiModel::stage_message`]).
    staged: Option<(QaId, String)>,
    /// The server speaks another version than this page. The Lab says so until the page is reloaded.
    outdated: bool,
    /// It refused this page for a room, so no relay room is offered until then.
    rooms_refused: bool,
    /// The host can load the page again (`UiEffect::ReloadPage`).
    pub can_reload: bool,
    /// The browser stores a seat that this page is not in. `false`: the page is on its way back.
    seat_open: Option<bool>,
    /// `Create Room` offers a room without a server. The messages that recommend one ask here too, so none of them
    /// points to a button that isn't there.
    pub(crate) offers_p2p_host: bool,
    /// Whether hosts can choose the Alchemical Storm ([`proto::ALCHEMICAL_STORM_OFFERED`]).
    storm_offered: bool,
    pending: Option<(Pending, u32)>,
    /// Submit-time errors (`err.*` → message), cleared when their form changes or closes.
    errs: BTreeMap<QaId, String>,
    last_rejection: Option<QaId>,
    hovered: Option<QaId>,
    lobby: lobby::LobbyForms,
    room: Option<RoomState>,
    forge: ForgeState,
    anvil: AnvilState,
    canvas: CanvasState,
    wardrobe: WardrobeState,
    hud: HudState,
    replay: ReplayState,
    /// Text of `readout.share.code` while `modal.share_code` is open.
    share: String,
    /// `modal.share_code` opened to explain that a replay is too long to save or share (the
    /// game won't offer a file or code it couldn't re-open); Watch Replay still works.
    share_too_long: bool,
    /// `modal.import_code`: the document kind and the pasted text.
    import: (DocKind, String),
    /// Where an editor returns on save/discard.
    return_to: Screen,
    /// The player's saved spellbooks (persisted).
    codex: Codex,
    lab_reset: u64,
    feedback_active: bool,
    /// Saved World Canvas maps (persisted).
    maps: Vec<docs::LevelDoc>,
    /// Index into `self.maps` of the most recently saved/selected custom map, auto-equipped when
    /// creating a new room.
    preferred_map: Option<usize>,
    /// The saved skin (persisted).
    skin: SkinDoc,
    /// Last clipboard operation, for honest `ClipboardFailed` feedback.
    last_clipboard: Option<ClipboardOp>,
    /// Global persistent party layer (`Party-2`, hub-spec §4).
    party: PartyUiState,
    /// Buttons whose meaning just changed in place stay dimmed and inert until their timer hits 0.
    meaning_pause: BTreeMap<QaId, u32>,
    /// Target of a kick this player just requested (`"seat:<k>"` or `"member:<id>"`, with TTL ms),
    /// so row shifts caused solely by the player's own kick do not pause the next row.
    own_kick_target: Option<(String, u32)>,
    /// Bumped by every mutating method; keys the cached view snapshots.
    view_gen: Cell<u64>,
    view_cache: RefCell<Option<(u64, Arc<UiSnapshot>)>>,
    screen_cache: RefCell<Option<(u64, Arc<UiSnapshot>)>>,
    /// Cached static spellbook HUD tooltips (keyed by `(Spellbook, live)`).
    hud_tooltip_cache: RefCell<Option<hud::HudBookTooltips>>,
}

/// Milliseconds a button stays dimmed and inert after an external event changes its meaning in place.
pub const MEANING_CHANGE_PAUSE_MS: u32 = 600;

/// Semantic target/meaning of a control in place, set explicitly via [`UiNode::target`] on
/// controls whose action or acted-upon person/seat can change from outside.
pub fn control_meaning(node: &UiNode) -> Option<&str> {
    matches!(node.role, Role::Button | Role::Toggle | Role::Select)
        .then(|| node.target.as_deref())
        .flatten()
}

/// Whether `action` is an external or asynchronous update that may change a visible button's
/// meaning in place without the player having just asked for that change.
fn may_change_button_meaning(action: &UiAction) -> bool {
    match action {
        UiAction::Click(_)
        | UiAction::Hold { .. }
        | UiAction::Hover(_)
        | UiAction::Inspect(_)
        | UiAction::Type { .. }
        | UiAction::Select { .. }
        | UiAction::Key(_)
        | UiAction::Drag { .. }
        | UiAction::Canvas { .. }
        | UiAction::Rebind { .. }
        | UiAction::CaptureInput(_)
        | UiAction::Unbind { .. }
        | UiAction::ResetBinds
        | UiAction::Tick { .. }
        | UiAction::HudFacts(_)
        | UiAction::Watchers(_)
        | UiAction::Transport(_)
        | UiAction::CameraFree(_)
        | UiAction::CanvasReadout { .. }
        | UiAction::ReplayFacts(_) => false,
        UiAction::RoomJoined { .. }
        | UiAction::LobbyChanged(_)
        | UiAction::ResumeWatch
        | UiAction::JoinFailed(_)
        | UiAction::MatchBuildFailed(_)
        | UiAction::TrialUnconfirmed(_)
        | UiAction::LateReturn
        | UiAction::RoomReplacedInAnotherTab
        | UiAction::ReturnFailed { .. }
        | UiAction::CreateFailed
        | UiAction::Outdated
        | UiAction::ClaimTokens(_)
        | UiAction::LevelName { .. }
        | UiAction::P2p(_)
        | UiAction::Profile(_)
        | UiAction::Saved { .. }
        | UiAction::Loaded { .. }
        | UiAction::ClipboardFailed
        | UiAction::ContinuingMatch(_)
        | UiAction::TrialEnded(_)
        | UiAction::MatchOver(_)
        | UiAction::ReplayDownloadStarted
        | UiAction::ReplayExported(_)
        | UiAction::ReplayTooLongToShare
        | UiAction::ReplayImportFailed(_)
        | UiAction::Party(_)
        | UiAction::TrySpell(_) => true,
    }
}

/// Whether `Create Room` offers a room without a server. `true` brings the button back, and with it every message that
/// recommends it. Joining such a room with a link or a code works either way.
pub const P2P_HOST_OFFERED: bool = false;

/// What a player reads wherever the server speaks another version than this page.
pub(crate) const OUTDATED: &str = if cfg!(target_arch = "wasm32") {
    "This page is out of date. Reload it to play online."
} else {
    "This version is out of date. Update the game to play online."
};

/// The same between two players without a server: either of them can have the older page. What the guest reads.
pub(crate) const OTHER_VERSION: &str = if cfg!(target_arch = "wasm32") {
    "You and the host have different versions. Both of you should reload the page and try again."
} else {
    "You and the host have different versions. Both of you should update the game and try again."
};
/// What the host reads.
pub(crate) const GUEST_OTHER_VERSION: &str = if cfg!(target_arch = "wasm32") {
    "You and your guest have different versions. Both of you should reload the page and try again."
} else {
    "You and your guest have different versions. Both of you should update the game and try again."
};

impl UiModel {
    /// A fresh model on the title screen. `profile_seed` picks the default display name
    /// (`Artificer-XXXX`); the shell passes something stable per install.
    pub fn new(cat: Arc<Catalog>, profile_seed: u32) -> UiModel {
        let codex = Codex::fresh(&cat);
        let skin = cat
            .skins
            .first()
            .map(|(_, s)| s.clone())
            .unwrap_or_else(|| SkinDoc::preset(0));
        UiModel {
            arena_hashes: Default::default(),
            layout: crate::LayoutMode::Desktop,
            touch_controls: crate::TouchControlMode::default(),
            holds: 0,
            screen: Screen::Title,
            modals: Vec::new(),
            settings: Settings::default(),
            keybinds: KeyBinds::defaults(),
            capturing: None,
            settings_tab: 0,
            profile: profile::Panel::new(profile_seed),
            visit: Default::default(),
            profile_name: format!("Artificer-{:04}", profile_seed % 10_000),
            toasts: Vec::new(),
            staged: None,
            outdated: false,
            rooms_refused: false,
            can_reload: cfg!(target_arch = "wasm32"),
            seat_open: None,
            offers_p2p_host: P2P_HOST_OFFERED,
            storm_offered: proto::ALCHEMICAL_STORM_OFFERED,
            pending: None,
            errs: BTreeMap::new(),
            last_rejection: None,
            hovered: None,
            lobby: lobby::LobbyForms::default(),
            room: None,
            forge: ForgeState::default(),
            anvil: AnvilState::default(),
            canvas: CanvasState::new(),
            wardrobe: WardrobeState::new(skin.clone()),
            hud: HudState::default(),
            replay: ReplayState::default(),
            share: String::new(),
            share_too_long: false,
            import: (DocKind::Spellbook, String::new()),
            return_to: Screen::Title,
            codex,
            lab_reset: 0,
            feedback_active: false,
            maps: Vec::new(),
            preferred_map: None,
            skin,
            last_clipboard: None,
            party: PartyUiState::default(),
            meaning_pause: BTreeMap::new(),
            own_kick_target: None,
            cat,
            view_gen: Cell::new(0),
            view_cache: RefCell::new(None),
            screen_cache: RefCell::new(None),
            hud_tooltip_cache: RefCell::new(None),
        }
    }

    fn bump_view(&mut self) {
        self.view_gen.set(self.view_gen.get().wrapping_add(1));
    }

    /// Effects to run once at startup: load persisted settings and documents.
    pub fn boot(&self) -> Vec<UiEffect> {
        let mut keys = vec![
            keys::DISPLAY_NAME.to_owned(),
            keys::SETTINGS.to_owned(),
            keys::AUDIO.to_owned(),
            keys::VISUALS.to_owned(),
            keys::TOUCH_CONTROLS.to_owned(),
            keys::KEYBINDS.to_owned(),
            keys::SKIN.to_owned(),
            keys::PORTABLE_SETTINGS.to_owned(),
            keys::CODEX.to_owned(),
        ];
        keys.extend((0..8).map(|i| format!("{}{i}", keys::MAP_PREFIX)));
        keys.into_iter()
            .map(|key| UiEffect::Storage(crate::StorageOp::Load { key }))
            .collect()
    }

    // --- Read access for shells and walkers.

    /// Only this flag crosses the feedback overlay boundary. No draft,
    /// submission status or entered text belongs in a game snapshot.
    pub fn set_feedback_active(&mut self, active: bool) {
        if active && !self.feedback_active {
            self.holds = 0;
        }
        if self.feedback_active != active {
            self.feedback_active = active;
            self.bump_view();
        }
    }

    pub fn feedback_active(&self) -> bool {
        self.feedback_active
    }

    pub fn catalog(&self) -> &Catalog {
        &self.cat
    }
    pub fn screen(&self) -> Screen {
        self.screen
    }
    pub fn modals(&self) -> &[Modal] {
        &self.modals
    }
    pub fn settings(&self) -> &Settings {
        &self.settings
    }
    pub fn keybinds(&self) -> &KeyBinds {
        &self.keybinds
    }
    pub fn keybinds_mut(&mut self) -> &mut KeyBinds {
        self.bump_view();
        &mut self.keybinds
    }
    /// The `(action, slot)` currently awaiting a key/mouse press in Settings → Controls, if any.
    pub fn capturing(&self) -> Option<(KeyAction, u8)> {
        self.capturing
    }
    /// Loads persisted `artificers.keys.v1` overrides JSON into the active binding table. Never
    /// fails; conflict notices are surfaced on `err.controls.conflict`.
    pub fn load_keybinds_json(&mut self, raw: &str) {
        self.bump_view();
        let (binds, notices) = KeyBinds::from_json_overrides(raw);
        self.keybinds = binds;
        self.capturing = None;
        if notices.is_empty() {
            self.errs.remove(&ids::ERR_CONTROLS_CONFLICT.id());
        } else {
            // The table shows every key as it is now. The first line says why, the rest is a number.
            let more = match notices.len() - 1 {
                0 => String::new(),
                n => format!(" · {n} more"),
            };
            self.errs.insert(
                ids::ERR_CONTROLS_CONFLICT.id(),
                format!("{}{more}", notices[0]),
            );
        }
    }
    /// Tolerantly loads persisted `artificers.audio.v1` JSON into the active audio settings.
    pub fn load_audio_json(&mut self, raw: &str) {
        self.settings.apply_audio_json(raw);
        self.bump_view();
    }
    /// Tolerantly loads persisted `artificers.visuals.v1` JSON into the active visuals/a11y settings.
    pub fn load_visuals_json(&mut self, raw: &str) {
        self.settings.apply_visuals_json(raw);
        self.bump_view();
    }
    pub fn room(&self) -> Option<&RoomState> {
        self.room.as_ref()
    }
    pub fn hud_facts(&self) -> &crate::HudFacts {
        &self.hud.facts
    }
    pub fn level_doc(&self) -> &docs::LevelDoc {
        &self.canvas.doc
    }
    pub fn level_physics_running(&self) -> bool {
        self.canvas.physics
    }
    /// Committed artwork for a local preview, independent of any unsaved draft.
    pub fn saved_skin_doc(&self) -> &SkinDoc {
        &self.skin
    }

    pub fn skin_doc(&self) -> &SkinDoc {
        &self.wardrobe.doc
    }
    /// The saved list of spellbooks, without an unsaved draft.
    pub fn codex(&self) -> &Codex {
        &self.codex
    }
    pub fn saved_maps(&self) -> &[docs::LevelDoc] {
        &self.maps
    }
    fn starter_arena(&self, hash: sim::BlobHash) -> Option<&(String, docs::LevelDoc)> {
        let keys = self.arena_hashes.get_or_init(|| {
            self.cat
                .arenas
                .iter()
                .map(|(_, d)| sim::BlobHash::of(&d.to_bytes()))
                .collect()
        });
        self.cat.arenas.get(keys.iter().position(|h| *h == hash)?)
    }

    /// Looks up a starter arena or saved custom map by its `LevelDoc::to_bytes()` hash.
    pub fn level_doc_by_hash(&self, hash: sim::BlobHash) -> Option<&docs::LevelDoc> {
        self.starter_arena(hash).map(|(_, d)| d).or_else(|| {
            self.maps
                .iter()
                .find(|d| sim::BlobHash::of(&d.to_bytes()) == hash)
        })
    }
    pub fn pending(&self) -> Option<Pending> {
        self.pending.map(|p| p.0)
    }
    /// The `err.*` id the last `update` surfaced for a rejected action, if any (UI-3).
    pub fn last_rejection(&self) -> Option<&QaId> {
        self.last_rejection.as_ref()
    }
    /// The editors and live session hold no state that should survive a return to the title
    /// (UI-6): no modal, no room, no match, no running physics.
    pub fn leaks(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.modals.is_empty() {
            out.push(format!("open modals {:?}", self.modals));
        }
        if self.room.is_some() {
            out.push("live room".into());
        }
        if self.hud.active {
            out.push("running match".into());
        }
        if self.replay.active {
            out.push("active replay viewer".into());
        }
        if self.canvas.physics {
            out.push("World Canvas physics running".into());
        }
        if self.pending.is_some() {
            out.push(format!("pending {:?}", self.pending));
        }
        if !self.errs.is_empty() {
            out.push(format!(
                "stale errors {:?}",
                self.errs.keys().collect::<Vec<_>>()
            ));
        }
        if self.holds != 0 {
            out.push(format!("held touch buttons {:#x}", self.holds));
        }
        if let Some((act, slot)) = self.capturing {
            out.push(format!("active keybind capture {act:?}[{slot}]"));
        }
        out
    }

    /// Options of a `Select` or `Slider` node: `(label, enabled)`. Empty for other nodes.
    pub fn options(&self, id: &QaId) -> Vec<(String, bool)> {
        let s = |v: &[&str]| v.iter().map(|o| ((*o).to_owned(), true)).collect();
        let nums = |lo: u8, hi: u8, step: u8| {
            (lo..=hi)
                .step_by(usize::from(step))
                .map(|n| (n.to_string(), true))
                .collect()
        };
        match id.as_str() {
            "slider.settings.master"
            | "slider.settings.music"
            | "slider.settings.sfx"
            | "slider.settings.ambience"
            | "slider.settings.ui" => nums(0, 100, 10),
            "slider.settings.outline_width" => nums(1, 2, 1),
            "select.combo.lesson" | "select.combo.rune" if self.swapping() => self.swap_options(id),
            "select.combo.lesson" => self.lesson_options(),
            "select.settings.scale" => s(docs::SCALE_OPTIONS),
            "select.settings.colorblind" => s(docs::COLORBLIND_OPTIONS),
            _ => self
                .lobby_options(id)
                .or_else(|| self.forge_options(id))
                .or_else(|| self.anvil_options(id))
                .or_else(|| self.canvas_options(id))
                .or_else(|| self.hud_options(id))
                .or_else(|| self.replay_options(id))
                .unwrap_or_default(),
        }
    }

    // ---------------------------------------------------------------------------------------
    // update

    /// The only way state changes (tech §10.1).
    pub fn update(&mut self, action: UiAction) -> Vec<UiEffect> {
        // A no-op Tick (no toasts, pending request, pass confirm or party countdown) leaves the
        // snapshot identical; `tick` bumps only when it changes something.
        let before_ctx = (self.screen, self.modals.last().copied());
        let unsolicited_open = self.pending.is_none()
            && may_change_button_meaning(&action)
            && !matches!(
                action,
                UiAction::ReplayExported(_)
                    | UiAction::ReplayTooLongToShare
                    | UiAction::Saved { .. }
                    | UiAction::Loaded { .. }
            );
        let before_controls = may_change_button_meaning(&action).then(|| {
            let snap = self.view_arc();
            snap.nodes
                .iter()
                .filter(|(id, n)| n.enabled || self.meaning_pause.contains_key(*id))
                .filter_map(|(id, n)| control_meaning(n).map(|m| (id.clone(), m.to_owned())))
                .collect::<BTreeMap<QaId, String>>()
        });
        let is_tick = matches!(action, UiAction::Tick { .. });
        if !is_tick {
            self.bump_view();
        }
        self.last_rejection = None;
        let screen_before = self.screen;
        let out = match action {
            UiAction::Click(id) => {
                if self.actionable(&id) {
                    self.click(&id)
                } else {
                    self.disabled_button(&id);
                    Vec::new()
                }
            }
            UiAction::Hold { id, down } => {
                if let Some(bit) = hold_bit(&id) {
                    if down {
                        if self.actionable(&id) {
                            self.holds |= bit;
                        }
                    } else {
                        self.holds &= !bit;
                    }
                }
                Vec::new()
            }
            UiAction::Rebind { action, slot } => {
                self.start_rebind(action, slot);
                Vec::new()
            }
            UiAction::CaptureInput(input) => self.capture_input(input),
            UiAction::Unbind { action, slot } => self.unbind_key(action, slot),
            UiAction::ResetBinds => self.reset_keybinds(),
            UiAction::Hover(id) => {
                if self.visible_node(&id).is_some() {
                    self.hovered = Some(id);
                }
                Vec::new()
            }
            UiAction::Inspect(id) => {
                self.forge.asked = id.filter(|id| {
                    id.as_str().starts_with("card.craft.rune.") && self.actionable(id)
                });
                Vec::new()
            }
            UiAction::Type { id, text } => {
                match self.visible_node(&id) {
                    Some(n) if n.enabled && n.role == Role::TextInput => self.type_text(&id, text),
                    _ => {}
                }
                Vec::new()
            }
            UiAction::Select { id, option } => {
                let ok = self
                    .visible_node(&id)
                    .is_some_and(|n| n.enabled && matches!(n.role, Role::Select | Role::Slider))
                    && self
                        .options(&id)
                        .iter()
                        .any(|(o, enabled)| *enabled && *o == option);
                if ok {
                    self.select(&id, &option)
                } else {
                    Vec::new()
                }
            }
            // Closes the explanation first, before it leaves the Workshop.
            UiAction::Key(key) if key == "Escape" && self.forge.asked.take().is_some() => {
                Vec::new()
            }
            UiAction::Key(key) => self.key(&key),
            UiAction::Drag { from, to } => {
                if (self.actionable(&from) || self.carried_rune(&from))
                    && self.visible_node(&to).is_some()
                {
                    self.drag(&from, &to)
                } else {
                    Vec::new()
                }
            }
            UiAction::Canvas { id, op } => {
                if self.actionable(&id) {
                    self.canvas_op(&id, op)
                } else {
                    Vec::new()
                }
            }
            UiAction::Tick { dt_ms } => self.tick(dt_ms),
            UiAction::RoomJoined { lobby, seat } => {
                let mut out = self.room_joined(*lobby, seat);
                out.extend(self.party_on_room_joined());
                out
            }
            UiAction::LobbyChanged(lobby) => {
                let guest = self.room.as_ref().is_some_and(|r| !r.is_admin());
                let out = self.lobby_changed(*lobby);
                let host = self
                    .room
                    .as_ref()
                    .is_some_and(|r| r.is_admin() && !r.lobby.started);
                if guest && host {
                    self.toast(
                        ids::TOAST_LOBBY_HOST_LEFT,
                        "The host left · You are the host now",
                    );
                }
                out
            }
            UiAction::CameraFree(free) => {
                self.hud.free = free;
                Vec::new()
            }
            UiAction::ResumeWatch => self.watch_party_game(),
            UiAction::Watchers(names) => {
                self.hud.watchers = names;
                Vec::new()
            }
            UiAction::JoinFailed(code) => self.join_failed(code),
            UiAction::MatchBuildFailed(why) => {
                self.pending = None;
                let out = self.go_title();
                self.toast(
                    ids::TOAST_LOBBY_HOST_LEFT,
                    &format!("The match could not start: {why}"),
                );
                out
            }
            UiAction::TrialUnconfirmed(room) => {
                let out = self.go_title();
                self.party.trial_ended(room);
                self.toast(
                    ids::TOAST_LOBBY_UNCONFIRMED,
                    "This match couldn't be confirmed and ended without a result.",
                );
                out
            }
            UiAction::LateReturn => {
                self.late_return_notice();
                Vec::new()
            }
            UiAction::RoomReplacedInAnotherTab => {
                self.pending = None;
                // The player sits in the party's room as before, so it stays the party's.
                self.party.shared_room = None;
                let out = self.leave_replaced_room();
                self.toast(ids::TOAST_LOBBY_HOST_LEFT, "Room is open in another tab");
                out
            }
            UiAction::ReturnFailed { over } => {
                let why = if over {
                    "That game is over"
                } else {
                    "Couldn't get back in. Try again."
                };
                self.toast(ids::TOAST_LOBBY_HOST_LEFT, why);
                Vec::new()
            }
            UiAction::CreateFailed => self.create_failed(),
            UiAction::Outdated => self.outdated(),
            UiAction::Transport(t) => {
                if let Some(r) = &mut self.room {
                    r.net = Some(t);
                }
                self.hud.net = Some(t);
                Vec::new()
            }
            UiAction::ClaimTokens(t) => {
                if let Some(r) = &mut self.room {
                    r.claim_tokens = t;
                }
                Vec::new()
            }
            UiAction::LevelName { hash, name } => {
                self.level_name_received(hash, name);
                Vec::new()
            }
            UiAction::P2p(ev) => self.p2p_event(ev),
            UiAction::Profile(event) => self.profile_event(event),
            UiAction::Saved { .. } => Vec::new(),
            UiAction::Loaded { key, bytes } => {
                self.loaded(&key, bytes.as_deref());
                Vec::new()
            }
            UiAction::ClipboardFailed => {
                self.clipboard_failed();
                Vec::new()
            }
            UiAction::HudFacts(f) => {
                self.hud.facts = *f;
                self.hud_facts_updated();
                Vec::new()
            }
            UiAction::ContinuingMatch(facts) => self.match_continues(*facts),
            UiAction::TrialEnded(outcome) => {
                // The user may still be on the title screen when a saved
                // seat returns. No players or scores can be inferred here.
                let mut out = self.go_title();
                self.screen = Screen::Match { sandbox: false };
                self.hud.begin(false);
                self.hud.result_only = true;
                let facts = crate::PostMatchFacts {
                    outcome: Some(outcome),
                    gave_up: false,
                    why: None,
                    rows: Vec::new(),
                    highlight: Some("The trial ended while you were reconnecting.".into()),
                    cast_log: Vec::new(),
                    has_replay: false,
                    knockout_without_line: false,
                };
                self.replay_on_match_over(&facts);
                out.extend(self.match_over(facts));
                out
            }
            UiAction::MatchOver(facts) => {
                self.hud.continuing = false;
                self.replay_on_match_over(&facts);
                self.match_over(*facts)
            }
            UiAction::ReplayFacts(facts) => {
                self.replay_facts_updated(*facts);
                Vec::new()
            }
            UiAction::ReplayDownloadStarted => {
                self.toast(ids::TOAST_REPLAY_NOTICE, "Replay download requested");
                Vec::new()
            }
            UiAction::ReplayExported(code) => {
                self.replay_exported(code);
                Vec::new()
            }
            UiAction::ReplayTooLongToShare => {
                self.share.clear();
                self.share_too_long = true;
                self.open(Modal::ShareCode);
                Vec::new()
            }
            UiAction::ReplayImportFailed(msg) => {
                self.replay_import_failed(msg);
                Vec::new()
            }
            UiAction::CanvasReadout { id, value } => {
                if id == ids::CANVAS_CRAFT_TESTBOX.id() {
                    self.forge.testbox_readout = Some(value);
                } else if id == ids::CANVAS_CANVAS_LEVEL.id() {
                    self.canvas.readout = Some(value);
                } else if id == ids::CANVAS_HUD_WORLD.id() {
                    self.hud.readout = Some(value);
                }
                Vec::new()
            }
            UiAction::Party(ev) => self.party_event(ev),
            UiAction::TrySpell(fragment) => {
                self.try_spell_link(&fragment);
                Vec::new()
            }
        };
        let mut out = out;
        if !is_tick {
            self.bump_view();
        }
        if self.screen != screen_before {
            if screen_before == Screen::Spellcraft && self.swapping() {
                self.cancel_swap();
            }
            if self.profile.session_only
                && matches!(
                    self.screen,
                    Screen::WorldCanvas | Screen::PixelWardrobe | Screen::Spellcraft
                )
            {
                self.toast(
                    ids::TOAST_PROFILE_NOTICE,
                    if self.profile.needs_update {
                        "Reload to update · edits stay in this tab"
                    } else if self.profile.session_without_backup() {
                        "Session only · edits last until you quit"
                    } else {
                        "Session only · Back up in Settings / Profile"
                    },
                );
            }
            out.extend(self.party_on_screen_changed());
        }
        // Clear previous match's Cast Log when a fresh match starts (§2).
        if matches!(self.screen, Screen::Match { .. })
            && !matches!(screen_before, Screen::Match { .. })
        {
            self.replay_on_match_start();
        }
        // Holds release on screen change, modal open, layout change, Joystick mode, or when the pad is disabled.
        if self.screen != screen_before
            || self.layout != crate::LayoutMode::CompactTouch
            || self.touch_controls != crate::TouchControlMode::Buttons
            || !matches!(self.screen, Screen::Match { .. })
            || !self.modals.is_empty()
            || !self.can_move()
        {
            self.holds = 0;
        }
        self.party_track_launch(&out);
        for eff in &out {
            match eff {
                UiEffect::Lobby(proto::LobbyOp::Kick(seat)) => {
                    if let Some(r) = &self.room {
                        self.own_kick_target =
                            Some((format!("seat:{}", r.seat_key(usize::from(seat.0))), 2_000));
                    }
                }
                UiEffect::Party(crate::PartyOp::Kick(member)) => {
                    self.own_kick_target = Some((format!("member:{}", member.0), 2_000));
                }
                _ => {}
            }
        }
        let after_ctx = (self.screen, self.modals.last().copied());
        if after_ctx != before_ctx {
            let mut changed = !self.meaning_pause.is_empty();
            self.meaning_pause.clear();
            self.own_kick_target = None;
            if unsolicited_open && after_ctx.1.is_some() && after_ctx.1 != before_ctx.1 {
                let after = self.view_arc();
                for (id, n) in &after.nodes {
                    if n.enabled && n.role == Role::Button {
                        self.meaning_pause
                            .insert(id.clone(), MEANING_CHANGE_PAUSE_MS);
                        changed = true;
                    }
                }
            }
            if changed {
                self.bump_view();
            }
        } else if let Some(before) = before_controls {
            let after = self.view_arc();
            let prev_len = self.meaning_pause.len();
            self.meaning_pause
                .retain(|id, _| after.nodes.contains_key(id));
            let mut paused = self.meaning_pause.len() != prev_len;
            let after_targets: BTreeSet<&str> =
                after.nodes.values().filter_map(control_meaning).collect();
            let removed_targets: BTreeSet<&str> = before
                .values()
                .map(String::as_str)
                .filter(|t| !after_targets.contains(*t))
                .collect();
            let own_kick_landed = self
                .own_kick_target
                .as_ref()
                .is_some_and(|(k, _)| !after_targets.contains(k.as_str()));
            let own_shift_prefix = (own_kick_landed && removed_targets.len() == 1)
                .then(|| self.own_kick_target.as_ref().map(|(k, _)| k.as_str()))
                .flatten()
                .filter(|k| removed_targets.contains(*k))
                .and_then(|k| k.split_once(':').map(|(p, _)| p))
                .map(str::to_owned);
            if own_kick_landed {
                self.own_kick_target = None;
            }
            for (id, n) in &after.nodes {
                // Lobby Kick keeps press-time binding (`Press::control_meaning`) and the server's
                // `Moved.by` guard, so rapid bot removal takes no 600 ms rest.
                if id.as_str().starts_with("btn.lobby.kick.") {
                    continue;
                }
                if !(n.enabled || self.meaning_pause.contains_key(id)) {
                    continue;
                }
                if let Some(now) = control_meaning(n)
                    && let Some(was) = before.get(id)
                    && was != now
                {
                    if let Some(prefix) = &own_shift_prefix
                        && was.split_once(':').map(|(p, _)| p) == Some(prefix.as_str())
                        && now.split_once(':').map(|(p, _)| p) == Some(prefix.as_str())
                    {
                        continue;
                    }
                    self.meaning_pause
                        .insert(id.clone(), MEANING_CHANGE_PAUSE_MS);
                    paused = true;
                }
            }
            if paused {
                self.bump_view();
            }
        }
        out
    }

    fn visible_node(&self, id: &QaId) -> Option<UiNode> {
        self.view().nodes.get(id).cloned()
    }

    /// Some disabled controls can explain what the player can do next.
    /// This never dispatches the disabled action.
    fn disabled_button(&mut self, id: &QaId) {
        if *id == ids::BTN_COMBO_USE.id() && self.modals.is_empty() && self.swapping() {
            self.explain_swap_cost();
        } else {
            self.disabled_cast_selection(id);
        }
    }

    fn actionable(&self, id: &QaId) -> bool {
        self.visible_node(id).is_some_and(|n| n.enabled)
    }

    fn tick(&mut self, dt: u32) -> Vec<UiEffect> {
        let changed = !self.toasts.is_empty()
            || !self.meaning_pause.is_empty()
            || self.hud.pass_confirm_ms > 0
            || self.pending.is_some()
            || self.party.follow.is_some();
        if changed {
            self.bump_view();
        }
        for t in &mut self.toasts {
            t.2 = t.2.saturating_sub(dt);
        }
        self.toasts.retain(|t| t.2 > 0);
        for ms in self.meaning_pause.values_mut() {
            *ms = ms.saturating_sub(dt);
        }
        self.meaning_pause.retain(|_, ms| *ms > 0);
        if let Some((_, ms)) = &mut self.own_kick_target {
            *ms = ms.saturating_sub(dt);
            if *ms == 0 {
                self.own_kick_target = None;
            }
        }
        self.hud_tick(dt);
        if let Some(room) = self.room.as_mut().filter(|r| r.map_due_ms > 0) {
            room.map_due_ms = room.map_due_ms.saturating_sub(dt);
            if room.map_due_ms == 0 {
                self.bump_view();
            }
        }
        let mut out = self.party_tick(dt);
        if let Some((p, waited)) = self.pending {
            let waited = waited.saturating_add(dt);
            self.pending = Some((p, waited));
            if waited
                >= if self.party.watching.is_some() && p == Pending::Join {
                    90_000
                } else {
                    PENDING_TIMEOUT_MS
                }
            {
                out.extend(self.pending_timed_out(p));
            }
        }
        if changed {
            self.bump_view();
        }
        out
    }

    fn pending_timed_out(&mut self, p: Pending) -> Vec<UiEffect> {
        self.pending = None;
        match p {
            Pending::Create | Pending::QuickDuel | Pending::CraftDuel => self.create_failed(),
            Pending::Join if self.party.watching.is_some() => {
                self.join_failed(proto::ErrorCode::RateLimited)
            }
            Pending::Join => self.join_failed(proto::ErrorCode::RoomNotFound),
            Pending::P2pInvite | Pending::P2pAnswer | Pending::P2pAccept => {
                self.p2p_event(crate::P2pEvent::Failed(crate::P2pError::IceFailed))
            }
            Pending::Start => {
                self.reject(
                    ids::ERR_LOBBY_CANNOT_START,
                    "The room did not start the match",
                );
                Vec::new()
            }
            Pending::Concede => {
                // No answer: leave locally rather than strand the player.
                self.go_title()
            }
            Pending::PartyCreate | Pending::PartyJoin => self.party_event(
                crate::PartyUiEvent::Failed("Party relay timed out — try again".into()),
            ),
        }
    }

    fn set_pending(&mut self, p: Pending) {
        self.pending = Some((p, 0));
    }

    /// Records a rejection: shows `err` with `msg` and remembers it for UI-3.
    fn reject(&mut self, err: FixedId, msg: impl Into<String>) {
        self.errs.insert(err.id(), fitted(err.0, &msg.into()));
        self.last_rejection = Some(err.id());
    }

    /// Marks a rejection whose message is a derived (always-visible-when-failing) node.
    fn reject_derived(&mut self, err: QaId) {
        self.last_rejection = Some(err);
    }

    fn clear_errs(&mut self, prefix: &str) {
        self.errs.retain(|k, _| !k.as_str().starts_with(prefix));
    }

    fn late_return_notice(&mut self) {
        self.toast(
            ids::TOAST_LOBBY_LATE_RETURN,
            "It's too late to rejoin this match.",
        );
    }

    pub fn set_seat_open(&mut self, open: Option<bool>) {
        if self.seat_open != open {
            self.seat_open = open;
            self.bump_view();
        }
    }

    /// The way back from the Lab, whether another tab plays or nobody. A party's countdown and an outdated page
    /// come first. Its running match can still be watched.
    fn view_seat_open(&self, v: &mut View) -> bool {
        let Some(ready) = self.seat_open.filter(|_| {
            self.screen == Screen::Title && !self.outdated && !self.party_counts_down()
        }) else {
            return false;
        };
        let line = UiNode::new(Role::Panel, "Game Open").val("You have a game open");
        v.put(ids::PANEL_SEAT_OPEN, line);
        let button = UiNode::new(Role::Button, "Play here").on(ready);
        v.put(ids::BTN_SEAT_RETURN, button);
        if self.can_watch() {
            v.put(ids::BTN_PARTY_WATCH, UiNode::new(Role::Button, "Watch"));
        }
        true
    }

    /// Another try is no use before that. The desktop game has no page to load, so it can try again: the
    /// server may have been the older one, for a moment.
    fn must_reload(&self) -> bool {
        self.rooms_refused && self.can_reload
    }

    /// Nothing that needs a relay room works any more until the page is loaded again.
    fn room_refused_for_version(&mut self) {
        self.outdated = true;
        self.rooms_refused = true;
        self.party.follow = None;
    }

    /// Making a room says it in its own window. A page that comes back to its seat has none open.
    fn outdated(&mut self) -> Vec<UiEffect> {
        self.room_refused_for_version();
        if self.pending() == Some(Pending::Create) {
            let out = self.create_failed();
            self.reject(ids::ERR_CREATE_SERVER_FAILED, OUTDATED);
            return out;
        }
        // In the Lab the line stands anyway. For a few seconds more it lay over a window's buttons.
        if self.screen != Screen::Title {
            self.toast(ids::TOAST_LOBBY_OUTDATED, OUTDATED);
        }
        Vec::new()
    }

    fn toast(&mut self, id: FixedId, text: &str) {
        self.toasts.retain(|t| t.0 != id.id());
        let long = [
            ids::TOAST_LOBBY_HOST_LEFT,
            ids::TOAST_LOBBY_LATE_RETURN,
            ids::TOAST_LOBBY_UNCONFIRMED,
            ids::TOAST_LOBBY_OUTDATED,
        ];
        let ms = if long.contains(&id) {
            LANDING_MS
        } else {
            TOAST_MS
        };
        self.toasts.push((id.id(), fitted(id.0, text), ms));
    }

    /// For a watcher back in the Lab, in the place of the party's short notices.
    fn landing_notice(&mut self, text: &str) {
        self.toast(ids::TOAST_PARTY_NOTICE, text);
        if let Some(toast) = self.toasts.last_mut() {
            toast.2 = LANDING_MS;
        }
    }

    pub(super) fn copy_effect(
        &mut self,
        toast: FixedId,
        ok_msg: &str,
        text: String,
    ) -> Vec<UiEffect> {
        self.last_clipboard = Some(ClipboardOp::Copy(toast));
        self.toast(toast, ok_msg);
        vec![UiEffect::CopyToClipboard(text)]
    }

    pub(super) fn paste_effect(&mut self, input: FixedId) -> Vec<UiEffect> {
        self.last_clipboard = Some(ClipboardOp::Paste(input));
        vec![UiEffect::PasteFromClipboard(input.id())]
    }

    fn clipboard_failed(&mut self) {
        const COPY_ERR: &str = "Copy failed — select and copy manually";
        let paste_err = if self.layout == crate::LayoutMode::CompactTouch {
            "Paste failed — tap Paste or long-press to paste"
        } else {
            "Paste failed — tap the field and press Ctrl+V"
        };
        match self.last_clipboard.take() {
            Some(ClipboardOp::Copy(toast)) => self.toast(toast, COPY_ERR),
            Some(ClipboardOp::Paste(input)) => match (self.modals.last(), input) {
                (Some(Modal::LobbyJoin), ids::INPUT_JOIN_ROOM_CODE) => {
                    self.reject(ids::ERR_JOIN_INVALID_FORMAT, paste_err);
                }
                (Some(Modal::P2pHost), ids::INPUT_P2P_ANSWER_CODE) => {
                    self.reject(ids::ERR_P2P_INVALID_ANSWER, paste_err);
                }
                (Some(Modal::P2pJoin), ids::INPUT_P2P_INVITE_CODE) => {
                    self.reject(ids::ERR_P2P_INVALID_INVITE, paste_err);
                }
                (Some(Modal::ImportCode), ids::INPUT_IMPORT_CODE) => {
                    let err = match self.import.0 {
                        DocKind::Spellbook => ids::ERR_IMPORT_INVALID_SPELLBOOK,
                        DocKind::Level => ids::ERR_CANVAS_IMPORT_FAILED,
                        DocKind::Skin => ids::ERR_WARDROBE_IMPORT_FAILED,
                        DocKind::ItemArt => ids::ERR_ANVIL_IMPORT_FAILED,
                        DocKind::Replay => ids::ERR_IMPORT_INVALID_REPLAY,
                    };
                    self.reject(err, paste_err);
                }
                (Some(Modal::Party), ids::INPUT_PARTY_CODE) => {
                    self.reject(ids::ERR_PARTY_INVALID_CODE, paste_err);
                }
                _ => {}
            },
            None => match (self.modals.last(), self.screen) {
                (Some(Modal::P2pHost), _) => self.toast(ids::TOAST_P2P_INVITE_COPIED, COPY_ERR),
                (Some(Modal::P2pJoin), _) => self.toast(ids::TOAST_P2P_ANSWER_COPIED, COPY_ERR),
                (Some(Modal::ShareCode), _) => self.toast(ids::TOAST_SHARE_COPIED, COPY_ERR),
                (None, Screen::LobbyRoom) => self.toast(ids::TOAST_LOBBY_COPIED, COPY_ERR),
                _ => {}
            },
        }
    }

    fn open(&mut self, m: Modal) {
        if self.modals.last() != Some(&m) {
            self.modals.push(m);
        }
    }

    fn close(&mut self, m: Modal) {
        self.modals.retain(|&x| x != m);
    }

    /// Another tab plays on. Whoever was at work on a book or a figure keeps it open, and Back leads to the Lab.
    fn leave_replaced_room(&mut self) -> Vec<UiEffect> {
        let editing = matches!(self.screen, Screen::Spellcraft | Screen::PixelWardrobe);
        if !editing || self.return_to != Screen::LobbyRoom {
            return self.go_title();
        }
        self.return_to = Screen::Title;
        let old = self.room.take();
        let mut out = vec![UiEffect::LeaveRoom];
        out.extend(self.party_on_room_left(old));
        out
    }

    /// Back to the title with everything closed (UI-6). The global persistent party stays intact.
    fn go_title(&mut self) -> Vec<UiEffect> {
        let mut out = Vec::new();
        let old_room = self.room.take();
        // Leaving also ends a local session with no room (the Alchemy Lab).
        if old_room.is_some() || self.hud.active || self.party.watching.is_some() {
            out.push(UiEffect::LeaveRoom);
        }
        out.extend(self.party_on_room_left(old_room));
        if self.canvas.physics {
            self.canvas.physics = false;
            if let Some(doc) = self.canvas.pre_test.take() {
                self.canvas.doc = doc;
            }
            self.canvas.readout = None;
            out.push(UiEffect::LevelPhysics { running: false });
        }
        if self.replay.active {
            self.replay.active = false;
            self.replay.facts = crate::ReplayFacts::default();
            out.push(UiEffect::Replay(crate::ReplayOp::Exit));
        }
        self.modals.clear();
        self.errs.clear();
        self.capturing = None;
        self.pending = None;
        self.hud = HudState::default();
        self.screen = Screen::Title;
        self.return_to = Screen::Title;
        out
    }

    fn click(&mut self, id: &QaId) -> Vec<UiEffect> {
        let s = id.as_str();
        // Global.
        if *id == ids::BTN_FEEDBACK_OPEN.id() {
            return self.ask_feedback();
        }
        if *id == ids::BTN_PAGE_RELOAD.id() {
            return vec![UiEffect::ReloadPage];
        }
        if *id == ids::BTN_SEAT_RETURN.id() {
            return vec![UiEffect::ReturnToSeat];
        }
        if *id == ids::BTN_GLOBAL_MUTE.id() {
            self.settings.muted = !self.settings.muted;
            return vec![
                UiEffect::ApplySettings,
                UiEffect::Storage(crate::StorageOp::Save {
                    key: keys::SETTINGS.into(),
                    bytes: self.settings.to_bytes(),
                }),
                UiEffect::Storage(crate::StorageOp::Save {
                    key: keys::AUDIO.into(),
                    bytes: self.settings.audio_to_json().into_bytes(),
                }),
            ];
        }
        match self.modals.last().copied() {
            Some(Modal::Welcome) => return self.welcome_click(id),
            Some(Modal::Settings) => return self.settings_click(id),
            Some(Modal::ShareCode) => return self.share_click(id),
            Some(Modal::ImportCode) => return self.import_click(id),
            Some(Modal::ConfirmDiscard) => return self.discard_click(id),
            Some(Modal::Party) => return self.party_click(id),
            Some(Modal::LobbyCreate | Modal::LobbyJoin | Modal::P2pHost | Modal::P2pJoin) => {
                return self.lobby_modal_click(id);
            }
            Some(Modal::Pause | Modal::ConfirmForfeit) => {
                return self.hud_modal_click(id);
            }
            Some(Modal::PostMatch) => {
                if let Some(eff) = self.post_match_replay_click(id) {
                    return eff;
                }
                return self.hud_modal_click(id);
            }
            Some(Modal::Anvil) => return self.anvil_click(id),
            Some(Modal::Stamp) => return self.stamp_click(id),
            Some(Modal::Codex) => return self.codex_click(id),
            Some(Modal::CanvasReplace) => return self.canvas_replace_click(id),
            Some(Modal::CanvasLibrary) => return self.canvas_library_click(id),
            Some(Modal::CanvasSize) => return self.canvas_size_click(id),
            Some(Modal::HubSimulator | Modal::HubMenu) => return self.lab_action(id),
            None => {}
        }
        if s.starts_with("btn.party.") || s.starts_with("toggle.party.") {
            return self.party_click(id);
        }
        match self.screen {
            Screen::Title => self.lab_action(id),
            Screen::LobbyRoom => self.lobby_click(id),
            Screen::Spellcraft => {
                if *id == ids::BTN_CRAFT_PAINT_ITEM.id() {
                    self.open_anvil()
                } else {
                    self.forge_click(id)
                }
            }
            Screen::WorldCanvas => self.canvas_click(id),
            Screen::PixelWardrobe => self.wardrobe_click(id),
            Screen::Match { .. } => self.hud_click(id),
            Screen::Replay => self.replay_click(id),
        }
    }

    fn local_duel(&mut self, pending: Pending) -> Vec<UiEffect> {
        self.set_pending(pending);
        self.lobby.creating = None;
        vec![UiEffect::CreateRoom {
            name: self.profile_name.clone(),
            mode: sim::MatchMode::Duel,
            transport: crate::RoomTransport::Local,
        }]
    }

    fn title_click(&mut self, s: &str) -> Vec<UiEffect> {
        match s {
            "btn.title.quick_duel" => {
                if self.party_should_launch_relay() {
                    vec![self.create_room(
                        self.profile_name.clone(),
                        sim::MatchMode::Duel,
                        crate::RoomTransport::Relay,
                        lobby::RoomRules::Mode(0),
                    )]
                } else {
                    self.local_duel(Pending::QuickDuel)
                }
            }
            "btn.title.create_room" => {
                self.lobby.create_name = self.profile_name.clone();
                self.clear_errs("err.create.");
                self.suggest_create_mode();
                self.lobby.retry = None;
                self.open(Modal::LobbyCreate);
                Vec::new()
            }
            "btn.title.join_room" => {
                if self.lobby.join_name.is_empty() {
                    self.lobby.join_name = self.profile_name.clone();
                }
                self.clear_errs("err.join.");
                self.open(Modal::LobbyJoin);
                Vec::new()
            }
            "btn.title.spellcraft" => self.open_forge(Screen::Title),
            "btn.title.world_canvas" => {
                self.screen = Screen::WorldCanvas;
                Vec::new()
            }
            "btn.title.wardrobe" => self.open_wardrobe(Screen::Title),
            "badge.title.profile_preview" => {
                self.open(Modal::Settings);
                self.profile_click(&ids::TAB_SETTINGS_PROFILE.id())
            }
            "btn.title.sandbox" => self.start_sandbox(),
            "btn.title.settings" => {
                self.open(Modal::Settings);
                Vec::new()
            }
            "btn.title.replay_import" => {
                self.open_import(DocKind::Replay);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn type_text(&mut self, id: &QaId, text: String) {
        match id.as_str() {
            "input.import.code" => {
                if self.import.0 == DocKind::Spellbook && text.len() > 16 * 1024 {
                    self.import.1.clear();
                    self.reject(
                        ids::ERR_IMPORT_INVALID_SPELLBOOK,
                        "This spell or book code is too long.",
                    );
                    return;
                }
                if self.import.0 == DocKind::Level && text.len() > docs::MAX_LEVEL_CODE_BYTES {
                    self.import.1.clear();
                    self.reject(ids::ERR_CANVAS_IMPORT_FAILED, "This map code is too long.");
                    return;
                }
                if self.import.0 == DocKind::Replay && text.len() > crate::MAX_REPLAY_CODE_BYTES {
                    self.import.1.clear();
                    self.reject(
                        ids::ERR_IMPORT_INVALID_REPLAY,
                        "This replay exceeds the 4 MiB limit.",
                    );
                    return;
                }
                self.import.1 = text;
                self.clear_errs("err.import.");
                self.errs.remove(&ids::ERR_CANVAS_IMPORT_FAILED.id());
                self.errs.remove(&ids::ERR_WARDROBE_IMPORT_FAILED.id());
                self.errs.remove(&ids::ERR_ANVIL_IMPORT_FAILED.id());
            }
            s if s.starts_with("input.create.")
                || s.starts_with("input.join.")
                || s.starts_with("input.p2p.") =>
            {
                self.lobby_type(id, text)
            }
            "input.welcome.name" => self.welcome_type(&text),
            "input.profile.display_name" => self.profile.edit(text),
            "input.craft.book_name" | "input.codex.name" => self.forge_rename(text),
            "input.codex.find" => self.find_books(&text),
            "input.craft.spell_name" => self.forge_rename_spell(&text),
            "input.canvas.name" => self.rename_canvas(text),
            "input.canvas.width" | "input.canvas.height" => self.type_canvas_size(id, text),
            "input.wardrobe.hex" | "input.wardrobe.epitaph" => self.wardrobe_type(id, text),
            s if s.starts_with("input.party.") => self.party_type(id, text),
            "input.anvil.hex" => self.anvil_type(id, text),
            _ => {}
        }
    }

    fn select(&mut self, id: &QaId, option: &str) -> Vec<UiEffect> {
        let pos = |opts: &[&str]| opts.iter().position(|o| *o == option).unwrap_or(0) as u8;
        let num = option.parse::<u8>().unwrap_or(0);
        let mut audio_changed = false;
        let mut visuals_changed = false;
        match id.as_str() {
            "slider.settings.master" => {
                self.settings.master = num.min(100);
                audio_changed = true;
            }
            "slider.settings.music" => {
                self.settings.music = num.min(100);
                audio_changed = true;
            }
            "slider.settings.sfx" => {
                self.settings.sfx = num.min(100);
                audio_changed = true;
            }
            "slider.settings.ambience" => {
                self.settings.ambience = num.min(100);
                audio_changed = true;
            }
            "slider.settings.ui" => {
                self.settings.ui = num.min(100);
                audio_changed = true;
            }
            "slider.settings.outline_width" => {
                self.settings.outline = num.clamp(1, 2);
                visuals_changed = true;
            }
            "select.settings.scale" => {
                self.settings.scale = pos(docs::SCALE_OPTIONS);
                visuals_changed = true;
            }
            "select.settings.colorblind" => {
                self.settings.colorblind = pos(docs::COLORBLIND_OPTIONS);
                visuals_changed = true;
            }
            s if s.starts_with("select.create.") || s.starts_with("select.lobby.") => {
                return self.lobby_select(id, option);
            }
            "select.combo.lesson" | "select.combo.rune" if self.swapping() => {
                return self.swap_select(id, option);
            }
            "select.combo.lesson" => self.choose_lesson(option),
            "select.craft.more" => return self.pick_tool(option),
            s if s.starts_with("select.craft.") => return self.forge_select(option),
            s if s.starts_with("select.anvil.") => return self.anvil_select(id, option),
            s if s.starts_with("select.canvas.") || s.starts_with("slider.canvas.") => {
                return self.canvas_select(id, option);
            }
            "select.sandbox.paint_mat" => return self.sandbox_select(option),
            "slider.replay.timeline" => return self.replay_select(id, option),
            _ => return Vec::new(),
        }
        let mut out = vec![UiEffect::ApplySettings];
        if audio_changed {
            out.push(UiEffect::Storage(crate::StorageOp::Save {
                key: keys::AUDIO.into(),
                bytes: self.settings.audio_to_json().into_bytes(),
            }));
        }
        if visuals_changed {
            out.push(UiEffect::Storage(crate::StorageOp::Save {
                key: keys::VISUALS.into(),
                bytes: self.settings.visuals_to_json().into_bytes(),
            }));
        }
        out
    }

    fn ask_feedback(&mut self) -> Vec<UiEffect> {
        if self.feedback_active || self.pending.is_some() || self.capturing.is_some() {
            return Vec::new();
        }
        if cfg!(target_arch = "wasm32") {
            vec![UiEffect::OpenFeedback]
        } else {
            // The native client has no browser text surface. Give it the same
            // form without putting any game data in the clipboard or URL.
            self.copy_effect(
                ids::TOAST_SHARE_COPIED,
                "Feedback form · artificers.fly.dev/feedback/index.html",
                "https://artificers.fly.dev/feedback/index.html".to_owned(),
            )
        }
    }

    fn key(&mut self, key: &str) -> Vec<UiEffect> {
        if self.capturing.is_some() {
            return self.capture_input(format!("key:{key}"));
        }
        if key == "F8" {
            return self.ask_feedback();
        }
        if self.modals.is_empty()
            && self.screen == Screen::WorldCanvas
            && matches!(key, "BracketLeft" | "BracketRight")
        {
            self.canvas_bracket(key == "BracketRight");
            return Vec::new();
        }
        if self.modals.is_empty() && self.screen == Screen::PixelWardrobe {
            match key {
                "Ctrl+KeyZ" => {
                    self.wardrobe_undo();
                    return Vec::new();
                }
                "Ctrl+KeyY" | "Ctrl+Shift+KeyZ" => {
                    self.wardrobe_redo();
                    return Vec::new();
                }
                _ => {}
            }
        }
        // Preserve direct keyboard routes while the on-screen controls
        // live inside the Simulator panel.
        if self.screen == Screen::Title
            && self.modals.is_empty()
            && matches!(key, "Escape" | "KeyJ" | "KeyC" | "KeyL" | "KeyM" | "Comma")
            && let Some(id) = self.key_target(key)
        {
            return self.click(&id);
        }
        match self.key_target(key) {
            // A tool behind More has no button to click, but its shortcut goes on working.
            Some(id) if self.actionable(&id) || self.folded_tool_works(&id) => self.click(&id),
            Some(id) => {
                self.disabled_button(&id);
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    /// The node a keyboard shortcut activates here, if any (walkers count it as activated).
    pub fn key_target(&self, key: &str) -> Option<QaId> {
        if self.capturing.is_some() {
            return None;
        }
        if key == "Escape" {
            return Some(
                match self.modals.last() {
                    Some(m) => m.escape(),
                    None => match self.screen {
                        Screen::Title => ids::BTN_HUB_MENU,
                        Screen::LobbyRoom => ids::BTN_LOBBY_LEAVE,
                        Screen::Spellcraft if self.combo().is_some() => ids::BTN_COMBO_BACK,
                        Screen::Spellcraft => ids::BTN_CRAFT_CANCEL,
                        Screen::WorldCanvas => ids::BTN_CANVAS_EXIT,
                        Screen::PixelWardrobe
                            if self.layout == crate::LayoutMode::Desktop
                                || self.editing_wardrobe_on_touch() =>
                        {
                            ids::BTN_WARDROBE_CANCEL
                        }
                        Screen::PixelWardrobe => ids::BTN_WARDROBE_SAVE_BACK,
                        Screen::Match { .. } => ids::BTN_HUD_PAUSE,
                        Screen::Replay => ids::BTN_REPLAY_EXIT,
                    },
                }
                .id(),
            );
        }
        if key == "KeyM" && self.screen == Screen::Title && self.modals.is_empty() {
            return Some(ids::BTN_GLOBAL_MUTE.id());
        }
        if self.screen == Screen::Spellcraft
            && self.modals.is_empty()
            && self.combo().is_none()
            && matches!(key, "ArrowLeft" | "ArrowRight")
        {
            return Some(if key == "ArrowLeft" {
                ids::BTN_CRAFT_MOVE_LEFT.id()
            } else {
                ids::BTN_CRAFT_MOVE_RIGHT.id()
            });
        }
        if !self.modals.is_empty() {
            return match (self.modals.last(), key) {
                (Some(Modal::HubSimulator), "Enter") => Some(ids::BTN_TITLE_QUICK_DUEL.id()),
                (Some(Modal::HubMenu), "KeyM") => Some(ids::BTN_GLOBAL_MUTE.id()),
                (Some(Modal::Welcome), "Enter") => Some(ids::BTN_WELCOME_ENTER.id()),
                (Some(Modal::LobbyJoin), "Enter") => Some(ids::BTN_JOIN_CONFIRM.id()),
                (Some(Modal::LobbyCreate), "Enter") => Some(ids::BTN_CREATE_CONFIRM.id()),
                (Some(Modal::Party), "Enter") if self.party.state.is_none() => {
                    if !self.party.code_input.trim().is_empty() {
                        Some(ids::BTN_PARTY_JOIN.id())
                    } else {
                        Some(ids::BTN_PARTY_CREATE.id())
                    }
                }
                (Some(Modal::Anvil), k) => self.anvil_key(k),
                (Some(Modal::Codex), k) => self.codex_key(k),
                _ => None,
            };
        }
        match self.screen {
            Screen::Title => {
                // Movement keys (e.g. ESDF remaps) take priority over Lab shortcuts.
                if self.keybinds.is_movement_key(key) {
                    return None;
                }
                match key {
                    "Enter" => Some(ids::STATION_HUB_SIMULATOR),
                    "KeyC" => Some(ids::BTN_TITLE_CREATE_ROOM),
                    "KeyJ" => Some(ids::BTN_TITLE_JOIN_ROOM),
                    "KeyF" => Some(ids::STATION_HUB_CRAFTING),
                    "KeyB" => Some(ids::STATION_HUB_WORLDS),
                    "KeyP" => Some(ids::STATION_HUB_CUSTOMIZE),
                    "KeyL" => Some(ids::BTN_TITLE_SANDBOX),
                    "Comma" => Some(ids::BTN_TITLE_SETTINGS),
                    _ => None,
                }
            }
            .map(FixedId::id),
            Screen::LobbyRoom => (key == "KeyR").then(|| ids::BTN_LOBBY_TOGGLE_READY.id()),
            Screen::Spellcraft if self.swapping() => self.swap_key(key),
            Screen::Spellcraft if self.combo().is_some() => None,
            Screen::Spellcraft => self.forge_key(key),
            Screen::WorldCanvas => self.canvas_key(key),
            Screen::PixelWardrobe => None,
            Screen::Match { .. } => self.hud_key(key),
            Screen::Replay => self.replay_key(key),
        }
    }

    fn drag(&mut self, from: &QaId, to: &QaId) -> Vec<UiEffect> {
        if self.screen == Screen::Spellcraft && self.modals.is_empty() && self.combo().is_none() {
            self.forge_drag(from, to)
        } else {
            Vec::new()
        }
    }

    fn canvas_op(&mut self, id: &QaId, op: crate::CanvasOp) -> Vec<UiEffect> {
        match id.as_str() {
            "canvas.craft.testbox" => self.testbox_op(op),
            "canvas.canvas.level" => self.level_op(op),
            "canvas.wardrobe.grid" => self.wardrobe_op(op),
            "canvas.wardrobe.preview" => self.wardrobe_turn(&op),
            "canvas.anvil.grid" => self.anvil_op(op),
            "canvas.stamp.grid" => self.stamp_op(op),
            "canvas.hud.world" => self.world_op(op),
            _ => Vec::new(),
        }
    }

    fn loaded(&mut self, key: &str, bytes: Option<&[u8]>) {
        let Some(bytes) = bytes else { return };
        if key == keys::CODEX {
            if let Some((list, chosen)) = Codex::load(&self.cat, bytes) {
                self.codex = list;
                self.forge.load_choice(chosen);
            }
        } else if key == keys::PORTABLE_SETTINGS {
            if let Some(s) = content::profile::SyncedSettings::from_bytes(bytes) {
                // Only the seven declared settings can ever come from an imported file.
                self.settings.master = s.master;
                self.settings.ambience = s.ambience;
                self.settings.sfx = s.sfx;
                self.settings.muted = s.muted;
                self.settings.outline = s.outline;
                self.settings.colorblind = s.colorblind;
                self.settings.reduced_flash = s.reduced_flash;
            }
        } else if key == keys::DISPLAY_NAME {
            if let Ok(name) = core::str::from_utf8(bytes)
                && usable_name(name.trim())
            {
                self.set_name(name.trim());
            }
        } else if key == keys::SETTINGS {
            if let Some(s) = Settings::from_bytes(bytes) {
                self.settings = s;
            }
        } else if key == keys::AUDIO {
            if let Ok(raw) = core::str::from_utf8(bytes) {
                self.load_audio_json(raw);
            }
        } else if key == keys::VISUALS {
            if let Ok(raw) = core::str::from_utf8(bytes) {
                self.load_visuals_json(raw);
            }
        } else if key == keys::TOUCH_CONTROLS {
            match bytes {
                b"buttons" => {
                    self.touch_controls = crate::TouchControlMode::Buttons;
                }
                b"joystick" => {
                    self.touch_controls = crate::TouchControlMode::Joystick;
                    self.holds = 0;
                }
                _ => {}
            }
        } else if key == keys::KEYBINDS {
            if let Ok(raw) = core::str::from_utf8(bytes) {
                self.load_keybinds_json(raw);
            }
        } else if key == keys::SKIN {
            if let Some(s) = SkinDoc::from_bytes(bytes) {
                self.skin = s.clone();
                self.wardrobe = WardrobeState::new(s);
            }
        } else if let Some(i) = key.strip_prefix(keys::MAP_PREFIX)
            && let (Ok(i), Some(d)) = (i.parse::<usize>(), docs::LevelDoc::from_bytes(bytes))
            && i <= self.maps.len()
            && i < 8
        {
            if i == self.maps.len() {
                self.maps.push(d);
            } else {
                self.maps[i] = d;
            }
        }
    }

    // ---------------------------------------------------------------------------------------
    // Settings, keybinds, share, import, discard modals

    fn save_keybinds_effect(&self) -> UiEffect {
        UiEffect::Storage(crate::StorageOp::Save {
            key: keys::KEYBINDS.into(),
            bytes: self.keybinds.to_json_overrides().into_bytes(),
        })
    }

    fn start_rebind(&mut self, action: KeyAction, slot: u8) {
        if action.spec().rebindable && slot < 2 {
            self.capturing = Some((action, slot));
            self.errs.remove(&ids::ERR_CONTROLS_CONFLICT.id());
        }
    }

    fn capture_input(&mut self, input: String) -> Vec<UiEffect> {
        let Some((action, slot)) = self.capturing.take() else {
            return Vec::new();
        };
        // Escape always cancels capture without modifying bindings (seats-and-keys-spec §2.2).
        if input == "key:Escape" || input == "Escape" {
            self.errs.remove(&ids::ERR_CONTROLS_CONFLICT.id());
            return Vec::new();
        }
        let prev = self.keybinds.slots(action)[usize::from(slot)].map(str::to_owned);
        match self
            .keybinds
            .rebind(action, usize::from(slot), input.clone())
        {
            Ok(Some(displaced)) => {
                let swapped_prev = prev
                    .as_deref()
                    .filter(|p| self.keybinds.matches_input(displaced, p));
                let msg = if let Some(prev_key) = swapped_prev {
                    format!(
                        "Swapped {} ({}) with {} ({})",
                        short_input_label(&input),
                        action.spec().label,
                        short_input_label(prev_key),
                        displaced.spec().label,
                    )
                } else {
                    format!(
                        "{} moved from {} to {}",
                        short_input_label(&input),
                        displaced.spec().label,
                        action.spec().label,
                    )
                };
                self.errs.insert(ids::ERR_CONTROLS_CONFLICT.id(), msg);
                vec![self.save_keybinds_effect()]
            }
            Ok(None) => {
                self.errs.remove(&ids::ERR_CONTROLS_CONFLICT.id());
                vec![self.save_keybinds_effect()]
            }
            Err(BindError::ReservedInput) => {
                let msg = format!(
                    "{} is reserved and cannot be bound",
                    short_input_label(&input)
                );
                self.reject(ids::ERR_CONTROLS_CONFLICT, msg);
                Vec::new()
            }
            Err(BindError::InvalidInput | BindError::NotRebindable | BindError::BadSlot) => {
                self.reject(ids::ERR_CONTROLS_CONFLICT, "That input cannot be bound");
                Vec::new()
            }
        }
    }

    fn unbind_key(&mut self, action: KeyAction, slot: u8) -> Vec<UiEffect> {
        self.capturing = None;
        if self.keybinds.unbind(action, usize::from(slot)).is_ok() {
            self.errs.remove(&ids::ERR_CONTROLS_CONFLICT.id());
            vec![self.save_keybinds_effect()]
        } else {
            Vec::new()
        }
    }

    fn reset_keybinds(&mut self) -> Vec<UiEffect> {
        self.capturing = None;
        self.keybinds.reset();
        self.errs.remove(&ids::ERR_CONTROLS_CONFLICT.id());
        vec![self.save_keybinds_effect()]
    }

    fn settings_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        if id.as_str().starts_with("btn.profile.") || id.as_str() == "tab.settings.profile" {
            return self.profile_click(id);
        }
        if self.settings_tab == 4
            && (id.as_str().starts_with("tab.settings.") || id.as_str() == "btn.settings.close")
        {
            self.settings_tab = 0;
            let mut effects = vec![UiEffect::Profile(crate::ProfileOp::Cancel)];
            effects.extend(self.settings_click(id));
            return effects;
        }
        if let Some((action, slot)) = parse_bind_qa_id(id.as_str()) {
            self.start_rebind(action, slot);
            return Vec::new();
        }
        match id.as_str() {
            "tab.settings.audio" => {
                self.capturing = None;
                self.settings_tab = 0;
                return Vec::new();
            }
            "tab.settings.video" => {
                self.capturing = None;
                self.settings_tab = 1;
                return Vec::new();
            }
            "tab.settings.a11y" => {
                self.capturing = None;
                self.settings_tab = 2;
                return Vec::new();
            }
            "tab.settings.controls" => {
                self.capturing = None;
                self.settings_tab = 3;
                return Vec::new();
            }
            "btn.controls.reset_defaults" => return self.reset_keybinds(),
            "btn.settings.touch_controls" => {
                self.touch_controls = match self.touch_controls {
                    crate::TouchControlMode::Joystick => crate::TouchControlMode::Buttons,
                    crate::TouchControlMode::Buttons => crate::TouchControlMode::Joystick,
                };
                if self.touch_controls != crate::TouchControlMode::Buttons {
                    self.holds = 0;
                }
                let bytes = match self.touch_controls {
                    crate::TouchControlMode::Joystick => b"joystick".to_vec(),
                    crate::TouchControlMode::Buttons => b"buttons".to_vec(),
                };
                return vec![UiEffect::Storage(crate::StorageOp::Save {
                    key: keys::TOUCH_CONTROLS.into(),
                    bytes,
                })];
            }
            "btn.settings.close" => {
                self.capturing = None;
                self.errs.remove(&ids::ERR_CONTROLS_CONFLICT.id());
                self.close(Modal::Settings);
                return vec![
                    UiEffect::Storage(crate::StorageOp::Save {
                        key: keys::SETTINGS.into(),
                        bytes: self.settings.to_bytes(),
                    }),
                    UiEffect::Storage(crate::StorageOp::Save {
                        key: keys::AUDIO.into(),
                        bytes: self.settings.audio_to_json().into_bytes(),
                    }),
                    UiEffect::Storage(crate::StorageOp::Save {
                        key: keys::VISUALS.into(),
                        bytes: self.settings.visuals_to_json().into_bytes(),
                    }),
                    UiEffect::ApplySettings,
                ];
            }
            _ => {}
        }
        let mut audio_changed = false;
        let mut visuals_changed = false;
        let s = &mut self.settings;
        match id.as_str() {
            "toggle.settings.mute" => {
                s.muted = !s.muted;
                audio_changed = true;
            }
            "toggle.settings.bloom" => {
                s.bloom = !s.bloom;
                visuals_changed = true;
            }
            "toggle.settings.rain" => {
                s.rain = !s.rain;
                visuals_changed = true;
            }
            "toggle.settings.screen_shake" => {
                s.shake = (s.shake + 1) % docs::SHAKE_STEPS.len() as u8;
                visuals_changed = true;
            }
            "toggle.settings.film_grain" => {
                s.film_grain = !s.film_grain;
                visuals_changed = true;
            }
            "toggle.settings.reduced_flash" => {
                s.reduced_flash = !s.reduced_flash;
                visuals_changed = true;
            }
            "toggle.settings.instant_movement" => {
                s.instant_movement = !s.instant_movement;
                visuals_changed = true;
            }
            _ => return Vec::new(),
        }
        let mut out = vec![UiEffect::ApplySettings];
        if audio_changed {
            out.push(UiEffect::Storage(crate::StorageOp::Save {
                key: keys::AUDIO.into(),
                bytes: self.settings.audio_to_json().into_bytes(),
            }));
        }
        if visuals_changed {
            out.push(UiEffect::Storage(crate::StorageOp::Save {
                key: keys::VISUALS.into(),
                bytes: self.settings.visuals_to_json().into_bytes(),
            }));
        }
        out
    }

    fn open_share(&mut self, code: String) {
        self.share = code;
        self.open(Modal::ShareCode);
    }

    fn open_import(&mut self, kind: DocKind) {
        // A code that found the list of books full waits here until there is room.
        let text = if kind == DocKind::Spellbook {
            std::mem::take(&mut self.forge.waiting_code)
        } else {
            String::new()
        };
        self.import = (kind, text);
        self.open(Modal::ImportCode);
    }

    /// Only the active replay import dialog may receive an asynchronous picker result.
    pub fn importing_replay(&self) -> bool {
        self.modals.last() == Some(&Modal::ImportCode) && self.import.0 == DocKind::Replay
    }

    fn share_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        match id.as_str() {
            "btn.share.replay_file" => vec![UiEffect::Replay(crate::ReplayOp::DownloadFile)],
            "btn.share.spell" => self.copy_spell_link(),
            "btn.share.copy" => {
                let code = self.share.clone();
                self.copy_effect(ids::TOAST_SHARE_COPIED, "Share code copied", code)
            }
            "btn.share.close" => {
                self.close(Modal::ShareCode);
                self.share.clear();
                self.share_too_long = false;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn import_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        match id.as_str() {
            "btn.import.paste" => self.paste_effect(ids::INPUT_IMPORT_CODE),
            "btn.import.replay_file" => vec![UiEffect::Replay(crate::ReplayOp::ChooseFile)],
            "btn.import.last_replay" => vec![UiEffect::Replay(crate::ReplayOp::OpenLatest)],
            "btn.import.cancel" => {
                self.import.1.clear();
                self.close(Modal::ImportCode);
                self.clear_import_errs();
                Vec::new()
            }
            "btn.import.confirm" => {
                let text = self.import.1.clone();
                let was_physics = self.import.0 == DocKind::Level && self.canvas.physics;
                if self.import.0 == DocKind::Replay {
                    if text.trim().is_empty() {
                        self.clear_import_errs();
                        self.reject(
                            ids::ERR_IMPORT_INVALID_REPLAY,
                            "Paste a replay code (arrp1.…) to watch",
                        );
                        return Vec::new();
                    }
                    return vec![UiEffect::Replay(crate::ReplayOp::ImportCode(text))];
                }
                let res: Result<(), (FixedId, &'static str)> = match self.import.0 {
                    DocKind::Spellbook => self.forge_import(&text).map_err(|e| match e {
                        docs::BookCodeError::OldFormat => (
                            ids::ERR_IMPORT_OLD_SPELLBOOK,
                            "This code uses an older 4-spell format. Rebuild the spells in Spellcraft.",
                        ),
                        docs::BookCodeError::Invalid => (
                            ids::ERR_IMPORT_INVALID_SPELLBOOK,
                            "Invalid spellbook. Check the code and runes.",
                        ),
                        docs::BookCodeError::Full => {
                            self.forge.waiting_code = text.clone();
                            (ids::ERR_IMPORT_INVALID_SPELLBOOK, forge::IMPORT_FULL)
                        }
                    }),
                    DocKind::Level => self.canvas_import(&text).then_some(()).ok_or((
                        ids::ERR_CANVAS_IMPORT_FAILED,
                        "Invalid map. Check the code, map size and materials.",
                    )),
                    DocKind::Skin => self.wardrobe_import(&text).then_some(()).ok_or((
                        ids::ERR_WARDROBE_IMPORT_FAILED,
                        "Not a valid skin code (corrupt payload)",
                    )),
                    DocKind::ItemArt => self.anvil_import(&text).map_err(|e| match e {
                        ItemArtCodeError::OldCode => (
                            ids::ERR_ANVIL_IMPORT_FAILED,
                            "Legacy bs* item code is unsupported — use an ari1. item code",
                        ),
                        ItemArtCodeError::Malformed | ItemArtCodeError::InvalidArt => (
                            ids::ERR_ANVIL_IMPORT_FAILED,
                            "Not a valid item icon code (needs 16×16 ari1. with at least 16 opaque pixels)",
                        ),
                    }),
                    DocKind::Replay => unreachable!(),
                };
                match res {
                    Ok(()) => {
                        let reopen_anvil = self.import.0 == DocKind::ItemArt
                            && !self.modals.contains(&Modal::Anvil);
                        self.close(Modal::ImportCode);
                        self.clear_import_errs();
                        if reopen_anvil {
                            self.open(Modal::Anvil);
                        }
                        if was_physics {
                            return vec![UiEffect::LevelPhysics { running: false }];
                        }
                    }
                    Err((err, msg)) => {
                        self.clear_import_errs();
                        self.reject(err, msg);
                    }
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn clear_import_errs(&mut self) {
        self.clear_errs("err.import.");
        self.errs.remove(&ids::ERR_CANVAS_IMPORT_FAILED.id());
        self.errs.remove(&ids::ERR_WARDROBE_IMPORT_FAILED.id());
        self.errs.remove(&ids::ERR_ANVIL_IMPORT_FAILED.id());
    }

    fn discard_click(&mut self, id: &QaId) -> Vec<UiEffect> {
        match id.as_str() {
            "btn.discard.cancel" => {
                self.close(Modal::ConfirmDiscard);
                Vec::new()
            }
            "btn.discard.confirm" => {
                self.close(Modal::ConfirmDiscard);
                let mut out = Vec::new();
                match self.screen {
                    Screen::Spellcraft => self.cancel_forge(),
                    Screen::WorldCanvas => out = self.canvas_discard(),
                    Screen::PixelWardrobe => self.wardrobe.doc = self.skin.clone(),
                    _ => {}
                }
                out.extend(self.leave_editor());
                out
            }
            _ => Vec::new(),
        }
    }

    /// Leaves an editor for `return_to`.
    fn leave_editor(&mut self) -> Vec<UiEffect> {
        let to = self.return_to;
        self.return_to = Screen::Title;
        self.clear_errs("err.");
        if to == Screen::Title {
            self.go_title()
        } else {
            self.screen = to;
            Vec::new()
        }
    }

    // ---------------------------------------------------------------------------------------
    // view

    /// The snapshot (tech §10.1). Pure and always freshly built (tests and bridges may mutate
    /// model state directly); hot client paths use [`UiModel::view_arc`] instead.
    pub fn view(&self) -> UiSnapshot {
        self.build_view(self.modals.last().copied())
    }

    /// Shared snapshot for the current model generation (cheap to clone).
    pub fn view_arc(&self) -> Arc<UiSnapshot> {
        let cur_gen = self.view_gen.get();
        if let Some((g, snap)) = self.view_cache.borrow().as_ref()
            && *g == cur_gen
        {
            return Arc::clone(snap);
        }
        let snap = Arc::new(self.build_view(self.modals.last().copied()));
        *self.view_cache.borrow_mut() = Some((cur_gen, Arc::clone(&snap)));
        snap
    }

    /// Snapshot of the underlying screen without any modal overlay, always derived from the
    /// latest state (used as the dimmed backdrop behind modals so HUD HP and timer stay fresh
    /// on the match-ending tick).
    pub fn view_screen(&self) -> UiSnapshot {
        self.build_view(None)
    }

    /// Shared no-modal snapshot for the current model generation.
    pub fn view_screen_arc(&self) -> Arc<UiSnapshot> {
        let cur_gen = self.view_gen.get();
        if let Some((g, snap)) = self.screen_cache.borrow().as_ref()
            && *g == cur_gen
        {
            return Arc::clone(snap);
        }
        let snap = Arc::new(self.build_view(None));
        *self.screen_cache.borrow_mut() = Some((cur_gen, Arc::clone(&snap)));
        snap
    }

    fn build_view(&self, modal: Option<Modal>) -> UiSnapshot {
        let mut v = View::default();
        let mut screen_node = UiNode::new(Role::Screen, screen_label(self.screen));
        if self.screen == Screen::LobbyRoom
            && self
                .room
                .as_ref()
                .is_some_and(|r| r.kind == lobby::RoomKind::P2pHost)
        {
            screen_node = screen_node.val("Keep this tab visible while hosting");
        }
        v.put(self.screen.id(), screen_node);
        match modal {
            None => {
                match self.screen {
                    Screen::Title => self.view_title(&mut v),
                    Screen::LobbyRoom => self.view_lobby(&mut v),
                    Screen::Spellcraft if self.combo().is_some() => self.view_combos(&mut v),
                    Screen::Spellcraft => {
                        self.view_forge(&mut v);
                        self.view_anvil_entry(&mut v);
                    }
                    Screen::WorldCanvas => self.view_canvas(&mut v),
                    Screen::PixelWardrobe => self.view_wardrobe(&mut v),
                    Screen::Match { sandbox } => self.view_hud(&mut v, sandbox),
                    Screen::Replay => self.view_replay(&mut v),
                }
                self.view_party_banner(&mut v);
                if !self.view_seat_open(&mut v) {
                    self.view_party_follow(&mut v);
                }
            }
            Some(m) => {
                let label = match m {
                    Modal::Anvil if self.newer_icon(self.anvil.book_sel, self.anvil.slot) => {
                        "Item Anvil · Newer art hidden. Repainting replaces it."
                    }
                    Modal::Anvil if self.layout == crate::LayoutMode::CompactTouch => {
                        "Item Anvil · 16×16"
                    }
                    Modal::ImportCode if self.importing_replay() => "Replays",
                    Modal::ShareCode if self.share.starts_with("arrp1.") => "Export Replay",
                    _ => modal_label(m),
                };
                let mut modal_node = UiNode::new(Role::Modal, label);
                if let Some(sub) = modal_subtitle(m) {
                    modal_node = modal_node.val(sub);
                }
                v.put(m.id(), modal_node);
                if matches!(m, Modal::HubMenu | Modal::Pause | Modal::PostMatch) {
                    v.put(
                        ids::BTN_FEEDBACK_OPEN,
                        UiNode::new(Role::Button, "Feedback")
                            .tip("Send a private playtest note (F8)"),
                    );
                }
                match m {
                    Modal::LobbyCreate | Modal::LobbyJoin | Modal::P2pHost | Modal::P2pJoin => {
                        self.view_lobby_modal(&mut v, m)
                    }
                    Modal::Pause | Modal::ConfirmForfeit => self.view_hud_modal(&mut v, m),
                    Modal::PostMatch => {
                        self.view_hud_modal(&mut v, m);
                        self.view_post_match_replay(&mut v);
                    }
                    Modal::Welcome => self.view_welcome(&mut v),
                    Modal::Settings => self.view_settings(&mut v),
                    Modal::ShareCode => self.view_share(&mut v),
                    Modal::ImportCode => self.view_import(&mut v),
                    Modal::ConfirmDiscard => self.view_discard(&mut v),
                    Modal::Party => self.view_party_modal(&mut v),
                    Modal::Anvil => self.view_anvil(&mut v),
                    Modal::Stamp => self.view_stamp(&mut v),
                    Modal::Codex => self.view_codex(&mut v),
                    Modal::CanvasReplace => self.view_canvas_replace(&mut v),
                    Modal::CanvasLibrary => self.view_canvas_library(&mut v),
                    Modal::CanvasSize => self.view_canvas_size(&mut v),
                    Modal::HubSimulator | Modal::HubMenu => self.view_lab_panel(&mut v, m),
                }
            }
        }
        // Always expose Feedback so the persistent top button works on every screen.
        v.nodes
            .entry(ids::BTN_FEEDBACK_OPEN.id())
            .or_insert_with(|| {
                UiNode::new(Role::Button, "Feedback").tip("Send a private playtest note (F8)")
            });
        for (id, text, _) in &self.toasts {
            v.put(id.clone(), UiNode::new(Role::Toast, text.clone()));
        }
        // It stays where the player comes to do something new. Elsewhere it would lie over the controls.
        if self.outdated && self.screen == Screen::Title && self.modals.is_empty() {
            v.put(
                ids::TOAST_LOBBY_OUTDATED,
                UiNode::new(Role::Toast, OUTDATED),
            );
            if self.can_reload {
                v.put(ids::BTN_PAGE_RELOAD, UiNode::new(Role::Button, "Reload"));
            }
        }
        // Submit-time errors whose owner is on screen.
        for (id, msg) in &self.errs {
            if self.err_owner_visible(id, &v) {
                v.put(id.clone(), err_node(msg));
            }
        }
        if let Some((id, msg)) = &self.staged
            && !msg.is_empty()
            && self.err_owner_visible(id, &v)
        {
            v.put(id.clone(), err_node(msg));
        }
        #[cfg(debug_assertions)]
        for (id, n) in v.nodes.iter().filter(|(id, _)| {
            ["err.", "toast."]
                .iter()
                .any(|kind| id.as_str().starts_with(kind))
        }) {
            let long = n.label.chars().count();
            let most = message_limit(id.as_str());
            debug_assert!(
                long <= most,
                "{id:?} has {long} characters, at most {most}: {}",
                n.label
            );
        }
        if modal == self.modals.last().copied() {
            for id in self.meaning_pause.keys() {
                if let Some(n) = v.nodes.get_mut(id) {
                    n.enabled = false;
                }
            }
        }
        UiSnapshot {
            active_screen: self.screen.id().id(),
            open_modals: if modal.is_some() {
                self.modals.iter().map(|m| m.id().id()).collect()
            } else {
                Vec::new()
            },
            nodes: v.nodes,
            settled: self.pending.is_none() && self.toasts.is_empty(),
            layout: self.layout,
        }
    }

    /// Shows or hides the way to host a room without a server. Tests and walks show it ([`P2P_HOST_OFFERED`]).
    pub fn offer_p2p_host(&mut self, offered: bool) {
        self.offers_p2p_host = offered;
        self.bump_view();
    }

    /// Sets the layout (host-side: the client's detection or a test override). Legal at any time;
    /// changes visibility only and releases every hold (mobile spec §7.1).
    pub fn set_layout(&mut self, layout: crate::LayoutMode) {
        self.layout = layout;
        self.holds = 0;
        self.fit_rail();
        self.bump_view();
    }

    pub fn layout(&self) -> crate::LayoutMode {
        self.layout
    }

    /// Current device-local touch movement mode (`Joystick` default, or classic `Buttons`).
    pub fn touch_controls(&self) -> crate::TouchControlMode {
        self.touch_controls
    }

    /// Sets the device-local touch movement mode (host-side load from `localStorage` or tests).
    pub fn set_touch_controls(&mut self, mode: crate::TouchControlMode) {
        self.touch_controls = mode;
        if mode != crate::TouchControlMode::Buttons {
            self.holds = 0;
        }
        self.bump_view();
    }

    /// Releases every active `Role::Hold` touch control (e.g. on window blur).
    pub fn release_holds(&mut self) {
        if self.holds != 0 {
            self.holds = 0;
            self.bump_view();
        }
    }

    /// `sim::buttons` bits of the `Role::Hold` nodes currently held; the client ORs them into its
    /// local input (mobile spec §7.1).
    pub fn held(&self) -> u8 {
        self.holds
    }

    fn err_owner_visible(&self, id: &QaId, v: &View) -> bool {
        // The rebind table is on desktops only.
        if *id == ids::ERR_CONTROLS_CONFLICT.id()
            && (self.settings_tab != 3 || self.layout != crate::LayoutMode::Desktop)
        {
            return false;
        }
        message_owners(id.as_str()).iter().any(|owner| match owner {
            // Screen-owned errors only show when no modal covers the screen.
            Owner::Screen(screen) => self.modals.is_empty() && self.screen == *screen,
            Owner::Modal(modal) => v.nodes.contains_key(&modal.id().id()),
        })
    }

    /// For the layout tests: goes to the `nth` place where the error or notice `id` belongs and shows `text` there, as if
    /// it had happened. `false` if there is no such place. The room of a lobby must exist already.
    pub fn stage_message(&mut self, id: &QaId, nth: usize, text: &str) -> bool {
        self.bump_view();
        self.staged = None;
        let Some(owner) = message_owners(id.as_str()).get(nth) else {
            return false;
        };
        self.modals.clear();
        self.toasts.clear();
        match *owner {
            Owner::Screen(screen) => {
                self.screen = screen;
                // A phone's editors begin with a page of their own, and list a map's issues on request.
                if self.layout == crate::LayoutMode::CompactTouch {
                    match screen {
                        Screen::WorldCanvas => {
                            self.update(UiAction::Click(ids::BTN_CANVAS_EDIT.id()));
                            self.update(UiAction::Click(ids::BADGE_CANVAS_VALIDATOR.id()));
                        }
                        Screen::PixelWardrobe => {
                            self.update(UiAction::Click(ids::BTN_WARDROBE_EDIT.id()));
                        }
                        _ => {}
                    }
                }
            }
            Owner::Modal(modal) => {
                self.screen = match modal {
                    Modal::Anvil => Screen::Spellcraft,
                    Modal::CanvasSize => Screen::WorldCanvas,
                    _ => Screen::Title,
                };
                self.settings_tab = if modal == Modal::Settings { 3 } else { 0 };
                // These two begin with something to work on.
                match modal {
                    Modal::Anvil => {
                        self.open_anvil();
                    }
                    Modal::CanvasSize => self.start_canvas_size(None),
                    Modal::PostMatch => {
                        let row = |i: u8| crate::PostMatchRow {
                            name: format!("Sixteen letters{i}"),
                            team: sim::TeamId(i),
                            survived_ticks: 0,
                            damage_dealt: 0,
                            env_damage: 0,
                            self_damage: 0,
                            kos: 0,
                            stolen: 0,
                        };
                        self.hud.post = Some(crate::PostMatchFacts {
                            outcome: Some(sim::Outcome::Win(sim::TeamId(0))),
                            gave_up: false,
                            rows: (0..6).map(row).collect(),
                            highlight: None,
                            why: Some(text.to_owned()).filter(|t| !t.is_empty()),
                            cast_log: Vec::new(),
                            has_replay: true,
                            knockout_without_line: false,
                        });
                        self.open(modal);
                    }
                    _ => self.open(modal),
                }
            }
        }
        if id.as_str().starts_with("err.") {
            self.staged = Some((id.clone(), text.to_owned()));
        } else if id.as_str().starts_with("toast.") && !text.is_empty() {
            self.toasts.push((id.clone(), text.to_owned(), TOAST_MS));
        }
        true
    }

    fn view_title(&self, v: &mut View) {
        self.lab_stations(v);
        let badge = if self.profile.needs_update {
            UiNode::new(Role::Readout, "Reload to update")
                .val("Reload to update · Save protected")
                .tip("A different version wrote this save. Export any new edits before reloading.")
                .sel(true)
        } else if self.profile.session_without_backup() {
            UiNode::new(Role::Readout, "Session only")
                .val("Session only · edits last until you quit")
                .tip("Play at artificers.fly.dev to keep your spellbooks between sessions.")
                .sel(true)
        } else if self.profile.session_only {
            UiNode::new(Role::Readout, "Session only")
                .val("Session only · Settings / Profile")
                .tip("Changes stay in this tab. Download a backup before closing or reloading.")
                .sel(true)
        } else {
            UiNode::new(Role::Readout, self.profile_name.clone()).val(format!(
                "{} · {} · v{}",
                self.profile_name,
                self.lab_book().name,
                env!("CARGO_PKG_VERSION")
            ))
        };
        v.put(ids::BADGE_TITLE_PROFILE_PREVIEW, badge.on(false));
    }

    fn mute_node(&self) -> UiNode {
        UiNode::new(Role::Toggle, "Sound")
            .sel(self.settings.muted)
            .val(if self.settings.muted {
                "Sound: Muted"
            } else {
                "Sound: On"
            })
            .tip("Mute or unmute all game audio (M)")
    }

    fn view_settings(&self, v: &mut View) {
        let s = &self.settings;
        let tabs = [
            (ids::TAB_SETTINGS_AUDIO, "Audio"),
            (ids::TAB_SETTINGS_VIDEO, "Visuals"),
            (ids::TAB_SETTINGS_A11Y, "Accessibility"),
            (ids::TAB_SETTINGS_CONTROLS, "Controls"),
        ];
        for (i, (id, label)) in tabs.into_iter().enumerate() {
            v.put(
                id,
                UiNode::new(Role::Tab, label).sel(usize::from(self.settings_tab) == i),
            );
        }
        if self.screen == Screen::Title {
            v.put(
                ids::TAB_SETTINGS_PROFILE,
                UiNode::new(Role::Tab, "Profile").sel(self.settings_tab == 4),
            );
        }
        let toggle =
            |label: &str, on: bool| UiNode::new(Role::Toggle, label).sel(on).val(on_off(on));
        let slider = |label: &str, n: u8| UiNode::new(Role::Slider, label).val(n.to_string());
        match self.settings_tab {
            0 => {
                v.put(ids::SLIDER_SETTINGS_MASTER, slider("Master", s.master));
                v.put(ids::SLIDER_SETTINGS_MUSIC, slider("Music", s.music));
                v.put(ids::SLIDER_SETTINGS_SFX, slider("Effects", s.sfx));
                v.put(
                    ids::SLIDER_SETTINGS_AMBIENCE,
                    slider("Ambience", s.ambience),
                );
                v.put(ids::SLIDER_SETTINGS_UI, slider("UI", s.ui));
                v.put(ids::TOGGLE_SETTINGS_MUTE, toggle("Mute", s.muted));
            }
            1 => {
                v.put(ids::TOGGLE_SETTINGS_BLOOM, toggle("Emissive Glow", s.bloom));
                v.put(
                    ids::TOGGLE_SETTINGS_RAIN,
                    toggle("Atmospheric Mist", s.rain),
                );
                v.put(
                    ids::TOGGLE_SETTINGS_SCREEN_SHAKE,
                    UiNode::new(Role::Toggle, "Screen Shake")
                        .sel(s.shake > 0)
                        .val(format!(
                            "{}%",
                            docs::SHAKE_STEPS.get(usize::from(s.shake)).unwrap_or(&0)
                        )),
                );
                v.put(
                    ids::TOGGLE_SETTINGS_FILM_GRAIN,
                    toggle("Film Grain", s.film_grain),
                );
                v.put(
                    ids::SELECT_SETTINGS_SCALE,
                    UiNode::new(Role::Select, "Pixel Scale").val(opt(docs::SCALE_OPTIONS, s.scale)),
                );
                v.put(
                    ids::TOGGLE_SETTINGS_INSTANT_MOVEMENT,
                    toggle("Instant Movement", s.instant_movement),
                );
                v.put(
                    ids::READOUT_SETTINGS_INSTANT_MOVEMENT,
                    UiNode::new(
                        Role::Readout,
                        "Your Artificer moves as soon as you press. Turn off to see it exactly \
                         where the server has it.",
                    ),
                );
            }
            2 => {
                v.put(
                    ids::SELECT_SETTINGS_COLORBLIND,
                    UiNode::new(Role::Select, "Color-blind Mode")
                        .val(opt(docs::COLORBLIND_OPTIONS, s.colorblind)),
                );
                v.put(
                    ids::SLIDER_SETTINGS_OUTLINE_WIDTH,
                    slider("Outline Width", s.outline),
                );
                v.put(
                    ids::TOGGLE_SETTINGS_REDUCED_FLASH,
                    toggle("Reduced Flash", s.reduced_flash),
                );
            }
            4 => self.view_profile(v),
            // Controls: keyboard/mouse rebinding on Desktop (Keys-1); touch movement mode on CompactTouch.
            _ => {
                if self.layout == crate::LayoutMode::CompactTouch {
                    let mode = self.touch_controls;
                    v.put(
                        ids::BTN_SETTINGS_TOUCH_CONTROLS,
                        UiNode::new(Role::Toggle, "Touch Controls")
                            .sel(mode == crate::TouchControlMode::Joystick)
                            .val(match mode {
                                crate::TouchControlMode::Joystick => "Joystick",
                                crate::TouchControlMode::Buttons => "Buttons",
                            }),
                    );
                } else {
                    for spec in ACTION_REGISTRY.iter().filter(|s| s.rebindable) {
                        let slots = self.keybinds.slots(spec.action);
                        for (slot_idx, fam) in [
                            (0u8, ids::BTN_CONTROLS_BIND_0),
                            (1u8, ids::BTN_CONTROLS_BIND_1),
                        ] {
                            let is_capturing = self.capturing == Some((spec.action, slot_idx));
                            let val = if is_capturing {
                                "Press a key…".to_owned()
                            } else {
                                slots[usize::from(slot_idx)]
                                    .map(short_input_label)
                                    .unwrap_or_else(|| "—".to_owned())
                            };
                            v.named(
                                fam,
                                spec.id,
                                UiNode::new(Role::Button, spec.label.replace("Centre", "Center"))
                                    .sel(is_capturing)
                                    .val(val),
                            );
                        }
                    }
                    v.put(
                        ids::BTN_CONTROLS_RESET_DEFAULTS,
                        UiNode::new(Role::Button, "Reset to Defaults"),
                    );
                }
            }
        }
        v.put(
            ids::READOUT_SETTINGS_CREDITS,
            UiNode::new(Role::Readout, "Credits").val("Original score + ACE Music (acemusic.ai)"),
        );
        v.put(ids::BTN_SETTINGS_CLOSE, UiNode::new(Role::Button, "Close"));
    }

    fn view_share(&self, v: &mut View) {
        if self.share_too_long {
            v.put(
                ids::READOUT_SHARE_CODE,
                UiNode::new(Role::Readout, "Too long to save").val(
                    "This match is too long to save as a file or share by code. You can still \
                     watch the replay right after the match.",
                ),
            );
            v.put(ids::BTN_SHARE_CLOSE, UiNode::new(Role::Button, "Close"));
            return;
        }
        let replay = self.share.starts_with("arrp1.");
        // A Live Trial code is hundreds of KiB — fine within the limit, but too long for most
        // chats. When the code is long, recommend the file, which shares the same match more
        // easily and plays back identically.
        let long_code = replay && self.share.len() > 16 * 1024;
        let (label, code) =
            if replay {
                if self.replay.allow_files {
                    v.put(
                    ids::BTN_SHARE_REPLAY_FILE,
                    UiNode::new(Role::Button, "Save .artreplay").sel(long_code).tip(
                        "A file shares this match more easily than a very long code, and plays \
                         back the same.",
                    ),
                );
                }
                // A full replay can be several MiB. Only the copy action needs the
                // entire code. Leave the snapshot and line layout small.
                let excerpt: String = self.share.chars().take(40).collect();
                (
                    "Includes player names, builds, artwork and the arena",
                    format!("{excerpt}... ({} characters)", self.share.len()),
                )
            } else if self.share.starts_with("arl1.") {
                (
                    "Includes the map name, terrain, spawns and settings",
                    self.share.clone(),
                )
            } else if self.share.starts_with("ari1.") {
                ("One icon and the colors it uses", self.share.clone())
            } else if self.share.starts_with("arb4.") {
                ("Spellbook with custom spell names", self.share.clone())
            } else if self.share.starts_with("arb3.") {
                ("Spellbook with item artwork", self.share.clone())
            } else {
                ("Share Code", self.share.clone())
            };
        v.put(
            ids::READOUT_SHARE_CODE,
            UiNode::new(Role::Readout, label).val(code),
        );
        let recipe = self.current_spell_link().is_some();
        if recipe {
            v.put(
                ids::BTN_SHARE_SPELL,
                UiNode::new(Role::Button, format!("Link spell {}", self.forge.spell + 1))
                    .tip("Copy this spell and its optional custom name. Book names and artwork stay private."),
            );
        }
        v.put(
            ids::BTN_SHARE_COPY,
            UiNode::new(
                Role::Button,
                if replay {
                    "Copy code"
                } else if recipe {
                    "Copy book"
                } else {
                    "Copy"
                },
            ),
        );
        v.put(ids::BTN_SHARE_CLOSE, UiNode::new(Role::Button, "Close"));
    }

    fn view_import(&self, v: &mut View) {
        let replay = self.import.0 == DocKind::Replay;
        if replay {
            if self.replay.has_local_recording {
                v.put(
                    ids::BTN_IMPORT_LAST_REPLAY,
                    UiNode::new(Role::Button, "Watch last match"),
                );
            }
            if self.replay.allow_files {
                v.put(
                    ids::BTN_IMPORT_REPLAY_FILE,
                    UiNode::new(Role::Button, "Open .artreplay")
                        .tip("Choose a local file up to 4 MiB. It stays on this device."),
                );
            }
        }
        v.put(
            ids::INPUT_IMPORT_CODE,
            UiNode::new(
                Role::TextInput,
                if replay {
                    "Paste a replay code"
                } else if self.import.0 == DocKind::Spellbook {
                    "Paste a book code or spell link"
                } else if self.import.0 == DocKind::Level {
                    "Paste a map code"
                } else {
                    "Paste a share code"
                },
            )
            .val(self.import.1.clone()),
        );
        v.put(ids::BTN_IMPORT_PASTE, UiNode::new(Role::Button, "Paste"));
        v.put(
            ids::BTN_IMPORT_CONFIRM,
            UiNode::new(Role::Button, if replay { "Watch" } else { "Import" }).on(!self
                .import
                .1
                .trim()
                .is_empty()),
        );
        v.put(ids::BTN_IMPORT_CANCEL, UiNode::new(Role::Button, "Cancel"));
    }

    fn view_discard(&self, v: &mut View) {
        v.put(
            ids::BTN_DISCARD_CONFIRM,
            UiNode::new(Role::Button, "Discard changes and leave"),
        );
        v.put(
            ids::BTN_DISCARD_CANCEL,
            UiNode::new(Role::Button, "Keep editing"),
        );
        // The reason the editor could not save stays visible behind the choice.
        match self.screen {
            Screen::Spellcraft => self.forge_errors(v),
            Screen::WorldCanvas => self.canvas_errors(v),
            _ => {}
        }
    }
}

fn hold_bit(id: &QaId) -> Option<u8> {
    match id.as_str() {
        "hold.hud.touch.left" => Some(sim::buttons::LEFT),
        "hold.hud.touch.right" => Some(sim::buttons::RIGHT),
        "hold.hud.touch.hover" => Some(sim::buttons::HOVER),
        _ => None,
    }
}

fn screen_label(s: Screen) -> &'static str {
    match s {
        Screen::Title => "Artificers",
        Screen::LobbyRoom => "Match Setup",
        Screen::Spellcraft => "Spellcraft",
        Screen::WorldCanvas => "World Canvas",
        Screen::PixelWardrobe => "Pixel Wardrobe",
        Screen::Match { sandbox: true } => "Practice",
        Screen::Match { sandbox: false } => "Match",
        Screen::Replay => "Replay Viewer",
    }
}

fn modal_label(m: Modal) -> &'static str {
    match m {
        Modal::LobbyCreate => "Create Room",
        Modal::LobbyJoin => "Join Room",
        Modal::P2pHost => "P2P Invite",
        Modal::P2pJoin => "Join P2P Host",
        Modal::Pause => "Paused",
        Modal::Settings => "Settings",
        Modal::PostMatch => "Match Summary",
        Modal::ShareCode => "Share Code",
        Modal::ImportCode => "Import Code",
        Modal::ConfirmDiscard => "Discard Changes?",
        Modal::ConfirmForfeit => "Forfeit the Match?",
        Modal::Party => "Party",
        Modal::Anvil => "Item Anvil — 16×16 Painter",
        Modal::Stamp => "Terrain shape",
        Modal::Codex => "My books",
        Modal::CanvasReplace => "All eight map slots are full",
        Modal::CanvasLibrary => "Maps",
        Modal::CanvasSize => "Map size",
        Modal::HubSimulator => "Runic Simulator",
        Modal::HubMenu => "Lab options",
        Modal::Welcome => "Welcome",
    }
}

/// Privacy / caution subtitle carried as `UiNode.value` on the modal node itself (UA §3.4 C).
fn modal_subtitle(m: Modal) -> Option<&'static str> {
    match m {
        Modal::LobbyCreate | Modal::LobbyJoin | Modal::Party => {
            Some("Other players can save replays with your name, spellbook and artwork.")
        }
        Modal::P2pHost | Modal::P2pJoin => Some(
            "Share P2P codes only with people you trust — codes and direct play reveal your IP address.",
        ),
        _ => None,
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

fn opt(options: &[&str], i: u8) -> String {
    options
        .get(usize::from(i))
        .copied()
        .unwrap_or("")
        .to_owned()
}

fn err_node(msg: &str) -> UiNode {
    let mut n = UiNode::new(Role::Error, msg);
    n.error_text = Some(msg.to_owned());
    n
}

/// Builder helpers on nodes (private: `UiNode` itself is contract).
trait NodeExt {
    fn on(self, enabled: bool) -> Self;
    fn sel(self, selected: bool) -> Self;
    fn val(self, value: impl Into<String>) -> Self;
    fn err(self, error: Option<String>) -> Self;
}

impl NodeExt for UiNode {
    fn on(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    fn sel(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    fn val(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }
    fn err(mut self, error: Option<String>) -> Self {
        self.error_text = error;
        self
    }
}

/// Snapshot node accumulator.
#[derive(Default)]
struct View {
    nodes: BTreeMap<QaId, UiNode>,
}

impl View {
    fn put(&mut self, id: impl Into<QaId>, node: UiNode) {
        self.nodes.insert(id.into(), node);
    }

    /// Indexed family member; out-of-range indices are dropped (never panics).
    fn fam(&mut self, f: FamilyId, i: usize, node: UiNode) {
        if let Some(id) = u16::try_from(i).ok().and_then(|i| f.at(i)) {
            self.nodes.insert(id, node);
        }
    }

    /// Named or open family member.
    fn named(&mut self, f: FamilyId, name: &str, node: UiNode) {
        if let Some(id) = f.named(name) {
            self.nodes.insert(id, node);
        }
    }

    fn error(&mut self, id: impl Into<QaId>, msg: &str) {
        let id = id.into();
        let msg = fitted(id.as_str(), msg);
        self.nodes.insert(id, err_node(&msg));
    }
}

/// `card.forge.module.<id>`-safe slug of a data id.
fn slug(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'0'..=b'9' | b'_' => char::from(b),
            b'A'..=b'Z' => char::from(b.to_ascii_lowercase()),
            _ => '_',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{ModuleRef, SpellRef, Spellbook, UtilityId};

    #[test]
    fn stored_heavy_book_loads_but_missing_shot_falls_back_to_default() {
        let cat = Arc::new(Catalog::stub());
        let heavy = SpellRef(vec![ModuleRef {
            module: cat.module("apex_meteor").unwrap(),
            material: None,
        }]);
        let mut book = Spellbook {
            name: "Heavy".into(),
            spell_names: Default::default(),
            spells: std::array::from_fn(|_| heavy.clone()),
            ultimates: std::array::from_fn(|_| heavy.clone()),
            swift: UtilityId(0),
        };
        let load = |book: &Spellbook| {
            let mut model = UiModel::new(cat.clone(), 42);
            model.load_books(vec![(
                book.clone(),
                content::ItemLooks::default_templates(),
            )]);
            model.lab_book().clone()
        };
        assert_eq!(load(&book), book);
        book.ultimates[1].0[0].module = cat.module("apex_nova").unwrap();
        assert_eq!(
            sim::validate_spellbook(&cat.tables, &book).unwrap_err(),
            vec![sim::SpellbookError::MissingDelivery { slot: 6 }]
        );
        let fallback = load(&book);
        assert_eq!(
            fallback, cat.presets[0],
            "the bad one stays stored, out of the list"
        );
        assert!(sim::validate_spellbook(&cat.tables, &fallback).is_ok());
    }

    #[test]
    fn touch_controls_defaults_to_joystick_and_toggles_buttons() {
        let cat = Arc::new(Catalog::stub());
        let mut model = UiModel::new(cat, 42);
        model.set_layout(crate::LayoutMode::CompactTouch);
        assert_eq!(model.touch_controls(), crate::TouchControlMode::Joystick);

        // Open Settings -> Controls tab: toggle is visible and shows "Joystick".
        model.update(UiAction::Key("Comma".into()));
        model.update(UiAction::Click(ids::TAB_SETTINGS_CONTROLS.id()));
        let snap = model.view();
        let node = snap
            .nodes
            .get(&ids::BTN_SETTINGS_TOUCH_CONTROLS.id())
            .expect("btn.settings.touch_controls visible in CompactTouch Controls tab");
        assert_eq!(node.value.as_deref(), Some("Joystick"));
        assert!(node.selected);

        // Clicking toggles to Buttons and emits device-local StorageOp::Save.
        let effs = model.update(UiAction::Click(ids::BTN_SETTINGS_TOUCH_CONTROLS.id()));
        assert_eq!(model.touch_controls(), crate::TouchControlMode::Buttons);
        assert!(effs.iter().any(|e| matches!(
            e,
            UiEffect::Storage(crate::StorageOp::Save { key, bytes })
                if key == keys::TOUCH_CONTROLS && bytes == b"buttons"
        )));
        let snap = model.view();
        let node = snap
            .nodes
            .get(&ids::BTN_SETTINGS_TOUCH_CONTROLS.id())
            .unwrap();
        assert_eq!(node.value.as_deref(), Some("Buttons"));
        assert!(!node.selected);

        // Loaded from storage restores Joystick cleanly.
        model.update(UiAction::Loaded {
            key: keys::TOUCH_CONTROLS.into(),
            bytes: Some(b"joystick".to_vec()),
        });
        assert_eq!(model.touch_controls(), crate::TouchControlMode::Joystick);
    }

    #[test]
    fn keybinds_rebind_conflict_swap_escape_unbind_reset_and_corrupt_load() {
        let cat = Arc::new(Catalog::stub());
        let mut model = UiModel::new(cat, 42);
        // Open Settings -> Controls on Desktop.
        model.update(UiAction::Key("Comma".into()));
        model.update(UiAction::Click(ids::TAB_SETTINGS_CONTROLS.id()));

        let swift0 = ids::BTN_CONTROLS_BIND_0.named("match.swift").unwrap();
        let ult1_alt = ids::BTN_CONTROLS_BIND_1.named("match.slot.6").unwrap();
        let snap = model.view();
        assert_eq!(snap.nodes.get(&swift0).unwrap().value.as_deref(), Some("Q"));
        assert_eq!(
            snap.nodes.get(&ult1_alt).unwrap().value.as_deref(),
            Some("E")
        );
        assert!(
            snap.nodes
                .contains_key(&ids::BTN_CONTROLS_RESET_DEFAULTS.id())
        );

        // 1. Rebind Swift to KeyV via UiAction::Rebind + CaptureInput and read the table.
        model.update(UiAction::Rebind {
            action: KeyAction::Swift,
            slot: 0,
        });
        assert_eq!(model.capturing(), Some((KeyAction::Swift, 0)));
        assert_eq!(
            model.view().nodes.get(&swift0).unwrap().value.as_deref(),
            Some("Press a key…")
        );
        let effs = model.update(UiAction::CaptureInput("key:KeyV".into()));
        assert_eq!(model.capturing(), None);
        assert!(model.keybinds().matches_key(KeyAction::Swift, "KeyV"));
        assert!(effs.iter().any(|e| matches!(
            e,
            UiEffect::Storage(crate::StorageOp::Save { key, bytes })
                if key == keys::KEYBINDS
                    && core::str::from_utf8(bytes).unwrap_or("").contains(r#""match.swift":["key:KeyV",null]"#)
        )));

        // 2. Bind an already-used key (KeyE from Ultimate1) -> two-way swaps KeyV into Ultimate1 Alt and shows info notice on err.controls.conflict.
        model.update(UiAction::Click(swift0.clone()));
        model.update(UiAction::CaptureInput("key:KeyE".into()));
        assert!(model.keybinds().matches_key(KeyAction::Swift, "KeyE"));
        assert!(!model.keybinds().matches_key(KeyAction::Ultimate1, "KeyE"));
        assert!(model.keybinds().matches_key(KeyAction::Ultimate1, "KeyV"));
        let snap = model.view();
        assert_eq!(snap.nodes.get(&swift0).unwrap().value.as_deref(), Some("E"));
        assert_eq!(
            snap.nodes.get(&ult1_alt).unwrap().value.as_deref(),
            Some("V")
        );
        let err = snap
            .nodes
            .get(&ids::ERR_CONTROLS_CONFLICT.id())
            .expect("conflict notice must be visible");
        assert!(err.error_text.as_deref().unwrap_or("").contains("Spell 6"));
        assert!(err.error_text.as_deref().unwrap_or("").contains("Swapped"));

        // 3. Escape cancels capture without modifying bindings or closing modal.settings.
        model.update(UiAction::Click(swift0.clone()));
        assert_eq!(model.capturing(), Some((KeyAction::Swift, 0)));
        model.update(UiAction::CaptureInput("key:Escape".into()));
        assert_eq!(model.capturing(), None);
        assert_eq!(model.modals(), &[Modal::Settings]);
        assert!(model.keybinds().matches_key(KeyAction::Swift, "KeyE"));

        // 4. Reserved key (F5, Ctrl, chord) is refused with err.controls.conflict.
        model.update(UiAction::Click(swift0.clone()));
        model.update(UiAction::CaptureInput("key:F5".into()));
        assert_eq!(model.capturing(), None);
        assert!(model.keybinds().matches_key(KeyAction::Swift, "KeyE"));
        assert_eq!(
            model.last_rejection(),
            Some(&ids::ERR_CONTROLS_CONFLICT.id())
        );
        assert!(
            model
                .view()
                .nodes
                .contains_key(&ids::ERR_CONTROLS_CONFLICT.id())
        );

        // 5. Shift alone and Tab are bindable.
        model.update(UiAction::Rebind {
            action: KeyAction::Swift,
            slot: 1,
        });
        model.update(UiAction::CaptureInput("key:ShiftLeft".into()));
        assert!(model.keybinds().matches_key(KeyAction::Swift, "ShiftLeft"));

        model.update(UiAction::Rebind {
            action: KeyAction::Swift,
            slot: 1,
        });
        model.update(UiAction::CaptureInput("key:Tab".into()));
        assert!(model.keybinds().matches_key(KeyAction::Swift, "Tab"));
        assert!(!model.keybinds().matches_key(KeyAction::Overview, "Tab"));

        // 6. Unbind clears the slot and persists.
        let effs = model.update(UiAction::Unbind {
            action: KeyAction::Swift,
            slot: 1,
        });
        assert!(!model.keybinds().matches_key(KeyAction::Swift, "Tab"));
        assert!(effs.iter().any(|e| matches!(
            e,
            UiEffect::Storage(crate::StorageOp::Save { key, .. }) if key == keys::KEYBINDS
        )));

        // 7. Reset restores all defaults and clears conflict notice.
        model.update(UiAction::ResetBinds);
        assert_eq!(model.keybinds(), &KeyBinds::defaults());
        assert!(
            !model
                .view()
                .nodes
                .contains_key(&ids::ERR_CONTROLS_CONFLICT.id())
        );

        // 8. Loading JSON with unknown action, unknown key, and conflict yields cleaned table + notice.
        let dirty = br#"{
            "v": 1,
            "binds": {
                "bogus.action": ["key:KeyZ", null],
                "match.swift": ["key:NotARealKey", "key:KeyA"]
            }
        }"#;
        model.update(UiAction::Loaded {
            key: keys::KEYBINDS.into(),
            bytes: Some(dirty.to_vec()),
        });
        // Unknown key fell back to default Q; conflict with MoveLeft's KeyA unbound slot 1 + notice.
        assert_eq!(
            model.keybinds().slots(KeyAction::Swift),
            [Some("key:KeyQ"), None]
        );
        assert!(model.keybinds().matches_key(KeyAction::MoveLeft, "KeyA"));
        assert!(
            model
                .view()
                .nodes
                .contains_key(&ids::ERR_CONTROLS_CONFLICT.id())
        );

        // 9. Corrupt JSON / bad version never fails and restores defaults cleanly.
        model.update(UiAction::Loaded {
            key: keys::KEYBINDS.into(),
            bytes: Some(b"{broken json".to_vec()),
        });
        assert_eq!(model.keybinds(), &KeyBinds::defaults());
    }

    #[test]
    fn ux0_copy_scrub_and_baseline_tooltips_across_screens() {
        let cat = Arc::new(Catalog::stub());
        let mut m = UiModel::new(cat, 1234);

        let assert_clean = |snap: &UiSnapshot, where_: &str| {
            for (id, n) in &snap.nodes {
                for field in [
                    Some(n.label.as_str()),
                    n.value.as_deref(),
                    n.error_text.as_deref(),
                ]
                .into_iter()
                .flatten()
                {
                    let lower = field.to_ascii_lowercase();
                    assert!(
                        !lower.contains("wizard"),
                        "{where_} {id} contains legacy 'wizard': {field:?}"
                    );
                    assert!(
                        !field.contains("Arcane Meltdown"),
                        "{where_} {id} contains 'Arcane Meltdown': {field:?}"
                    );
                    assert!(
                        !field.contains("gust_wave"),
                        "{where_} {id} contains raw 'gust_wave': {field:?}"
                    );
                    assert!(
                        !field.contains("1 pts"),
                        "{where_} {id} contains ungrammatical '1 pts': {field:?}"
                    );
                    assert!(
                        !lower.contains("unmuted"),
                        "{where_} {id} contains 'unmuted': {field:?}"
                    );
                    assert!(
                        !field.contains("Colour"),
                        "{where_} {id} contains UK 'Colour': {field:?}"
                    );
                    assert!(
                        !field.contains("Centre"),
                        "{where_} {id} contains UK 'Centre': {field:?}"
                    );
                    assert!(
                        !field.contains("Sandbox (You)"),
                        "{where_} {id} contains 'Sandbox (You)': {field:?}"
                    );
                    assert!(
                        !field.contains("★U1"),
                        "{where_} {id} contains tofu '★U1': {field:?}"
                    );
                }
            }
        };

        // Sound lives in Lab options alongside Settings.
        m.update(UiAction::Key("Escape".into()));
        let s = m.view();
        assert_clean(&s, "title");
        assert_eq!(
            s.nodes[&ids::BTN_GLOBAL_MUTE.id()].value.as_deref(),
            Some("Sound: On")
        );
        m.update(UiAction::Click(ids::BTN_GLOBAL_MUTE.id()));
        assert_eq!(
            m.view().nodes[&ids::BTN_GLOBAL_MUTE.id()].value.as_deref(),
            Some("Sound: Muted")
        );

        // 2. Settings (all tabs): Color-blind Mode, Center Camera.
        m.update(UiAction::Click(ids::BTN_TITLE_SETTINGS.id()));
        assert_clean(&m.view(), "settings.audio");
        m.update(UiAction::Click(ids::TAB_SETTINGS_A11Y.id()));
        let s = m.view();
        assert_clean(&s, "settings.a11y");
        assert_eq!(
            s.nodes[&ids::SELECT_SETTINGS_COLORBLIND.id()].label,
            "Color-blind Mode"
        );
        m.update(UiAction::Click(ids::TAB_SETTINGS_CONTROLS.id()));
        let s = m.view();
        assert_clean(&s, "settings.controls");
        let center_id = ids::BTN_CONTROLS_BIND_0.named("camera.center").unwrap();
        assert_eq!(s.nodes[&center_id].label, "Center Camera");
        m.update(UiAction::Click(ids::BTN_SETTINGS_CLOSE.id()));

        // 3. Spellcraft: every rune card has a rich 2-tier tooltip, no raw gust_wave or "1 pts".
        m.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        m.update(UiAction::Click(ids::TAB_CRAFT_UTILITY.id()));
        let s = m.view();
        assert_clean(&s, "spellcraft");
        let mut rune_count = 0;
        for (id, n) in &s.nodes {
            if id.as_str().starts_with("card.craft.rune.") {
                rune_count += 1;
                let tip = n
                    .tooltip
                    .as_ref()
                    .unwrap_or_else(|| panic!("missing tooltip on {id}"));
                assert!(!tip.title.is_empty());
                assert!(!tip.summary.is_empty());
                assert!(!tip.chips.is_empty(), "missing chips on {id}");
            }
        }
        assert!(rune_count > 0);
        m.update(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));

        // 4. World Canvas: every material swatch has a tooltip; validator uses plain English.
        m.update(UiAction::Click(ids::STATION_HUB_WORLDS.id()));
        let s = m.view();
        assert_clean(&s, "world_canvas");
        let val = s.nodes[&ids::BADGE_CANVAS_VALIDATOR.id()]
            .value
            .as_deref()
            .unwrap_or("");
        assert_eq!(val, "Needs 2+ spawns & terrain");
        let mut mat_count = 0;
        for (id, n) in &s.nodes {
            if id.as_str().starts_with("palette.canvas.mat.") {
                mat_count += 1;
                let tip = n
                    .tooltip
                    .as_ref()
                    .unwrap_or_else(|| panic!("missing tooltip on {id}"));
                assert!(!tip.summary.is_empty());
                assert!(!tip.chips.is_empty());
            }
        }
        assert!(mat_count > 0);
        m.update(UiAction::Click(ids::BTN_CANVAS_EXIT.id()));

        // 5. Pixel Wardrobe: Color N (US English).
        m.update(UiAction::Click(ids::STATION_HUB_CUSTOMIZE.id()));
        assert_clean(&m.view(), "wardrobe");
        m.update(UiAction::Click(ids::BTN_WARDROBE_SAVE_BACK.id()));

        // 6. Match HUD (Trial Lab sandbox + stain + danger): tooltips & "Artificer (You)".
        m.update(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
        m.update(UiAction::Click(ids::BTN_TITLE_SANDBOX.id()));
        m.update(UiAction::HudFacts(Box::new(crate::HudFacts {
            phase: Some(sim::TurnPhase::Sandbox),
            round: 1,
            artificers: vec![crate::HudArtificer {
                id: sim::ArtificerId(0),
                team: sim::TeamId(0),
                hp: 120,
                hover: 100,
                stain: Some((sim::tables::StatusKind::Wet, 60)),
                danger: true,
                name: "Sandbox".into(),
                seat: Some(sim::SeatId(0)),
                is_local: true,
                is_active: true,
                lives: None,
                down: false,
                leads: false,
            }],
            ..crate::HudFacts::default()
        })));
        let s = m.view();
        assert_clean(&s, "match_hud");
        assert_eq!(
            s.nodes[&ids::HUD_ARTIFICER_HP.at(0).unwrap()].label,
            "Artificer (You)"
        );
        for slot in 0..sim::SLOTS as u16 {
            assert!(
                s.nodes[&ids::BTN_HUD_SPELL.at(slot).unwrap()]
                    .tooltip
                    .is_some(),
                "missing tooltip on spell slot {slot}"
            );
        }
        assert!(s.nodes[&ids::BTN_HUD_UTILITY.id()].tooltip.is_some());
        assert!(
            s.nodes[&ids::HUD_ARTIFICER_STAIN.at(0).unwrap()]
                .tooltip
                .is_some()
        );
        assert!(
            s.nodes[&ids::HUD_ARTIFICER_DANGER.at(0).unwrap()]
                .tooltip
                .is_some()
        );
    }

    #[test]
    fn title_shortcuts_yield_to_remapped_movement_keys() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        assert_eq!(
            m.key_target("KeyF"),
            Some(ids::STATION_HUB_CRAFTING.id()),
            "default binds keep KeyF as the Crafting shortcut"
        );
        m.keybinds_mut()
            .rebind(KeyAction::MoveRight, 0, "key:KeyF".into())
            .unwrap();
        assert_eq!(
            m.key_target("KeyF"),
            None,
            "remapped movement key must not open Crafting in the Lab"
        );
        m.keybinds_mut()
            .rebind(KeyAction::Hover, 0, "key:KeyE".into())
            .unwrap();
        assert!(m.keybinds().is_movement_key("KeyE"));
        let anvil = ids::STATION_HUB_CRAFTING.id();
        assert_eq!(m.view().nodes[&anvil].value.as_deref(), Some("Click"));
        m.set_layout(crate::LayoutMode::CompactTouch);
        assert_eq!(m.view().nodes[&anvil].value.as_deref(), Some("Tap"));
        assert_eq!(
            m.key_target("KeyB"),
            Some(ids::STATION_HUB_WORLDS.id()),
            "unrelated Lab shortcuts continue to work"
        );
    }

    #[test]
    fn modified_f8_never_opens_feedback_but_bare_f8_does() {
        let mut m = UiModel::new(Arc::new(Catalog::stub()), 7);
        for combo in ["Ctrl+F8", "Cmd+F8", "Meta+F8", "Alt+F8", "Shift+F8"] {
            assert!(
                m.update(UiAction::Key(combo.into())).is_empty(),
                "{combo} must not open feedback"
            );
            assert!(
                !m.view().nodes.contains_key(&ids::TOAST_SHARE_COPIED.id()),
                "{combo} must not emit feedback toast"
            );
        }
        assert!(
            !m.update(UiAction::Key("F8".into())).is_empty(),
            "bare F8 must still open feedback"
        );
        // Feedback must also open on modals like Welcome (persistent top pill & F8).
        m.open(Modal::Welcome);
        assert!(
            !m.update(UiAction::Click(ids::BTN_FEEDBACK_OPEN.id()))
                .is_empty(),
            "Feedback button must work on Modal::Welcome"
        );
        assert!(
            !m.update(UiAction::Key("F8".into())).is_empty(),
            "bare F8 must work on Modal::Welcome"
        );
        assert!(
            m.update(UiAction::Key("Ctrl+F8".into())).is_empty(),
            "Ctrl+F8 must remain blocked on Modal::Welcome"
        );
        m.set_feedback_active(true);
        assert!(
            m.update(UiAction::Click(ids::BTN_FEEDBACK_OPEN.id()))
                .is_empty(),
            "feedback_active guard must still block reopening"
        );
    }
}
