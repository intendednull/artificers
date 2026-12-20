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
            min_width: Val::Px(76.),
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
            Text::new(compact_rune_name(&n.label, 14)),
            TextLayout::justify(Justify::Center),
            t.body_font_px(12.),
            TextColor(if apex(n) { t.brass_bright } else { t.parchment }),
        ));
        if let Some(label) = n.value.as_deref().filter(|s| !s.is_empty()) {
            b.spawn((
                Text::new(truncate_chars(label, 16)),
                t.body_font_px(10.5),
                TextColor(if label == "Idle" { t.amber } else { colour }),
            ));
        }
    });
    slot
}

pub(super) fn bridge(row: &mut ChildSpawnerCommands, t: &Theme, tint: Color, lit: bool) {
    let line = if lit { tint } else { t.brass.with_alpha(0.48) };
    row.spawn(Node {
        width: Val::Px(12.),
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

pub(super) fn small_book(p: &mut ChildSpawnerCommands, t: &Theme, id: &str, n: &UiNode) {
    let tint = match n.label.as_str() {
        "Ignis" => Color::srgb_u8(253, 143, 96),
        "Volta" => t.cyan,
        "Vial" => Color::srgb_u8(201, 151, 253),
        "Geoclast" => t.brass_bright,
        "Zephyr" => Color::srgb_u8(126, 224, 210),
        _ if id.starts_with("tab.craft.custom.") => Color::srgb_u8(140, 193, 219),
        _ => t.ash,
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

pub(super) fn rail_hint(row: &mut ChildSpawnerCommands, t: &Theme, count: usize) {
    let text = if count == 1 {
        "Start with an emitter"
    } else {
        "Tap to add. Drag to reorder."
    };
    row.spawn((
        Text::new(text),
        t.body_font_px(12.),
        TextColor(t.ash),
        Node {
            align_self: AlignSelf::Center,
            flex_grow: 1.,
            flex_basis: Val::Px(0.),
            margin: UiRect::left(Val::Px(10.)),
            ..default()
        },
    ));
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
