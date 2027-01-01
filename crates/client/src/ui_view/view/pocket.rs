//! Landscape Wardrobe. The preview is still view-only until Edit is
//! tapped. All four layers use the same grid, stroke history and validator
//! as the desktop editor. Only the controls around the grid change.
use super::*;
use ui::ids::*;

pub(super) fn button(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    layer: Option<Layer>,
    text: &str,
    icon: Option<&Handle<Image>>,
) {
    let t = ctx.theme;
    let primary = matches!(
        id.as_str(),
        "btn.wardrobe.edit"
            | "btn.wardrobe.save_back"
            | "btn.canvas.edit"
            | "btn.canvas.save"
            | "btn.canvas.size.accept"
            | "btn.stamp.apply"
            | "btn.anvil.save"
    ) && text != "Back";
    let desktop_camera = !ctx.compact()
        && (id.as_str().starts_with("btn.canvas.zoom.") || id.as_str() == "tool.canvas.pan");
    let (bg, stroke) = frame_colors(t, id, n);
    let swap = id.as_str() == "btn.craft.try_swap";
    let anvil = swap || id.as_str().contains(".anvil.") || id.as_str() == "btn.craft.paint_item";
    let edge = if anvil {
        Color::NONE
    } else if primary {
        t.brass_bright
    } else {
        stroke
    };
    let mut e = parent.spawn((
        Node {
            flex_grow: 1.,
            flex_basis: Val::Px(0.),
            min_width: Val::Px(if desktop_camera { 32. } else { 44. }),
            height: Val::Px(if desktop_camera { 34. } else { 44. }),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            column_gap: Val::Px(5.),
            border: UiRect::all(Val::Px(if primary || n.selected { 2. } else { 1. })),
            ..default()
        },
        BackgroundColor(if primary {
            t.slate_panel.mix(&t.brass, 0.17)
        } else {
            bg
        }),
        BorderColor::all(edge),
        BaseBorder::all(edge),
    ));
    if anvil {
        e.insert((
            if primary && n.enabled {
                t.metal.plate(Finish::Action)
            } else {
                craft::trim(t, n, false)
            },
            BackgroundColor(Color::NONE),
        ));
    }
    if let Some(layer) = layer {
        e.insert((
            QaTag(id.clone()),
            layer,
            if n.enabled {
                Hit::Node(id.clone())
            } else {
                Hit::Blocker
            },
        ));
    }
    e.with_children(|row| {
        if let Some(h) = icon {
            item_image(row, h, 28., 1.);
        }
        row.spawn((
            Text::new(text.to_owned()),
            t.body_font_px(
                if text.lines().count() >= 3
                    || (id.as_str().contains(".anvil.")
                        && super::touch_anvil::two_columns(ctx.usable_viewport())
                        && ctx.usable_viewport().x < 560.)
                {
                    11.
                } else if text.len() > 11 {
                    12.0
                } else {
                    13.0
                },
            ),
            TextColor(if anvil && primary && n.enabled {
                t.void
            } else if anvil && (n.selected || (swap && n.enabled)) {
                t.cyan
            } else if primary {
                t.brass_bright
            } else {
                text_color(t, n)
            }),
            TextLayout::no_wrap().with_justify(Justify::Center),
        ));
    });
}

pub(super) fn line() -> Node {
    Node {
        width: Val::Percent(100.),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(4.),
        flex_shrink: 0.,
        ..default()
    }
}

pub(super) fn entry(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    layer: Option<Layer>,
) {
    p.spawn(line()).with_children(|row| {
        for key in [BTN_WARDROBE_SAVE_BACK, BTN_WARDROBE_EDIT] {
            if let Some((_, id, n)) = items.iter().find(|(_, id, _)| **id == key.id()) {
                button(row, ctx, id, n, layer, &n.label, None);
            }
        }
    });
}

fn canvas(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    key: FixedId,
    dims: Vec2,
    layer: Option<Layer>,
) {
    let id = key.id();
    let mut e = p.spawn((
        Node {
            width: Val::Px(dims.x),
            height: Val::Px(dims.y),
            flex_shrink: 0.,
            box_sizing: BoxSizing::ContentBox,
            border: UiRect::all(Val::Px(1.)),
            ..default()
        },
        BackgroundColor(ctx.theme.void),
        BorderColor::all(ctx.theme.brass),
        BaseBorder::all(ctx.theme.brass),
    ));
    if let Some(h) = ctx.canvases.handle(&id) {
        e.insert(ImageNode::new(h));
    }
    if key == CANVAS_WARDROBE_PREVIEW {
        e.insert(super::super::wardrobe_preview::PreviewAnim);
    }
    if let Some(layer) = layer {
        let hit = if snap.nodes[&id].enabled {
            Hit::Node(id.clone())
        } else {
            Hit::Blocker
        };
        e.insert((QaTag(id), layer, hit));
    }
}

pub(super) fn palette(
    c: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    custom: bool,
    layer: Option<Layer>,
    gap: f32,
) {
    let t = ctx.theme;
    let anvil = snap.nodes.contains_key(&MODAL_ANVIL.id());
    let (cols, count, family) = if anvil && custom {
        (4, content::CUSTOM_SLOTS, PALETTE_ANVIL_CUSTOM)
    } else if anvil {
        (6, content::CURATED_PALETTE_LEN, PALETTE_ANVIL_COLOR)
    } else if custom {
        (4, content::CUSTOM_SLOTS, PALETTE_WARDROBE_CUSTOM)
    } else {
        (
            6,
            usize::from(ui::docs::PALETTE_LEN),
            PALETTE_WARDROBE_COLOR,
        )
    };
    let curated = t.wardrobe_palette();
    for start in (0..count).step_by(cols) {
        c.spawn(Node {
            column_gap: Val::Px(gap),
            ..line()
        })
        .with_children(|row| {
            for (i, &fixed_colour) in curated.iter().enumerate().skip(start).take(cols) {
                let Some(id) = family.at(i as u16).filter(|_| i < count) else {
                    row.spawn(Node {
                        flex_grow: 1.,
                        flex_basis: Val::Px(0.),
                        ..default()
                    });
                    continue;
                };
                let Some(n) = snap.nodes.get(&id) else {
                    continue;
                };
                let colour = if custom || anvil {
                    n.value
                        .as_deref()
                        .and_then(super::super::theme::hex)
                        .unwrap_or(t.slate_bg)
                } else {
                    fixed_colour
                };
                let edge = if n.selected {
                    t.parchment
                } else {
                    t.ink_border
                };
                let mut tile = row.spawn((
                    Node {
                        flex_grow: 1.,
                        flex_basis: Val::Px(0.),
                        min_width: Val::Px(44.),
                        height: Val::Px(44.),
                        border: UiRect::all(Val::Px(2.)),
                        ..default()
                    },
                    BackgroundColor(colour),
                    BorderColor::all(edge),
                    BaseBorder::all(edge),
                ));
                if let Some(layer) = layer {
                    let hit = if n.enabled {
                        Hit::Node(id.clone())
                    } else {
                        Hit::Blocker
                    };
                    tile.insert((QaTag(id), layer, hit));
                }
                if n.selected {
                    // A high-contrast selection notch remains visible on both
                    // extremes of the palette and on player-defined colours.
                    tile.with_children(|cell| {
                        cell.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                right: Val::Px(2.),
                                top: Val::Px(2.),
                                width: Val::Px(12.),
                                height: Val::Px(12.),
                                border: UiRect::all(Val::Px(3.)),
                                ..default()
                            },
                            BorderColor::all(t.void),
                            BackgroundColor(t.parchment),
                        ));
                    });
                }
            }
        });
    }
}

fn controls(c: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, layer: Option<Layer>) {
    let t = ctx.theme;
    c.spawn(line()).with_children(|tabs| {
        for key in [
            TAB_WARDROBE_PALETTE,
            TAB_WARDROBE_INKS,
            TAB_WARDROBE_OUTFITS,
        ] {
            let n = &snap.nodes[&key.id()];
            button(tabs, ctx, &key.id(), n, layer, &n.label, None);
        }
    });
    if snap.nodes[&TAB_WARDROBE_PALETTE.id()].selected {
        palette(c, ctx, snap, false, layer, 4.);
    } else if snap.nodes[&TAB_WARDROBE_INKS.id()].selected {
        let id = INPUT_WARDROBE_HEX.id();
        widget(c, ctx, &id, &snap.nodes[&id], layer);
        palette(c, ctx, snap, true, layer, 4.);
        let id = READOUT_WARDROBE_INKS.id();
        let mut help = c.spawn((
            Text::new(value_text(&id, &snap.nodes[&id])),
            t.body_font_px(12.),
            TextColor(t.ash),
            Node {
                max_width: Val::Percent(100.),
                ..default()
            },
        ));
        if let Some(layer) = layer {
            help.insert((QaTag(id), layer));
        }
    } else {
        let costumes: Vec<_> = snap
            .nodes
            .iter()
            .filter(|(id, _)| id.as_str().starts_with("list.wardrobe.preset."))
            .collect();
        for pair in costumes.chunks(2) {
            c.spawn(line()).with_children(|row| {
                for (id, n) in pair {
                    let icon = id
                        .as_str()
                        .strip_prefix("list.wardrobe.preset.")
                        .and_then(|s| t.wardrobe_icons.get(s));
                    button(row, ctx, id, n, layer, &n.label, icon);
                }
            });
        }
        let id = INPUT_WARDROBE_EPITAPH.id();
        widget(c, ctx, &id, &snap.nodes[&id], layer);
        let id = TOGGLE_WARDROBE_PREVIEW_BG.id();
        let n = &snap.nodes[&id];
        c.spawn(line()).with_children(|row| {
            button(
                row,
                ctx,
                &id,
                n,
                layer,
                &format!("Background · {}", value_text(&id, n)),
                None,
            );
        });
    }
}

pub(super) fn editor(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    layer: Option<Layer>,
) {
    let size = ctx.usable_viewport();
    let t = ctx.theme;
    // Fit five rows of inks and the caption independently of whether
    // a notice is up. Never move the grid under a finger mid-stroke.
    let short = size.y < 314.;
    let gap = if short { 2. } else { 4. };
    let left = (size.x * 0.19).clamp(114., 168.);
    let right = (size.x * 0.38).clamp(286., 352.);
    let available = (size.y - 79.).max(218.);
    let grid_w = (size.x - left - right - 41.).max(98.);
    let current = ui::docs::SKIN_LAYERS
        .iter()
        .position(|name| {
            TAB_WARDROBE_SLOT
                .named(name)
                .and_then(|id| snap.nodes.get(&id))
                .is_some_and(|n| n.selected)
        })
        .unwrap_or(1);
    let (w, h) = ui::docs::SKIN_SIZES[current];
    let dims = Vec2::new(f32::from(w), f32::from(h));
    let zoom = (grid_w / dims.x)
        .min((available - 28.) / dims.y)
        .floor()
        .max(1.);
    let portrait = left.min(available - 130.).clamp(66., 160.) - 4.;
    parent
        .spawn(Node {
            width: Val::Percent(100.),
            height: Val::Percent(100.),
            padding: UiRect::all(Val::Px(if short { 2. } else { 5. })),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(gap),
            ..default()
        })
        .with_children(|page| {
            page.spawn(line()).with_children(|top| {
                for key in [
                    BTN_WARDROBE_CANCEL,
                    BTN_WARDROBE_UNDO,
                    BTN_WARDROBE_REDO,
                    BTN_WARDROBE_ERASER,
                    BTN_PARTY_OPEN,
                    BTN_WARDROBE_IMPORT,
                    BTN_WARDROBE_EXPORT,
                    BTN_WARDROBE_SAVE_BACK,
                ] {
                    let Some(n) = snap.nodes.get(&key.id()) else {
                        continue;
                    };
                    if key == BTN_WARDROBE_SAVE_BACK {
                        hideout::inline_feedback_pill(top, ctx, snap, layer);
                    }
                    let label = if key == BTN_PARTY_OPEN {
                        "Party"
                    } else {
                        &n.label
                    };
                    button(top, ctx, &key.id(), n, layer, label, None);
                }
            });
            page.spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                flex_grow: 1.,
                min_height: Val::Px(0.),
                column_gap: Val::Px(8.),
                ..default()
            })
            .with_children(|mid| {
                let column = Node {
                    flex_direction: FlexDirection::Column,
                    flex_shrink: 0.,
                    row_gap: Val::Px(gap),
                    align_items: AlignItems::Center,
                    ..default()
                };
                mid.spawn(Node {
                    width: Val::Px(left),
                    ..column.clone()
                })
                .with_children(|p| portrait_controls(p, ctx, snap, layer, portrait));
                mid.spawn(Node {
                    flex_grow: 1.,
                    flex_basis: Val::Px(0.),
                    min_width: Val::Px(0.),
                    ..column.clone()
                })
                .with_children(|p| paint_grid(p, ctx, snap, layer, dims * zoom));
                // All three shelves keep their tabs in one place. Five rows
                // of 44 px controls plus the gaps between them.
                mid.spawn(Node {
                    width: Val::Px(right),
                    height: Val::Px(5. * 44. + 4. * gap),
                    align_items: AlignItems::Stretch,
                    ..column
                })
                .with_children(|p| controls(p, ctx, snap, layer));
            });
            page.spawn(Node {
                height: Val::Px(16.),
                flex_shrink: 0.,
                flex_direction: FlexDirection::Column,
                ..default()
            })
            .with_children(|row| {
                footer(row, t, snap, layer);
                if layer.is_some() {
                    caption_notices(row, t, snap);
                }
            });
        });
}

fn portrait_controls(
    preview: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    layer: Option<Layer>,
    portrait: f32,
) {
    let t = ctx.theme;
    canvas(
        preview,
        ctx,
        snap,
        CANVAS_WARDROBE_PREVIEW,
        Vec2::splat(portrait),
        layer,
    );
    for pair in ui::docs::SKIN_LAYERS.chunks(2) {
        preview.spawn(line()).with_children(|tabs| {
            for name in pair {
                let id = TAB_WARDROBE_SLOT.named(name).expect("registered layer");
                let label = match *name {
                    "tombstone" => "Grave",
                    "robe" => "Robe",
                    "hat" => "Hat",
                    _ => "Focus",
                };
                button(tabs, ctx, &id, &snap.nodes[&id], layer, label, None);
            }
        });
    }
    let id = BADGE_WARDROBE_VALIDATOR.id();
    let n = &snap.nodes[&id];
    let mut badge = preview.spawn((
        Text::new(if n.error_text.is_some() {
            format!("Visible {}", value_text(&id, n))
        } else {
            "Visibility OK".to_owned()
        }),
        t.body_font_px(12.),
        TextColor(if n.error_text.is_some() {
            t.amber
        } else {
            t.cyan
        }),
    ));
    if let Some(layer) = layer {
        badge.insert((QaTag(id), layer));
    }
}
fn paint_grid(
    middle: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    layer: Option<Layer>,
    size: Vec2,
) {
    let t = ctx.theme;
    canvas(middle, ctx, snap, CANVAS_WARDROBE_GRID, size, layer);
    let id = CANVAS_WARDROBE_GRID.id();
    let grid = &snap.nodes[&id];
    if grid.enabled {
        middle.spawn((
            Text::new(format!(
                "{} · {}",
                grid.label,
                grid.value.as_deref().unwrap_or("")
            )),
            t.body_font_px(12.),
            TextColor(t.ash),
            Bind {
                id,
                part: Part::LabelValue,
            },
        ));
    } else {
        middle.spawn((
            Text::new("Choose an ink on Custom"),
            t.body_font_px(12.),
            TextColor(t.amber),
        ));
    }
}
fn footer(page: &mut ChildSpawnerCommands, t: &Theme, snap: &UiSnapshot, layer: Option<Layer>) {
    let warning = ERR_WARDROBE_TOO_TRANSPARENT.id();
    let err = snap.nodes.get(&warning);
    let message = err
        .and_then(|n| n.error_text.as_deref())
        .unwrap_or("Room players and replays see your art. Epitaph private unless exported.");
    let mut notice = page.spawn((
        Text::new(message),
        t.body_font_px(11.),
        TextColor(if err.is_some() { t.amber } else { t.ash }),
        TextLayout::justify(Justify::Center),
        Node {
            height: Val::Px(16.),
            flex_shrink: 0.,
            ..default()
        },
    ));
    if let Some(layer) = layer
        && err.is_some()
    {
        notice.insert((
            QaTag(warning.clone()),
            layer,
            Bind {
                id: warning,
                part: Part::Error,
            },
        ));
    }
}
