//! Phone matches only. The world hint and UI layout both finish this frame
//! before we place the notices, so rebuilding the HUD never flashes them over the dock.
use super::{PrimaryWindow, UiGlobalTransform, rect_of};
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct Stack;

#[derive(Component)]
pub(super) struct Region(pub &'static str);

/// First full-height space below the turn pill. If several notices arrive
/// together and no space is tall enough, fit the stack into the largest gap.
fn gap(mut top: f32, bottom: f32, height: f32, mut obstacles: Vec<Rect>) -> (f32, f32) {
    obstacles.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    let mut best = (top, 0.);
    for area in obstacles {
        if area.max.y <= top || area.min.y >= bottom {
            continue;
        }
        let space = area.min.y - top;
        if space >= height {
            return (top, height);
        }
        if space > best.1 {
            best = (top, space);
        }
        top = top.max(area.max.y);
    }
    if bottom - top > best.1 {
        (top, (bottom - top).min(height))
    } else {
        best
    }
}

pub(super) fn place(
    window: Single<&Window, With<PrimaryWindow>>,
    stack: Query<(Entity, &Children), With<Stack>>,
    regions: Query<(Entity, &Region)>,
    children: Query<&Children>,
    mut nodes: Query<(&ComputedNode, &mut UiGlobalTransform)>,
    // The cast hint is published on the main thread.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let Ok((group, notices)) = stack.single() else {
        return;
    };
    let area = |e| nodes.get(e).ok().map(|(n, xf)| rect_of(n, xf));
    let Some(frame) = area(group) else { return };
    let height = frame.height();
    if height <= 0. {
        return;
    }
    let scale = window.scale_factor();
    let margin = (4. * scale).ceil();
    let half = notices
        .iter()
        .filter_map(area)
        .map(|r| r.width() * 0.5)
        .fold(0., f32::max);
    let mut top = frame.min.y;
    let mut bottom = window.height() * scale;
    let mut obstacles = Vec::new();
    for (e, region) in &regions {
        let Some(r) = area(e).filter(|r| !r.is_empty()) else {
            continue;
        };
        match region.0 {
            "top" => top = r.max.y + margin,
            "bars" | "dock" | "pad" | "actions" => bottom = bottom.min(r.min.y - margin),
            _ => obstacles.push(r),
        }
    }
    if let Some((_, hint)) = crate::cast_hint::said() {
        obstacles.push(Rect::from_corners(hint.min * scale, hint.max * scale));
    }
    let centre = frame.center().x;
    obstacles.retain_mut(|r| {
        r.min.y -= margin;
        r.max.y += margin;
        r.min.x < centre + half + margin && r.max.x > centre - half - margin
    });
    let (y, space) = gap(top, bottom, height, obstacles);
    // Layout starts from the original node styles on every frame. Translate
    // the whole stack including its text before measuring and drawing it.
    let factor = (space / height).min(1.);
    let origin = Vec2::new(centre, frame.min.y);
    let target = Vec2::new(centre, y);
    for entity in std::iter::once(group).chain(children.iter_descendants(group)) {
        if let Ok((_, mut xf)) = nodes.get_mut(entity) {
            let mut transform = xf.affine();
            transform.translation = target + (transform.translation - origin) * factor;
            transform.matrix2 *= factor;
            *xf = transform.into();
        }
    }
}
