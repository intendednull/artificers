//! A rune on its way along the Spellcraft rail: where it would land, paging while it is held near
//! an end, and the marker that shows the place before the player lets go.

use std::collections::BTreeMap;

use bevy::prelude::*;
use ui::{QaId, UiSnapshot};

use super::core::{self, Core};
use super::theme::Theme;

const SLOT: &str = "slot.craft.rune.";
const CARD: &str = "card.craft.rune.";
/// The pointer may leave the row by this much: a finger covers what it carries.
const REACH: f32 = 16.0;
/// Held this close to an end, the rail pages: first after a moment, so passing by does nothing.
const EDGE: f32 = 26.0;
const FIRST_MS: f32 = 350.0;
const NEXT_MS: f32 = 190.0;

/// What the marker shows (window logical px).
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    label: String,
    at: Vec2,
    touch: bool,
    mark: Option<Rect>,
}

/// A slot to drop on, and the line between two cards where the rune goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Landing {
    pub to: QaId,
    pub mark: Rect,
}

/// The way the rail is paging, and how long until its next step.
#[derive(Default)]
pub struct Paging {
    dir: i32,
    left_ms: f32,
}

fn ordinal(id: &QaId) -> Option<usize> {
    id.as_str().strip_prefix(SLOT)?.parse().ok()
}

/// A filled slot or an affordable card: something that can be carried.
pub fn carries(snap: &UiSnapshot, id: &QaId) -> bool {
    (id.as_str().starts_with(SLOT) || id.as_str().starts_with(CARD))
        && (snap.nodes.get(id)).is_none_or(|n| n.enabled && !n.label.starts_with('('))
}

fn logical(r: &ui::Rect) -> Rect {
    IRect::new(r.x, r.y, r.x + r.w, r.y + r.h).as_rect()
}

type Slots = Vec<(usize, QaId, Rect)>;

/// The rail's slots on screen, left to right, and the row they fill.
fn row(bounds: &BTreeMap<QaId, ui::Rect>, snap: &UiSnapshot) -> Option<(Slots, Rect)> {
    let mut slots: Slots = bounds
        .iter()
        .filter(|(id, _)| snap.nodes.contains_key(*id))
        .filter_map(|(id, r)| Some((ordinal(id)?, id.clone(), logical(r))))
        .collect();
    slots.sort_by_key(|s| s.0);
    let all = (slots.iter().map(|s| s.2)).reduce(|a, b| a.union(b))?;
    Some((slots, all))
}

/// Where a rune let go at `p` lands: at the nearest slot, also between two cards and over the
/// arrows. `None` away from the rail and where it would stay in place.
pub fn landing(
    bounds: &BTreeMap<QaId, ui::Rect>,
    snap: &UiSnapshot,
    from: &QaId,
    p: Vec2,
) -> Option<Landing> {
    let (slots, all) = row(bounds, snap)?;
    // The arrows are 44 px wide.
    if !Rect::from_corners(all.min - vec2(60., REACH), all.max + vec2(60., REACH)).contains(p) {
        return None;
    }
    let (at, to, r) = slots.into_iter().min_by(|a, b| {
        let far = |r: &Rect| (r.center().x - p.x).abs();
        far(&a.2).total_cmp(&far(&b.2))
    })?;
    let open_end = snap.nodes.get(&to)?.label.starts_with('(');
    let src = ordinal(from);
    if src == Some(at) || (open_end && src.is_some_and(|s| s + 1 == at)) {
        return None;
    }
    // The model puts a rune that moves right behind the one it is dropped on, and any other before.
    let x = if src.is_some_and(|s| s < at) && !open_end {
        r.max.x + 1.
    } else {
        r.min.x - 1.
    };
    let mark = Rect::from_center_size(vec2(x, r.center().y), vec2(4., r.height() + 10.));
    Some(Landing { to, mark })
}

/// Which way to page with the pointer at `p`: near an end of a rail that goes on there.
fn edge(bounds: &BTreeMap<QaId, ui::Rect>, snap: &UiSnapshot, p: Vec2) -> i32 {
    let Some((slots, all)) = row(bounds, snap) else {
        return 0;
    };
    if p.y < all.min.y - REACH || p.y > all.max.y + REACH {
        return 0;
    }
    let on = |id: ui::ids::FixedId| snap.nodes.get(&id.id()).is_some_and(|n| n.enabled);
    let near = EDGE.min(slots[0].2.width() * 0.4);
    if p.x > all.max.x - near && p.x < all.max.x + 60. && on(ui::ids::BTN_CRAFT_RAIL_NEXT) {
        1
    } else if p.x < all.min.x + near && p.x > all.min.x - 60. && on(ui::ids::BTN_CRAFT_RAIL_PREV) {
        -1
    } else {
        0
    }
}

/// One frame of a drag from `from` with the pointer at `p`, or of none.
pub fn follow(
    c: &mut Core,
    snap: &UiSnapshot,
    paging: &mut Paging,
    drag: Option<(&QaId, Vec2, bool)>,
    dt_ms: f32,
) {
    let Some((from, at, touch)) = drag else {
        *paging = Paging::default();
        c.rail_drag = None;
        return;
    };
    let dir = edge(&c.bounds, snap, at);
    if dir != paging.dir {
        *paging = Paging {
            dir,
            left_ms: FIRST_MS,
        };
    } else if dir != 0 {
        paging.left_ms -= dt_ms;
        if paging.left_ms <= 0. {
            paging.left_ms = NEXT_MS;
            c.shell.model.scroll_rail(dir);
            c.synced = false;
        }
    }
    // The label outlives the slot, which may have been paged away.
    let label = match (snap.nodes.get(from), c.rail_drag.take()) {
        (_, Some(shown)) => shown.label,
        (Some(n), None) => n.label.clone(),
        (None, None) => return,
    };
    let mark = landing(&c.bounds, snap, from, at).map(|l| l.mark);
    c.rail_drag = Some(Shown {
        label,
        at,
        touch,
        mark,
    });
}

#[derive(Component)]
pub struct Mark;
#[derive(Component)]
pub struct Carried;

pub fn setup(mut commands: Commands, theme: Res<Theme>) {
    let node = || Node {
        position_type: PositionType::Absolute,
        ..default()
    };
    commands.spawn((
        Mark,
        node(),
        BackgroundColor(theme.brass_bright),
        BoxShadow::new(
            theme.brass_bright.with_alpha(0.7),
            Val::ZERO,
            Val::ZERO,
            Val::Px(1.),
            Val::Px(6.),
        ),
        GlobalZIndex(24),
        Visibility::Hidden,
    ));
    commands
        .spawn((
            Carried,
            Node {
                padding: UiRect::axes(Val::Px(8.), Val::Px(4.)),
                border: UiRect::all(Val::Px(1.)),
                ..node()
            },
            BackgroundColor(theme.slate_panel),
            BorderColor::all(theme.brass_bright),
            GlobalZIndex(24),
            Visibility::Hidden,
        ))
        .with_children(|p| {
            p.spawn((
                Text::new(""),
                theme.body_font_px(13.),
                TextColor(theme.parchment),
            ));
        });
}

type Part<'w, 's, T, O> =
    Single<'w, 's, (&'static mut Node, &'static mut Visibility), (With<T>, Without<O>)>;

pub fn update(
    scale: Res<UiScale>,
    mut last: Local<Option<Shown>>,
    mark: Part<Mark, Carried>,
    carried: Part<Carried, Mark>,
    kids: Single<&Children, With<Carried>>,
    mut texts: Query<&mut Text>,
) {
    let shown = core::with(|c| c.rail_drag.clone());
    if shown == *last {
        return;
    }
    let k = scale.0.max(0.01);
    let see = |on| {
        if on {
            Visibility::Visible
        } else {
            Visibility::Hidden
        }
    };
    let (mut node, mut vis) = mark.into_inner();
    let line = shown.as_ref().and_then(|s| s.mark);
    *vis = see(line.is_some());
    if let Some(r) = line {
        (node.left, node.top) = (Val::Px(r.min.x / k), Val::Px(r.min.y / k));
        (node.width, node.height) = (Val::Px(r.width() / k), Val::Px(r.height() / k));
    }
    let (mut node, mut vis) = carried.into_inner();
    *vis = see(shown.is_some());
    if let Some(s) = &shown {
        // Beside the cursor, and above a finger.
        let at = s.at / k
            + if s.touch {
                vec2(-30., -62.)
            } else {
                vec2(14., 12.)
            };
        (node.left, node.top) = (Val::Px(at.x), Val::Px(at.y));
        if let Some(mut text) = kids.first().and_then(|&e| texts.get_mut(e).ok()) {
            text.set_if_neq(Text::new(s.label.clone()));
        }
    }
    *last = shown;
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::{Role, UiNode, ids};

    fn slot(i: u16) -> QaId {
        ids::SLOT_CRAFT_RUNE.at(i).unwrap()
    }

    /// Slots 4 to 8 of a longer spell, 70 px wide and 6 px apart from x = 100; 8 is the open end.
    fn rail(next: bool) -> (BTreeMap<QaId, ui::Rect>, UiSnapshot) {
        let mut snap = Core::new().shell.snapshot();
        snap.nodes.clear();
        let mut bounds = BTreeMap::new();
        for i in 4..=8 {
            let x = 100 + 76 * i32::from(i - 4);
            let label = if i == 8 { "(empty)" } else { "Ball" };
            snap.nodes.insert(slot(i), UiNode::new(Role::Slot, label));
            bounds.insert(
                slot(i),
                ui::Rect {
                    x,
                    y: 200,
                    w: 70,
                    h: 86,
                },
            );
        }
        for (id, on) in [
            (ids::BTN_CRAFT_RAIL_PREV, true),
            (ids::BTN_CRAFT_RAIL_NEXT, next),
        ] {
            let mut arrow = UiNode::new(Role::Button, "");
            arrow.enabled = on;
            snap.nodes.insert(id.id(), arrow);
        }
        (bounds, snap)
    }

    #[test]
    fn the_marker_stands_where_the_model_puts_the_rune() {
        let (bounds, snap) = rail(true);
        let at = |from: QaId, x: f32, y: f32| {
            landing(&bounds, &snap, &from, vec2(x, y)).map(|l| (l.to, l.mark.center().x))
        };
        // To the right it goes behind the card, to the left and from the library before it.
        assert_eq!(at(slot(5), 280., 240.), Some((slot(6), 323.)));
        assert_eq!(at(slot(7), 280., 240.), Some((slot(6), 251.)));
        let card = ids::CARD_CRAFT_RUNE.named("ball").unwrap();
        assert_eq!(at(card.clone(), 280., 240.), Some((slot(6), 251.)));
        assert_eq!(at(card, 440., 240.), Some((slot(8), 403.)));
        // From a slot that was paged away, on either side.
        assert_eq!(at(slot(0), 110., 240.), Some((slot(4), 171.)));
        assert_eq!(at(slot(12), 110., 240.), Some((slot(4), 99.)));
        // Between two cards and over an arrow the nearest one counts.
        assert_eq!(at(slot(4), 249., 240.).unwrap().0, slot(5));
        assert_eq!(at(slot(7), 70., 240.).unwrap().0, slot(4));
        // In place, or away from the rail: nothing.
        assert_eq!(at(slot(6), 280., 240.), None);
        assert_eq!(
            at(slot(7), 440., 240.),
            None,
            "the last rune at the open end"
        );
        assert_eq!(at(slot(5), 280., 320.), None);
    }

    #[test]
    fn a_rune_held_near_an_end_pages_after_a_moment_and_only_where_the_rail_goes_on() {
        let (bounds, snap) = rail(true);
        let dir = |p| edge(&bounds, &snap, p);
        assert_eq!(dir(vec2(465., 240.)), 1);
        assert_eq!(dir(vec2(500., 240.)), 1, "over the arrow");
        assert_eq!(dir(vec2(105., 240.)), -1);
        assert_eq!(dir(vec2(280., 240.)), 0);
        assert_eq!(dir(vec2(465., 340.)), 0);
        let (_, last) = rail(false);
        assert_eq!(edge(&bounds, &last, vec2(465., 240.)), 0);

        let mut c = Core::new();
        c.bounds = bounds;
        let mut paging = Paging::default();
        let mut steps = |ms: f32, x: f32| {
            let mut n = 0;
            for _ in 0..(ms / 10.) as u32 {
                c.synced = true;
                let from = slot(5);
                follow(
                    &mut c,
                    &snap,
                    &mut paging,
                    Some((&from, vec2(x, 240.), false)),
                    10.,
                );
                n += u32::from(!c.synced);
            }
            n
        };
        assert_eq!(steps(300., 465.), 0, "passing by does nothing");
        assert_eq!(steps(1_000., 465.), 5);
        assert_eq!(steps(300., 280.), 0);
        assert_eq!(steps(300., 465.), 0, "the wait starts over");
        assert!(c.rail_drag.is_some());
        follow(&mut c, &snap, &mut paging, None, 10.);
        assert!(c.rail_drag.is_none());
    }
}
