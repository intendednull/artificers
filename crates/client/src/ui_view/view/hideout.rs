//! Station labels are real UI targets placed over the walkable scene.
//! The dock and the Escape panel have no dependency on the world pass.
use super::*;
use crate::hub::{self, STATIONS};
use ui::ids::*;

fn plate(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    key: FixedId,
    layer: Option<Layer>,
    label: &str,
) {
    let id = key.id();
    let Some(n) = snap.nodes.get(&id) else { return };
    let t = ctx.theme;
    let main = key == BTN_TITLE_QUICK_DUEL || (key == BTN_WELCOME_ENTER && n.enabled);
    let compact = ctx.compact();
    let stroke = if main {
        t.brass_bright
    } else if n.selected {
        t.cyan
    } else {
        t.brass.mix(&t.ink_border, 0.54)
    };
    let fill = if main {
        t.brass_bright
    } else {
        t.slate_bg.with_alpha(0.96)
    };
    let mut tile = parent.spawn((
        Node {
            min_width: Val::Px(44.),
            flex_grow: if main { 1.35 } else { 1. },
            flex_basis: Val::Px(0.),
            height: Val::Px(if compact { 44. } else { 49. }),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(Val::Px(if main { 2. } else { 1. })),
            column_gap: Val::Px(6.),
            ..default()
        },
        BorderColor::all(stroke),
        BaseBorder::all(stroke),
        BackgroundColor(fill),
    ));
    if let Some(layer) = layer {
        tile.insert((
            QaTag(id.clone()),
            layer,
            if n.enabled {
                Hit::Node(id)
            } else {
                Hit::Blocker
            },
        ));
    }
    tile.with_children(|b| {
        if main {
            b.spawn((
                ImageNode::new(t.active_arrow.clone()).with_color(t.void),
                Node {
                    width: Val::Px(10.),
                    height: Val::Px(14.),
                    ..default()
                },
            ));
        }
        let size = match (compact, main) {
            (true, true) => 15.,
            (true, false) => 13.,
            (false, true) => 21.,
            _ => 16.,
        };
        b.spawn((
            Text::new(label),
            TextLayout::no_wrap(),
            t.body_font_px(size),
            TextColor(if !n.enabled {
                t.ash
            } else if main {
                t.void
            } else if n.selected {
                t.cyan
            } else {
                t.parchment
            }),
        ));
    });
}

fn panel(width: f32, y: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        top: Val::Px(y),
        width: Val::Px(width),
        flex_direction: FlexDirection::Row,
        column_gap: Val::Px(5.),
        align_items: AlignItems::Center,
        ..default()
    }
}

fn stations(
    stage: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let dims = ctx.viewport / ctx.scale;
    let usable = if compact { ctx.usable_viewport() } else { dims };
    let offset = if compact {
        Vec2::new(ctx.safe_area.left, ctx.safe_area.top)
    } else {
        Vec2::ZERO
    };
    let ppc = hub::fit(dims);
    let width = (ppc * 70.).clamp(56., if compact { 122. } else { 177. });
    let foot =
        (dims.y * 0.5 + 92. * ppc - offset.y).min(usable.y - if compact { 52. } else { 79. });
    for station in STATIONS {
        let id = station.qa.id();
        let title = &snap.nodes[&id].label;
        let active = ctx.hub.nearest == Some(station.id);
        let highlight = match station.id {
            "customize" => Color::srgb_u8(224, 182, 255),
            "crafting" => Color::srgb_u8(255, 183, 105),
            "worlds" => t.brass_bright,
            _ => t.cyan,
        };
        let x = dims.x * 0.5 + (station.x as f32 - hub::WIDTH * 0.5) * ppc - offset.x;
        let tall = (station.art_height as f32 * ppc + if compact { 28. } else { 42. }).max(56.);
        let pos = (x - width * 0.5).clamp(0., (usable.x - width).max(0.));
        let mut target = stage.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(pos),
                top: Val::Px((foot - tall).max(0.)),
                height: Val::Px(tall),
                width: Val::Px(width),
                align_items: AlignItems::Center,
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BorderColor::all(Color::NONE),
            BaseBorder::all(Color::NONE),
        ));
        if let Some(layer) = live {
            target.insert((QaTag(id.clone()), layer, Hit::Node(id)));
        }
        target.with_children(|a| {
            a.spawn((
                Node {
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::axes(
                        Val::Px(if compact { 4. } else { 8. }),
                        Val::Px(if compact { 3. } else { 6. }),
                    ),
                    column_gap: Val::Px(6.),
                    border: UiRect::bottom(Val::Px(2.)),
                    ..default()
                },
                BackgroundColor(if active {
                    t.void.mix(&highlight, 0.17)
                } else {
                    t.void.with_alpha(0.87)
                }),
                BorderColor::all(highlight.with_alpha(if active { 1. } else { 0.62 })),
            ))
            .with_children(|label| {
                if active && !compact {
                    label.spawn((
                        Text::new("E"),
                        t.mono_font(14.),
                        TextColor(t.void),
                        BackgroundColor(highlight),
                        Node {
                            padding: UiRect::axes(Val::Px(5.), Val::Px(1.)),
                            ..default()
                        },
                    ));
                }
                let text = if compact {
                    match station.id {
                        "customize" => "Mirror",
                        "crafting" => "Anvil",
                        "worlds" => "Worlds",
                        _ => "Simulator",
                    }
                } else {
                    title.as_str()
                };
                label.spawn((
                    Text::new(text),
                    TextLayout::no_wrap(),
                    t.body_font_px(if compact { 12.5 } else { 16. }),
                    TextColor(if active { highlight } else { t.parchment }),
                ));
            });
        });
    }
}

fn party(
    stage: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
    width: f32,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    // Keep invite text out of translucent dialog backdrops.
    if live.is_none() {
        return;
    }
    let badge = BADGE_PARTY_CODE.id();
    let Some(code) = snap.nodes.get(&badge) else {
        return;
    };
    let follow = snap.nodes.contains_key(&PANEL_PARTY_FOLLOW.id());
    let w = if compact { 263. } else { 350. };
    let y = if compact { 55. } else { 78. };
    stage
        .spawn((
            Node {
                right: Val::Px(if compact { 6. } else { 26. }),
                height: Val::Px(if compact { 48. } else { 54. }),
                padding: UiRect::horizontal(Val::Px(5.)),
                ..panel(w, y)
            },
            BackgroundColor(t.void.with_alpha(0.93)),
        ))
        .with_children(|p| {
            let mut code_node = p.spawn((
                Text::new(code.value.as_deref().unwrap_or("")),
                TextColor(t.brass_bright),
                t.mono_font(if compact { 11. } else { 14. }),
                TextLayout::no_wrap(),
            ));
            if let Some(layer) = live {
                code_node.insert((QaTag(badge), layer));
            }
            if let Some(state) = ctx.party.state {
                let mut roster = p.spawn(Node {
                    height: Val::Px(18.),
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(2.),
                    ..default()
                });
                if let Some(layer) = live {
                    roster.insert((QaTag(LIST_PARTY_MEMBERS.id()), layer));
                }
                roster.with_children(|chips| {
                    for (i, member) in state.members.iter().enumerate() {
                        let color = t.player_color(i);
                        chips.spawn((
                            Node {
                                width: Val::Px(if compact { 4. } else { 7. }),
                                height: Val::Px(if member.online { 16. } else { 6. }),
                                ..default()
                            },
                            BackgroundColor(color),
                        ));
                    }
                });
            }
            plate(p, ctx, snap, BTN_PARTY_COPY_LINK, live, "Copy invite");
        });
    let status = if ctx.hub.connection == crate::workshop::State::Seated
        && let Some(party) = ctx.party.state
    {
        let elsewhere = |where_to| {
            party
                .members
                .iter()
                .filter(|m| m.online && m.presence == where_to)
                .count()
        };
        let practice = elsewhere(proto::Presence::InPractice);
        let playing = elsewhere(proto::Presence::InMatch);
        match (practice, playing) {
            (0, 0) => "In the Lab".to_owned(),
            (0, n) => format!("{n} in a match"),
            (n, 0) => format!("{n} in Practice"),
            (a, b) => format!("{a} in Practice · {b} in a match"),
        }
    } else {
        ctx.hub.connection.label().to_owned()
    };
    if !status.is_empty() {
        stage.spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(if compact { 10. } else { 31. }),
                top: Val::Px(y + if compact { 49. } else { 58. }),
                padding: UiRect::axes(Val::Px(6.), Val::Px(2.)),
                ..default()
            },
            Text::new(status),
            t.body_font_px(if compact { 11. } else { 14. }),
            TextColor(t.cyan),
            BackgroundColor(t.void.with_alpha(0.84)),
        ));
    }
    if follow {
        let list: Vec<_> = snap
            .nodes
            .iter()
            .filter(|(id, _)| {
                matches!(
                    id.as_str(),
                    "panel.party.follow" | "btn.party.follow_now" | "btn.party.follow_cancel"
                )
            })
            .map(|(id, n)| (layout::place_modal(id), id, n))
            .collect();
        let room = (width - w - if compact { 22. } else { 62. }).min(600.);
        stage
            .spawn(Node {
                left: Val::Px(if compact { 6. } else { 26. }),
                ..panel(room, y)
            })
            .with_children(|row| super::super::party::spawn_party_follow(row, ctx, &list, live));
    }
}

pub(super) fn home(
    stage: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let area = if compact {
        ctx.usable_viewport()
    } else {
        ctx.viewport / ctx.scale
    };
    let margin = if compact { 6. } else { 26. };
    stations(stage, ctx, snap, live);
    let title_w = if compact { 182. } else { 310. };
    let follow = snap.nodes.contains_key(&PANEL_PARTY_FOLLOW.id());
    if !ctx.hub.moved && !follow {
        stage.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(margin + 4.),
                top: Val::Px(if compact { 0. } else { 8. }),
                ..default()
            },
            Text::new("Artificers"),
            t.header_font_px(if compact { 40. } else { 76. }),
            TextColor(t.brass_bright),
            TextShadow {
                offset: Vec2::new(2., 3.),
                color: t.void,
            },
        ));
    }
    let badge = BADGE_TITLE_PROFILE_PREVIEW.id();
    if let Some(n) = snap.nodes.get(&badge) {
        let value = compact_profile(n.value.as_deref().unwrap_or_default());
        let y = if ctx.hub.moved || follow {
            margin
        } else if compact {
            47.
        } else {
            93.
        };
        let height = if compact { 44. } else { 39. };
        let mut b = stage.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(margin),
                top: Val::Px(y),
                height: Val::Px(height),
                width: Val::Px(title_w),
                border: UiRect::left(Val::Px(3.)),
                justify_content: JustifyContent::Center,
                flex_direction: FlexDirection::Column,
                padding: UiRect::horizontal(Val::Px(9.)),
                ..default()
            },
            BackgroundColor(t.void.with_alpha(0.87)),
            BorderColor::all(if n.selected { t.amber } else { t.brass }),
        ));
        if let Some(layer) = live {
            b.insert((
                QaTag(badge.clone()),
                layer,
                if n.enabled {
                    Hit::Node(badge)
                } else {
                    Hit::Blocker
                },
            ));
        }
        b.with_children(|p| {
            let label = if n.selected {
                value
            } else {
                truncate_chars(&value, if compact { 24 } else { 36 })
            };
            p.spawn((
                Text::new(label),
                t.body_font_px(if compact { 12. } else { 15. }),
                TextColor(if n.selected { t.amber } else { t.parchment }),
            ));
        });
    }
    let group_w = if compact { 334. } else { 450. };
    stage
        .spawn(Node {
            right: Val::Px(margin),
            ..panel(group_w, if compact { 5. } else { 20. })
        })
        .with_children(|row| {
            for key in [
                BTN_PARTY_OPEN,
                BTN_TITLE_REPLAY_IMPORT,
                BTN_TITLE_SETTINGS,
                BTN_GLOBAL_MUTE,
            ] {
                let Some(n) = snap.nodes.get(&key.id()) else {
                    continue;
                };
                let label = if key == BTN_GLOBAL_MUTE {
                    if n.selected { "Muted" } else { "Sound on" }
                } else {
                    &n.label
                };
                plate(row, ctx, snap, key, live, label);
            }
        });
    let dock_w = if compact {
        (area.x - 156.).clamp(466., 650.)
    } else {
        805.
    };
    let dock_h = if compact { 44. } else { 49. };
    let bottom = if compact { 4. } else { 20. };
    let mut dock = stage.spawn(Node {
        left: Val::Px((area.x - dock_w) * 0.5),
        height: Val::Px(dock_h),
        ..panel(dock_w, area.y - dock_h - bottom)
    });
    if let Some(layer) = live {
        dock.insert((QaTag(DOCK_HUB_QUICK.id()), layer));
    }
    dock.with_children(|row| {
        for (key, name) in [
            (BTN_TITLE_WARDROBE, "Wardrobe"),
            (BTN_TITLE_SPELLCRAFT, "Spellcraft"),
            (BTN_TITLE_QUICK_DUEL, "Quick Duel"),
            (BTN_HUB_SIMULATOR, "Simulator"),
            (
                BTN_TITLE_WORLD_CANVAS,
                if compact { "Worlds" } else { "World Canvas" },
            ),
            (BTN_HUB_MENU, if compact { "More" } else { "Shortcuts" }),
        ] {
            plate(row, ctx, snap, key, live, name);
        }
    });
    for (right, text) in [
        (
            false,
            if compact {
                "Move"
            } else {
                "A / D  Walk    W  Hover"
            },
        ),
        (
            true,
            if compact {
                "Cast"
            } else {
                "1–7  Spell    Hold to cast"
            },
        ),
    ] {
        stage.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: if right { Val::Auto } else { Val::Px(margin) },
                right: if right { Val::Px(margin) } else { Val::Auto },
                bottom: Val::Px(bottom + if compact { 10. } else { 13. }),
                padding: UiRect::axes(Val::Px(6.), Val::Px(4.)),
                ..default()
            },
            BackgroundColor(t.void.with_alpha(0.85)),
            Text::new(text),
            TextColor(t.ash),
            t.body_font_px(if compact { 12. } else { 14. }),
        ));
    }
    party(stage, ctx, snap, live, area.x);
}

pub(super) fn console(
    scrim: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    modal: &QaId,
) {
    let t = ctx.theme;
    let simulator = *modal == MODAL_HUB_SIMULATOR.id();
    let compact = ctx.compact();
    let w = (ctx.usable_viewport().x - 28.).min(if compact { 520. } else { 610. });
    let gap = if compact { 6. } else { 12. };
    scrim
        .spawn((
            Node {
                width: Val::Px(w),
                padding: UiRect::all(Val::Px(if compact { 11. } else { 22. })),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(gap),
                border: UiRect::all(Val::Px(2.)),
                ..default()
            },
            BackgroundColor(t.slate_bg),
            BorderColor::all(t.brass),
            Hit::Blocker,
            LAYER_MODAL,
            QaTag(modal.clone()),
        ))
        .with_children(|p| {
            p.spawn(Node {
                height: Val::Px(if compact { 44. } else { 58. }),
                justify_content: JustifyContent::SpaceBetween,
                ..pocket::line()
            })
            .with_children(|h| {
                h.spawn((
                    Text::new(snap.nodes[modal].label.clone()),
                    t.header_font_px(if compact { 36. } else { 48. }),
                    TextColor(t.brass_bright),
                ));
                h.spawn(Node {
                    width: Val::Px(90.),
                    ..default()
                })
                .with_children(|back| {
                    plate(back, ctx, snap, BTN_HUB_BACK, Some(LAYER_MODAL), "Back");
                });
            });
            if simulator {
                let id = READOUT_SIM_LOADOUT.id();
                let n = &snap.nodes[&id];
                p.spawn((
                    Text::new(format!(
                        "Practice with {}",
                        truncate_chars(n.value.as_deref().unwrap_or_default(), 24)
                    )),
                    t.body_font_px(if compact { 14. } else { 17. }),
                    TextColor(t.cyan),
                    QaTag(id),
                    LAYER_MODAL,
                ));
            }
            let buttons: &[FixedId] = if simulator {
                &[
                    BTN_TITLE_QUICK_DUEL,
                    BTN_TITLE_SANDBOX,
                    BTN_TITLE_CREATE_ROOM,
                    BTN_TITLE_JOIN_ROOM,
                ]
            } else {
                &[
                    BTN_TITLE_QUICK_DUEL,
                    BTN_HUB_SIMULATOR,
                    BTN_TITLE_SPELLCRAFT,
                    BTN_TITLE_WARDROBE,
                    BTN_TITLE_WORLD_CANVAS,
                    BTN_TITLE_REPLAY_IMPORT,
                    BTN_TITLE_SETTINGS,
                    BTN_HUB_RESET_LAB,
                ]
            };
            for pair in buttons.chunks(2) {
                p.spawn(pocket::line()).with_children(|row| {
                    for &key in pair {
                        plate(
                            row,
                            ctx,
                            snap,
                            key,
                            Some(LAYER_MODAL),
                            &snap.nodes[&key.id()].label,
                        );
                    }
                });
            }
            if simulator {
                p.spawn((
                    Text::new("Practice is real time. Enter or leave whenever you like."),
                    t.body_font_px(if compact { 12. } else { 15. }),
                    TextColor(t.ash),
                ));
            }
        });
}

/// The workshop stays visible behind the nameplate. Both choices use the
/// normal live input controls, including the phone keyboard and focus ring.
pub(super) fn welcome(
    scrim: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    modal: &QaId,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let width = (ctx.usable_viewport().x - 24.).min(if compact { 496. } else { 540. });
    let gap = if compact { 6. } else { 13. };
    let guest = snap.nodes.get(&BTN_WELCOME_GUEST.id());
    let invitation = snap.nodes.contains_key(&BTN_WELCOME_SOLO.id());
    let notice = &snap.nodes[&READOUT_WELCOME_NOTICE.id()];
    scrim
        .spawn((
            Node {
                width: Val::Px(width),
                padding: UiRect::axes(
                    Val::Px(if compact { 15. } else { 28. }),
                    Val::Px(if compact { 11. } else { 23. }),
                ),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(gap),
                border: UiRect::all(Val::Px(2.)),
                ..default()
            },
            BackgroundColor(t.slate_bg),
            BorderColor::all(t.brass),
            Hit::Blocker,
            LAYER_MODAL,
            QaTag(modal.clone()),
        ))
        .with_children(|panel| {
            panel
                .spawn(Node {
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.),
                    ..default()
                })
                .with_children(|row| {
                    let size = if compact { 14. } else { 21. };
                    row.spawn((
                        ImageNode::new(t.rune_delivery.clone()).with_color(t.cyan),
                        Node {
                            width: Val::Px(size),
                            height: Val::Px(size),
                            ..default()
                        },
                    ));
                    row.spawn((
                        Text::new(if invitation {
                            "PARTY INVITE"
                        } else {
                            "ARTIFICERS"
                        }),
                        t.body_font_px(if compact { 13. } else { 16. }),
                        TextColor(t.cyan),
                    ));
                    row.spawn((
                        Node {
                            flex_grow: 1.,
                            height: Val::Px(1.),
                            ..default()
                        },
                        BackgroundColor(t.brass.with_alpha(0.5)),
                    ));
                    if notice.selected {
                        row.spawn((
                            Text::new("Session only"),
                            t.body_font_px(if compact { 12. } else { 15. }),
                            TextColor(t.amber),
                        ));
                    }
                });
            panel.spawn((
                Text::new(if guest.is_some() {
                    "What's your name?"
                } else {
                    "Join this party?"
                }),
                t.header_font_px(if compact { 36. } else { 52. }),
                TextColor(t.brass_bright),
            ));
            if let Some((id, node)) = snap.nodes.get_key_value(&INPUT_WELCOME_NAME.id()) {
                let value = node.value.as_deref().unwrap_or_default();
                let focus = ctx.focus == Some(id);
                let border = if focus { t.cyan } else { t.brass };
                panel
                    .spawn((
                        Node {
                            min_height: Val::Px(if compact { 44. } else { 52. }),
                            align_items: AlignItems::Center,
                            padding: UiRect::horizontal(Val::Px(13.)),
                            border: UiRect::all(Val::Px(1.)),
                            ..default()
                        },
                        BackgroundColor(t.void),
                        BorderColor::all(border),
                        BaseBorder::all(border),
                        Hit::Node(id.clone()),
                        QaTag(id.clone()),
                        LAYER_MODAL,
                    ))
                    .with_children(|field| {
                        field.spawn((
                            Text::new(input_text(value, focus)),
                            t.body_font_px(if compact { 19. } else { 24. }),
                            TextColor(t.parchment),
                            Bind {
                                id: id.clone(),
                                part: Part::Input,
                            },
                            TextLayout::no_wrap(),
                        ));
                        field.spawn((
                            Node {
                                margin: UiRect::left(Val::Auto),
                                ..default()
                            },
                            Text::new("1–16"),
                            t.body_font_px(13.),
                            TextColor(t.ash),
                        ));
                    });
            }
            if let Some(n) = guest {
                let typed = snap.nodes[&INPUT_WELCOME_NAME.id()]
                    .value
                    .as_deref()
                    .unwrap_or_default();
                let invalid = !typed.is_empty() && !snap.nodes[&BTN_WELCOME_ENTER.id()].enabled;
                let caption = if invalid {
                    "Use visible letters or numbers.".to_owned()
                } else {
                    format!("Guest name   {}", n.value.as_deref().unwrap_or_default())
                };
                panel.spawn((
                    Text::new(caption),
                    t.body_font_px(if compact { 13. } else { 16. }),
                    TextColor(if invalid { t.amber } else { t.cyan }),
                ));
            }
            panel.spawn((
                Text::new(notice.value.as_deref().unwrap_or_default()),
                t.body_font_px(if compact { 13. } else { 16. }),
                TextColor(t.ash),
                QaTag(READOUT_WELCOME_NOTICE.id()),
                LAYER_MODAL,
            ));
            panel
                .spawn(Node {
                    column_gap: Val::Px(7.),
                    align_items: AlignItems::Center,
                    ..default()
                })
                .with_children(|row| {
                    for key in [BTN_WELCOME_SOLO, BTN_WELCOME_GUEST, BTN_WELCOME_ENTER] {
                        if let Some(n) = snap.nodes.get(&key.id()) {
                            plate(row, ctx, snap, key, Some(LAYER_MODAL), &n.label);
                        }
                    }
                });
        });
}
