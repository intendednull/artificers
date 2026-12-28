//! A life taken from the leader of a Live Trial flies from where they fell to whoever knocked them out, and the
//! words over the scorer say what it was. The crowns are drawn with the Artificers and on the health cards.
//!
//! The words stand on a dark plate framed in the scorer's colour. The plate keeps clear of the display, the thumb
//! stick, a cutout and other plates. Damage numbers keep clear of the plate.
use super::*;
use crate::respawn_pick::{clear_of, on_screen};
use crate::shell::SafeAreaInsets;
use crate::ui_view::roster::frames;
use bevy::ui::{ComputedNode, UiGlobalTransform};

const FLIGHT_S: f32 = 0.7;
const WORDS_S: f32 = 1.6;
/// The words grow with the arena, but never below what one reads on a phone at arm's length.
const LEAST_PX: f32 = 17.0;
/// Cells above the body's centre: over the crown.
const OVER_HEAD: f32 = 27.0;
/// A page that catches up shows no more than these.
const MOST: usize = 6;
pub(crate) const WORDS: &str = "Stole a life";
/// Over every damage number.
const Z_WORDS: f32 = Z_TEXT + 1.0;
/// The ground of the small damage chips.
const PLATE: Color = Color::srgb_u8(10, 12, 16);

pub(super) struct Taken {
    to: ArtificerId,
    from: Vec2,
    colors: [Color; 2],
    age: f32,
    /// Ink frame and the life itself, a square as on the health card.
    square: Option<[Entity; 2]>,
    words: Option<Words>,
}

struct Words {
    root: Entity,
    texts: [Entity; 5],
    /// The dark ground and the four sides of its frame.
    plate: [Entity; 5],
    /// Half of the plate as it was drawn. It keeps that size when the camera zooms.
    half: Vec2,
    /// How far they stand from their place over the head, to clear the display.
    aside: Vec2,
    /// What the plate covers, on the screen layer (centred, y up).
    stand: Rect,
}

/// What the page draws over the arena. A plate must not run under any of it.
#[derive(bevy::ecs::system::SystemParam)]
#[allow(clippy::type_complexity)]
pub(super) struct Display<'w, 's> {
    nodes: Query<
        'w,
        's,
        (
            &'static ComputedNode,
            &'static UiGlobalTransform,
            &'static InheritedVisibility,
            Option<&'static BackgroundColor>,
            Has<Text>,
            Has<ImageNode>,
        ),
    >,
    /// Spawned since the last look. A rebuilt display has no size until the layout has run.
    fresh: Query<'w, 's, &'static ComputedNode, Added<ComputedNode>>,
    /// The panels when all of them last had one.
    known: Local<'s, Vec<Rect>>,
    window: Query<'w, 's, &'static Window, With<bevy::window::PrimaryWindow>>,
    safe: Option<Res<'w, SafeAreaInsets>>,
    // The cast hint lives on the main thread.
    _main: bevy::ecs::system::NonSendMarker,
}

impl Display<'_, '_> {
    /// In window pixels. The QA bounds know only controls and numbers, not the boxes around them.
    fn panels(&mut self, view: Vec2) -> Vec<Rect> {
        let scale = self.window.single().map_or(1.0, Window::scale_factor);
        let drawn = self
            .nodes
            .iter()
            .filter(|(_, _, shown, ground, text, image)| {
                shown.get() && (*text || *image || ground.is_some_and(|c| c.0.alpha() > 0.05))
            });
        let mut all = frames(drawn.map(|(n, xf, ..)| (n, xf)), scale);
        // The ornament around the whole screen.
        all.retain(|r| r.width() < view.x * 0.9 || r.height() < view.y * 0.9);
        all.extend(crate::cast_hint::said().map(|(_, r)| r));
        let safe = self.safe.as_ref().map_or_else(default, |s| **s);
        all.extend([
            Rect::new(0.0, 0.0, safe.left, view.y),
            Rect::new(view.x - safe.right, 0.0, view.x, view.y),
            Rect::new(0.0, 0.0, view.x, safe.top),
            Rect::new(0.0, view.y - safe.bottom, view.x, view.y),
        ]);
        if self.fresh.iter().any(ComputedNode::is_empty) {
            all.extend_from_slice(&self.known);
            return outermost(all);
        }
        *self.known = outermost(all);
        self.known.clone()
    }
}

/// Without what lies within another one: a box counts, not each letter and icon on it.
fn outermost(mut all: Vec<Rect>) -> Vec<Rect> {
    all.retain(|r| r.width() > 0.0 && r.height() > 0.0);
    all.sort_by(|a, b| (b.width() * b.height()).total_cmp(&(a.width() * a.height())));
    let mut kept: Vec<Rect> = Vec::new();
    for r in all {
        let within = |k: &Rect| k.contains(r.min) && k.contains(r.max);
        if !kept.iter().any(within) {
            kept.push(r);
        }
    }
    kept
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
    /// What the plates cover now.
    pub(super) fn plates(&self) -> Vec<Rect> {
        let words = self.taken.iter().filter_map(|t| t.words.as_ref());
        words.map(|w| w.stand).collect()
    }

    pub(super) fn drop_taken_lives(&mut self, mut despawn: impl FnMut(Entity)) {
        for t in self.taken.drain(..) {
            t.square.into_iter().flatten().for_each(&mut despawn);
            t.words.into_iter().for_each(|w| despawn(w.root));
        }
    }
}

/// Letters of the words, in logical pixels.
fn letters(ppc: f32) -> f32 {
    (7.0 * ppc).max(LEAST_PX).round()
}

/// Half of the plate. The words take five letters' height, [`WORDS`] never changes.
fn half_plate(ppc: f32) -> Vec2 {
    let l = letters(ppc);
    Vec2::new(l * 2.6 + 6.0, l * 0.5 + 4.0).round()
}

/// Letter size and the room on the plate within its frame, for the layout test.
#[cfg(test)]
pub(crate) fn room(ppc: f32) -> (f32, Vec2) {
    (letters(ppc), (half_plate(ppc) - 3.0) * 2.0)
}

/// Where a plate that belongs at `want` stands: there, or as far beside as it stood until now, or at the nearest
/// free place. `blocked` says where its middle may not be, `limit` how far from the middle of the screen it may be.
fn stand(want: Vec2, aside: Vec2, limit: Vec2, blocked: &[Rect]) -> Vec2 {
    let free = |p: Vec2| {
        p.abs().cmple(limit).all()
            && !(blocked.iter())
                .any(|r| p.x > r.min.x && p.x < r.max.x && p.y > r.min.y && p.y < r.max.y)
    };
    let at = want.clamp(-limit, limit);
    if let Some(p) = [at, at + aside].into_iter().find(|&p| free(p)) {
        return p;
    }
    let near = clear_of(at, limit, blocked);
    if free(near) {
        return near;
    }
    // Everything around is covered: look over the whole screen.
    const STEP: f32 = 12.0;
    let (nx, ny) = ((limit.x / STEP) as i32, (limit.y / STEP) as i32);
    (-ny..=ny)
        .flat_map(|y| (-nx..=nx).map(move |x| Vec2::new(x as f32, y as f32) * STEP))
        .filter(|&p| free(p))
        .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))
        .unwrap_or(at)
}

/// Where a damage number of `size` that belongs at `at` is drawn: beside the plates, never on or under one.
pub(super) fn beside(at: Vec2, size: Vec2, view: Vec2, plates: &[Rect]) -> Vec2 {
    if plates.is_empty() {
        return at;
    }
    let grown = |r: &Rect| Rect {
        min: r.min - size * 0.5 - 2.0,
        max: r.max + size * 0.5 + 2.0,
    };
    let limit = ((view - size) * 0.5).max(at.abs());
    clear_of(at, limit, &plates.iter().map(grown).collect::<Vec<_>>())
}

/// The room a damage number takes at font size `px`, its bounce included.
pub(super) fn number_size(total: u32, ko: bool, px: f32) -> Vec2 {
    let signs = total.max(1).ilog10() + 3 + if ko { 3 } else { 0 };
    Vec2::new(signs as f32 * 0.5 + 0.2, 0.9) * px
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
    mut display: Display,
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
    // From the flight on, so that they are known when the words appear.
    let panels = if j.taken.is_empty() {
        display.known.clear();
        Vec::new()
    } else {
        display.panels(rig.view)
    };
    // Two lives can change hands at once.
    let mut others: Vec<Rect> = Vec::new();
    j.taken.retain_mut(|t| {
        t.age += dt;
        let scorer = actors.artificers.iter().find(|w| w.id == t.to);
        let Some(head) = scorer.map(|w| px(w.pos) - Vec2::new(0.0, OVER_HEAD)) else {
            let words = t.words.iter().map(|w| w.root);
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
        let words = t.words.get_or_insert_with(|| {
            for e in t.square.take().into_iter().flatten() {
                commands.entity(e).despawn();
            }
            let (root, texts) =
                spawn_text(&mut commands, WORDS, &font, letters(ppc), t.colors[1], 1.0);
            let half = half_plate(ppc);
            let b = ppc.round().clamp(1.0, 3.0);
            // Four bars around the ground, not a box under it, which would shine through as they fade.
            let (inner, edge) = (half - b, half - b * 0.5);
            let plate = [
                (PLATE, inner * 2.0, Vec2::ZERO),
                (t.colors[1], Vec2::new(half.x * 2.0, b), Vec2::Y * edge.y),
                (
                    t.colors[1],
                    Vec2::new(half.x * 2.0, b),
                    Vec2::NEG_Y * edge.y,
                ),
                (t.colors[1], Vec2::new(b, inner.y * 2.0), Vec2::X * edge.x),
                (
                    t.colors[1],
                    Vec2::new(b, inner.y * 2.0),
                    Vec2::NEG_X * edge.x,
                ),
            ]
            .map(|(color, size, at)| {
                commands
                    .spawn((
                        Sprite::from_color(color, size),
                        Transform::from_translation(at.extend(-0.1)),
                        RenderLayers::layer(SCREEN_LAYER),
                        ChildOf(root),
                    ))
                    .id()
            });
            Words {
                root,
                texts,
                plate,
                half,
                aside: Vec2::ZERO,
                stand: Rect::EMPTY,
            }
        });
        let left = FLIGHT_S + WORDS_S - t.age;
        if left <= 0.0 {
            commands.entity(words.root).despawn();
            return false;
        }
        let half = words.half;
        let limit = (rig.view * 0.5 - half - 2.0).max(Vec2::ZERO);
        let mut blocked = on_screen(&panels, rig.view, half + 2.0);
        blocked.extend(others.iter().map(|r| Rect {
            min: r.min - half - 2.0,
            max: r.max + half + 2.0,
        }));
        let rise = (1.0 - left / WORDS_S) * 8.0;
        let want = to_screen(head - Vec2::new(0.0, rise)) + Vec2::Y * (half.y + 2.0);
        let at = stand(want, words.aside, limit, &blocked).round();
        words.aside = at - want.clamp(-limit, limit);
        words.stand = Rect::from_center_half_size(at, half);
        others.push(words.stand);
        if let Ok((mut tf, mut vis)) = roots.get_mut(words.root) {
            tf.translation = at.extend(Z_WORDS);
            *vis = Visibility::Inherited;
        }
        let alpha = (left / 0.3).min(1.0);
        for e in words.texts {
            if let Ok(mut ink) = inks.get_mut(e) {
                ink.0 = ink.0.with_alpha(alpha);
            }
        }
        for e in words.plate {
            if let Ok((mut sprite, ..)) = squares.get_mut(e) {
                sprite.color = sprite.color.with_alpha(alpha);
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
    fn a_box_stands_for_all_that_lies_on_it() {
        let (bar, text) = (Rect::new(10., 0., 90., 20.), Rect::new(20., 4., 60., 16.));
        let (beside, none) = (Rect::new(80., 10., 120., 30.), Rect::new(5., 5., 5., 9.));
        assert_eq!(outermost(vec![text, none, beside, bar, bar]), [bar, beside]);
    }

    #[test]
    fn the_crown_is_a_full_row_of_known_inks() {
        for row in CROWN {
            assert!(row.iter().all(|c| b"igb.".contains(c)));
        }
        assert_eq!(CROWN[4], b"bbbbbbbbb");
    }
}
