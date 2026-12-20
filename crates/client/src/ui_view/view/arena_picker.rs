//! Browse local arena documents without changing the level in the room.
//! Only committing an option dispatches the usual map selection action.
use super::*;

/// Pick a whole number of rows, so a cropped card can never receive a tap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui_view) struct Grid {
    cols: usize,
    rows: usize,
    count: usize,
    pub cursor: usize,
    pub browsing: bool,
}

impl Grid {
    pub fn new(
        compact: bool,
        size: Vec2,
        count: usize,
        selected: Option<usize>,
        cursor: Option<usize>,
    ) -> Option<Self> {
        if count == 0 {
            return None;
        }
        let (cols, rows) = if compact {
            let cols = ((size.x / 157.).floor() as usize).clamp(2, 5);
            (
                cols,
                if size.y >= 450. {
                    3
                } else if size.y >= 292. {
                    2
                } else {
                    1
                },
            )
        } else {
            (5, 3)
        };
        Some(Self {
            cols,
            rows,
            count,
            cursor: cursor.or(selected).unwrap_or(0).min(count - 1),
            browsing: cursor.is_some(),
        })
    }

    pub fn page_size(self) -> usize {
        self.cols * self.rows
    }

    pub fn start(self) -> usize {
        self.cursor / self.page_size() * self.page_size()
    }

    pub fn next_page(self, forward: bool) -> usize {
        let start = self.start();
        if forward {
            let next = start + self.page_size();
            if next < self.count { next } else { self.cursor }
        } else if start > 0 {
            start - self.page_size()
        } else {
            self.cursor
        }
    }

    pub fn navigate(self, key: KeyCode) -> Option<usize> {
        let last = self.count - 1;
        Some(match key {
            KeyCode::ArrowLeft => self.cursor.saturating_sub(1),
            KeyCode::ArrowRight => (self.cursor + 1).min(last),
            KeyCode::ArrowUp => self.cursor.saturating_sub(self.cols),
            KeyCode::ArrowDown => (self.cursor + self.cols).min(last),
            KeyCode::PageUp => self.next_page(false),
            KeyCode::PageDown => self.next_page(true),
            KeyCode::Home => 0,
            KeyCode::End => last,
            _ => return None,
        })
    }
}

/// Measure the actual picture independently of the tappable card.
#[derive(Component)]
pub(in crate::ui_view) struct Thumbnail(pub usize);

fn label(
    parent: &mut ChildSpawnerCommands,
    t: &Theme,
    text: impl Into<String>,
    size: f32,
    color: Color,
) {
    parent.spawn((
        Text::new(text),
        t.body_font_px(size),
        TextLayout::no_wrap(),
        TextColor(color),
    ));
}

fn button(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    label_text: &'static str,
    index: Option<usize>,
    enabled: bool,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let line = if enabled { t.brass } else { t.ink_border };
    let mut e = row.spawn((
        Node {
            width: Val::Px(if compact { 61. } else { 90. }),
            height: Val::Px(44.),
            border: UiRect::all(Val::Px(1.)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            flex_shrink: 0.,
            ..default()
        },
        t.metal
            .plate(if enabled { Finish::Card } else { Finish::Inset }),
        BorderColor::all(line),
        Hit::ArenaPage {
            label: label_text,
            index,
        },
        LAYER_DROPDOWN,
    ));
    if enabled {
        e.insert(BaseBorder::all(line));
    }
    e.with_children(|b| {
        label(
            b,
            t,
            label_text,
            if compact { 13. } else { 16. },
            if enabled { t.parchment } else { t.ash },
        )
    });
}

pub(super) fn show(root: &mut ChildSpawnerCommands, ctx: &BuildCtx, sel: &QaId, grid: Grid) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let mut size = ctx.usable_viewport() - Vec2::splat(if compact { 10. } else { 44. });
    size = size.min(Vec2::new(1168., 650.));
    let pad = if compact { 7. } else { 19. };
    let gap = if compact { 6. } else { 12. };
    let heading = if compact { 44. } else { 54. };
    let inner = size - Vec2::splat(2. * (pad + 2.));
    let width = ((inner.x - gap * (grid.cols - 1) as f32) / grid.cols as f32).floor();
    let height = ((inner.y - heading - gap * grid.rows as f32) / grid.rows as f32).floor();
    let page = grid.start() / grid.page_size() + 1;
    let pages = grid.count.div_ceil(grid.page_size());
    let choices = &ctx.canvases.choices;
    let opts = (ctx.options)(sel);

    root.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.),
            height: Val::Percent(100.),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(t.void.with_alpha(0.88)),
        Hit::Blocker,
        LAYER_DROPDOWN,
        ZIndex(110),
    ))
    .with_children(|scrim| {
        scrim
            .spawn((
                Node {
                    width: Val::Px(size.x),
                    height: Val::Px(size.y),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(pad)),
                    border: UiRect::all(Val::Px(2.)),
                    row_gap: Val::Px(gap),
                    ..default()
                },
                t.metal.plate(Finish::Panel),
                BorderColor::all(t.brass),
            ))
            .with_children(|panel| {
                panel
                    .spawn(Node {
                        width: Val::Percent(100.),
                        height: Val::Px(heading),
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(gap),
                        flex_shrink: 0.,
                        ..default()
                    })
                    .with_children(|bar| {
                        if size.x >= 450. {
                            bar.spawn((
                                Text::new("Choose an arena"),
                                TextLayout::no_wrap(),
                                t.header_font_px(if compact { 24. } else { 38. }),
                                TextColor(t.brass_bright),
                            ));
                        }
                        if !compact {
                            let saved = grid.count.saturating_sub(choices.starters);
                            label(
                                bar,
                                t,
                                format!("{} arenas · {saved} saved", choices.starters),
                                14.,
                                t.ash,
                            );
                        }
                        bar.spawn(Node {
                            flex_grow: 1.,
                            ..default()
                        });
                        if pages > 1 {
                            button(bar, ctx, "Prev", Some(grid.next_page(false)), page > 1);
                            label(
                                bar,
                                t,
                                format!("{page} / {pages}"),
                                if compact { 13. } else { 16. },
                                t.parchment,
                            );
                            button(bar, ctx, "Next", Some(grid.next_page(true)), page < pages);
                        }
                        button(bar, ctx, "Back", None, true);
                    });
                let end = (grid.start() + grid.page_size()).min(grid.count);
                for row_start in (grid.start()..end).step_by(grid.cols) {
                    panel
                        .spawn(Node {
                            width: Val::Percent(100.),
                            height: Val::Px(height),
                            column_gap: Val::Px(gap),
                            flex_shrink: 0.,
                            ..default()
                        })
                        .with_children(|row| {
                            for i in row_start..(row_start + grid.cols).min(end) {
                                let Some((name, true)) = opts.get(i) else {
                                    continue;
                                };
                                card(row, ctx, grid, i, name, Vec2::new(width, height));
                            }
                        });
                }
            });
    });
}

fn card(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    grid: Grid,
    i: usize,
    name: &str,
    size: Vec2,
) {
    let width = size.x;
    let height = size.y;
    let choices = &ctx.canvases.choices;
    let compact = ctx.compact();
    let t = ctx.theme;
    let Some(doc) = choices.doc(i) else { return };
    let Some(image) = choices.art.get(i) else {
        return;
    };
    let current = choices.selected == Some(i);
    let focused = grid.browsing && grid.cursor == i;
    let stroke = if focused {
        t.cyan
    } else if current {
        t.brass_bright
    } else {
        t.ink_border
    };
    row.spawn((
        Node {
            width: Val::Px(width),
            height: Val::Px(height),
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(2.)),
            overflow: Overflow::clip(),
            row_gap: Val::Px(if compact { 1. } else { 3. }),
            ..default()
        },
        BorderColor::all(stroke),
        BaseBorder::all(stroke),
        BackgroundColor(if current {
            t.slate_panel.mix(&t.brass, 0.13)
        } else {
            t.slate_bg
        }),
        Hit::Option {
            select: ui::ids::SELECT_LOBBY_MAP.id(),
            option: name.to_owned(),
        },
        LAYER_DROPDOWN,
    ))
    .with_children(|tile| {
        let pic_h = ((width - 10.) * 9. / 16.)
            .min(height - if compact { 40. } else { 55. })
            .floor();
        tile.spawn((
            Thumbnail(i),
            ImageNode::new(image.clone()),
            Node {
                width: Val::Px((pic_h * 16. / 9.).floor()),
                height: Val::Px(pic_h),
                flex_shrink: 0.,
                ..default()
            },
        ));
        let custom = i >= choices.starters;
        let title = if custom {
            doc.name.as_str()
        } else {
            name.strip_prefix("The ").unwrap_or(name)
        };
        let font = if compact { 12. } else { 16. };
        let chars = ((width - 10.) / (font * 0.60)).floor() as usize;
        label(
            tile,
            t,
            truncate_chars(title, chars),
            font,
            if current { t.brass_bright } else { t.parchment },
        );
        let tier = content::MapSizeTier::of_dims(doc.w, doc.h);
        let meta = if compact {
            format!("{} {}×{}", tier.label(), doc.w, doc.h)
        } else {
            format!(
                "{} {}×{} · {} spawns",
                tier.label(),
                doc.w,
                doc.h,
                doc.spawns.len()
            )
        };
        label(
            tile,
            t,
            meta,
            if compact { 11. } else { 13. },
            if tier == content::MapSizeTier::Large {
                t.amber
            } else {
                t.ash
            },
        );
        if current || custom {
            let tag = match (current, custom) {
                (true, false) => "Current".to_owned(),
                (true, true) => {
                    format!("Current · {}", i + 1 - choices.starters)
                }
                _ => format!("Saved {}", i + 1 - choices.starters),
            };
            tile.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(4.),
                    top: Val::Px(4.),
                    padding: UiRect::axes(Val::Px(4.), Val::Px(2.)),
                    ..default()
                },
                BackgroundColor(t.void.with_alpha(0.93)),
            ))
            .with_children(|badge| {
                label(
                    badge,
                    t,
                    tag,
                    if compact { 10. } else { 12. },
                    if current { t.brass_bright } else { t.cyan },
                )
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_map_is_reachable_and_reopening_returns_to_its_page() {
        for (compact, size, limit) in [
            (false, Vec2::new(1280., 720.), 15),
            (true, Vec2::new(844., 390.), 10),
            (true, Vec2::new(712., 344.), 8),
            (true, Vec2::new(320., 240.), 2),
        ] {
            assert!(Grid::new(compact, size, 0, None, None).is_none());
            for count in [1, 8, 15, 23, 31] {
                let mut covered = Vec::new();
                let mut cursor = 0;
                loop {
                    let grid = Grid::new(compact, size, count, Some(cursor), None).unwrap();
                    assert!(!grid.browsing);
                    assert_eq!(grid.page_size(), limit);
                    assert_eq!(grid.start(), cursor);
                    assert_eq!(grid.navigate(KeyCode::End), Some(count - 1));
                    covered.extend(cursor..(cursor + limit).min(count));
                    let next = grid.next_page(true);
                    if next == cursor {
                        break;
                    }
                    let page = Grid::new(compact, size, count, None, Some(next)).unwrap();
                    assert!(page.browsing);
                    assert_eq!(page.next_page(false), cursor);
                    cursor = next;
                }
                assert_eq!(covered, (0..count).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn keys_browse_in_two_dimensions_across_the_page_boundary() {
        let from =
            |index| Grid::new(true, Vec2::new(712., 344.), 15, Some(4), Some(index)).unwrap();
        assert_eq!(from(7).navigate(KeyCode::ArrowRight), Some(8));
        assert_eq!(from(8).navigate(KeyCode::ArrowLeft), Some(7));
        assert_eq!(from(4).navigate(KeyCode::ArrowDown), Some(8));
        assert_eq!(from(8).navigate(KeyCode::ArrowUp), Some(4));
        assert_eq!(from(0).navigate(KeyCode::PageDown), Some(8));
        assert_eq!(from(14).navigate(KeyCode::PageUp), Some(0));
        assert_eq!(from(14).navigate(KeyCode::ArrowRight), Some(14));
        assert_eq!(from(20).cursor, 14);
        assert_eq!(from(12).navigate(KeyCode::Escape), None);
    }
}
