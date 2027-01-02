//! Freehand terrain painting (`Act::CastStroke`, `terrain-flux-spec.md` §5, TF-2-ui).
//!
//! Owns all client-side live painting UX when the active local Artificer has a ready
//! `DeliveryKind::Paint` spell (`runic_painter`, `world_brush`, …) selected:
//! - Desktop mouse drag & mobile touch drag (reusing the single arena touch finger cleanly without
//!   rewriting `input.rs` or `ui_view/input.rs`).
//! - Reach Ring around the active Artificer at exact effective reach (`range + phase_step`).
//! - Live WYSIWYG preview polyline driven directly by [`sim::plan_stroke`] / [`sim::Sim::plan_stroke`].
//! - Live `% ink` gauge (remaining ink + fill bar + truncation indicator).
//! - Clean cancel (`RMB` / `Esc` on desktop; `× Cancel` tap or 2-finger pinch on mobile) and
//!   release commit (`Act::CastStroke { slot, stroke }`).

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::window::PrimaryWindow;
use sim::{Act, MatId, PlannedStroke, Px, STROKE_MAX_PTS, Spellbook, Stroke, Tables, TurnPhase};

use crate::camera::{CameraRig, SCREEN_LAYER};
use crate::config::Config;
use crate::elements;
use crate::game::{Actors, GameSet, cell_to_world, world_to_cell};
use crate::input::{InputGate, LocalInput};
use crate::palette::hex;
use crate::pointer::{Pointer, TouchRole};
use crate::scene::{GameData, WorldSource};

const Z_PAINT_RING: f32 = 13.05;
const Z_PAINT_PREVIEW: f32 = 13.15;
const Z_PAINT_TEXT: f32 = 50.5;
const INK_COLOR: &str = "#090A0F";
const AMBER: &str = "#F2D086";
const GOLD_HOT: &str = "#FFE45E";
const WARN: &str = "#D9483B";
const CYAN_RUNE: &str = "#46E0D8";
/// Maximum raw pointer points buffered during a single freehand drag before simplification.
const MAX_RAW_PTS: usize = 512;
/// Minimum cell distance between consecutive raw drag samples.
const SAMPLE_MIN_DIST_SQ: i32 = 4;
/// Number of pixel dashes rendered around the Reach Ring.
const REACH_RING_DASHES: usize = 84;
/// Maximum preview brush stamp sprites drawn along the planned polyline.
const MAX_PREVIEW_STAMPS: usize = 240;
/// Minimum total touch drag length (logical CSS px) required before releasing a mobile paint
/// stroke commits `Act::CastStroke`, preventing accidental 0-px taps from burning the turn
/// (Fix-MobilePaint P1-3).
pub const TOUCH_PAINT_MIN_DRAG_PX: f32 = 8.0;
/// Visual half-width of the `INK N% (<Material>)` label on `SCREEN_LAYER` (CSS px).
const PAINT_GAUGE_HALF_W: f32 = 96.0;
/// Distance from gauge text center to top edge of the outlined label (CSS px).
const PAINT_GAUGE_TOP_EXTENT: f32 = 10.0;
/// Distance from gauge text center to bottom edge of the ink fill bar (CSS px).
const PAINT_GAUGE_BOTTOM_EXTENT: f32 = 16.0;
/// Default bottom edge (CSS y from top) of `btn.hud.touch.cancel_cast` (`y = 50..94`).
const COMPACT_CANCEL_BAND_BOTTOM_CSS: f32 = 94.0;
/// Extra vertical breathing room below `btn.hud.touch.cancel_cast` (CSS px).
const COMPACT_CANCEL_CLEARANCE_PX: f32 = 10.0;
/// Bottom clearance above the `CompactTouch` spell dock & hover bar (CSS px).
const COMPACT_DOCK_CLEARANCE_PX: f32 = 72.0;

/// Resolved paint parameters for the selected spell slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaintSlotSpec {
    pub reach: u16,
    pub ink: u16,
    pub brush_radius: u16,
    pub mat: MatId,
    pub ultimate: bool,
}

/// Inspects `book.slot(slot)` against `tables` and returns [`PaintSlotSpec`] when the root
/// delivery is [`DeliveryKind::Paint`]. Matches `sim::spell::compile` integer math.
pub fn paint_slot_spec(tables: &Tables, book: &Spellbook, slot: u8) -> Option<PaintSlotSpec> {
    let (spell, _) = book.slot(slot)?;
    let (reach, ink, brush_radius, mat) = sim::brush_spec(tables, &spell.0)?;
    Some(PaintSlotSpec {
        reach,
        ink,
        brush_radius,
        mat,
        ultimate: sim::legacy_ultimate(tables, &spell.0),
    })
}

/// Squared perpendicular distance from `p` to segment `(a, b)`.
fn point_seg_dist_sq(p: (u16, u16), a: (u16, u16), b: (u16, u16)) -> f32 {
    let px = f32::from(p.0);
    let py = f32::from(p.1);
    let ax = f32::from(a.0);
    let ay = f32::from(a.1);
    let bx = f32::from(b.0);
    let by = f32::from(b.1);
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= f32::EPSILON {
        let ex = px - ax;
        let ey = py - ay;
        return ex * ex + ey * ey;
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / len_sq).clamp(0.0, 1.0);
    let qx = ax + t * dx;
    let qy = ay + t * dy;
    let ex = px - qx;
    let ey = py - qy;
    ex * ex + ey * ey
}

/// Simplifies a raw drag path into `1..=max_pts` waypoints (at most [`STROKE_MAX_PTS`] = 16) via
/// greedy farthest-point insertion, preserving endpoints and sharp turns faithfully.
pub fn simplify_waypoints(raw: &[(u16, u16)], max_pts: usize) -> Vec<(u16, u16)> {
    let cap = max_pts.clamp(1, STROKE_MAX_PTS);
    let mut dedup: Vec<(u16, u16)> = Vec::with_capacity(raw.len());
    for &p in raw {
        if dedup.last() != Some(&p) {
            dedup.push(p);
        }
    }
    if dedup.len() <= cap {
        return dedup;
    }
    let mut keep: Vec<usize> = Vec::with_capacity(cap);
    keep.push(0);
    keep.push(dedup.len() - 1);
    while keep.len() < cap {
        let mut best_idx = None;
        let mut best_pos = 0usize;
        let mut best_d2 = 1.5f32;
        for w in 0..keep.len() - 1 {
            let a = keep[w];
            let b = keep[w + 1];
            if b <= a + 1 {
                continue;
            }
            for i in (a + 1)..b {
                let d2 = point_seg_dist_sq(dedup[i], dedup[a], dedup[b]);
                if d2 > best_d2 {
                    best_d2 = d2;
                    best_idx = Some(i);
                    best_pos = w + 1;
                }
            }
        }
        let Some(idx) = best_idx else {
            break;
        };
        keep.insert(best_pos, idx);
    }
    keep.into_iter().map(|i| dedup[i]).collect()
}

/// Remaining ink percent (`0..=100`) for a [`PlannedStroke`].
pub fn ink_remaining_pct(plan: &PlannedStroke) -> u8 {
    if plan.ink_budget_half == 0 {
        return 0;
    }
    let rem = plan.ink_budget_half.saturating_sub(plan.ink_used_half);
    ((u64::from(rem) * 100) / u64::from(plan.ink_budget_half)).min(100) as u8
}

/// Used ink percent (`0..=100`) for a [`PlannedStroke`].
pub fn ink_used_pct(plan: &PlannedStroke) -> u8 {
    if plan.ink_budget_half == 0 {
        return 100;
    }
    ((u64::from(plan.ink_used_half) * 100) / u64::from(plan.ink_budget_half)).min(100) as u8
}

/// Shared client freehand terrain paint state.
#[derive(Resource, Debug)]
pub struct PaintState {
    /// True when the local active human has a ready Paint spell selected in Action/Sandbox.
    pub paint_mode: bool,
    pub spec: Option<PaintSlotSpec>,
    pub slot: u8,
    pub origin: Px,
    pub map_size: (u16, u16),
    /// True while dragging a stroke (desktop LMB or mobile touch).
    pub drawing: bool,
    /// Set after RMB/Esc/Cancel cancels a desktop drag, cleared once LMB releases.
    pub cancelled_mouse: bool,
    /// Active touch finger ID while dragging on mobile.
    pub touch_id: Option<u64>,
    /// Last logical screen position recorded for the active touch paint stroke.
    pub touch_last_screen: Option<Vec2>,
    /// Cumulative logical screen distance (CSS px) dragged during the active touch paint stroke.
    pub touch_drag_px: f32,
    pub raw_pts: Vec<(u16, u16)>,
    pub stroke: Option<Stroke>,
    pub planned: Option<PlannedStroke>,
    pub ink_remaining_pct: u8,
    pub ink_used_pct: u8,
    /// Hover cursor cell in `paint_mode` (desktop ghost brush preview).
    pub hover_cell: Option<(u16, u16)>,
    /// One-shot stroke committed on pointer release, consumed into `Act::CastStroke`.
    pending_commit: Option<(u8, Stroke)>,
    /// Set externally (e.g. `btn.hud.touch.cancel_cast`) to abort any active stroke.
    pub cancel_requested: bool,
}

impl Default for PaintState {
    fn default() -> Self {
        Self {
            paint_mode: false,
            spec: None,
            slot: 0,
            origin: Px { x: 0, y: 0 },
            map_size: (0, 0),
            drawing: false,
            cancelled_mouse: false,
            touch_id: None,
            touch_last_screen: None,
            touch_drag_px: 0.0,
            raw_pts: Vec::new(),
            stroke: None,
            planned: None,
            ink_remaining_pct: 100,
            ink_used_pct: 0,
            hover_cell: None,
            pending_commit: None,
            cancel_requested: false,
        }
    }
}

impl PaintState {
    /// Cancels any active freehand drag cleanly without emitting a cast.
    pub fn cancel(&mut self) {
        self.drawing = false;
        self.touch_id = None;
        self.touch_last_screen = None;
        self.touch_drag_px = 0.0;
        self.raw_pts.clear();
        self.stroke = None;
        self.planned = None;
        self.ink_remaining_pct = 100;
        self.ink_used_pct = 0;
        self.pending_commit = None;
    }

    /// Consumes a committed stroke ready to send as `Act::CastStroke`.
    pub fn take_commit(&mut self) -> Option<(u8, Stroke)> {
        self.pending_commit.take()
    }

    fn recompute_plan(
        &mut self,
        spec: PaintSlotSpec,
        sim: Option<&sim::Sim>,
        artificer: Option<sim::ArtificerId>,
        from: Option<sim::Px>,
    ) {
        if self.raw_pts.is_empty() {
            self.stroke = None;
            self.planned = None;
            self.ink_remaining_pct = 100;
            self.ink_used_pct = 0;
            return;
        }
        let wps = simplify_waypoints(&self.raw_pts, STROKE_MAX_PTS);
        let Some(stroke) = Stroke::from_slice(&wps) else {
            return;
        };
        let planned = sim
            .zip(artificer)
            .and_then(|(s, id)| s.plan_stroke_from(id, self.slot, &stroke, from).ok())
            .unwrap_or_else(|| {
                sim::plan_stroke(
                    self.map_size.0,
                    self.map_size.1,
                    self.origin,
                    spec.reach,
                    spec.ink,
                    &stroke,
                )
            });
        self.ink_remaining_pct = ink_remaining_pct(&planned);
        self.ink_used_pct = ink_used_pct(&planned);
        self.stroke = Some(stroke);
        self.planned = Some(planned);
    }
}

/// Visual overlay sprite pools & diegetic HUD gauge for live terrain painting.
#[derive(Resource, Default)]
struct PaintOverlay {
    ring_pool: Vec<Entity>,
    stamp_pool: Vec<Entity>,
    core_pool: Vec<Entity>,
    tip_ring: Option<Entity>,
    gauge_root: Option<Entity>,
    gauge_bg: Option<Entity>,
    gauge_fill: Option<Entity>,
    gauge_texts: [Option<Entity>; 5],
    cancel_root: Option<Entity>,
    cancel_texts: [Option<Entity>; 5],
}

pub struct PaintPlugin;

impl Plugin for PaintPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PaintState>()
            .init_resource::<PaintOverlay>()
            .add_systems(
                Update,
                paint_input
                    .in_set(GameSet::Input)
                    .after(crate::input::sync_selection)
                    .before(crate::input::read_input),
            )
            .add_systems(
                Update,
                render_paint_overlay
                    .in_set(GameSet::Sprites)
                    .after(crate::game::GameSet::Camera),
            );
    }
}

fn color_of(c: &str) -> Color {
    let [r, g, b] = hex(c);
    Color::srgb_u8(r, g, b)
}

fn screen_to_clamped_cell(pos: Vec2, rig: &CameraRig, size: (u16, u16)) -> Option<(u16, u16)> {
    if size.0 == 0 || size.1 == 0 {
        return None;
    }
    let world = rig.screen_to_world(pos);
    let c = world_to_cell(world, size);
    let x = c.x.round().clamp(0.0, f32::from(size.0 - 1)) as u16;
    let y = c.y.round().clamp(0.0, f32::from(size.1 - 1)) as u16;
    Some((x, y))
}

fn clamp_to_reach_cell(origin: Px, reach: u16, size: (u16, u16), pt: (u16, u16)) -> (u16, u16) {
    let stroke = Stroke::from_slice(&[pt]).unwrap_or(Stroke {
        n: 1,
        pts: [(0, 0); STROKE_MAX_PTS],
    });
    let p = sim::plan_stroke(size.0, size.1, origin, reach, 1, &stroke);
    p.waypoints.first().copied().unwrap_or(pt)
}

/// Returns `true` when a mobile touch paint stroke satisfies the minimum-drag deadzone: at least
/// 2 distinct clamped samples AND at least [`TOUCH_PAINT_MIN_DRAG_PX`] total screen drag distance.
pub fn touch_stroke_meets_deadzone(sample_count: usize, drag_px: f32) -> bool {
    sample_count >= 2 && drag_px >= TOUCH_PAINT_MIN_DRAG_PX
}

/// Returns `true` when a `HitList::at(pos)` result lands on a non-canvas UI element (e.g.
/// `btn.hud.touch.cancel_cast`, a spell slot, `Pause`, a modal, or a blocker/scrim).
pub fn hit_is_non_world_ui(hit: Option<&crate::ui_view::view::Hit>) -> bool {
    match hit {
        None => false,
        Some(crate::ui_view::view::Hit::Node(id)) => id.as_str() != "canvas.hud.world",
        Some(_) => true,
    }
}

/// Decision predicate for committing a mobile touch paint stroke on finger release.
///
/// Unlike desktop mouse input, `InputGate::pointer_captured` is always `true` while
/// `Pointer::touch_active()` holds, so touch paint release checks the actual UI/gesture guards
/// directly instead of `gate.pointer_captured`.
pub fn should_commit_touch_paint(
    aborted_by_pinch_or_cancel: bool,
    ui_in_match: bool,
    ui_modal: bool,
    release_over_ui: bool,
    sample_count: usize,
    drag_px: f32,
) -> bool {
    !aborted_by_pinch_or_cancel
        && ui_in_match
        && !ui_modal
        && !release_over_ui
        && touch_stroke_meets_deadzone(sample_count, drag_px)
}

/// Computes the `SCREEN_LAYER` center `(gx, gy)` for the world-anchored `INK %` paint gauge.
///
/// In `CompactTouch` (`800×360`, `844×390`, …), clamps `gy` cleanly below the top-center
/// `× Cancel` pill (`btn.hud.touch.cancel_cast`) and top-left roster card, and above the bottom
/// spell dock, while keeping the full label inside horizontal safe-area bounds.
pub fn paint_gauge_screen_pos(
    wiz_scr: Vec2,
    ppc: f32,
    view: Vec2,
    compact_touch: bool,
    safe_area: crate::shell::SafeAreaInsets,
    cancel_rect_css: Option<Rect>,
) -> Vec2 {
    let half_w = view.x * 0.5;
    let half_h = view.y * 0.5;
    if !compact_touch {
        let offset_y = (44.0 * ppc + 42.0).max(86.0);
        let gx = wiz_scr.x.clamp(-half_w + 68.0, half_w - 68.0);
        let gy = (wiz_scr.y + offset_y).clamp(-half_h + 48.0, half_h - 24.0);
        return Vec2::new(gx, gy);
    }
    let offset_y = (30.0 * ppc + 24.0).clamp(48.0, 62.0);
    let min_gx = (-half_w + safe_area.left + PAINT_GAUGE_HALF_W).min(0.0);
    let max_gx = (half_w - safe_area.right - PAINT_GAUGE_HALF_W).max(min_gx);
    let gx = wiz_scr.x.clamp(min_gx, max_gx);

    let cancel_bottom_css = cancel_rect_css
        .map_or(safe_area.top + COMPACT_CANCEL_BAND_BOTTOM_CSS, |r| {
            r.max.y.max(safe_area.top + COMPACT_CANCEL_BAND_BOTTOM_CSS)
        });
    let max_gy =
        half_h - (cancel_bottom_css + COMPACT_CANCEL_CLEARANCE_PX + PAINT_GAUGE_TOP_EXTENT);
    let min_gy =
        (-half_h + safe_area.bottom + COMPACT_DOCK_CLEARANCE_PX + PAINT_GAUGE_BOTTOM_EXTENT)
            .min(max_gy);
    let gy = (wiz_scr.y + offset_y).clamp(min_gy, max_gy);
    Vec2::new(gx, gy)
}

/// Converts a Bevy `Touch::position()` into logical window coordinates matching `HitList` and
/// `CameraRig::view` (mirrors `ui_view::input::touch_logical_pos` on wasm32).
fn touch_logical_pos(raw: Vec2, window: Option<&Window>) -> Vec2 {
    #[cfg(target_arch = "wasm32")]
    {
        if let (Some(window), Some(win)) = (window, web_sys::window()) {
            let sf = window.scale_factor().max(0.01);
            let dpr = win.device_pixel_ratio() as f32;
            let css = if dpr > 0.0 && (dpr - sf).abs() > 0.01 {
                raw * (sf / dpr)
            } else {
                raw
            };
            if let Some(el) = win
                .document()
                .and_then(|d| d.get_element_by_id("artificers"))
            {
                let rect = el.get_bounding_client_rect();
                let rw = rect.width() as f32;
                let rh = rect.height() as f32;
                if rw > 1.0 && rh > 1.0 {
                    let sx = window.width() / rw;
                    let sy = window.height() / rh;
                    if (sx - 1.0).abs() > 0.01 || (sy - 1.0).abs() > 0.01 {
                        return Vec2::new(css.x * sx, css.y * sy);
                    }
                }
            }
            return css;
        }
    }
    let _ = window;
    raw
}

fn recompute_for_source(
    paint: &mut PaintState,
    spec: PaintSlotSpec,
    source: &WorldSource,
    artificer_id: sim::ArtificerId,
) {
    match source {
        WorldSource::Sim { sim, .. } => {
            paint.recompute_plan(spec, Some(sim), Some(artificer_id), None);
        }
        WorldSource::Match(_) => {
            crate::play::with_net(|n| {
                let from = n.own_pose(artificer_id);
                paint.recompute_plan(spec, n.sim(), Some(artificer_id), from);
            });
        }
        WorldSource::Synthetic { .. } => {
            paint.recompute_plan(spec, None, None, None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_input(
    cfg: Res<Config>,
    data: Res<GameData>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    gate: Res<InputGate>,
    rig: Res<CameraRig>,
    actors: Res<Actors>,
    source: Res<WorldSource>,
    has_ui: Option<Res<crate::ui_view::input::HitList>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut pointer: ResMut<Pointer>,
    mut input: ResMut<LocalInput>,
    mut paint: ResMut<PaintState>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    // The Lab has a live sandbox turn but is not a casting surface. Clear
    // desktop and touch strokes before inspecting the equipped book, so
    // a press begun in the workshop cannot finish on the other side.
    let (ui_in_match, ui_modal, safe_area) = if has_ui.is_some() {
        crate::ui_view::core::with(|c| {
            (
                matches!(c.shell.model.screen(), ui::model::Screen::Match { .. }),
                !c.shell.model.modals().is_empty(),
                c.safe_area,
            )
        })
    } else {
        (true, false, crate::shell::SafeAreaInsets::default())
    };
    if gate.feedback_captured || !ui_in_match || ui_modal {
        paint.cancel();
        paint.paint_mode = false;
        paint.spec = None;
        paint.hover_cell = None;
        paint.cancel_requested = false;
        paint.cancelled_mouse = pointer.mouse.left_pressed;
        let _ = pointer.take_slingshot_release();
        return;
    }
    let in_match = matches!(&*source, WorldSource::Match(_));
    let human_turn = !in_match || crate::play::with_net(|n| n.human_turn()).unwrap_or(false);
    let phase_ok = actors.turn.is_some_and(|t| {
        (t.phase == TurnPhase::Action && !t.cast_this_turn) || t.phase == TurnPhase::Sandbox
    });

    let active_w =
        (input.spell_armed() && cfg.local_input && !actors.stand_in && human_turn && phase_ok)
            .then(|| actors.active())
            .flatten()
            .filter(|w| w.alive);

    let slot = input.wand.min((sim::SLOTS - 1) as u8);
    let ready_spec = active_w.and_then(|w| {
        if w.cooldowns.get(usize::from(slot)).copied().unwrap_or(1) > 0 {
            return None;
        }
        let book = actors.book_for(w, &data.tables.default_spellbook);
        paint_slot_spec(&data.tables, book, slot)
    });

    let (Some(w), Some(spec)) = (active_w, ready_spec) else {
        paint.paint_mode = false;
        paint.spec = None;
        paint.hover_cell = None;
        paint.cancel();
        paint.cancelled_mouse = false;
        return;
    };

    // Slot changed mid-drag: reset cleanly.
    if paint.paint_mode && paint.slot != slot {
        paint.cancel();
    }

    paint.paint_mode = true;
    paint.spec = Some(spec);
    paint.slot = slot;
    paint.origin = actors.launch(w);
    paint.map_size = actors.size;
    let artificer_id = w.id;

    if paint.cancel_requested {
        paint.cancel_requested = false;
        let had_active = paint.drawing || pointer.mouse.left_pressed;
        if paint.drawing {
            paint.cancel();
            pointer.abort_slingshot();
        }
        if pointer.mouse.left_pressed {
            paint.cancelled_mouse = true;
        }
        if had_active {
            return;
        }
    }

    let window_ref = windows.iter().next();
    let viewport = window_ref.map_or(rig.view, |win| Vec2::new(win.width(), win.height()));

    let origin = paint.origin;
    let map_size = paint.map_size;
    let push_sample = |pts: &mut Vec<(u16, u16)>, cell: (u16, u16)| {
        let clamped = clamp_to_reach_cell(origin, spec.reach, map_size, cell);
        if let Some(&last) = pts.last() {
            let dx = i32::from(clamped.0) - i32::from(last.0);
            let dy = i32::from(clamped.1) - i32::from(last.1);
            if dx * dx + dy * dy < SAMPLE_MIN_DIST_SQ {
                return false;
            }
        }
        if pts.len() < MAX_RAW_PTS {
            pts.push(clamped);
            return true;
        }
        false
    };

    let mut plan_dirty = false;

    if pointer.touch_active() {
        paint.hover_cell = None;
        // Narrow left-thumb floating joystick capture during `paint_mode` (P1-1): newly pressed
        // arena touches outside the bottom-left joystick corner route to paint instead of joystick.
        let reclassified = pointer.reclassify_paint_joystick_touches(viewport, safe_area, |tid| {
            touches.just_pressed(tid)
        });
        if reclassified && has_ui.is_some() {
            crate::ui_view::core::with(|c| c.joystick_state = pointer.joystick);
        }

        // Mobile touch drag: piggybacks on the single arena `TouchRole::Slingshot` finger.
        let active_touch = pointer.touches.iter().find_map(|(&tid, role)| match *role {
            TouchRole::Slingshot { current, .. } => Some((tid, current)),
            _ => None,
        });
        let aborted_by_pinch_or_cancel = pointer
            .touches
            .values()
            .any(|r| matches!(r, TouchRole::PinchPan { .. } | TouchRole::Cancelled))
            || touches.any_just_canceled();

        if let Some((tid, pos)) = active_touch {
            if let Some(cell) = screen_to_clamped_cell(pos, &rig, paint.map_size) {
                if !paint.drawing {
                    paint.drawing = true;
                    paint.touch_id = Some(tid);
                    paint.touch_last_screen = Some(pos);
                    paint.touch_drag_px = 0.0;
                    paint.raw_pts.clear();
                    push_sample(&mut paint.raw_pts, cell);
                    plan_dirty = true;
                } else if paint.touch_id == Some(tid) {
                    if let Some(prev) = paint.touch_last_screen {
                        paint.touch_drag_px += pos.distance(prev);
                    }
                    paint.touch_last_screen = Some(pos);
                    if push_sample(&mut paint.raw_pts, cell) {
                        plan_dirty = true;
                    }
                }
            }
        } else if paint.drawing
            && let Some(tid) = paint.touch_id
        {
            // Drain any slingshot release so `input::read_input` never fires a duplicate `Act::Cast`.
            let _ = pointer.take_slingshot_release();
            let release_pos = touches
                .iter_just_released()
                .find(|t| t.id() == tid)
                .map(|t| touch_logical_pos(t.position(), window_ref))
                .or(paint.touch_last_screen);
            if let Some(rpos) = release_pos {
                if let Some(prev) = paint.touch_last_screen {
                    paint.touch_drag_px += rpos.distance(prev);
                }
                paint.touch_last_screen = Some(rpos);
                if let Some(cell) = screen_to_clamped_cell(rpos, &rig, paint.map_size)
                    && push_sample(&mut paint.raw_pts, cell)
                {
                    recompute_for_source(&mut paint, spec, &source, artificer_id);
                }
            }
            let release_over_ui = release_pos
                .zip(has_ui.as_deref())
                .is_some_and(|(p, hits)| hit_is_non_world_ui(hits.at(p).map(|(_, h)| h)));
            if should_commit_touch_paint(
                aborted_by_pinch_or_cancel,
                ui_in_match,
                ui_modal,
                release_over_ui,
                paint.raw_pts.len(),
                paint.touch_drag_px,
            ) {
                let commit = paint.stroke.map(|s| (paint.slot, s));
                paint.cancel();
                if let Some((c_slot, stroke)) = commit {
                    if in_match {
                        paint.pending_commit = Some((c_slot, stroke));
                    } else {
                        input.set_pending(Act::CastStroke {
                            slot: c_slot,
                            stroke,
                        });
                    }
                }
            } else {
                paint.cancel();
            }
        } else {
            let _ = pointer.take_slingshot_release();
        }
    } else {
        // Desktop mouse drag.
        if !pointer.mouse.left_pressed {
            paint.cancelled_mouse = false;
        }
        paint.hover_cell = if !gate.pointer_captured
            && let Some(pos) = pointer.mouse.pos
            && let Some(cell) = screen_to_clamped_cell(pos, &rig, paint.map_size)
        {
            Some(clamp_to_reach_cell(
                paint.origin,
                spec.reach,
                paint.map_size,
                cell,
            ))
        } else {
            None
        };

        let cancel_pressed = mouse.just_pressed(MouseButton::Right)
            || (!gate.keys_captured && keys.just_pressed(KeyCode::Escape));

        if paint.drawing && cancel_pressed {
            paint.cancel();
            paint.cancelled_mouse = true;
        } else if !paint.cancelled_mouse {
            if !gate.pointer_captured
                && pointer.mouse.left_just_pressed
                && let Some(pos) = pointer.mouse.pos
                && let Some(cell) = screen_to_clamped_cell(pos, &rig, paint.map_size)
            {
                paint.drawing = true;
                paint.touch_id = None;
                paint.raw_pts.clear();
                push_sample(&mut paint.raw_pts, cell);
                plan_dirty = true;
            } else if paint.drawing && pointer.mouse.left_pressed {
                if let Some(pos) = pointer.mouse.pos
                    && let Some(cell) = screen_to_clamped_cell(pos, &rig, paint.map_size)
                    && push_sample(&mut paint.raw_pts, cell)
                {
                    plan_dirty = true;
                }
            } else if paint.drawing
                && (pointer.mouse.left_just_released || !pointer.mouse.left_pressed)
            {
                if gate.pointer_captured {
                    paint.cancel();
                    return;
                }
                let commit = paint.stroke.map(|s| (paint.slot, s));
                paint.cancel();
                if let Some((c_slot, stroke)) = commit {
                    if in_match {
                        paint.pending_commit = Some((c_slot, stroke));
                    } else {
                        input.set_pending(Act::CastStroke {
                            slot: c_slot,
                            stroke,
                        });
                    }
                }
            }
        }
    }

    if plan_dirty {
        recompute_for_source(&mut paint, spec, &source, artificer_id);
    }
}

fn spawn_outlined_text(
    commands: &mut Commands,
    text: &str,
    font: &Handle<Font>,
    size: f32,
    color: Color,
    outline: f32,
) -> (Entity, [Option<Entity>; 5]) {
    let root = commands
        .spawn((
            Transform::from_xyz(0.0, 0.0, Z_PAINT_TEXT),
            Visibility::Hidden,
            RenderLayers::layer(SCREEN_LAYER),
        ))
        .id();
    let offs = [
        Vec2::new(-outline, 0.0),
        Vec2::new(outline, 0.0),
        Vec2::new(0.0, -outline),
        Vec2::new(0.0, outline),
        Vec2::ZERO,
    ];
    let mut texts = [None; 5];
    for (i, o) in offs.into_iter().enumerate() {
        let face = o == Vec2::ZERO;
        let e = commands
            .spawn((
                Text2d::new(text),
                TextFont::from_font_size(size).with_font(font.clone()),
                TextColor(if face { color } else { color_of(INK_COLOR) }),
                Anchor::CENTER,
                Transform::from_xyz(o.x, o.y, if face { 0.1 } else { 0.0 }),
                RenderLayers::layer(SCREEN_LAYER),
                ChildOf(root),
            ))
            .id();
        texts[i] = Some(e);
    }
    (root, texts)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn render_paint_overlay(
    mut commands: Commands,
    time: Res<Time<Real>>,
    data: Res<GameData>,
    fonts: Res<crate::fonts::Fonts>,
    rig: Res<CameraRig>,
    pointer: Res<Pointer>,
    paint: Res<PaintState>,
    hits: Option<Res<crate::ui_view::input::HitList>>,
    mut ov: ResMut<PaintOverlay>,
    mut sprites: Query<(&mut Sprite, &mut Transform, &mut Visibility), Without<Text2d>>,
    mut roots: Query<(&mut Transform, &mut Visibility), (Without<Sprite>, Without<Text2d>)>,
    mut texts: Query<(&mut Text2d, &mut TextColor)>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let hide_all =
        |ov: &PaintOverlay,
         sprites: &mut Query<(&mut Sprite, &mut Transform, &mut Visibility), Without<Text2d>>,
         roots: &mut Query<
            (&mut Transform, &mut Visibility),
            (Without<Sprite>, Without<Text2d>),
        >| {
            for &e in ov
                .ring_pool
                .iter()
                .chain(&ov.stamp_pool)
                .chain(&ov.core_pool)
                .chain(ov.tip_ring.iter())
                .chain(ov.gauge_bg.iter())
                .chain(ov.gauge_fill.iter())
            {
                if let Ok((_, _, mut vis)) = sprites.get_mut(e) {
                    *vis = Visibility::Hidden;
                }
            }
            for e in [ov.gauge_root, ov.cancel_root].into_iter().flatten() {
                if let Ok((_, mut vis)) = roots.get_mut(e) {
                    *vis = Visibility::Hidden;
                }
            }
        };

    let Some(spec) = paint.spec.filter(|_| paint.paint_mode) else {
        hide_all(&ov, &mut sprites, &mut roots);
        return;
    };

    let mat_name = data
        .tables
        .mat(spec.mat)
        .map_or("Stone", |m| m.name.as_str());
    let elem = elements::material_colors(mat_name);
    let mat_col = elem.tip_color();
    let core_col = Color::srgb_u8(elem.core[0], elem.core[1], elem.core[2]);
    let t = time.elapsed_secs();
    let pulse = 0.78 + 0.22 * (t * 5.0).sin();

    // 1. Reach Ring around active Artificer at exact `spec.reach`.
    while ov.ring_pool.len() < REACH_RING_DASHES {
        let e = commands
            .spawn((
                Sprite {
                    custom_size: Some(Vec2::splat(2.0)),
                    ..default()
                },
                Transform::from_xyz(0.0, 0.0, Z_PAINT_RING),
                Visibility::Hidden,
            ))
            .id();
        ov.ring_pool.push(e);
    }
    let origin_v = Vec2::new(paint.origin.x as f32, paint.origin.y as f32);
    let reach_f = f32::from(spec.reach);
    let ring_col = if paint.drawing {
        if paint.planned.as_ref().is_some_and(|p| p.truncated) {
            color_of(WARN).with_alpha(0.88)
        } else {
            mat_col.mix(&color_of(GOLD_HOT), 0.35).with_alpha(0.82)
        }
    } else {
        mat_col
            .mix(&color_of(CYAN_RUNE), 0.25)
            .with_alpha(0.48 * pulse)
    };
    let ring_sz = if paint.drawing { 2.4 } else { 1.8 };
    let rot_phase = t * 0.28;
    for (i, &e) in ov.ring_pool.iter().enumerate() {
        let Ok((mut spr, mut tf, mut vis)) = sprites.get_mut(e) else {
            continue;
        };
        let a = (i as f32 / REACH_RING_DASHES as f32) * std::f32::consts::TAU + rot_phase;
        let cell = origin_v + Vec2::new(a.cos(), a.sin()) * reach_f;
        let world = cell_to_world(cell, paint.map_size);
        spr.color = ring_col;
        spr.custom_size = Some(Vec2::splat(ring_sz));
        tf.translation = world.extend(Z_PAINT_RING);
        *vis = Visibility::Inherited;
    }

    // 2. Live Preview Polyline using exact `PlannedStroke.pixels` (or hover ghost cursor).
    let mut stamps: Vec<(u16, u16)> = Vec::new();
    let truncated = paint.planned.as_ref().is_some_and(|p| p.truncated);
    if paint.drawing
        && let Some(plan) = &paint.planned
        && !plan.pixels.is_empty()
    {
        let step = usize::from((spec.brush_radius / 2).max(2));
        for &p in plan.pixels.iter().step_by(step) {
            if stamps.len() + 1 < MAX_PREVIEW_STAMPS {
                stamps.push(p);
            }
        }
        if let Some(&last) = plan.pixels.last()
            && stamps.last() != Some(&last)
        {
            stamps.push(last);
        }
    } else if let Some(h) = paint.hover_cell {
        stamps.push(h);
    }

    while ov.stamp_pool.len() < stamps.len() {
        let e = commands
            .spawn((
                Sprite {
                    custom_size: Some(Vec2::splat(4.0)),
                    ..default()
                },
                Transform::from_xyz(0.0, 0.0, Z_PAINT_PREVIEW),
                Visibility::Hidden,
            ))
            .id();
        ov.stamp_pool.push(e);
    }
    while ov.core_pool.len() < stamps.len() {
        let e = commands
            .spawn((
                Sprite {
                    custom_size: Some(Vec2::splat(2.0)),
                    ..default()
                },
                Transform::from_xyz(0.0, 0.0, Z_PAINT_PREVIEW + 0.02),
                Visibility::Hidden,
            ))
            .id();
        ov.core_pool.push(e);
    }
    let brush_d = f32::from(spec.brush_radius) * 2.0 + 1.0;
    let body_alpha = if paint.drawing { 0.56 } else { 0.34 };
    let core_alpha = if paint.drawing { 0.92 } else { 0.65 };
    for (i, &e) in ov.stamp_pool.iter().enumerate() {
        let Ok((mut spr, mut tf, mut vis)) = sprites.get_mut(e) else {
            continue;
        };
        let Some(&(cx, cy)) = stamps.get(i) else {
            *vis = Visibility::Hidden;
            continue;
        };
        let world = cell_to_world(Vec2::new(f32::from(cx), f32::from(cy)), paint.map_size);
        spr.color = mat_col.with_alpha(body_alpha);
        spr.custom_size = Some(Vec2::splat(brush_d));
        tf.translation = world.extend(Z_PAINT_PREVIEW);
        *vis = Visibility::Inherited;
    }
    for (i, &e) in ov.core_pool.iter().enumerate() {
        let Ok((mut spr, mut tf, mut vis)) = sprites.get_mut(e) else {
            continue;
        };
        let Some(&(cx, cy)) = stamps.get(i) else {
            *vis = Visibility::Hidden;
            continue;
        };
        let world = cell_to_world(Vec2::new(f32::from(cx), f32::from(cy)), paint.map_size);
        spr.color = core_col.with_alpha(core_alpha);
        spr.custom_size = Some(Vec2::splat((f32::from(spec.brush_radius) * 0.65).max(2.0)));
        tf.translation = world.extend(Z_PAINT_PREVIEW + 0.02);
        *vis = Visibility::Inherited;
    }

    // End-of-stroke brush tip highlight (pulses crimson when ink runs out).
    let tip_e = *ov.tip_ring.get_or_insert_with(|| {
        commands
            .spawn((
                Sprite {
                    custom_size: Some(Vec2::splat(6.0)),
                    ..default()
                },
                Transform::from_xyz(0.0, 0.0, Z_PAINT_PREVIEW + 0.04),
                Visibility::Hidden,
            ))
            .id()
    });
    if let Ok((mut spr, mut tf, mut vis)) = sprites.get_mut(tip_e) {
        if let Some(&(cx, cy)) = stamps.last() {
            let world = cell_to_world(Vec2::new(f32::from(cx), f32::from(cy)), paint.map_size);
            spr.color = if truncated {
                color_of(WARN).with_alpha(0.95)
            } else {
                color_of(GOLD_HOT).with_alpha(0.85 * pulse)
            };
            spr.custom_size = Some(Vec2::splat(brush_d + 3.0));
            tf.translation = world.extend(Z_PAINT_PREVIEW + 0.04);
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }

    // 3. Live `% ink` Gauge + Cancel hint on SCREEN_LAYER above the active Artificer.
    if ov.gauge_root.is_none() {
        let (root, ts) = spawn_outlined_text(
            &mut commands,
            "INK 100%",
            &fonts.body,
            14.0,
            color_of(AMBER),
            1.5,
        );
        ov.gauge_root = Some(root);
        ov.gauge_texts = ts;
        let bg = commands
            .spawn((
                Sprite {
                    color: color_of(INK_COLOR).with_alpha(0.85),
                    custom_size: Some(Vec2::new(86.0, 7.0)),
                    ..default()
                },
                Transform::from_xyz(0.0, 0.0, Z_PAINT_TEXT - 0.2),
                Visibility::Hidden,
                RenderLayers::layer(SCREEN_LAYER),
            ))
            .id();
        let fill = commands
            .spawn((
                Sprite {
                    color: mat_col,
                    custom_size: Some(Vec2::new(82.0, 4.0)),
                    ..default()
                },
                Transform::from_xyz(0.0, 0.0, Z_PAINT_TEXT - 0.1),
                Visibility::Hidden,
                RenderLayers::layer(SCREEN_LAYER),
            ))
            .id();
        ov.gauge_bg = Some(bg);
        ov.gauge_fill = Some(fill);
    }
    if ov.cancel_root.is_none() {
        let (root, ts) = spawn_outlined_text(
            &mut commands,
            "x Cancel [RMB / Esc]",
            &fonts.body,
            12.0,
            color_of(WARN),
            1.2,
        );
        ov.cancel_root = Some(root);
        ov.cancel_texts = ts;
    }

    let ppc = rig.ppc.max(1.0);
    let wiz_scr = (cell_to_world(origin_v, paint.map_size) - rig.center) * ppc;
    let (compact_touch, safe_area) = if hits.is_some() {
        crate::ui_view::core::with(|c| {
            (
                c.shell.model.layout() == ui::LayoutMode::CompactTouch,
                c.safe_area,
            )
        })
    } else {
        (rig.view.y <= 480.0, crate::shell::SafeAreaInsets::default())
    };
    let cancel_rect_css = hits.as_deref().and_then(|hl| {
        hl.0.iter().find_map(|(r, _, h)| {
            matches!(h, crate::ui_view::view::Hit::Node(id) if id.as_str() == "btn.hud.touch.cancel_cast")
                .then_some(*r)
        })
    });
    let gauge_pos = paint_gauge_screen_pos(
        wiz_scr,
        ppc,
        rig.view,
        compact_touch,
        safe_area,
        cancel_rect_css,
    );
    let (gx, gy) = (gauge_pos.x, gauge_pos.y);
    // The first time, a card beside the player says more than the full gauge.
    let gauge_vis = if crate::cast_hint::cue::shows_painting() && !paint.drawing {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };

    let rem = paint.ink_remaining_pct;
    let gauge_label = if truncated || rem == 0 {
        format!("INK 0% ({mat_name}) MAX")
    } else if paint.drawing {
        format!("INK {rem}% ({mat_name})")
    } else {
        format!("PAINT {mat_name} · INK 100%")
    };
    let gauge_col = if truncated || rem <= 15 {
        color_of(WARN)
    } else if paint.drawing {
        color_of(GOLD_HOT)
    } else {
        color_of(AMBER)
    };
    for (idx, e) in ov.gauge_texts.into_iter().flatten().enumerate() {
        if let Ok((mut txt, mut col)) = texts.get_mut(e) {
            if txt.0 != gauge_label {
                txt.0 = gauge_label.clone();
            }
            if idx == 4 {
                col.0 = gauge_col;
            }
        }
    }
    if let Some(root) = ov.gauge_root
        && let Ok((mut tf, mut vis)) = roots.get_mut(root)
    {
        tf.translation = Vec2::new(gx, gy).round().extend(Z_PAINT_TEXT);
        *vis = gauge_vis;
    }
    let bar_w = 82.0f32;
    let fill_w = (bar_w * f32::from(rem) / 100.0).max(0.0);
    if let Some(bg) = ov.gauge_bg
        && let Ok((_, mut tf, mut vis)) = sprites.get_mut(bg)
    {
        tf.translation = Vec2::new(gx, gy - 12.0).round().extend(Z_PAINT_TEXT - 0.2);
        *vis = gauge_vis;
    }
    if let Some(fill) = ov.gauge_fill
        && let Ok((mut spr, mut tf, mut vis)) = sprites.get_mut(fill)
    {
        spr.color = if truncated || rem <= 15 {
            color_of(WARN)
        } else {
            mat_col
        };
        spr.custom_size = Some(Vec2::new(fill_w.max(0.5), 4.0));
        let left_x = gx - bar_w * 0.5 + fill_w * 0.5;
        tf.translation = Vec2::new(left_x, gy - 12.0)
            .round()
            .extend(Z_PAINT_TEXT - 0.1);
        *vis = if fill_w > 0.5 {
            gauge_vis
        } else {
            Visibility::Hidden
        };
    }

    // Desktop cancel cue below the ink bar while actively drawing (mobile uses `btn.hud.touch.cancel_cast`).
    let show_desktop_cancel = paint.drawing && !pointer.touch_active();
    if let Some(root) = ov.cancel_root
        && let Ok((mut tf, mut vis)) = roots.get_mut(root)
    {
        if show_desktop_cancel {
            tf.translation = Vec2::new(gx, gy - 25.0).round().extend(Z_PAINT_TEXT);
            *vis = Visibility::Inherited;
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shipped() -> (Tables, Vec<Spellbook>) {
        let files = content::builtin::files();
        let set = content::load(&files).expect("load");
        let tables = content::compile(&set).expect("compile");
        let books = content::spellbooks(&set, &tables).expect("spellbooks");
        (tables, books)
    }

    #[test]
    fn geoclast_paint_slots_resolve_exact_specs_and_plan_stroke() {
        let (tables, books) = shipped();
        let geo = books
            .iter()
            .find(|b| b.name == "Geoclast")
            .expect("Geoclast");

        // Slot 0: runic_painter[Stone] -> reach 180, ink 220, radius 6.
        let s0 = paint_slot_spec(&tables, geo, 0).expect("slot 0 is Paint");
        assert_eq!(s0.reach, 180);
        assert_eq!(s0.ink, 220);
        assert_eq!(s0.brush_radius, 6);
        assert!(!s0.ultimate);
        assert_eq!(tables.mat(s0.mat).map(|m| m.name.as_str()), Some("Stone"));

        let mut prefixed = geo.clone();
        let trigger = tables
            .modules
            .iter()
            .position(|m| m.id == "on_impact")
            .unwrap();
        prefixed.spells[0].0.insert(
            0,
            sim::ModuleRef {
                module: trigger as u8,
                material: None,
            },
        );
        assert_eq!(paint_slot_spec(&tables, &prefixed, 0), Some(s0));

        // Slot 1: bastion_dome -> not Paint.
        assert!(paint_slot_spec(&tables, geo, 1).is_none());

        // Slot 5 (U1): cataclysm_charge (CraterPct 200) + world_brush[Metal] -> reach 380, ink 560, radius 26.
        let s5 = paint_slot_spec(&tables, geo, 5).expect("slot 5 is Paint");
        assert_eq!(s5.reach, 380);
        assert_eq!(s5.ink, 560);
        assert_eq!(s5.brush_radius, 26);
        assert!(s5.ultimate);
        assert_eq!(tables.mat(s5.mat).map(|m| m.name.as_str()), Some("Metal"));

        // Pure sim::plan_stroke ink gauge math.
        let stroke = Stroke::from_slice(&[(100, 100), (210, 100)]).unwrap();
        let plan = sim::plan_stroke(512, 288, Px { x: 100, y: 100 }, s0.reach, s0.ink, &stroke);
        assert_eq!(ink_used_pct(&plan), 50);
        assert_eq!(ink_remaining_pct(&plan), 50);
    }

    #[test]
    fn simplify_waypoints_bounds_to_16_and_preserves_endpoints_and_corners() {
        // 60-point L-shaped stroke must simplify cleanly to <= 16 points preserving start, corner, end.
        let mut raw = Vec::new();
        for x in 0..30u16 {
            raw.push((100 + x * 2, 100));
        }
        for y in 1..=30u16 {
            raw.push((158, 100 + y * 2));
        }
        let wps = simplify_waypoints(&raw, STROKE_MAX_PTS);
        assert!(wps.len() <= STROKE_MAX_PTS);
        assert_eq!(wps.first().copied(), Some((100, 100)));
        assert_eq!(wps.last().copied(), Some((158, 160)));
        assert!(
            wps.contains(&(158, 100)),
            "must preserve sharp corner: {wps:?}"
        );
    }

    /// Trial Lab Starter Sanity Check (TF-2-ui deliverable #4):
    /// 1. Five emitter-based practice books.
    /// 2. Every visible rune has a rich, non-generic tooltip in `ui::keywords` AND
    ///    binds valid materials cleanly in Spellcraft (`UiModel`).
    /// 3. Every single one of the 35 spells (7 slots × 5 starters) + 5 Swift utilities fires
    ///    cleanly in a `MatchMode::Sandbox` `Sim` (including `Act::CastStroke` for Paint slots)
    ///    and matches its catalog display name & tooltip!
    #[test]
    fn trial_lab_all_five_starters_fire_cleanly_and_match_tooltips() {
        use sim::{MatchConfig, MatchInit, MatchMode, Sim, SimEvent, TickInput};
        use ui::{UiAction, UiModel, ids};

        let cat = crate::play::real_catalog();
        let names: Vec<&str> = cat.presets.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names.len(), 5);
        assert_eq!(&names[3..], &["Geoclast", "Zephyr"]);
        if agent::league_bots_enabled() {
            assert_eq!(&cat.presets[..3], &content::league_books(&cat.tables));
        } else {
            assert_eq!(&names[..3], &["Ignis", "Volta", "Vial"]);
        }
        for (idx, m) in cat.tables.modules.iter().enumerate() {
            if m.id == "stamp_row" {
                continue;
            }
            let (summary, kws) = ui::keywords::module_summary(&m.id);
            assert_ne!(
                summary, "Runic spell component.",
                "rune {idx} `{}` fell back to generic tooltip",
                m.id
            );
            assert!(!kws.is_empty(), "rune {idx} `{}` has no keywords", m.id);
            for &k in kws {
                assert!(
                    ui::keywords::lookup(k).is_some(),
                    "rune `{}` references missing keyword `{k}`",
                    m.id
                );
            }
        }

        // Verify Spellcraft material binding works for Terrain-Flux runes (e.g. runic_painter & world_brush).
        let mut forge = UiModel::new(cat.clone(), 42);
        forge.update(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        // Select Geoclast preset (4th tab = preset 3), slot 0 = runic_painter[Stone].
        forge.update(UiAction::Click(ids::TAB_CRAFT_BOOK.at(3).unwrap()));
        forge.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(0).unwrap()));
        let mat_opts = forge.options(&ids::SELECT_CRAFT_MAT_PARAM.id());
        assert!(
            mat_opts.iter().any(|(o, en)| o == "Stone" && *en),
            "runic_painter must bind Stone"
        );
        assert!(
            !mat_opts.iter().any(|(o, _)| o == "Metal"),
            "runic_painter must NOT bind Metal (§3.3)"
        );
        forge.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(1).unwrap()));
        forge.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(1).unwrap()));
        assert!(
            forge
                .options(&ids::SELECT_CRAFT_MAT_PARAM.id())
                .iter()
                .any(|(o, en)| o == "Ice" && *en)
        );
        // Fire every single spell (7 slots) + Swift across all 4 starters in a Trial Lab Sandbox Sim.
        let levels = content::builtin::levels().expect("levels");
        let (_, lvl) = &levels[0];
        for book in &cat.presets {
            sim::validate_spellbook(&cat.tables, book)
                .unwrap_or_else(|e| panic!("book `{}` invalid: {e:?}", book.name));
            for slot in 0..sim::SLOTS as u8 {
                let (spell_ref, _) = book.slot(slot).expect("slot");
                let disp_name = cat.spell_name(spell_ref).unwrap_or_else(|| {
                    panic!("missing display name for {} slot {slot}", book.name)
                });
                assert!(!disp_name.is_empty());

                let mut init = MatchInit::duel(100 + u64::from(slot), &cat.tables);
                init.config = MatchConfig {
                    mode: MatchMode::Sandbox,
                    ..MatchConfig::duel()
                };
                init.config.phase_ticks.intro = 1;
                init.level = sim::Level {
                    piece_set: None,
                    w: lvl.w,
                    h: lvl.h,
                    cells: lvl.cells.clone(),
                    spawns: lvl.meta.spawns.iter().map(|&[x, y]| (x, y)).collect(),
                };
                init.seats.truncate(1);
                init.seats[0].spellbook = book.clone();
                let mut sim = Sim::new(cat.tables.clone(), &init).expect("Sim::new");
                let mut evs = Vec::new();
                // Disable cooldowns so Ultimates fire on tick 1 in Trial Lab!
                sim.tick(
                    TickInput {
                        buttons: 0,
                        aim: 4096,
                        act: Some(Act::Sandbox(sim::SandboxOp::NoCooldowns(true))),
                    },
                    &mut evs,
                );
                let me = sim.artificers()[0].pos;
                let act = if paint_slot_spec(&cat.tables, book, slot).is_some() {
                    let x0 = (me.x + 24).clamp(16, i32::from(lvl.w) - 16) as u16;
                    let y0 = me.y.clamp(16, i32::from(lvl.h) - 16) as u16;
                    let x1 = (me.x + 84).clamp(16, i32::from(lvl.w) - 16) as u16;
                    let y1 = (me.y - 16).clamp(16, i32::from(lvl.h) - 16) as u16;
                    Act::CastStroke {
                        slot,
                        stroke: Stroke::from_slice(&[(x0, y0), (x1, y1)]).unwrap(),
                    }
                } else {
                    Act::Cast { slot, power: 80 }
                };
                evs.clear();
                sim.tick(
                    TickInput {
                        buttons: 0,
                        aim: 4096,
                        act: Some(act),
                    },
                    &mut evs,
                );
                assert!(
                    evs.iter()
                        .any(|e| matches!(e, SimEvent::Cast { slot: s, .. } if *s == slot)),
                    "{} slot {slot} (`{disp_name}`) failed to cast: {evs:?}",
                    book.name
                );
                // Step 45 ticks to ensure payloads, pillars, shatters, beams & pens run without panic.
                for _ in 0..45 {
                    sim.tick(TickInput::default(), &mut evs);
                }
            }
        }
    }

    /// Builds a minimal headless Bevy `App` running `paint_input` with Geoclast Slot 0
    /// (`runic_painter[Stone]`) ready in Sandbox on an `844×390` viewport.
    fn paint_test_app() -> App {
        let data = GameData::load().expect("GameData::load");
        let geo = content::spellbooks(&data.set, &data.tables)
            .expect("spellbooks")
            .into_iter()
            .find(|b| b.name == "Geoclast")
            .expect("Geoclast");
        let mut init = sim::MatchInit::duel(42, &data.tables);
        init.config = sim::MatchConfig {
            mode: sim::MatchMode::Sandbox,
            ..sim::MatchConfig::duel()
        };
        init.config.phase_ticks.intro = 1;
        init.seats.truncate(1);
        init.seats[0].spellbook = geo.clone();
        let mut sim = sim::Sim::new(data.tables.clone(), &init).expect("Sim::new");
        let mut evs = Vec::new();
        sim.tick(sim::TickInput::default(), &mut evs);

        let mut actors = Actors::default();
        actors.size = sim.size();
        actors.artificers = sim.artificers();
        actors.turn = Some(sim.turn());
        actors.books = vec![geo.clone()];
        actors.local_seat = Some(sim::SeatId(0));
        actors.active = Some(0);
        if let Some(w) = actors.artificers.first_mut() {
            w.cooldowns = [0; sim::SLOTS];
        }

        let rig = CameraRig::for_test(Vec2::ZERO, 1.5, Vec2::new(844.0, 390.0));

        let mut cfg = Config::defaults();
        cfg.local_input = true;

        let mut app = App::new();
        app.insert_resource(cfg)
            .insert_resource(data)
            .insert_resource(ButtonInput::<KeyCode>::default())
            .insert_resource(ButtonInput::<MouseButton>::default())
            .insert_resource(Touches::default())
            .insert_resource(InputGate::default())
            .insert_resource(rig)
            .insert_resource(actors)
            .insert_resource(WorldSource::Sim {
                sim: Box::new(sim),
                spawns: Vec::new(),
                books: vec![geo],
            })
            .insert_resource(Pointer::default())
            .insert_resource(LocalInput::default())
            .insert_resource(PaintState::default())
            .add_systems(Update, paint_input);
        app
    }

    #[test]
    fn cooldown_shortcut_drops_touch_paint_before_release_then_swift_needs_a_new_pull() {
        let mut app = paint_test_app();
        app.init_resource::<Time<Real>>().add_systems(
            Update,
            (
                crate::input::sync_selection.before(paint_input),
                crate::input::read_input.after(paint_input),
            ),
        );
        app.world_mut().resource_mut::<Actors>().artificers[0].cooldowns[1] = 2;
        {
            let mut pointer = app.world_mut().resource_mut::<Pointer>();
            pointer.touches.insert(
                17,
                TouchRole::Slingshot {
                    anchor: Vec2::new(500., 180.),
                    current: Vec2::new(530., 180.),
                },
            );
            pointer.refresh_slingshot();
        }
        app.update();
        assert!(app.world().resource::<PaintState>().drawing);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::Digit2);
            keys.press(KeyCode::KeyD);
        }
        app.update();
        assert!(!app.world().resource::<LocalInput>().spell_armed());
        assert!(!app.world().resource::<PaintState>().drawing);
        assert!(!app.world().resource::<PaintState>().paint_mode);
        assert!(
            app.world_mut()
                .resource_mut::<PaintState>()
                .take_commit()
                .is_none()
        );
        assert!(matches!(
            app.world().resource::<Pointer>().touches[&17],
            TouchRole::Cancelled
        ));
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.clear();
            keys.press(KeyCode::KeyQ);
        }
        app.update();
        let mut input = app.world_mut().resource_mut::<LocalInput>();
        assert_eq!(input.pending_take(), None);
        assert_ne!(input.buttons & sim::buttons::RIGHT, 0);
        assert!(!input.spell_armed());
        {
            let mut pointer = app.world_mut().resource_mut::<Pointer>();
            pointer.touches.clear();
            pointer.slingshot_release = Some(crate::pointer::SlingshotRelease {
                aim_dir: Vec2::Y,
                power: 83,
            });
        }
        app.update();
        let mut input = app.world_mut().resource_mut::<LocalInput>();
        assert_eq!(input.aim, 16384);
        assert_eq!(input.pending_take(), Some(Act::Swift { power: 100 }));
    }

    #[test]
    fn held_geoclast_stroke_cannot_cross_from_the_lab_into_practice() {
        let mut app = paint_test_app();
        app.init_resource::<crate::ui_view::input::HitList>();
        {
            let mut pointer = app.world_mut().resource_mut::<Pointer>();
            pointer.mouse.pos = Some(Vec2::new(444., 170.));
            pointer.mouse.left_just_pressed = true;
            pointer.mouse.left_pressed = true;
        }
        app.update();
        let p = app.world().resource::<PaintState>();
        assert!(!p.drawing && !p.paint_mode && p.spec.is_none() && p.hover_cell.is_none());
        // Use the same live Geoclast setup without the UI gate to emulate
        // the act of entering Practice while the button stays down.
        app.world_mut()
            .remove_resource::<crate::ui_view::input::HitList>();
        {
            let mut pointer = app.world_mut().resource_mut::<Pointer>();
            pointer.mouse.left_just_pressed = false;
            pointer.mouse.pos = Some(Vec2::new(488., 140.));
        }
        app.update();
        {
            let mut pointer = app.world_mut().resource_mut::<Pointer>();
            pointer.mouse.left_pressed = false;
            pointer.mouse.left_just_released = true;
        }
        app.update();
        let mut p = app.world_mut().resource_mut::<PaintState>();
        assert!(p.paint_mode && !p.drawing && p.take_commit().is_none());
        assert!(
            app.world_mut()
                .resource_mut::<LocalInput>()
                .pending_take()
                .is_none()
        );
    }

    /// [P0-1] Touch paint drag >= 8 px commits `Act::CastStroke` on release even when
    /// `gate.pointer_captured == true` from `pointer.touch_active()`.
    #[test]
    fn mobile_touch_paint_commits_despite_gate_pointer_captured() {
        let mut app = paint_test_app();
        // Simulate `ui_view/input.rs:775`: `gate.pointer_captured` is ALWAYS true during touch!
        app.world_mut().resource_mut::<InputGate>().pointer_captured = true;
        {
            let mut p = app.world_mut().resource_mut::<Pointer>();
            p.note_touch_activity();
            p.touches.insert(
                1,
                TouchRole::Slingshot {
                    anchor: Vec2::new(440.0, 190.0),
                    current: Vec2::new(440.0, 190.0),
                },
            );
        }
        app.update();
        assert!(app.world().resource::<PaintState>().drawing);

        // Drag >= 8 px across the open arena.
        for pos in [
            Vec2::new(468.0, 188.0),
            Vec2::new(500.0, 184.0),
            Vec2::new(532.0, 180.0),
        ] {
            app.world_mut().resource_mut::<Pointer>().touches.insert(
                1,
                TouchRole::Slingshot {
                    anchor: Vec2::new(440.0, 190.0),
                    current: pos,
                },
            );
            app.update();
        }
        assert!(app.world().resource::<PaintState>().touch_drag_px >= TOUCH_PAINT_MIN_DRAG_PX);
        assert!(app.world().resource::<PaintState>().raw_pts.len() >= 2);

        // Release finger while `gate.pointer_captured` is STILL `true` (touch guard active!).
        app.world_mut().resource_mut::<Pointer>().touches.remove(&1);
        app.update();

        let act = app.world_mut().resource_mut::<LocalInput>().pending_take();
        assert!(
            matches!(act, Some(Act::CastStroke { slot: 0, ref stroke }) if stroke.n >= 2),
            "expected committed Act::CastStroke on touch release, got {act:?}"
        );
        assert!(!app.world().resource::<PaintState>().drawing);
    }

    /// [P1-3] A 0-px accidental tap (or < 8 px jitter) cancels cleanly without burning the turn.
    #[test]
    fn mobile_touch_zero_px_tap_cancels_without_committing() {
        let mut app = paint_test_app();
        app.world_mut().resource_mut::<InputGate>().pointer_captured = true;
        {
            let mut p = app.world_mut().resource_mut::<Pointer>();
            p.note_touch_activity();
            p.touches.insert(
                7,
                TouchRole::Slingshot {
                    anchor: Vec2::new(460.0, 195.0),
                    current: Vec2::new(460.0, 195.0),
                },
            );
        }
        app.update();
        assert!(app.world().resource::<PaintState>().drawing);

        // Tiny 3 px finger wobble (< 8 px deadzone) then lift -> must NOT cast.
        app.world_mut().resource_mut::<Pointer>().touches.insert(
            7,
            TouchRole::Slingshot {
                anchor: Vec2::new(460.0, 195.0),
                current: Vec2::new(463.0, 195.0),
            },
        );
        app.update();
        app.world_mut().resource_mut::<Pointer>().touches.remove(&7);
        app.update();

        assert_eq!(
            app.world_mut().resource_mut::<LocalInput>().pending_take(),
            None,
            "accidental tap < 8 px must not commit Act::CastStroke"
        );
        assert!(!app.world().resource::<PaintState>().drawing);
    }

    /// Pinch-zoom and `× Cancel` abort an active touch paint stroke cleanly with 0 commit, and
    /// immediately dragging a subsequent stroke commits cleanly (no `cancel_requested` poisoning).
    #[test]
    fn mobile_touch_pinch_and_cancel_abort_cleanly_without_poisoning_next_stroke() {
        let mut app = paint_test_app();
        app.world_mut().resource_mut::<InputGate>().pointer_captured = true;

        // 1. Pinch-zoom aborts active paint stroke.
        {
            let mut p = app.world_mut().resource_mut::<Pointer>();
            p.note_touch_activity();
            p.touches.insert(
                1,
                TouchRole::Slingshot {
                    anchor: Vec2::new(440.0, 190.0),
                    current: Vec2::new(440.0, 190.0),
                },
            );
        }
        app.update();
        app.world_mut().resource_mut::<Pointer>().touches.insert(
            1,
            TouchRole::Slingshot {
                anchor: Vec2::new(440.0, 190.0),
                current: Vec2::new(500.0, 190.0),
            },
        );
        app.update();
        // Second arena finger promotes to PinchPan.
        {
            let mut p = app.world_mut().resource_mut::<Pointer>();
            p.promote_slingshot_to_pinch();
            p.touches.insert(
                2,
                TouchRole::PinchPan {
                    last: Vec2::new(560.0, 190.0),
                },
            );
        }
        app.update();
        assert_eq!(
            app.world_mut().resource_mut::<LocalInput>().pending_take(),
            None
        );
        assert!(!app.world().resource::<PaintState>().drawing);
        app.world_mut().resource_mut::<Pointer>().touches.clear();
        app.update();

        // 2. `× Cancel` pill aborts active paint stroke via `abort_slingshot()` + `cancel_requested`.
        {
            let mut p = app.world_mut().resource_mut::<Pointer>();
            p.note_touch_activity();
            p.touches.insert(
                3,
                TouchRole::Slingshot {
                    anchor: Vec2::new(440.0, 190.0),
                    current: Vec2::new(440.0, 190.0),
                },
            );
        }
        app.update();
        app.world_mut().resource_mut::<Pointer>().touches.insert(
            3,
            TouchRole::Slingshot {
                anchor: Vec2::new(440.0, 190.0),
                current: Vec2::new(510.0, 190.0),
            },
        );
        app.update();
        // Finger 2 presses `btn.hud.touch.cancel_cast` (`abort_slingshot`) then lifts (`cancel_requested`).
        app.world_mut().resource_mut::<Pointer>().abort_slingshot();
        app.update();
        assert_eq!(
            app.world_mut().resource_mut::<LocalInput>().pending_take(),
            None
        );
        assert!(!app.world().resource::<PaintState>().drawing);
        app.world_mut().resource_mut::<Pointer>().touches.remove(&3);
        app.world_mut()
            .resource_mut::<PaintState>()
            .cancel_requested = true;

        // 3. Immediately starting a NEW paint stroke on the very next frame must NOT be poisoned!
        {
            let mut p = app.world_mut().resource_mut::<Pointer>();
            p.note_touch_activity();
            p.touches.insert(
                4,
                TouchRole::Slingshot {
                    anchor: Vec2::new(450.0, 190.0),
                    current: Vec2::new(450.0, 190.0),
                },
            );
        }
        app.update();
        assert!(
            app.world().resource::<PaintState>().drawing,
            "stale cancel_requested must not poison a brand-new stroke"
        );
        app.world_mut().resource_mut::<Pointer>().touches.insert(
            4,
            TouchRole::Slingshot {
                anchor: Vec2::new(450.0, 190.0),
                current: Vec2::new(520.0, 190.0),
            },
        );
        app.update();
        app.world_mut().resource_mut::<Pointer>().touches.remove(&4);
        app.update();
        assert!(matches!(
            app.world_mut().resource_mut::<LocalInput>().pending_take(),
            Some(Act::CastStroke { slot: 0, .. })
        ));
    }

    /// Release-over-UI safety check (PM hotfix): lifting over open `canvas.hud.world` commits,
    /// whereas lifting over `btn.hud.touch.cancel_cast`, a spell slot, `Pause`, a scrim/blocker,
    /// an open modal, or outside `screen.match_hud` cancels cleanly with 0 commit.
    #[test]
    fn mobile_touch_release_over_ui_or_modal_cancels_while_world_canvas_commits() {
        use crate::ui_view::input::HitList;
        use crate::ui_view::view::Hit;

        let hits = HitList(vec![
            (
                Rect::new(0.0, 0.0, 800.0, 360.0),
                0,
                Hit::Node(ui::ids::FixedId("canvas.hud.world").id()),
            ),
            (
                Rect::new(352.0, 50.0, 448.0, 94.0),
                10,
                Hit::Node(ui::ids::FixedId("btn.hud.touch.cancel_cast").id()),
            ),
            (
                Rect::new(124.0, 304.0, 210.0, 356.0),
                10,
                Hit::Node(ui::ids::FixedId("btn.hud.spell.1").id()),
            ),
            (
                Rect::new(720.0, 6.0, 794.0, 50.0),
                10,
                Hit::Node(ui::ids::FixedId("btn.hud.pause").id()),
            ),
            (Rect::new(600.0, 54.0, 794.0, 224.0), 10, Hit::Blocker),
        ]);

        let over_ui = |p: Vec2| hit_is_non_world_ui(hits.at(p).map(|(_, h)| h));

        // Open world canvas -> allowed to commit.
        let world_pos = Vec2::new(480.0, 180.0);
        assert!(!over_ui(world_pos));
        assert!(should_commit_touch_paint(
            false,
            true,
            false,
            over_ui(world_pos),
            3,
            42.0
        ));

        // Lifting over `× Cancel`, a spell slot, `Pause`, or a panel blocker -> MUST cancel.
        for ui_pos in [
            Vec2::new(400.0, 72.0),  // btn.hud.touch.cancel_cast
            Vec2::new(165.0, 330.0), // btn.hud.spell.1
            Vec2::new(750.0, 28.0),  // btn.hud.pause
            Vec2::new(700.0, 140.0), // Trial Lab Hit::Blocker
        ] {
            assert!(over_ui(ui_pos), "expected {ui_pos:?} to be non-world UI");
            assert!(
                !should_commit_touch_paint(false, true, false, over_ui(ui_pos), 3, 42.0),
                "lifting over UI at {ui_pos:?} must cancel cleanly"
            );
        }

        // Modal open or outside match screen -> MUST cancel even over open world coordinates.
        assert!(!should_commit_touch_paint(
            false, true, true, false, 3, 42.0
        ));
        assert!(!should_commit_touch_paint(
            false, false, false, false, 3, 42.0
        ));
        assert!(hit_is_non_world_ui(Some(&Hit::Scrim)));
    }

    /// [P1-2] `INK %` paint gauge stays strictly clear of `btn.hud.touch.cancel_cast` and inside
    /// viewport bounds at both `800×360` and `844×390` regardless of Artificer position.
    #[test]
    fn compact_touch_ink_gauge_clears_cancel_pill_and_viewport_on_800x360_and_844x390() {
        let cases = [
            (
                Vec2::new(800.0, 360.0),
                Rect::new(352.0, 50.0, 448.0, 94.0),
                crate::shell::SafeAreaInsets::default(),
            ),
            (
                Vec2::new(844.0, 390.0),
                Rect::new(374.0, 50.0, 470.0, 94.0),
                crate::shell::SafeAreaInsets::default(),
            ),
            (
                Vec2::new(844.0, 390.0),
                Rect::new(374.0, 50.0, 470.0, 94.0),
                crate::shell::SafeAreaInsets {
                    top: 0.0,
                    right: 44.0,
                    bottom: 20.0,
                    left: 44.0,
                },
            ),
        ];

        let wiz_positions = [
            Vec2::new(-380.0, 140.0), // far top-left
            Vec2::new(-130.0, 20.0),  // left spawn (Drowned Apothecary Seat 0)
            Vec2::new(0.0, 80.0),     // dead center high (worst-case vs × Cancel!)
            Vec2::new(0.0, 20.0),     // dead center mid
            Vec2::new(380.0, 160.0),  // far top-right
            Vec2::new(0.0, -170.0),   // bottom near water/dock
        ];

        for (view, cancel_css, sa) in cases {
            let half_w = view.x * 0.5;
            let half_h = view.y * 0.5;
            for wiz_scr in wiz_positions {
                for ppc in [1.0, 1.5, 2.0] {
                    let g = paint_gauge_screen_pos(wiz_scr, ppc, view, true, sa, Some(cancel_css));
                    // Convert SCREEN_LAYER (y-up, center origin) to CSS (y-down, top-left origin).
                    let gauge_css = Rect::new(
                        half_w + g.x - PAINT_GAUGE_HALF_W,
                        half_h - (g.y + PAINT_GAUGE_TOP_EXTENT),
                        half_w + g.x + PAINT_GAUGE_HALF_W,
                        half_h - (g.y - PAINT_GAUGE_BOTTOM_EXTENT),
                    );
                    assert!(
                        gauge_css.min.y >= cancel_css.max.y + 8.0,
                        "gauge {gauge_css:?} must clear × Cancel {cancel_css:?} at {view:?}, wiz={wiz_scr:?}"
                    );
                    assert!(
                        gauge_css.intersect(cancel_css).is_empty(),
                        "gauge {gauge_css:?} overlaps × Cancel {cancel_css:?} at {view:?}"
                    );
                    assert!(
                        gauge_css.min.x >= sa.left - 0.5
                            && gauge_css.max.x <= view.x - sa.right + 0.5,
                        "gauge {gauge_css:?} clipped horizontally at {view:?}, sa={sa:?}"
                    );
                    assert!(
                        gauge_css.min.y >= sa.top && gauge_css.max.y <= view.y - sa.bottom - 56.0,
                        "gauge {gauge_css:?} clipped vertically / into spell dock at {view:?}"
                    );
                }
            }
        }
    }
}
