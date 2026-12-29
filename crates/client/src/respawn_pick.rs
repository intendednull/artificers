//! Live Trial pick-anywhere respawn (`lives-spec.md` §6, operator ruling 2026-12-20).
//!
//! While the local Artificer is down and its pick window is open, a click (desktop) or a tap on
//! the open arena (touch) sends `Act::Respawn` at that cell. The sim snaps the pick, so the client
//! only draws a ghost where [`sim::Sim::respawn_snap`] would put it: cyan when the spot is valid,
//! red when nothing within snap range is. The selection click never casts: casting needs a
//! standing Artificer, and the press is spent by the time the Artificer stands.

use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;

use crate::camera::CameraRig;
use crate::game::{Actors, GameSet, cell_to_world};
use crate::input::InputGate;
use crate::pointer::Pointer;

/// A camera reading: centre, pixels per cell, viewport.
type CameraView = (Vec2, f32, Vec2);
/// Registered clicks or taps. The game bridge reports actual send attempts separately.
type PicksSent = (u32, Option<Vec2>, Option<(u16, u16)>);

thread_local! {
    /// The camera this frame: `(centre, pixels per cell, viewport)`, for the game bridge, so a
    /// browser walk can aim a pick at a chosen cell and see the view fit the arena.
    static PICK_VIEW: std::cell::Cell<Option<CameraView>> = const { std::cell::Cell::new(None) };
}

thread_local! {
    /// Picks this tab has registered, for the game bridge: `(count, last screen point, last cell)`.
    static PICKS_SENT: std::cell::Cell<PicksSent> =
        const { std::cell::Cell::new((0, None, None)) };
}

thread_local! {
    /// The window rectangle of the message on a refused pick, for the game bridge.
    static REFUSED_AT: std::cell::Cell<Option<Rect>> = const { std::cell::Cell::new(None) };
}

/// Where the message on a refused pick is drawn (see [`REFUSED_AT`]).
pub(crate) fn refused_box() -> Option<Rect> {
    REFUSED_AT.with(std::cell::Cell::get)
}

/// Picks this tab has registered (see [`PICKS_SENT`]).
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
                (watch_idle, pick)
                    .chain()
                    .after(GameSet::Input)
                    .before(GameSet::Tick),
                say_refused.after(GameSet::Tick),
                suggest.after(GameSet::Camera).after(pick),
            ),
        );
    }
}

#[derive(Component)]
pub(crate) struct Ghost;

/// Shown where the player clicked when the room refuses the spot. The prompt stays open.
const REFUSED: &str = "Not safe there";

/// Half the message's size with a little air, in screen pixels.
const REFUSED_HALF: Vec2 = Vec2::new(66., 14.);

/// Screen position (centred, y up) of the message for a pick at `cell`: over the ghost's head,
/// or the nearest place straight up, down or across from there that no HUD panel covers. On
/// desktop the bottom of the map lies behind the spell dock.
fn refused_at(cell: (u16, u16), size: (u16, u16), rig: &CameraRig, hud: &[Rect]) -> Vec2 {
    let at = (cell_to_world(ghost_centre(cell), size) - rig.center) * rig.ppc;
    let half = rig.view * 0.5;
    let limit = (half - REFUSED_HALF - 4.).max(Vec2::ZERO);
    let over = f32::from(sim::ARTIFICER_H) / 2. * rig.ppc + 14.;
    let at = (at + Vec2::Y * over).clamp(-limit, limit);
    clear_of(at, limit, &on_screen(hud, rig.view, REFUSED_HALF)).round()
}

/// Window rectangles in screen coordinates (centred, y up), grown by half a message, so that
/// they say where its middle may not be.
pub(crate) fn on_screen(hud: &[Rect], view: Vec2, message: Vec2) -> Vec<Rect> {
    let half = view * 0.5;
    hud.iter()
        .map(|r| Rect {
            min: Vec2::new(r.min.x - half.x, half.y - r.max.y) - message,
            max: Vec2::new(r.max.x - half.x, half.y - r.min.y) + message,
        })
        .collect()
}

/// `at`, or the nearest place within `limit` that none of `panels` covers.
pub(crate) fn clear_of(at: Vec2, limit: Vec2, panels: &[Rect]) -> Vec2 {
    // The panels' edges are where a covered message can first be read.
    let covered = |p: Vec2| {
        panels
            .iter()
            .any(|r| p.x > r.min.x && p.x < r.max.x && p.y > r.min.y && p.y < r.max.y)
    };
    if !covered(at) {
        return at;
    }
    // Only what is near can offer the nearest free place.
    let near: Vec<&Rect> = panels
        .iter()
        .filter(|r| at.distance(at.clamp(r.min, r.max)) < 260.)
        .collect();
    let edges = |lo: fn(&Rect) -> f32, hi: fn(&Rect) -> f32, own: f32| -> Vec<f32> {
        near.iter()
            .flat_map(|r| [lo(r), hi(r)])
            .chain([own])
            .collect()
    };
    let (xs, ys) = (
        edges(|r| r.min.x, |r| r.max.x, at.x),
        edges(|r| r.min.y, |r| r.max.y, at.y),
    );
    let beside = xs
        .iter()
        .flat_map(|&x| ys.iter().map(move |&y| Vec2::new(x, y)));
    core::iter::once(at)
        .chain(beside.filter(|p| p.abs().cmple(limit).all()))
        .filter(|&p| !covered(p))
        .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))
        .unwrap_or(at)
}

/// Every HUD node on screen but the arena itself, in window pixels.
pub(crate) fn hud_panels(skip_notices: bool) -> Vec<Rect> {
    crate::ui_view::core::with(|c| {
        c.bounds
            .iter()
            .filter(|(id, _)| {
                **id != ui::ids::CANVAS_HUD_WORLD.id()
                    && !id.as_str().starts_with("screen.")
                    && !(skip_notices && id.as_str().starts_with("toast."))
            })
            .map(|(_, r)| Rect {
                min: Vec2::new(r.x as f32, r.y as f32),
                max: Vec2::new((r.x + r.w) as f32, (r.y + r.h) as f32),
            })
            .filter(|r| r.width() > 0. && r.height() > 0.)
            .collect()
    })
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
        REFUSED_AT.with(|r| r.set(None));
        if let Some(label) = *label {
            commands.entity(label).insert(Visibility::Hidden);
        }
        return;
    };
    let label = *label.get_or_insert_with(|| {
        let amber = Color::Srgba(Srgba::hex(crate::juice::AMBER).unwrap_or(Srgba::WHITE));
        crate::juice::spawn_text(&mut commands, REFUSED, &fonts.body, 16., amber, 1.5).0
    });
    let at = refused_at(cell, actors.size, &rig, &hud_panels(false));
    let middle = Vec2::new(rig.view.x / 2. + at.x, rig.view.y / 2. - at.y);
    REFUSED_AT.with(|r| r.set(Some(Rect::from_center_half_size(middle, REFUSED_HALF))));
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

/// Whether the player did anything this frame. A key that stays down counts for as long as it is
/// held, and so do a finger and a mouse button. The game knows no gamepads.
fn did_anything(
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
    scrolled: bool,
    moved: bool,
    touches: &Touches,
) -> bool {
    keys.get_pressed().next().is_some()
        || keys.get_just_released().next().is_some()
        || mouse.get_pressed().next().is_some()
        || mouse.get_just_released().next().is_some()
        || scrolled
        || moved
        || touches.iter().next().is_some()
        || touches.any_just_released()
}

/// Tells the match on every drawn frame whether its player is doing anything. Knocked out, whoever
/// isn't gets dropped in.
fn watch_idle(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    touches: Res<Touches>,
    pointer: Res<Pointer>,
    mut last: Local<Option<Vec2>>,
    // Reads `crate::play`'s thread-local match.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let moved = pointer.mouse.pos != *last;
    *last = pointer.mouse.pos;
    let acted = did_anything(&keys, &mouse, scroll.delta != Vec2::ZERO, moved, &touches);
    crate::play::with_net(|n| n.watch_idle(acted));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pick(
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
    let desktop =
        crate::ui_view::core::with(|c| c.shell.model.layout() != ui::LayoutMode::CompactTouch);
    let aim = if !desktop || pointer.touch_active() {
        tap
    } else {
        pointer.mouse.pos
    };
    // While the page is about to drop in a player who does nothing, it marks that place instead.
    let place = desktop
        .then(|| crate::play::with_net(|n| n.drop_place()).flatten())
        .flatten();
    let aimed = aim.filter(|_| place.is_none()).and_then(to_cell);
    let aimed = aimed.map(|(x, y)| {
        let snapped =
            crate::play::with_net(|n| n.sim().and_then(|s| s.respawn_snap(me, x, y))).flatten();
        (snapped.unwrap_or((x, y)), snapped.is_some())
    });
    let Some((feet, valid)) = place.map(|p| (p, true)).or(aimed) else {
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

type Feet = (u16, u16);
type Support = [Option<(u16, sim::MatId)>; sim::ARTIFICER_W as usize];

/// The first surface below each column of the body. Suggested feet can be
/// above the floor, so even a still-legal pick can lose its footing.
fn support(sim: &sim::Sim, (x, y): Feet) -> Support {
    let (w, h) = sim.size();
    std::array::from_fn(|i| {
        let col = usize::from(x) + i - usize::from(sim::ARTIFICER_W) / 2;
        (y + 1..h.min(y + 41)).find_map(|row| {
            let mat = sim.cells()[usize::from(row) * usize::from(w) + col].mat;
            sim.tables()
                .mat(mat)
                .filter(|m| matches!(m.phase, sim::Phase::Solid | sim::Phase::Powder))
                .map(|_| (row, mat))
        })
    })
}

#[derive(Component)]
pub(crate) struct LandingOutline;

#[derive(Default)]
struct Suggestion {
    window: Option<(u64, sim::ArtificerId, u32)>,
    sent: u32,
    spot: Option<(Feet, Support)>,
    drawn: Option<(Entity, Feet)>,
}

impl Suggestion {
    /// Retire a suggestion for the rest of this pick window. Never chase the
    /// player's finger with a different spot when the first one goes away.
    fn update(
        &mut self,
        window: (u64, sim::ArtificerId, u32),
        tapped: bool,
        first: impl FnOnce() -> Option<(Feet, Support)>,
        valid: impl FnOnce(Feet, &Support) -> bool,
    ) -> Option<Feet> {
        if self.window != Some(window) {
            self.window = Some(window);
            self.spot = if tapped { None } else { first() };
        }
        let (feet, ground) = self.spot.as_ref()?;
        if tapped || !valid(*feet, ground) {
            self.spot = None;
            return None;
        }
        Some(*feet)
    }
}

/// Room for the whole outline, in the same centred coordinates as the HUD.
fn landing_room(view: Vec2, ppc: f32, safe: crate::shell::SafeAreaInsets) -> Rect {
    let pad = Vec2::splat(10. * ppc);
    Rect {
        min: -view * 0.5 + Vec2::new(safe.left, safe.bottom) + pad,
        max: view * 0.5 - Vec2::new(safe.right, safe.top) - pad,
    }
}

/// Live Trial and Crown Hunt use the same pick window. This is only a
/// drawing: it neither queues a choice nor changes the idle drop.
fn suggest(
    mut commands: Commands,
    mut guide: Local<Suggestion>,
    actors: Res<Actors>,
    rig: Res<CameraRig>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let sent = picks_sent().0;
    let tapped = guide.sent != sent;
    guide.sent = sent;
    let phone = crate::ui_view::core::with(|c| {
        (c.shell.model.layout() == ui::LayoutMode::CompactTouch).then_some(c.safe_area)
    });
    let at = phone.and_then(|safe| {
        crate::play::with_net(|n| {
            let me = n.local_pick()?;
            let sim = n.sim()?;
            let deadline = sim
                .tick_count()
                .saturating_add(u32::from(sim.live_life(me)?.down));
            guide.update(
                (actors.match_generation, me, deadline),
                tapped,
                || {
                    let mut spots = Vec::new();
                    sim.respawn_spots(me, &mut spots);
                    let hud = on_screen(&hud_panels(false), rig.view, Vec2::splat(10. * rig.ppc));
                    let room = landing_room(rig.view, rig.ppc, safe);
                    let (feet, _) = spots
                        .iter()
                        .map(|s| {
                            let feet = (s.x, s.y);
                            let p = cell_to_world(ghost_centre(feet), sim.size());
                            (feet, (p - rig.center) * rig.ppc)
                        })
                        .filter(|(_, p)| room.contains(*p))
                        .min_by_key(|(_, p)| hud.iter().any(|r| r.contains(*p)))?;
                    Some((feet, support(sim, feet)))
                },
                |feet, ground| sim.respawn_ok(me, feet.0, feet.1) && support(sim, feet) == *ground,
            )
        })
        .flatten()
    });
    if let Some((e, old)) = guide.drawn {
        if at == Some(old) {
            return;
        }
        commands.entity(e).despawn();
        guide.drawn = None;
    }
    let Some(feet) = at else {
        return;
    };
    let p = cell_to_world(ghost_centre(feet), actors.size);
    let e = commands
        .spawn((
            LandingOutline,
            Transform::from_xyz(p.x, p.y, Z_GHOST),
            Visibility::Inherited,
        ))
        .with_children(|root| {
            let ink = Color::srgba(0.48, 0.96, 0.9, 0.84);
            let w = f32::from(sim::ARTIFICER_W);
            let h = f32::from(sim::ARTIFICER_H);
            for sign in [-1., 1.] {
                for (x, y, size) in [
                    (sign * w * 0.5, 0., Vec2::new(1., h - 1.)),
                    (0., sign * h * 0.5, Vec2::new(w + 1., 1.)),
                ] {
                    root.spawn((Sprite::from_color(ink, size), Transform::from_xyz(x, y, 0.)));
                }
            }
        })
        .id();
    guide.drawn = Some((e, feet));
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn a_touch_suggestion_clears_the_cutouts_on_both_sides_and_below() {
        let safe = crate::shell::SafeAreaInsets {
            left: 59.,
            right: 59.,
            bottom: 16.,
            top: 0.,
        };
        let room = landing_room(Vec2::new(640., 360.), 1.25, safe);
        // The farthest spot on The Drowned Apothecary landed at x=612.
        for x in [-292., 292.] {
            assert!(!room.contains(Vec2::new(x, 25.)));
        }
        assert!(!room.contains(Vec2::new(0., -159.)));
        assert!(room.contains(Vec2::new(235., -110.)));
    }

    #[test]
    fn a_touch_suggestion_stays_gone_after_a_tap_or_changed_ground() {
        let mut guide = Suggestion::default();
        let mut window = (1, sim::ArtificerId(1), 730);
        let feet = (100, 120);
        let first = || Some((feet, [None; sim::ARTIFICER_W as usize]));
        for tapped in [true, false] {
            assert_eq!(guide.update(window, false, first, |_, _| true), Some(feet));
            assert_eq!(guide.update(window, tapped, first, |_, _| tapped), None);
            assert_eq!(guide.update(window, false, first, |_, _| true), None);
            window.2 += 600;
        }
        assert_eq!(guide.update(window, true, first, |_, _| true), None);
    }

    /// Every way of doing something counts, and a held key goes on counting without a new press.
    #[test]
    fn keys_buttons_the_wheel_the_pointer_and_fingers_all_count_as_doing_something() {
        let (mut keys, mut mouse) = (ButtonInput::default(), ButtonInput::default());
        let none = Touches::default();
        assert!(!did_anything(&keys, &mouse, false, false, &none));
        assert!(did_anything(&keys, &mouse, true, false, &none), "the wheel");
        assert!(did_anything(&keys, &mouse, false, true, &none), "moved");
        keys.press(KeyCode::KeyD);
        assert!(did_anything(&keys, &mouse, false, false, &none), "pressed");
        keys.clear();
        assert!(did_anything(&keys, &mouse, false, false, &none), "held");
        keys.release(KeyCode::KeyD);
        assert!(did_anything(&keys, &mouse, false, false, &none), "let go");
        keys.clear();
        assert!(!did_anything(&keys, &mouse, false, false, &none));
        mouse.press(MouseButton::Left);
        mouse.clear();
        assert!(
            did_anything(&keys, &mouse, false, false, &none),
            "a button held"
        );

        // A finger, from the moment it lands until it lifts.
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin);
        let window = app.world_mut().spawn_empty().id();
        let mut finger = |phase: Option<bevy::input::touch::TouchPhase>| {
            if let Some(phase) = phase {
                app.world_mut()
                    .write_message(bevy::input::touch::TouchInput {
                        phase,
                        position: Vec2::new(100., 100.),
                        window,
                        force: None,
                        id: 1,
                    });
            }
            app.update();
            let idle = (ButtonInput::default(), ButtonInput::default());
            did_anything(
                &idle.0,
                &idle.1,
                false,
                false,
                app.world().resource::<Touches>(),
            )
        };
        use bevy::input::touch::TouchPhase::{Ended, Started};
        assert!(!finger(None));
        assert!(finger(Some(Started)) && finger(None) && finger(Some(Ended)));
        assert!(!finger(None));
    }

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
                assert!(at.x.abs() <= view.x / 2. - 60. && at.y.abs() <= view.y / 2. - 14.);
            }
            // Over the head of the ghost at the middle of the map.
            crate::play::with_net(|n| n.refuse_pick_at((256, 144)));
            let at = said(&mut app).unwrap();
            assert!(at.x.abs() < 4. && (10. ..60.).contains(&at.y), "{at}");
            crate::play::with_net(|n| n.forget_pick_answers());
            assert_eq!(said(&mut app), None);
        }
    }

    #[test]
    fn a_refused_pick_behind_the_hud_is_explained_beside_the_panel() {
        let view = Vec2::new(1280., 720.);
        let rig = CameraRig::for_test(Vec2::ZERO, 1.25, view);
        // The spell dock, a player card and the clock, as laid out at 1280 x 720.
        let hud = [
            Rect::new(45., 640., 1235., 708.),
            Rect::new(14., 14., 266., 298.),
            Rect::new(440., 8., 840., 46.),
        ];
        let at = |cell| {
            let p = refused_at(cell, (1024, 576), &rig, &hud);
            Rect::from_center_half_size(
                Vec2::new(view.x / 2. + p.x, view.y / 2. - p.y),
                REFUSED_HALF,
            )
        };
        for cell in [
            (614, 572),
            (60, 60),
            (512, 6),
            (2, 2),
            (1020, 574),
            (512, 288),
        ] {
            let said = at(cell);
            assert!(
                Rect::from_corners(Vec2::ZERO, view).contains(said.min),
                "{cell:?} {said:?}"
            );
            assert!(
                Rect::from_corners(Vec2::ZERO, view).contains(said.max),
                "{cell:?} {said:?}"
            );
            for panel in hud {
                let both = panel.intersect(said);
                assert!(
                    both.width() <= 1. || both.height() <= 1.,
                    "{cell:?} {said:?} {panel:?}"
                );
            }
        }
        // A spot behind the dock is explained just above it.
        assert!((600. ..=641.).contains(&at((614, 572)).max.y));
    }
}
