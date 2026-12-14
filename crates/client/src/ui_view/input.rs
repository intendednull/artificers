//! Real pointer (mouse + multi-touch) and keyboard input → `UiAction`s (tech §10.1, mobile spec
//! §3.1 & §7.5). The view hit-tests its own node rects (measured after layout) instead of going
//! through picking, so each press resolves to exactly one QA id, the topmost by layer, and walkers
//! can predict it from `bounds`.

use std::collections::BTreeMap;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use ui::{CanvasOp, QaId, Role, UiAction};

use crate::pointer::{
    Pointer, SlingshotRelease, TouchRole, clamp_joystick_anchor, eval_pinch, eval_slingshot,
    joystick_zone, resolve_hold_pads, slingshot_power_u8,
};

use super::core;
use super::view::Hit;

/// What a pointer can land on this frame, in window logical px, topmost last.
#[derive(Resource, Default)]
pub struct HitList(pub Vec<(Rect, u8, Hit)>);

impl HitList {
    pub fn at(&self, p: Vec2) -> Option<(&Rect, &Hit)> {
        // Highest layer wins; within a layer, the later (deeper/painted later) entity.
        self.0
            .iter()
            .enumerate()
            .filter(|(_, (r, _, _))| r.contains(p))
            .max_by_key(|(i, (_, l, _))| (*l, *i))
            .map(|(_, (r, _, h))| (r, h))
    }
}

#[derive(Default)]
pub struct Press {
    hit: Option<Hit>,
    rect: Rect,
    start: Vec2,
    /// Canvas stroke so far, in canvas pixels.
    path: Vec<(i32, i32)>,
    shift: bool,
    /// True when `StrokeStart` was already emitted on press for a live-paint editor canvas.
    live_stroke: bool,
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
    press.path.clear();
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
                .and_then(|d| d.get_element_by_id("runebreak"))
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

#[allow(clippy::too_many_arguments)]
pub fn pointer_and_keys(
    window: Single<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    keys: Res<ButtonInput<KeyCode>>,
    mut kb: MessageReader<KeyboardInput>,
    hits: Res<HitList>,
    mut pointer: ResMut<Pointer>,
    mut tooltip: ResMut<super::tooltip::TooltipState>,
    mut gate: ResMut<crate::input::InputGate>,
    mut paint: Option<ResMut<crate::paint::PaintState>>,
    mut press: Local<Press>,
    mut mouse_hold: Local<Option<QaId>>,
    mut touch_presses: Local<BTreeMap<u64, Press>>,
    mut hovered: Local<Option<QaId>>,
    // Actions reach the local match in `crate::play`'s thread-local.
    _main: bevy::ecs::system::NonSendMarker,
) {
    pointer.begin_frame();
    pointer.sync_mouse(window.cursor_position(), &mouse);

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
        let snap = c.shell.snapshot();
        let modal = !snap.open_modals.is_empty();
        let in_match = snap.active_screen.as_str() == "screen.match_hud";
        let viewport = Vec2::new(window.width(), window.height());
        let joystick_enabled = snap.layout == ui::LayoutMode::CompactTouch
            && c.shell.model.touch_controls() == ui::TouchControlMode::Joystick
            && in_match
            && !modal
            && c.shell.model.can_move();
        let joy_zone = joystick_zone(viewport, c.safe_area);
        let can_slingshot = in_match
            && !modal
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
        if !in_match || modal {
            pointer.release_all_holds();
            pointer.abort_slingshot();
            pointer.release_joystick();
            if let Some(id) = mouse_hold.take() {
                c.act(UiAction::Hold { id, down: false });
            }
        } else if !joystick_enabled {
            pointer.release_joystick();
        }

        // --- Multi-touch (independent per-finger roles: HoldPad, Slingshot, PinchPan, UiWidget).
        if has_touch_events || !pointer.touches.is_empty() {
            // 1. Newly pressed fingers.
            for t in touches.iter_just_pressed() {
                let tid = t.id();
                tooltip.clear_suppressed_touch(tid);
                let pos = touch_logical_pos(t.position(), &window);
                let hit_under = hits.at(pos).map(|(r, h)| (*r, h.clone()));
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
                if let Some((_, Hit::Node(id))) = &hit_under
                    && id.as_str() == "canvas.hud.world"
                    && in_match
                    && !modal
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
                if matches!(
                    &hit_under,
                    Some((_, Hit::Node(id))) if id.as_str() == "btn.hud.touch.cancel_cast"
                ) {
                    pointer.abort_slingshot();
                }
                let mut tp = Press {
                    hit: hit_under.as_ref().map(|u| u.1.clone()),
                    rect: hit_under.as_ref().map_or(Rect::default(), |u| u.0),
                    start: pos,
                    path: Vec::new(),
                    shift,
                    live_stroke: false,
                };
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
                let keep_open = matches!(&tp.hit, Some(Hit::Option { .. }))
                    || matches!((&tp.hit, &c.open_select), (Some(Hit::Node(a)), Some(b)) if a == b);
                if !keep_open {
                    c.open_select = None;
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
                let Some(role) = pointer.touches.get_mut(&tid) else {
                    continue;
                };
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
                        if let Some(tp) = touch_presses.get_mut(&tid)
                            && let Some(Hit::Node(id)) = &tp.hit
                            && role_of(id) == Some(Role::Canvas)
                        {
                            let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                            let px = canvas_px(&tp.rect, size, pos);
                            if push_canvas_px(&mut tp.path, px, tp.live_stroke) && tp.live_stroke {
                                c.act(UiAction::Canvas {
                                    id: id.clone(),
                                    op: CanvasOp::StrokeMove { x: px.0, y: px.1 },
                                });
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
                let long_press_consumed = tooltip.take_suppressed_touch(tid);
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
                        }
                    }
                    Some(TouchRole::UiWidget) if !long_press_consumed => {
                        if let Some(mut p) = tp {
                            if p.live_stroke
                                && let Some(Hit::Node(ref id)) = p.hit
                            {
                                let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                                let px = canvas_px(&p.rect, size, pos);
                                push_canvas_px(&mut p.path, px, true);
                            }
                            let mut release = hits.at(pos).map(|(_, h)| h.clone());
                            // Mobile touch-release slop (10 px) for buttons/toggles/tabs so slight
                            // thumb drift near an edge (e.g. bottom-right `Pass`) never drops a tap.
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
                            let moved = pos.distance(p.start) > 8.0;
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
                                c.act(action);
                                if is_copy {
                                    maybe_share_room_link(c);
                                }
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

            if !left_captured
                && pointer.mouse.left_just_pressed
                && let Some(p) = cursor
            {
                finish_dangling_live_stroke(c, &mut press);
                *press = Press {
                    hit: under.as_ref().map(|u| u.1.clone()),
                    rect: under.as_ref().map_or(Rect::default(), |u| u.0),
                    start: p,
                    path: Vec::new(),
                    shift,
                    live_stroke: false,
                };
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
                    let px = canvas_px(&press.rect, size, p);
                    press.path.push(px);
                    if is_live_paint_canvas(&id) && snap.nodes.get(&id).is_some_and(|n| n.enabled) {
                        press.live_stroke = true;
                        c.act(UiAction::Canvas {
                            id,
                            op: CanvasOp::StrokeStart { x: px.0, y: px.1 },
                        });
                    }
                }
                // A press anywhere but the open dropdown or its select closes it; anywhere but the
                // focused input blurs it.
                let keep_open = matches!(&press.hit, Some(Hit::Option { .. }))
                    || matches!((&press.hit, &c.open_select), (Some(Hit::Node(a)), Some(b)) if a == b);
                if !keep_open {
                    c.open_select = None;
                }
                if !matches!((&press.hit, &c.focus), (Some(Hit::Node(a)), Some(b)) if a == b) {
                    c.focus = None;
                    c.select_all = false;
                }
                c.synced = false;
            }
            if pointer.mouse.left_pressed
                && let (Some(Hit::Node(id)), Some(p)) = (press.hit.clone(), cursor)
                && role_of(&id) == Some(Role::Canvas)
            {
                let size = c.canvas_sizes.get(&id).copied().unwrap_or((1, 1));
                let px = canvas_px(&press.rect, size, p);
                let live = press.live_stroke;
                if push_canvas_px(&mut press.path, px, live) && live {
                    c.act(UiAction::Canvas {
                        id,
                        op: CanvasOp::StrokeMove { x: px.0, y: px.1 },
                    });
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
                let release = under.as_ref().map(|u| u.1.clone());
                let moved = cursor.is_some_and(|p| p.distance(press.start) > 4.0);
                if matches!(
                    (&pressed, &release),
                    (Some(Hit::Node(a)), Some(Hit::Node(b)))
                        if a == b && a.as_str().starts_with("hud.roster.")
                ) {
                    pointer.refollow_camera = true;
                }
                if let Some(action) = release_action(c, pressed, release, moved, &press, &snap) {
                    let is_copy = matches!(
                        &action,
                        UiAction::Click(id) if id.as_str() == "btn.lobby.copy_link"
                    );
                    c.act(action);
                    if is_copy {
                        maybe_share_room_link(c);
                    }
                }
                press.live_stroke = false;
                press.path.clear();
            } else if !pointer.mouse.left_pressed && press.live_stroke {
                finish_dangling_live_stroke(c, &mut press);
            }
        } else if press.live_stroke {
            finish_dangling_live_stroke(c, &mut press);
        }

        // --- Keyboard.
        for ev in kb.read() {
            if kb_bar_open {
                continue;
            }
            if ev.state != ButtonState::Pressed {
                continue;
            }
            if let Some(fid) = c.focus.clone() {
                let cur = c
                    .shell
                    .snapshot()
                    .nodes
                    .get(&fid)
                    .and_then(|n| n.value.clone())
                    .unwrap_or_default();
                let edited = match (&ev.logical_key, ev.key_code) {
                    (_, KeyCode::Enter | KeyCode::NumpadEnter) => {
                        c.focus = None;
                        c.select_all = false;
                        c.act(UiAction::Key("Enter".into()));
                        None
                    }
                    (_, KeyCode::Escape) | (_, KeyCode::Tab) => {
                        c.focus = None;
                        c.select_all = false;
                        if ev.key_code == KeyCode::Escape {
                            c.act(UiAction::Key("Escape".into()));
                        }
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
            if matches!(ev.key_code, KeyCode::ShiftLeft | KeyCode::ShiftRight)
                && !ctrl
                && !alt
                && !meta
                && in_match
                && !modal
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
            if name == "Escape" && c.open_select.take().is_some() {
                c.synced = false;
                continue;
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
        }

        let world = matches!(&under, Some((_, Hit::Node(id))) if id.as_str() == "canvas.hud.world");
        // C2's world input reads this in `Update` (tech §10.1: the UI gets first pick).
        // Outside the match screen, or during touch / over any UI widget or blocker, the world
        // takes no mouse aim or click input.
        gate.pointer_captured =
            !in_match || modal || pointer.touch_active() || (under.is_some() && !world);
        gate.keys_captured = !in_match
            || modal
            || c.focus.is_some()
            || kb_bar_open
            || c.shell.model.capturing().is_some();
    });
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
        Hit::Option { select, option } => {
            c.open_select = None;
            c.synced = false;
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
            let role = role_of(&id)?;
            if role == Role::Hold {
                // `Role::Hold` nodes are driven by `UiAction::Hold` on press/release, never clicked.
                return None;
            }
            if role == Role::Canvas {
                // In a local match C2's input owns world clicks (aim + charge, then
                // `ui_view::world_click`).
                if id.as_str() == "canvas.hud.world" && crate::play::match_running() {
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
                        c.open_select = if c.open_select.as_ref() == Some(&id) {
                            None
                        } else {
                            Some(id)
                        };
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
}
