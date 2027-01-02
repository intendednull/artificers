//! The four pieces of station art are the only permanent Lab targets.
//! A guest can tap them from anywhere or use E at the illuminated plinth.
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
    let setup = key == BTN_TITLE_QUICK_DUEL && ctx.party.state.is_none();
    let main = (key == BTN_TITLE_QUICK_DUEL && !setup) || (key == BTN_WELCOME_ENTER && n.enabled);
    let label = if setup { "Match Setup" } else { label };
    let compact = ctx.compact();
    let stroke = Color::NONE;
    let face = if main {
        Finish::Action
    } else if n.selected {
        Finish::CardSelected
    } else if n.enabled {
        Finish::Card
    } else {
        Finish::Inset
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
        t.metal.plate(face),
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
    let compact = ctx.compact();
    let dims = ctx.viewport / ctx.scale;
    let usable = if compact { ctx.usable_viewport() } else { dims };
    let offset = if compact {
        Vec2::new(ctx.safe_area.left, ctx.safe_area.top)
    } else {
        Vec2::ZERO
    };
    let ppc = hub::fit(dims);
    let foot = (dims.y * 0.5 + 92. * ppc - offset.y).min(usable.y);
    let mut spans = STATIONS.map(|station| {
        let width = (ppc * if station.id == "simulator" { 86. } else { 70. }).max(56.);
        let x = dims.x * 0.5 + (station.x as f32 - hub::WIDTH * 0.5) * ppc - offset.x;
        let left = (x - width * 0.5).clamp(0., (usable.x - width).max(0.));
        (x, left, left + width)
    });
    // A cutout can push one tap area into the next. Split at the midpoint
    // of the pictures, not the centres of the displaced tap areas.
    if compact {
        for i in 1..spans.len() {
            let (x, left, right) = spans[i - 1];
            let (next, start, end) = spans[i];
            if right > start {
                let middle = ((x + next) * 0.5).round().max(left + 44.).min(end - 44.);
                spans[i - 1].2 = middle;
                spans[i].1 = middle;
            }
        }
    }
    // The "E  Runic Anvil" beside whoever stands at a station. The signs give way to it.
    let mut prompt_at = None;
    let door = ui::ids::STATION_HUB_PRACTICE.id();
    if let Some(layer) = live.filter(|_| snap.nodes.contains_key(&door)) {
        // The picture draws the doorway, so this is only where to press. A cutout may lie over most of it.
        let [west, east, top, bottom] = hub::sluice::DOORWAY.map(|v| v as f32);
        let x = |cell: f32| dims.x * 0.5 + (cell - hub::WIDTH * 0.5) * ppc - offset.x;
        let right = x(east).min(usable.x);
        let left = x(west).min(right - 56.).max(spans[3].2);
        stage.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(left),
                top: Val::Px((foot - (bottom - top) * ppc).max(0.)),
                width: Val::Px(right - left),
                height: Val::Px((bottom - top) * ppc),
                ..default()
            },
            QaTag(door.clone()),
            layer,
            Hit::Node(door),
        ));
    }
    for (i, station) in STATIONS.into_iter().enumerate() {
        let id = station.qa.id();
        if !snap.nodes.contains_key(&id) {
            continue;
        }
        let (x, pos, end) = spans[i];
        let width = end - pos;
        let tall = (station.art_height as f32 * ppc).max(56.);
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
        if !ctx.hub.lab_loaded {
            // Even without the world pass, render real station artwork at its
            // usual coordinates. There are no blank or duplicate hit regions.
            let (icon, dims) = &ctx.theme.landmarks[i];
            target.with_children(|station| {
                station.spawn((
                    ImageNode::new(icon.clone()),
                    Node {
                        position_type: PositionType::Absolute,
                        bottom: Val::Px(0.),
                        left: Val::Px(x - pos - dims.x * ppc * 0.5),
                        width: Val::Px(dims.x * ppc),
                        height: Val::Px(dims.y * ppc),
                        ..default()
                    },
                ));
            });
        }
        if let Some(layer) = live {
            target.insert((QaTag(id.clone()), layer, Hit::Node(id.clone())));
            if ctx.hub.active
                && ctx.hub.lab_loaded
                && ctx.hub.nearest == Some(station.id)
                && snap.open_modals.is_empty()
            {
                let t = ctx.theme;
                let station_node = &snap.nodes[&id];
                let prompt = station_node.value.as_deref().unwrap_or("Click");
                let height = if compact { 29. } else { 35. };
                let width = (if compact { 143_f32 } else { 174. }
                    + if prompt == "E" { 0. } else { 19. })
                .min(usable.x);
                let left = (x - width * 0.5).clamp(0., (usable.x - width).max(0.));
                let top = (foot - tall - height - 9.).max(0.);
                prompt_at = Some(Rect::new(left, top, left + width, top + height));
                stage
                    .spawn((
                        StationPrompt(station.id),
                        layer,
                        Hit::Node(id),
                        Node {
                            position_type: PositionType::Absolute,
                            top: Val::Px(top),
                            left: Val::Px(left),
                            width: Val::Px(width),
                            height: Val::Px(height),
                            align_items: AlignItems::Center,
                            justify_content: JustifyContent::Center,
                            column_gap: Val::Px(7.),
                            border: UiRect::all(Val::Px(1.)),
                            ..default()
                        },
                        t.metal.plate(Finish::Panel),
                        BackgroundColor(t.void),
                        BorderColor::all(t.brass_bright),
                    ))
                    .with_children(|row| {
                        row.spawn((
                            Node {
                                min_width: Val::Px(20.),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                padding: UiRect::axes(Val::Px(5.), Val::Px(1.)),
                                ..default()
                            },
                            BackgroundColor(t.cyan),
                        ))
                        .with_children(|key| {
                            key.spawn((
                                Text::new(prompt),
                                t.body_font_px(if compact { 12. } else { 14. }),
                                TextColor(t.void),
                            ));
                        });
                        row.spawn((
                            Text::new(station_node.label.clone()),
                            TextLayout::no_wrap(),
                            t.body_font_px(if compact { 13. } else { 16. }),
                            TextColor(t.parchment),
                        ));
                        row.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(x - left - 4.),
                                bottom: Val::Px(-5.),
                                width: Val::Px(7.),
                                height: Val::Px(7.),
                                ..default()
                            },
                            UiTransform::from_rotation(Rot2::degrees(45.)),
                            BackgroundColor(t.brass_bright),
                        ));
                    });
            }
        }
    }
    let Some(layer) = live else {
        return;
    };
    let middle = |cell: f32| dims.x * 0.5 + (cell - hub::WIDTH * 0.5) * ppc - offset.x;
    // The top of the picture below each sign, in cells over the floor.
    for (i, (id, x, over)) in [
        (BTN_HUB_PRACTICE, middle(479.), 82.),
        // As high as the mirror next to it, which it would cover on a phone.
        (
            BTN_HUB_COMBOS,
            middle(STATIONS[1].x as f32),
            STATIONS[0].art_height as f32 + 2.,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let id = id.id();
        let Some(n) = snap.nodes.get(&id) else {
            continue;
        };
        let words = n.selected;
        let size = sign_size(compact, words.then_some(n.label.as_str()));
        let foot = foot - (over * ppc).max(if compact { 56. } else { 0. });
        let at = sign_place(x, foot, size, usable.x, prompt_at);
        let t = ctx.theme;
        let (w, h) = (hub::signs::ICON.0 as f32, hub::signs::ICON.1 as f32);
        stage
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(at.min.x),
                    top: Val::Px(at.min.y),
                    width: Val::Px(size.x),
                    height: Val::Px(size.y),
                    align_items: AlignItems::End,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::bottom(Val::Px(SIGN_TAIL)),
                    ..default()
                },
                QaTag(id.clone()),
                layer,
                Hit::Node(id),
            ))
            .with_children(|hit| {
                hit.spawn((
                    Node {
                        width: if words { Val::Percent(100.) } else { Val::Auto },
                        height: Val::Px(sign_plate(compact)),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        column_gap: Val::Px(SIGN_GAP),
                        padding: UiRect::horizontal(Val::Px(6.)),
                        border: UiRect::all(Val::Px(1.)),
                        ..default()
                    },
                    t.metal.plate(Finish::Panel),
                    BackgroundColor(t.void),
                    BorderColor::all(if words { t.brass_bright } else { t.ink_border }),
                ))
                .with_children(|plate| {
                    plate.spawn((
                        ImageNode::new(t.lab_signs[i].clone()),
                        Node {
                            width: Val::Px(w * 2.),
                            height: Val::Px(h * 2.),
                            flex_shrink: 0.,
                            ..default()
                        },
                    ));
                    if words {
                        plate.spawn((
                            Text::new(n.label.clone()),
                            TextLayout::no_wrap(),
                            t.body_font_px(if compact { 13. } else { 16. }),
                            TextColor(t.parchment),
                        ));
                    }
                });
                if words {
                    // Points at what the sign is for.
                    hit.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px((x - at.min.x).clamp(10., size.x - 10.) - 4.),
                            bottom: Val::Px(SIGN_TAIL - 4.),
                            width: Val::Px(7.),
                            height: Val::Px(7.),
                            ..default()
                        },
                        UiTransform::from_rotation(Rot2::degrees(45.)),
                        BackgroundColor(t.brass_bright),
                    ));
                }
            });
    }
}

/// Between a sign's plate and the picture below it.
const SIGN_TAIL: f32 = 8.;
const SIGN_GAP: f32 = 6.;

fn sign_plate(compact: bool) -> f32 {
    if compact { 30. } else { 35. }
}

/// What can be pressed. A finger gets 44 pixels, of which the plate fills the lower part.
fn sign_size(compact: bool, words: Option<&str>) -> Vec2 {
    let height = (sign_plate(compact) + SIGN_TAIL).max(if compact { 44. } else { 0. });
    let icon = hub::signs::ICON.0 as f32 * 2.;
    let Some(words) = words else {
        return Vec2::new(44., height);
    };
    let letter = if compact { 8. } else { 9.6 };
    let text = words.chars().count() as f32 * letter;
    Vec2::new((icon + SIGN_GAP + text + 16.).ceil(), height)
}

/// Over the middle of its picture `x`, inside the screen. Where the prompt of a station is in the way,
/// a sign moves aside as long as it still points at its picture, and otherwise stands above the prompt.
fn sign_place(x: f32, foot: f32, size: Vec2, width: f32, prompt: Option<Rect>) -> Rect {
    let most = (width - size.x).max(0.);
    let at = |left: f32, foot: f32| {
        let top = (foot - size.y).max(0.);
        Rect::new(left, top, left + size.x, top + size.y)
    };
    let centred = at((x - size.x * 0.5).clamp(0., most), foot);
    let Some(prompt) = prompt else {
        return centred;
    };
    let free = |r: &Rect| r.intersect(prompt.inflate(3.)).is_empty();
    if free(&centred) {
        return centred;
    }
    [prompt.min.x - 4. - size.x, prompt.max.x + 4.]
        .into_iter()
        .filter(|left| (0. ..=most).contains(left))
        .map(|left| at(left, foot))
        .find(|r| x > r.min.x + 10. && x < r.max.x - 10.)
        .unwrap_or_else(|| at(centred.min.x, prompt.min.y - 4.))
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
    let w = if compact { 177. } else { 232. };
    let y = if compact { 8. } else { 20. };
    stage
        .spawn((
            Node {
                right: Val::Px(if compact { 6. } else { 26. }),
                height: Val::Px(if compact { 25. } else { 30. }),
                justify_content: JustifyContent::SpaceAround,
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
                top: Val::Px(y + if compact { 28. } else { 33. }),
                padding: UiRect::axes(Val::Px(6.), Val::Px(2.)),
                ..default()
            },
            Text::new(status),
            t.body_font_px(if compact { 11. } else { 14. }),
            TextColor(t.cyan),
            BackgroundColor(t.void.with_alpha(0.84)),
        ));
    }
    banner(stage, ctx, snap, live, width, w);
}

/// An outdated page says so where the party's countdown stands. It has no countdown any more.
pub(super) fn outdated_line(snap: &UiSnapshot) -> bool {
    snap.active_screen == SCREEN_TITLE.id()
        && snap.open_modals.is_empty()
        && snap.nodes.contains_key(&TOAST_LOBBY_OUTDATED.id())
}

/// The top left corner of the Lab, beside `party` pixels for the party's code, belongs to a banner.
fn has_banner(snap: &UiSnapshot) -> bool {
    outdated_line(snap) || snap.nodes.contains_key(&PANEL_PARTY_FOLLOW.id())
}

fn banner(
    stage: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
    width: f32,
    party: f32,
) {
    if !has_banner(snap) {
        return;
    }
    let compact = ctx.compact();
    let screen = layout::screen_layout_for(snap.active_screen.as_str(), snap.layout);
    let mut list: Vec<_> = (snap.nodes.iter())
        .map(|(id, n)| (layout::place_screen(screen, id), id, n))
        .filter(|(place, id, _)| {
            if outdated_line(snap) {
                **id == TOAST_LOBBY_OUTDATED.id() || **id == BTN_PAGE_RELOAD.id()
            } else {
                place.region == "party_follow"
            }
        })
        .collect();
    list.sort_by_key(|(place, _, _)| place.order);
    let room = (width - party - if compact { 22. } else { 62. }).min(600.);
    stage
        .spawn(Node {
            left: Val::Px(if compact { 6. } else { 26. }),
            ..panel(room, if compact { 8. } else { 20. })
        })
        .with_children(|row| super::super::party::spawn_party_follow(row, ctx, &list, live));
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
    let follow = has_banner(snap);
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
    if let Some(n) = snap.nodes.get(&badge)
        && (n.selected || (!ctx.hub.moved && !follow))
    {
        let message = if n.selected {
            n.value.as_deref().unwrap_or(&n.label)
        } else {
            &n.label
        };
        let mut signature = stage.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(margin + 6.),
                top: Val::Px(if compact { 46. } else { 90. }),
                padding: UiRect::axes(Val::Px(3.), Val::Px(2.)),
                ..default()
            },
            Text::new(message),
            t.body_font_px(if compact { 13. } else { 17. }),
            TextColor(if n.selected { t.amber } else { t.parchment }),
            TextShadow {
                offset: Vec2::new(1., 2.),
                color: t.void,
            },
        ));
        if n.selected {
            signature.insert(BackgroundColor(t.void.with_alpha(0.94)));
        }
        if let Some(layer) = live {
            signature.insert((QaTag(badge), layer));
        }
    }
    party(stage, ctx, snap, live, area.x);
    if live.is_some() && !snap.nodes.contains_key(&BADGE_PARTY_CODE.id()) {
        // Feedback stands in the corner of the party's code.
        banner(
            stage,
            ctx,
            snap,
            live,
            area.x,
            FEEDBACK_W[usize::from(compact)],
        );
    }
}

pub(super) fn feedback_button(row: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    if !snap.nodes.contains_key(&BTN_FEEDBACK_OPEN.id()) {
        return;
    }
    let compact = ctx.compact();
    row.spawn(Node {
        width: Val::Px(if compact { 100. } else { 144. }),
        margin: UiRect::left(Val::Auto),
        flex_shrink: 0.,
        ..default()
    })
    .with_children(|controls| {
        plate(
            controls,
            ctx,
            snap,
            BTN_FEEDBACK_OPEN,
            Some(LAYER_MODAL),
            if compact { "Feedback" } else { "Feedback  F8" },
        );
    });
}

/// Inline Feedback pill matching top header rows on Spellcraft and Match HUD.
pub(super) fn inline_feedback_pill(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
) {
    if !snap.nodes.contains_key(&BTN_FEEDBACK_OPEN.id()) {
        return;
    }
    let compact = ctx.compact();
    let usable_w = ctx.usable_viewport().x;
    let is_hud = snap.active_screen.as_str() == "screen.match_hud";
    let t = ctx.theme;
    let (h, pad_x, font_px) = if compact {
        if is_hud {
            (44.0, 8.0, 12.0)
        } else if usable_w < 810.0 {
            (44.0, 5.0, 11.0)
        } else {
            (44.0, 7.0, 12.0)
        }
    } else if is_hud {
        (30.0, 10.0, 12.0)
    } else {
        (28.0, 10.0, 12.0)
    };
    let mut e = row.spawn((
        Node {
            min_width: Val::Px(if compact { 44.0 } else { 78.0 }),
            height: Val::Px(h),
            padding: UiRect::axes(Val::Px(pad_x), Val::Px(2.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(1.5)),
            flex_shrink: 0.0,
            ..default()
        },
        t.metal.plate(Finish::Ready),
        BorderColor::all(t.brass),
    ));
    if let Some(layer) = live {
        e.insert((
            Hit::Node(BTN_FEEDBACK_OPEN.id()),
            QaTag(BTN_FEEDBACK_OPEN.id()),
            layer,
        ));
    }
    e.with_children(|btn| {
        btn.spawn((
            Text::new("Feedback"),
            t.body_font_px(font_px),
            TextColor(t.brass_bright),
        ));
    });
}

/// The width of the Feedback pill, on desktop and on phones.
const FEEDBACK_W: [f32; 2] = [92., 76.];

/// Persistent top-edge Feedback pill visible across screens and custom modals without a header button.
pub(super) fn top_feedback_pill(
    frame: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    above_modal: bool,
) {
    if !snap.nodes.contains_key(&BTN_FEEDBACK_OPEN.id()) {
        return;
    }
    let compact = ctx.compact();
    let t = ctx.theme;
    // While a party is launching, the follow banner occupies the top
    // center. Place Feedback below the party badge and presence line.
    let following =
        !above_modal && snap.active_screen.as_str() == "screen.title" && has_banner(snap);
    let w = FEEDBACK_W[usize::from(compact)];
    let h = if compact { 44. } else { 28. };
    let below = if !snap.nodes.contains_key(&BADGE_PARTY_CODE.id()) {
        if compact { 8. } else { 20. }
    } else if compact {
        60.
    } else {
        78.
    };
    let anchor = if following {
        Node {
            top: Val::Px(below),
            right: Val::Px(if compact { 6. } else { 26. }),
            ..default()
        }
    } else {
        Node {
            top: Val::Px(4.),
            left: Val::Percent(50.),
            margin: UiRect::left(Val::Px(-w * 0.5)),
            ..default()
        }
    };
    frame
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(w),
                height: Val::Px(h),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(1.5)),
                ..anchor
            },
            t.metal.plate(Finish::Ready),
            BorderColor::all(t.brass),
            Hit::Node(BTN_FEEDBACK_OPEN.id()),
            QaTag(BTN_FEEDBACK_OPEN.id()),
            if above_modal {
                LAYER_MODAL
            } else {
                LAYER_SCREEN
            },
            ZIndex(if above_modal { 60 } else { 45 }),
        ))
        .with_children(|btn| {
            btn.spawn((
                Text::new("Feedback"),
                t.body_font_px(12.),
                TextColor(t.brass_bright),
            ));
        });
}

/// One row of direct solo starts. A party keeps the room flow instead.
fn solo_buttons(p: &mut ChildSpawnerCommands, ctx: &BuildCtx) {
    let t = ctx.theme;
    let compact = ctx.compact();
    p.spawn(pocket::line()).with_children(|row| {
        for (live, title, caption) in [
            (false, "Quick Duel", "Take turns"),
            (
                true,
                ui::model::live_mode::LiveMode::Standing.name(),
                "In real time",
            ),
        ] {
            let face = if live {
                Finish::Selected
            } else {
                Finish::Action
            };
            row.spawn((
                Node {
                    flex_grow: 1.,
                    flex_basis: Val::Px(0.),
                    height: Val::Px(if compact { 50. } else { 70. }),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    row_gap: Val::Px(2.),
                    ..default()
                },
                t.metal.plate(face),
                Hit::Solo { live },
                LAYER_MODAL,
                BorderColor::all(Color::NONE),
                BaseBorder::all(Color::NONE),
            ))
            .with_children(|tile| {
                tile.spawn((
                    Text::new(title),
                    t.body_font_px(if compact { 16. } else { 21. }),
                    TextColor(if live { t.cyan } else { t.void }),
                ));
                tile.spawn((
                    Text::new(caption),
                    t.body_font_px(if compact { 12. } else { 15. }),
                    TextColor(if live { t.parchment } else { t.void }),
                ));
            });
        }
    });
}

pub(super) fn console(
    scrim: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    modal: &QaId,
) {
    let t = ctx.theme;
    let simulator = *modal == MODAL_HUB_SIMULATOR.id();
    let solo = simulator && ctx.party.state.is_none();
    let compact = ctx.compact();
    let w = (ctx.usable_viewport().x - 28.).min(if compact { 520. } else { 610. });
    let gap = if compact && solo {
        4.
    } else if compact {
        6.
    } else {
        12.
    };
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
            t.metal.plate(Finish::Panel),
            BorderColor::all(Color::NONE),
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
                    t.header_font_px(if compact { 31. } else { 44. }),
                    TextColor(t.brass_bright),
                ));
                if simulator {
                    h.spawn(Node {
                        width: Val::Px(if compact { 110. } else { 127. }),
                        margin: UiRect::left(Val::Auto),
                        ..default()
                    })
                    .with_children(|controls| {
                        plate(
                            controls,
                            ctx,
                            snap,
                            BTN_HUB_MENU,
                            Some(LAYER_MODAL),
                            "Lab options",
                        )
                    });
                } else {
                    feedback_button(h, ctx, snap);
                }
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
                    Text::new(if solo {
                        format!(
                            "You vs Easy Bot · {}",
                            truncate_chars(n.value.as_deref().unwrap_or_default(), 20)
                        )
                    } else {
                        format!(
                            "Practice with {}",
                            truncate_chars(n.value.as_deref().unwrap_or_default(), 24)
                        )
                    }),
                    t.body_font_px(if compact { 14. } else { 17. }),
                    TextColor(t.cyan),
                    QaTag(id),
                    LAYER_MODAL,
                ));
            }
            if solo {
                solo_buttons(p, ctx);
            }
            let buttons: &[FixedId] = if simulator {
                &[
                    BTN_TITLE_QUICK_DUEL,
                    BTN_TITLE_SANDBOX,
                    BTN_TITLE_CREATE_ROOM,
                    BTN_TITLE_JOIN_ROOM,
                    BTN_PARTY_OPEN,
                    BTN_TITLE_REPLAY_IMPORT,
                ]
            } else {
                &[
                    BADGE_TITLE_PROFILE_PREVIEW,
                    BTN_TITLE_SETTINGS,
                    BTN_GLOBAL_MUTE,
                    BTN_HUB_RESET_LAB,
                    BTN_HUB_SIMULATOR,
                    BTN_TITLE_SPELLCRAFT,
                    BTN_TITLE_WARDROBE,
                    BTN_TITLE_WORLD_CANVAS,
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
                            if key == BTN_GLOBAL_MUTE {
                                if snap.nodes[&key.id()].selected {
                                    "Sound off"
                                } else {
                                    "Sound on"
                                }
                            } else {
                                &snap.nodes[&key.id()].label
                            },
                        );
                    }
                });
            }
            if simulator && !solo {
                let friend = ctx.party.practice_friend.and_then(|id| {
                    let party = ctx.party.state?;
                    party.members.iter().find(|m| m.id == id)
                });
                p.spawn((
                    Text::new(match friend {
                        Some(m) => {
                            let name = hub::short_name(&m.name);
                            format!(
                                "{}. Join in whenever you like.",
                                Status::Practice.sentence(&name)
                            )
                        }
                        None => "Practice is real time. Enter or leave whenever you like.".into(),
                    }),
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
            t.metal.plate(Finish::Panel),
            BorderColor::all(Color::NONE),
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
