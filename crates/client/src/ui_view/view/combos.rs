//! Two playable recipes side by side with the existing practice cavern.
//! A whole row is a single tap target. The glyphs come from the same
//! ingredient list as the actual cast.
use super::*;
use ui::ids::*;

/// The title takes two lines where it is tight: "Rune pairs" or "Shared spell".
const TITLE_PX: f32 = 54.;
const COMPACT_GAP: f32 = 5.;
const COMPACT_PAD: f32 = 8.;

/// What a phone's top row has room for beside the button that takes a spell over. The number of friends online
/// goes first and then the title. "Use B in Spell 7" always fits.
pub(in crate::ui_view) struct TopRow {
    title: bool,
    party_value: bool,
    /// For that button.
    room: f32,
}

impl TopRow {
    pub(in crate::ui_view) fn plan(snap: &UiSnapshot, usable_width: f32) -> Self {
        let others = [
            BTN_COMBO_BACK,
            BTN_COMBO_MINE,
            BTN_SHARE_SPELL,
            BTN_PARTY_OPEN,
        ];
        let others = others.iter().filter_map(|id| snap.nodes.get(&id.id()));
        let mut taken: f32 = others.map(|n| button_width(&n.label) + COMPACT_GAP).sum();
        if usable_width >= 480. && snap.nodes.contains_key(&BTN_FEEDBACK_OPEN.id()) {
            taken += casting::name_width("Feedback") * 12. / 11. + 17. + COMPACT_GAP;
        }
        // The space that pushes the buttons to the right has a gap too.
        let free = usable_width - 2. * COMPACT_PAD - taken - COMPACT_GAP;
        let value = (snap.nodes.get(&BTN_PARTY_OPEN.id()))
            .and_then(|n| n.value.as_deref())
            .map_or(0., |v| casting::name_width(v) + 5.);
        let title = TITLE_PX + 2. * COMPACT_GAP;
        let least = button_width("Use B in Spell 7").max(button_width("Keep editing B"));
        let (party_value, with_title) = (free - title - value >= least, free - title >= least);
        let used = if party_value { value } else { 0. } + if with_title { title } else { 0. };
        Self {
            title: with_title,
            party_value,
            room: free - used,
        }
    }

    pub(in crate::ui_view) fn fits(&self, label: &str) -> bool {
        button_width(label) <= self.room
    }
}

/// A button of a phone with 13 px text, its padding and the border of a selected one.
fn button_width(label: &str) -> f32 {
    (casting::name_width(label) * 13. / 11. + 20.).max(44.)
}

pub(super) fn render(
    root: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    pair: &ui::model::Combo,
    layer: Option<Layer>,
) {
    let t = ctx.theme;
    let size = ctx.usable_viewport();
    let swap = snap.nodes.get(&SELECT_COMBO_RUNE.id());
    let compact = ctx.compact() || size.y < 580.0;
    let gap = if compact { COMPACT_GAP } else { 14.0 };
    let pad = if compact { COMPACT_PAD } else { 22.0 };
    let top = ctx.compact().then(|| TopRow::plan(snap, size.x));
    let cap = (size.y - 2. * pad).min(770.);
    let width = (size.x - 2. * pad).min(1360.);
    // On low phones the rule sits over the cavern. Both rows can then show
    // their price and wait even when the example or its damage takes two lines.
    let low = compact && size.y < 390.;
    let overhead = if low {
        177.
    } else if compact {
        90.
    } else {
        146.
    };
    let cavern =
        ((cap - overhead) * 4. / 3.).clamp(if low { 142. } else { 155. }, width.max(376.) * 0.46);
    let rule = |pane: &mut ChildSpawnerCommands| {
        let mut desc = pane.spawn((
            Text::new(pair.rule.clone()),
            t.body_font_px(if low {
                11.
            } else if compact {
                12.5
            } else {
                17.
            }),
            TextColor(if swap.is_some() {
                if snap.nodes[&BTN_COMBO_USE.id()].enabled {
                    t.brass_bright
                } else {
                    t.amber
                }
            } else {
                t.ash
            }),
            TextLayout::justify(Justify::Center),
            Node {
                align_self: AlignSelf::Center,
                flex_shrink: 0.,
                max_width: Val::Percent(100.),
                ..default()
            },
        ));
        if let Some(layer) = layer {
            desc.insert((QaTag(READOUT_COMBO_RULE.id()), layer));
        }
    };
    let draw = |row: &mut ChildSpawnerCommands, key: FixedId| {
        if let Some(n) = snap.nodes.get(&key.id()) {
            widget(row, ctx, &key.id(), n, layer);
        }
    };

    root.spawn(Node {
        width: Val::Percent(100.),
        height: Val::Percent(100.),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    })
    .with_children(|center| {
        center
            .spawn(Node {
                width: Val::Px(width),
                height: Val::Px(cap),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(gap),
                ..default()
            })
            .with_children(|page| {
                page.spawn(Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(gap),
                    flex_shrink: 0.0,
                    ..default()
                })
                .with_children(|header| {
                    draw(header, BTN_COMBO_BACK);
                    if let Some(rune)=swap {
                        picker(header,ctx,SELECT_COMBO_RUNE,rune,compact,layer);
                    } else if top.as_ref().is_none_or(|r| r.title) {
                        header.spawn((
                            Text::new(if pair.shared {
                                "Shared spell"
                            } else {
                                "Rune pairs"
                            }),
                            t.header_font_px(if compact { 20. } else { 34. }),
                            TextColor(t.brass_bright),
                            Node {
                                margin: UiRect::left(Val::Px(gap)),
                                ..default()
                            },
                        ));
                    }
                    if swap.is_none(){
                        header.spawn(Node {
                            flex_grow: 1.,
                            ..default()
                        });
                    }
                    // Keep Feedback in the row. A centered overlay covers
                    // the My spell control on short landscape screens.
                    if size.x >= 480. {
                        hideout::inline_feedback_pill(header, ctx, snap, layer);
                    }
                    draw(header, BTN_COMBO_MINE);
                    draw(header, BTN_SHARE_SPELL);
                    let party = snap.nodes.get(&BTN_PARTY_OPEN.id());
                    let crowded = top.as_ref().is_some_and(|r| !r.party_value || swap.is_some());
                    if let Some(n) = party.filter(|_| crowded) {
                        let mut n = n.clone();
                        n.value = None;
                        widget(header, ctx, &BTN_PARTY_OPEN.id(), &n, layer);
                    } else {
                        draw(header, BTN_PARTY_OPEN);
                    }
                    draw(header, BTN_COMBO_USE);
                });
                page.spawn(Node {
                    flex_grow: 1.0,
                    flex_basis: Val::Px(0.),
                    min_height: Val::Px(0.),
                    column_gap: Val::Px(if compact { 10. } else { 26. }),
                    align_items: AlignItems::Stretch,
                    ..default()
                })
                .with_children(|panes| {
                    panes
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.,
                            flex_basis: Val::Px(0.),
                            min_width: Val::Px(0.),
                            row_gap: Val::Px(gap),
                            ..default()
                        })
                        .with_children(|left| {
                            left.spawn(Node {
                                justify_content: JustifyContent::SpaceBetween,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(gap),
                                flex_shrink: 0.,
                                ..default()
                            })
                            .with_children(|top| {
                                draw(top, BTN_COMBO_PREV);
                                if let Some(n) = snap.nodes.get(&SELECT_COMBO_LESSON.id()) {
                                    picker(top, ctx, SELECT_COMBO_LESSON, n, compact, layer);
                                } else {
                                    top.spawn((
                                        Text::new(pair.title.clone()),
                                        t.body_font_px(if compact { 15. } else { 24. }),
                                        TextColor(t.parchment),
                                    ));
                                }
                                draw(top, BTN_COMBO_NEXT);
                            });
                            if !low {
                                rule(left);
                            }
                            for (i, key) in [BTN_COMBO_A, BTN_COMBO_B].into_iter().enumerate() {
                                choice(
                                    left,
                                    ctx,
                                    (&key.id(), &snap.nodes[&key.id()]),
                                    &pair.recipes[i],
                                    compact,
                                    // Two 44px toolbars, three gaps, and a 10px gutter.
                                    low.then(|| {
                                        Vec2::new(width - cavern - 10., (cap - 88. - 3. * gap) / 2.)
                                    }),
                                    layer,
                                );
                            }
                        });
                    panes
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            width: Val::Px(cavern),
                            flex_shrink: 0.,
                            row_gap: Val::Px(gap),
                            ..default()
                        })
                        .with_children(|right| {
                            if low {
                                rule(right);
                            }
                            let id = CANVAS_CRAFT_TESTBOX.id();
                            spawn_forge_compact_testbox(
                                right,
                                ctx,
                                &id,
                                &snap.nodes[&id],
                                layer,
                                cavern,
                            );
                            right
                                .spawn((
                                    Node {
                                        max_width: Val::Percent(100.),
                                        flex_shrink: 0.,
                                        padding: UiRect::axes(
                                            Val::Px(if low { 4. } else { 12. }),
                                            Val::Px(if compact { 2. } else { 5. }),
                                        ),
                                        ..default()
                                    },
                                    t.metal.plate(Finish::Inset),
                                ))
                                .with_children(|help| {
                                    let why = snap.nodes.get(&ERR_CRAFT_BUDGET.id())
                                        .and_then(|n| n.error_text.as_deref());
                                    let mut hint = help.spawn((
                                        Text::new(if let Some(msg) = why {
                                            msg
                                        } else if ctx.compact() {
                                            "Tap a row to fire · aim inside the cavern"
                                        } else if swap.is_some() {
                                            "A or B to fire · Arrow keys to swap · K to keep B · Esc to put back"
                                        } else {
                                            "Click either row to fire · aim inside the cavern"
                                        }),
                                        t.body_font_px(if compact { 11.5 } else { 15. }),
                                        TextColor(if why.is_some() { t.amber } else { t.cyan }),
                                        TextLayout::justify(Justify::Center),
                                    ));
                                    if why.is_some() && let Some(layer) = layer {
                                        hint.insert((QaTag(ERR_CRAFT_BUDGET.id()), layer));
                                    }
                                    if layer.is_some() {
                                        caption_notices(help, t, snap);
                                    }
                                });
                        });
                });
            });
    });
}

fn choice(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    (id, n): (&QaId, &UiNode),
    recipe: &[ui::model::Ingredient],
    compact: bool,
    low_card: Option<Vec2>,
    layer: Option<Layer>,
) {
    let t = ctx.theme;
    let gap = if compact { 4. } else { 10. };
    let edge = Color::NONE;
    let damage = n
        .tooltip
        .as_ref()
        .map(|tip| craft::damage_details(&tip.chips, compact, false))
        .unwrap_or_default();
    let price = n.value.as_deref().unwrap_or("");
    let label_px = if low_card.is_some() {
        11.
    } else if compact {
        13.
    } else {
        20.
    };
    let tile = if let Some(card) = low_card {
        // Reserve the text first, including a wrapped damage line beside its signs.
        // When even a small picture would displace the price, keep the named chain.
        let width = card.x - 28. - 4. - 3. * gap;
        let lines = |s: &str, w: f32| s.lines().map(|l| text_lines(l, 11., w)).sum::<f32>();
        let count = recipe.len().max(1) as f32;
        let per_rune = (width - (count - 1.) * 5.) / count;
        let names = recipe
            .iter()
            .map(|r| lines(&r.label, per_rune - 1.))
            .fold(1., f32::max);
        let rows =
            names + lines(&n.label, width) + lines(&damage, width - 32.) + lines(price, width);
        let room = card.y - 10. - 13.5 * rows;
        if room >= 18. {
            room.min(32.).floor()
        } else {
            0.
        }
    } else if compact {
        32.
    } else {
        48.
    };
    let icon = if compact {
        (tile - 6.).min(22.)
    } else {
        tile - 4.
    };
    let mut frame = row.spawn((
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Stretch,
            flex_grow: 1.,
            flex_basis: Val::Px(0.),
            min_height: Val::Px(if compact { 80. } else { 150. }),
            border: UiRect::all(Val::Px(2.)),
            ..default()
        },
        t.metal.plate(if n.selected {
            Finish::Apex
        } else {
            Finish::Panel
        }),
        BorderColor::all(edge),
        BaseBorder::all(edge),
    ));
    if let Some(layer) = layer {
        frame.insert((QaTag(id.clone()), layer, Hit::Node(id.clone())));
    }
    frame.with_children(|card| {
        card.spawn((
            Node {
                width: Val::Px(if compact { 28. } else { 52. }),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(gap),
                flex_shrink: 0.,
                ..default()
            },
            t.metal.plate(if n.selected {
                Finish::Action
            } else {
                Finish::Inset
            }),
        ))
        .with_children(|bar| {
            bar.spawn((
                Text::new(if id == &BTN_COMBO_A.id() { "A" } else { "B" }),
                t.body_font_px(if compact { 18. } else { 29. }),
                TextColor(if n.selected { t.void } else { t.ash }),
            ));
            bar.spawn((
                ImageNode::new(t.active_arrow.clone()).with_color(if n.selected {
                    t.void
                } else {
                    t.ash
                }),
                Node {
                    width: Val::Px(10.),
                    height: Val::Px(14.),
                    ..default()
                },
            ));
        });
        card.spawn(Node {
            flex_grow: 1.,
            flex_basis: Val::Px(0.),
            min_width: Val::Px(0.),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::SpaceEvenly,
            padding: UiRect::horizontal(Val::Px(gap * 1.5)),
            ..default()
        })
        .with_children(|body| {
            body.spawn(Node {
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                width: Val::Percent(100.),
                ..default()
            })
            .with_children(|chain| {
                // Keep a long recipe within its comparison card. The full
                // cast stays in the tooltip and the editable rail.
                if recipe.len() > 5 {
                    chain.spawn((
                        Text::new(format!("{} runes", recipe.len())),
                        t.body_font_px(if compact { 11. } else { 15. }),
                        TextColor(t.brass_bright),
                    ));
                    return;
                }
                for (i, r) in recipe.iter().enumerate() {
                    if i > 0 {
                        chain.spawn((
                            ImageNode::new(t.active_arrow.clone()).with_color(t.ash),
                            Node {
                                width: Val::Px(5.),
                                height: Val::Px(7.),
                                flex_shrink: 0.,
                                ..default()
                            },
                        ));
                    }
                    chain
                        .spawn(Node {
                            flex_grow: 1.,
                            flex_basis: Val::Px(0.),
                            min_width: Val::Px(0.),
                            max_width: Val::Px(if compact { 100. } else { 150. }),
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            row_gap: Val::Px(if compact { 2. } else { 5. }),
                            ..default()
                        })
                        .with_children(|part| {
                            if tile > 0. {
                                part.spawn((
                                    Node {
                                        width: Val::Px(if compact { tile } else { tile + 16. }),
                                        height: Val::Px(if compact { tile } else { tile + 16. }),
                                        align_items: AlignItems::Center,
                                        justify_content: JustifyContent::Center,
                                        ..default()
                                    },
                                    ImageNode::new(t.metal.socket.clone()),
                                ))
                                .with_children(|ring| {
                                    ring.spawn((
                                        ImageNode::new(t.rune_icon(&r.id, r.material.as_deref()))
                                            .with_color(Color::WHITE.with_alpha(if r.idle {
                                                0.52
                                            } else {
                                                1.0
                                            })),
                                        Node {
                                            width: Val::Px(icon),
                                            height: Val::Px(icon),
                                            ..default()
                                        },
                                    ));
                                });
                            }
                            part.spawn((
                                Text::new(if r.idle {
                                    "Idle".to_owned()
                                } else {
                                    r.label.clone()
                                }),
                                t.body_font_px(if compact && recipe.len() >= 5 {
                                    10.
                                } else if compact {
                                    11.
                                } else {
                                    15.
                                }),
                                TextColor(if r.idle { t.amber } else { t.parchment }),
                                TextLayout::justify(Justify::Center),
                            ));
                        });
                }
            });
            body.spawn((
                Text::new(n.label.clone()),
                t.body_font_px(label_px),
                TextLayout::justify(Justify::Center),
                TextColor(if n.selected {
                    t.brass_bright
                } else {
                    t.parchment
                }),
            ));
            if !damage.is_empty() {
                body.spawn(Node {
                    width: Val::Percent(100.),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    column_gap: Val::Px(3.),
                    ..default()
                })
                .with_children(|line| {
                    craft::signs(line, t, n, if compact { 13. } else { 14. });
                    line.spawn((
                        Text::new(damage),
                        TextLayout::justify(Justify::Center),
                        t.body_font_px(if compact { 11. } else { 15. }),
                        TextColor(t.cyan),
                    ));
                });
            }
            body.spawn((
                Text::new(price),
                t.body_font_px(if compact { 11. } else { 14. }),
                TextLayout::justify(Justify::Center),
                TextColor(t.ash),
            ));
        });
    });
}

fn picker(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    key: FixedId,
    n: &UiNode,
    compact: bool,
    layer: Option<Layer>,
) {
    let t = ctx.theme;
    let id = key.id();
    let edge = if ctx.focus == Some(&id) {
        t.cyan
    } else {
        t.brass
    };
    let mut button = row.spawn((
        Node {
            height: Val::Px(if compact { 44. } else { 48. }),
            flex_grow: 1.,
            flex_basis: Val::Px(0.),
            min_width: Val::Px(44.),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            padding: UiRect::horizontal(Val::Px(5.)),
            column_gap: Val::Px(if compact { 4. } else { 12. }),
            border: UiRect::all(Val::Px(1.)),
            ..default()
        },
        t.metal.plate(Finish::Inset),
        BorderColor::all(edge),
        BaseBorder::all(edge),
    ));
    if let Some(layer) = layer {
        button.insert((QaTag(id.clone()), layer, Hit::Node(id)));
    }
    button.with_children(|title| {
        title.spawn((
            Text::new(n.label.clone()),
            t.body_font_px(if compact { 10. } else { 14. }),
            TextColor(t.brass_bright),
            TextLayout::no_wrap(),
        ));
        title.spawn((
            Text::new(n.value.clone().unwrap_or_default()),
            t.body_font_px(if compact { 13. } else { 20. }),
            TextColor(t.parchment),
            TextLayout::justify(Justify::Center),
        ));
        title.spawn((
            ImageNode::new(t.active_arrow.clone()).with_color(t.cyan),
            UiTransform::from_rotation(Rot2::degrees(90.)),
            Node {
                width: Val::Px(9.),
                height: Val::Px(12.),
                flex_shrink: 0.,
                ..default()
            },
        ));
    });
}

/// Keep each lesson reachable in a single grid on short landscape screens.
/// At larger text scales, use the same scrolling controls as other menus.
pub(super) fn lesson_grid(
    root: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    selected: &UiNode,
) {
    let t = ctx.theme;
    let entries = (ctx.options)(id);
    let room = ctx.usable_viewport();
    let compact = ctx.compact() || room.y < 580.;
    let gap = if compact { 3. } else { 7. };
    let h = if compact { 44. } else { 48. };
    let rows = (((room.y - 24.) + gap) / (h + gap)).floor().max(1.) as usize;
    let cols = entries
        .len()
        .div_ceil(rows)
        .clamp(3, 5)
        .min(entries.len())
        .max(1);
    let width = (room.x - 24.).min(cols as f32 * if compact { 159. } else { 240. });
    let tile = ((width - 12. - (cols - 1) as f32 * gap) / cols as f32).floor();
    root.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.),
            height: Val::Percent(100.),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(t.void.with_alpha(0.7)),
        Hit::Blocker,
        LAYER_DROPDOWN,
        ZIndex(100),
    ))
    .with_children(|cover| {
        cover
            .spawn((
                Node {
                    width: Val::Px(width),
                    max_height: Val::Px((room.y - 10.).max(h)),
                    flex_wrap: FlexWrap::Wrap,
                    align_content: AlignContent::FlexStart,
                    row_gap: Val::Px(gap),
                    column_gap: Val::Px(gap),
                    padding: UiRect::all(Val::Px(5.)),
                    border: UiRect::all(Val::Px(1.)),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                BackgroundColor(t.slate_panel),
                BorderColor::all(t.brass),
                ScrollClip("dropdown"),
                ctx.scroll_pos("dropdown"),
                LAYER_DROPDOWN,
            ))
            .with_children(|grid| {
                for (i, (name, _)) in entries.into_iter().enumerate() {
                    let on = selected.value.as_deref() == Some(name.as_str());
                    let edge = if on { t.cyan } else { t.ink_border };
                    grid.spawn((
                        Node {
                            width: Val::Px(tile),
                            height: Val::Px(h),
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(if compact { 5. } else { 10. }),
                            flex_shrink: 0.,
                            padding: UiRect::horizontal(Val::Px(if compact { 5. } else { 10. })),
                            border: UiRect::all(Val::Px(1.)),
                            ..default()
                        },
                        BackgroundColor(if on {
                            t.slate_panel.mix(&t.cyan, 0.15)
                        } else {
                            t.void.with_alpha(0.8)
                        }),
                        BorderColor::all(edge),
                        BaseBorder::all(edge),
                        Hit::Option {
                            select: id.clone(),
                            option: name.clone(),
                        },
                        LAYER_DROPDOWN,
                    ))
                    .with_children(|cell| {
                        cell.spawn((
                            Text::new(format!("{:02}", i + 1)),
                            t.body_font_px(if compact { 11. } else { 14. }),
                            TextColor(t.brass_bright),
                            TextLayout::no_wrap(),
                        ));
                        cell.spawn((
                            Text::new(name),
                            t.body_font_px(if compact { 12. } else { 17. }),
                            TextColor(if on { t.cyan } else { t.parchment }),
                        ));
                    });
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_view::{core, layout_check::phone};

    #[test]
    fn swap_controls_and_budget_fit_beside_the_live_preview() {
        for (w, h, side, bottom) in [
            (568., 320., 0., 0.),
            (640., 360., 59., 16.),
            (667., 375., 0., 0.),
            (844., 390., 0., 0.),
            (1280., 720., 0., 0.),
        ] {
            let safe = SafeAreaInsets {
                left: side,
                right: side,
                bottom,
                top: 0.,
            };
            let mut core = core::Core::with_mode(crate::play::Mode::Real);
            core.layout_override = Some(if w < 1000. {
                LayoutMode::CompactTouch
            } else {
                LayoutMode::Desktop
            });
            core.manual_clock = true;
            core.safe_area = safe;
            core.act(ui::UiAction::Click(STATION_HUB_CRAFTING.id()));
            core::with(|c| *c = core);
            let mut app = phone(Vec2::new(w, h), safe);
            let check = |app: &mut App, ids: &[FixedId]| {
                for _ in 0..3 {
                    app.update();
                }
                core::with(|c| {
                    let mut occupied = Vec::new();
                    for id in ids {
                        let r = c.bounds[&id.id()];
                        let rect = Rect::new(
                            r.x as f32,
                            r.y as f32,
                            (r.x + r.w) as f32,
                            (r.y + r.h) as f32,
                        );
                        assert!(
                            rect.min.x >= side - 1.
                                && rect.min.y >= -1.
                                && rect.max.x <= w - side + 1.
                                && rect.max.y <= h - bottom + 1.,
                            "{w} {id:?} {rect:?}"
                        );
                        if w < 1000. && *id != READOUT_COMBO_RULE {
                            assert!(r.w >= 44 && r.h >= 44, "{w} {id:?} {r:?}");
                        }
                        for (other, that) in &occupied {
                            assert!(
                                rect.inflate(-1.).intersect(*that).is_empty(),
                                "{w} {id:?} {rect:?} over {other:?} {that:?}"
                            );
                        }
                        occupied.push((*id, rect));
                    }
                });
            };
            check(&mut app, &[BTN_CRAFT_TRY_SWAP, BTN_CRAFT_PAINT_ITEM]);
            let controls = [
                BTN_COMBO_BACK,
                BTN_COMBO_USE,
                SELECT_COMBO_RUNE,
                SELECT_COMBO_LESSON,
                BTN_COMBO_A,
                BTN_COMBO_B,
                BTN_COMBO_PREV,
                BTN_COMBO_NEXT,
                CANVAS_CRAFT_TESTBOX,
                READOUT_COMBO_RULE,
            ];
            core::with(|c| c.act(ui::UiAction::Key("KeyS".into())));
            check(&mut app, &controls);
            core::with(|c| {
                c.act(ui::UiAction::Select {
                    id: SELECT_COMBO_LESSON.id(),
                    option: "Explode".into(),
                })
            });
            check(&mut app, &controls);
            core::with(|c| {
                let snap = c.snapshot();
                assert!(!snap.nodes[&BTN_COMBO_USE.id()].enabled);
                assert!(
                    snap.nodes[&READOUT_COMBO_RULE.id()]
                        .value
                        .as_deref()
                        .unwrap()
                        .contains("Over by")
                );
            });
        }
    }
}
