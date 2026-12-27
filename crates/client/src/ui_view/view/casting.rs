//! The casting rail is the control surface of the Artificer's Focus. The
//! simulation owns the selection and charge. Only the gauge fills change
//! during a held cast, so the hovered socket never moves under the pointer.
use super::*;
use crate::ui_view::metalwork::Finish;
use ui::ids;

fn button_frame(apex: bool, selected: bool, cooling: bool) -> Finish {
    match (apex, selected, cooling) {
        (_, _, true) => Finish::Cooling,
        (true, true, _) => Finish::ApexSelected,
        (true, false, _) => Finish::Apex,
        (_, true, _) => Finish::Selected,
        _ => Finish::Ready,
    }
}

fn slot_ink(t: &Theme, selected: bool, apex: bool, dim: bool) -> Color {
    if dim {
        t.ash
    } else if apex {
        t.brass_bright
    } else if selected {
        Color::srgb_u8(158, 255, 246)
    } else {
        t.parchment
    }
}

fn small_image(
    parent: &mut ChildSpawnerCommands,
    image: &Handle<Image>,
    w: f32,
    h: f32,
    tint: Color,
) {
    parent.spawn((
        Node {
            width: Val::Px(w),
            height: Val::Px(h),
            flex_shrink: 0.,
            ..default()
        },
        ImageNode::new(image.clone()).with_color(tint),
    ));
}

/// Keep the instrument synchronized with the world-space aim marker.
pub(super) fn power(hud: &ui::HudFacts) -> f32 {
    hud.aim
        .as_ref()
        .map_or(0., |a| f32::from(a.power.min(100)) / 100.)
}

fn shortcut(key: &str) -> String {
    let key = key
        .strip_prefix('[')
        .and_then(|s| s.split_once("] "))
        .map_or("", |(s, _)| s);
    truncate_chars(key, 5)
}

/// Fit a whole, distinguishing word on narrow brass plates. Two spells
/// that start with the same material should never both read "Brimston…".
/// If two entries share the same ending, keep their unique modifier instead.
fn dial_name<'a>(
    label: &str,
    max_chars: usize,
    other_names: impl Iterator<Item = &'a str> + Clone,
) -> String {
    if label.chars().count() <= max_chars {
        return label.to_owned();
    }
    // "Water Liquid · Size" is a Water Liquid, not a "Size".
    fn base(name: &str) -> &str {
        name.split(" · ").next().unwrap_or(name)
    }
    let what = base(label);
    let unique = !other_names.clone().any(|other| base(other) == what);
    if unique && what.chars().count() <= max_chars {
        return what.to_owned();
    }
    let words = if unique { what } else { label };
    for word in words.split_whitespace().rev() {
        if word.chars().count() <= max_chars
            && word.chars().any(char::is_alphanumeric)
            && !other_names
                .clone()
                .any(|other| other.split_whitespace().any(|part| part == word))
        {
            return word.to_owned();
        }
    }
    // "Electricity Gas" beside "Electricity Ball" and "Acid Gas": no word is its own. "Elec. Gas" is.
    if let Some((first, last)) = what.split_once(' ')
        && let Some(last) = last.split_whitespace().next_back()
        && let Some(room) = max_chars.checked_sub(last.chars().count() + 2)
        && (3..first.chars().count()).contains(&room)
    {
        let short: String = first.chars().take(room.min(4)).collect();
        return format!("{short}. {last}");
    }
    truncate_chars(label, max_chars)
}

// Rounded-up advances of the 11 px body face. Reserving a full em for
// unfamiliar characters keeps a wide custom name inside the brass rim.
fn advance(c: char) -> f32 {
    match c {
        'i' | 'l' | '.' | ' ' | '!' => 2.5,
        'I' | '1' => 4.5,
        'M' | 'W' | 'm' | 'w' => 8.5,
        'a' | 't' => 7.5,
        c if c.is_ascii_alphanumeric() => 6.5,
        _ => 11.,
    }
}

pub(super) fn name_width(text: &str) -> f32 {
    text.chars().map(advance).sum()
}

fn telling(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    const SKIP: &str = "a an the and but or nor as at by for from in into of on onto to up off out with
        about above across after against along among around before behind below beneath beside between
        beyond down during inside near outside over past through toward towards under until upon via
        within without amid amongst despite except like per since than throughout underneath
        versus alongside besides concerning considering following opposite regarding
        round till unlike";
    !word.is_empty()
        && !SKIP
            .split_whitespace()
            .any(|w| w.eq_ignore_ascii_case(word))
}

/// Preserve the title in reading order whenever possible. If the whole
/// phrase won't fit, favour words that distinguish this shortcut from
/// the others, breaking ties in favour of the start of the name.
fn phone_name<'a>(
    label: &str,
    room: f32,
    slot: usize,
    others: impl Iterator<Item = &'a str> + Clone,
) -> String {
    let words: Vec<_> = label.split_whitespace().collect();
    let mut keys: Vec<_> = words.iter().copied().filter(|w| telling(w)).collect();
    if keys.is_empty() {
        return format!("#{}", slot + 1);
    }
    let name = words.join(" ");
    if name_width(&name) <= room {
        return name;
    }
    if let Some((left, right)) = name
        .match_indices(' ')
        .map(|(i, _)| (&name[..i], &name[i + 1..]))
        .filter(|(a, b)| {
            [a, b]
                .iter()
                .all(|s| name_width(s) <= room && s.split_whitespace().any(telling))
        })
        .min_by_key(|(a, b)| (name_width(a) - name_width(b)).abs() as u32)
    {
        return format!("{left}\n{right}");
    }
    // Preserve a distinctive suffix even in a book of very similar names.
    if keys.len() > 2 {
        let second = keys[1..].iter().find(|word| {
            !others
                .clone()
                .any(|s| s.split_whitespace().any(|w| w.eq_ignore_ascii_case(word)))
        });
        keys[1] = second.copied().unwrap_or(keys[keys.len() - 1]);
        keys.truncate(2);
    }
    keys.into_iter()
        .map(|word| {
            if name_width(word) <= room {
                return word.to_owned();
            }
            let mut used = 11.; // ellipsis
            let mut prefix: String = word
                .chars()
                .take_while(|c| {
                    used += advance(*c);
                    used <= room
                })
                .collect();
            prefix.push('…');
            prefix
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn dock(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    items: &[(Placement, &QaId, &UiNode)],
    dim: bool,
    live: Option<Layer>,
) {
    let compact = ctx.compact();
    let t = ctx.theme;
    let width = (ctx.usable_viewport().x - if compact { 222. } else { 32. })
        .clamp(320., if compact { 580. } else { 1188. });
    let slot_w = if compact {
        (width - 20.) / 7.
    } else {
        (width - 77.) / 8.
    };
    let alpha = if dim { 0.68 } else { 1. };
    let metal = &t.metal;
    parent
        .spawn((
            Node {
                width: Val::Percent(100.),
                max_width: Val::Px(if compact { 580. } else { 1188. }),
                align_items: AlignItems::Center,
                padding: UiRect::axes(
                    Val::Px(if compact { 4. } else { 12. }),
                    Val::Px(if compact { 3. } else { 5. }),
                ),
                column_gap: Val::Px(if compact { 2. } else { 4. }),
                ..default()
            },
            metal
                .plate(Finish::Rail)
                .with_color(Color::WHITE.with_alpha(alpha)),
        ))
        .with_children(|rail| {
            if !compact {
                for right in [false, true] {
                    let edge = Val::Px(-10.);
                    rail.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: if right { Val::Auto } else { edge },
                            right: if right { edge } else { Val::Auto },
                            height: Val::Px(24.),
                            width: Val::Px(24.),
                            ..default()
                        },
                        ImageNode {
                            flip_x: right,
                            ..ImageNode::new(metal.end.clone())
                                .with_color(Color::WHITE.with_alpha(alpha))
                        },
                    ));
                }
            }
            for (_, id, button) in items {
                let index = id
                    .as_str()
                    .strip_prefix("btn.hud.spell.")
                    .and_then(|i| i.parse::<usize>().ok());
                let utility = id.as_str() == "btn.hud.utility";
                if index.is_none() && !utility {
                    widget_styled(rail, ctx, id, button, live, dim);
                    continue;
                }
                let ready = button.enabled && !dim;
                let apex = !utility && ultimate(button);
                let selected = button.selected && !dim;
                let value = button.value.as_deref().unwrap_or_default();
                let turns = value.strip_prefix("CD: ");
                let spent = value == "USED";
                let cooling = turns.is_some() || spent;
                let ink = slot_ink(t, selected, apex, dim);
                let element = index
                    .and_then(|i| ctx.spell_colors.get(i).copied())
                    .unwrap_or(t.cyan);
                let edge = if selected {
                    if apex { t.brass_bright } else { t.cyan }
                } else {
                    Color::NONE
                };
                let icon_alpha = if dim {
                    0.61
                } else if cooling {
                    0.7
                } else {
                    1.
                };
                let frame = button_frame(apex, selected, cooling);
                let mut slot = rail.spawn((
                    Node {
                        flex_grow: if utility { 0.92 } else { 1. },
                        flex_basis: Val::Px(0.),
                        min_width: Val::Px(ui::MIN_TOUCH_TARGET as f32),
                        height: Val::Px(if compact { 50. } else { 56. }),
                        margin: UiRect::left(Val::Px(if utility { 7. } else { 0. })),
                        border: UiRect::all(Val::Px(1.)),
                        flex_direction: FlexDirection::Column,
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        row_gap: Val::Px(1.),
                        ..default()
                    },
                    metal
                        .plate(frame)
                        .with_color(Color::WHITE.with_alpha(alpha)),
                    BaseBorder::all(edge),
                    BorderColor::all(edge),
                ));
                if let Some(layer) = live {
                    slot.insert((
                        QaTag((*id).clone()),
                        layer,
                        // A cooling button is still a selection attempt. The HUD
                        // disarms the old gesture and explains why it was refused.
                        Hit::Node((*id).clone()),
                    ));
                }
                slot.with_children(|face| {
                    let hint = shortcut(&button.label);
                    if !compact && !hint.is_empty() {
                        face.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                top: Val::Px(5.),
                                left: Val::Px(6.),
                                height: Val::Px(20.),
                                min_width: Val::Px(21.),
                                padding: UiRect::horizontal(Val::Px(4.)),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                ..default()
                            },
                            metal
                                .plate(Finish::Keycap)
                                .with_color(Color::WHITE.with_alpha(alpha)),
                        ))
                        .with_children(|key| {
                            key.spawn((
                                Text::new(hint),
                                TextLayout::no_wrap(),
                                t.mono_font(11.5),
                                TextColor(ink),
                            ));
                        });
                    }
                    let label = strip_key_prefix(&button.label);
                    let others = items
                        .iter()
                        .filter(|(_, key, _)| key != id)
                        .map(|(_, _, node)| strip_key_prefix(&node.label));
                    let name = if compact {
                        phone_name(label, slot_w - 6., index.unwrap_or_default(), others)
                    } else {
                        dial_name(
                            label,
                            ((slot_w - 13.) / 7.35).clamp(10., 21.) as usize,
                            others,
                        )
                    };
                    let two_lines = compact && name.contains('\n');
                    let icon_size = if two_lines {
                        15.
                    } else if compact {
                        if cooling { 15. } else { 18. }
                    } else {
                        22.
                    };
                    let socket_size = if two_lines {
                        20.
                    } else if compact {
                        if cooling { 22. } else { 24. }
                    } else {
                        30.
                    };
                    face.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(2.),
                        ..default()
                    })
                    .with_children(|row| {
                        let custom = index.and_then(|i| ctx.anvil_textures.item(i));
                        let regular = index
                            .and_then(|i| ctx.spell_icons.get(i))
                            .and_then(|i| i.as_ref());
                        row.spawn((
                            Node {
                                width: Val::Px(socket_size),
                                height: Val::Px(socket_size),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                ..default()
                            },
                            ImageNode::new(metal.socket.clone())
                                .with_color(Color::WHITE.with_alpha(icon_alpha)),
                        ))
                        .with_children(|ring| {
                            if utility {
                                small_image(
                                    ring,
                                    &t.swift,
                                    21.,
                                    16.,
                                    t.cyan.with_alpha(icon_alpha),
                                );
                            } else if let Some(icon) = custom {
                                item_image(ring, icon, icon_size, icon_alpha);
                            } else if let Some(icon) = regular {
                                small_image(
                                    ring,
                                    icon,
                                    icon_size,
                                    icon_size,
                                    Color::WHITE.with_alpha(icon_alpha),
                                );
                            }
                        });
                        if compact && cooling {
                            small_image(row, &t.small_clock, 7., 9., t.amber.with_alpha(alpha));
                            row.spawn((
                                Text::new(turns.unwrap_or("–")),
                                t.body_font_px(13.),
                                TextColor(t.brass_bright.with_alpha(alpha)),
                            ));
                        }
                    });
                    if !compact {
                        face.spawn(Node {
                            position_type: PositionType::Absolute,
                            right: Val::Px(7.),
                            top: Val::Px(7.),
                            column_gap: Val::Px(3.),
                            align_items: AlignItems::Center,
                            ..default()
                        })
                        .with_children(|state| {
                            if cooling {
                                small_image(
                                    state,
                                    &t.small_clock,
                                    9.,
                                    12.,
                                    t.amber.with_alpha(alpha),
                                );
                                state.spawn((
                                    Text::new(turns.unwrap_or("–")),
                                    t.body_font_px(15.),
                                    TextColor(t.brass_bright.with_alpha(alpha)),
                                ));
                            } else if apex {
                                small_image(
                                    state,
                                    &t.rune_apex,
                                    15.,
                                    15.,
                                    t.brass_bright.with_alpha(alpha),
                                );
                            } else if ready {
                                small_image(state, &t.rune_delivery, 9., 9., element);
                            }
                        });
                    }
                    if selected {
                        // A raised pointer makes selection independent of hue.
                        face.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                top: Val::Px(-6.),
                                height: Val::Px(8.),
                                width: Val::Px(11.),
                                ..default()
                            },
                            ImageNode::new(t.down_arrow.clone()).with_color(edge),
                        ));
                    }
                    let mut title = face.spawn((
                        Text::new(name),
                        TextLayout::no_wrap().with_justify(Justify::Center),
                        t.body_font_px(if compact { 11. } else { 13. }),
                        TextColor(if cooling && !dim {
                            t.ash.mix(&ink, 0.5)
                        } else {
                            ink
                        }),
                        Node {
                            max_width: Val::Percent(96.),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                    ));
                    if two_lines {
                        title.insert(bevy::text::LineHeight::Px(11.));
                    }
                    face.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            bottom: Val::Px(if two_lines { 0. } else { 3. }),
                            width: Val::Percent(if selected { 58. } else { 24. }),
                            height: Val::Px(2.),
                            ..default()
                        },
                        BackgroundColor(element.with_alpha(if ready { 0.85 } else { 0.28 })),
                    ));
                });
            }
        });
}

/// The two small gauges sit above the sockets. Their fill is bound to the
/// real aim and hover facts so it also tracks a pull-back gesture.
fn gauge(row: &mut ChildSpawnerCommands, ctx: &BuildCtx, id: &QaId, value: f32) {
    let compact = ctx.compact();
    let t = ctx.theme;
    let color = t.brass_bright;
    row.spawn((
        Node {
            width: Val::Px(if compact { 86. } else { 145. }),
            height: Val::Px(if compact { 21. } else { 27. }),
            flex_shrink: 0.,
            padding: UiRect::horizontal(Val::Px(if compact { 5. } else { 8. })),
            align_items: AlignItems::Center,
            column_gap: Val::Px(if compact { 4. } else { 6. }),
            ..default()
        },
        t.metal.plate(Finish::Inset),
    ))
    .with_children(|g| {
        g.spawn((
            Text::new("Power"),
            TextLayout::no_wrap(),
            t.body_font_px(if compact { 10.5 } else { 13. }),
            TextColor(color),
        ));
        g.spawn((
            Node {
                flex_grow: 1.,
                height: Val::Px(if compact { 7. } else { 9. }),
                border: UiRect::all(Val::Px(1.)),
                ..default()
            },
            BackgroundColor(t.void),
            BorderColor::all(t.ink_border),
        ))
        .with_children(|channel| {
            channel
                .spawn((
                    Node {
                        width: Val::Percent(value * 100.),
                        height: Val::Percent(100.),
                        ..default()
                    },
                    BackgroundColor(color),
                    Bind {
                        id: id.clone(),
                        part: Part::ChargeFill,
                    },
                ))
                .with_children(|fill| {
                    fill.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            top: Val::Px(0.),
                            width: Val::Percent(100.),
                            height: Val::Px(1.),
                            ..default()
                        },
                        BackgroundColor(Color::WHITE.with_alpha(0.60)),
                    ));
                });
            for i in 1..5 {
                channel.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Percent(i as f32 * 20.),
                        width: Val::Px(1.),
                        height: Val::Percent(100.),
                        ..default()
                    },
                    BackgroundColor(t.void.with_alpha(0.72)),
                ));
            }
        });
    });
}

pub(super) fn gauges(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    if ctx.my_turn
        && let Some((_, spell)) = snap
            .nodes
            .iter()
            .find(|(id, n)| id.as_str().starts_with("btn.hud.spell.") && n.selected)
    {
        if snap.nodes.contains_key(&ids::HUD_AIM_POWER.id()) {
            gauge(parent, ctx, &ids::HUD_AIM_POWER.id(), power(ctx.hud));
        }
        spawn_spell_caption(parent, ctx, spell);
    }
    for (_, id, n) in items {
        // The gauge is drawn over the Artificer's head (`juice/hover.rs`). The node keeps its
        // value for readers of the UI tree.
        if *id != &ids::HUD_BAR_HOVER.id() {
            widget(parent, ctx, id, n, live);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phone_names_keep_the_telling_words() {
        let short = |s| phone_name(s, 41., 6, ["Storm Dart", "Ball of Fire"].into_iter());
        assert_eq!(short("Eye of the Storm"), "Eye\nStorm");
        assert_eq!(short("Steam Engine"), "Steam\nEngine");
        assert_eq!(short("Ball of Fire 2"), "Ball\n2");
        assert_eq!(short("Of THE!"), "#7");
        assert_eq!(short(" · › "), "#7");
        assert_eq!(short("   Ice   "), "Ice");
        assert_eq!(short("雨の嵐"), "雨の嵐");
        for name in [
            "🌀 🌀",
            "éclairs du ciel",
            "WWWWWWWWWWWWWWWWWWWW",
            "水と雷の嵐",
            "S5\n12",
            "Fire through the Ice",
        ] {
            let text = short(name);
            assert!((1..=2).contains(&text.lines().count()), "{text}");
            assert!(
                text.lines().all(|s| !s.is_empty() && name_width(s) <= 41.),
                "{text}"
            );
        }
    }

    #[test]
    fn narrow_names_keep_the_part_that_distinguishes_two_spells() {
        assert_eq!(
            dial_name("Brimstone Boulder", 8, ["Brimstone Mortar"].into_iter()),
            "Boulder"
        );
        assert_eq!(
            dial_name("Brimstone Mortar", 8, ["Brimstone Boulder"].into_iter()),
            "Mortar"
        );
        assert_eq!(
            dial_name("Magma Lance", 8, ["Frost Lance"].into_iter()),
            "Magma"
        );
        assert_eq!(
            dial_name("Acid Ball › Gas", 8, ["Ball", "Gas"].into_iter()),
            "Acid"
        );
        // A book built by hand, with the names the Workshop gives (session 3 of the QA).
        let book = [
            "Bounce Ball",
            "Electricity Gas",
            "Stone Brush · Size",
            "Lava Liquid · Size",
            "Electricity Ball",
            "Sticky Ball › Gas",
        ];
        let name = |i: usize, room| {
            let others = book.iter().enumerate().filter(|(k, _)| *k != i);
            dial_name(book[i], room, others.map(|(_, n)| *n))
        };
        assert_eq!(
            [1, 2, 3, 4].map(|i| name(i, 10)),
            ["Elec. Gas", "Brush", "Liquid", "Elec. Ball"]
        );
        assert_eq!([2, 3].map(|i| name(i, 14)), ["Stone Brush", "Lava Liquid"]);
        assert_eq!(
            dial_name("Water Liquid · Size", 14, ["Stone Brush"].into_iter()),
            "Water Liquid"
        );
        assert_eq!(
            dial_name("Ember Dart", 18, std::iter::empty()),
            "Ember Dart"
        );
    }
    #[test]
    fn focus_meter_tracks_actual_charge_and_bindings() {
        let mut f = ui::HudFacts::default();
        assert_eq!(power(&f), 0.);
        for n in [0, 1, 37, 100, 255] {
            f.aim = Some(ui::HudAim {
                angle: 420,
                power: n,
            });
            assert!((power(&f) - f32::from(n.min(100)) / 100.).abs() < f32::EPSILON);
        }
        assert_eq!(shortcut("[6/E] Spell"), "6/E");
        assert_eq!(shortcut("Quick"), "");
    }
}
