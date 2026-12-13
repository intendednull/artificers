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
}

/// Converts a Bevy `Touch::position()` into logical window coordinates matching `HitList` and
/// `CameraRig::view`.
///
/// On wasm32, `winit` computes touch coordinates from DOM `offsetX/Y` (CSS pixels) scaled by
/// `window.devicePixelRatio`, and `bevy_winit` divides by `Window::scale_factor()`. Whenever the
/// canvas CSS size disagrees with `Window::width()/height()` (e.g. headless Chromium mobile
/// emulation, browser zoom, or DPR capping), rescale into `Window` logical coordinates.
fn touch_logical_pos(raw: Vec2, window: &Window) -> Vec2 {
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

/// Resolves which discrete option of `slider` corresponds to horizontal coordinate `x`,
/// clamping to the leftmost/rightmost segment when the pointer drags past the track edges (P2-2).
pub fn slider_option_at_x(hits: &HitList, slider: &QaId, x: f32) -> Option<String> {
    let mut segs: Vec<(f32, f32, &str)> = hits
        .0
        .iter()
        .filter_map(|(r, _, h)| match h {
            Hit::Segment { slider: s, option } if s == slider => {
                Some((r.min.x, r.max.x, option.as_str()))
            }
            _ => None,
        })
        .collect();
    if segs.is_empty() {
        return None;
    }
    segs.sort_by(|a, b| a.0.total_cmp(&b.0));
    if x <= segs[0].0 {
        return Some(segs[0].2.to_owned());
    }
    if x >= segs[segs.len() - 1].1 {
        return Some(segs[segs.len() - 1].2.to_owned());
    }
    if let Some((_, _, opt)) = segs
        .iter()
        .find(|(min_x, max_x, _)| x >= *min_x && x <= *max_x)
    {
        return Some((*opt).to_owned());
    }
    segs.iter()
        .min_by(|a, b| {
            let da = ((a.0 + a.1) * 0.5 - x).abs();
            let db = ((b.0 + b.1) * 0.5 - x).abs();
            da.total_cmp(&db)
        })
        .map(|(_, _, opt)| (*opt).to_owned())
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

/// Deterministic visual reading-order list of focusable widgets in the active modal (or screen).
pub fn focusable_order(snap: &ui::UiSnapshot, bounds: &BTreeMap<QaId, ui::Rect>) -> Vec<QaId> {
    let filter_by_bounds = !bounds.is_empty();
    let mut items: Vec<(QaId, Option<ui::Rect>)> = snap
        .nodes
        .iter()
        .filter(|(id, n)| is_focusable_node(n) && (!filter_by_bounds || bounds.contains_key(*id)))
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

#[allow(clippy::too_many_arguments)]
pub fn pointer_and_keys(
    window: Single<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    keys: Res<ButtonInput<KeyCode>>,
    mut kb: MessageReader<KeyboardInput>,
    hits: Res<HitList>,
    mut pointer: ResMut<Pointer>,
    mut gate: ResMut<crate::input::InputGate>,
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
                };
                if let Some(Hit::Node(id)) = &tp.hit
                    && role_of(id) == Some(Role::Canvas)
                {
                    let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                    tp.path.push(canvas_px(&tp.rect, size, pos));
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
                        if let Some(tp) = touch_presses.get_mut(&tid) {
                            if let Some(Hit::Node(id)) = &tp.hit
                                && role_of(id) == Some(Role::Canvas)
                            {
                                let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                                let px = canvas_px(&tp.rect, size, pos);
                                if tp.path.last() != Some(&px) && tp.path.len() < 4096 {
                                    tp.path.push(px);
                                }
                            } else if let Some(Hit::Segment { slider, .. }) = &tp.hit
                                && let Some(opt) = slider_option_at_x(&hits, slider, pos.x)
                            {
                                let cur_val = c
                                    .shell
                                    .snapshot()
                                    .nodes
                                    .get(slider)
                                    .and_then(|n| n.value.clone());
                                if cur_val.as_deref() != Some(opt.as_str()) {
                                    c.act(UiAction::Select {
                                        id: slider.clone(),
                                        option: opt,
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
            }

            // 3. Canceled fingers (abort cleanly, zero click / zero cast).
            for t in touches.iter_just_canceled() {
                let tid = t.id();
                pointer.touches.remove(&tid);
                touch_presses.remove(&tid);
            }

            // 4. Released fingers.
            for t in touches.iter_just_released() {
                let tid = t.id();
                let pos = touch_logical_pos(t.position(), &window);
                let role = pointer.touches.remove(&tid);
                let tp = touch_presses.remove(&tid);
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
                    Some(TouchRole::UiWidget) => {
                        if let Some(mut p) = tp {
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
                            if let Some(action) = release_action(
                                c,
                                p.hit.take(),
                                release,
                                moved,
                                &p,
                                &snap,
                                &hits,
                                Some(pos),
                            ) {
                                let is_copy = matches!(
                                    &action,
                                    UiAction::Click(id) if id.as_str() == "btn.lobby.copy_link"
                                );
                                c.act(action);
                                if is_copy {
                                    maybe_share_room_link(c);
                                }
                            }
                            p.path.clear();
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
                *press = Press {
                    hit: under.as_ref().map(|u| u.1.clone()),
                    rect: under.as_ref().map_or(Rect::default(), |u| u.0),
                    start: p,
                    path: Vec::new(),
                    shift,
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
                if let Some(Hit::Node(id)) = &press.hit
                    && role_of(id) == Some(Role::Canvas)
                {
                    let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                    let px = canvas_px(&press.rect, size, p);
                    press.path.push(px);
                }
                if let Some(Hit::Segment { slider, option }) = &press.hit {
                    let target =
                        slider_option_at_x(&hits, slider, p.x).unwrap_or_else(|| option.clone());
                    if snap.nodes.get(slider).and_then(|n| n.value.as_deref())
                        != Some(target.as_str())
                    {
                        c.act(UiAction::Select {
                            id: slider.clone(),
                            option: target,
                        });
                    }
                }
                // A press anywhere but the open dropdown or its select closes it; anywhere but the
                // focused input blurs it.
                let keep_open = matches!(&press.hit, Some(Hit::Option { .. }))
                    || matches!((&press.hit, &c.open_select), (Some(Hit::Node(a)), Some(b)) if a == b);
                if !keep_open {
                    c.open_select = None;
                    c.open_select_idx = None;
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
                if let Some(Hit::Node(id)) = &press.hit
                    && role_of(id) == Some(Role::Canvas)
                {
                    let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                    let px = canvas_px(&press.rect, size, p);
                    if press.path.last() != Some(&px) && press.path.len() < 4096 {
                        press.path.push(px);
                    }
                } else if let Some(Hit::Segment { slider, .. }) = &press.hit
                    && let Some(target) = slider_option_at_x(&hits, slider, p.x)
                {
                    let cur_val = c
                        .shell
                        .snapshot()
                        .nodes
                        .get(slider)
                        .and_then(|n| n.value.clone());
                    if cur_val.as_deref() != Some(target.as_str()) {
                        c.act(UiAction::Select {
                            id: slider.clone(),
                            option: target,
                        });
                    }
                }
            }
            if (pointer.mouse.left_just_released || !pointer.mouse.left_pressed)
                && let Some(id) = mouse_hold.take()
            {
                c.act(UiAction::Hold { id, down: false });
            }
            if pointer.mouse.left_just_released {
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
                if let Some(action) =
                    release_action(c, pressed, release, moved, &press, &snap, &hits, cursor)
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
                press.path.clear();
            }
        }

        // --- Keyboard.
        for ev in kb.read() {
            if kb_bar_open {
                continue;
            }
            if ev.state != ButtonState::Pressed {
                continue;
            }
            let cur_snap = c.shell.snapshot();
            let focus_is_text_input = c.focus.as_ref().is_some_and(|fid| {
                cur_snap
                    .nodes
                    .get(fid)
                    .is_some_and(|n| n.role == Role::TextInput)
            });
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
            let cur_modal = !cur_snap.open_modals.is_empty();
            let cur_in_match = cur_snap.active_screen.as_str() == "screen.match_hud";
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
            if name == "Escape" && c.open_select.take().is_some() {
                c.open_select_idx = None;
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
                match ev.key_code {
                    KeyCode::Tab => {
                        c.open_select = None;
                        c.open_select_idx = None;
                        let order = focusable_order(&cur_snap, &c.bounds);
                        c.focus = step_focus(&order, c.focus.as_ref(), shift);
                        if c.focus.is_some() {
                            c.cue(core::CUE_HOVER);
                        }
                        c.synced = false;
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
                            c.open_select = None;
                            c.open_select_idx = None;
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
                            if let Some(next) = step_option(&opts, cur_val, delta, true) {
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
                        if c.open_select.take().is_some() {
                            c.open_select_idx = None;
                            c.cue(core::CUE_CLICK);
                            c.synced = false;
                            continue;
                        }
                        if let Some(fid) = c.focus.clone()
                            && let Some(node) = cur_snap.nodes.get(&fid)
                            && node.enabled
                        {
                            match node.role {
                                Role::Select => {
                                    c.open_select = Some(fid);
                                    c.open_select_idx = None;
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
                                    let after = c.shell.snapshot();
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
            if c.focus
                .as_ref()
                .is_some_and(|fid| !c.shell.snapshot().nodes.get(fid).is_some_and(|n| n.enabled))
            {
                c.focus = None;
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
#[allow(clippy::too_many_arguments)]
fn release_action(
    c: &mut core::Core,
    pressed: Option<Hit>,
    release: Option<Hit>,
    moved: bool,
    press: &Press,
    snap: &ui::UiSnapshot,
    hits: &HitList,
    release_pos: Option<Vec2>,
) -> Option<UiAction> {
    let role_of = |id: &QaId| snap.nodes.get(id).map(|n| n.role);
    match pressed? {
        Hit::Option { select, option } => {
            c.open_select = None;
            c.open_select_idx = None;
            c.synced = false;
            (release
                == Some(Hit::Option {
                    select: select.clone(),
                    option: option.clone(),
                }))
            .then_some(UiAction::Select { id: select, option })
        }
        Hit::Segment { slider, option } => {
            let target = release_pos
                .and_then(|p| slider_option_at_x(hits, &slider, p.x))
                .unwrap_or(option);
            let cur = c
                .shell
                .snapshot()
                .nodes
                .get(&slider)
                .and_then(|n| n.value.clone());
            (cur.as_deref() != Some(target.as_str())).then_some(UiAction::Select {
                id: slider,
                option: target,
            })
        }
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

    #[test]
    fn tab_and_shift_tab_cycle_focus_deterministically() {
        let mut core = core::Core::with_mode(crate::play::Mode::Stub);
        let snap = core.shell.snapshot();
        // Title screen: deterministic focus order across visible enabled controls.
        let order = focusable_order(&snap, &BTreeMap::new());
        assert!(order.len() >= 8);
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
        core.act(UiAction::Click(ui::ids::BTN_TITLE_SETTINGS.id()));
        let modal_snap = core.shell.snapshot();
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
}
