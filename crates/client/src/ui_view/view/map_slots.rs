//! The existing maps and the destructive button never occupy the same
//! coordinates. A second tap on a tile can only select the tile again.
use super::*;
use ui::ids::*;

pub(super) fn render(scrim: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let t = ctx.theme;
    let available = ctx.usable_viewport();
    let compact = ctx.compact() || available.y < 540.;
    let pad = if compact { 8. } else { 18. };
    let gap = if compact { 5. } else { 10. };
    let width = (available.x - 22.).clamp(276., 910.);
    let tile_w = ((width - 2. * pad - 4. - 3. * gap) / 4.).floor();
    let image_w = (tile_w - 10.).min(if compact {
        (available.y - 207.).max(54.) * 8. / 9.
    } else {
        190.
    });
    let modal = MODAL_CANVAS_REPLACE.id();
    let selected = (0..8).find(|&i| {
        BTN_CANVAS_REPLACE_SLOT
            .at(i)
            .and_then(|id| snap.nodes.get(&id))
            .is_some_and(|n| n.selected)
    });
    scrim
        .spawn((
            QaTag(modal.clone()),
            LAYER_MODAL,
            Hit::Blocker,
            Node {
                width: Val::Px(width),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(pad)),
                row_gap: Val::Px(gap),
                border: UiRect::all(Val::Px(2.)),
                ..default()
            },
            BackgroundColor(t.slate_bg),
            BorderColor::all(t.brass),
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new(snap.nodes[&modal].label.clone()),
                t.header_font_px(if compact { 24. } else { 35. }),
                TextColor(t.brass_bright),
            ));
            let help = if let Some(n) = selected {
                format!("Map {} will be replaced. This cannot be undone.", n + 1)
            } else {
                "Select a map to replace, or keep editing and export a copy.".to_owned()
            };
            panel.spawn((
                Text::new(help),
                t.body_font_px(if compact { 13. } else { 16. }),
                TextColor(if selected.is_some() {
                    t.amber
                } else {
                    t.parchment
                }),
            ));
            for row in 0..2 {
                panel
                    .spawn(Node {
                        width: Val::Percent(100.),
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(gap),
                        ..default()
                    })
                    .with_children(|group| {
                        for index in row * 4..row * 4 + 4 {
                            let Some(id) = BTN_CANVAS_REPLACE_SLOT.at(index) else {
                                continue;
                            };
                            let Some(n) = snap.nodes.get(&id) else {
                                continue;
                            };
                            let (fill, stroke) = frame_colors(t, &id, n);
                            let line = if n.selected { t.brass_bright } else { stroke };
                            group
                                .spawn((
                                    QaTag(id.clone()),
                                    Hit::Node(id),
                                    LAYER_MODAL,
                                    Node {
                                        width: Val::Px(tile_w),
                                        min_height: Val::Px(44.),
                                        padding: UiRect::all(Val::Px(3.)),
                                        flex_direction: FlexDirection::Column,
                                        align_items: AlignItems::Center,
                                        justify_content: JustifyContent::Center,
                                        row_gap: Val::Px(2.),
                                        border: UiRect::all(Val::Px(2.)),
                                        ..default()
                                    },
                                    BackgroundColor(fill),
                                    BorderColor::all(line),
                                    BaseBorder::all(line),
                                ))
                                .with_children(|cell| {
                                    if let Some(texture) =
                                        ctx.canvases.shelf.get(usize::from(index))
                                    {
                                        cell.spawn((
                                            ImageNode::new(texture.clone()),
                                            Node {
                                                width: Val::Px(image_w),
                                                height: Val::Px((image_w * 9. / 16.).floor()),
                                                ..default()
                                            },
                                        ));
                                    }
                                    let title = truncate_chars(
                                        n.value.as_deref().unwrap_or("Map"),
                                        if compact { 14 } else { 17 },
                                    );
                                    cell.spawn((
                                        Text::new(format!("{} · {title}", index + 1)),
                                        t.body_font_px(if compact { 12. } else { 14. }),
                                        TextColor(if n.selected {
                                            t.brass_bright
                                        } else {
                                            t.parchment
                                        }),
                                        TextLayout::no_wrap(),
                                        Node {
                                            max_width: Val::Percent(100.),
                                            overflow: Overflow::clip(),
                                            ..default()
                                        },
                                    ));
                                });
                        }
                    });
            }
            panel
                .spawn(Node {
                    width: Val::Percent(100.),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    margin: UiRect::top(Val::Px(gap)),
                    ..default()
                })
                .with_children(|foot| {
                    for key in [BTN_CANVAS_REPLACE_CANCEL, BTN_CANVAS_REPLACE_CONFIRM] {
                        let id = key.id();
                        widget(foot, ctx, &id, &snap.nodes[&id], Some(LAYER_MODAL));
                    }
                });
        });
}
