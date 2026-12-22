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
        app.add_systems(
            Update,
            (
                pick.after(GameSet::Input).before(GameSet::Tick),
                say_refused.after(GameSet::Tick),
            ),
        );
    }
}

#[derive(Component)]
struct Ghost;

/// Shown where the player clicked when the room refuses the spot. The prompt stays open.
const REFUSED: &str = "Not safe there";

/// Screen position (centred, y up) of the message for a pick at `cell`: over the ghost's head,
/// and inside the view clear of the HUD's top row.
fn refused_at(cell: (u16, u16), size: (u16, u16), rig: &CameraRig) -> Vec2 {
    let at = (cell_to_world(ghost_centre(cell), size) - rig.center) * rig.ppc;
    let limit = (rig.view * 0.5 - Vec2::new(70., 66.)).max(Vec2::ZERO);
    let over = f32::from(sim::ARTIFICER_H) / 2. * rig.ppc + 14.;
    (at + Vec2::Y * over).clamp(-limit, limit).round()
}

fn say_refused(
    mut commands: Commands,
    mut label: Local<Option<Entity>>,
    rig: Res<CameraRig>,
    actors: Res<Actors>,
    fonts: Res<crate::fonts::Fonts>,
    // Reads `crate::play`'s thread-local match.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let refused = crate::play::with_net(|n| n.refused_pick()).flatten();
    let Some(cell) = refused else {
        if let Some(label) = *label {
            commands.entity(label).insert(Visibility::Hidden);
        }
        return;
    };
    let label = *label.get_or_insert_with(|| {
        let amber = Color::Srgba(Srgba::hex(crate::juice::AMBER).unwrap_or(Srgba::WHITE));
        crate::juice::spawn_text(&mut commands, REFUSED, &fonts.body, 16., amber, 1.5).0
    });
    let at = refused_at(cell, actors.size, &rig);
    commands.entity(label).insert((
        Transform::from_translation(at.extend(Z_GHOST + 1.)),
        Visibility::Inherited,
    ));
}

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

    #[test]
    fn a_refused_pick_is_explained_beside_it_until_it_is_answered() {
        let mut core = crate::ui_view::core::Core::with_mode(crate::play::Mode::Real);
        crate::play::tests::quick_duel(&mut core, 0);
        for view in [Vec2::new(800., 360.), Vec2::new(1280., 720.)] {
            let mut app = App::new();
            app.init_resource::<Assets<Font>>();
            let fonts =
                crate::fonts::Fonts::add(&mut app.world_mut().resource_mut::<Assets<Font>>());
            let mut actors = Actors::default();
            actors.size = (512, 288);
            app.insert_resource(fonts)
                .insert_resource(actors)
                .insert_resource(CameraRig::for_test(Vec2::ZERO, 1.25, view))
                .add_systems(Update, say_refused);
            let said = |app: &mut App| {
                app.update();
                let world = app.world_mut();
                let mut texts = world.query::<(&Text2d, &ChildOf)>();
                let root = texts
                    .iter(world)
                    .find(|(text, _)| text.0 == "Not safe there")
                    .map(|(_, parent)| parent.parent())?;
                let shown = *world.get::<Visibility>(root)? != Visibility::Hidden;
                shown.then(|| world.get::<Transform>(root).unwrap().translation.truncate())
            };
            assert_eq!(said(&mut app), None);
            for cell in [(256, 144), (2, 2), (510, 286)] {
                crate::play::with_net(|n| n.refuse_pick_at(cell));
                let at = said(&mut app).expect("the message");
                assert!(at.x.abs() <= view.x / 2. - 60. && at.y.abs() <= view.y / 2. - 60.);
            }
            // Over the head of the ghost at the middle of the map.
            crate::play::with_net(|n| n.refuse_pick_at((256, 144)));
            let at = said(&mut app).unwrap();
            assert!(at.x.abs() < 4. && (10. ..60.).contains(&at.y), "{at}");
            crate::play::with_net(|n| n.forget_pick_answers());
            assert_eq!(said(&mut app), None);
        }
    }
}
