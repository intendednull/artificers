//! Match and editor notices. The world hint and UI layout both finish this frame
//! before we place the notices, so rebuilding the HUD never flashes them over the dock.
use super::{PrimaryWindow, UiGlobalTransform, rect_of};
use bevy::prelude::*;
use bevy::ui::CalculatedClip;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ForgeSlot {
    /// Right column below `testbox` (`left: 74.5%, width: 24.0%`), whole stack.
    #[default]
    BelowTestbox,
    /// Left column below `books` (`left: 1.5%, width: 15.0%`), whole stack.
    BelowBooks,
    /// Only one notice at a time (newest first, others after it), in the roomier column.
    NewestOnly { left_col: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ForgeNoticeView {
    pub slot: ForgeSlot,
    pub only: Option<ui::QaId>,
}

type ForgeSig = (IVec2, u32, bool, usize, Vec<(ui::QaId, String)>);

/// Tracks the active desktop Runic Anvil notice slot and single-notice rotation queue.
#[derive(Default)]
pub(super) struct ForgeNotices {
    sig: Option<ForgeSig>,
    slot: ForgeSlot,
    tried_other_single: bool,
    newest_key: Option<(ui::QaId, String)>,
    queue_ms: f32,
    prev_manual_ms: u64,
}

impl ForgeNotices {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn sync(
        &mut self,
        in_desktop_forge: bool,
        snap: &ui::UiSnapshot,
        order: &[ui::QaId],
        win_size: (f32, f32),
        scale: f32,
        manual_clock: bool,
        manual_elapsed_ms: u64,
        dt_secs: f32,
    ) -> ForgeNoticeView {
        if !in_desktop_forge {
            self.reset(manual_elapsed_ms);
            return ForgeNoticeView::default();
        }
        let mut newest_first: Vec<(ui::QaId, String)> = Vec::new();
        for id in order.iter().rev() {
            if id.as_str().starts_with("toast.")
                && let Some(n) = snap.nodes.get(id)
            {
                newest_first.push((id.clone(), n.label.clone()));
            }
        }
        for (id, n) in &snap.nodes {
            if id.as_str().starts_with("toast.") && !newest_first.iter().any(|(k, _)| k == id) {
                newest_first.push((id.clone(), n.label.clone()));
            }
        }
        if newest_first.is_empty() {
            self.reset(manual_elapsed_ms);
            return ForgeNoticeView::default();
        }
        let books_count = snap
            .nodes
            .keys()
            .filter(|k| k.as_str().starts_with("tab.craft.book."))
            .count();
        let has_follow = snap.nodes.contains_key(&ui::ids::PANEL_PARTY_FOLLOW.id());
        let sig: ForgeSig = (
            IVec2::new(win_size.0.round() as i32, win_size.1.round() as i32),
            scale.to_bits(),
            has_follow,
            books_count,
            newest_first.clone(),
        );
        if self.sig.as_ref() != Some(&sig) {
            self.sig = Some(sig);
            self.slot = ForgeSlot::BelowTestbox;
            self.tried_other_single = false;
        }
        if self.newest_key.as_ref() != newest_first.first() {
            self.newest_key = newest_first.first().cloned();
            self.queue_ms = 0.0;
        }
        let dt_ms = if manual_clock {
            manual_elapsed_ms.saturating_sub(self.prev_manual_ms) as f32
        } else {
            (dt_secs * 1000.0).clamp(0.0, 250.0)
        };
        self.prev_manual_ms = manual_elapsed_ms;
        let only = if matches!(self.slot, ForgeSlot::NewestOnly { .. }) && newest_first.len() > 1 {
            self.queue_ms += dt_ms;
            let slice_ms =
                (ui::model::TOAST_MS as f32 / newest_first.len() as f32).clamp(1100.0, 2000.0);
            let idx = ((self.queue_ms / slice_ms) as usize) % newest_first.len();
            Some(newest_first[idx].0.clone())
        } else {
            None
        };
        ForgeNoticeView {
            slot: self.slot,
            only,
        }
    }

    fn reset(&mut self, manual_elapsed_ms: u64) {
        self.sig = None;
        self.slot = ForgeSlot::BelowTestbox;
        self.tried_other_single = false;
        self.newest_key = None;
        self.queue_ms = 0.0;
        self.prev_manual_ms = manual_elapsed_ms;
    }

    fn fallback_to_books(&mut self) {
        self.slot = ForgeSlot::BelowBooks;
    }

    fn fallback_to_newest(&mut self, left_col: bool) {
        self.slot = ForgeSlot::NewestOnly { left_col };
    }

    fn try_other_single(&mut self) -> bool {
        if self.tried_other_single {
            return false;
        }
        if let ForgeSlot::NewestOnly { left_col } = &mut self.slot {
            *left_col = !*left_col;
            self.tried_other_single = true;
            return true;
        }
        false
    }
}

#[derive(Component)]
pub(super) enum Stack {
    Match { watching: bool },
    Editor,
    Forge(ForgeSlot),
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

/// Largest free vertical span strictly below `panel` in `[col_min_x, col_max_x]`.
/// Never uses any sliver above the panel.
fn free_below(
    panel: Option<Rect>,
    col_min_x: f32,
    col_max_x: f32,
    bottom: f32,
    margin: f32,
    regions: &[(&'static str, Rect)],
) -> (f32, f32) {
    let start_y = panel.map_or(margin, |r| r.max.y + margin);
    if start_y >= bottom {
        return (bottom, 0.0);
    }
    let obstacles: Vec<Rect> = regions
        .iter()
        .filter(|(_, r)| r.min.x < col_max_x + margin && r.max.x > col_min_x - margin)
        .map(|(_, r)| Rect::new(r.min.x, r.min.y - margin, r.max.x, r.max.y + margin))
        .collect();
    gap(start_y, bottom, bottom - start_y, obstacles)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn place(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut reading: Local<Reading>,
    mut synced: ResMut<super::Synced>,
    window: Single<&Window, With<PrimaryWindow>>,
    safe_area: Res<super::SafeAreaInsets>,
    stack: Query<(Entity, &Children, &Stack, &ChildOf)>,
    regions: Query<(Entity, &Region, &InheritedVisibility)>,
    children: Query<&Children>,
    mut nodes: Query<(&ComputedNode, &mut UiGlobalTransform)>,
    // The cast hint is published on the main thread.
    _main: bevy::ecs::system::NonSendMarker,
) {
    synced.notice_clip = None;
    let Ok((group, notices, stack, parent)) = stack.single() else {
        reading.ms = 0.;
        return;
    };
    let area = |e| nodes.get(e).ok().map(|(n, xf)| rect_of(n, xf));
    let Some(frame) = area(group) else { return };
    let height = frame.height();
    if height <= 0. {
        return;
    }
    let centre = frame.center().x;
    let (y, space) = match stack {
        Stack::Editor => {
            let Some(strip) = area(parent.parent()) else {
                return;
            };
            (
                strip.min.y + ((strip.height() - height).max(0.) * 0.5).round(),
                strip.height(),
            )
        }
        Stack::Forge(slot) => {
            let scale = window.scale_factor();
            let margin = (6. * scale).ceil();
            let win_w = window.width() * scale;
            let bottom = (window.height() - safe_area.bottom) * scale - margin;
            let mut testbox_rect: Option<Rect> = None;
            let mut books_rect: Option<Rect> = None;
            let mut visible_regions: Vec<(&'static str, Rect)> = Vec::new();
            for (e, region, visible) in &regions {
                if !visible.get() || region.0 == "top" {
                    continue;
                }
                let Some(r) = area(e).filter(|r| !r.is_empty()) else {
                    continue;
                };
                if region.0 == "testbox" {
                    testbox_rect = Some(testbox_rect.map_or(r, |b| b.union(r)));
                } else if region.0 == "books" {
                    books_rect = Some(books_rect.map_or(r, |b| b.union(r)));
                }
                visible_regions.push((region.0, r));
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
            let hide_probe = |commands: &mut Commands, synced: &mut super::Synced| {
                commands.entity(group).insert(Visibility::Hidden);
                synced.notice_clip = Some(Rect::EMPTY);
                synced.measure_dirty = true;
            };
            match *slot {
                ForgeSlot::BelowTestbox => {
                    if height <= right_space + 0.5 {
                        (right_y, right_space)
                    } else {
                        synced.forge_notices.fallback_to_books();
                        hide_probe(&mut commands, &mut synced);
                        return;
                    }
                }
                ForgeSlot::BelowBooks => {
                    if height <= left_space + 0.5 {
                        (left_y, left_space)
                    } else if notices.len() > 1 {
                        synced
                            .forge_notices
                            .fallback_to_newest(left_space >= right_space);
                        hide_probe(&mut commands, &mut synced);
                        return;
                    } else if right_space > left_space + 0.5 {
                        synced.forge_notices.fallback_to_newest(false);
                        hide_probe(&mut commands, &mut synced);
                        return;
                    } else {
                        (left_y, left_space)
                    }
                }
                ForgeSlot::NewestOnly { left_col } => {
                    let (col_y, col_space, other_space) = if left_col {
                        (left_y, left_space, right_space)
                    } else {
                        (right_y, right_space, left_space)
                    };
                    if height > col_space + 0.5
                        && other_space > 32.0
                        && synced.forge_notices.try_other_single()
                    {
                        hide_probe(&mut commands, &mut synced);
                        return;
                    }
                    (col_y, col_space)
                }
            }
        }
        Stack::Match { watching } => {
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
