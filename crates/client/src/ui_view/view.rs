//! Snapshot → `bevy_ui` entities (tech §10.1: the view owns layout and styling, nothing else).
//!
//! One generic renderer by [`Role`]; [`super::layout`] only decides where each node goes. The
//! tree is rebuilt when the snapshot's structure changes (screen, modals, the node set, enabled /
//! selected / error state, focus, open dropdown) and updated in place otherwise (labels, values,
//! meter fills), so HUD timers do not respawn the tree every frame.

use std::collections::BTreeMap;

use bevy::prelude::*;
use ui::{QaId, Role, UiNode, UiSnapshot};

use super::canvas::CanvasImages;
use super::layout::{self, Backdrop, Flow, Placement, Region};
use super::theme::Theme;

/// Root of the whole UI tree.
#[derive(Component)]
pub struct UiRoot;

/// The widget entity of a snapshot node (its rect is the node's `bounds`).
#[derive(Component, Clone, Debug)]
pub struct QaTag(pub QaId);

/// What a pointer press on this entity means.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub enum Hit {
    /// An actionable node.
    Node(QaId),
    /// A row of an open select dropdown.
    Option { select: QaId, option: String },
    /// A segment of a slider track.
    Segment { slider: QaId, option: String },
    /// A modal backdrop: swallows pointer input.
    Scrim,
}

/// Draw layer for hit-testing: higher wins.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Layer(pub u8);

pub const LAYER_WORLD: Layer = Layer(0);
pub const LAYER_SCREEN: Layer = Layer(1);
pub const LAYER_MODAL: Layer = Layer(2);
pub const LAYER_DROPDOWN: Layer = Layer(3);

/// A text or bar bound to a node field, updated in place.
#[derive(Component, Clone, Debug)]
pub struct Bind {
    pub id: QaId,
    pub part: Part,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Label,
    Value,
    /// `label: value` in one text.
    LabelValue,
    Error,
    /// Meter fill width, from a `"a / b"` value.
    MeterFill,
    /// Match roster micro HP bar fill width (live-updated from `HudFacts`).
    WizardHpFill,
    /// Text input contents (with the caret when focused).
    Input,
}

/// The border colour a widget returns to when not hovered.
#[derive(Component, Clone, Copy, Debug)]
pub struct BaseBorder {
    pub all: Color,
    /// Optional left accent bar colour preserved across hover transitions (e.g. lobby seats).
    pub left: Option<Color>,
}

impl BaseBorder {
    pub const fn all(c: Color) -> Self {
        Self { all: c, left: None }
    }
}

/// Everything the builder needs besides the snapshot.
pub struct BuildCtx<'a> {
    pub theme: &'a Theme,
    pub focus: Option<&'a QaId>,
    pub open_select: Option<&'a QaId>,
    /// Rects of the last layout, in UI logical px (for anchoring the dropdown).
    pub ui_rects: &'a BTreeMap<QaId, Rect>,
    pub canvases: &'a CanvasImages,
    pub options: &'a dyn Fn(&QaId) -> Vec<(String, bool)>,
    pub hud: &'a ui::HudFacts,
    pub max_hp: u16,
    pub my_turn: bool,
    pub local_seat: Option<sim::SeatId>,
}

/// A structural fingerprint: when it changes, the tree is rebuilt.
#[allow(clippy::too_many_arguments)]
pub fn structure_key(
    snap: &UiSnapshot,
    backdrop: Option<&UiSnapshot>,
    focus: Option<&QaId>,
    open: Option<&QaId>,
    generation: u64,
    hud: &ui::HudFacts,
    max_hp: u16,
    my_turn: bool,
    local_seat: Option<sim::SeatId>,
) -> String {
    use core::fmt::Write;
    let mut k = String::with_capacity(4096);
    let _ = write!(
        k,
        "{generation}|{}|{:?}|{:?}|{:?}|{}",
        snap.active_screen,
        snap.open_modals,
        focus,
        open,
        backdrop.map_or(0, |b| b.nodes.len())
    );
    if snap.active_screen.as_str() == "screen.match_hud" {
        let _ = write!(
            k,
            "|mt:{}|ls:{:?}|mhp:{max_hp}",
            u8::from(my_turn),
            local_seat
        );
        for w in &hud.wizards {
            let low = w.hp.saturating_mul(4) <= max_hp;
            let dead = w.hp == 0;
            let _ = write!(
                k,
                "|w{}:{:?}:{}{}{}{}",
                w.id.0,
                w.seat.map(|s| s.0),
                u8::from(w.is_local),
                u8::from(w.is_active),
                u8::from(low),
                u8::from(dead),
            );
        }
    }
    for (id, n) in &snap.nodes {
        let _ = write!(
            k,
            "|{id}:{:?}{}{}{}",
            n.role,
            u8::from(n.enabled),
            u8::from(n.selected),
            u8::from(n.error_text.is_some())
        );
        // Values that change the shape or styling of a widget, not just its text.
        if matches!(
            n.role,
            Role::Slider | Role::Toggle | Role::Slot | Role::Screen | Role::Modal
        ) || matches!(
            id.as_str(),
            "hud.phase" | "hud.banner.turn" | "hud.toast.callout"
        ) || id.as_str().starts_with("hud.wizard.") && id.as_str().ends_with(".stain")
        {
            let _ = write!(k, "={:?}{}", n.value, n.label);
        }
    }
    k
}

/// Player-facing `hud.phase` copy for the raw phase token (the snapshot keeps the token).
pub fn phase_text(raw: &str) -> String {
    match raw {
        "turn_intro" => "Preparing",
        "action" => "Aim & Cast",
        "retreat" => "Retreat!",
        "chaos_resolution" => "Resolving...",
        "turn_resolve" => "Turn End",
        "sandbox" => "Alchemy Lab",
        "waiting" => "Waiting",
        other => return other.to_owned(),
    }
    .to_owned()
}

/// Jacquard 12 has no ALL-CAPS: a shouted string (`SELF-OWN!`) becomes Title Case
/// (`Self-Own!`). Mixed-case text passes through.
pub fn display_case(s: &str) -> String {
    let has_lower = s.chars().any(char::is_lowercase);
    if has_lower || !s.chars().any(char::is_alphabetic) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if c.is_alphabetic() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = !c.is_ascii_digit() && c != '\'';
        }
    }
    out
}

/// The label would only repeat the value (`Round` / `Round 1`, `Ready` / `Ready`).
pub fn redundant(label: &str, value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        let (l, v) = (label.trim().to_lowercase(), v.trim().to_lowercase());
        !l.is_empty() && v.contains(&l)
    })
}

/// Display text of a readout's value part.
pub fn value_text(id: &QaId, n: &UiNode) -> String {
    if n.role == Role::Toast {
        return display_case(n.value.as_deref().unwrap_or(&n.label));
    }
    let v = n.value.clone().unwrap_or_default();
    match id.as_str() {
        s if s.starts_with("btn.hud.wand.") => format!("· {v}"),
        "hud.phase" => phase_text(&v),
        "hud.banner.turn" | "hud.toast.callout" => display_case(&v),
        // The snapshot keeps the whole claim token for walkers; the screen shows `a1b2…9f0e`.
        s if s.starts_with("readout.lobby.llm_token.") => mask_token(&v),
        _ => v,
    }
}

/// `first4…last4` of a long token (the copy button copies all of it).
fn mask_token(v: &str) -> String {
    let c: Vec<char> = v.chars().collect();
    if c.len() <= 8 {
        return v.to_owned();
    }
    let head: String = c[..4].iter().collect();
    let tail: String = c[c.len() - 4..].iter().collect();
    format!("{head}…{tail}")
}

/// Readable text for labels that are content ids (`spark_bolt` → `Spark Bolt`). The snapshot
/// keeps the raw label; this is display only.
pub fn pretty(label: &str) -> String {
    let is_id = !label.is_empty()
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !is_id {
        return label.to_owned();
    }
    label
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Parses `"a / b"`, `"a/b"` or `"a/b (…)"` into a fill fraction and an over-budget flag.
pub fn meter_fraction(value: &str) -> Option<(f32, bool)> {
    let head = value.split_whitespace().collect::<Vec<_>>().join("");
    let head = head.split('(').next()?;
    let (a, b) = head.split_once('/')?;
    let a: f32 = a.trim().parse().ok()?;
    let b: f32 = b
        .trim()
        .trim_end_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .ok()?;
    if b <= 0.0 {
        return None;
    }
    Some(((a / b).clamp(0.0, 1.0), a > b))
}

fn region_node(r: &Region) -> Node {
    let [left, top, width, height] = r.rect;
    let mut n = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(left),
        top: Val::Percent(top),
        width: Val::Percent(width),
        height: if height < 0.0 {
            Val::Auto
        } else {
            Val::Percent(height)
        },
        flex_direction: match r.flow {
            Flow::Column => FlexDirection::Column,
            Flow::Row | Flow::Wrap => FlexDirection::Row,
        },
        flex_wrap: if r.flow == Flow::Wrap {
            FlexWrap::Wrap
        } else {
            FlexWrap::NoWrap
        },
        align_items: if r.center {
            AlignItems::Center
        } else if r.flow == Flow::Column {
            AlignItems::Stretch
        } else {
            AlignItems::Center
        },
        justify_content: if r.center {
            JustifyContent::Center
        } else {
            JustifyContent::FlexStart
        },
        row_gap: Val::Px(6.0),
        column_gap: Val::Px(8.0),
        ..default()
    };
    if r.panel {
        n.padding = UiRect::all(Val::Px(10.0));
        n.border = UiRect::all(Val::Px(1.0));
    }
    n
}

/// Spawns the whole tree for `snap` (and, under a modal, a dimmed copy of the screen behind).
pub fn build(
    commands: &mut Commands,
    ctx: &BuildCtx,
    snap: &UiSnapshot,
    behind: Option<&UiSnapshot>,
) {
    let t = ctx.theme;
    let screen = snap.active_screen.as_str();
    let sl = layout::screen_layout(screen);
    let bg = match sl.backdrop {
        Backdrop::Slate => t.slate_bg,
        Backdrop::World => t.void.with_alpha(0.35),
        Backdrop::Clear => Color::NONE,
    };
    let modal = snap.open_modals.last().cloned();
    commands
        .spawn((
            UiRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(bg),
            GlobalZIndex(10),
        ))
        .with_children(|root| {
            // The screen node itself spans the root.
            if modal.is_none() {
                screen_layer(root, ctx, snap, true);
            } else if let Some(b) = behind {
                screen_layer(root, ctx, b, false);
            }
            if let Some(m) = &modal {
                modal_layer(root, ctx, snap, m);
            }
            // Toasts float above everything.
            let toasts: Vec<_> = snap
                .nodes
                .iter()
                .filter(|(id, _)| id.as_str().starts_with("toast."))
                .collect();
            if !toasts.is_empty() {
                root.spawn((region_node(&layout::TOASTS), ZIndex(50)))
                    .with_children(|r| {
                        for (id, n) in toasts {
                            widget(r, ctx, id, n, Some(Layer(4)));
                        }
                    });
            }
            if let Some(sel) = ctx.open_select
                && snap.nodes.contains_key(sel)
            {
                dropdown(root, ctx, sel, snap.nodes.get(sel));
            }
        });
}

/// The screen's regions. `live = false` draws a non-interactive copy (behind a modal).
fn screen_layer(root: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, live: bool) {
    let t = ctx.theme;
    let lay = live.then_some(LAYER_SCREEN);
    let sl = layout::screen_layout(snap.active_screen.as_str());
    // Bucket nodes by region, in rule order.
    let mut buckets: BTreeMap<&'static str, Vec<(Placement, &QaId, &UiNode)>> = BTreeMap::new();
    for (id, n) in &snap.nodes {
        let s = id.as_str();
        if s.starts_with("screen.")
            || s.starts_with("modal.")
            || s.starts_with("toast.")
            || layout::QA_ONLY.contains(&s)
        {
            continue;
        }
        let pl = layout::place_screen(sl, id);
        buckets.entry(pl.region).or_default().push((pl, id, n));
    }
    for v in buckets.values_mut() {
        v.sort_by(|a, b| {
            a.0.order
                .cmp(&b.0.order)
                .then_with(|| layout::id_order(a.1.as_str(), b.1.as_str()))
        });
    }
    // The screen node: tag the root area so the walker sees its bounds.
    let screen_id = snap.active_screen.clone();
    let mut screen = root.spawn((Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    },));
    if live {
        screen.insert(QaTag(screen_id));
    }
    screen.with_children(|s| {
        let regions = sl.regions.iter().chain([&layout::MISC]);
        let is_match = snap.active_screen.as_str() == "screen.match_hud";
        let is_sandbox = snap
            .nodes
            .get(&ui::ids::HUD_PHASE.id())
            .and_then(|n| n.value.as_deref())
            == Some("sandbox");
        let local_turn = is_match && ctx.my_turn && !is_sandbox;
        let local_color = ctx
            .local_seat
            .map_or(t.cyan, |seat| t.player_color(usize::from(seat.0)));
        for r in regions {
            let items = buckets.remove(r.name).unwrap_or_default();
            let is_header = sl.header.is_some_and(|(h, _)| h == r.name);
            if items.is_empty() && !is_header {
                continue;
            }
            let dock_dim = is_match && r.name == "dock" && !ctx.my_turn;
            let mut rnode = region_node(r);
            if r.panel && is_match && r.name == "top" && local_turn {
                rnode.border = UiRect::all(Val::Px(2.0));
            }
            let mut e = s.spawn(rnode);
            if r.panel {
                if is_match && r.name == "top" && local_turn {
                    // YOUR TURN: 2 px player_color border + 14% player_color tint over slate.
                    e.insert((
                        BackgroundColor(t.slate_bg.mix(&local_color, 0.14).with_alpha(0.94)),
                        BorderColor::all(local_color),
                    ));
                } else if dock_dim {
                    e.insert((
                        BackgroundColor(t.slate_bg.with_alpha(0.92 * 0.40)),
                        BorderColor::all(t.ink_border.with_alpha(0.40)),
                    ));
                } else {
                    e.insert((
                        BackgroundColor(t.slate_bg.with_alpha(0.92)),
                        BorderColor::all(t.ink_border),
                    ));
                }
            }
            if !live {
                e.insert(BackgroundColor(Color::NONE));
            }
            e.with_children(|rg| {
                if let Some((_, px)) = sl.header.filter(|(h, _)| *h == r.name)
                    && let Some(n) = snap.nodes.get(&snap.active_screen)
                {
                    rg.spawn((
                        Text::new(n.label.clone()),
                        t.header_font(px),
                        TextColor(t.brass_bright),
                        Node {
                            margin: UiRect::right(Val::Px(16.0)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                    ));
                    if r.name == "brand" {
                        rg.spawn((
                            Text::new("occult noir alchemy duels"),
                            t.body_font(1.0),
                            TextColor(t.ash),
                        ));
                    } else if let Some(sub) = n.value.as_deref().filter(|s| !s.is_empty()) {
                        rg.spawn((
                            Text::new(sub),
                            t.body_font(0.75),
                            TextColor(t.amber),
                            Node {
                                margin: UiRect::right(Val::Px(8.0)),
                                ..default()
                            },
                        ));
                    }
                }
                // Grouped families: one row per index.
                let mut rows: BTreeMap<u16, Vec<(&QaId, &UiNode)>> = BTreeMap::new();
                let mut row_at: Option<usize> = None;
                let mut plain: Vec<(usize, &QaId, &UiNode)> = Vec::new();
                for (i, (pl, id, n)) in items.iter().enumerate() {
                    if let Some(k) = pl.row {
                        rows.entry(k).or_default().push((id, n));
                        row_at.get_or_insert(i);
                    } else {
                        plain.push((i, id, n));
                    }
                }
                let mut rows_done = rows.is_empty();
                for (i, id, n) in plain {
                    if !rows_done && row_at.is_some_and(|r| r < i) {
                        spawn_rows(rg, ctx, &rows, lay);
                        rows_done = true;
                    }
                    widget_styled(rg, ctx, id, n, lay, dock_dim);
                }
                if !rows_done {
                    spawn_rows(rg, ctx, &rows, lay);
                }
            });
        }
    });
    if !live {
        // Dim the copy.
        root.spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(t.void.with_alpha(0.72)),
        ));
    }
}

fn spawn_rows(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    rows: &BTreeMap<u16, Vec<(&QaId, &UiNode)>>,
    live: Option<Layer>,
) {
    let t = ctx.theme;
    for (k, items) in rows {
        if items
            .first()
            .is_some_and(|(id, _)| id.as_str().starts_with("hud.wizard."))
        {
            spawn_wizard_row(rg, ctx, *k, items, live);
            continue;
        }
        rg.spawn((
            Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                row_gap: Val::Px(4.0),
                padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                border: UiRect::bottom(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(t.ink_border),
        ))
        .with_children(|row| {
            let mut i = 0;
            while i < items.len() {
                let (id, n) = items[i];
                // Keep `[Token a1b2…9f0e] [Copy Token]` together when a seat row wraps.
                if id.as_str().starts_with("readout.lobby.llm_token.")
                    && let Some((next_id, next_n)) = items.get(i + 1)
                    && next_id.as_str().starts_with("btn.lobby.copy_llm_token.")
                {
                    row.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        flex_wrap: FlexWrap::NoWrap,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_children(|pair| {
                        widget(pair, ctx, id, n, live);
                        widget(pair, ctx, next_id, next_n, live);
                    });
                    i += 2;
                    continue;
                }
                widget(row, ctx, id, n, live);
                i += 1;
            }
        });
    }
}

/// Top-left match HUD roster row (U1 §3):
/// `3 px` left accent border in `player_color` (`2 px` brighter glow + leading `▸` when active),
/// real name (`Morgana (You)`, `Hecate`) in `player_color`, numeric HP + `48×4 px` micro HP bar
/// (`player_color`, shifting crimson `≤ 25%` HP) + dominant stain pill (no `"HP"`/`"Stain"` labels).
fn spawn_wizard_row(
    rg: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    wid: u16,
    items: &[(&QaId, &UiNode)],
    live: Option<Layer>,
) {
    let t = ctx.theme;
    let wz = ctx.hud.wizards.iter().find(|w| u16::from(w.id.0) == wid);
    let seat_idx = wz
        .and_then(|w| w.seat.map(|s| usize::from(s.0)))
        .unwrap_or(usize::from(wid));
    let pc = t.player_color(seat_idx);
    let is_active = wz.is_some_and(|w| w.is_active);
    let hp_item = items.iter().find(|(id, _)| id.as_str().ends_with(".hp"));
    let stain_item = items.iter().find(|(id, _)| id.as_str().ends_with(".stain"));
    let danger_item = items
        .iter()
        .find(|(id, _)| id.as_str().ends_with(".danger"));
    let hp = wz.map_or_else(
        || {
            hp_item
                .and_then(|(_, n)| n.value.as_deref()?.parse::<u16>().ok())
                .unwrap_or(0)
        },
        |w| w.hp,
    );
    let max_hp = ctx.max_hp.max(1);
    let dead = hp == 0;
    let low_hp = hp.saturating_mul(4) <= max_hp;
    let frac = (f32::from(hp) / f32::from(max_hp)).clamp(0.0, 1.0);
    let name = hp_item
        .map(|(_, n)| n.label.clone())
        .unwrap_or_else(|| format!("Wizard {}", wid + 1));

    let (border_rect, border_color, bg_color) = if is_active {
        let glow = pc.with_alpha(0.65);
        (
            UiRect {
                left: Val::Px(4.0),
                top: Val::Px(2.0),
                right: Val::Px(2.0),
                bottom: Val::Px(2.0),
            },
            BorderColor {
                left: pc,
                top: glow,
                right: glow,
                bottom: glow,
            },
            pc.with_alpha(0.11),
        )
    } else {
        (
            UiRect {
                left: Val::Px(3.0),
                top: Val::Px(0.0),
                right: Val::Px(0.0),
                bottom: Val::Px(1.0),
            },
            BorderColor {
                left: if dead { pc.with_alpha(0.35) } else { pc },
                top: Color::NONE,
                right: Color::NONE,
                bottom: t.ink_border,
            },
            Color::NONE,
        )
    };

    rg.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(3.0),
            padding: UiRect::axes(Val::Px(7.0), Val::Px(4.0)),
            border: border_rect,
            ..default()
        },
        BackgroundColor(bg_color),
        border_color,
    ))
    .with_children(|row| {
        // Line 1: [▸] Real Name [(You)]
        row.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(5.0),
            ..default()
        })
        .with_children(|top| {
            if is_active {
                top.spawn((
                    Node {
                        width: Val::Px(6.0),
                        height: Val::Px(9.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ImageNode::new(t.active_arrow.clone()).with_color(pc),
                ));
            }
            top.spawn((
                Text::new(name),
                t.body_font(1.0),
                TextColor(if dead { pc.with_alpha(0.45) } else { pc }),
            ));
        });

        // Line 2: [48×4 micro HP bar] [120] [Burning] [!]
        row.spawn(Node {
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            column_gap: Val::Px(6.0),
            row_gap: Val::Px(2.0),
            ..default()
        })
        .with_children(|stats| {
            let bar_color = if low_hp { t.crimson } else { pc };
            stats
                .spawn((
                    Node {
                        width: Val::Px(48.0),
                        height: Val::Px(4.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(t.void.with_alpha(0.9)),
                ))
                .with_children(|bar| {
                    let mut fill = bar.spawn((
                        Node {
                            width: Val::Percent(frac * 100.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(if dead {
                            bar_color.with_alpha(0.35)
                        } else {
                            bar_color
                        }),
                    ));
                    if let Some((hp_id, _)) = hp_item {
                        fill.insert(Bind {
                            id: (*hp_id).clone(),
                            part: Part::WizardHpFill,
                        });
                    }
                });

            if let Some((hp_id, hp_node)) = hp_item {
                let mut e = stats.spawn(Node {
                    padding: UiRect::axes(Val::Px(2.0), Val::Px(0.0)),
                    ..default()
                });
                if let Some(layer) = live {
                    e.insert((QaTag((*hp_id).clone()), layer));
                }
                e.with_children(|c| {
                    c.spawn((
                        Text::new(hp_node.value.clone().unwrap_or_default()),
                        t.body_font(0.75),
                        TextColor(if dead {
                            t.ash.with_alpha(0.5)
                        } else if low_hp {
                            t.crimson
                        } else {
                            t.parchment
                        }),
                        Bind {
                            id: (*hp_id).clone(),
                            part: Part::Value,
                        },
                    ));
                });
            }

            if let Some((stain_id, stain_node)) = stain_item {
                let stain = stain_node.value.clone().unwrap_or_default();
                let sc = t.stain_color(&stain);
                let mut e = stats.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(5.0), Val::Px(1.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                    BackgroundColor(t.void.with_alpha(0.72)),
                    BorderColor::all(sc),
                ));
                if let Some(layer) = live {
                    e.insert((QaTag((*stain_id).clone()), layer));
                }
                e.with_children(|c| {
                    c.spawn((
                        Text::new(stain),
                        t.body_font(0.75),
                        TextColor(sc),
                        Bind {
                            id: (*stain_id).clone(),
                            part: Part::Value,
                        },
                    ));
                });
            }

            if let Some((danger_id, _)) = danger_item {
                let mut e = stats.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(4.0), Val::Px(1.0)),
                        border: UiRect::all(Val::Px(1.0)),
                        ..default()
                    },
                    BackgroundColor(t.crimson.with_alpha(0.25)),
                    BorderColor::all(t.crimson),
                ));
                if let Some(layer) = live {
                    e.insert((QaTag((*danger_id).clone()), layer));
                }
                e.with_children(|c| {
                    c.spawn((Text::new("!"), t.body_font(0.75), TextColor(t.crimson)));
                });
            }
        });
    });
}

/// Maps each code entry text input to its inline mobile-friendly Paste button in modals.
fn paste_button_for(input_id: &str) -> Option<&'static str> {
    match input_id {
        "input.join.room_code" => Some("btn.join.paste_code"),
        "input.p2p.answer_code" => Some("btn.p2p.paste_answer"),
        "input.p2p.invite_code" => Some("btn.p2p.paste_invite"),
        "input.import.code" => Some("btn.import.paste"),
        _ => None,
    }
}

fn modal_layer(root: &mut ChildSpawnerCommands, ctx: &BuildCtx, snap: &UiSnapshot, modal: &QaId) {
    let t = ctx.theme;
    // Scrim: swallows clicks on the screen behind.
    root.spawn((
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(t.void.with_alpha(0.55)),
        Hit::Scrim,
        LAYER_MODAL,
    ))
    .with_children(|scrim| {
        let modal_node = snap.nodes.get(modal);
        let label = modal_node.map_or_else(|| modal.to_string(), |n| n.label.clone());
        let subtitle = modal_node
            .and_then(|n| n.value.as_deref())
            .filter(|s| !s.is_empty());
        let mut buckets: BTreeMap<&'static str, Vec<(usize, &QaId, &UiNode)>> = BTreeMap::new();
        for (id, n) in &snap.nodes {
            let s = id.as_str();
            if s.starts_with("screen.") || s.starts_with("modal.") || s.starts_with("toast.") {
                continue;
            }
            let pl = layout::place_modal(id);
            buckets
                .entry(pl.region)
                .or_default()
                .push((pl.order, id, n));
        }
        for v in buckets.values_mut() {
            v.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| layout::id_order(a.1.as_str(), b.1.as_str()))
            });
        }
        scrim
            .spawn((
                QaTag(modal.clone()),
                Node {
                    width: Val::Px(layout::modal_width(modal.as_str())),
                    max_height: Val::Percent(92.0),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(18.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    row_gap: Val::Px(10.0),
                    ..default()
                },
                BackgroundColor(t.slate_bg),
                BorderColor::all(t.brass),
                LAYER_MODAL,
            ))
            .with_children(|panel| {
                panel
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        border: UiRect::bottom(Val::Px(1.0)),
                        padding: UiRect::bottom(Val::Px(6.0)),
                        ..default()
                    })
                    .insert(BorderColor::all(t.ink_border))
                    .with_children(|h| {
                        h.spawn((
                            Text::new(label),
                            t.header_font(36.0),
                            TextColor(t.brass_bright),
                        ));
                    });
                if let Some(sub) = subtitle {
                    panel.spawn((
                        Text::new(sub),
                        t.body_font(0.75),
                        TextColor(t.amber),
                        Node {
                            max_width: Val::Percent(100.0),
                            ..default()
                        },
                    ));
                }
                for (name, dir) in [
                    ("tabs", FlexDirection::Row),
                    ("body", FlexDirection::Column),
                    ("footer", FlexDirection::Row),
                ] {
                    let Some(items) = buckets.get(name) else {
                        continue;
                    };
                    panel
                        .spawn(Node {
                            flex_direction: dir,
                            row_gap: Val::Px(8.0),
                            column_gap: Val::Px(8.0),
                            flex_wrap: FlexWrap::Wrap,
                            justify_content: if name == "footer" {
                                JustifyContent::FlexEnd
                            } else {
                                JustifyContent::FlexStart
                            },
                            margin: if name == "footer" {
                                UiRect::top(Val::Px(8.0))
                            } else {
                                UiRect::ZERO
                            },
                            ..default()
                        })
                        .with_children(|b| {
                            if name == "body" {
                                let paired_btns: Vec<&str> = items
                                    .iter()
                                    .filter_map(|(_, id, _)| paste_button_for(id.as_str()))
                                    .collect();
                                for (_, id, n) in items {
                                    if paired_btns.contains(&id.as_str()) {
                                        continue;
                                    }
                                    if let Some(paste_id) = paste_button_for(id.as_str())
                                        && let Some((_, pid, pn)) =
                                            items.iter().find(|(_, x, _)| x.as_str() == paste_id)
                                    {
                                        b.spawn(Node {
                                            flex_direction: FlexDirection::Row,
                                            align_items: AlignItems::FlexEnd,
                                            column_gap: Val::Px(8.0),
                                            width: Val::Percent(100.0),
                                            ..default()
                                        })
                                        .with_children(
                                            |row| {
                                                row.spawn(Node {
                                                    flex_direction: FlexDirection::Column,
                                                    flex_grow: 1.0,
                                                    ..default()
                                                })
                                                .with_children(|left| {
                                                    widget(left, ctx, id, n, Some(LAYER_MODAL));
                                                });
                                                widget(row, ctx, pid, pn, Some(LAYER_MODAL));
                                            },
                                        );
                                        continue;
                                    }
                                    widget(b, ctx, id, n, Some(LAYER_MODAL));
                                }
                            } else {
                                for (_, id, n) in items {
                                    widget(b, ctx, id, n, Some(LAYER_MODAL));
                                }
                            }
                        });
                }
            });
    });
}

fn dropdown(root: &mut ChildSpawnerCommands, ctx: &BuildCtx, sel: &QaId, node: Option<&UiNode>) {
    let t = ctx.theme;
    let Some(anchor) = ctx.ui_rects.get(sel) else {
        return;
    };
    let current = node.and_then(|n| n.value.clone()).unwrap_or_default();
    let opts = (ctx.options)(sel);
    // Open upwards when the anchor is low on screen.
    let below = anchor.max.y < 440.0;
    let mut n = Node {
        position_type: PositionType::Absolute,
        left: Val::Px(anchor.min.x),
        min_width: Val::Px(anchor.width().max(160.0)),
        flex_direction: FlexDirection::Column,
        border: UiRect::all(Val::Px(1.0)),
        padding: UiRect::all(Val::Px(2.0)),
        ..default()
    };
    if below {
        n.top = Val::Px(anchor.max.y + 2.0);
    } else {
        n.bottom = Val::Px(720.0 - anchor.min.y + 2.0);
    }
    root.spawn((
        n,
        BackgroundColor(t.slate_panel),
        BorderColor::all(t.brass),
        ZIndex(100),
        LAYER_DROPDOWN,
    ))
    .with_children(|list| {
        for (label, enabled) in opts {
            let on = label == current;
            list.spawn((
                Node {
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(if on { t.ink_border } else { Color::NONE }),
                BorderColor::all(Color::NONE),
                BaseBorder::all(Color::NONE),
                Hit::Option {
                    select: sel.clone(),
                    option: label.clone(),
                },
                LAYER_DROPDOWN,
            ))
            .with_children(|row| {
                row.spawn((
                    Text::new(label),
                    t.body_font(1.0),
                    TextColor(if !enabled {
                        t.ash.with_alpha(0.5)
                    } else if on {
                        t.brass_bright
                    } else {
                        t.parchment
                    }),
                ));
            });
        }
    });
}

fn is_danger(s: &str) -> bool {
    [
        "forfeit.confirm",
        "leave",
        "kick",
        "discard.confirm",
        "exit",
    ]
    .iter()
    .any(|d| s.contains(d))
}

/// Frame colours of an actionable widget.
fn frame_colors(t: &Theme, id: &QaId, n: &UiNode) -> (Color, Color) {
    let s = id.as_str();
    let danger = is_danger(s);
    let primary = matches!(
        s,
        "btn.title.quick_duel"
            | "btn.lobby.start_match"
            | "btn.create.confirm"
            | "btn.join.confirm"
            | "btn.import.confirm"
            | "btn.post.rematch"
    );
    let fill = if !n.enabled {
        t.slate_bg
    } else if n.selected {
        t.ink_border
    } else {
        t.slate_panel
    };
    let border = if !n.enabled {
        t.ink_border
    } else if n.selected {
        t.brass
    } else if danger {
        t.crimson
    } else if primary {
        t.brass
    } else {
        t.ink_border
    };
    (fill, border)
}

fn text_color(t: &Theme, n: &UiNode) -> Color {
    if !n.enabled {
        t.ash.with_alpha(0.55)
    } else if n.selected {
        t.brass_bright
    } else {
        t.parchment
    }
}

/// Semantic colour of a badge/readout value.
fn status_color(t: &Theme, id: &QaId, n: &UiNode) -> Color {
    let v = n.value.as_deref().unwrap_or("").to_ascii_lowercase();
    let s = id.as_str();
    if n.error_text.is_some() || v.starts_with("fail") || v == "not ready" || s.contains("warn") {
        t.crimson
    } else if v.starts_with("pass") || v == "ready" || n.selected {
        t.acid
    } else if v.contains("p2p") || v.contains("reconnect") {
        t.amber
    } else if v.contains("relay") {
        t.cyan
    } else {
        t.parchment
    }
}

fn dim_alpha(c: Color, factor: f32) -> Color {
    c.with_alpha(c.alpha() * factor)
}

/// One node's widget. `live = false` draws it without tags or hit areas.
pub fn widget(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) {
    widget_styled(p, ctx, id, n, live, false);
}

fn widget_styled(
    p: &mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
    dim: bool,
) {
    let t = ctx.theme;
    let actionable = ui::walk::is_actionable(id, n.role);
    let mut e = match n.role {
        Role::Button | Role::Tool | Role::Tab | Role::Slot | Role::Card | Role::Toggle => {
            button_like(p, ctx, id, n, dim)
        }
        Role::Swatch => swatch(p, ctx, id, n),
        Role::TextInput => text_input(p, ctx, id, n),
        Role::Select => select(p, ctx, id, n),
        Role::Slider => slider(p, ctx, id, n, live),
        Role::Canvas => canvas(p, ctx, id, n, live),
        Role::Meter => meter(p, ctx, id, n),
        Role::Error => error(p, ctx, id, n),
        Role::Toast if id.as_str() == "hud.toast.callout" => readout(p, ctx, id, n),
        Role::Toast => toast(p, ctx, id, n),
        Role::List | Role::Panel => heading(p, ctx, id, n, dim),
        Role::Readout | Role::Badge | Role::Hud | Role::Screen | Role::Modal => {
            readout(p, ctx, id, n)
        }
    };
    // Canvases tag their own image entity (so `bounds` is the pixel area).
    if let Some(layer) = live
        && n.role != Role::Canvas
    {
        e.insert((QaTag(id.clone()), layer));
        if actionable && n.enabled {
            e.insert(Hit::Node(id.clone()));
        }
    }
    let _ = t;
}

fn button_like<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    dim: bool,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let (mut fill, mut border) = frame_colors(t, id, n);
    let s = id.as_str();
    let seat_color = s
        .strip_prefix("btn.lobby.team.")
        .and_then(|i| i.parse::<usize>().ok())
        .map(|i| t.player_color(i));
    let wide = s.starts_with("btn.title.")
        || s.starts_with("btn.pause.")
        || s.starts_with("tab.forge.preset.")
        || s.starts_with("tab.forge.custom.")
        || s.starts_with("list.wardrobe.preset.")
        || s.starts_with("tab.wardrobe.slot.");
    let card = matches!(n.role, Role::Card | Role::Slot);
    let big = s.starts_with("btn.title.");
    let mut node = Node {
        flex_direction: if card {
            FlexDirection::Column
        } else {
            FlexDirection::Row
        },
        align_items: if card {
            AlignItems::FlexStart
        } else {
            AlignItems::Center
        },
        column_gap: Val::Px(8.0),
        padding: if big {
            UiRect::axes(Val::Px(16.0), Val::Px(8.0))
        } else {
            UiRect::axes(Val::Px(10.0), Val::Px(5.0))
        },
        border: UiRect::all(Val::Px(if n.selected { 2.0 } else { 1.0 })),
        // Buttons keep their one-line label; read-outs and badges are what wrap in a full row.
        flex_shrink: 0.0,
        ..default()
    };
    if card {
        node.width = Val::Px(if n.role == Role::Slot { 118.0 } else { 132.0 });
        node.min_height = Val::Px(52.0);
    }
    if wide {
        node.align_self = AlignSelf::Stretch;
    }
    if n.role == Role::Tab && !wide {
        node.border = UiRect {
            left: Val::Px(1.0),
            right: Val::Px(1.0),
            top: Val::Px(if n.selected { 2.0 } else { 1.0 }),
            bottom: Val::Px(if n.selected { 0.0 } else { 1.0 }),
        };
    }
    if seat_color.is_some() {
        node.border = UiRect {
            left: Val::Px(3.0),
            top: Val::Px(1.0),
            right: Val::Px(1.0),
            bottom: Val::Px(1.0),
        };
    }
    let empty_slot = n.role == Role::Slot && n.label.starts_with('(');
    if dim {
        fill = dim_alpha(fill, 0.40);
        border = dim_alpha(border, 0.40);
    }
    let border_color = match seat_color {
        Some(pc) => BorderColor {
            left: pc,
            top: border,
            right: border,
            bottom: border,
        },
        None => BorderColor::all(border),
    };
    let mut e = p.spawn((
        node,
        BackgroundColor(if empty_slot { t.slate_bg } else { fill }),
        border_color,
        BaseBorder {
            all: border,
            left: seat_color,
        },
    ));
    e.with_children(|b| {
        if n.role == Role::Toggle {
            // A wax-seal checkbox.
            b.spawn((
                Node {
                    width: Val::Px(14.0),
                    height: Val::Px(14.0),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(if n.selected { t.brass } else { t.void }),
                BorderColor::all(t.brass),
            ));
        }
        let label_size = if big { 1.25 } else { 1.0 };
        let dup = redundant(&n.label, n.value.as_deref());
        let mut label_color = if empty_slot {
            t.ash
        } else if let Some(pc) = seat_color {
            // Keep lobby seat names crisp even when guests cannot edit teams (`!n.enabled`).
            if n.label.ends_with(" (You)") {
                pc
            } else {
                t.parchment
            }
        } else {
            text_color(t, n)
        };
        if dim {
            label_color = dim_alpha(label_color, 0.40);
        }
        b.spawn((
            Text::new(if dup { String::new() } else { pretty(&n.label) }),
            t.body_font(label_size),
            TextColor(label_color),
            Bind {
                id: id.clone(),
                part: Part::Label,
            },
        ));
        if n.value.is_some() {
            let mut val_color = seat_color.unwrap_or(t.ash);
            if dim {
                val_color = dim_alpha(val_color, 0.40);
            }
            b.spawn((
                Text::new(value_text(id, n)),
                t.body_font(0.75),
                TextColor(val_color),
                Bind {
                    id: id.clone(),
                    part: Part::Value,
                },
            ));
        }
    });
    e
}

fn swatch<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let s = id.as_str();
    let color = if let Some(i) = s
        .strip_prefix("palette.wardrobe.color.")
        .and_then(|i| i.parse::<usize>().ok())
    {
        t.wardrobe_palette().get(i).copied().unwrap_or(t.ash)
    } else {
        t.material(&n.label)
    };
    let border = if n.selected {
        t.brass_bright
    } else {
        t.ink_border
    };
    p.spawn((
        Node {
            width: Val::Px(26.0),
            height: Val::Px(26.0),
            border: UiRect::all(Val::Px(if n.selected { 3.0 } else { 1.0 })),
            ..default()
        },
        BackgroundColor(color),
        BorderColor::all(border),
        BaseBorder::all(border),
    ))
}

fn labelled<'a>(p: &'a mut ChildSpawnerCommands, ctx: &BuildCtx, n: &UiNode) -> EntityCommands<'a> {
    let t = ctx.theme;
    let mut e = p.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(2.0),
        ..default()
    });
    e.with_children(|c| {
        c.spawn((
            Text::new(n.label.clone()),
            t.body_font(0.75),
            TextColor(t.ash),
        ));
    });
    e
}

fn text_input<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let focused = ctx.focus == Some(id);
    let border = if focused {
        t.brass_bright
    } else {
        t.ink_border
    };
    let mut outer = labelled(p, ctx, n);
    let value = n.value.clone().unwrap_or_default();
    let shown = input_text(&value, focused);
    outer.with_children(|c| {
        c.spawn((
            Node {
                min_width: Val::Px(220.0),
                min_height: Val::Px(30.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(if focused { 2.0 } else { 1.0 })),
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(t.void),
            BorderColor::all(border),
        ))
        .with_children(|b| {
            b.spawn((
                Text::new(shown),
                t.body_font(1.0),
                TextColor(if n.enabled { t.parchment } else { t.ash }),
                Bind {
                    id: id.clone(),
                    part: Part::Input,
                },
            ));
        });
    });
    outer.insert(BaseBorder::all(border));
    outer
}

/// Input text as drawn: long codes are elided from the left; the focused one shows a caret.
pub fn input_text(value: &str, focused: bool) -> String {
    const MAX: usize = 44;
    let n = value.chars().count();
    let mut s: String = if n > MAX {
        let tail: String = value.chars().skip(n - (MAX - 1)).collect();
        format!("…{tail}")
    } else {
        value.to_owned()
    };
    if focused {
        s.push('_');
    }
    s
}

fn select<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let open = ctx.open_select == Some(id);
    let (fill, mut border) = frame_colors(t, id, n);
    if open {
        border = t.brass_bright;
    }
    let lobby_row = id.as_str().starts_with("select.lobby.spellbook.");
    let mut outer = if lobby_row {
        p.spawn(Node::default())
    } else {
        labelled(p, ctx, n)
    };
    outer.with_children(|c| {
        c.spawn((
            Node {
                min_width: Val::Px(if lobby_row { 170.0 } else { 140.0 }),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                border: UiRect::all(Val::Px(1.0)),
                justify_content: JustifyContent::SpaceBetween,
                column_gap: Val::Px(10.0),
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(border),
        ))
        .with_children(|b| {
            b.spawn((
                Text::new(n.value.clone().unwrap_or_default()),
                t.body_font(1.0),
                TextColor(text_color(t, n)),
                Bind {
                    id: id.clone(),
                    part: Part::Value,
                },
            ));
            b.spawn((
                Text::new(if open { "^" } else { "v" }),
                t.body_font(1.0),
                TextColor(t.brass),
            ));
        });
    });
    outer.insert(BaseBorder::all(border));
    outer
}

fn slider<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let opts = (ctx.options)(id);
    let value = n.value.clone().unwrap_or_default();
    let at = opts.iter().position(|(o, _)| *o == value);
    // Wraps: label and value on one line, the track below it in narrow rails.
    let mut outer = p.spawn(Node {
        flex_direction: FlexDirection::Row,
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        column_gap: Val::Px(10.0),
        row_gap: Val::Px(4.0),
        ..default()
    });
    outer.with_children(|c| {
        c.spawn((
            Text::new(n.label.clone()),
            t.body_font(1.0),
            TextColor(t.parchment),
            Node {
                min_width: Val::Px(110.0),
                ..default()
            },
        ));
        c.spawn((
            Node {
                flex_basis: Val::Px(240.0),
                flex_grow: 1.0,
                min_width: Val::Px(150.0),
                max_width: Val::Px(320.0),
                height: Val::Px(18.0),
                flex_direction: FlexDirection::Row,
                border: UiRect::all(Val::Px(1.0)),
                padding: UiRect::all(Val::Px(2.0)),
                column_gap: Val::Px(1.0),
                ..default()
            },
            BackgroundColor(t.void),
            BorderColor::all(t.ink_border),
        ))
        .with_children(|track| {
            for (i, (o, _)) in opts.iter().enumerate() {
                let filled = at.is_some_and(|a| i <= a);
                let mut seg = track.spawn((
                    Node {
                        flex_grow: 1.0,
                        flex_basis: Val::Px(0.0),
                        min_width: Val::Px(2.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    BackgroundColor(if at == Some(i) {
                        t.brass_bright
                    } else if filled {
                        t.brass
                    } else {
                        t.slate_panel
                    }),
                ));
                if let Some(layer) = live
                    && n.enabled
                {
                    seg.insert((
                        Hit::Segment {
                            slider: id.clone(),
                            option: o.clone(),
                        },
                        layer,
                    ));
                }
            }
        });
        c.spawn((
            Text::new(value),
            t.body_font(1.0),
            TextColor(t.brass_bright),
            Node {
                min_width: Val::Px(36.0),
                ..default()
            },
            Bind {
                id: id.clone(),
                part: Part::Value,
            },
        ));
    });
    outer
}

fn canvas<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let (w, h) = super::core::canvas_size(id, &n.label);
    if id.as_str() == "canvas.hud.world" {
        // The battlefield is C2's world render; this node only takes pointer input.
        let mut e = p.spawn(Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        });
        if live.is_some() {
            e.insert((QaTag(id.clone()), LAYER_WORLD));
            if n.enabled {
                e.insert(Hit::Node(id.clone()));
            }
        }
        return e;
    }
    let mut outer = p.spawn(Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(4.0),
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    });
    let image = ctx.canvases.handle(id);
    let tall = h * 4 > w * 3;
    let mut img = Node {
        aspect_ratio: Some(w as f32 / h as f32),
        border: UiRect::all(Val::Px(2.0)),
        ..default()
    };
    if tall {
        img.height = Val::Percent(88.0);
    } else {
        img.width = Val::Percent(100.0);
    }
    let mut frame = (
        img,
        BorderColor::all(t.brass),
        BackgroundColor(t.void),
        BaseBorder::all(t.brass),
    );
    frame.0.max_height = Val::Percent(90.0);
    // The tagged entity is the image itself, so `bounds` maps to canvas pixels.
    let tag = id.clone();
    let enabled = n.enabled;
    let value = n.value.clone();
    let label = n.label.clone();
    outer.with_children(|c| {
        let mut e = c.spawn(frame);
        if let Some(h) = image {
            e.insert(ImageNode::new(h));
        }
        if let Some(layer) = live {
            e.insert((QaTag(tag.clone()), layer));
            if enabled {
                e.insert(Hit::Node(tag.clone()));
            }
        }
        c.spawn((
            Text::new(match &value {
                Some(v) => format!("{label} · {v}"),
                None => label,
            }),
            t.body_font(0.75),
            TextColor(t.ash),
            Bind {
                id: tag,
                part: Part::LabelValue,
            },
        ));
    });
    outer
}

fn meter<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let value = n.value.clone().unwrap_or_default();
    let (frac, over) = meter_fraction(&value).unwrap_or((0.0, false));
    let fill = if over {
        t.crimson
    } else if id.as_str().contains("hover") {
        t.acid
    } else if id.as_str().contains("retreat") {
        t.amber
    } else {
        t.brass
    };
    // Hover floats over the world: an 85% slate backing keeps it legible.
    let backed = id.as_str() == "hud.bar.hover";
    let mut outer = p.spawn((
        Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(2.0),
            min_width: Val::Px(180.0),
            padding: if backed {
                UiRect::axes(Val::Px(8.0), Val::Px(4.0))
            } else {
                UiRect::ZERO
            },
            ..default()
        },
        BackgroundColor(if backed {
            t.slate_bg.with_alpha(0.85)
        } else {
            Color::NONE
        }),
    ));
    outer.with_children(|c| {
        c.spawn((
            Text::new(format!("{}: {value}", n.label)),
            t.body_font(0.75),
            TextColor(t.parchment),
            Bind {
                id: id.clone(),
                part: Part::LabelValue,
            },
        ));
        c.spawn((
            Node {
                height: Val::Px(8.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BackgroundColor(t.void),
            BorderColor::all(t.ink_border),
        ))
        .with_children(|bar| {
            bar.spawn((
                Node {
                    width: Val::Percent(frac * 100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                BackgroundColor(fill),
                Bind {
                    id: id.clone(),
                    part: Part::MeterFill,
                },
            ));
        });
    });
    outer
}

fn error<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let text = n.error_text.clone().unwrap_or_else(|| n.label.clone());
    let mut e = p.spawn((
        Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
            border: UiRect::left(Val::Px(3.0)),
            ..default()
        },
        BackgroundColor(t.crimson.with_alpha(0.14)),
        BorderColor::all(t.crimson),
    ));
    e.with_children(|c| {
        // The wax seal.
        c.spawn((
            Node {
                width: Val::Px(10.0),
                height: Val::Px(10.0),
                ..default()
            },
            BackgroundColor(t.crimson),
        ));
        c.spawn((
            Text::new(text),
            t.body_font(1.0),
            TextColor(t.parchment),
            Bind {
                id: id.clone(),
                part: Part::Error,
            },
        ));
    });
    e
}

fn toast<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let mut e = p.spawn((
        Node {
            padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BackgroundColor(t.slate_panel),
        BorderColor::all(t.brass),
    ));
    e.with_children(|c| {
        c.spawn((
            Text::new(value_text(id, n)),
            t.body_font(1.0),
            TextColor(t.brass_bright),
            Bind {
                id: id.clone(),
                part: Part::Value,
            },
        ));
    });
    e
}

fn heading<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    dim: bool,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    // A list whose value is `a: x; b: y` (post-match stats) draws a header, then one row per
    // item with the name on its own line above its stats (so a name never fuses with the header).
    if let Some(v) = n.value.as_deref().filter(|v| v.contains("; ")) {
        let mut e = p.spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(4.0),
            width: Val::Percent(100.0),
            ..default()
        });
        let label = n.label.clone();
        let items: Vec<(String, String)> = v
            .split("; ")
            .map(|i| {
                let (name, rest) = i.split_once(": ").unwrap_or(("", i));
                (name.to_owned(), rest.to_owned())
            })
            .collect();
        e.with_children(|c| {
            c.spawn((
                Node {
                    margin: UiRect::bottom(Val::Px(4.0)),
                    ..default()
                },
                Text::new(label.trim().to_uppercase()),
                t.body_font(0.75),
                TextColor(t.brass),
            ));
            for (name, stats) in items {
                c.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                        border: UiRect::bottom(Val::Px(1.0)),
                        ..default()
                    },
                    BorderColor::all(t.ink_border),
                ))
                .with_children(|r| {
                    if !name.is_empty() {
                        r.spawn((Text::new(name), t.body_font(1.0), TextColor(t.parchment)));
                    }
                    r.spawn((Text::new(stats), t.body_font(0.75), TextColor(t.ash)));
                });
            }
        });
        return e;
    }
    let text = match &n.value {
        Some(v) => format!("{}  {v}", n.label),
        None => n.label.clone(),
    };
    let mut e = p.spawn(Node {
        padding: UiRect::bottom(Val::Px(2.0)),
        ..default()
    });
    e.with_children(|c| {
        let col = if dim {
            dim_alpha(t.brass, 0.40)
        } else {
            t.brass
        };
        c.spawn((
            Text::new(text.to_uppercase()),
            t.body_font(0.75),
            TextColor(col),
            Bind {
                id: id.clone(),
                part: Part::LabelValue,
            },
        ));
    });
    e
}

fn readout<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let s = id.as_str();
    let banner = s == "hud.banner.turn";
    let callout = s == "hud.toast.callout";
    let actionable = ui::walk::is_actionable(id, n.role);
    let badge = n.role == Role::Badge || actionable;
    let local_color = ctx
        .local_seat
        .map_or(t.cyan, |seat| t.player_color(usize::from(seat.0)));
    let is_your_turn_callout = callout && n.label.eq_ignore_ascii_case("Your Turn!");
    let is_sandbox_banner = banner && n.value.as_deref() == Some("Alchemy Lab");
    let is_your_turn_banner = banner && ctx.my_turn && !is_sandbox_banner;
    let color = if n.role == Role::Badge {
        status_color(t, id, n)
    } else {
        t.parchment
    };
    let long = n.value.as_ref().is_some_and(|v| v.len() > 48);
    let border_px = if is_your_turn_callout {
        2.0
    } else if badge {
        1.0
    } else {
        0.0
    };
    let frame_border = if is_your_turn_callout {
        local_color
    } else if badge {
        color
    } else {
        Color::NONE
    };
    let mut e = p.spawn((
        Node {
            flex_direction: if long {
                FlexDirection::Column
            } else {
                FlexDirection::Row
            },
            align_items: if long {
                AlignItems::Stretch
            } else {
                AlignItems::Center
            },
            column_gap: Val::Px(6.0),
            padding: if is_your_turn_callout {
                UiRect::axes(Val::Px(18.0), Val::Px(6.0))
            } else if badge {
                UiRect::axes(Val::Px(8.0), Val::Px(3.0))
            } else if banner {
                UiRect::axes(Val::Px(6.0), Val::Px(1.0))
            } else {
                UiRect::axes(Val::Px(2.0), Val::Px(1.0))
            },
            border: UiRect::all(Val::Px(border_px)),
            max_width: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(if is_your_turn_callout {
            t.slate_bg.mix(&local_color, 0.14).with_alpha(0.90)
        } else if callout {
            t.void.with_alpha(0.45)
        } else if badge {
            t.void.with_alpha(0.6)
        } else {
            Color::NONE
        }),
        BorderColor::all(frame_border),
        BaseBorder::all(frame_border),
    ));
    e.with_children(|c| {
        if callout {
            // Neon: Jacquard 12 at 36 px, 2 px noir.void shadow, over a subtle scrim.
            c.spawn((
                Text::new(value_text(id, n)),
                t.header_font(36.0),
                TextColor(if is_your_turn_callout {
                    local_color
                } else {
                    t.brass_bright
                }),
                TextShadow {
                    offset: Vec2::splat(2.0),
                    color: t.void,
                },
                Bind {
                    id: id.clone(),
                    part: Part::Value,
                },
            ));
            return;
        }
        if banner {
            if is_your_turn_banner {
                c.spawn((
                    Text::new(value_text(id, n)),
                    t.header_font(24.0),
                    TextColor(local_color),
                    TextShadow {
                        offset: Vec2::splat(2.0),
                        color: t.void,
                    },
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
            } else if is_sandbox_banner {
                c.spawn((
                    Text::new(value_text(id, n)),
                    t.header_font(24.0),
                    TextColor(t.brass_bright),
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
            } else {
                // Enemy / spectator turn: subdued ash Pixelify Sans so real names read clearly
                // without competing with YOUR TURN.
                c.spawn((
                    Text::new(value_text(id, n)),
                    t.body_font(1.0),
                    TextColor(t.ash),
                    Bind {
                        id: id.clone(),
                        part: Part::Value,
                    },
                ));
            }
            return;
        }
        if !redundant(&n.label, n.value.as_deref()) {
            c.spawn((
                Text::new(n.label.clone()),
                t.body_font(0.75),
                TextColor(t.ash),
                Bind {
                    id: id.clone(),
                    part: Part::Label,
                },
            ));
        }
        c.spawn((
            Text::new(value_text(id, n)),
            t.body_font(if long { 0.75 } else { 1.0 }),
            TextColor(
                if s == "hud.phase" && n.value.as_deref() == Some("retreat") {
                    t.amber
                } else {
                    color
                },
            ),
            TextLayout::linebreak(if long {
                bevy::text::LineBreak::AnyCharacter
            } else {
                bevy::text::LineBreak::WordBoundary
            }),
            Bind {
                id: id.clone(),
                part: Part::Value,
            },
        ));
        if let Some(err) = &n.error_text {
            c.spawn((
                Text::new(err.clone()),
                t.body_font(0.75),
                TextColor(t.crimson),
                Bind {
                    id: id.clone(),
                    part: Part::Error,
                },
            ));
        }
    });
    e
}

/// Updates bound texts and meter fills from the snapshot (no structural change).
pub fn refresh(
    snap: &UiSnapshot,
    focus: Option<&QaId>,
    hud: &ui::HudFacts,
    max_hp: u16,
    texts: &mut Query<(&Bind, &mut Text)>,
    fills: &mut Query<(&Bind, &mut Node), Without<Text>>,
) {
    for (b, mut text) in texts.iter_mut() {
        let Some(n) = snap.nodes.get(&b.id) else {
            continue;
        };
        let want = match b.part {
            Part::Label => {
                if redundant(&n.label, n.value.as_deref()) {
                    String::new()
                } else if n.role == Role::Readout || n.role == Role::Badge || n.role == Role::Hud {
                    n.label.clone()
                } else {
                    pretty(&n.label)
                }
            }
            Part::Value => value_text(&b.id, n),
            Part::LabelValue => match (&n.value, n.role) {
                (Some(v), Role::Canvas) => format!("{} · {v}", n.label),
                (Some(v), Role::Meter) => format!("{}: {v}", n.label),
                (Some(v), _) => format!("{}  {v}", n.label).to_uppercase(),
                (None, Role::List | Role::Panel) => n.label.to_uppercase(),
                (None, _) => n.label.clone(),
            },
            Part::Error => n.error_text.clone().unwrap_or_else(|| n.label.clone()),
            Part::Input => input_text(n.value.as_deref().unwrap_or(""), focus == Some(&b.id)),
            Part::MeterFill | Part::WizardHpFill => continue,
        };
        if text.0 != want {
            text.0 = want;
        }
    }
    let max_hp = max_hp.max(1);
    for (b, mut node) in fills.iter_mut() {
        let frac = match b.part {
            Part::MeterFill => {
                let Some(n) = snap.nodes.get(&b.id) else {
                    continue;
                };
                n.value
                    .as_deref()
                    .and_then(meter_fraction)
                    .map_or(0.0, |f| f.0)
            }
            Part::WizardHpFill => {
                let wid =
                    b.id.as_str()
                        .strip_prefix("hud.wizard.")
                        .and_then(|r| r.strip_suffix(".hp"))
                        .and_then(|s| s.parse::<u8>().ok());
                let hp = wid
                    .and_then(|id| hud.wizards.iter().find(|w| w.id.0 == id).map(|w| w.hp))
                    .or_else(|| {
                        snap.nodes
                            .get(&b.id)
                            .and_then(|n| n.value.as_deref()?.parse::<u16>().ok())
                    })
                    .unwrap_or(0);
                (f32::from(hp) / f32::from(max_hp)).clamp(0.0, 1.0)
            }
            _ => continue,
        };
        let w = Val::Percent(frac * 100.0);
        if node.width != w {
            node.width = w;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_labels() {
        assert_eq!(pretty("spark_bolt"), "Spark Bolt");
        assert_eq!(pretty("Wand 1"), "Wand 1");
        assert_eq!(pretty("(empty)"), "(empty)");
        assert_eq!(pretty("hat"), "Hat");
    }

    #[test]
    fn claim_tokens_are_masked_on_screen_only() {
        let id = QaId::parse("readout.lobby.llm_token.2").unwrap();
        let mut n = UiNode::new(Role::Readout, "Token");
        n.value = Some("a1b2c3d4e5f60718293a4b5c6d7e9f0e".into());
        assert_eq!(value_text(&id, &n), "a1b2…9f0e");
        assert_eq!(mask_token("abc"), "abc");
    }

    #[test]
    fn meters_parse() {
        assert_eq!(meter_fraction("4 / 28").map(|f| f.1), Some(false));
        assert_eq!(
            meter_fraction("100/100 (after cast 90)"),
            Some((1.0, false))
        );
        assert_eq!(meter_fraction("12 / 10"), Some((1.0, true)));
        assert_eq!(meter_fraction("ready"), None);
    }

    #[test]
    fn input_elides_and_carets() {
        assert_eq!(input_text("abc", true), "abc_");
        let long = "x".repeat(100);
        let s = input_text(&long, false);
        assert_eq!(s.chars().count(), 44);
        assert!(s.starts_with('…'));
    }

    #[test]
    fn forfeit_cancel_is_not_danger() {
        assert!(is_danger("btn.forfeit.confirm"));
        assert!(!is_danger("btn.forfeit.cancel"));
    }
}
