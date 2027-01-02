//! The `bevy_ui` view of the `ui` model (tech §10, track D2).
//!
//! - [`core`]: the `ui` shell (stub services for now), what walkers can see, and the
//!   `window.__artificers_ui` bridge's JSON surface.
//! - [`layout`]: per-screen regions and id rules (data); [`view`]: the generic by-role renderer;
//!   [`input`]: pointer and keyboard → `UiAction`; [`canvas`]: editor canvas images;
//!   [`theme`]: `theme.ron` tokens and the OFL fonts.
//!
//! Frame order: `PreUpdate` input (against last frame's measured rects) → `Update` clock, then
//! sync the entity tree to the snapshot → `PostUpdate` (after layout) measure rects into the
//! core for `bounds`, hit-testing and the bridge.

pub mod anvil;
mod bench_art;
pub mod canvas;
pub mod core;
mod digits;
mod glyph;
pub mod input;
pub mod joystick;
pub mod layout;
#[cfg(test)]
pub(crate) mod layout_check;
mod lobby_art;
mod metalwork;
pub(crate) mod notices;
pub mod party;
mod rail_drag;
pub mod replay;
pub(crate) mod roster;
mod testbox;
pub mod theme;
pub mod tooltip;
pub mod view;
pub mod wardrobe_preview;

use std::collections::BTreeMap;

use bevy::camera::ClearColorConfig;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, Outline, UiGlobalTransform, UiScale, UiSystems};
use bevy::window::PrimaryWindow;
use ui::{QaId, Role, UiAction};

pub use crate::shell::SafeAreaInsets;

use self::canvas::CanvasImages;
use self::input::{HitList, ScrollList, ScrollTarget};
use self::theme::Theme;
use self::view::{BaseBorder, Bind, BuildCtx, Hit, Layer, QaTag, ScrollClip, UiRoot};

/// Logical design size: the view is laid out for 1280×720 and scaled to the window.
pub const DESIGN: Vec2 = Vec2::new(1280.0, 720.0);

pub struct UiViewPlugin;

impl Plugin for UiViewPlugin {
    fn build(&self, app: &mut App) {
        digits::share_pages(app);
        app.init_resource::<HitList>()
            .init_resource::<ScrollList>()
            .init_resource::<tooltip::TooltipTargets>()
            .init_resource::<tooltip::TooltipState>()
            .init_resource::<SafeAreaInsets>()
            .insert_resource(crate::juice::HudOwnsCallouts)
            .init_resource::<crate::input::InputGate>()
            .init_resource::<CanvasImages>()
            .init_resource::<crate::anvil::AnvilTextures>()
            .init_resource::<Synced>()
            .add_systems(
                Startup,
                (setup, (joystick::setup, tooltip::setup, rail_drag::setup)).chain(),
            )
            .add_systems(PreUpdate, input::pointer_and_keys.after(InputSystems))
            .add_systems(
                Update,
                (
                    scale_to_window,
                    drain_clipboard,
                    clock,
                    sync,
                    (tooltip::update, rail_drag::update),
                    joystick::update,
                    audio_out,
                    visuals_out,
                )
                    .chain()
                    .after(crate::play::ForwardInput)
                    .before(crate::game::GameSet::Tick),
            )
            .add_systems(
                PostUpdate,
                (
                    notices::place,
                    tooltip::place,
                    roster::clear_health,
                    roster::clear_caption,
                    measure,
                    hover_style,
                    roster::see_through,
                )
                    .chain()
                    .after(UiSystems::PostLayout)
                    // Measure only after both the hit order and inherited
                    // visibility reflect newly opened menus and tooltips.
                    .after(UiSystems::Stack)
                    .after(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
            )
            .add_systems(Last, digits::draw)
            .add_systems(
                Update,
                (
                    wardrobe_preview::animate.after(sync),
                    view::run_out_pass.after(sync),
                    view::light_the_rest.after(sync),
                ),
            );
    }
}

/// A render layer nothing in the world uses: the UI camera's (UI nodes ignore render layers).
const UI_ONLY_LAYER: usize = 26;

/// Cached non-snapshot inputs to `view::structure_key` so idle frames can confirm an unchanged
/// structure with `Arc::ptr_eq` and avoid allocating the ~4 KB key string every frame.
#[derive(Default)]
struct StructureInputs {
    behind_ptr: usize,
    focus: Option<QaId>,
    open_select: Option<QaId>,
    generation: u64,
    active_screen: Option<QaId>,
    max_hp: u16,
    my_turn: bool,
    local_seat: Option<sim::SeatId>,
    spell_tips: [[u8; 3]; sim::SLOTS],
    wind_sign: i8,
    timer_low: bool,
    artificers: Vec<(u8, Option<u8>, bool, bool, bool, bool)>,
    viewport_px: (i32, i32),
    safe_area_px: (i32, i32, i32, i32),
    inspected_module: Option<QaId>,
    match_over: bool,
    sudden_death: bool,
    full_tide: bool,
    title_hub: (
        bool,
        crate::workshop::State,
        Option<&'static str>,
        bool,
        u32,
        u32,
        u32,
    ),
    party_header: Option<(
        proto::PartyCode,
        proto::MemberId,
        bool,
        bool,
        Option<proto::MemberId>,
    )>,
    follow_secs: Option<u32>,
    party_members: Vec<proto::PartyMember>,
}

impl StructureInputs {
    #[allow(clippy::too_many_arguments)]
    fn matches(
        &self,
        snap: &ui::UiSnapshot,
        behind_ptr: usize,
        focus: Option<&QaId>,
        open_select: Option<&QaId>,
        generation: u64,
        hud: &ui::HudFacts,
        max_hp: u16,
        my_turn: bool,
        local_seat: Option<sim::SeatId>,
        spell_tips: [[u8; 3]; sim::SLOTS],
        viewport: Vec2,
        safe_area: SafeAreaInsets,
        inspected_module: Option<&QaId>,
        party: &party::PartyViewData<'_>,
        match_over: bool,
        sudden_death: bool,
        hub: crate::hub::Status,
        win_size: (f32, f32),
        scale: f32,
    ) -> bool {
        if self.behind_ptr != behind_ptr
            || self.generation != generation
            || self.active_screen.as_ref() != Some(&snap.active_screen)
            || self.focus.as_ref() != focus
            || self.open_select.as_ref() != open_select
            || self.match_over != match_over
            || self.sudden_death != sudden_death
            || self.full_tide != hud.full_tide
            || self.follow_secs != party.follow_remaining_ms.map(|ms| ms.div_ceil(1000))
        {
            return false;
        }
        if snap.layout == ui::LayoutMode::CompactTouch {
            let vp = (viewport.x.round() as i32, viewport.y.round() as i32);
            let sa = (
                safe_area.top.round() as i32,
                safe_area.right.round() as i32,
                safe_area.bottom.round() as i32,
                safe_area.left.round() as i32,
            );
            if self.viewport_px != vp
                || self.safe_area_px != sa
                || self.inspected_module.as_ref() != inspected_module
            {
                return false;
            }
        }
        if snap.active_screen.as_str() == "screen.match_hud" {
            let timer_low = view::hud_timer_low(hud, match_over);
            if self.max_hp != max_hp
                || self.my_turn != my_turn
                || self.local_seat != local_seat
                || self.spell_tips != spell_tips
                || self.wind_sign != hud.wind_pct.signum()
                || self.timer_low != timer_low
                || self.artificers.len() != hud.artificers.len()
            {
                return false;
            }
            for (cached, w) in self.artificers.iter().zip(&hud.artificers) {
                let entry = (
                    w.id.0,
                    w.seat.map(|s| s.0),
                    w.is_local,
                    w.is_active,
                    w.hp.saturating_mul(4) <= max_hp,
                    w.hp == 0,
                );
                if *cached != entry {
                    return false;
                }
            }
        }
        if snap.active_screen.as_str() == "screen.title" {
            let th = (
                hub.active && !hub.lab_loaded,
                hub.connection,
                hub.nearest,
                hub.moved,
                win_size.0.to_bits(),
                win_size.1.to_bits(),
                scale.to_bits(),
            );
            if self.title_hub != th {
                return false;
            }
        }
        let header_match = match (&self.party_header, party.state) {
            (Some((code, leader, open, can_launch, me)), Some(p)) => {
                *code == p.code
                    && *leader == p.leader
                    && *open == p.open
                    && *can_launch == p.members_can_launch
                    && *me == party.me
            }
            (None, None) => true,
            _ => false,
        };
        if !header_match {
            return false;
        }
        match party.state {
            None => self.party_members.is_empty(),
            Some(p) => self.party_members == p.members,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        snap: &ui::UiSnapshot,
        behind_ptr: usize,
        focus: Option<&QaId>,
        open_select: Option<&QaId>,
        generation: u64,
        hud: &ui::HudFacts,
        max_hp: u16,
        my_turn: bool,
        local_seat: Option<sim::SeatId>,
        spell_tips: [[u8; 3]; sim::SLOTS],
        viewport: Vec2,
        safe_area: SafeAreaInsets,
        inspected_module: Option<&QaId>,
        party: &party::PartyViewData<'_>,
        match_over: bool,
        sudden_death: bool,
        hub: crate::hub::Status,
        win_size: (f32, f32),
        scale: f32,
    ) {
        self.behind_ptr = behind_ptr;
        self.focus = focus.cloned();
        self.open_select = open_select.cloned();
        self.generation = generation;
        self.active_screen = Some(snap.active_screen.clone());
        self.max_hp = max_hp;
        self.my_turn = my_turn;
        self.local_seat = local_seat;
        self.spell_tips = spell_tips;
        self.wind_sign = hud.wind_pct.signum();
        self.timer_low = view::hud_timer_low(hud, match_over);
        self.artificers.clear();
        for w in &hud.artificers {
            self.artificers.push((
                w.id.0,
                w.seat.map(|s| s.0),
                w.is_local,
                w.is_active,
                w.hp.saturating_mul(4) <= max_hp,
                w.hp == 0,
            ));
        }
        self.viewport_px = (viewport.x.round() as i32, viewport.y.round() as i32);
        self.safe_area_px = (
            safe_area.top.round() as i32,
            safe_area.right.round() as i32,
            safe_area.bottom.round() as i32,
            safe_area.left.round() as i32,
        );
        self.inspected_module = inspected_module.cloned();
        self.match_over = match_over;
        self.sudden_death = sudden_death;
        self.full_tide = hud.full_tide;
        self.title_hub = (
            hub.active && !hub.lab_loaded,
            hub.connection,
            hub.nearest,
            hub.moved,
            win_size.0.to_bits(),
            win_size.1.to_bits(),
            scale.to_bits(),
        );
        self.party_header = party.state.map(|p| {
            (
                p.code.clone(),
                p.leader,
                p.open,
                p.members_can_launch,
                party.me,
            )
        });
        self.follow_secs = party.follow_remaining_ms.map(|ms| ms.div_ceil(1000));
        self.party_members.clear();
        if let Some(p) = party.state {
            self.party_members.extend(p.members.iter().cloned());
        }
    }
}

/// What the current tree was built from.
#[derive(Resource, Default)]
struct Synced {
    key: String,
    /// Real milliseconds not yet ticked.
    carry_ms: f32,
    /// Snapshot whose texts were last refreshed into the current tree.
    snap: Option<std::sync::Arc<ui::UiSnapshot>>,
    /// Last backdrop snapshot pointer (kept alive while `key_inputs` references its address).
    behind: Option<std::sync::Arc<ui::UiSnapshot>>,
    /// Last live testbox override (`label\0status`) refreshed into the tree.
    testbox: String,
    /// Cached inputs to `view::structure_key` for zero-alloc `Arc::ptr_eq` short-circuiting.
    key_inputs: Option<StructureInputs>,
    /// True after a rebuild, text refresh, or initial boot so `measure()` runs.
    measure_dirty: bool,
    /// Visible portion of a stack of phone notices, in physical pixels.
    notice_clip: Option<Rect>,
    /// Desktop Runic Anvil notice column selection and last built column.
    forge_col: notices::ForgeColumn,
    forge_built: notices::ForgeColumn,
    forge_sig: Option<notices::ForgeSig>,
    /// Last `(viewport_size_rounded, scale_factor_bits)` processed by `measure()`.
    last_measure_win: (IVec2, u32),
}

fn setup(
    mut commands: Commands,
    fonts: Res<crate::fonts::Fonts>,
    mut images: ResMut<Assets<Image>>,
) {
    commands.insert_resource(Theme::load(&fonts, &mut images));
    // The UI draws over the world camera (C2 owns order 0) without clearing it.
    commands.spawn((
        Camera2d,
        Camera {
            order: 10,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        IsDefaultUiCamera,
        // UI only: as a `Camera2d` it would also draw the world's 2D meshes and sprites at
        // 1:1 (Neon D2 must-fix: a picture-in-picture arena copy at the screen centre).
        bevy::camera::visibility::RenderLayers::layer(UI_ONLY_LAYER),
        // Must match C2's cameras on the same window target (sample counts must agree).
        Msaa::Off,
    ));
    #[cfg(target_arch = "wasm32")]
    {
        bridge::install_bridge();
        crate::clipboard::install_listeners();
    }
    core::with(|c| {
        c.begin_visit();
        c.synced = false;
    });
}

/// Read the model directly so Swift and an explicitly empty selection stay distinct.
pub fn cast_selection() -> (ui::CastSelection, u64) {
    core::with(|c| {
        let model = &c.shell.model;
        let active = matches!(model.screen(), ui::model::Screen::Match { .. })
            && model.modals().is_empty()
            && !model.feedback_active();
        (
            if active {
                model.cast_selection()
            } else {
                ui::CastSelection::Disarmed
            },
            model.selection_revision(),
        )
    })
}

/// A world click at a cell (C2's released charge in a local match): the model validates it and
/// sends the cast.
pub fn world_click(x: i32, y: i32) {
    core::with(|c| {
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_HUD_WORLD.id(),
            op: ui::CanvasOp::ClickAt { x, y },
        })
    });
}

/// [`world_click`] from a browser event between frames (`early_input.rs`); `false` when the
/// UI core is in use.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn try_world_click(x: i32, y: i32) -> bool {
    core::try_with(|c| {
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_HUD_WORLD.id(),
            op: ui::CanvasOp::ClickAt { x, y },
        })
    })
    .is_some()
}

/// Keeps `UiModel`'s selected spell in sync with an explicit slot request (e.g. scripted cast).
pub fn select_spell(slot: u8) {
    core::with(|c| {
        c.shell.model.set_selected_spell(slot);
        c.synced = false;
    });
}

/// Syncs `UiScale`, native `LayoutMode` fallback, `SafeAreaInsets`, and cancel-cast.
/// Desktop uses quarter-step scaling from 1280×720; `CompactTouch` uses `UiScale(1.0)` against
/// the real viewport CSS px (mobile spec §1.3, §7.1). On wasm32, `crate::shell::ShellPlugin` is
/// the single source of truth for layout detection and `SafeAreaInsets`.
fn scale_to_window(
    window: Single<&Window, With<PrimaryWindow>>,
    mut scale: ResMut<UiScale>,
    mut safe_area: ResMut<SafeAreaInsets>,
    mut local_input: Option<ResMut<crate::input::LocalInput>>,
    mut pointer: Option<ResMut<crate::pointer::Pointer>>,
    mut paint: Option<ResMut<crate::paint::PaintState>>,
) {
    let size = Vec2::new(window.width(), window.height());
    let layout = core::with(|c| {
        if safe_area.is_changed() {
            c.safe_area = safe_area.clamped();
        } else if *safe_area != c.safe_area {
            *safe_area = c.safe_area;
        }
        if c.cancel_cast_pending {
            c.cancel_cast_pending = false;
            if let Some(p) = pointer.as_deref_mut() {
                p.abort_slingshot();
            }
            if let Some(ps) = paint.as_deref_mut() {
                ps.cancel();
                ps.cancel_requested = true;
            }
            if let Some(local) = local_input.as_deref_mut() {
                local.charging = None;
                local.slingshot_power = None;
                local.buttons &= !sim::buttons::CHARGE;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let ov = c.layout_override.map_or(
                crate::shell::LayoutOverride::Auto,
                crate::shell::LayoutOverride::Force,
            );
            let want = crate::shell::detect_layout(ov, false, size.x, size.y);
            if c.shell.model.layout() != want {
                c.shell.set_layout(want);
                c.synced = false;
            }
        }
        c.shell.model.layout()
    });
    let s = match layout {
        ui::LayoutMode::CompactTouch => 1.0,
        ui::LayoutMode::Desktop => {
            let raw = (size / DESIGN).min_element().max(0.5);
            // Quarter steps keep the pixel fonts crisp.
            (raw * 4.0).floor() / 4.0
        }
    };
    if (scale.0 - s).abs() > f32::EPSILON {
        scale.0 = s;
    }
}

/// Delivers asynchronous browser clipboard results before layout sync (runs even under manual clock).
fn drain_clipboard(_main: bevy::ecs::system::NonSendMarker) {
    let replies = crate::clipboard::drain_replies();
    if !replies.is_empty() {
        core::with(|c| c.apply_clipboard_replies(replies));
    }
}

/// Real time drives the model unless a walker took the clock (`cmd({manual_clock: true})`).
fn clock(
    time: Res<Time>,
    mut synced: ResMut<Synced>,
    // Ticking reaches the local match in `crate::play`'s thread-local.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let dt = time.delta_secs() * 1000.0;
    core::with(|c| {
        if c.manual_clock {
            synced.carry_ms = 0.0;
            return;
        }
        let total = (synced.carry_ms + dt).min(100.0);
        let whole = total.floor();
        synced.carry_ms = total - whole;
        if whole >= 1.0 {
            c.tick(whole as u32);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn sync(
    time: Res<Time>,
    mut commands: Commands,
    window: Single<&Window, With<PrimaryWindow>>,
    theme: Res<Theme>,
    mut synced: ResMut<Synced>,
    mut canvases: ResMut<CanvasImages>,
    mut anvil_textures: ResMut<crate::anvil::AnvilTextures>,
    mut images: ResMut<Assets<Image>>,
    roots: Query<Entity, With<UiRoot>>,
    tags: Query<(&QaTag, &ComputedNode, &UiGlobalTransform)>,
    mut hud_refresh: view::HudRefresh,
    mut blueprints: Query<&mut ImageNode, With<canvas::BlueprintImage>>,
    scale: Res<UiScale>,
) {
    let viewport = Vec2::new(window.width(), window.height());
    core::with(|c| {
        let usable = viewport.x - c.safe_area.left - c.safe_area.right;
        (c.shell.model).set_rail_room(view::rail_room(usable.max(320.)));
        if c.shell.model.fold_tools(view::tools_without_room(usable))
            && c.open_select.as_ref().is_some_and(input::is_menu)
        {
            // Its button moves and its entries change.
            c.close_dropdown();
        }
        if c.shell.model.combo().is_some() {
            // The page itself: a dialog on top has none of the row's buttons, and the page stays visible behind it.
            let page = c.shell.model.view_screen_arc();
            let compact = page.layout == ui::LayoutMode::CompactTouch;
            let row = compact.then(|| view::combos::TopRow::plan(&page, usable.max(320.)));
            (c.shell.model).fit_use_label(|s| row.as_ref().is_none_or(|r| r.fits(s)));
        }
        let snap = c.shell.snapshot_arc();
        if let Some(index) = c.reveal_book.take() {
            view::books::reveal(
                &mut c.scroll_offsets,
                index,
                c.shell.model.open_row(),
                view::books::Room {
                    usable: Vec2::new(
                        (viewport.x - c.safe_area.left - c.safe_area.right).max(320.),
                        (viewport.y - c.safe_area.top - c.safe_area.bottom).max(240.),
                    ),
                    compact: snap.layout == ui::LayoutMode::CompactTouch,
                    party: c.shell.model.party().is_some(),
                    kept: c.shell.model.codex().kept() > 0,
                    find: c.shell.model.can_find_books(),
                },
            );
        }
        let op = c.shell.sim.preview_op.take();
        let mut preview_created = false;
        let mut testbox_override: Option<(ui::QaId, String, String)> = None;
        if c.mode == crate::play::Mode::Real && snap.active_screen.as_str() == "screen.spellcraft" {
            if snap.open_modals.is_empty() {
                let dt = if c.manual_clock {
                    0.0
                } else {
                    time.delta_secs()
                };
                preview_created =
                    canvases
                        .testbox
                        .update(&c.shell.model, op, dt, &theme, &mut images);
                testbox_override = Some((
                    ui::ids::CANVAS_CRAFT_TESTBOX.id(),
                    canvases.testbox.target(),
                    canvases.testbox.status().to_owned(),
                ));
            }
        } else if canvases.testbox.image().is_some() {
            canvases.testbox = default();
        }
        let testbox_key = testbox_override
            .as_ref()
            .map(|(_, l, v)| format!("{l}\0{v}"))
            .unwrap_or_default();
        // Always derive the dimmed backdrop directly from the latest model state so match-ending
        // HP (`0 HP` on KO) and post-match timer state never freeze on a stale pre-modal frame.
        let behind = (!snap.open_modals.is_empty()).then(|| c.shell.model.view_screen_arc());
        let match_over = snap
            .open_modals
            .iter()
            .any(|m| m.as_str() == "modal.post_match");
        let sudden_death = crate::play::sudden_death_active();
        // The open map selector browses local documents. A level is sent
        // to the room only when the player commits a specific map.
        let map_id = ui::ids::SELECT_LOBBY_MAP.id();
        // A list goes with its button (and its row target), as when a turned phone folds More or a
        // lobby row shifts to another player.
        if c.open_select.as_ref().is_some_and(|id| {
            !snap
                .nodes
                .get(id)
                .is_some_and(|n| n.enabled && n.target == c.open_select_target)
        }) {
            c.close_dropdown();
        }
        let choosing = c.open_select.as_ref() == Some(&map_id);
        let changed = canvases
            .choices
            .update(choosing, &c.shell.model, &theme, &mut images);
        let usable = viewport
            - Vec2::new(
                c.safe_area.left + c.safe_area.right,
                c.safe_area.top + c.safe_area.bottom,
            );
        let grid = view::arena_picker::Grid::new(
            snap.layout == ui::LayoutMode::CompactTouch,
            usable,
            if choosing { canvases.choices.len() } else { 0 },
            canvases.choices.selected,
            c.open_select_idx,
        );
        let changed_grid = c.arena_grid != grid;
        c.arena_grid = grid;
        let new_image = preview_created
            | changed_grid
            | changed
            | canvases.arena.update(
                &c.shell.model,
                c.shell.rooms.received_level(),
                &theme,
                &mut images,
            )
            | canvases.update(&c.shell.model, &c.shell.sim, &snap, &theme, &mut images)
            | anvil_textures.update(&c.shell.model, &snap, &mut images);
        let model = &c.shell.model;
        let hud = model.hud_facts();
        let my_turn = model.my_turn();
        let local_seat = model.hud_seat();
        let max_hp = model.room().map_or(120, |r| r.lobby.config.hp).max(1);
        let max_lives = (model.room()).map_or(sim::LIVE_TRIAL_LIVES, |r| {
            ui::model::live_mode::lives(&r.lobby.config)
        });
        let retreat_ticks = model
            .room()
            .map_or(180, |r| r.lobby.config.phase_ticks.retreat)
            .max(1);
        // A work in progress can differ from the book equipped for a duel.
        let forge = snap.active_screen.as_str() == "screen.spellcraft";
        let visible_book = if forge {
            model.forge_preview().0
        } else {
            model.hud_book_ref()
        };
        let spell_tips: [[u8; 3]; sim::SLOTS] = std::array::from_fn(|i| {
            crate::elements::spell_element(&model.catalog().tables, visible_book, i as u8).tip
        });
        let spell_colors: [Color; sim::SLOTS] = spell_tips.map(|[r, g, b]| Color::srgb_u8(r, g, b));
        let party_view = party::PartyViewData {
            state: model.party(),
            me: model.party_member_id(),
            follow_remaining_ms: model.party_follow_remaining_ms(),
            practice_friend: model.practice_friend(),
        };
        let behind_ptr = behind
            .as_ref()
            .map_or(0, |b| std::sync::Arc::as_ptr(b) as usize);
        let snap_same = synced
            .snap
            .as_ref()
            .is_some_and(|prev| std::sync::Arc::ptr_eq(prev, &snap));
        let win_size = (window.width(), window.height());
        let in_desktop_forge = snap.layout == ui::LayoutMode::Desktop
            && snap.active_screen.as_str() == "screen.spellcraft"
            && snap.open_modals.is_empty()
            && !snap.nodes.contains_key(&ui::ids::READOUT_COMBO_RULE.id());
        let synced_ref = &mut *synced;
        let forge_col = notices::sync_forge_column(
            &mut synced_ref.forge_col,
            &mut synced_ref.forge_sig,
            in_desktop_forge,
            &snap,
            win_size,
            scale.0,
        );
        // Gate `view::structure_key` (~4 KB String alloc) behind `Arc::ptr_eq` + cheap field checks.
        if snap_same
            && !new_image
            && !roots.is_empty()
            && !synced.key.is_empty()
            && synced.forge_built == forge_col
            && synced.key_inputs.as_ref().is_some_and(|ki| {
                ki.matches(
                    &snap,
                    behind_ptr,
                    c.focus.as_ref(),
                    c.open_select.as_ref(),
                    c.generation,
                    hud,
                    max_hp,
                    my_turn,
                    local_seat,
                    spell_tips,
                    viewport,
                    c.safe_area,
                    c.inspected_module.as_ref(),
                    &party_view,
                    match_over,
                    sudden_death,
                    c.hub,
                    win_size,
                    scale.0,
                )
            })
        {
            for mut image in &mut blueprints {
                if image.rect != canvases.level_region {
                    image.rect = canvases.level_region;
                }
            }
            if synced.testbox != testbox_key {
                view::refresh(
                    &mut commands,
                    &theme,
                    &snap,
                    c.focus.as_ref(),
                    hud,
                    model.dock_cooldowns(),
                    max_hp,
                    retreat_ticks,
                    &mut hud_refresh,
                    testbox_override
                        .as_ref()
                        .map(|(id, label, value)| (id, label.as_str(), Some(value.as_str()))),
                    || my_turn.then(|| model.hud_cast_stats()).flatten(),
                    || {
                        my_turn
                            .then(|| model.hud_short_cast(view::caption_limit(snap.layout)))
                            .flatten()
                    },
                );
                synced.testbox = testbox_key;
                synced.measure_dirty = true;
            }
            return;
        }
        let mut key = view::structure_key(
            &snap,
            behind.as_deref(),
            c.focus.as_ref(),
            c.open_select.as_ref(),
            c.generation,
            hud,
            max_hp,
            my_turn,
            local_seat,
            spell_tips,
            viewport,
            c.safe_area,
            c.inspected_module.as_ref(),
            party_view,
            match_over,
            sudden_death,
        );
        if snap.active_screen.as_str() == "screen.title" {
            use std::fmt::Write;
            key.push(if c.hub.active && !c.hub.lab_loaded {
                'f'
            } else {
                'v'
            });
            let _ = write!(
                key,
                "|lab:{:?}:{:?}:{}:{}x{}:{}",
                c.hub.connection,
                c.hub.nearest,
                c.hub.moved,
                window.width(),
                window.height(),
                scale.0
            );
        }
        if in_desktop_forge {
            use std::fmt::Write;
            let _ = write!(key, "|fc:{forge_col:?}");
        }
        if key == synced.key && !new_image && !roots.is_empty() {
            for mut image in &mut blueprints {
                if image.rect != canvases.level_region {
                    image.rect = canvases.level_region;
                }
            }
            if !snap_same || synced.testbox != testbox_key {
                view::refresh(
                    &mut commands,
                    &theme,
                    &snap,
                    c.focus.as_ref(),
                    hud,
                    model.dock_cooldowns(),
                    max_hp,
                    retreat_ticks,
                    &mut hud_refresh,
                    testbox_override
                        .as_ref()
                        .map(|(id, label, value)| (id, label.as_str(), Some(value.as_str()))),
                    || my_turn.then(|| model.hud_cast_stats()).flatten(),
                    || {
                        my_turn
                            .then(|| model.hud_short_cast(view::caption_limit(snap.layout)))
                            .flatten()
                    },
                );
                synced.snap = Some(std::sync::Arc::clone(&snap));
                synced.testbox = testbox_key;
                synced.measure_dirty = true;
            }
            synced.behind = behind;
            synced
                .key_inputs
                .get_or_insert_with(StructureInputs::default)
                .record(
                    &snap,
                    behind_ptr,
                    c.focus.as_ref(),
                    c.open_select.as_ref(),
                    c.generation,
                    hud,
                    max_hp,
                    my_turn,
                    local_seat,
                    spell_tips,
                    viewport,
                    c.safe_area,
                    c.inspected_module.as_ref(),
                    &party_view,
                    match_over,
                    sudden_death,
                    c.hub,
                    win_size,
                    scale.0,
                );
            return;
        }
        // Rects of the last layout, in UI logical px (anchor for the dropdown).
        let mut ui_rects = BTreeMap::new();
        for (tag, node, xf) in &tags {
            let r = rect_of(node, xf);
            let k = node.inverse_scale_factor;
            ui_rects.insert(tag.0.clone(), Rect::from_corners(r.min * k, r.max * k));
        }
        for e in &roots {
            commands.entity(e).despawn();
        }
        let options = |id: &QaId| model.options(id);
        let ctx = BuildCtx {
            hub: c.hub,
            scale: scale.0,
            theme: &theme,
            forge,
            combo: model.combo(),
            rune_menu: c
                .open_select
                .as_ref()
                .filter(|sel| **sel == ui::ids::SELECT_CRAFT_MAT_PARAM.id())
                .and_then(|_| model.rune_menu()),
            opening: view::LobbyGuide::load(model, &theme),
            layout: snap.layout,
            suggested: (snap.nodes.get(&ui::ids::BTN_CRAFT_SUGGEST.id()))
                .and_then(|n| n.target.clone()),
            to_spend: (snap.nodes.get(&ui::ids::METER_CRAFT_BOOK_BUDGET.id()))
                .and_then(|n| Some(n.value.as_deref()?.split(' ').next()?.to_owned())),
            small_rail: snap.nodes.contains_key(&ui::ids::BTN_CRAFT_RAIL_NEXT.id())
                || (snap.nodes.keys())
                    .filter(|id| id.as_str().starts_with("slot.craft.rune."))
                    .count()
                    > 6,
            forge_adjusting: snap.nodes.contains_key(&ui::ids::BTN_CRAFT_TUNE_DOWN.id())
                || snap.nodes.contains_key(&ui::ids::BTN_CRAFT_TUNE_UP.id())
                || snap
                    .nodes
                    .contains_key(&ui::ids::SELECT_CRAFT_MAT_PARAM.id())
                || snap.nodes.contains_key(&ui::ids::BTN_CRAFT_SHAPE.id()),
            forge_split_row: snap
                .nodes
                .contains_key(&ui::ids::SELECT_CRAFT_MAT_PARAM.id())
                && (snap.nodes.contains_key(&ui::ids::BTN_CRAFT_TUNE_DOWN.id())
                    || snap.nodes.contains_key(&ui::ids::BTN_CRAFT_TUNE_UP.id())),
            focus: c.focus.as_ref(),
            open_select: c.open_select.as_ref(),
            menu_cursor: c.open_select_idx,
            arena_grid: c.arena_grid,
            ui_rects: &ui_rects,
            canvases: &canvases,
            anvil_textures: &anvil_textures,
            options: &options,
            hud,
            waits: model.dock_cooldowns(),
            replay: model.replay_state(),
            max_hp,
            max_lives,
            retreat_ticks,
            my_turn,
            local_seat,
            spell_colors,
            cast_stats: my_turn.then(|| model.hud_cast_stats()).flatten(),
            short_cast: if my_turn {
                model.hud_short_cast(view::caption_limit(snap.layout))
            } else {
                None
            },
            custom_titles: std::array::from_fn(|i| !visible_book.spell_names[i].is_empty()),
            spell_icons: std::array::from_fn(|i| {
                theme.spell_icon(&model.catalog().tables, visible_book, i as u8)
            }),
            viewport,
            safe_area: c.safe_area,
            inspected_module: c.inspected_module.as_ref(),
            scroll_offsets: &c.scroll_offsets,
            party: party_view,
            match_over,
            sudden_death,
            forge_col,
        };
        let mut snap_owned;
        let snap_view: &ui::UiSnapshot = if let Some((id, label, value)) = &testbox_override {
            snap_owned = (*snap).clone();
            if let Some(node) = snap_owned.nodes.get_mut(id) {
                node.label = label.clone();
                node.value = Some(value.clone());
            }
            &snap_owned
        } else {
            &snap
        };
        view::build(&mut commands, &ctx, snap_view, behind.as_deref());
        // The dropdown anchors on last frame's rect; rebuild once more after layout if it was
        // missing.
        let anchored = c
            .open_select
            .as_ref()
            .is_none_or(|s| ui_rects.contains_key(s));
        synced.key = if anchored { key } else { String::new() };
        synced.snap = Some(std::sync::Arc::clone(&snap));
        synced.behind = behind;
        synced.testbox = testbox_key;
        synced.forge_built = forge_col;
        synced.measure_dirty = true;
        if anchored {
            synced
                .key_inputs
                .get_or_insert_with(StructureInputs::default)
                .record(
                    &snap,
                    behind_ptr,
                    c.focus.as_ref(),
                    c.open_select.as_ref(),
                    c.generation,
                    hud,
                    max_hp,
                    my_turn,
                    local_seat,
                    spell_tips,
                    viewport,
                    c.safe_area,
                    c.inspected_module.as_ref(),
                    &party_view,
                    match_over,
                    sudden_death,
                    c.hub,
                    win_size,
                    scale.0,
                );
        } else {
            synced.key_inputs = None;
        }
        c.synced = false;
        let _ = scale;
    });
}

/// Room setup opens over the Lab. Keep the same cue once the lobby loads.
fn screen_music(screen: ui::model::Screen, modals: &[ui::model::Modal]) -> Option<::audio::Cue> {
    use ::audio::Cue;
    use ui::model::{Modal, Screen};

    match screen {
        Screen::Title => {
            let room_setup = modals.iter().any(|m| {
                matches!(
                    m,
                    Modal::LobbyCreate | Modal::LobbyJoin | Modal::P2pHost | Modal::P2pJoin
                )
            });
            Some(if room_setup { Cue::Lobby } else { Cue::Menu })
        }
        Screen::LobbyRoom => Some(Cue::Lobby),
        Screen::Spellcraft | Screen::WorldCanvas | Screen::PixelWardrobe => Some(Cue::Crafting),
        // Gameplay owns match start, sudden death and results.
        Screen::Match { .. } | Screen::Replay => None,
    }
}

/// The layers of the battle track for the state of the match. The first rule that matches wins.
fn music_intensity(
    facts: &ui::HudFacts,
    seat: Option<sim::SeatId>,
    my_turn: bool,
    max_hp: u16,
    sudden_death: bool,
    last: ::audio::MusicIntensity,
) -> ::audio::MusicIntensity {
    use ::audio::MusicIntensity::{Active, Calm, Critical};

    if sudden_death {
        return Critical;
    }
    // The facts are old while the client replays the ticks it missed.
    if facts.catching_up || facts.live.is_some_and(|l| l.syncing) {
        return last;
    }
    // The same limit as the red health bar.
    let low_health = seat.is_some()
        && facts
            .artificers
            .iter()
            .any(|a| a.seat == seat && a.hp > 0 && a.hp.saturating_mul(4) <= max_hp);
    if low_health {
        Critical
    } else if facts.live.is_some() || my_turn {
        Active
    } else {
        Calm
    }
}

/// UI cues and settings to G2's audio director (`docs/handoff/g2-webaudio.md`).
fn audio_out(
    mut cues: MessageWriter<crate::audio::AudioCue>,
    mut settings: ResMut<crate::audio::AudioSettings>,
    mut last_music: Local<Option<::audio::Cue>>,
    mut last_intensity: Local<::audio::MusicIntensity>,
) {
    use ::audio::{Cue, Settings};
    let sudden_death = crate::play::sudden_death_active();
    core::with(|c| {
        for name in c.cues.drain(..) {
            cues.write(crate::audio::AudioCue(Cue::Ui(name.to_owned())));
        }
        let music = screen_music(c.shell.model.screen(), c.shell.model.modals());
        if *last_music != music {
            if let Some(cue) = music.as_ref() {
                cues.write(crate::audio::AudioCue(cue.clone()));
            }
            *last_music = music;
        }
        let model = &c.shell.model;
        let intensity = match model.screen() {
            ui::model::Screen::Match { .. } => music_intensity(
                model.hud_facts(),
                model.hud_seat(),
                model.my_turn(),
                model.room().map_or(120, |r| r.lobby.config.hp).max(1),
                sudden_death,
                *last_intensity,
            ),
            ui::model::Screen::Replay => ::audio::MusicIntensity::Active,
            _ => ::audio::MusicIntensity::Calm,
        };
        if *last_intensity != intensity {
            *last_intensity = intensity;
            cues.write(crate::audio::AudioCue(Cue::MusicIntensity(intensity)));
        }
        let s = c.shell.model.settings();
        let want = Settings {
            master: s.master,
            music: s.music,
            sfx: s.sfx,
            ambience: s.ambience,
            ui: s.ui,
            muted: s.muted,
        };
        if settings.0 != want {
            settings.0 = want;
        }
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct VisualSettingsSnap {
    bloom: bool,
    rain: bool,
    shake: u8,
    film_grain: bool,
    scale: u8,
    colorblind: u8,
    outline: u8,
    reduced_flash: bool,
    instant_movement: bool,
}

impl VisualSettingsSnap {
    fn from_settings(s: &ui::docs::Settings) -> Self {
        Self {
            bloom: s.bloom,
            rain: s.rain,
            shake: s.shake,
            film_grain: s.film_grain,
            scale: s.scale,
            colorblind: s.colorblind,
            outline: s.outline,
            reduced_flash: s.reduced_flash,
            instant_movement: s.instant_movement,
        }
    }
}

/// Applies all 9 Settings → Visuals & Accessibility fields to the live `Config`.
/// On the initial frame (`initial == true`), explicit launch overrides (`?fx=0`, `?light=0`) are
/// preserved; any subsequent user change in Settings always takes effect immediately.
pub(crate) fn apply_visual_settings_to_config(
    s: &ui::docs::Settings,
    cfg: &mut crate::config::Config,
    initial: bool,
) {
    if !(initial && cfg.instant_movement_override) {
        cfg.instant_movement = s.instant_movement;
    }
    if initial && cfg.fx_override {
        return;
    }
    if !(initial && cfg.light_override) {
        cfg.fx.light = s.bloom;
    }
    cfg.fx.rain = s.rain;
    cfg.fx.shake = s.shake_scale();
    cfg.fx.grain = s.film_grain;
    cfg.int_scale = s.int_scale();
    cfg.fx.colorblind = s.colorblind.min(3);
    cfg.fx.outline_width = s.outline.clamp(1, 2);
    cfg.fx.reduced_flash = s.reduced_flash;
}

/// Pushes the 9 Settings → Visuals & Accessibility controls into live `Config` & `Theme`, and
/// mirrors live `Config` back to `Core::runtime_visuals` for inspection (P1-1).
fn visuals_out(
    mut cfg: ResMut<crate::config::Config>,
    mut theme: ResMut<Theme>,
    data: Option<Res<crate::scene::GameData>>,
    mut last: Local<Option<VisualSettingsSnap>>,
    mut last_cb: Local<Option<u8>>,
) {
    core::with(|c| {
        let s = c.shell.model.settings().clone();
        let cur = VisualSettingsSnap::from_settings(&s);
        let initial = last.is_none();
        if *last != Some(cur) {
            apply_visual_settings_to_config(&s, &mut cfg, initial);
            *last = Some(cur);
        }
        let cb = cfg.fx.colorblind.min(3);
        if *last_cb != Some(cb) {
            if let Some(d) = data.as_deref() {
                theme.player_colors =
                    crate::palette::colorblind_player_colors(&d.present.render.player_colors, cb);
            } else {
                let fallback: Vec<String> = [
                    "#3EEAD8", "#F5AD3B", "#E85D75", "#8CE854", "#C084FC", "#F8FAFC",
                ]
                .into_iter()
                .map(str::to_owned)
                .collect();
                theme.player_colors = crate::palette::colorblind_player_colors(&fallback, cb);
            }
            if last_cb.is_some() {
                c.generation += 1;
                c.synced = false;
            }
            *last_cb = Some(cb);
        }
        c.runtime_visuals = core::RuntimeVisuals {
            bloom: cfg.fx.light,
            rain: cfg.fx.rain,
            shake: cfg.fx.shake,
            film_grain: cfg.fx.grain,
            int_scale: cfg.int_scale,
            colorblind: cfg.fx.colorblind,
            outline_width: cfg.fx.outline_width,
            reduced_flash: cfg.fx.reduced_flash,
            instant_movement: cfg.instant_movement,
        };
        crate::play::set_human(|h| h.own_confirmed = !cfg.instant_movement);
    });
}

/// Physical-pixel rect of a laid-out node.
fn rect_of(node: &ComputedNode, xf: &UiGlobalTransform) -> Rect {
    let (_, _, center) = xf.to_scale_angle_translation();
    Rect::from_center_size(center, node.size)
}

fn to_qa_rect(r: Rect) -> ui::Rect {
    ui::Rect {
        x: r.min.x.round() as i32,
        y: r.min.y.round() as i32,
        w: r.width().round() as i32,
        h: r.height().round() as i32,
    }
}

type MeasureTagsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static QaTag,
        &'static ComputedNode,
        &'static UiGlobalTransform,
        &'static InheritedVisibility,
        Option<&'static Layer>,
    ),
>;

/// Less of a row than this is its border.
const LEAST_ROW_PX: f32 = 6.;

type ChangedLayoutQuery<'w, 's> = Query<
    'w,
    's,
    (),
    (
        Or<(With<QaTag>, With<Hit>, With<ScrollClip>)>,
        Or<(
            Changed<ComputedNode>,
            Changed<UiGlobalTransform>,
            Changed<InheritedVisibility>,
        )>,
    ),
>;

/// After layout: node bounds (viewport px), canvas sizes, and hit list.
/// `crate::shell::ShellPlugin` reads `c.bounds` in `Last` to publish visible `Role::TextInput`
/// rects to `#artificers-kb-bar`.
#[allow(clippy::too_many_arguments)]
fn measure(
    window: Single<&Window, With<PrimaryWindow>>,
    tags: MeasureTagsQuery,
    station_prompts: Query<(
        &view::StationPrompt,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
    )>,
    hits: Query<(&Hit, &ComputedNode, &UiGlobalTransform, Option<&Layer>)>,
    thumbs: Query<
        (
            &view::arena_picker::Thumbnail,
            &ComputedNode,
            &UiGlobalTransform,
        ),
        With<ImageNode>,
    >,
    clips: Query<(
        Entity,
        &ScrollClip,
        &ComputedNode,
        &UiGlobalTransform,
        Option<&Layer>,
    )>,
    parents: Query<&ChildOf>,
    stack: Res<bevy::ui::UiStack>,
    mut hit_list: ResMut<HitList>,
    mut scroll_list: ResMut<ScrollList>,
    mut tooltip_targets: ResMut<tooltip::TooltipTargets>,
    mut synced: ResMut<Synced>,
    changed_layout: ChangedLayoutQuery,
) {
    let win_key = (
        IVec2::new(
            window.width().round() as i32,
            window.height().round() as i32,
        ),
        window.scale_factor().to_bits(),
    );
    let need_measure = core::with(|c| {
        let dirty = synced.measure_dirty
            || !c.synced
            || synced.last_measure_win != win_key
            || !changed_layout.is_empty();
        if !dirty {
            c.frame += 1;
        }
        dirty
    });
    if !need_measure {
        return;
    }
    synced.measure_dirty = false;
    synced.last_measure_win = win_key;
    let sf = window.scale_factor();
    let logical = |r: Rect| Rect::from_corners(r.min / sf, r.max / sf);
    let mut clip_rects: BTreeMap<Entity, Rect> = BTreeMap::new();
    let mut scrolls = Vec::new();
    for (e, clip, n, xf, layer) in &clips {
        if n.size.x <= 0.0 || n.size.y <= 0.0 {
            continue;
        }
        let r = logical(rect_of(n, xf));
        clip_rects.insert(e, r);
        if let Some(layer) = layer {
            let max_phys = (n.content_size.y + n.scrollbar_size.y.min(n.size.y) - n.size.y
                + n.border.min_inset.y
                + n.border.max_inset.y)
                .max(0.0);
            scrolls.push(ScrollTarget {
                entity: e,
                key: clip.0,
                rect: r,
                layer: layer.0,
                max_scroll_y: max_phys * n.inverse_scale_factor,
                inv_scale_factor: n.inverse_scale_factor,
            });
        }
    }
    scroll_list.0 = scrolls;
    let clipped_out = |mut entity: Entity, r: Rect| -> bool {
        for _ in 0..16 {
            let Ok(child_of) = parents.get(entity) else {
                break;
            };
            let parent = child_of.parent();
            if let Some(clip) = clip_rects.get(&parent)
                && (r.min.y < clip.min.y - 1.0 || r.max.y > clip.max.y + 1.0)
            {
                return true;
            }
            entity = parent;
        }
        false
    };
    // What a row at the edge of a scrolled list still shows of itself can be pressed and explained.
    let in_sight = |mut entity: Entity, whole: Rect| -> Option<Rect> {
        let mut r = whole;
        for _ in 0..16 {
            let Ok(child_of) = parents.get(entity) else {
                break;
            };
            entity = child_of.parent();
            if let Some(clip) = clip_rects.get(&entity) {
                r.min.y = r.min.y.max(clip.min.y);
                r.max.y = r.max.y.min(clip.max.y);
            }
        }
        (r == whole || r.height() >= LEAST_ROW_PX).then_some(r)
    };
    core::with(|c| {
        let snap = c.shell.snapshot_arc();
        let mut bounds = BTreeMap::new();
        let mut sizes = BTreeMap::new();
        for (entity, tag, node, xf, vis, _) in &tags {
            if !vis.get() || node.size.x <= 0.0 {
                continue;
            }
            let physical = if tag.0.as_str().starts_with("toast.") {
                let r = Rect::from_center_size(
                    xf.translation,
                    node.size * xf.to_scale_angle_translation().0,
                );
                synced.notice_clip.map_or(r, |clip| r.intersect(clip))
            } else {
                rect_of(node, xf)
            };
            let r = logical(physical);
            if r.is_empty() || clipped_out(entity, r) {
                continue;
            }
            let qa_rect = to_qa_rect(r);
            bounds.insert(tag.0.clone(), qa_rect);
            if let Some(n) = snap.nodes.get(&tag.0)
                && n.role == Role::Canvas
            {
                sizes.insert(tag.0.clone(), core::canvas_size(&tag.0, &n.label));
            }
        }
        // Hit list & tooltip targets in paint order (UiStack), so later entries are on top.
        let mut list = Vec::new();
        let mut tip_list = Vec::new();
        c.station_prompt = station_prompts
            .iter()
            .find(|(_, node, _, vis)| vis.get() && node.size.x > 0.)
            .map(|(station, node, xf, _)| (station.0, to_qa_rect(logical(rect_of(node, xf)))));
        c.solo_fights.clear();
        c.arena_controls.clear();
        c.arena_thumbs.clear();
        for (index, node, xf) in &thumbs {
            c.arena_thumbs
                .insert(index.0, to_qa_rect(logical(rect_of(node, xf))));
        }
        let mut opts: BTreeMap<QaId, Vec<core::OptionRect>> = BTreeMap::new();
        for &e in &stack.uinodes {
            if let Ok((_, tag, node, xf, vis, layer)) = tags.get(e)
                && vis.get()
                && node.size.x > 0.0
                && snap.nodes.get(&tag.0).is_some_and(|n| n.tooltip.is_some())
            {
                let r = logical(rect_of(node, xf));
                // The score table can be taller than the phone's scroll
                // area. Its visible rows still explain indirect damage.
                let r = if tag.0 == ui::ids::LIST_POST_STATS.id()
                    || tag.0 == ui::ids::PANEL_POST_CAST_LOG.id()
                    || tag.0 == ui::ids::LIST_PARTY_MEMBERS.id()
                        && layer == Some(&view::LAYER_MODAL)
                {
                    scroll_list
                        .0
                        .iter()
                        .find(|s| s.key == "modal.body")
                        .map_or(r, |s| r.intersect(s.rect))
                } else if let Some(r) = in_sight(e, r) {
                    r
                } else {
                    continue;
                };
                if !r.is_empty() {
                    tip_list.push((r, layer.map_or(1, |l| l.0), tag.0.clone()));
                }
            }
            let Ok((hit, node, xf, layer)) = hits.get(e) else {
                continue;
            };
            if node.size.x <= 0.0 {
                continue;
            }
            let whole = logical(rect_of(node, xf));
            let Some(r) = in_sight(e, whole) else {
                continue;
            };
            // Walks are told only of what stands there whole, as with `bounds`.
            if clipped_out(e, whole) {
                list.push((r, layer.map_or(1, |l| l.0), hit.clone()));
                continue;
            }
            match hit {
                Hit::Solo { live } => {
                    c.solo_fights
                        .insert(if *live { "live" } else { "duel" }, to_qa_rect(r));
                }
                Hit::ArenaPage { label, .. } => {
                    c.arena_controls.insert(label, to_qa_rect(r));
                }
                Hit::Option { select, option }
                | Hit::Segment {
                    slider: select,
                    option,
                } => {
                    let enabled = c
                        .shell
                        .model
                        .options(select)
                        .iter()
                        .any(|(o, en)| o == option && *en);
                    opts.entry(select.clone())
                        .or_default()
                        .push(core::OptionRect {
                            label: option.clone(),
                            enabled,
                            rect: Some(to_qa_rect(r)),
                        });
                }
                _ => {}
            }
            list.push((r, layer.map_or(1, |l| l.0), hit.clone()));
        }
        hit_list.0 = list;
        tooltip_targets.0 = tip_list;
        c.bounds = bounds;
        c.canvas_sizes = sizes;
        c.options = opts;
        c.frame += 1;
        c.synced = true;
    });
}

/// Brass-bright border on hovered widgets and crisp cyan/gold focus ring on keyboard-focused widgets.
#[allow(clippy::type_complexity)]
fn hover_style(
    mut commands: Commands,
    window: Single<&Window, With<PrimaryWindow>>,
    hit_list: Res<HitList>,
    mut q: Query<(
        Entity,
        Option<&QaTag>,
        Option<&Hit>,
        Option<&BaseBorder>,
        Option<&mut BorderColor>,
        Option<&mut Outline>,
    )>,
    theme: Res<Theme>,
) {
    let under = window
        .cursor_position()
        .and_then(|p| hit_list.at(p).map(|(_, h)| h.clone()));
    let focused_id = core::with(|c| c.focus.clone());
    for (entity, tag, hit, base, border, outline) in &mut q {
        let focused = focused_id
            .as_ref()
            .is_some_and(|fid| tag.is_some_and(|t| &t.0 == fid));
        let hovered = hit
            .is_some_and(|h| Some(h) == under.as_ref() && !matches!(h, Hit::Scrim | Hit::Blocker));
        if focused {
            let want_outline = Outline::new(Val::Px(2.0), Val::Px(2.0), theme.cyan);
            if let Some(mut out) = outline {
                if *out != want_outline {
                    *out = want_outline;
                }
            } else {
                commands.entity(entity).insert(want_outline);
            }
        } else if let Some(mut out) = outline
            && out.color != Color::NONE
        {
            out.color = Color::NONE;
        }
        if let (Some(base), Some(mut border)) = (base, border) {
            let want = if focused || hovered {
                theme.brass_bright
            } else {
                base.all
            };
            let left = if focused {
                theme.brass_bright
            } else {
                base.left.unwrap_or(want)
            };
            if border.top != want || border.left != left {
                *border = BorderColor {
                    left,
                    top: want,
                    right: want,
                    bottom: want,
                };
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod bridge {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
export function install(name, call) {
  const c = (m, a) => JSON.parse(call(m, a === undefined ? '' : (typeof a === 'string' ? a : JSON.stringify(a))));
  window[name] = {
    snapshot: () => c('snapshot'),
    view: () => c('view'),
    act: (a) => c('act', a),
    check: (e) => c('check', e),
    settled: () => c('settled'),
    options: (id) => c('options', id),
    coverage: () => c('coverage'),
    cmd: (x) => c('cmd', x),
  };
  console.log('ui bridge: window.' + name + ' ready');
}
"#)]
    extern "C" {
        fn install(name: &str, call: &Closure<dyn FnMut(String, String) -> String>);
    }

    /// Installs `window.__artificers_ui` (tech §5.6, §10.2).
    pub fn install_bridge() {
        let call = Closure::<dyn FnMut(String, String) -> String>::new(|m: String, a: String| {
            super::core::with(|c| c.call(&m, &a))
        });
        install(super::core::BRIDGE_GLOBAL, &call);
        call.forget();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lobby_music_covers_room_setup_and_waiting_but_not_title_or_gameplay() {
        use ::audio::Cue;
        use ui::model::{Modal, Screen};

        assert_eq!(screen_music(Screen::Title, &[]), Some(Cue::Menu));
        assert_eq!(
            screen_music(Screen::Title, &[Modal::Settings]),
            Some(Cue::Menu)
        );
        for setup in [Modal::LobbyCreate, Modal::LobbyJoin, Modal::P2pJoin] {
            assert_eq!(screen_music(Screen::Title, &[setup]), Some(Cue::Lobby));
        }
        assert_eq!(screen_music(Screen::LobbyRoom, &[]), Some(Cue::Lobby));
        assert_eq!(
            screen_music(Screen::LobbyRoom, &[Modal::P2pHost]),
            Some(Cue::Lobby)
        );
        assert_eq!(screen_music(Screen::Spellcraft, &[]), Some(Cue::Crafting));
        assert_eq!(screen_music(Screen::Match { sandbox: false }, &[]), None);
    }

    #[test]
    fn music_intensity_follows_turn_mode_health_and_sudden_death() {
        use ::audio::MusicIntensity::{Active, Calm, Critical};
        let me = Some(sim::SeatId(0));
        let artificer = |seat: u8, hp: u16| ui::HudArtificer {
            id: sim::ArtificerId(seat),
            team: sim::TeamId(seat),
            hp,
            hover: 0,
            stain: None,
            danger: false,
            name: String::new(),
            seat: Some(sim::SeatId(seat)),
            is_local: seat == 0,
            is_active: false,
            lives: None,
            down: false,
            leads: false,
        };
        let facts = |mine: &[u16]| ui::HudFacts {
            artificers: mine
                .iter()
                .map(|&hp| artificer(0, hp))
                .chain([artificer(1, 1)])
                .collect(),
            ..Default::default()
        };
        let get = |f: &ui::HudFacts, seat, my_turn, sudden| {
            music_intensity(f, seat, my_turn, 120, sudden, Calm)
        };

        // Turn-based play. The low health of an opponent has no effect.
        assert_eq!(get(&facts(&[120]), me, false, false), Calm);
        assert_eq!(get(&facts(&[120]), me, true, false), Active);
        // The limit is 25%, on each turn.
        assert_eq!(get(&facts(&[31]), me, false, false), Calm);
        assert_eq!(get(&facts(&[30]), me, false, false), Critical);
        assert_eq!(get(&facts(&[30]), me, true, false), Critical);
        // Squad: one of two is sufficient. Zero health is not low health.
        assert_eq!(get(&facts(&[120, 10]), me, false, false), Critical);
        assert_eq!(get(&facts(&[0]), me, false, false), Calm);
        // Spectators, and sudden death for everyone.
        assert_eq!(get(&facts(&[10]), None, false, false), Calm);
        assert_eq!(get(&facts(&[120]), None, false, true), Critical);

        // Live Trial.
        let mut live = facts(&[120]);
        live.live = Some(ui::HudLive::default());
        assert_eq!(get(&live, me, false, false), Active);
        assert_eq!(get(&live, None, false, false), Active);

        // A reconnection keeps the last value.
        let mut late = facts(&[10]);
        late.catching_up = true;
        assert_eq!(
            music_intensity(&late, me, false, 120, false, Active),
            Active
        );
        live.live = Some(ui::HudLive {
            syncing: true,
            ..Default::default()
        });
        assert_eq!(music_intensity(&live, me, false, 120, false, Calm), Calm);
    }

    #[test]
    fn visual_settings_sync_all_nine_controls_into_config() {
        let mut cfg = crate::config::Config::defaults();
        let s = ui::docs::Settings {
            bloom: false,
            rain: false,
            shake: 0,
            film_grain: false,
            scale: 1,
            colorblind: 2,
            outline: 2,
            reduced_flash: true,
            instant_movement: false,
            ..ui::docs::Settings::default()
        };
        apply_visual_settings_to_config(&s, &mut cfg, true);
        assert!(!cfg.fx.light);
        assert!(!cfg.fx.rain);
        assert_eq!(cfg.fx.shake, 0.0);
        assert!(!cfg.fx.grain);
        assert!(!cfg.int_scale);
        assert_eq!(cfg.fx.colorblind, 2);
        assert_eq!(cfg.fx.outline_width, 2);
        assert!(cfg.fx.reduced_flash);
        assert!(!cfg.instant_movement);

        // Explicit `?fx=0` launch override is preserved on initial sync, while later user edits apply.
        let mut overridden = crate::config::Config::defaults();
        overridden.fx = crate::config::Fx::OFF;
        overridden.fx_override = true;
        apply_visual_settings_to_config(&ui::docs::Settings::default(), &mut overridden, true);
        assert!(!overridden.fx.light);
        apply_visual_settings_to_config(&ui::docs::Settings::default(), &mut overridden, false);
        assert!(overridden.fx.light);
        assert_eq!(overridden.fx.shake, 1.0);
    }
}
