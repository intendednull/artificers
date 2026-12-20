//! World Canvas in landscape. The drawing surface stays put while the
//! four tool panes change. The tagged image has no border or padding, so
//! the far edge of a custom map is reachable in the same coordinate space.
use super::pocket::{button, line};
use super::*;
use ui::ids::*;

pub(super) fn entry(
    c: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    layer: Option<Layer>,
) {
    let t = ctx.theme;
    c.spawn((
        Text::new("Hosting shares the map name and terrain with everyone in the room."),
        t.body_font_px(13.),
        TextColor(t.ash),
        TextLayout::justify(Justify::Center),
    ));
    c.spawn(line()).with_children(|row| {
        for key in [BTN_CANVAS_EXIT, BTN_CANVAS_LIBRARY, BTN_CANVAS_EDIT] {
            if let Some((_, id, n)) = items.iter().find(|(_, id, _)| **id == key.id()) {
                button(row, ctx, id, n, layer, &n.label, None);
            }
        }
    });
}

fn swatch_name(name: &str) -> &str {
    match name {
        "Bedrock" => "Rock",
        "Crystal" => "Gem",
        "Bouncy Shroom" | "BouncyShroom" => "Cap",
        "Gunpowder" => "Powder",
        "Brimstone" => "Brim",
        "Arcane Flux" | "ArcaneFlux" => "Flux",
        "Hex Ooze" | "HexOoze" => "Ooze",
        "Toxic Gas" | "ToxicGas" => "Toxic",
        "Oil Vapor" | "OilVapor" => "Vapor",
        "Electricity" => "Zap",
        other => other,
    }
}

fn matter(p: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, layer: Option<Layer>) {
    let t = ctx.theme;
    let erase = TOOL_CANVAS_ERASER.id();
    let erasing = snap.nodes[&erase].selected;
    for start in (1..=28).step_by(7) {
        p.spawn(line()).with_children(|row| {
            for i in start..start + 7 {
                if i == 28 {
                    button(row, ctx, &erase, &snap.nodes[&erase], layer, "Erase", None);
                    continue;
                }
                let Some(id) = PALETTE_CANVAS_MAT.at(i) else {
                    continue;
                };
                let Some(n) = snap.nodes.get(&id) else {
                    row.spawn(Node {
                        flex_basis: Val::Px(0.),
                        flex_grow: 1.,
                        ..default()
                    });
                    continue;
                };
                let selected = n.selected && !erasing;
                let edge = if selected {
                    t.brass_bright
                } else {
                    t.ink_border
                };
                let mut tile = row.spawn((
                    Node {
                        height: Val::Px(44.),
                        min_width: Val::Px(44.),
                        flex_basis: Val::Px(0.),
                        flex_grow: 1.,
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        border: UiRect::all(Val::Px(if selected { 2. } else { 1. })),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(if selected { t.brass_bright } else { t.void }),
                    BorderColor::all(edge),
                    BaseBorder::all(edge),
                ));
                if let Some(layer) = layer {
                    tile.insert((QaTag(id.clone()), layer, Hit::Node(id)));
                }
                tile.with_children(|cell| {
                    cell.spawn((
                        Node {
                            width: Val::Percent(100.),
                            height: Val::Px(23.),
                            ..default()
                        },
                        BackgroundColor(t.material(&n.label)),
                    ));
                    cell.spawn((
                        Text::new(swatch_name(&n.label).to_owned()),
                        t.body_font_px(12.),
                        TextColor(if selected { t.void } else { t.parchment }),
                        TextLayout::no_wrap(),
                    ));
                });
            }
        });
    }
}

fn pane(p: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, layer: Option<Layer>) {
    let t = ctx.theme;
    p.spawn(line()).with_children(|row| {
        for tab in [
            TAB_CANVAS_TOOLS,
            TAB_CANVAS_MATTER,
            TAB_CANVAS_STAMPS,
            TAB_CANVAS_WORLD,
        ] {
            let Some(n) = snap.nodes.get(&tab.id()) else {
                continue;
            };
            button(row, ctx, &tab.id(), n, layer, &n.label, None);
        }
    });
    if snap.nodes[&BADGE_CANVAS_VALIDATOR.id()].selected {
        p.spawn((
            Text::new(
                if snap.nodes[&BADGE_CANVAS_VALIDATOR.id()]
                    .error_text
                    .is_some()
                {
                    "Before you can save"
                } else {
                    "Ready to play"
                },
            ),
            t.header_font_px(24.),
            TextColor(t.brass_bright),
        ));
        for (id, n) in &snap.nodes {
            if id.as_str().starts_with("err.canvas.") {
                let mut e = p.spawn((
                    Text::new(n.label.clone()),
                    t.body_font_px(13.),
                    TextColor(t.parchment),
                    Bind {
                        id: id.clone(),
                        part: Part::Error,
                    },
                    Node {
                        width: Val::Percent(100.),
                        ..default()
                    },
                ));
                if let Some(layer) = layer {
                    e.insert((QaTag(id.clone()), layer));
                }
            }
        }
        p.spawn((
            Text::new("Choose a tab above to keep editing."),
            t.body_font_px(12.),
            TextColor(t.ash),
        ));
    } else if snap.nodes.contains_key(&TOOL_CANVAS_PENCIL.id()) {
        for group in [
            [TOOL_CANVAS_PENCIL, TOOL_CANVAS_LINE, TOOL_CANVAS_FILL],
            [TOOL_CANVAS_SPRAY, TOOL_CANVAS_ERASER, TOOL_CANVAS_SPAWN],
        ] {
            p.spawn(line()).with_children(|row| {
                for key in group {
                    let id = key.id();
                    let n = &snap.nodes[&id];
                    button(
                        row,
                        ctx,
                        &id,
                        n,
                        layer,
                        if key == TOOL_CANVAS_SPAWN {
                            "Spawn"
                        } else {
                            &n.label
                        },
                        None,
                    );
                }
            });
        }
        let slider = SLIDER_CANVAS_BRUSH_SIZE.id();
        widget(p, ctx, &slider, &snap.nodes[&slider], layer);
        let mirror = TOGGLE_CANVAS_MIRROR_X.id();
        let n = &snap.nodes[&mirror];
        p.spawn(line()).with_children(|row| {
            button(row, ctx, &mirror, n, layer, "Mirror", None);
            camera_controls(row, ctx, snap, layer);
        });
    } else if snap.nodes[&TAB_CANVAS_MATTER.id()].selected {
        matter(p, ctx, snap, layer);
    } else if snap.nodes[&TAB_CANVAS_WORLD.id()].selected {
        for key in [
            INPUT_CANVAS_NAME,
            SELECT_CANVAS_THEME,
            SELECT_CANVAS_GRAVITY,
            SELECT_CANVAS_WIND,
        ] {
            let id = key.id();
            widget(p, ctx, &id, &snap.nodes[&id], layer);
        }
    } else {
        for pair in [
            ["gunpowder_keg", "oil_lantern"],
            ["acid_vat", "shroom_cluster"],
            ["crystal_chandelier", ""],
        ] {
            p.spawn(line()).with_children(|row| {
                for name in pair {
                    if let Some(id) = STAMP_CANVAS_PREFAB.named(name)
                        && let Some(n) = snap.nodes.get(&id)
                    {
                        button(row, ctx, &id, n, layer, &n.label, None);
                    }
                }
            });
        }
        p.spawn((
            Text::new("Choose a stamp, then tap the map to place it."),
            t.body_font_px(13.),
            TextColor(t.ash),
        ));
    }
}

fn top_bar(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    layer: Option<Layer>,
) {
    for key in [
        BTN_CANVAS_EXIT,
        BTN_CANVAS_LIBRARY,
        BTN_CANVAS_UNDO,
        BTN_CANVAS_REDO,
        BTN_CANVAS_TEST_PHYSICS,
        BTN_CANVAS_RESET_BLUEPRINT,
        BTN_PARTY_OPEN,
        BTN_CANVAS_IMPORT,
        BTN_CANVAS_EXPORT,
        BTN_CANVAS_SAVE,
    ] {
        let id = key.id();
        let Some(n) = snap.nodes.get(&id) else {
            continue;
        };
        if key == BTN_CANVAS_SAVE {
            hideout::inline_feedback_pill(row, ctx, snap, layer);
        }
        let short = n.label.replace("Save map ", "Save ");
        let label = if key == BTN_CANVAS_TEST_PHYSICS {
            if n.selected { "Stop" } else { "Test" }
        } else if key == BTN_CANVAS_RESET_BLUEPRINT {
            "Reset"
        } else if key == BTN_PARTY_OPEN {
            "Party"
        } else {
            &short
        };
        button(row, ctx, &id, n, layer, label, None);
    }
}

pub(super) fn camera_controls(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    layer: Option<Layer>,
) {
    for key in [
        TOOL_CANVAS_PAN,
        BTN_CANVAS_ZOOM_OUT,
        BTN_CANVAS_ZOOM_FIT,
        BTN_CANVAS_ZOOM_IN,
    ] {
        let id = key.id();
        if let Some(n) = snap.nodes.get(&id) {
            button(row, ctx, &id, n, layer, &n.label, None);
        }
    }
}

pub(super) fn status(doc: &UiNode) -> String {
    let text = doc.value.as_deref().unwrap_or_default();
    for suffix in ["density ", "physics ticks "] {
        if let Some((mode, info)) = text.rsplit_once(&format!(" · {suffix}")) {
            return format!("{mode}\n{suffix}{info}");
        }
    }
    text.to_owned()
}

fn drawing_area(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    layer: Option<Layer>,
    room: Vec2,
) {
    let t = ctx.theme;
    let id = CANVAS_CANVAS_LEVEL.id();
    let doc = &snap.nodes[&id];
    let (w, h) = super::super::core::canvas_size(&id, &doc.label);
    let size = Vec2::new(w.max(1) as f32, h.max(1) as f32);
    let scale = (room.x / size.x).min((room.y - 48.) / size.y).max(0.01);
    let dims = (size * scale).floor();
    let mut e = p.spawn((
        Node {
            width: Val::Px(dims.x),
            height: Val::Px(dims.y),
            flex_shrink: 0.,
            ..default()
        },
        BackgroundColor(t.void),
    ));
    if let Some(texture) = ctx.canvases.handle(&id) {
        let mut surface = ImageNode::new(texture);
        surface.rect = ctx.canvases.level_region;
        e.insert((super::super::canvas::BlueprintImage, surface));
    }
    if let Some(layer) = layer {
        e.insert((QaTag(id.clone()), layer, Hit::Node(id.clone())));
    }
    p.spawn(line()).with_children(|bar| {
        bar.spawn((
            Text::new(status(doc)),
            t.body_font_px(13.),
            TextColor(t.parchment),
            Bind {
                id,
                part: Part::CanvasStatus,
            },
            Node {
                min_width: Val::Px(0.),
                flex_grow: 1.,
                flex_basis: Val::Px(0.),
                ..default()
            },
        ));
        let check = BADGE_CANVAS_VALIDATOR.id();
        let n = &snap.nodes[&check];
        let label = if n.selected {
            "Back to tools"
        } else if n.error_text.is_some() {
            "Map issues"
        } else {
            "Map ready"
        };
        bar.spawn(Node {
            width: Val::Px(106.),
            flex_shrink: 0.,
            ..default()
        })
        .with_children(|end| {
            button(end, ctx, &check, n, layer, label, None);
        });
    });
}

pub(super) fn editor(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    layer: Option<Layer>,
) {
    let area = ctx.usable_viewport();
    let side = (area.x * 0.43).clamp(360., 434.);
    let room = Vec2::new(area.x - 18. - side, area.y - 58.);
    p.spawn(Node {
        width: Val::Percent(100.),
        height: Val::Percent(100.),
        flex_direction: FlexDirection::Column,
        padding: UiRect::all(Val::Px(5.)),
        row_gap: Val::Px(4.),
        ..default()
    })
    .with_children(|page| {
        page.spawn(line())
            .with_children(|row| top_bar(row, ctx, snap, layer));
        page.spawn(Node {
            width: Val::Percent(100.),
            flex_grow: 1.,
            min_height: Val::Px(0.),
            column_gap: Val::Px(8.),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|body| {
            let col = Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.),
                flex_shrink: 0.,
                ..default()
            };
            body.spawn(Node {
                width: Val::Px(room.x),
                align_items: AlignItems::Center,
                ..col.clone()
            })
            .with_children(|drawing| drawing_area(drawing, ctx, snap, layer, room));
            body.spawn(Node {
                width: Val::Px(side),
                height: Val::Px(236.),
                ..col
            })
            .with_children(|tools| pane(tools, ctx, snap, layer));
        });
    });
}
