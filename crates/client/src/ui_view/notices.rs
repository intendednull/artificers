//! Phone matches only. The world hint and UI layout both finish this frame
//! before we place the notices, so rebuilding the HUD never flashes them over the dock.
use super::{PrimaryWindow, UiGlobalTransform, rect_of};
use bevy::prelude::*;
use bevy::ui::CalculatedClip;

#[derive(Component)]
pub(super) struct Stack {
    pub watching: bool,
}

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

#[allow(clippy::too_many_arguments)]
pub(super) fn place(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut scrolling: Local<f32>,
    mut synced: ResMut<super::Synced>,
    window: Single<&Window, With<PrimaryWindow>>,
    safe_area: Res<super::SafeAreaInsets>,
    stack: Query<(Entity, &Children, &Stack)>,
    regions: Query<(Entity, &Region, &InheritedVisibility)>,
    children: Query<&Children>,
    mut nodes: Query<(&ComputedNode, &mut UiGlobalTransform)>,
    // The cast hint is published on the main thread.
    _main: bevy::ecs::system::NonSendMarker,
) {
    synced.notice_clip = None;
    let Ok((group, notices, stack)) = stack.single() else {
        *scrolling = 0.;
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
    let mut bottom = (window.height() - safe_area.bottom) * scale;
    let mut obstacles = Vec::new();
    for (e, region, visible) in &regions {
        // HUD regions exist only while shown. The joystick is persistent.
        if region.0 == "joystick" && !visible.get() {
            continue;
        }
        let Some(r) = area(e).filter(|r| !r.is_empty()) else {
            continue;
        };
        match region.0 {
            "top" => top = r.max.y + margin,
            "watch" if stack.watching => bottom = bottom.min(r.min.y - margin),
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
    // A rare stack taller than the gap scrolls through it. Hold the first
    // and last lines still for a quarter of the notice lifetime each.
    let factor = (space / height).clamp(11. / 13., 1.);
    let overflow = height * factor - space;
    let mut target = Vec2::new(centre, y);
    let origin = Vec2::new(centre, frame.min.y);
    if overflow > 0.5 {
        let clip = Rect::new(frame.min.x, y, frame.max.x, y + space);
        synced.notice_clip = Some(clip);
        let elapsed = *scrolling / ui::model::TOAST_MS as f32;
        target.y -= (overflow * (2. * elapsed - 0.5).clamp(0., 1.)).round();
        *scrolling += time.delta_secs() * 1000.;
    } else {
        *scrolling = 0.;
    }
    for entity in std::iter::once(group).chain(children.iter_descendants(group)) {
        if let Ok((_, mut xf)) = nodes.get_mut(entity) {
            let mut transform = xf.affine();
            transform.translation = target + (transform.translation - origin) * factor;
            transform.matrix2 *= factor;
            *xf = transform.into();
            if let Some(clip) = synced.notice_clip {
                commands.entity(entity).insert(
                    CalculatedClip::default().with_rect(clip, &UiGlobalTransform::default()),
                );
            }
        }
    }
}
