//! Live Trial pick-anywhere respawn (`lives-spec.md` §6, operator ruling 2026-12-20).
//!
//! While the local Artificer is down and its pick window is open, a click (desktop) or a tap on
//! the open arena (touch) sends `Act::Respawn` at that cell. The sim snaps the pick, so the client
//! only draws a ghost where [`sim::Sim::respawn_snap`] would put it: cyan when the spot is valid,
//! red when nothing within snap range is. The selection click never casts: casting needs a
//! standing Artificer, and the press is spent by the time the Artificer stands.

use bevy::prelude::*;

use crate::camera::CameraRig;
use crate::game::{Actors, GameSet, cell_to_world};
use crate::input::InputGate;
use crate::pointer::Pointer;

/// A camera reading: centre, pixels per cell, viewport.
type CameraView = (Vec2, f32, Vec2);
/// Picks sent: count, last screen point, last cell.
type PicksSent = (u32, Option<Vec2>, Option<(u16, u16)>);

thread_local! {
    /// The camera this frame: `(centre, pixels per cell, viewport)`, for the game bridge, so a
    /// browser walk can aim a pick at a chosen cell and see the view fit the arena.
    static PICK_VIEW: std::cell::Cell<Option<CameraView>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// Picks this tab has sent, for the game bridge: `(count, last screen point, last cell)`.
    static PICKS_SENT: std::cell::Cell<PicksSent> =
        const { std::cell::Cell::new((0, None, None)) };
}

/// Picks this tab has sent (see [`PICKS_SENT`]).
pub(crate) fn picks_sent() -> PicksSent {
    PICKS_SENT.with(std::cell::Cell::get)
}

/// The camera this frame (see [`PICK_VIEW`]).
pub(crate) fn pick_view() -> Option<CameraView> {
    PICK_VIEW.with(std::cell::Cell::get)
}

/// Above Artificers and projectiles, below on-screen text.
const Z_GHOST: f32 = 12.0;
const VALID: Color = Color::srgba(0.35, 0.95, 1.0, 0.55);
const BLOCKED: Color = Color::srgba(1.0, 0.3, 0.25, 0.45);

pub struct RespawnPickPlugin;

impl Plugin for RespawnPickPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, pick.after(GameSet::Input).before(GameSet::Tick));
    }
}

#[derive(Component)]
struct Ghost;

/// The ghost's centre for feet at `(x, y)`, in cell coordinates (the hitbox is placed with its
/// bottom row on the feet, as `place_live_respawn` does).
fn ghost_centre(feet: (u16, u16)) -> Vec2 {
    Vec2::new(
        f32::from(feet.0),
        f32::from(feet.1) - (f32::from(sim::ARTIFICER_H) - 1.0) / 2.0,
    )
}

#[allow(clippy::too_many_arguments)]
fn pick(
    mut commands: Commands,
    gate: Res<InputGate>,
    rig: Res<CameraRig>,
    actors: Res<Actors>,
    mut pointer: ResMut<Pointer>,
    mut ghost: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<Ghost>>,
    // Reads `crate::play`'s thread-local match.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let tap = pointer.arena_tap.take();
    let open = crate::play::with_net(|n| n.local_pick()).flatten();
    PICK_VIEW.with(|v| v.set(Some((rig.center, rig.ppc, rig.view))));
    let Some(me) = open else {
        for (_, _, mut vis) in &mut ghost {
            *vis = Visibility::Hidden;
        }
        return;
    };
    let size = actors.size;
    let to_cell = |screen: Vec2| {
        rig.screen_to_cell(screen, size)
            .and_then(|c| Some((u16::try_from(c.x).ok()?, u16::try_from(c.y).ok()?)))
    };

    // A desktop click or a touch tap drops in at once.
    let click =
        (!gate.pointer_captured && pointer.mouse.left_just_pressed && !pointer.touch_active())
            .then_some(pointer.mouse.pos)
            .flatten();
    if let Some(screen) = tap.or(click) {
        let cell = to_cell(screen);
        if let Some(cell) = cell {
            crate::play::with_net(|n| n.queue_respawn(cell.0, cell.1));
        }
        PICKS_SENT.with(|p| {
            let (n, ..) = p.get();
            p.set((n + 1, Some(screen), cell));
        });
    }

    // The ghost follows the mouse; on touch it marks the last tap until the drop lands.
    let aim = if pointer.touch_active() {
        tap
    } else {
        pointer.mouse.pos
    };
    let snap = aim.and_then(to_cell).map(|(x, y)| {
        let snapped =
            crate::play::with_net(|n| n.sim().and_then(|s| s.respawn_snap(me, x, y))).flatten();
        (snapped.unwrap_or((x, y)), snapped.is_some())
    });
    let Some((feet, valid)) = snap else {
        for (_, _, mut vis) in &mut ghost {
            *vis = Visibility::Hidden;
        }
        return;
    };
    let p = cell_to_world(ghost_centre(feet), size);
    let color = if valid { VALID } else { BLOCKED };
    let box_size = Vec2::new(f32::from(sim::ARTIFICER_W), f32::from(sim::ARTIFICER_H));
    if let Ok((mut sprite, mut tf, mut vis)) = ghost.single_mut() {
        sprite.color = color;
        tf.translation = Vec3::new(p.x.round(), p.y.round(), Z_GHOST);
        *vis = Visibility::Inherited;
    } else {
        commands.spawn((
            Ghost,
            Sprite {
                color,
                custom_size: Some(box_size),
                ..default()
            },
            Transform::from_xyz(p.x.round(), p.y.round(), Z_GHOST),
            Visibility::Inherited,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghost_sits_on_the_feet_like_the_sim_placement() {
        // `place_live_respawn`: top row = feet.y - (H - 1), so the hitbox spans up from the feet.
        let c = ghost_centre((100, 200));
        let top = 200.0 - (f32::from(sim::ARTIFICER_H) - 1.0);
        assert_eq!(c.x, 100.0);
        assert!((c.y - (top + 200.0) / 2.0).abs() < f32::EPSILON);
    }
}
