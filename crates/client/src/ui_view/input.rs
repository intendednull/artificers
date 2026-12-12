//! Real pointer and keyboard input → `UiAction`s (tech §10.1). The view hit-tests its own node
//! rects (measured after layout) instead of going through picking, so a press resolves to
//! exactly one QA id, the topmost by layer, and walkers can predict it from `bounds`.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use ui::{CanvasOp, QaId, Role, UiAction};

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

#[allow(clippy::too_many_arguments)]
pub fn pointer_and_keys(
    window: Single<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut kb: MessageReader<KeyboardInput>,
    hits: Res<HitList>,
    mut gate: ResMut<crate::input::InputGate>,
    mut press: Local<Press>,
    mut hovered: Local<Option<QaId>>,
    // Actions reach the local match in `crate::play`'s thread-local.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let cursor = window.cursor_position();
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let meta = keys.pressed(KeyCode::SuperLeft) || keys.pressed(KeyCode::SuperRight);
    let mod_cmd = ctrl || meta;
    let under = cursor.and_then(|c| hits.at(c).map(|(r, h)| (*r, h.clone())));

    core::with(|c| {
        let snap = c.shell.snapshot();
        let modal = !snap.open_modals.is_empty();
        let role_of = |id: &QaId| snap.nodes.get(id).map(|n| n.role);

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

        // --- Pointer.
        if mouse.just_pressed(MouseButton::Left)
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
                && role_of(id) == Some(Role::Canvas)
            {
                let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
                let px = canvas_px(&press.rect, size, p);
                press.path.push(px);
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
        if mouse.pressed(MouseButton::Left)
            && let (Some(Hit::Node(id)), Some(p)) = (&press.hit, cursor)
            && role_of(id) == Some(Role::Canvas)
        {
            let size = c.canvas_sizes.get(id).copied().unwrap_or((1, 1));
            let px = canvas_px(&press.rect, size, p);
            if press.path.last() != Some(&px) && press.path.len() < 4096 {
                press.path.push(px);
            }
        }
        if mouse.just_released(MouseButton::Left) {
            let pressed = press.hit.take();
            let release = under.as_ref().map(|u| u.1.clone());
            let moved = cursor.is_some_and(|p| p.distance(press.start) > 4.0);
            if let Some(action) = release_action(c, pressed, release, moved, &press, &snap) {
                c.act(action);
            }
            press.path.clear();
        }

        // --- Keyboard.
        for ev in kb.read() {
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
            let Some(name) = code_name(ev.key_code) else {
                continue;
            };
            if name == "Escape" && c.open_select.take().is_some() {
                c.synced = false;
                continue;
            }
            let name = if ctrl {
                format!("Ctrl+{name}")
            } else if shift {
                format!("Shift+{name}")
            } else {
                name
            };
            c.act(UiAction::Key(name));
        }

        let world = matches!(&under, Some((_, Hit::Node(id))) if id.as_str() == "canvas.hud.world");
        // C2's world input reads this in `Update` (tech §10.1: the UI gets first pick).
        // Outside the match screen the world takes no input at all.
        let in_match = snap.active_screen.as_str() == "screen.match_hud";
        gate.pointer_captured = !in_match || modal || (under.is_some() && !world);
        gate.keys_captured = !in_match || modal || c.focus.is_some();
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
        Hit::Scrim => None,
        Hit::Node(id) => {
            let role = role_of(&id)?;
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
}
