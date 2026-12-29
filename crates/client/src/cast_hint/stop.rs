//! A quiet mark at an observed terrain impact, never at a predicted endpoint.
use super::*;
use crate::camera::SCREEN_LAYER;
use crate::scene::{GameData, WorldSource};
use bevy::camera::visibility::RenderLayers;
use sim::{ArtificerId, BodyId, MatId, Phase, Px, SeatId, SimEvent};

pub(super) fn still_there(start: Px, now: Px) -> bool {
    (start.x - now.x).abs().max((start.y - now.y).abs()) <= FirstShot::SETTLE
}

fn terrain(tables: &sim::Tables, mat: MatId) -> bool {
    tables
        .mat(mat)
        .is_some_and(|m| matches!(m.phase, Phase::Solid | Phase::Powder))
}

/// Only used to withdraw the straight-shot advice. Check the current ground
/// along the segment between the players, including cells at diagonal joins.
pub(super) fn clear(from: Px, to: Px, world: &WorldSource, tables: &sim::Tables) -> bool {
    let (w, h) = world.size();
    let cells = world.cells();
    unobstructed(from, to, |x, y| {
        (0..i32::from(w)).contains(&x)
            && (0..i32::from(h)).contains(&y)
            && cells
                .get(y as usize * usize::from(w) + x as usize)
                .is_some_and(|c| !terrain(tables, c.mat))
    })
}

fn unobstructed(from: Px, to: Px, open: impl Fn(i32, i32) -> bool) -> bool {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let (nx, ny) = (dx.abs(), dy.abs());
    let (mut x, mut y) = (from.x, from.y);
    let (mut i, mut j) = (0, 0);
    while i < nx || j < ny {
        let across = (2 * i + 1) * ny;
        let down = (2 * j + 1) * nx;
        if across == down && (!open(x + dx.signum(), y) || !open(x, y + dy.signum())) {
            return false;
        }
        if across <= down {
            x += dx.signum();
            i += 1;
        }
        if down <= across {
            y += dy.signum();
            j += 1;
        }
        if !open(x, y) {
            return false;
        }
    }
    true
}

#[derive(Default)]
pub(super) struct Stop {
    owner: Option<(u64, SeatId)>,
    flight: Option<BodyId>,
    from: Px,
    cursor: Option<Vec2>,
    mark: Option<(Px, MatId)>,
    left: f32,
    labels: Option<(Entity, Entity, MatId, f32)>,
}

impl Stop {
    fn clear(&mut self) {
        self.flight = None;
        self.mark = None;
    }

    /// Moving during Retreat should not lose a projectile still in flight.
    fn dismiss(&mut self) {
        self.mark = None;
    }

    /// A cast emits its first body immediately. Follow only that ID, even
    /// across ticks, never the later children, bounces or another seat's shot.
    fn observe(&mut self, events: &[SimEvent], me: ArtificerId, seat: SeatId) {
        for (i, event) in events.iter().enumerate() {
            match *event {
                SimEvent::Cast { artificer, .. } if artificer == me => {
                    self.clear();
                    if let Some(SimEvent::BodySpawned { body, at }) = events.get(i + 1) {
                        self.flight = Some(*body);
                        self.from = *at;
                    }
                }
                SimEvent::Impact { body, at, mat } if Some(body) == self.flight => {
                    self.flight = None;
                    // A built bridge reports its deposited material at the
                    // end of a Fill corridor. That is not an obstruction.
                    let built = events[..i]
                        .iter()
                        .rev()
                        .take_while(|e| !matches!(e, SimEvent::BodySpawned { .. }))
                        .any(|e| {
                            matches!(e, SimEvent::Stamp {
                            kind: sim::StampKind::Fill,
                            to,
                            mat: placed,
                            ..
                        } if *to == at && *placed == mat)
                        });
                    if mat != MatId::AIR && !built {
                        self.mark = Some((at, mat));
                        self.left = 1.6;
                    }
                }
                // Damage already has its own sign, including on a self-hit.
                SimEvent::Damage {
                    by: Some(by),
                    amount,
                    ..
                } if by == seat && amount > 0 => self.clear(),
                _ => {}
            }
        }
    }
}

/// Keep the text close enough to belong to the cross. If every side is
/// occupied, omit the mark instead of covering another player or the HUD.
fn beside(point: Vec2, from: Vec2, half: Vec2, view: Vec2, obstacles: &[Rect]) -> Option<Vec2> {
    let free = |p: Vec2, h: Vec2| {
        (p.abs() + h).cmple(view * 0.5).all()
            && obstacles
                .iter()
                .all(|r| r.intersect(Rect::from_center_half_size(p, h)).is_empty())
    };
    if !free(point, Vec2::splat(10.)) {
        return None;
    }
    let d = half + 12.;
    let delta = from - point;
    let back = if delta.x.abs() > delta.y.abs() {
        Vec2::X * delta.x.signum()
    } else {
        Vec2::Y * delta.y.signum()
    };
    [back, back.perp(), -back.perp(), -back]
        .into_iter()
        .map(|dir| point + dir * d)
        .find(|&p| free(p, half))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    mut commands: Commands,
    mut state: Local<Stop>,
    actors: Res<Actors>,
    clock: Res<SimClock>,
    data: Res<GameData>,
    rig: Res<CameraRig>,
    time: Res<Time<Real>>,
    art: (Res<crate::fonts::Fonts>, Res<crate::ui_view::theme::Theme>),
    pointer: Res<Pointer>,
    buttons: (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    touches: Res<Touches>,
    scroll: Res<bevy::input::mouse::AccumulatedMouseScroll>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    frames: Query<
        (&bevy::ui::ComputedNode, &bevy::ui::UiGlobalTransform),
        With<crate::ui_view::roster::Frame>,
    >,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let owner = actors
        .local_seat
        .filter(|_| {
            actors.match_generation > 0
                && crate::play::with_net(|n| !n.practising() && !n.catching_up()).unwrap_or(false)
        })
        .map(|s| (actors.match_generation, s));
    let interrupted = buttons.0.get_just_pressed().next().is_some()
        || buttons.1.get_just_pressed().next().is_some()
        || touches.any_just_pressed()
        || scroll.delta != Vec2::ZERO
        || state.cursor != pointer.mouse.pos;
    let modal = crate::ui_view::core::with(|c| !c.shell.model.modals().is_empty());
    state.cursor = pointer.mouse.pos;
    if state.owner != owner || modal {
        state.clear();
    } else if interrupted {
        state.dismiss();
    }
    state.owner = owner;
    state.left -= time.delta_secs();
    if state.left <= 0. {
        state.mark = None;
    }
    if !modal
        && let Some((_, seat)) = owner
        && let Some(me) = actors.artificers.iter().find(|a| a.seat == Some(seat))
    {
        for (_, events) in &clock.frame_ticks {
            state.observe(events, me.id, seat);
        }
        if let Some(id) = state.flight
            && clock.hold <= 0.
        {
            if let Some(body) = actors
                .bodies
                .iter()
                .find(|b| b.id == id && b.owner == me.id)
            {
                state.from = body.pos;
            } else {
                state.flight = None;
            }
        }
    } else {
        state.clear();
    }
    let placement = state.mark.and_then(|(at, mat)| {
        if !terrain(&data.tables, mat) || said().is_some() {
            return None;
        }
        let material = ui::keywords::material_display(&data.tables.mat(mat)?.name);
        let text = format!("Stopped by {material}");
        let size = (font_px(rig.view) * 0.8).clamp(14., 22.);
        let screen = |p: Px| {
            ((cell_to_world(Vec2::new(p.x as f32, p.y as f32), actors.size) - rig.center) * rig.ppc)
                .round()
        };
        let point = screen(at);
        let mut hud = hud_panels(false);
        hud.extend(crate::ui_view::roster::frames(
            frames.iter(),
            window.single().map_or(1., Window::scale_factor),
        ));
        let mut obstacles = on_screen(&hud, rig.view, Vec2::splat(3.));
        obstacles.extend(actors.artificers.iter().filter(|w| w.alive).map(|w| {
            let p = screen(w.pos);
            Rect {
                min: p - Vec2::new(15., 13.) * rig.ppc,
                max: p + Vec2::new(15., 38.) * rig.ppc,
            }
        }));
        let half = (half_size(&text, size) + Vec2::new(6., 2.)).ceil();
        Some((
            point,
            beside(point, screen(state.from), half, rig.view, &obstacles)?,
            half,
            text,
            mat,
            size,
        ))
    });
    let Some((point, pos, half, text, mat, size)) = placement else {
        if let Some((cross, label, _, _)) = state.labels.take() {
            commands.entity(cross).despawn();
            commands.entity(label).despawn();
        }
        return;
    };
    if let Some((cross, label, m, s)) = state.labels
        && (m != mat || s != size)
    {
        commands.entity(cross).despawn();
        commands.entity(label).despawn();
        state.labels = None;
    }
    let (cross, label, _, _) = *state.labels.get_or_insert_with(|| {
        let ink = Color::srgb_u8(255, 215, 138);
        let layer = || RenderLayers::layer(SCREEN_LAYER);
        let cross = commands
            .spawn((Transform::default(), Visibility::Hidden, layer()))
            .with_children(|root| {
                for sign in [-1., 1.] {
                    let turn = Quat::from_rotation_z(sign * std::f32::consts::FRAC_PI_4);
                    for (color, pad, z) in [(Color::srgb_u8(8, 12, 22), 3., 0.), (ink, 0., 0.1)] {
                        let stroke = Vec2::new(size * 0.94, 2.5) + pad;
                        root.spawn((
                            Sprite::from_color(color, stroke),
                            Transform::from_xyz(0., 0., z).with_rotation(turn),
                            layer(),
                        ));
                    }
                }
            })
            .id();
        let label = crate::juice::spawn_text(&mut commands, &text, &art.0.body, size, ink, 1.).0;
        commands.spawn((
            art.1.shot_plate(2. * half),
            Transform::from_xyz(0., 0., -0.2),
            layer(),
            ChildOf(label),
        ));
        (cross, label, mat, size)
    });
    for (entity, p) in [(cross, point), (label, pos)] {
        commands.entity(entity).insert((
            Transform::from_translation(p.round().extend(Z)),
            Visibility::Inherited,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lower_rival_or_a_new_wall_retires_the_opening_angle() {
        let a = Px { x: 40, y: 163 };
        let b = Px { x: 472, y: 163 };
        assert!(still_there(b, Px { x: 472, y: 165 }));
        assert!(!still_there(b, Px { x: 413, y: 265 }));
        assert!(unobstructed(a, b, |_, _| true));
        for (from, to) in [(a, b), (b, a)] {
            assert!(!unobstructed(from, to, |x, y| (x, y) != (256, 163)));
        }
        assert!(!unobstructed(a, Px { x: 42, y: 165 }, |x, y| (x, y) != (41, 163)));
    }

    #[test]
    fn only_our_own_observed_terrain_impact_gets_a_mark() {
        let me = ArtificerId(0);
        let seat = SeatId(0);
        let at = Px { x: 150, y: 70 };
        let cast = |artificer| SimEvent::Cast {
            artificer,
            slot: 0,
            power: 100,
            aim: 0,
        };
        let spawn = |id| SimEvent::BodySpawned {
            body: BodyId(id),
            at,
        };
        let impact = |id, mat| SimEvent::Impact {
            body: BodyId(id),
            at,
            mat,
        };
        let stone = MatId(1);
        let mut s = Stop::default();
        s.observe(
            &[
                cast(me),
                spawn(1),
                cast(ArtificerId(1)),
                spawn(2),
                impact(2, stone),
            ],
            me,
            seat,
        );
        assert!(s.mark.is_none());
        s.dismiss(); // Begin walking during the flight.
        s.observe(&[impact(1, stone)], me, seat);
        assert_eq!(s.mark, Some((at, stone)));
        s.dismiss(); // The next input after impact hides the result.
        assert!(s.mark.is_none());
        s.observe(&[cast(me), spawn(3), impact(3, MatId::AIR)], me, seat);
        assert!(s.mark.is_none());
        let bridge = SimEvent::Stamp {
            kind: sim::StampKind::Fill,
            at,
            to: at,
            mat: stone,
            size: 4,
        };
        s.observe(&[cast(me), spawn(5), bridge, impact(5, stone)], me, seat);
        assert!(s.mark.is_none());
        s.observe(&[cast(me), spawn(4), impact(4, stone)], me, seat);
        assert_eq!(s.mark, Some((at, stone)));
        s.observe(
            &[SimEvent::Damage {
                artificer: me,
                amount: 2,
                kind: sim::DamageKind::Impact,
                at,
                cause: sim::DamageCause::Hit,
                by: Some(seat),
                ticked: false,
            }],
            me,
            seat,
        );
        assert!(s.mark.is_none());
    }

    #[test]
    fn the_label_and_cross_give_way_to_players_and_controls() {
        let view = Vec2::new(568., 320.);
        let half = Vec2::new(80., 15.);
        let above = Rect::new(-80., 16., 80., 50.);
        let at = beside(Vec2::ZERO, Vec2::NEG_Y, half, view, &[above]).unwrap();
        assert!(at.y < 0.);
        for side in [Vec2::X, Vec2::NEG_X] {
            let label = beside(Vec2::ZERO, side, half, view, &[]).unwrap();
            assert!(label.dot(side) > half.x);
        }
        assert_eq!(
            beside(
                Vec2::ZERO,
                Vec2::X,
                half,
                view,
                &[Rect::new(-10., -10., 10., 10.)]
            ),
            None
        );
        assert_eq!(beside(Vec2::new(0., 160.), Vec2::X, half, view, &[]), None);
    }
}
