//! The workbench, shelf and rune sockets. Contents come straight from the
//! same snapshot as the hit targets, including idle ingredients and errors.
use super::*;

/// A custom icon wins. Unpainted slots use the lead glyph of the displayed
/// draft, including its material, so the same motif follows a spell into play.
pub(super) fn book_icon<'a>(ctx: &'a BuildCtx, slot: usize) -> Option<&'a Handle<Image>> {
    ctx.anvil_textures
        .item(slot)
        .or_else(|| ctx.spell_icons.get(slot)?.as_ref())
}

pub(super) fn desk(s: &mut ChildSpawnerCommands, t: &Theme, compact: bool) {
    s.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.),
            height: Val::Percent(100.),
            ..default()
        },
        ImageNode::new(t.workbench.clone()).with_color(if compact {
            Color::srgb(0.68, 0.68, 0.68)
        } else {
            Color::WHITE
        }),
    ));
}

pub(super) fn trim(t: &Theme, n: &UiNode, inspected: bool) -> ImageNode {
    let active = inspected || n.selected;
    let style = if n.role == Role::Slot && n.label.starts_with('(') {
        Finish::Inset
    } else if !n.enabled {
        Finish::Cooling
    } else if apex(n) || ultimate(n) {
        if active {
            Finish::ApexSelected
        } else {
            Finish::Apex
        }
    } else if active {
        Finish::CardSelected
    } else {
        Finish::Card
    };
    t.metal.plate(style)
}

pub(super) fn hue(t: &Theme, n: &UiNode) -> Color {
    if n.error_text.is_some() {
        return t.crimson;
    }
    if apex(n) {
        return t.brass_bright;
    }
    match rune_role(n) {
        "TRIGGER" => Color::srgb_u8(255, 162, 105),
        "ENHANCEMENT" => t.brass_bright,
        "EMITTER" => t.cyan,
        _ => Color::srgb_u8(203, 176, 247),
    }
}

/// The outline follows selection and keyboard focus without washing out
/// the detailed face of the card, or making an invalid rune look valid.
fn edge(t: &Theme, n: &UiNode) -> Color {
    if n.error_text.is_some() {
        t.crimson
    } else if n.selected {
        hue(t, n)
    } else {
        Color::NONE
    }
}

fn bezel(parent: &mut ChildSpawnerCommands, t: &Theme, n: &UiNode, sz: f32) {
    parent
        .spawn((
            Node {
                width: Val::Px(sz),
                height: Val::Px(sz),
                flex_shrink: 0.,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            ImageNode::new(t.metal.socket.clone()).with_color(if n.enabled {
                Color::WHITE
            } else {
                t.ash
            }),
        ))
        .with_children(|b| {
            rune_icon(b, t, n, sz * 0.68);
        });
}

pub(super) fn details(n: &UiNode) -> String {
    // The role still shows in each tile, and the full cost label in its tooltip.
    rune_details(n, true)
}

pub(super) fn ingredient<'a>(
    parent: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let accent = hue(t, n);
    let edge = edge(t, n);
    let mut card = parent.spawn((
        Node {
            width: Val::Percent(23.94),
            min_width: Val::Px(141.),
            height: Val::Px(59.),
            column_gap: Val::Px(6.),
            padding: UiRect::axes(Val::Px(6.), Val::Px(4.)),
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.)),
            ..default()
        },
        trim(t, n, false),
        BaseBorder::all(edge),
        BorderColor::all(edge),
    ));
    card.with_children(|b| {
        bezel(b, t, n, 35.);
        b.spawn(Node {
            flex_direction: FlexDirection::Column,
            flex_grow: 1.,
            flex_basis: Val::Px(0.),
            min_width: Val::Px(0.),
            row_gap: Val::Px(2.),
            ..default()
        })
        .with_children(|detail| {
            let text = pretty(&n.label);
            detail.spawn((
                Text::new(text),
                t.body_font_px(13.),
                TextColor(if !n.enabled {
                    t.ash
                } else if apex(n) {
                    t.brass_bright
                } else {
                    t.parchment
                }),
                TextLayout::linebreak(bevy::text::LineBreak::WordBoundary),
                Node {
                    max_width: Val::Percent(100.),
                    ..default()
                },
            ));
            let weight = details(n);
            let wide = weight.chars().count() > 18;
            detail.spawn((
                Text::new(weight),
                TextLayout::no_wrap(),
                t.body_font_px(if wide { 10. } else { 11. }),
                TextColor(if n.enabled { accent } else { t.ash }),
                Node {
                    max_width: Val::Percent(100.),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ));
        });
    });
    card
}

pub(super) fn socket<'a>(
    parent: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let empty = n.label.starts_with('(');
    let order = id
        .as_str()
        .rsplit('.')
        .next()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    let rim = edge(t, n);
    let mut slot = parent.spawn((
        Node {
            height: Val::Px(86.),
            min_width: Val::Px(if ctx.small_rail { 60. } else { 76. }),
            max_width: Val::Px(126.),
            flex_basis: Val::Px(0.),
            flex_grow: 1.,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(1.)),
            padding: UiRect::axes(Val::Px(4.), Val::Px(4.)),
            row_gap: Val::Px(1.),
            ..default()
        },
        trim(t, n, false),
        BorderColor::all(rim),
        BaseBorder::all(rim),
    ));
    slot.with_children(|b| {
        stage_band(b, t, n, false);
        let colour = if empty {
            t.ash.with_alpha(0.6)
        } else {
            hue(t, n)
        };
        let digit = (order + 1).to_string();
        b.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(7.),
                top: Val::Px(5.),
                ..default()
            },
            Text::new(digit),
            t.mono_font(10.),
            TextColor(colour),
        ));
        if empty {
            b.spawn((
                Node {
                    width: Val::Px(34.),
                    height: Val::Px(34.),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                ImageNode::new(t.metal.socket.clone()).with_color(t.ash.with_alpha(0.75)),
            ))
            .with_children(|hole| {
                for (w, h) in [(10., 2.), (2., 10.)] {
                    hole.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            width: Val::Px(w),
                            height: Val::Px(h),
                            ..default()
                        },
                        BackgroundColor(t.brass.with_alpha(0.5)),
                    ));
                }
            });
            return;
        }
        bezel(b, t, n, 32.);
        b.spawn((
            Text::new(compact_rune_name(
                &n.label,
                if ctx.small_rail { 10 } else { 14 },
            )),
            TextLayout::justify(Justify::Center),
            t.body_font_px(if ctx.small_rail { 11. } else { 12. }),
            TextColor(if apex(n) { t.brass_bright } else { t.parchment }),
        ));
        if let Some(label) = n.value.as_deref().filter(|s| !s.is_empty()) {
            b.spawn((
                Text::new(truncate_chars(label, if ctx.small_rail { 10 } else { 16 })),
                t.body_font_px(10.5),
                TextColor(if label == "Idle" { t.amber } else { colour }),
            ));
        }
    });
    slot
}

pub(super) fn bridge(
    row: &mut ChildSpawnerCommands,
    t: &Theme,
    small: bool,
    tint: Color,
    lit: bool,
) {
    let line = if lit { tint } else { t.brass.with_alpha(0.48) };
    row.spawn(Node {
        width: Val::Px(if small { 6. } else { 12. }),
        height: Val::Px(12.),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        flex_shrink: 0.,
        ..default()
    })
    .with_children(|pins| {
        pins.spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.),
                height: Val::Px(3.),
                ..default()
            },
            BackgroundColor(line.with_alpha(if lit { 0.65 } else { 0.23 })),
        ));
        pins.spawn((
            ImageNode::new(t.active_arrow.clone()).with_color(line),
            Node {
                width: Val::Px(6.),
                height: Val::Px(8.),
                ..default()
            },
        ));
    });
}

pub(super) fn small_book(p: &mut ChildSpawnerCommands, t: &Theme, n: &UiNode) {
    let tint = match n.label.as_str() {
        "Ignis" => Color::srgb_u8(253, 143, 96),
        "Volta" => t.cyan,
        "Vial" => Color::srgb_u8(201, 151, 253),
        "Geoclast" => t.brass_bright,
        "Zephyr" => Color::srgb_u8(126, 224, 210),
        _ => Color::srgb_u8(140, 193, 219),
    };
    p.spawn((
        Node {
            width: Val::Px(17.),
            height: Val::Px(21.),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            flex_shrink: 0.,
            border: UiRect::all(Val::Px(1.)),
            ..default()
        },
        BackgroundColor(t.void.mix(&tint, 0.24)),
        BorderColor::all(tint.with_alpha(0.81)),
    ))
    .with_children(|book| {
        for (x, y, w, h, c) in [
            (0., 1., 2., 17., tint),
            (3., 0., 1., 17., t.void),
            (4., 17., 11., 2., t.brass_bright),
            (9., 16., 3., 6., t.crimson),
        ] {
            book.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(x),
                    top: Val::Px(y),
                    width: Val::Px(w),
                    height: Val::Px(h),
                    ..default()
                },
                BackgroundColor(c),
            ));
        }
        book.spawn((
            Node {
                width: Val::Px(7.),
                height: Val::Px(7.),
                margin: UiRect::left(Val::Px(3.)),
                ..default()
            },
            ImageNode::new(t.rune_delivery.clone()).with_color(tint),
        ));
    });
}

pub(super) fn tab_heading(parent: &mut ChildSpawnerCommands, t: &Theme, text: &str) {
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.),
            height: Val::Px(17.),
            ..default()
        })
        .with_children(|h| {
            h.spawn((
                Text::new(text),
                t.body_font_px(13.),
                TextColor(t.brass_bright),
            ));
            h.spawn((
                Node {
                    height: Val::Px(1.),
                    flex_grow: 1.,
                    ..default()
                },
                BackgroundColor(t.brass.with_alpha(0.5)),
            ));
        });
}

/// Four open corners: this is the card that is meant.
pub(super) fn corners(card: &mut ChildSpawnerCommands, color: Color) {
    for (right, bottom) in [(false, false), (true, false), (false, true), (true, true)] {
        let (on, off) = (Val::Px(1.), Val::Px(0.));
        let edge = |here| if here { Val::Px(2.) } else { off };
        card.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: if right { Val::Auto } else { on },
                right: if right { on } else { Val::Auto },
                top: if bottom { Val::Auto } else { on },
                bottom: if bottom { on } else { Val::Auto },
                width: Val::Px(12.),
                height: Val::Px(12.),
                border: UiRect::new(edge(!right), edge(right), edge(!bottom), edge(bottom)),
                ..default()
            },
            BorderColor::all(color),
        ));
    }
}

/// "+ Explode / 3 pts", outlined: an offer, not a part of the spell.
fn suggestion(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    layer: Option<Layer>,
) {
    let (t, compact) = (ctx.theme, ctx.compact());
    let mut offer = row.spawn((
        Node {
            min_width: Val::Px(if compact { 74. } else { 112. }),
            min_height: Val::Px(if compact { 44. } else { 48. }),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            align_self: AlignSelf::Center,
            justify_content: JustifyContent::Center,
            flex_shrink: 0.,
            margin: UiRect::left(Val::Px(if compact { 0. } else { 12. })),
            border: UiRect::all(Val::Px(1.5)),
            ..default()
        },
        BackgroundColor(t.void.mix(&t.brass, 0.18)),
        BorderColor::all(t.brass_bright),
        BaseBorder::all(t.brass_bright),
    ));
    if let Some(layer) = layer {
        offer.insert((QaTag(id.clone()), layer, Hit::Node(id.clone())));
    }
    offer.with_children(|b| {
        for (text, px, color) in [
            (
                n.label.as_str(),
                if compact { 12. } else { 15. },
                t.brass_bright,
            ),
            (
                n.value.as_deref().unwrap_or_default(),
                if compact { 11. } else { 13. },
                t.parchment,
            ),
        ] {
            b.spawn((
                Text::new(text),
                TextLayout::no_wrap(),
                t.body_font_px(px),
                TextColor(color),
            ));
        }
    });
}

pub(super) fn rail_hint(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    layer: Option<Layer>,
    count: usize,
) {
    let (t, compact) = (ctx.theme, ctx.compact());
    let suggest = ui::ids::BTN_CRAFT_SUGGEST.id();
    let suggest = items.iter().find(|(_, id, _)| **id == suggest);
    if let Some((_, id, n)) = suggest {
        suggestion(row, ctx, id, n, layer);
    }
    if suggest.is_some() && !compact {
        // The meter itself stands in another part of the screen.
        let left = ctx.to_spend.as_deref().unwrap_or_default();
        row.spawn((
            Text::new(format!("{left} pts to spend")),
            TextLayout::no_wrap(),
            t.body_font_px(15.),
            TextColor(t.brass_bright),
            Node {
                align_self: AlignSelf::Center,
                margin: UiRect::left(Val::Px(12.)),
                ..default()
            },
        ));
    }
    let text = match (compact, count) {
        // A phone says it in the line below, and needs the room for the suggestion.
        _ if compact && suggest.is_some() => "",
        (true, 1) => "Drag or double-tap an emitter",
        (false, 1) => "Drag or double-click an emitter",
        (true, _) => "Double-tap to add or remove",
        (false, _) => "Double-click to add or remove",
    };
    row.spawn((
        Text::new(text),
        t.body_font_px(12.),
        TextColor(t.ash),
        Node {
            align_self: AlignSelf::Center,
            flex_grow: if compact { 1. } else { 0. },
            flex_basis: if compact { Val::Px(0.) } else { Val::Auto },
            margin: UiRect::left(Val::Px(10.)),
            ..default()
        },
    ));
    let combos = ui::ids::BTN_CRAFT_RAIL_COMBOS.id();
    // The narrowest phones have room for one of the two, and the examples are in the top row, too.
    let crowded = compact && suggest.is_some() && super::forge_row(ctx.usable_viewport().x) < 270.;
    if let Some((_, id, n)) = (items.iter()).find(|(_, id, _)| **id == combos && !crowded) {
        row.spawn(Node {
            flex_shrink: 0.,
            align_self: AlignSelf::Center,
            margin: UiRect::horizontal(Val::Px(if compact { 0. } else { 14. })),
            ..default()
        })
        .with_children(|cell| super::widget(cell, ctx, id, n, layer));
        if !compact {
            // Keep the button beside the hint, not at the far end of the row.
            row.spawn(Node {
                flex_grow: 1.,
                ..default()
            });
        }
    }
}

/// These controls flank the rail so the selected rune and the result stay visible.
pub(super) fn page_button(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    layer: Option<Layer>,
    next: bool,
) {
    let key = if next {
        ui::ids::BTN_CRAFT_RAIL_NEXT
    } else {
        ui::ids::BTN_CRAFT_RAIL_PREV
    };
    let Some((_, id, n)) = items.iter().find(|(_, id, _)| **id == key.id()) else {
        return;
    };
    row.spawn(Node {
        width: Val::Px(44.),
        flex_shrink: 0.,
        ..default()
    })
    .with_children(|cell| pocket::button(cell, ctx, id, n, layer, &n.label, None));
}

/// Display a bit per tile. Keep the border outside the input bounds. The
/// crosshair always marks the centre of the stamp, even for asymmetric masks.
pub(super) fn stamp_editor(scrim: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    use ui::ids::*;
    let t = ctx.theme;
    let compact = ctx.compact();
    let size = if compact {
        // Reserve the top feedback target and the bottom session notice.
        ((ctx.usable_viewport().y - 104.) / 8.)
            .floor()
            .clamp(22., 36.)
            * 8.
    } else {
        384.
    };
    let canvas = CANVAS_STAMP_GRID.id();
    let mask = snap.nodes[&canvas]
        .value
        .as_deref()
        .and_then(|s| u64::from_str_radix(s, 16).ok())
        .unwrap_or(0);
    let anchor = t.brass_bright;
    scrim.spawn((
        QaTag(MODAL_STAMP.id()), LAYER_MODAL,
        Node{
            align_items:AlignItems::Center,
            column_gap:Val::Px(18.),
            padding:UiRect::all(Val::Px(14.)),
            ..default()
        },
        t.metal.plate(Finish::Panel),
    )).with_children(|p|{
        p.spawn((
            QaTag(canvas.clone()), Hit::Node(canvas), LAYER_MODAL,
            Node{
                width:Val::Px(size),height:Val::Px(size),
                flex_wrap:FlexWrap::Wrap, flex_shrink:0.,
                ..default()
            },
            BackgroundColor(t.void),
        )).with_children(|grid| {
            for i in 0..64 {
                let fill=if mask&(1u64<<i)!=0 {t.cyan} else {t.slate_panel};
                grid.spawn((
                    Node {
                        width:Val::Percent(12.5),height:Val::Percent(12.5),
                        border:UiRect::all(Val::Px(1.)),
                        ..default()
                    },
                    BackgroundColor(fill),
                    BorderColor::all(t.void),
                ));
            }
            for (w,h) in [(18.,3.),(3.,18.)] {
                grid.spawn((
                    Node{
                        position_type:PositionType::Absolute,
                        left:Val::Px((size-w)*0.5),top:Val::Px((size-h)*0.5),
                        width:Val::Px(w),height:Val::Px(h),
                        ..default()
                    },
                    BackgroundColor(anchor),
                ));
            }
        });
        p.spawn(Node{
            width:Val::Px(if compact {280.} else {312.}),height:Val::Px(size.max(256.)),
            flex_direction:FlexDirection::Column, justify_content:JustifyContent::SpaceEvenly,
            ..default()
        }).with_children(|col|{
            col.spawn((Text::new("Terrain shape"),t.header_font_px(if compact {21.} else {30.}),TextColor(t.brass_bright)));
            let readout=READOUT_STAMP_FOOTPRINT.id();
            col.spawn((Text::new(snap.nodes[&readout].label.clone()),QaTag(readout),LAYER_MODAL,t.body_font_px(15.),TextColor(t.cyan)));
            col.spawn((Text::new("Drag to draw. Start on a filled tile to erase. The gold cross marks the target."),t.body_font_px(13.),TextColor(t.parchment)));
            for pair in [[0,1],[2,3]] {
                col.spawn(pocket::line()).with_children(|row| {
                    for index in pair {
                        if let Some(id) = BTN_STAMP_PRESET.at(index) && let Some(n)=snap.nodes.get(&id) {
                            pocket::button(row,ctx,&id,n,Some(LAYER_MODAL),&n.label,None);
                        }
                    }
                });
            }
            col.spawn(pocket::line()).with_children(|row|{
                for key in [BTN_STAMP_CLEAR,BTN_STAMP_CANCEL,BTN_STAMP_APPLY] {
                    let id=key.id();
                    let n=&snap.nodes[&id];
                    pocket::button(row,ctx,&id,n,Some(LAYER_MODAL),&n.label,None);
                }
            });
        });
    });
}

/// Use the same picker for a bound Element or a family of related runes.
/// Render without a previous anchor so the opening tap needs no second click.
pub(super) fn rune_menu(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    sel: &QaId,
    choice: &UiNode,
    menu: &ui::RuneMenu,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let available = ctx.usable_viewport();
    let width = (available.x - 24.).min(if compact { 780. } else { 964. });
    let gap = if compact { 4. } else { 8. };
    let cols = menu.options.len().clamp(1, 4) as f32;
    let tile = ((width - 24. - (cols - 1.) * gap) / cols).floor();
    let height = if menu.material {
        if compact { 60. } else { 84. }
    } else if compact {
        86.
    } else {
        104.
    };
    let mut panel = parent.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.),
            height: Val::Percent(100.),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(t.void.with_alpha(0.65)),
        Hit::Blocker,
        LAYER_DROPDOWN,
        ZIndex(100),
    ));
    panel.with_children(|shade| {
        shade
            .spawn((
                Node {
                    width: Val::Px(width),
                    padding: UiRect::all(Val::Px(10.)),
                    border: UiRect::all(Val::Px(2.)),
                    flex_direction: FlexDirection::Column,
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
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::SpaceBetween,
                        ..default()
                    })
                    .with_children(|head| {
                        head.spawn((
                            Text::new(menu.title.clone()),
                            t.header_font_px(if compact { 20. } else { 28. }),
                            TextColor(t.brass_bright),
                        ));
                        head.spawn((
                            Text::new("Select an option or tap outside to keep this choice"),
                            t.body_font_px(if compact { 12. } else { 15. }),
                            TextColor(t.parchment),
                        ));
                    });
                panel
                    .spawn(Node {
                        width: Val::Percent(100.),
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: Val::Px(gap),
                        row_gap: Val::Px(gap),
                        ..default()
                    })
                    .with_children(|grid| {
                        for option in &menu.options {
                            let current = choice.value.as_deref() == Some(option.key.as_str());
                            let edge = if current { t.cyan } else { t.ink_border };
                            let fill = if current {
                                t.slate_panel.mix(&t.cyan, 0.14)
                            } else {
                                t.void.with_alpha(0.8)
                            };
                            grid.spawn((
                                Node {
                                    width: Val::Px(tile),
                                    height: Val::Px(height),
                                    flex_direction: FlexDirection::Column,
                                    justify_content: JustifyContent::Center,
                                    row_gap: Val::Px(2.),
                                    border: UiRect::all(Val::Px(1.)),
                                    padding: UiRect::horizontal(Val::Px(7.)),
                                    ..default()
                                },
                                BackgroundColor(fill),
                                BorderColor::all(edge),
                                BaseBorder::all(edge),
                                Hit::Option {
                                    select: sel.clone(),
                                    option: option.key.clone(),
                                },
                                LAYER_DROPDOWN,
                            ))
                            .with_children(|cell| {
                                cell.spawn(Node {
                                    align_items: AlignItems::Center,
                                    column_gap: Val::Px(6.),
                                    ..default()
                                })
                                .with_children(|line| {
                                    if menu.material {
                                        line.spawn((
                                            Node {
                                                width: Val::Px(12.),
                                                height: Val::Px(12.),
                                                ..default()
                                            },
                                            BackgroundColor(t.material(&option.key)),
                                        ));
                                    } else {
                                        item_image(line, &t.rune_icon(&option.key, None), 22., 1.);
                                    }
                                    line.spawn((
                                        Text::new(if menu.material && !option.price.is_empty() {
                                            format!("{}  {} pts", option.label, option.price)
                                        } else {
                                            option.label.clone()
                                        }),
                                        t.body_font_px(if compact { 13. } else { 16. }),
                                        TextColor(if current { t.cyan } else { t.parchment }),
                                    ));
                                });
                                if !option.wait.is_empty() {
                                    cell.spawn((
                                        Text::new(option.wait.clone()),
                                        t.body_font_px(if compact { 10.5 } else { 13. }),
                                        TextColor(t.amber),
                                    ));
                                }
                                let (effect, damage) = option
                                    .effect
                                    .split_once('\n')
                                    .unwrap_or((&option.effect, ""));
                                cell.spawn((
                                    Text::new(effect.to_owned()),
                                    t.body_font_px(if compact { 10.5 } else { 13. }),
                                    TextColor(t.ash),
                                ));
                                if let Some(sign) = crate::damage::SIGNS
                                    .into_iter()
                                    .find(|s| damage.starts_with(s.name))
                                {
                                    cell.spawn(Node {
                                        align_items: AlignItems::Center,
                                        column_gap: Val::Px(3.),
                                        ..default()
                                    })
                                    .with_children(|line| {
                                        t.damage_icon(line, sign, if compact { 10. } else { 14. });
                                        line.spawn((
                                            Text::new(damage.to_owned()),
                                            t.body_font_px(if compact { 10.5 } else { 13. }),
                                            TextColor(sign.color()),
                                        ));
                                    });
                                }
                                if !menu.material && !option.price.is_empty() {
                                    cell.spawn((
                                        Text::new(option.price.clone()),
                                        t.body_font_px(if compact { 12. } else { 15. }),
                                        TextColor(t.brass_bright),
                                    ));
                                }
                            });
                        }
                        let text = match menu.refund.cmp(&0) {
                            std::cmp::Ordering::Greater => format!(
                                "{} the rune on the rail to refund {}.",
                                if compact {
                                    "Double-tap"
                                } else {
                                    "Double-click"
                                },
                                ui::fmt_pts(menu.refund as u16)
                            ),
                            std::cmp::Ordering::Less => format!(
                                "Removing this rune would reactivate others for {}.",
                                ui::fmt_pts((-menu.refund) as u16)
                            ),
                            std::cmp::Ordering::Equal => if compact {
                                "Double-tap the rune on the rail to remove it for free."
                            } else {
                                "Double-click the rune on the rail to remove it for free."
                            }
                            .to_owned(),
                        };
                        grid.spawn((
                            Node {
                                width: if menu.material {
                                    Val::Px(tile * 3. + gap * 2.)
                                } else {
                                    Val::Percent(100.)
                                },
                                height: Val::Px(if menu.material { height } else { 34. }),
                                align_items: AlignItems::Center,
                                padding: UiRect::horizontal(Val::Px(8.)),
                                ..default()
                            },
                            Text::new(text),
                            t.body_font_px(if compact { 12. } else { 15. }),
                            TextColor(t.parchment),
                        ));
                    });
            });
    });
}

pub(super) const MIXING: &str = "Damage types add up. Mix them to hit harder.";

/// The signs of the damage a spell leaves behind.
pub(super) fn signs(row: &mut ChildSpawnerCommands, t: &Theme, n: &UiNode, size: f32) {
    let Some(tip) = &n.tooltip else { return };
    for sign in crate::damage::SIGNS {
        if tip
            .chips
            .iter()
            .skip(4)
            .any(|chip| chip.starts_with(sign.name))
        {
            t.damage_icon(row, sign, size);
        }
    }
}

/// Keep the signs beside the advice, even when no stage leaves a hazard.
pub(super) fn mixing(parent: &mut ChildSpawnerCommands, t: &Theme, n: &UiNode) {
    if n.tooltip.is_none() {
        return;
    }
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.),
            flex_shrink: 0.,
            ..default()
        })
        .with_children(|row| {
            signs(row, t, n, 14.);
            row.spawn((
                Text::new(ui::model::spell_pair_hint(n).unwrap_or(MIXING)),
                t.body_font_px(11.),
                TextColor(t.brass_bright),
            ));
        });
}

/// The room for a row of this on the narrowest phone, beside two signs: 667 px with 44 px cutouts on both sides.
const PHONE_ROW_PX: f32 = 216.;

/// The rows that a text takes at [`PHONE_ROW_PX`].
fn phone_rows(text: &str) -> usize {
    text.lines()
        .map(|line| {
            let (mut rows, mut x) = (1, 0.);
            for word in line.split(' ') {
                let w = casting::name_width(word);
                if x > 0. && x + w > PHONE_ROW_PX {
                    (rows, x) = (rows + 1, 0.);
                }
                x += w + casting::name_width(" ");
            }
            rows
        })
        .sum()
}

/// Price and wait have separate controls. On a phone two rows have to do, or as many as a mix needs without the
/// second hit of a chain and the throw. A longer line loses first that second hit, then the extent, then the
/// lightning of another spell, and at last the throw. The explanation still has them. What goes on hurting always stays.
pub(super) fn damage_details(chips: &[String], compact: bool, with_extent: bool) -> String {
    let all = damage_line(chips, compact, with_extent);
    if !compact || phone_rows(&all) <= 2 {
        return all;
    }
    let mut chips = chips.to_vec();
    let parts: Vec<_> = chips[2].split(" · ").collect();
    let hits = |s: &&str| s.contains(" hits ");
    if let Some((drop, _)) = parts.iter().enumerate().filter(|(_, s)| hits(s)).nth(1) {
        let kept = parts.iter().enumerate().filter(|(i, _)| *i != drop);
        chips[2] = kept.map(|(_, s)| *s).collect::<Vec<_>>().join(" · ");
    }
    let quiet: Vec<_> = (chips.iter())
        .filter(|c| !c.starts_with("Throws "))
        .cloned()
        .collect();
    // The Workshop's summary has three rows in all.
    let most = if with_extent { 3 } else { 4 };
    let room = phone_rows(&damage_line(&quiet, compact, with_extent)).clamp(2, most);
    for extent in [with_extent, false] {
        let shorter = damage_line(&chips, compact, extent);
        if phone_rows(&shorter) <= room {
            return shorter;
        }
    }
    // It takes a second spell.
    chips.retain(|c| !c.starts_with("Lightning cast"));
    if phone_rows(&damage_line(&chips, compact, false)) > room {
        chips.retain(|c| !c.starts_with("Throws "));
    }
    damage_line(&chips, compact, false)
}

/// For a mix, put the unit on the sum and keep the occasional discharge outside the addition.
fn damage_line(chips: &[String], compact: bool, with_extent: bool) -> String {
    let Some([power, extent, hazards @ ..]) = chips.get(2..) else {
        return String::new();
    };
    let total = hazards.iter().find(|s| s.starts_with("together "));
    let mut rates = Vec::new();
    let mut hits = vec![power.clone()];
    for chip in hazards {
        if chip.starts_with("together ") {
            continue;
        }
        if let Some(rate) = chip.strip_suffix(" per second") {
            rates.push(if total.is_some() { rate } else { chip.as_str() });
        } else if let Some(damage) = chip.strip_prefix("Lightning cast through it · ") {
            hits.push(format!("Lightning {damage}"));
        } else if chip.ends_with("on ignition") || chip.starts_with("Throws ") {
            hits.push(chip.clone());
        }
    }
    // A dot keeps competing heavy mists separate. Only a real sum
    // gets plus signs. On phones and A/B put the rates on their own line.
    if !rates.is_empty() {
        let mut line = rates.join(if total.is_some() { " + " } else { " · " });
        if let Some(sum) = total {
            line.push_str(" · ");
            line.push_str(sum);
        }
        if rates.len() > 1 && (compact || !with_extent) {
            if with_extent && !extent.starts_with("Ball radius") {
                hits.push(extent.replace(" radius ", " "));
            }
            return format!("{line}\n{}", hits.join(" · "));
        }
        hits.insert(1, line);
    }
    if with_extent {
        hits.push(extent.clone());
    }
    hits.join(" · ")
}

pub(super) fn spell_details(n: &UiNode, compact: bool) -> String {
    n.tooltip
        .as_ref()
        .map_or_else(String::new, |tip| damage_details(&tip.chips, compact, true))
}

fn stage(n: &UiNode) -> Option<usize> {
    n.tooltip
        .as_ref()?
        .chips
        .iter()
        .find_map(|chip| chip.strip_prefix("Stage ")?.parse().ok())
}

pub(super) fn stage_color(t: &Theme, n: &UiNode) -> Option<Color> {
    let index = stage(n)?;
    let colors = [
        t.cyan,
        t.amber,
        Color::srgb_u8(202, 168, 255),
        t.acid,
        Color::srgb_u8(255, 146, 178),
    ];
    Some(colors[index.saturating_sub(1) % colors.len()])
}

/// A band's color carries through the connectors. The stage number also
/// remains readable on the desktop and in long-press inspection.
pub(super) fn stage_band(parent: &mut ChildSpawnerCommands, t: &Theme, n: &UiNode, compact: bool) {
    let Some(tint) = stage_color(t, n) else {
        return;
    };
    parent.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(0.),
            left: Val::Px(0.),
            right: Val::Px(0.),
            height: Val::Px(if compact { 2. } else { 3. }),
            ..default()
        },
        BackgroundColor(tint),
    ));
    if let Some(tip) = &n.tooltip
        && let Some(sign) = crate::damage::SIGNS.into_iter().find(|sign| {
            tip.chips.iter().any(|c| {
                c.starts_with(sign.name)
                    && (c.ends_with("per second") || c.ends_with("on ignition"))
            })
        })
    {
        parent
            .spawn(Node {
                position_type: PositionType::Absolute,
                right: Val::Px(if compact { 2. } else { 6. }),
                top: Val::Px(if compact { 3. } else { 20. }),
                ..default()
            })
            .with_children(|badge| t.damage_icon(badge, sign, if compact { 10. } else { 14. }));
    }
    if !compact && let Some(i) = stage(n) {
        parent.spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(6.),
                top: Val::Px(5.),
                ..default()
            },
            Text::new(format!("S{i}")),
            t.mono_font(10.),
            TextColor(tint),
        ));
    }
}

pub(super) fn stepper<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let compact = ctx.compact();
    let tint = if n.enabled { t.cyan } else { t.ash };
    let mut e = p.spawn((
        Node {
            width: if compact {
                Val::Auto
            } else if ctx.forge_split_row {
                Val::Px(126.)
            } else {
                Val::Px(135.)
            },
            flex_grow: if compact { 1. } else { 0. },
            flex_basis: if compact { Val::Px(0.) } else { Val::Auto },
            height: Val::Px(44.),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: Val::Px(1.),
            ..default()
        },
        trim(t, n, false),
        BaseBorder::all(Color::NONE),
    ));
    e.with_children(|cell| {
        cell.spawn((
            Text::new(n.label.clone()),
            t.body_font_px(12.),
            TextColor(t.brass_bright),
        ));
        let value = n.value.as_deref().unwrap_or_default();
        cell.spawn(Node {
            column_gap: Val::Px(5.),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|line| {
            let after = if let Some((a, b)) = value.split_once(" to ") {
                line.spawn((
                    Text::new(a.to_owned()),
                    t.body_font_px(12.),
                    TextColor(t.ash),
                ));
                line.spawn((
                    Node {
                        width: Val::Px(6.),
                        height: Val::Px(8.),
                        ..default()
                    },
                    ImageNode::new(t.active_arrow.clone()).with_color(tint),
                ));
                b
            } else {
                value
            };
            line.spawn((
                Text::new(after.to_owned()),
                t.body_font_px(12.),
                TextColor(tint),
            ));
        });
    });
    e
}

pub(super) fn has_idle(n: &UiNode) -> bool {
    n.tooltip
        .as_ref()
        .is_some_and(|tip| tip.chips.iter().any(|s| s == "Idle"))
}

/// A small, pixel-edged dot. The matching tooltip explains the issue in
/// words, including which rune is affected when the tab is not selected.
pub(super) fn tab_status(parent: &mut ChildSpawnerCommands, t: &Theme, n: &UiNode) {
    let ink = if n.error_text.is_some() {
        t.crimson
    } else if has_idle(n) {
        t.amber
    } else {
        return;
    };
    parent
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(2.),
                right: Val::Px(2.),
                width: Val::Px(10.),
                height: Val::Px(10.),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(t.void),
        ))
        .with_children(|dot| {
            for (w, h) in [(8., 4.), (4., 8.), (6., 6.)] {
                dot.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Px(w),
                        height: Val::Px(h),
                        ..default()
                    },
                    BackgroundColor(ink),
                ));
            }
        });
}

/// An empty override shows a placeholder until focus. Keep it out of
/// editable text, including the mobile keyboard proxy.
pub(super) fn name_text(n: &UiNode, focused: bool) -> String {
    let raw = n.value.as_deref().unwrap_or_default();
    if raw.is_empty()
        && !focused
        && let Some(tip) = &n.tooltip
    {
        return tip.title.clone();
    }
    input_text(raw, focused)
}

pub(super) const PHONE_SPELL_W: f32 = 86.;
pub(super) const PHONE_TITLE_PAD: f32 = 2.;
pub(super) const PHONE_TITLE_PX: f32 = 10.5;
pub(super) const PHONE_LINE_PX: f32 = 12.;
pub(super) fn phone_title_layout() -> TextLayout {
    TextLayout::linebreak(bevy::text::LineBreak::WordOrCharacter)
}

/// Two labelled, shrinkable inputs keep the selected spell and its book
/// visible side by side, with one 44 px tap target per field.
pub(super) fn name_field<'a>(
    parent: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let spell = id.as_str() == "input.craft.spell_name";
    let focused = ctx.focus == Some(id);
    let compact = ctx.compact();
    let edge = if focused {
        t.brass_bright
    } else {
        t.ink_border
    };
    let label = if spell {
        if compact {
            n.label.split(" · ").next().unwrap_or(&n.label)
        } else {
            &n.label
        }
    } else if compact {
        "Book"
    } else {
        &n.label
    };
    let mut field = parent.spawn((
        Node {
            width: Val::Px(if compact {
                if spell { 134. } else { 94. }
            } else {
                174.
            }),
            min_width: Val::Px(if compact {
                if spell {
                    // After the toolbar folds, let the spell wrap a little earlier on
                    // a 568 px phone with two large cutouts. Keep Book and Save in reach.
                    (ctx.usable_viewport().x - 400.).clamp(44., PHONE_SPELL_W)
                } else {
                    52.
                }
            } else {
                112.
            }),
            height: Val::Px(if compact { 44. } else { 47. }),
            flex_shrink: 1.,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FlexStart,
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(if focused { 2. } else { 1. })),
            padding: UiRect::axes(
                Val::Px(if compact { PHONE_TITLE_PAD } else { 7. }),
                Val::Px(2.),
            ),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(t.void),
        BorderColor::all(edge),
        BaseBorder::all(edge),
    ));
    field.with_children(|column| {
        column.spawn((
            Text::new(label),
            t.body_font_px(if compact { 10. } else { 11. }),
            TextLayout::no_wrap(),
            TextColor(if n.enabled { t.brass_bright } else { t.ash }),
        ));
        column
            .spawn(Node {
                width: Val::Percent(100.),
                overflow: Overflow::clip(),
                justify_content: if focused {
                    JustifyContent::FlexEnd
                } else {
                    JustifyContent::FlexStart
                },
                ..default()
            })
            .with_children(|row| {
                let shown = if spell {
                    name_text(n, focused)
                } else {
                    input_text(n.value.as_deref().unwrap_or_default(), focused)
                };
                // A chained title often loses its last emitter in a single
                // phone line. Keep up to two lines at rest. While editing, keep
                // the original single-line caret and scrolling behavior.
                let wrap = compact && !focused;
                row.spawn((
                    Text::new(shown),
                    t.body_font_px(if wrap {
                        PHONE_TITLE_PX
                    } else if compact {
                        12.
                    } else {
                        15.
                    }),
                    if wrap {
                        phone_title_layout()
                    } else {
                        TextLayout::no_wrap()
                    },
                    if wrap {
                        bevy::text::LineHeight::Px(PHONE_LINE_PX)
                    } else {
                        default()
                    },
                    Node {
                        width: if wrap { Val::Percent(100.) } else { Val::Auto },
                        flex_shrink: 0.,
                        ..default()
                    },
                    TextColor(if n.enabled { t.parchment } else { t.ash }),
                    Bind {
                        id: id.clone(),
                        part: Part::Input,
                    },
                ));
            });
    });
    field
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_keeps_the_first_hit_and_what_goes_on_hurting() {
        let chips = |power: &str, rest: &[&str]| -> Vec<String> {
            let head = ["19 pts", "Every turn", power, "Ball radius 3px"];
            head.iter().chain(rest).map(|s| (*s).to_owned()).collect()
        };
        let rain = chips("Ball hits 14 · Water hits 5", &[]);
        let acid = chips("Ball hits 14 · Acid hits 5", &["Corrode 10 per second"]);
        assert_eq!(
            damage_details(&rain, true, true),
            "Ball hits 14 · Water hits 5 · Ball radius 3px"
        );
        assert_eq!(
            damage_details(&acid, true, true),
            "Ball hits 14 · Acid hits 5 · Corrode 10 per second · Ball radius 3px"
        );
        let long = chips(
            "1st Ball hits 14 · 2nd Ball hits 14 · Blast 25",
            &["Corrode 10 per second", "Throws up to 720 px/s"],
        );
        assert!(damage_details(&long, false, true).contains("2nd Ball hits 14"));
        let phone = damage_details(&long, true, true);
        assert!(!phone.contains("2nd") && phone_rows(&phone) <= 2, "{phone}");
        for kept in [
            "1st Ball hits 14",
            "Blast 25",
            "Corrode 10",
            "Throws up to 720",
        ] {
            assert!(phone.contains(kept), "{phone}");
        }
    }

    #[test]
    fn the_line_under_a_spell_names_what_goes_on_hurting() {
        let line = |chips: &[&str]| {
            let mut n = UiNode::new(Role::Readout, "Cast");
            n.tooltip = Some(ui::Tooltip {
                title: String::new(),
                summary: String::new(),
                chips: chips.iter().map(|c| (*c).to_owned()).collect(),
                keywords: vec![],
            });
            spell_details(&n, false)
        };
        let plain = ["5 pts", "Every turn", "Peak hit 5", "Reach 110px"];
        assert_eq!(line(&plain), "Peak hit 5 · Reach 110px");
        let lava = [&plain[..], &["Burn 12 per second"]].concat();
        assert_eq!(line(&lava), "Peak hit 5 · Burn 12 per second · Reach 110px");
        let blast = [
            "9 pts",
            "Every turn",
            "Peak hit 5 · Blast 18",
            "Wave radius 29px",
            "Burn 12 per second",
        ];
        assert_eq!(
            line(&blast),
            "Peak hit 5 · Blast 18 · Burn 12 per second · Wave radius 29px"
        );
        let mixed = [
            &plain[..],
            &[
                "Corrode 10 per second",
                "Shock 8 per second",
                "Lightning cast through it · 10 per hit",
                "together 18 per second",
            ],
        ]
        .concat();
        assert_eq!(
            line(&mixed),
            "Peak hit 5 · Corrode 10 + Shock 8 · together 18 per second · Lightning 10 per hit · Reach 110px"
        );
        let mut phone: Vec<_> = mixed.iter().map(|c| (*c).to_owned()).collect();
        phone[3] = "Ball radius 3px".into();
        let expected =
            "Corrode 10 + Shock 8 · together 18 per second\nPeak hit 5 · Lightning 10 per hit";
        assert_eq!(damage_details(&phone, true, true), expected);
        assert_eq!(damage_details(&phone, true, false), expected);
        let mists = [&plain[..], &["Corrode 8 per second", "Shock 8 per second"]].concat();
        let separate = "Corrode 8 per second · Shock 8 per second";
        assert_eq!(
            line(&mists),
            format!("Peak hit 5 · {separate} · Reach 110px")
        );
        let mists: Vec<_> = mists.into_iter().map(str::to_owned).collect();
        assert_eq!(
            damage_details(&mists, true, true),
            format!("{separate}\nPeak hit 5 · Reach 110px")
        );
        assert_eq!(
            damage_details(&mists, true, false),
            format!("{separate}\nPeak hit 5")
        );
        assert_eq!(line(&["5 pts"]), "");
    }
}
