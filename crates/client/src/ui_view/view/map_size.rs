//! Choose a size before replacing the active draft. The image uses the
//! exact projected terrain. A thin frame shows the limits of an empty grid.
use super::pocket::{button, line};
use super::*;
use ui::ids::*;

fn control(row: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, key: FixedId) {
    let id = key.id();
    let n = &snap.nodes[&id];
    button(row, ctx, &id, n, Some(LAYER_MODAL), &n.label, None);
}

fn preview(col: &mut ChildSpawnerCommands, ctx: &BuildCtx, width: f32) {
    let t = ctx.theme;
    let height = width * 9. / 16.;
    col.spawn((
        Node {
            width: Val::Px(width),
            height: Val::Px(height),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(t.void),
    ))
    .with_children(|p| {
        let shelf = &ctx.canvases.shelf;
        if let (Some(texture), Some((w, h))) = (shelf.get(0), shelf.dimensions(0)) {
            p.spawn((
                ImageNode::new(texture.clone()),
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.),
                    height: Val::Percent(100.),
                    ..default()
                },
            ));
            let scale =
                (width * 468. / 480. / f32::from(w)).min(height * 258. / 270. / f32::from(h));
            p.spawn((
                Node {
                    width: Val::Px((scale * f32::from(w)).round() + 2.),
                    height: Val::Px((scale * f32::from(h)).round() + 2.),
                    border: UiRect::all(Val::Px(1.)),
                    ..default()
                },
                BorderColor::all(t.brass),
            ));
        } else {
            p.spawn((
                Text::new("Waiting for a valid size"),
                t.body_font_px(13.),
                TextColor(t.ash),
            ));
        }
    });
}

fn controls(
    col: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    width: f32,
    compact: bool,
) {
    let t = ctx.theme;
    col.spawn(line()).with_children(|row| {
        for key in [
            BTN_CANVAS_SIZE_SMALL,
            BTN_CANVAS_SIZE_MEDIUM,
            BTN_CANVAS_SIZE_LARGE,
        ] {
            control(row, ctx, snap, key);
        }
    });
    col.spawn(line()).with_children(|row| {
        for key in [INPUT_CANVAS_WIDTH, INPUT_CANVAS_HEIGHT] {
            let id = key.id();
            row.spawn(Node {
                width: Val::Px((width - 4.) / 2.),
                flex_direction: FlexDirection::Column,
                ..default()
            })
            .with_children(|field| {
                widget(field, ctx, &id, &snap.nodes[&id], Some(LAYER_MODAL));
            });
        }
    });
    let id = TOGGLE_CANVAS_GROUND.id();
    if let Some(n) = snap.nodes.get(&id) {
        col.spawn(line()).with_children(|row| {
            let label = if n.selected {
                "Floor and two spawns · On"
            } else {
                &n.label
            };
            button(row, ctx, &id, n, Some(LAYER_MODAL), label, None);
        });
    } else {
        col.spawn((
            Text::new(
                "Keep the bottom edge fixed and centre the terrain. The original stays intact.",
            ),
            t.body_font_px(if compact { 13. } else { 15. }),
            TextColor(t.ash),
            Node {
                max_width: Val::Percent(100.),
                ..default()
            },
        ));
    }
    let status = &snap.nodes[&READOUT_CANVAS_DIMENSIONS.id()];
    let px = if compact { 13. } else { 16. };
    let frame = Node {
        max_width: Val::Percent(100.),
        ..default()
    };
    col.spawn((
        QaTag(READOUT_CANVAS_DIMENSIONS.id()),
        LAYER_MODAL,
        Text::new(status.value.clone().unwrap_or_default()),
        t.body_font_px(px),
        TextColor(t.parchment),
        frame.clone(),
    ));
    if let Some(n) = snap.nodes.get(&ERR_CANVAS_DIMENSIONS.id()) {
        col.spawn((
            QaTag(ERR_CANVAS_DIMENSIONS.id()),
            LAYER_MODAL,
            Text::new(n.label.clone()),
            t.body_font_px(px),
            TextColor(t.amber),
            frame,
        ));
    }
}

fn footer(row: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    for (key, width) in [
        (BTN_CANVAS_SIZE_CANCEL, 112.),
        (BTN_CANVAS_SIZE_ACCEPT, 211.),
    ] {
        row.spawn(Node {
            width: Val::Px(width),
            ..default()
        })
        .with_children(|slot| control(slot, ctx, snap, key));
    }
}

pub(super) fn render(scrim: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let t = ctx.theme;
    let area = ctx.usable_viewport();
    let compact = ctx.compact() || area.y < 520.;
    let panel_w = (area.x - 30.).clamp(550., 870.);
    let gap = if compact { 7. } else { 14. };
    let pad = if compact { 10. } else { 20. };
    let picture = (panel_w * 0.42).min(if compact { 310. } else { 380. });
    let col_w = panel_w - 2. * pad - 4. - gap - picture;
    let status = &snap.nodes[&READOUT_CANVAS_DIMENSIONS.id()];
    let dialog = Node {
        width: Val::Px(panel_w),
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(pad)),
        row_gap: Val::Px(gap),
        border: UiRect::all(Val::Px(2.)),
        ..default()
    };
    scrim
        .spawn((
            QaTag(MODAL_CANVAS_SIZE.id()),
            Hit::Blocker,
            LAYER_MODAL,
            dialog,
            BackgroundColor(t.slate_bg),
            BorderColor::all(t.brass),
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new(truncate_chars(&status.label, 38)),
                t.header_font_px(if compact { 25. } else { 34. }),
                TextColor(t.brass_bright),
                TextLayout::no_wrap(),
            ));
            panel
                .spawn(Node {
                    column_gap: Val::Px(gap),
                    ..line()
                })
                .with_children(|body| {
                    preview(body, ctx, picture);
                    body.spawn(Node {
                        width: Val::Px(col_w),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(gap),
                        ..default()
                    })
                    .with_children(|c| controls(c, ctx, snap, col_w, compact));
                });
            panel
                .spawn(Node {
                    justify_content: JustifyContent::SpaceBetween,
                    ..line()
                })
                .with_children(|row| footer(row, ctx, snap));
        });
}
