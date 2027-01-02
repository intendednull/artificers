//! Match and editor notices. The world hint and UI layout both finish this frame
//! before we place the notices, so rebuilding the HUD never flashes them over the dock.
use super::{PrimaryWindow, UiGlobalTransform, rect_of};
use bevy::prelude::*;
use bevy::ui::CalculatedClip;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ForgeColumn {
    /// Right column below `testbox` (`left: 74.5%, width: 24.0%`).
    #[default]
    Right,
    /// Left column below `books` (`left: 1.5%, width: 15.0%`).
    Left,
    /// Neither column fits the whole stack; scroll inside the roomier of the two.
    Scroll { left: bool },
}

impl ForgeColumn {
    pub(super) fn is_left(self) -> bool {
        matches!(self, Self::Left | Self::Scroll { left: true })
    }
}

pub(super) type ForgeSig = (IVec2, u32, bool, usize, Vec<(ui::QaId, String)>);

/// Resets desktop Runic Anvil column selection back to below `testbox` whenever the screen,
/// viewport, scale, book count, party follow bar, or active notice set changes.
pub(super) fn sync_forge_column(
    col: &mut ForgeColumn,
    sig_slot: &mut Option<ForgeSig>,
    in_desktop_forge: bool,
    snap: &ui::UiSnapshot,
    win_size: (f32, f32),
    scale: f32,
) -> ForgeColumn {
    if !in_desktop_forge {
        *sig_slot = None;
        *col = ForgeColumn::Right;
        return *col;
    }
    let toasts: Vec<(ui::QaId, String)> = snap
        .nodes
        .iter()
        .filter(|(id, _)| id.as_str().starts_with("toast."))
        .map(|(id, n)| (id.clone(), n.label.clone()))
        .collect();
    if toasts.is_empty() {
        *sig_slot = None;
        *col = ForgeColumn::Right;
        return *col;
    }
    let books = snap
        .nodes
        .keys()
        .filter(|k| k.as_str().starts_with("tab.craft.book."))
        .count();
    let has_follow = snap.nodes.contains_key(&ui::ids::PANEL_PARTY_FOLLOW.id());
    let sig: ForgeSig = (
        IVec2::new(win_size.0.round() as i32, win_size.1.round() as i32),
        scale.to_bits(),
        has_follow,
        books,
        toasts,
    );
    if sig_slot.as_ref() != Some(&sig) {
        *sig_slot = Some(sig);
        *col = ForgeColumn::Right;
    }
    *col
}

#[derive(Component)]
pub(super) enum Stack {
    Match { watching: bool },
    Editor,
    Forge(ForgeColumn),
    PostSummary,
}

/// A HUD rebuild keeps the position, but a replacement notice starts at its first line.
#[derive(Default)]
pub(super) struct Reading {
    messages: Vec<(ui::QaId, String)>,
    ms: f32,
}

impl Reading {
    fn advance(&mut self, snap: &ui::UiSnapshot, dt: f32) -> f32 {
        let messages = snap
            .nodes
            .iter()
            .filter(|(id, _)| id.as_str().starts_with("toast."))
            .map(|(id, n)| (id, &n.label));
        if !self
            .messages
            .iter()
            .map(|(id, text)| (id, text))
            .eq(messages.clone())
        {
            self.messages = messages
                .map(|(id, text)| (id.clone(), text.clone()))
                .collect();
            self.ms = 0.;
        }
        let elapsed = self.ms / ui::model::TOAST_MS as f32;
        self.ms += dt * 1000.;
        elapsed
    }
}

/// A named part of the screen on its node.
#[derive(Component)]
pub(crate) struct Region(pub &'static str);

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

/// Largest free vertical span strictly below `panel` in `[col_min_x, col_max_x]`.
/// Never uses any sliver above the panel.
fn free_below(
    panel: Option<Rect>,
    col_min_x: f32,
    col_max_x: f32,
    bottom: f32,
    margin: f32,
    regions: &[Rect],
) -> (f32, f32) {
    let start_y = panel.map_or(margin, |r| r.max.y + margin);
    if start_y >= bottom {
        return (bottom, 0.0);
    }
    let obstacles: Vec<Rect> = regions
        .iter()
        .filter(|r| r.min.x < col_max_x + margin && r.max.x > col_min_x - margin)
        .map(|r| Rect::new(r.min.x, r.min.y - margin, r.max.x, r.max.y + margin))
        .collect();
    gap(start_y, bottom, bottom - start_y, obstacles)
}

type PlaceNodes<'w, 's> = Query<
    'w,
    's,
    (
        &'static ComputedNode,
        &'static mut UiGlobalTransform,
        Option<&'static mut Visibility>,
        Option<&'static mut InheritedVisibility>,
    ),
>;

#[allow(clippy::too_many_arguments)]
pub(super) fn place(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut reading: Local<Reading>,
    mut synced: ResMut<super::Synced>,
    window: Single<&Window, With<PrimaryWindow>>,
    safe_area: Res<super::SafeAreaInsets>,
    stack: Query<(Entity, &Children, &Stack, &ChildOf)>,
    regions: Query<(Entity, &Region)>,
    children: Query<&Children>,
    mut nodes: PlaceNodes,
    // The cast hint is published on the main thread.
    _main: bevy::ecs::system::NonSendMarker,
) {
    synced.notice_clip = None;
    let Ok((group, notices, stack, parent)) = stack.single() else {
        reading.ms = 0.;
        return;
    };
    let Ok((frame_node, frame_xf, ..)) = nodes.get(group) else {
        return;
    };
    let frame = rect_of(frame_node, frame_xf);
    let height = frame.height();
    if height <= 0. {
        return;
    }
    let centre = frame.center().x;
    let (y, space) = match stack {
        Stack::Editor => {
            let Ok((strip_node, strip_xf, ..)) = nodes.get(parent.parent()) else {
                return;
            };
            let strip = rect_of(strip_node, strip_xf);
            (
                strip.min.y + ((strip.height() - height).max(0.) * 0.5).round(),
                strip.height(),
            )
        }
        Stack::Forge(col) => {
            let scale = window.scale_factor();
            let margin = (6. * scale).ceil();
            let win_w = window.width() * scale;
            let bottom = (window.height() - safe_area.bottom) * scale - margin;
            let mut testbox_rect: Option<Rect> = None;
            let mut books_rect: Option<Rect> = None;
            let mut visible_regions: Vec<Rect> = Vec::new();
            for (e, region) in &regions {
                let Ok((n, xf, _, iv)) = nodes.get(e) else {
                    continue;
                };
                if !iv.is_some_and(|v| v.get()) || region.0 == "top" {
                    continue;
                }
                let r = rect_of(n, xf);
                if r.is_empty() {
                    continue;
                }
                if region.0 == "testbox" {
                    testbox_rect = Some(testbox_rect.map_or(r, |b| b.union(r)));
                } else if region.0 == "books" {
                    books_rect = Some(books_rect.map_or(r, |b| b.union(r)));
                }
                visible_regions.push(r);
            }
            let (right_y, right_space) = free_below(
                testbox_rect,
                0.745 * win_w,
                0.985 * win_w,
                bottom,
                margin,
                &visible_regions,
            );
            let (left_y, left_space) = free_below(
                books_rect,
                0.015 * win_w,
                0.165 * win_w,
                bottom,
                margin,
                &visible_regions,
            );
            let next = match *col {
                ForgeColumn::Right if height <= right_space + 0.5 => Ok((right_y, right_space)),
                ForgeColumn::Right => Err(ForgeColumn::Left),
                ForgeColumn::Left if height <= left_space + 0.5 => Ok((left_y, left_space)),
                ForgeColumn::Left if left_space >= right_space => {
                    synced.forge_col = ForgeColumn::Scroll { left: true };
                    Ok((left_y, left_space))
                }
                ForgeColumn::Left => Err(ForgeColumn::Scroll { left: false }),
                ForgeColumn::Scroll { left: true } => Ok((left_y, left_space)),
                ForgeColumn::Scroll { left: false } => Ok((right_y, right_space)),
            };
            match next {
                Ok(placed) => placed,
                Err(next_col) => {
                    // The group starts hidden; keep it and its descendants hidden immediately
                    // on probe frames instead of deferring Visibility::Hidden via Commands.
                    synced.forge_col = next_col;
                    synced.notice_clip = Some(Rect::EMPTY);
                    synced.measure_dirty = true;
                    for entity in std::iter::once(group).chain(children.iter_descendants(group)) {
                        if let Ok((_, _, vis, iv)) = nodes.get_mut(entity) {
                            if entity == group
                                && let Some(mut v) = vis
                                && *v != Visibility::Hidden
                            {
                                *v = Visibility::Hidden;
                            }
                            if let Some(mut iv) = iv
                                && iv.get()
                            {
                                *iv = InheritedVisibility::HIDDEN;
                            }
                        }
                    }
                    return;
                }
            }
        }
        Stack::PostSummary => {
            let scale = window.scale_factor();
            let margin = (8. * scale).ceil();
            let mut footer_top = (window.height() - safe_area.bottom) * scale - margin;
            for (e, region) in &regions {
                if region.0 != "post_footer" {
                    continue;
                }
                if let Ok((n, xf, _, iv)) = nodes.get(e)
                    && iv.is_some_and(|v| v.get())
                {
                    let r = rect_of(n, xf);
                    if !r.is_empty() {
                        footer_top = footer_top.min(r.min.y - margin);
                    }
                }
            }
            let avail = (footer_top - margin).max(0.);
            ((footer_top - height).max(margin), avail)
        }
        Stack::Match { watching } => {
            let scale = window.scale_factor();
            let margin = (4. * scale).ceil();
            let half = notices
                .iter()
                .filter_map(|e| nodes.get(e).ok().map(|(n, xf, ..)| rect_of(n, xf)))
                .map(|r| r.width() * 0.5)
                .fold(0., f32::max);
            let mut top = frame.min.y;
            let mut bottom = (window.height() - safe_area.bottom) * scale;
            let mut obstacles = Vec::new();
            for (e, region) in &regions {
                let Ok((n, xf, _, iv)) = nodes.get(e) else {
                    continue;
                };
                // HUD regions exist only while shown. The joystick is persistent.
                if region.0 == "joystick" && !iv.is_some_and(|v| v.get()) {
                    continue;
                }
                let r = rect_of(n, xf);
                if r.is_empty() {
                    continue;
                }
                match region.0 {
                    "top" => top = r.max.y + margin,
                    "watch" if *watching => bottom = bottom.min(r.min.y - margin),
                    "bars" | "dock" | "pad" | "actions" => bottom = bottom.min(r.min.y - margin),
                    _ => obstacles.push(r),
                }
            }
            if let Some((_, hint)) = crate::cast_hint::said() {
                obstacles.push(Rect::from_corners(hint.min * scale, hint.max * scale));
            }

            obstacles.retain_mut(|r| {
                r.min.y -= margin;
                r.max.y += margin;
                r.min.x < centre + half + margin && r.max.x > centre - half - margin
            });
            gap(top, bottom, height, obstacles)
        }
    };
    // Layout starts from the original node styles on every frame. Translate
    // the whole stack including its text before measuring and drawing it.
    // A rare stack taller than the gap scrolls through it. Hold the first
    // and last lines still for a quarter of the notice lifetime each.
    let factor = if matches!(stack, Stack::Editor) {
        1.
    } else {
        (space / height).clamp(11. / 13., 1.)
    };
    let overflow = height * factor - space;
    let mut target = Vec2::new(centre, y);
    let origin = Vec2::new(centre, frame.min.y);
    if overflow > 0.5 {
        let clip = Rect::new(frame.min.x, y, frame.max.x, y + space);
        synced.notice_clip = Some(clip);
        let elapsed = synced
            .snap
            .as_deref()
            .map_or(0., |snap| reading.advance(snap, time.delta_secs()));
        target.y -= (overflow * (2. * elapsed - 0.5).clamp(0., 1.)).round();
        synced.measure_dirty = true;
    } else {
        reading.ms = 0.;
    }
    let reveal_forge = matches!(stack, Stack::Forge(_));
    for entity in std::iter::once(group).chain(children.iter_descendants(group)) {
        if let Ok((_, mut xf, vis, iv)) = nodes.get_mut(entity) {
            let mut transform = xf.affine();
            transform.translation = target + (transform.translation - origin) * factor;
            transform.matrix2 *= factor;
            *xf = transform.into();
            if reveal_forge {
                if entity == group
                    && let Some(mut v) = vis
                    && *v != Visibility::Inherited
                {
                    *v = Visibility::Inherited;
                }
                if let Some(mut iv) = iv
                    && !iv.get()
                {
                    *iv = InheritedVisibility::VISIBLE;
                }
            }
            if let Some(clip) = synced.notice_clip {
                commands.entity(entity).insert(
                    CalculatedClip::default().with_rect(clip, &UiGlobalTransform::default()),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::{ProfileEvent, UiAction, ids};

    #[test]
    fn an_overflowing_replacement_starts_at_its_own_first_line() {
        let mut reading = Reading::default();
        let mut shell = ui::shell::HeadlessShell::stub();
        let say = |text: &str| UiAction::Profile(ProfileEvent::Notice(text.into()));
        shell.act(say("First notice"));
        let first = shell.snapshot();
        assert!(first.nodes.contains_key(&ids::TOAST_PROFILE_NOTICE.id()));
        assert_eq!(reading.advance(&first, 1.), 0.);
        assert!(reading.advance(&shell.snapshot(), 0.2) > 0.);
        shell.act(say("Second notice"));
        assert_eq!(reading.advance(&shell.snapshot(), 0.1), 0.);
    }
}
