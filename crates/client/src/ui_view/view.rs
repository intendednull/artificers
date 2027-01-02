//! Snapshot → `bevy_ui` entities (tech §10.1: the view owns layout and styling, nothing else).
//!
//! One generic renderer by [`Role`]; [`super::layout`] only decides where each node goes. The
//! tree is rebuilt when the snapshot's structure changes (screen, modals, the node set, enabled /
//! selected / error state, focus, open dropdown) and updated in place otherwise (labels, values,
//! meter fills), so HUD timers do not respawn the tree every frame.

pub(super) mod arena_picker;
pub(super) mod books;
mod casting;
pub(super) use casting::light_the_rest;
pub(in crate::ui_view) mod combos;
mod craft;
mod hideout;
mod lobby;
mod map_size;
mod map_slots;
mod pocket;
mod touch_anvil;
mod touch_canvas;
mod turn_line;
pub(super) use lobby::LobbyGuide;

use std::collections::BTreeMap;

use bevy::prelude::*;
use ui::model::live_mode::note;
use ui::model::status::Status;
use ui::{LayoutMode, QaId, Role, UiNode, UiSnapshot};

use super::canvas::CanvasImages;
use super::core::SafeAreaInsets;
use super::layout::{self, Backdrop, Flow, Placement, Region};
use super::metalwork::Finish;
use super::theme::Theme;

/// Root of the whole UI tree.
#[derive(Component)]
pub struct UiRoot;

/// Marker on `Overflow::scroll_y()` containers so `measure()` clips scrolled-out descendants
/// and exposes their rects for touch-drag & mouse-wheel scrolling.
#[derive(Component, Clone, Copy, Debug)]
pub struct ScrollClip(pub &'static str);

/// The widget entity of a snapshot node (its rect is the node's `bounds`).
#[derive(Component, Clone, Debug)]
pub struct QaTag(pub QaId);

/// The nearby station prompt has its own visible bounds but activates
/// the same station as the artwork beneath it.
#[derive(Component)]
pub(super) struct StationPrompt(pub &'static str);

/// What a pointer press on this entity means.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    /// An actionable node.
    Node(QaId),
    /// A row of an open select dropdown.
    Option { select: QaId, option: String },
    /// Local shortcuts through the standard Quick Duel setup.
    Solo { live: bool },
    /// View-only controls of the open map selector.
    ArenaPage {
        label: &'static str,
        index: Option<usize>,
    },
    /// A segment of a slider track.
    Segment { slider: QaId, option: String },
    /// A modal backdrop: swallows pointer input.
    Scrim,
    /// Disabled HUD button or HUD chrome container: consumes touch/mouse so input never leaks
    /// through to `canvas.hud.world` behind it.
    Blocker,
}

/// Draw layer for hit-testing: higher wins.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Layer(pub u8);

pub const LAYER_WORLD: Layer = Layer(0);
pub const LAYER_SCREEN: Layer = Layer(1);
pub const LAYER_MODAL: Layer = Layer(2);
/// The explanation of a card, over everything.
pub const LAYER_TIP: Layer = Layer(3);
pub const LAYER_DROPDOWN: Layer = Layer(3);

/// A text or bar bound to a node field, updated in place.
#[derive(Component, Clone, Debug)]
pub struct Bind {
    pub id: QaId,
    pub part: Part,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Label,
    Value,
    /// `label: value` in one text.
    LabelValue,
    Error,
    /// Touch editor caption with the tool and grid readings on separate lines.
    CanvasStatus,
    /// The live preview result under a small cavern.
    ShotResult {
        narrow: bool,
    },
    /// Power and extent from the current Workshop comparison.
    SpellDetails,
    /// Meter fill width, from a `"a / b"` value.
    MeterFill,
    ChargeFill,
    /// Match HUD top-pill retreat countdown fill width (live-updated from `HudFacts`).
    RetreatFill,
    /// Match roster micro HP bar fill width (live-updated from `HudFacts`).
    ArtificerHpFill,
    /// Text input contents (with the caret when focused).
    Input,
}

/// The border colour a widget returns to when not hovered.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct BaseBorder {
    pub all: Color,
    /// Optional left accent bar colour preserved across hover transitions (e.g. lobby seats).
    pub left: Option<Color>,
}

/// Persistent entity handles for the phone bottom-right Swift button (`btn.hud.utility`).
#[derive(Component, Clone, Debug)]
pub struct HudCompactSwift {
    pub id: QaId,
    pub local_color: Color,
    pub swift_icon: Entity,
    pub name_text: Entity,
    pub used_text: Entity,
    pub cd_row: Entity,
    pub cd_icon: Entity,
    pub cd_text: Entity,
}

/// Persistent entity handles for an in-place refreshable match-HUD stain badge.
#[derive(Component, Clone, Debug)]
pub struct HudStainBadge {
    pub id: QaId,
    pub slim: bool,
    pub force_picture: bool,
    pub compact: bool,
    pub icon: Option<Entity>,
    pub text: Option<Entity>,
    pub last_stain: Option<String>,
}

impl BaseBorder {
    pub const fn all(c: Color) -> Self {
        Self { all: c, left: None }
    }
}

/// Everything the builder needs besides the snapshot.
pub struct BuildCtx<'a> {
    pub hub: crate::hub::Status,
    pub scale: f32,
    pub theme: &'a Theme,
    pub forge: bool,
    pub combo: Option<&'a ui::model::Combo>,
    pub rune_menu: Option<ui::RuneMenu>,
    pub(super) opening: Option<LobbyGuide>,
    pub layout: LayoutMode,
    /// The card of the rune that a new book suggests.
    pub suggested: Option<String>,
    /// The points a new book still has, while it suggests one.
    pub to_spend: Option<String>,
    /// A long spell: more and narrower cards on the rail.
    pub small_rail: bool,
    /// Desktop Runic Anvil adjustment controls (`tune_*`, `mat_param`, `shape`) are sharing the row.
    pub forge_adjusting: bool,
    /// Split's 6-control desktop row (both steppers and the Split picker).
    pub forge_split_row: bool,
    pub focus: Option<&'a QaId>,
    pub open_select: Option<&'a QaId>,
    /// The entry that the arrow keys have reached in a list of actions.
    pub menu_cursor: Option<usize>,
    pub(super) arena_grid: Option<arena_picker::Grid>,
    /// Rects of the last layout, in UI logical px (for anchoring the dropdown).
    pub ui_rects: &'a BTreeMap<QaId, Rect>,
    pub canvases: &'a CanvasImages,
    pub anvil_textures: &'a crate::anvil::AnvilTextures,
    pub options: &'a dyn Fn(&QaId) -> Vec<(String, bool)>,
    pub hud: &'a ui::HudFacts,
    pub waits: ui::model::DockCooldowns,
    pub replay: &'a ui::model::ReplayState,
    pub max_hp: u16,
    /// Lives at the start of a Live Trial, by the rules of this room.
    pub max_lives: u8,
    pub retreat_ticks: u32,
    pub my_turn: bool,
    pub local_seat: Option<sim::SeatId>,
    /// V1 element accent colours for Spells 1–7 (`btn.hud.spell.0..6`).
    pub spell_colors: [Color; sim::SLOTS],
    /// Lead shot artwork for each spell, including its bound material.
    pub spell_icons: [Option<Handle<Image>>; sim::SLOTS],
    pub custom_titles: [bool; sim::SLOTS],
    /// Fallback when the selected recipe's description would hide the payload.
    pub short_cast: Option<String>,
    /// The same compiled per-ray values shown by the Workshop and dock.
    pub cast_stats: Option<String>,
    /// Window viewport in CSS px.
    pub viewport: Vec2,
    /// Active safe-area insets in CSS px (applied on `UiRoot` in `CompactTouch`).
    pub safe_area: SafeAreaInsets,
    /// Last tapped/inspected Spellforge module card for the CompactTouch tap-to-inspect bar.
    pub inspected_module: Option<&'a QaId>,
    /// Preserved vertical scroll offsets (UI logical px) per `ScrollClip` container key.
    pub scroll_offsets: &'a BTreeMap<&'static str, f32>,
    /// Live party state mirrored from `UiModel` for the Party Banner & Party Panel (`Party-2`).
    pub party: super::party::PartyViewData<'a>,
    /// True while `modal.post_match` is open (freezes/hides HUD turn countdown).
    pub match_over: bool,
    /// True while Sudden Death is active in the current match.
    pub sudden_death: bool,
    pub(super) forge_col: super::notices::ForgeColumn,
}

/// True only during an active timed `Action` countdown with ≤ 5 s left (never on `Unlimited`,
/// `TurnIntro`/`TurnResolve`, `Sandbox`, or `MatchOver`).
pub(crate) fn hud_timer_low(hud: &ui::HudFacts, match_over: bool) -> bool {
    !match_over
        && hud.phase == Some(sim::TurnPhase::Action)
        && hud
            .ticks_left
            .is_some_and(|tk| tk.div_ceil(sim::TICKS_PER_SECOND) <= 5)
}

/// Whether a Sudden Death option is not yet active in matches (marked `(Coming Soon)` in view).
pub(crate) fn is_coming_soon_calamity(raw: &str) -> bool {
    matches!(
        raw,
        "Ceiling Collapse" | "Runic Meltdown" | "Arcane Meltdown"
    )
}

/// Display-only label for `select.lobby.sudden_death` so unimplemented calamities are clearly
/// marked `(Coming Soon)` while canonical snapshot option keys stay stable for QA suites.
pub(crate) fn display_sudden_death(raw: &str) -> String {
    if is_coming_soon_calamity(raw) {
        format!("{raw} (Coming Soon)")
    } else {
        raw.to_owned()
    }
}

impl BuildCtx<'_> {
    pub(super) fn compact(&self) -> bool {
        self.layout == LayoutMode::CompactTouch
    }

    /// Where the player scrolled to, or `start` until then.
    pub(super) fn scroll_or(&self, key: &'static str, start: f32) -> ScrollPosition {
        if self.scroll_offsets.contains_key(key) {
            self.scroll_pos(key)
        } else {
            ScrollPosition(Vec2::new(0.0, start.max(0.0)))
        }
    }

    pub(super) fn scroll_pos(&self, key: &'static str) -> ScrollPosition {
        ScrollPosition(Vec2::new(
            0.0,
            self.scroll_offsets.get(key).copied().unwrap_or(0.0),
        ))
    }

    /// Usable inner viewport dimensions (CSS px minus safe-area insets in `CompactTouch`).
    pub(super) fn usable_viewport(&self) -> Vec2 {
        usable_viewport(self.layout, self.viewport, self.safe_area)
    }
}

fn usable_viewport(layout: LayoutMode, viewport: Vec2, safe: SafeAreaInsets) -> Vec2 {
    if layout == LayoutMode::CompactTouch {
        Vec2::new(
            (viewport.x - safe.left - safe.right).max(320.0),
            (viewport.y - safe.top - safe.bottom).max(240.0),
        )
    } else {
        super::DESIGN
    }
}

/// A structural fingerprint: when it changes, the tree is rebuilt.
#[allow(clippy::too_many_arguments)]
pub fn structure_key(
    snap: &UiSnapshot,
    backdrop: Option<&UiSnapshot>,
    focus: Option<&QaId>,
    open: Option<&QaId>,
    generation: u64,
    hud: &ui::HudFacts,
    max_hp: u16,
    my_turn: bool,
    local_seat: Option<sim::SeatId>,
    spell_tips: [[u8; 3]; sim::SLOTS],
    viewport: Vec2,
    safe_area: SafeAreaInsets,
    inspected_module: Option<&QaId>,
    party: super::party::PartyViewData<'_>,
    match_over: bool,
    sudden_death: bool,
) -> String {
    use core::fmt::Write;
    let mut k = String::with_capacity(4096);
    let _ = write!(
        k,
        "{generation}|{:?}|{}|{:?}|{:?}|{:?}|{}",
        snap.layout,
        snap.active_screen,
        snap.open_modals,
        focus,
        open,
        backdrop.map_or(0, |b| b.nodes.len())
    );
    if let Some(p) = party.state {
        let _ = write!(
            k,
            "|pt:{}:{}:{}:{}:{:?}",
            p.code.0,
            p.leader.0,
            u8::from(p.open),
            u8::from(p.members_can_launch),
            party.me.map(|m| m.0),
        );
        for m in &p.members {
            let _ = write!(
                k,
                "|pm{}:{}:{}:{:?}",
                m.id.0,
                m.name,
                u8::from(m.online),
                m.presence
            );
        }
    }
    if let Some(ms) = party.follow_remaining_ms {
        let _ = write!(k, "|pf:{}", ms.div_ceil(1000));
    }
    if snap.layout == LayoutMode::CompactTouch {
        let _ = write!(
            k,
            "|vp:{}x{}|sa:{},{},{},{}|ins:{:?}",
            viewport.x.round() as i32,
            viewport.y.round() as i32,
            safe_area.top.round() as i32,
            safe_area.right.round() as i32,
            safe_area.bottom.round() as i32,
            safe_area.left.round() as i32,
            inspected_module,
        );
    }
    if snap.active_screen.as_str() == "screen.match_hud" {
        let timer_low = hud_timer_low(hud, match_over);
        let _ = write!(
            k,
            "|mt:{}|ls:{:?}|mhp:{max_hp}|ws:{}|tl:{}|mo:{}|sd:{}|ft:{}|wc:{spell_tips:?}",
            u8::from(my_turn),
            local_seat,
            hud.wind_pct.signum(),
            u8::from(timer_low),
            u8::from(match_over),
            u8::from(sudden_death),
            u8::from(hud.full_tide),
        );
        let usable = usable_viewport(snap.layout, viewport, safe_area);
        if let Some(fit) = top_pill_fit(snap, hud, usable.x, match_over, sudden_death) {
            let _ = write!(k, "|tp:{}:{}:{:?}", fit.parts, fit.first_px, fit.turn);
        }
        for w in &hud.artificers {
            let low = w.hp.saturating_mul(4) <= max_hp;
            let dead = w.hp == 0;
            let _ = write!(
                k,
                "|w{}:{}:{:?}:{}{}{}{}{}",
                w.id.0,
                w.team.0,
                w.seat.map(|s| s.0),
                u8::from(w.is_local),
                u8::from(w.is_active),
                u8::from(low),
                u8::from(dead),
                u8::from(w.leads),
            );
        }
    }
    let progress = hud.live.is_some_and(|l| l.catch_up_percent.is_some());
    let catching_up = hud.catching_up || progress;
    let is_match_hud = snap.active_screen.as_str() == "screen.match_hud";
    for (id, n) in &snap.nodes {
        // Match HUD stain badges come, change and go in place; the row itself is keyed by `.hp`.
        if is_match_hud
            && id.as_str().starts_with("hud.artificer.")
            && id.as_str().ends_with(".stain")
        {
            continue;
        }
        // Match HUD dock buttons update cooldown text and enabled/selected styling in place.
        if is_match_hud
            && (id.as_str().starts_with("btn.hud.spell.") || id.as_str() == "btn.hud.utility")
        {
            let _ = write!(
                k,
                "|{id}:{:?}{}={}:{}",
                n.role,
                u8::from(n.error_text.is_some()),
                n.label,
                ultimate(n),
            );
            if let Some(tip) = &n.tooltip {
                k.push_str(&tip.summary);
                // Identically named spells can have different per-ray damage, extent and timing
                // after an edit in the Lab. Skip the trailing dynamic cooldown/ready status chip
                // so ticks and selection changes refresh in place.
                let static_chips = tip.chips.len().saturating_sub(1);
                for chip in &tip.chips[..static_chips] {
                    k.push_str(chip);
                }
            }
            continue;
        }
        let _ = write!(
            k,
            "|{id}:{:?}{}{}{}",
            n.role,
            u8::from(n.enabled),
            u8::from(n.selected),
            u8::from(n.error_text.is_some())
        );
        // A phone's Workshop measures these texts to find room for its preview.
        if snap.layout == LayoutMode::CompactTouch {
            if id.as_str().starts_with("err.craft.") {
                let _ = write!(k, "={:?}", n.error_text);
            } else if id.as_str().starts_with("meter.craft.") {
                let _ = write!(k, "={:?}", n.value);
            }
        }
        // The points on the spell tabs come and go with the budget.
        if n.role == Role::Tab && n.value.is_some() {
            k.push('v');
        }
        if matches!(
            id.as_str(),
            "readout.craft.spell_stats" | "btn.combo.a" | "btn.combo.b"
        ) && let Some(tip) = &n.tooltip
        {
            let _ = write!(k, "{:?}", tip.chips);
        }
        // Update the bound number in place instead of rebuilding the HUD every percent.
        if progress && id.as_str() == "hud.banner.turn" {
            k.push_str("=progress");
            continue;
        }
        // Values that change the shape or styling of a widget, not just its text.
        // Skip `hud.phase` structural churn while catching up on historical ticks.
        if matches!(
            n.role,
            Role::Slider | Role::Toggle | Role::Slot | Role::Screen | Role::Modal
        ) || matches!(id.as_str(), "hud.banner.turn" | "hud.toast.callout")
            || (!catching_up && id.as_str() == "hud.phase")
            || id.as_str().starts_with("hud.artificer.") && id.as_str().ends_with(".lives")
            || matches!(
                id.as_str(),
                "readout.post.why"
                    | "readout.combo.rule"
                    | "select.combo.lesson"
                    | "select.combo.rune"
                    | "panel.lobby.arena"
                    | "btn.craft.paint_item"
                    | "select.craft.mat_param"
                    | "btn.craft.shape"
                    | "btn.craft.tune_down"
                    | "btn.craft.tune_up"
                    | "canvas.stamp.grid"
                    | "readout.stamp.footprint"
                    | "btn.anvil.save"
                    | "select.anvil.template"
                    | "input.anvil.hex"
                    | "readout.lobby.opening"
                    | "badge.canvas.validator"
                    | "readout.canvas.dimensions"
                    | "err.canvas.dimensions"
                    | "btn.canvas.resize"
            )
            || id.as_str().starts_with("btn.canvas.library.")
            || id.as_str().starts_with("btn.canvas.replace.slot.")
            || id.as_str().starts_with("select.lobby.spellbook.")
            || id.as_str().starts_with("btn.lobby.team.")
        {
            let _ = write!(k, "={:?}{}", n.value, n.label);
        } else if id.as_str() == "canvas.canvas.level" {
            // Custom maps can change aspect ratio without changing the tool.
            // Only the label carries dimensions. The live readout changes every tick.
            k.push_str(&n.label);
        } else if id.as_str().starts_with("hud.artificer.") && id.as_str().ends_with(".hp") {
            k.push_str(&n.label);
        } else if id.as_str() == "hud.net.transport" {
            let _ = write!(k, "=loc:{}", u8::from(n.value.as_deref() == Some("Local")));
        } else if id.as_str() == "btn.party.open"
            && snap.nodes.contains_key(&ui::ids::BTN_COMBO_USE.id())
        {
            // More friends leave less room for the rest of that row.
            let _ = write!(k, "={}{:?}", n.label, n.value);
        } else if id.as_str().starts_with("tab.craft.book.")
            || id.as_str().starts_with("tab.codex.book.")
            || matches!(id.as_str(), "readout.codex.count" | "btn.codex.undo")
        {
            // Sorting, searching and renaming change rows that stay where they are.
            let _ = write!(k, "={}:{:?}", n.label, n.value);
        } else if id.as_str() == "input.craft.spell_name" {
            // Text refresh handles each keystroke. Only the mode and slot
            // heading need a new field.
            k.push_str(&n.label);
        } else if id.as_str().starts_with("tab.craft.spell.") {
            k.push(if ultimate(n) { 'g' } else { '-' });
            k.push(if craft::has_idle(n) { 'i' } else { '-' });
        } else if matches!(
            id.as_str(),
            "btn.craft.clear_spell"
                | "btn.canvas.save"
                | "btn.hud.touch.pass"
                | "btn.replay.play_pause"
        ) {
            let _ = write!(k, "={}", n.label);
        } else if matches!(id.as_str(), "panel.post.cast_log" | "panel.replay.cast_log") {
            // A pool can change the score without changing any cast line.
            let _ = write!(k, "={}:{:?}", n.label, n.value);
        } else if id.as_str().starts_with("btn.controls.bind.")
            || id.as_str().starts_with("palette.anvil.custom.")
            || id.as_str().starts_with("palette.wardrobe.custom.")
            || id.as_str() == "readout.wardrobe.inks"
            || id.as_str() == "badge.wardrobe.validator"
            || id.as_str() == "toggle.wardrobe.preview_bg"
            || id.as_str() == "btn.anvil.undo"
            || id.as_str() == "btn.anvil.redo"
        {
            let _ = write!(k, "={:?}", n.value);
        }
    }
    k
}

/// The spell summary under a phone's rune library: three lines, their padding and the rule above them.
const PHONE_SUMMARY_PX: f32 = 3. * PHONE_SUMMARY_LINE_PX + 2. * PHONE_SUMMARY_PAD_PX + 1.;
const PHONE_SUMMARY_LINE_PX: f32 = 13.;
const PHONE_SUMMARY_PAD_PX: f32 = 2.;

/// Player-facing `hud.phase` copy for the raw phase token (the snapshot keeps the token).
pub fn phase_text(raw: &str) -> String {
    match raw {
        "turn_intro" => "Preparing",
        "action" => "Aim & Cast",
        "retreat" => "Retreat!",
        // After a pass the world runs its whole time in the second of the two.
        "chaos_resolution" | "turn_resolve" => "Resolving...",
        "sandbox" => "Practice",
        "waiting" => "Waiting",
        other => return other.to_owned(),
    }
    .to_owned()
}

/// Whether the turn is out of its player's hands and the world only plays out, after a cast, a pass or a timeout.
/// Then the banner says so instead of counting down.
fn plays_out(phase: Option<&str>, match_over: bool) -> bool {
    match phase {
        Some("chaos_resolution") => true,
        Some("turn_resolve") => !match_over,
        _ => false,
    }
}

/// Jacquard 12 has no ALL-CAPS: a shouted string (`SELF-OWN!`) becomes Title Case
/// (`Self-Own!`). Mixed-case text passes through.
pub fn display_case(s: &str) -> String {
    let has_lower = s.chars().any(char::is_lowercase);
    if has_lower || !s.chars().any(char::is_alphabetic) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if c.is_alphabetic() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = !c.is_ascii_digit() && c != '\'';
        }
    }
    out
}

/// The label would only repeat the value (`Round` / `Round 1`, `Ready` / `Ready`).
pub fn redundant(label: &str, value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        let (l, v) = (label.trim().to_lowercase(), v.trim().to_lowercase());
        !l.is_empty() && v.contains(&l)
    })
}

const FOLLOW_WIDTH: f32 = 104.;
const WATCH_GAP: f32 = 8.;

/// Display-only shortening for `badge.lobby.transport` (snapshot keeps full strings for suites).
pub fn compact_transport(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("Fly Relay (WebSocket)") {
        format!("Relay{rest}")
    } else if let Some(rest) = raw.strip_prefix("P2P Fallback (WebRTC)") {
        format!("P2P{rest}")
    } else if raw == "Local Simulation" {
        "Local".to_owned()
    } else {
        raw.to_owned()
    }
}

/// The name in the lobby's seat row, without the tag that the picker shows beside it.
pub fn compact_spellbook(raw: &str) -> String {
    book_label(raw).0.to_owned()
}

/// Name and tag of a book in the lobby's picker (`Ignis · ready-made`).
fn book_label(raw: &str) -> (&str, Option<&str>) {
    let tag = ui::model::READY_MADE_TAG;
    match raw.strip_suffix(tag) {
        Some(name) => (name, Some(tag.trim_start_matches([' ', '·']))),
        None => (raw, None),
    }
}

/// Compact Title profile pill (`Occultist-1234 · Grimoire 1 · v0.1.0` → `Occultist-1234 · Grimoire 1`).
fn compact_profile(raw: &str) -> String {
    raw.rsplit_once(" · v")
        .map_or_else(|| raw.to_owned(), |(head, _)| head.to_owned())
}

/// Parses `hud.wind.vane` (`"+0.00"`, `"-0.40"`, `"+0.13"`) into `(sign, magnitude_or_calm)`.
pub fn compact_wind(raw: &str) -> (i8, String) {
    let trimmed = raw.trim();
    let (sign, rest) = if let Some(r) = trimmed.strip_prefix('-') {
        (-1i8, r)
    } else if let Some(r) = trimmed.strip_prefix('+') {
        (1i8, r)
    } else {
        (1i8, trimmed)
    };
    let mag: f32 = rest.parse().unwrap_or(0.0);
    if mag < 0.005 {
        return (0, "· Calm".to_owned());
    }
    let s = format!("{mag:.2}");
    let clean = if s.ends_with('0') && !s.ends_with(".00") {
        s[..s.len() - 1].to_owned()
    } else if s.ends_with(".00") {
        format!("{}.0", &s[..s.len() - 3])
    } else {
        s
    };
    (sign, clean)
}

/// `"Round 2"` → `"Rd 2"`.
fn compact_round(raw: &str) -> String {
    raw.strip_prefix("Round ")
        .map_or_else(|| raw.to_owned(), |n| format!("Rd {n}"))
}

/// `"18"` → `"18s"`, `"∞"` stays `"∞"`.
fn compact_timer(raw: &str) -> String {
    if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
        format!("{raw}s")
    } else if raw.contains(':') {
        // A Live Trial counts down to the lava. A bare 1:27 told a new player nothing, nor did SD.
        format!("Lava in {raw}")
    } else if raw == "SD" {
        "Lava rising".to_owned()
    } else {
        raw.to_owned()
    }
}

/// Only non-ready values need a suffix in the text-only version.
fn compact_spell_value(raw: &str) -> String {
    if raw.is_empty() || raw == "ready" {
        String::new()
    } else {
        format!("· {raw}")
    }
}

/// Display text of a readout's value part.
pub fn value_text(id: &QaId, n: &UiNode) -> String {
    // The narrowest spell tab has room for "130 pts", and for "1005" alone.
    if id.as_str().starts_with("tab.craft.spell.")
        && let Some(points) = n.value.as_deref().and_then(|v| v.strip_suffix(" pts"))
        && points.len() > 3
    {
        return points.to_owned();
    }
    if n.role == Role::Toast {
        return display_case(n.value.as_deref().unwrap_or(&n.label));
    }
    let v = n.value.clone().unwrap_or_default();
    match id.as_str() {
        s if s.starts_with("btn.hud.spell.") || s == "btn.hud.utility" => compact_spell_value(&v),
        s if s.starts_with("card.craft.rune.") => rune_details(n, false),
        s if s.starts_with("badge.lobby.ready.") && v == "Preparing" => "Not ready".into(),
        "badge.lobby.transport" => compact_transport(&v),
        "select.lobby.sudden_death" => display_sudden_death(&v),
        s if s.starts_with("select.lobby.spellbook.") => compact_spellbook(&v),
        "select.sandbox.paint_mat" | "select.craft.mat_param" => ui::variant_name(&v).map_or_else(
            || ui::keywords::material_display(&v).to_owned(),
            str::to_owned,
        ),
        "badge.anvil.validator" => v
            .strip_prefix("pass · ")
            .or_else(|| v.strip_prefix("fail: "))
            .unwrap_or(&v)
            .to_owned(),
        "badge.title.profile_preview" => compact_profile(&v),
        "hud.timer.turn" if n.label == "Storm timer" && v.contains(':') => format!("Storm in {v}"),
        "hud.timer.turn" if n.label == "Storm timer" && v == "SD" => "Storm".to_owned(),
        "hud.timer.turn" => compact_timer(&v),
        "hud.round.counter" => compact_round(&v),
        "hud.wind.vane" => compact_wind(&v).1,
        "hud.phase" => phase_text(&v),
        "hud.banner.turn" | "hud.toast.callout" => display_case(&v),
        // The snapshot keeps the whole claim token for walkers; the screen shows `a1b2…9f0e`.
        s if s.starts_with("readout.lobby.llm_token.") => mask_token(&v),
        // The snapshot and `btn.share.copy` keep the full intact share code; the modal shows a
        // bounded preview so 8,000+ char `arl1.` map codes never push Copy/Close off-screen (MM-2).
        "readout.share.code" => preview_share_code(&v, 220),
        _ => v,
    }
}

/// Visual preview for `readout.share.code`: preserves short codes verbatim and truncates long
/// codes to `max_chars` + `... (<N> chars)` (the code font has no `…`). The snapshot and clipboard copy always hold the full
/// intact code.
pub fn preview_share_code(v: &str, max_chars: usize) -> String {
    let total = v.chars().count();
    if total <= max_chars {
        return v.to_owned();
    }
    let head: String = v.chars().take(max_chars).collect();
    format!("{head}... ({total} chars)")
}

/// `first4…last4` of a long token (the copy button copies all of it).
fn mask_token(v: &str) -> String {
    let c: Vec<char> = v.chars().collect();
    if c.len() <= 8 {
        return v.to_owned();
    }
    let head: String = c[..4].iter().collect();
    let tail: String = c[c.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

/// Readable text for labels that are content ids (`spark_bolt` → `Spark Bolt`). Also strips
/// Unicode `★` (not present in Pixelify Sans; rendered as a pixel star icon instead).
/// The snapshot keeps the raw label; this is display only.
pub fn pretty(label: &str) -> String {
    let clean = label.replace("★ ", "").replace('★', "");
    let is_id = !clean.is_empty()
        && clean
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !is_id {
        return clean;
    }
    ui::human_id(&clean)
}

/// Shared display label for `button()` and `refresh()` so compact desktop spell/utility tabs
/// never expand back to wide strings on subsequent frames.
fn display_button_label(id: &QaId, n: &UiNode, compact: bool) -> String {
    let s = id.as_str();
    if redundant(&n.label, n.value.as_deref()) {
        return String::new();
    }
    if compact {
        if let Some(cl) = super::replay::compact_button_label(s) {
            return cl.to_owned();
        }
        let short = match s {
            "btn.lobby.open_craft" => Some("Spellbook"),
            "btn.lobby.open_wardrobe" => Some("Artificer"),
            "btn.craft.testbox_reset" => Some("Reset"),
            "toggle.sandbox.no_cooldowns" => Some("No CD"),
            "btn.sandbox.spawn_dummy" => Some("Dummy"),
            "toggle.sandbox.walk_dummies" => Some("Walk"),
            "btn.sandbox.reset" => Some("Reset"),
            "btn.sandbox.craft" => Some("Craft"),
            "btn.practice.return_lab" => Some("Lab"),
            _ => None,
        };
        if let Some(cl) = short {
            return cl.to_owned();
        }
    } else if s == "tab.craft.utility" {
        return "Swift:".to_owned();
    } else if s == "btn.canvas.test_physics" {
        return "Physics".to_owned();
    } else if s == "btn.canvas.reset_blueprint" {
        return "Reset".to_owned();
    } else if s.starts_with("btn.hud.spell.") || s == "btn.hud.utility" {
        return truncate_chars(&pretty(&n.label), 15);
    }
    pretty(&n.label)
}

/// Parses `"a / b"`, `"a/b"` or `"a/b (…)"` into a fill fraction and an overflow flag.
pub fn meter_fraction(value: &str) -> Option<(f32, bool)> {
    let head = value.split_whitespace().collect::<Vec<_>>().join("");
    let head = head.split('(').next()?;
    let (a, b) = head.split_once('/')?;
    let a: f32 = a.trim().parse().ok()?;
    let b: f32 = b
        .trim()
        .trim_end_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .ok()?;
    if b <= 0.0 {
        return None;
    }
    Some(((a / b).clamp(0.0, 1.0), a > b))
}

fn region_node(r: &Region) -> Node {
    let [left, top, width, height] = r.rect;
    let mut n = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(left),
        top: Val::Percent(top),
        width: Val::Percent(width),
        height: if height < 0.0 {
            Val::Auto
        } else {
            Val::Percent(height)
        },
        flex_direction: match r.flow {
            Flow::Column => FlexDirection::Column,
            Flow::Row | Flow::Wrap => FlexDirection::Row,
        },
        flex_wrap: if r.flow == Flow::Wrap {
            FlexWrap::Wrap
        } else {
            FlexWrap::NoWrap
        },
        align_items: if r.center {
            AlignItems::Center
        } else if r.flow == Flow::Column {
            AlignItems::Stretch
        } else {
            AlignItems::Center
        },
        justify_content: if r.center {
            JustifyContent::Center
        } else {
            JustifyContent::FlexStart
        },
        row_gap: Val::Px(6.0),
        column_gap: Val::Px(8.0),
        ..default()
    };
    if r.panel {
        n.padding = UiRect::all(Val::Px(10.0));
        n.border = UiRect::all(Val::Px(1.0));
    }
    n
}

/// Strips desktop hotkey prefixes (`[1] Ember Dart` → `Ember Dart`, `[Q] Gust Wave` → `Gust Wave`).
fn strip_key_prefix(s: &str) -> &str {
    let s = s.strip_prefix('★').unwrap_or(s);
    if s.starts_with('[')
        && let Some((_, rest)) = s.split_once("] ")
    {
        return rest;
    }
    s
}

/// Truncates a string to at most `max_chars` Unicode scalars with `…` when shortened.
fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_owned();
    }
    let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{head}…")
}

/// A phone editor can be full of adjacent tap targets. Use the existing
/// caption space, without changing the layout on either side of a stroke.
fn editor_notice(snap: &UiSnapshot) -> bool {
    use ui::ids::*;
    snap.layout == LayoutMode::CompactTouch
        && (snap.nodes.contains_key(&TOAST_SHARE_COPIED.id())
            || snap.nodes.contains_key(&TOAST_PROFILE_NOTICE.id()))
        && match snap.open_modals.last() {
            Some(id) => *id == MODAL_ANVIL.id(),
            None => {
                snap.active_screen.as_str() == "screen.spellcraft"
                    || snap.nodes.contains_key(&BTN_WARDROBE_CANCEL.id())
            }
        }
}

fn caption_notices(row: &mut ChildSpawnerCommands, t: &Theme, snap: &UiSnapshot) {
    if !editor_notice(snap) {
        return;
    }
    row.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::ZERO,
            top: Val::ZERO,
            width: Val::Percent(100.),
            height: Val::Percent(100.),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(t.slate_panel),
        ZIndex(50),
    ))
    .with_children(|strip| {
        strip
            .spawn((
                Node {
                    width: Val::Percent(100.),
                    flex_direction: FlexDirection::Column,
                    align_self: AlignSelf::FlexStart,
                    flex_shrink: 0.,
                    ..default()
                },
                super::notices::Stack::Editor,
            ))
            .with_children(|lines| {
                for (id, n) in snap
                    .nodes
                    .iter()
                    .filter(|(id, _)| id.as_str().starts_with("toast."))
                {
                    lines.spawn((
                        Node {
                            width: Val::Percent(100.),
                            flex_shrink: 0.,
                            ..default()
                        },
                        Text::new(value_text(id, n)),
                        t.body_font_px(11.),
                        bevy::text::LineHeight::Px(14.),
                        TextColor(t.brass_bright),
                        TextLayout::justify(Justify::Center),
                        QaTag(id.clone()),
                        Layer(4),
                        Bind {
                            id: id.clone(),
                            part: Part::Value,
                        },
                    ));
                }
            });
    });
}

/// Spawns the whole tree for `snap` (and, under a modal, a dimmed copy of the screen behind).
pub fn build(
    commands: &mut Commands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    behind: Option<&UiSnapshot>,
) {
    let t = ctx.theme;
    let screen = snap.active_screen.as_str();
    let sl = layout::screen_layout_for(screen, snap.layout);
    let bg = match sl.backdrop {
        _ if screen == "screen.replay"
            && snap.open_modals.is_empty()
            && !snap
                .nodes
                .contains_key(&ui::ids::BTN_REPLAY_PLAY_PAUSE.id()) =>
        {
            t.slate_bg
        }
        Backdrop::Slate => t.slate_bg,
        Backdrop::World if ctx.hub.active && !ctx.hub.lab_loaded => t.slate_bg,
        Backdrop::World => Color::NONE,
        Backdrop::Clear => Color::NONE,
    };
    let modal = snap.open_modals.last().cloned();
    let compact = ctx.compact();
    let root_padding = if compact {
        UiRect {
            left: Val::Px(ctx.safe_area.left),
            right: Val::Px(ctx.safe_area.right),
            top: Val::Px(ctx.safe_area.top),
            bottom: Val::Px(ctx.safe_area.bottom),
        }
    } else {
        UiRect::ZERO
    };
    commands
        .spawn((
            UiRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: root_padding,
                ..default()
            },
            BackgroundColor(bg),
            GlobalZIndex(10),
        ))
        .with_children(|root| {
            let spawn_contents = |frame: &mut ChildSpawnerCommands| {
                // The screen node itself spans the frame.
                if modal.is_none() {
                    screen_layer(frame, ctx, snap, true);
                } else if let Some(b) = behind {
                    screen_layer(frame, ctx, b, false);
                }
                if let Some(m) = &modal {
                    modal_layer(frame, ctx, snap, m);
                    let custom_without_header = m == &ui::ids::MODAL_WELCOME.id()
                        || (compact
                            && m == &ui::ids::MODAL_ANVIL.id()
                            && !touch_anvil::two_columns(ctx.usable_viewport()))
                        || m == &ui::ids::MODAL_STAMP.id()
                        || m == &ui::ids::MODAL_CANVAS_SIZE.id()
                        || m == &ui::ids::MODAL_CANVAS_REPLACE.id();
                    if custom_without_header {
                        hideout::top_feedback_pill(frame, ctx, snap, true);
                    }
                } else {
                    let inline_feedback = match screen {
                        "screen.match_hud" | "screen.lobby_room" | "screen.spellcraft"
                        | "screen.replay" => true,
                        // The phone entry gates keep the floating button. The
                        // editors themselves reserve space in their toolbar.
                        "screen.pixel_wardrobe" => {
                            !compact || snap.nodes.contains_key(&ui::ids::BTN_WARDROBE_CANCEL.id())
                        }
                        "screen.world_canvas" => {
                            !compact || snap.nodes.contains_key(&ui::ids::CANVAS_CANVAS_LEVEL.id())
                        }
                        _ => false,
                    };
                    if !inline_feedback {
                        hideout::top_feedback_pill(frame, ctx, snap, false);
                    }
                }
                // Toasts float above everything.
                let in_the_lab = hideout::outdated_line(snap);
                let toasts: Vec<_> = (snap.nodes.iter())
                    .filter(|(id, _)| id.as_str().starts_with("toast."))
                    .filter(|(id, _)| !in_the_lab || **id != ui::ids::TOAST_LOBBY_OUTDATED.id())
                    .collect();
                if !toasts.is_empty() && !editor_notice(snap) {
                    let mut tr = region_node(&layout::TOASTS);
                    if compact {
                        tr.top = Val::Auto;
                        // As wide as there is room, so that a long one takes few lines from what is below it.
                        tr.bottom = Val::Px(4.0);
                        tr.left = Val::Percent(4.0);
                        tr.width = Val::Percent(92.0);
                    }
                    let in_match = snap.active_screen.as_str() == "screen.match_hud"
                        && snap.open_modals.is_empty()
                        && (!compact
                            || !snap
                                .nodes
                                .contains_key(&ui::ids::BTN_PRACTICE_RETURN_LAB.id()));
                    let in_desktop_forge = !compact
                        && snap.active_screen.as_str() == "screen.spellcraft"
                        && snap.open_modals.is_empty()
                        && !snap.nodes.contains_key(&ui::ids::READOUT_COMBO_RULE.id());
                    let in_desktop_post = !compact
                        && snap
                            .open_modals
                            .last()
                            .is_some_and(|m| m.as_str() == "modal.post_match");
                    if in_match {
                        tr.top = Val::Px(44.);
                        tr.bottom = Val::Auto;
                        // With many cards the list can reach all the way down to the controls.
                        if compact && ctx.hud.artificers.len() > 2 {
                            tr.left = Val::Px(TOP_PILL_LEFT);
                            tr.right = Val::Px(6.);
                            tr.width = Val::Auto;
                        }
                    } else if in_desktop_forge {
                        // Fit the notice into the chosen desktop column (below `testbox`, or
                        // below `books` when space under the preview is tight).
                        if ctx.forge_col.is_left() {
                            tr.left = Val::Percent(1.5);
                            tr.width = Val::Percent(15.0);
                        } else {
                            tr.left = Val::Percent(74.5);
                            tr.width = Val::Percent(24.0);
                        }
                        tr.top = Val::Px(0.);
                        tr.bottom = Val::Auto;
                        tr.align_items = AlignItems::Stretch;
                    } else if in_desktop_post {
                        // Keep notices strictly above the bottom-anchored desktop summary footer.
                        tr.top = Val::Auto;
                        tr.bottom = Val::Px((ctx.usable_viewport().y * 0.04).round() + 80.0);
                    }
                    let mut group = frame.spawn((tr, ZIndex(50)));
                    if in_match {
                        group.insert(super::notices::Stack::Match {
                            watching: compact
                                && snap.nodes.contains_key(&ui::ids::BTN_HUD_LEAVE.id()),
                        });
                    } else if in_desktop_forge {
                        group.insert((
                            super::notices::Stack::Forge(ctx.forge_col),
                            Visibility::Hidden,
                        ));
                    } else if in_desktop_post {
                        group.insert(super::notices::Stack::PostSummary);
                    }
                    group.with_children(|r| {
                        for (id, n) in toasts {
                            widget(r, ctx, id, n, Some(Layer(4)));
                        }
                    });
                }
                if let Some(sel) = ctx.open_select
                    && snap.nodes.contains_key(sel)
                {
                    dropdown(frame, ctx, sel, snap.nodes.get(sel));
                }
            };
            if compact {
                // Relative-positioned 100% inner frame respects UiRoot's safe-area padding.
                root.spawn(Node {
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                })
                .with_children(spawn_contents);
            } else {
                spawn_contents(root);
            }
        });
}

/// The model marks earned power on editor tabs and match buttons alike.
fn ultimate(n: &UiNode) -> bool {
    n.tooltip
        .as_ref()
        .is_some_and(|tip| tip.chips.iter().any(|c| c.starts_with("Ultimate")))
}

fn apex(n: &UiNode) -> bool {
    n.tooltip
        .as_ref()
        .is_some_and(|tip| tip.chips.iter().any(|c| c == "Apex"))
}

/// The screen's regions. `live = false` draws a non-interactive copy (behind a modal).
fn screen_layer(root: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, live: bool) {
    let t = ctx.theme;
    let lay = live.then_some(LAYER_SCREEN);
    let compact = ctx.compact();
    let sl = layout::screen_layout_for(snap.active_screen.as_str(), snap.layout);
    // Bucket nodes by region, in rule order.
    let mut buckets: BTreeMap<&'static str, Vec<(Placement, &QaId, &UiNode)>> = BTreeMap::new();
    for (id, n) in &snap.nodes {
        let s = id.as_str();
        if s.starts_with("screen.")
            || s.starts_with("modal.")
            || s.starts_with("toast.")
            || *id == ui::ids::BTN_FEEDBACK_OPEN.id()
            || *id == ui::ids::BTN_PAGE_RELOAD.id()
            // Drawn in the explanation itself (`tooltip.rs`).
            || *id == ui::ids::BTN_CRAFT_ADD_RUNE.id()
            || layout::QA_ONLY.contains(&s)
        {
            continue;
        }
        let pl = layout::place_screen(sl, id);
        buckets.entry(pl.region).or_default().push((pl, id, n));
    }
    for v in buckets.values_mut() {
        v.sort_by(|a, b| {
            a.0.order
                .cmp(&b.0.order)
                .then_with(|| layout::id_order(a.1.as_str(), b.1.as_str()))
        });
    }
    // The screen node: tag the root area so the walker sees its bounds.
    let screen_id = snap.active_screen.clone();
    let mut screen = root.spawn((Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    },));
    if live {
        screen.insert(QaTag(screen_id));
    }
    screen.with_children(|s| {
        let regions = sl.regions.iter().chain([&layout::MISC]);
        let screen_str = snap.active_screen.as_str();
        if screen_str == "screen.title" {
            hideout::home(s, ctx, snap, lay);
            return;
        }
        let is_lobby = screen_str == "screen.lobby_room";
        let is_forge = screen_str == "screen.spellcraft";
        let is_match = screen_str == "screen.match_hud";
        let swift_open = is_forge
            && snap
                .nodes
                .get(&ui::ids::TAB_CRAFT_UTILITY.id())
                .is_some_and(|n| n.selected);
        let is_editor_gate =
            compact && matches!(screen_str, "screen.world_canvas" | "screen.pixel_wardrobe");
        let is_sandbox = snap
            .nodes
            .get(&ui::ids::HUD_PHASE.id())
            .and_then(|n| n.value.as_deref())
            == Some("sandbox");
        let local_turn = is_match && ctx.my_turn && !is_sandbox;
        let local_color = ctx
            .local_seat
            .map_or(t.cyan, |seat| t.player_color(usize::from(seat.0)));
        if is_match && live {
            spawn_simulator_aperture(s, t);
        }
        if is_forge {
            craft::desk(s, t, compact);
        }
        let comparing = is_forge && snap.nodes.contains_key(&ui::ids::READOUT_COMBO_RULE.id());
        if comparing && let Some(pair) = ctx.combo {
            combos::render(s, ctx, snap, pair, lay);
        }
        let touch_map = compact && snap.nodes.contains_key(&ui::ids::CANVAS_CANVAS_LEVEL.id());
        if touch_map {
            touch_canvas::editor(s, ctx, snap, lay);
        }
        let touch_paint = compact && snap.nodes.contains_key(&ui::ids::BTN_WARDROBE_CANCEL.id());
        if touch_paint {
            pocket::editor(s, ctx, snap, lay);
        }
        for r in regions {
            if (comparing || touch_paint || touch_map) && r.name != "party_follow" {
                continue;
            }
            let items = buckets.remove(r.name).unwrap_or_default();
            let is_header = sl.header.is_some_and(|(h, _)| h == r.name);
            // The corner with Pause also holds Feedback, which is no item of its own.
            let corner = is_match && r.name == "pause";
            if items.is_empty() && !is_header && !corner {
                continue;
            }
            let dock_dim = is_match && r.name == "dock" && !ctx.my_turn;
            let mut rnode = region_node(r);
            let mut scrollable = false;
            if compact {
                scrollable = configure_compact_region(screen_str, r.name, &mut rnode);
                if screen_str == "screen.replay" && super::replay::is_narrow(ctx) {
                    super::replay::configure_narrow_region(r.name, &mut rnode);
                }
                if is_match {
                    let bar = casting::PhoneBar::plan(ctx.usable_viewport().x);
                    match r.name {
                        "dock" => {
                            rnode.left = Val::Px(bar.left);
                            rnode.right = Val::Px(bar.right);
                        }
                        "actions" => rnode.width = Val::Px(bar.action),
                        _ => {}
                    }
                }
                if is_match
                    && r.name == "watch"
                    && snap.nodes.contains_key(&ui::ids::BTN_HUD_LEAVE.id())
                {
                    // Keep the edges of the arena clear for both players.
                    rnode.top = Val::Auto;
                    rnode.bottom = Val::Px(4.);
                    rnode.left = Val::Px(0.);
                    rnode.width = Val::Percent(100.);
                    // Keep Leave still across a second tap on Follow again.
                    rnode.column_gap = Val::Px(WATCH_GAP);
                    rnode.padding.left = Val::Px(FOLLOW_WIDTH + WATCH_GAP);
                    if !snap.nodes.contains_key(&ui::ids::BTN_HUD_FOLLOW.id()) {
                        rnode.padding.right = Val::Px(FOLLOW_WIDTH + WATCH_GAP);
                    }
                    rnode.flex_direction = FlexDirection::Row;
                    rnode.align_items = AlignItems::Center;
                    rnode.justify_content = JustifyContent::Center;
                }
                if is_match
                    && r.name == "top"
                    && snap.nodes.contains_key(&ui::ids::BTN_HUD_LEAVE.id())
                {
                    // Only Feedback stands at the right of a viewer: Pause is a player's.
                    rnode.right = Val::Px(TOP_PILL_RIGHT_WATCHING);
                }
                if is_forge && r.name == "top" && ctx.usable_viewport().x < 780. {
                    // Keep the 44px controls clear of landscape screen cutouts.
                    rnode.column_gap = Val::Px(2.);
                }
            } else {
                if is_match && r.name == "pause" {
                    rnode.left = Val::Auto;
                    rnode.right = Val::Px(12.0);
                    rnode.width = Val::Auto;
                    rnode.justify_content = JustifyContent::FlexEnd;
                    rnode.align_items = AlignItems::Center;
                    rnode.column_gap = Val::Px(8.0);
                }
                if is_match && matches!(r.name, "bars" | "dock") {
                    // Anchor to the bottom on narrow and ultrawide displays alike.
                    rnode.top = Val::Auto;
                    rnode.bottom = Val::Px(if r.name == "dock" { 12. } else { 82. });
                    rnode.column_gap = Val::Px(4.);
                    rnode.justify_content = JustifyContent::Center;
                }
                if is_lobby && r.name == "top" {
                    rnode.padding = UiRect::axes(Val::Px(12.0), Val::Px(6.0));
                }
                if is_lobby && r.name == "bottom" {
                    rnode.padding = UiRect::axes(Val::Px(12.0), Val::Px(8.0));
                }
                if screen_str == "screen.world_canvas" && r.name == "top" {
                    // Keep controls, validator badge, Party, and inline Feedback on one row at 1280×720.
                    rnode.column_gap = Val::Px(5.0);
                    rnode.padding = UiRect::axes(Val::Px(8.0), Val::Px(6.0));
                }
                if screen_str == "screen.world_canvas" && r.name == "map_view" {
                    rnode.column_gap = Val::Px(4.);
                }
                if screen_str == "screen.world_canvas" && r.name == "drawer" {
                    // Allow a 32-character title to wrap while leaving Exit reachable.
                    rnode.row_gap = Val::Px(3.);
                }
                if is_forge && r.name == "spells" {
                    rnode.column_gap = Val::Px(4.0);
                }
                if is_forge && r.name == "books" {
                    rnode.row_gap = Val::Px(4.);
                }
                if is_forge && r.name == "top" {
                    rnode.column_gap = Val::Px(7.);
                }
                if is_forge && r.name == "rail" && swift_open {
                    rnode.padding = UiRect::axes(Val::Px(10.), Val::Px(6.));
                    rnode.row_gap = Val::Px(0.);
                }
                if is_forge && r.name == "forge_extra" {
                    // Leave a full row for all six Swift choices on small desktops.
                    rnode.top = Val::Percent(if swift_open { 39. } else { 36. });
                    rnode.column_gap = Val::Px(if ctx.forge_adjusting { 4. } else { 5. });
                }
                if is_forge && r.name == "filters" {
                    rnode.column_gap = Val::Px(5.);
                }
                if is_forge && r.name == "library" {
                    rnode.overflow = Overflow::scroll_y();
                    rnode.align_content = AlignContent::FlexStart;
                    scrollable = true;
                }
                if screen_str == "screen.replay" {
                    scrollable = super::replay::configure_desktop_region(r.name, &mut rnode);
                }
            }
            if screen_str == "screen.replay"
                && r.name == "log"
                && !snap
                    .nodes
                    .contains_key(&ui::ids::BTN_REPLAY_PLAY_PAUSE.id())
            {
                // An archived recording has no live arena or transport controls.
                rnode.top = Val::Px(if compact { 68.0 } else { 99.0 });
                rnode.bottom = Val::Px(if compact { 10.0 } else { 60.0 });
                rnode.height = Val::Auto;
                rnode.left = Val::Percent(if compact { 6.0 } else { 17.0 });
                rnode.right = rnode.left;
                rnode.width = Val::Auto;
            }
            let mut e = s.spawn(rnode);
            if live && (is_match && r.name != "world" || !compact && is_forge) {
                e.insert(super::notices::Region(r.name));
            }
            if r.name == "party_follow" {
                e.insert(ZIndex(45));
            }
            if scrollable {
                let scroll_key = match (screen_str, r.name) {
                    ("screen.spellcraft", "library") => "forge.library",
                    ("screen.spellcraft", "left") => "forge.left",
                    ("screen.lobby_room", "players") => "lobby.players",
                    ("screen.lobby_room", "settings") => "lobby.settings",
                    _ => r.name,
                };
                e.insert((ScrollClip(scroll_key), ctx.scroll_pos(scroll_key)));
                if let Some(layer) = lay {
                    e.insert(layer);
                }
            }
            // HUD chrome containers in `screen.match_hud` swallow stray taps (e.g. the gap between
            // `Pass` and `Swift`, or around the spell dock) so touches never leak to `canvas.hud.world`.
            if is_match
                && live
                && matches!(r.name, "actions" | "dock" | "pad" | "sandbox" | "pause")
            {
                e.insert((Hit::Blocker, LAYER_SCREEN));
            }
            if r.panel && is_forge {
                let finish = match r.name {
                    "library" | "left" | "right" => Finish::Inset,
                    "rail" => Finish::Rail,
                    _ => Finish::Panel,
                };
                e.insert((t.metal.plate(finish), BorderColor::all(Color::NONE)));
            } else if r.panel {
                // A phone player choosing a respawn sees the arena through the player cards,
                // which let taps through (`ui_view/input.rs`).
                let see_through = compact
                    && is_match
                    && r.name == "wizards"
                    && ctx
                        .hud
                        .live
                        .is_some_and(|l| l.down_ticks.is_some() || l.lives == 0);
                e.insert((
                    BackgroundColor(t.slate_bg.with_alpha(if see_through { 0.35 } else { 0.92 })),
                    BorderColor::all(t.ink_border),
                ));
                if live && is_match && r.name == "wizards" {
                    e.insert(super::roster::Panel {
                        picking: see_through,
                    });
                }
            }
            if !live {
                e.insert(BackgroundColor(Color::NONE));
            }
            if live && is_match && r.panel {
                e.insert(super::roster::Frame);
            }
            e.with_children(|rg| {
                if !compact
                    && let Some((_, px)) = sl.header.filter(|(h, _)| *h == r.name)
                    && let Some(n) = snap.nodes.get(&snap.active_screen)
                {
                    rg.spawn((
                        Text::new(n.label.clone()),
                        t.header_font(px),
                        TextColor(t.brass_bright),
                        Node {
                            margin: UiRect::right(Val::Px(
                                if screen_str == "screen.world_canvas" {
                                    4.0
                                } else {
                                    16.0
                                },
                            )),
                            flex_shrink: 0.0,
                            ..default()
                        },
                    ));
                    if r.name == "brand" {
                        rg.spawn((
                            Text::new("ancient runes · chaotic trials"),
                            t.body_font(1.0),
                            TextColor(t.ash),
                        ));
                    } else if let Some(sub) = n.value.as_deref().filter(|s| !s.is_empty()) {
                        rg.spawn((
                            Text::new(sub),
                            t.body_font(0.75),
                            TextColor(t.amber),
                            Node {
                                margin: UiRect::right(Val::Px(8.0)),
                                ..default()
                            },
                        ));
                    }
                }
                if is_forge && !compact && r.name == "books" {
                    books::column(rg, ctx, snap, lay);
                    spawn_book_party(rg, ctx, snap, lay);
                    return;
                }
                if r.name == "party" {
                    super::party::spawn_party_banner(rg, ctx, &items, lay);
                    return;
                }
                if r.name == "party_follow" {
                    super::party::spawn_party_follow(rg, ctx, &items, lay);
                    return;
                }
                if is_match && r.name == "dock" {
                    casting::dock(rg, ctx, &items, dock_dim, lay);
                    return;
                }
                if !compact && r.name == "map_view" {
                    touch_canvas::camera_controls(rg, ctx, snap, lay);
                    return;
                }
                if is_match && r.name == "bars" {
                    casting::gauges(rg, ctx, snap, &items, lay);
                    return;
                }
                if compact {
                    if is_editor_gate && r.name == "gate" {
                        spawn_editor_gate(rg, ctx, &items, lay);
                        return;
                    }
                    if is_lobby && r.name == "top" {
                        spawn_lobby_top_compact(rg, ctx, snap, &items, lay);
                        return;
                    }
                    if is_lobby && r.name == "players" {
                        spawn_lobby_players_compact(rg, ctx, &items, lay);
                        return;
                    }
                    if is_lobby && r.name == "settings" {
                        spawn_lobby_settings_compact(rg, ctx, &items, lay);
                        return;
                    }
                    if is_lobby && r.name == "bottom" {
                        spawn_lobby_bottom_compact(rg, ctx, &items, lay);
                        return;
                    }
                    if is_forge && r.name == "top" {
                        spawn_forge_top_compact(rg, ctx, snap, &items, lay);
                        return;
                    }
                    if is_forge && r.name == "left" {
                        spawn_forge_left_compact(rg, ctx, &items, lay);
                        return;
                    }
                    if is_forge && r.name == "right" {
                        spawn_forge_right_compact(rg, ctx, snap, &items, lay);
                        return;
                    }
                    if is_match && r.name == "top" {
                        spawn_hud_top_pill(rg, ctx, &items, snap, local_turn, local_color, lay);
                        return;
                    }
                    if is_match && r.name == "pause" {
                        spawn_hud_pause(rg, ctx, snap, &items, lay);
                        return;
                    }
                    if is_match && r.name == "pad" {
                        spawn_hud_touch_pad(rg, ctx, &items, local_color, lay);
                        return;
                    }
                    if is_match && r.name == "actions" {
                        spawn_hud_actions_compact(rg, ctx, &items, local_color, lay);
                        return;
                    }
                    if is_match && r.name == "sandbox" {
                        spawn_hud_sandbox_compact(rg, ctx, &items, lay);
                        return;
                    }
                } else {
                    if is_lobby && r.name == "bottom" {
                        spawn_lobby_bottom(rg, ctx, &items, lay);
                        return;
                    }
                    if is_match && r.name == "top" {
                        spawn_hud_top_pill(rg, ctx, &items, snap, local_turn, local_color, lay);
                        return;
                    }
                    if is_match && r.name == "pause" {
                        spawn_hud_pause(rg, ctx, snap, &items, lay);
                        return;
                    }
                    if is_forge && r.name == "rail" {
                        spawn_forge_rail_desktop(rg, ctx, snap, &items, lay);
                        return;
                    }
                }
                // Grouped families: one row per index.
                let mut rows: BTreeMap<u16, Vec<(&QaId, &UiNode)>> = BTreeMap::new();
                let mut row_at: Option<usize> = None;
                let mut plain: Vec<(usize, &QaId, &UiNode)> = Vec::new();
                for (i, (pl, id, n)) in items.iter().enumerate() {
                    if let Some(k) = pl.row {
                        rows.entry(k).or_default().push((id, n));
                        row_at.get_or_insert(i);
                    } else {
                        plain.push((i, id, n));
                    }
                }
                let mut rows_done = rows.is_empty();
                let mut feedback_placed = false;
                let has_duel = items
                    .iter()
                    .any(|(_, id, _)| id.as_str() == "btn.craft.duel");
                for (i, id, n) in plain {
                    if !rows_done && row_at.is_some_and(|r| r < i) {
                        spawn_rows(rg, ctx, &rows, lay);
                        rows_done = true;
                    }
                    // Both active replays and archived summaries have Exit.
                    // Use the toolbar's spacing instead of covering Cast Log.
                    if id.as_str() == "btn.replay.exit" && lay.is_some() {
                        hideout::inline_feedback_pill(rg, ctx, snap, lay);
                    }
                    if is_forge
                        && !compact
                        && r.name == "top"
                        && !feedback_placed
                        && lay.is_some()
                        && (id.as_str() == "btn.craft.duel"
                            || (id.as_str() == "btn.craft.save_back" && !has_duel))
                    {
                        hideout::inline_feedback_pill(rg, ctx, snap, lay);
                        feedback_placed = true;
                    }
                    if id.as_str() == "readout.lobby.opening" {
                        lobby::opening(rg, ctx, id, lay);
                    } else if id.as_str() == "panel.lobby.arena" {
                        lobby::map(rg, ctx, id, lay);
                    } else {
                        widget_styled(rg, ctx, id, n, lay, dock_dim);
                    }
                }
                if is_forge && !compact && r.name == "top" && !feedback_placed && lay.is_some() {
                    hideout::inline_feedback_pill(rg, ctx, snap, lay);
                }
                if !compact
                    && r.name == "top"
                    && lay.is_some()
                    && matches!(
                        screen_str,
                        "screen.lobby_room" | "screen.pixel_wardrobe" | "screen.world_canvas"
                    )
                {
                    rg.spawn(Node {
                        margin: UiRect::left(Val::Auto),
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_children(|r| {
                        hideout::inline_feedback_pill(r, ctx, snap, lay);
                    });
                }
                if !rows_done {
                    spawn_rows(rg, ctx, &rows, lay);
                }
            });
        }
    });
    if !live {
        // Dim the copy.
        root.spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(t.void.with_alpha(0.72)),
        ));
    }
}

/// Refines region geometry to exact CSS-px anchors for `CompactTouch` (at `UiScale(1.0)`).
/// Returns `true` when the region uses `Overflow::scroll_y()` and should receive [`ScrollClip`].
fn configure_compact_region(screen: &str, region: &str, rnode: &mut Node) -> bool {
    let mut scroll = false;
    match (screen, region) {
        ("screen.lobby_room", "top") => {
            rnode.left = Val::Px(6.0);
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Px(4.0);
            rnode.width = Val::Auto;
            rnode.height = Val::Px(48.0);
            rnode.padding = UiRect::axes(Val::Px(8.0), Val::Px(1.0));
            rnode.column_gap = Val::Px(6.0);
            rnode.flex_wrap = FlexWrap::NoWrap;
        }
        ("screen.lobby_room", "players") => {
            rnode.left = Val::Px(6.0);
            rnode.top = Val::Px(56.0);
            rnode.bottom = Val::Px(56.0);
            rnode.width = Val::Percent(62.0);
            rnode.height = Val::Auto;
            rnode.padding = UiRect::all(Val::Px(4.0));
            rnode.row_gap = Val::Px(2.0);
            rnode.overflow = Overflow::scroll_y();
            scroll = true;
        }
        ("screen.lobby_room", "settings") => {
            rnode.left = Val::Auto;
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Px(56.0);
            rnode.bottom = Val::Px(56.0);
            rnode.width = Val::Percent(35.5);
            rnode.height = Val::Auto;
            rnode.padding = UiRect::all(Val::Px(4.0));
            rnode.row_gap = Val::Px(3.0);
            rnode.overflow = Overflow::scroll_y();
            scroll = true;
        }
        ("screen.lobby_room", "bottom") => {
            rnode.left = Val::Px(6.0);
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Auto;
            rnode.bottom = Val::Px(4.0);
            rnode.width = Val::Auto;
            rnode.height = Val::Px(48.0);
            rnode.padding = UiRect::axes(Val::Px(8.0), Val::Px(1.0));
            rnode.column_gap = Val::Px(6.0);
        }
        ("screen.spellcraft", "top") => {
            rnode.left = Val::Px(6.0);
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Px(4.0);
            rnode.width = Val::Auto;
            rnode.height = Val::Px(46.0);
            // Keep both name fields readable with the Feedback and Duel
            // controls present, including the 712px safe landscape viewport.
            rnode.padding = UiRect::axes(Val::Px(3.0), Val::Px(1.0));
            rnode.column_gap = Val::Px(2.0);
            rnode.flex_wrap = FlexWrap::NoWrap;
        }
        ("screen.spellcraft", "left") => {
            rnode.left = Val::Px(6.0);
            rnode.top = Val::Px(54.0);
            rnode.bottom = Val::Px(4.0);
            rnode.width = Val::Percent(50.0);
            rnode.height = Val::Auto;
            rnode.padding = UiRect::all(Val::Px(4.0));
            rnode.row_gap = Val::Px(3.0);
            rnode.overflow = Overflow::scroll_y();
            scroll = true;
        }
        ("screen.spellcraft", "right") => {
            rnode.left = Val::Auto;
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Px(54.0);
            rnode.bottom = Val::Px(4.0);
            rnode.width = Val::Percent(TOUCH_LIBRARY_PERCENT);
            rnode.height = Val::Auto;
            rnode.padding = UiRect::all(Val::Px(TOUCH_LIBRARY_PAD));
            rnode.row_gap = Val::Px(3.0);
        }
        ("screen.world_canvas" | "screen.pixel_wardrobe", "gate") => {
            rnode.left = Val::Px(0.0);
            rnode.top = Val::Px(0.0);
            rnode.width = Val::Percent(100.0);
            rnode.height = Val::Percent(100.0);
            rnode.justify_content = JustifyContent::Center;
            rnode.align_items = AlignItems::Center;
        }
        ("screen.match_hud", "wizards") => {
            rnode.left = Val::Px(6.0);
            rnode.top = Val::Px(6.0);
            rnode.width = Val::Px(148.0);
            rnode.height = Val::Auto;
            rnode.padding = UiRect::all(Val::Px(4.0));
            rnode.row_gap = Val::Px(2.0);
        }
        ("screen.match_hud", "top") => {
            rnode.left = Val::Px(TOP_PILL_LEFT);
            rnode.right = Val::Px(TOP_PILL_RIGHT);
            rnode.top = Val::Px(6.0);
            rnode.width = Val::Auto;
            rnode.height = Val::Auto;
            rnode.justify_content = JustifyContent::Center;
        }
        ("screen.match_hud", "pause") => {
            rnode.left = Val::Auto;
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Px(6.0);
            rnode.width = Val::Auto;
            rnode.height = Val::Auto;
            rnode.justify_content = JustifyContent::FlexEnd;
            rnode.align_items = AlignItems::Center;
            rnode.column_gap = Val::Px(8.0);
        }
        ("screen.match_hud", "watch") => {
            // Clear the 44 px buttons and the network readout underneath, even on short phones.
            rnode.top = Val::Px(80.0);
        }
        ("screen.match_hud", "alerts") => {
            rnode.left = Val::Px(164.0);
            rnode.right = Val::Px(164.0);
            rnode.top = Val::Px(50.0);
            rnode.width = Val::Auto;
            rnode.height = Val::Auto;
            rnode.align_items = AlignItems::Center;
            rnode.row_gap = Val::Px(4.0);
        }
        ("screen.match_hud", "pad") => {
            rnode.left = Val::Px(8.0);
            rnode.top = Val::Auto;
            rnode.bottom = Val::Px(8.0);
            rnode.width = Val::Px(110.0);
            rnode.height = Val::Auto;
            rnode.align_items = AlignItems::Center;
            rnode.row_gap = Val::Px(6.0);
        }
        ("screen.match_hud", "actions") => {
            rnode.left = Val::Auto;
            rnode.right = Val::Px(8.0);
            rnode.top = Val::Auto;
            rnode.bottom = Val::Px(8.0);
            rnode.width = Val::Px(84.0);
            rnode.height = Val::Auto;
            rnode.align_items = AlignItems::Stretch;
            rnode.row_gap = Val::Px(6.0);
        }
        ("screen.match_hud", "bars") => {
            rnode.left = Val::Px(124.0);
            rnode.right = Val::Px(98.0);
            rnode.top = Val::Auto;
            rnode.bottom = Val::Px(68.0);
            rnode.column_gap = Val::Px(3.);
            rnode.width = Val::Auto;
            rnode.height = Val::Auto;
            rnode.justify_content = JustifyContent::Center;
        }
        ("screen.match_hud", "dock") => {
            rnode.left = Val::Px(124.0);
            rnode.right = Val::Px(98.0);
            rnode.top = Val::Auto;
            rnode.bottom = Val::Px(8.0);
            rnode.width = Val::Auto;
            rnode.height = Val::Auto;
            rnode.justify_content = JustifyContent::Center;
        }
        ("screen.match_hud", "sandbox") => {
            rnode.left = Val::Auto;
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Px(56.0);
            rnode.width = Val::Px(PRACTICE_TOOLS_WIDTH);
            rnode.height = Val::Auto;
            rnode.padding = UiRect::all(Val::Px(5.0));
            rnode.row_gap = Val::Px(4.0);
            rnode.column_gap = Val::Px(4.0);
        }
        ("screen.replay", region) => {
            scroll = super::replay::configure_compact_region(region, rnode);
        }
        _ => {}
    }
    scroll
}

/// Play-First Editor Gate card (mobile spec §2.6) for World Canvas & Pixel Wardrobe in `CompactTouch`.
fn spawn_editor_gate(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let gate_item = items
        .iter()
        .find(|(_, id, _)| id.as_str() == "panel.mobile.editor_gate");
    let heading = gate_item.map_or("Editor", |(_, _, n)| n.label.as_str());
    let body = gate_item
        .and_then(|(_, _, n)| n.value.as_deref())
        .unwrap_or("Editors work best on desktop or tablet.");
    // Pixel Wardrobe: the assembled Artificer sits beside the gate text.
    let preview_item = items
        .iter()
        .find(|(_, id, _)| id.as_str() == "canvas.wardrobe.preview");
    let fill = t.void.mix(&t.slate_bg, 0.45);
    let mut card = rg.spawn((
        Node {
            width: Val::Px(
                if preview_item.is_some() {
                    600.0_f32
                } else {
                    380.0
                }
                .min(ctx.usable_viewport().x - 32.0),
            ),
            flex_direction: if preview_item.is_some() {
                FlexDirection::Row
            } else {
                FlexDirection::Column
            },
            align_items: AlignItems::Center,
            row_gap: Val::Px(10.0),
            column_gap: Val::Px(18.0),
            padding: UiRect::all(Val::Px(if preview_item.is_some() { 14.0 } else { 20.0 })),
            border: UiRect::all(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(fill),
        BorderColor::all(t.brass),
    ));
    if let (Some(layer), Some((_, gid, _))) = (live, gate_item) {
        card.insert((QaTag((*gid).clone()), layer));
    }
    card.with_children(|c| {
        if let Some((_, pid, pn)) = preview_item {
            super::wardrobe_preview::spawn(c, ctx, pid, pn, live);
        }
        c.spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: Val::Px(10.0),
            flex_grow: 1.0,
            flex_shrink: 1.0,
            ..default()
        })
        .with_children(|c| {
            c.spawn((
                Text::new(heading),
                t.header_font_px(24.0),
                TextColor(t.brass_bright),
            ));
            c.spawn((
                Text::new(body),
                t.body_font_px(14.0),
                TextColor(t.parchment),
                TextLayout::justify(Justify::Center),
            ));
            if preview_item.is_some() {
                pocket::entry(c, ctx, items, live);
                return;
            }
            touch_canvas::entry(c, ctx, items, live);
        });
    });
}

/// Compact Lobby top bar (mobile spec §2.3): `Lobby` `24 px` | `Room CODE` | `Copy Link` | Transport.
fn spawn_lobby_top_compact(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let label = snap
        .nodes
        .get(&snap.active_screen)
        .map_or("Lobby", |n| n.label.as_str());
    // Use the height of the touch row for the heading and room code. The
    // party count, Feedback and the host's Add Bot still need full tap targets.
    let narrow = ctx.usable_viewport().x < 720.;
    rg.spawn((
        Text::new(if narrow {
            label.replace(' ', "\n")
        } else {
            label.to_owned()
        }),
        t.header_font_px(if narrow { 18. } else { 24. }),
        TextColor(t.brass_bright),
        Node {
            margin: UiRect::right(Val::Px(if narrow { 0. } else { 6. })),
            flex_shrink: 0.0,
            ..default()
        },
    ));
    let mut feedback_placed = false;
    for (_, id, n) in items {
        if id.as_str() == "btn.lobby.add_bot" {
            rg.spawn(Node {
                margin: UiRect::left(Val::Auto),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                flex_shrink: 0.0,
                ..default()
            })
            .with_children(|r| {
                if live.is_some() && !feedback_placed {
                    hideout::inline_feedback_pill(r, ctx, snap, live);
                    feedback_placed = true;
                }
                widget(r, ctx, id, n, live);
            });
        } else {
            widget(rg, ctx, id, n, live);
        }
    }
    if live.is_some() && !feedback_placed {
        rg.spawn(Node {
            margin: UiRect::left(Val::Auto),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|r| {
            hideout::inline_feedback_pill(r, ctx, snap, live);
        });
    }
}

/// Compact Lobby players roster: slim header + up to 4 single-line `46 px` seat rows so all 4
/// seats stay visible at `800×360` with zero scrolling or clipping.
fn spawn_lobby_players_compact(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let mut groups: BTreeMap<u16, Vec<(&QaId, &UiNode)>> = BTreeMap::new();
    let mut singles: Vec<(&QaId, &UiNode)> = Vec::new();
    let mut notices = Vec::new();
    for (pl, id, n) in items {
        if let Some(k) = pl.row {
            groups.entry(k).or_default().push((id, n));
        } else if matches!(
            id.as_str(),
            "badge.lobby.map_syncing" | "badge.lobby.peer_dropped"
        ) {
            notices.push((*id, *n));
        } else {
            singles.push((id, n));
        }
    }
    for (id, n) in &singles {
        if id.as_str() == "list.lobby.players" {
            let mut hdr = rg.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                padding: UiRect::axes(Val::Px(4.0), Val::Px(1.0)),
                column_gap: Val::Px(6.),
                flex_shrink: 0.0,
                ..default()
            });
            if let Some(layer) = live {
                hdr.insert((QaTag((*id).clone()), layer));
            }
            hdr.with_children(|h| {
                h.spawn((
                    Text::new(value_text(id, n)),
                    t.body_font_px(11.0),
                    TextColor(t.ash),
                    Bind {
                        id: (*id).clone(),
                        part: Part::Value,
                    },
                ));
                // Transient notices must not shift the controls under a finger.
                for &(id, notice) in &notices {
                    let mut text = h.spawn((
                        Text::new(notice.label.clone()),
                        t.body_font_px(11.),
                        TextColor(status_color(t, id, notice)),
                    ));
                    if let Some(layer) = live {
                        text.insert((QaTag(id.clone()), layer));
                    }
                }
            });
        } else if id.as_str() != "readout.lobby.opening" {
            widget(rg, ctx, id, n, live);
        }
    }
    let two_col = groups.len() > 4;
    let spawn_seat = |parent: &mut ChildSpawnerCommands,
                      seat_idx: u16,
                      row_items: &[(&QaId, &UiNode)]| {
        let pc = t.player_color(usize::from(seat_idx));
        if two_col {
            parent
                .spawn((
                    Node {
                        width: Val::Percent(49.0),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                        border: UiRect {
                            left: Val::Px(3.0),
                            bottom: Val::Px(1.0),
                            ..default()
                        },
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BorderColor {
                        left: pc,
                        bottom: t.ink_border,
                        top: Color::NONE,
                        right: Color::NONE,
                    },
                ))
                .with_children(|card| {
                    let meta: Vec<_> = row_items
                        .iter()
                        .filter(|(id, _)| {
                            let s = id.as_str();
                            s.starts_with("badge.lobby.ready.")
                                || s.starts_with("readout.lobby.llm_token.")
                        })
                        .collect();
                    if !meta.is_empty() {
                        card.spawn(Node {
                            width: Val::Percent(100.0),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(4.0),
                            ..default()
                        })
                        .with_children(|top| {
                            if let Some((_, team)) = row_items
                                .iter()
                                .find(|(id, _)| id.as_str().starts_with("btn.lobby.team."))
                            {
                                let header = seat_tag(&team.label, usize::from(seat_idx), 19);
                                top.spawn((
                                    Text::new(header),
                                    t.body_font_px(11.0),
                                    TextColor(pc),
                                    Node {
                                        flex_grow: 1.0,
                                        ..default()
                                    },
                                ));
                            }
                            for (id, n) in meta {
                                let txt = if id.as_str().starts_with("readout.lobby.llm_token.") {
                                    truncate_chars(n.value.as_deref().unwrap_or(""), 10)
                                } else {
                                    value_text(id, n)
                                };
                                let mut e = top.spawn(Node {
                                    padding: UiRect::axes(Val::Px(3.0), Val::Px(0.0)),
                                    ..default()
                                });
                                if let Some(layer) = live {
                                    e.insert((QaTag((*id).clone()), layer));
                                }
                                e.with_children(|c| {
                                    c.spawn((
                                        Text::new(txt),
                                        t.body_font_px(10.0),
                                        TextColor(if n.selected { t.acid } else { t.ash }),
                                    ));
                                });
                            }
                        });
                    }
                    card.spawn(Node {
                        width: Val::Percent(100.0),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::NoWrap,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(3.0),
                        ..default()
                    })
                    .with_children(|row| {
                        for (id, n) in row_items {
                            let s = id.as_str();
                            if s.starts_with("badge.lobby.ready.")
                                || s.starts_with("readout.lobby.llm_token.")
                            {
                                continue;
                            }
                            spawn_lobby_seat_control_compact(row, ctx, id, n, true, live);
                        }
                    });
                });
        } else {
            parent
                .spawn((
                    Node {
                        width: Val::Percent(100.0),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::NoWrap,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(4.0),
                        padding: UiRect::axes(Val::Px(4.0), Val::Px(1.0)),
                        border: UiRect {
                            left: Val::Px(3.0),
                            bottom: Val::Px(1.0),
                            ..default()
                        },
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BorderColor {
                        left: pc,
                        bottom: t.ink_border,
                        top: Color::NONE,
                        right: Color::NONE,
                    },
                ))
                .with_children(|row| {
                    for (id, n) in row_items {
                        spawn_lobby_seat_control_compact(row, ctx, id, n, false, live);
                    }
                });
        }
    };

    if two_col {
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(4.0),
            row_gap: Val::Px(3.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|grid| {
            for (seat_idx, row_items) in &groups {
                spawn_seat(grid, *seat_idx, row_items);
            }
        });
    } else {
        for (seat_idx, row_items) in &groups {
            spawn_seat(rg, *seat_idx, row_items);
        }
    }
    if let Some((id, _)) = singles
        .iter()
        .find(|(id, _)| id.as_str() == "readout.lobby.opening")
    {
        lobby::opening(rg, ctx, id, live);
    }
}

/// The same seat number stays visible in both phone rosters. Keep the
/// full name on the handoff banner, where there is room for a long suffix.
fn seat_tag(raw: &str, seat: usize, limit: usize) -> String {
    let id = format!("P{}", seat + 1);
    let name = raw.strip_suffix(" (You)").unwrap_or(raw);
    let owned = name != raw;
    let generated = name.strip_prefix("Artificer-").is_some_and(|tail| {
        !tail.is_empty() && tail.chars().all(|c| c == ' ' || c.is_ascii_digit())
    });
    if agent::league_bots_enabled()
        && let Some(rank) = name.strip_prefix("League #")
        && matches!(rank, "1" | "2" | "3")
        && limit < 12
    {
        return truncate_chars(&format!("{id} L#{rank}"), limit);
    }
    let display = match name {
        "Easy Bot" => "Easy",
        "Tactical Bot" if limit < 10 => "Tact",
        "Tactical Bot" => "Tactical",
        "LLM Harness Slot" => "LLM",
        _ if owned && (name == "Artificer" || generated) => "You",
        _ if generated && limit <= 10 => return id,
        _ if owned && raw.chars().count() + 3 <= limit => raw,
        _ => name,
    };
    truncate_chars(&format!("{id} {display}"), limit)
}

fn spawn_lobby_seat_control_compact(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    two_col: bool,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let s = id.as_str();
    if s.starts_with("btn.lobby.team.") {
        let seat = s
            .rsplit('.')
            .next()
            .and_then(|i| i.parse::<usize>().ok())
            .unwrap_or_default();
        let display = if two_col {
            n.value.clone().unwrap_or_else(|| format!("P{}", seat + 1))
        } else {
            seat_tag(&n.label, seat, 16)
        };
        let team_val = n.value.as_deref().filter(|v| !two_col && !v.is_empty());
        let mut e = row.spawn((
            Node {
                min_width: Val::Px(if two_col { 44.0 } else { 116.0 }),
                height: Val::Px(44.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: if two_col {
                    AlignItems::Center
                } else {
                    AlignItems::FlexStart
                },
                padding: UiRect::axes(Val::Px(if two_col { 3.0 } else { 7.0 }), Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(t.slate_panel),
            BorderColor::all(t.ink_border),
            BaseBorder::all(t.ink_border),
        ));
        if let Some(layer) = live {
            e.insert((QaTag(id.clone()), layer));
            if n.enabled {
                e.insert(Hit::Node(id.clone()));
            }
        }
        e.with_children(|b| {
            b.spawn((
                Text::new(display),
                t.body_font_px(11.0),
                TextColor(if n.enabled { t.parchment } else { t.ash }),
            ));
            if let Some(tv) = team_val {
                b.spawn((Text::new(tv), t.body_font_px(10.0), TextColor(t.ash)));
            }
        });
    } else if s.starts_with("btn.lobby.kick.") {
        let mut e = row.spawn((
            Node {
                min_width: Val::Px(44.0),
                height: Val::Px(44.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::axes(Val::Px(3.0), Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(t.slate_panel.mix(&t.crimson, 0.14)),
            BorderColor::all(t.crimson),
            BaseBorder::all(t.crimson),
        ));
        if let Some(layer) = live {
            e.insert((QaTag(id.clone()), layer));
            if n.enabled {
                e.insert(Hit::Node(id.clone()));
            }
        }
        e.with_children(|b| {
            b.spawn((
                Text::new("Kick"),
                t.body_font_px(11.0),
                TextColor(t.crimson),
            ));
        });
    } else if s.starts_with("btn.lobby.copy_llm_token.") {
        let mut e = row.spawn((
            Node {
                min_width: Val::Px(44.0),
                height: Val::Px(44.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::axes(Val::Px(3.0), Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(t.slate_panel),
            BorderColor::all(t.brass),
            BaseBorder::all(t.brass),
        ));
        if let Some(layer) = live {
            e.insert((QaTag(id.clone()), layer));
            if n.enabled {
                e.insert(Hit::Node(id.clone()));
            }
        }
        e.with_children(|b| {
            b.spawn((
                Text::new("Copy"),
                t.body_font_px(11.0),
                TextColor(t.brass_bright),
            ));
        });
    } else if s.starts_with("readout.lobby.llm_token.") {
        let mut e = row.spawn((
            Node {
                padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 1.0,
                ..default()
            },
            BackgroundColor(t.void.with_alpha(0.6)),
            BorderColor::all(t.ink_border),
        ));
        if let Some(layer) = live {
            e.insert((QaTag(id.clone()), layer));
        }
        let tok = truncate_chars(n.value.as_deref().unwrap_or(""), 9);
        e.with_children(|b| {
            b.spawn((Text::new(tok), t.body_font_px(10.0), TextColor(t.ash)));
        });
    } else if s.starts_with("select.lobby.spellbook.") {
        row.spawn(Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(54.0),
            flex_direction: FlexDirection::Column,
            ..default()
        })
        .with_children(|cell| widget(cell, ctx, id, n, live));
    } else {
        widget(row, ctx, id, n, live);
    }
}

/// Compact Lobby right settings column: Map, LLM Think, Match Rules toggle, and a 2×2 grid of
/// `44 px` rule selects when expanded so everything fits cleanly at `360 px` height without clipping.
fn spawn_lobby_settings_compact(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let find = |wanted: &str| {
        items
            .iter()
            .find(|(_, id, _)| id.as_str() == wanted)
            .map(|(_, id, n)| (*id, *n))
    };
    // Play Style shares the Map row so the column keeps its height at 360 px.
    let first = [find("select.lobby.play_style"), find("select.lobby.map")];
    if first.iter().flatten().count() > 1 {
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|row| {
            for (id, n) in first.into_iter().flatten() {
                row.spawn(Node {
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    flex_direction: FlexDirection::Column,
                    ..default()
                })
                .with_children(|cell| {
                    widget(cell, ctx, id, n, live);
                });
            }
        });
    } else if let Some((id, n)) = first.into_iter().flatten().next() {
        widget(rg, ctx, id, n, live);
    }
    for wanted in ["select.lobby.llm_think", "btn.lobby.toggle_rules"] {
        if let Some((id, n)) = find(wanted) {
            widget(rg, ctx, id, n, live);
        }
    }
    if let Some((id, _)) = find("panel.lobby.arena") {
        lobby::map(rg, ctx, id, live);
    }
    let pairs = [
        ("select.lobby.turn_timer", "select.lobby.retreat_timer"),
        ("select.lobby.sudden_death", "select.lobby.sd_round"),
    ];
    for (a, b) in pairs {
        let pair = [find(a), find(b)];
        if pair.iter().all(Option::is_none) {
            continue;
        }
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|row| {
            for (id, n) in pair.into_iter().flatten() {
                row.spawn(Node {
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    flex_direction: FlexDirection::Column,
                    ..default()
                })
                .with_children(|cell| {
                    widget(cell, ctx, id, n, live);
                });
            }
        });
    }
}

/// Compact Lobby bottom action bar (mobile spec §2.3):
/// Left: `Spellbook` + `Artificer`; Right: `Ready` + `Start Match` + `Leave` (all `≥ 44 px`).
fn spawn_lobby_bottom_compact(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let find = |wanted: &str| {
        items
            .iter()
            .find(|(_, id, _)| id.as_str() == wanted)
            .map(|(_, id, n)| (*id, *n))
    };
    rg.spawn(Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|left| {
        for wanted in ["btn.lobby.open_craft", "btn.lobby.open_wardrobe"] {
            if let Some((id, n)) = find(wanted) {
                widget(left, ctx, id, n, live);
            }
        }
    });
    rg.spawn(Node {
        margin: UiRect::left(Val::Auto),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|right| {
        for wanted in [
            "btn.lobby.toggle_ready",
            "btn.lobby.start_match",
            "btn.lobby.leave",
        ] {
            if let Some((id, n)) = find(wanted) {
                widget(right, ctx, id, n, live);
            }
        }
    });
}

/// Compact Spellcraft toolbar.
fn spawn_forge_top_compact(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let narrow = ctx.usable_viewport().x < 800.;
    let has_duel = items
        .iter()
        .any(|(_, id, _)| id.as_str() == "btn.craft.duel");
    let mut feedback_placed = false;
    for (_, id, n) in items {
        let s = id.as_str();
        let is_save = s == "btn.craft.duel" || (s == "btn.craft.save_back" && !has_duel);
        if is_save && !feedback_placed && live.is_some() {
            // On the smallest phones it would push Save off the screen. The Lab has it too.
            if ctx.usable_viewport().x >= 720. {
                hideout::inline_feedback_pill(rg, ctx, snap, live);
            }
            feedback_placed = true;
        }
        let short: Option<String> = match s {
            "tab.craft.utility" => Some("Swift".to_owned()),
            "btn.craft.clear_spell" => Some(
                if n.label.starts_with("Undo") {
                    "Undo"
                } else {
                    "Clear"
                }
                .to_owned(),
            ),
            "btn.craft.cancel" => Some("Back".to_owned()),
            "btn.craft.testbox_reset" => Some("Reset".to_owned()),
            "btn.craft.combos" => Some("Combos".to_owned()),
            "btn.craft.export" => Some("Export".to_owned()),
            "btn.craft.import" => Some("Import".to_owned()),
            "select.craft.more" => Some("More".to_owned()),
            "btn.party.open" => Some("Party".to_owned()),
            // In one line it touches the frame where the padding is small.
            "btn.craft.duel" => Some(
                if narrow {
                    "Save +\nDuel"
                } else {
                    "Save + Duel"
                }
                .to_owned(),
            ),
            "btn.craft.save_back" => Some("Save".to_owned()),
            _ => None,
        };
        if let Some(lbl) = short {
            let action = id.as_str() == "btn.craft.save_back" && n.enabled;
            let border = Color::NONE;
            let fill = if action {
                t.metal.plate(Finish::Action)
            } else if is_save && n.enabled {
                t.metal.plate(Finish::Selected)
            } else {
                craft::trim(t, n, false)
            };
            let mut e = rg.spawn((
                Node {
                    margin: if is_save {
                        UiRect::left(Val::Auto)
                    } else {
                        UiRect::ZERO
                    },
                    min_width: Val::Px(44.0),
                    height: Val::Px(44.0),
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(3.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    padding: UiRect::axes(Val::Px(if narrow { 2. } else { 5. }), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(if is_save { 2.0 } else { 1.0 })),
                    flex_shrink: 0.0,
                    ..default()
                },
                fill,
                BorderColor::all(border),
                BaseBorder::all(border),
            ));
            if let Some(layer) = live {
                e.insert((QaTag((*id).clone()), layer));
                if n.enabled {
                    e.insert(Hit::Node((*id).clone()));
                } else {
                    e.insert(Hit::Blocker);
                }
            }
            e.with_children(|b| {
                b.spawn((
                    Text::new(lbl),
                    TextLayout::new(Justify::Center, bevy::text::LineBreak::NoWrap),
                    t.body_font_px(if narrow { 11.0 } else { 12.0 }),
                    TextColor(if action {
                        t.void
                    } else if is_save {
                        t.brass_bright
                    } else {
                        text_color(t, n)
                    }),
                ));
            });
        } else {
            widget(rg, ctx, id, n, live);
        }
    }
}

// A line of 11 px type plus the gap above it.
const SHOT_ROW: f32 = 16.;

/// The smallest preview that still shows enough.
const SMALLEST_CAVERN: f32 = 88.;

/// Lines that `text` takes in a box of this width, at `px` high letters.
fn text_lines(text: &str, px: f32, width: f32) -> f32 {
    let (mut lines, mut used) = (1., 0.);
    for word in text.split_inclusive(' ') {
        let wide = |w: &str| casting::name_width(w) * px / 11.;
        if used > 0. && used + wide(word.trim_end()) > width {
            lines += 1.;
            used = 0.;
        }
        used += wide(word);
    }
    lines
}

/// What the rows between the top of a phone's Workshop and its preview take, each with the gap below it: the
/// spell tabs, the spell, the arrows, the Swift choices, the numbers and the errors.
fn above_cavern(row: f32, arrows: bool, swift: bool, numbers: &[String], errors: &[&str]) -> f32 {
    // One row of tabs, the spell and one line of numbers.
    let mut height = 175.;
    if spell_columns(row) < 7 {
        height += 46.;
    }
    height += 47. * (f32::from(u8::from(arrows)) + f32::from(u8::from(swift)));
    // The numbers stand side by side, each in a frame of 5 px, and all of them shrink alike.
    let natural: Vec<f32> = (numbers.iter())
        .map(|text| casting::name_width(text) * 12. / 11.)
        .collect();
    let gaps = numbers.len().saturating_sub(1) as f32 * 4. + numbers.len() as f32 * 10.;
    let share = ((row - gaps) / natural.iter().sum::<f32>().max(1.)).min(1.);
    let lines = (numbers.iter().zip(&natural))
        .map(|(text, wide)| text_lines(text, 12., wide * share + 0.1))
        .fold(1., f32::max);
    height += (lines - 1.) * 14.4;
    for text in errors {
        // The seal, its gap, the padding and the edge stand beside the text.
        height += text_lines(text, 12., row - 37.) * 14.4 + 2. + 3.;
    }
    height.ceil()
}

/// Reserve four 44px book buttons plus gaps, and keep the 4:3 practice
/// target and its line above the bottom inset, below everything `above` it
/// and even with a material picker beneath it.
fn cavern_width(available: Vec2, above: f32, material: bool, crowded: bool) -> f32 {
    // Beside 104 px a phone with cutouts had three books in a row, and began a third row below the edge. A target
    // below 88 px would show too little, so the narrowest phones still swipe for the last books.
    let beside_books = (forge_row(available.x) - 5. - (4. * 44. + 3. * 3.)).floor();
    let least = if beside_books < SMALLEST_CAVERN {
        104.
    } else {
        beside_books.min(104.)
    };
    let room = available.y - above - 15. - SHOT_ROW - if material { 48. } else { 0. };
    let wide = if crowded {
        least
    } else {
        (available.x * 0.5 - 212.0).clamp(least, 200.0)
    };
    wide.min(room * 4.0 / 3.0).max(SMALLEST_CAVERN).floor()
}

/// Width of a rune on a phone and of the arrows beside them, and the gap between them.
const TOUCH_SLOT: f32 = 44.;
const TOUCH_SLOT_GAP: f32 = 2.;

/// If the seven shortcuts wrap, leave the rest of the second row for Paint.
/// Five plus two leaves room for its picture. Four plus three still fits its name.
fn spell_columns(row: f32) -> usize {
    let fit = ((row + TOUCH_SLOT_GAP) / (TOUCH_SLOT + TOUCH_SLOT_GAP)).floor() as usize;
    match fit {
        7.. => 7,
        5.. => 5,
        _ => 4,
    }
}

/// Width inside the left half of a phone's Workshop, without the panel's border and padding.
fn forge_row(usable_width: f32) -> f32 {
    usable_width * 0.5 - 2. * 5.
}

/// How many tools of the Workshop's top row go behind one button, so that Back and Save always
/// stay on the screen. The whole row needs 650 px, which a phone with cutouts may not have.
pub(super) fn tools_without_room(usable_width: f32) -> usize {
    match usable_width {
        w if w >= 650. => 0,
        // One button in place of three saves 99 px, and one in place of four 145.
        w if w >= 551. => 3,
        _ => 4,
    }
}

/// How many runes fit beside both arrows in the left half of a phone's Workshop.
pub(super) fn rail_room(usable_width: f32) -> usize {
    let cells = (forge_row(usable_width) + TOUCH_SLOT_GAP) / (TOUCH_SLOT + TOUCH_SLOT_GAP);
    (cells.floor() as usize).saturating_sub(2)
}

/// Seven shortcuts, a moving rail and the practice cavern.
fn spawn_forge_left_compact(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let spell_tabs: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| id.as_str().starts_with("tab.craft.spell."))
        .collect();
    let row_width = forge_row(ctx.usable_viewport().x);
    let columns = spell_columns(row_width);
    let width = ((row_width + TOUCH_SLOT_GAP) / columns as f32).floor() - TOUCH_SLOT_GAP;
    // At the minimum supported width even four 44px targets need more room.
    // Keep Paint with the books there, or a third row hides the rune rail.
    let paint_with_spells = columns < 7 && width >= TOUCH_SLOT;
    let paint = items
        .iter()
        .find(|(_, id, _)| **id == ui::ids::BTN_CRAFT_PAINT_ITEM.id());
    let swap = items
        .iter()
        .find(|(_, id, _)| **id == ui::ids::BTN_CRAFT_TRY_SWAP.id());
    // Reuse the space beside Paint instead of shifting the active rail down a row.
    let draw_swap = |row: &mut ChildSpawnerCommands, room: f32| {
        if let Some((_, id, n)) = swap {
            pocket::button(
                row,
                ctx,
                id,
                n,
                live,
                if room < 76. { "Try\nswap" } else { "Try swap" },
                None,
            );
        }
    };
    let together = columns >= 5 && swap.is_some();
    let draw_paint = |row: &mut ChildSpawnerCommands, room: f32| {
        let room = if together {
            let share = (room - TOUCH_SLOT_GAP) * 0.5;
            draw_swap(row, share);
            share
        } else {
            room
        };
        if let Some((_, id, n)) = paint {
            let hidden = n.value.as_deref() == Some("Newer art hidden");
            let label = match (hidden, room < 88.) {
                (true, true) => "Newer\nart\nhidden",
                (true, false) => "Newer art hidden",
                (false, true) => "Paint\nicon",
                (false, false) => "Paint icon",
            };
            let picture = if room >= 120. && (!hidden || room >= 150.) {
                ctx.anvil_textures.selected_item()
            } else {
                None
            };
            pocket::button(row, ctx, id, n, live, label, picture);
        }
    };
    if !spell_tabs.is_empty() {
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(TOUCH_SLOT_GAP),
            row_gap: Val::Px(TOUCH_SLOT_GAP),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            for (_, id, n) in spell_tabs {
                spawn_forge_compact_tab(row, ctx, id, n, width, live);
            }
            if paint_with_spells {
                draw_paint(
                    row,
                    row_width - (7 - columns) as f32 * (width + TOUCH_SLOT_GAP),
                );
            }
        });
    }

    // `rail_room` keeps every rune and both paging arrows wide enough for a finger.
    let slots: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| id.as_str().starts_with("slot.craft.rune."))
        .collect();
    if !slots.is_empty() {
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(TOUCH_SLOT_GAP),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            craft::page_button(row, ctx, items, live, false);
            let count = slots.len();
            for (_, id, n) in slots {
                spawn_forge_compact_slot(row, ctx, id, n, live);
            }
            // A page of a long spell on a very narrow phone has as few, and no room for the hint.
            let paged = (items.iter()).any(|(_, id, _)| **id == ui::ids::BTN_CRAFT_RAIL_NEXT.id());
            if count < 3 && !paged {
                craft::rail_hint(row, ctx, items, live, count);
            }
            craft::page_button(row, ctx, items, live, true);
        });
    }

    let controls = items
        .iter()
        .filter(|(_, id, _)| {
            matches!(
                id.as_str(),
                "btn.craft.move_left"
                    | "btn.craft.move_right"
                    | "btn.craft.tune_down"
                    | "btn.craft.tune_up"
                    | "btn.craft.shape"
            )
        })
        .collect::<Vec<_>>();
    // When editing terrain, place material and shape side by side. A second
    // row below the practice area would land inside the bottom safe inset.
    let picker = items
        .iter()
        .find(|(_, id, _)| id.as_str() == "select.craft.mat_param");
    let below_cavern = if controls.is_empty() { picker } else { None };
    let over_budget = items
        .iter()
        .any(|(_, id, _)| **id == ui::ids::ERR_CRAFT_BUDGET.id());
    let metrics: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| {
            // The note stands in the summary of the spell, and an error about the budget says itself how far
            // over it the book is.
            **id != ui::ids::READOUT_CRAFT_WAIT_NOTE.id()
                && !(over_budget && **id == ui::ids::METER_CRAFT_BOOK_BUDGET.id())
                && (id.as_str().starts_with("meter.craft.")
                    || id.as_str().starts_with("readout.craft."))
        })
        .collect();
    let errors: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| id.as_str().starts_with("err."))
        .collect();
    let safe = ctx.safe_area;
    let available = ctx.viewport - Vec2::new(safe.left + safe.right, safe.top + safe.bottom);
    let number = |n: &UiNode| {
        let value = n.value.as_deref().unwrap_or_default();
        if n.role == Role::Meter {
            format!("{}: {value}", n.label)
        } else {
            value.to_owned()
        }
    };
    let numbers: Vec<_> = metrics.iter().map(|(_, _, n)| number(n)).collect();
    let texts: Vec<_> = (errors.iter())
        .map(|(_, _, n)| n.error_text.as_deref().unwrap_or(&n.label))
        .collect();
    let swift = items
        .iter()
        .any(|(_, id, _)| id.as_str().starts_with("btn.craft.util."));
    let above = |arrows| above_cavern(forge_row(available.x), arrows, swift, &numbers, &texts);
    // A choice of the Swift spell closes its row again. On a low phone it stands in place of the arrows meanwhile.
    let least = SMALLEST_CAVERN * 0.75 + SHOT_ROW;
    let arrows = !controls.is_empty() && !(swift && above(true) + least > available.y - 4.);
    let above = above(arrows);
    if arrows {
        rg.spawn(pocket::line()).with_children(|row| {
            if let Some((_, id, n)) = picker {
                row.spawn(Node {
                    width: Val::Px(if n.label == "Split" { 94. } else { 150. }),
                    flex_shrink: 0.,
                    ..default()
                })
                .with_children(|picker| widget(picker, ctx, id, n, live));
            }
            for (_, id, n) in controls {
                if id.as_str().starts_with("btn.craft.tune_") {
                    widget(row, ctx, id, n, live)
                } else {
                    pocket::button(row, ctx, id, n, live, &n.label, None)
                }
            }
        });
    }
    // Swift utility choices when `tab.craft.utility` is toggled open: compact single row (`>= 44 px`).
    let utils: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| id.as_str().starts_with("btn.craft.util."))
        .collect();
    if !utils.is_empty() {
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            column_gap: Val::Px(3.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            for (_, id, n) in utils {
                let border = if n.selected {
                    t.brass_bright
                } else {
                    t.ink_border
                };
                let short = match id.as_str() {
                    "btn.craft.util.painters_bridge" => "Bridge".to_owned(),
                    "btn.craft.util.cleanse_splash" => "Cleanse".to_owned(),
                    "btn.craft.util.grapple_hook" => "Grapple".to_owned(),
                    "btn.craft.util.gust_wave" => "Gust".to_owned(),
                    "btn.craft.util.stone_wall" => "Wall".to_owned(),
                    _ => truncate_chars(&pretty(&n.label), 6),
                };
                let mut e = row.spawn((
                    Node {
                        flex_grow: 1.0,
                        flex_basis: Val::Px(0.0),
                        min_width: Val::Px(44.0),
                        height: Val::Px(44.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        padding: UiRect::axes(Val::Px(2.0), Val::Px(2.0)),
                        border: UiRect::all(Val::Px(if n.selected { 2.0 } else { 1.0 })),
                        ..default()
                    },
                    BackgroundColor(if n.selected {
                        t.ink_border
                    } else {
                        t.slate_panel
                    }),
                    BorderColor::all(border),
                    BaseBorder::all(border),
                ));
                if let Some(layer) = live {
                    e.insert((QaTag((*id).clone()), layer));
                    if n.enabled {
                        e.insert(Hit::Node((*id).clone()));
                    }
                }
                e.with_children(|b| {
                    b.spawn((
                        Text::new(short),
                        t.body_font_px(10.0),
                        TextColor(if n.selected {
                            t.brass_bright
                        } else {
                            t.parchment
                        }),
                    ));
                });
            }
        });
    }

    // Row 4: Compact single-line metrics & stats.
    if !metrics.is_empty() {
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            for (_, id, n) in metrics {
                let is_err = n.error_text.is_some();
                let meter = n.role == Role::Meter;
                let short = number(n);
                let mut e = row.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(4.0), Val::Px(1.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                    BackgroundColor(t.void.with_alpha(0.65)),
                    BorderColor::all(if is_err { t.crimson } else { t.ink_border }),
                ));
                if let Some(layer) = live {
                    e.insert((QaTag((*id).clone()), layer));
                }
                e.with_children(|c| {
                    c.spawn((
                        Text::new(short),
                        t.body_font_px(12.0),
                        TextColor(if is_err {
                            t.crimson
                        } else if meter {
                            t.parchment
                        } else {
                            t.cyan
                        }),
                        Bind {
                            id: (*id).clone(),
                            part: if meter { Part::LabelValue } else { Part::Value },
                        },
                    ));
                });
            }
        });
    }

    for (_, id, n) in errors {
        widget(rg, ctx, id, n, live);
    }

    // Row 5: Bottom 2-column split — Book Switcher (left) + live 4:3 Testbox & mat_param (right).
    let mut books: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| {
            id.as_str().starts_with("tab.craft.book.")
                || *id == &ui::ids::BTN_CRAFT_ADD_BOOK.id()
                || *id == &ui::ids::BTN_CRAFT_BOOKS.id()
        })
        .collect();
    if !together && let Some(button) = swap {
        books.insert(0, button);
    }
    if !paint_with_spells && let Some(button) = paint {
        // With a single row of spells Paint still lives beside the books. On
        // low phones put it beside the first book even before Swift opens.
        let index = if available.y < 376. {
            1.min(books.len())
        } else {
            books.len()
        };
        books.insert(index, button);
    }
    let testbox = items
        .iter()
        .find(|(_, id, _)| id.as_str() == "canvas.craft.testbox");
    let crowded = items.iter().any(|(_, id, _)| {
        id.as_str().starts_with("err.")
            || id.as_str().starts_with("btn.craft.util.")
            || id.as_str().starts_with("btn.craft.tune_")
            || id.as_str() == "btn.craft.shape"
    });
    let width = cavern_width(available, above, below_cavern.is_some(), crowded);

    rg.spawn(Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::FlexStart,
        column_gap: Val::Px(5.0),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|bot| {
        bot.spawn(Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(3.0),
            row_gap: Val::Px(3.0),
            ..default()
        })
        .with_children(|grid| {
            for (_, id, n) in books {
                if **id == ui::ids::BTN_CRAFT_TRY_SWAP.id() {
                    grid.spawn(Node {
                        width: Val::Px(52.),
                        ..pocket::line()
                    })
                    .with_children(|row| draw_swap(row, 52.));
                } else if **id == ui::ids::BTN_CRAFT_PAINT_ITEM.id() {
                    grid.spawn(Node {
                        width: Val::Auto,
                        flex_basis: Val::Px(120.),
                        flex_grow: 1.,
                        ..pocket::line()
                    })
                    .with_children(|row| draw_paint(row, 120.));
                } else {
                    spawn_forge_compact_book_tab(grid, ctx, id, n, live);
                }
            }
        });

        bot.spawn(Node {
            width: Val::Px(width),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(3.0),
            ..default()
        })
        .with_children(|tb_col| {
            if let Some((_, id, n)) = testbox {
                spawn_forge_compact_testbox(tb_col, ctx, id, n, live, width);
            }
            if let Some((_, id, n)) = below_cavern {
                widget(tb_col, ctx, id, n, live);
            }
        });
    });
}

// A fixed-width roster lives below the editor's books. Its longest
// possible code or teammate name never affects the width of Save or Duel.
fn spawn_book_party(
    col: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let Some(party) = ctx.party.state else { return };
    if live.is_some()
        && let Some(code) = snap.nodes.get(&ui::ids::BADGE_PARTY_CODE.id())
    {
        let mut tag = col.spawn((
            Text::new(code.value.as_deref().unwrap_or("")),
            t.mono_font(13.),
            TextColor(t.brass_bright),
            TextLayout::justify(Justify::Center),
            Node {
                margin: UiRect::top(Val::Px(8.)),
                max_width: Val::Percent(100.),
                ..default()
            },
            Bind {
                id: ui::ids::BADGE_PARTY_CODE.id(),
                part: Part::Value,
            },
        ));
        if let Some(layer) = live {
            tag.insert((QaTag(ui::ids::BADGE_PARTY_CODE.id()), layer));
        }
    }
    let copy = ui::ids::BTN_PARTY_COPY_LINK.id();
    if let Some(n) = snap.nodes.get(&copy) {
        widget(col, ctx, &copy, n, live);
    }
    let list = ui::ids::LIST_PARTY_MEMBERS.id();
    if !snap.nodes.contains_key(&list) {
        return;
    }
    let mut stack = col.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(3.),
        width: Val::Percent(100.),
        ..default()
    });
    if let Some(layer) = live {
        stack.insert((QaTag(list), layer));
    }
    stack.with_children(|rows| {
        for member in &party.members {
            let name = if Some(member.id) == ctx.party.me {
                "You".to_owned()
            } else {
                truncate_chars(&member.name, 11)
            };
            rows.spawn(Node {
                width: Val::Percent(100.),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                height: Val::Px(16.),
                column_gap: Val::Px(3.),
                overflow: Overflow::clip(),
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    Text::new(name),
                    t.body_font_px(12.),
                    TextColor(t.parchment),
                    TextLayout::no_wrap(),
                    Node {
                        min_width: Val::Px(0.),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ));
                super::party::spawn_status(row, t, Status::of(member), false);
            });
        }
    });
}

fn item_image(parent: &mut ChildSpawnerCommands, icon: &Handle<Image>, size: f32, alpha: f32) {
    parent.spawn((
        Node {
            width: Val::Px(size),
            height: Val::Px(size),
            flex_shrink: 0.0,
            ..default()
        },
        ImageNode::new(icon.clone()).with_color(Color::WHITE.with_alpha(alpha)),
    ));
}

fn spawn_forge_compact_tab(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    width: f32,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let s = id.as_str();
    let spell_idx = s
        .strip_prefix("tab.craft.spell.")
        .and_then(|i| i.parse::<usize>().ok());
    let is_ult = ultimate(n);
    let stripe = if is_ult {
        t.brass_bright
    } else {
        spell_idx
            .and_then(|i| ctx.spell_colors.get(i).copied())
            .unwrap_or(t.brass)
    };
    let border = if n.error_text.is_some() {
        t.crimson
    } else if n.selected {
        t.brass_bright
    } else if is_ult {
        t.brass
    } else {
        t.ink_border
    };
    let bg = if n.selected {
        if is_ult {
            t.slate_panel.mix(&t.brass, 0.24)
        } else {
            t.ink_border
        }
    } else if is_ult {
        t.slate_panel.mix(&t.brass, 0.12)
    } else {
        t.slate_panel
    };
    let mut e = row.spawn((
        Node {
            width: Val::Px(width),
            flex_shrink: 0.0,
            height: Val::Px(44.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect {
                left: Val::Px(3.0),
                top: Val::Px(if n.selected { 2.0 } else { 1.0 }),
                right: Val::Px(if n.selected { 2.0 } else { 1.0 }),
                bottom: Val::Px(if n.selected { 2.0 } else { 1.0 }),
            },
            ..default()
        },
        BackgroundColor(bg),
        BorderColor {
            left: stripe,
            top: border,
            right: border,
            bottom: border,
        },
        BaseBorder {
            all: border,
            left: Some(stripe),
        },
    ));
    e.insert((craft::trim(t, n, false), BackgroundColor(Color::NONE)));
    if let Some(layer) = live {
        e.insert((QaTag(id.clone()), layer));
        if n.enabled {
            e.insert(Hit::Node(id.clone()));
        }
    }
    e.with_children(|b| {
        craft::tab_status(b, t, n);
        // An empty shortcut has no picture, and still needs its number beside the points.
        let icon = spell_idx.and_then(|i| craft::book_icon(ctx, i));
        if icon.is_some() || n.value.is_some() {
            b.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.),
                ..default()
            })
            .with_children(|row| {
                // In front of the picture: behind it the dot of `tab_status` would cover it.
                if let (Some(i), Some(_)) = (spell_idx, &n.value) {
                    row.spawn((
                        Text::new((i + 1).to_string()),
                        t.body_font_px(13.),
                        TextColor(t.parchment),
                    ));
                }
                if let Some(icon) = icon {
                    item_image(row, icon, 18., 1.);
                }
                if is_ult {
                    item_image(row, &t.rune_apex, 9., 1.);
                }
            });
        } else if is_ult {
            b.spawn((
                Node {
                    width: Val::Px(9.0),
                    height: Val::Px(9.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ImageNode::new(t.rune_apex.clone()).with_color(t.brass_bright),
            ));
        }
        // Over budget the points stand in place of "Spell 3". The number is then beside the picture.
        let mut line = b.spawn((
            Text::new(if n.value.is_some() {
                value_text(id, n)
            } else {
                n.label.clone()
            }),
            TextLayout::no_wrap(),
            t.body_font_px(11.0),
            TextColor(if n.value.is_some() {
                t.amber
            } else if n.selected || is_ult {
                t.brass_bright
            } else {
                t.parchment
            }),
        ));
        if n.value.is_some() {
            line.insert(Bind {
                id: id.clone(),
                part: Part::Value,
            });
        }
    });
}

fn spawn_forge_compact_slot(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let empty = n.label.starts_with('(');
    let border = if n.error_text.is_some() {
        t.crimson
    } else if n.selected {
        t.brass_bright
    } else {
        t.ink_border
    };
    let display = if empty {
        "+".to_owned()
    } else {
        compact_rune_name(&n.label, 10)
    };
    let value = n.value.as_deref().filter(|v| !v.is_empty());
    let short = |mat: &str| match mat {
        "BouncyShroom" => "Shroom".to_owned(),
        "Gunpowder" => "Powder".to_owned(),
        "Brimstone" => "Brim".to_owned(),
        "ArcaneFlux" => "Flux".to_owned(),
        value if n.label == "Split" && value.ends_with(" rays") => {
            value.trim_end_matches(" rays").replace(" · ", "×")
        }
        other => truncate_chars(other, 7),
    };
    let value_hue = |mat: &str| if mat == "Idle" { t.amber } else { t.cyan };
    // No room for both: the icon says which rune it is, so the line below names its material.
    let below = value.filter(|_| ctx.small_rail);
    let mut e = row.spawn((
        Node {
            flex_grow: 1.0,
            flex_basis: Val::Px(0.0),
            min_width: Val::Px(TOUCH_SLOT),
            max_width: Val::Px(95.),
            height: Val::Px(44.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            padding: UiRect::all(Val::Px(2.0)),
            border: UiRect::all(Val::Px(if n.selected { 2.0 } else { 1.0 })),
            ..default()
        },
        BackgroundColor(if empty {
            t.void.with_alpha(0.6)
        } else if n.selected {
            t.ink_border
        } else {
            t.slate_panel
        }),
        BorderColor::all(border),
        BaseBorder::all(border),
    ));
    e.insert((craft::trim(t, n, false), BackgroundColor(Color::NONE)));
    if let Some(layer) = live {
        e.insert((QaTag(id.clone()), layer));
        if n.enabled {
            e.insert(Hit::Node(id.clone()));
        }
    }
    e.with_children(|b| {
        craft::stage_band(b, t, n, true);
        if !empty {
            b.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: Val::Px(2.0),
                ..default()
            })
            .with_children(|line| {
                rune_icon(line, t, n, 16.0);
                if let Some(mat) = value.filter(|_| !ctx.small_rail) {
                    line.spawn((
                        Text::new(short(mat)),
                        t.body_font_px(10.0),
                        TextColor(value_hue(mat)),
                    ));
                }
            });
        }
        b.spawn((
            Text::new(below.map_or(display, short)),
            TextLayout::justify(Justify::Center),
            t.body_font_px(10.0),
            TextColor(if let Some(v) = below {
                value_hue(v)
            } else if empty {
                t.ash.with_alpha(0.55)
            } else if n.selected {
                t.brass_bright
            } else {
                t.parchment
            }),
        ));
    });
}

fn spawn_forge_compact_book_tab(
    grid: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let (short, label_px) = if *id == ui::ids::BTN_CRAFT_ADD_BOOK.id() {
        ("+ Add".to_owned(), 12.)
    } else if *id == ui::ids::BTN_CRAFT_BOOKS.id() {
        let all = format!("All {}", n.value.as_deref().unwrap_or(""));
        let px = if all.len() > 6 { 11. } else { 12. };
        (all, px)
    } else {
        books::tab_name(&n.label)
    };
    let border = if n.selected {
        t.brass_bright
    } else {
        t.ink_border
    };
    let mut e = grid.spawn((
        Node {
            width: Val::Percent(18.5),
            min_width: Val::Px(44.0),
            height: Val::Px(44.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(if n.selected { 2.0 } else { 1.0 })),
            ..default()
        },
        BackgroundColor(if n.selected {
            t.ink_border
        } else {
            t.slate_panel
        }),
        BorderColor::all(border),
        BaseBorder::all(border),
    ));
    e.insert((craft::trim(t, n, false), BackgroundColor(Color::NONE)));
    if let Some(layer) = live {
        e.insert((QaTag(id.clone()), layer));
        if n.enabled {
            e.insert(Hit::Node(id.clone()));
        }
    }
    e.with_children(|b| {
        b.spawn((
            Text::new(short),
            t.body_font_px(label_px),
            TextColor(if n.selected {
                t.brass_bright
            } else {
                t.parchment
            }),
        ));
    });
}

fn shot_result(status: Option<&str>, compact: bool, narrow: bool) -> String {
    match status {
        Some("Click to fire") if compact => "Tap to fire",
        Some("Fix spell error to preview") if compact => "Fix spell first",
        Some("Testbox unavailable") if narrow => "Unavailable",
        Some(text) if narrow => return text.replacen("Since this shot", "Since shot", 1),
        Some(text) => text,
        None => "",
    }
    .to_owned()
}

fn spawn_forge_compact_testbox(
    col: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
    width: f32,
) {
    let narrow = width < 104.;
    let t = ctx.theme;
    let image = ctx.canvases.handle(id);
    let mut e = col.spawn((
        Node {
            width: Val::Percent(100.0),
            aspect_ratio: Some(4.0 / 3.0),
            flex_shrink: 0.0,
            border: UiRect::all(Val::Px(2.0)),
            ..default()
        },
        BorderColor::all(if n.enabled { t.brass } else { t.ink_border }),
        BackgroundColor(t.void),
        BaseBorder::all(if n.enabled { t.brass } else { t.ink_border }),
    ));
    if let Some(h) = image {
        e.insert(ImageNode::new(h));
    }
    if let Some(layer) = live {
        e.insert((QaTag(id.clone()), layer));
        if n.enabled {
            e.insert(Hit::Node(id.clone()));
        }
    }
    // In Try combos the lit flask on the workbench sits directly behind
    // the digits. Keep the ink on a solid strip, on either layout.
    let pair = ctx.combo.is_some();
    col.spawn((
        Node {
            align_self: AlignSelf::Center,
            flex_shrink: 0.,
            padding: UiRect::horizontal(Val::Px(if pair { 8. } else { 0. })),
            ..default()
        },
        BackgroundColor(if pair { t.void } else { Color::NONE }),
    ))
    .with_children(|line| {
        line.spawn((
            Text::new(shot_result(n.value.as_deref(), ctx.compact(), narrow)),
            TextLayout::no_wrap(),
            t.body_font_px(if ctx.compact() { 11. } else { 14. }),
            bevy::text::LineHeight::Px(if ctx.compact() { 13. } else { 17. }),
            TextColor(t.brass_bright),
            Bind {
                id: id.clone(),
                part: Part::ShotResult { narrow },
            },
        ));
    });
}

/// Compact Spellcraft right pane (mobile spec §2.5 + SB-3):
/// Category filter pills (`All`, `Deliv`, `Trig`, `Mod`, `Ult`), scrollable rune card grid
/// (`≥ 44 px`), and a pinned tap-to-inspect bar along the bottom.
fn spawn_forge_right_compact(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let (card_height, card_gap) = touch_rune_pitch(ctx.usable_viewport().y);
    let filters: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| id.as_str().starts_with("filter.craft.category."))
        .collect();
    if !filters.is_empty() {
        // "Emitters" beside its sign needs 66 px with the frame. Where five of them don't fit, the sign stands above.
        let row_px = ctx.usable_viewport().x * TOUCH_LIBRARY_PERCENT / 100. - 2. * 5.;
        let above = (row_px - 4. * 3.) / 5. < 66.;
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(if above { 2.0 } else { 3.0 }),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            for (_, id, n) in filters {
                let kind = id.as_str().rsplit('.').next().unwrap_or("");
                let short = match kind {
                    "delivery" => "Emitters",
                    "trigger" => "Triggers",
                    "modifier" => "Mods",
                    "enhancement" => "Enhance",
                    _ => "All",
                };
                let is_ult = kind == "enhancement";
                let border = if n.selected {
                    t.brass_bright
                } else if is_ult {
                    t.brass
                } else {
                    t.ink_border
                };
                let mut e = row.spawn((
                    Node {
                        flex_grow: 1.0,
                        // Where room is short, "All" leaves some to "Emitters".
                        flex_basis: if above { Val::Auto } else { Val::Px(0.0) },
                        padding: UiRect::horizontal(Val::Px(1.0)),
                        min_width: Val::Px(44.0),
                        height: Val::Px(44.0),
                        flex_direction: if above {
                            FlexDirection::Column
                        } else {
                            FlexDirection::Row
                        },
                        column_gap: Val::Px(3.0),
                        row_gap: Val::Px(1.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: UiRect::all(Val::Px(if n.selected { 2.0 } else { 1.0 })),
                        ..default()
                    },
                    BackgroundColor(if n.selected {
                        t.ink_border
                    } else if is_ult {
                        t.slate_panel.mix(&t.brass, 0.12)
                    } else {
                        t.slate_panel
                    }),
                    BorderColor::all(border),
                    BaseBorder::all(border),
                ));
                e.insert((craft::trim(t, n, false), BackgroundColor(Color::NONE)));
                if let Some(layer) = live {
                    e.insert((QaTag((*id).clone()), layer));
                    if n.enabled {
                        e.insert(Hit::Node((*id).clone()));
                    }
                }
                e.with_children(|b| {
                    filter_icon(b, t, id);
                    b.spawn((
                        Text::new(short),
                        TextLayout::no_wrap(),
                        t.body_font_px(if row_px < 254. { 10.0 } else { 11.0 }),
                        TextColor(if n.selected || is_ult {
                            t.brass_bright
                        } else {
                            t.parchment
                        }),
                    ));
                });
            }
        });
    }

    // Three cards across. Each has room for two name lines and one detail line.
    let cards: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| id.as_str().starts_with("card.craft.rune."))
        .collect();
    // Where three don't fit, two take the whole row instead of leaving a third of it empty.
    let across = touch_rune_percent(ctx.usable_viewport().x);
    let price_room = touch_rune_grid(ctx.usable_viewport().x) * across / 100. - TOUCH_RUNE_PAD - 3.;
    let mut grid_e = rg.spawn((
        Node {
            width: Val::Percent(100.0),
            flex_grow: 1.0,
            flex_shrink: 1.0,
            min_height: Val::Px(0.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            align_content: AlignContent::FlexStart,
            column_gap: Val::Px(4.0),
            row_gap: Val::Px(card_gap),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        ScrollClip("forge.library"),
        ctx.scroll_pos("forge.library"),
    ));
    if let Some(layer) = live {
        grid_e.insert(layer);
    }
    grid_e.with_children(|grid| {
        for (_, id, n) in &cards {
            let is_apex = apex(n);
            let inspected = ctx.inspected_module == Some(*id);
            let border = if inspected {
                t.brass_bright
            } else if is_apex {
                if n.enabled {
                    t.brass_bright
                } else {
                    t.brass.with_alpha(0.45)
                }
            } else if !n.enabled {
                t.ink_border
            } else {
                t.brass.with_alpha(0.65)
            };
            let mut e = grid.spawn((
                Node {
                    width: Val::Percent(across),
                    min_width: Val::Px(48.0),
                    height: Val::Px(card_height),
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::FlexStart,
                    padding: UiRect::axes(Val::Px(TOUCH_RUNE_PAD), Val::Px(1.0)),
                    border: UiRect::all(Val::Px(1.)),
                    ..default()
                },
                BackgroundColor(if !n.enabled {
                    t.slate_bg
                } else if is_apex {
                    t.slate_panel.mix(&t.brass, 0.14)
                } else {
                    t.slate_panel
                }),
                BorderColor::all(border),
                BaseBorder::all(border),
            ));
            e.insert((craft::trim(t, n, inspected), BackgroundColor(Color::NONE)));
            if let Some(layer) = live {
                e.insert((QaTag((*id).clone()), layer));
                if n.enabled {
                    e.insert(Hit::Node((*id).clone()));
                } else {
                    e.insert(Hit::Blocker);
                }
            }
            if ctx.suggested.as_deref() == Some(id.as_str()) {
                e.with_children(|card| craft::corners(card, t.amber));
            }
            e.with_children(|b| {
                b.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(TOUCH_RUNE_GAP),
                    ..default()
                })
                .with_children(|hdr| {
                    rune_icon(hdr, t, n, TOUCH_RUNE_GLYPH);
                    hdr.spawn((
                        Text::new(touch_card_name(&n.label)),
                        TextLayout::no_wrap(),
                        t.body_font_px(TOUCH_RUNE_TITLE),
                        TextColor(if !n.enabled {
                            t.ash.with_alpha(0.55)
                        } else if is_apex {
                            t.brass_bright
                        } else {
                            t.parchment
                        }),
                    ));
                });
                b.spawn((
                    Text::new(touch_card_price(craft::details(n), price_room)),
                    TextLayout::no_wrap(),
                    t.body_font_px(TOUCH_RUNE_DETAIL),
                    TextColor(if n.enabled { craft::hue(t, n) } else { t.ash }),
                ));
            });
        }
    });

    // The current spell and any idle rune stay readable without a long press.
    let summary_id = ui::ids::READOUT_CRAFT_SPELL_STATS.id();
    let summary = snap.nodes.get(&summary_id);
    let inspect_text = summary.map_or("", |n| n.label.as_str());
    let pair = summary.and_then(ui::model::spell_pair_hint);
    let note_id = ui::ids::READOUT_CRAFT_WAIT_NOTE.id();
    let note = snap.nodes.get(&note_id);
    // With both pieces of advice, spend the padding and rule on a
    // fourth whole line. Neither the font nor the library shrinks.
    let (pitch, pad, rule) = if pair.is_some() && note.is_some() {
        (PHONE_SUMMARY_PX / 4., 0., 0.)
    } else {
        (PHONE_SUMMARY_LINE_PX, PHONE_SUMMARY_PAD_PX, 1.)
    };
    let line = bevy::text::LineHeight::Px(pitch);
    rg.spawn((
        Node {
            width: Val::Percent(100.0),
            min_height: Val::Px(26.0),
            // Clip the general advice and description before the damage and specific hints.
            max_height: Val::Px(PHONE_SUMMARY_PX),
            overflow: Overflow::clip(),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::FlexStart,
            padding: UiRect::axes(Val::Px(6.0), Val::Px(pad)),
            border: UiRect::top(Val::Px(rule)),
            ..default()
        },
        BackgroundColor(t.void.with_alpha(0.75)),
        BorderColor::all(t.ink_border),
    ))
    .with_children(|bar| {
        if let Some(node) = summary {
            bar.spawn(Node {
                column_gap: Val::Px(4.),
                flex_shrink: 0.,
                ..default()
            })
            .with_children(|row| {
                craft::signs(row, t, node, pitch);
                row.spawn((
                    Node {
                        flex_grow: 1.,
                        flex_basis: Val::Px(0.),
                        min_width: Val::Px(0.),
                        ..default()
                    },
                    Text::new(craft::spell_details(node, true)),
                    t.body_font_px(11.0),
                    line,
                    TextColor(t.cyan),
                    Bind {
                        id: summary_id.clone(),
                        part: Part::SpellDetails,
                    },
                ));
            });
        }
        if let Some(note) = note {
            let mut e = bar.spawn((
                Text::new(note.label.clone()),
                t.body_font_px(11.0),
                line,
                TextColor(t.brass_bright),
                Bind {
                    id: note_id.clone(),
                    part: Part::Label,
                },
                Node {
                    flex_shrink: 0.,
                    align_self: AlignSelf::FlexStart,
                    ..default()
                },
            ));
            if let Some(layer) = live {
                e.insert((QaTag(note_id), layer));
            }
        }
        if let Some(hint) = pair {
            bar.spawn((
                Text::new(hint),
                t.body_font_px(11.),
                line,
                TextColor(t.brass_bright),
                Node {
                    flex_shrink: 0.,
                    ..default()
                },
            ));
        }
        bar.spawn((
            Text::new(inspect_text),
            Bind {
                id: summary_id,
                part: Part::Label,
            },
            t.body_font_px(11.0),
            line,
            TextColor(t.ash),
            Node {
                flex_shrink: 0.,
                ..default()
            },
        ));
        if note.is_none() && pair.is_none() {
            bar.spawn((
                Text::new(craft::MIXING),
                t.body_font_px(11.0),
                line,
                TextColor(t.brass_bright),
                Node {
                    flex_shrink: 0.,
                    ..default()
                },
            ));
        }
        if live.is_some() {
            caption_notices(bar, t, snap);
        }
    });
}

/// CompactTouch bottom-left movement pad (mobile spec §3.2):
/// Top centered `Hover ▲` (`56×48`), bottom row `◀` (`52×52`) and `▶` (`52×52`), `6 px` gaps.
fn spawn_hud_touch_pad(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    local_color: Color,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let find = |wanted: &str| {
        items
            .iter()
            .find(|(_, id, _)| id.as_str() == wanted)
            .map(|(_, id, n)| (*id, *n))
    };
    let pad_btn = |parent: &mut ChildSpawnerCommands,
                   id: &QaId,
                   n: &UiNode,
                   w: f32,
                   h: f32,
                   icon: Handle<Image>,
                   icon_sz: Vec2,
                   caption: Option<&str>| {
        let active = n.selected && n.enabled;
        let alpha = if !n.enabled { 0.25 } else { 0.84 };
        let fill = if active {
            t.slate_panel.mix(&local_color, 0.24).with_alpha(0.92)
        } else {
            t.void.mix(&t.slate_bg, 0.4).with_alpha(alpha)
        };
        let border = if active {
            local_color
        } else if !n.enabled {
            t.ink_border.with_alpha(0.25)
        } else {
            t.ink_border
        };
        let tint = if active {
            t.brass_bright
        } else if !n.enabled {
            t.ash.with_alpha(0.25)
        } else {
            t.parchment
        };
        let mut e = parent.spawn((
            Node {
                width: Val::Px(w),
                height: Val::Px(h),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(2.0),
                border: UiRect::all(Val::Px(if active { 2.0 } else { 1.0 })),
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(border),
            BaseBorder::all(border),
        ));
        if let Some(layer) = live {
            e.insert((QaTag(id.clone()), layer));
            if n.enabled {
                e.insert(Hit::Node(id.clone()));
            }
        }
        e.with_children(|b| {
            b.spawn((
                Node {
                    width: Val::Px(icon_sz.x),
                    height: Val::Px(icon_sz.y),
                    flex_shrink: 0.0,
                    ..default()
                },
                ImageNode::new(icon).with_color(tint),
            ));
            if let Some(cap) = caption {
                b.spawn((Text::new(cap), t.body_font_px(11.0), TextColor(tint)));
            }
        });
    };

    if let Some((id, n)) = find("hold.hud.touch.hover") {
        pad_btn(
            rg,
            id,
            n,
            56.0,
            48.0,
            t.touch_up.clone(),
            Vec2::new(14.0, 11.0),
            Some("Hover"),
        );
    }
    rg.spawn(Node {
        flex_direction: FlexDirection::Row,
        column_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|row| {
        if let Some((id, n)) = find("hold.hud.touch.left") {
            pad_btn(
                row,
                id,
                n,
                52.0,
                52.0,
                t.touch_left.clone(),
                Vec2::new(14.0, 18.0),
                None,
            );
        }
        if let Some((id, n)) = find("hold.hud.touch.right") {
            pad_btn(
                row,
                id,
                n,
                52.0,
                52.0,
                t.touch_right.clone(),
                Vec2::new(14.0, 18.0),
                None,
            );
        }
    });
}

/// Keep the complete line in the accessible value. For narrow displays
/// give up the rune list first, then shorten the title before any result.
pub(super) fn fit_cast(entry: &ui::CastLogEntry, full: &str, room: f32) -> String {
    use casting::{clip, name_width};
    if entry.is_archived || name_width(full) <= room {
        return full.to_owned();
    }
    let time = ui::model::format_tick_mmss(entry.tick);
    let prefix = format!("{time} · ");
    let suffix = entry.result_suffix();
    let names = room - name_width(&prefix) - name_width(" · ");
    let free = names - name_width(&suffix);
    // In the replay sidebar a mixed hit can need a row of its own.
    let split = free < 54.;
    let budget = if split { names } else { free };
    // Each name gets half, and what the other doesn't need.
    let caster = clip(
        &entry.caster,
        (budget - name_width(&entry.spell_name)).max(budget / 2.),
    );
    let spell = clip(&entry.spell_name, budget - name_width(&caster));
    if split {
        format!(
            "{prefix}{caster} · {spell}\n{}",
            suffix.trim_start_matches(" — ")
        )
    } else {
        format!("{prefix}{caster} · {spell}{suffix}")
    }
}

/// Keep the count and payload visible. The dock tile already carries the title.
fn spell_caption(spell: &UiNode, short: Option<&str>, limit: usize) -> String {
    let name = strip_key_prefix(&spell.label);
    let Some(tip) = &spell.tooltip else {
        return truncate_chars(name, limit);
    };
    let effect = tip.summary.strip_prefix("Cast ").unwrap_or(&tip.summary);
    let width = effect.chars().count();
    if width > limit
        && let Some(short) = short
    {
        truncate_chars(short, limit)
    } else if effect.contains(name) || (width <= limit && width + name.chars().count() + 3 > limit)
    {
        // The name is already on the selected tile. Keep the last statistic
        // (for example a live cooldown reduction) intact if it fits alone.
        truncate_chars(effect, limit)
    } else {
        truncate_chars(&format!("{name} · {effect}"), limit)
    }
}

pub(super) fn caption_limit(layout: LayoutMode) -> usize {
    if layout == LayoutMode::CompactTouch {
        45
    } else {
        68
    }
}

/// Fit whole facts in the space left by Power. Let the layout engine
/// measure the actual font. A fact and its separator wrap as one unit,
/// and only the first row is visible.
fn phone_cast_line_children(line: &mut ChildSpawnerCommands, t: &Theme, stats: &str) {
    for (i, fact) in stats.split(" · ").enumerate() {
        line.spawn((
            Text::new(if i == 0 {
                fact.to_owned()
            } else {
                format!("· {fact}")
            }),
            TextLayout::no_wrap(),
            // Pixelify Sans loses the difference between 1 and 7 at
            // 10.5 px with smoothing off. Match the caption below.
            t.body_font_px(11.),
            TextColor(t.cyan),
            Node {
                flex_shrink: 0.,
                height: Val::Px(14.),
                ..default()
            },
        ));
    }
}

#[cfg(test)]
pub(super) fn phone_cast_line(row: &mut ChildSpawnerCommands, t: &Theme, stats: &str) {
    row.spawn(Node {
        align_self: AlignSelf::Stretch,
        height: Val::Px(14.),
        flex_shrink: 0.,
        flex_wrap: FlexWrap::Wrap,
        align_content: AlignContent::FlexStart,
        justify_content: JustifyContent::Center,
        column_gap: Val::Px(3.),
        row_gap: Val::Px(2.),
        overflow: Overflow::clip(),
        ..default()
    })
    .with_children(|line| phone_cast_line_children(line, t, stats));
}

pub(super) fn spell_plate(compact: bool) -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        min_height: Val::Px(if compact { 21. } else { 27. }),
        // Hover moved above the player, so only Power shares this row.
        max_width: Val::Percent(if compact { 100. } else { 64. }),
        padding: UiRect::axes(Val::Px(if compact { 5. } else { 8. }), Val::Px(3.)),
        overflow: Overflow::clip(),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn spell_caption_text(spell: &UiNode, short: Option<&str>, compact: bool, usable_x: f32) -> String {
    let layout = if compact {
        LayoutMode::CompactTouch
    } else {
        LayoutMode::Desktop
    };
    let mut caption = spell_caption(spell, short, caption_limit(layout));
    if compact {
        // The socket can show a shortened title. Keep the full one above
        // it, with the chain when it fits beside Power and the plate rim.
        let name = strip_key_prefix(&spell.label);
        let room = usable_x - 124. - 98. - 86. - 3. - 10.;
        if !caption.contains(name) || casting::name_width(&caption) > room {
            let effect = short.unwrap_or(&caption);
            let both = format!("{name} · {effect}");
            caption = if !effect.contains(name) && casting::name_width(&both) <= room {
                both
            } else {
                name.to_owned()
            };
        }
    }
    caption
}

/// The spell in hand, or Swift while its line is true: Swift stays selected after the turn.
pub(super) fn in_hand<'a>(
    snap: &'a UiSnapshot,
    hud: &ui::HudFacts,
) -> Option<(&'a QaId, &'a UiNode)> {
    (snap.nodes.iter()).find(|(id, n)| {
        let spell = id.as_str().starts_with("btn.hud.spell.");
        n.selected && (spell || (is_swift(id) && turn_goes_on(hud)))
    })
}

/// Nothing has ended the time to act: no cast, pass, clock or knockout. Whose turn it is has been asked
/// before ([`BuildCtx::my_turn`]).
fn turn_goes_on(hud: &ui::HudFacts) -> bool {
    let down = |w: &ui::HudArtificer| {
        let mine = if hud.live.is_some() {
            w.is_local
        } else {
            w.is_active
        };
        mine && w.hp == 0
    };
    match hud.phase {
        Some(sim::TurnPhase::Sandbox) => true,
        Some(sim::TurnPhase::Action) => !hud.artificers.iter().any(down),
        _ => false,
    }
}

fn is_swift(id: &QaId) -> bool {
    id.as_str() == "btn.hud.utility"
}

/// "Still your turn" is for a turn, which Practice and a Live Trial don't have, and for a Swift spell that
/// is ready or was just used. One that still cools down from an earlier turn can't be cast.
fn keeps_turn(hud: &ui::HudFacts) -> bool {
    hud.live.is_none()
        && hud.phase == Some(sim::TurnPhase::Action)
        && (hud.swift_used || hud.swift_cooldown == 0)
}

/// What nobody told a new player: a Swift spell leaves the turn to them, and Gust Wave pushes.
fn swift_caption(spell: &UiNode, turns: bool, compact: bool, usable_x: f32) -> String {
    let name = strip_key_prefix(&spell.label);
    let mut parts = Vec::new();
    if name == "Gust Wave" {
        parts.push("Push");
    }
    if turns {
        parts.push("still your turn");
    }
    let what = parts.join(" · ");
    let whole = if what.is_empty() {
        name.to_owned()
    } else {
        format!("{name} · {what}")
    };
    let room = usable_x - 124. - 98. - 3. - 10.;
    if compact && casting::name_width(&whole) > room && !what.is_empty() {
        // Its name stands on the button.
        what
    } else {
        whole
    }
}

fn spawn_spell_caption(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    selected: Option<(&QaId, &UiNode)>,
    power_gauge: Option<Entity>,
    live: bool,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let usable_x = ctx.usable_viewport().x;
    let shown = selected.is_some();
    let caption = selected.map_or_else(String::new, |(id, spell)| {
        if is_swift(id) {
            swift_caption(spell, keeps_turn(ctx.hud), compact, usable_x)
        } else {
            spell_caption_text(spell, ctx.short_cast.as_deref(), compact, usable_x)
        }
    });
    let stats_opt = selected.and(ctx.cast_stats.as_deref());
    let mut plate_node = spell_plate(compact);
    plate_node.display = if shown { Display::Flex } else { Display::None };
    let mut plate = rg.spawn((
        plate_node,
        t.metal.plate(Finish::Inset),
        if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
    ));
    if compact {
        plate.insert(super::roster::OverArena::default());
    }
    let caption_plate = plate.id();
    let mut stats_container = Entity::PLACEHOLDER;
    let mut caption_text = Entity::PLACEHOLDER;
    plate.with_children(|row| {
        let show_stats = stats_opt.is_some();
        if compact {
            let mut line_cmd = row.spawn((
                Node {
                    align_self: AlignSelf::Stretch,
                    height: Val::Px(14.),
                    flex_shrink: 0.,
                    flex_wrap: FlexWrap::Wrap,
                    align_content: AlignContent::FlexStart,
                    justify_content: JustifyContent::Center,
                    column_gap: Val::Px(3.),
                    row_gap: Val::Px(2.),
                    overflow: Overflow::clip(),
                    display: if show_stats {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    ..default()
                },
                if show_stats {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ));
            stats_container = line_cmd.id();
            if let Some(stats) = stats_opt {
                line_cmd.with_children(|line| phone_cast_line_children(line, t, stats));
            }
        } else {
            stats_container = row
                .spawn((
                    Node {
                        display: if show_stats {
                            Display::Flex
                        } else {
                            Display::None
                        },
                        ..default()
                    },
                    Text::new(stats_opt.unwrap_or("")),
                    TextLayout::no_wrap(),
                    t.body_font_px(12.),
                    TextColor(t.cyan),
                    if show_stats {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                ))
                .id();
        }
        caption_text = row
            .spawn((
                Text::new(caption),
                TextLayout::no_wrap(),
                t.body_font_px(if compact { 11.0 } else { 13.0 }),
                TextColor(if selected.is_some_and(|(_, spell)| ultimate(spell)) {
                    t.brass_bright
                } else {
                    t.parchment
                }),
            ))
            .id();
    });
    if live {
        plate.insert(casting::HudSelectionBar {
            compact,
            usable_x,
            power_gauge,
            caption_plate,
            stats_container,
            caption_text,
            last_selected: selected.map(|(id, _)| id.clone()),
            last_keeps: keeps_turn(ctx.hud),
            last_stats: stats_opt.map(str::to_owned),
        });
    }
}

/// One side of the border round "Tap again". Together they run out with the time for the second tap,
/// clockwise from the top left corner.
#[derive(Component)]
pub(super) struct PassEdge(pub(super) usize);

impl PassEdge {
    /// Where each side begins on the way round, and its part of it, for a button about twice as wide as high.
    const SIDES: [(f32, f32); 4] = [(0., 0.32), (0.32, 0.18), (0.5, 0.32), (0.82, 0.18)];
    const THICK: f32 = 3.;

    /// How much of a side is still there, from 0 to 1.
    fn rest(side: usize, left: f32) -> f32 {
        let (start, part) = Self::SIDES[side];
        ((start + part - (1. - left)) / part).clamp(0., 1.)
    }

    fn node(side: usize, left: f32) -> Node {
        let long = Val::Percent(Self::rest(side, left) * 100.);
        let (zero, thick) = (Val::Px(0.), Val::Px(Self::THICK));
        let node = Node {
            position_type: PositionType::Absolute,
            ..default()
        };
        // Each side goes away from the corner where the way round reaches it first.
        match side {
            0 => Node {
                top: zero,
                right: zero,
                width: long,
                height: thick,
                ..node
            },
            1 => Node {
                right: zero,
                bottom: zero,
                width: thick,
                height: long,
                ..node
            },
            2 => Node {
                bottom: zero,
                left: zero,
                width: long,
                height: thick,
                ..node
            },
            _ => Node {
                left: zero,
                top: zero,
                width: thick,
                height: long,
                ..node
            },
        }
    }
}

/// Only while the button waits for its second tap are there sides to shorten.
pub(super) fn run_out_pass(mut sides: Query<(&PassEdge, &mut Node)>) {
    if sides.is_empty() {
        return;
    }
    let left = super::core::with(|c| c.shell.model.pass_left());
    for (side, mut node) in &mut sides {
        let next = PassEdge::node(side.0, left);
        if *node != next {
            *node = next;
        }
    }
}

/// CompactTouch bottom-right `Pass` (`84×44`, 2-tap confirm) + `Swift` (`84×50`) cluster (§3.6).
/// Both are narrower where the spells need the room ([`casting::PhoneBar`]).
fn spawn_hud_actions_compact(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    local_color: Color,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let bar = casting::PhoneBar::plan(ctx.usable_viewport().x);
    let find = |wanted: &str| {
        items
            .iter()
            .find(|(_, id, _)| id.as_str() == wanted)
            .map(|(_, id, n)| (*id, *n))
    };
    if let Some((id, n)) = find("btn.hud.touch.pass") {
        let armed = n.selected && n.enabled;
        let alpha = if n.enabled { 0.88 } else { 0.30 };
        let fill = t
            .metal
            // Plain when armed, too: the border that runs out has to stand out.
            .plate(if n.enabled {
                Finish::Card
            } else {
                Finish::Cooling
            })
            .with_color(Color::WHITE.with_alpha(alpha));
        let border = if n.enabled {
            t.ink_border
        } else {
            t.ink_border.with_alpha(0.35)
        };
        let mut e = rg.spawn((
            Node {
                width: Val::Px(bar.action),
                height: Val::Px(44.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                // The running border of `PassEdge` takes this place while it waits for the second tap.
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            fill,
            BorderColor::all(border),
            BaseBorder::all(border),
        ));
        if let Some(layer) = live {
            e.insert((QaTag(id.clone()), layer));
            if n.enabled {
                e.insert(Hit::Node(id.clone()));
            } else {
                e.insert(Hit::Blocker);
            }
        }
        e.with_children(|b| {
            if armed {
                for (side, _) in PassEdge::SIDES.iter().enumerate() {
                    b.spawn((
                        PassEdge(side),
                        PassEdge::node(side, 1.),
                        BackgroundColor(t.amber),
                    ));
                }
            }
            b.spawn((
                Text::new(n.label.clone()),
                // "Tap again" on the narrow button of a small phone.
                t.body_font_px(if armed { 11.5 } else { 13.0 }),
                TextColor(if armed {
                    t.amber
                } else if n.enabled {
                    t.parchment
                } else {
                    t.ash.with_alpha(0.45)
                }),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
        });
    }

    if let Some((id, n)) = find("btn.hud.utility") {
        let ready = n.enabled;
        let selected = ready && n.selected;
        let alpha = if ready { 0.92 } else { 0.45 };
        let border = if selected {
            t.brass_bright
        } else if ready {
            local_color
        } else {
            t.ink_border
        };
        let fill = t
            .metal
            .plate(if selected {
                Finish::ApexSelected
            } else if ready {
                Finish::Ready
            } else {
                Finish::Cooling
            })
            .with_color(Color::WHITE.with_alpha(alpha));
        let mut e = rg.spawn((
            Node {
                width: Val::Px(bar.action),
                height: Val::Px(50.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::axes(Val::Px(bar.action_padding()), Val::Px(2.0)),
                border: UiRect::all(Val::Px(if ready { 2.0 } else { 1.0 })),
                ..default()
            },
            fill,
            BorderColor::all(border),
            BaseBorder::all(border),
        ));
        if let Some(layer) = live {
            e.insert((QaTag(id.clone()), layer, Hit::Node(id.clone())));
        }
        let short = match strip_key_prefix(&n.label) {
            "Vine Grapple" => "Grapple",
            "Cleanse Splash" => "Cleanse",
            other => other,
        };
        let show_used = ctx.waits.swift_used;
        let show_cd = !show_used && ctx.waits.swift > 0;
        let wait_text = if show_cd {
            casting::short_wait(ctx.waits.swift, ctx.waits.live)
        } else {
            String::new()
        };
        let mut swift_icon_e = Entity::PLACEHOLDER;
        let mut name_text_e = Entity::PLACEHOLDER;
        let mut used_text_e = Entity::PLACEHOLDER;
        let mut cd_row_e = Entity::PLACEHOLDER;
        let mut cd_icon_e = Entity::PLACEHOLDER;
        let mut cd_text_e = Entity::PLACEHOLDER;
        e.with_children(|b| {
            swift_icon_e = b
                .spawn((
                    Node {
                        width: Val::Px(17.),
                        height: Val::Px(13.),
                        display: if ready { Display::Flex } else { Display::None },
                        ..default()
                    },
                    ImageNode::new(t.swift.clone()).with_color(t.cyan),
                    if ready {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                ))
                .id();
            name_text_e = b
                .spawn((
                    Text::new(short),
                    TextLayout::no_wrap(),
                    t.body_font_px(bar.swift_px(short)),
                    TextColor(if ready {
                        t.parchment
                    } else {
                        t.ash.with_alpha(0.6)
                    }),
                ))
                .id();
            used_text_e = b
                .spawn((
                    Node {
                        display: if show_used {
                            Display::Flex
                        } else {
                            Display::None
                        },
                        ..default()
                    },
                    Text::new("USED"),
                    t.body_font_px(11.),
                    TextColor(t.amber.with_alpha(alpha)),
                    if show_used {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                ))
                .id();
            let mut row_cmd = b.spawn((
                Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(2.),
                    display: if show_cd {
                        Display::Flex
                    } else {
                        Display::None
                    },
                    ..default()
                },
                if show_cd {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ));
            cd_row_e = row_cmd.id();
            row_cmd.with_children(|row| {
                let (ci, ct) = casting::countdown_ids(row, t, &wait_text, 11., alpha, true);
                cd_icon_e = ci;
                cd_text_e = ct;
            });
        });
        if live.is_some() {
            e.insert(HudCompactSwift {
                id: id.clone(),
                local_color,
                swift_icon: swift_icon_e,
                name_text: name_text_e,
                used_text: used_text_e,
                cd_row: cd_row_e,
                cd_icon: cd_icon_e,
                cd_text: cd_text_e,
            });
        }
    }
}

/// Used by the default phone framing to keep the reservoir tappable.
pub(crate) const PRACTICE_TOOLS_WIDTH: f32 = 184.0;

/// CompactTouch Trial Lab sandbox bar: fits above bottom-right `Pass`/`Swift` with zero overlap.
fn spawn_hud_sandbox_compact(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let find = |wanted: &str| {
        items
            .iter()
            .find(|(_, id, _)| id.as_str() == wanted)
            .map(|(_, id, n)| (*id, *n))
    };
    if let Some((id, n)) = find("hud.sandbox.toolbar") {
        widget(rg, ctx, id, n, live);
    }
    let rows: [&[&str]; 2] = [
        &["btn.sandbox.spawn_dummy", "toggle.sandbox.walk_dummies"],
        &[
            "toggle.sandbox.no_cooldowns",
            "btn.sandbox.reset",
            "btn.sandbox.craft",
        ],
    ];
    for tools in rows {
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|row| {
            for &wanted in tools {
                if let Some((id, n)) = find(wanted) {
                    row.spawn(Node {
                        // Leave room for the checkbox in the row of three.
                        flex_grow: if wanted == "toggle.sandbox.no_cooldowns" {
                            1.35
                        } else {
                            1.0
                        },
                        flex_basis: Val::Px(0.0),
                        ..default()
                    })
                    .with_children(|cell| widget(cell, ctx, id, n, live));
                }
            }
        });
    }
    if let Some((id, n)) = find("select.sandbox.paint_mat") {
        widget(rg, ctx, id, n, live);
    }
}

/// Lobby bottom action bar (U2 §2):
/// Left: subtle secondary editors (`Edit Spellbook`, `Edit Artificer`).
/// Right (`margin-left: auto`): prominent `Ready` toggle → hero brass `Start Match` → muted `Leave`.
fn spawn_lobby_bottom(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let left_ids = ["btn.lobby.open_craft", "btn.lobby.open_wardrobe"];
    let right_ids = [
        "btn.lobby.toggle_ready",
        "btn.lobby.start_match",
        "btn.lobby.leave",
    ];
    let find = |wanted: &str| {
        items
            .iter()
            .find(|(_, id, _)| id.as_str() == wanted)
            .map(|(_, id, n)| (*id, *n))
    };

    rg.spawn(Node {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(8.0),
        ..default()
    })
    .with_children(|left| {
        for wanted in left_ids {
            if let Some((id, n)) = find(wanted) {
                widget(left, ctx, id, n, live);
            }
        }
    });

    rg.spawn(Node {
        margin: UiRect::left(Val::Auto),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(10.0),
        ..default()
    })
    .with_children(|right| {
        for wanted in right_ids {
            if let Some((id, n)) = find(wanted) {
                widget(right, ctx, id, n, live);
            }
        }
    });
}

fn spawn_pill_divider(p: &mut ChildSpawnerCommands, t: &Theme) {
    p.spawn((
        Node {
            width: Val::Px(1.0),
            height: Val::Px(14.0),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(t.ash.with_alpha(0.35)),
    ));
}

/// Beside a phone's top bar: the player list, then Feedback and Pause. A viewer has no Pause.
const TOP_PILL_LEFT: f32 = 160.;
const TOP_PILL_RIGHT: f32 = 156.;
const TOP_PILL_RIGHT_WATCHING: f32 = 88.;
const TOP_PILL_TIGHT_GAP: f32 = 4.;
const TOP_PILL_TIGHT_PADDING: f32 = 6.;

/// What stands on the one line of a match's top bar on a phone.
struct TopPillFit {
    /// How many of the clock, the wind and the lives fit beside the first text. They give way from the back: the
    /// player list shows the lives too.
    parts: usize,
    /// Size of the first text.
    first_px: f32,
    /// Fitted turn text. Live progress still refreshes in place.
    turn: Option<String>,
}

fn storm_clock(snap: &UiSnapshot) -> bool {
    snap.nodes
        .get(&ui::ids::HUD_TIMER_TURN.id())
        .is_some_and(|n| n.label == "Storm timer")
}

/// `None` where the bar isn't fitted: on a desktop and in practice. The fit belongs to the structure key,
/// because most of these texts change without a rebuild. Digits count as a 0, the widest in this font, so that a
/// running number doesn't make a part come and go.
fn top_pill_fit(
    snap: &UiSnapshot,
    hud: &ui::HudFacts,
    usable_width: f32,
    match_over: bool,
    sudden_death: bool,
) -> Option<TopPillFit> {
    let phase = snap
        .nodes
        .get(&ui::ids::HUD_PHASE.id())
        .and_then(|n| n.value.as_deref());
    if snap.layout != LayoutMode::CompactTouch || (hud.live.is_none() && phase == Some("sandbox")) {
        return None;
    }
    // Layout rounds each text up to a whole pixel.
    let wide = |text: &str, px: f32| {
        let widest: String = (text.chars())
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        (casting::name_width(&widest) * px / 11.).ceil()
    };
    let text = |id: ui::ids::FixedId| {
        let id = id.id();
        snap.nodes.get(&id).map(|n| value_text(&id, n))
    };
    let watching = snap.nodes.contains_key(&ui::ids::BTN_HUD_LEAVE.id());
    let retreat = !hud.catching_up && phase == Some("retreat");
    let local = snap
        .nodes
        .get(&ui::ids::HUD_BANNER_TURN.id())
        .is_some_and(|n| n.selected);
    let border = if hud.catching_up {
        1.5
    } else if hud.full_tide || (hud.live.is_none() && local) || retreat {
        2.
    } else {
        1.
    };
    let right = if watching {
        TOP_PILL_RIGHT_WATCHING
    } else {
        TOP_PILL_RIGHT
    };
    let mut left = usable_width - TOP_PILL_LEFT - right - 2. * (border + TOP_PILL_TIGHT_PADDING);
    let gap = TOP_PILL_TIGHT_GAP;
    let divider = gap + 1. + gap;
    let timer = text(ui::ids::HUD_TIMER_TURN)
        .filter(|clock| !hud.catching_up && (!match_over || clock == "∞"))
        .map_or(0., |clock| gap + wide("·", 12.) + gap + wide(&clock, 12.));
    let banner = text(ui::ids::HUD_BANNER_TURN).unwrap_or_default();
    let (turn, first_px, clock) = if let Some(live) = hud.live {
        let (first, px) = if live.catch_up_percent.is_some() {
            ("Catching up 100%".to_owned(), 14.)
        } else {
            (banner, 12.)
        };
        let first_px = if wide(&first, px) <= left { px } else { 11. };
        left -= wide(&first, first_px);
        (None, first_px, timer)
    } else {
        let phase_text = text(ui::ids::HUD_PHASE).unwrap_or_default();
        let clock = if retreat {
            text(ui::ids::HUD_BAR_RETREAT).map_or(0., |s| gap + wide(&s, 12.))
        } else if !hud.catching_up && plays_out(phase, match_over) {
            2. * gap + wide("·", 11.) + wide(&phase_text, 11.)
        } else {
            timer
        };
        if sudden_death {
            left -= gap
                + wide(
                    if storm_clock(snap) {
                        "· STORM"
                    } else if hud.full_tide {
                        "· FINAL TIDE"
                    } else {
                        "· LAVA"
                    },
                    11.,
                );
        }
        let first = if retreat && !watching {
            phase_text
        } else {
            banner
        };
        let (label, px, used) =
            turn_line::fit(first, local || (retreat && !watching), left - clock);
        left -= used;
        (Some(label), px, clock)
    };
    let wind = text(ui::ids::HUD_WIND_VANE).map_or(0., |wind| {
        let arrow = if hud.wind_pct == 0 { 0. } else { 11. + 3. };
        divider + arrow + wide(&wind, 12.)
    });
    let lives = text(ui::ids::HUD_ROUND_COUNTER).map_or(0., |lives| divider + wide(&lives, 12.));
    let parts = [clock, wind, lives]
        .iter()
        .take_while(|&need| {
            left -= need;
            left >= 0.
        })
        .count();
    Some(TopPillFit {
        parts,
        first_px,
        turn,
    })
}

/// Match HUD single top-center turn pill (U2 §3):
/// Normal: `YOUR TURN · 18s | Rd 2 | ← 0.4` (or `· Calm`).
/// Retreat: amber border & tint, `Retreat! 2.4s | Rd 2 | ← 0.4` + slim 3 px amber countdown bar.
fn spawn_hud_top_pill(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    snap: &UiSnapshot,
    local_turn: bool,
    local_color: Color,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let find = |wanted: &str| {
        items
            .iter()
            .find(|(_, id, _)| id.as_str() == wanted)
            .map(|(_, id, n)| (*id, *n))
    };
    let phase_raw = snap
        .nodes
        .get(&ui::ids::HUD_PHASE.id())
        .and_then(|n| n.value.as_deref());
    let is_catching_up = ctx.hud.catching_up;
    let is_retreat = !is_catching_up && phase_raw == Some("retreat");
    let resolves = !is_catching_up && plays_out(phase_raw, ctx.match_over);
    let is_sandbox = phase_raw == Some("sandbox");
    // Live Trial shares the continuous simulation phase with practice.
    // Only Live Trial has a Sudden Death clock in that phase.
    let has_clock = !is_sandbox || ctx.hud.live.is_some();

    let (border_px, border_col, bg_col) = if is_catching_up {
        (1.5, t.cyan, t.slate_bg.mix(&t.cyan, 0.14).with_alpha(0.94))
    } else if ctx.hud.full_tide {
        (2., t.amber, Color::srgba_u8(69, 22, 14, 246))
    } else if is_retreat {
        (
            2.0,
            t.amber,
            t.slate_bg.mix(&t.amber, 0.16).with_alpha(0.94),
        )
    } else if local_turn {
        (
            2.0,
            local_color,
            t.slate_bg.mix(&local_color, 0.14).with_alpha(0.94),
        )
    } else {
        (1.0, t.ink_border, t.slate_bg.with_alpha(0.90))
    };

    let compact = ctx.compact();
    // Mode, countdown, lives and wind of a Live Trial share one line between the player list and
    // Feedback, also on the smallest phone.
    let fit = top_pill_fit(
        snap,
        ctx.hud,
        ctx.usable_viewport().x,
        ctx.match_over,
        ctx.sudden_death,
    );
    let tight = fit.is_some();
    let shown = fit.as_ref().map_or(3, |f| f.parts);
    let fitted = fit
        .as_ref()
        .and_then(|f| f.turn.as_deref().map(|s| (s, f.first_px)));
    let hdr_font = if compact {
        t.header_font_px(20.0)
    } else {
        t.header_font(24.0)
    };
    let body_font = if compact {
        t.body_font_px(12.0)
    } else {
        t.body_font(1.0)
    };
    let small_font = if compact {
        t.body_font_px(11.0)
    } else {
        t.body_font(0.75)
    };

    rg.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            border: UiRect::all(Val::Px(border_px)),
            ..default()
        },
        BackgroundColor(bg_col),
        BorderColor::all(border_col),
    ))
    .with_children(|pill| {
        pill.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(match (compact, tight) {
                (true, true) => TOP_PILL_TIGHT_GAP,
                (true, _) => 6.0,
                _ => 10.0,
            }),
            padding: if compact {
                UiRect::axes(
                    Val::Px(if tight { TOP_PILL_TIGHT_PADDING } else { 10.0 }),
                    Val::Px(3.0),
                )
            } else {
                UiRect::axes(Val::Px(14.0), Val::Px(5.0))
            },
            ..default()
        })
        .with_children(|row| {
            if is_retreat {
                let watching = snap.nodes.contains_key(&ui::ids::BTN_HUD_LEAVE.id());
                let heading = if watching {
                    "hud.banner.turn"
                } else {
                    "hud.phase"
                };
                if let Some((phase_id, phase_node)) = find(heading) {
                    let mut e = row.spawn(Node::default());
                    if let Some(layer) = live {
                        e.insert((QaTag(phase_id.clone()), layer));
                    }
                    e.with_children(|c| {
                        let (text, font) = if let Some((label, px)) = fitted {
                            (
                                label.to_owned(),
                                if watching {
                                    t.body_font_px(px)
                                } else {
                                    t.header_font_px(px)
                                },
                            )
                        } else {
                            (
                                value_text(phase_id, phase_node),
                                if watching {
                                    body_font.clone()
                                } else {
                                    hdr_font.clone()
                                },
                            )
                        };
                        let mut label = c.spawn((
                            Text::new(text),
                            font,
                            TextColor(t.amber),
                            TextShadow {
                                offset: Vec2::splat(2.0),
                                color: t.void,
                            },
                        ));
                        if fitted.is_none() {
                            label.insert(Bind {
                                id: phase_id.clone(),
                                part: Part::Value,
                            });
                        }
                    });
                }
                if let Some((ret_id, ret_node)) = find("hud.bar.retreat") {
                    let mut e = row.spawn(Node::default());
                    if let Some(layer) = live {
                        e.insert((QaTag(ret_id.clone()), layer));
                    }
                    e.with_children(|c| {
                        c.spawn((
                            Text::new(value_text(ret_id, ret_node)),
                            body_font.clone(),
                            TextColor(t.amber),
                            Bind {
                                id: ret_id.clone(),
                                part: Part::Value,
                            },
                        ));
                    });
                }
            } else {
                if let Some((banner_id, banner_node)) = find("hud.banner.turn") {
                    let mut e = row.spawn(Node::default());
                    if let Some(layer) = live {
                        e.insert((QaTag(banner_id.clone()), layer));
                    }
                    e.with_children(|c| {
                        // A fitted label is part of the structure key. A value binding
                        // would replace it with the full name on the next timer update.
                        if let Some((label, px)) = fitted {
                            let font = if local_turn {
                                t.header_font_px(px)
                            } else {
                                t.body_font_px(px)
                            };
                            let color = if local_turn {
                                local_color
                            } else if is_catching_up {
                                t.cyan
                            } else {
                                t.ash
                            };
                            let mut e = c.spawn((Text::new(label), font, TextColor(color)));
                            if local_turn {
                                e.insert(TextShadow {
                                    offset: Vec2::splat(2.),
                                    color: t.void,
                                });
                            }
                        } else if local_turn {
                            c.spawn((
                                Text::new(value_text(banner_id, banner_node)),
                                // Keep the distinguishing number at the end of a long
                                // hot-seat name alongside the clock on narrow phones.
                                if compact
                                    && banner_node
                                        .value
                                        .as_deref()
                                        .is_some_and(|v| v.chars().count() > 16)
                                {
                                    t.header_font_px(16.0)
                                } else {
                                    hdr_font.clone()
                                },
                                TextColor(local_color),
                                TextShadow {
                                    offset: Vec2::splat(2.0),
                                    color: t.void,
                                },
                                Bind {
                                    id: banner_id.clone(),
                                    part: Part::Value,
                                },
                            ));
                        } else if is_sandbox {
                            let counts =
                                (ctx.hud.live).is_some_and(|l| l.catch_up_percent.is_some());
                            c.spawn((
                                Text::new(value_text(banner_id, banner_node)),
                                // The heading's old figures are too hard to read in a number that
                                // runs: "3%" looked like "y%".
                                if let Some(fit) = &fit {
                                    t.body_font_px(fit.first_px)
                                } else if counts {
                                    t.body_font_px(if compact { 14.0 } else { 18.0 })
                                } else {
                                    hdr_font.clone()
                                },
                                TextColor(t.brass_bright),
                                Bind {
                                    id: banner_id.clone(),
                                    part: Part::Value,
                                },
                            ));
                        } else if is_catching_up {
                            c.spawn((
                                Text::new(value_text(banner_id, banner_node)),
                                body_font.clone(),
                                TextColor(t.cyan),
                                Bind {
                                    id: banner_id.clone(),
                                    part: Part::Value,
                                },
                            ));
                        } else {
                            c.spawn((
                                Text::new(value_text(banner_id, banner_node)),
                                body_font.clone(),
                                TextColor(t.ash),
                                Bind {
                                    id: banner_id.clone(),
                                    part: Part::Value,
                                },
                            ));
                        }
                    });
                }
                if resolves {
                    if let Some((phase_id, phase_node)) = find("hud.phase") {
                        row.spawn((Text::new("·"), small_font.clone(), TextColor(t.ash)));
                        let mut e = row.spawn(Node::default());
                        if let Some(layer) = live {
                            e.insert((QaTag(phase_id.clone()), layer));
                        }
                        e.with_children(|c| {
                            c.spawn((
                                Text::new(value_text(phase_id, phase_node)),
                                small_font.clone(),
                                TextColor(t.ash),
                                Bind {
                                    id: phase_id.clone(),
                                    part: Part::Value,
                                },
                            ));
                        });
                    }
                } else if has_clock
                    && !is_catching_up
                    && let Some((timer_id, timer_node)) = find("hud.timer.turn")
                {
                    let timer_raw = timer_node.value.as_deref().unwrap_or("");
                    let hide_timer = ctx.match_over && timer_raw != "∞";
                    if !hide_timer && shown > 0 {
                        let timer_low = hud_timer_low(ctx.hud, ctx.match_over) && timer_raw != "∞";
                        row.spawn((
                            Text::new("·"),
                            body_font.clone(),
                            TextColor(t.ash.with_alpha(0.6)),
                        ));
                        let mut e = row.spawn(Node::default());
                        if let Some(layer) = live {
                            e.insert((QaTag(timer_id.clone()), layer));
                        }
                        e.with_children(|c| {
                            c.spawn((
                                Text::new(value_text(timer_id, timer_node)),
                                body_font.clone(),
                                TextColor(if timer_low {
                                    t.crimson
                                } else if ctx.hud.full_tide {
                                    t.amber
                                } else {
                                    t.parchment
                                }),
                                Bind {
                                    id: timer_id.clone(),
                                    part: Part::Value,
                                },
                            ));
                        });
                    }
                }
            }

            if let Some((rd_id, rd_node)) = find("hud.round.counter")
                && shown > 2
            {
                spawn_pill_divider(row, t);
                let mut e = row.spawn(Node::default());
                if let Some(layer) = live {
                    e.insert((QaTag(rd_id.clone()), layer));
                }
                e.with_children(|c| {
                    c.spawn((
                        Text::new(value_text(rd_id, rd_node)),
                        body_font.clone(),
                        TextColor(if ctx.sudden_death && !is_sandbox {
                            t.amber
                        } else {
                            t.parchment
                        }),
                        Bind {
                            id: rd_id.clone(),
                            part: Part::Value,
                        },
                    ));
                });
            }
            if ctx.sudden_death && !is_sandbox {
                row.spawn((
                    Text::new(if storm_clock(snap) {
                        "· STORM"
                    } else if ctx.hud.full_tide {
                        "· FINAL TIDE"
                    } else if compact {
                        "· LAVA"
                    } else {
                        "· LAVA TIDE"
                    }),
                    small_font.clone(),
                    TextColor(t.crimson),
                ));
            }

            if let Some((wind_id, wind_node)) = find("hud.wind.vane")
                && shown > 1
            {
                spawn_pill_divider(row, t);
                let (sign, mag_text) = compact_wind(wind_node.value.as_deref().unwrap_or(""));
                let mut e = row.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(if compact { 3.0 } else { 5.0 }),
                    ..default()
                });
                if let Some(layer) = live {
                    e.insert((QaTag(wind_id.clone()), layer));
                }
                e.with_children(|c| {
                    if sign < 0 {
                        c.spawn((
                            Node {
                                width: Val::Px(if compact { 11.0 } else { 14.0 }),
                                height: Val::Px(if compact { 8.0 } else { 10.0 }),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            ImageNode::new(t.wind_left.clone()).with_color(t.brass),
                        ));
                    } else if sign > 0 {
                        c.spawn((
                            Node {
                                width: Val::Px(if compact { 11.0 } else { 14.0 }),
                                height: Val::Px(if compact { 8.0 } else { 10.0 }),
                                flex_shrink: 0.0,
                                ..default()
                            },
                            ImageNode::new(t.wind_right.clone()).with_color(t.brass),
                        ));
                    }
                    c.spawn((
                        Text::new(mag_text),
                        body_font.clone(),
                        TextColor(if sign == 0 { t.ash } else { t.parchment }),
                        Bind {
                            id: wind_id.clone(),
                            part: Part::Value,
                        },
                    ));
                });
            }
        });

        // Slim 3 px amber countdown bar along the bottom edge of the top pill during Retreat.
        if is_retreat {
            let frac = (ctx.hud.ticks_left.unwrap_or(0) as f32 / ctx.retreat_ticks.max(1) as f32)
                .clamp(0.0, 1.0);
            pill.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(3.0),
                    ..default()
                },
                BackgroundColor(t.void.with_alpha(0.75)),
            ))
            .with_children(|bar| {
                bar.spawn((
                    Node {
                        width: Val::Percent(frac * 100.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(t.amber),
                    Bind {
                        id: ui::ids::HUD_BAR_RETREAT.id(),
                        part: Part::RetreatFill,
                    },
                ));
            });
        }
    });
}

/// Top-right Match HUD corner (U2 §3): subtle `10 px` ash transport readout (hidden visually in
/// `Local` while kept in `UiSnapshot`), optional `Lab` button, inline `Feedback` pill, and `Pause`.
fn spawn_hud_pause(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let mut pause_item: Option<(&QaId, &UiNode)> = None;
    for (_, id, n) in items {
        if id.as_str() == "btn.hud.pause" {
            pause_item = Some((*id, *n));
            continue;
        }
        if id.as_str() == "hud.net.transport" {
            if n.value.as_deref() == Some("Local") {
                continue;
            }
            // A phone's top row has no room for it beside the clock, lives and wind, so it hangs
            // below the buttons and wraps. Practice has its tools there, and no clock.
            let below = ctx.compact()
                && !snap
                    .nodes
                    .contains_key(&ui::ids::BTN_PRACTICE_RETURN_LAB.id());
            let mut node = Node {
                padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                ..default()
            };
            if below {
                node.position_type = PositionType::Absolute;
                node.top = Val::Percent(100.0);
                node.right = Val::Px(0.0);
                node.margin.top = Val::Px(4.0);
                node.max_width = Val::Px(150.0);
            }
            let mut e = rg.spawn((node, BackgroundColor(t.slate_bg.with_alpha(0.72))));
            if below {
                // Positioned absolutely below Pause, outside the region's measured height.
                e.insert(super::notices::Region("network"));
            }
            if let Some(layer) = live {
                e.insert((QaTag((*id).clone()), layer));
            }
            e.with_children(|c| {
                c.spawn((
                    Text::new(value_text(id, n)),
                    TextLayout::justify(if below { Justify::Right } else { Justify::Left }),
                    t.body_font_px(10.0),
                    TextColor(t.ash),
                    Bind {
                        id: (*id).clone(),
                        part: Part::Value,
                    },
                ));
            });
            continue;
        }
        widget(rg, ctx, id, n, live);
    }
    if live.is_some() {
        hideout::inline_feedback_pill(rg, ctx, snap, live);
    }
    if let Some((id, n)) = pause_item {
        widget(rg, ctx, id, n, live);
    }
}

const TOUCH_LIBRARY_PERCENT: f32 = 47.5;
const TOUCH_LIBRARY_PAD: f32 = 4.;
const TOUCH_RUNE_PERCENT: f32 = 32.35;
/// Three cards in a row, or two on the narrowest phones: "Emitter 3+5 pts" and "Boomerang" need 92 px with the
/// frame, and three times that with the gaps is more than such a library has.
fn touch_rune_percent(usable_width: f32) -> f32 {
    if touch_rune_grid(usable_width) * TOUCH_RUNE_PERCENT / 100. < 92. {
        49.
    } else {
        TOUCH_RUNE_PERCENT
    }
}
// A short landscape window must fit four rows above the cast description,
// including when the latter needs a second line.
const TOUCH_RUNE_MIN_HEIGHT: f32 = 46.;
fn touch_rune_pitch(available_height: f32) -> (f32, f32) {
    if available_height < 376. {
        (TOUCH_RUNE_MIN_HEIGHT, 2.)
    } else {
        (52., 4.)
    }
}
const TOUCH_RUNE_PAD: f32 = 4.;
const TOUCH_RUNE_GAP: f32 = 3.;
const TOUCH_RUNE_GLYPH: f32 = 16.;
const TOUCH_RUNE_TITLE: f32 = 12.;
const TOUCH_RUNE_DETAIL: f32 = 10.;

/// Width of the library's list on a phone, without its padding and outline.
fn touch_rune_grid(usable_width: f32) -> f32 {
    (usable_width * TOUCH_LIBRARY_PERCENT / 100.).floor() - 2. * (TOUCH_LIBRARY_PAD + 1.)
}

/// "Emitter · 3+5 pts". A further emitter behind a wide Split costs more than has room: then without "pts", and
/// at last without the role, which the picture and the colour show as well.
fn touch_card_price(full: String, room: f32) -> String {
    let fits = |s: &str| casting::name_width(s) * TOUCH_RUNE_DETAIL / 11. <= room;
    if fits(&full) {
        return full;
    }
    let short = full.strip_suffix(" pts").unwrap_or(&full);
    if fits(short) {
        return short.to_owned();
    }
    full.rsplit(" · ").next().unwrap_or(&full).to_owned()
}

fn touch_card_name(id: &str) -> String {
    let name = pretty(id);
    if name.chars().count() > 10 {
        name.replacen(' ', "\n", 1)
    } else {
        name
    }
}

/// Two short lines preserve the distinguishing noun on narrow rails.
fn compact_rune_name(id: &str, limit: usize) -> String {
    let name = pretty(id);
    if name.chars().count() <= limit {
        return name;
    }
    match name.split_once(' ') {
        Some((first, last)) => format!(
            "{}\n{}",
            truncate_chars(first, limit),
            truncate_chars(last, limit)
        ),
        None => truncate_chars(&name, limit),
    }
}

/// The model supplies a role chip on every rune card and occupied slot.
/// Names like Airburst or Canister carry no reliable role information.
fn rune_role(n: &UiNode) -> &str {
    n.tooltip
        .as_ref()
        .and_then(|tip| tip.chips.first())
        .map_or("", String::as_str)
}

/// Keep the category key separate from the full-colour ingredient artwork.
fn filter_icon(parent: &mut ChildSpawnerCommands, t: &Theme, id: &QaId) {
    let (icon, tint) = match id.as_str() {
        "filter.craft.category.delivery" => (&t.rune_delivery, t.cyan),
        "filter.craft.category.modifier" => (&t.rune_modifier, t.brass_bright),
        "filter.craft.category.enhancement" => (&t.rune_apex, t.brass_bright),
        "filter.craft.category.trigger" => (&t.rune_trigger, t.amber),
        _ => return,
    };
    parent.spawn((
        Node {
            width: Val::Px(9.0),
            height: Val::Px(9.0),
            flex_shrink: 0.0,
            ..default()
        },
        ImageNode::new(icon.clone()).with_color(tint),
    ));
}

fn rune_details(n: &UiNode, compact: bool) -> String {
    let role = match rune_role(n) {
        "TRIGGER" => "Trigger",
        "EMITTER" => "Emitter",
        "ENHANCEMENT" if compact => "Boost",
        "ENHANCEMENT" => "Enhancement",
        _ if compact => "Mod",
        _ => "Modifier",
    };
    let price = n
        .value
        .as_deref()
        .and_then(|s| s.parse::<i32>().ok())
        .unwrap_or_default();
    if price < 0 {
        return format!("Refund {}", ui::fmt_pts((-price) as u16));
    }
    if price == 0
        && n.tooltip
            .as_ref()
            .is_some_and(|tip| tip.chips.iter().any(|chip| chip == "Edit choice"))
    {
        format!("{role} · Edit")
    } else {
        // "2+5 pts" for a further emitter. The explanation names the second part.
        let more = (n.tooltip.iter())
            .flat_map(|tip| &tip.chips)
            .find_map(|c| c.strip_prefix('+')?.split(' ').next()?.parse::<i32>().ok())
            .filter(|more| *more < price);
        match more {
            Some(more) => format!("{role} · {}+{more} pts", price - more),
            None => format!("{role} · {}", ui::fmt_pts(price as u16)),
        }
    }
}

fn rune_icon(parent: &mut ChildSpawnerCommands, t: &Theme, n: &UiNode, px: f32) {
    let material = n
        .value
        .as_deref()
        .filter(|v| n.role == Role::Slot && *v != "Idle");
    parent.spawn((
        Node {
            width: Val::Px(px),
            height: Val::Px(px),
            flex_shrink: 0.0,
            ..default()
        },
        ImageNode::new(t.rune_icon(&n.label, material)),
    ));
}

/// Subtle non-interactive Runic Simulator corner aperture brackets (`world-direction.md` §1.2).
fn spawn_simulator_aperture(parent: &mut ChildSpawnerCommands, t: &Theme) {
    let glow = t.cyan.with_alpha(0.40);
    let len = 14.0;
    let thick = 2.0;
    let pad = 3.0;
    for (left, right, top, bottom) in [
        (Some(pad), None, Some(pad), None),
        (None, Some(pad), Some(pad), None),
        (Some(pad), None, None, Some(pad)),
        (None, Some(pad), None, Some(pad)),
    ] {
        let mut h = Node {
            position_type: PositionType::Absolute,
            width: Val::Px(len),
            height: Val::Px(thick),
            ..default()
        };
        let mut v = Node {
            position_type: PositionType::Absolute,
            width: Val::Px(thick),
            height: Val::Px(len),
            ..default()
        };
        if let Some(x) = left {
            h.left = Val::Px(x);
            v.left = Val::Px(x);
        }
        if let Some(x) = right {
            h.right = Val::Px(x);
            v.right = Val::Px(x);
        }
        if let Some(y) = top {
            h.top = Val::Px(y);
            v.top = Val::Px(y);
        }
        if let Some(y) = bottom {
            h.bottom = Val::Px(y);
            v.bottom = Val::Px(y);
        }
        parent.spawn((h, BackgroundColor(glow)));
        parent.spawn((v, BackgroundColor(glow)));
    }
}

/// Desktop Spellcraft cast-chain rail (`world-direction.md` §3.2): draws glowing 2 px runic
/// circuit connectors (`#3EEAD8` default, `#F2D086` Ultimate) between consecutive occupied slots.
fn spawn_forge_rail_desktop(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let is_ult = snap
        .nodes
        .iter()
        .any(|(id, n)| id.as_str().starts_with("tab.craft.spell.") && n.selected && ultimate(n));
    let circuit = if is_ult { t.brass_bright } else { t.cyan };
    let slots: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| id.as_str().starts_with("slot.craft.rune."))
        .collect();
    let others: Vec<_> = items
        .iter()
        .filter(|(_, id, _)| id.as_str().starts_with("btn.craft.util."))
        .collect();
    if !slots.is_empty() {
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(0.0),
            ..default()
        })
        .with_children(|row| {
            craft::page_button(row, ctx, items, live, false);
            for (idx, (_, id, n)) in slots.iter().enumerate() {
                if idx > 0 {
                    let prev_occ = !slots[idx - 1].2.label.starts_with('(');
                    let cur_occ = !n.label.starts_with('(');
                    craft::bridge(
                        row,
                        t,
                        ctx.small_rail,
                        craft::stage_color(t, n).unwrap_or(circuit),
                        prev_occ && cur_occ,
                    );
                }
                widget_styled(row, ctx, id, n, live, false);
            }
            if slots.len() < 4 {
                craft::rail_hint(row, ctx, items, live, slots.len());
            }
            craft::page_button(row, ctx, items, live, true);
        });
    }
    if !others.is_empty() {
        rg.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            column_gap: Val::Px(5.0),
            margin: UiRect::top(Val::Px(4.0)),
            ..default()
        })
        .with_children(|row| {
            for (_, id, n) in others {
                let border = Color::NONE;
                let mut e = row.spawn((
                    Node {
                        flex_grow: 1.0,
                        flex_basis: Val::Px(0.0),
                        height: Val::Px(30.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        padding: UiRect::axes(Val::Px(4.0), Val::Px(2.0)),
                        border: UiRect::all(Val::Px(if n.selected { 2.0 } else { 1.0 })),
                        ..default()
                    },
                    craft::trim(t, n, false),
                    BorderColor::all(border),
                    BaseBorder::all(border),
                ));
                if let Some(layer) = live {
                    e.insert((QaTag((*id).clone()), layer));
                    if n.enabled {
                        e.insert(Hit::Node((*id).clone()));
                    }
                }
                e.with_children(|b| {
                    b.spawn((
                        Text::new(n.label.clone()),
                        t.body_font_px(12.0),
                        TextColor(if n.selected {
                            t.brass_bright
                        } else {
                            t.parchment
                        }),
                    ));
                });
            }
        });
    }
}

/// The team of the player at this screen, if somebody else is on it.
fn my_side(hud: &ui::HudFacts) -> Option<sim::TeamId> {
    let me = hud.artificers.iter().find(|w| w.is_local)?;
    let ally = |w: &&ui::HudArtificer| w.team == me.team && w.id != me.id;
    hud.artificers.iter().find(ally).map(|_| me.team)
}

/// The part of the list for the Artificer `id`. In a team match: 0 me, 1 my team, 2 the rivals under a
/// line. Otherwise everyone keeps the order of the seats.
fn place_in_list(hud: &ui::HudFacts, id: u16) -> u8 {
    let Some(team) = my_side(hud) else {
        return 0;
    };
    let w = hud.artificers.iter().find(|w| u16::from(w.id.0) == id);
    w.map_or(2, |w| match (w.is_local, w.team == team) {
        (true, _) => 0,
        (_, true) => 1,
        _ => 2,
    })
}

fn spawn_rows(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    rows: &BTreeMap<u16, Vec<(&QaId, &UiNode)>>,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let place = |k: u16| place_in_list(ctx.hud, k);
    let mut order: Vec<_> = rows.iter().collect();
    order.sort_by_key(|(k, _)| place(**k));
    let mut rivals = false;
    for (k, items) in order {
        if items
            .first()
            .is_some_and(|(id, _)| id.as_str().starts_with("hud.artificer."))
        {
            if place(*k) == 2 && !std::mem::replace(&mut rivals, true) {
                rg.spawn((
                    Node {
                        height: Val::Px(2.0),
                        margin: UiRect::vertical(Val::Px(if ctx.compact() { 1.0 } else { 3.0 })),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(t.brass),
                ));
            }
            spawn_artificer_row(rg, ctx, *k, items, live);
            continue;
        }
        rg.spawn((
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                row_gap: Val::Px(4.0),
                padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(t.ink_border),
        ))
        .with_children(|row| {
            let mut i = 0;
            while i < items.len() {
                let (id, n) = items[i];
                // Keep `[Token a1b2…9f0e] [Copy Token]` together when a seat row wraps.
                if id.as_str().starts_with("readout.lobby.llm_token.")
                    && let Some((next_id, next_n)) = items.get(i + 1)
                    && next_id.as_str().starts_with("btn.lobby.copy_llm_token.")
                {
                    row.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::NoWrap,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_children(|pair| {
                        widget(pair, ctx, id, n, live);
                        widget(pair, ctx, next_id, next_n, live);
                    });
                    i += 2;
                    continue;
                }
                widget(row, ctx, id, n, live);
                i += 1;
            }
        });
    }
}

/// Top-left match HUD roster row (U1 §3):
/// `3 px` left accent border in `player_color` (`2 px` brighter glow + leading `▸` when active),
/// real name (`Morgana (You)`, `Hecate`) in `player_color`, numeric HP + `48×4 px` micro HP bar
/// (`player_color`, shifting crimson `≤ 25%` HP) + dominant stain pill (no `"HP"`/`"Stain"` labels).
fn spawn_artificer_row(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    wid: u16,
    items: &[(&QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let wz = ctx.hud.artificers.iter().find(|w| u16::from(w.id.0) == wid);
    let seat_idx = wz
        .and_then(|w| w.seat.map(|s| usize::from(s.0)))
        .unwrap_or(usize::from(wid));
    let pc = t.player_color(seat_idx);
    let is_active = wz.is_some_and(|w| w.is_active);
    let side = my_side(ctx.hud);
    let ally = wz.is_some_and(|w| !w.is_local && side == Some(w.team));
    let hp_item = items.iter().find(|(id, _)| id.as_str().ends_with(".hp"));
    let stain_item = items.iter().find(|(id, _)| id.as_str().ends_with(".stain"));
    let danger_item = items
        .iter()
        .find(|(id, _)| id.as_str().ends_with(".danger"));
    let lives_item = items.iter().find(|(id, _)| id.as_str().ends_with(".lives"));
    let hp = wz.map_or_else(
        || {
            hp_item
                .and_then(|(_, n)| n.value.as_deref()?.parse::<u16>().ok())
                .unwrap_or(0)
        },
        |w| w.hp,
    );
    let max_hp = ctx.max_hp.max(1);
    let dead = hp == 0;
    let low_hp = hp.saturating_mul(4) <= max_hp;
    let frac = (f32::from(hp) / f32::from(max_hp)).clamp(0.0, 1.0);
    let compact = ctx.compact();
    let ultra_slim = compact && ctx.hud.artificers.len() > 2;
    let raw_name = hp_item
        .map(|(_, n)| n.label.clone())
        .unwrap_or_else(|| format!("Artificer {}", wid + 1));
    let name = if compact {
        if wz.is_some_and(|w| w.seat.is_some()) {
            seat_tag(&raw_name, seat_idx, if ultra_slim { 7 } else { 13 })
        } else {
            truncate_chars(&raw_name, if ultra_slim { 7 } else { 10 })
        }
    } else {
        raw_name
    };

    if ultra_slim {
        let row = SlimRow {
            wid,
            name,
            pc,
            hp,
            frac,
            dead,
            low_hp,
            is_active,
            ally,
            lives: wz.and_then(|w| w.lives),
            leads: wz.is_some_and(|w| w.leads),
            max_lives: ctx.max_lives,
        };
        let find = |end: &str| {
            items
                .iter()
                .find(|(id, _)| id.as_str().ends_with(end))
                .copied()
        };
        row.spawn(rg, t, find, live);
        return;
    }

    let (border_rect, border_color, bg_color) = if is_active {
        let glow = pc.with_alpha(super::roster::GLOW);
        (
            UiRect {
                left: Val::Px(4.0),
                top: Val::Px(2.0),
                right: Val::Px(2.0),
                bottom: Val::Px(2.0),
            },
            BorderColor {
                left: pc,
                top: glow,
                right: glow,
                bottom: glow,
            },
            pc.with_alpha(super::roster::TINT),
        )
    } else {
        (
            UiRect {
                left: Val::Px(3.0),
                top: Val::Px(0.0),
                right: Val::Px(0.0),
                bottom: Val::Px(1.0),
            },
            BorderColor {
                left: if dead { pc.with_alpha(0.35) } else { pc },
                top: Color::NONE,
                right: Color::NONE,
                bottom: t.ink_border,
            },
            Color::NONE,
        )
    };

    rg.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            row_gap: Val::Px(if compact { 2.0 } else { 3.0 }),
            column_gap: Val::Px(4.0),
            padding: if compact {
                UiRect::axes(Val::Px(5.0), Val::Px(2.0))
            } else {
                UiRect::axes(Val::Px(7.0), Val::Px(4.0))
            },
            border: border_rect,
            ..default()
        },
        BackgroundColor(bg_color),
        border_color,
    ))
    .insert_if(super::roster::Highlight, || is_active && live.is_some())
    .with_children(|row| {
        // Line 1: [▸] Real Name [(You)]
        row.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_self: AlignSelf::FlexStart,
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            column_gap: Val::Px(if compact { 3.0 } else { 5.0 }),
            padding: UiRect::horizontal(Val::Px(2.0)),
            ..default()
        })
        // Keeps the letters readable over a bright wall while the list is see-through.
        .insert(BackgroundColor(t.void.with_alpha(0.6)))
        .with_children(|top| {
            if is_active {
                top.spawn((
                    Node {
                        width: Val::Px(6.0),
                        height: Val::Px(9.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ImageNode::new(t.active_arrow.clone()).with_color(pc),
                ));
            }
            if wz.is_some_and(|w| w.leads) {
                super::party::spawn_leader_crown(top, t, compact);
            }
            if ally {
                top.spawn((
                    Node {
                        width: Val::Px(9.0),
                        height: Val::Px(10.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ImageNode::new(t.ally.clone()).with_color(Color::WHITE.with_alpha(if dead {
                        0.4
                    } else {
                        1.0
                    })),
                ));
            }
            top.spawn((
                Text::new(name),
                if compact {
                    t.body_font_px(11.0)
                } else {
                    t.body_font(1.0)
                },
                TextColor(if dead { pc.with_alpha(0.45) } else { pc }),
            ));
        });

        // Line 2: [48×4 micro HP bar] [120] [Burning] [!]
        row.spawn(Node {
            flex_direction: FlexDirection::Row,
            // On a phone one line of a fixed height, so that nothing moves when a status or the
            // warning comes and goes.
            flex_wrap: if compact {
                FlexWrap::NoWrap
            } else {
                FlexWrap::Wrap
            },
            height: if compact { Val::Px(16.0) } else { Val::Auto },
            align_items: AlignItems::Center,
            column_gap: Val::Px(if compact { 4.0 } else { 6.0 }),
            row_gap: Val::Px(2.0),
            align_self: AlignSelf::FlexStart,
            padding: UiRect::horizontal(Val::Px(2.0)),
            ..default()
        })
        .insert(BackgroundColor(t.void.with_alpha(0.6)))
        .with_children(|stats| {
            // Live Trial lives: one square pip per life in the seat colour, spent ones dimmed.
            let lives_of = |stats: &mut ChildSpawnerCommands| {
                if let Some((lives_id, _)) = lives_item {
                    let left = wz.and_then(|w| w.lives).unwrap_or(0);
                    let pip = if compact { 4.0 } else { 5.0 };
                    let mut e = stats.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(2.0),
                        ..default()
                    });
                    if let Some(layer) = live {
                        e.insert((QaTag((*lives_id).clone()), layer));
                    }
                    e.with_children(|pips| {
                        for k in 0..ctx.max_lives {
                            pips.spawn((
                                Node {
                                    width: Val::Px(pip),
                                    height: Val::Px(pip),
                                    flex_shrink: 0.0,
                                    ..default()
                                },
                                BackgroundColor(if k < left { pc } else { pc.with_alpha(0.18) }),
                            ));
                        }
                    });
                }
            };

            let bar_color = if low_hp { t.crimson } else { pc };
            // A narrow phone has no room for the lives beside the health.
            let lives_below = compact && lives_item.is_some() && ctx.usable_viewport().x < 640.0;
            let mut health = stats.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                flex_shrink: 0.0,
                ..default()
            });
            health.with_children(|health| {
                health
                    .spawn((
                        Node {
                            width: Val::Px(if compact { 26.0 } else { 48.0 }),
                            height: Val::Px(4.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(t.void.with_alpha(0.9)),
                    ))
                    .with_children(|bar| {
                        let mut fill = bar.spawn((
                            Node {
                                width: Val::Percent(frac * 100.0),
                                height: Val::Percent(100.0),
                                ..default()
                            },
                            BackgroundColor(if dead {
                                bar_color.with_alpha(0.35)
                            } else {
                                bar_color
                            }),
                        ));
                        if let Some((hp_id, _)) = hp_item {
                            fill.insert(Bind {
                                id: (*hp_id).clone(),
                                part: Part::ArtificerHpFill,
                            });
                        }
                    });
                if lives_below {
                    lives_of(health);
                }
            });

            if let Some((hp_id, hp_node)) = hp_item {
                let mut e = stats.spawn(Node {
                    // An eight-pixel backing can sit over the meter without
                    // hiding the lives underneath it.
                    height: if lives_below { Val::Px(8.) } else { Val::Auto },
                    align_items: AlignItems::Center,
                    padding: UiRect::axes(Val::Px(2.0), Val::Px(0.0)),
                    ..default()
                });
                if let Some(layer) = live {
                    e.insert((QaTag((*hp_id).clone()), layer));
                }
                if compact && live.is_some() && !dead {
                    e.insert((
                        super::roster::Health {
                            shift: 30.,
                            lives_below,
                            moved: false,
                        },
                        BackgroundColor(t.void.with_alpha(0.)),
                    ));
                }
                e.with_children(|c| {
                    c.spawn((
                        Text::new(hp_node.value.clone().unwrap_or_default()),
                        t.body_font(0.75),
                        TextColor(if dead {
                            t.ash.with_alpha(0.5)
                        } else if low_hp {
                            t.crimson
                        } else {
                            t.parchment
                        }),
                        Bind {
                            id: (*hp_id).clone(),
                            part: Part::Value,
                        },
                    ));
                });
            }

            if !lives_below {
                lives_of(stats);
            }

            if let Some(stain_id) = ui::ids::HUD_ARTIFICER_STAIN.at(wid) {
                let stain_val = stain_item.and_then(|(_, n)| n.value.as_deref());
                let shown = stain_val.is_some();
                let stain = stain_val.unwrap_or("");
                let sc = if shown {
                    t.stain_color(stain)
                } else {
                    Color::NONE
                };
                // Beside the lives of a Live Trial, on a narrow phone or for the longest word only the
                // picture has room, as in a longer list.
                let narrow = ctx.usable_viewport().x < 640.;
                let force_picture = compact && (lives_item.is_some() || narrow);
                let picture = force_picture || (compact && stain.len() > 8);
                let mut e = stats.spawn((
                    Node {
                        padding: UiRect::axes(
                            Val::Px(if compact { 3.0 } else { 5.0 }),
                            Val::Px(if compact { 0.0 } else { 1.0 }),
                        ),
                        border: UiRect::all(Val::Px(1.0)),
                        flex_shrink: 0.0,
                        display: if shown { Display::Flex } else { Display::None },
                        ..default()
                    },
                    BackgroundColor(t.void.with_alpha(0.72)),
                    BorderColor::all(sc),
                    if shown {
                        Visibility::Inherited
                    } else {
                        Visibility::Hidden
                    },
                ));
                if let Some(layer) = live {
                    e.insert((QaTag(stain_id.clone()), layer));
                }
                let mut icon_e = None;
                let mut text_e = None;
                e.with_children(|c| {
                    if compact {
                        let show_icon = shown && picture;
                        icon_e = Some(
                            c.spawn((
                                Node {
                                    width: Val::Px(10.0),
                                    height: Val::Px(10.0),
                                    display: if show_icon {
                                        Display::Flex
                                    } else {
                                        Display::None
                                    },
                                    ..default()
                                },
                                ImageNode::new(t.stain_icon(if show_icon { stain } else { "" }))
                                    .with_color(if show_icon { sc } else { Color::NONE }),
                                if show_icon {
                                    Visibility::Inherited
                                } else {
                                    Visibility::Hidden
                                },
                            ))
                            .id(),
                        );
                    }
                    if !force_picture {
                        let show_text = shown && !picture;
                        text_e = Some(
                            c.spawn((
                                Node {
                                    display: if show_text {
                                        Display::Flex
                                    } else {
                                        Display::None
                                    },
                                    ..default()
                                },
                                Text::new(if show_text { stain } else { "" }),
                                TextLayout::no_wrap(),
                                if compact {
                                    t.body_font_px(10.0)
                                } else {
                                    t.body_font(0.75)
                                },
                                TextColor(if show_text { sc } else { Color::NONE }),
                                if show_text {
                                    Visibility::Inherited
                                } else {
                                    Visibility::Hidden
                                },
                            ))
                            .id(),
                        );
                    }
                });
                if live.is_some() {
                    e.insert(HudStainBadge {
                        id: stain_id,
                        slim: false,
                        force_picture,
                        compact,
                        icon: icon_e,
                        text: text_e,
                        last_stain: stain_val.map(str::to_owned),
                    });
                }
            }

            if let Some((danger_id, _)) = danger_item {
                let mut e = stats.spawn((
                    Node {
                        padding: UiRect::axes(
                            Val::Px(if compact { 3.0 } else { 5.0 }),
                            Val::Px(if compact { 0.0 } else { 1.0 }),
                        ),
                        border: UiRect::all(Val::Px(1.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    // High-contrast crimson badge so `!` pops on both cyan and amber-tinted active cards.
                    BackgroundColor(t.crimson),
                    BorderColor::all(Color::srgb_u8(0xFF, 0x6B, 0x6B)),
                ));
                if let Some(layer) = live {
                    e.insert((QaTag((*danger_id).clone()), layer));
                }
                e.with_children(|c| {
                    c.spawn((
                        Text::new("!"),
                        if compact {
                            t.body_font_px(10.0)
                        } else {
                            t.body_font(0.75)
                        },
                        TextColor(Color::srgb_u8(0xFF, 0xF5, 0xF5)),
                    ));
                });
            }
        });
    });
}

/// A row of the phone's list with three or more players: one line of a fixed height, with a place of its
/// own for the status and for the warning, so that nothing moves when they come and go.
struct SlimRow {
    wid: u16,
    name: String,
    pc: Color,
    hp: u16,
    frac: f32,
    dead: bool,
    low_hp: bool,
    is_active: bool,
    ally: bool,
    lives: Option<u8>,
    leads: bool,
    max_lives: u8,
}

impl SlimRow {
    fn spawn<'a>(
        self,
        rg: &mut ChildSpawnerCommands,
        t: &Theme,
        find: impl Fn(&str) -> Option<(&'a QaId, &'a UiNode)>,
        live: Option<Layer>,
    ) {
        let pc = self.pc;
        let fixed = |width: f32| Node {
            width: Val::Px(width),
            flex_shrink: 0.0,
            align_items: AlignItems::Center,
            column_gap: Val::Px(2.0),
            overflow: Overflow::clip(),
            ..default()
        };
        let tag = |e: &mut EntityCommands, id: &QaId| {
            if let Some(layer) = live {
                e.insert((QaTag(id.clone()), layer));
            }
        };
        let glow = if self.is_active {
            pc.with_alpha(super::roster::GLOW)
        } else {
            Color::NONE
        };
        rg.spawn((
            Node {
                height: Val::Px(18.0),
                align_items: AlignItems::Center,
                column_gap: Val::Px(3.0),
                padding: UiRect::left(Val::Px(8.0)),
                border: UiRect::new(Val::Px(3.0), Val::Px(1.0), Val::Px(1.0), Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(if self.is_active {
                pc.with_alpha(super::roster::TINT)
            } else {
                Color::NONE
            }),
            BorderColor {
                left: if self.dead { pc.with_alpha(0.35) } else { pc },
                top: glow,
                right: glow,
                bottom: if self.is_active { glow } else { t.ink_border },
            },
        ))
        .insert_if(super::roster::Highlight, || {
            self.is_active && live.is_some()
        })
        .with_children(|row| {
            if self.is_active {
                row.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(1.0),
                        top: Val::Px(4.0),
                        width: Val::Px(6.0),
                        height: Val::Px(9.0),
                        ..default()
                    },
                    ImageNode::new(t.active_arrow.clone()).with_color(pc),
                ));
            }
            row.spawn(fixed(54.0)).with_children(|c| {
                if self.leads {
                    super::party::spawn_leader_crown(c, t, true);
                }
                if self.ally {
                    c.spawn((
                        Node {
                            width: Val::Px(9.0),
                            height: Val::Px(10.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        ImageNode::new(t.ally.clone())
                            .with_color(Color::WHITE.with_alpha(if self.dead { 0.4 } else { 1.0 })),
                    ));
                }
                c.spawn((
                    Text::new(self.name.clone()),
                    TextLayout::no_wrap(),
                    t.body_font_px(11.0),
                    TextColor(if self.dead { pc.with_alpha(0.45) } else { pc }),
                ));
            });
            // Health, and the lives of a Live Trial under it.
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..fixed(18.0)
            })
            .with_children(|c| {
                let color = if self.low_hp { t.crimson } else { pc };
                c.spawn((
                    Node {
                        height: Val::Px(4.0),
                        ..fixed(18.0)
                    },
                    BackgroundColor(t.void.with_alpha(0.9)),
                ))
                .with_children(|bar| {
                    let mut fill = bar.spawn((
                        Node {
                            width: Val::Percent(self.frac * 100.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(color.with_alpha(if self.dead { 0.35 } else { 1.0 })),
                    ));
                    if let Some((id, _)) = find(".hp") {
                        fill.insert(Bind {
                            id: id.clone(),
                            part: Part::ArtificerHpFill,
                        });
                    }
                });
                if let Some((id, _)) = find(".lives") {
                    let left = self.lives.unwrap_or(0);
                    let mut e = c.spawn(fixed(18.0));
                    tag(&mut e, id);
                    e.with_children(|pips| {
                        for k in 0..self.max_lives {
                            pips.spawn((
                                Node {
                                    height: Val::Px(3.0),
                                    ..fixed(3.0)
                                },
                                BackgroundColor(if k < left { pc } else { pc.with_alpha(0.18) }),
                            ));
                        }
                    });
                }
            });
            if let Some((id, n)) = find(".hp") {
                let mut e = row.spawn(Node {
                    height: if self.lives.is_some() {
                        Val::Px(8.)
                    } else {
                        Val::Auto
                    },
                    overflow: Overflow::visible(),
                    ..fixed(20.0)
                });
                tag(&mut e, id);
                if live.is_some() && !self.dead {
                    e.insert((
                        super::roster::Health {
                            shift: 22.,
                            lives_below: self.lives.is_some(),
                            moved: false,
                        },
                        BackgroundColor(t.void.with_alpha(0.)),
                    ));
                }
                e.with_children(|c| {
                    c.spawn((
                        Text::new(n.value.clone().unwrap_or_else(|| self.hp.to_string())),
                        TextLayout::no_wrap(),
                        t.body_font_px(11.0),
                        TextColor(match (self.dead, self.low_hp) {
                            (true, _) => t.ash.with_alpha(0.5),
                            (_, true) => t.crimson,
                            _ => t.parchment,
                        }),
                        Bind {
                            id: id.clone(),
                            part: Part::Value,
                        },
                    ));
                });
            }
            // As tall as the row and a little wider than the picture, for a finger that asks what it means.
            let stain_val = find(".stain").and_then(|(_, n)| n.value.as_deref());
            let stain_shown = stain_val.is_some();
            let stain = stain_val.unwrap_or("");
            let mut status = row.spawn((
                Node {
                    height: Val::Px(16.0),
                    justify_content: JustifyContent::Center,
                    ..fixed(11.0)
                },
                if stain_shown {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
            ));
            if let Some(stain_id) = ui::ids::HUD_ARTIFICER_STAIN.at(self.wid) {
                tag(&mut status, &stain_id);
                let picture = ImageNode::new(t.stain_icon(stain)).with_color(t.stain_color(stain));
                let mut icon_e = Entity::PLACEHOLDER;
                status.with_children(|c| {
                    icon_e = c
                        .spawn((
                            Node {
                                height: Val::Px(9.0),
                                ..fixed(9.0)
                            },
                            picture,
                        ))
                        .id();
                });
                if live.is_some() {
                    status.insert(HudStainBadge {
                        id: stain_id,
                        slim: true,
                        force_picture: true,
                        compact: true,
                        icon: Some(icon_e),
                        text: None,
                        last_stain: stain_val.map(str::to_owned),
                    });
                }
            }
            if let Some((id, _)) = find(".danger") {
                let mut e = row.spawn((
                    Node {
                        height: Val::Px(12.0),
                        justify_content: JustifyContent::Center,
                        ..fixed(6.0)
                    },
                    BackgroundColor(t.crimson),
                ));
                tag(&mut e, id);
                e.with_children(|c| {
                    c.spawn((
                        Text::new("!"),
                        t.body_font_px(11.0),
                        TextColor(Color::srgb_u8(0xFF, 0xF5, 0xF5)),
                    ));
                });
            }
        });
    }
}

/// Maps each code entry input (or code readout in `CompactTouch`) to its inline action button(s).
fn paired_action_buttons_for(id: &str, compact: bool) -> &'static [&'static str] {
    match id {
        "input.join.room_code" => &["btn.join.paste_code"],
        "input.p2p.answer_code" if compact => &["btn.p2p.paste_answer", "btn.p2p.accept_answer"],
        "input.p2p.answer_code" => &["btn.p2p.paste_answer"],
        "input.p2p.invite_code" if compact => &["btn.p2p.paste_invite", "btn.p2p.generate_answer"],
        "input.p2p.invite_code" => &["btn.p2p.paste_invite"],
        "input.import.code" => &["btn.import.paste"],
        "readout.p2p.invite_code" if compact => &["btn.p2p.generate_invite", "btn.p2p.copy_invite"],
        "readout.p2p.answer_code" if compact => &["btn.p2p.copy_answer"],
        "readout.share.code" if compact => &["btn.share.copy"],
        _ => &[],
    }
}

fn modal_layer(root: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, modal: &QaId) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let usable = ctx.usable_viewport();
    // Anchor the desktop post-match summary to its bottom edge so adding the log and winner
    // when a forfeited match ends grows upwards only, keeping the footer buttons in place.
    let post_desktop = !compact && modal.as_str() == "modal.post_match";
    let post_bottom = (usable.y * 0.04).round();
    // Scrim: swallows clicks on the screen behind.
    root.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: if post_desktop {
                AlignItems::FlexEnd
            } else {
                AlignItems::Center
            },
            padding: if post_desktop {
                UiRect::bottom(Val::Px(post_bottom))
            } else {
                UiRect::ZERO
            },
            ..default()
        },
        BackgroundColor(t.void.with_alpha(0.55)),
        Hit::Scrim,
        LAYER_MODAL,
    ))
    .with_children(|scrim| {
        if modal == &ui::ids::MODAL_WELCOME.id() {
            hideout::welcome(scrim, ctx, snap, modal);
            return;
        }
        if matches!(modal.as_str(), "modal.hub_simulator" | "modal.hub_menu") {
            hideout::console(scrim, ctx, snap, modal);
            return;
        }
        if compact && modal == &ui::ids::MODAL_ANVIL.id() {
            touch_anvil::render(scrim, ctx, snap);
            return;
        }
        if modal == &ui::ids::MODAL_STAMP.id() {
            craft::stamp_editor(scrim, ctx, snap);
            return;
        }
        if modal == &ui::ids::MODAL_CODEX.id() {
            books::manager(scrim, ctx, snap);
            return;
        }
        if modal == &ui::ids::MODAL_CANVAS_SIZE.id() {
            map_size::render(scrim, ctx, snap);
            return;
        }
        if modal == &ui::ids::MODAL_CANVAS_REPLACE.id()
            || modal == &ui::ids::MODAL_CANVAS_LIBRARY.id()
        {
            map_slots::render(scrim, ctx, snap);
            return;
        }
        let modal_node = snap.nodes.get(modal);
        let label = modal_node.map_or_else(|| modal.to_string(), |n| n.label.clone());
        let subtitle = modal_node
            .and_then(|n| n.value.as_deref())
            .filter(|s| !s.is_empty());
        let mut buckets: BTreeMap<&'static str, Vec<(usize, &QaId, &UiNode)>> = BTreeMap::new();
        // Without a server the way to a room is to host it oneself, where that is offered. On a phone that button would
        // be scrolled away just when the message recommends it.
        let instead = compact && (snap.nodes).contains_key(&ui::ids::ERR_CREATE_SERVER_FAILED.id());
        for (id, n) in &snap.nodes {
            let s = id.as_str();
            if s.starts_with("screen.")
                || s.starts_with("modal.")
                || s.starts_with("toast.")
                || *id == ui::ids::BTN_FEEDBACK_OPEN.id()
            {
                continue;
            }
            let pl = layout::place_modal(id);
            // What went wrong stands above the window's buttons. The fields fill a phone's window, so there it
            // never scrolls away. On a desktop it wraps instead of widening every field with it.
            let importing = modal == &ui::ids::MODAL_IMPORT_CODE.id() && s.starts_with("err.");
            let entering = ["err.p2p.", "err.create.", "err.join.", "err.party."];
            let region = if importing || entering.iter().any(|e| s.starts_with(e)) {
                "alert"
            } else if instead && *id == ui::ids::BTN_CREATE_P2P_HOST.id() {
                "footer"
            } else {
                pl.region
            };
            let order = if region == pl.region { pl.order } else { 0 };
            buckets.entry(region).or_default().push((order, id, n));
        }
        for v in buckets.values_mut() {
            v.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| layout::id_order(a.1.as_str(), b.1.as_str()))
            });
        }
        let is_controls_desktop = !compact
            && modal.as_str() == "modal.settings"
            && snap
                .nodes
                .keys()
                .any(|k| k.as_str().starts_with("btn.controls.bind."));
        let panel_w = if is_controls_desktop {
            840.0
        } else {
            layout::modal_width_for(modal.as_str(), ctx.layout, usable.x)
        };
        let panel_max_h = if compact {
            Val::Px((usable.y - 8.0).max(200.0))
        } else if post_desktop {
            Val::Px((usable.y * 0.92).floor())
        } else {
            Val::Percent(92.0)
        };
        scrim
            .spawn((
                QaTag(modal.clone()),
                Node {
                    width: Val::Px(panel_w),
                    max_height: panel_max_h,
                    flex_direction: FlexDirection::Column,
                    padding: if compact {
                        UiRect::axes(Val::Px(10.0), Val::Px(6.0))
                    } else if is_controls_desktop {
                        UiRect::axes(Val::Px(16.0), Val::Px(12.0))
                    } else {
                        UiRect::all(Val::Px(18.0))
                    },
                    border: UiRect::all(Val::Px(2.0)),
                    row_gap: Val::Px(if compact {
                        4.0
                    } else if is_controls_desktop {
                        8.0
                    } else {
                        10.0
                    }),
                    ..default()
                },
                BackgroundColor(t.slate_bg),
                BorderColor::all(t.brass),
                LAYER_MODAL,
            ))
            .insert_if(t.metal.plate(Finish::Panel), || {
                modal.as_str() == "modal.anvil"
            })
            .with_children(|panel| {
                panel
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        border: UiRect::bottom(Val::Px(1.0)),
                        padding: UiRect::bottom(Val::Px(if compact { 2.0 } else { 6.0 })),
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .insert(BorderColor::all(t.ink_border))
                    .with_children(|h| {
                        h.spawn((
                            Text::new(label),
                            if compact {
                                t.header_font_px(20.0)
                            } else {
                                t.header_font(36.0)
                            },
                            TextColor(t.brass_bright),
                        ));
                        hideout::feedback_button(h, ctx, snap);
                    });
                if let Some(sub) = subtitle {
                    panel.spawn((
                        Text::new(sub),
                        if compact {
                            t.body_font_px(11.0)
                        } else {
                            t.body_font(0.75)
                        },
                        TextColor(t.amber),
                        Node {
                            max_width: Val::Percent(100.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                    ));
                }
                let p2p = match modal.as_str() {
                    "modal.lobby_create" => {
                        (snap.nodes).contains_key(&ui::ids::BTN_CREATE_P2P_HOST.id())
                    }
                    other => matches!(other, "modal.p2p_host" | "modal.p2p_join"),
                };
                if p2p && let Some(warning) = crate::lifecycle::p2p_compact_warning(ctx.layout) {
                    panel.spawn((
                        Text::new(warning),
                        t.body_font_px(10.0),
                        TextColor(t.amber.with_alpha(0.88)),
                        Node {
                            max_width: Val::Percent(100.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                    ));
                }
                for (name, dir) in [
                    ("tabs", FlexDirection::Row),
                    ("body", FlexDirection::Column),
                    ("alert", FlexDirection::Column),
                    ("footer", FlexDirection::Row),
                ] {
                    let Some(items) = buckets.get(name) else {
                        continue;
                    };
                    let compact_body = compact && name == "body";
                    // Keep the footer inside its frame even with eight friends or six scores,
                    // a long explanation of the result and a full cast log.
                    let scrolls = name == "body"
                        && (compact
                            || matches!(modal.as_str(), "modal.party" | "modal.post_match"));
                    let wrap_row_body =
                        compact_body && matches!(modal.as_str(), "modal.pause" | "modal.settings");
                    let settings_footer = name == "footer" && modal.as_str() == "modal.settings";
                    let mut sec = panel.spawn(Node {
                        width: if settings_footer {
                            Val::Percent(100.0)
                        } else {
                            Val::Auto
                        },
                        flex_direction: if wrap_row_body {
                            FlexDirection::Row
                        } else {
                            dir
                        },
                        align_items: if settings_footer {
                            AlignItems::Center
                        } else {
                            AlignItems::Default
                        },
                        row_gap: Val::Px(if compact { 4.0 } else { 8.0 }),
                        column_gap: Val::Px(if settings_footer {
                            if compact { 8.0 } else { 12.0 }
                        } else if compact {
                            5.0
                        } else {
                            8.0
                        }),
                        flex_wrap: if settings_footer
                            || name == "alert"
                            || (name == "body" && !wrap_row_body)
                        {
                            FlexWrap::NoWrap
                        } else {
                            FlexWrap::Wrap
                        },
                        justify_content: if settings_footer {
                            JustifyContent::SpaceBetween
                        } else if name == "footer" {
                            JustifyContent::FlexEnd
                        } else {
                            JustifyContent::FlexStart
                        },
                        border: if settings_footer {
                            UiRect::top(Val::Px(1.0))
                        } else {
                            UiRect::ZERO
                        },
                        padding: if settings_footer {
                            UiRect::top(Val::Px(if compact { 4.0 } else { 8.0 }))
                        } else {
                            UiRect::ZERO
                        },
                        margin: if name == "footer" {
                            UiRect::top(Val::Px(if compact { 2.0 } else { 8.0 }))
                        } else {
                            UiRect::ZERO
                        },
                        flex_grow: if scrolls { 1.0 } else { 0.0 },
                        flex_shrink: if scrolls { 1.0 } else { 0.0 },
                        min_height: if scrolls { Val::Px(0.0) } else { Val::Auto },
                        overflow: if scrolls {
                            Overflow::scroll_y()
                        } else {
                            Overflow::DEFAULT
                        },
                        ..default()
                    });
                    if settings_footer {
                        sec.insert(BorderColor::all(t.ink_border));
                    }
                    if !compact && name == "footer" && modal.as_str() == "modal.post_match" {
                        sec.insert(super::notices::Region("post_footer"));
                    }
                    if scrolls {
                        sec.insert((
                            ScrollClip("modal.body"),
                            ctx.scroll_pos("modal.body"),
                            LAYER_MODAL,
                        ));
                    }
                    sec.with_children(|b| {
                        let is_compact_audio = compact
                            && name == "body"
                            && modal.as_str() == "modal.settings"
                            && items
                                .iter()
                                .any(|(_, id, _)| id.as_str() == "slider.settings.master");
                        if name == "body" && modal.as_str() == "modal.anvil" {
                            super::anvil::spawn_anvil_body(b, ctx, snap);
                        } else if name == "body"
                            && snap
                                .nodes
                                .contains_key(&ui::ids::READOUT_PROFILE_SUMMARY.id())
                        {
                            spawn_profile_body(b, ctx, snap);
                        } else if name == "body" && is_controls_desktop {
                            spawn_controls_body(b, ctx, snap);
                        } else if name == "body" && modal.as_str() == "modal.party" {
                            super::party::spawn_party_modal_body(b, ctx, snap);
                        } else if is_compact_audio {
                            for pair in items.chunks(2) {
                                b.spawn(Node {
                                    flex_direction: FlexDirection::Row,
                                    align_items: AlignItems::Center,
                                    column_gap: Val::Px(10.0),
                                    width: Val::Percent(100.0),
                                    flex_shrink: 0.0,
                                    ..default()
                                })
                                .with_children(|row| {
                                    for (_, id, n) in pair {
                                        row.spawn(Node {
                                            flex_grow: 1.0,
                                            flex_basis: Val::Px(0.0),
                                            min_width: Val::Px(0.0),
                                            flex_direction: FlexDirection::Column,
                                            ..default()
                                        })
                                        .with_children(
                                            |cell| {
                                                widget(cell, ctx, id, n, Some(LAYER_MODAL));
                                            },
                                        );
                                    }
                                });
                            }
                        } else if name == "body" {
                            let paired_btns: Vec<&str> = items
                                .iter()
                                .flat_map(|(_, id, _)| {
                                    paired_action_buttons_for(id.as_str(), compact)
                                        .iter()
                                        .copied()
                                })
                                .collect();
                            let mut skip_next = false;
                            for (idx, (_, id, n)) in items.iter().enumerate() {
                                if skip_next {
                                    skip_next = false;
                                    continue;
                                }
                                if paired_btns.contains(&id.as_str()) {
                                    continue;
                                }
                                // CompactTouch: pair visibility & mode selects side-by-side in Create Room
                                // so the modal fits cleanly at 360 px height with zero scrolling.
                                if compact
                                    && id.as_str() == "select.create.visibility"
                                    && let Some((_, nid, nn)) = items.get(idx + 1)
                                    && nid.as_str() == "select.create.mode"
                                {
                                    b.spawn(Node {
                                        flex_direction: FlexDirection::Row,
                                        column_gap: Val::Px(6.0),
                                        width: Val::Percent(100.0),
                                        flex_shrink: 0.0,
                                        ..default()
                                    })
                                    .with_children(|row| {
                                        row.spawn(Node {
                                            flex_grow: 1.0,
                                            flex_basis: Val::Px(0.0),
                                            flex_direction: FlexDirection::Column,
                                            ..default()
                                        })
                                        .with_children(
                                            |c| widget(c, ctx, id, n, Some(LAYER_MODAL)),
                                        );
                                        row.spawn(Node {
                                            flex_grow: 1.0,
                                            flex_basis: Val::Px(0.0),
                                            flex_direction: FlexDirection::Column,
                                            ..default()
                                        })
                                        .with_children(
                                            |c| widget(c, ctx, nid, nn, Some(LAYER_MODAL)),
                                        );
                                    });
                                    skip_next = true;
                                    continue;
                                }
                                let pair_ids = paired_action_buttons_for(id.as_str(), compact);
                                let paired_found: Vec<_> = pair_ids
                                    .iter()
                                    .filter_map(|pid_str| {
                                        items
                                            .iter()
                                            .find(|(_, x, _)| x.as_str() == *pid_str)
                                            .map(|(_, pid, pn)| (*pid, *pn))
                                    })
                                    .collect();
                                if !paired_found.is_empty() {
                                    b.spawn(Node {
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::FlexEnd,
                                        column_gap: Val::Px(if compact { 6.0 } else { 8.0 }),
                                        width: Val::Percent(100.0),
                                        flex_shrink: 0.0,
                                        ..default()
                                    })
                                    .with_children(|row| {
                                        row.spawn(Node {
                                            flex_direction: FlexDirection::Column,
                                            flex_grow: 1.0,
                                            flex_basis: Val::Px(0.0),
                                            min_width: Val::Px(120.0),
                                            ..default()
                                        })
                                        .with_children(
                                            |left| {
                                                widget(left, ctx, id, n, Some(LAYER_MODAL));
                                            },
                                        );
                                        for (pid, pn) in paired_found {
                                            widget(row, ctx, pid, pn, Some(LAYER_MODAL));
                                        }
                                    });
                                    continue;
                                }
                                if **id == ui::ids::READOUT_POST_WHY.id() {
                                    b.spawn((
                                        QaTag((*id).clone()),
                                        Text::new(n.label.clone()),
                                        t.body_font_px(if compact { 13.0 } else { 16.0 }),
                                        TextColor(t.brass_bright),
                                        LAYER_MODAL,
                                        Node {
                                            max_width: Val::Percent(100.0),
                                            flex_shrink: 0.0,
                                            ..default()
                                        },
                                    ));
                                    continue;
                                }
                                widget(b, ctx, id, n, Some(LAYER_MODAL));
                            }
                        } else {
                            for (_, id, n) in items {
                                widget(b, ctx, id, n, Some(LAYER_MODAL));
                            }
                        }
                    });
                }
            });
    });
}

// Keep file actions together and never put a destructive choice beside the
// name input. This entire page fits the 800 x 360 touch layout without scroll.
fn spawn_profile_body(p: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    use ui::ids::*;
    let compact = ctx.compact();
    let t = ctx.theme;
    let gap = if compact { 5.0 } else { 12.0 };
    p.spawn(Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(gap),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|body| {
        let id = READOUT_PROFILE_SUMMARY.id();
        let status = &snap.nodes[&id];
        body.spawn((
            QaTag(id.clone()),
            LAYER_MODAL,
            Node {
                width: Val::Percent(100.0),
                align_items: AlignItems::Center,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: Val::Px(12.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(gap)),
                border: UiRect::left(Val::Px(3.0)),
                ..default()
            },
            BackgroundColor(t.slate_bg),
            BorderColor::all(t.brass),
        ))
        .with_children(|row| {
            row.spawn((
                Text::new(status.label.clone()),
                t.body_font_px(if compact { 12.0 } else { 16.0 }),
                TextColor(t.brass_bright),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
            row.spawn((
                Text::new(value_text(&id, status)),
                t.body_font_px(if compact { 12.0 } else { 14.0 }),
                TextColor(t.parchment),
                Bind {
                    id,
                    part: Part::Value,
                },
            ));
        });
        if let Some(input) = snap.nodes.get(&INPUT_PROFILE_DISPLAY_NAME.id()) {
            body.spawn(Node {
                width: Val::Percent(100.0),
                align_items: AlignItems::FlexEnd,
                column_gap: Val::Px(gap),
                ..default()
            })
            .with_children(|row| {
                row.spawn(Node {
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.0),
                    min_width: Val::Px(0.0),
                    flex_direction: FlexDirection::Column,
                    ..default()
                })
                .with_children(|c| {
                    widget(
                        c,
                        ctx,
                        &INPUT_PROFILE_DISPLAY_NAME.id(),
                        input,
                        Some(LAYER_MODAL),
                    )
                });
                widget(
                    row,
                    ctx,
                    &BTN_PROFILE_SAVE_NAME.id(),
                    &snap.nodes[&BTN_PROFILE_SAVE_NAME.id()],
                    Some(LAYER_MODAL),
                );
            });
        }
        let help = READOUT_PROFILE_HELP.id();
        body.spawn((
            QaTag(help.clone()),
            LAYER_MODAL,
            Text::new(snap.nodes[&help].label.clone()),
            t.body_font_px(if compact { 11.5 } else { 14.0 }),
            TextColor(t.ash),
            Bind {
                id: help,
                part: Part::Label,
            },
            Node {
                max_width: Val::Percent(100.0),
                ..default()
            },
        ));
        // Do not put the destructive second tap under the first. A quick
        // double tap on Replace must never commit an import by accident.
        let confirming = snap.nodes.contains_key(&BTN_PROFILE_CONFIRM_REPLACE.id())
            || snap.nodes.contains_key(&BTN_PROFILE_CONFIRM_FRESH.id());
        body.spawn(Node {
            width: Val::Percent(100.0),
            column_gap: Val::Px(gap),
            justify_content: if confirming {
                JustifyContent::SpaceBetween
            } else {
                JustifyContent::FlexStart
            },
            flex_wrap: FlexWrap::Wrap,
            row_gap: Val::Px(gap),
            ..default()
        })
        .with_children(|row| {
            for key in [
                BTN_PROFILE_EXPORT,
                BTN_PROFILE_IMPORT,
                BTN_PROFILE_LIBRARY,
                BTN_PROFILE_RECOVERY,
                BTN_PROFILE_DOWNLOAD_ORIGINAL,
                BTN_PROFILE_START_FRESH,
                BTN_PROFILE_MERGE,
                BTN_PROFILE_REPLACE,
                BTN_PROFILE_PREV,
                BTN_PROFILE_NEXT,
                BTN_PROFILE_RESTORE,
                BTN_PROFILE_CANCEL,
                BTN_PROFILE_CONFIRM_REPLACE,
                BTN_PROFILE_CONFIRM_FRESH,
            ] {
                if let Some(n) = snap.nodes.get(&key.id()) {
                    widget(row, ctx, &key.id(), n, Some(LAYER_MODAL));
                }
            }
        });
    });
}

/// Renders the grouped Settings → Controls keybind table on Desktop (`Keys-1`,
/// `seats-and-keys-spec.md` §2): 2-column matrix grouped by `KeyContext` (`Match`, `Camera & UI`,
/// `Editors`), primary/secondary capture slots, inline conflict notice, and Reset to Defaults.
fn spawn_controls_body(body: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let t = ctx.theme;
    // Top bar: concise usage hint on the left, Reset to Defaults on the right.
    body.spawn(Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Row,
        justify_content: JustifyContent::SpaceBetween,
        align_items: AlignItems::Center,
        column_gap: Val::Px(12.0),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|bar| {
        bar.spawn((
            Text::new("Click a slot to rebind · Right-click to unbind · Esc cancels"),
            t.body_font_px(11.5),
            TextColor(t.ash),
        ));
        let reset_id = ui::ids::BTN_CONTROLS_RESET_DEFAULTS.id();
        if let Some(rn) = snap.nodes.get(&reset_id) {
            let mut btn = bar.spawn((
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(t.slate_panel),
                BorderColor::all(t.brass),
                BaseBorder::all(t.brass),
                QaTag(reset_id.clone()),
                LAYER_MODAL,
            ));
            if rn.enabled {
                btn.insert(Hit::Node(reset_id.clone()));
            }
            btn.with_children(|c| {
                c.spawn((
                    Text::new(rn.label.clone()),
                    t.body_font_px(12.0),
                    TextColor(t.parchment),
                    Bind {
                        id: reset_id,
                        part: Part::Label,
                    },
                ));
            });
        }
    });

    // Inline conflict / reserved-input notice (`err.controls.conflict`).
    let err_id = ui::ids::ERR_CONTROLS_CONFLICT.id();
    if let Some(en) = snap.nodes.get(&err_id) {
        widget(body, ctx, &err_id, en, Some(LAYER_MODAL));
    }

    // Grouped context sections (`Match`, `Camera & UI`, `Editors`).
    for ctx_kind in [
        ui::KeyContext::Match,
        ui::KeyContext::CameraUi,
        ui::KeyContext::Editors,
    ] {
        let specs: Vec<&ui::keys::ActionSpec> = ui::keys::ACTION_REGISTRY
            .iter()
            .filter(|s| s.context == ctx_kind)
            .collect();
        if !specs.iter().any(|s| s.rebindable) {
            continue;
        }
        body.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(3.0),
            margin: UiRect::top(Val::Px(2.0)),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|section| {
            // Section header with Primary / Alt column labels over both halves.
            section
                .spawn((
                    Node {
                        width: Val::Percent(100.0),
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(14.0),
                        padding: UiRect::bottom(Val::Px(2.0)),
                        border: UiRect::bottom(Val::Px(1.0)),
                        ..default()
                    },
                    BorderColor::all(t.ink_border),
                ))
                .with_children(|hdr| {
                    for col_idx in 0..2 {
                        hdr.spawn(Node {
                            flex_grow: 1.0,
                            flex_basis: Val::Px(0.0),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::SpaceBetween,
                            column_gap: Val::Px(6.0),
                            padding: UiRect::horizontal(Val::Px(4.0)),
                            ..default()
                        })
                        .with_children(|half| {
                            half.spawn((
                                Text::new(if col_idx == 0 {
                                    ctx_kind.label().to_uppercase()
                                } else {
                                    String::new()
                                }),
                                t.body_font_px(11.0),
                                TextColor(t.brass),
                                Node {
                                    flex_grow: 1.0,
                                    ..default()
                                },
                            ));
                            for col_label in ["PRIMARY", "ALT"] {
                                half.spawn(Node {
                                    width: Val::Px(92.0),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    flex_shrink: 0.0,
                                    ..default()
                                })
                                .with_children(|lbl| {
                                    lbl.spawn((
                                        Text::new(col_label),
                                        t.body_font_px(10.0),
                                        TextColor(t.ash),
                                    ));
                                });
                            }
                        });
                    }
                });

            // 2-column action rows.
            for pair in specs.chunks(2) {
                section
                    .spawn(Node {
                        width: Val::Percent(100.0),
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(14.0),
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|row| {
                        for spec in pair {
                            let short_label = match spec.label {
                                "Cancel Cast / Pan Camera" => "Cancel / Pan",
                                other => other,
                            };
                            row.spawn((
                                Node {
                                    flex_grow: 1.0,
                                    flex_basis: Val::Px(0.0),
                                    min_width: Val::Px(0.0),
                                    height: Val::Px(26.0),
                                    flex_direction: FlexDirection::Row,
                                    align_items: AlignItems::Center,
                                    justify_content: JustifyContent::SpaceBetween,
                                    column_gap: Val::Px(6.0),
                                    padding: UiRect::horizontal(Val::Px(4.0)),
                                    border: UiRect::bottom(Val::Px(1.0)),
                                    ..default()
                                },
                                BorderColor::all(t.ink_border.with_alpha(0.35)),
                            ))
                            .with_children(|cell| {
                                cell.spawn((
                                    Text::new(short_label),
                                    t.body_font_px(12.0),
                                    TextColor(if spec.rebindable { t.parchment } else { t.ash }),
                                    Node {
                                        flex_grow: 1.0,
                                        flex_shrink: 1.0,
                                        min_width: Val::Px(0.0),
                                        ..default()
                                    },
                                ));
                                if spec.rebindable {
                                    for fam in
                                        [ui::ids::BTN_CONTROLS_BIND_0, ui::ids::BTN_CONTROLS_BIND_1]
                                    {
                                        let Some(bind_id) = fam.named(spec.id) else {
                                            continue;
                                        };
                                        let Some(bn) = snap.nodes.get(&bind_id) else {
                                            continue;
                                        };
                                        let val = bn.value.as_deref().unwrap_or("—");
                                        let capturing = bn.selected;
                                        let unbound = !capturing && val == "—";
                                        let (fill, border, fg, bw, font_px) = if capturing {
                                            (
                                                t.amber.with_alpha(0.22),
                                                t.brass_bright,
                                                t.brass_bright,
                                                2.0,
                                                10.5,
                                            )
                                        } else if unbound {
                                            (
                                                t.void.with_alpha(0.55),
                                                t.ink_border.with_alpha(0.65),
                                                t.ash.with_alpha(0.70),
                                                1.0,
                                                11.5,
                                            )
                                        } else {
                                            (t.slate_panel, t.ink_border, t.parchment, 1.0, 11.5)
                                        };
                                        let mut btn = cell.spawn((
                                            Node {
                                                width: Val::Px(92.0),
                                                height: Val::Px(22.0),
                                                justify_content: JustifyContent::Center,
                                                align_items: AlignItems::Center,
                                                border: UiRect::all(Val::Px(bw)),
                                                flex_shrink: 0.0,
                                                ..default()
                                            },
                                            BackgroundColor(fill),
                                            BorderColor::all(border),
                                            BaseBorder::all(border),
                                            QaTag(bind_id.clone()),
                                            LAYER_MODAL,
                                        ));
                                        if bn.enabled {
                                            btn.insert(Hit::Node(bind_id.clone()));
                                        }
                                        btn.with_children(|bc| {
                                            bc.spawn((
                                                Text::new(val.to_owned()),
                                                t.body_font_px(font_px),
                                                TextColor(fg),
                                                Bind {
                                                    id: bind_id,
                                                    part: Part::Value,
                                                },
                                            ));
                                        });
                                    }
                                } else {
                                    cell.spawn((
                                        Node {
                                            width: Val::Px(190.0),
                                            height: Val::Px(22.0),
                                            justify_content: JustifyContent::Center,
                                            align_items: AlignItems::Center,
                                            border: UiRect::all(Val::Px(1.0)),
                                            flex_shrink: 0.0,
                                            ..default()
                                        },
                                        BackgroundColor(t.void.with_alpha(0.35)),
                                        BorderColor::all(t.ink_border.with_alpha(0.45)),
                                    ))
                                    .with_children(|locked| {
                                        locked.spawn((
                                            Text::new("Esc · Reserved"),
                                            t.body_font_px(11.0),
                                            TextColor(t.ash),
                                        ));
                                    });
                                }
                            });
                        }
                        if pair.len() == 1 {
                            row.spawn(Node {
                                flex_grow: 1.0,
                                flex_basis: Val::Px(0.0),
                                ..default()
                            });
                        }
                    });
            }
        });
    }
}

fn dropdown(root: &mut ChildSpawnerCommands, ctx: &BuildCtx, sel: &QaId, node: Option<&UiNode>) {
    let t = ctx.theme;
    let compact = ctx.compact();
    if sel == &ui::ids::SELECT_LOBBY_MAP.id() {
        if let Some(grid) = ctx.arena_grid {
            arena_picker::show(root, ctx, sel, grid);
        }
        return;
    }
    if matches!(sel.as_str(), "select.combo.lesson" | "select.combo.rune")
        && let Some(lesson) = node
    {
        combos::lesson_grid(root, ctx, sel, lesson);
        return;
    }
    if sel == &ui::ids::SELECT_CRAFT_MAT_PARAM.id()
        && let Some(menu) = ctx.rune_menu.as_ref()
        && let Some(choice) = node
    {
        craft::rune_menu(root, ctx, sel, choice, menu);
        return;
    }
    let Some(raw_anchor) = ctx.ui_rects.get(sel) else {
        return;
    };
    let current = node.and_then(|n| n.value.clone()).unwrap_or_default();
    let opts = (ctx.options)(sel);
    if compact {
        let usable = ctx.usable_viewport();
        let origin = Vec2::new(ctx.safe_area.left, ctx.safe_area.top);
        let anchor = Rect::from_corners(raw_anchor.min - origin, raw_anchor.max - origin);
        let noted = opts.iter().any(|(o, _)| note(sel.as_str(), o).is_some());
        let cols: usize = if noted {
            1
        } else if opts.len() > 16 && usable.x >= 560.0 {
            4
        } else if opts.len() > 10 {
            3
        } else if opts.len() > 4 {
            2
        } else {
            1
        };
        let col_w = if noted { 400.0 } else { 136.0_f32 };
        let drop_w = (cols as f32 * col_w + 12.0).min(usable.x - 12.0);
        let rows = opts.len().div_ceil(cols);
        let est_h = (rows as f32 * 46.0 + 8.0).min(usable.y - 12.0);
        let left = anchor.min.x.clamp(4.0, (usable.x - drop_w - 4.0).max(4.0));
        let top = if anchor.max.y + 2.0 + est_h <= usable.y - 4.0 {
            anchor.max.y + 2.0
        } else {
            (anchor.min.y - est_h - 2.0).clamp(4.0, (usable.y - est_h - 4.0).max(4.0))
        };
        let max_h = (usable.y - top - 4.0).max(48.0);
        let row = opts.iter().position(|(o, _)| *o == current).unwrap_or(0) / cols;
        let scroll = ctx.scroll_or("dropdown", row as f32 * 46.0 - max_h / 2.0);
        root.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(left),
                top: Val::Px(top),
                width: Val::Px(drop_w),
                max_height: Val::Px(max_h),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_content: AlignContent::FlexStart,
                column_gap: Val::Px(2.0),
                row_gap: Val::Px(2.0),
                border: UiRect::all(Val::Px(2.0)),
                padding: UiRect::all(Val::Px(3.0)),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            BackgroundColor(t.slate_panel),
            BorderColor::all(t.brass),
            ZIndex(100),
            LAYER_DROPDOWN,
            ScrollClip("dropdown"),
            scroll,
        ))
        .with_children(|list| {
            let pct = match cols {
                4 => 24.0,
                3 => 32.0,
                2 => 48.5,
                _ => 100.0,
            };
            let menu = super::input::is_menu(sel);
            for (i, (label, enabled)) in opts.into_iter().enumerate() {
                let on = if menu {
                    ctx.menu_cursor == Some(i)
                } else {
                    label == current
                };
                let coming_soon =
                    sel.as_str() == "select.lobby.sudden_death" && is_coming_soon_calamity(&label);
                let tag = book_label(&label).1.map(str::to_owned);
                let line = note(sel.as_str(), &label);
                let display = if sel.as_str().starts_with("select.lobby.spellbook.") {
                    compact_spellbook(&label)
                } else if matches!(
                    sel.as_str(),
                    "select.sandbox.paint_mat" | "select.craft.mat_param"
                ) {
                    ui::keywords::material_display(&label).to_owned()
                } else if sel.as_str() == "select.lobby.sudden_death" {
                    display_sudden_death(&label)
                } else {
                    label.clone()
                };
                list.spawn((
                    Node {
                        width: Val::Percent(pct),
                        min_height: Val::Px(44.0),
                        align_items: if noted {
                            AlignItems::FlexStart
                        } else {
                            AlignItems::Center
                        },
                        flex_direction: if noted {
                            FlexDirection::Column
                        } else {
                            FlexDirection::Row
                        },
                        justify_content: if noted {
                            JustifyContent::Center
                        } else {
                            JustifyContent::FlexStart
                        },
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                    BackgroundColor(if on { t.ink_border } else { Color::NONE }),
                    BorderColor::all(Color::NONE),
                    BaseBorder::all(Color::NONE),
                    Hit::Option {
                        select: sel.clone(),
                        option: label,
                    },
                    LAYER_DROPDOWN,
                ))
                .with_children(|row| {
                    row.spawn((
                        Text::new(display),
                        t.body_font_px(12.0),
                        TextColor(if !enabled {
                            t.ash.with_alpha(0.5)
                        } else if on {
                            t.brass_bright
                        } else if coming_soon {
                            t.ash
                        } else {
                            t.parchment
                        }),
                    ));
                    if let Some(line) = line {
                        row.spawn((Text::new(line), t.body_font_px(11.0), TextColor(t.ash)));
                    }
                    if let Some(tag) = &tag {
                        books::small_tag(row, t, tag);
                    }
                });
            }
        });
        return;
    }
    let anchor = raw_anchor;
    // Open upwards when the anchor is low on screen.
    let below = anchor.max.y < 440.0;
    let two_col = opts.len() > 8;
    let mut n = Node {
        position_type: PositionType::Absolute,
        left: Val::Px(if two_col {
            anchor.min.x.clamp(4.0, 1280.0 - 292.0)
        } else {
            anchor.min.x
        }),
        min_width: Val::Px(if two_col {
            280.0
        } else {
            anchor.width().max(160.0)
        }),
        flex_direction: if two_col {
            FlexDirection::Row
        } else {
            FlexDirection::Column
        },
        border: UiRect::all(Val::Px(1.0)),
        padding: UiRect::all(Val::Px(2.0)),
        ..default()
    };
    if below {
        n.top = Val::Px(anchor.max.y + 2.0);
    } else {
        n.bottom = Val::Px(720.0 - anchor.min.y + 2.0);
    }
    let spawn_opt = |col: &mut ChildSpawnerCommands, label: String, enabled: bool| {
        let on = label == current;
        let coming_soon =
            sel.as_str() == "select.lobby.sudden_death" && is_coming_soon_calamity(&label);
        let tag = book_label(&label).1.map(str::to_owned);
        let line = note(sel.as_str(), &label);
        let display = if sel.as_str().starts_with("select.lobby.spellbook.") {
            compact_spellbook(&label)
        } else if matches!(
            sel.as_str(),
            "select.sandbox.paint_mat" | "select.craft.mat_param"
        ) {
            ui::keywords::material_display(&label).to_owned()
        } else if sel.as_str() == "select.lobby.sudden_death" {
            display_sudden_death(&label)
        } else {
            label.clone()
        };
        col.spawn((
            Node {
                padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: if line.is_some() {
                    FlexDirection::Column
                } else {
                    FlexDirection::Row
                },
                ..default()
            },
            BackgroundColor(if on { t.ink_border } else { Color::NONE }),
            BorderColor::all(Color::NONE),
            BaseBorder::all(Color::NONE),
            Hit::Option {
                select: sel.clone(),
                option: label,
            },
            LAYER_DROPDOWN,
        ))
        .with_children(|row| {
            row.spawn((
                Text::new(display),
                t.body_font(1.0),
                TextColor(if !enabled {
                    t.ash.with_alpha(0.5)
                } else if on {
                    t.brass_bright
                } else if coming_soon {
                    t.ash
                } else {
                    t.parchment
                }),
            ));
            if let Some(line) = line {
                row.spawn((
                    Text::new(line),
                    TextLayout::no_wrap(),
                    t.body_font_px(13.0),
                    TextColor(t.ash),
                ));
            }
            if let Some(tag) = &tag {
                books::small_tag(row, t, tag);
            }
        });
    };
    let long = opts.len() > 20;
    let mut start = 0.;
    if long {
        let height = if below {
            720. - anchor.max.y - 10.
        } else {
            anchor.min.y - 10.
        }
        .min(420.);
        n.max_height = Val::Px(height);
        n.overflow = Overflow::scroll_y();
        // Open at the current choice. A row is 30 px high.
        let index = opts.iter().position(|(o, _)| *o == current).unwrap_or(0);
        start = (index % opts.len().div_ceil(2)) as f32 * 30. - height / 2.;
    }
    let mut menu = root.spawn((
        n,
        BackgroundColor(t.slate_panel),
        BorderColor::all(t.brass),
        ZIndex(100),
        LAYER_DROPDOWN,
    ));
    if long {
        menu.insert((ScrollClip("dropdown"), ctx.scroll_or("dropdown", start)));
    }
    menu.with_children(|list| {
        if two_col {
            let split = opts.len().div_ceil(2);
            let mut it = opts.into_iter();
            let left: Vec<_> = it.by_ref().take(split).collect();
            let right: Vec<_> = it.collect();
            for col_opts in [left, right] {
                list.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        min_width: Val::Px(136.0),
                        ..default()
                    },
                    LAYER_DROPDOWN,
                ))
                .with_children(|col| {
                    for (label, enabled) in col_opts {
                        spawn_opt(col, label, enabled);
                    }
                });
            }
        } else {
            for (label, enabled) in opts {
                spawn_opt(list, label, enabled);
            }
        }
    });
}

fn is_danger(s: &str) -> bool {
    [
        "forfeit.confirm",
        "leave",
        "kick",
        "discard.confirm",
        "canvas.replace.confirm",
        "profile.confirm_replace",
        "profile.confirm_fresh",
        "profile.start_fresh",
        "profile.replace",
        "exit",
    ]
    .iter()
    .any(|d| s.contains(d))
}

/// Frame colours of an actionable widget.
pub(super) fn frame_colors(t: &Theme, id: &QaId, n: &UiNode) -> (Color, Color) {
    let s = id.as_str();
    let danger = is_danger(s);
    let primary = matches!(
        s,
        "btn.title.quick_duel"
            | "btn.craft.duel"
            | "btn.craft.combos"
            | "btn.craft.rail_combos"
            | "btn.combo.use"
            | "btn.lobby.start_match"
            | "btn.create.confirm"
            | "btn.join.confirm"
            | "btn.import.confirm"
            | "btn.post.rematch"
            | "btn.party.play"
    );
    let is_apex_card =
        (s.starts_with("card.craft.rune.") || s.starts_with("slot.craft.rune.")) && apex(n);
    let gold = is_apex_card
        || (s.starts_with("tab.craft.spell.") && ultimate(n))
        || s == "filter.craft.category.ultimate";
    let fill = if !n.enabled {
        t.slate_bg
    } else if s == "btn.lobby.start_match" {
        t.slate_panel.mix(&t.brass, 0.16)
    } else if gold {
        if n.selected {
            t.slate_panel.mix(&t.brass, 0.28)
        } else {
            t.slate_panel.mix(&t.brass, 0.14)
        }
    } else if s == "btn.lobby.leave"
        || s == "btn.lobby.open_craft"
        || s == "btn.lobby.open_wardrobe"
    {
        t.slate_bg.mix(&t.slate_panel, 0.65)
    } else if n.selected {
        t.ink_border
    } else {
        t.slate_panel
    };
    let border = if !n.enabled {
        if is_apex_card {
            t.brass.with_alpha(0.45)
        } else {
            t.ink_border
        }
    } else if s == "btn.lobby.start_match" {
        t.brass_bright
    } else if gold {
        if n.selected || is_apex_card {
            t.brass_bright
        } else {
            t.brass
        }
    } else if s == "btn.lobby.toggle_ready" {
        if n.selected { t.acid } else { t.brass }
    } else if s == "btn.lobby.leave" {
        t.crimson.with_alpha(0.55)
    } else if n.selected {
        t.brass
    } else if danger {
        t.crimson
    } else if primary {
        t.brass
    } else {
        t.ink_border
    };
    (fill, border)
}

pub(super) fn text_color(t: &Theme, n: &UiNode) -> Color {
    if !n.enabled {
        t.ash.with_alpha(0.55)
    } else if n.selected {
        t.brass_bright
    } else {
        t.parchment
    }
}

/// Semantic colour of a badge/readout value.
fn status_color(t: &Theme, id: &QaId, n: &UiNode) -> Color {
    let v = n.value.as_deref().unwrap_or("").to_ascii_lowercase();
    let s = id.as_str();
    if n.error_text.is_some() || v.starts_with("fail") || v == "not ready" || s.contains("warn") {
        t.crimson
    } else if v.starts_with("pass") || v == "ready" || n.selected {
        t.acid
    } else if v.contains("p2p") || v.contains("reconnect") {
        t.amber
    } else if v.contains("relay") {
        t.cyan
    } else if v.contains("local") {
        t.ash
    } else {
        t.parchment
    }
}

fn dim_alpha(c: Color, factor: f32) -> Color {
    c.with_alpha(c.alpha() * factor)
}

/// One node's widget. `live = false` draws it without tags or hit areas.
pub fn widget(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) {
    widget_styled(p, ctx, id, n, live, false);
}

fn widget_styled(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
    dim: bool,
) {
    let t = ctx.theme;
    let actionable = ui::walk::is_actionable(id, n.role);
    let mut e = match n.role {
        Role::Button
        | Role::Tool
        | Role::Tab
        | Role::Slot
        | Role::Card
        | Role::Toggle
        | Role::Hold => button_like(p, ctx, id, n, dim),
        Role::Swatch => swatch(p, ctx, id, n),
        Role::TextInput
            if matches!(
                id.as_str(),
                "input.craft.book_name" | "input.craft.spell_name"
            ) =>
        {
            craft::name_field(p, ctx, id, n)
        }
        Role::TextInput => text_input(p, ctx, id, n),
        Role::Select => select(p, ctx, id, n),
        Role::Slider => slider(p, ctx, id, n, live),
        Role::Canvas if id.as_str() == "canvas.wardrobe.preview" => {
            super::wardrobe_preview::spawn(p, ctx, id, n, live)
        }
        Role::Canvas => canvas(p, ctx, id, n, live),
        Role::Meter => meter(p, ctx, id, n),
        Role::Error => error(p, ctx, id, n),
        Role::Toast if id.as_str() == "hud.toast.callout" => readout(p, ctx, id, n),
        Role::Toast => toast(p, ctx, id, n),
        Role::List | Role::Panel => {
            if matches!(id.as_str(), "panel.post.cast_log" | "panel.replay.cast_log") {
                super::replay::spawn_cast_log_panel(p, ctx, id, n)
            } else {
                heading(p, ctx, id, n, dim)
            }
        }
        Role::Readout | Role::Badge | Role::Hud | Role::Screen | Role::Modal => {
            readout(p, ctx, id, n)
        }
    };
    // At the right end of the filter row: the row above has no room beside a rune's own controls.
    if !ctx.compact() && id.as_str() == "btn.craft.move_left" {
        e.entry::<Node>()
            .and_modify(|mut node| node.margin.left = Val::Auto);
    }
    // Canvases tag their own image entity (so `bounds` is the pixel area).
    if let Some(layer) = live
        && n.role != Role::Canvas
    {
        e.insert((QaTag(id.clone()), layer));
        // An unaffordable preview stays disabled. Route the tap to the
        // model's rejection feedback, the same path as pressing K.
        if actionable && (n.enabled || *id == ui::ids::BTN_COMBO_USE.id()) {
            e.insert(Hit::Node(id.clone()));
        } else if actionable {
            e.insert(Hit::Blocker);
        }
    }
    if ctx.suggested.as_deref() == Some(id.as_str()) {
        e.with_children(|card| craft::corners(card, t.amber));
    }
}

/// Pass the gold action from Mark Ready to Start Match as the room becomes ready.
fn lobby_action(id: &str, n: &UiNode) -> bool {
    n.enabled && (id == "btn.lobby.start_match" || (id == "btn.lobby.toggle_ready" && !n.selected))
}

fn button_like<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    dim: bool,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let s = id.as_str();
    let compact = ctx.compact();
    if s.starts_with("btn.craft.tune_") {
        return craft::stepper(p, ctx, n);
    }
    let is_forge = s.contains(".craft.");
    let next = lobby_action(s, n);
    let use_plate = next
        || is_forge
        || s.starts_with("btn.combo.")
        || s == "btn.share.spell"
        || s.starts_with("btn.anvil.")
        || (s == "btn.party.open" && ctx.forge)
        || s == "btn.party.play";
    let gilded = next
        || n.enabled
            && matches!(
                s,
                "btn.craft.save_back" | "btn.combo.use" | "btn.anvil.save" | "btn.party.play"
            );
    if !compact {
        if s.starts_with("card.craft.rune.") {
            return craft::ingredient(p, ctx, n);
        }
        if s.starts_with("slot.craft.rune.") {
            return craft::socket(p, ctx, id, n);
        }
    }
    // Slingshot `× Cancel` pill in CompactTouch (mobile spec §3.3).
    if compact && s == "btn.hud.touch.cancel_cast" {
        let mut e = p.spawn((
            Node {
                min_width: Val::Px(96.0),
                min_height: Val::Px(44.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                border: UiRect::all(Val::Px(2.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(t.void.mix(&t.crimson, 0.22).with_alpha(0.94)),
            BorderColor::all(t.crimson),
            BaseBorder::all(t.crimson),
        ));
        e.with_children(|b| {
            b.spawn((
                Text::new(n.label.clone()),
                t.body_font_px(14.0),
                TextColor(t.parchment),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
        });
        return e;
    }
    // Collapsible `Match Rules` drawer header (U2 §2): clean chevron + collapsed 1-line summary.
    if s == "btn.lobby.toggle_rules" {
        let border = if n.selected { t.brass } else { t.ink_border };
        let fill = if n.selected {
            t.slate_panel
        } else {
            t.slate_bg.mix(&t.slate_panel, 0.55)
        };
        let mut e = p.spawn((
            Node {
                width: Val::Percent(100.0),
                min_height: if compact { Val::Px(44.0) } else { Val::Auto },
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Stretch,
                row_gap: Val::Px(if compact { 2.0 } else { 3.0 }),
                padding: if compact {
                    UiRect::axes(Val::Px(8.0), Val::Px(4.0))
                } else {
                    UiRect::axes(Val::Px(10.0), Val::Px(6.0))
                },
                border: UiRect::all(Val::Px(1.0)),
                margin: UiRect::top(Val::Px(if compact { 2.0 } else { 4.0 })),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(border),
            BaseBorder::all(border),
        ));
        e.with_children(|b| {
            b.spawn(Node {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|hdr| {
                hdr.spawn((
                    Text::new(n.label.clone()),
                    if compact {
                        t.body_font_px(13.0)
                    } else {
                        t.body_font(1.0)
                    },
                    TextColor(if n.selected {
                        t.brass_bright
                    } else {
                        t.parchment
                    }),
                    Bind {
                        id: id.clone(),
                        part: Part::Label,
                    },
                ));
                if n.selected {
                    hdr.spawn((
                        Node {
                            width: Val::Px(10.0),
                            height: Val::Px(7.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        ImageNode::new(t.down_arrow.clone()).with_color(t.brass),
                    ));
                } else {
                    hdr.spawn((
                        Node {
                            width: Val::Px(7.0),
                            height: Val::Px(10.0),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        ImageNode::new(t.active_arrow.clone()).with_color(t.brass),
                    ));
                }
            });
            if !n.selected
                && let Some(summary) = &n.value
            {
                b.spawn((
                    Text::new(summary.clone()),
                    if compact {
                        t.body_font_px(11.0)
                    } else {
                        t.body_font(0.75)
                    },
                    TextColor(t.ash),
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
            }
        });
        return e;
    }

    let (mut fill, mut border) = frame_colors(t, id, n);
    let seat_color = s
        .strip_prefix("btn.lobby.team.")
        .and_then(|i| i.parse::<usize>().ok())
        .map(|i| t.player_color(i));
    let wide = (!compact && s.starts_with("btn.pause."))
        || s.starts_with("list.wardrobe.preset.")
        || s.starts_with("tab.wardrobe.slot.");
    let outfit = s
        .strip_prefix("list.wardrobe.preset.")
        .and_then(|id| t.wardrobe_icons.get(id));
    let card = matches!(n.role, Role::Card | Role::Slot);
    let hero_lobby = s == "btn.lobby.start_match";
    let ready_lobby = s == "btn.lobby.toggle_ready";
    let is_craft_spell_tab = s.starts_with("tab.craft.spell.") || s == "tab.craft.utility";
    let is_craft_util_btn = s.starts_with("btn.craft.util.");
    let border_w = if n.selected || (hero_lobby && n.enabled) {
        2.0
    } else {
        1.0
    };
    let mut node = Node {
        flex_direction: if card {
            FlexDirection::Column
        } else {
            FlexDirection::Row
        },
        align_items: if card {
            AlignItems::FlexStart
        } else {
            AlignItems::Center
        },
        justify_content: if compact && !card {
            JustifyContent::Center
        } else {
            JustifyContent::FlexStart
        },
        column_gap: Val::Px(if compact || is_craft_spell_tab {
            5.0
        } else {
            8.0
        }),
        min_width: if compact { Val::Px(44.0) } else { Val::Auto },
        min_height: if compact { Val::Px(44.0) } else { Val::Auto },
        padding: if compact {
            if hero_lobby {
                UiRect::axes(Val::Px(12.0), Val::Px(6.0))
            } else {
                UiRect::axes(Val::Px(8.0), Val::Px(4.0))
            }
        } else if is_craft_spell_tab || is_craft_util_btn {
            UiRect::axes(Val::Px(6.0), Val::Px(4.0))
        } else if hero_lobby {
            UiRect::axes(Val::Px(16.0), Val::Px(8.0))
        } else if ready_lobby {
            UiRect::axes(Val::Px(12.0), Val::Px(7.0))
        } else {
            UiRect::axes(Val::Px(10.0), Val::Px(5.0))
        },
        border: UiRect::all(Val::Px(border_w)),
        // Buttons keep their one-line label; read-outs and badges are what wrap in a full row.
        flex_shrink: 0.0,
        ..default()
    };
    if compact && s == "btn.hud.follow" {
        node.width = Val::Px(FOLLOW_WIDTH);
    }
    if compact && (s.starts_with("toggle.sandbox.") || s.starts_with("btn.sandbox.")) {
        node.width = Val::Percent(100.0);
        node.column_gap = Val::Px(3.0);
        node.padding = UiRect::axes(Val::Px(3.0), Val::Px(4.0));
    }
    if card {
        node.width = Val::Px(if n.role == Role::Slot { 118.0 } else { 158.0 });
        node.min_height = Val::Px(52.0);
        node.padding = UiRect::axes(Val::Px(6.0), Val::Px(3.0));
    }
    if s.starts_with("tab.craft.spell.") {
        node.flex_basis = Val::Px(0.0);
        node.flex_grow = 1.0;
        node.justify_content = JustifyContent::Center;
    }
    if outfit.is_some() {
        node.width = Val::Auto;
        node.flex_direction = FlexDirection::Row;
        node.align_items = AlignItems::Center;
        node.column_gap = Val::Px(14.0);
    }
    if wide {
        node.align_self = AlignSelf::Stretch;
    }
    if n.role == Role::Tab && !wide {
        node.border = UiRect {
            left: Val::Px(1.0),
            right: Val::Px(1.0),
            top: Val::Px(if n.selected { 2.0 } else { 1.0 }),
            bottom: Val::Px(if n.selected { 0.0 } else { 1.0 }),
        };
    }
    if seat_color.is_some() {
        node.border = UiRect {
            left: Val::Px(3.0),
            top: Val::Px(border_w),
            right: Val::Px(border_w),
            bottom: Val::Px(border_w),
        };
    }
    if is_forge && !compact {
        if s == "btn.craft.duel" || (gilded && ctx.combo.is_none()) {
            node.min_height = Val::Px(36.);
        }
        if s == "btn.craft.duel" {
            node.margin = UiRect::left(Val::Auto);
        }
        if s == "btn.craft.paint_item" {
            // Allow a long custom icon name to wrap inside this button when the
            // adjustment row is free; while rune controls share the row, omit
            // the icon's value (kept in its tooltip) so everything stays on one row.
            node.max_width = Val::Px(210.);
            if ctx.forge_adjusting {
                node.column_gap = Val::Px(5.);
            }
        }
        if ctx.forge_adjusting
            && matches!(
                s,
                "btn.craft.clear_spell" | "btn.craft.try_swap" | "btn.craft.paint_item"
            )
        {
            node.padding = UiRect::axes(Val::Px(7.), Val::Px(5.));
        }
        if s.starts_with("filter.craft.category.") {
            node.padding = UiRect::axes(Val::Px(8.), Val::Px(5.));
        } else if s.starts_with("tab.craft.spell.") || s == "tab.craft.utility" {
            node.min_height = Val::Px(36.);
            // The points below the number fit into the same height.
            let points = n.value.is_some() && s != "tab.craft.utility";
            node.padding = UiRect::axes(Val::Px(6.), Val::Px(if points { 1. } else { 3. }));
        } else if wide {
            node.height = Val::Px(34.);
            node.padding = UiRect::axes(Val::Px(9.), Val::Px(4.));
        }
        if n.error_text.is_none() {
            border = Color::NONE;
        }
    }
    let empty_slot = n.role == Role::Slot && n.label.starts_with('(');
    if dim {
        fill = dim_alpha(fill, 0.40);
        border = dim_alpha(border, 0.40);
    }
    let border_color = match seat_color {
        Some(ac) => BorderColor {
            left: ac,
            top: border,
            right: border,
            bottom: border,
        },
        None => BorderColor::all(border),
    };
    let mut e = p.spawn((
        node,
        BackgroundColor(if empty_slot { t.slate_bg } else { fill }),
        border_color,
        BaseBorder {
            all: border,
            left: seat_color,
        },
    ));
    if use_plate {
        let plate = if gilded {
            t.metal.plate(Finish::Action)
        } else if s == "btn.craft.duel" && n.enabled {
            t.metal.plate(Finish::Selected)
        } else {
            craft::trim(t, n, false)
        };
        e.insert((plate, BackgroundColor(Color::NONE)));
    }
    e.with_children(|b| {
        if s.starts_with("tab.craft.spell.") {
            craft::tab_status(b, t, n);
        }
        if let Some(portrait) = outfit {
            b.spawn((
                Node {
                    width: Val::Px(44.0),
                    height: Val::Px(40.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ImageNode::new(portrait.clone()),
            ));
        }
        if n.role == Role::Toggle {
            // A wax-seal checkbox.
            b.spawn((
                Node {
                    width: Val::Px(14.0),
                    height: Val::Px(14.0),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(if n.selected {
                    if ready_lobby { t.acid } else { t.brass }
                } else {
                    t.void
                }),
                BorderColor::all(if ready_lobby && n.selected {
                    t.acid
                } else {
                    t.brass
                }),
            ));
        }
        let star = (s.starts_with("tab.craft.spell.") && ultimate(n))
            || s == "filter.craft.category.ultimate";
        let mut label_color = if gilded {
            t.void
        } else if is_forge
            && (n.selected || matches!(s, "btn.craft.duel" | "btn.craft.try_swap"))
            && !star
            && n.enabled
        {
            t.cyan
        } else if empty_slot {
            t.ash
        } else if star || (n.enabled && (hero_lobby || (card && apex(n)))) {
            t.brass_bright
        } else if s == "btn.lobby.leave" {
            t.ash
        } else if let Some(pc) = seat_color {
            // Keep lobby seat names crisp even when guests cannot edit teams (`!n.enabled`).
            if n.label.ends_with(" (You)") {
                pc
            } else {
                t.parchment
            }
        } else {
            text_color(t, n)
        };
        if dim {
            label_color = dim_alpha(label_color, 0.40);
        }
        let shown_label = display_button_label(id, n, compact);
        let label_font = if is_craft_spell_tab {
            t.body_font_px(12.0)
        } else if compact || is_craft_util_btn || s.starts_with("filter.craft.category.") {
            t.body_font_px(13.0)
        } else {
            t.body_font(1.0)
        };
        if let Some(index) = s
            .strip_prefix("tab.craft.spell.")
            .and_then(|v| v.parse::<usize>().ok())
            && let art = craft::book_icon(ctx, index)
            && (art.is_some() || n.value.is_some())
        {
            if let Some(art) = art {
                item_image(b, art, 18., 1.);
            }
            if star {
                item_image(b, &t.rune_apex, 9., 1.);
            }
            b.spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                ..default()
            })
            .with_children(|b| {
                let points = n.value.is_some();
                b.spawn((
                    Text::new((index + 1).to_string()),
                    t.body_font_px(if points { 13. } else { 15. }),
                    TextColor(label_color),
                ));
                // Over budget: what this spell costs.
                if points {
                    b.spawn((
                        Text::new(value_text(id, n)),
                        TextLayout::no_wrap(),
                        t.body_font_px(11.),
                        TextColor(t.amber),
                        Bind {
                            id: id.clone(),
                            part: Part::Value,
                        },
                    ));
                }
            });
        } else {
            if s == "btn.craft.paint_item"
                && let Some(art) = ctx.anvil_textures.selected_item()
            {
                item_image(b, art, 20., 1.);
            }
            if s.starts_with("filter.craft.category.") {
                filter_icon(b, t, id);
            } else if star {
                let star_tint = if dim {
                    dim_alpha(t.brass_bright, 0.40)
                } else {
                    t.brass_bright
                };
                b.spawn((
                    Node {
                        width: Val::Px(10.0),
                        height: Val::Px(10.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ImageNode::new(t.rune_apex.clone()).with_color(star_tint),
                ));
            }
            b.spawn((
                Text::new(shown_label),
                label_font,
                TextColor(label_color),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
        }
        let hide_paint_val = !compact && ctx.forge_adjusting && s == "btn.craft.paint_item";
        if n.value.is_some() && !s.starts_with("tab.craft.spell.") && !hide_paint_val {
            let shown_val = value_text(id, n);
            if !shown_val.is_empty() {
                let mut val_color = if next {
                    t.void
                } else if ready_lobby {
                    if n.selected { t.acid } else { t.parchment }
                } else if s.starts_with("slot.craft.rune.") && shown_val == "Idle" {
                    t.amber
                } else if s == "btn.settings.touch_controls" {
                    if n.selected { t.cyan } else { t.brass_bright }
                } else {
                    seat_color.unwrap_or(t.ash)
                };
                if dim {
                    val_color = dim_alpha(val_color, 0.40);
                }
                b.spawn((
                    Text::new(shown_val),
                    if compact {
                        t.body_font_px(if ready_lobby { 13.0 } else { 11.0 })
                    } else {
                        t.body_font(if ready_lobby { 1.0 } else { 0.75 })
                    },
                    TextColor(val_color),
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
            }
        }
    });
    e
}

fn swatch<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let s = id.as_str();
    let color = if let Some(i) = s
        .strip_prefix("palette.wardrobe.color.")
        .and_then(|i| i.parse::<usize>().ok())
    {
        t.wardrobe_palette().get(i).copied().unwrap_or(t.ash)
    } else if s.starts_with("palette.wardrobe.custom.") {
        n.value
            .as_deref()
            .and_then(super::theme::hex)
            .unwrap_or(t.slate_bg)
    } else {
        t.material(&n.label)
    };
    let border = if n.selected {
        t.brass_bright
    } else {
        t.ink_border
    };
    p.spawn((
        Node {
            width: Val::Px(26.0),
            height: Val::Px(26.0),
            border: UiRect::all(Val::Px(if n.selected { 3.0 } else { 1.0 })),
            ..default()
        },
        BackgroundColor(color),
        BorderColor::all(border),
        BaseBorder::all(border),
    ))
}

fn labelled<'a>(p: &'a mut ChildSpawnerCommands, ctx: &BuildCtx, n: &UiNode) -> EntityCommands<'a> {
    let t = ctx.theme;
    let mut e = p.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(2.0),
        ..default()
    });
    e.with_children(|c| {
        c.spawn((
            Text::new(n.label.clone()),
            t.body_font(0.75),
            TextColor(t.ash),
        ));
    });
    e
}

/// Nodes whose value/input text is a room code, share code, or hex string rendered in crisp
/// monospace (`Theme::mono_font`) so `2/Z`, `0/O`, and `1/I/L` are unmistakable.
fn is_code_node(s: &str) -> bool {
    matches!(
        s,
        "badge.lobby.room_code"
            | "input.join.room_code"
            | "badge.party.code"
            | "readout.party.code"
            | "input.party.code"
            | "readout.share.code"
            | "input.import.code"
            | "readout.p2p.invite_link"
            | "readout.p2p.answer_code"
            | "input.p2p.invite_code"
            | "input.p2p.answer_code"
            | "input.wardrobe.hex"
            | "input.anvil.hex"
    )
}

fn text_input<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let compact = ctx.compact();
    let code_font = is_code_node(id.as_str());
    let focused = ctx.focus == Some(id);
    let border = if focused {
        t.brass_bright
    } else {
        t.ink_border
    };
    let value = n.value.clone().unwrap_or_default();
    let shown = input_text(&value, focused);
    if compact {
        let mut outer = p.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(1.0),
            min_width: Val::Px(150.0),
            min_height: Val::Px(44.0),
            width: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            flex_shrink: 0.,
            ..default()
        });
        outer.with_children(|c| {
            c.spawn((
                Text::new(n.label.clone()),
                t.body_font_px(11.0),
                TextColor(t.ash),
            ));
            c.spawn((
                Node {
                    width: Val::Percent(100.0),
                    min_height: Val::Px(30.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(if focused { 2.0 } else { 1.0 })),
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(t.void),
                BorderColor::all(border),
            ))
            .with_children(|b| {
                b.spawn((
                    Text::new(shown),
                    TextLayout::default(),
                    if code_font {
                        t.mono_font(13.0)
                    } else {
                        t.body_font_px(14.0)
                    },
                    TextColor(if n.enabled { t.parchment } else { t.ash }),
                    Bind {
                        id: id.clone(),
                        part: Part::Input,
                    },
                ));
            });
        });
        outer.insert(BaseBorder::all(border));
        return outer;
    }
    let map_field = matches!(
        id.as_str(),
        "input.canvas.name" | "input.canvas.width" | "input.canvas.height"
    );
    let mut outer = labelled(p, ctx, n);
    outer.with_children(|c| {
        c.spawn((
            Node {
                min_width: Val::Px(if map_field { 0. } else { 220.0 }),
                max_width: if map_field {
                    Val::Percent(100.)
                } else {
                    Val::Auto
                },
                min_height: Val::Px(30.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(if focused { 2.0 } else { 1.0 })),
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(t.void),
            BorderColor::all(border),
        ))
        .with_children(|b| {
            b.spawn((
                Text::new(shown),
                if code_font {
                    t.mono_font(15.0)
                } else if map_field {
                    t.body_font_px(13.)
                } else {
                    t.body_font(1.0)
                },
                Node {
                    max_width: if map_field {
                        Val::Percent(100.)
                    } else {
                        Val::Auto
                    },
                    ..default()
                },
                if map_field {
                    TextLayout::linebreak(bevy::text::LineBreak::AnyCharacter)
                } else {
                    TextLayout::default()
                },
                TextColor(if n.enabled { t.parchment } else { t.ash }),
                Bind {
                    id: id.clone(),
                    part: Part::Input,
                },
            ));
        });
    });
    outer.insert(BaseBorder::all(border));
    outer
}

/// Input text as drawn: long codes are elided from the left with pure ASCII `"..."` (never
/// `U+2026`, which renders as tofu in `FiraMono-subset` / `PixelifySans`); focused shows a caret.
pub fn input_text(value: &str, focused: bool) -> String {
    const MAX: usize = 44;
    let n = value.chars().count();
    let mut s: String = if n > MAX {
        let tail: String = value.chars().skip(n - (MAX - 3)).collect();
        format!("...{tail}")
    } else {
        value.to_owned()
    };
    if focused {
        s.push('_');
    }
    s
}

fn select<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let compact = ctx.compact();
    let open = ctx.open_select == Some(id);
    let focused = ctx.focus == Some(id);
    let (fill, mut border) = frame_colors(t, id, n);
    if open || focused {
        border = t.brass_bright;
    }
    let lobby_row = id.as_str().starts_with("select.lobby.spellbook.");
    let split = id.as_str() == "select.craft.mat_param" && n.label == "Split";
    // The two share a narrow column: half of it has to do on the smallest phone. The mode's name stays on one line, and
    // the map's wraps between its words.
    let one_line = id.as_str() == "select.lobby.play_style";
    let narrow = one_line || id.as_str() == "select.lobby.map";
    if compact || split {
        let short_label = match id.as_str() {
            "select.create.visibility" => "Visibility",
            "select.lobby.turn_timer" => "Turn",
            "select.lobby.retreat_timer" => "Retreat",
            "select.lobby.sudden_death" => "Sudden Death",
            "select.lobby.sd_round" => "SD Round",
            "select.lobby.llm_think" => "LLM Think",
            "select.sandbox.paint_mat" => "Paint",
            "select.craft.mat_param" if n.label != "Bound Material" => n.label.as_str(),
            "select.craft.mat_param" => "Material",
            _ => n.label.as_str(),
        };
        let mut outer = p.spawn((
            Node {
                min_width: Val::Px(match (lobby_row, narrow) {
                    (true, _) => 54.0,
                    (_, true) => 76.0,
                    _ => 88.0,
                }),
                min_height: Val::Px(44.0),
                width: if compact {
                    Val::Percent(100.)
                } else {
                    Val::Px(94.)
                },
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                padding: UiRect::axes(
                    Val::Px(match (lobby_row, narrow) {
                        (true, _) => 4.0,
                        (_, true) => 5.0,
                        _ => 7.0,
                    }),
                    Val::Px(2.0),
                ),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: if lobby_row { 1.0 } else { 0.0 },
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(border),
            BaseBorder::all(border),
        ));
        outer.with_children(|c| {
            if !lobby_row {
                c.spawn((
                    Text::new(short_label),
                    t.body_font_px(11.0),
                    TextColor(t.ash),
                ));
            }
            c.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                column_gap: Val::Px(if narrow { 2.0 } else { 6.0 }),
                ..default()
            })
            .with_children(|b| {
                b.spawn((
                    Text::new(truncate_chars(&value_text(id, n), 16)),
                    if one_line {
                        TextLayout::no_wrap()
                    } else {
                        TextLayout::default()
                    },
                    t.body_font_px(if narrow { 11.0 } else { 12.0 }),
                    TextColor(text_color(t, n)),
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
                b.spawn((
                    Text::new(if open { "^" } else { "v" }),
                    t.body_font_px(12.0),
                    TextColor(t.brass),
                ));
            });
        });
        return outer;
    }
    let mut outer = if lobby_row {
        p.spawn(Node::default())
    } else {
        labelled(p, ctx, n)
    };
    outer.with_children(|c| {
        c.spawn((
            Node {
                min_width: Val::Px(if lobby_row { 170.0 } else { 140.0 }),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::SpaceBetween,
                column_gap: Val::Px(10.0),
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(border),
        ))
        .with_children(|b| {
            b.spawn((
                Text::new(value_text(id, n)),
                t.body_font(1.0),
                TextColor(text_color(t, n)),
                Bind {
                    id: id.clone(),
                    part: Part::Value,
                },
            ));
            b.spawn((
                Text::new(if open { "^" } else { "v" }),
                t.body_font(1.0),
                TextColor(t.brass),
            ));
        });
    });
    outer.insert(BaseBorder::all(border));
    outer
}

/// Visual state of one discrete segment inside a `Role::Slider` track (P2-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderSegStyle {
    /// Unlit track segment (`slate_panel`).
    Empty,
    /// Lit filled bar below the active value (`brass`).
    Filled,
    /// Bright active thumb bar (`brass_bright`).
    Head,
}

/// Computes the visual style of segment `seg_idx` on a slider. When the slider's value is `"0"`,
/// strictly renders **0 lit gold bars** so muted/zeroed channels read visually empty (P2-3).
pub fn slider_segment_style(
    selected_idx: Option<usize>,
    selected_value: &str,
    seg_idx: usize,
) -> SliderSegStyle {
    if selected_value.trim() == "0" {
        return SliderSegStyle::Empty;
    }
    match selected_idx {
        Some(a) if seg_idx == a => SliderSegStyle::Head,
        Some(a) if seg_idx < a => SliderSegStyle::Filled,
        _ => SliderSegStyle::Empty,
    }
}

fn slider<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let compact = ctx.compact();
    let focused = ctx.focus == Some(id);
    let timeline = compact && *id == ui::ids::SLIDER_REPLAY_TIMELINE.id();
    let compact_audio = compact
        && id.as_str().starts_with("slider.settings.")
        && id.as_str() != "slider.settings.outline_width";
    let opts = (ctx.options)(id);
    let value = n.value.clone().unwrap_or_default();
    let at = opts.iter().position(|(o, _)| *o == value);
    // Wraps: label and value on one line, the track below it in narrow rails.
    let mut outer = p.spawn(Node {
        // Reserve the label, two gaps, the 120 px track and all of "100%".
        // The transport can wrap between controls, never inside this slider.
        min_width: if timeline { Val::Px(224.) } else { Val::Auto },
        width: if timeline {
            Val::Percent(43.0)
        } else if compact {
            Val::Percent(100.0)
        } else {
            Val::Auto
        },
        min_height: if compact { Val::Px(44.0) } else { Val::Auto },
        flex_direction: FlexDirection::Row,
        flex_wrap: if compact {
            FlexWrap::NoWrap
        } else {
            FlexWrap::Wrap
        },
        align_items: AlignItems::Center,
        column_gap: Val::Px(if compact_audio || timeline {
            6.0
        } else if compact {
            8.0
        } else {
            10.0
        }),
        row_gap: Val::Px(4.0),
        flex_shrink: 0.0,
        ..default()
    });
    outer.with_children(|c| {
        c.spawn((
            Text::new(n.label.clone()),
            if compact_audio {
                t.body_font_px(12.0)
            } else if compact {
                t.body_font_px(13.0)
            } else {
                t.body_font(1.0)
            },
            TextColor(t.parchment),
            Node {
                min_width: Val::Px(if compact_audio {
                    62.0
                } else if timeline {
                    54.0
                } else if compact {
                    86.0
                } else {
                    110.0
                }),
                ..default()
            },
        ));
        c.spawn((
            Node {
                flex_basis: Val::Px(if compact_audio {
                    96.0
                } else if compact {
                    180.0
                } else {
                    240.0
                }),
                flex_grow: 1.0,
                min_width: Val::Px(if compact_audio {
                    80.0
                } else if compact {
                    120.0
                } else {
                    150.0
                }),
                max_width: Val::Px(320.0),
                height: Val::Px(if compact_audio {
                    30.0
                } else if compact {
                    32.0
                } else {
                    18.0
                }),
                flex_direction: FlexDirection::Row,
                border: UiRect::all(Val::Px(1.0)),
                padding: UiRect::all(Val::Px(2.0)),
                column_gap: Val::Px(1.0),
                ..default()
            },
            BackgroundColor(t.void),
            BorderColor::all(if focused { t.cyan } else { t.ink_border }),
        ))
        .with_children(|track| {
            for (i, (o, _)) in opts.iter().enumerate() {
                let seg_bg = match slider_segment_style(at, &value, i) {
                    SliderSegStyle::Head => t.brass_bright,
                    SliderSegStyle::Filled => t.brass,
                    SliderSegStyle::Empty => t.slate_panel,
                };
                let mut seg = track.spawn((
                    Node {
                        flex_grow: 1.0,
                        flex_basis: Val::Px(0.0),
                        min_width: Val::Px(2.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(seg_bg),
                ));
                if let Some(layer) = live
                    && n.enabled
                {
                    seg.insert((
                        Hit::Segment {
                            slider: id.clone(),
                            option: o.clone(),
                        },
                        layer,
                    ));
                }
            }
        });
        c.spawn((
            Text::new(value),
            if compact_audio {
                t.body_font_px(12.0)
            } else if timeline {
                t.body_font_px(13.)
            } else {
                t.body_font(1.0)
            },
            TextColor(t.brass_bright),
            Node {
                min_width: Val::Px(if compact_audio { 26.0 } else { 36.0 }),
                ..default()
            },
            Bind {
                id: id.clone(),
                part: Part::Value,
            },
        ));
    });
    outer
}

fn canvas<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let (w, h) = super::core::canvas_size(id, &n.label);
    if id.as_str() == "canvas.hud.world" {
        // The battlefield is C2's world render; this node only takes pointer input.
        let mut e = p.spawn(Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        });
        if live.is_some() {
            e.insert((QaTag(id.clone()), LAYER_WORLD));
            if n.enabled {
                e.insert(Hit::Node(id.clone()));
            }
        }
        return e;
    }
    let mut outer = p.spawn(Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(4.0),
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    });
    let image = ctx.canvases.handle(id);
    let tall = h * 4 > w * 3;
    let mut img = Node {
        aspect_ratio: Some(w as f32 / h as f32),
        border: UiRect::all(Val::Px(2.0)),
        ..default()
    };
    if tall {
        img.height = Val::Percent(88.0);
    } else {
        img.width = Val::Percent(100.0);
    }
    if id.as_str() == "canvas.wardrobe.grid" {
        super::wardrobe_preview::fit_grid(&mut img, ctx, w as f32, h as f32);
    }
    let mut frame = (
        img,
        BorderColor::all(t.brass),
        BackgroundColor(t.void),
        BaseBorder::all(t.brass),
    );
    frame.0.max_height = Val::Percent(90.0);
    // The tagged entity is the image itself, so `bounds` maps to canvas pixels.
    let tag = id.clone();
    let enabled = n.enabled;
    let value = n.value.clone();
    let label = n.label.clone();
    outer.with_children(|c| {
        let mut e = c.spawn(frame);
        if let Some(h) = image {
            let mut surface = ImageNode::new(h);
            if id.as_str() == "canvas.canvas.level" {
                surface.rect = ctx.canvases.level_region;
                e.insert(super::canvas::BlueprintImage);
            }
            e.insert(surface);
        }
        if let Some(layer) = live {
            e.insert((QaTag(tag.clone()), layer));
            if enabled {
                e.insert(Hit::Node(tag.clone()));
            }
        }
        c.spawn((
            Text::new(match &value {
                Some(v) => format!("{label} · {v}"),
                None => label,
            }),
            t.body_font(0.75),
            TextColor(t.ash),
            Bind {
                id: tag,
                part: Part::LabelValue,
            },
        ));
    });
    outer
}

fn meter<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let value = n.value.clone().unwrap_or_default();
    if id.as_str() == "meter.craft.spell_budget" {
        // The point budget belongs to the book, so only it gets a fill bar.
        return p.spawn((
            Text::new(format!("{}: {value}", n.label)),
            t.body_font_px(15.0),
            TextColor(t.brass_bright),
            Bind {
                id: id.clone(),
                part: Part::LabelValue,
            },
        ));
    }
    let (frac, over) = meter_fraction(&value).unwrap_or((0.0, false));
    let fill = if over {
        t.crimson
    } else if id.as_str().contains("retreat") {
        t.amber
    } else {
        t.brass
    };
    let mut outer = p.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            min_width: Val::Px(180.0),
            ..default()
        },
        BackgroundColor(Color::NONE),
    ));
    outer.with_children(|c| {
        c.spawn((
            Text::new(format!("{}: {value}", n.label)),
            t.body_font(0.75),
            TextColor(t.parchment),
            Bind {
                id: id.clone(),
                part: Part::LabelValue,
            },
        ));
        c.spawn((
            Node {
                height: Val::Px(8.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(t.void),
            BorderColor::all(t.ink_border),
        ))
        .with_children(|bar| {
            bar.spawn((
                Node {
                    width: Val::Percent(frac * 100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(fill),
                Bind {
                    id: id.clone(),
                    part: Part::MeterFill,
                },
            ));
        });
    });
    outer
}

/// True when `err.controls.conflict` holds a non-error keybind swap/move info notice (P2-1)
/// rather than a hard rejection (e.g. reserved key).
pub fn is_controls_info_notice(id: &str, text: &str) -> bool {
    id == "err.controls.conflict" && (text.starts_with("Swapped ") || text.contains(" moved from "))
}

fn error<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let text = n
        .error_text
        .clone()
        .unwrap_or_else(|| n.label.clone())
        .replace("★ ", "")
        .replace('★', "");
    // Leave room for the result below the cavern even with the Move
    // controls and two lines explaining what is wrong on a small phone.
    let budget = ctx.compact() && id.as_str().starts_with("err.craft.");
    let info_notice = is_controls_info_notice(id.as_str(), &text);
    let (bg, accent) = if info_notice {
        (t.amber.with_alpha(0.14), t.brass_bright)
    } else {
        (t.crimson.with_alpha(0.14), t.crimson)
    };
    let mut e = p.spawn((
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(if budget { 1. } else { 4. })),
            border: UiRect::left(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(bg),
        BorderColor::all(accent),
    ));
    e.with_children(|c| {
        // The wax seal (gold info pip for keybind swap notices, crimson for hard errors).
        c.spawn((
            Node {
                width: Val::Px(10.0),
                height: Val::Px(10.0),
                ..default()
            },
            BackgroundColor(accent),
        ));
        c.spawn((
            Text::new(text),
            if budget {
                t.body_font_px(12.)
            } else {
                t.body_font(1.0)
            },
            TextColor(t.parchment),
            Bind {
                id: id.clone(),
                part: Part::Error,
            },
        ));
    });
    e
}

fn toast<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    // Small on a phone, as its other texts are: a notice lies over what is below it.
    let compact = ctx.compact();
    let (border, fg) = if id.as_str() == "toast.p2p.guest_connected" {
        (t.acid, t.acid)
    } else {
        (t.brass, t.brass_bright)
    };
    let mut e = p.spawn((
        Node {
            // A long one wraps instead of leaving the screen on both sides.
            max_width: Val::Percent(100.0),
            padding: if compact {
                UiRect::axes(Val::Px(10.0), Val::Px(2.0))
            } else {
                UiRect::axes(Val::Px(14.0), Val::Px(6.0))
            },
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(t.slate_panel),
        BorderColor::all(border),
    ));
    e.with_children(|c| {
        c.spawn((
            Text::new(value_text(id, n)),
            if compact {
                t.body_font_px(13.0)
            } else {
                t.body_font(1.0)
            },
            TextColor(fg),
            Bind {
                id: id.clone(),
                part: Part::Value,
            },
        ));
    });
    e
}

fn heading<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    dim: bool,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    // A list whose value is `a: x; b: y` (post-match stats) draws a header, then one row per
    // item with the name on its own line above its stats (so a name never fuses with the header).
    if let Some(v) = n.value.as_deref().filter(|v| v.contains("; ")) {
        let mut e = p.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(4.0),
            width: Val::Percent(100.0),
            ..default()
        });
        let label = n.label.clone();
        let items: Vec<(String, String)> = v
            .split("; ")
            .map(|i| {
                let (name, rest) = i.split_once(": ").unwrap_or(("", i));
                (name.to_owned(), rest.to_owned())
            })
            .collect();
        e.with_children(|c| {
            c.spawn((
                Node {
                    margin: UiRect::bottom(Val::Px(4.0)),
                    ..default()
                },
                Text::new(label.trim().to_uppercase()),
                t.body_font(0.75),
                TextColor(t.brass),
            ));
            for (name, stats) in items {
                c.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                        border: UiRect::bottom(Val::Px(1.0)),
                        ..default()
                    },
                    BorderColor::all(t.ink_border),
                ))
                .with_children(|r| {
                    if !name.is_empty() {
                        r.spawn((Text::new(name), t.body_font(1.0), TextColor(t.parchment)));
                    }
                    r.spawn((Text::new(stats), t.body_font(0.75), TextColor(t.ash)));
                });
            }
        });
        return e;
    }
    let text = match &n.value {
        Some(v) => format!("{}  {v}", n.label),
        None => n.label.clone(),
    };
    let mut e = p.spawn(Node {
        padding: UiRect::bottom(Val::Px(2.0)),
        ..default()
    });
    e.with_children(|c| {
        let col = if dim {
            dim_alpha(t.brass, 0.40)
        } else {
            t.brass
        };
        c.spawn((
            Text::new(text.to_uppercase()),
            t.body_font(0.75),
            TextColor(col),
            Bind {
                id: id.clone(),
                part: Part::LabelValue,
            },
        ));
    });
    e
}

fn readout<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let s = id.as_str();
    if s == "readout.settings.credits" {
        let compact = ctx.compact();
        let mut e = p.spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            justify_content: JustifyContent::Center,
            flex_grow: 1.0,
            flex_shrink: 1.0,
            min_width: Val::Px(0.0),
            row_gap: Val::Px(if compact { 1.0 } else { 2.0 }),
            padding: UiRect::right(Val::Px(6.0)),
            ..default()
        });
        e.with_children(|c| {
            c.spawn((
                Text::new(n.label.clone()),
                t.body_font_px(if compact { 10.0 } else { 11.0 }),
                TextColor(t.brass),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
            c.spawn((
                Text::new(value_text(id, n)),
                t.body_font_px(if compact { 10.5 } else { 12.0 }),
                TextColor(t.ash),
                Bind {
                    id: id.clone(),
                    part: Part::Value,
                },
            ));
        });
        return e;
    }
    if s == "readout.craft.wait_note" {
        let mut e = p.spawn(Node {
            flex_shrink: 0.0,
            ..default()
        });
        e.with_children(|c| {
            c.spawn((
                Text::new(n.label.clone()),
                t.body_font_px(11.0),
                TextColor(t.brass_bright),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
        });
        return e;
    }
    if s == "readout.settings.instant_movement" {
        let mut e = p.spawn(Node {
            width: Val::Percent(100.0),
            flex_shrink: 0.0,
            ..default()
        });
        e.with_children(|c| {
            c.spawn((
                Text::new(n.label.clone()),
                t.body_font_px(if ctx.compact() { 11.5 } else { 14.0 }),
                TextColor(t.ash),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
        });
        return e;
    }
    let banner = s == "hud.banner.turn";
    let callout = s == "hud.toast.callout";
    let actionable = ui::walk::is_actionable(id, n.role);
    let badge = n.role == Role::Badge || actionable;
    let local_color = ctx
        .local_seat
        .map_or(t.cyan, |seat| t.player_color(usize::from(seat.0)));
    // Style the original event. The displayed text can contain any player name,
    // including "Sudden Death".
    let event = ctx.hud.callout.as_deref().unwrap_or_default();
    let is_your_turn_callout = callout && event.eq_ignore_ascii_case("Your Turn!");
    let is_sudden_death_callout = callout
        && (event.to_ascii_lowercase().contains("sudden death")
            || event.starts_with("Next: ")
            || event.starts_with("Next round: ")
            || event == "The sky picks the highest"
            || event == crate::play::FINAL_TIDE_ALERT);
    let is_sandbox_banner = banner && n.value.as_deref() == Some("Practice");
    let is_your_turn_banner = banner && ctx.my_turn && !is_sandbox_banner;
    let is_profile = s == "badge.title.profile_preview";
    let is_canvas_validator = s == "badge.canvas.validator";
    let is_transport = s == "badge.lobby.transport";
    let color = if s == "readout.craft.spell_stats" {
        t.cyan
    } else if n.role == Role::Badge {
        status_color(t, id, n)
    } else if is_profile && n.selected {
        t.amber
    } else if is_profile {
        t.ash
    } else {
        t.parchment
    };
    let long = matches!(
        s,
        "readout.craft.spell_stats" | "readout.replay.status" | "readout.wardrobe.inks"
    ) || n.value.as_ref().is_some_and(|v| v.len() > 48)
        // A complaint on one line fills the map editor's toolbar, and pushes Feedback off the page
        // when the Party button beside it shows who is online.
        || is_canvas_validator && !ctx.compact() && n.value.as_deref() != Some("pass");
    let border_px = if is_your_turn_callout || is_sudden_death_callout {
        2.0
    } else if badge {
        1.0
    } else {
        0.0
    };
    let frame_border = if is_sudden_death_callout {
        t.crimson
    } else if is_your_turn_callout {
        local_color
    } else if is_profile && n.selected {
        t.amber
    } else if is_profile {
        t.ink_border
    } else if badge {
        color
    } else {
        Color::NONE
    };
    let is_share_code = s == "readout.share.code";
    // Whole words, but a name without a space must not push the buttons beside it off the page.
    let is_replay_bar = s == "readout.replay.status";
    let own_row = is_replay_bar && super::replay::is_narrow(ctx);
    let stack_room =
        s == "badge.lobby.room_code" && ctx.compact() && ctx.usable_viewport().x < 720.;
    let mut e = p.spawn((
        Node {
            flex_direction: if (long && !own_row) || stack_room {
                FlexDirection::Column
            } else {
                FlexDirection::Row
            },
            align_items: if long {
                AlignItems::Stretch
            } else {
                AlignItems::Center
            },
            column_gap: Val::Px(if is_canvas_validator { 5.0 } else { 6.0 }),
            padding: if is_sudden_death_callout && ctx.compact() {
                UiRect::axes(Val::Px(10.0), Val::Px(2.0))
            } else if is_your_turn_callout || is_sudden_death_callout {
                UiRect::axes(Val::Px(18.0), Val::Px(6.0))
            } else if is_canvas_validator {
                UiRect::axes(Val::Px(7.0), Val::Px(3.0))
            } else if badge {
                UiRect::axes(Val::Px(8.0), Val::Px(3.0))
            } else if banner {
                UiRect::axes(Val::Px(6.0), Val::Px(1.0))
            } else {
                UiRect::axes(Val::Px(2.0), Val::Px(1.0))
            },
            border: UiRect::all(Val::Px(border_px)),
            flex_shrink: if is_canvas_validator && !long {
                0.0
            } else {
                1.0
            },
            width: if s == "readout.wardrobe.inks" || own_row {
                Val::Percent(100.0)
            } else {
                Val::Auto
            },
            min_width: if is_replay_bar {
                Val::Px(0.0)
            } else {
                Val::Auto
            },
            max_width: Val::Percent(100.0),
            max_height: if is_share_code {
                Val::Px(if ctx.compact() { 100.0 } else { 140.0 })
            } else {
                Val::Auto
            },
            overflow: if is_share_code {
                Overflow::clip()
            } else {
                Overflow::DEFAULT
            },
            ..default()
        },
        BackgroundColor(if is_sudden_death_callout {
            t.slate_bg.mix(&t.crimson, 0.28).with_alpha(0.92)
        } else if is_your_turn_callout {
            t.slate_bg.mix(&local_color, 0.14).with_alpha(0.90)
        } else if is_profile {
            t.slate_bg.with_alpha(0.82)
        } else if callout {
            t.void.with_alpha(0.45)
        } else if badge {
            t.void.with_alpha(0.6)
        } else {
            Color::NONE
        }),
        BorderColor::all(frame_border),
        BaseBorder::all(frame_border),
    ));
    e.with_children(|c| {
        if callout {
            // Neon: Jacquard 12 at 36 px, 2 px noir.void shadow, over a subtle scrim.
            c.spawn((
                Text::new(value_text(id, n)),
                if is_sudden_death_callout && ctx.compact() {
                    // One line between the player list and the buttons, so that it never lies
                    // over the middle of the arena. It is about 13 times as wide as its size.
                    let free = ctx.usable_viewport().x - 2. * 164. - 24.;
                    t.header_font_px((free / 13.).floor().clamp(12., 24.))
                } else if is_your_turn_callout && ctx.compact() && n.label.chars().count() > 16 {
                    t.header_font_px(24.0)
                } else {
                    t.header_font(36.0)
                },
                TextColor(if is_sudden_death_callout {
                    t.amber
                } else if is_your_turn_callout {
                    local_color
                } else {
                    t.brass_bright
                }),
                TextShadow {
                    offset: Vec2::splat(2.0),
                    color: t.void,
                },
                Bind {
                    id: id.clone(),
                    part: Part::Value,
                },
            ));
            return;
        }
        if banner {
            if is_your_turn_banner {
                c.spawn((
                    Text::new(value_text(id, n)),
                    t.header_font(24.0),
                    TextColor(local_color),
                    TextShadow {
                        offset: Vec2::splat(2.0),
                        color: t.void,
                    },
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
            } else if is_sandbox_banner {
                c.spawn((
                    Text::new(value_text(id, n)),
                    t.header_font(24.0),
                    TextColor(t.brass_bright),
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
            } else {
                // Enemy / spectator turn: subdued ash Pixelify Sans so real names read clearly
                // without competing with YOUR TURN.
                c.spawn((
                    Text::new(value_text(id, n)),
                    t.body_font(1.0),
                    TextColor(t.ash),
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
            }
            return;
        }
        if !is_transport && !redundant(&n.label, n.value.as_deref()) {
            c.spawn((
                Text::new(n.label.clone()),
                t.body_font(0.75),
                TextColor(if is_replay_bar && n.selected {
                    t.brass_bright
                } else {
                    t.ash
                }),
                TextLayout::linebreak(if is_replay_bar {
                    bevy::text::LineBreak::WordOrCharacter
                } else {
                    bevy::text::LineBreak::WordBoundary
                }),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
        }
        let value_font = if is_code_node(s) {
            let px = if s == "badge.lobby.room_code" {
                if ctx.compact() { 13.0 } else { 16.0 }
            } else if long {
                11.0
            } else {
                13.0
            };
            t.mono_font(px)
        } else if ctx.compact() && is_profile {
            t.body_font_px(11.0)
        } else {
            t.body_font(if long || is_profile || is_canvas_validator {
                0.75
            } else {
                1.0
            })
        };
        c.spawn((
            Text::new(value_text(id, n)),
            value_font,
            TextColor(
                if s == "hud.phase" && n.value.as_deref() == Some("retreat") {
                    t.amber
                } else {
                    color
                },
            ),
            TextLayout::linebreak(if is_replay_bar {
                bevy::text::LineBreak::WordOrCharacter
            } else if long {
                bevy::text::LineBreak::AnyCharacter
            } else {
                bevy::text::LineBreak::WordBoundary
            }),
            Bind {
                id: id.clone(),
                part: Part::Value,
            },
        ));
        if s == "readout.craft.spell_stats" {
            craft::mixing(c, t, n);
            c.spawn((
                Text::new(craft::spell_details(n, false)),
                t.body_font(0.75),
                TextColor(t.parchment),
                Bind {
                    id: id.clone(),
                    part: Part::SpellDetails,
                },
            ));
        }
        if let Some(err) = &n.error_text {
            c.spawn((
                Text::new(err.clone()),
                t.body_font(0.75),
                TextColor(t.crimson),
                Bind {
                    id: id.clone(),
                    part: Part::Error,
                },
            ));
        }
    });
    e
}

/// ECS queries used by [`refresh`] to update texts, meters, dock buttons, selection bar and
/// stain badges in place without rebuilding the UI tree.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct HudRefresh<'w, 's> {
    pub(super) texts: Query<'w, 's, (&'static Bind, &'static mut Text)>,
    pub(super) fills: Query<'w, 's, (&'static Bind, &'static mut Node), Without<Text>>,
    pub(super) dock_slots: Query<'w, 's, (Entity, &'static casting::HudDockSlot)>,
    pub(super) compact_swifts: Query<'w, 's, (Entity, &'static HudCompactSwift)>,
    pub(super) selection_bars: Query<'w, 's, &'static mut casting::HudSelectionBar>,
    pub(super) stain_badges: Query<'w, 's, (Entity, &'static mut HudStainBadge)>,
    pub(super) nodes: Query<'w, 's, &'static mut Node, Without<Bind>>,
    pub(super) vis: Query<'w, 's, &'static mut Visibility>,
    pub(super) images:
        Query<'w, 's, &'static mut ImageNode, Without<super::canvas::BlueprintImage>>,
    pub(super) borders: Query<'w, 's, &'static mut BorderColor>,
    pub(super) base_borders: Query<'w, 's, &'static mut BaseBorder>,
    pub(super) bgs: Query<'w, 's, &'static mut BackgroundColor>,
    pub(super) hud_texts: Query<'w, 's, &'static mut Text, Without<Bind>>,
    pub(super) text_colors: Query<'w, 's, &'static mut TextColor>,
    pub(super) text_fonts: Query<'w, 's, &'static mut TextFont>,
}

fn set_shown(
    nodes: &mut Query<&mut Node, Without<Bind>>,
    vis: &mut Query<&mut Visibility>,
    e: Entity,
    shown: bool,
) {
    let want_disp = if shown { Display::Flex } else { Display::None };
    if let Ok(mut n) = nodes.get_mut(e)
        && n.display != want_disp
    {
        n.display = want_disp;
    }
    let want_vis = if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if let Ok(mut v) = vis.get_mut(e)
        && *v != want_vis
    {
        *v = want_vis;
    }
}

fn set_border(borders: &mut Query<&mut BorderColor>, e: Entity, c: Color) {
    if let Ok(mut b) = borders.get_mut(e)
        && (b.top != c || b.bottom != c || b.left != c || b.right != c)
    {
        *b = BorderColor::all(c);
    }
}

fn set_plate(
    images: &mut Query<&mut ImageNode, Without<super::canvas::BlueprintImage>>,
    e: Entity,
    want: ImageNode,
) {
    if let Ok(mut img) = images.get_mut(e)
        && (img.image != want.image || img.color != want.color)
    {
        *img = want;
    }
}

fn set_img_color(
    images: &mut Query<&mut ImageNode, Without<super::canvas::BlueprintImage>>,
    e: Entity,
    c: Color,
) {
    if let Ok(mut img) = images.get_mut(e)
        && img.color != c
    {
        img.color = c;
    }
}

fn set_text(texts: &mut Query<&mut Text, Without<Bind>>, e: Entity, want: &str) {
    if let Ok(mut t) = texts.get_mut(e)
        && t.0 != want
    {
        t.0.clear();
        t.0.push_str(want);
    }
}

fn set_text_color(colors: &mut Query<&mut TextColor>, e: Entity, c: Color) {
    if let Ok(mut tc) = colors.get_mut(e)
        && tc.0 != c
    {
        tc.0 = c;
    }
}

fn set_font_px(fonts: &mut Query<&mut TextFont>, e: Entity, px: f32) {
    let want = px.into();
    if let Ok(mut f) = fonts.get_mut(e)
        && f.font_size != want
    {
        f.font_size = want;
    }
}

fn set_bg(bgs: &mut Query<&mut BackgroundColor>, e: Entity, c: Color) {
    if let Ok(mut bg) = bgs.get_mut(e)
        && bg.0 != c
    {
        bg.0 = c;
    }
}

/// Updates bound texts, meter fills, and match-HUD dock/selection/stain widgets in place
/// (no structural change).
#[allow(clippy::too_many_arguments)]
pub(super) fn refresh(
    commands: &mut Commands,
    theme: &Theme,
    snap: &UiSnapshot,
    focus: Option<&QaId>,
    hud: &ui::HudFacts,
    waits: ui::model::DockCooldowns,
    max_hp: u16,
    retreat_ticks: u32,
    q: &mut HudRefresh,
    override_node: Option<(&QaId, &str, Option<&str>)>,
    mut cast_stats: impl FnMut() -> Option<String>,
    mut short_cast: impl FnMut() -> Option<String>,
) {
    for (b, mut text) in q.texts.iter_mut() {
        let Some(n) = snap.nodes.get(&b.id) else {
            continue;
        };
        let over = override_node.filter(|(id, _, _)| *id == &b.id);
        let want = match b.part {
            Part::Label => {
                if redundant(&n.label, n.value.as_deref()) {
                    String::new()
                } else if n.role == Role::Readout || n.role == Role::Badge || n.role == Role::Hud {
                    n.label.clone()
                } else {
                    display_button_label(&b.id, n, snap.layout == LayoutMode::CompactTouch)
                }
            }
            Part::Value => value_text(&b.id, n),
            Part::CanvasStatus => touch_canvas::status(n),
            Part::ShotResult { narrow } => shot_result(
                over.and_then(|(_, _, s)| s).or(n.value.as_deref()),
                snap.layout == LayoutMode::CompactTouch,
                narrow,
            ),
            Part::SpellDetails => craft::spell_details(n, snap.layout == LayoutMode::CompactTouch),
            Part::LabelValue => {
                let (label, value) = match over {
                    Some((_, label, value)) => (label, value),
                    None => (n.label.as_str(), n.value.as_deref()),
                };
                match (value, n.role) {
                    (Some(v), Role::Canvas) => format!("{label} · {v}"),
                    (Some(v), Role::Meter) => format!("{label}: {v}"),
                    (Some(v), _) => format!("{label}  {v}").to_uppercase(),
                    (None, Role::List | Role::Panel) => label.to_uppercase(),
                    (None, _) => label.to_owned(),
                }
            }
            Part::Error => n.error_text.clone().unwrap_or_else(|| n.label.clone()),
            Part::Input if b.id.as_str() == "input.craft.spell_name" => {
                craft::name_text(n, focus == Some(&b.id))
            }
            Part::Input if b.id.as_str() == "input.codex.find" => {
                books::find_text(n, focus == Some(&b.id))
            }
            Part::Input => input_text(n.value.as_deref().unwrap_or(""), focus == Some(&b.id)),
            Part::MeterFill | Part::ChargeFill | Part::RetreatFill | Part::ArtificerHpFill => {
                continue;
            }
        };
        if text.0 != want {
            text.0 = want;
        }
    }
    let max_hp = max_hp.max(1);
    let retreat_ticks = retreat_ticks.max(1);
    for (b, mut node) in q.fills.iter_mut() {
        let frac = match b.part {
            Part::ChargeFill => casting::power(hud),
            Part::MeterFill => {
                let Some(n) = snap.nodes.get(&b.id) else {
                    continue;
                };
                n.value
                    .as_deref()
                    .and_then(meter_fraction)
                    .map_or(0.0, |f| f.0)
            }
            Part::RetreatFill => {
                (hud.ticks_left.unwrap_or(0) as f32 / retreat_ticks as f32).clamp(0.0, 1.0)
            }
            Part::ArtificerHpFill => {
                let wid =
                    b.id.as_str()
                        .strip_prefix("hud.artificer.")
                        .and_then(|r| r.strip_suffix(".hp"))
                        .and_then(|s| s.parse::<u8>().ok());
                let hp = wid
                    .and_then(|id| hud.artificers.iter().find(|w| w.id.0 == id).map(|w| w.hp))
                    .or_else(|| {
                        snap.nodes
                            .get(&b.id)
                            .and_then(|n| n.value.as_deref()?.parse::<u16>().ok())
                    })
                    .unwrap_or(0);
                (f32::from(hp) / f32::from(max_hp)).clamp(0.0, 1.0)
            }
            _ => continue,
        };
        let w = Val::Percent(frac * 100.0);
        if node.width != w {
            node.width = w;
        }
    }

    if snap.active_screen.as_str() != "screen.match_hud" || !snap.open_modals.is_empty() {
        return;
    }

    // 1. Dock spell & desktop Swift slots (cooldown text, enabled/selected look).
    for (slot_e, slot) in q.dock_slots.iter() {
        let Some(button) = snap.nodes.get(&slot.id) else {
            continue;
        };
        let look = casting::slot_look(
            theme,
            button,
            slot.index,
            waits,
            slot.compact,
            slot.dim,
            slot.apex,
            slot.two_lines,
            slot.slot_w,
        );
        set_plate(
            &mut q.images,
            slot_e,
            theme
                .metal
                .plate(look.frame)
                .with_color(Color::WHITE.with_alpha(look.alpha)),
        );
        let want_base = BaseBorder::all(look.edge);
        if let Ok(mut base) = q.base_borders.get_mut(slot_e)
            && *base != want_base
        {
            *base = want_base;
            set_border(&mut q.borders, slot_e, look.edge);
        }
        if let Some(kc) = slot.keycap_text {
            set_text_color(&mut q.text_colors, kc, look.ink);
        }
        let want_gap = Val::Px(if look.tight { 1. } else { 2. });
        if let Ok(mut n) = q.nodes.get_mut(slot.icon_row)
            && n.column_gap != want_gap
        {
            n.column_gap = want_gap;
        }
        set_shown(&mut q.nodes, &mut q.vis, slot.socket, !look.bare);
        if let Ok(mut n) = q.nodes.get_mut(slot.socket) {
            let sz = Val::Px(look.socket_size);
            if n.width != sz {
                n.width = sz;
            }
            if n.height != sz {
                n.height = sz;
            }
        }
        set_img_color(
            &mut q.images,
            slot.socket,
            Color::WHITE.with_alpha(look.icon_alpha),
        );
        if let Some(icon_e) = slot.icon {
            if slot.icon_is_utility {
                set_img_color(
                    &mut q.images,
                    icon_e,
                    theme.cyan.with_alpha(look.icon_alpha),
                );
            } else {
                if let Ok(mut n) = q.nodes.get_mut(icon_e) {
                    let sz = Val::Px(look.icon_size);
                    if n.width != sz {
                        n.width = sz;
                    }
                    if n.height != sz {
                        n.height = sz;
                    }
                }
                set_img_color(
                    &mut q.images,
                    icon_e,
                    Color::WHITE.with_alpha(look.icon_alpha),
                );
            }
        }
        if let (Some(ci), Some(ct)) = (slot.compact_cd_icon, slot.compact_cd_text) {
            set_shown(&mut q.nodes, &mut q.vis, ci, look.cooling);
            set_shown(&mut q.nodes, &mut q.vis, ct, look.cooling);
            set_text(
                &mut q.hud_texts,
                ct,
                if look.cooling { &look.wait_text } else { "" },
            );
            set_font_px(&mut q.text_fonts, ct, if look.tight { 11. } else { 13. });
        }
        if let Some(used_e) = slot.desktop_used {
            set_shown(&mut q.nodes, &mut q.vis, used_e, look.spent);
        }
        if let (Some(ci), Some(ct)) = (slot.desktop_cd_icon, slot.desktop_cd_text) {
            let show_cd = !look.spent && look.cooling;
            set_shown(&mut q.nodes, &mut q.vis, ci, show_cd);
            set_shown(&mut q.nodes, &mut q.vis, ct, show_cd);
            set_text(
                &mut q.hud_texts,
                ct,
                if show_cd { &look.wait_text } else { "" },
            );
        }
        if let Some(apex_e) = slot.desktop_apex {
            set_shown(
                &mut q.nodes,
                &mut q.vis,
                apex_e,
                !look.spent && !look.cooling,
            );
        }
        if let Some(ready_e) = slot.desktop_ready {
            set_shown(
                &mut q.nodes,
                &mut q.vis,
                ready_e,
                !look.spent && !look.cooling && look.ready,
            );
        }
        set_shown(&mut q.nodes, &mut q.vis, slot.down_arrow, look.selected);
        set_img_color(&mut q.images, slot.down_arrow, look.edge);
        let title_col = if look.cooling && !slot.dim {
            theme.ash.mix(&look.ink, 0.5)
        } else {
            look.ink
        };
        set_text_color(&mut q.text_colors, slot.title_text, title_col);
        let bar_w = Val::Percent(if look.selected { 58. } else { 24. });
        if let Ok(mut n) = q.nodes.get_mut(slot.accent_bar)
            && n.width != bar_w
        {
            n.width = bar_w;
        }
        set_bg(
            &mut q.bgs,
            slot.accent_bar,
            slot.element
                .with_alpha(if look.ready { 0.85 } else { 0.28 }),
        );
    }

    // 2. Phone bottom-right Swift button (`btn.hud.utility`).
    for (swift_e, swift) in q.compact_swifts.iter() {
        let Some(n) = snap.nodes.get(&swift.id) else {
            continue;
        };
        let ready = n.enabled;
        let selected = ready && n.selected;
        let alpha = if ready { 0.92 } else { 0.45 };
        let border_col = if selected {
            theme.brass_bright
        } else if ready {
            swift.local_color
        } else {
            theme.ink_border
        };
        let finish = if selected {
            Finish::ApexSelected
        } else if ready {
            Finish::Ready
        } else {
            Finish::Cooling
        };
        let want_border = UiRect::all(Val::Px(if ready { 2.0 } else { 1.0 }));
        if let Ok(mut node) = q.nodes.get_mut(swift_e)
            && node.border != want_border
        {
            node.border = want_border;
        }
        set_plate(
            &mut q.images,
            swift_e,
            theme
                .metal
                .plate(finish)
                .with_color(Color::WHITE.with_alpha(alpha)),
        );
        let want_base = BaseBorder::all(border_col);
        if let Ok(mut base) = q.base_borders.get_mut(swift_e)
            && *base != want_base
        {
            *base = want_base;
            set_border(&mut q.borders, swift_e, border_col);
        }
        set_shown(&mut q.nodes, &mut q.vis, swift.swift_icon, ready);
        set_text_color(
            &mut q.text_colors,
            swift.name_text,
            if ready {
                theme.parchment
            } else {
                theme.ash.with_alpha(0.6)
            },
        );
        let show_used = waits.swift_used;
        let show_cd = !show_used && waits.swift > 0;
        let wait_text = if show_cd {
            casting::short_wait(waits.swift, waits.live)
        } else {
            String::new()
        };
        set_shown(&mut q.nodes, &mut q.vis, swift.used_text, show_used);
        set_text_color(
            &mut q.text_colors,
            swift.used_text,
            theme.amber.with_alpha(alpha),
        );
        set_shown(&mut q.nodes, &mut q.vis, swift.cd_row, show_cd);
        set_img_color(&mut q.images, swift.cd_icon, theme.amber.with_alpha(alpha));
        set_text(&mut q.hud_texts, swift.cd_text, &wait_text);
        set_text_color(
            &mut q.text_colors,
            swift.cd_text,
            theme.brass_bright.with_alpha(alpha),
        );
    }

    // 3. Power gauge + selected-spell caption plate above the dock.
    let selected_spell = in_hand(snap, hud);
    let sel_id = selected_spell.map(|(id, _)| id);
    for mut bar in q.selection_bars.iter_mut() {
        // The line of a Swift spell changes with the turn, too.
        let keeps = keeps_turn(hud);
        if bar.last_selected.as_ref() == sel_id && bar.last_keeps == keeps {
            continue;
        }
        bar.last_keeps = keeps;
        bar.last_selected = sel_id.cloned();
        let shown = selected_spell.is_some();
        if let Some(pg) = bar.power_gauge {
            // A Swift spell always has its full power.
            let charged = selected_spell.is_some_and(|(id, _)| !is_swift(id));
            set_shown(&mut q.nodes, &mut q.vis, pg, charged);
        }
        set_shown(&mut q.nodes, &mut q.vis, bar.caption_plate, shown);
        if let Some((id, spell)) = selected_spell {
            let stats = cast_stats();
            let caption = if is_swift(id) {
                swift_caption(spell, keeps_turn(hud), bar.compact, bar.usable_x)
            } else {
                let short = short_cast();
                spell_caption_text(spell, short.as_deref(), bar.compact, bar.usable_x)
            };
            set_text(&mut q.hud_texts, bar.caption_text, &caption);
            set_text_color(
                &mut q.text_colors,
                bar.caption_text,
                if ultimate(spell) {
                    theme.brass_bright
                } else {
                    theme.parchment
                },
            );
            let show_stats = stats.is_some();
            set_shown(&mut q.nodes, &mut q.vis, bar.stats_container, show_stats);
            if bar.compact {
                if bar.last_stats != stats {
                    commands.entity(bar.stats_container).despawn_children();
                    if let Some(ref s) = stats {
                        commands
                            .entity(bar.stats_container)
                            .with_children(|line| phone_cast_line_children(line, theme, s));
                    }
                    bar.last_stats = stats;
                }
            } else {
                set_text(
                    &mut q.hud_texts,
                    bar.stats_container,
                    stats.as_deref().unwrap_or(""),
                );
                bar.last_stats = stats;
            }
        } else {
            set_text(&mut q.hud_texts, bar.caption_text, "");
            set_text_color(&mut q.text_colors, bar.caption_text, theme.parchment);
            set_shown(&mut q.nodes, &mut q.vis, bar.stats_container, false);
            if bar.compact {
                if bar.last_stats.is_some() {
                    commands.entity(bar.stats_container).despawn_children();
                }
            } else {
                set_text(&mut q.hud_texts, bar.stats_container, "");
            }
            bar.last_stats = None;
        }
    }

    // 4. Artificer roster stain badges (coming, changing, going).
    for (badge_e, mut badge) in q.stain_badges.iter_mut() {
        let stain_val = snap.nodes.get(&badge.id).and_then(|n| n.value.as_deref());
        if badge.last_stain.as_deref() == stain_val {
            continue;
        }
        badge.last_stain = stain_val.map(str::to_owned);
        let shown = stain_val.is_some();
        let s = stain_val.unwrap_or("");
        if badge.slim {
            let want_vis = if shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            if let Ok(mut v) = q.vis.get_mut(badge_e)
                && *v != want_vis
            {
                *v = want_vis;
            }
            if let Some(icon_e) = badge.icon {
                let want_img = theme.stain_icon(s);
                let want_col = theme.stain_color(s);
                if let Ok(mut img) = q.images.get_mut(icon_e) {
                    if img.image != want_img {
                        img.image = want_img;
                    }
                    if img.color != want_col {
                        img.color = want_col;
                    }
                }
            }
        } else {
            let sc = if shown {
                theme.stain_color(s)
            } else {
                Color::NONE
            };
            let picture = badge.force_picture || (badge.compact && s.len() > 8);
            set_shown(&mut q.nodes, &mut q.vis, badge_e, shown);
            set_border(&mut q.borders, badge_e, sc);
            if let Some(icon_e) = badge.icon {
                let show_icon = shown && picture;
                set_shown(&mut q.nodes, &mut q.vis, icon_e, show_icon);
                let want_img = theme.stain_icon(if show_icon { s } else { "" });
                let want_col = if show_icon { sc } else { Color::NONE };
                if let Ok(mut img) = q.images.get_mut(icon_e) {
                    if img.image != want_img {
                        img.image = want_img;
                    }
                    if img.color != want_col {
                        img.color = want_col;
                    }
                }
            }
            if let Some(text_e) = badge.text {
                let show_text = shown && !picture;
                set_shown(&mut q.nodes, &mut q.vis, text_e, show_text);
                set_text(&mut q.hud_texts, text_e, if show_text { s } else { "" });
                set_text_color(
                    &mut q.text_colors,
                    text_e,
                    if show_text { sc } else { Color::NONE },
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swift_says_that_the_turn_goes_on_and_fits_every_phone() {
        let gust = UiNode::new(Role::Button, "[Q] Gust Wave");
        let blink = UiNode::new(Role::Button, "[Q] Blink Step");
        for (node, turns, want) in [
            (&gust, true, "Gust Wave · Push · still your turn"),
            (&gust, false, "Gust Wave · Push"),
            (&blink, true, "Blink Step · still your turn"),
            (&blink, false, "Blink Step"),
        ] {
            assert_eq!(swift_caption(node, turns, false, 1280.), want);
        }
        for usable in [450., 480., 522., 568., 667., 844.] {
            let said = swift_caption(&gust, true, true, usable);
            assert!(said.contains("Push · still your turn"), "{usable}: {said}");
            let room = usable - 124. - 98. - 3. - 10.;
            assert!(casting::name_width(&said) <= room, "{usable}: {said}");
        }
    }

    #[test]
    fn the_list_puts_me_and_my_team_before_the_rivals() {
        let list = |teams: [u8; 4], me: Option<u8>| {
            let one = |(i, team): (usize, u8)| ui::HudArtificer {
                id: sim::ArtificerId(i as u8),
                team: sim::TeamId(team),
                is_local: me == Some(i as u8),
                hp: 120,
                hover: 0,
                stain: None,
                danger: false,
                name: String::new(),
                seat: Some(sim::SeatId(i as u8)),
                is_active: false,
                lives: None,
                down: false,
                leads: false,
            };
            let artificers = teams.into_iter().enumerate().map(one).collect();
            let hud = ui::HudFacts {
                artificers,
                ..Default::default()
            };
            [0, 1, 2, 3].map(|id| place_in_list(&hud, id))
        };
        assert_eq!(list([0, 1, 0, 1], Some(3)), [2, 1, 2, 0]);
        assert_eq!(
            list([0, 1, 2, 3], Some(3)),
            [0; 4],
            "everyone for themselves"
        );
        assert_eq!(list([0, 1, 0, 1], None), [0; 4], "a spectator");
        assert_eq!(list([0, 1, 1, 1], Some(0)), [0; 4], "alone against three");
    }

    #[test]
    fn every_shortcut_can_equip_each_emitter() {
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
        shell.act(ui::UiAction::Click(
            ui::ids::FILTER_CRAFT_CATEGORY.named("delivery").unwrap(),
        ));
        for i in 0..sim::SLOTS as u16 {
            let id = ui::ids::TAB_CRAFT_SPELL.at(i).unwrap();
            shell.act(ui::UiAction::Click(id.clone()));
            for name in ["ball", "line", "liquid", "brush", "gas"] {
                let rune = ui::ids::CARD_CRAFT_RUNE.named(name).unwrap();
                shell.act(ui::UiAction::Click(ui::ids::BTN_CRAFT_CLEAR_SPELL.id()));
                let nodes = shell.snapshot().nodes;
                assert!(nodes[&rune].enabled);
                assert!(!apex(&nodes[&rune]));
                assert!(value_text(&rune, &nodes[&rune]).starts_with("Emitter · "));
                shell.act(ui::UiAction::Click(rune));
                let nodes = shell.snapshot().nodes;
                assert_eq!(
                    display_button_label(&id, &nodes[&id], false),
                    format!("Spell {}", i + 1)
                );
            }
        }
    }

    #[test]
    fn gold_accepts_hud_weight_suffix_without_matching_apex_ingredients() {
        let marked = |chip: &str| {
            UiNode::new(Role::Button, "[1] Drill").tip_full(
                "Drill",
                "Cast",
                [chip],
                Vec::<String>::new(),
            )
        };
        assert!(ultimate(&marked("Ultimate · Weight 9")));
        assert!(!ultimate(&marked("Apex")));
        assert!(!ultimate(&marked("Weight 8")));
    }

    #[test]
    fn starter_slot_four_teaches_the_breach_and_drops_the_hint_on_edit() {
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
        let fourth = ui::ids::TAB_CRAFT_SPELL.at(3).unwrap();
        shell.act(ui::UiAction::Click(fourth.clone()));
        // Storm Dart discharges mist. Leave a real breach selected for the edit check.
        for i in (0..5).rev() {
            shell.act(ui::UiAction::Click(ui::ids::TAB_CRAFT_BOOK.at(i).unwrap()));
            let snap = shell.snapshot();
            let tip = snap.nodes[&fourth].tooltip.as_ref().unwrap();
            assert_eq!(tip.chips.iter().any(|c| c == "Break terrain"), i != 4);
        }
        shell.act(ui::UiAction::Click(
            ui::ids::CARD_CRAFT_RUNE.named("bounce").unwrap(),
        ));
        let nodes = shell.snapshot().nodes;
        let tip = nodes[&fourth].tooltip.as_ref().unwrap();
        assert!(!tip.chips.iter().any(|c| c == "Break terrain"));
    }

    #[test]
    fn a_mixed_hit_takes_a_row_of_its_own_in_the_replay_viewers_narrow_log() {
        let cast = |caster: &str, spell_name: &str, damage, self_damage| ui::CastLogEntry {
            tick: 58 * sim::TICKS_PER_SECOND,
            round: 1,
            turn: 1,
            seat: sim::SeatId(0),
            slot: 0,
            caster: caster.into(),
            spell_name: spell_name.into(),
            rune_chain: "Gas · Electricity".into(),
            damage,
            self_damage,
            indirect: Some(ui::CastIndirect {
                others: 4,
                caster: 4,
            }),
            chain: 1,
            knockouts: 0,
            is_archived: false,
            stolen_from: Vec::new(),
            is_ultimate: false,
            is_local: true,
            crushed_self: 0,
        };
        // The room for a phone's lines in `replay::spawn_cast_log_panel`.
        let room = 260. - 26. - 5.;
        let show = |c: &ui::CastLogEntry| fit_cast(c, &c.format_line(), room);
        let mixed = show(&cast("Theo", "Shock Fog", 20, 14));
        assert_eq!(
            mixed,
            "0:58 · Theo · Shock Fog\n2 direct + 4 indirect · self-hit: 10 direct + 4 indirect"
        );
        let long = show(&cast(&"M".repeat(16), &"W".repeat(20), 20, 14));
        let (names, numbers) = long.split_once('\n').unwrap();
        assert!(casting::name_width(names) <= room, "{names}");
        assert!(names.contains("M… · W") && names.ends_with('…'), "{names}");
        assert_eq!(Some(numbers), mixed.split_once('\n').map(|m| m.1));
        // A short result stays beside the names.
        let short = show(&cast("Theo", "Shock Fog", 4, 0));
        assert_eq!(short, "0:58 · Theo · Shock Fog — 4 indirect");
    }

    #[test]
    fn the_lobby_marks_only_the_next_available_step() {
        let ready = ui::ids::BTN_LOBBY_TOGGLE_READY.id();
        let start = ui::ids::BTN_LOBBY_START_MATCH.id();
        let mut sh = ui::shell::HeadlessShell::stub();
        for id in [
            ui::ids::STATION_HUB_SIMULATOR,
            ui::ids::BTN_TITLE_QUICK_DUEL,
        ] {
            sh.act(ui::UiAction::Click(id.id()));
        }
        let actions =
            |s: UiSnapshot| [&ready, &start].map(|id| lobby_action(id.as_str(), &s.nodes[id]));
        assert_eq!(actions(sh.snapshot()), [true, false]);
        sh.act(ui::UiAction::Click(ready.clone()));
        assert_eq!(actions(sh.snapshot()), [false, true]);
    }

    #[test]
    fn the_narrow_cavern_has_room_for_three_digits() {
        for damage in [1, 99, 120, 167, 200] {
            let line = format!("Since this shot: {damage}");
            let short = shot_result(Some(&line), true, true);
            assert!(
                casting::name_width(&short) <= 88. && short.ends_with(&damage.to_string()),
                "{short}"
            );
            assert_eq!(shot_result(Some(&line), true, false), line);
        }
    }

    #[test]
    fn practice_cavern_uses_spare_phone_space_and_yields_to_errors() {
        let width = |x, y, above, material, crowded| {
            cavern_width(Vec2::new(x, y), above, material, crowded)
        };
        assert_eq!(width(844., 390., 175., false, false), 200.);
        assert_eq!(width(800., 360., 175., false, false), 188.);
        assert!(width(800., 360., 175., true, false) <= 162.);
        assert!(width(800., 360., 222., false, false) <= 162.);
        assert_eq!(width(800., 360., 222., false, true), 104.);
        assert_eq!(width(800., 360., 300., false, true), 88.);
    }

    #[test]
    fn phone_runes_show_real_roles_and_distinguishing_words() {
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
        let nodes = shell.snapshot().nodes;
        for (id, role) in [
            ("airburst", "TRIGGER"),
            ("ball", "EMITTER"),
            ("liquid", "EMITTER"),
            ("split", "MODIFIER"),
            ("sticky", "MODIFIER"),
            ("when_near", "TRIGGER"),
            ("on_expire", "TRIGGER"),
            ("size_up", "ENHANCEMENT"),
            ("bounce", "MODIFIER"),
        ] {
            assert_eq!(
                rune_role(&nodes[&ui::ids::CARD_CRAFT_RUNE.named(id).unwrap()]),
                role
            );
        }
        assert_eq!(compact_rune_name("material_trail", 9), "Material\nTrail");
        assert_eq!(compact_rune_name("spark_bolt", 9), "Spark\nBolt");
        assert_eq!(compact_rune_name("earth_pillar", 13), "Earth Pillar");
    }

    /// Test the actual Bevy font metrics. Node bounds alone cannot detect
    /// the last line of a rune caption spilling through its card border.
    #[test]
    fn every_touch_rune_name_and_weight_fits_at_the_minimum_safe_width() {
        use bevy::ecs::system::RunSystemOnce;
        use bevy::text::{
            ComputedTextBlock, FontCx, LayoutCx, TextElement, TextPipeline,
            load_font_assets_into_font_collection,
        };
        let mut world = World::new();
        let mut fonts = Assets::<Font>::default();
        let font_handles = crate::fonts::Fonts::add(&mut fonts);
        let theme = Theme::load(&font_handles, &mut Assets::default());
        world.insert_resource(fonts);
        world.init_resource::<FontCx>();
        world
            .run_system_once(load_font_assets_into_font_collection)
            .unwrap();
        let fonts = world.remove_resource::<Assets<Font>>().unwrap();
        let mut font_cx = world.remove_resource::<FontCx>().unwrap();
        let mut layout_cx = LayoutCx::default();
        let mut pipeline = TextPipeline::default();
        let window = Vec2::new(800. - 2. * 44., 360. - 16.);
        let mut measure = |text: &str, px: f32| {
            let font = theme.body_font_px(px);
            let item = TextElement::Text {
                text,
                font: &font,
                color: Color::WHITE,
                line_height: default(),
                letter_spacing: default(),
            };
            let size = pipeline
                .create_text_measure(
                    Entity::PLACEHOLDER,
                    &fonts,
                    std::iter::once((Entity::PLACEHOLDER, 0, item)),
                    1.,
                    &TextLayout::no_wrap(),
                    &mut ComputedTextBlock::default(),
                    &mut font_cx,
                    &mut layout_cx,
                    window,
                    default(),
                )
                .unwrap()
                .max;
            assert!(size.x > 0. && size.y > 0., "missing font for {text}");
            size
        };
        let mut shell = super::super::core::new_shell(crate::play::Mode::Real, false);
        shell.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
        // Subtract the library padding and single-pixel outline before
        // sizing each card. Reserve another pixel on each side for the rim.
        let grid =
            (window.x * TOUCH_LIBRARY_PERCENT / 100.).floor() - 2. * (TOUCH_LIBRARY_PAD + 1.);
        let w = grid * TOUCH_RUNE_PERCENT / 100.;
        assert_eq!(w.floor(), 106.);
        assert!(3. * w + 8. <= grid);
        let inner = w.floor() - 2. * (2. + TOUCH_RUNE_PAD);
        let (card_height, gap) = touch_rune_pitch(window.y);
        let height = card_height - 2. * (1. + 1.);
        assert!(4. * card_height + 3. * gap <= 190.);
        let mut failures = Vec::new();
        for filter in ["all", "enhancement"] {
            shell.act(ui::UiAction::Click(
                ui::ids::FILTER_CRAFT_CATEGORY.named(filter).unwrap(),
            ));
            let mut count = 0;
            for (id, n) in shell.snapshot().nodes {
                if !id.as_str().starts_with("card.craft.rune.") {
                    continue;
                }
                count += 1;
                let name = touch_card_name(&n.label);
                assert_eq!(name.replace('\n', " "), pretty(&n.label));
                let caption = craft::details(&n);
                let title = measure(&name, TOUCH_RUNE_TITLE);
                let detail = measure(&caption, TOUCH_RUNE_DETAIL);
                let width = (title.x + TOUCH_RUNE_GAP + TOUCH_RUNE_GLYPH).max(detail.x);
                let total = title.y.max(TOUCH_RUNE_GLYPH) + detail.y;
                if width > inner || total > height {
                    failures.push(format!(
                        "{name:?} / {caption:?} needs {width}×{total}, fits {inner}×{height}"
                    ));
                }
            }
            if filter == "all" {
                assert!(count > 30);
            } else {
                assert!(count >= 2);
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));

        // The flexible title receives only the safe minimum when all
        // buttons are present. Measure visible names using its actual wrap.
        let title_width = craft::PHONE_SPELL_W - 2. * (craft::PHONE_TITLE_PAD + 1.);
        let catalog = crate::play::real_catalog();
        for text in [
            "Warp Ball › Gas",
            "Split Ball › Gas",
            "Split Line · Dig",
            "Gunpowder Gas",
            "Ball › Brimstone Gas",
            "Arcane Flux Gas",
            "Weightless Ball",
            "Sea Glass",
        ]
        .into_iter()
        .chain(catalog.spell_names.iter().map(|(_, name)| name.as_str()))
        {
            let font = theme.body_font_px(craft::PHONE_TITLE_PX);
            let item = TextElement::Text {
                text,
                font: &font,
                color: Color::WHITE,
                line_height: bevy::text::LineHeight::Px(craft::PHONE_LINE_PX),
                letter_spacing: default(),
            };
            let mut computed = ComputedTextBlock::default();
            let mut info = pipeline
                .create_text_measure(
                    Entity::PLACEHOLDER,
                    &fonts,
                    std::iter::once((Entity::PLACEHOLDER, 0, item)),
                    1.,
                    &craft::phone_title_layout(),
                    &mut computed,
                    &mut font_cx,
                    &mut layout_cx,
                    window,
                    default(),
                )
                .unwrap();
            let size = info.compute_size(
                bevy::text::TextBounds::new_horizontal(title_width),
                &mut computed,
                &mut font_cx,
            );
            assert!(
                size.y <= 2. * craft::PHONE_LINE_PX && size.x <= title_width + 3.,
                "{text} needs {size:?}"
            );
        }
    }

    #[test]
    fn six_seat_phone_tags_keep_the_identity_when_names_collide() {
        let labels = [
            "Artificer-1234 (You)",
            "Easy Bot",
            "Artificer-123 3",
            "Easy Bot",
            "Tactical Bot",
            "Artificer-123 6 (You)",
        ];
        let expected = ["P1 You", "P2 Easy", "P3", "P4 Easy", "P5 Tact", "P6 You"];
        for (i, name) in labels.into_iter().enumerate() {
            assert_eq!(seat_tag(name, i, 7), expected[i]);
            assert!(seat_tag(name, i, 19).starts_with(&format!("P{}", i + 1)));
        }
        assert_eq!(seat_tag("Ada (You)", 0, 13), "P1 Ada (You)");
        assert_eq!(seat_tag("Ana María", 5, 7).chars().count(), 7);
        assert_eq!(seat_tag("LLM Harness Slot", 4, 19), "P5 LLM");
        if agent::league_bots_enabled() {
            assert_eq!(seat_tag("League #3", 4, 7), "P5 L#3");
        }
    }

    #[test]
    fn dock_caption_keeps_counts_without_repeating_a_generic_name() {
        let spell = UiNode::new(Role::Button, "[1] Spark Bolt").tip("Cast 3x Spark Bolt");
        assert_eq!(spell_caption(&spell, None, 45), "3x Spark Bolt");
        let mixed =
            UiNode::new(Role::Button, "[2] Spark Bolt").tip("3 shots · Spark Bolt + 2x Canister");
        assert_eq!(
            spell_caption(&mixed, None, 45),
            "3 shots · Spark Bolt + 2x Canister"
        );
        let fuse = UiNode::new(Role::Button, "[3] Brimstone Boulder")
            .tip("Cast Brimstone Boulder Drop. After 1.5s, cast Spark Bolt");
        let cue = "Brimstone Boulder Drop · 1.5s · Spark Bolt";
        assert_eq!(spell_caption(&fuse, Some(cue), 45), cue);
        let timing = "Ball (Straight, Trail) · Cooldown 5s to 1.2s";
        let live = UiNode::new(Role::Button, "[1] Ember Dart").tip(format!("Cast {timing}"));
        assert_eq!(spell_caption(&live, None, 45), timing);
        let starter =
            UiNode::new(Role::Button, "[1] Ember Dart").tip("Cast Spark Bolt with a Fire trail");
        assert_eq!(
            spell_caption(&starter, None, 45),
            "Ember Dart · Spark Bolt with a Fire trail"
        );
    }

    #[test]
    fn default_spell_titles_are_placeholders_and_never_typed_text() {
        let mut n = UiNode::new(Role::TextInput, "Spell 1").tip_full(
            "Warp Ball",
            "Name this spell.",
            ["Auto"],
            Vec::<String>::new(),
        );
        n.value = Some(String::new());
        assert_eq!(craft::name_text(&n, false), "Warp Ball");
        assert_eq!(craft::name_text(&n, true), "_");
        n.value = Some("Homeward".into());
        assert_eq!(craft::name_text(&n, true), "Homeward_");
        assert_eq!(craft::name_text(&n, false), "Homeward");
    }

    #[test]
    fn pretty_labels() {
        assert_eq!(pretty("spark_bolt"), "Spark Bolt");
        assert_eq!(pretty("homing_drift"), "Seek");
        assert_eq!(pretty("phase_step"), "Blink");
        assert_eq!(pretty("airburst"), "At Peak");
        assert_eq!(pretty("Wand 1"), "Wand 1");
        assert_eq!(pretty("(empty)"), "(empty)");
        assert_eq!(pretty("hat"), "Hat");
    }

    #[test]
    fn claim_tokens_are_masked_on_screen_only() {
        let id = QaId::parse("readout.lobby.llm_token.2").unwrap();
        let mut n = UiNode::new(Role::Readout, "Token");
        n.value = Some("a1b2c3d4e5f60718293a4b5c6d7e9f0e".into());
        assert_eq!(value_text(&id, &n), "a1b2…9f0e");
        assert_eq!(mask_token("abc"), "abc");
    }

    #[test]
    fn meters_parse() {
        assert_eq!(meter_fraction("4 / 28").map(|f| f.1), Some(false));
        assert_eq!(
            meter_fraction("100/100 (after cast 90)"),
            Some((1.0, false))
        );
        assert_eq!(meter_fraction("12 / 10"), Some((1.0, true)));
        assert_eq!(meter_fraction("ready"), None);
    }

    #[test]
    fn input_elides_and_carets() {
        assert_eq!(input_text("abc", true), "abc_");
        assert_eq!(input_text("abc", false), "abc");
        let exact = "a".repeat(44);
        assert_eq!(input_text(&exact, false), exact);

        let long = format!("arp1-invite-{}", "x".repeat(90));
        let s = input_text(&long, false);
        assert_eq!(s.chars().count(), 44);
        assert!(s.starts_with("..."), "expected ASCII ellipsis: {s:?}");
        assert!(
            !s.contains('…'),
            "must never emit U+2026 tofu ellipsis: {s:?}"
        );
        assert!(s.ends_with(&"x".repeat(41)));

        let focused = input_text(&long, true);
        assert_eq!(focused.chars().count(), 45);
        assert!(focused.starts_with("...") && focused.ends_with('_'));
        assert!(!focused.contains('…'));
    }

    #[test]
    fn forfeit_cancel_is_not_danger() {
        assert!(is_danger("btn.profile.confirm_replace"));
        assert!(!is_danger("btn.profile.merge"));
        assert!(!is_danger("btn.profile.cancel"));
        assert!(is_danger("btn.forfeit.confirm"));
        assert!(!is_danger("btn.forfeit.cancel"));
    }

    #[test]
    fn u2_compact_display_transforms() {
        assert_eq!(
            compact_transport("Fly Relay (WebSocket) 24ms"),
            "Relay 24ms"
        );
        assert_eq!(compact_transport("Fly Relay (WebSocket) —"), "Relay —");
        assert_eq!(compact_transport("P2P Fallback (WebRTC) 44ms"), "P2P 44ms");
        assert_eq!(compact_transport("Local Simulation"), "Local");
        assert_eq!(compact_transport("Reconnecting..."), "Reconnecting...");

        assert_eq!(compact_spellbook("Ignis · ready-made"), "Ignis");
        assert_eq!(compact_spellbook("Codex 1"), "Codex 1");

        assert_eq!(compact_wind("+0.00"), (0, "· Calm".to_owned()));
        assert_eq!(compact_wind("-0.40"), (-1, "0.4".to_owned()));
        assert_eq!(compact_wind("+0.13"), (1, "0.13".to_owned()));
        assert_eq!(compact_wind("+1.00"), (1, "1.0".to_owned()));

        assert_eq!(compact_round("Round 2"), "Rd 2");
        assert_eq!(compact_timer("18"), "18s");
        for (clock, drawn) in [
            ("1:30", "Lava in 1:30"),
            ("0:01", "Lava in 0:01"),
            ("SD", "Lava rising"),
            ("LAVA", "LAVA"),
            ("∞", "∞"),
        ] {
            assert_eq!(compact_timer(clock), drawn);
        }

        assert_eq!(compact_spell_value("ready"), "");
        assert_eq!(compact_spell_value("2 turns"), "· 2 turns");
        assert_eq!(compact_spell_value("1 second"), "· 1 second");
        assert_eq!(compact_spell_value("USED"), "· USED");
    }

    #[test]
    fn slider_zero_lights_zero_segments() {
        let lit_count = |idx: Option<usize>, val: &str, len: usize| {
            (0..len)
                .filter(|&i| slider_segment_style(idx, val, i) != SliderSegStyle::Empty)
                .count()
        };
        // 11-step audio slider at 0 -> strictly 0 lit gold bars (P2-3).
        assert_eq!(lit_count(Some(0), "0", 11), 0);
        // 10% lights segments 0..=1; 100% lights all 11.
        assert_eq!(lit_count(Some(1), "10", 11), 2);
        assert_eq!(
            slider_segment_style(Some(1), "10", 0),
            SliderSegStyle::Filled
        );
        assert_eq!(slider_segment_style(Some(1), "10", 1), SliderSegStyle::Head);
        assert_eq!(lit_count(Some(10), "100", 11), 11);
        // 1..=2 Outline Width slider has no 0 option: 1 lights 1 bar, 2 lights 2 bars.
        assert_eq!(lit_count(Some(0), "1", 2), 1);
        assert_eq!(lit_count(Some(1), "2", 2), 2);
    }

    #[test]
    fn controls_swap_notice_uses_gold_info_not_error() {
        assert!(is_controls_info_notice(
            "err.controls.conflict",
            "Swapped E (Swift Utility) with Q (Spell 6)"
        ));
        assert!(is_controls_info_notice(
            "err.controls.conflict",
            "I moved from Pin Inspect to Swift Utility"
        ));
        assert!(!is_controls_info_notice(
            "err.controls.conflict",
            "Ctrl is reserved and cannot be bound"
        ));
        assert!(!is_controls_info_notice(
            "err.join.invalid",
            "Swapped something"
        ));
    }

    #[test]
    fn share_code_preview_bounds_long_map_codes() {
        let short = "arb2.abc123";
        assert_eq!(preview_share_code(short, 220), short);

        let long = format!("arl1.{}", "a".repeat(8_995));
        assert_eq!(long.len(), 9_000);
        let preview = preview_share_code(&long, 220);
        assert!(preview.starts_with("arl1.aaaa"));
        assert!(preview.is_ascii() && preview.ends_with("... (9000 chars)"));
        assert!(preview.chars().count() < 250);

        let id = QaId::parse("readout.share.code").unwrap();
        let mut node = ui::UiNode::new(Role::Readout, "Code");
        node.value = Some(long);
        let rendered = value_text(&id, &node);
        assert_eq!(rendered, preview);
    }

    #[test]
    fn the_banner_says_resolving_after_a_pass_as_after_a_cast() {
        for raw in ["chaos_resolution", "turn_resolve"] {
            assert!(plays_out(Some(raw), false), "{raw}: no countdown");
            assert_eq!(phase_text(raw), "Resolving...");
        }
        for raw in ["turn_intro", "action", "retreat", "sandbox", "waiting"] {
            assert!(!plays_out(Some(raw), false), "{raw}");
        }
        assert!(!plays_out(Some("turn_resolve"), true), "the match is over");
        assert!(!plays_out(None, false));
    }

    #[test]
    fn a_phones_spell_summary_shows_whole_lines_and_leaves_the_library_its_rows() {
        let inside = PHONE_SUMMARY_PX - 2. * PHONE_SUMMARY_PAD_PX - 1.;
        assert_eq!(inside % PHONE_SUMMARY_LINE_PX, 0., "no line is cut in half");
        // With 58 the library ended eight pixels above the end of its fourth row on a phone of 844 by 390,
        // and a rune that is not whole cannot be touched.
        const { assert!(PHONE_SUMMARY_PX <= 50.) };
    }

    #[test]
    fn unlimited_and_post_match_timer_never_crimson() {
        let mut hud = ui::HudFacts {
            phase: Some(sim::TurnPhase::Action),
            ticks_left: Some(60),
            ..ui::HudFacts::default()
        };
        assert!(hud_timer_low(&hud, false), "active 1s Action turn is low");
        assert!(
            !hud_timer_low(&hud, true),
            "post-match must never render crimson 1s"
        );

        hud.ticks_left = None;
        assert!(
            !hud_timer_low(&hud, false),
            "Unlimited turn timer must never render crimson"
        );

        hud.ticks_left = Some(60);
        for non_action in [
            sim::TurnPhase::TurnIntro,
            sim::TurnPhase::TurnResolve,
            sim::TurnPhase::Chaos,
            sim::TurnPhase::Retreat,
            sim::TurnPhase::Sandbox,
        ] {
            hud.phase = Some(non_action);
            assert!(
                !hud_timer_low(&hud, false),
                "phase {non_action:?} with 1s left must not trigger crimson turn countdown"
            );
        }
    }

    #[test]
    fn storm_clock_never_promises_lava() {
        for (raw, drawn) in [("1:30", "Storm in 1:30"), ("SD", "Storm"), ("18", "18s")] {
            let mut n = UiNode::new(Role::Hud, "Storm timer");
            n.value = Some(raw.to_owned());
            assert_eq!(value_text(&ui::ids::HUD_TIMER_TURN.id(), &n), drawn);
        }
    }

    #[test]
    fn sudden_death_display_marks_unimplemented_coming_soon() {
        let id = ui::ids::SELECT_LOBBY_SUDDEN_DEATH.id();
        let node = |v: &str| {
            let mut n = UiNode::new(Role::Select, "Sudden Death");
            n.value = Some(v.to_owned());
            n
        };
        assert_eq!(
            value_text(&id, &node("Rising Lava Tide")),
            "Rising Lava Tide"
        );
        assert_eq!(value_text(&id, &node("Off")), "Off");
        assert_eq!(
            value_text(&id, &node("Alchemical Storm")),
            "Alchemical Storm"
        );
        assert_eq!(
            value_text(&id, &node("Ceiling Collapse")),
            "Ceiling Collapse (Coming Soon)"
        );
        assert_eq!(
            value_text(&id, &node("Runic Meltdown")),
            "Runic Meltdown (Coming Soon)"
        );
    }
}
