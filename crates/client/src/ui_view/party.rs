//! Dedicated Runic Artifice renderer for the global persistent Party layer (`Party-2`):
//! - Compact Party Banner across Title / Lobby / Creative screens (member chips, pixel leader
//!   crown, colored presence badges, monospace 13-char code, `Copy Invite` button).
//! - Party Panel modal (`modal.party`) for Solo Create/Join and Connected member roster, leader
//!   Promote/Kick controls, Open/Members-Launch toggles, and Leave Party.
//! - Floating `3-2-1` Match-Launch Auto-Follow Banner (`panel.party.follow`) with `Join Now` and
//!   `Sit Out`.

use bevy::prelude::*;
use proto::{PartyMember, PartyState};
use ui::model::status::Status;
use ui::{QaId, UiNode, UiSnapshot};

use super::layout::Placement;
use super::theme::Theme;
use super::view::{self, BaseBorder, Bind, BuildCtx, Hit, LAYER_MODAL, Layer, Part, QaTag};

/// Snapshot of live party data mirrored from `UiModel` into `BuildCtx` for rich visual rendering
/// (leader crown, individual presence dots/pills, per-row Kick/Promote alignment).
#[derive(Clone, Copy)]
pub struct PartyViewData<'a> {
    pub state: Option<&'a PartyState>,
    pub me: Option<proto::MemberId>,
    pub follow_remaining_ms: Option<u32>,
    /// Whose entry carries `Practice · join in`.
    pub practice_friend: Option<proto::MemberId>,
}

fn status_color(t: &Theme, status: Status) -> Color {
    match status {
        Status::Lab | Status::Lobby => t.cyan,
        Status::Anvil | Status::Mirror | Status::Maps | Status::Practice => t.amber,
        Status::Match | Status::Watching => t.acid,
        Status::Waiting | Status::Summary => t.brass_bright,
        Status::Away | Status::Offline => t.ash,
    }
}

/// The sign and the word. They stay whole; a long name beside them gives way.
pub(super) fn spawn_status(
    parent: &mut ChildSpawnerCommands,
    t: &Theme,
    status: Status,
    compact: bool,
) {
    let color = status_color(t, status);
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(4.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|s| {
            s.spawn((
                Node {
                    width: Val::Px(9.0),
                    height: Val::Px(9.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                ImageNode::new(t.status_icon(status).clone()).with_color(color),
            ));
            s.spawn((
                Text::new(status.word()),
                TextLayout::no_wrap(),
                t.body_font_px(if compact { 10.0 } else { 11.0 }),
                TextColor(color),
            ));
        });
}

/// Crisp procedural 9×7 golden pixel crown built from 3 tiny Bevy UI rects (no font glyph needed).
fn spawn_leader_crown(parent: &mut ChildSpawnerCommands, t: &Theme) {
    parent
        .spawn(Node {
            width: Val::Px(11.0),
            height: Val::Px(9.0),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::FlexEnd,
            align_items: AlignItems::Stretch,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|crown| {
            // Three crown points.
            crown
                .spawn(Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(4.0),
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::FlexEnd,
                    ..default()
                })
                .with_children(|pts| {
                    pts.spawn((
                        Node {
                            width: Val::Px(2.0),
                            height: Val::Px(3.0),
                            ..default()
                        },
                        BackgroundColor(t.brass_bright),
                    ));
                    pts.spawn((
                        Node {
                            width: Val::Px(3.0),
                            height: Val::Px(4.0),
                            ..default()
                        },
                        BackgroundColor(t.brass_bright),
                    ));
                    pts.spawn((
                        Node {
                            width: Val::Px(2.0),
                            height: Val::Px(3.0),
                            ..default()
                        },
                        BackgroundColor(t.brass_bright),
                    ));
                });
            // Crown base band.
            crown.spawn((
                Node {
                    width: Val::Percent(100.0),
                    height: Val::Px(3.0),
                    ..default()
                },
                BackgroundColor(t.brass),
            ));
        });
}

/// The status in a thin frame, as it stands in the party window.
fn spawn_status_pill(parent: &mut ChildSpawnerCommands, t: &Theme, status: Status, compact: bool) {
    parent
        .spawn((
            Node {
                padding: UiRect::axes(Val::Px(if compact { 5.0 } else { 6.0 }), Val::Px(2.0)),
                border: UiRect::all(Val::Px(1.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(t.void.with_alpha(0.55)),
            BorderColor::all(status_color(t, status).with_alpha(0.65)),
        ))
        .with_children(|pill| spawn_status(pill, t, status, compact));
}

/// Compact member chip for the global persistent Party Banner.
fn spawn_banner_member_chip(
    parent: &mut ChildSpawnerCommands,
    t: &Theme,
    member: &PartyMember,
    idx: usize,
    is_leader: bool,
    is_me: bool,
    compact: bool,
) {
    let accent = t.player_color(idx);
    let name_col = if !member.online {
        t.ash.with_alpha(0.75)
    } else if is_me {
        t.cyan
    } else {
        t.parchment
    };
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(5.0),
                padding: UiRect::axes(Val::Px(6.0), Val::Px(3.0)),
                border: UiRect {
                    left: Val::Px(3.0),
                    top: Val::Px(1.0),
                    right: Val::Px(1.0),
                    bottom: Val::Px(1.0),
                },
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(t.slate_panel.with_alpha(0.92)),
            BorderColor {
                left: if member.online { accent } else { t.ink_border },
                top: t.ink_border,
                right: t.ink_border,
                bottom: t.ink_border,
            },
        ))
        .with_children(|chip| {
            if is_leader {
                spawn_leader_crown(chip, t);
            }
            chip.spawn((
                Text::new(if is_me {
                    format!("{} (You)", member.name)
                } else {
                    member.name.clone()
                }),
                t.body_font_px(if compact { 11.0 } else { 12.0 }),
                TextColor(name_col),
            ));
            spawn_status(chip, t, Status::of(member), compact);
        });
}

/// Renders the persistent Party Banner (`party` region on Title / Lobby / Creative screens).
pub fn spawn_party_banner(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let party = ctx.party.state;

    rg.spawn((
        Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(if compact { 4.0 } else { 6.0 }),
            padding: UiRect::axes(Val::Px(if compact { 8.0 } else { 10.0 }), Val::Px(6.0)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(t.slate_bg.with_alpha(0.92)),
        BorderColor::all(t.cyan.mix(&t.brass, 0.45)),
    ))
    .with_children(|card| {
        // Row 1: header / code badge + Copy Invite button.
        let code_item = items
            .iter()
            .find(|(_, id, _)| id.as_str() == "badge.party.code");
        let copy_item = items
            .iter()
            .find(|(_, id, _)| id.as_str() == "btn.party.copy_link");
        if code_item.is_some() || copy_item.is_some() {
            card.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: Val::Px(8.0),
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(4.0),
                ..default()
            })
            .with_children(|top| {
                if let Some((_, id, n)) = code_item {
                    let code_val = n.value.as_deref().unwrap_or("");
                    let mut badge = top.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(6.0),
                            padding: UiRect::axes(Val::Px(7.0), Val::Px(4.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(t.void.with_alpha(0.75)),
                        BorderColor::all(t.ink_border),
                    ));
                    if live.is_some() {
                        badge.insert(QaTag((*id).clone()));
                    }
                    badge.with_children(|b| {
                        b.spawn((Text::new("PARTY"), t.body_font_px(10.0), TextColor(t.cyan)));
                        b.spawn((
                            Text::new(code_val),
                            t.mono_font(if compact { 11.0 } else { 13.0 }),
                            TextColor(t.brass_bright),
                            Bind {
                                id: (*id).clone(),
                                part: Part::Value,
                            },
                        ));
                    });
                }
                if let Some((_, id, n)) = copy_item {
                    spawn_compact_action_btn(top, ctx, id, n, live, false, false);
                }
            });
        }

        // Row 2: member presence chips (tagged with `list.party.members`).
        if let Some((_, list_id, list_node)) = items
            .iter()
            .find(|(_, id, _)| id.as_str() == "list.party.members")
        {
            let mut row = card.spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                row_gap: Val::Px(4.0),
                ..default()
            });
            if live.is_some() {
                row.insert(QaTag((*list_id).clone()));
            }
            row.with_children(|members_row| {
                if let Some(p) = party {
                    for (idx, m) in p.members.iter().enumerate() {
                        spawn_banner_member_chip(
                            members_row,
                            t,
                            m,
                            idx,
                            m.id == p.leader,
                            Some(m.id) == ctx.party.me,
                            compact,
                        );
                    }
                } else {
                    members_row.spawn((
                        Text::new(list_node.value.as_deref().unwrap_or("")),
                        t.body_font_px(12.0),
                        TextColor(t.parchment),
                    ));
                }
            });
        }

        // Any other party banner nodes (future-proof fallback).
        for (_, id, n) in items {
            if !matches!(
                id.as_str(),
                "badge.party.code" | "btn.party.copy_link" | "list.party.members"
            ) {
                view::widget(card, ctx, id, n, live);
            }
        }
    });
}

/// Renders the floating `3-2-1` Match-Launch Auto-Follow Banner (`party_follow` region).
pub fn spawn_party_follow(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let panel_item = items
        .iter()
        .find(|(_, id, _)| id.as_str() == "panel.party.follow");

    let mut box_e = rg.spawn((
        Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: Val::Px(10.0),
            row_gap: Val::Px(6.0),
            flex_wrap: FlexWrap::Wrap,
            padding: UiRect::axes(Val::Px(if compact { 10.0 } else { 14.0 }), Val::Px(8.0)),
            border: UiRect::all(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(t.slate_bg.with_alpha(0.96)),
        BorderColor::all(t.brass_bright),
    ));
    if live.is_some()
        && let Some((_, id, _)) = panel_item
    {
        box_e.insert(QaTag((*id).clone()));
    }
    box_e.with_children(|bar| {
        bar.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            flex_shrink: 1.0,
            ..default()
        })
        .with_children(|left| {
            // Pulsing cyan sigil pip.
            left.spawn((
                Node {
                    width: Val::Px(8.0),
                    height: Val::Px(8.0),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(t.cyan),
            ));
            if let Some((_, id, n)) = panel_item {
                let text = n.value.as_deref().unwrap_or(&n.label);
                left.spawn((
                    Text::new(text),
                    t.body_font_px(if compact { 12.0 } else { 14.0 }),
                    TextColor(t.parchment),
                    Bind {
                        id: (*id).clone(),
                        part: Part::Value,
                    },
                ));
            }
        });
        bar.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|btns| {
            for (_, id, n) in items {
                if id.as_str() == "panel.party.follow" {
                    continue;
                }
                if n.role == ui::Role::Button {
                    let primary = id.as_str() != "btn.party.follow_cancel";
                    spawn_compact_action_btn(btns, ctx, id, n, live, primary, false);
                } else {
                    view::widget(btns, ctx, id, n, live);
                }
            }
        });
    });
}

/// Renders the custom body of `modal.party` (both Solo Create/Join and Connected Party roster).
pub fn spawn_party_modal_body(body: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let live = Some(LAYER_MODAL);

    let is_in_party = snap.nodes.contains_key(&ui::ids::READOUT_PARTY_CODE.id());
    if !is_in_party {
        spawn_solo_party_body(body, ctx, snap, live);
    } else {
        spawn_connected_party_body(body, ctx, snap, live);
    }

    // Surface any active `err.party.*` nodes cleanly at the bottom of the modal body.
    for (id, n) in &snap.nodes {
        if id.as_str().starts_with("err.party.") {
            view::widget(body, ctx, id, n, live);
        }
    }
    let _ = (t, compact);
}

fn spawn_solo_party_body(
    body: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let compact = ctx.compact();

    // Keep the visibility notice above both choices. On a short landscape
    // phone the controls share a row with their field, so neither action
    // is pushed below the scroll clip by a name or an error.
    body.spawn((
        Text::new("People in the Lab and Practice see your name, equipped book and saved outfit."),
        t.body_font_px(if compact { 12. } else { 14. }),
        TextColor(t.ash),
    ));
    let split = compact && ctx.usable_viewport().x >= 548.;
    body.spawn((
        Node {
            width: Val::Percent(100.0),
            flex_direction: if split {
                FlexDirection::Row
            } else {
                FlexDirection::Column
            },
            align_items: if split {
                AlignItems::FlexEnd
            } else {
                AlignItems::Stretch
            },
            column_gap: Val::Px(8.),
            row_gap: Val::Px(if compact { 5.0 } else { 8.0 }),
            padding: UiRect::all(Val::Px(if compact { 8.0 } else { 10.0 })),
            border: UiRect::all(Val::Px(1.0)),
            flex_shrink: 0.,
            ..default()
        },
        BackgroundColor(t.slate_panel.with_alpha(0.75)),
        BorderColor::all(t.ink_border),
    ))
    .with_children(|sec| {
        if let Some((id, n)) = snap.nodes.get_key_value(&ui::ids::INPUT_PARTY_NAME.id()) {
            sec.spawn(Node {
                flex_grow: 1.,
                min_width: Val::Px(0.),
                flex_direction: FlexDirection::Column,
                ..default()
            })
            .with_children(|input| view::widget(input, ctx, id, n, live));
        }
        if let Some((id, n)) = snap.nodes.get_key_value(&ui::ids::BTN_PARTY_CREATE.id()) {
            spawn_compact_action_btn(sec, ctx, id, n, live, true, false);
        }
    });

    // Section 2: Join by Code / Invite Link.
    body.spawn((
        Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(if compact { 5.0 } else { 8.0 }),
            padding: UiRect::all(Val::Px(if compact { 8.0 } else { 10.0 })),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(t.slate_panel.with_alpha(0.75)),
        BorderColor::all(t.ink_border),
    ))
    .with_children(|sec| {
        sec.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::FlexEnd,
            column_gap: Val::Px(8.0),
            ..default()
        })
        .with_children(|row| {
            if let Some((id, n)) = snap.nodes.get_key_value(&ui::ids::INPUT_PARTY_CODE.id()) {
                row.spawn(Node {
                    flex_grow: 1.0,
                    min_width: Val::Px(0.0),
                    flex_direction: FlexDirection::Column,
                    ..default()
                })
                .with_children(|inp| view::widget(inp, ctx, id, n, live));
            }
            if let Some((id, n)) = snap
                .nodes
                .get_key_value(&ui::ids::BTN_PARTY_PASTE_CODE.id())
            {
                spawn_compact_action_btn(row, ctx, id, n, live, false, false);
            }
            if split && let Some((id, n)) = snap.nodes.get_key_value(&ui::ids::BTN_PARTY_JOIN.id())
            {
                spawn_compact_action_btn(row, ctx, id, n, live, true, false);
            }
        });
        if !split && let Some((id, n)) = snap.nodes.get_key_value(&ui::ids::BTN_PARTY_JOIN.id()) {
            spawn_compact_action_btn(sec, ctx, id, n, live, false, false);
        }
    });
}

fn spawn_connected_party_body(
    body: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let party = ctx.party.state;
    if let Some((id, n)) = snap.nodes.get_key_value(&ui::ids::BTN_PARTY_WATCH.id()) {
        spawn_compact_action_btn(body, ctx, id, n, live, true, false);
    }
    // Header card: status + monospace 13-char code + Copy Invite Link.
    body.spawn((
        Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(if compact { 5.0 } else { 8.0 }),
            padding: UiRect::all(Val::Px(if compact { 8.0 } else { 10.0 })),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(t.slate_panel),
        BorderColor::all(t.cyan.mix(&t.brass, 0.45)),
    ))
    .with_children(|hdr| {
        if let Some((id, n)) = snap.nodes.get_key_value(&ui::ids::BADGE_PARTY_STATUS.id()) {
            hdr.spawn((
                QaTag(id.clone()),
                Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    ..default()
                },
            ))
            .with_children(|st| {
                st.spawn((
                    Node {
                        width: Val::Px(7.0),
                        height: Val::Px(7.0),
                        ..default()
                    },
                    BackgroundColor(t.cyan),
                ));
                st.spawn((
                    Text::new(n.value.as_deref().unwrap_or(&n.label)),
                    t.body_font_px(if compact { 12.0 } else { 13.0 }),
                    TextColor(t.cyan),
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
            });
        }
        hdr.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            column_gap: Val::Px(8.0),
            flex_wrap: FlexWrap::Wrap,
            row_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|code_row| {
            if let Some((id, n)) = snap.nodes.get_key_value(&ui::ids::READOUT_PARTY_CODE.id()) {
                code_row
                    .spawn((
                        QaTag(id.clone()),
                        Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(8.0),
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(t.void.with_alpha(0.75)),
                        BorderColor::all(t.brass),
                    ))
                    .with_children(|c| {
                        c.spawn((Text::new("CODE"), t.body_font_px(11.0), TextColor(t.ash)));
                        c.spawn((
                            Text::new(n.value.as_deref().unwrap_or("")),
                            t.mono_font(if compact { 14.0 } else { 16.0 }),
                            TextColor(t.brass_bright),
                            Bind {
                                id: id.clone(),
                                part: Part::Value,
                            },
                        ));
                    });
            }
            if let Some((id, n)) = snap.nodes.get_key_value(&ui::ids::BTN_PARTY_COPY_LINK.id()) {
                // Once friends are here, playing comes first.
                let first = !snap.nodes.contains_key(&ui::ids::BTN_PARTY_PLAY.id());
                spawn_compact_action_btn(code_row, ctx, id, n, live, first, false);
            }
        });
    });

    // Member roster with leader crown, presence badges, and leader-only Promote/Kick buttons.
    if let Some((list_id, list_node)) = snap.nodes.get_key_value(&ui::ids::LIST_PARTY_MEMBERS.id())
    {
        let join = (snap.nodes).get_key_value(&ui::ids::BTN_PARTY_JOIN_PRACTICE.id());
        let practice_friend = ctx.party.practice_friend;
        // A full party fits a 720 px desktop without scrolling.
        let tight = compact || party.is_some_and(|p| p.members.len() > 6);
        body.spawn((
            QaTag(list_id.clone()),
            LAYER_MODAL,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                flex_shrink: 0.0,
                row_gap: Val::Px(if tight { 4.0 } else { 6.0 }),
                ..default()
            },
        ))
        .with_children(|list| {
            if let Some(p) = party {
                for (idx, m) in p.members.iter().enumerate() {
                    let is_leader = m.id == p.leader;
                    let is_me = Some(m.id) == ctx.party.me;
                    let promote_id = ui::ids::BTN_PARTY_PROMOTE.at(idx as u16);
                    let kick_id = ui::ids::BTN_PARTY_KICK.at(idx as u16);
                    let promote_node = promote_id.as_ref().and_then(|id| snap.nodes.get(id));
                    let kick_node = kick_id.as_ref().and_then(|id| snap.nodes.get(id));

                    list.spawn((
                        Node {
                            width: Val::Percent(100.0),
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::SpaceBetween,
                            column_gap: Val::Px(8.0),
                            padding: UiRect::axes(
                                Val::Px(10.0),
                                Val::Px(match (compact, tight) {
                                    (true, _) => 5.0,
                                    (_, true) => 2.0,
                                    _ => 7.0,
                                }),
                            ),
                            border: UiRect {
                                left: Val::Px(3.0),
                                top: Val::Px(1.0),
                                right: Val::Px(1.0),
                                bottom: Val::Px(1.0),
                            },
                            ..default()
                        },
                        BackgroundColor(t.slate_panel.with_alpha(0.9)),
                        BorderColor {
                            left: if m.online {
                                t.player_color(idx)
                            } else {
                                t.ink_border
                            },
                            top: t.ink_border,
                            right: t.ink_border,
                            bottom: t.ink_border,
                        },
                    ))
                    .with_children(|row| {
                        row.spawn(Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(7.0),
                            flex_shrink: 1.0,
                            min_width: Val::Px(0.0),
                            ..default()
                        })
                        .with_children(|left| {
                            if is_leader {
                                spawn_leader_crown(left, t);
                            }
                            left.spawn((
                                Text::new(if is_me {
                                    format!("{} (You)", m.name)
                                } else {
                                    m.name.clone()
                                }),
                                TextLayout::no_wrap(),
                                // Where room is short the name gives way, never the status.
                                Node {
                                    min_width: Val::Px(0.0),
                                    overflow: Overflow::clip(),
                                    ..default()
                                },
                                t.body_font_px(if compact { 13.0 } else { 15.0 }),
                                TextColor(if !m.online {
                                    t.ash
                                } else if is_me {
                                    t.cyan
                                } else {
                                    t.parchment
                                }),
                            ));
                            if let Some((id, n)) = join.filter(|_| practice_friend == Some(m.id)) {
                                spawn_join_practice(left, ctx, id, n, live);
                            } else {
                                spawn_status_pill(left, t, Status::of(m), compact);
                            }
                        });
                        if promote_node.is_some() || kick_node.is_some() {
                            row.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(6.0),
                                flex_shrink: 0.0,
                                ..default()
                            })
                            .with_children(|acts| {
                                if let (Some(pid), Some(pn)) = (&promote_id, promote_node) {
                                    spawn_short_member_btn(
                                        acts, ctx, pid, pn, "Promote", live, false,
                                    );
                                }
                                if let (Some(kid), Some(kn)) = (&kick_id, kick_node) {
                                    spawn_short_member_btn(acts, ctx, kid, kn, "Kick", live, true);
                                }
                            });
                        }
                    });
                }
            } else {
                list.spawn((
                    Text::new(list_node.value.as_deref().unwrap_or("")),
                    t.body_font_px(13.0),
                    TextColor(t.parchment),
                ));
            }
        });
    }

    // Leader-only party settings toggles.
    let open_toggle = snap.nodes.get_key_value(&ui::ids::TOGGLE_PARTY_OPEN.id());
    let launch_toggle = snap
        .nodes
        .get_key_value(&ui::ids::TOGGLE_PARTY_MEMBERS_LAUNCH.id());
    if open_toggle.is_some() || launch_toggle.is_some() {
        body.spawn(Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(8.0),
            row_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|togs| {
            if let Some((id, n)) = open_toggle {
                view::widget(togs, ctx, id, n, live);
            }
            if let Some((id, n)) = launch_toggle {
                view::widget(togs, ctx, id, n, live);
            }
        });
    }
}

fn spawn_compact_action_btn(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
    primary: bool,
    danger: bool,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let (fill, border) = if !n.enabled {
        (t.slate_panel.with_alpha(0.5), t.ink_border)
    } else if danger {
        (t.slate_panel.mix(&t.crimson, 0.22), t.crimson)
    } else if primary {
        (t.slate_panel.mix(&t.brass, 0.26), t.brass_bright)
    } else {
        view::frame_colors(t, id, n)
    };
    let mut e = parent.spawn((
        Node {
            min_height: Val::Px(if compact { 44.0 } else { 32.0 }),
            min_width: Val::Px(if compact { 44.0 } else { 64.0 }),
            padding: UiRect::axes(Val::Px(if compact { 10.0 } else { 12.0 }), Val::Px(5.0)),
            border: UiRect::all(Val::Px(if primary { 2.0 } else { 1.0 })),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(fill),
        BorderColor::all(border),
        BaseBorder::all(border),
    ));
    if let Some(l) = live {
        e.insert((QaTag(id.clone()), l));
        if n.enabled {
            e.insert(Hit::Node(id.clone()));
        }
    }
    e.with_children(|b| {
        b.spawn((
            Text::new(n.label.clone()),
            t.body_font_px(if compact { 12.0 } else { 14.0 }),
            TextColor(view::text_color(t, n)),
            Bind {
                id: id.clone(),
                part: Part::Label,
            },
        ));
    });
}

/// `Practice · join in`, in the place of the status.
fn spawn_join_practice(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let color = status_color(t, Status::Practice);
    let mut e = parent.spawn((
        Node {
            min_height: Val::Px(if compact { 44.0 } else { 28.0 }),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
            border: UiRect::all(Val::Px(1.0)),
            column_gap: Val::Px(4.0),
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(t.slate_panel.mix(&color, 0.16)),
        BorderColor::all(color),
        BaseBorder::all(color),
    ));
    if let Some(l) = live {
        e.insert((QaTag(id.clone()), l, Hit::Node(id.clone())));
    }
    e.with_children(|b| {
        b.spawn((
            Node {
                width: Val::Px(9.0),
                height: Val::Px(9.0),
                flex_shrink: 0.0,
                ..default()
            },
            ImageNode::new(t.status_icon(Status::Practice).clone()).with_color(color),
        ));
        b.spawn((
            Text::new(n.label.clone()),
            TextLayout::no_wrap(),
            t.body_font_px(if compact { 11.0 } else { 12.0 }),
            TextColor(color),
        ));
    });
}

fn spawn_short_member_btn(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    short_label: &str,
    live: Option<Layer>,
    danger: bool,
) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let (fill, border) = if !n.enabled {
        (t.slate_panel.with_alpha(0.45), t.ink_border)
    } else if danger {
        (t.slate_panel.mix(&t.crimson, 0.22), t.crimson)
    } else {
        (t.slate_panel.mix(&t.brass, 0.16), t.brass)
    };
    let mut e = parent.spawn((
        Node {
            min_height: Val::Px(if compact { 44.0 } else { 28.0 }),
            min_width: Val::Px(if compact { 44.0 } else { 54.0 }),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
            border: UiRect::all(Val::Px(1.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_shrink: 0.0,
            ..default()
        },
        BackgroundColor(fill),
        BorderColor::all(border),
        BaseBorder::all(border),
    ));
    if let Some(l) = live {
        e.insert((QaTag(id.clone()), l));
        if n.enabled {
            e.insert(Hit::Node(id.clone()));
        }
    }
    e.with_children(|b| {
        b.spawn((
            Text::new(short_label),
            t.body_font_px(if compact { 11.0 } else { 12.0 }),
            TextColor(if !n.enabled {
                t.ash
            } else if danger {
                t.crimson
            } else {
                t.brass_bright
            }),
        ));
    });
}
