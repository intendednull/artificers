//! A life taken from the leader of a Live Trial flies from where they fell to whoever knocked them out, and the
//! words over the scorer say what it was. The crowns are drawn with the Artificers and on the health cards.
use super::*;

const FLIGHT_S: f32 = 0.7;
const WORDS_S: f32 = 1.6;
/// The words grow with the arena, but never below what one reads on a phone at arm's length.
const LEAST_PX: f32 = 17.0;
/// Cells above the body's centre: over the crown.
const OVER_HEAD: f32 = 27.0;
/// A page that catches up shows no more than these.
const MOST: usize = 6;
pub(super) const WORDS: &str = "Stole a life";

pub(super) struct Taken {
    to: ArtificerId,
    from: Vec2,
    colors: [Color; 2],
    age: f32,
    /// Ink frame and the life itself, a square as on the health card.
    square: Option<[Entity; 2]>,
    words: Option<(Entity, [Entity; 5])>,
}

/// The crown over a leader's head, 9 by 6 cells.
pub(crate) const CROWN: [&[u8; 9]; 6] = [
    b"i.i.i.i.i",
    b"gigigigig",
    b"ggggggggg",
    b"iggggggg.",
    b"bbbbbbbbb",
    b"iiiiiiiii",
];

impl Juice {
    pub(super) fn drop_taken_lives(&mut self, mut despawn: impl FnMut(Entity)) {
        for t in self.taken.drain(..) {
            t.square.into_iter().flatten().for_each(&mut despawn);
            t.words.into_iter().for_each(|(root, _)| despawn(root));
        }
    }
}

/// Letters of the words, in logical pixels.
fn letters(ppc: f32) -> f32 {
    (7.0 * ppc).max(LEAST_PX).round()
}

/// Where the life is, in cells: up and over, faster towards the end.
fn arc(from: Vec2, to: Vec2, k: f32) -> Vec2 {
    let along = from.lerp(to, k * k * (3.0 - 2.0 * k));
    along - Vec2::new(0.0, (k * std::f32::consts::PI).sin() * 24.0)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn track(
    mut commands: Commands,
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    clock: Res<SimClock>,
    actors: Res<Actors>,
    rig: Res<CameraRig>,
    mut juice: ResMut<Juice>,
    mut squares: Query<(&mut Sprite, &mut Transform, &mut Visibility), Without<Text2d>>,
    mut roots: Query<(&mut Transform, &mut Visibility), (Without<Sprite>, Without<Text2d>)>,
    mut inks: Query<&mut TextColor>,
) {
    let j = &mut *juice;
    if !cfg.fx.juice {
        return;
    }
    let color = |id: ArtificerId, colors: &[Color]| {
        let seat = actors.artificers.iter().find(|w| w.id == id);
        let seat = seat.and_then(|w| w.seat).map_or(0, |s| usize::from(s.0));
        let c = colors.get(seat % colors.len().max(1));
        c.copied().unwrap_or(Color::WHITE)
    };
    for e in &clock.frame_events {
        let SimEvent::LifeTaken {
            artificer,
            from,
            at,
        } = *e
        else {
            continue;
        };
        if j.taken.len() >= MOST {
            continue;
        }
        // Out of the arena, a life starts at its edge.
        let (w, h) = actors.size;
        let edge = Vec2::new(f32::from(w), f32::from(h)) - 4.0;
        let square = [0.0, 0.1].map(|z| {
            commands
                .spawn((
                    Sprite::default(),
                    Transform::from_xyz(0.0, 0.0, Z_TEXT + 0.5 + z),
                    Visibility::Hidden,
                    RenderLayers::layer(SCREEN_LAYER),
                ))
                .id()
        });
        j.taken.push(Taken {
            to: artificer,
            from: px(at).clamp(Vec2::splat(4.0), edge.max(Vec2::splat(4.0))),
            colors: [from, artificer].map(|id| color(id, &j.seat_colors)),
            age: 0.0,
            square: Some(square),
            words: None,
        });
    }
    let ppc = rig.ppc.max(1.0);
    let to_screen = |cell: Vec2| (cell_to_world(cell, actors.size) - rig.center) * rig.ppc;
    let dt = time.delta_secs().min(0.05);
    let font = j.body_font.clone();
    j.taken.retain_mut(|t| {
        t.age += dt;
        let scorer = actors.artificers.iter().find(|w| w.id == t.to);
        let Some(head) = scorer.map(|w| px(w.pos) - Vec2::new(0.0, OVER_HEAD)) else {
            let words = t.words.into_iter().map(|(root, _)| root);
            for e in t.square.into_iter().flatten().chain(words) {
                commands.entity(e).despawn();
            }
            return false;
        };
        if t.age < FLIGHT_S {
            let k = t.age / FLIGHT_S;
            let at = to_screen(arc(t.from, head, k)).round();
            let size = (4.0 * ppc).max(7.0).round();
            for (i, e) in t.square.into_iter().flatten().enumerate() {
                let Ok((mut sprite, mut tf, mut vis)) = squares.get_mut(e) else {
                    continue; // spawned this frame
                };
                let life = t.colors[0].mix(&t.colors[1], k);
                sprite.color = if i == 0 { color_of(INK) } else { life };
                let wide = if i == 0 {
                    size + 2.0 * ppc.round()
                } else {
                    size
                };
                sprite.custom_size = Some(Vec2::splat(wide));
                tf.translation = at.extend(tf.translation.z);
                *vis = Visibility::Visible;
            }
            return true;
        }
        let (root, texts) = *t.words.get_or_insert_with(|| {
            for e in t.square.take().into_iter().flatten() {
                commands.entity(e).despawn();
            }
            spawn_text(
                &mut commands,
                WORDS,
                &font,
                letters(ppc),
                t.colors[1],
                ppc.max(1.5),
            )
        });
        let left = FLIGHT_S + WORDS_S - t.age;
        if left <= 0.0 {
            commands.entity(root).despawn();
            return false;
        }
        if let Ok((mut tf, mut vis)) = roots.get_mut(root) {
            let rise = (1.0 - left / WORDS_S) * 8.0;
            // The whole line stays on the screen, whoever stands at its edge.
            let half = Vec2::new(4.0 * letters(ppc), letters(ppc));
            let edge = (rig.view * 0.5 - half).max(Vec2::ZERO);
            let at = to_screen(head - Vec2::new(0.0, 6.0 + rise)).clamp(-edge, edge);
            tf.translation = at.round().extend(Z_TEXT);
            *vis = Visibility::Inherited;
        }
        for e in texts {
            if let Ok(mut ink) = inks.get_mut(e) {
                ink.0 = ink.0.with_alpha((left / 0.3).min(1.0));
            }
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_life_starts_where_the_leader_fell_and_ends_over_the_scorer() {
        let (from, to) = (Vec2::new(40.0, 90.0), Vec2::new(200.0, 60.0));
        assert!(arc(from, to, 0.0).distance(from) < 0.01);
        assert!(arc(from, to, 1.0).distance(to) < 0.01);
        assert!(arc(from, to, 0.5).y < to.y, "over the heads on the way");
    }

    #[test]
    fn the_words_are_never_smaller_than_a_phone_can_show() {
        assert_eq!(letters(1.0), LEAST_PX);
        assert_eq!(letters(4.0), 28.0);
    }

    #[test]
    fn the_crown_is_a_full_row_of_known_inks() {
        for row in CROWN {
            assert!(row.iter().all(|c| b"igb.".contains(c)));
        }
        assert_eq!(CROWN[4], b"bbbbbbbbb");
    }
}
