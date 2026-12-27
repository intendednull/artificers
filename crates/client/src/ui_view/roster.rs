//! The list of players in a match turns see-through while somebody is behind it.
use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::window::PrimaryWindow;
use sim::Px;

use crate::camera::CameraRig;
use crate::game::{Actors, cell_to_world};

/// The background of the list, while it isn't see-through for another reason.
#[derive(Component)]
pub struct Panel;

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
/// The whole way takes a fifth of a second.
const FADE_PER_SEC: f32 = (SOLID - CLEAR) * 5.0;
/// Half the size of an Artificer with the sign over the head, and half of a Ball's, in cells.
const ARTIFICER: Vec2 = Vec2::new(7.0, 18.0);
const BALL: Vec2 = Vec2::splat(4.0);

/// Whether something of `half` cells around `at` is behind `panel` (logical window pixels).
fn behind(panel: Rect, rig: &CameraRig, size: (u16, u16), at: Px, half: Vec2) -> bool {
    let world = cell_to_world(Vec2::new(at.x as f32, at.y as f32), size) - rig.center;
    let center = rig.view / 2.0 + Vec2::new(world.x, -world.y) * rig.ppc;
    let thing = Rect::from_center_half_size(center, half * rig.ppc);
    !panel.intersect(thing).is_empty()
}

pub fn see_through(
    time: Res<Time<Real>>,
    rig: Option<Res<CameraRig>>,
    actors: Option<Res<Actors>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut panels: Query<(&ComputedNode, &UiGlobalTransform, &mut BackgroundColor), With<Panel>>,
    mut alpha: Local<Option<f32>>,
) {
    let (Some(rig), Some(actors), Ok(window)) = (rig, actors, window.single()) else {
        return;
    };
    for (node, xf, mut color) in &mut panels {
        let rect = super::rect_of(node, xf);
        let scale = window.scale_factor().max(0.01);
        let rect = Rect::from_corners(rect.min / scale, rect.max / scale);
        let covered = (actors.artificers.iter().filter(|w| w.alive))
            .any(|w| behind(rect, &rig, actors.size, w.pos, ARTIFICER))
            || (actors.bodies.iter()).any(|b| behind(rect, &rig, actors.size, b.pos, BALL));
        let goal = if covered { CLEAR } else { SOLID };
        let step = FADE_PER_SEC * time.delta_secs().min(0.1);
        let now = alpha.unwrap_or(goal);
        let next = now + (goal - now).clamp(-step, step);
        *alpha = Some(next);
        if (color.0.alpha() - next).abs() > 1e-3 {
            color.0.set_alpha(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_counts_as_covered_from_the_first_visible_pixel() {
        // An arena of 512×288 cells at 2 pixels a cell in the middle of 1280×720.
        let rig = CameraRig::for_test(Vec2::ZERO, 2.0, Vec2::new(1280.0, 720.0));
        let panel = Rect::new(0.0, 0.0, 300.0, 200.0);
        let at = |x, y, half| behind(panel, &rig, (512, 288), Px { x, y }, half);
        // Its left edge is at 128 pixels, its top at 72: the panel ends at cell (86, 64).
        assert!(at(40, 40, ARTIFICER));
        assert!(at(92, 40, ARTIFICER));
        assert!(!at(94, 40, ARTIFICER));
        assert!(at(40, 81, ARTIFICER));
        assert!(!at(40, 83, ARTIFICER));
        assert!(!at(92, 40, BALL));
    }
}
