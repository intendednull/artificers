//! Local keyboard, mouse and touch → [`TickInput`] for the active local seat (tech §3.5, CD §5.2,
//! mobile spec §3 & §7).
//!
//! A thin layer: it keeps the held buttons, the aim and at most one pending discrete [`Act`].
//! [`crate::game`] takes one [`TickInput`] per interactive tick. Integration routes the same
//! values through Loopback/RoomCore instead of straight into the local `Sim` (`?input=0`
//! disables the direct feed).
//!
//! | Input | Effect |
//! | :--- | :--- |
//! | `MoveLeft` / `MoveRight` (default A/D, ←/→), `hold.hud.touch.left\|right` | walk |
//! | `Hover` (default W, Space), `hold.hud.touch.hover` | hover |
//! | `Down` (default S, ↓) | down (drop through / crouch) |
//! | mouse / touch slingshot | aim from the active artificer |
//! | `Spell1`–`Spell5` (1–5), `Ultimate1` (6/E), `Ultimate2` (7/R) | select spell |
//! | `Cast` (hold left button / pull-back slingshot) | charge (`CHARGE` bit); release casts selected spell |
//! | `CancelOrPan` (right button) | cancel active cast charge, or pan camera |
//! | `Swift` (Q) | select Swift, then aim and cast it at full power |
//! | `PassTurn` (Enter) | end turn |
//!
//! All keyboard/mouse match inputs route through `ui::KeyBinds` (`Keys-0`, `seats-and-keys-spec.md`).
//! The UI view (D2) gets first pick: it sets [`InputGate`] in `PreUpdate`, routes mouse and
//! multi-touch through [`crate::pointer::Pointer`], and world input ignores captured controls.

use std::f32::consts::TAU;
use std::sync::OnceLock;

use bevy::prelude::*;
use sim::{Act, TickInput, buttons};
use ui::{CastSelection, KeyAction, KeyBinds};

use crate::camera::CameraRig;
use crate::game::{Actors, cell_to_world};
use crate::pointer::Pointer;

/// Maps a canonical binding string (`"key:KeyQ"`) or bare DOM `KeyboardEvent.code` (`"KeyQ"`)
/// from [`KeyBinds`] to a Bevy [`KeyCode`].
pub fn input_code_to_keycode(code: &str) -> Option<KeyCode> {
    if code.starts_with("mouse:") || code.starts_with("pad:") || code.starts_with("axis:") {
        return None;
    }
    let code = code.strip_prefix("key:").unwrap_or(code);
    Some(match code {
        "KeyA" => KeyCode::KeyA,
        "KeyB" => KeyCode::KeyB,
        "KeyC" => KeyCode::KeyC,
        "KeyD" => KeyCode::KeyD,
        "KeyE" => KeyCode::KeyE,
        "KeyF" => KeyCode::KeyF,
        "KeyG" => KeyCode::KeyG,
        "KeyH" => KeyCode::KeyH,
        "KeyI" => KeyCode::KeyI,
        "KeyJ" => KeyCode::KeyJ,
        "KeyK" => KeyCode::KeyK,
        "KeyL" => KeyCode::KeyL,
        "KeyM" => KeyCode::KeyM,
        "KeyN" => KeyCode::KeyN,
        "KeyO" => KeyCode::KeyO,
        "KeyP" => KeyCode::KeyP,
        "KeyQ" => KeyCode::KeyQ,
        "KeyR" => KeyCode::KeyR,
        "KeyS" => KeyCode::KeyS,
        "KeyT" => KeyCode::KeyT,
        "KeyU" => KeyCode::KeyU,
        "KeyV" => KeyCode::KeyV,
        "KeyW" => KeyCode::KeyW,
        "KeyX" => KeyCode::KeyX,
        "KeyY" => KeyCode::KeyY,
        "KeyZ" => KeyCode::KeyZ,
        "Digit0" => KeyCode::Digit0,
        "Digit1" => KeyCode::Digit1,
        "Digit2" => KeyCode::Digit2,
        "Digit3" => KeyCode::Digit3,
        "Digit4" => KeyCode::Digit4,
        "Digit5" => KeyCode::Digit5,
        "Digit6" => KeyCode::Digit6,
        "Digit7" => KeyCode::Digit7,
        "Digit8" => KeyCode::Digit8,
        "Digit9" => KeyCode::Digit9,
        "Numpad0" => KeyCode::Numpad0,
        "Numpad1" => KeyCode::Numpad1,
        "Numpad2" => KeyCode::Numpad2,
        "Numpad3" => KeyCode::Numpad3,
        "Numpad4" => KeyCode::Numpad4,
        "Numpad5" => KeyCode::Numpad5,
        "Numpad6" => KeyCode::Numpad6,
        "Numpad7" => KeyCode::Numpad7,
        "Numpad8" => KeyCode::Numpad8,
        "Numpad9" => KeyCode::Numpad9,
        "NumpadAdd" => KeyCode::NumpadAdd,
        "NumpadSubtract" => KeyCode::NumpadSubtract,
        "NumpadMultiply" => KeyCode::NumpadMultiply,
        "NumpadDivide" => KeyCode::NumpadDivide,
        "NumpadDecimal" => KeyCode::NumpadDecimal,
        "NumpadEnter" => KeyCode::NumpadEnter,
        "ArrowLeft" => KeyCode::ArrowLeft,
        "ArrowRight" => KeyCode::ArrowRight,
        "ArrowUp" => KeyCode::ArrowUp,
        "ArrowDown" => KeyCode::ArrowDown,
        "Space" => KeyCode::Space,
        "Enter" => KeyCode::Enter,
        "Tab" => KeyCode::Tab,
        "Escape" => KeyCode::Escape,
        "Backspace" => KeyCode::Backspace,
        "Delete" => KeyCode::Delete,
        "Insert" => KeyCode::Insert,
        "Home" => KeyCode::Home,
        "End" => KeyCode::End,
        "PageUp" => KeyCode::PageUp,
        "PageDown" => KeyCode::PageDown,
        "Minus" => KeyCode::Minus,
        "Equal" => KeyCode::Equal,
        "BracketLeft" => KeyCode::BracketLeft,
        "BracketRight" => KeyCode::BracketRight,
        "Semicolon" => KeyCode::Semicolon,
        "Quote" => KeyCode::Quote,
        "Comma" => KeyCode::Comma,
        "Period" => KeyCode::Period,
        "Slash" => KeyCode::Slash,
        "Backslash" => KeyCode::Backslash,
        "IntlBackslash" => KeyCode::IntlBackslash,
        "Backquote" => KeyCode::Backquote,
        "ShiftLeft" => KeyCode::ShiftLeft,
        "ShiftRight" => KeyCode::ShiftRight,
        "CapsLock" => KeyCode::CapsLock,
        "ControlLeft" => KeyCode::ControlLeft,
        "ControlRight" => KeyCode::ControlRight,
        "AltLeft" => KeyCode::AltLeft,
        "AltRight" => KeyCode::AltRight,
        "MetaLeft" | "SuperLeft" => KeyCode::SuperLeft,
        "MetaRight" | "SuperRight" => KeyCode::SuperRight,
        "F1" => KeyCode::F1,
        "F2" => KeyCode::F2,
        "F3" => KeyCode::F3,
        "F4" => KeyCode::F4,
        "F5" => KeyCode::F5,
        "F6" => KeyCode::F6,
        "F7" => KeyCode::F7,
        "F8" => KeyCode::F8,
        "F9" => KeyCode::F9,
        "F10" => KeyCode::F10,
        "F11" => KeyCode::F11,
        "F12" => KeyCode::F12,
        _ => return None,
    })
}

/// Maps a Bevy [`KeyCode`] to its canonical `KeyBinds` input string (`"key:KeyQ"`,
/// `"key:ShiftLeft"`, `"key:Escape"`, `"key:MetaLeft"`, …) for rebind capture.
pub fn keycode_to_input(k: KeyCode) -> Option<String> {
    let code = match k {
        KeyCode::SuperLeft => "MetaLeft".to_owned(),
        KeyCode::SuperRight => "MetaRight".to_owned(),
        other => format!("{other:?}"),
    };
    ui::keys::is_known_key_code(&code).then(|| format!("key:{code}"))
}

/// Maps a canonical mouse binding string (`"mouse:0"`..`"mouse:4"`) to a Bevy [`MouseButton`].
pub fn input_code_to_mouse(code: &str) -> Option<MouseButton> {
    Some(match code {
        "mouse:0" | "MouseLeft" => MouseButton::Left,
        "mouse:1" | "MouseMiddle" => MouseButton::Middle,
        "mouse:2" | "MouseRight" => MouseButton::Right,
        "mouse:3" | "Mouse4" => MouseButton::Back,
        "mouse:4" | "Mouse5" => MouseButton::Forward,
        _ => return None,
    })
}

/// Maps a Bevy [`MouseButton`] to its canonical `KeyBinds` input string (`"mouse:0"`..`"mouse:4"`).
pub fn mouse_to_input(btn: MouseButton) -> Option<String> {
    let idx = match btn {
        MouseButton::Left => "0",
        MouseButton::Middle => "1",
        MouseButton::Right => "2",
        MouseButton::Back => "3",
        MouseButton::Forward => "4",
        MouseButton::Other(_) => return None,
    };
    Some(format!("mouse:{idx}"))
}

/// Zero-allocation borrow of the active [`KeyBinds`] table (from the UI model when present, else
/// the static defaults for headless/bench runs).
pub fn with_keybinds<R>(has_ui: bool, f: impl FnOnce(&KeyBinds) -> R) -> R {
    if has_ui {
        crate::ui_view::core::with(|c| f(c.shell.model.keybinds()))
    } else {
        static DEFAULTS: OnceLock<KeyBinds> = OnceLock::new();
        f(DEFAULTS.get_or_init(KeyBinds::defaults))
    }
}

pub fn action_pressed(
    binds: &KeyBinds,
    action: KeyAction,
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
) -> bool {
    binds.slots(action).into_iter().flatten().any(|code| {
        input_code_to_keycode(code).is_some_and(|k| keys.pressed(k))
            || input_code_to_mouse(code).is_some_and(|m| mouse.pressed(m))
    })
}

pub fn action_just_pressed(
    binds: &KeyBinds,
    action: KeyAction,
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
) -> bool {
    binds.slots(action).into_iter().flatten().any(|code| {
        input_code_to_keycode(code).is_some_and(|k| keys.just_pressed(k))
            || input_code_to_mouse(code).is_some_and(|m| mouse.just_pressed(m))
    })
}

/// Set by the UI view every frame (D2): the cursor is over UI (not the world canvas) or a modal
/// is open; a text field has focus or a modal is open.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct InputGate {
    /// Prevent a captured key or touch release from firing a pending cast.
    pub feedback_captured: bool,
    pub pointer_captured: bool,
    pub keys_captured: bool,
    /// The pointer cannot reach the world wherever it is (a report, a modal, touch, outside a
    /// match); `pointer_captured` adds UI under the cursor. The early input path hit-tests
    /// its own click position on top of this (`early_input.rs`).
    pub world_blocked: bool,
}

/// Seconds of held charge for a full-power desktop cast.
const FULL_CHARGE_SECS: f32 = 1.2;

/// Live Trial click-cast: cursor distance (sim pixels) for full power (`live-and-wego-spec.md` §2.2).
const LIVE_FULL_POWER_PX: f32 = 180.0;

/// Live Trial click-cast power: 20 at the Artificer's feet rising linearly to 100 at
/// [`LIVE_FULL_POWER_PX`].
pub fn live_click_power(dist_px: f32) -> u8 {
    let frac = (dist_px / LIVE_FULL_POWER_PX).clamp(0.0, 1.0);
    (20.0 + 80.0 * frac).round() as u8
}

/// A Live Trial click at `cursor` (world cells, y up) by an Artificer standing at `from`: the
/// aim toward it (none on the Artificer itself) and the click's distance power. The frame
/// path and the early path (`early_input.rs`) both cast through this.
pub(crate) fn live_click(cursor: Vec2, from: Option<Vec2>) -> (Option<u16>, u8) {
    let Some(from) = from else {
        return (None, live_click_power(LIVE_FULL_POWER_PX));
    };
    let d = cursor - from;
    let aim = (d.length_squared() > 1.0).then(|| angle_of(d.normalize()));
    (aim, live_click_power(d.length()))
}

/// Whether the frame path casts a Live Trial click: not when the early input path already
/// cast it between frames (exactly one cast per click).
pub(crate) fn frame_casts_live_click() -> bool {
    !crate::early_input::took_click()
}

/// Keeps a hover press until a tick has seen it: a frame can be shorter than a tick, and a tap
/// that falls between two ticks would otherwise never jump.
#[derive(Clone, Copy, Debug, Default)]
pub struct HoverTap {
    down: bool,
    /// Frames the press may still wait. A press nobody can use is soon forgotten.
    waits: u8,
}

impl HoverTap {
    /// Once a frame, with that frame's buttons.
    pub fn frame(&mut self, held: u8) {
        let down = held & buttons::HOVER != 0;
        self.waits = if down && !self.down {
            8
        } else {
            self.waits.saturating_sub(1)
        };
        self.down = down;
    }

    /// The buttons for one tick: `held`, and a press no tick has had yet.
    pub fn tick(&mut self, held: u8) -> u8 {
        if std::mem::take(&mut self.waits) > 0 {
            held | buttons::HOVER
        } else {
            held
        }
    }
}

#[derive(Resource, Debug)]
pub struct LocalInput {
    pub buttons: u8,
    tap: HoverTap,
    /// Binary angle (0 right, 16 384 up).
    pub aim: u16,
    /// Unit aim vector in world space (y up), for the camera look-ahead and the staff sprite.
    pub aim_dir: Vec2,
    /// Last numbered slot, used for the staff sprite. Check `spell_armed` before using it.
    pub wand: u8,
    armed: CastSelection,
    selection_revision: u64,
    /// Seconds the desktop cast button has been held, while charging.
    pub charging: Option<f32>,
    /// Instant pull-distance power fraction (`0.05..=1.0`) while a touch slingshot is pulled
    /// outside the 16 px deadzone (mobile spec §3.3).
    pub slingshot_power: Option<f32>,
    /// Movement bits held by touch pads and the joystick this frame (the early input path
    /// keeps them while it reads keys between frames, `early_input.rs`).
    pub touch_bits: u8,
    pending: Option<Act>,
}

impl Default for LocalInput {
    fn default() -> Self {
        LocalInput {
            buttons: 0,
            tap: HoverTap::default(),
            aim: 0,
            aim_dir: Vec2::X,
            wand: 0,
            armed: CastSelection::default(),
            selection_revision: 0,
            charging: None,
            slingshot_power: None,
            touch_bits: 0,
            pending: None,
        }
    }
}

impl LocalInput {
    pub fn spell_armed(&self) -> bool {
        self.armed_slot().is_some()
    }

    pub fn swift_armed(&self) -> bool {
        self.armed == CastSelection::Swift
    }

    pub fn armed_slot(&self) -> Option<u8> {
        match self.armed {
            CastSelection::Spell(slot) => Some(slot),
            _ => None,
        }
    }

    /// A new selection owns only gestures begun after the change. Never consume
    /// movement, the joystick, a pass request or a respawn along with a cast.
    fn select(
        &mut self,
        next: CastSelection,
        revision: u64,
        pointer: &mut Pointer,
        paint: Option<&mut crate::paint::PaintState>,
    ) {
        if self.armed == next && self.selection_revision == revision {
            return;
        }
        self.armed = next;
        self.selection_revision = revision;
        if let CastSelection::Spell(slot) = next {
            self.wand = slot;
        }
        self.charging = None;
        self.slingshot_power = None;
        self.buttons &= !buttons::CHARGE;
        if matches!(
            self.pending,
            Some(Act::Cast { .. } | Act::CastStroke { .. } | Act::Swift { .. })
        ) {
            self.pending = None;
        }
        pointer.abort_slingshot();
        if let Some(paint) = paint {
            paint.cancel();
            paint.paint_mode = false;
            paint.hover_cell = None;
            paint.spec = None;
        }
    }

    fn cast(&mut self, power: u8) {
        self.pending = match self.armed {
            CastSelection::Spell(slot) => Some(Act::Cast { slot, power }),
            CastSelection::Swift => Some(Act::Swift { power: 100 }),
            CastSelection::Disarmed => return,
        };
    }

    fn cancel_actions(&mut self) {
        self.charging = None;
        self.slingshot_power = None;
        self.buttons = 0;
        self.pending = None;
    }

    /// The input for one interactive tick; the pending act goes to exactly one tick.
    pub fn take_tick_input(&mut self) -> TickInput {
        TickInput {
            buttons: self.tap.tick(self.buttons),
            aim: self.aim,
            act: self.pending.take(),
        }
    }

    /// Takes the pending discrete act (a local match routes it through the UI model instead).
    pub fn pending_take(&mut self) -> Option<Act> {
        self.pending.take()
    }

    /// Sets the pending discrete act (e.g. `Act::CastStroke` from `paint.rs`).
    pub fn set_pending(&mut self, act: Act) {
        self.pending = Some(act);
    }

    /// Charge fraction `0..=1` while charging (for the HUD aim arc and staff tip flare).
    pub fn charge(&self) -> Option<f32> {
        self.slingshot_power
            .or_else(|| self.charging.map(|s| (s / FULL_CHARGE_SECS).min(1.0)))
    }
}

/// World-space direction (y up) → binary angle.
pub fn angle_of(dir: Vec2) -> u16 {
    let a = dir.y.atan2(dir.x).rem_euclid(TAU);
    ((a / TAU * 65536.0).round() as u32 % 65536) as u16
}

/// Combines keyboard movement bits with the UI model's held `Role::Hold` touch bits (§7.1).
pub fn combine_held_buttons(keyboard_buttons: u8, model_held: u8) -> u8 {
    keyboard_buttons | model_held
}

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<InputGate>()
            .init_resource::<LocalInput>()
            .add_systems(
                Update,
                (sync_selection, read_input, scripted_cast)
                    .chain()
                    .in_set(crate::game::GameSet::Input),
            );
    }
}

/// UI keys and dock taps run in PreUpdate. Apply their result before either
/// the Brush or the normal release handler can inspect an in-flight gesture.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_selection(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    gate: Res<InputGate>,
    actors: Res<Actors>,
    has_ui: Option<Res<crate::ui_view::input::HitList>>,
    mut paint: Option<ResMut<crate::paint::PaintState>>,
    mut pointer: ResMut<Pointer>,
    mut input: ResMut<LocalInput>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    if has_ui.is_some() {
        let (next, revision) = crate::ui_view::cast_selection();
        input.select(next, revision, &mut pointer, paint.as_deref_mut());
    } else if !gate.keys_captured {
        // Direct simulation / headless play has no HUD to route shortcuts.
        let choice = with_keybinds(false, |binds| {
            if action_just_pressed(binds, KeyAction::Swift, &keys, &mouse) {
                return Some(CastSelection::Swift);
            }
            (0..sim::SLOTS as u8)
                .find(|&slot| {
                    KeyAction::for_spell_slot(slot)
                        .is_some_and(|a| action_just_pressed(binds, a, &keys, &mouse))
                })
                .map(CastSelection::Spell)
        });
        if let Some(choice) = choice {
            let ready = actors.active().is_some_and(|a| match choice {
                CastSelection::Spell(slot) => a.cooldowns[usize::from(slot)] == 0,
                CastSelection::Swift => {
                    a.swift_cooldown == 0
                        && !actors
                            .turn
                            .is_some_and(|t| t.swift_used && t.phase != sim::TurnPhase::Sandbox)
                }
                CastSelection::Disarmed => false,
            });
            let next = if ready {
                choice
            } else {
                CastSelection::Disarmed
            };
            input.select(next, 0, &mut pointer, paint.as_deref_mut());
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn read_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    gate: Res<InputGate>,
    time: Res<Time<Real>>,
    windows: Query<&Window>,
    rig: Res<CameraRig>,
    actors: Res<Actors>,
    has_ui: Option<Res<crate::ui_view::input::HitList>>,
    lab: Option<Res<crate::hub::Lab>>,
    paint: Option<Res<crate::paint::PaintState>>,
    mut pointer: ResMut<Pointer>,
    mut input: ResMut<LocalInput>,
    // Reads `crate::play`'s thread-local turn ownership.
    _main: bevy::ecs::system::NonSendMarker,
) {
    if gate.feedback_captured {
        input.cancel_actions();
        return;
    }
    // When running without `UiViewPlugin` (`--headless` / `--bench`), keep `Pointer::mouse` synced.
    if has_ui.is_none() {
        pointer.sync_mouse(
            windows.iter().next().and_then(Window::cursor_position),
            &mouse,
        );
    }

    let mut b = 0;
    let ui_present = has_ui.is_some();
    let in_lab = lab.as_deref().is_some_and(crate::hub::Lab::active);
    let live_human_turn = if !in_lab && actors.match_generation > 0 {
        crate::play::with_net(|n| n.human_turn()).unwrap_or(false)
    } else {
        true
    };
    let can_aim_local = crate::sprites::is_local_human_turn(&actors, live_human_turn)
        || (live_human_turn
            && actors
                .turn
                .is_some_and(|t| t.phase == sim::TurnPhase::Retreat));
    let can_cast_local = input.armed != CastSelection::Disarmed
        && crate::sprites::is_local_human_turn(&actors, live_human_turn);

    let cancel_pressed = if !gate.keys_captured {
        with_keybinds(ui_present, |binds| {
            if action_pressed(binds, KeyAction::MoveLeft, &keys, &mouse) {
                b |= buttons::LEFT;
            }
            if action_pressed(binds, KeyAction::MoveRight, &keys, &mouse) {
                b |= buttons::RIGHT;
            }
            // Pressed and let go within one frame is still a jump.
            if action_pressed(binds, KeyAction::Hover, &keys, &mouse)
                || action_just_pressed(binds, KeyAction::Hover, &keys, &mouse)
            {
                b |= buttons::HOVER;
            }
            if action_pressed(binds, KeyAction::Down, &keys, &mouse) {
                b |= buttons::DOWN;
            }
            if !in_lab && action_just_pressed(binds, KeyAction::PassTurn, &keys, &mouse) {
                input.pending = Some(Act::EndTurn);
            }
            action_just_pressed(binds, KeyAction::CancelOrPan, &keys, &mouse)
        })
    } else {
        false
    };

    // OR `UiModel::held()` (`Role::Hold` touch pads) and active floating joystick bits into
    // `LocalInput.buttons` (§7.1, Mob-Joystick).
    let model_held = if ui_present {
        crate::ui_view::core::with(|c| c.shell.held())
    } else {
        0
    };
    input.touch_bits = model_held | pointer.joystick_buttons();
    b = combine_held_buttons(b, input.touch_bits) | pointer.hover_tap;
    input.tap.frame(b);

    if in_lab {
        // The workshop accepts movement only. Consume any charge or release
        // here, before it can survive the crossing into the range.
        input.cancel_actions();
        pointer.abort_slingshot();
        let _ = pointer.take_slingshot_release();
        input.buttons = b & !buttons::CHARGE;
        return;
    }

    // Freehand Terrain Paint owns drag/release while a ready Paint spell is selected.
    let paint_mode = paint.as_ref().is_some_and(|p| p.paint_mode);
    if paint_mode {
        input.charging = None;
        input.slingshot_power = None;
        let _ = pointer.take_slingshot_release();
        if !gate.pointer_captured
            && !pointer.touch_active()
            && let (Some(cursor), Some(w)) = (pointer.mouse.pos, actors.active())
        {
            let world = rig.screen_to_world(cursor);
            let from = actors.launch(w);
            let from = cell_to_world(Vec2::new(from.x as f32, from.y as f32), actors.size);
            let d = world - from;
            if d.length_squared() > 1.0 {
                input.aim_dir = d.normalize();
                input.aim = angle_of(input.aim_dir);
            }
        }
        input.buttons = b & !buttons::CHARGE;
        return;
    }

    // Touch pull-back slingshot (mobile spec §3.3) takes priority over desktop mouse while active.
    if let Some(rel) = pointer.take_slingshot_release() {
        if can_cast_local {
            input.aim_dir = rel.aim_dir;
            input.aim = angle_of(rel.aim_dir);
            input.cast(rel.power);
        }
        input.slingshot_power = None;
        input.charging = None;
        b &= !buttons::CHARGE;
    } else if let Some(sling) = pointer.slingshot {
        input.charging = None;
        if can_cast_local
            && !sling.in_deadzone
            && let (Some(dir), Some(pf)) = (sling.aim_dir, sling.power_frac)
        {
            input.aim_dir = dir;
            input.aim = angle_of(dir);
            input.slingshot_power = Some(pf);
            b |= buttons::CHARGE;
        } else {
            input.slingshot_power = None;
            b &= !buttons::CHARGE;
        }
    } else {
        input.slingshot_power = None;

        // Desktop mouse aim & charge (routed through `Pointer::mouse`; suppressed during touch and
        // on non-local turns so bots / remote players never track the local mouse).
        if !pointer.touch_active() {
            if can_aim_local
                && !gate.pointer_captured
                && let (Some(cursor), Some(w)) = (pointer.mouse.pos, actors.active())
            {
                let world = rig.screen_to_world(cursor);
                let from = actors.launch(w);
                let from = cell_to_world(Vec2::new(from.x as f32, from.y as f32), actors.size);
                let d = world - from;
                if d.length_squared() > 1.0 {
                    input.aim_dir = d.normalize();
                    input.aim = angle_of(input.aim_dir);
                }
            }

            if !can_cast_local {
                input.charging = None;
                b &= !buttons::CHARGE;
            } else {
                let (cast_start, cast_held) = with_keybinds(ui_present, |binds| {
                    let mut just = false;
                    let mut held = false;
                    for code in binds.slots(KeyAction::Cast).into_iter().flatten() {
                        if code == "mouse:0" {
                            if !gate.pointer_captured && pointer.mouse.left_just_pressed {
                                just = true;
                            }
                            if pointer.mouse.left_pressed && !pointer.mouse.left_just_released {
                                held = true;
                            }
                        } else if let Some(mb) = input_code_to_mouse(code) {
                            if !gate.pointer_captured && mouse.just_pressed(mb) {
                                just = true;
                            }
                            if mouse.pressed(mb) && !mouse.just_released(mb) {
                                held = true;
                            }
                        } else if let Some(kc) = input_code_to_keycode(code) {
                            if !gate.keys_captured && keys.just_pressed(kc) {
                                just = true;
                            }
                            if keys.pressed(kc) && !keys.just_released(kc) {
                                held = true;
                            }
                        }
                    }
                    (just, held)
                });
                if cast_start && crate::play::live_match_running() {
                    // Live Trial (§2.2): a click casts at once. Power follows the cursor's
                    // distance from the Artificer: 20 % at the feet, 100 % at 180 px or more.
                    let power =
                        pointer
                            .mouse
                            .pos
                            .map_or(live_click_power(LIVE_FULL_POWER_PX), |cursor| {
                                let from = actors.active().map(|w| {
                                    let from = actors.launch(w);
                                    cell_to_world(
                                        Vec2::new(from.x as f32, from.y as f32),
                                        actors.size,
                                    )
                                });
                                live_click(rig.screen_to_world(cursor), from).1
                            });
                    if frame_casts_live_click() {
                        input.cast(power);
                    }
                    input.charging = None;
                    b &= !buttons::CHARGE;
                } else if cast_start {
                    input.charging = Some(0.0);
                }
                if cancel_pressed && input.charging.is_some() {
                    input.charging = None;
                    b &= !buttons::CHARGE;
                } else if let Some(s) = input.charging.as_mut() {
                    *s += time.delta_secs();
                    b |= buttons::CHARGE;
                    if !cast_held {
                        let power =
                            ((*s / FULL_CHARGE_SECS).min(1.0) * 100.0).round().max(1.0) as u8;
                        if !gate.pointer_captured {
                            input.cast(power);
                        }
                        input.charging = None;
                        b &= !buttons::CHARGE;
                    }
                }
            }
        } else if input.charging.is_some() {
            input.charging = None;
            b &= !buttons::CHARGE;
        }
    }

    input.buttons = b;
}

/// `?cast_at=` / `--cast_at`: one scripted cast (for headless screenshots and benches).
fn scripted_cast(
    cfg: Res<crate::config::Config>,
    time: Res<Time<Real>>,
    mut done: Local<bool>,
    mut input: ResMut<LocalInput>,
    has_ui: Option<Res<crate::ui_view::input::HitList>>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let Some(at) = cfg.cast_at else {
        return;
    };
    if *done || time.elapsed_secs() < at {
        return;
    }
    *done = true;
    if has_ui.is_some() {
        crate::ui_view::select_spell(cfg.cast_spell);
        if crate::ui_view::cast_selection().0 != CastSelection::Spell(cfg.cast_spell) {
            return;
        }
    }
    input.aim_dir = Vec2::from_angle(cfg.aim_deg.to_radians());
    input.aim = angle_of(input.aim_dir);
    input.wand = cfg.cast_spell;
    input.armed = CastSelection::Spell(cfg.cast_spell);
    input.cast(85);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_selection_cancels_charges_even_if_same_slot_was_rearmed_this_frame() {
        let mut input = LocalInput {
            buttons: buttons::RIGHT | buttons::CHARGE,
            charging: Some(0.7),
            slingshot_power: Some(0.4),
            pending: Some(Act::Cast { slot: 0, power: 70 }),
            ..Default::default()
        };
        assert!(input.spell_armed());
        let mut pointer = Pointer::default();
        pointer.slingshot_release = Some(crate::pointer::SlingshotRelease {
            aim_dir: Vec2::Y,
            power: 100,
        });
        input.select(CastSelection::Spell(0), 2, &mut pointer, None);
        assert_eq!(input.buttons, buttons::RIGHT);
        assert_eq!(input.charge(), None);
        assert_eq!(input.pending_take(), None);
        assert!(pointer.take_slingshot_release().is_none());
        input.select(CastSelection::Disarmed, 3, &mut pointer, None);
        input.cast(95);
        assert!(!input.spell_armed());
        assert_eq!(input.pending_take(), None);
        input.select(CastSelection::Swift, 4, &mut pointer, None);
        assert!(!input.spell_armed());
        assert_eq!(input.pending_take(), None);
        input.cast(95);
        assert_eq!(input.pending_take(), Some(Act::Swift { power: 100 }));
    }

    #[test]
    fn feedback_drops_held_cast_and_queued_input_but_preserves_selection() {
        let mut input = LocalInput {
            buttons: buttons::CHARGE | buttons::LEFT,
            wand: 2,
            aim: 145,
            charging: Some(0.9),
            slingshot_power: Some(0.5),
            pending: Some(Act::Cast { slot: 2, power: 90 }),
            ..Default::default()
        };
        input.cancel_actions();
        assert_eq!((input.buttons, input.wand, input.aim), (0, 2, 145));
        assert_eq!((input.charging, input.slingshot_power), (None, None));
        assert!(input.pending_take().is_none());
    }

    #[test]
    fn binary_angles() {
        assert_eq!(angle_of(Vec2::X), 0);
        assert_eq!(angle_of(Vec2::Y), 16384);
        assert_eq!(angle_of(-Vec2::X), 32768);
        assert_eq!(angle_of(-Vec2::Y), 49152);
    }

    #[test]
    fn pending_act_goes_to_one_tick() {
        let mut i = LocalInput {
            pending: Some(Act::EndTurn),
            buttons: buttons::LEFT,
            ..default()
        };
        assert_eq!(i.take_tick_input().act, Some(Act::EndTurn));
        let next = i.take_tick_input();
        assert_eq!((next.act, next.buttons), (None, buttons::LEFT));
    }

    #[test]
    fn slingshot_power_drives_charge_and_held_bits_or_into_buttons() {
        let mut i = LocalInput {
            slingshot_power: Some(0.68),
            ..default()
        };
        assert_eq!(i.charge(), Some(0.68));
        i.buttons = combine_held_buttons(buttons::HOVER, buttons::RIGHT);
        assert_eq!(i.take_tick_input().buttons, buttons::HOVER | buttons::RIGHT);
    }

    #[test]
    fn held_touch_buttons_move_active_artificer_in_sim() {
        let data = crate::scene::GameData::load().unwrap();
        let mut init = sim::MatchInit::duel(42, &data.tables);
        init.config.phase_ticks.intro = 2;
        let mut sim = sim::Sim::new(data.tables.clone(), &init).unwrap();
        let mut evs = Vec::new();
        // Advance past TurnIntro into Action.
        for _ in 0..10 {
            sim.tick(TickInput::default(), &mut evs);
            if sim.turn().phase == sim::TurnPhase::Action {
                break;
            }
        }
        assert_eq!(sim.turn().phase, sim::TurnPhase::Action);
        let active = sim.turn().active_artificer.unwrap();
        let start_x = sim
            .artificers()
            .iter()
            .find(|w| w.id == active)
            .unwrap()
            .pos
            .x;

        // Hold RIGHT (+ HOVER) via `combine_held_buttons` into `LocalInput` and tick 30 frames.
        let mut local = LocalInput {
            buttons: combine_held_buttons(0, buttons::RIGHT | buttons::HOVER),
            ..default()
        };
        for _ in 0..30 {
            sim.tick(local.take_tick_input(), &mut evs);
        }
        let end_x = sim
            .artificers()
            .iter()
            .find(|w| w.id == active)
            .unwrap()
            .pos
            .x;
        assert!(
            end_x > start_x,
            "held RIGHT bit must move wizard right ({start_x} -> {end_x})"
        );
    }

    #[test]
    fn joystick_diagonal_matches_keyboard_tick_input_deterministically() {
        let data = crate::scene::GameData::load().unwrap();
        let mut init = sim::MatchInit::duel(42, &data.tables);
        init.config.phase_ticks.intro = 2;
        let mut sim_kb = sim::Sim::new(data.tables.clone(), &init).unwrap();
        let mut sim_joy = sim::Sim::new(data.tables.clone(), &init).unwrap();
        let mut evs = Vec::new();
        for _ in 0..10 {
            sim_kb.tick(TickInput::default(), &mut evs);
            sim_joy.tick(TickInput::default(), &mut evs);
            if sim_kb.turn().phase == sim::TurnPhase::Action {
                break;
            }
        }
        assert_eq!(sim_kb.turn().phase, sim::TurnPhase::Action);
        let active = sim_kb.turn().active_artificer.unwrap();
        let start = sim_kb
            .artificers()
            .iter()
            .find(|w| w.id == active)
            .unwrap()
            .pos;

        let stick = crate::pointer::eval_joystick(
            Vec2::new(80.0, 280.0),
            Vec2::new(80.0 + 32.0, 280.0 - 32.0),
        );
        assert_eq!(stick.buttons, buttons::RIGHT | buttons::HOVER);

        let mut kb_in = LocalInput {
            buttons: buttons::RIGHT | buttons::HOVER,
            ..default()
        };
        let mut joy_in = LocalInput {
            buttons: combine_held_buttons(0, stick.buttons),
            ..default()
        };
        for _ in 0..24 {
            let tk = kb_in.take_tick_input();
            let tj = joy_in.take_tick_input();
            assert_eq!(tk, tj, "joystick TickInput must match keyboard bit-for-bit");
            sim_kb.tick(tk, &mut evs);
            sim_joy.tick(tj, &mut evs);
        }
        assert_eq!(sim_kb.state_hash(), sim_joy.state_hash());
        let end = sim_joy
            .artificers()
            .into_iter()
            .find(|w| w.id == active)
            .unwrap();
        assert!(
            end.pos.x > start.x,
            "diagonal up-right must move right ({} -> {})",
            start.x,
            end.pos.x
        );
        assert!(
            end.hover < 100,
            "diagonal up-right must engage hover jetpack (hover={})",
            end.hover
        );
    }

    #[test]
    fn keybinds_translate_prefixed_key_and_mouse_codes() {
        let mut binds = KeyBinds::defaults();
        let mut keys = ButtonInput::<KeyCode>::default();
        let mut mouse = ButtonInput::<MouseButton>::default();

        // Default MoveLeft ("key:KeyA") and CancelOrPan ("mouse:2").
        keys.press(KeyCode::KeyA);
        mouse.press(MouseButton::Right);
        assert!(action_pressed(&binds, KeyAction::MoveLeft, &keys, &mouse));
        assert!(action_just_pressed(
            &binds,
            KeyAction::MoveLeft,
            &keys,
            &mouse
        ));
        assert!(action_pressed(
            &binds,
            KeyAction::CancelOrPan,
            &keys,
            &mouse
        ));

        // Rebind Swift to ShiftLeft and verify live translation.
        binds
            .rebind(KeyAction::Swift, 0, "key:ShiftLeft".into())
            .unwrap();
        keys.press(KeyCode::ShiftLeft);
        assert!(action_just_pressed(&binds, KeyAction::Swift, &keys, &mouse));
        assert_eq!(
            keycode_to_input(KeyCode::ShiftLeft).as_deref(),
            Some("key:ShiftLeft")
        );
        assert_eq!(
            keycode_to_input(KeyCode::SuperLeft).as_deref(),
            Some("key:MetaLeft")
        );
        assert_eq!(
            mouse_to_input(MouseButton::Right).as_deref(),
            Some("mouse:2")
        );
        assert_eq!(input_code_to_mouse("mouse:0"), Some(MouseButton::Left));
        assert_eq!(input_code_to_keycode("key:Tab"), Some(KeyCode::Tab));
        assert_eq!(input_code_to_keycode("mouse:0"), None);
    }

    #[test]
    fn a_hover_tap_shorter_than_a_tick_or_a_frame_still_reaches_one_tick() {
        let mut tap = HoverTap::default();
        // Down for one frame, no tick in it.
        tap.frame(buttons::HOVER);
        tap.frame(0);
        assert_eq!(tap.tick(0), buttons::HOVER);
        assert_eq!(tap.tick(0), 0, "once");
        // A hold is only what is held.
        tap.frame(buttons::HOVER);
        assert_eq!(tap.tick(buttons::HOVER), buttons::HOVER);
        tap.frame(0);
        assert_eq!(tap.tick(0), 0);
        // A press nobody could use does not go off much later.
        tap.frame(buttons::HOVER);
        for _ in 0..8 {
            tap.frame(0);
        }
        assert_eq!(tap.tick(0), 0);

        // A finger that came and went within one frame.
        let anchor = Vec2::new(100., 300.);
        let mut pointer = Pointer::default();
        let stick = crate::pointer::TouchRole::Joystick {
            anchor,
            current: anchor,
        };
        pointer.note_lift(&stick, anchor);
        assert_eq!(pointer.hover_tap, 0);
        pointer.note_lift(&stick, anchor - Vec2::Y * 40.);
        assert_eq!(pointer.hover_tap, buttons::HOVER);
        pointer.begin_frame();
        assert_eq!(pointer.hover_tap, 0);
        pointer.note_lift(
            &crate::pointer::TouchRole::HoldPad {
                active: vec![ui::ids::HOLD_HUD_TOUCH_HOVER.id()],
            },
            anchor,
        );
        assert_eq!(pointer.hover_tap, buttons::HOVER);
    }
}
