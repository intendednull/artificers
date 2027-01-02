//! The list of players in a match turns see-through while somebody is behind it.
use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::window::PrimaryWindow;
use sim::Px;

use crate::camera::CameraRig;
use crate::game::{Actors, cell_to_world};

/// The phone roster stays transparent while picking a respawn.
#[derive(Component)]
pub struct Panel {
    pub picking: bool,
}

/// The active row draws another layer of colour over the panel.
#[derive(Component)]
pub struct Highlight;

/// A framed part of the match HUD. Its frame reaches further than the controls and numbers in
/// it, which are all that the QA bounds know.
#[derive(Component)]
pub struct Frame;

/// The frames on screen, in logical window pixels.
pub(crate) fn frames<'a>(
    nodes: impl Iterator<Item = (&'a ComputedNode, &'a UiGlobalTransform)>,
    scale: f32,
) -> Vec<Rect> {
    let scale = scale.max(0.01);
    nodes
        .map(|(node, xf)| super::rect_of(node, xf))
        .map(|r| Rect::from_corners(r.min / scale, r.max / scale))
        .filter(|r| r.width() > 0. && r.height() > 0.)
        .collect()
}

const SOLID: f32 = 0.92;
const CLEAR: f32 = 0.35;
pub const TINT: f32 = 0.11;
pub const GLOW: f32 = 0.65;
/// The whole way takes a fifth of a second.
const FADE_PER_SEC: f32 = (SOLID - CLEAR) * 5.0;
/// Half the size of an Artificer with the sign over the head, and half of a Ball's, in cells.
const ARTIFICER: Vec2 = Vec2::new(11.0, 18.0);
const BALL: Vec2 = Vec2::splat(4.0);

/// Whether something of `half` cells around `at` is behind `panel` (logical window pixels).
fn behind(panel: Rect, rig: &CameraRig, size: (u16, u16), at: Px, half: Vec2) -> bool {
    let world = cell_to_world(Vec2::new(at.x as f32, at.y as f32), size) - rig.center;
    let center = rig.view / 2.0 + Vec2::new(world.x, -world.y) * rig.ppc;
    let thing = Rect::from_center_half_size(center, half * rig.ppc);
    !panel.intersect(thing).is_empty()
}

// Keep one fade across HUD rebuilds. A few pixels of clearance before
// restoring the colour keep camera rounding at the edge from pulsing it.
#[derive(Default)]
pub struct Fade {
    alpha: Option<f32>,
    covered: bool,
}

impl Fade {
    fn bounds(&self, panel: Rect) -> Rect {
        if self.covered {
            panel.inflate(5.)
        } else {
            panel
        }
    }

    fn advance(&mut self, covered: bool, dt: f32) -> f32 {
        self.covered = covered;
        let goal = if covered { CLEAR } else { SOLID };
        let step = FADE_PER_SEC * dt.min(0.1);
        let now = self.alpha.unwrap_or(goal);
        let next = now + (goal - now).clamp(-step, step);
        self.alpha = Some(next);
        next
    }
}

fn highlight(alpha: f32, fill: &mut BackgroundColor, border: &mut BorderColor) {
    let strength = ((alpha - CLEAR) / (SOLID - CLEAR)).clamp(0., 1.);
    fill.0.set_alpha(TINT * strength);
    // Leave the leading stripe, arrow and all the figures at full strength.
    border.top.set_alpha(GLOW * strength);
    border.bottom.set_alpha(GLOW * strength);
    border.right.set_alpha(GLOW * strength);
}

/// In a phone row the health bar and the number give the same information.
/// If a player passes behind the number, put it in the bar's space until
/// they clear it. Lives keep their own line. Never move the tap targets.
#[derive(Component)]
pub(super) struct Health {
    pub shift: f32,
    pub lives_below: bool,
    pub moved: bool,
}

pub(super) fn clear_health(
    rig: Option<Res<CameraRig>>,
    actors: Option<Res<Actors>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut labels: Query<(
        &mut Health,
        &ComputedNode,
        &mut UiGlobalTransform,
        &mut BackgroundColor,
        &Children,
    )>,
    mut ink: Query<(&mut UiGlobalTransform, &mut TextColor), Without<Health>>,
) {
    let (Some(rig), Some(actors)) = (rig, actors) else {
        return;
    };
    let scale = window.scale_factor();
    for (mut health, node, mut xf, mut bg, children) in &mut labels {
        let rect = super::rect_of(node, &xf);
        let here = Rect::from_corners(rect.min / scale, rect.max / scale);
        let covered = |r| {
            actors
                .artificers
                .iter()
                .filter(|a| a.alive)
                .any(|a| behind(r, &rig, actors.size, a.pos, ARTIFICER))
        };
        let was_moved = health.moved;
        let moved = covered(here.inflate(if was_moved { 5. } else { 0. }));
        if !moved && !was_moved {
            continue;
        }
        health.moved = moved;
        let delta = Vec2::new(-health.shift, if health.lives_below { -3. } else { 0. });
        let alternate = Rect::from_center_size(here.center() + delta, here.size());
        let over_bar = moved && !covered(alternate);
        // When both places are occupied, let the player show through.
        let alpha = if moved && !over_bar { 0.25 } else { 1. };
        bg.0.set_alpha(if over_bar { 1. } else { 0. });
        let translate = |xf: &mut UiGlobalTransform| {
            let mut tr = xf.affine();
            tr.translation += (delta * scale).round();
            *xf = tr.into();
        };
        if over_bar {
            translate(&mut xf);
        }
        for e in children {
            if let Ok((mut t, mut color)) = ink.get_mut(*e) {
                if over_bar {
                    translate(&mut t);
                }
                color.0.set_alpha(alpha);
            }
        }
    }
}

/// On a phone the power gauge and the spell's text lie over the bottom of the arena. Each turns faint while a player
/// stands behind it, and is back as soon as nobody does.
#[derive(Component, Default)]
pub(super) struct OverArena {
    faint: bool,
}

/// How much of them is left then: the player is plain to see, and the words can still be read.
const FAINT: f32 = 0.3;

/// The colours of one part before it turned faint: its text, its ground and its picture.
#[derive(Component, Clone, Copy)]
pub(super) struct Before([f32; 3]);

type Inks<'a> = (
    Option<&'a mut TextColor>,
    Option<&'a mut BackgroundColor>,
    Option<&'a mut ImageNode>,
    Option<&'a Before>,
);

pub(super) fn clear_caption(
    mut commands: Commands,
    rig: Option<Res<CameraRig>>,
    actors: Option<Res<Actors>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut plates: Query<(Entity, &mut OverArena, &ComputedNode, &UiGlobalTransform)>,
    children: Query<&Children>,
    mut inks: Query<Inks>,
) {
    let (Some(rig), Some(actors)) = (rig, actors) else {
        return;
    };
    let scale = window.scale_factor();
    for (plate, mut over, node, xf) in &mut plates {
        let rect = super::rect_of(node, xf);
        let here = Rect::from_corners(rect.min / scale, rect.max / scale);
        // A few pixels of clearance keep a player at the edge from making it flicker.
        let here = here.inflate(if over.faint { 5. } else { 0. });
        let faint = node.size.x > 0.
            && (actors.artificers.iter())
                .any(|a| a.alive && behind(here, &rig, actors.size, a.pos, ARTIFICER));
        if !faint && !over.faint {
            continue;
        }
        over.faint = faint;
        for e in std::iter::once(plate).chain(children.iter_descendants(plate)) {
            let Ok((mut text, mut ground, mut picture, before)) = inks.get_mut(e) else {
                continue;
            };
            let Before(was) = before.copied().unwrap_or_else(|| {
                Before([
                    text.as_ref().map_or(0., |t| t.0.alpha()),
                    ground.as_ref().map_or(0., |g| g.0.alpha()),
                    picture.as_ref().map_or(0., |p| p.color.alpha()),
                ])
            });
            let now = was.map(|a| if faint { a * FAINT } else { a });
            if let Some(t) = text.as_mut().filter(|t| t.0.alpha() != now[0]) {
                t.0.set_alpha(now[0]);
            }
            if let Some(g) = ground.as_mut().filter(|g| g.0.alpha() != now[1]) {
                g.0.set_alpha(now[1]);
            }
            if let Some(p) = picture.as_mut().filter(|p| p.color.alpha() != now[2]) {
                p.color.set_alpha(now[2]);
            }
            match (faint, before) {
                (true, None) => _ = commands.entity(e).insert(Before(was)),
                (false, Some(_)) => _ = commands.entity(e).remove::<Before>(),
                _ => {}
            }
        }
    }
}

pub fn see_through(
    time: Res<Time<Real>>,
    rig: Option<Res<CameraRig>>,
    actors: Option<Res<Actors>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut panels: Query<(
        &Panel,
        &ComputedNode,
        &UiGlobalTransform,
        &mut BackgroundColor,
    )>,
    mut rows: Query<(&Highlight, &mut BackgroundColor, &mut BorderColor), Without<Panel>>,
    mut fade: Local<Fade>,
) {
    let (Some(rig), Some(actors), Ok(window)) = (rig, actors, window.single()) else {
        return;
    };
    for (panel, node, xf, mut color) in &mut panels {
        let rect = super::rect_of(node, xf);
        let scale = window.scale_factor().max(0.01);
        let rect = Rect::from_corners(rect.min / scale, rect.max / scale);
        let rect = fade.bounds(rect);
        let covered = panel.picking
            || (actors.artificers.iter().filter(|w| w.alive))
                .any(|w| behind(rect, &rig, actors.size, w.pos, ARTIFICER))
            || (actors.bodies.iter()).any(|b| behind(rect, &rig, actors.size, b.pos, BALL));
        let previous = fade.alpha;
        if panel.picking {
            fade.alpha = Some(CLEAR);
        }
        let next = fade.advance(covered, time.delta_secs());
        for (_, mut fill, mut border) in &mut rows {
            if fill.is_added() || previous != Some(next) {
                highlight(next, &mut fill, &mut border);
            }
        }
        if (color.0.alpha() - next).abs() > 1e-3 {
            color.0.set_alpha(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_turn_highlight_yields_and_stays_clear_through_edge_jitter() {
        for width in [148., 256.] {
            let panel = Rect::new(0., 0., width, 134.);
            let mut fade = Fade::default();
            let mut fill = BackgroundColor(Color::WHITE);
            let mut border = BorderColor::all(Color::WHITE);
            assert_eq!(fade.advance(false, 0.), SOLID);
            let halfway = fade.advance(true, 0.1);
            assert!(halfway > CLEAR && halfway < SOLID);
            for offset in [1., -1., 2., -2.] {
                let covered = fade.bounds(panel).max.x > width + offset;
                let alpha = fade.advance(covered, 0.1);
                highlight(alpha, &mut fill, &mut border);
                assert!(fill.0.alpha() < 1e-5 && border.right.alpha() < 1e-5);
                assert_eq!(border.left.alpha(), 1.);
            }
            assert!(fade.bounds(panel).max.x < width + 6.);
            fade.advance(false, 0.1);
            highlight(fade.advance(false, 0.1), &mut fill, &mut border);
            assert!((fill.0.alpha() - TINT).abs() < 1e-5);
            assert!((border.top.alpha() - GLOW).abs() < 1e-5);
        }
    }

    #[test]
    fn a_player_counts_as_covered_from_the_first_visible_pixel() {
        // An arena of 512×288 cells at 2 pixels a cell in the middle of 1280×720.
        let rig = CameraRig::for_test(Vec2::ZERO, 2.0, Vec2::new(1280.0, 720.0));
        let panel = Rect::new(0.0, 0.0, 300.0, 200.0);
        let at = |x, y, half| behind(panel, &rig, (512, 288), Px { x, y }, half);
        // Its left edge is at 128 pixels, its top at 72: the panel ends at cell (86, 64).
        assert!(at(40, 40, ARTIFICER));
        assert!(at(96, 40, ARTIFICER));
        assert!(!at(98, 40, ARTIFICER));
        assert!(at(40, 81, ARTIFICER));
        assert!(!at(40, 83, ARTIFICER));
        assert!(!at(92, 40, BALL));
    }
}
