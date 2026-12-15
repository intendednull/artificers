//! The entire painter fits inside the landscape safe area. The grid has
//! its own hit rectangle, excluding the brass frame and the tool shelves.
use super::pocket::{button, line, palette};
use super::*;
use ui::ids::*;

fn control(row: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, key: FixedId) {
    let id = key.id();
    let n = &snap.nodes[&id];
    let label = if key == TOGGLE_ANVIL_MIRROR_X {
        if n.selected { "Mirror on" } else { "Mirror" }
    } else {
        &n.label
    };
    button(row, ctx, &id, n, Some(LAYER_MODAL), label, None);
}

fn tools(col: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let t = ctx.theme;
    col.spawn((
        Node {
            height: Val::Px(76.),
            justify_content: JustifyContent::SpaceEvenly,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.)),
            ..line()
        },
        t.metal.plate(Finish::Inset),
        BorderColor::all(t.ink_border),
    ))
    .with_children(|tray| {
        if let Some(sprite) = ctx.anvil_textures.preview_handle() {
            for size in [16., 32., 64.] {
                item_image(tray, &sprite, size, 1.);
            }
        }
    });
    for pair in [
        [TOOL_ANVIL_PENCIL, TOOL_ANVIL_ERASER],
        [TOOL_ANVIL_FILL, TOGGLE_ANVIL_MIRROR_X],
    ] {
        col.spawn(line()).with_children(|row| {
            for key in pair {
                control(row, ctx, snap, key);
            }
        });
    }
    let id = BADGE_ANVIL_VALIDATOR.id();
    let n = &snap.nodes[&id];
    let accent = if n.error_text.is_some() {
        t.amber
    } else {
        t.cyan
    };
    col.spawn((
        QaTag(id.clone()),
        LAYER_MODAL,
        Node {
            width: Val::Percent(100.),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            height: Val::Px(44.),
            border: UiRect::all(Val::Px(1.)),
            ..default()
        },
        BackgroundColor(t.void),
        BorderColor::all(accent),
    ))
    .with_children(|v| {
        let err = ERR_ANVIL_TOO_TRANSPARENT.id();
        if snap.nodes.contains_key(&err) {
            v.spawn((
                QaTag(err),
                LAYER_MODAL,
                Text::new("Paint at least 16 px"),
                t.body_font_px(12.),
                TextColor(t.parchment),
            ));
        } else {
            v.spawn((
                Text::new(n.label.clone()),
                t.body_font_px(12.),
                TextColor(t.ash),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
        }
        v.spawn((
            Text::new(value_text(&id, n)),
            t.body_font_px(13.),
            TextColor(accent),
            Bind {
                id,
                part: Part::Value,
            },
        ));
    });
}

fn shapes(col: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let select = SELECT_ANVIL_TEMPLATE.id();
    widget(col, ctx, &select, &snap.nodes[&select], Some(LAYER_MODAL));
    for (r, pair) in ui::model::anvil::STARTER_PRESETS.chunks(2).enumerate() {
        col.spawn(line()).with_children(|row| {
            for (c, preset) in pair.iter().enumerate() {
                let Some(id) = LIST_ANVIL_PRESET.named(preset.id) else {
                    continue;
                };
                let n = &snap.nodes[&id];
                button(
                    row,
                    ctx,
                    &id,
                    n,
                    Some(LAYER_MODAL),
                    &n.label,
                    ctx.anvil_textures.preset(2 * r + c),
                );
            }
        });
    }
}

fn shelf(col: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    col.spawn(line()).with_children(|row| {
        for key in [TAB_ANVIL_PALETTE, TAB_ANVIL_INKS, TAB_ANVIL_SHAPES] {
            control(row, ctx, snap, key);
        }
    });
    if snap.nodes[&TAB_ANVIL_SHAPES.id()].selected {
        shapes(col, ctx, snap);
    } else {
        let custom = snap.nodes[&TAB_ANVIL_INKS.id()].selected;
        palette(col, ctx, snap, custom, Some(LAYER_MODAL));
        if custom {
            let id = INPUT_ANVIL_HEX.id();
            widget(col, ctx, &id, &snap.nodes[&id], Some(LAYER_MODAL));
            col.spawn((
                Text::new(
                    "Enter #RRGGBB. Only this icon changes.\nEach book holds seven custom colours.",
                ),
                ctx.theme.body_font_px(12.),
                TextColor(ctx.theme.ash),
            ));
        }
    }
}

fn canvas(row: &mut ChildSpawnerCommands, ctx: &BuildCtx, side: f32) {
    let t = ctx.theme;
    row.spawn((
        Node {
            padding: UiRect::all(Val::Px(2.)),
            border: UiRect::all(Val::Px(2.)),
            flex_shrink: 0.,
            ..default()
        },
        BackgroundColor(t.void),
        BorderColor::all(t.brass),
    ))
    .with_children(|frame| {
        let id = CANVAS_ANVIL_GRID.id();
        let mut grid = frame.spawn((
            Node {
                width: Val::Px(side),
                height: Val::Px(side),
                ..default()
            },
            QaTag(id.clone()),
            Hit::Node(id),
            LAYER_MODAL,
        ));
        if let Some(texture) = ctx.anvil_textures.grid_handle() {
            grid.insert(ImageNode::new(texture));
        }
    });
}

fn layout(area: Vec2) -> (f32, f32, f32, f32) {
    let width = (area.x - 10.).min(1000.);
    let left = (width * 0.22).floor().clamp(150., 202.);
    let right = (width * 0.38).floor().clamp(284., 356.);
    // 16 for panel padding and outline, 16 for gaps, 8 for the grid frame.
    // The toolbar is 44px. Allow a title, a warning, and the bottom inset.
    let room = (width - left - right - 40.).min(area.y - 108.);
    let side = (room / 16.).floor().clamp(8., 24.) * 16.;
    (width, left, right, side)
}

pub(super) fn render(scrim: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let t = ctx.theme;
    let (width, left, right, side) = layout(ctx.usable_viewport());
    let modal = MODAL_ANVIL.id();
    let title = &snap.nodes[&modal].label;
    let panel = Node {
        width: Val::Px(width),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(6.),
        padding: UiRect::all(Val::Px(6.)),
        border: UiRect::all(Val::Px(2.)),
        ..default()
    };
    scrim
        .spawn((
            panel,
            QaTag(modal),
            Hit::Blocker,
            LAYER_MODAL,
            t.metal.plate(Finish::Panel),
            BorderColor::all(Color::NONE),
        ))
        .with_children(|page| {
            page.spawn(line()).with_children(|row| {
                for key in [
                    BTN_ANVIL_CANCEL,
                    BTN_ANVIL_UNDO,
                    BTN_ANVIL_REDO,
                    BTN_ANVIL_CLEAR,
                    BTN_ANVIL_IMPORT,
                    BTN_ANVIL_EXPORT,
                ] {
                    control(row, ctx, snap, key);
                }
                row.spawn(Node {
                    width: Val::Px(148.),
                    flex_shrink: 0.,
                    ..default()
                })
                .with_children(|slot| control(slot, ctx, snap, BTN_ANVIL_SAVE));
            });
            page.spawn(Node {
                height: Val::Px(18.),
                justify_content: JustifyContent::SpaceBetween,
                ..line()
            })
            .with_children(|row| {
                row.spawn((
                    Text::new(title.clone()),
                    t.body_font_px(14.),
                    TextColor(t.brass_bright),
                ));
                row.spawn((
                    Text::new("Only you see these icons in matches"),
                    t.body_font_px(12.),
                    TextColor(t.ash),
                ));
            });
            page.spawn(Node {
                column_gap: Val::Px(8.),
                justify_content: JustifyContent::SpaceBetween,
                ..line()
            })
            .with_children(|row| {
                let column = |width| Node {
                    width: Val::Px(width),
                    row_gap: Val::Px(4.),
                    flex_direction: FlexDirection::Column,
                    flex_shrink: 0.,
                    ..default()
                };
                row.spawn(column(left))
                    .with_children(|col| tools(col, ctx, snap));
                canvas(row, ctx, side);
                row.spawn(Node {
                    min_height: Val::Px(236.),
                    ..column(right)
                })
                .with_children(|col| shelf(col, ctx, snap));
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_uses_whole_pixels_and_leaves_room_for_six_inks_and_the_safe_area() {
        for (w, h) in [
            (712., 344.),
            (756., 374.),
            (800., 360.),
            (844., 390.),
            (1024., 610.),
        ] {
            let (panel, left, right, side) = layout(Vec2::new(w, h));
            assert!(panel <= w && left >= 150. && right >= 6. * 44. + 5. * 4.);
            assert!(left + right + side + 40. <= panel && side % 16. == 0. && side >= 224.);
            assert!(side.max(236.) + 108. <= h);
        }
    }
}
