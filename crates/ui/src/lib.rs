//! Bevy-free UI model (tech §10, D11): screens, modals, forms and validation as plain data, a
//! pure `update(action) -> effects`, and a pure `view() -> UiSnapshot` that the Bevy view draws
//! and the UI walkers (headless, browser, crawler) read.
//!
//! No Bevy, sockets, storage or clocks here: time arrives as [`UiAction::Tick`], service results
//! as actions, and everything with a side effect leaves as a [`UiEffect`] for the shell.
//!
//! - [`model::UiModel`]: every screen and modal of UA Part III.
//! - [`shell::HeadlessShell`]: runs effects against stub services (in-memory storage, a loopback
//!   lobby, a scripted match) so the model can be driven end to end without I/O.
//! - [`walk`]: the suite interpreter (`tests/ui/suite_*.json`), coverage (UI-2) and the random
//!   crawler (UI-3/4/5).
//!
//! The snapshot, action and effect types and the [`ids`] registry are the contract.

pub mod catalog;
pub mod codex;
pub mod docs;
pub mod ids;
pub mod keys;
pub mod keywords;
pub mod model;
pub mod shell;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfileOp {
    Inspect,
    DownloadOriginal,
    Recover,
    Export,
    Pick,
    Cancel,
    Merge,
    Replace,
    Browse(i8),
    Restore,
}

/// Only these facts reach the view. Backup bytes, ids and database revisions
/// never enter the UI tree or the QA effect history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfileEvent {
    Status {
        state: String,
        counts: String,
        spare: bool,
        recoverable: bool,
        allow_fresh: bool,
        files: bool,
    },
    Preview(String),
    Library {
        entry: String,
        action: String,
    },
    Message(String),
    Notice(String),
    Reload,
}
pub mod walk;

pub use catalog::Catalog;
pub use keys::{KeyAction, KeyBinds, KeyContext};
pub use model::{
    CastSelection, Hazard, RuneMenu, RuneOption, UiModel, lasting_damage, variant_name,
    workshop_card, workshop_card_id, workshop_warnings,
};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use ids::QaId;

/// Everything a walker can see (tech §10.1). Also what `window.__artificers_ui.snapshot()`
/// returns, as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSnapshot {
    /// The current `screen.*` id.
    pub active_screen: QaId,
    /// Open `modal.*` ids, bottom to top.
    pub open_modals: Vec<QaId>,
    /// Visible nodes only.
    pub nodes: BTreeMap<QaId, UiNode>,
    /// No transition, pending effect or toast timer outstanding. Walkers wait on this, never on
    /// sleeps.
    pub settled: bool,
    /// The layout the model is laid out for (mobile spec §7, tech §10). Absent in older JSON.
    #[serde(default)]
    pub layout: LayoutMode,
}

/// Desktop (mouse and keyboard) or compact touch (phone landscape). The model owns the mode; the
/// host only sets it ([`UiModel::set_layout`]): the client from `(pointer: coarse)` and the
/// viewport, or `?layout=compact_touch|desktop`. Changing it changes visibility only.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    #[default]
    Desktop,
    CompactTouch,
}

/// Touch movement control mode in `CompactTouch` (Mob-Joystick).
/// Device-local preference (default `Joystick`); never synced in profiles or wire protocol.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TouchControlMode {
    #[default]
    Joystick,
    Buttons,
}

/// The layouts a registered id appears in. UI-2 coverage is owed per layout: a desktop run owes
/// `Both + Desktop`, a compact run `Both + CompactTouch`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    #[default]
    Both,
    Desktop,
    CompactTouch,
}

impl Scope {
    /// Whether an id with this scope is owed by `layout` in UI-2 coverage.
    pub const fn includes(self, layout: LayoutMode) -> bool {
        matches!(
            (self, layout),
            (Scope::Both, _)
                | (Scope::Desktop, LayoutMode::Desktop)
                | (Scope::CompactTouch, LayoutMode::CompactTouch)
        )
    }
}

/// Minimum size of an actionable node in compact touch layout, CSS px (mobile spec §2.1; UI-8).
pub const MIN_TOUCH_TARGET: u32 = 44;

pub use sim::workshop_rune;

/// Formats a complexity point count with proper singular/plural (`"1 pt"`, `"3 pts"`).
pub fn fmt_pts(n: u16) -> String {
    if n == 1 {
        "1 pt".to_owned()
    } else {
        format!("{n} pts")
    }
}

/// Formats a `snake_case` content identifier into human title case (`"gust_wave"` → `"Gust Wave"`,
/// `"painters_bridge"` → `"Painter's Bridge"`).
pub fn human_id(id: &str) -> String {
    // Stable data IDs are shared by code, scripts and replays. Every
    // player-facing list, including the match log, uses the workshop names.
    match id {
        "painters_bridge" => return "Painter's Bridge".into(),
        "range_up" => return "Range".into(),
        "size_up" => return "Size".into(),
        "duration_up" => return "Duration".into(),
        "cooldown_up" => return "Cooldown −1".into(),
        "split" | "split_ring" => return "Split".into(),
        "homing_drift" => return "Seek".into(),
        "phase_step" => return "Blink".into(),
        "airburst" => return "At Peak".into(),
        "short_fuse" => return "Short".into(),
        "timed_fuse" => return "Long".into(),
        "explosive" => return "Explode".into(),
        "power_up" => return "Power".into(),
        "force_up" => return "Force".into(),
        _ => {}
    }
    id.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or_else(String::new, |f| {
                f.to_uppercase().collect::<String>() + c.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Lightweight two-tier tooltip / inspect payload carried on any [`UiNode`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tooltip {
    pub title: String,
    /// Tier 1: 1-line plain-English intent.
    pub summary: String,
    /// Tier 2: compact mechanical stats / role / cost / hazard chips.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chips: Vec<String>,
    /// Keyword keys expanded from [`crate::keywords`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
}

/// One visible node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiNode {
    pub role: Role,
    pub label: String,
    pub enabled: bool,
    /// Selected tab, toggled toggle, chosen option, active tool.
    pub selected: bool,
    /// Current value of inputs, selects, sliders, meters, readouts.
    pub value: Option<String>,
    /// For `err.*` nodes and nodes carrying a validation message.
    pub error_text: Option<String>,
    /// Filled in by the Bevy view; `None` in headless. Ignored by UI-7's snapshot comparison.
    pub bounds: Option<Rect>,
    /// Optional two-tier tooltip / inspect payload (desktop hover card & mobile inspect strip).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<Tooltip>,
    /// Optional identity of the person, seat, or row this control acts on; counted alongside
    /// `label` when guarding against mid-press or recent meaning changes in place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

impl UiNode {
    /// An enabled, unselected node with no value.
    pub fn new(role: Role, label: impl Into<String>) -> UiNode {
        UiNode {
            role,
            label: label.into(),
            enabled: true,
            selected: false,
            value: None,
            error_text: None,
            bounds: None,
            tooltip: None,
            target: None,
        }
    }

    /// Identifies the person, seat, or row this control acts on (e.g. `"seat:2"`, `"member:5"`).
    pub fn target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    /// Attaches a Tier-1 tooltip whose title defaults to this node's label.
    pub fn tip(mut self, summary: impl Into<String>) -> Self {
        self.tooltip = Some(Tooltip {
            title: self.label.clone(),
            summary: summary.into(),
            chips: Vec::new(),
            keywords: Vec::new(),
        });
        self
    }

    /// Attaches a full two-tier tooltip with optional mechanical chips and keyword keys.
    pub fn tip_full(
        mut self,
        title: impl Into<String>,
        summary: impl Into<String>,
        chips: impl IntoIterator<Item = impl Into<String>>,
        keywords: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.tooltip = Some(Tooltip {
            title: title.into(),
            summary: summary.into(),
            chips: chips.into_iter().map(Into::into).collect(),
            keywords: keywords.into_iter().map(Into::into).collect(),
        });
        self
    }
}

/// Node role, from the UA tables' "Role" column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Role {
    Screen,
    Modal,
    Button,
    Toggle,
    Tab,
    TextInput,
    Select,
    Slider,
    /// Drag/click slot (cast-chain rail).
    Slot,
    /// Draggable/clickable module card, preset card.
    Card,
    /// Colour or material swatch.
    Swatch,
    /// Painter tool radio or prefab stamp.
    Tool,
    /// Coordinate-addressed canvas (tech §10.1).
    Canvas,
    Meter,
    Readout,
    Badge,
    List,
    Panel,
    Toast,
    /// A control that is held, not clicked (touch movement pad): `UiAction::Hold`.
    Hold,
    /// `err.*` nodes.
    Error,
    /// HUD widgets that are read, not clicked.
    Hud,
}

/// Viewport rectangle in logical pixels, origin top-left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// The only way UI state changes (tech §10.1): `UiModel::update(&mut self, UiAction) ->
/// Vec<UiEffect>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiAction {
    ContinuingMatch(Box<PostMatchFacts>),
    Watchers(Vec<String>),
    ResumeWatch,
    CameraFree(bool),
    // --- Input, addressed by QA id (UA §3.1 semantic actions).
    Click(QaId),
    Hover(QaId),
    /// A tap or a click opened the explanation of a rune in the library, or it closed again. While it is
    /// open it offers Add.
    Inspect(Option<QaId>),
    /// Replace the text of an input.
    Type {
        id: QaId,
        text: String,
    },
    Select {
        id: QaId,
        option: String,
    },
    /// A named key, e.g. `"Escape"`, `"Enter"`, `"KeyQ"`, `"Digit1"` (DOM `KeyboardEvent.code`).
    Key(String),
    Drag {
        from: QaId,
        to: QaId,
    },
    /// Coordinate-addressed input on a `Role::Canvas` node, in the canvas's own pixel space.
    Canvas {
        id: QaId,
        op: CanvasOp,
    },
    /// Press (`down: true`) or release a `Role::Hold` node. A held node is `selected` and sets its
    /// bit in [`UiModel::held`]; holds release on screen change, modal open, blur and layout change.
    Hold {
        id: QaId,
        down: bool,
    },
    /// Begin capturing a new keybind for `action` slot `slot` (`0` or `1`; seats-and-keys-spec §2.2).
    Rebind {
        action: KeyAction,
        slot: u8,
    },
    /// Deliver a captured input string (`"key:KeyQ"`, `"mouse:0"`, `"key:Escape"`, …) while
    /// capturing a keybind (seats-and-keys-spec §2.2).
    CaptureInput(String),
    /// Clear `action` slot `slot` (`0` or `1`; seats-and-keys-spec §2.2).
    Unbind {
        action: KeyAction,
        slot: u8,
    },
    /// Reset all keybinds back to registry defaults (seats-and-keys-spec §2.2).
    ResetBinds,

    // --- Time.
    /// Milliseconds since the last tick. The model never reads a clock.
    Tick {
        dt_ms: u32,
    },

    // --- Service results, fed back by the shell.
    RoomJoined {
        lobby: Box<proto::LobbyState>,
        seat: Option<sim::SeatId>,
    },
    LobbyChanged(Box<proto::LobbyState>),
    JoinFailed(proto::ErrorCode),
    /// The room started but this client could not build the match (a map that does not fit
    /// every player, a file that failed to load): back to the title, saying why.
    MatchBuildFailed(String),
    /// Room session halted after repeated rapid post-welcome drops (duplicate tab with the same
    /// seat token): return to the title screen with `"Room is open in another tab"`.
    RoomReplacedInAnotherTab,
    /// The player asked for their seat back. `over`: its room has gone, else it did not answer.
    ReturnFailed {
        over: bool,
    },
    /// Room creation failed (relay unreachable, timeout, 5xx): `err.create.server_failed`.
    CreateFailed,
    /// Serverless P2P signalling results (UA §3.4 C).
    P2p(P2pEvent),
    /// The match is over (sim `Needs::Finished`, a resolved concede, or no-contest): opens
    /// `modal.post_match`.
    MatchOver(Box<PostMatchFacts>),
    /// A reload got the agreed result without a complete match history.
    TrialEnded(sim::Outcome),
    /// A read-out for a canvas node (testbox state hash, live-physics cell counts …), shown as
    /// the node's `value` so suites can assert on it.
    CanvasReadout {
        id: QaId,
        value: String,
    },
    /// The network transport changed (UA `badge.lobby.transport`, `hud.net.transport`).
    Transport(TransportState),
    /// (Admin) the claim token of each LLM Harness Slot seat, display form (32 hex digits,
    /// `SeatToken::to_hex`): `readout.lobby.llm_token.<idx>` while the slot is unclaimed.
    ClaimTokens(Vec<(sim::SeatId, String)>),
    /// Decoded title of a room's custom level blob once it has arrived over the wire.
    LevelName {
        hash: sim::BlobHash,
        name: String,
    },
    Saved {
        key: String,
    },
    Loaded {
        key: String,
        bytes: Option<Vec<u8>>,
    },
    Profile(ProfileEvent),
    ClipboardFailed,
    /// Facts derived from the sim each frame, so the HUD is walked like a menu.
    HudFacts(Box<HudFacts>),
    /// Live replay playback telemetry (Replay-2).
    ReplayFacts(Box<ReplayFacts>),
    /// Exported shareable replay code (`arrp1.<base64url>`).
    ReplayExported(String),
    /// The replay is too long to save or share within the game's own import budget; open the
    /// share window to explain. Watch Replay still works.
    ReplayTooLongToShare,
    ReplayDownloadStarted,
    /// Importing a replay share code failed validation (`err.import.invalid_replay`).
    ReplayImportFailed(String),
    /// Global persistent party session events (`Party-2`, hub-spec §4).
    Party(PartyUiEvent),
    /// Bounded recipe fragment. Opens a read-only comparison from an idle title.
    TrySpell(String),
    /// The room declined a stored seat before Welcome because play is too far along.
    LateReturn,
    /// The server speaks another version than this page, which was making a room or coming back to one.
    Outdated,
    /// A returning player missed the end of a split Live Trial.
    TrialUnconfirmed(proto::RoomCode),
}

/// Connection lifecycle of the global persistent party socket, surfaced in the Party Banner/Panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyConnStatus {
    #[default]
    Disconnected,
    Creating,
    Connecting,
    Connected,
    Reconnecting,
    IdleHidden,
}

/// Outbound commands from `UiModel` to the party service (`ClientParty` / `LoopbackParty`).
///
/// `PartySecret` inside `Join` redacts itself in `Debug` (`PartySecret([REDACTED])`) and is never
/// surfaced in `UiSnapshot`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartyOp {
    Create {
        name: String,
    },
    Join {
        code: proto::PartyCode,
        name: String,
        secret: Option<proto::PartySecret>,
    },
    Leave,
    SetName(String),
    SetPresence(proto::Presence),
    AnnounceGame {
        room: proto::RoomCode,
        replacing: Option<proto::RoomCode>,
    },
    ClearGame {
        room: proto::RoomCode,
    },
    Kick(proto::MemberId),
    TransferLeader(proto::MemberId),
    SetOpen(bool),
    SetMembersCanLaunch(bool),
}

/// Inbound events from the party service into `UiModel`. Never contains tokens or secrets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartyUiEvent {
    Welcome {
        member_id: proto::MemberId,
        state: Box<proto::PartyState>,
    },
    State(Box<proto::PartyState>),
    CodeRotated {
        code: proto::PartyCode,
    },
    IdleDisconnected,
    Reconnecting,
    Reconnected,
    Kicked,
    Left,
    Error(proto::PartyErrorCode),
    Failed(String),
}

/// Coordinate-addressed canvas operations (tech §10.1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CanvasOp {
    Paint {
        x: i32,
        y: i32,
    },
    ClickAt {
        x: i32,
        y: i32,
    },
    DragPath(Vec<(i32, i32)>),
    /// Pointer pressed down on an editor canvas: starts a live continuous stroke (capturing a
    /// single pre-stroke Undo snapshot) and paints/previews immediately at `(x, y)`.
    StrokeStart {
        x: i32,
        y: i32,
    },
    /// Pointer moved while held down during a live stroke: paints/updates continuously through
    /// `(x, y)` without pushing another Undo snapshot.
    StrokeMove {
        x: i32,
        y: i32,
    },
    /// Pointer released at the end of a live stroke: finalizes/commits the stroke cleanly.
    StrokeEnd {
        x: i32,
        y: i32,
    },
}

/// Network transport state for the badges (tech §4.6: relay first, P2P as fallback).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransportState {
    Relay { rtt_ms: u16 },
    P2p { rtt_ms: u16 },
    Local,
    Reconnecting,
}

/// HUD facts derived from the sim each frame (tech §10.1). Filled by the shell; the model turns
/// them into `hud.*` nodes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HudFacts {
    /// Practice tools show the state of the arena, including another player's changes.
    #[serde(default)]
    pub walking_dummies: bool,
    pub phase: Option<sim::TurnPhase>,
    pub turn: u32,
    pub round: u16,
    /// Ticks left in the current phase, if timed.
    pub ticks_left: Option<u32>,
    pub wind_pct: i8,
    pub active_seat: Option<sim::SeatId>,
    /// The artificer whose turn it is; its hover fills the dock bar.
    pub active_artificer: Option<sim::ArtificerId>,
    pub artificers: Vec<HudArtificer>,
    /// Turns of cooldown left per spell slot `0..=6` of the local HUD seat (or active seat for
    /// spectators; 0 = ready).
    pub spell_cooldowns: [u8; sim::SLOTS],
    /// Turns of cooldown left on the local HUD seat's swift utility (or active seat for spectators).
    pub swift_cooldown: u8,
    /// The swift utility was already cast this turn (`USED` dim state; false on opponents' turns).
    pub swift_used: bool,
    /// Current aim of the active seat, when aiming (`hud.aim.angle`, `hud.aim.power`).
    pub aim: Option<HudAim>,
    /// Highlight callout text for `hud.toast.callout` (`SELF-OWN!` …), while shown.
    pub callout: Option<String>,
    /// `true` while fast-forwarding queued historical ticks after a mid-match reconnect:
    /// suppresses local match input and the `"Your Turn"` banner/callout, showing a non-intrusive
    /// `"Catching up..."` / `"Syncing..."` status until caught up to live.
    #[serde(default)]
    pub catching_up: bool,
    /// Lava has reached the ceiling. All remaining players burn everywhere.
    #[serde(default)]
    pub full_tide: bool,
    /// Real-time timers in a Live Trial (`None` in turn-based play).
    #[serde(default)]
    pub live: Option<HudLive>,
}

/// Live Trial timers for the local HUD seat, in 60 Hz ticks (`live-and-wego-spec.md` §2.2).
/// The model shows them as seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HudLive {
    /// Percent of the known Live Trial backlog already played, for a player or viewer.
    #[serde(default)]
    pub catch_up_percent: Option<u8>,
    /// Cooldown left per spell slot `0..=6` (0 = ready).
    pub slot_ticks: [u16; sim::SLOTS],
    /// Swift utility cooldown left.
    pub swift_ticks: u16,
    /// Shared recovery after any cast.
    pub recovery_ticks: u16,
    /// Ticks until Sudden Death begins; `None` once it has, or when the match has none.
    pub sudden_death_in: Option<u32>,
    /// Sudden Death has begun.
    pub sudden_death: bool,
    /// Ticks until the local Artificer is placed by the fallback, while it is down. Its seat may
    /// pick a spot while this is at most `sim::RESPAWN_PICK_TICKS`.
    pub down_ticks: Option<u16>,
    /// The player has done nothing since the knockout: ticks until the page drops them in, 0 while
    /// that is on its way.
    #[serde(default)]
    pub dropping_in: Option<u16>,
    /// Remaining spawn shield.
    pub shield_ticks: u16,
    /// Lives left for the local Artificer (0 = eliminated).
    pub lives: u8,
    /// The client is replaying the log it missed after a reconnect: the clock and countdowns it
    /// would show are stale, so they are hidden until it has caught up.
    pub syncing: bool,
    /// Smoothed time from the local player's last actions to their echo in the sequencer's log,
    /// in ms (`None` until one has been seen).
    pub input_delay_ms: Option<u16>,
    /// Gaps over 100 ms between logged bundles in the last 10 s (the network's stutters).
    pub stutters_10s: u8,
    /// The local player gave up or was away too long: out of the trial, and only watching.
    #[serde(default)]
    pub left: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HudAim {
    /// Sim angle units (`sim::input::TickInput::aim`).
    pub angle: u16,
    /// `0..=100`.
    pub power: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HudArtificer {
    pub id: sim::ArtificerId,
    pub team: sim::TeamId,
    pub hp: u16,
    pub hover: u8,
    pub stain: Option<(sim::tables::StatusKind, u8)>,
    pub danger: bool,
    /// Display name of the artificer's seat (real player / bot name, empty if unknown).
    #[serde(default)]
    pub name: String,
    /// Owning seat in the match (`None` for unseated / neutral artificers).
    #[serde(default)]
    pub seat: Option<sim::SeatId>,
    /// True when this artificer belongs to the local human seat (respecting hot-seat).
    #[serde(default)]
    pub is_local: bool,
    /// True when this artificer is the active turn artificer.
    #[serde(default)]
    pub is_active: bool,
    /// Lives left in a Live Trial, counting the current one (`None` in turn-based play).
    #[serde(default)]
    pub lives: Option<u8>,
    /// Knocked out with a life left and waiting to be placed (Live Trial).
    #[serde(default)]
    pub down: bool,
    /// In the lead of a Live Trial: whoever knocks them out takes a life ([`sim::Sim::live_leads`]).
    #[serde(default)]
    pub leads: bool,
}

/// Side effects, executed by the shell (browser: real services; headless: in-memory storage,
/// `Loopback` `RoomCore`, a scripted fake relay, the null audio backend). Results come back as
/// [`UiAction`]s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiEffect {
    WatchRoom {
        code: proto::RoomCode,
        name: String,
    },
    CreateRoom {
        name: String,
        mode: sim::MatchMode,
        transport: RoomTransport,
    },
    JoinRoom {
        code: proto::RoomCode,
        name: String,
    },
    Lobby(proto::LobbyOp),
    LeaveRoom,
    /// Serverless P2P signalling (UA §3.4 C). Results come back as [`UiAction::P2p`].
    P2p(P2pOp),
    /// Pause-menu forfeit for the local seat(s) (`proto::ClientMsg::Concede`).
    Concede,
    /// A match action from the HUD: spell dock, swift utility, a click on the world canvas.
    /// `target` is the world-canvas point to aim at, when the action came from one.
    MatchAct {
        act: sim::Act,
        target: Option<(i32, i32)>,
    },
    /// Trial Lab sandbox controls (UA §3.8 D).
    Sandbox(SandboxOp),
    /// Spellcraft live testbox (UA §3.5 `canvas.craft.testbox`). Read-outs come back as
    /// [`UiAction::CanvasReadout`].
    Testbox(TestboxOp),
    /// Cells an editor stroke changed on a canvas document (level blueprint, skin grid, the
    /// sandbox world). `v` is a material id on level and world canvases, a palette index + 1 on
    /// the skin grid (0 = transparent).
    Painted {
        canvas: QaId,
        cells: Vec<PaintedCell>,
    },
    /// World Canvas live physics on/off. On start the shell simulates the model's current
    /// blueprint; strokes while running are ephemeral; `Reset Blueprint` restores it.
    LevelPhysics {
        running: bool,
    },
    /// Start a local match (Quick Duel, Trial Lab) with no network. The shell resolves it
    /// with `content::resolve` against its local blobs, like any other start (tech §4.4).
    StartLocal {
        start: Box<sim::MatchStart>,
        /// The blobs `start` references (level, skins), canonical bytes.
        blobs: Vec<Vec<u8>>,
        /// What the player is called, which a start does not say.
        name: String,
    },
    Storage(StorageOp),
    Profile(ProfileOp),
    CopyToClipboard(String),
    /// Request clipboard text to paste into `target` (a `Role::TextInput` node). The shell replies
    /// with [`UiAction::Type`] on success or [`UiAction::ClipboardFailed`] on failure.
    PasteFromClipboard(QaId),
    /// A UI sound cue by name (`audio.ron`, tech §11.2).
    Sfx(String),
    /// Apply settings (volumes, toggles, scale) to the shell.
    ApplySettings,
    /// Global persistent party session command (`Party-2`, hub-spec §4).
    Party(PartyOp),
    /// Replay recorder / deterministic viewer commands (Replay-2).
    Replay(ReplayOp),
    /// Open the private note editor. Drafts never enter actions or effect history.
    OpenFeedback,
    /// Load the page again, for the version the server speaks.
    ReloadPage,
    /// Play on in the stored seat, also if another tab plays in it.
    ReturnToSeat,
}

/// Where a created room lives (UA §3.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoomTransport {
    /// Fly relay over WebSocket (primary).
    Relay,
    /// Serverless WebRTC host; the browser runs `RoomCore` (fallback).
    P2pHost,
    /// `Loopback` `RoomCore`, no network (Quick Duel).
    Local,
}

/// P2P signalling requests (UA §3.4 C, copy-paste SDP).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum P2pOp {
    /// Host: make an offer invite for the next guest.
    GenerateInvite,
    /// Host: complete a guest's handshake with their answer code.
    AcceptAnswer(String),
    /// Guest: answer the host's invite.
    GenerateAnswer { invite: String, name: String },
    /// Guest: abort the handshake.
    Abort,
}

/// P2P signalling results. A completed guest handshake arrives as [`UiAction::RoomJoined`],
/// a newly joined guest on the host as [`UiAction::LobbyChanged`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum P2pEvent {
    Invite(String),
    Answer(String),
    Failed(P2pError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum P2pError {
    /// `err.p2p.invalid_invite`.
    InvalidInvite,
    /// `err.p2p.invalid_answer`.
    InvalidAnswer,
    /// `err.p2p.ice_failed`.
    IceFailed,
    /// `err.p2p.ice_failed` too: one of the two pages is older. Nobody knows which.
    OtherVersion,
}

/// Alchemy Lab controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SandboxOp {
    NoCooldowns(bool),
    /// Material painted by clicks on the world canvas.
    PaintMaterial(sim::MatId),
    SpawnDummy,
    Reset,
    WalkDummies(bool),
}

/// Spellforge testbox requests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TestboxOp {
    /// Explicitly fire the selected example in a clean cavern.
    Retry,
    /// Rebuild the regular editor preview on taking a sample. Retain the
    /// comparison launch and observe the normal reduced-flash preference.
    Adopt,
    /// Fire spell slot `slot` (`0..=6`) of `spellbook` at `(x, y)` in the 160×120 testbox.
    Fire {
        spellbook: Box<sim::Spellbook>,
        slot: u8,
        x: i32,
        y: i32,
    },
    Reset,
}

/// One changed cell of a canvas document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaintedCell {
    pub x: u16,
    pub y: u16,
    pub v: u8,
}

/// Match summary for `modal.post_match` (UA §3.9 C).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostMatchFacts {
    /// `None` = no contest (desync), or the player gave up and the others play on.
    pub outcome: Option<sim::Outcome>,
    /// The player gave up while others were still playing.
    #[serde(default)]
    pub gave_up: bool,
    /// One row per artificer.
    pub rows: Vec<PostMatchRow>,
    /// Award card text, if any (`badge.post.highlight`).
    pub highlight: Option<String>,
    /// How a trial by the leader's rules was decided, in one line (`readout.post.why`).
    #[serde(default)]
    pub why: Option<String>,
    /// Chronological cast log recorded during the match (`panel.post.cast_log`, Replay-2).
    #[serde(default)]
    pub cast_log: Vec<CastLogEntry>,
    /// Whether a recorded deterministic replay is available to watch or export.
    #[serde(default)]
    pub has_replay: bool,
    /// A knockout was by a Swift spell, which has no line in the log.
    #[serde(default)]
    pub knockout_without_line: bool,
}

/// The part of a cast-log reading that came from indirect effects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastIndirect {
    pub others: u32,
    pub caster: u32,
}

/// One entry in the match / replay Cast Log (`replays-and-inspect-spec.md` §2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastLogEntry {
    pub tick: u32,
    pub round: u16,
    pub turn: u32,
    pub seat: sim::SeatId,
    pub caster: String,
    pub slot: u8,
    pub spell_name: String,
    pub rune_chain: String,
    /// All damage events attributed to the caster during this entry.
    pub damage: u32,
    /// The part of `damage` that hit the casting Artificer.
    #[serde(default)]
    pub self_damage: u32,
    /// The part of `self_damage` by a falling piece that the caster brought down on themselves.
    #[serde(default)]
    pub crushed_self: u32,
    /// Older entries carry totals without a breakdown.
    #[serde(default)]
    pub indirect: Option<CastIndirect>,
    pub chain: u16,
    pub knockouts: u8,
    pub is_ultimate: bool,
    pub is_local: bool,
    /// In a summary-only replay, `spell_name` holds the recorded description.
    /// Keep damage, chains and knockouts for filtering, without restating them.
    #[serde(default)]
    pub is_archived: bool,
    /// Whom the cast took a life from, in a trial by the leader's rules.
    #[serde(default)]
    pub stolen_from: Vec<String>,
}

impl CastLogEntry {
    /// Reserved for grouped weather in the presentation log only.
    pub const STORM: sim::SeatId = sim::SeatId(u8::MAX);

    /// Highlights are knockouts, Ultimate casts, or chains of 3+ explosions (§2).
    pub const fn is_highlight(&self) -> bool {
        self.knockouts > 0 || self.is_ultimate || self.chain >= 3
    }

    /// One line for the summary, replay viewer and shared highlights.
    /// Several local players can be reading the same screen.
    pub fn format_line(&self) -> String {
        let time = crate::model::format_tick_mmss(self.tick);
        if self.is_archived && !self.spell_name.is_empty() {
            // The client saved a whole line. Older recorders supplied just
            // the description, often including damage and KO counts.
            let prefix = format!("{time} · {} · ", self.caster);
            return if self.spell_name.starts_with(&prefix) {
                self.spell_name.clone()
            } else {
                prefix + &self.spell_name
            };
        }
        let chain_part = if self.rune_chain.is_empty() {
            String::new()
        } else {
            format!(" [{}]", self.rune_chain)
        };
        format!(
            "{time} · {} · {}{}{}",
            self.caster,
            self.spell_name,
            chain_part,
            self.result_suffix()
        )
    }

    /// Keep the numbers together even on a short line in the phone's log.
    pub fn result_suffix(&self) -> String {
        fn amounts(total: u32, indirect: u32) -> String {
            let indirect = indirect.min(total);
            match (total - indirect, indirect) {
                (direct, 0) => format!("{direct} direct"),
                (0, indirect) => format!("{indirect} indirect"),
                (direct, indirect) => format!("{direct} direct + {indirect} indirect"),
            }
        }
        if self.seat == Self::STORM {
            let mut result = format!(" — {} damage", self.damage);
            if self.knockouts > 0 {
                result.push_str(&format!(" · {} KO", self.knockouts));
            }
            return result;
        }
        let mut tags = Vec::new();
        if self.is_ultimate {
            tags.push("ULT".to_owned());
        }
        let other = self.damage.saturating_sub(self.self_damage);
        if other > 0 {
            tags.push(match self.indirect {
                Some(i) => amounts(other, i.others),
                None => format!("{other} dmg"),
            });
        }
        let own = self.self_damage.saturating_sub(self.crushed_self);
        if own > 0 {
            let own = match self.indirect {
                Some(i) => amounts(own, i.caster.saturating_sub(self.crushed_self)),
                None => own.to_string(),
            };
            tags.push(format!("self-hit: {own}"));
        }
        if self.crushed_self > 0 {
            tags.push(format!("crushed themselves: {}", self.crushed_self));
        }
        if self.chain >= 3 {
            tags.push(format!("{} blasts", self.chain));
        }
        if self.knockouts > 0 {
            tags.push(format!("{} KO", self.knockouts));
        }
        match self.stolen_from.as_slice() {
            [] => {}
            [one] => tags.push(format!("stole a life from {one}")),
            [most @ .., last] => {
                tags.push(format!("stole lives from {} and {last}", most.join(", ")))
            }
        }
        if tags.is_empty() {
            String::new()
        } else {
            format!(" — {}", tags.join(" · "))
        }
    }
}

/// Filter mode for the Cast Log (`replays-and-inspect-spec.md` §2: `All | Highlights | Me`).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum CastLogFilter {
    #[default]
    All,
    Highlights,
    Me,
}

impl CastLogFilter {
    pub const fn next(self) -> Self {
        match self {
            CastLogFilter::All => CastLogFilter::Highlights,
            CastLogFilter::Highlights => CastLogFilter::Me,
            CastLogFilter::Me => CastLogFilter::All,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            CastLogFilter::All => "All",
            CastLogFilter::Highlights => "Highlights",
            CastLogFilter::Me => "Me",
        }
    }

    pub const fn matches(self, entry: &CastLogEntry) -> bool {
        match self {
            CastLogFilter::All => true,
            CastLogFilter::Highlights => entry.is_highlight(),
            CastLogFilter::Me => entry.is_local,
        }
    }
}

/// Replay playback speed presets (`0.25× / 0.5× / 1× / 2× / 4×`).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ReplaySpeed {
    Quarter,
    Half,
    #[default]
    Normal,
    Double,
    Quad,
}

impl ReplaySpeed {
    pub const ALL: [ReplaySpeed; 5] = [
        ReplaySpeed::Quarter,
        ReplaySpeed::Half,
        ReplaySpeed::Normal,
        ReplaySpeed::Double,
        ReplaySpeed::Quad,
    ];

    pub const fn from_index(idx: u8) -> Self {
        Self::ALL[idx as usize % Self::ALL.len()]
    }

    pub const fn index(self) -> u8 {
        match self {
            ReplaySpeed::Quarter => 0,
            ReplaySpeed::Half => 1,
            ReplaySpeed::Normal => 2,
            ReplaySpeed::Double => 3,
            ReplaySpeed::Quad => 4,
        }
    }

    pub const fn next(self) -> Self {
        Self::from_index(self.index() + 1)
    }

    pub const fn label(self) -> &'static str {
        match self {
            ReplaySpeed::Quarter => "0.25×",
            ReplaySpeed::Half => "0.5×",
            ReplaySpeed::Normal => "1×",
            ReplaySpeed::Double => "2×",
            ReplaySpeed::Quad => "4×",
        }
    }
}

/// A 4 MiB ARRP file as unpadded base64url, with room for a prefix and line endings.
pub const MAX_REPLAY_CODE_BYTES: usize = (4_usize * 1024 * 1024 * 4).div_ceil(3) + 32;

/// Live telemetry pushed from the replay player to [`UiModel`] (`screen.replay`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplayFacts {
    pub map_title: String,
    pub current_tick: u32,
    pub total_ticks: u32,
    pub current_turn: u32,
    pub current_round: u16,
    pub paused: bool,
    pub speed: ReplaySpeed,
    pub finished: bool,
    pub hash_verified: bool,
    pub hash_mismatch: Option<String>,
    pub incompatible_reason: Option<String>,
    #[serde(default)]
    pub archive_summary: String,
    /// Who won a trial by the leader's rules, and how. Shown once the replay has finished.
    #[serde(default)]
    pub winner: Option<String>,
    #[serde(default)]
    pub why: Option<String>,
    pub moment_ticks: Vec<u32>,
    /// A nonblocking jump is in progress. The renderer holds its previous frame.
    #[serde(default)]
    pub seeking: Option<u32>,
    /// Number of actual ticks scanned so far, independent of the supplied estimate.
    #[serde(default)]
    pub indexed_ticks: u32,
    /// Sent once when opening a match, retained by the UI while it is open.
    #[serde(default)]
    pub builds: String,
    #[serde(default)]
    pub local_only: bool,
    /// Match-wide indirect damage to others credited through the playback tick.
    #[serde(default)]
    pub indirect_damage: u32,
    /// A knockout so far was by a Swift spell, which has no line in the log.
    #[serde(default)]
    pub knockout_without_line: bool,
    pub cast_log: Vec<CastLogEntry>,
}

/// Commands emitted by [`UiModel`] to drive the replay runtime (`UiEffect::Replay`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReplayOp {
    /// Open the most recently recorded completed match.
    OpenLatest,
    /// Import and open a replay share code (`arrp1.<base64url>`).
    ImportCode(String),
    /// Export the active or most recent replay as a share code.
    ExportLatest,
    /// Browser file operations run only in response to the matching explicit buttons.
    ChooseFile,
    DownloadFile,
    /// Set playback paused state.
    SetPaused(bool),
    /// Set playback speed.
    SetSpeed(ReplaySpeed),
    /// Seek to an absolute tick.
    SeekTick(u32),
    /// Step forward (`+1`) or backward (`-1`) by one turn boundary.
    StepTurn(i8),
    /// Jump to the lead-in of the next recorded highlight.
    NextMoment,
    /// Restart playback from tick 0.
    Restart,
    /// Exit the replay viewer, silencing audio and tearing down the replay sim.
    Exit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostMatchRow {
    pub name: String,
    pub team: sim::TeamId,
    pub survived_ticks: u32,
    pub damage_dealt: u32,
    /// Indirect credit can include ownerless hazards, falls and ring-outs.
    pub env_damage: u32,
    pub self_damage: u32,
    pub kos: u8,
    /// Lives stolen from a leader in a Live Trial.
    #[serde(default)]
    pub stolen: u8,
}

impl PostMatchRow {
    /// The scorecard counts damage to others. Self-damage has its own column.
    pub fn total_damage(&self) -> u32 {
        self.damage_dealt.saturating_add(self.env_damage)
    }
}

/// Persistence: `localStorage`/IndexedDB on the web, a directory natively, a map in tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StorageOp {
    Save { key: String, bytes: Vec<u8> },
    Load { key: String },
    Delete { key: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_serialises_to_json_with_string_ids() {
        let mut nodes = BTreeMap::new();
        nodes.insert(
            ids::BTN_TITLE_QUICK_DUEL.id(),
            UiNode::new(Role::Button, "Quick Duel"),
        );
        let snap = UiSnapshot {
            active_screen: ids::SCREEN_TITLE.id(),
            open_modals: vec![],
            nodes,
            settled: true,
            layout: LayoutMode::Desktop,
        };
        let json = serde_json::to_string(&snap).unwrap();
        assert!(
            json.contains("\"active_screen\":\"screen.title\""),
            "{json}"
        );
        assert!(json.contains("\"btn.title.quick_duel\":{"), "{json}");
        assert!(
            !json.contains("\"tooltip\""),
            "empty tooltip should be omitted from JSON: {json}"
        );
        assert_eq!(serde_json::from_str::<UiSnapshot>(&json).unwrap(), snap);
    }

    #[test]
    fn tooltip_round_trips_and_builders_work() {
        let simple = UiNode::new(Role::Button, "Mute").tip("Mute or unmute game audio");
        assert_eq!(
            simple.tooltip,
            Some(Tooltip {
                title: "Mute".into(),
                summary: "Mute or unmute game audio".into(),
                chips: vec![],
                keywords: vec![],
            })
        );
        let rich = UiNode::new(Role::Card, "spark_bolt").tip_full(
            "Spark Bolt",
            "Fast low-gravity bolt.",
            ["DELIVERY", "1 pt"],
            ["Delivery", "Burning"],
        );
        let json = serde_json::to_string(&rich).unwrap();
        assert!(json.contains("\"tooltip\":{"), "{json}");
        assert_eq!(serde_json::from_str::<UiNode>(&json).unwrap(), rich);
        // Back-compat: JSON without `tooltip` field deserializes cleanly to `None`.
        let legacy = r#"{"role":"Button","label":"Ok","enabled":true,"selected":false,"value":null,"error_text":null,"bounds":null}"#;
        let parsed: UiNode = serde_json::from_str(legacy).unwrap();
        assert_eq!(parsed.tooltip, None);
    }

    #[test]
    fn fmt_pts_and_human_id_format_cleanly() {
        assert_eq!(fmt_pts(0), "0 pts");
        assert_eq!(fmt_pts(1), "1 pt");
        assert_eq!(fmt_pts(2), "2 pts");
        assert_eq!(fmt_pts(12), "12 pts");
        assert_eq!(human_id("gust_wave"), "Gust Wave");
        assert_eq!(human_id("painters_bridge"), "Painter's Bridge");
        assert_eq!(human_id("spark_bolt"), "Spark Bolt");
    }
}
