//! A non-interactive introduction to the selected book and arena. Keep
//! the controls in the same place when the player changes either choice.
use super::*;

pub(in crate::ui_view) struct LobbyGuide {
    actions: Option<[ui::model::OpeningMove; 3]>,
    icons: [Option<Handle<Image>>; sim::SLOTS],
    names: [String; sim::SLOTS],
    gold: [bool; sim::SLOTS],
}
impl LobbyGuide {
    pub(in crate::ui_view) fn load(model: &ui::UiModel, theme: &Theme) -> Option<Self> {
        if model.screen() != ui::model::Screen::LobbyRoom {
            return None;
        }
        let book = model.lobby_book()?;
        let cat = model.catalog();
        let actions = model.lobby_openers();
        let icons = std::array::from_fn(|i| theme.spell_icon(&cat.tables, book, i as u8));
        let names = std::array::from_fn(|i| cat.display_spell_name(book, i as u8));
        let gold = std::array::from_fn(|i| {
            book.slot(i as u8)
                .is_some_and(|(s, _)| sim::legacy_ultimate(&cat.tables, &s.0))
        });
        Some(Self {
            actions,
            icons,
            names,
            gold,
        })
    }
}

fn text(
    parent: &mut ChildSpawnerCommands,
    t: &Theme,
    label: impl Into<String>,
    size: f32,
    color: Color,
) {
    parent.spawn((
        Text::new(label),
        t.body_font_px(size),
        TextColor(color),
        TextLayout::justify(Justify::Center),
    ));
}

pub(super) fn opening(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    layer: Option<Layer>,
) {
    let Some(guide) = ctx.opening.as_ref() else {
        return;
    };
    let compact = ctx.compact() || ctx.usable_viewport().y < 630.;
    let t = ctx.theme;
    let gap = if compact { 4. } else { 10. };
    let mut group = parent.spawn(Node {
        width: Val::Percent(100.),
        flex_direction: FlexDirection::Column,
        flex_shrink: 0.,
        row_gap: Val::Px(gap),
        margin: UiRect::top(Val::Px(if compact { 6. } else { 13. })),
        ..default()
    });
    if let Some(layer) = layer {
        group.insert((QaTag(id.clone()), layer));
    }
    group.with_children(|g| {
        g.spawn((
            Text::new(if guide.actions.is_some() {
                "TRY THESE SPELLS"
            } else {
                "YOUR SHORTCUTS"
            }),
            t.body_font_px(if compact { 11. } else { 13. }),
            TextColor(t.brass_bright),
        ));
        g.spawn(Node {
            width: Val::Percent(100.),
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(gap),
            ..default()
        })
        .with_children(|row| {
            let card = Node {
                flex_direction: FlexDirection::Column,
                flex_grow: 1.,
                flex_basis: Val::Px(0.),
                min_width: Val::Px(0.),
                row_gap: Val::Px(if compact { 2. } else { 6. }),
                align_items: AlignItems::Center,
                padding: UiRect::axes(Val::Px(3.), Val::Px(if compact { 5. } else { 10. })),
                border: UiRect::top(Val::Px(2.)),
                ..default()
            };
            if let Some(actions) = guide.actions {
                for (action, accent) in actions.iter().zip([t.amber, t.cyan, t.brass_bright]) {
                    let i = usize::from(action.slot);
                    row.spawn((
                        card.clone(),
                        BackgroundColor(t.void.mix(&accent, 0.045)),
                        BorderColor::all(accent),
                    ))
                    .with_children(|col| {
                        col.spawn(Node {
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(if compact { 6. } else { 10. }),
                            ..default()
                        })
                        .with_children(|bar| {
                            if let Some(icon) = &guide.icons[i] {
                                item_image(bar, icon, if compact { 21. } else { 32. }, 1.);
                            }
                            text(
                                bar,
                                t,
                                format!("{} · {}", i + 1, action.role),
                                if compact { 12. } else { 16. },
                                accent,
                            );
                        });
                        text(
                            col,
                            t,
                            &guide.names[i],
                            if compact { 12. } else { 18. },
                            t.parchment,
                        );
                        text(col, t, action.tip, if compact { 11. } else { 14. }, t.ash);
                    });
                }
            } else {
                for (i, icon) in guide.icons.iter().enumerate() {
                    let accent = if guide.gold[i] {
                        t.brass_bright
                    } else {
                        t.cyan
                    };
                    row.spawn((
                        card.clone(),
                        BackgroundColor(t.void),
                        BorderColor::all(accent),
                    ))
                    .with_children(|col| {
                        if let Some(icon) = icon {
                            item_image(col, icon, if compact { 23. } else { 36. }, 1.);
                        }
                        text(
                            col,
                            t,
                            (i + 1).to_string(),
                            if compact { 12. } else { 15. },
                            accent,
                        );
                    });
                }
            }
        });
    });
}

/// The size estimate can exceed the six-seat room or a map's spawn
/// count. Keep the lobby recommendation within the playable range.
fn seat_hint(w: u16, h: u16, spawns: usize) -> String {
    let (min, max) = content::level::suggested_players(w, h);
    let available = spawns.min(usize::from(proto::MAX_SEATS)) as u8;
    let max = max.min(available);
    if min > max {
        format!("Roomy for {max}")
    } else if min == max {
        format!("Suits {min}")
    } else {
        format!("Suits {min}–{max}")
    }
}

fn compact_map_height(usable_height: f32, warning_height: f32) -> f32 {
    // The settings column ends above Ready. Reserve the map and rules rows,
    // including a wrapped rule summary, then the caption and optional warning.
    let column = usable_height * layout::COMPACT_LOBBY_BODY_PCT / 100.;
    (column - 120. - 20. - warning_height).max(36.)
}

pub(super) fn map(
    parent: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    layer: Option<Layer>,
) {
    let t = ctx.theme;
    let art = &ctx.canvases.arena;
    let viewport = ctx.usable_viewport();
    let compact = ctx.compact();
    let hint = art.size.map(|(w, h)| {
        let tier = content::MapSizeTier::of_dims(w, h);
        let seats = seat_hint(w, h, art.spawns);
        let warning = match content::MobileMapAdvisory::of_dims(w, h) {
            content::MobileMapAdvisory::None => None,
            content::MobileMapAdvisory::Soft => Some("Floods can slow phones"),
            content::MobileMapAdvisory::Strong => Some("Heavy on phones"),
        };
        let detail = format!(
            "{} {w}×{h} · {} spawns · {seats}",
            tier.short_label(),
            art.spawns
        );
        (detail, warning)
    });
    let extra = if hint.as_ref().is_some_and(|(_, s)| s.is_some()) {
        20.
    } else {
        0.
    };
    let (w, h) = if compact {
        (
            (viewport.x * 0.355 - 16.).min(350.),
            compact_map_height(viewport.y, extra),
        )
    } else {
        (
            (viewport.x * 0.34 - 28.).min(568.),
            (viewport.y * 0.68 - 189. - extra).max(76.),
        )
    };
    let width = w.min(h * 16. / 9.).max(40.).floor();
    let mut group = parent.spawn(Node {
        width: Val::Percent(100.),
        flex_direction: FlexDirection::Column,
        flex_shrink: 0.,
        align_items: AlignItems::Center,
        row_gap: Val::Px(if compact { 3. } else { 8. }),
        margin: UiRect::top(Val::Px(if compact { 1. } else { 10. })),
        ..default()
    });
    if let Some(layer) = layer {
        group.insert((QaTag(id.clone()), layer));
    }
    group.with_children(|col| {
        if let Some(image) = &art.image {
            col.spawn((
                Node {
                    width: Val::Px(width),
                    height: Val::Px((width * 9. / 16.).floor()),
                    flex_shrink: 0.,
                    border: UiRect::all(Val::Px(1.)),
                    ..default()
                },
                ImageNode::new(image.clone()),
                BorderColor::all(t.ink_border),
            ));
            if let Some((detail, note)) = hint {
                text(
                    col,
                    t,
                    detail,
                    if compact { 12. } else { 14. },
                    t.brass_bright,
                );
                if let Some(note) = note {
                    text(col, t, note, if compact { 12. } else { 14. }, t.amber);
                }
            }
        } else {
            text(
                col,
                t,
                "Custom map · no preview",
                if compact { 11. } else { 14. },
                t.ash,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{compact_map_height, seat_hint};

    #[test]
    fn short_phones_leave_room_for_spawn_counts_and_map_advice() {
        for height in [344., 360., 374., 390., 430.] {
            for extra in [0., 20.] {
                let h = compact_map_height(height, extra);
                assert!(h >= 64., "the thumbnail should still show the spawn marks");
                // The Live Trial summary occupies 116 px before the image.
                // A line of details needs another 18, including the gap.
                assert!(116. + h + 18. + extra <= height * 0.655);
            }
        }
    }

    #[test]
    fn lobby_never_suggests_more_players_than_can_join() {
        assert_eq!(seat_hint(512, 288, 4), "Suits 2–4");
        assert_eq!(seat_hint(512, 288, 2), "Suits 2");
        assert_eq!(seat_hint(1024, 576, 6), "Roomy for 6");
        assert_eq!(seat_hint(1024, 576, 12), "Roomy for 6");
    }
}
