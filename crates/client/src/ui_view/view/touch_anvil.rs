//! The entire painter fits inside the landscape safe area. The grid has
//! its own hit rectangle, excluding the brass frame and the tool shelves.
use super::pocket::{button, line, palette};
use super::*;
use ui::ids::*;

fn control(row: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, key: FixedId) {
    let id = key.id();
    let n = &snap.nodes[&id];
    let narrow = two_columns(ctx.usable_viewport());
    let label = if key == TOGGLE_ANVIL_MIRROR_X {
        match (n.selected, narrow) {
            (false, _) => "Mirror".to_string(),
            (true, false) => "Mirror on".to_string(),
            (true, true) => "Mirror\non".to_string(),
        }
    } else if key == BTN_ANVIL_SAVE && narrow {
        // Preserve the full warning when the slot belongs to a newer version.
        n.label.replacen(' ', "\n", 1)
    } else {
        n.label.clone()
    };
    button(row, ctx, &id, n, Some(LAYER_MODAL), &label, None);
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
    validator(col, ctx, snap, false);
}

fn validator(col: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, inline: bool) {
    let t = ctx.theme;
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
            width: if inline {
                Val::Auto
            } else {
                Val::Percent(100.)
            },
            flex_direction: if inline {
                FlexDirection::Row
            } else {
                FlexDirection::Column
            },
            column_gap: Val::Px(6.),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            height: Val::Px(if inline { 16. } else { 44. }),
            padding: UiRect::horizontal(Val::Px(if inline { 4. } else { 0. })),
            flex_shrink: 0.,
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
                TextLayout::no_wrap(),
                t.body_font_px(if inline { 11. } else { 12. }),
                TextColor(t.parchment),
            ));
        } else {
            v.spawn((
                Text::new(n.label.clone()),
                TextLayout::no_wrap(),
                t.body_font_px(if inline { 11. } else { 12. }),
                TextColor(t.ash),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
        }
        v.spawn((
            Text::new(value_text(&id, n)),
            TextLayout::no_wrap(),
            t.body_font_px(if inline { 11. } else { 13. }),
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
                    &n.label.replace(' ', "\n"),
                    ctx.anvil_textures.preset(2 * r + c),
                );
            }
        });
    }
}

fn shelf(col: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, width: f32) {
    col.spawn(line()).with_children(|row| {
        for key in [TAB_ANVIL_PALETTE, TAB_ANVIL_INKS, TAB_ANVIL_SHAPES] {
            control(row, ctx, snap, key);
        }
    });
    if snap.nodes[&TAB_ANVIL_SHAPES.id()].selected {
        shapes(col, ctx, snap);
    } else {
        let custom = snap.nodes[&TAB_ANVIL_INKS.id()].selected;
        let gap = if custom {
            4.
        } else {
            ((width - 6. * 44.) / 5.).clamp(0., 4.)
        };
        palette(col, ctx, snap, custom, Some(LAYER_MODAL), gap);
        if custom {
            let id = INPUT_ANVIL_HEX.id();
            widget(col, ctx, &id, &snap.nodes[&id], Some(LAYER_MODAL));
            let valid = snap.nodes[&id]
                .value
                .as_deref()
                .and_then(ui::model::anvil::parse_rgb_hex)
                .is_some();
            col.spawn((
                Text::new(if valid {
                    "Tap an ink to edit its #RRGGBB code. Only this icon changes."
                } else {
                    "Use six hex digits, for example #FF8800. The ink hasn't changed."
                }),
                ctx.theme.body_font_px(11.),
                TextColor(if valid {
                    ctx.theme.ash
                } else {
                    ctx.theme.amber
                }),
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

/// Reserved gap in the center of the compact Anvil toolbar so `hideout::top_feedback_pill`
/// (76×44 px, centered at the top edge) never collides with `btn.anvil.clear` or neighbors.
const FEEDBACK_SLOT_W: f32 = 88.;
const SAVE_SLOT_W: f32 = 148.;

#[cfg(test)]
fn toolbar_half_width(panel: f32, has_feedback_pill: bool) -> f32 {
    // 12 px panel padding + 4 px panel border.
    let inner = panel - 16.;
    if has_feedback_pill {
        // Two 4 px gaps flank the centered spacer.
        (inner - FEEDBACK_SLOT_W - 8.) * 0.5
    } else {
        inner * 0.5
    }
}

fn side_group() -> Node {
    Node {
        flex_grow: 1.,
        flex_basis: Val::Px(0.),
        min_width: Val::Px(0.),
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::Center,
        column_gap: Val::Px(4.),
        ..default()
    }
}

/// On low or narrow phones keep the drawing surface on the left, its tools
/// below it and a full shelf on the right. A stroke may change the warning,
/// the art and undo history. None of those can move the surface.
pub(super) fn two_columns(size: Vec2) -> bool {
    size.x < 700. || size.y < 336.
}

struct Painter {
    width: f32,
    left: f32,
    right: f32,
    header: f32,
    body: f32,
    side: f32,
    preview: f32,
    inset: f32,
    gap: f32,
}

impl Painter {
    fn new(area: Vec2) -> Self {
        // At 440px between cutouts the four tools and six inks take
        // every pixel. Add a frame and spacing as soon as they fit.
        let gap = if area.x < 450. {
            0.
        } else if area.y < 320. || area.x < 500. {
            2.
        } else {
            4.
        };
        let inset = if area.x < 450. { 0. } else { 3. };
        let width = (area.x
            - if area.x < 450. {
                0.
            } else if area.x < 480. {
                2.
            } else {
                10.
            })
        .min(800.);
        let inner = width - 2. * inset - gap;
        // Keep each swatch at 44px and spend the spare width on the grid.
        let right = (inner * 0.5).clamp(274., 340.).min(inner - 176.);
        let left = inner - right;
        let header = if area.y < 320. {
            16.
        } else if area.y < 344. {
            22.
        } else {
            32.
        };
        let body = (area.y - 2. * inset - 44. - header - 2. * gap - 1.).clamp(228., 330.);
        // Keep the three live previews beside the grid. Leave the grid
        // at least 160px wherever that fits with the smallest preview tray.
        let preview = if left >= 236. {
            64.
        } else if left >= 220. {
            48.
        } else {
            32.
        };
        let side = ((body - 44. - gap).min(left - preview - gap) - 8.) / 16.;
        Self {
            width,
            left,
            right,
            header,
            body,
            side: side.floor() * 16.,
            preview,
            inset,
            gap,
        }
    }
}

fn phone(scrim: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, pane: Painter) {
    let t = ctx.theme;
    let modal = MODAL_ANVIL.id();
    let title = &snap.nodes[&modal].label;
    let gap = Val::Px(pane.gap);
    scrim
        .spawn((
            Node {
                width: Val::Px(pane.width),
                flex_direction: FlexDirection::Column,
                row_gap: gap,
                padding: UiRect::all(Val::Px(pane.inset)),
                ..default()
            },
            QaTag(modal),
            Hit::Blocker,
            LAYER_MODAL,
            t.metal.plate(Finish::Panel),
        ))
        .with_children(|page| {
            page.spawn(Node {
                column_gap: gap,
                ..line()
            })
            .with_children(|row| {
                for key in [
                    BTN_ANVIL_CANCEL,
                    BTN_ANVIL_UNDO,
                    BTN_ANVIL_REDO,
                    BTN_ANVIL_CLEAR,
                ] {
                    control(row, ctx, snap, key);
                }
                hideout::inline_feedback_pill(row, ctx, snap, Some(LAYER_MODAL));
                for key in [BTN_ANVIL_IMPORT, BTN_ANVIL_EXPORT] {
                    control(row, ctx, snap, key);
                }
                row.spawn(Node {
                    width: Val::Px(if pane.width < 540. { 86. } else { 126. }),
                    flex_shrink: 0.,
                    ..default()
                })
                .with_children(|slot| control(slot, ctx, snap, BTN_ANVIL_SAVE));
            });
            page.spawn(Node {
                height: Val::Px(pane.header),
                column_gap: gap,
                ..line()
            })
            .with_children(|row| {
                let note = if title.contains("Newer art") {
                    "Newer art hidden. Painting replaces it.".to_owned()
                } else {
                    let slot = ctx.anvil_textures.selected_slot() + 1;
                    if pane.width < 540. {
                        format!("Spell {slot} · Private in matches")
                    } else {
                        format!("Item Anvil · Spell {slot} · Private in matches")
                    }
                };
                row.spawn(Node {
                    flex_grow: 1.,
                    height: Val::Percent(100.),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|caption| {
                    caption.spawn((
                        Text::new(note),
                        TextLayout::no_wrap(),
                        t.body_font_px(if pane.width < 540. { 11. } else { 12. }),
                        TextColor(t.brass_bright),
                    ));
                    caption_notices(caption, t, snap);
                });
                validator(row, ctx, snap, true);
            });
            page.spawn(Node {
                height: Val::Px(pane.body),
                column_gap: gap,
                ..line()
            })
            .with_children(|row| {
                let column = |width| Node {
                    width: Val::Px(width),
                    height: Val::Percent(100.),
                    row_gap: gap,
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    flex_shrink: 0.,
                    ..default()
                };
                row.spawn(column(pane.left)).with_children(|left| {
                    left.spawn(Node {
                        flex_grow: 1.,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        ..default()
                    })
                    .with_children(|frame| {
                        frame
                            .spawn(Node {
                                width: Val::Px(pane.preview),
                                height: Val::Percent(100.),
                                flex_direction: FlexDirection::Column,
                                justify_content: JustifyContent::SpaceEvenly,
                                align_items: AlignItems::Center,
                                margin: UiRect::right(gap),
                                ..default()
                            })
                            .with_children(|tray| {
                                if let Some(sprite) = ctx.anvil_textures.preview_handle() {
                                    for size in [
                                        16.,
                                        if pane.preview >= 48. { 32. } else { 24. },
                                        pane.preview,
                                    ] {
                                        item_image(tray, &sprite, size, 1.);
                                    }
                                }
                            });
                        canvas(frame, ctx, pane.side);
                    });
                    left.spawn(Node {
                        column_gap: Val::Px(((pane.left - 176.) / 3.).clamp(0., pane.gap)),
                        ..line()
                    })
                    .with_children(|tools| {
                        for key in [
                            TOOL_ANVIL_PENCIL,
                            TOOL_ANVIL_ERASER,
                            TOOL_ANVIL_FILL,
                            TOGGLE_ANVIL_MIRROR_X,
                        ] {
                            control(tools, ctx, snap, key);
                        }
                    });
                });
                row.spawn(Node {
                    justify_content: JustifyContent::FlexStart,
                    ..column(pane.right)
                })
                .with_children(|col| shelf(col, ctx, snap, pane.right));
            });
        });
}

pub(super) fn render(scrim: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let t = ctx.theme;
    let area = ctx.usable_viewport();
    if two_columns(area) {
        phone(scrim, ctx, snap, Painter::new(area));
        return;
    }
    let (width, left, right, side) = layout(area);
    let modal = MODAL_ANVIL.id();
    let title = &snap.nodes[&modal].label;
    let has_feedback_pill = snap.nodes.contains_key(&BTN_FEEDBACK_OPEN.id());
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
                row.spawn(side_group()).with_children(|left_row| {
                    for key in [
                        BTN_ANVIL_CANCEL,
                        BTN_ANVIL_UNDO,
                        BTN_ANVIL_REDO,
                        BTN_ANVIL_CLEAR,
                    ] {
                        control(left_row, ctx, snap, key);
                    }
                });
                if has_feedback_pill {
                    row.spawn(Node {
                        width: Val::Px(FEEDBACK_SLOT_W),
                        height: Val::Px(44.),
                        flex_shrink: 0.,
                        ..default()
                    });
                }
                row.spawn(side_group()).with_children(|right_row| {
                    for key in [BTN_ANVIL_IMPORT, BTN_ANVIL_EXPORT] {
                        control(right_row, ctx, snap, key);
                    }
                    right_row
                        .spawn(Node {
                            width: Val::Px(SAVE_SLOT_W),
                            flex_shrink: 0.,
                            ..default()
                        })
                        .with_children(|slot| control(slot, ctx, snap, BTN_ANVIL_SAVE));
                });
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
                caption_notices(row, t, snap);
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
                .with_children(|col| shelf(col, ctx, snap, right));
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

    #[test]
    fn toolbar_clears_centered_feedback_pill_with_safe_touch_widths() {
        const PILL_W: f32 = 76.;
        const PILL_BOTTOM: f32 = 4. + 44.;
        for (w, h) in [
            (712., 344.),
            (756., 374.),
            (800., 360.),
            (844., 390.),
            (1024., 610.),
        ] {
            let (panel, _, _, side) = layout(Vec2::new(w, h));
            let half = toolbar_half_width(panel, true);
            // Left group: 4 equal buttons (Cancel, Undo, Redo, Clear) + 3 * 4px gaps.
            let left_btn = (half - 12.) / 4.;
            // Right group: 2 equal buttons (Import, Export) + Save slot + 2 * 4px gaps.
            let right_btn = (half - SAVE_SLOT_W - 8.) / 2.;
            assert!(
                left_btn >= 44. && right_btn >= 44.,
                "{w}x{h}: left={left_btn} right={right_btn}"
            );
            // Centered feedback pill spans [center - PILL_W/2, center + PILL_W/2]; our reserved
            // slot spans [center - FEEDBACK_SLOT_W/2, center + FEEDBACK_SLOT_W/2].
            const {
                assert!(FEEDBACK_SLOT_W > PILL_W);
            }
            // Title row begins below toolbar (44 px) + gap (6 px) + top pad (6 px) + border (2 px).
            let panel_h = 6. + 2. + 44. + 6. + 18. + 6. + (side.max(236.) + 8.) + 6. + 2.;
            let panel_top = (h - panel_h) * 0.5;
            let title_top = panel_top + 6. + 2. + 44. + 6.;
            assert!(
                title_top > PILL_BOTTOM,
                "{w}x{h}: title_top={title_top} overlaps pill_bottom={PILL_BOTTOM}"
            );
        }
    }
}
