//! The hover gauge over the player's own Artificer. It reads the body that is drawn, which
//! Instant Movement can put ahead of the room, and shows while hover is in use or not full.
use super::*;

const FULL: u8 = 100;
const LOW: u8 = 25;
const SHOW_S: f32 = 0.08;
/// Stays this long after refilling, so a short hop does not make it blink.
const HOLD_S: f32 = 0.35;
const FADE_S: f32 = 0.4;
/// From the body's centre to the near edge, in cells. Clears the team sigil and the feet.
const GAP: f32 = 22.0;
const CYAN: &str = "#3EEAD8";

#[derive(Resource, Default)]
pub(super) struct HoverGauges(Vec<Gauge>);

struct Gauge {
    artificer: ArtificerId,
    fade: Fade,
    /// Frame, empty channel and fill.
    parts: [Entity; 3],
    above: bool,
    aims_up: bool,
}

#[derive(Component)]
pub(super) struct GaugePart;

#[derive(Default)]
struct Fade {
    show: f32,
    hold: f32,
}

impl Fade {
    fn step(&mut self, hover: u8, hovering: bool, dt: f32) {
        if hovering || hover < FULL {
            self.hold = HOLD_S;
            self.show = (self.show + dt / SHOW_S).min(1.0);
        } else if self.hold > 0.0 {
            self.hold -= dt;
        } else {
            self.show = (self.show - dt / FADE_S).max(0.0);
        }
    }
}

impl HoverGauges {
    /// How much of the gap over the head this Artificer's gauge takes, `0..=1`.
    pub(super) fn over_head(&self, id: ArtificerId) -> f32 {
        self.0
            .iter()
            .find(|g| g.artificer == id && g.above)
            .map_or(0.0, |g| g.fade.show)
    }
}

/// Over the head, or under the feet where the top HUD or a steep aim guide has that space.
fn place(actor: Vec2, view: Vec2, ppc: f32, aims_up: bool) -> (Rect, bool) {
    let size = Vec2::new((20.0 * ppc).max(30.0), (4.0 * ppc).max(6.0)).round();
    let above = !aims_up && actor.y + GAP * ppc + size.y <= view.y * 0.5 - 58.0;
    let y = if above {
        actor.y + GAP * ppc
    } else {
        actor.y - GAP * ppc - size.y
    };
    let edge = ((view.x - size.x) * 0.5 - 4.0).max(0.0);
    let x = actor.x.clamp(-edge, edge) - size.x * 0.5;
    let min = Vec2::new(x, y).round();
    (Rect::from_corners(min, min + size), above)
}

/// Would a guide in this direction cross the gauge? Leaves later than it enters, so a small
/// tremor of the pointer cannot make the gauge jump back and forth.
fn steep(aim: Vec2, was: bool) -> bool {
    aim.y > 0.0 && aim.x.abs() < aim.y * if was { 0.7 } else { 0.5 }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn track(
    mut commands: Commands,
    time: Res<Time<Real>>,
    actors: Res<Actors>,
    lab: Option<Res<crate::hub::Lab>>,
    input: Res<LocalInput>,
    rig: Res<CameraRig>,
    mut gauges: ResMut<HoverGauges>,
    mut parts: Query<(&mut Sprite, &mut Transform, &mut Visibility), With<GaugePart>>,
) {
    // The local Lab has no seats of its own. A shared one does, and names the same body.
    let walker = lab.filter(|l| l.active()).and_then(|l| l.state.player);
    let own = |w: &&ArtificerView| {
        w.alive
            && (walker == Some(w.id) || actors.local_seat.is_some() && w.seat == actors.local_seat)
    };
    gauges.0.retain(|g| {
        let keep = actors
            .artificers
            .iter()
            .filter(own)
            .any(|w| w.id == g.artificer);
        if !keep {
            for e in g.parts {
                commands.entity(e).despawn();
            }
        }
        keep
    });
    let guided = input.spell_armed()
        && actors.turn.is_some_and(|t| {
            t.phase == TurnPhase::Sandbox || t.phase == TurnPhase::Action && !t.cast_this_turn
        });
    let active = actors.active().map(|w| w.id);
    let my_turn = walker.is_some()
        || actors
            .turn
            .is_none_or(|t| t.active_seat == actors.local_seat);
    let ppc = rig.ppc.max(1.0);
    for w in actors.artificers.iter().filter(own) {
        let i = match gauges.0.iter().position(|g| g.artificer == w.id) {
            Some(i) => i,
            None => {
                let parts = [0.0, 0.1, 0.2].map(|z| {
                    commands
                        .spawn((
                            GaugePart,
                            Sprite::default(),
                            Transform::from_xyz(0.0, 0.0, Z_TEXT - 1.0 + z),
                            Visibility::Hidden,
                            RenderLayers::layer(SCREEN_LAYER),
                        ))
                        .id()
                });
                gauges.0.push(Gauge {
                    artificer: w.id,
                    fade: Fade::default(),
                    parts,
                    above: true,
                    aims_up: false,
                });
                gauges.0.len() - 1
            }
        };
        let g = &mut gauges.0[i];
        g.fade
            .step(w.hover, w.hovering, time.delta_secs().min(0.05));
        g.aims_up = guided && active == Some(w.id) && steep(input.aim_dir, g.aims_up);
        let actor = (cell_to_world(px(w.pos), actors.size) - rig.center) * rig.ppc;
        let (frame, above) = place(actor, rig.view, ppc, g.aims_up);
        g.above = above;
        let line = (ppc * 0.5).round().max(1.0);
        let channel = frame.inflate(-line);
        let left = f32::from(w.hover.min(FULL)) / f32::from(FULL);
        let mut fill = channel;
        // Any fuel at all shows as at least one pixel. None shows as none.
        fill.max.x = channel.min.x + (channel.width() * left).ceil();
        let color = color_of(if w.hover <= LOW { AMBER } else { CYAN });
        // Out of fuel is a red outline round nothing. A red filling would look like a full bar.
        let outline = color_of(if w.hover == 0 { WARN } else { INK });
        let alpha = g.fade.show * if my_turn { 1.0 } else { 0.55 };
        for (e, rect, color) in [
            (g.parts[0], frame, outline),
            (g.parts[1], channel, color_of("#2A3440")),
            (g.parts[2], fill, color),
        ] {
            let Ok((mut sprite, mut tf, mut vis)) = parts.get_mut(e) else {
                continue; // spawned this frame
            };
            let shown = alpha > 0.0 && rect.width() > 0.0;
            let want = if shown {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
            if *vis != want {
                *vis = want;
            }
            if shown {
                sprite.custom_size = Some(rect.size());
                sprite.color = color.with_alpha(alpha);
                tf.translation = rect.center().extend(tf.translation.z);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: (Vec2, f32) = (Vec2::new(1280.0, 720.0), 2.5);
    const PHONE: (Vec2, f32) = (Vec2::new(800.0, 360.0), 1.25);

    #[test]
    fn it_shows_in_use_or_not_full_and_fades_once_full() {
        let mut f = Fade::default();
        f.step(100, false, 0.05);
        assert_eq!(f.show, 0.0, "full and idle");
        for _ in 0..3 {
            f.step(100, true, 0.05);
        }
        assert_eq!(f.show, 1.0, "in use while still full");
        for _ in 0..200 {
            f.step(40, false, 0.05);
        }
        assert_eq!(f.show, 1.0, "not full");
        let mut last = f.show;
        for _ in 0..20 {
            f.step(100, false, 0.05);
            assert!(f.show <= last && last - f.show < 0.2, "fades, not cuts");
            last = f.show;
        }
        assert_eq!(f.show, 0.0);
    }

    #[test]
    fn it_keeps_clear_of_the_body_the_top_hud_and_a_steep_guide() {
        for (view, ppc) in [DESKTOP, PHONE] {
            for y in [-0.4, -0.2, 0.0, 0.2, 0.4, 0.5] {
                for aims_up in [false, true] {
                    let actor = Vec2::new(0.0, view.y * y);
                    let (r, above) = place(actor, view, ppc, aims_up);
                    // Sigil 21.5 cells up, feet and footlight 21 down.
                    assert!(r.min.y >= actor.y + 21.5 * ppc || r.max.y <= actor.y - 21.0 * ppc);
                    assert!(r.max.y <= view.y * 0.5 - 57.0 || !above);
                    assert!(!(above && aims_up));
                    // The name starts over the gauge: centre 33 cells up, half a line 4.4.
                    if above {
                        assert!(r.max.y <= actor.y + 28.0 * ppc + 1.0, "{r:?} {ppc}");
                    }
                }
            }
            for x in [-0.5, 0.5] {
                let (r, _) = place(Vec2::new(view.x * x, 0.0), view, ppc, false);
                assert!(r.min.x >= -view.x * 0.5 && r.max.x <= view.x * 0.5);
            }
        }
        assert!(steep(Vec2::new(0.1, 1.0), false) && !steep(Vec2::new(0.6, 1.0), false));
        assert!(steep(Vec2::new(0.6, 1.0), true) && !steep(Vec2::NEG_Y, true));
    }

    fn body(id: u8, seat: u8, hover: u8) -> ArtificerView {
        let mut w = crate::game::stand_ins(&[(100, 100)]).remove(0);
        w.id = ArtificerId(id);
        w.seat = Some(sim::SeatId(seat));
        w.hover = hover;
        w
    }

    /// The gauge follows the drawn body and its fuel, for the player's seat only.
    #[test]
    fn only_your_own_drawn_body_carries_a_gauge() {
        let mut app = App::new();
        let mut actors = Actors::default();
        actors.size = (512, 288);
        actors.local_seat = Some(sim::SeatId(1));
        actors.artificers = vec![body(0, 0, 10), body(1, 1, 40)];
        app.insert_resource(Time::<Real>::default())
            .insert_resource(actors)
            .insert_resource(LocalInput::default())
            .insert_resource(CameraRig::for_test(Vec2::ZERO, DESKTOP.1, DESKTOP.0))
            .init_resource::<HoverGauges>()
            .add_systems(Update, track);
        let step = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .advance_by(std::time::Duration::from_millis(50));
            app.update();
        };
        let fill = |app: &mut App| {
            let e = app.world().resource::<HoverGauges>().0[0].parts;
            let at = |e| {
                let w = app.world();
                let s = w.get::<Sprite>(e).unwrap().custom_size.unwrap();
                (s, w.get::<Transform>(e).unwrap().translation)
            };
            let ((channel, _), (fill, pos)) = (at(e[1]), at(e[2]));
            (fill.x / channel.x, pos)
        };
        for _ in 0..4 {
            step(&mut app);
        }
        let g = &app.world().resource::<HoverGauges>().0;
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].artificer, ArtificerId(1));
        let (share, before) = fill(&mut app);
        assert!((share - 0.4).abs() < 0.03, "{share}");
        app.world_mut().resource_mut::<Actors>().artificers[1].pos.x += 20;
        step(&mut app);
        assert_eq!(fill(&mut app).1.x - before.x, 50.0, "20 cells at 2.5");

        let empty = |app: &mut App| {
            let e = app.world().resource::<HoverGauges>().0[0].parts;
            e.map(|e| *app.world().get::<Visibility>(e).unwrap())
        };
        app.world_mut().resource_mut::<Actors>().artificers[1].hover = 0;
        step(&mut app);
        assert_eq!(empty(&mut app)[1], Visibility::Visible);
        assert_eq!(empty(&mut app)[2], Visibility::Hidden);
        let parts = app.world().resource::<HoverGauges>().0[0].parts;
        let tint = |e| app.world().get::<Sprite>(e).unwrap().color.to_srgba();
        assert_eq!(tint(parts[0]).red, color_of(WARN).to_srgba().red);
        assert!(
            tint(parts[1]).red < 0.2,
            "an empty bar must not look filled"
        );
        app.world_mut().resource_mut::<Actors>().artificers[1].alive = false;
        step(&mut app);
        assert!(app.world().resource::<HoverGauges>().0.is_empty());
        let mut left = app.world_mut().query::<&GaugePart>();
        assert_eq!(left.iter(app.world()).count(), 0);
    }
}
