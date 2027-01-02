//! Real pointer (mouse + multi-touch) and keyboard input → `UiAction`s (tech §10.1, mobile spec
//! §3.1 & §7.5). The view hit-tests its own node rects (measured after layout) instead of going
//! through picking, so each press resolves to exactly one QA id, the topmost by layer, and walkers
//! can predict it from `bounds`.

use std::collections::BTreeMap;
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use ui::{CanvasOp, QaId, Role, UiAction};

use crate::pointer::{
    Pointer, SlingshotRelease, TouchRole, clamp_joystick_anchor, eval_pinch, eval_slingshot,
    joystick_zone, resolve_hold_pads, slingshot_power_u8,
};

use super::core;
use super::rail_drag;
use super::view::Hit;

/// What a pointer can land on this frame, in window logical px, topmost last.
#[derive(Resource, Default)]
pub struct HitList(pub Vec<(Rect, u8, Hit)>);

impl HitList {
    pub fn at(&self, p: Vec2) -> Option<(&Rect, &Hit)> {
        self.at_with_layer(p).map(|(r, _, h)| (r, h))
    }

    /// Something other than the open arena is under `p` (UI takes the pointer). The frame's
    /// [`InputGate`](crate::input::InputGate) and the early input path both ask this.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub fn blocks_world(&self, p: Vec2) -> bool {
        self.at(p).is_some_and(|(_, h)| !is_world_hit(h))
    }

    pub fn at_with_layer(&self, p: Vec2) -> Option<(&Rect, u8, &Hit)> {
        // Highest layer wins; within a layer, the later (deeper/painted later) entity.
        self.0
            .iter()
            .enumerate()
            .filter(|(_, (r, _, _))| r.contains(p))
            .max_by_key(|(i, (_, l, _))| (*l, *i))
            .map(|(_, (r, l, h))| (r, *l, h))
    }
}

/// The open arena (`canvas.hud.world`): the one hit that leaves the pointer to the world.
pub fn is_world_hit(h: &Hit) -> bool {
    matches!(h, Hit::Node(id) if id.as_str() == "canvas.hud.world")
}

/// Measured metadata of one `Overflow::scroll_y()` container, in logical window px.
#[derive(Clone, Copy, Debug)]
pub struct ScrollTarget {
    pub entity: Entity,
    pub key: &'static str,
    pub rect: Rect,
    pub layer: u8,
    pub max_scroll_y: f32,
    pub inv_scale_factor: f32,
}

/// Visible `Overflow::scroll_y()` containers this frame, in logical window px.
#[derive(Resource, Default)]
pub struct ScrollList(pub Vec<ScrollTarget>);

impl ScrollList {
    /// Topmost scrollable container (`max_scroll_y > 0.5`) at `p` on or above `min_layer`.
    pub fn at(&self, p: Vec2, min_layer: u8) -> Option<ScrollTarget> {
        self.0
            .iter()
            .enumerate()
            .filter(|(_, s)| s.max_scroll_y > 0.5 && s.layer >= min_layer && s.rect.contains(p))
            .max_by_key(|(i, s)| (s.layer, *i))
            .map(|(_, s)| *s)
    }

    /// Topmost scroll container (even if content fits without overflow) at `p` on or above `min_layer`.
    pub fn any_at(&self, p: Vec2, min_layer: u8) -> Option<ScrollTarget> {
        self.0
            .iter()
            .enumerate()
            .filter(|(_, s)| s.layer >= min_layer && s.rect.contains(p))
            .max_by_key(|(i, s)| (s.layer, *i))
            .map(|(_, s)| *s)
    }
}

/// Maps any horizontal logical coordinate `x` onto the nearest option of `slider`, clamping past
/// the left/right edges of the track cleanly to the min (`0%`) / max (`100%`) option (`MF-P1-1`,
/// `P2-2`).
pub fn slider_option_at_x(hits: &HitList, slider: &QaId, x: f32) -> Option<String> {
    let mut leftmost: Option<(f32, &str)> = None;
    let mut rightmost: Option<(f32, &str)> = None;
    let mut best: Option<(f32, &str)> = None;
    for (r, _, h) in &hits.0 {
        let Hit::Segment { slider: s, option } = h else {
            continue;
        };
        if s != slider {
            continue;
        }
        if leftmost.is_none_or(|(lx, _)| r.min.x < lx) {
            leftmost = Some((r.min.x, option.as_str()));
        }
        if rightmost.is_none_or(|(rx, _)| r.max.x > rx) {
            rightmost = Some((r.max.x, option.as_str()));
        }
        let cx = (r.min.x + r.max.x) * 0.5;
        let dist = (x - cx).abs();
        if best.is_none_or(|(bd, _)| dist < bd) {
            best = Some((dist, option.as_str()));
        }
    }
    if let Some((lx, opt)) = leftmost
        && x <= lx
    {
        return Some(opt.to_owned());
    }
    if let Some((rx, opt)) = rightmost
        && x >= rx
    {
        return Some(opt.to_owned());
    }
    best.map(|(_, opt)| opt.to_owned())
}

fn clamp_scroll_y(cur: f32, dy_window_logical: f32, window_sf: f32, target: ScrollTarget) -> f32 {
    let delta_ui = -dy_window_logical * window_sf * target.inv_scale_factor;
    (cur + delta_ui).clamp(0.0, target.max_scroll_y.max(0.0))
}

fn apply_scroll_delta(
    target: ScrollTarget,
    dy_window_logical: f32,
    window_sf: f32,
    scroll_q: &mut Query<&mut ScrollPosition>,
    c: &mut core::Core,
) {
    let cur = scroll_q
        .get(target.entity)
        .map(|sp| sp.0.y)
        .unwrap_or_else(|_| c.scroll_offsets.get(target.key).copied().unwrap_or(0.0));
    let next = clamp_scroll_y(cur, dy_window_logical, window_sf, target);
    if let Ok(mut sp) = scroll_q.get_mut(target.entity) {
        sp.0.y = next;
    }
    c.scroll_offsets.insert(target.key, next);
}

#[derive(Default)]
pub struct Press {
    hit: Option<Hit>,
    watch_room: Option<proto::RoomCode>,
    /// Semantic target/meaning of the pressed control when the press started; if it changes
    /// before release, the press is cancelled instead of acting on a different target or action.
    control_meaning: Option<String>,
    rect: Rect,
    start: Vec2,
    /// Canvas stroke so far, in canvas pixels.
    path: Vec<(i32, i32)>,
    shift: bool,
    /// Trial Lab live-paint strokes stream `CanvasOp::Paint` on press/drag so release does not re-emit.
    streamed_paint: bool,
    /// Last streamed canvas pixel during a live Trial Lab Shift+Drag stroke.
    last_painted: Option<(i32, i32)>,
    /// Active slider being scrubbed (`TouchPhase::Started` → `Moved` → `Ended` or mouse drag).
    slider: Option<QaId>,
    /// Last option emitted during the active slider scrub.
    last_slider_opt: Option<String>,
    /// Candidate vertical scroll container under `start` (`MF-P0-1`).
    scroll: Option<ScrollTarget>,
    /// Previous logical Y during vertical touch-drag scrolling.
    scroll_last_y: f32,
    /// True once vertical drag exceeded 8 px; suppresses accidental child clicks on release.
    scrolling: bool,
    /// True when `StrokeStart` was already emitted on press for a live-paint editor canvas.
    live_stroke: bool,
    /// Taken at press time so a cancelled press, drag or long press breaks a pair.
    first_tap: Option<Tap>,
    dragged: bool,
}

const RUNE_PAIR: Duration = Duration::from_millis(450);
/// Two taps this few drawn frames apart are a pair however long the frames took. A page sees a
/// press only when it draws, so on a slow machine a quick double-click can look slower than it was.
const RUNE_PAIR_FRAMES: u32 = 3;

/// When a tap was completed.
#[derive(Clone, Copy, Debug)]
struct Tap {
    at: Duration,
    frame: u32,
}

/// A selection can outlive the pointer gesture by minutes. Never use it
/// alone to authorize removal, or share a pair across mouse and touch.
#[derive(Default)]
struct RuneTaps {
    last: Option<(QaId, bool, Tap)>,
    /// Frames drawn so far.
    frame: u32,
}

impl RuneTaps {
    fn begin(&mut self, hit: Option<&Hit>, touch: bool) -> Option<Tap> {
        let (id, was_touch, tap) = self.last.take()?;
        (was_touch == touch && matches!(hit, Some(Hit::Node(target)) if *target == id))
            .then_some(tap)
    }

    fn completed(&mut self, id: &QaId, touch: bool, now: Duration, first: Option<Tap>) -> bool {
        let tap = Tap {
            at: now,
            frame: self.frame,
        };
        // Both taps of a pair can also end in this very frame, before the second one could begin.
        let same_frame = (self.last.as_ref())
            .filter(|(last, by_touch, t)| last == id && *by_touch == touch && t.frame == tap.frame)
            .map(|(_, _, t)| *t);
        let paired = first.or(same_frame).is_some_and(|t| {
            now.checked_sub(t.at).is_some_and(|age| age <= RUNE_PAIR)
                || tap.frame.wrapping_sub(t.frame) <= RUNE_PAIR_FRAMES
        });
        self.last = (!paired).then(|| (id.clone(), touch, tap));
        paired
    }

    fn dispatch(
        &mut self,
        c: &mut core::Core,
        action: UiAction,
        press: &Press,
        now: Duration,
        touch: Option<&mut super::tooltip::TooltipState>,
    ) {
        if let UiAction::Click(id) = &action {
            let card = id.as_str().starts_with("card.craft.rune.");
            if card || id.as_str().starts_with("slot.craft.rune.") {
                let snap = c.shell.snapshot_arc();
                let Some(n) = snap.nodes.get(id).filter(|n| n.enabled) else {
                    return;
                };
                if press.dragged {
                    return;
                }
                if n.label != "(empty)"
                    && !self.completed(id, touch.is_some(), now, press.first_tap)
                {
                    if let (Some(tooltip), Some(tip)) = (touch, n.tooltip.clone()) {
                        tooltip.inspect_rune(id.clone(), press.rect, tip);
                    } else {
                        c.inspect_on_release = Some(id.clone());
                        if card {
                            // Enter adds it now, as after Tab.
                            c.focus = Some(id.clone());
                        }
                    }
                    if card || n.selected {
                        c.act(UiAction::Hover(id.clone()));
                        if card {
                            c.act(UiAction::Inspect(Some(id.clone())));
                        }
                        return;
                    }
                } else if !card && n.label != "(empty)" && !n.selected {
                    // Both clicks fell into this frame: the first one would have selected it.
                    c.act(action.clone());
                }
            }
        }
        c.act(action);
    }
}

/// The Add button in the explanation of a card.
fn is_add(hit: Option<&Hit>) -> bool {
    matches!(hit, Some(Hit::Node(id)) if *id == ui::ids::BTN_CRAFT_ADD_RUNE.id())
}

/// Editor canvases whose brush/shape strokes paint continuously during pointer drag instead of
/// waiting until mouse/touch release.
fn is_live_paint_canvas(id: &QaId) -> bool {
    matches!(
        id.as_str(),
        "canvas.canvas.level" | "canvas.wardrobe.grid" | "canvas.anvil.grid"
    )
}

fn push_canvas_px(path: &mut Vec<(i32, i32)>, px: (i32, i32), live_stroke: bool) -> bool {
    if path.last() == Some(&px) {
        return false;
    }
    if path.len() < 4096 {
        path.push(px);
        true
    } else if live_stroke {
        if let Some(last) = path.last_mut() {
            *last = px;
        }
        true
    } else {
        false
    }
}

fn finish_dangling_live_stroke(c: &mut core::Core, press: &mut Press) {
    if press.live_stroke
        && let Some(Hit::Node(id)) = press.hit.take()
        && let Some(&(x, y)) = press.path.last()
    {
        c.act(UiAction::Canvas {
            id,
            op: CanvasOp::StrokeEnd { x, y },
        });
    }
    press.live_stroke = false;
    press.streamed_paint = false;
    press.last_painted = None;
    press.path.clear();
}

/// Duration (seconds) after entering an editor screen (`screen.world_canvas`,
/// `screen.pixel_wardrobe`) during which stray double-click bleed-through presses on the editor
/// canvas are ignored (QA-Edge-Recovery P2-1).
const EDITOR_CANVAS_GUARD_SECS: f64 = 0.25;

/// Guards editor canvases (`canvas.canvas.level`, `canvas.wardrobe.grid`) against double-click
/// bleed-through from the Title button that opened the editor.
#[derive(Default)]
pub(crate) struct EditorCanvasGuard {
    last_screen: Option<QaId>,
    block_until_secs: f64,
    frames_left: u8,
}

impl EditorCanvasGuard {
    fn is_editor_screen(screen: &QaId) -> bool {
        matches!(
            screen.as_str(),
            "screen.world_canvas" | "screen.pixel_wardrobe"
        )
    }

    fn is_editor_canvas(id: &QaId) -> bool {
        matches!(id.as_str(), "canvas.canvas.level" | "canvas.wardrobe.grid")
    }

    /// Advances per-frame state and arms the guard whenever entering an editor screen.
    /// Returns `true` if `active_screen` changed since the last observation.
    pub(crate) fn observe(&mut self, active_screen: &QaId, now_secs: f64) -> bool {
        if self.frames_left > 0 {
            self.frames_left -= 1;
        }
        if self.last_screen.as_ref() != Some(active_screen) {
            self.last_screen = Some(active_screen.clone());
            if Self::is_editor_screen(active_screen) {
                self.block_until_secs = now_secs + EDITOR_CANVAS_GUARD_SECS;
                self.frames_left = 2;
            } else {
                self.disarm();
            }
            return true;
        }
        false
    }

    /// Disarms the guard once the player intentionally interacts with any non-canvas editor widget.
    pub(crate) fn disarm(&mut self) {
        self.block_until_secs = 0.0;
        self.frames_left = 0;
    }

    /// Returns `true` if a pointer-down on `id` should be dropped as double-click bleed-through.
    pub(crate) fn blocks_canvas(&self, id: &QaId, now_secs: f64) -> bool {
        Self::is_editor_canvas(id) && (self.frames_left > 0 || now_secs < self.block_until_secs)
    }
}

/// The slot a dragged rune would land on, if the pointer is at the rail.
fn rail_target(c: &core::Core, snap: &ui::UiSnapshot, from: Option<&Hit>, p: Vec2) -> Option<QaId> {
    let Some(Hit::Node(from)) = from else {
        return None;
    };
    rail_drag::carries(snap, from)
        .then(|| rail_drag::landing(&c.bounds, snap, from, p))?
        .map(|l| l.to)
}

fn is_sandbox_screen(model: &ui::UiModel) -> bool {
    matches!(model.screen(), ui::model::Screen::Match { sandbox: true })
        || model.hud_facts().phase == Some(sim::TurnPhase::Sandbox)
}

/// Maps a logical viewport position to a canvas cell; for the live Trial Lab world canvas, uses
/// [`CameraRig::screen_to_cell`] so strokes land on the exact visible sim cell under any zoom/pan.
fn canvas_cell_at(
    id: &QaId,
    rect: &Rect,
    size: (i32, i32),
    p: Vec2,
    rig: Option<&crate::camera::CameraRig>,
    actors: Option<&crate::game::Actors>,
) -> Option<(i32, i32)> {
    if id.as_str() == "canvas.hud.world"
        && crate::play::match_running()
        && let (Some(rig), Some(actors)) = (rig, actors)
        && actors.size.0 > 0
        && actors.size.1 > 0
        && rig.ppc > 0.01
        && rig.view.x > 1.0
        && rig.view.y > 1.0
    {
        return rig.screen_to_cell(p, actors.size).map(|c| (c.x, c.y));
    }
    Some(canvas_px(rect, size, p))
}

/// Converts a Bevy `Touch::position()` into logical window coordinates matching `HitList` and
/// `CameraRig::view`.
///
/// On wasm32, `winit` computes touch coordinates from DOM `offsetX/Y` (CSS pixels) scaled by
/// `window.devicePixelRatio`, and `bevy_winit` divides by `Window::scale_factor()`. Whenever the
/// canvas CSS size disagrees with `Window::width()/height()` (e.g. headless Chromium mobile
/// emulation, browser zoom, or DPR capping), rescale into `Window` logical coordinates.
pub(super) fn touch_logical_pos(raw: Vec2, window: &Window) -> Vec2 {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(win) = web_sys::window() {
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

/// Pointer → canvas pixel.
fn canvas_px(rect: &Rect, size: (i32, i32), p: Vec2) -> (i32, i32) {
    let fx = ((p.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 0.9999);
    let fy = ((p.y - rect.min.y) / rect.height().max(1.0)).clamp(0.0, 0.9999);
    ((fx * size.0 as f32) as i32, (fy * size.1 as f32) as i32)
}

/// DOM `KeyboardEvent.code` name of a Bevy key code (they share names: `KeyQ`, `Digit1`, …).
pub fn code_name(k: KeyCode) -> Option<String> {
    let s = format!("{k:?}");
    let modifier = matches!(
        k,
        KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::SuperLeft
            | KeyCode::SuperRight
    );
    (!modifier && !s.contains('(')).then_some(s)
}

/// Whether a UI node participates in keyboard `Tab` / `Shift+Tab` focus traversal (P1-3).
pub fn is_focusable_node(n: &ui::UiNode) -> bool {
    n.enabled
        && matches!(
            n.role,
            Role::Button
                | Role::Toggle
                | Role::Tab
                | Role::Select
                | Role::Slider
                | Role::Card
                | Role::Slot
                | Role::Tool
                | Role::Swatch
        )
}

/// In the list of books a held key must not remove, add or copy one book after another. Walking
/// through the list and moving a book in it may repeat.
fn spent_in_books(key: KeyCode, focus: Option<&QaId>) -> bool {
    match key {
        KeyCode::Delete => true,
        KeyCode::Space => focus.is_some_and(|id| {
            let s = id.as_str();
            s.starts_with("btn.codex.") && !matches!(s, "btn.codex.up" | "btn.codex.down")
        }),
        _ => false,
    }
}

/// Where Tab goes from a text field. One that Tab cannot reach is only left.
fn tab_from_text(order: &[QaId], field: &QaId, back: bool) -> Option<QaId> {
    let reachable = order.contains(field);
    reachable
        .then(|| step_focus(order, Some(field), back))
        .flatten()
}

/// Deterministic visual reading-order list of focusable widgets in the active modal (or screen).
pub fn focusable_order(snap: &ui::UiSnapshot, bounds: &BTreeMap<QaId, ui::Rect>) -> Vec<QaId> {
    let filter_by_bounds = !bounds.is_empty();
    let mut items: Vec<(QaId, Option<ui::Rect>)> = snap
        .nodes
        .iter()
        .filter(|(id, n)| {
            // Tab also reaches the name and the search in the list of books. Other text fields are left out, so
            // that shortcuts never end up as text in them.
            is_focusable_node(n)
                || (n.enabled && matches!(id.as_str(), "input.codex.name" | "input.codex.find"))
        })
        .filter(|(id, _)| !filter_by_bounds || bounds.contains_key(*id))
        .map(|(id, _)| (id.clone(), bounds.get(id).copied()))
        .collect();
    if filter_by_bounds {
        let zero = ui::Rect {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        };
        items.sort_by(|(id_a, ra), (id_b, rb)| {
            let (ra, rb) = (ra.unwrap_or(zero), rb.unwrap_or(zero));
            (ra.y / 12, ra.x, id_a.as_str()).cmp(&(rb.y / 12, rb.x, id_b.as_str()))
        });
    }
    items.into_iter().map(|(id, _)| id).collect()
}

/// Advances keyboard focus forward (`Tab`) or backward (`Shift+Tab`) with wrap-around (P1-3).
pub fn step_focus(order: &[QaId], current: Option<&QaId>, backward: bool) -> Option<QaId> {
    if order.is_empty() {
        return None;
    }
    match current.and_then(|cur| order.iter().position(|id| id == cur)) {
        Some(i) => {
            let next = if backward {
                (i + order.len() - 1) % order.len()
            } else {
                (i + 1) % order.len()
            };
            Some(order[next].clone())
        }
        None => Some(if backward {
            order[order.len() - 1].clone()
        } else {
            order[0].clone()
        }),
    }
}

/// Steps a discrete `Role::Slider` or `Role::Select` option list by `delta` (`-1` or `+1`),
/// clamping when `wrap == false` and wrapping when `wrap == true`.
/// A list of actions has no current value: arrow keys only move through it, and Enter does the one
/// they have reached.
pub fn is_menu(id: &QaId) -> bool {
    *id == ui::ids::SELECT_CRAFT_MORE.id()
}

/// Whether a menu has the keyboard: it is in focus, or a touch has opened it. The sideways keys do
/// nothing then, and above all don't reach the rune that is selected behind it.
fn on_menu(focus: Option<&QaId>, open: Option<&QaId>) -> bool {
    focus.is_some_and(is_menu) || open.is_some_and(is_menu)
}

/// The next entry that works, from none to the first or the last one.
fn step_menu(options: &[(String, bool)], cursor: Option<usize>, delta: isize) -> Option<usize> {
    let n = options.len() as isize;
    let from = cursor.map_or(if delta > 0 { -1 } else { n }, |i| i as isize);
    (1..=n)
        .map(|k| (from + k * delta).rem_euclid(n) as usize)
        .find(|i| options[*i].1)
}

pub fn step_option(
    options: &[(String, bool)],
    current: Option<&str>,
    delta: isize,
    wrap: bool,
) -> Option<String> {
    let enabled: Vec<&str> = options
        .iter()
        .filter(|(_, en)| *en)
        .map(|(label, _)| label.as_str())
        .collect();
    if enabled.is_empty() {
        return None;
    }
    let cur = current.and_then(|v| enabled.iter().position(|&o| o == v));
    let next_idx = match cur {
        Some(i) => {
            let n = enabled.len() as isize;
            let raw = i as isize + delta;
            if wrap {
                raw.rem_euclid(n) as usize
            } else {
                raw.clamp(0, n - 1) as usize
            }
        }
        None => 0,
    };
    Some(enabled[next_idx].to_owned())
}

/// Triggers Web Share / full `{origin}/?room={CODE}` clipboard copy when `btn.lobby.copy_link`
/// produces a relay/local room link in real mode.
fn maybe_share_room_link(c: &core::Core) {
    if c.mode != crate::play::Mode::Real {
        return;
    }
    if let Some(code) = c
        .shell
        .clipboard
        .as_deref()
        .and_then(|s| s.strip_prefix("?room="))
        .filter(|s| !s.is_empty())
    {
        crate::shell::share_room_link(code);
    }
}

#[derive(Default)]
struct ModifierState {
    ctrl_left: bool,
    ctrl_right: bool,
    alt_left: bool,
    alt_right: bool,
    meta_left: bool,
    meta_right: bool,
    shift_left: bool,
    shift_right: bool,
}

impl ModifierState {
    fn sync(&mut self, keys: &ButtonInput<KeyCode>) {
        self.ctrl_left = keys.pressed(KeyCode::ControlLeft);
        self.ctrl_right = keys.pressed(KeyCode::ControlRight);
        self.alt_left = keys.pressed(KeyCode::AltLeft);
        self.alt_right = keys.pressed(KeyCode::AltRight);
        self.meta_left = keys.pressed(KeyCode::SuperLeft);
        self.meta_right = keys.pressed(KeyCode::SuperRight);
        self.shift_left = keys.pressed(KeyCode::ShiftLeft);
        self.shift_right = keys.pressed(KeyCode::ShiftRight);
    }

    fn observe(&mut self, key_code: KeyCode, state: ButtonState) {
        let down = state == ButtonState::Pressed;
        match key_code {
            KeyCode::ControlLeft => self.ctrl_left = down,
            KeyCode::ControlRight => self.ctrl_right = down,
            KeyCode::AltLeft => self.alt_left = down,
            KeyCode::AltRight => self.alt_right = down,
            KeyCode::SuperLeft => self.meta_left = down,
            KeyCode::SuperRight => self.meta_right = down,
            KeyCode::ShiftLeft => self.shift_left = down,
            KeyCode::ShiftRight => self.shift_right = down,
            _ => {}
        }
    }

    fn any(&self) -> bool {
        self.ctrl_left
            || self.ctrl_right
            || self.alt_left
            || self.alt_right
            || self.meta_left
            || self.meta_right
            || self.shift_left
            || self.shift_right
    }
}

/// Per-frame local state for [`pointer_and_keys`] (bundled to stay well under Bevy's 16-param limit).
#[derive(Default)]
pub struct InputLocals {
    press: Press,
    rune_taps: RuneTaps,
    mouse_hold: Option<QaId>,
    touch_presses: BTreeMap<u64, Press>,
    hovered: Option<QaId>,
    editor_guard: EditorCanvasGuard,
    map_wheel: f32,
    mods: ModifierState,
    rail_paging: rail_drag::Paging,
}

/// Optional world/time/scroll context bundled for [`pointer_and_keys`] to stay well under Bevy's
/// 16-parameter system limit while preserving headless unit-test compatibility.
#[derive(bevy::ecs::system::SystemParam)]
pub struct WorldInputContext<'w, 's> {
    time: Option<Res<'w, Time<Real>>>,
    rig: Option<Res<'w, crate::camera::CameraRig>>,
    actors: Option<Res<'w, crate::game::Actors>>,
    scrolls: Option<Res<'w, ScrollList>>,
    scroll_q: Query<'w, 's, &'static mut ScrollPosition>,
}

#[allow(clippy::too_many_arguments)]
pub fn pointer_and_keys(
    window: Single<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<MouseWheel>,
    touches: Res<Touches>,
    keys: Res<ButtonInput<KeyCode>>,
    mut kb: MessageReader<KeyboardInput>,
    mut clicks: MessageReader<MouseButtonInput>,
    hits: Res<HitList>,
    world_ctx: WorldInputContext,
    mut pointer: ResMut<Pointer>,
    mut tooltip: ResMut<super::tooltip::TooltipState>,
    mut gate: ResMut<crate::input::InputGate>,
    mut paint: Option<ResMut<crate::paint::PaintState>>,
    mut locals: Local<InputLocals>,
    // Actions reach the local match in `crate::play`'s thread-local.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let WorldInputContext {
        time,
        rig,
        actors,
        scrolls,
        mut scroll_q,
    } = world_ctx;
    let InputLocals {
        press,
        rune_taps,
        mouse_hold,
        touch_presses,
        hovered,
        editor_guard,
        map_wheel,
        mods,
        rail_paging,
    } = &mut *locals;
    pointer.begin_frame();
    gate.feedback_captured = false;
    rune_taps.frame = rune_taps.frame.wrapping_add(1);
    // `mouse` shows one press a frame, even when a whole double-click fell into it.
    let presses = (clicks.read())
        .filter(|e| e.button == MouseButton::Left && e.state.is_pressed())
        .count();
    #[cfg(target_arch = "wasm32")]
    if crate::feedback::active() {
        kb.clear();
        wheel.clear();
        *locals = InputLocals::default();
        *pointer = Pointer::default();
        gate.feedback_captured = true;
        gate.keys_captured = true;
        gate.pointer_captured = true;
        gate.world_blocked = true;
        return;
    }
    pointer.sync_mouse(window.cursor_position(), &mouse);
    let now_secs = time.as_deref().map_or(0.0, Time::elapsed_secs_f64);
    let rig_ref = rig.as_deref();
    let actors_ref = actors.as_deref();

    let has_touch_events = touches.any_just_pressed()
        || touches.any_just_released()
        || touches.any_just_canceled()
        || touches.iter().next().is_some();
    if has_touch_events {
        pointer.note_touch_activity();
    }

    let cursor = pointer.mouse.pos;
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let meta = keys.pressed(KeyCode::SuperLeft) || keys.pressed(KeyCode::SuperRight);
    let mod_cmd = ctrl || meta;
    let under = cursor.and_then(|c| hits.at(c).map(|(r, h)| (*r, h.clone())));
    let kb_bar_open = crate::shell::kb_bar_active();

    core::with(|c| {
        // An input frame can arrive before the next simulation tick after a web dialog closes.
        #[cfg(target_arch = "wasm32")]
        if c.shell.model.feedback_active() {
            c.shell.model.set_feedback_active(false);
        }
        let snap = c.shell.snapshot_arc();
        let tap_time = if c.manual_clock {
            Duration::from_millis(c.manual_elapsed_ms)
        } else {
            time.as_deref().map_or(Duration::ZERO, Time::elapsed)
        };
        if editor_guard.observe(&snap.active_screen, now_secs) {
            // Drop any in-flight press that started before entering the new screen so it can
            // never bleed onto an editor canvas (QA-Edge-Recovery P2-1).
            *press = Press::default();
            rune_taps.last = None;
            touch_presses.clear();
        }
        let modal = !snap.open_modals.is_empty();
        let in_match = snap.active_screen.as_str() == "screen.match_hud";
        let lab = snap.active_screen.as_str() == "screen.title" && c.hub.active && c.hub.lab_loaded;
        let in_sandbox = in_match && !modal && is_sandbox_screen(&c.shell.model);
        let viewport = Vec2::new(window.width(), window.height());
        let joystick_enabled = snap.layout == ui::LayoutMode::CompactTouch
            && !modal
            && (lab
                || (in_match
                    && c.shell.model.touch_controls() == ui::TouchControlMode::Joystick
                    && c.shell.model.can_move()));
        let joy_zone = joystick_zone(viewport, c.safe_area);
        let can_slingshot = !modal
            && in_match
            && c.shell.model.my_turn()
            && matches!(
                c.shell.model.hud_facts().phase,
                Some(sim::TurnPhase::Action | sim::TurnPhase::Sandbox)
            );
        let role_of = |id: &QaId| snap.nodes.get(id).map(|n| n.role);

        // Visible enabled `Role::Hold` pads for touch hold ownership and slide-to-steer.
        let hold_pads: Vec<(Rect, QaId)> = hits
            .0
            .iter()
            .filter_map(|(r, _, h)| match h {
                Hit::Node(id)
                    if snap
                        .nodes
                        .get(id)
                        .is_some_and(|n| n.role == Role::Hold && n.enabled) =>
                {
                    Some((*r, id.clone()))
                }
                _ => None,
            })
            .collect();

        let prev_held = pointer.held_pad_ids();
        if (!in_match && !lab) || modal {
            pointer.release_all_holds();
            pointer.abort_slingshot();
            pointer.release_joystick();
            if let Some(id) = mouse_hold.take() {
                c.act(UiAction::Hold { id, down: false });
            }
        } else if !joystick_enabled {
            pointer.release_joystick();
        }

        let sf = window.scale_factor();
        // --- Multi-touch (independent per-finger roles: HoldPad, Slingshot, PinchPan, UiWidget).
        if has_touch_events || !pointer.touches.is_empty() {
            // 1. Newly pressed fingers.
            for t in touches.iter_just_pressed() {
                let tid = t.id();
                let pos = touch_logical_pos(t.position(), &window);
                let hit_under_layered = hits.at_with_layer(pos).map(|(r, l, h)| (*r, l, h.clone()));
                // Add stands in the strip, which has to stay until the finger is up again.
                if !is_add(hit_under_layered.as_ref().map(|(_, _, h)| h)) {
                    tooltip.begin_touch(tid);
                    c.act(UiAction::Inspect(None));
                }
                let hit_under = hit_under_layered.as_ref().map(|(r, _, h)| (*r, h.clone()));
                let first_tap = rune_taps.begin(hit_under.as_ref().map(|(_, h)| h), true);
                if let Some((_, Hit::Node(id))) = &hit_under
                    && snap
                        .nodes
                        .get(id)
                        .is_some_and(|n| n.role == Role::Hold && n.enabled)
                {
                    pointer.touches.insert(
                        tid,
                        TouchRole::HoldPad {
                            active: vec![id.clone()],
                        },
                    );
                    continue;
                }
                // While a Live Trial player is down on a phone, the player cards and the Feedback
                // pill let taps through to the arena: they cover spots it may want to drop in on.
                let pick_through = in_match && c.shell.model.touch_pick_through();
                let arena_hit = |id: &QaId| {
                    id.as_str() == "canvas.hud.world"
                        || (pick_through
                            && (id.as_str().starts_with("hud.artificer.")
                                || *id == ui::ids::BTN_FEEDBACK_OPEN.id()))
                };
                if !modal
                    && ((lab && hit_under.is_none())
                        || (in_match
                            && matches!(&hit_under, Some((_, Hit::Node(id))) if arena_hit(id))))
                {
                    // Floating left-thumb virtual joystick captures touches landing in the left
                    // thumb zone without interfering with right-side slingshot or pinch-zoom.
                    if joystick_enabled && !pointer.has_joystick_finger() && joy_zone.contains(pos)
                    {
                        let anchor = clamp_joystick_anchor(pos, viewport, c.safe_area);
                        pointer.touches.insert(
                            tid,
                            TouchRole::Joystick {
                                anchor,
                                current: pos,
                            },
                        );
                        continue;
                    }
                    match pointer.arena_finger_count() {
                        0 => {
                            let role = if can_slingshot {
                                TouchRole::Slingshot {
                                    anchor: pos,
                                    current: pos,
                                }
                            } else {
                                TouchRole::PinchPan { last: pos }
                            };
                            pointer.touches.insert(tid, role);
                        }
                        1 => {
                            // Second arena finger aborts any slingshot without casting → PinchPan.
                            pointer.promote_slingshot_to_pinch();
                            pointer
                                .touches
                                .insert(tid, TouchRole::PinchPan { last: pos });
                        }
                        _ => {
                            pointer.touches.insert(tid, TouchRole::Cancelled);
                        }
                    }
                    continue;
                }
                // Regular UI widget touch.
                if let Some((_, Hit::Node(id))) = &hit_under {
                    if editor_guard.blocks_canvas(id, now_secs) {
                        pointer.touches.insert(tid, TouchRole::Cancelled);
                        continue;
                    }
                    if role_of(id) != Some(Role::Canvas) {
                        editor_guard.disarm();
                    }
                }
                if matches!(
                    &hit_under,
                    Some((_, Hit::Node(id))) if id.as_str() == "btn.hud.touch.cancel_cast"
                ) {
                    pointer.abort_slingshot();
                }
                let min_layer = hit_under_layered
                    .as_ref()
                    .map_or(if modal { 2 } else { 1 }, |(_, l, _)| *l);
                let slider_id = match hit_under.as_ref().map(|(_, h)| h) {
                    Some(Hit::Segment { slider, .. }) => Some(slider.clone()),
                    Some(Hit::Node(id)) if role_of(id) == Some(Role::Slider) => Some(id.clone()),
                    _ => None,
                };
                let is_canvas = matches!(
                    hit_under.as_ref().map(|(_, h)| h),
                    Some(Hit::Node(id)) if role_of(id) == Some(Role::Canvas)
                );
                let scroll_target = if slider_id.is_none() && !is_canvas {
                    scrolls.as_deref().and_then(|s| s.at(pos, min_layer))
                } else {
                    None
                };
                let in_dropdown_scroll = scrolls
                    .as_deref()
                    .and_then(|s| s.any_at(pos, min_layer))
                    .is_some_and(|s| s.key == "dropdown");
                let mut tp = Press {
                    first_tap,
                    watch_room: watch_press(c, hit_under.as_ref().map(|(_, h)| h)),
                    control_meaning: pressed_control_meaning(
                        &snap,
                        hit_under.as_ref().map(|(_, h)| h),
                    ),
                    dragged: false,
                    hit: hit_under.as_ref().map(|u| u.1.clone()),
                    rect: hit_under.as_ref().map_or(Rect::default(), |u| u.0),
                    start: pos,
                    path: Vec::new(),
                    shift,
                    streamed_paint: false,
                    last_painted: None,
                    slider: slider_id.clone(),
                    last_slider_opt: None,
                    scroll: scroll_target,
                    scroll_last_y: pos.y,
                    scrolling: false,
                    live_stroke: false,
                };
                if let Some(sid) = &slider_id
                    && let Some(opt) = slider_option_at_x(&hits, sid, pos.x)
                {
                    tp.last_slider_opt = Some(opt.clone());
                    if snap.nodes.get(sid).and_then(|n| n.value.as_deref()) != Some(opt.as_str()) {
                        c.act(UiAction::Select {
                            id: sid.clone(),
                            option: opt,
                        });
                    }
                }
                if let Some(Hit::Node(id)) = &tp.hit
                    && role_of(id) == Some(Role::Canvas)
                {
                    let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                    let px = canvas_px(&tp.rect, size, pos);
                    tp.path.push(px);
                    if is_live_paint_canvas(id) && snap.nodes.get(id).is_some_and(|n| n.enabled) {
                        tp.live_stroke = true;
                        c.act(UiAction::Canvas {
                            id: id.clone(),
                            op: CanvasOp::StrokeStart { x: px.0, y: px.1 },
                        });
                    }
                }
                let keep_open = matches!(&tp.hit, Some(Hit::Option { .. } | Hit::ArenaPage { .. }))
                    || in_dropdown_scroll
                    || matches!((&tp.hit, &c.open_select), (Some(Hit::Node(a)), Some(b)) if a == b);
                if !keep_open {
                    c.close_dropdown();
                }
                let tapped_text_input =
                    matches!(&tp.hit, Some(Hit::Node(id)) if role_of(id) == Some(Role::TextInput));
                if !tapped_text_input
                    && !matches!((&tp.hit, &c.focus), (Some(Hit::Node(a)), Some(b)) if a == b)
                {
                    c.focus = None;
                    c.select_all = false;
                }
                c.synced = false;
                touch_presses.insert(tid, tp);
                pointer.touches.insert(tid, TouchRole::UiWidget);
            }

            // 2. Held / moving fingers.
            let mut pinch_samples: Vec<(u64, Vec2, Vec2)> = Vec::new();
            for t in touches.iter() {
                let tid = t.id();
                let pos = touch_logical_pos(t.position(), &window);
                let may_walk = lab && joystick_enabled && !pointer.has_joystick_finger();
                let Some(role) = pointer.touches.get_mut(&tid) else {
                    continue;
                };
                if *role == TouchRole::UiWidget
                    && may_walk
                    && let Some(press) = touch_presses.get(&tid)
                    && walks_from_sign(press, pos, joy_zone)
                {
                    *role = TouchRole::Joystick {
                        anchor: clamp_joystick_anchor(press.start, viewport, c.safe_area),
                        current: pos,
                    };
                    touch_presses.remove(&tid);
                    continue;
                }
                match role {
                    TouchRole::HoldPad { active } => {
                        *active = resolve_hold_pads(pos, &hold_pads);
                    }
                    TouchRole::Joystick { current, .. } => {
                        if !joystick_enabled {
                            *role = TouchRole::Cancelled;
                        } else {
                            *current = pos;
                        }
                    }
                    TouchRole::Slingshot { current, .. } => {
                        if !can_slingshot {
                            *role = TouchRole::Cancelled;
                        } else {
                            *current = pos;
                        }
                    }
                    TouchRole::PinchPan { last } => {
                        pinch_samples.push((tid, *last, pos));
                        *last = pos;
                    }
                    TouchRole::UiWidget => {
                        if let Some(tp) = touch_presses.get_mut(&tid) {
                            tp.dragged |= pos.distance(tp.start) > 8.0;
                            if let Some(sid) = tp.slider.clone() {
                                if let Some(opt) = slider_option_at_x(&hits, &sid, pos.x)
                                    && tp.last_slider_opt.as_deref() != Some(opt.as_str())
                                {
                                    tp.last_slider_opt = Some(opt.clone());
                                    c.act(UiAction::Select {
                                        id: sid,
                                        option: opt,
                                    });
                                }
                            } else if let Some(st) = tp.scroll {
                                let carried = matches!(&tp.hit, Some(Hit::Node(id))
                                    if id.as_str().starts_with("slot.craft.rune.") && rail_drag::carries(&snap, id));
                                if !tp.scrolling {
                                    let d = pos - tp.start;
                                    if carried && d.x.abs() > 8.0 && d.x.abs() > d.y.abs() {
                                        tp.scroll = None;
                                        continue;
                                    }
                                    if d.y.abs() > 8.0 && d.y.abs() >= d.x.abs() {
                                        tp.scrolling = true;
                                        apply_scroll_delta(
                                            st,
                                            pos.y - tp.scroll_last_y,
                                            sf,
                                            &mut scroll_q,
                                            c,
                                        );
                                        tp.scroll_last_y = pos.y;
                                    }
                                } else {
                                    let dy = pos.y - tp.scroll_last_y;
                                    if dy.abs() > 0.01 {
                                        apply_scroll_delta(st, dy, sf, &mut scroll_q, c);
                                        tp.scroll_last_y = pos.y;
                                    }
                                }
                            } else if let Some(Hit::Node(id)) = &tp.hit
                                && role_of(id) == Some(Role::Canvas)
                            {
                                let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                                let px = canvas_px(&tp.rect, size, pos);
                                if push_canvas_px(&mut tp.path, px, tp.live_stroke)
                                    && tp.live_stroke
                                {
                                    c.act(UiAction::Canvas {
                                        id: id.clone(),
                                        op: CanvasOp::StrokeMove { x: px.0, y: px.1 },
                                    });
                                }
                            }
                        }
                    }
                    TouchRole::Cancelled => {}
                }
            }
            if pinch_samples.len() >= 2 {
                pinch_samples.sort_by_key(|(id, _, _)| *id);
                let (_, pa, ca) = pinch_samples[0];
                let (_, pb, cb) = pinch_samples[1];
                pointer.pinch = eval_pinch(pa, pb, ca, cb);
            } else if c.shell.model.watching()
                && let [(_, last, pos)] = pinch_samples.as_slice()
                && last != pos
            {
                pointer.pinch = crate::pointer::PinchDelta {
                    zoom_ratio: 1.,
                    pan_px: *pos - *last,
                    active: true,
                };
            }

            // 3. Canceled fingers (abort cleanly, zero click / zero cast).
            for t in touches.iter_just_canceled() {
                let tid = t.id();
                pointer.touches.remove(&tid);
                if let Some(mut tp) = touch_presses.remove(&tid) {
                    finish_dangling_live_stroke(c, &mut tp);
                }
                tooltip.take_suppressed_touch(tid);
            }

            // 4. Released fingers.
            for t in touches.iter_just_released() {
                let tid = t.id();
                let pos = touch_logical_pos(t.position(), &window);
                let role = pointer.touches.remove(&tid);
                let tp = touch_presses.remove(&tid);
                // A long press explains instead of pressing. Whoever then drags the rune away means the
                // drag: hold, then move, is how a phone carries things.
                let carried = tp.as_ref().is_some_and(|p| {
                    p.dragged
                        && matches!(&p.hit, Some(Hit::Node(id)) if rail_drag::carries(&snap, id))
                });
                let long_press_consumed = tooltip.take_suppressed_touch(tid) && !carried;
                if let Some(role) = &role {
                    pointer.note_lift(role, pos);
                }
                match role {
                    Some(TouchRole::Slingshot { anchor, .. }) => {
                        let st = eval_slingshot(anchor, pos);
                        if !st.in_deadzone
                            && can_slingshot
                            && let (Some(aim_dir), Some(pf)) = (st.aim_dir, st.power_frac)
                        {
                            pointer.slingshot_release = Some(SlingshotRelease {
                                aim_dir,
                                power: slingshot_power_u8(pf),
                            });
                        } else if st.in_deadzone && pointer.arena_finger_count() == 0 {
                            // A still tap that casts nothing: the Live Trial respawn pick
                            // (`respawn_pick.rs` ignores it outside the pick window).
                            pointer.arena_tap = Some(pos);
                        }
                    }
                    Some(TouchRole::PinchPan { .. })
                        if pointer.arena_finger_count() == 0
                            && pos.distance(touch_logical_pos(t.start_position(), &window))
                                < crate::pointer::SLINGSHOT_DEADZONE_PX =>
                    {
                        // A still tap on the open arena: the Live Trial respawn pick.
                        pointer.arena_tap = Some(pos);
                    }
                    Some(TouchRole::UiWidget) if !long_press_consumed => {
                        if let Some(mut p) = tp {
                            if let Some(sid) = p.slider.take() {
                                if let Some(opt) = slider_option_at_x(&hits, &sid, pos.x)
                                    && p.last_slider_opt.as_deref() != Some(opt.as_str())
                                {
                                    c.act(UiAction::Select {
                                        id: sid,
                                        option: opt,
                                    });
                                }
                            } else if !p.scrolling
                                || (matches!(&p.hit, Some(Hit::Node(id)) if id.as_str().starts_with("card.craft.rune."))
                                    && matches!(hits.at(pos), Some((_, Hit::Node(id))) if id.as_str().starts_with("slot.craft.rune.")))
                            {
                                if p.live_stroke
                                    && let Some(Hit::Node(ref id)) = p.hit
                                {
                                    let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                                    let px = canvas_px(&p.rect, size, pos);
                                    push_canvas_px(&mut p.path, px, true);
                                }
                                let mut release = hits.at(pos).map(|(_, h)| h.clone());
                                if p.dragged
                                    && let Some(to) = rail_target(c, &snap, p.hit.as_ref(), pos)
                                {
                                    release = Some(Hit::Node(to));
                                }
                                // Mobile touch-release slop (10 px) for buttons/toggles/tabs so
                                // slight thumb drift near an edge (e.g. bottom-right `Pass`) never
                                // drops a tap.
                                if let Some(Hit::Node(ref id)) = p.hit
                                    && release != p.hit
                                    && matches!(
                                        role_of(id),
                                        Some(Role::Button | Role::Toggle | Role::Tab)
                                    )
                                    && p.rect.inflate(10.0).contains(pos)
                                {
                                    release = Some(Hit::Node(id.clone()));
                                }
                                // A swipe over the pictures only browses. In particular,
                                // releasing over the next map must not change the room.
                                if let Some(grid) = c.arena_grid
                                    && matches!(&p.hit, Some(Hit::Option { select, .. }) if *select == ui::ids::SELECT_LOBBY_MAP.id())
                                    && pos.distance(p.start) > 14.
                                {
                                    let delta = pos - p.start;
                                    if delta.x.abs() >= 42. && delta.x.abs() > delta.y.abs() {
                                        c.open_select_idx = Some(grid.next_page(delta.x < 0.));
                                        c.cue(core::CUE_PAGE);
                                        c.synced = false;
                                    }
                                    continue;
                                }
                                let moved = pos.distance(p.start) > 8.0;
                                p.dragged |= moved;
                                if matches!(
                                    (&p.hit, &release),
                                    (Some(Hit::Node(a)), Some(Hit::Node(b)))
                                        if a == b && a.as_str().starts_with("hud.roster.")
                                ) {
                                    pointer.refollow_camera = true;
                                }
                                if let Some(action) =
                                    release_action(c, p.hit.take(), release, moved, &p, &snap)
                                {
                                    let is_copy = matches!(
                                        &action,
                                        UiAction::Click(id) if id.as_str() == "btn.lobby.copy_link"
                                    );
                                    rune_taps.dispatch(c, action, &p, tap_time, Some(&mut tooltip));
                                    if is_copy {
                                        maybe_share_room_link(c);
                                    }
                                    let post_screen = c.shell.snapshot_arc().active_screen.clone();
                                    if editor_guard.observe(&post_screen, now_secs) {
                                        *press = Press::default();
                                        touch_presses.clear();
                                    }
                                }
                            } else {
                                finish_dangling_live_stroke(c, &mut p);
                            }
                            p.live_stroke = false;
                            p.path.clear();
                        }
                    }
                    Some(TouchRole::UiWidget) => {
                        if let Some(mut p) = tp {
                            finish_dangling_live_stroke(c, &mut p);
                        }
                    }
                    _ => {}
                }
            }
        }

        // Reconcile `Role::Hold` transitions (set-diff handles multi-finger, slide-to-steer,
        // off-turn disable, modal open, and cancel cleanly).
        let next_held = pointer.held_pad_ids();
        for id in prev_held.difference(&next_held) {
            c.act(UiAction::Hold {
                id: id.clone(),
                down: false,
            });
        }
        for id in next_held.difference(&prev_held) {
            c.act(UiAction::Hold {
                id: id.clone(),
                down: true,
            });
        }
        pointer.refresh_joystick();
        pointer.refresh_slingshot();
        c.joystick_state = pointer.joystick;

        // --- Desktop Mouse (routed through `Pointer::mouse`; suppressed during touch activity).
        let mut released_sandbox_paint = false;
        if !pointer.touch_active() {
            // Hover (model-visible).
            let now = match &under {
                Some((_, Hit::Node(id))) => Some(id.clone()),
                _ => None,
            };
            if now != *hovered {
                if let Some(id) = &now {
                    c.act(UiAction::Hover(id.clone()));
                    c.cue(core::CUE_HOVER);
                }
                *hovered = now;
            }

            // Right-click / auxiliary mouse buttons: capture during keybind capture, right-click
            // unbind on a Controls bind slot, or mouse-rebound HUD actions during a match.
            let mut left_captured = false;
            if let Some((cap_action, cap_slot)) = c.shell.model.capturing() {
                for btn in [
                    MouseButton::Right,
                    MouseButton::Middle,
                    MouseButton::Back,
                    MouseButton::Forward,
                ] {
                    if mouse.just_pressed(btn)
                        && let Some(inp) = crate::input::mouse_to_input(btn)
                    {
                        c.act(UiAction::CaptureInput(inp));
                        break;
                    }
                }
                if c.shell.model.capturing().is_some() && pointer.mouse.left_just_pressed {
                    let same_slot = matches!(
                        &under,
                        Some((_, Hit::Node(id)))
                            if ui::keys::parse_bind_qa_id(id.as_str())
                                == Some((cap_action, cap_slot))
                    );
                    let neutral = matches!(&under, None | Some((_, Hit::Scrim)));
                    if same_slot || neutral {
                        c.act(UiAction::CaptureInput("mouse:0".into()));
                        press.hit = None;
                        left_captured = true;
                    }
                }
            } else {
                if mouse.just_pressed(MouseButton::Right)
                    && let Some((_, Hit::Node(id))) = &under
                    && let Some((action, slot)) = ui::keys::parse_bind_qa_id(id.as_str())
                {
                    c.act(UiAction::Unbind { action, slot });
                } else if in_match && !modal {
                    for (btn, idx) in [
                        (MouseButton::Middle, 1u8),
                        (MouseButton::Right, 2u8),
                        (MouseButton::Back, 3u8),
                        (MouseButton::Forward, 4u8),
                    ] {
                        if mouse.just_pressed(btn)
                            && let Some(hud_id) = c.shell.model.hud_mouse(idx)
                        {
                            c.act(UiAction::Click(hud_id));
                        }
                    }
                }
            }

            // Zoom around the pointed cell only when the board owns the
            // pointer. A menu or an unfinished stroke takes precedence.
            let map_anchor = match (&under, cursor) {
                (Some((rect, Hit::Node(id))), Some(point))
                    if id.as_str() == "canvas.canvas.level"
                        && !modal
                        && c.open_select.is_none()
                        && !mod_cmd
                        && !press.live_stroke =>
                {
                    c.canvas_sizes
                        .get(id)
                        .map(|&size| canvas_px(rect, size, point))
                }
                _ => None,
            };
            let rail = !modal
                && c.open_select.is_none()
                && snap.nodes.contains_key(&ui::ids::BTN_CRAFT_RAIL_NEXT.id())
                && matches!(&under,Some((_,Hit::Node(id))) if id.as_str().starts_with("slot.craft.rune.") || id.as_str().starts_with("btn.craft.rail_"));
            // With a rune in hand the wheel turns the rail one group at a time, wherever it is.
            let carrying = pointer.mouse.left_pressed && press.dragged && c.rail_drag.is_some();
            let rail = rail || carrying;
            if map_anchor.is_none() && !rail && c.arena_grid.is_none() {
                *map_wheel = 0.;
            }
            for ev in wheel.read() {
                rune_taps.last = None;
                press.first_tap = None;
                if rail || c.arena_grid.is_some() {
                    *map_wheel += match ev.unit {
                        MouseScrollUnit::Line => ev.y - ev.x,
                        MouseScrollUnit::Pixel => (ev.y - ev.x) / 80.,
                    };
                    if map_wheel.abs() >= 1. {
                        if let Some(grid) = c.arena_grid {
                            c.open_select_idx = Some(grid.next_page(*map_wheel < 0.));
                            c.synced = false;
                            *map_wheel = 0.;
                            continue;
                        }
                        if carrying {
                            c.shell
                                .model
                                .scroll_rail(if *map_wheel > 0. { -1 } else { 1 });
                            c.synced = false;
                            *map_wheel = 0.;
                            continue;
                        }
                        let id = if *map_wheel > 0. {
                            ui::ids::BTN_CRAFT_RAIL_PREV
                        } else {
                            ui::ids::BTN_CRAFT_RAIL_NEXT
                        };
                        c.act(UiAction::Click(id.id()));
                        *map_wheel = 0.;
                    }
                    continue;
                }
                if let Some((x, y)) = map_anchor {
                    let amount = match ev.unit {
                        MouseScrollUnit::Line => ev.y,
                        MouseScrollUnit::Pixel => ev.y / 80.,
                    };
                    if map_wheel.signum() != amount.signum() {
                        *map_wheel = 0.;
                    }
                    *map_wheel += amount;
                    if map_wheel.abs() >= 1. {
                        c.shell.model.zoom_canvas_at(x, y, *map_wheel > 0.);
                        *map_wheel = 0.;
                    }
                    continue;
                }
                if let Some(p) = cursor {
                    let min_layer = hits
                        .at_with_layer(p)
                        .map_or(if modal { 2 } else { 1 }, |(_, l, _)| l);
                    if let Some(st) = scrolls.as_deref().and_then(|s| s.at(p, min_layer)) {
                        let dy = match ev.unit {
                            MouseScrollUnit::Line => ev.y * 36.0,
                            MouseScrollUnit::Pixel => ev.y,
                        };
                        apply_scroll_delta(st, dy, sf, &mut scroll_q, c);
                    }
                }
            }

            if !left_captured
                && pointer.mouse.left_just_pressed
                && let Some(p) = cursor
            {
                finish_dangling_live_stroke(c, press);
                let blocked_canvas = matches!(
                    &under,
                    Some((_, Hit::Node(id))) if editor_guard.blocks_canvas(id, now_secs)
                );
                if blocked_canvas {
                    *press = Press::default();
                } else {
                    if let Some((_, Hit::Node(id))) = &under
                        && role_of(id) != Some(Role::Canvas)
                    {
                        editor_guard.disarm();
                    }
                    let slider_id = match under.as_ref().map(|(_, h)| h) {
                        Some(Hit::Segment { slider, .. }) => Some(slider.clone()),
                        Some(Hit::Node(id)) if role_of(id) == Some(Role::Slider) => {
                            Some(id.clone())
                        }
                        _ => None,
                    };
                    if !is_add(under.as_ref().map(|(_, h)| h)) {
                        c.act(UiAction::Inspect(None));
                    }
                    *press = Press {
                        watch_room: watch_press(c, under.as_ref().map(|(_, h)| h)),
                        control_meaning: pressed_control_meaning(
                            &snap,
                            under.as_ref().map(|(_, h)| h),
                        ),
                        first_tap: rune_taps.begin(under.as_ref().map(|(_, h)| h), false),
                        dragged: false,
                        hit: under.as_ref().map(|u| u.1.clone()),
                        rect: under.as_ref().map_or(Rect::default(), |u| u.0),
                        start: p,
                        path: Vec::new(),
                        shift,
                        streamed_paint: false,
                        last_painted: None,
                        slider: slider_id.clone(),
                        last_slider_opt: None,
                        scroll: None,
                        scroll_last_y: p.y,
                        scrolling: false,
                        live_stroke: false,
                    };
                    if let Some(sid) = &slider_id
                        && let Some(opt) = slider_option_at_x(&hits, sid, p.x)
                    {
                        press.last_slider_opt = Some(opt.clone());
                        if snap.nodes.get(sid).and_then(|n| n.value.as_deref())
                            != Some(opt.as_str())
                        {
                            c.act(UiAction::Select {
                                id: sid.clone(),
                                option: opt,
                            });
                        }
                    }
                }
                if let Some(Hit::Node(id)) = &press.hit
                    && snap
                        .nodes
                        .get(id)
                        .is_some_and(|n| n.role == Role::Hold && n.enabled)
                {
                    if let Some(prev) = mouse_hold.replace(id.clone())
                        && prev != *id
                    {
                        c.act(UiAction::Hold {
                            id: prev,
                            down: false,
                        });
                    }
                    c.act(UiAction::Hold {
                        id: id.clone(),
                        down: true,
                    });
                }
                if let Some(Hit::Node(id)) = press.hit.clone()
                    && role_of(&id) == Some(Role::Canvas)
                {
                    let size = c.canvas_sizes.get(&id).copied().unwrap_or((1, 1));
                    if let Some(px) = canvas_cell_at(&id, &press.rect, size, p, rig_ref, actors_ref)
                    {
                        press.path.push(px);
                        if id.as_str() == "canvas.hud.world"
                            && in_sandbox
                            && press.shift
                            && crate::play::match_running()
                        {
                            press.streamed_paint = true;
                            press.last_painted = Some(px);
                            c.act(UiAction::Canvas {
                                id,
                                op: CanvasOp::StrokeStart { x: px.0, y: px.1 },
                            });
                        } else if is_live_paint_canvas(&id)
                            && snap.nodes.get(&id).is_some_and(|n| n.enabled)
                        {
                            press.live_stroke = true;
                            c.act(UiAction::Canvas {
                                id,
                                op: CanvasOp::StrokeStart { x: px.0, y: px.1 },
                            });
                        }
                    }
                }
                // A press anywhere but the open dropdown or its select closes it; anywhere but the
                // focused input blurs it.
                let keep_open = matches!(
                    &press.hit,
                    Some(Hit::Option { .. } | Hit::ArenaPage { .. })
                ) || matches!((&press.hit, &c.open_select), (Some(Hit::Node(a)), Some(b)) if a == b);
                if !keep_open {
                    c.close_dropdown();
                }
                if !matches!((&press.hit, &c.focus), (Some(Hit::Node(a)), Some(b)) if a == b) {
                    c.focus = None;
                    c.select_all = false;
                }
                c.synced = false;
            }
            if pointer.mouse.left_pressed
                && let Some(p) = cursor
            {
                press.dragged |= p.distance(press.start) > 4.0;
                if let Some(sid) = press.slider.clone() {
                    if let Some(opt) = slider_option_at_x(&hits, &sid, p.x)
                        && press.last_slider_opt.as_deref() != Some(opt.as_str())
                    {
                        press.last_slider_opt = Some(opt.clone());
                        c.act(UiAction::Select {
                            id: sid,
                            option: opt,
                        });
                    }
                } else if let Some(Hit::Node(id)) = press.hit.clone()
                    && role_of(&id) == Some(Role::Canvas)
                {
                    let size = c.canvas_sizes.get(&id).copied().unwrap_or((1, 1));
                    if let Some(px) = canvas_cell_at(&id, &press.rect, size, p, rig_ref, actors_ref)
                    {
                        let live = press.live_stroke;
                        if push_canvas_px(&mut press.path, px, live) && live {
                            c.act(UiAction::Canvas {
                                id: id.clone(),
                                op: CanvasOp::StrokeMove { x: px.0, y: px.1 },
                            });
                        }
                        if press.streamed_paint && press.last_painted != Some(px) {
                            press.last_painted = Some(px);
                            c.act(UiAction::Canvas {
                                id,
                                op: CanvasOp::StrokeMove { x: px.0, y: px.1 },
                            });
                        }
                    }
                }
            }
            if (pointer.mouse.left_just_released || !pointer.mouse.left_pressed)
                && let Some(id) = mouse_hold.take()
            {
                c.act(UiAction::Hold { id, down: false });
            }
            if pointer.mouse.left_just_released {
                if press.live_stroke
                    && let (Some(Hit::Node(id)), Some(p)) = (press.hit.clone(), cursor)
                {
                    let size = c.canvas_sizes.get(&id).copied().unwrap_or((1, 1));
                    let px = canvas_px(&press.rect, size, p);
                    push_canvas_px(&mut press.path, px, true);
                }
                let pressed = press.hit.take();
                released_sandbox_paint = in_sandbox
                    && press.shift
                    && matches!(&pressed, Some(Hit::Node(id)) if id.as_str() == "canvas.hud.world");
                if let Some(sid) = press.slider.take() {
                    if let Some(p) = cursor
                        && let Some(opt) = slider_option_at_x(&hits, &sid, p.x)
                        && press.last_slider_opt.as_deref() != Some(opt.as_str())
                    {
                        c.act(UiAction::Select {
                            id: sid,
                            option: opt,
                        });
                    }
                    press.last_slider_opt = None;
                } else {
                    let mut release = under.as_ref().map(|u| u.1.clone());
                    let moved = cursor.is_some_and(|p| p.distance(press.start) > 4.0);
                    press.dragged |= moved;
                    if moved
                        && let Some(p) = cursor
                        && let Some(to) = rail_target(c, &snap, pressed.as_ref(), p)
                    {
                        release = Some(Hit::Node(to));
                    }
                    if matches!(
                        (&pressed, &release),
                        (Some(Hit::Node(a)), Some(Hit::Node(b)))
                            if a == b && a.as_str().starts_with("hud.roster.")
                    ) {
                        pointer.refollow_camera = true;
                    }
                    if let Some(action) = release_action(c, pressed, release, moved, press, &snap) {
                        let is_copy = matches!(
                            &action,
                            UiAction::Click(id) if id.as_str() == "btn.lobby.copy_link"
                        );
                        if presses > 1 {
                            press.first_tap = Some(Tap {
                                at: tap_time,
                                frame: rune_taps.frame,
                            });
                        }
                        rune_taps.dispatch(c, action, press, tap_time, None);
                        if is_copy {
                            maybe_share_room_link(c);
                        }
                        let post_screen = c.shell.snapshot_arc().active_screen.clone();
                        if editor_guard.observe(&post_screen, now_secs) {
                            *press = Press::default();
                            touch_presses.clear();
                        }
                    }
                }
                press.live_stroke = false;
                press.path.clear();
                press.streamed_paint = false;
                press.last_painted = None;
            } else if !pointer.mouse.left_pressed && press.live_stroke {
                finish_dangling_live_stroke(c, press);
            }
        } else if press.live_stroke {
            finish_dangling_live_stroke(c, press);
        }

        // A rune in hand: page the rail near its ends and show where the rune would land.
        let carried = |p: &Press| match &p.hit {
            Some(Hit::Node(id)) if p.dragged && rail_drag::carries(&snap, id) => Some(id.clone()),
            _ => None,
        };
        let by_mouse = (pointer.mouse.left_pressed && !pointer.mouse.left_just_released)
            .then(|| Some((carried(press)?, cursor?, false)))
            .flatten();
        let drag = by_mouse.or_else(|| {
            touches.iter().find_map(|t| {
                let p = touch_presses.get(&t.id())?;
                let id = carried(p)?;
                let slot = id.as_str().starts_with("slot.craft.rune.");
                (!slot || !p.scrolling)
                    .then(|| (id, touch_logical_pos(t.position(), &window), true))
            })
        });
        let dt_ms = if c.manual_clock {
            16.
        } else {
            (time.as_deref()).map_or(0., |t| t.delta_secs() * 1_000.)
        };
        rail_drag::follow(
            c,
            &snap,
            rail_paging,
            drag.as_ref().map(|(id, at, touch)| (id, *at, *touch)),
            dt_ms,
        );

        // --- Keyboard.
        for ev in kb.read() {
            // Track modifier transitions in exact event order so sub-frame chords
            // (e.g. Ctrl+F8 pressed and released within one frame) never look bare.
            mods.observe(ev.key_code, ev.state);
            if kb_bar_open {
                continue;
            }
            if c.shell.model.feedback_active() || ev.state != ButtonState::Pressed {
                continue;
            }
            rune_taps.last = None;
            press.first_tap = None;
            for touch in touch_presses.values_mut() {
                touch.first_tap = None;
            }
            // One physical press authorizes at most one transition. A held
            // Enter can span the name prompt, the Simulator and a room form.
            if ev.repeat
                && matches!(
                    ev.key_code,
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Escape
                )
            {
                continue;
            }
            let cur_snap = c.shell.snapshot_arc();
            let focus_is_text_input = c.focus.as_ref().is_some_and(|fid| {
                cur_snap
                    .nodes
                    .get(fid)
                    .is_some_and(|n| n.role == Role::TextInput)
            });
            let books_open = cur_snap
                .open_modals
                .last()
                .is_some_and(|m| *m == ui::ids::MODAL_CODEX.id());
            if ev.repeat
                && books_open
                && !focus_is_text_input
                && spent_in_books(ev.key_code, c.focus.as_ref())
            {
                continue;
            }
            if focus_is_text_input && let Some(fid) = c.focus.clone() {
                let cur = cur_snap
                    .nodes
                    .get(&fid)
                    .and_then(|n| n.value.clone())
                    .unwrap_or_default();
                let edited = match (&ev.logical_key, ev.key_code) {
                    (_, KeyCode::Enter | KeyCode::NumpadEnter) => {
                        c.focus = None;
                        c.select_all = false;
                        match c.shell.model.enter_in_books(&fid) {
                            Some(Some(id)) => c.act(UiAction::Click(id)),
                            Some(None) => {}
                            None => c.act(UiAction::Key("Enter".into())),
                        }
                        None
                    }
                    (_, KeyCode::Escape) => {
                        c.focus = None;
                        c.select_all = false;
                        c.act(UiAction::Key("Escape".into()));
                        None
                    }
                    (_, KeyCode::Tab) => {
                        let order = focusable_order(&cur_snap, &c.bounds);
                        c.focus = tab_from_text(&order, &fid, shift);
                        c.select_all = false;
                        None
                    }
                    (_, KeyCode::KeyA) if mod_cmd => {
                        c.select_all = true;
                        None
                    }
                    (_, KeyCode::KeyV) if mod_cmd => {
                        // Handled by browser `paste` / capture `keydown` listener on wasm.
                        None
                    }
                    (_, KeyCode::Backspace) => {
                        if c.select_all {
                            c.select_all = false;
                            Some(String::new())
                        } else {
                            let mut s = cur.clone();
                            s.pop();
                            Some(s)
                        }
                    }
                    (Key::Space, _) => {
                        let next = if c.select_all {
                            c.select_all = false;
                            " ".to_owned()
                        } else {
                            format!("{cur} ")
                        };
                        Some(next)
                    }
                    (Key::Character(t), _) if !mod_cmd => {
                        let next = if c.select_all {
                            c.select_all = false;
                            t.to_string()
                        } else {
                            format!("{cur}{t}")
                        };
                        Some(next)
                    }
                    _ => None,
                };
                if let Some(text) = edited
                    && text != cur
                {
                    c.act(UiAction::Type { id: fid, text });
                }
                c.synced = false;
                continue;
            }
            if c.shell.model.capturing().is_some() {
                let is_reserved_mod = matches!(
                    ev.key_code,
                    KeyCode::ControlLeft
                        | KeyCode::ControlRight
                        | KeyCode::AltLeft
                        | KeyCode::AltRight
                        | KeyCode::SuperLeft
                        | KeyCode::SuperRight
                );
                let captured = if is_reserved_mod {
                    crate::input::keycode_to_input(ev.key_code)
                } else if ctrl || alt || meta {
                    crate::input::keycode_to_input(ev.key_code)
                        .map(|base| format!("key:Mod+{}", base.trim_start_matches("key:")))
                } else {
                    crate::input::keycode_to_input(ev.key_code)
                };
                if let Some(inp) = captured {
                    c.act(UiAction::CaptureInput(inp));
                }
                continue;
            }
            if ev.key_code == KeyCode::F8 {
                let any_mod = mod_cmd || alt || shift || mods.any();
                if !ev.repeat
                    && !any_mod
                    && !press.live_stroke
                    && !pointer.mouse.left_pressed
                    && !pointer.touch_active()
                    && pointer.slingshot.is_none()
                    && pointer.slingshot_release.is_none()
                    && touch_presses.is_empty()
                    && !paint.as_deref().is_some_and(|state| state.drawing)
                    && c.open_select.is_none()
                    && !focus_is_text_input
                {
                    c.act(UiAction::Key("F8".into()));
                }
                // An ineligible press must not re-enter via the generic key path.
                continue;
            }
            let cur_modal = !cur_snap.open_modals.is_empty();
            let cur_in_match = cur_snap.active_screen.as_str() == "screen.match_hud";
            if lab
                && !cur_modal
                && cur_snap.active_screen.as_str() == "screen.title"
                && ev.key_code == KeyCode::KeyE
                && !c.shell.model.keybinds().is_movement_key("KeyE")
                && !ev.repeat
                && !alt
                && !mod_cmd
                && let Some(target) = c.hub.station()
            {
                c.act(UiAction::Click(target));
                continue;
            }
            if matches!(ev.key_code, KeyCode::ShiftLeft | KeyCode::ShiftRight)
                && !ctrl
                && !alt
                && !meta
                && cur_in_match
                && !cur_modal
            {
                let shift_code = if ev.key_code == KeyCode::ShiftLeft {
                    "ShiftLeft"
                } else {
                    "ShiftRight"
                };
                if c.shell.model.key_target(shift_code).is_some() {
                    c.act(UiAction::Key(shift_code.to_owned()));
                }
                continue;
            }
            let Some(name) = code_name(ev.key_code) else {
                continue;
            };
            if name == "Escape"
                && let Some(p) = paint.as_deref_mut()
                && p.drawing
            {
                p.cancel();
                p.cancelled_mouse = true;
                continue;
            }
            if name == "Escape" && c.close_dropdown() {
                c.synced = false;
                continue;
            }
            // Keyboard-only menu & modal focus navigation (`P1-3`): active on every non-match
            // screen and whenever a modal is open; never steals keys during live match combat.
            if (!cur_in_match || cur_modal) && !mod_cmd && !alt {
                if c.focus
                    .as_ref()
                    .is_some_and(|fid| !cur_snap.nodes.get(fid).is_some_and(is_focusable_node))
                {
                    c.focus = None;
                }
                if c.open_select.as_ref().is_some_and(|id| {
                    !cur_snap
                        .nodes
                        .get(id)
                        .is_some_and(|n| n.enabled && n.target == c.open_select_target)
                }) {
                    c.close_dropdown();
                }
                if let Some(mut grid) = c.arena_grid
                    && let Some(sel) = c.open_select.as_ref()
                    && *sel == ui::ids::SELECT_LOBBY_MAP.id()
                {
                    // Several key events can arrive before the next layout.
                    grid.cursor = c.open_select_idx.unwrap_or(grid.cursor);
                    if let Some(next) = grid.navigate(ev.key_code) {
                        c.open_select_idx = Some(next);
                        c.cue(core::CUE_HOVER);
                        c.synced = false;
                        continue;
                    }
                    if matches!(
                        ev.key_code,
                        KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space
                    ) {
                        let id = sel.clone();
                        let options = c.shell.model.options(&id);
                        c.close_dropdown();
                        c.synced = false;
                        if let Some((option, true)) = options.get(grid.cursor) {
                            c.act(UiAction::Select {
                                id,
                                option: option.clone(),
                            });
                        }
                        continue;
                    }
                }
                match ev.key_code {
                    KeyCode::Delete | KeyCode::Backspace
                        if !ev.repeat && c.open_select.is_none() =>
                    {
                        if let Some(fid) = &c.focus
                            && fid.as_str().starts_with("slot.craft.rune.")
                            && cur_snap
                                .nodes
                                .get(fid)
                                .is_some_and(|n| n.enabled && n.selected)
                        {
                            c.act(UiAction::Click(fid.clone()));
                            c.synced = false;
                            continue;
                        }
                    }
                    KeyCode::Tab => {
                        c.close_dropdown();
                        let order = focusable_order(&cur_snap, &c.bounds);
                        let next = step_focus(&order, c.focus.as_ref(), shift);
                        c.move_focus(next);
                        if c.focus.is_some() {
                            c.cue(core::CUE_HOVER);
                        }
                        c.synced = false;
                        continue;
                    }
                    KeyCode::ArrowLeft | KeyCode::ArrowRight
                        if on_menu(c.focus.as_ref(), c.open_select.as_ref()) =>
                    {
                        continue;
                    }
                    KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                        if let Some(fid) = c.focus.clone()
                            && let Some(node) = cur_snap.nodes.get(&fid)
                            && node.enabled
                            && matches!(node.role, Role::Slider | Role::Select)
                        {
                            let opts = c.shell.model.options(&fid);
                            let delta = if ev.key_code == KeyCode::ArrowRight {
                                1
                            } else {
                                -1
                            };
                            let wrap = node.role == Role::Select;
                            if let Some(next) =
                                step_option(&opts, node.value.as_deref(), delta, wrap)
                                && node.value.as_deref() != Some(next.as_str())
                            {
                                c.act(UiAction::Select {
                                    id: fid,
                                    option: next,
                                });
                                c.cue(core::CUE_CLICK);
                            }
                            c.close_dropdown();
                            c.synced = false;
                            continue;
                        }
                    }
                    KeyCode::ArrowUp | KeyCode::ArrowDown => {
                        let delta = if ev.key_code == KeyCode::ArrowDown {
                            1
                        } else {
                            -1
                        };
                        if let Some(sel_id) = c.open_select.clone() {
                            let cur_val =
                                cur_snap.nodes.get(&sel_id).and_then(|n| n.value.as_deref());
                            let opts = c.shell.model.options(&sel_id);
                            if is_menu(&sel_id) {
                                c.open_select_idx = step_menu(&opts, c.open_select_idx, delta);
                                c.generation = c.generation.wrapping_add(1);
                                c.cue(core::CUE_HOVER);
                            } else if let Some(next) = step_option(&opts, cur_val, delta, true) {
                                c.act(UiAction::Select {
                                    id: sel_id,
                                    option: next,
                                });
                                c.cue(core::CUE_HOVER);
                            }
                            c.synced = false;
                            continue;
                        }
                        if let Some(fid) = c.focus.clone()
                            && let Some(node) = cur_snap.nodes.get(&fid)
                            && node.enabled
                            && node.role == Role::Slider
                        {
                            let opts = c.shell.model.options(&fid);
                            let sdelta = if ev.key_code == KeyCode::ArrowUp {
                                1
                            } else {
                                -1
                            };
                            if let Some(next) =
                                step_option(&opts, node.value.as_deref(), sdelta, false)
                                && node.value.as_deref() != Some(next.as_str())
                            {
                                c.act(UiAction::Select {
                                    id: fid,
                                    option: next,
                                });
                                c.cue(core::CUE_CLICK);
                            }
                            c.synced = false;
                            continue;
                        }
                    }
                    KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => {
                        if let Some(sel_id) = c.open_select.take() {
                            let at = c.open_select_idx.take().filter(|_| is_menu(&sel_id));
                            c.open_select_target = None;
                            let mut options = c.shell.model.options(&sel_id).into_iter();
                            if let Some((option, _)) = at.and_then(|i| options.nth(i)) {
                                c.act(UiAction::Select { id: sel_id, option });
                            }
                            c.scroll_offsets.remove("dropdown");
                            c.cue(core::CUE_CLICK);
                            c.synced = false;
                            continue;
                        }
                        if let Some(fid) = c.focus.clone()
                            && let Some(node) = cur_snap.nodes.get(&fid)
                            && node.enabled
                        {
                            match node.role {
                                Role::Slot
                                    if node.selected
                                        && fid.as_str().starts_with("slot.craft.rune.") =>
                                {
                                    // Enter/Space select. Delete removes the focused selection.
                                }
                                Role::Card if ev.repeat => {}
                                Role::Select => {
                                    c.open_dropdown(fid, node.target.clone());
                                    c.cue(core::CUE_CLICK);
                                }
                                Role::Slider => {
                                    let opts = c.shell.model.options(&fid);
                                    if let Some(next) =
                                        step_option(&opts, node.value.as_deref(), 1, true)
                                    {
                                        c.act(UiAction::Select {
                                            id: fid,
                                            option: next,
                                        });
                                        c.cue(core::CUE_CLICK);
                                    }
                                }
                                _ => {
                                    let is_copy = fid.as_str() == "btn.lobby.copy_link";
                                    c.act(UiAction::Click(fid.clone()));
                                    if is_copy {
                                        maybe_share_room_link(c);
                                    }
                                    let after = c.shell.snapshot_arc();
                                    if !after.nodes.get(&fid).is_some_and(is_focusable_node) {
                                        c.focus = None;
                                    }
                                }
                            }
                            c.synced = false;
                            continue;
                        }
                    }
                    _ => {}
                }
            }
            let combo = if ctrl {
                format!("Ctrl+{name}")
            } else if shift {
                format!("Shift+{name}")
            } else {
                name.clone()
            };
            // In a match, if a Shift-modified key (e.g. Shift+Digit1) has no dedicated binding,
            // fall back to the bare key so spell selection and Swift still work while holding Shift.
            if in_match
                && !modal
                && shift
                && !ctrl
                && c.shell.model.key_target(&combo).is_none()
                && c.shell.model.key_target(&name).is_some()
            {
                c.act(UiAction::Key(name));
            } else {
                c.act(UiAction::Key(combo));
            }
            if c.focus.as_ref().is_some_and(|fid| {
                !c.shell
                    .snapshot_arc()
                    .nodes
                    .get(fid)
                    .is_some_and(|n| n.enabled)
            }) {
                c.focus = None;
            }
        }
        mods.sync(&keys);

        let world = under.as_ref().is_some_and(|(_, h)| is_world_hit(h));
        let sandbox_paint_active = in_sandbox
            && ((shift && world && !pointer.mouse.left_pressed)
                || (press.shift
                    && matches!(&press.hit, Some(Hit::Node(id)) if id.as_str() == "canvas.hud.world"))
                || released_sandbox_paint);
        // C2's world input reads this in `Update` (tech §10.1: the UI gets first pick).
        // Outside the match screen, during touch, over any UI widget/blocker, or while Shift-painting
        // in Trial Lab, the world takes no mouse aim or cast input.
        gate.feedback_captured = c.shell.model.feedback_active();
        if gate.feedback_captured {
            // Also cancel a hold on the frame when a report opens.
            *pointer = Pointer::default();
            *press = Press::default();
            touch_presses.clear();
            *mouse_hold = None;
        }
        gate.world_blocked = gate.feedback_captured
            || (!in_match && !lab)
            || modal
            || pointer.touch_active()
            || sandbox_paint_active;
        gate.pointer_captured = gate.world_blocked || (under.is_some() && !world);
        let holding_watch = pointer.mouse.left_pressed && press.watch_room.is_some()
            || touch_presses.values().any(|p| p.watch_room.is_some());
        if !holding_watch {
            c.shell.model.end_watch_press();
        }
        gate.keys_captured = gate.feedback_captured
            || (!in_match && !lab)
            || modal
            || c.focus.is_some()
            || kb_bar_open
            || c.shell.model.capturing().is_some();
    });
}

/// Bind a Watch press to the offer under the pointer.
fn watch_press(c: &mut core::Core, hit: Option<&Hit>) -> Option<proto::RoomCode> {
    if matches!(hit,Some(Hit::Node(id)) if *id==ui::ids::BTN_PARTY_WATCH.id()) {
        c.shell.model.begin_watch_press()
    } else {
        None
    }
}

/// Bind a control (or dropdown option) press to the explicit target/meaning it had on press-down.
fn pressed_control_meaning(snap: &ui::UiSnapshot, hit: Option<&Hit>) -> Option<String> {
    let id = match hit? {
        Hit::Node(id) => id,
        Hit::Option { select, .. } => select,
        _ => return None,
    };
    let node = snap.nodes.get(id)?;
    ui::model::control_meaning(node).map(str::to_owned)
}

/// The small signs of somebody new hang where a thumb starts to walk.
fn is_lab_sign(id: &QaId) -> bool {
    *id == ui::ids::BTN_HUB_PRACTICE.id() || *id == ui::ids::BTN_HUB_COMBOS.id()
}

/// A finger that went down on a sign and moves on wants to walk, as it would beside the sign.
fn walks_from_sign(press: &Press, pos: Vec2, stick: Rect) -> bool {
    matches!(&press.hit, Some(Hit::Node(id)) if is_lab_sign(id))
        && stick.contains(press.start)
        && pos.distance(press.start) > 8.
}

/// The action a completed press means.
fn release_action(
    c: &mut core::Core,
    pressed: Option<Hit>,
    release: Option<Hit>,
    moved: bool,
    press: &Press,
    snap: &ui::UiSnapshot,
) -> Option<UiAction> {
    let role_of = |id: &QaId| snap.nodes.get(id).map(|n| n.role);
    match pressed? {
        Hit::Solo { live } => {
            if !press.dragged && release == Some(Hit::Solo { live }) {
                c.solo_fight(live);
            }
            None
        }
        Hit::ArenaPage { label, index } => {
            if !moved && release == Some(Hit::ArenaPage { label, index }) {
                if index.is_none() {
                    c.close_dropdown();
                } else {
                    c.open_select_idx = index;
                }
                c.cue(core::CUE_PAGE);
                c.synced = false;
            }
            None
        }
        Hit::Option { select, option } => {
            c.close_dropdown();
            c.synced = false;
            if let Some(was) = &press.control_meaning
                && snap
                    .nodes
                    .get(&select)
                    .is_none_or(|n| ui::model::control_meaning(n) != Some(was.as_str()))
            {
                return None;
            }
            (release
                == Some(Hit::Option {
                    select: select.clone(),
                    option: option.clone(),
                }))
            .then_some(UiAction::Select { id: select, option })
        }
        Hit::Segment { slider, option } => Some(UiAction::Select { id: slider, option }),
        Hit::Scrim | Hit::Blocker => None,
        Hit::Node(id) => {
            // A swipe can start and finish on the same large Lab landmark.
            if snap.layout == ui::LayoutMode::CompactTouch
                && press.dragged
                && (id.as_str().starts_with("station.hub.") || is_lab_sign(&id))
            {
                return None;
            }
            if id == ui::ids::BTN_PARTY_WATCH.id()
                && !press
                    .watch_room
                    .as_ref()
                    .is_some_and(|r| c.shell.model.watch_press_current(r))
            {
                return None;
            }
            // A dragged rune's own slot may have scrolled out of view by now.
            let role = role_of(&id).or_else(|| {
                (press.dragged && rail_drag::carries(snap, &id)).then_some(Role::Slot)
            })?;
            if role == Role::Hold {
                // `Role::Hold` nodes are driven by `UiAction::Hold` on press/release, never clicked.
                return None;
            }
            if matches!(role, Role::Button | Role::Toggle | Role::Select)
                && let Some(was) = &press.control_meaning
                && snap
                    .nodes
                    .get(&id)
                    .is_none_or(|n| ui::model::control_meaning(n) != Some(was.as_str()))
            {
                return None;
            }
            if role == Role::Canvas {
                if press.streamed_paint {
                    return None;
                }
                // In a local match C2's input owns world clicks (aim + charge, then
                // `ui_view::world_click`), EXCEPT Trial Lab Shift+Click/Drag live paint.
                let sandbox_paint = id.as_str() == "canvas.hud.world"
                    && is_sandbox_screen(&c.shell.model)
                    && press.shift;
                if id.as_str() == "canvas.hud.world"
                    && crate::play::match_running()
                    && !sandbox_paint
                {
                    return None;
                }
                if press.live_stroke {
                    let &(x, y) = press.path.last()?;
                    return Some(UiAction::Canvas {
                        id,
                        op: CanvasOp::StrokeEnd { x, y },
                    });
                }
                let path = press.path.clone();
                let &(x, y) = path.first()?;
                let op = if path.len() > 1 {
                    CanvasOp::DragPath(path)
                } else if press.shift {
                    CanvasOp::Paint { x, y }
                } else {
                    CanvasOp::ClickAt { x, y }
                };
                return Some(UiAction::Canvas { id, op });
            }
            match release {
                Some(Hit::Node(to)) if to != id => {
                    // Card/slot onto a slot: a drag (Spellforge rail).
                    let drop_ok = matches!(role, Role::Card | Role::Slot)
                        && matches!(role_of(&to), Some(Role::Slot | Role::Card));
                    (drop_ok && moved).then_some(UiAction::Drag { from: id, to })
                }
                Some(Hit::Node(_)) => match role {
                    Role::TextInput => {
                        c.focus = Some(id);
                        c.select_all = false;
                        c.synced = false;
                        None
                    }
                    Role::Select => {
                        if c.open_select.as_ref() == Some(&id) {
                            c.close_dropdown();
                        } else {
                            let target = snap.nodes.get(&id).and_then(|n| n.target.clone());
                            c.open_dropdown(id, target);
                        }
                        c.synced = false;
                        None
                    }
                    _ => Some(UiAction::Click(id)),
                },
                _ => None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_deadline_is_inclusive_consumed_once_and_never_shared_with_another_pointer() {
        let card = ui::ids::CARD_CRAFT_RUNE.named("ball").unwrap();
        let hit = Hit::Node(card.clone());
        let mut taps = RuneTaps::default();
        let mut tap = |ms, touch| {
            taps.frame += 10;
            let first = taps.begin(Some(&hit), touch);
            taps.completed(&card, touch, Duration::from_millis(ms), first)
        };
        assert!(!tap(0, false));
        assert!(tap(450, false));
        assert!(!tap(451, false));
        assert!(!tap(902, false));
        assert!(!tap(915, true));
        assert!(tap(916, true));
        assert!(!tap(920, true));
        assert!(taps.begin(None, true).is_none());
        assert!(taps.begin(Some(&hit), true).is_none());
    }

    #[test]
    fn a_double_click_on_a_page_that_draws_slowly_is_still_a_pair() {
        let card = ui::ids::CARD_CRAFT_RUNE.named("ball").unwrap();
        let hit = Hit::Node(card.clone());
        let pair = |frames: u32| {
            let mut taps = RuneTaps::default();
            let first = taps.begin(Some(&hit), false);
            assert!(!taps.completed(&card, false, Duration::ZERO, first));
            taps.frame += frames;
            let first = taps.begin(Some(&hit), false);
            // 300 ms a frame.
            let now = Duration::from_millis(u64::from(frames) * 300);
            taps.completed(&card, false, now, first)
        };
        assert!(pair(2) && pair(3), "press and release in the next frames");
        assert!(!pair(4), "two separate clicks");

        // Two fingers down and up within one frame: both begin before either ends.
        let mut taps = RuneTaps::default();
        let (a, b) = (taps.begin(Some(&hit), true), taps.begin(Some(&hit), true));
        assert!(!taps.completed(&card, true, Duration::ZERO, a));
        assert!(taps.completed(&card, true, Duration::ZERO, b));
    }

    #[test]
    fn a_swipe_across_a_lab_station_is_not_a_tap() {
        let mut c = core::Core::new();
        let mut snap = c.shell.snapshot();
        snap.layout = ui::LayoutMode::CompactTouch;
        let id = ui::ids::STATION_HUB_CUSTOMIZE.id();
        snap.nodes
            .insert(id.clone(), ui::UiNode::new(Role::Button, "Mirror"));
        let mut release = |dragged| {
            let press = Press {
                dragged,
                ..default()
            };
            let hit = Some(Hit::Node(id.clone()));
            release_action(&mut c, hit.clone(), hit, false, &press, &snap)
        };
        assert_eq!(release(true), None);
        assert_eq!(release(false), Some(UiAction::Click(id.clone())));
    }

    #[test]
    fn a_swipe_that_starts_on_a_sign_walks_and_a_tap_does_not() {
        let stick = Rect::new(0., 40., 250., 320.);
        let press = |id: ui::ids::FixedId, x: f32| Press {
            hit: Some(Hit::Node(id.id())),
            start: Vec2::new(x, 160.),
            ..default()
        };
        let sign = press(ui::ids::BTN_HUB_COMBOS, 125.);
        assert!(!walks_from_sign(&sign, Vec2::new(130., 163.), stick));
        assert!(walks_from_sign(&sign, Vec2::new(174., 160.), stick));
        // Neither a station, which a swipe leaves alone, nor a sign out of the thumb's reach.
        let station = press(ui::ids::STATION_HUB_CRAFTING, 125.);
        assert!(!walks_from_sign(&station, Vec2::new(174., 160.), stick));
        let far = press(ui::ids::BTN_HUB_PRACTICE, 480.);
        assert!(!walks_from_sign(&far, Vec2::new(430., 160.), stick));
    }

    /// The browser suite `suite_long_rail.json` drags for real; this names the rule.
    #[test]
    fn a_dragged_rune_drops_after_its_own_slot_has_scrolled_away() {
        let mut c = core::Core::new();
        let mut snap = c.shell.snapshot();
        let slot = |i| ui::ids::SLOT_CRAFT_RUNE.at(i).unwrap();
        (snap.nodes).insert(slot(9), ui::UiNode::new(Role::Slot, "Ball"));
        let mut drop = |dragged| {
            let press = Press {
                dragged,
                ..default()
            };
            let (from, to) = (Hit::Node(slot(0)), Hit::Node(slot(9)));
            release_action(&mut c, Some(from), Some(to), true, &press, &snap)
        };
        assert_eq!(
            drop(true),
            Some(UiAction::Drag {
                from: slot(0),
                to: slot(9)
            })
        );
        assert_eq!(drop(false), None);
    }

    #[test]
    fn rune_selection_survives_late_clicks_and_drags_but_a_pair_refunds_once() {
        let mut c = core::Core::with_mode(crate::play::Mode::Stub);
        c.act(UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
        let id = ui::ids::CARD_CRAFT_RUNE.named("bouncy").unwrap();
        let slot = ui::ids::SLOT_CRAFT_RUNE.at(0).unwrap();
        let mut taps = RuneTaps::default();
        let mut tap = |id: &QaId, ms: u64, dragged| {
            taps.frame += 10;
            let press = Press {
                first_tap: taps.begin(Some(&Hit::Node(id.clone())), false),
                dragged,
                ..Default::default()
            };
            taps.dispatch(
                &mut c,
                UiAction::Click(id.clone()),
                &press,
                Duration::from_millis(ms),
                None,
            );
            c.shell.snapshot_arc().nodes[&slot].label.clone()
        };
        assert_eq!(tap(&id, 0, false), "Spark Bolt");
        assert_eq!(tap(&id, 100, false), "Bouncy");
        assert_eq!(tap(&slot, 150, false), "Bouncy");
        assert_eq!(tap(&slot, 601, false), "Bouncy");
        assert_eq!(tap(&slot, 650, true), "Bouncy");
        assert_eq!(tap(&slot, 700, false), "Bouncy");
        assert_eq!(tap(&slot, 710, false), "Spark Bolt");
        assert_eq!(tap(&slot, 720, false), "Spark Bolt");

        // A page that draws slowly sees both clicks in one frame, also on a rune not selected yet.
        let mut c = core::Core::with_mode(crate::play::Mode::Stub);
        c.act(UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
        let mut taps = RuneTaps::default();
        let label = |c: &core::Core| c.shell.snapshot_arc().nodes[&slot].label.clone();
        assert!(!c.shell.snapshot_arc().nodes[&slot].selected);
        let before = label(&c);
        let both = Press {
            first_tap: Some(Tap {
                at: Duration::ZERO,
                frame: 0,
            }),
            ..Default::default()
        };
        let click = UiAction::Click(slot.clone());
        taps.dispatch(&mut c, click, &both, Duration::ZERO, None);
        assert_ne!(label(&c), before);
    }

    #[test]
    fn key_names_match_dom_codes() {
        assert_eq!(code_name(KeyCode::KeyQ).as_deref(), Some("KeyQ"));
        assert_eq!(code_name(KeyCode::Digit1).as_deref(), Some("Digit1"));
        assert_eq!(code_name(KeyCode::Escape).as_deref(), Some("Escape"));
        assert_eq!(
            code_name(KeyCode::BracketRight).as_deref(),
            Some("BracketRight")
        );
        assert_eq!(code_name(KeyCode::Comma).as_deref(), Some("Comma"));
        assert_eq!(code_name(KeyCode::Space).as_deref(), Some("Space"));
        assert_eq!(code_name(KeyCode::ShiftLeft), None);
    }

    #[test]
    fn canvas_pixels_map_and_clamp() {
        let r = Rect::new(100.0, 100.0, 612.0, 388.0);
        assert_eq!(canvas_px(&r, (512, 288), Vec2::new(100.0, 100.0)), (0, 0));
        assert_eq!(
            canvas_px(&r, (512, 288), Vec2::new(356.5, 244.5)),
            (256, 144)
        );
        assert_eq!(
            canvas_px(&r, (512, 288), Vec2::new(9999.0, 9999.0)),
            (511, 287)
        );
    }

    #[test]
    fn topmost_hit_wins() {
        let a = Hit::Scrim;
        let b = Hit::Node(QaId::parse("btn.title.settings").unwrap());
        let r = Rect::new(0.0, 0.0, 10.0, 10.0);
        let hl = HitList(vec![(r, 2, a.clone()), (r, 1, b)]);
        assert_eq!(hl.at(Vec2::new(5.0, 5.0)).map(|x| x.1), Some(&a));
        assert!(hl.at(Vec2::new(50.0, 5.0)).is_none());
    }

    #[test]
    fn arrow_keys_walk_through_a_menu_and_past_what_does_not_work() {
        let menu = [("Combos", true), ("Export", false), ("Import", true)];
        let menu = menu.map(|(name, on)| (name.to_owned(), on));
        assert_eq!(step_menu(&menu, None, 1), Some(0));
        assert_eq!(step_menu(&menu, None, -1), Some(2));
        assert_eq!(step_menu(&menu, Some(0), 1), Some(2));
        assert_eq!(step_menu(&menu, Some(2), 1), Some(0));
        assert_eq!(step_menu(&menu, Some(2), -1), Some(0));
        assert_eq!(step_menu(&menu[1..2], None, 1), None);
        assert_eq!(step_menu(&[], None, 1), None);
        assert!(is_menu(&ui::ids::SELECT_CRAFT_MORE.id()));
        assert!(!is_menu(&ui::ids::SELECT_CRAFT_MAT_PARAM.id()));
        let (more, rune) = (
            ui::ids::SELECT_CRAFT_MORE.id(),
            ui::ids::SLOT_CRAFT_RUNE.at(1),
        );
        assert!(on_menu(Some(&more), None), "by keyboard");
        assert!(on_menu(rune.as_ref(), Some(&more)), "by touch");
        assert!(!on_menu(rune.as_ref(), None));
    }

    #[test]
    fn a_held_key_removes_one_book_at_most() {
        let id = |s: &str| QaId::parse(s).unwrap();
        assert!(spent_in_books(KeyCode::Delete, None));
        for spent in [
            "btn.codex.remove",
            "btn.codex.add",
            "btn.codex.copy",
            "btn.codex.undo",
        ] {
            assert!(spent_in_books(KeyCode::Space, Some(&id(spent))), "{spent}");
        }
        for repeats in ["btn.codex.up", "btn.codex.down", "tab.codex.book.3"] {
            assert!(
                !spent_in_books(KeyCode::Space, Some(&id(repeats))),
                "{repeats}"
            );
        }
        for key in [KeyCode::ArrowDown, KeyCode::PageUp] {
            assert!(!spent_in_books(key, None));
        }
    }

    #[test]
    fn review_keyboard_can_reach_a_book_name() {
        let mut core = core::Core::with_mode(crate::play::Mode::Stub);
        core.act(UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
        let desk = core.shell.snapshot_arc();
        let rename = ui::ids::INPUT_CRAFT_BOOK_NAME.id();
        assert!(desk.nodes[&rename].enabled);
        core.act(UiAction::Click(ui::ids::BTN_CRAFT_BOOKS.id()));
        let modal = core.shell.snapshot_arc();
        let name = ui::ids::INPUT_CODEX_NAME.id();
        assert!(modal.nodes[&name].enabled);
        assert!(
            focusable_order(&desk, &BTreeMap::new()).contains(&rename)
                || focusable_order(&modal, &BTreeMap::new()).contains(&name),
            "Neither name field is in the keyboard focus order"
        );
    }

    #[test]
    fn tab_goes_on_from_the_search_and_the_name_of_a_book() {
        use ui::ids::*;
        let mut core = core::Core::with_mode(crate::play::Mode::Stub);
        for id in [STATION_HUB_CRAFTING, BTN_CRAFT_BOOKS] {
            core.act(UiAction::Click(id.id()));
        }
        while !core.shell.model.can_find_books() {
            core.act(UiAction::Click(BTN_CODEX_ADD.id()));
        }
        let order = focusable_order(&core.shell.snapshot_arc(), &BTreeMap::new());
        for field in [INPUT_CODEX_FIND.id(), INPUT_CODEX_NAME.id()] {
            let next = tab_from_text(&order, &field, false).unwrap();
            assert_ne!(next, field);
            assert_eq!(tab_from_text(&order, &next, true), Some(field));
        }
        let elsewhere = INPUT_CRAFT_BOOK_NAME.id();
        assert_eq!(tab_from_text(&order, &elsewhere, false), None);
    }

    #[test]
    fn tab_and_shift_tab_cycle_focus_deterministically() {
        let mut core = core::Core::with_mode(crate::play::Mode::Stub);
        let snap = core.shell.snapshot_arc();
        // The four in-world stations, the doorway and the persistent Feedback button take part in the Lab's tab order.
        let order = focusable_order(&snap, &BTreeMap::new());
        assert_eq!(order.len(), crate::hub::STATIONS.len() + 2);
        assert!(order.contains(&ui::ids::STATION_HUB_PRACTICE.id()));
        assert!(order.contains(&ui::ids::BTN_FEEDBACK_OPEN.id()));
        for station in crate::hub::STATIONS {
            assert!(order.contains(&station.qa.id()));
        }
        let mut cur: Option<QaId> = None;
        let mut visited = Vec::new();
        for _ in 0..order.len() {
            cur = step_focus(&order, cur.as_ref(), false);
            visited.push(cur.clone().unwrap());
        }
        assert_eq!(visited, order);
        // Wraps forward back to first, then Shift+Tab wraps back to last.
        assert_eq!(
            step_focus(&order, cur.as_ref(), false),
            Some(order[0].clone())
        );
        assert_eq!(
            step_focus(&order, Some(&order[0]), true),
            Some(order[order.len() - 1].clone())
        );

        // Open Settings modal -> focusable_order only includes modal controls (not title buttons).
        core.act(UiAction::Key("Comma".into()));
        let modal_snap = core.shell.snapshot_arc();
        let modal_order = focusable_order(&modal_snap, &BTreeMap::new());
        assert!(modal_order.contains(&ui::ids::TAB_SETTINGS_AUDIO.id()));
        assert!(modal_order.contains(&ui::ids::SLIDER_SETTINGS_MASTER.id()));
        assert!(modal_order.contains(&ui::ids::BTN_SETTINGS_CLOSE.id()));
        assert!(!modal_order.contains(&ui::ids::BTN_TITLE_QUICK_DUEL.id()));
    }

    #[test]
    fn slider_scrubbing_and_keyboard_stepping_clamp_cleanly() {
        let slider = ui::ids::SLIDER_SETTINGS_MASTER.id();
        let hl = HitList(
            (0..=10)
                .map(|i| {
                    let x0 = 100.0 + (i as f32) * 20.0;
                    (
                        Rect::new(x0, 200.0, x0 + 18.0, 218.0),
                        2,
                        Hit::Segment {
                            slider: slider.clone(),
                            option: (i * 10).to_string(),
                        },
                    )
                })
                .collect(),
        );
        // Dragging past left/right edges clamps to 0 and 100; mid-track resolves exact step.
        assert_eq!(slider_option_at_x(&hl, &slider, 20.0).as_deref(), Some("0"));
        assert_eq!(
            slider_option_at_x(&hl, &slider, 205.0).as_deref(),
            Some("50")
        );
        assert_eq!(
            slider_option_at_x(&hl, &slider, 500.0).as_deref(),
            Some("100")
        );

        let opts: Vec<(String, bool)> = (0..=10).map(|i| ((i * 10).to_string(), true)).collect();
        assert_eq!(
            step_option(&opts, Some("50"), -1, false).as_deref(),
            Some("40")
        );
        assert_eq!(
            step_option(&opts, Some("0"), -1, false).as_deref(),
            Some("0")
        );
        assert_eq!(
            step_option(&opts, Some("100"), 1, false).as_deref(),
            Some("100")
        );
        assert_eq!(
            step_option(&opts, Some("100"), 1, true).as_deref(),
            Some("0")
        );
    }

    #[test]
    fn editor_canvas_guard_blocks_double_click_bleed_through() {
        let title = ui::ids::SCREEN_TITLE.id();
        let wc = ui::ids::SCREEN_WORLD_CANVAS.id();
        let level_canvas = ui::ids::CANVAS_CANVAS_LEVEL.id();
        let exit_btn = ui::ids::BTN_CANVAS_EXIT.id();

        let mut guard = EditorCanvasGuard::default();
        assert!(guard.observe(&title, 1.0));
        assert!(!guard.blocks_canvas(&level_canvas, 1.0));

        // Transitioning Title -> World Canvas arms the guard against rapid 2nd clicks (15ms gap).
        assert!(guard.observe(&wc, 1.0));
        assert!(guard.blocks_canvas(&level_canvas, 1.015));
        assert!(!guard.blocks_canvas(&exit_btn, 1.015));

        // Still blocked 100ms later on the next frame.
        assert!(!guard.observe(&wc, 1.10));
        assert!(guard.blocks_canvas(&level_canvas, 1.10));

        // Once the guard window elapses (>250ms and >=2 frames), canvas clicks work normally.
        assert!(!guard.observe(&wc, 1.30));
        assert!(!guard.blocks_canvas(&level_canvas, 1.30));

        // Re-entering and clicking a non-canvas editor widget (e.g. tool) disarms immediately.
        assert!(guard.observe(&title, 2.0));
        assert!(guard.observe(&wc, 2.0));
        assert!(guard.blocks_canvas(&level_canvas, 2.01));
        guard.disarm();
        assert!(!guard.blocks_canvas(&level_canvas, 2.01));
    }

    #[test]
    fn trial_lab_shift_click_and_drag_paint_cells_without_casting() {
        let mut c = core::Core::with_mode(crate::play::Mode::Real);
        c.act(UiAction::Click(ui::ids::STATION_HUB_SIMULATOR.id()));
        c.act(UiAction::Click(ui::ids::BTN_TITLE_SANDBOX.id()));
        c.tick(32);
        assert!(crate::play::match_running());
        assert!(is_sandbox_screen(&c.shell.model));

        // Select Gunpowder in Live Paint Material.
        c.act(UiAction::Select {
            id: ui::ids::SELECT_SANDBOX_PAINT_MAT.id(),
            option: "Gunpowder".into(),
        });
        c.tick(32);

        let gp = crate::play::real_catalog()
            .mat("Gunpowder")
            .expect("Gunpowder material");
        let count_gp = || {
            crate::play::with_net(|n| {
                n.sim()
                    .unwrap()
                    .cells()
                    .iter()
                    .filter(|cell| cell.mat == gp)
                    .count()
            })
            .unwrap_or(0)
        };
        let cast_seq = || {
            serde_json::from_str::<serde_json::Value>(&crate::play::bridge_call("state", ""))
                .unwrap()["cast_seq"]
                .as_u64()
                .unwrap_or(0)
        };

        let gp_before = count_gp();
        let casts_before = cast_seq();
        let world_id = ui::ids::CANVAS_HUD_WORLD.id();
        let snap = c.shell.snapshot_arc();

        // 1. Non-Shift click on canvas.hud.world in real Trial Lab still defers to C2 cast input.
        let normal_press = Press {
            hit: Some(Hit::Node(world_id.clone())),
            path: vec![(220, 80)],
            shift: false,
            ..Press::default()
        };
        assert!(
            release_action(
                &mut c,
                Some(Hit::Node(world_id.clone())),
                Some(Hit::Node(world_id.clone())),
                false,
                &normal_press,
                &snap,
            )
            .is_none(),
            "non-Shift click must stay owned by C2 cast input"
        );

        // 2. Shift+Click emits CanvasOp::Paint and paints Gunpowder cells WITHOUT firing any spell.
        let shift_click = Press {
            hit: Some(Hit::Node(world_id.clone())),
            path: vec![(220, 80)],
            shift: true,
            ..Press::default()
        };
        let click_action = release_action(
            &mut c,
            Some(Hit::Node(world_id.clone())),
            Some(Hit::Node(world_id.clone())),
            false,
            &shift_click,
            &snap,
        )
        .expect("Trial Lab Shift+Click must emit CanvasOp::Paint");
        assert!(matches!(
            click_action,
            UiAction::Canvas {
                op: CanvasOp::Paint { x: 220, y: 80 },
                ..
            }
        ));
        c.act(click_action);
        c.tick(32);

        let gp_after_click = count_gp();
        assert!(
            gp_after_click > gp_before,
            "Shift+Click must paint Gunpowder cells ({gp_before} -> {gp_after_click})"
        );
        assert_eq!(
            cast_seq(),
            casts_before,
            "Shift+Click paint must NOT fire any spell"
        );

        // 3. Shift+Drag emits CanvasOp::DragPath and paints additional Gunpowder cells WITHOUT casting.
        let shift_drag = Press {
            hit: Some(Hit::Node(world_id.clone())),
            path: vec![(240, 80), (250, 80), (260, 80), (270, 80)],
            shift: true,
            ..Press::default()
        };
        let drag_action = release_action(
            &mut c,
            Some(Hit::Node(world_id.clone())),
            Some(Hit::Node(world_id.clone())),
            true,
            &shift_drag,
            &snap,
        )
        .expect("Trial Lab Shift+Drag must emit CanvasOp::DragPath");
        assert!(matches!(
            drag_action,
            UiAction::Canvas {
                op: CanvasOp::DragPath(_),
                ..
            }
        ));
        c.act(drag_action);
        for _ in 0..8 {
            c.tick(32);
        }

        let gp_after_drag = count_gp();
        assert!(
            gp_after_drag > gp_after_click,
            "Shift+Drag must paint additional Gunpowder cells ({gp_after_click} -> {gp_after_drag})"
        );
        assert_eq!(
            cast_seq(),
            casts_before,
            "Shift+Drag paint must NOT fire any spell"
        );

        // Clean up Trial Lab thread-local state so other tests start clean.
        c.act(UiAction::Click(ui::ids::BTN_HUD_PAUSE.id()));
        c.act(UiAction::Click(ui::ids::BTN_PAUSE_FORFEIT.id()));
        c.act(UiAction::Click(ui::ids::BTN_FORFEIT_CONFIRM.id()));
        c.tick(32);
        assert!(!crate::play::match_running());
    }

    #[test]
    fn slider_scrub_maps_edges_and_segments_smoothly() {
        let sid = QaId::parse("slider.settings.master").unwrap();
        let other = QaId::parse("slider.settings.music").unwrap();
        let mut entries = Vec::new();
        for i in 0..=10 {
            let x0 = 200.0 + i as f32 * 16.0;
            entries.push((
                Rect::new(x0, 140.0, x0 + 15.0, 170.0),
                2,
                Hit::Segment {
                    slider: sid.clone(),
                    option: (i * 10).to_string(),
                },
            ));
        }
        entries.push((
            Rect::new(450.0, 140.0, 600.0, 170.0),
            2,
            Hit::Segment {
                slider: other,
                option: "50".to_owned(),
            },
        ));
        let hl = HitList(entries);
        // Dragging past far left reaches 0%; far right reaches 100%.
        assert_eq!(slider_option_at_x(&hl, &sid, 120.0).as_deref(), Some("0"));
        assert_eq!(slider_option_at_x(&hl, &sid, 200.0).as_deref(), Some("0"));
        assert_eq!(slider_option_at_x(&hl, &sid, 287.0).as_deref(), Some("50"));
        assert_eq!(slider_option_at_x(&hl, &sid, 367.0).as_deref(), Some("100"));
        assert_eq!(slider_option_at_x(&hl, &sid, 999.0).as_deref(), Some("100"));
    }

    #[test]
    fn scroll_list_respects_layers_and_clamps_bounds() {
        let e1 = Entity::from_bits(1);
        let e2 = Entity::from_bits(2);
        let screen_scroll = ScrollTarget {
            entity: e1,
            key: "forge.library",
            rect: Rect::new(400.0, 100.0, 800.0, 350.0),
            layer: 1,
            max_scroll_y: 420.0,
            inv_scale_factor: 1.0,
        };
        let modal_scroll = ScrollTarget {
            entity: e2,
            key: "modal.body",
            rect: Rect::new(150.0, 60.0, 700.0, 320.0),
            layer: 2,
            max_scroll_y: 120.0,
            inv_scale_factor: 1.0,
        };
        let list = ScrollList(vec![screen_scroll, modal_scroll]);
        assert_eq!(
            list.at(Vec2::new(500.0, 200.0), 1).map(|s| s.key),
            Some("modal.body")
        );
        assert_eq!(
            list.at(Vec2::new(750.0, 200.0), 2).map(|s| s.key),
            None,
            "modal layer occludes screen scroll container"
        );
        // Dragging finger upward (dy = -160) increases scroll_y by +160, clamped to [0, max].
        assert_eq!(clamp_scroll_y(0.0, -160.0, 1.0, screen_scroll), 160.0);
        assert_eq!(clamp_scroll_y(300.0, -500.0, 1.0, screen_scroll), 420.0);
        assert_eq!(clamp_scroll_y(50.0, 200.0, 1.0, screen_scroll), 0.0);
    }

    #[test]
    fn modifier_stream_blocks_subframe_f8_chords_and_allows_bare_f8() {
        let eval_seq = |events: &[(KeyCode, ButtonState)], held: &[KeyCode]| -> Vec<bool> {
            let mut keys = ButtonInput::<KeyCode>::default();
            for &k in held {
                keys.press(k);
            }
            let mut mods = ModifierState::default();
            mods.sync(&keys);
            let mut allowed = Vec::new();
            for &(code, state) in events {
                mods.observe(code, state);
                if state == ButtonState::Pressed && code == KeyCode::F8 {
                    let any_mod = keys.pressed(KeyCode::ControlLeft)
                        || keys.pressed(KeyCode::ControlRight)
                        || keys.pressed(KeyCode::AltLeft)
                        || keys.pressed(KeyCode::AltRight)
                        || keys.pressed(KeyCode::SuperLeft)
                        || keys.pressed(KeyCode::SuperRight)
                        || keys.pressed(KeyCode::ShiftLeft)
                        || keys.pressed(KeyCode::ShiftRight)
                        || mods.any();
                    allowed.push(!any_mod);
                }
            }
            mods.sync(&keys);
            assert_eq!(mods.any(), !held.is_empty());
            allowed
        };

        // Same-frame press + release chords (e.g. CDP keyPress("Ctrl+F8") or fast tap).
        for m in [
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::SuperLeft,
            KeyCode::SuperRight,
            KeyCode::AltLeft,
            KeyCode::AltRight,
            KeyCode::ShiftLeft,
            KeyCode::ShiftRight,
        ] {
            let got = eval_seq(
                &[
                    (m, ButtonState::Pressed),
                    (KeyCode::F8, ButtonState::Pressed),
                    (KeyCode::F8, ButtonState::Released),
                    (m, ButtonState::Released),
                ],
                &[],
            );
            assert_eq!(
                got,
                vec![false],
                "modifier {m:?} + F8 must not open feedback"
            );
        }

        // Cross-frame held Ctrl + F8.
        assert_eq!(
            eval_seq(
                &[(KeyCode::F8, ButtonState::Pressed)],
                &[KeyCode::ControlLeft]
            ),
            vec![false]
        );

        // Ctrl tapped and released BEFORE bare F8 in the same frame -> allowed.
        assert_eq!(
            eval_seq(
                &[
                    (KeyCode::ControlLeft, ButtonState::Pressed),
                    (KeyCode::ControlLeft, ButtonState::Released),
                    (KeyCode::F8, ButtonState::Pressed),
                    (KeyCode::F8, ButtonState::Released),
                ],
                &[],
            ),
            vec![true]
        );

        // Bare F8 -> allowed.
        assert_eq!(
            eval_seq(
                &[
                    (KeyCode::F8, ButtonState::Pressed),
                    (KeyCode::F8, ButtonState::Released),
                ],
                &[],
            ),
            vec![true]
        );
    }
}
