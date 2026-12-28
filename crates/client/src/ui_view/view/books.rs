//! The player's books: the column beside the desktop editor and the full list (`modal.codex`).
//! Rows have a fixed height, so the open book can be brought into view without measuring them.
use super::*;
use std::collections::BTreeMap;
use ui::ids::*;

const COLUMN: &str = "forge.books";
const LIST: &str = "codex.list";
const GAP: f32 = 3.;
const COLUMN_ROW: f32 = 34.;
const LIST_ROW: f32 = 44.;
/// Eleven books.
const COLUMN_H: f32 = 11. * (COLUMN_ROW + GAP) - GAP;

/// Outer size of the full list for the space that the screen has.
fn panel(usable: Vec2, compact: bool) -> Vec2 {
    if compact {
        Vec2::new(
            (usable.x - 12.).min(900.),
            (usable.y - 8.).clamp(232., 440.),
        )
    } else {
        Vec2::new(860., 600.)
    }
}

fn pad(compact: bool) -> f32 {
    if compact { 6. } else { 16. }
}

/// Height of the line about kept books, with the gap below it.
const KEPT_H: f32 = 22.;

/// Height of the search above the list, with the gap below it.
const FIND_H: f32 = 50.;

fn list_height(room: &Room) -> f32 {
    // Border, padding, the row of buttons above and the gap below it.
    let height = panel(room.usable, room.compact).y - 4. - 2. * pad(room.compact) - 44. - 6.;
    let kept = if room.kept { KEPT_H } else { 0. };
    let find = if room.find { FIND_H } else { 0. };
    height - kept - find
}

/// What decides the height of the lists.
#[derive(Clone, Copy, Debug)]
pub(in crate::ui_view) struct Room {
    pub usable: Vec2,
    pub compact: bool,
    pub party: bool,
    /// The list says that some stored books cannot be opened.
    pub kept: bool,
    /// The list has its search field.
    pub find: bool,
}

/// Eight books and a full party of eight fit below each other.
fn column_height(party: bool) -> f32 {
    if party {
        8. * (COLUMN_ROW + GAP) - GAP
    } else {
        COLUMN_H
    }
}

/// Moves both lists just far enough to show the open book. `row` is its row in the full list, where
/// a search can leave it out.
pub(in crate::ui_view) fn reveal(
    offsets: &mut BTreeMap<&'static str, f32>,
    index: usize,
    row: Option<usize>,
    room: Room,
) {
    for (key, index, row, height) in [
        (COLUMN, index, COLUMN_ROW, column_height(room.party)),
        (LIST, row.unwrap_or(0), LIST_ROW, list_height(&room)),
    ] {
        let top = index as f32 * (row + GAP);
        let now = offsets.get(key).copied().unwrap_or(0.);
        let next = now.min(top).max(top + row - height).max(0.);
        offsets.insert(key, next);
    }
}

pub(super) fn small_tag(p: &mut ChildSpawnerCommands, t: &Theme, tag: &str) {
    p.spawn((
        Text::new(tag),
        t.body_font_px(10.),
        TextColor(t.ash),
        TextLayout::no_wrap(),
        Node {
            margin: UiRect::left(Val::Px(6.)),
            flex_shrink: 0.,
            ..default()
        },
    ));
}

/// Between the frames of a phone's 44 px tab.
const TAB_ROOM: f32 = 40.;

/// A name for the phone's 44 px tabs with its size: the largest that fits, and where even the smallest doesn't, as
/// for "mmmmmmm", an ellipsis in each word that is too wide.
pub(super) fn tab_name(name: &str) -> (String, f32) {
    let short = short_name(name);
    let widest = (short.lines().map(casting::name_width)).fold(0., f32::max);
    // The widths are those at 11 px.
    let fits = |px: f32| widest * px / 11. <= TAB_ROOM;
    if !short.contains('\n') {
        for px in [12., 11.] {
            if fits(px) {
                return (short, px);
            }
        }
    }
    let lines: Vec<_> = (short.lines())
        .map(|w| casting::clip(w, TAB_ROOM * 11. / 10.))
        .collect();
    (lines.join("\n"), 10.)
}

/// Up to three short lines, with the number of a copy.
fn short_name(name: &str) -> String {
    let words: Vec<_> = name
        .split_whitespace()
        .map(|w| truncate_chars(w, 7))
        .collect();
    let mut lines: Vec<_> = words.iter().take(3).cloned().collect();
    if words.len() > 3
        && let Some(last) = words.last().filter(|w| w.starts_with('('))
    {
        lines[2].clone_from(last);
    }
    lines.join("\n")
}

/// One book: its picture, name and small tag.
fn row(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
    height: f32,
) {
    let t = ctx.theme;
    let (fill, stroke) = frame_colors(t, id, n);
    let edge = if n.selected { t.brass_bright } else { stroke };
    let mut e = p.spawn((
        Node {
            width: Val::Percent(100.),
            height: Val::Px(height),
            flex_shrink: 0.,
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.),
            padding: UiRect::horizontal(Val::Px(6.)),
            border: UiRect::all(Val::Px(if n.selected { 2. } else { 1. })),
            ..default()
        },
        BackgroundColor(fill),
        BorderColor::all(edge),
        BaseBorder::all(edge),
    ));
    if let Some(layer) = live {
        e.insert((QaTag(id.clone()), Hit::Node(id.clone()), layer));
    }
    e.with_children(|b| {
        craft::small_book(b, t, n);
        b.spawn(Node {
            flex_grow: 1.,
            flex_basis: Val::Px(0.),
            min_width: Val::Px(0.),
            overflow: Overflow::clip(),
            ..default()
        })
        .with_children(|name| {
            name.spawn((
                Text::new(n.label.clone()),
                t.body_font_px(if height < 40. { 13. } else { 15. }),
                TextColor(if n.selected {
                    t.brass_bright
                } else {
                    t.parchment
                }),
                TextLayout::no_wrap(),
            ));
        });
        if let Some(tag) = n.value.as_deref().filter(|v| !v.is_empty()) {
            small_tag(b, t, tag);
        }
    });
}

fn scroller(key: &'static str, ctx: &BuildCtx, height: Val, max: Val) -> impl Bundle {
    (
        Node {
            width: Val::Percent(100.),
            height,
            max_height: max,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(GAP),
            flex_shrink: 0.,
            overflow: Overflow::scroll_y(),
            ..default()
        },
        ScrollClip(key),
        ctx.scroll_pos(key),
    )
}

fn rows(snap: &UiSnapshot, family: ui::ids::FamilyId) -> Vec<(QaId, &UiNode)> {
    (0..)
        .map_while(|i| family.at(i))
        .filter_map(|id| snap.nodes.get(&id).map(|n| (id, n)))
        .collect()
}

/// The sentence about books that this version cannot open, if there are any.
fn kept_line(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
    height: Val,
) {
    let id = READOUT_CODEX_KEPT.id();
    let Some(note) = snap.nodes.get(&id).and_then(|n| n.value.clone()) else {
        return;
    };
    let mut line = p.spawn((
        Text::new(note),
        ctx.theme.body_font_px(12.),
        TextColor(ctx.theme.amber),
        Node {
            height,
            flex_shrink: 0.,
            ..default()
        },
    ));
    if let Some(layer) = live {
        line.insert((QaTag(id), layer));
    }
}

/// The search as it is shown: what it is for as long as nobody uses it.
pub(super) fn find_text(n: &UiNode, focused: bool) -> String {
    match n.value.as_deref() {
        None | Some("") if !focused => n.label.clone(),
        value => input_text(value.unwrap_or_default(), focused),
    }
}

fn find_field(p: &mut ChildSpawnerCommands, ctx: &BuildCtx, n: &UiNode) {
    let t = ctx.theme;
    let id = INPUT_CODEX_FIND.id();
    let focused = ctx.focus == Some(&id);
    let edge = if focused {
        t.brass_bright
    } else {
        t.ink_border
    };
    p.spawn((
        QaTag(id.clone()),
        Hit::Node(id.clone()),
        LAYER_MODAL,
        Node {
            flex_grow: 1.,
            flex_basis: Val::Px(0.),
            min_width: Val::Px(0.),
            height: Val::Px(44.),
            align_items: AlignItems::Center,
            // The end of a long text stays in view while typing.
            justify_content: if focused {
                JustifyContent::FlexEnd
            } else {
                JustifyContent::FlexStart
            },
            padding: UiRect::horizontal(Val::Px(8.)),
            border: UiRect::all(Val::Px(if focused { 2. } else { 1. })),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(t.void),
        BorderColor::all(edge),
        BaseBorder::all(edge),
    ))
    .with_children(|b| {
        b.spawn((
            Text::new(find_text(n, focused)),
            t.body_font_px(14.),
            TextColor(
                if focused || n.value.as_deref().is_some_and(|v| !v.is_empty()) {
                    t.parchment
                } else {
                    t.ash
                },
            ),
            TextLayout::no_wrap(),
            Node {
                flex_shrink: 0.,
                ..default()
            },
            Bind {
                id: id.clone(),
                part: Part::Input,
            },
        ));
    });
}

/// The desktop editor's column.
pub(super) fn column(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    live: Option<Layer>,
) {
    let party = ctx.party.state.is_some();
    if !party {
        craft::tab_heading(p, ctx.theme, "My books");
    }
    let mut list = p.spawn(scroller(
        COLUMN,
        ctx,
        Val::Auto,
        Val::Px(column_height(party)),
    ));
    if let Some(layer) = live {
        list.insert(layer);
    }
    list.with_children(|l| {
        for (id, n) in rows(snap, TAB_CRAFT_BOOK) {
            row(l, ctx, &id, n, live, COLUMN_ROW);
        }
    });
    kept_line(p, ctx, snap, live, Val::Auto);
    p.spawn(pocket::line()).with_children(|r| {
        for (key, label) in [
            (BTN_CRAFT_ADD_BOOK, "Add book"),
            (BTN_CRAFT_BOOKS, "Edit list"),
        ] {
            if let Some(n) = snap.nodes.get(&key.id()) {
                pocket::button(r, ctx, &key.id(), n, live, label, None);
            }
        }
    });
}

/// `modal.codex`: the list on the left, what can be done to the open book on the right.
pub(super) fn manager(scrim: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot) {
    let t = ctx.theme;
    let compact = ctx.compact();
    let usable = ctx.usable_viewport();
    let size = panel(usable, compact);
    let lay = Some(LAYER_MODAL);
    let find = snap.nodes.get(&INPUT_CODEX_FIND.id());
    let room = Room {
        usable,
        compact,
        party: false,
        kept: snap.nodes.contains_key(&READOUT_CODEX_KEPT.id()),
        find: find.is_some(),
    };
    let list_h = list_height(&room);
    // The buttons beside the list keep the whole height.
    let body_h = list_h + if room.find { FIND_H } else { 0. };
    let button = |p: &mut ChildSpawnerCommands, key: FixedId| {
        if let Some(n) = snap.nodes.get(&key.id()) {
            pocket::button(p, ctx, &key.id(), n, lay, &n.label, None);
        }
    };
    scrim
        .spawn((
            QaTag(MODAL_CODEX.id()),
            LAYER_MODAL,
            Hit::Blocker,
            Node {
                width: Val::Px(size.x),
                height: Val::Px(size.y),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(pad(compact))),
                row_gap: Val::Px(6.),
                border: UiRect::all(Val::Px(2.)),
                ..default()
            },
            BackgroundColor(t.slate_bg),
            BorderColor::all(t.brass),
        ))
        .with_children(|panel| {
            panel.spawn(pocket::line()).with_children(|top| {
                top.spawn((
                    Text::new(snap.nodes[&MODAL_CODEX.id()].label.clone()),
                    t.header_font_px(if compact { 22. } else { 32. }),
                    TextColor(t.brass_bright),
                    TextLayout::no_wrap(),
                ));
                if let Some(count) = snap.nodes.get(&READOUT_CODEX_COUNT.id()) {
                    let text = count.value.clone().unwrap_or_default();
                    let full = text == ui::codex::FULL;
                    top.spawn((
                        QaTag(READOUT_CODEX_COUNT.id()),
                        LAYER_MODAL,
                        Text::new(text),
                        t.body_font_px(if full || compact { 12. } else { 15. }),
                        TextColor(if full { t.amber } else { t.ash }),
                        Node {
                            flex_grow: 1.,
                            flex_basis: Val::Px(0.),
                            margin: UiRect::horizontal(Val::Px(8.)),
                            ..default()
                        },
                    ));
                }
                top.spawn(Node {
                    width: Val::Px(if compact { 220. } else { 260. }),
                    column_gap: Val::Px(5.),
                    ..default()
                })
                .with_children(|b| {
                    button(b, BTN_CODEX_ADD);
                    button(b, BTN_CODEX_CLOSE);
                });
                hideout::feedback_button(top, ctx, snap);
            });
            kept_line(panel, ctx, snap, lay, Val::Px(KEPT_H - 6.));
            panel
                .spawn(Node {
                    width: Val::Percent(100.),
                    column_gap: Val::Px(if compact { 8. } else { 14. }),
                    ..default()
                })
                .with_children(|body| {
                    let height = Val::Px(list_h);
                    body.spawn(Node {
                        flex_grow: 1.,
                        flex_basis: Val::Px(0.),
                        min_width: Val::Px(0.),
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(FIND_H - 44.),
                        ..default()
                    })
                    .with_children(|left| {
                        if let Some(n) = find {
                            left.spawn(pocket::line()).with_children(|r| {
                                find_field(r, ctx, n);
                                r.spawn(Node {
                                    width: Val::Px(110.),
                                    flex_shrink: 0.,
                                    ..default()
                                })
                                .with_children(|b| {
                                    button(b, BTN_CODEX_SORT);
                                    button(b, BTN_CODEX_FIND_CLEAR);
                                });
                            });
                        }
                        left.spawn((scroller(LIST, ctx, height, height), LAYER_MODAL))
                            .with_children(|l| {
                                for (id, n) in rows(snap, TAB_CODEX_BOOK) {
                                    row(l, ctx, &id, n, lay, LIST_ROW);
                                }
                            });
                    });
                    body.spawn(Node {
                        width: Val::Px(if compact { 290. } else { 340. }),
                        flex_shrink: 0.,
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(if compact { 4. } else { 8. }),
                        ..default()
                    })
                    .with_children(|side| {
                        let name = INPUT_CODEX_NAME.id();
                        widget(side, ctx, &name, &snap.nodes[&name], lay);
                        for pair in [
                            [BTN_CODEX_UP, BTN_CODEX_DOWN],
                            [BTN_CODEX_COPY, BTN_CODEX_RESET],
                            [BTN_CODEX_REMOVE, BTN_CODEX_UNDO],
                        ] {
                            side.spawn(pocket::line()).with_children(|r| {
                                for key in pair {
                                    button(r, key);
                                }
                            });
                        }
                        // Beside the list, not at its end: always in view after a removal.
                        let again = rows(snap, BTN_CODEX_AGAIN);
                        if again.is_empty() {
                            return;
                        }
                        if body_h >= 270. && again.len() < 4 {
                            side.spawn((
                                Text::new(again[0].1.label.clone()),
                                t.body_font_px(11.),
                                TextColor(t.ash),
                            ));
                        }
                        side.spawn(Node {
                            flex_wrap: FlexWrap::Wrap,
                            row_gap: Val::Px(4.),
                            ..pocket::line()
                        })
                        .with_children(|r| {
                            for (id, n) in again {
                                let label = format!("+ {}", n.value.as_deref().unwrap_or(""));
                                r.spawn(Node {
                                    flex_grow: 1.,
                                    min_width: Val::Percent(31.),
                                    ..default()
                                })
                                .with_children(|cell| {
                                    pocket::button(cell, ctx, &id, n, lay, &label, None);
                                });
                            }
                        });
                    });
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_keep_the_number_of_a_copy() {
        assert_eq!(short_name("Ignis"), "Ignis");
        assert_eq!(short_name("New book (57)"), "New\nbook\n(57)");
        assert_eq!(short_name("A long old name (3)"), "A\nlong\n(3)");
        assert_eq!(short_name("Nightbird").chars().count(), 7);
        assert_eq!(tab_name("Ignis"), ("Ignis".into(), 12.));
        assert_eq!(tab_name("New book (57)"), ("New\nbook\n(57)".into(), 10.));
        let (wide, px) = tab_name("WWWWWWW mmmmmm (3)");
        let mut lines = wide.lines();
        assert!(
            lines.all(|l| casting::name_width(l) * px / 11. <= TAB_ROOM),
            "{wide}"
        );
        assert!(wide.ends_with("(3)") && wide.contains('…'), "{wide}");
    }

    #[test]
    fn the_open_book_is_always_in_view() {
        for (x, y, compact, party, kept, find) in [
            (800., 360., true, false, false, true),
            (800., 360., true, false, true, true),
            (667., 375., true, false, false, true),
            (568., 270., true, false, false, true),
            (568., 270., true, false, false, false),
            (1280., 720., false, false, true, true),
            (1280., 720., false, true, false, false),
        ] {
            let usable = Vec2::new(x, y);
            let mut offsets = BTreeMap::new();
            for index in [0, 5, 59, 58, 40, 2, 127, 0] {
                let room = Room {
                    usable,
                    compact,
                    party,
                    kept,
                    find,
                };
                reveal(&mut offsets, index, Some(index), room);
                for (key, row, height) in [
                    (COLUMN, COLUMN_ROW, column_height(party)),
                    (LIST, LIST_ROW, list_height(&room)),
                ] {
                    let y = index as f32 * (row + GAP) - offsets[key];
                    assert!(height >= 3. * row, "{usable}: {height}");
                    assert!(y >= 0. && y + row <= height + 0.01, "{key} {index}: {y}");
                }
            }
            // A search that leaves the open book out starts at the top.
            let room = Room {
                usable,
                compact,
                party,
                kept,
                find,
            };
            reveal(&mut offsets, 90, None, room);
            assert_eq!(offsets[LIST], 0.);
        }
    }
}
