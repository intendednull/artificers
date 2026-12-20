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
    let width = (available.x - 22.).clamp(276., if compact { 910. } else { 1060. });
    let library = snap.nodes.contains_key(&MODAL_CANVAS_LIBRARY.id());
    let (modal, tiles) = if library {
        (MODAL_CANVAS_LIBRARY.id(), BTN_CANVAS_LIBRARY_ITEM)
    } else {
        (MODAL_CANVAS_REPLACE.id(), BTN_CANVAS_REPLACE_SLOT)
    };
    let count = (0..content::builtin::LEVELS.len() as u16)
        .take_while(|&i| tiles.at(i).is_some_and(|id| snap.nodes.contains_key(&id)))
        .count() as u16;
    // Keep the eight saved destinations four across. Desktop can give
    // each arena a larger picture. Short phones need the footer in reach.
    let columns = if compact && available.y < 332. {
        count.div_ceil(2).max(4)
    } else if count > 8 {
        5
    } else {
        4
    };
    let tile_w =
        ((width - 2. * pad - 4. - f32::from(columns - 1) * gap) / f32::from(columns)).floor();
    let image_w = (tile_w - 10.).min(if compact && count.div_ceil(columns) == 3 {
        // Leave the header, map name, three captions and actions in view.
        // Five columns keep the map names legible at 800 × 360.
        ((available.y - 244.) / 3.).floor() * 16. / 9.
    } else if compact {
        (available.y - 215.).max(54.) * 8. / 9.
    } else {
        190.
    });
    let selected = (0..count).find(|&i| {
        tiles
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
            if library {
                panel
                    .spawn(Node {
                        width: Val::Percent(100.),
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(gap),
                        ..default()
                    })
                    .with_children(|top| {
                        for key in [
                            TAB_CANVAS_ARENAS,
                            TAB_CANVAS_SAVED,
                            BTN_CANVAS_LIBRARY_NEW,
                            BTN_CANVAS_RESIZE,
                        ] {
                            let id = key.id();
                            widget(top, ctx, &id, &snap.nodes[&id], Some(LAYER_MODAL));
                        }
                        hideout::feedback_button(top, ctx, snap);
                    });
            } else {
                panel.spawn((
                    Text::new(snap.nodes[&modal].label.clone()),
                    t.header_font_px(if compact { 24. } else { 35. }),
                    TextColor(t.brass_bright),
                ));
            }
            let help = if library {
                if let Some(tile) = selected
                    .and_then(|i| tiles.at(i))
                    .and_then(|id| snap.nodes.get(&id))
                {
                    format!(
                        "{}   ·   {}",
                        tile.value.as_deref().unwrap_or("Map"),
                        tile.label
                    )
                } else if snap.nodes.contains_key(&BTN_CANVAS_LIBRARY_EDIT.id()) {
                    "Pick a map. Edit updates its slot on Save. A copy gets its own slot."
                        .to_owned()
                } else {
                    "Choose an arena to copy. Your changes stay in the editor until you save."
                        .to_owned()
                }
            } else if let Some(n) = selected {
                format!("Map {} will be replaced. This cannot be undone.", n + 1)
            } else {
                "Select a map to replace, or keep editing and export a copy.".to_owned()
            };
            panel.spawn((
                Text::new(help),
                t.body_font_px(if compact { 13. } else { 16. }),
                TextColor(if !library && selected.is_some() {
                    t.amber
                } else {
                    t.parchment
                }),
            ));
            for row in 0..count.div_ceil(columns) {
                panel
                    .spawn(Node {
                        width: Val::Percent(100.),
                        flex_direction: FlexDirection::Row,
                        column_gap: Val::Px(gap),
                        ..default()
                    })
                    .with_children(|group| {
                        for index in row * columns..((row + 1) * columns).min(count) {
                            let Some(id) = tiles.at(index) else {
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
                                    let raw = n.value.as_deref().unwrap_or("Map");
                                    // A shipped arena has a visual identity, not a slot
                                    // number. Reserve the number for player-owned maps.
                                    let label = if library
                                        && snap.nodes[&TAB_CANVAS_ARENAS.id()].selected
                                    {
                                        truncate_chars(
                                            raw.strip_prefix("The ").unwrap_or(raw),
                                            if tile_w < 96. {
                                                8
                                            } else if tile_w < 122. {
                                                13
                                            } else if tile_w < 128. {
                                                16
                                            } else {
                                                19
                                            },
                                        )
                                    } else {
                                        format!(
                                            "{} · {}",
                                            index + 1,
                                            truncate_chars(raw, if compact { 15 } else { 18 })
                                        )
                                    };
                                    cell.spawn((
                                        Text::new(label),
                                        t.body_font_px(if compact && count > 8 {
                                            11.
                                        } else if compact {
                                            12.
                                        } else {
                                            14.
                                        }),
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
                    let controls: &[_] = if library {
                        &[
                            BTN_CANVAS_LIBRARY_CANCEL,
                            BTN_CANVAS_LIBRARY_EDIT,
                            BTN_CANVAS_LIBRARY_COPY,
                        ]
                    } else {
                        &[BTN_CANVAS_REPLACE_CANCEL, BTN_CANVAS_REPLACE_CONFIRM]
                    };
                    for key in controls {
                        let id = key.id();
                        if let Some(n) = snap.nodes.get(&id) {
                            widget(foot, ctx, &id, n, Some(LAYER_MODAL));
                        }
                    }
                });
        });
}
