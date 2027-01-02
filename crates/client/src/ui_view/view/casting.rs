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

/// Persistent entity handles for an in-place refreshable match-HUD dock button.
#[derive(Component, Clone, Debug)]
pub struct HudDockSlot {
    pub id: QaId,
    pub index: Option<usize>,
    pub compact: bool,
    pub dim: bool,
    pub apex: bool,
    pub two_lines: bool,
    pub slot_w: f32,
    pub element: Color,
    pub keycap_text: Option<Entity>,
    pub icon_row: Entity,
    pub socket: Entity,
    pub icon: Option<Entity>,
    pub icon_is_utility: bool,
    pub compact_cd_icon: Option<Entity>,
    pub compact_cd_text: Option<Entity>,
    pub desktop_used: Option<Entity>,
    pub desktop_cd_icon: Option<Entity>,
    pub desktop_cd_text: Option<Entity>,
    pub desktop_apex: Option<Entity>,
    pub desktop_ready: Option<Entity>,
    pub down_arrow: Entity,
    pub title_text: Entity,
    pub accent_bar: Entity,
}

/// Persistent entity handles for the Power gauge and selected-spell caption above the dock.
#[derive(Component, Clone, Debug)]
pub struct HudSelectionBar {
    pub compact: bool,
    pub usable_x: f32,
    pub power_gauge: Option<Entity>,
    pub caption_plate: Entity,
    pub stats_container: Entity,
    pub caption_text: Entity,
    pub last_selected: Option<QaId>,
    pub last_keeps: bool,
    pub last_stats: Option<String>,
}

/// The light over a spell that is still there after a Swift spell.
#[derive(Component)]
pub struct StillYours;

/// How long the light lasts.
const LIGHT_SECS: f32 = 0.9;

fn light(left: f32, steady: bool) -> f32 {
    if steady {
        0.14
    } else {
        0.26 * (left / LIGHT_SECS).clamp(0., 1.)
    }
}

/// A Swift spell takes nothing from the turn, but only its own button changed. Light up the others for a
/// moment. Nothing is done here at any other time.
#[allow(clippy::too_many_arguments)]
pub fn light_the_rest(
    mut commands: Commands,
    mut left: Local<f32>,
    clock: Option<Res<crate::game::SimClock>>,
    actors: Option<Res<crate::game::Actors>>,
    time: Res<Time>,
    cfg: Option<Res<crate::config::Config>>,
    theme: Option<Res<Theme>>,
    slots: Query<(Entity, &HudDockSlot)>,
    mut lights: Query<(Entity, &mut BackgroundColor), With<StillYours>>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let (Some(clock), Some(actors), Some(theme)) = (clock, actors, theme) else {
        return;
    };
    let steady = cfg.is_some_and(|c| c.fx.reduced_flash);
    if *left > 0. {
        *left -= time.delta_secs();
        for (e, mut color) in &mut lights {
            if *left <= 0. {
                commands.entity(e).despawn();
            } else {
                color.0 = theme.cyan.with_alpha(light(*left, steady));
            }
        }
    }
    let mine = |e: &sim::SimEvent| {
        matches!(*e, sim::SimEvent::SwiftCast { artificer, .. }
            if actors.local_seat.is_some()
                && actors.artificers.iter().any(|w| w.id == artificer && w.seat == actors.local_seat))
    };
    if !clock.frame_events.iter().any(mine) {
        return;
    }
    let ready: Vec<QaId> = super::super::core::with(|c| {
        if c.shell.model.hud_facts().live.is_some() {
            return Vec::new();
        }
        let snap = c.shell.snapshot_arc();
        let on = |(id, n): (&QaId, &UiNode)| n.enabled.then(|| id.clone());
        snap.nodes.iter().filter_map(on).collect()
    });
    for (e, _) in &lights {
        commands.entity(e).despawn();
    }
    for (slot, _) in (slots.iter()).filter(|(_, s)| s.index.is_some() && ready.contains(&s.id)) {
        let light = commands
            .spawn((
                StillYours,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.),
                    top: Val::Px(0.),
                    width: Val::Percent(100.),
                    height: Val::Percent(100.),
                    ..default()
                },
                BackgroundColor(theme.cyan.with_alpha(light(LIGHT_SECS, steady))),
            ))
            .id();
        commands.entity(slot).add_child(light);
        *left = LIGHT_SECS;
    }
}

pub(super) struct SlotLook {
    pub alpha: f32,
    pub ready: bool,
    pub selected: bool,
    pub spent: bool,
    pub cooling: bool,
    pub ink: Color,
    pub edge: Color,
    pub icon_alpha: f32,
    pub frame: Finish,
    pub tight: bool,
    pub bare: bool,
    pub icon_size: f32,
    pub socket_size: f32,
    pub wait_text: String,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn slot_look(
    t: &Theme,
    button: &UiNode,
    index: Option<usize>,
    waits: ui::model::DockCooldowns,
    compact: bool,
    dim: bool,
    apex: bool,
    two_lines: bool,
    slot_w: f32,
) -> SlotLook {
    let utility = index.is_none();
    let alpha = if dim { 0.68 } else { 1. };
    let ready = button.enabled && !dim;
    let selected = button.selected && !dim;
    let wait = index
        .and_then(|i| waits.spells.get(i).copied())
        .unwrap_or(waits.swift);
    let spent = utility && waits.swift_used;
    let cooling = wait > 0 || spent;
    let ink = slot_ink(t, selected, apex, dim);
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
    let tight = compact && cooling && slot_w < 54.;
    let icon_size = if tight {
        11.
    } else if two_lines {
        15.
    } else if compact {
        if cooling { 15. } else { 18. }
    } else {
        22.
    };
    let socket_size = if tight {
        13.
    } else if two_lines {
        20.
    } else if compact {
        if cooling { 22. } else { 24. }
    } else {
        30.
    };
    let wait_text = if cooling && !spent {
        short_wait(wait, waits.live)
    } else {
        String::new()
    };
    let bare =
        tight && cooling && (13. + 1. + 7. + 1. + name_width(&wait_text).ceil() > slot_w - 2.);
    SlotLook {
        alpha,
        ready,
        selected,
        spent,
        cooling,
        ink,
        edge,
        icon_alpha,
        frame,
        tight,
        bare,
        icon_size,
        socket_size,
        wait_text,
    }
}

fn small_image_id(
    parent: &mut ChildSpawnerCommands,
    image: &Handle<Image>,
    w: f32,
    h: f32,
    tint: Color,
    shown: bool,
) -> Entity {
    parent
        .spawn((
            Node {
                width: Val::Px(w),
                height: Val::Px(h),
                flex_shrink: 0.,
                display: if shown { Display::Flex } else { Display::None },
                ..default()
            },
            ImageNode::new(image.clone()).with_color(tint),
            if shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        ))
        .id()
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

mod names;
pub(super) use names::{clip, name_width};

pub(super) fn short_wait(count: u8, live: bool) -> String {
    if live {
        format!("{count}s")
    } else {
        count.to_string()
    }
}

/// The same hourglass marks a wait on both clocks, including Swift.
pub(super) fn countdown_ids(
    row: &mut ChildSpawnerCommands,
    t: &Theme,
    text: &str,
    px: f32,
    alpha: f32,
    shown: bool,
) -> (Entity, Entity) {
    let icon = small_image_id(
        row,
        &t.small_clock,
        7.,
        9.,
        t.amber.with_alpha(alpha),
        shown,
    );
    let label = row
        .spawn((
            Node {
                display: if shown { Display::Flex } else { Display::None },
                ..default()
            },
            Text::new(text),
            TextLayout::no_wrap(),
            t.body_font_px(px),
            TextColor(t.brass_bright.with_alpha(alpha)),
            if shown {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        ))
        .id();
    (icon, label)
}

/// The bottom row of a phone's match screen in CSS px: the seven spells between the stick and Swift.
/// `left` and `right` are the row's distances from the usable edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PhoneBar {
    pub left: f32,
    pub right: f32,
    /// Width of Swift, and of Pass above it.
    pub action: f32,
    pad: f32,
    gap: f32,
    slot: f32,
}

impl PhoneBar {
    const WIDE: f32 = 84.;
    const NARROW: f32 = 72.;

    /// The usual row needs 324 px for seven full targets. Where a small phone with cutouts has less,
    /// Swift and the gaps give way first. At 640 px with 59 px cutouts that keeps 44 px for every spell.
    /// Only below 522 usable px do the spells get narrower than that.
    pub fn plan(usable: f32) -> Self {
        let (left, right) = (124., 98.);
        let width = usable - left - right;
        if width >= 4. + 7. * ui::MIN_TOUCH_TARGET as f32 + 6. * 2. {
            return Self {
                left,
                right,
                action: Self::WIDE,
                pad: 4.,
                gap: 2.,
                slot: ((width.min(580.) - 20.) / 7.).max(ui::MIN_TOUCH_TARGET as f32),
            };
        }
        // The movement buttons end at 118 px, and Swift stands 8 px from the edge.
        let (left, right) = (120., 8. + Self::NARROW + 2.);
        let (pad, gap) = (3., 1.);
        Self {
            left,
            right,
            action: Self::NARROW,
            pad,
            gap,
            slot: (usable - left - right - 2. * pad - 6. * gap) / 7.,
        }
    }

    pub fn action_padding(self) -> f32 {
        if self.action < Self::WIDE { 1. } else { 4. }
    }

    /// Size of Swift's name.
    pub fn swift_px(self, name: &str) -> f32 {
        if self.action >= Self::WIDE {
            return if name.len() >= 10 { 11.5 } else { 13. };
        }
        // Between the 2 px borders of a ready button.
        let room = self.action - 2. * (2. + self.action_padding());
        [13., 11.5]
            .into_iter()
            .find(|px| (name_width(name) * px / 11.).ceil() <= room)
            .unwrap_or(11.)
    }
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
    let usable = ctx.usable_viewport().x;
    let bar = PhoneBar::plan(usable);
    let slot_w = if compact {
        bar.slot
    } else {
        ((usable - 32.).clamp(320., 1188.) - 77.) / 8.
    };
    let least = ui::MIN_TOUCH_TARGET as f32;
    let phone = compact.then(|| {
        let mut labels = [""; sim::SLOTS];
        for (_, id, button) in items {
            if let Some(i) = id
                .as_str()
                .strip_prefix("btn.hud.spell.")
                .and_then(|s| s.parse::<usize>().ok())
                && let Some(label) = labels.get_mut(i)
            {
                *label = strip_key_prefix(&button.label);
            }
        }
        // The title has 96% of the width between the two 1 px borders.
        let room = ((slot_w.floor() - 2.) * 0.96).floor();
        names::shortcuts(labels, ctx.custom_titles, room)
    });
    let alpha = if dim { 0.68 } else { 1. };
    let metal = &t.metal;
    parent
        .spawn((
            Node {
                width: Val::Percent(100.),
                max_width: Val::Px(if compact { 580. } else { 1188. }),
                align_items: AlignItems::Center,
                padding: UiRect::axes(
                    Val::Px(if compact { bar.pad } else { 12. }),
                    Val::Px(if compact { 3. } else { 5. }),
                ),
                column_gap: Val::Px(if compact { bar.gap } else { 4. }),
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
                let apex = !utility && ultimate(button);
                let element = index
                    .and_then(|i| ctx.spell_colors.get(i).copied())
                    .unwrap_or(t.cyan);
                let label = strip_key_prefix(&button.label);
                let others = items
                    .iter()
                    .filter(|(_, key, _)| key != id)
                    .map(|(_, _, node)| strip_key_prefix(&node.label));
                let name = if let Some(name) = index.and_then(|i| phone.as_ref()?.get(i)) {
                    name.clone()
                } else {
                    dial_name(
                        label,
                        ((slot_w - 13.) / 7.35).clamp(10., 21.) as usize,
                        others,
                    )
                };
                let two_lines = compact && name.contains('\n');
                let look = slot_look(
                    t, button, index, ctx.waits, compact, dim, apex, two_lines, slot_w,
                );
                let mut slot = rail.spawn((
                    Node {
                        flex_grow: if utility { 0.92 } else { 1. },
                        flex_basis: Val::Px(0.),
                        min_width: Val::Px(if compact { least.min(slot_w) } else { least }),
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
                        .plate(look.frame)
                        .with_color(Color::WHITE.with_alpha(look.alpha)),
                    BaseBorder::all(look.edge),
                    BorderColor::all(look.edge),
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
                let mut keycap_text = None;
                let mut icon_row_e = Entity::PLACEHOLDER;
                let mut socket_e = Entity::PLACEHOLDER;
                let mut icon_e = None;
                let mut compact_cd_icon = None;
                let mut compact_cd_text = None;
                let mut desktop_used = None;
                let mut desktop_cd_icon = None;
                let mut desktop_cd_text = None;
                let mut desktop_apex = None;
                let mut desktop_ready = None;
                let mut down_arrow_e = Entity::PLACEHOLDER;
                let mut title_text_e = Entity::PLACEHOLDER;
                let mut accent_bar_e = Entity::PLACEHOLDER;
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
                                .with_color(Color::WHITE.with_alpha(look.alpha)),
                        ))
                        .with_children(|key| {
                            keycap_text = Some(
                                key.spawn((
                                    Text::new(hint),
                                    TextLayout::no_wrap(),
                                    t.mono_font(11.5),
                                    TextColor(look.ink),
                                ))
                                .id(),
                            );
                        });
                    }
                    let mut row_cmd = face.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(if look.tight { 1. } else { 2. }),
                        ..default()
                    });
                    icon_row_e = row_cmd.id();
                    row_cmd.with_children(|row| {
                        let custom = index.and_then(|i| ctx.anvil_textures.item(i));
                        let regular = index
                            .and_then(|i| ctx.spell_icons.get(i))
                            .and_then(|i| i.as_ref());
                        let show_socket = !look.bare;
                        let mut sock_cmd = row.spawn((
                            Node {
                                width: Val::Px(look.socket_size),
                                height: Val::Px(look.socket_size),
                                align_items: AlignItems::Center,
                                justify_content: JustifyContent::Center,
                                display: if show_socket {
                                    Display::Flex
                                } else {
                                    Display::None
                                },
                                ..default()
                            },
                            ImageNode::new(metal.socket.clone())
                                .with_color(Color::WHITE.with_alpha(look.icon_alpha)),
                            if show_socket {
                                Visibility::Inherited
                            } else {
                                Visibility::Hidden
                            },
                        ));
                        socket_e = sock_cmd.id();
                        sock_cmd.with_children(|ring| {
                            if utility {
                                icon_e = Some(small_image_id(
                                    ring,
                                    &t.swift,
                                    21.,
                                    16.,
                                    t.cyan.with_alpha(look.icon_alpha),
                                    true,
                                ));
                            } else if let Some(icon) = custom {
                                icon_e = Some(small_image_id(
                                    ring,
                                    icon,
                                    look.icon_size,
                                    look.icon_size,
                                    Color::WHITE.with_alpha(look.icon_alpha),
                                    true,
                                ));
                            } else if let Some(icon) = regular {
                                icon_e = Some(small_image_id(
                                    ring,
                                    icon,
                                    look.icon_size,
                                    look.icon_size,
                                    Color::WHITE.with_alpha(look.icon_alpha),
                                    true,
                                ));
                            }
                        });
                        if compact {
                            let (ci, ct) = countdown_ids(
                                row,
                                t,
                                if look.cooling { &look.wait_text } else { "" },
                                if look.tight { 11. } else { 13. },
                                look.alpha,
                                look.cooling,
                            );
                            compact_cd_icon = Some(ci);
                            compact_cd_text = Some(ct);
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
                            if utility {
                                desktop_used = Some(
                                    state
                                        .spawn((
                                            Node {
                                                display: if look.spent {
                                                    Display::Flex
                                                } else {
                                                    Display::None
                                                },
                                                ..default()
                                            },
                                            Text::new("USED"),
                                            t.body_font_px(11.),
                                            TextColor(t.amber.with_alpha(look.alpha)),
                                            if look.spent {
                                                Visibility::Inherited
                                            } else {
                                                Visibility::Hidden
                                            },
                                        ))
                                        .id(),
                                );
                            }
                            let show_cd = !look.spent && look.cooling;
                            let (ci, ct) = countdown_ids(
                                state,
                                t,
                                if show_cd { &look.wait_text } else { "" },
                                15.,
                                look.alpha,
                                show_cd,
                            );
                            desktop_cd_icon = Some(ci);
                            desktop_cd_text = Some(ct);
                            if apex {
                                desktop_apex = Some(small_image_id(
                                    state,
                                    &t.rune_apex,
                                    15.,
                                    15.,
                                    t.brass_bright.with_alpha(look.alpha),
                                    !look.spent && !look.cooling,
                                ));
                            } else {
                                desktop_ready = Some(small_image_id(
                                    state,
                                    &t.rune_delivery,
                                    9.,
                                    9.,
                                    element,
                                    !look.spent && !look.cooling && look.ready,
                                ));
                            }
                        });
                    }
                    // A raised pointer makes selection independent of hue.
                    down_arrow_e = face
                        .spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                top: Val::Px(-6.),
                                height: Val::Px(8.),
                                width: Val::Px(11.),
                                display: if look.selected {
                                    Display::Flex
                                } else {
                                    Display::None
                                },
                                ..default()
                            },
                            ImageNode::new(t.down_arrow.clone()).with_color(look.edge),
                            if look.selected {
                                Visibility::Inherited
                            } else {
                                Visibility::Hidden
                            },
                        ))
                        .id();
                    let mut title = face.spawn((
                        Text::new(name),
                        TextLayout::no_wrap().with_justify(Justify::Center),
                        t.body_font_px(if compact { 11. } else { 13. }),
                        TextColor(if look.cooling && !dim {
                            t.ash.mix(&look.ink, 0.5)
                        } else {
                            look.ink
                        }),
                        Node {
                            max_width: Val::Percent(96.),
                            // Centred stack: four pixels below lift both rows
                            // and their socket by two, clear of the corner trim.
                            margin: UiRect::bottom(Val::Px(if two_lines { 4. } else { 0. })),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                    ));
                    if two_lines {
                        title.insert(bevy::text::LineHeight::Px(11.));
                    }
                    title_text_e = title.id();
                    accent_bar_e = face
                        .spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                bottom: Val::Px(if two_lines { 0. } else { 3. }),
                                width: Val::Percent(if look.selected { 58. } else { 24. }),
                                height: Val::Px(2.),
                                ..default()
                            },
                            BackgroundColor(element.with_alpha(if look.ready {
                                0.85
                            } else {
                                0.28
                            })),
                        ))
                        .id();
                });
                if live.is_some() {
                    slot.insert(HudDockSlot {
                        id: (*id).clone(),
                        index,
                        compact,
                        dim,
                        apex,
                        two_lines,
                        slot_w,
                        element,
                        keycap_text,
                        icon_row: icon_row_e,
                        socket: socket_e,
                        icon: icon_e,
                        icon_is_utility: utility,
                        compact_cd_icon,
                        compact_cd_text,
                        desktop_used,
                        desktop_cd_icon,
                        desktop_cd_text,
                        desktop_apex,
                        desktop_ready,
                        down_arrow: down_arrow_e,
                        title_text: title_text_e,
                        accent_bar: accent_bar_e,
                    });
                }
            }
        });
}

/// The two small gauges sit above the sockets. Their fill is bound to the
/// real aim and hover facts so it also tracks a pull-back gesture.
fn gauge(
    row: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    value: f32,
    shown: bool,
) -> Entity {
    let compact = ctx.compact();
    let t = ctx.theme;
    let color = t.brass_bright;
    let mut g_cmd = row.spawn((
        Node {
            width: Val::Px(if compact { 86. } else { 145. }),
            height: Val::Px(if compact { 21. } else { 27. }),
            flex_shrink: 0.,
            padding: UiRect::horizontal(Val::Px(if compact { 5. } else { 8. })),
            align_items: AlignItems::Center,
            column_gap: Val::Px(if compact { 4. } else { 6. }),
            display: if shown { Display::Flex } else { Display::None },
            ..default()
        },
        t.metal.plate(Finish::Inset),
        if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        },
    ));
    if compact {
        g_cmd.insert(crate::ui_view::roster::OverArena::default());
    }
    let id_entity = g_cmd.id();
    g_cmd.with_children(|g| {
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
    id_entity
}

pub(super) fn gauges(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    items: &[(Placement, &QaId, &UiNode)],
    live: Option<Layer>,
) {
    if ctx.my_turn {
        let selected_spell = in_hand(snap, ctx.hud);
        // A Swift spell always has its full power.
        let shown = selected_spell.is_some_and(|(id, _)| !is_swift(id));
        let power_gauge = snap
            .nodes
            .contains_key(&ids::HUD_AIM_POWER.id())
            .then(|| gauge(parent, ctx, &ids::HUD_AIM_POWER.id(), power(ctx.hud), shown));
        spawn_spell_caption(parent, ctx, selected_spell, power_gauge, live.is_some());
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
    fn a_phones_bar_only_changes_where_seven_full_targets_do_not_fit() {
        let full = ui::MIN_TOUCH_TARGET as f32;
        for usable in 320..1000 {
            let bar = PhoneBar::plan(usable as f32);
            let wide = usable >= 546;
            assert_eq!(bar.action == 84., wide, "{usable}: {bar:?}");
            assert_eq!((bar.left, bar.right) == (124., 98.), wide, "{usable}");
            assert_eq!(bar.slot >= full, usable >= 522, "{usable}: {bar:?}");
            assert!(bar.action >= full);
        }
        assert_eq!(PhoneBar::plan(640. - 2. * 59.).slot, full);
        let small = PhoneBar::plan(522.);
        for u in &crate::play::real_catalog().tables.utilities {
            let name = match ui::human_id(&u.id).as_str() {
                "Vine Grapple" => "Grapple".to_owned(),
                "Cleanse Splash" => "Cleanse".to_owned(),
                other => other.to_owned(),
            };
            let px = small.swift_px(&name);
            assert!(name_width(&name) * px / 11. <= 66., "{name} at {px}");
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
