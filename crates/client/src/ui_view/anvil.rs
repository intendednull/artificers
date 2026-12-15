//! Dedicated `bevy_ui` renderer for `modal.anvil` (`Items-2`, 16×16 Crafted Item Pixel Painter).
//!
//! Layout is bounded for `1280×720` (`panel_w = 1020 px`, total height `~520 px`) so the modal
//! never overflows off-screen or overlaps actionable controls.

use bevy::prelude::*;
use content::pixel::{CURATED_PALETTE, CUSTOM_SLOTS};
use ui::{QaId, UiNode, UiSnapshot, ids};

use super::metalwork::Finish;
use super::theme::Theme;
use super::view::{BaseBorder, Bind, BuildCtx, Hit, LAYER_MODAL, Part, QaTag, input_text};

/// Renders the 3-column body of `modal.anvil` (Tools/Presets/Share | 16×16 Grid | Preview/Palette).
pub fn spawn_anvil_body(body: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let t = ctx.theme;
    body.spawn(Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::FlexStart,
        column_gap: Val::Px(14.0),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|cols| {
        spawn_left_column(cols, ctx, snap, t);
        spawn_center_column(cols, ctx, snap, t);
        spawn_right_column(cols, ctx, snap, t);
    });
}

fn spawn_left_column(
    cols: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    t: &Theme,
) {
    cols.spawn(Node {
        width: Val::Px(248.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(8.0),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|col| {
        section_heading(col, t, "TOOLS");

        // Pencil | Eraser | Fill
        col.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|row| {
            for fid in [
                ids::TOOL_ANVIL_PENCIL,
                ids::TOOL_ANVIL_ERASER,
                ids::TOOL_ANVIL_FILL,
            ] {
                let id = fid.id();
                if let Some(n) = snap.nodes.get(&id) {
                    spawn_compact_btn(row, t, &id, n, true, None);
                }
            }
        });

        // Mirror X | Clear
        col.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|row| {
            let mirror_id = ids::TOGGLE_ANVIL_MIRROR_X.id();
            if let Some(n) = snap.nodes.get(&mirror_id) {
                let label = format!("Mirror X: {}", if n.selected { "ON" } else { "OFF" });
                spawn_compact_btn(row, t, &mirror_id, n, true, Some(label));
            }
            let clear_id = ids::BTN_ANVIL_CLEAR.id();
            if let Some(n) = snap.nodes.get(&clear_id) {
                spawn_compact_btn(row, t, &clear_id, n, false, Some("Clear".to_owned()));
            }
        });

        // Undo | Redo
        col.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|row| {
            for (fid, base) in [(ids::BTN_ANVIL_UNDO, "Undo"), (ids::BTN_ANVIL_REDO, "Redo")] {
                let id = fid.id();
                if let Some(n) = snap.nodes.get(&id) {
                    let text = match n.value.as_deref() {
                        Some(v) if !v.is_empty() && v != "0" => format!("{base} ({v})"),
                        _ => base.to_owned(),
                    };
                    spawn_compact_btn(row, t, &id, n, true, Some(text));
                }
            }
        });

        // Built-in 12-kind template selector (`select.anvil.template`)
        section_heading(col, t, "ITEM TEMPLATE");
        let tpl_id = ids::SELECT_ANVIL_TEMPLATE.id();
        if let Some(n) = snap.nodes.get(&tpl_id) {
            spawn_template_select(col, ctx, t, &tpl_id, n);
        }

        // 5 Starter Presets
        section_heading(col, t, "STARTER PRESETS");
        col.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(4.0),
            row_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|grid| {
            for preset in [
                "rune_flame",
                "storm_core",
                "acid_flask",
                "meteor_rock",
                "obsidian_pillar",
            ] {
                if let Some(id) = ids::LIST_ANVIL_PRESET.named(preset)
                    && let Some(n) = snap.nodes.get(&id)
                {
                    spawn_preset_chip(grid, t, &id, n);
                }
            }
        });

        // Export / Import (`ari1.`)
        section_heading(col, t, "SHARE CODE (ARI1)");
        col.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|row| {
            for fid in [ids::BTN_ANVIL_EXPORT, ids::BTN_ANVIL_IMPORT] {
                let id = fid.id();
                if let Some(n) = snap.nodes.get(&id) {
                    spawn_compact_btn(row, t, &id, n, true, None);
                }
            }
        });
    });
}

fn spawn_center_column(
    cols: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    t: &Theme,
) {
    cols.spawn(Node {
        width: Val::Px(296.0),
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(8.0),
        flex_shrink: 0.0,
        ..default()
    })
    .with_children(|col| {
        section_heading(col, t, "16×16 ANVIL CANVAS");

        // Framed 256×256 nearest-sampled interactive pixel grid (exact 16× integer zoom).
        let grid_id = ids::CANVAS_ANVIL_GRID.id();
        if let Some(n) = snap.nodes.get(&grid_id) {
            col.spawn((
                Node {
                    padding: UiRect::all(Val::Px(3.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    ..default()
                },
                BackgroundColor(t.void),
                BorderColor::all(t.brass),
            ))
            .with_children(|frame| {
                let mut canvas_ent = frame.spawn((
                    Node {
                        width: Val::Px(256.0),
                        height: Val::Px(256.0),
                        ..default()
                    },
                    QaTag(grid_id.clone()),
                    LAYER_MODAL,
                ));
                if let Some(handle) = ctx.anvil_textures.grid_handle() {
                    canvas_ent.insert(ImageNode::new(handle));
                } else {
                    canvas_ent.insert(BackgroundColor(t.slate_panel));
                }
                if n.enabled {
                    canvas_ent.insert(Hit::Node(grid_id.clone()));
                }
            });
        }

        // Validator badge (`badge.anvil.validator`)
        let badge_id = ids::BADGE_ANVIL_VALIDATOR.id();
        if let Some(n) = snap.nodes.get(&badge_id) {
            let bad = n.error_text.is_some();
            let accent = if bad { t.crimson } else { t.cyan };
            col.spawn((
                Node {
                    width: Val::Px(264.0),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(t.void.with_alpha(0.75)),
                BorderColor::all(accent),
                BaseBorder::all(accent),
                QaTag(badge_id.clone()),
                LAYER_MODAL,
            ))
            .with_children(|b| {
                b.spawn((
                    Text::new(n.label.clone()),
                    t.body_font_px(11.5),
                    TextColor(t.ash),
                    Bind {
                        id: badge_id.clone(),
                        part: Part::Label,
                    },
                ));
                b.spawn((
                    Text::new(n.value.clone().unwrap_or_default()),
                    t.body_font_px(12.0),
                    TextColor(accent),
                    Bind {
                        id: badge_id,
                        part: Part::Value,
                    },
                ));
            });
        }

        // Too-transparent inline error (`err.anvil.too_transparent`)
        let err_id = ids::ERR_ANVIL_TOO_TRANSPARENT.id();
        if let Some(n) = snap.nodes.get(&err_id) {
            let msg = n.error_text.clone().unwrap_or_else(|| n.label.clone());
            col.spawn((
                Node {
                    width: Val::Px(264.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::left(Val::Px(3.0)),
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(t.crimson.with_alpha(0.16)),
                BorderColor::all(t.crimson),
                QaTag(err_id.clone()),
                LAYER_MODAL,
            ))
            .with_children(|e| {
                e.spawn((
                    Text::new(msg),
                    t.body_font_px(11.5),
                    TextColor(t.parchment),
                    Bind {
                        id: err_id,
                        part: Part::Error,
                    },
                ));
            });
        }
    });
}

fn spawn_right_column(
    cols: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    t: &Theme,
) {
    cols.spawn(Node {
        flex_grow: 1.0,
        flex_basis: Val::Px(0.0),
        min_width: Val::Px(360.0),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(8.0),
        ..default()
    })
    .with_children(|col| {
        // Live 1× / 2× / 4× preview bar
        section_heading(col, t, "LIVE PREVIEW (1× · 2× · 4×)");
        col.spawn((
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceAround,
                align_items: AlignItems::FlexEnd,
                ..default()
            },
            t.metal.plate(Finish::Inset),
            BorderColor::all(t.ink_border),
        ))
        .with_children(|bar| {
            let preview_handle = ctx.anvil_textures.preview_handle();
            for (scale_label, px) in [("1×", 16.0_f32), ("2×", 32.0_f32), ("4×", 64.0_f32)] {
                bar.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(4.0),
                    ..default()
                })
                .with_children(|slot| {
                    slot.spawn((
                        Node {
                            width: Val::Px(px + 8.0),
                            height: Val::Px(px + 8.0),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(t.slate_panel),
                        BorderColor::all(t.brass),
                    ))
                    .with_children(|box_node| {
                        let mut img = box_node.spawn(Node {
                            width: Val::Px(px),
                            height: Val::Px(px),
                            ..default()
                        });
                        if let Some(h) = preview_handle.clone() {
                            img.insert(ImageNode::new(h));
                        }
                    });
                    slot.spawn((
                        Text::new(scale_label),
                        t.body_font_px(11.0),
                        TextColor(t.ash),
                    ));
                });
            }
        });

        // 24 Curated Runic Artifice Swatches (8×3 grid)
        section_heading(col, t, "RUNIC ARTIFICE PALETTE (24)");
        col.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(4.0),
            row_gap: Val::Px(4.0),
            ..default()
        })
        .with_children(|swatches| {
            for (i, &[r, g, b]) in CURATED_PALETTE.iter().enumerate() {
                if let Some(id) = ids::PALETTE_ANVIL_COLOR.at(i as u16)
                    && let Some(n) = snap.nodes.get(&id)
                {
                    spawn_swatch(swatches, t, &id, n, Color::srgb_u8(r, g, b));
                }
            }
        });

        // 7 Custom RGB Slots (`25..=31`)
        section_heading(col, t, "CUSTOM SLOTS (7)");
        col.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(5.0),
            ..default()
        })
        .with_children(|row| {
            for i in 0..CUSTOM_SLOTS {
                if let Some(id) = ids::PALETTE_ANVIL_CUSTOM.at(i as u16)
                    && let Some(n) = snap.nodes.get(&id)
                {
                    let rgb = n
                        .value
                        .as_deref()
                        .and_then(ui::model::anvil::parse_rgb_hex)
                        .unwrap_or([0x52, 0x58, 0x6E]);
                    spawn_swatch(row, t, &id, n, Color::srgb_u8(rgb[0], rgb[1], rgb[2]));
                }
            }
        });

        // Custom Hex Input (`input.anvil.hex`)
        let hex_id = ids::INPUT_ANVIL_HEX.id();
        if let Some(n) = snap.nodes.get(&hex_id) {
            let focused = ctx.focus == Some(&hex_id);
            let border = if focused {
                t.brass_bright
            } else {
                t.ink_border
            };
            let shown = input_text(n.value.as_deref().unwrap_or(""), focused);
            let mut input_row = col.spawn((
                Node {
                    width: Val::Percent(100.0),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::SpaceBetween,
                    column_gap: Val::Px(8.0),
                    padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                    border: UiRect::all(Val::Px(if focused { 2.0 } else { 1.0 })),
                    ..default()
                },
                BackgroundColor(t.void),
                BorderColor::all(border),
                BaseBorder::all(border),
                QaTag(hex_id.clone()),
                LAYER_MODAL,
            ));
            if n.enabled {
                input_row.insert(Hit::Node(hex_id.clone()));
            }
            input_row.with_children(|r| {
                r.spawn((
                    Text::new(n.label.clone()),
                    t.body_font_px(11.5),
                    TextColor(t.ash),
                    Bind {
                        id: hex_id.clone(),
                        part: Part::Label,
                    },
                ));
                r.spawn((
                    Text::new(shown),
                    t.mono_font(13.5),
                    TextColor(t.parchment),
                    Bind {
                        id: hex_id,
                        part: Part::Input,
                    },
                ));
            });
        }
    });
}

fn section_heading(parent: &mut ChildSpawnerCommands, t: &Theme, title: &str) {
    let label = title.to_owned();
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.),
            ..default()
        })
        .with_children(|rule| {
            rule.spawn((
                Text::new(label),
                t.body_font_px(12.),
                TextColor(t.brass_bright),
            ));
            rule.spawn((
                Node {
                    flex_grow: 1.,
                    height: Val::Px(1.),
                    ..default()
                },
                BackgroundColor(t.brass.with_alpha(0.45)),
            ));
        });
}

fn spawn_compact_btn(
    parent: &mut ChildSpawnerCommands,
    t: &Theme,
    id: &QaId,
    n: &UiNode,
    grow: bool,
    override_label: Option<String>,
) {
    let border = Color::NONE;
    let panel = t.metal.plate(if n.selected {
        Finish::CardSelected
    } else if n.enabled {
        Finish::Card
    } else {
        Finish::Inset
    });
    let fg = if !n.enabled {
        t.ash.with_alpha(0.55)
    } else if n.selected {
        t.brass_bright
    } else {
        t.parchment
    };
    let mut node = Node {
        height: Val::Px(28.0),
        padding: UiRect::axes(Val::Px(8.0), Val::Px(3.0)),
        border: UiRect::all(Val::Px(if n.selected { 2.0 } else { 1.0 })),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        flex_shrink: 0.0,
        ..default()
    };
    if grow {
        node.flex_grow = 1.0;
        node.flex_basis = Val::Px(0.0);
        node.min_width = Val::Px(0.0);
    }
    let mut btn = parent.spawn((
        node,
        panel,
        BorderColor::all(border),
        BaseBorder::all(border),
        QaTag(id.clone()),
        LAYER_MODAL,
    ));
    if n.enabled {
        btn.insert(Hit::Node(id.clone()));
    }
    let label = override_label.unwrap_or_else(|| n.label.clone());
    btn.with_children(|c| {
        c.spawn((Text::new(label), t.body_font_px(12.0), TextColor(fg)));
    });
}

fn spawn_preset_chip(parent: &mut ChildSpawnerCommands, t: &Theme, id: &QaId, n: &UiNode) {
    let border = Color::NONE;
    let panel = t.metal.plate(if n.selected {
        Finish::CardSelected
    } else {
        Finish::Card
    });
    let mut chip = parent.spawn((
        Node {
            width: Val::Px(122.0),
            height: Val::Px(26.0),
            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
            border: UiRect::all(Val::Px(if n.selected { 2.0 } else { 1.0 })),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        panel,
        BorderColor::all(border),
        BaseBorder::all(border),
        QaTag(id.clone()),
        LAYER_MODAL,
    ));
    if n.enabled {
        chip.insert(Hit::Node(id.clone()));
    }
    chip.with_children(|c| {
        c.spawn((
            Text::new(n.label.clone()),
            t.body_font_px(11.5),
            TextColor(if n.selected {
                t.brass_bright
            } else {
                t.parchment
            }),
        ));
    });
}

fn spawn_template_select(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    t: &Theme,
    id: &QaId,
    n: &UiNode,
) {
    let open = ctx.open_select == Some(id);
    let border = if open { t.brass_bright } else { t.brass };
    let mut sel = parent.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Px(30.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
            border: UiRect::all(Val::Px(if open { 2.0 } else { 1.0 })),
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        t.metal.plate(Finish::Inset),
        BorderColor::all(border),
        BaseBorder::all(border),
        QaTag(id.clone()),
        LAYER_MODAL,
    ));
    if n.enabled {
        sel.insert(Hit::Node(id.clone()));
    }
    sel.with_children(|c| {
        c.spawn((
            Text::new(n.value.clone().unwrap_or_else(|| n.label.clone())),
            t.body_font_px(12.5),
            TextColor(t.parchment),
            Bind {
                id: id.clone(),
                part: Part::Value,
            },
        ));
        c.spawn((
            Node {
                width: Val::Px(7.0),
                height: Val::Px(5.0),
                ..default()
            },
            ImageNode::new(t.down_arrow.clone()).with_color(t.brass_bright),
        ));
    });
}

fn spawn_swatch(parent: &mut ChildSpawnerCommands, t: &Theme, id: &QaId, n: &UiNode, fill: Color) {
    let border = if n.selected {
        t.parchment
    } else {
        t.ink_border
    };
    let mut sw = parent.spawn((
        Node {
            width: Val::Px(44.0),
            height: Val::Px(24.0),
            border: UiRect::all(Val::Px(if n.selected { 2.0 } else { 1.0 })),
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(fill),
        BorderColor::all(border),
        BaseBorder::all(border),
        QaTag(id.clone()),
        LAYER_MODAL,
    ));
    if n.enabled {
        sw.insert(Hit::Node(id.clone()));
    }
}
