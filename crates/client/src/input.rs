//! Local keyboard and mouse → [`TickInput`] for the active local seat (tech §3.5, CD §5.2).
//!
//! A thin layer: it keeps the held buttons, the aim and at most one pending discrete [`Act`].
//! [`crate::game`] takes one [`TickInput`] per interactive tick. Integration routes the same
//! values through Loopback/RoomCore instead of straight into the local `Sim` (`?input=0`
//! disables the direct feed).
//!
//! | Input | Effect |
//! | :--- | :--- |
//! | A / D, ← / → | walk |
//! | W, Space | hover |
//! | S, ↓ | down (drop through / crouch) |
//! | mouse | aim from the active wizard |
//! | 1–4 | select wand |
//! | hold left button | charge (`CHARGE` bit); release casts the selected wand, Shift = overcast |
//! | Q | swift utility at full power |
//! | Enter | end turn |
//!
//! The UI view (D2) gets first pick: it sets [`InputGate`] in `PreUpdate`, and world input
//! ignores the pointer or keys while captured.

use std::f32::consts::TAU;

use bevy::prelude::*;
use sim::{Act, TickInput, buttons};

use crate::camera::CameraRig;
use crate::game::{Actors, cell_to_world};

/// Set by the UI view every frame (D2): the cursor is over UI (not the world canvas) or a modal
/// is open; a text field has focus or a modal is open.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct InputGate {
    pub pointer_captured: bool,
    pub keys_captured: bool,
}

/// Seconds of held charge for a full-power cast.
const FULL_CHARGE_SECS: f32 = 1.2;

#[derive(Resource, Debug)]
pub struct LocalInput {
    pub buttons: u8,
    /// Binary angle (0 right, 16 384 up).
    pub aim: u16,
    /// Unit aim vector in world space (y up), for the camera look-ahead and the staff sprite.
    pub aim_dir: Vec2,
    /// Selected wand `0..=3`.
    pub wand: u8,
    /// Seconds the cast button has been held, while charging.
    pub charging: Option<f32>,
    pending: Option<Act>,
}

impl Default for LocalInput {
    fn default() -> Self {
        LocalInput {
            buttons: 0,
            aim: 0,
            aim_dir: Vec2::X,
            wand: 0,
            charging: None,
            pending: None,
        }
    }
}

impl LocalInput {
    /// The input for one interactive tick; the pending act goes to exactly one tick.
    pub fn take_tick_input(&mut self) -> TickInput {
        TickInput {
            buttons: self.buttons,
            aim: self.aim,
            act: self.pending.take(),
        }
    }

    /// Takes the pending discrete act (a local match routes it through the UI model instead).
    pub fn pending_take(&mut self) -> Option<Act> {
        self.pending.take()
    }

    /// Charge fraction `0..=1` while charging (for the HUD aim arc).
    pub fn charge(&self) -> Option<f32> {
        self.charging.map(|s| (s / FULL_CHARGE_SECS).min(1.0))
    }
}

/// World-space direction (y up) → binary angle.
pub fn angle_of(dir: Vec2) -> u16 {
    let a = dir.y.atan2(dir.x).rem_euclid(TAU);
    ((a / TAU * 65536.0).round() as u32 % 65536) as u16
}

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<InputGate>()
            .init_resource::<LocalInput>()
            .add_systems(
                Update,
                (read_input, scripted_cast)
                    .chain()
                    .in_set(crate::game::GameSet::Input),
            );
    }
}

#[allow(clippy::too_many_arguments)]
fn read_input(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    gate: Res<InputGate>,
    time: Res<Time<Real>>,
    windows: Query<&Window>,
    rig: Res<CameraRig>,
    actors: Res<Actors>,
    mut input: ResMut<LocalInput>,
) {
    let mut b = 0;
    if !gate.keys_captured {
        let held = |ks: &[KeyCode]| ks.iter().any(|k| keys.pressed(*k));
        if held(&[KeyCode::KeyA, KeyCode::ArrowLeft]) {
            b |= buttons::LEFT;
        }
        if held(&[KeyCode::KeyD, KeyCode::ArrowRight]) {
            b |= buttons::RIGHT;
        }
        if held(&[KeyCode::KeyW, KeyCode::Space]) {
            b |= buttons::HOVER;
        }
        if held(&[KeyCode::KeyS, KeyCode::ArrowDown]) {
            b |= buttons::DOWN;
        }
        for (i, k) in [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
        ]
        .into_iter()
        .enumerate()
        {
            if keys.just_pressed(k) {
                input.wand = i as u8;
            }
        }
        if keys.just_pressed(KeyCode::KeyQ) {
            input.pending = Some(Act::Swift { power: 100 });
        }
        if keys.just_pressed(KeyCode::Enter) {
            input.pending = Some(Act::EndTurn);
        }
    }

    // Aim: from the active wizard towards the cursor.
    if !gate.pointer_captured
        && let (Some(cursor), Some(w)) = (
            windows.iter().next().and_then(Window::cursor_position),
            actors.active(),
        )
    {
        let world = rig.screen_to_world(cursor);
        let from = cell_to_world(Vec2::new(w.pos.x as f32, w.pos.y as f32), actors.size);
        let d = world - from;
        if d.length_squared() > 1.0 {
            input.aim_dir = d.normalize();
            input.aim = angle_of(input.aim_dir);
        }
    }

    // Charge and cast.
    let start = !gate.pointer_captured && mouse.just_pressed(MouseButton::Left);
    if start {
        input.charging = Some(0.0);
    }
    if let Some(s) = input.charging.as_mut() {
        *s += time.delta_secs();
        b |= buttons::CHARGE;
        if mouse.just_released(MouseButton::Left) || !mouse.pressed(MouseButton::Left) {
            let power = ((*s / FULL_CHARGE_SECS).min(1.0) * 100.0).round().max(1.0) as u8;
            let overcast = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
            input.pending = Some(Act::Cast {
                wand: input.wand,
                power,
                overcast,
            });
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
) {
    let Some(at) = cfg.cast_at else {
        return;
    };
    if *done || time.elapsed_secs() < at {
        return;
    }
    *done = true;
    input.aim_dir = Vec2::from_angle(cfg.aim_deg.to_radians());
    input.aim = angle_of(input.aim_dir);
    input.wand = cfg.cast_wand;
    input.pending = Some(Act::Cast {
        wand: input.wand,
        power: 85,
        overcast: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
