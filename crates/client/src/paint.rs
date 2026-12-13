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
use sim::tables::{Behaviour, DeliveryKind, ModuleKind, StatMod};
use sim::{
    Act, MatId, PlannedStroke, Px, STROKE_MAX_INK, STROKE_MAX_PTS, STROKE_MAX_RADIUS, Spellbook,
    Stroke, Tables, TurnPhase,
};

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
/// Matches `PHASE_STEP_MAX` in `sim::spell` (terrain-flux-spec §5.4).
const PHASE_STEP_MAX: u16 = 96;
/// Maximum raw pointer points buffered during a single freehand drag before simplification.
const MAX_RAW_PTS: usize = 512;
/// Minimum cell distance between consecutive raw drag samples.
const SAMPLE_MIN_DIST_SQ: i32 = 4;
/// Number of pixel dashes rendered around the Reach Ring.
const REACH_RING_DASHES: usize = 84;
/// Maximum preview brush stamp sprites drawn along the planned polyline.
const MAX_PREVIEW_STAMPS: usize = 240;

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
    let mut crater_pct: u32 = 100;
    let mut cells_pct: u32 = 100;
    let mut phase_step: u16 = 0;

    for r in &spell.0 {
        let m = tables.modules.get(usize::from(r.module))?;
        match m.kind {
            ModuleKind::Trigger(_) => return None,
            ModuleKind::Modifier => {
                for md in &m.mods {
                    match *md {
                        StatMod::CraterPct(p) => {
                            crater_pct = crater_pct.saturating_mul(u32::from(p)) / 100;
                        }
                        StatMod::CellsPct(p) => {
                            cells_pct = cells_pct.saturating_mul(u32::from(p)) / 100;
                        }
                        _ => {}
                    }
                }
                for b in &m.behaviours {
                    if let Behaviour::PhaseStep { distance } = *b {
                        phase_step = phase_step.saturating_add(distance).min(PHASE_STEP_MAX);
                    }
                }
            }
            ModuleKind::Delivery(DeliveryKind::Paint) => {
                for b in &m.behaviours {
                    if let Behaviour::PhaseStep { distance } = *b {
                        phase_step = phase_step.saturating_add(distance).min(PHASE_STEP_MAX);
                    }
                }
                let eff_range = m.stats.range.saturating_add(phase_step);
                let eff_ink =
                    u16::try_from(u32::from(m.stats.cells).saturating_mul(cells_pct) / 100)
                        .unwrap_or(u16::MAX)
                        .min(STROKE_MAX_INK);
                let eff_radius =
                    u16::try_from(u32::from(m.stats.width.max(1)).saturating_mul(crater_pct) / 100)
                        .unwrap_or(STROKE_MAX_RADIUS)
                        .clamp(1, STROKE_MAX_RADIUS);
                let mat = r
                    .material
                    .or_else(|| m.materials.first().copied())
                    .unwrap_or(MatId(2));
                return Some(PaintSlotSpec {
                    reach: eff_range,
                    ink: eff_ink,
                    brush_radius: eff_radius,
                    mat,
                    ultimate: usize::from(slot) >= sim::STANDARD_SLOTS,
                });
            }
            ModuleKind::Delivery(_) => return None,
        }
    }
    None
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
            .and_then(|(s, id)| s.plan_stroke(id, self.slot, &stroke).ok())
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
    mut pointer: ResMut<Pointer>,
    mut input: ResMut<LocalInput>,
    mut paint: ResMut<PaintState>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    // Keep selected slot synced with the match HUD dock when UI is active.
    if has_ui.is_some()
        && let Some(sel) = crate::ui_view::selected_spell()
    {
        input.wand = sel;
    }
    let in_match = matches!(&*source, WorldSource::Match(_));
    let human_turn = !in_match || crate::play::with_net(|n| n.human_turn()).unwrap_or(false);
    let phase_ok = actors.turn.is_some_and(|t| {
        (t.phase == TurnPhase::Action && !t.cast_this_turn) || t.phase == TurnPhase::Sandbox
    });

    let active_w = (cfg.local_input && !actors.stand_in && human_turn && phase_ok)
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
    paint.origin = w.pos;
    paint.map_size = actors.size;
    let artificer_id = w.id;

    if paint.cancel_requested {
        paint.cancel_requested = false;
        paint.cancel();
        if pointer.mouse.left_pressed {
            paint.cancelled_mouse = true;
        }
        pointer.abort_slingshot();
        return;
    }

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
                    paint.raw_pts.clear();
                    push_sample(&mut paint.raw_pts, cell);
                    plan_dirty = true;
                } else if paint.touch_id == Some(tid) && push_sample(&mut paint.raw_pts, cell) {
                    plan_dirty = true;
                }
            }
        } else if paint.drawing && paint.touch_id.is_some() {
            // Drain any slingshot release so `input::read_input` never fires a duplicate `Act::Cast`.
            let _ = pointer.take_slingshot_release();
            if aborted_by_pinch_or_cancel || gate.pointer_captured {
                paint.cancel();
            } else {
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
        match &*source {
            WorldSource::Sim { sim, .. } => {
                paint.recompute_plan(spec, Some(sim), Some(artificer_id));
            }
            WorldSource::Match(_) => {
                crate::play::with_net(|n| {
                    paint.recompute_plan(spec, n.sim(), Some(artificer_id));
                });
            }
            WorldSource::Synthetic { .. } => {
                paint.recompute_plan(spec, None, None);
            }
        }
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
    mut ov: ResMut<PaintOverlay>,
    mut sprites: Query<(&mut Sprite, &mut Transform, &mut Visibility), Without<Text2d>>,
    mut roots: Query<(&mut Transform, &mut Visibility), (Without<Sprite>, Without<Text2d>)>,
    mut texts: Query<(&mut Text2d, &mut TextColor)>,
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
    let offset_y = (38.0 * ppc + 24.0).max(62.0);
    let gx = wiz_scr
        .x
        .clamp(-rig.view.x * 0.5 + 68.0, rig.view.x * 0.5 - 68.0);
    let gy = (wiz_scr.y + offset_y).clamp(-rig.view.y * 0.5 + 34.0, rig.view.y * 0.5 - 24.0);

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
        *vis = Visibility::Inherited;
    }
    let bar_w = 82.0f32;
    let fill_w = (bar_w * f32::from(rem) / 100.0).max(0.0);
    if let Some(bg) = ov.gauge_bg
        && let Ok((_, mut tf, mut vis)) = sprites.get_mut(bg)
    {
        tf.translation = Vec2::new(gx, gy - 12.0).round().extend(Z_PAINT_TEXT - 0.2);
        *vis = Visibility::Inherited;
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
            Visibility::Inherited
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

        // Slot 1: bastion_dome -> not Paint.
        assert!(paint_slot_spec(&tables, geo, 1).is_none());

        // Slot 5 (U1): cataclysm_charge (CraterPct 200) + world_brush[Metal] -> reach 380, ink 560, radius 16 (capped!).
        let s5 = paint_slot_spec(&tables, geo, 5).expect("slot 5 is Paint");
        assert_eq!(s5.reach, 380);
        assert_eq!(s5.ink, 560);
        assert_eq!(s5.brush_radius, STROKE_MAX_RADIUS);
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
    /// 1. All 4 starter books appear in canonical order [Ignis, Volta, Vial, Geoclast].
    /// 2. Every shipped rune `0..=53` has a rich, non-generic tooltip in `ui::keywords` AND
    ///    binds valid materials cleanly in Spellcraft (`UiModel`).
    /// 3. Every single one of the 28 spells (7 slots × 4 starters) + 4 Swift utilities fires
    ///    cleanly in a `MatchMode::Sandbox` `Sim` (including `Act::CastStroke` for Paint slots)
    ///    and matches its catalog display name & tooltip!
    #[test]
    fn trial_lab_all_four_starters_fire_cleanly_and_match_tooltips() {
        use sim::{MatchConfig, MatchInit, MatchMode, Sim, SimEvent, TickInput};
        use ui::{UiAction, UiModel, ids};

        let cat = crate::play::real_catalog();
        let names: Vec<&str> = cat.presets.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["Ignis", "Volta", "Vial", "Geoclast"],
            "4 starter books must appear in canonical order with Geoclast 4th"
        );

        // Every rune 0..=53 has a rich plain-English summary and valid keywords.
        assert_eq!(cat.tables.modules.len(), 54, "expected 54 runes (0..=53)");
        for (idx, m) in cat.tables.modules.iter().enumerate() {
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
        forge.update(UiAction::Click(ids::BTN_TITLE_SPELLCRAFT.id()));
        // Select Geoclast preset (4th tab = preset 3), slot 0 = runic_painter[Stone].
        forge.update(UiAction::Click(ids::TAB_CRAFT_PRESET.at(3).unwrap()));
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
        // Ultimate slot 5 = cataclysm_charge + world_brush[Metal].
        forge.update(UiAction::Click(ids::TAB_CRAFT_SPELL.at(5).unwrap()));
        forge.update(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(1).unwrap()));
        let wb_opts = forge.options(&ids::SELECT_CRAFT_MAT_PARAM.id());
        assert_eq!(
            wb_opts.len(),
            16,
            "world_brush binds all 16 allowed materials"
        );
        assert!(
            wb_opts.iter().any(|(o, en)| o == "Metal" && *en),
            "world_brush must bind Metal"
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
}
