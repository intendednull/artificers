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
//! | A / D, ← / →, `hold.hud.touch.left\|right` | walk |
//! | W, Space, `hold.hud.touch.hover` | hover |
//! | S, ↓ | down (drop through / crouch) |
//! | mouse / touch slingshot | aim from the active artificer |
//! | 1–4 | select spell |
//! | hold left button / pull-back slingshot | charge (`CHARGE` bit); release casts selected spell |
//! | Q | swift utility at full power |
//! | Enter | end turn |
//!
//! The UI view (D2) gets first pick: it sets [`InputGate`] in `PreUpdate`, routes mouse and
//! multi-touch through [`crate::pointer::Pointer`], and world input ignores captured controls.

use std::f32::consts::TAU;

use bevy::prelude::*;
use sim::{Act, TickInput, buttons};

use crate::camera::CameraRig;
use crate::game::{Actors, cell_to_world};
use crate::pointer::Pointer;

/// Set by the UI view every frame (D2): the cursor is over UI (not the world canvas) or a modal
/// is open; a text field has focus or a modal is open.
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct InputGate {
    pub pointer_captured: bool,
    pub keys_captured: bool,
}

/// Seconds of held charge for a full-power desktop cast.
const FULL_CHARGE_SECS: f32 = 1.2;

#[derive(Resource, Debug)]
pub struct LocalInput {
    pub buttons: u8,
    /// Binary angle (0 right, 16 384 up).
    pub aim: u16,
    /// Unit aim vector in world space (y up), for the camera look-ahead and the staff sprite.
    pub aim_dir: Vec2,
    /// Selected spell `0..=3`.
    pub wand: u8,
    /// Seconds the desktop cast button has been held, while charging.
    pub charging: Option<f32>,
    /// Instant pull-distance power fraction (`0.05..=1.0`) while a touch slingshot is pulled
    /// outside the 16 px deadzone (mobile spec §3.3).
    pub slingshot_power: Option<f32>,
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
            slingshot_power: None,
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
    has_ui: Option<Res<crate::ui_view::input::HitList>>,
    mut pointer: ResMut<Pointer>,
    mut input: ResMut<LocalInput>,
) {
    // When running without `UiViewPlugin` (`--headless` / `--bench`), keep `Pointer::mouse` synced.
    if has_ui.is_none() {
        pointer.sync_mouse(
            windows.iter().next().and_then(Window::cursor_position),
            &mouse,
        );
    }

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

    // OR `UiModel::held()` (`Role::Hold` touch movement pads) into `LocalInput.buttons` (§7.1).
    if has_ui.is_some() {
        let held = crate::ui_view::core::with(|c| c.shell.held());
        b = combine_held_buttons(b, held);
    }

    // Touch pull-back slingshot (mobile spec §3.3) takes priority over desktop mouse while active.
    if let Some(rel) = pointer.take_slingshot_release() {
        input.aim_dir = rel.aim_dir;
        input.aim = angle_of(rel.aim_dir);
        input.slingshot_power = None;
        input.charging = None;
        input.pending = Some(Act::Cast {
            slot: input.wand,
            power: rel.power,
        });
        b &= !buttons::CHARGE;
    } else if let Some(sling) = pointer.slingshot {
        input.charging = None;
        if !sling.in_deadzone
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

        // Desktop mouse aim & charge (routed through `Pointer::mouse`; suppressed during touch).
        if !pointer.touch_active() {
            if !gate.pointer_captured
                && let (Some(cursor), Some(w)) = (pointer.mouse.pos, actors.active())
            {
                let world = rig.screen_to_world(cursor);
                let from = cell_to_world(Vec2::new(w.pos.x as f32, w.pos.y as f32), actors.size);
                let d = world - from;
                if d.length_squared() > 1.0 {
                    input.aim_dir = d.normalize();
                    input.aim = angle_of(input.aim_dir);
                }
            }

            let start = !gate.pointer_captured && pointer.mouse.left_just_pressed;
            if start {
                input.charging = Some(0.0);
            }
            if let Some(s) = input.charging.as_mut() {
                *s += time.delta_secs();
                b |= buttons::CHARGE;
                if pointer.mouse.left_just_released || !pointer.mouse.left_pressed {
                    let power = ((*s / FULL_CHARGE_SECS).min(1.0) * 100.0).round().max(1.0) as u8;
                    input.pending = Some(Act::Cast {
                        slot: input.wand,
                        power,
                    });
                    input.charging = None;
                    b &= !buttons::CHARGE;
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
    input.wand = cfg.cast_spell;
    input.pending = Some(Act::Cast {
        slot: input.wand,
        power: 85,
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
}
