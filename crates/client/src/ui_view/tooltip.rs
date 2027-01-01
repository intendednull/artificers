//! Universal lightweight tooltip & mobile inspect-strip renderer (`UX-0`).
//!
//! - **Desktop (`LayoutMode::Desktop`):** hovering any `UiNode` with `tooltip: Some(...)` opens a
//!   crisp floating Runic Artifice card (`GlobalZIndex(25)`, outside the UI hit tree) after `<= 60 ms`
//!   hover (instant while warm-scrubbing), clamped inside the viewport so it never overflows.
//! - **Mobile (`LayoutMode::CompactTouch`):** long-pressing (`>= 500 ms`) any tooltip-bearing node
//!   shows a compact non-blocking top/bottom inspect strip (outside the UI hit tree) that auto-dismisses
//!   on the next tap or after 4 s.
//! - **Zero UI tree rebuilds on hover:** one persistent [`TooltipRoot`] entity lives outside
//!   `UiRoot` and updates in place.

use std::collections::BTreeSet;

use bevy::prelude::*;
use bevy::text::ComputedTextBlock;
use bevy::ui::{ComputedNode, UiGlobalTransform, UiScale};
use bevy::window::PrimaryWindow;
use ui::{LayoutMode, QaId, Tooltip, UiAction};

use super::core::{self, SafeAreaInsets};
use super::theme::Theme;
use super::view::{Hit, LAYER_TIP, QaTag};

/// Desktop hover delay before opening a cold tooltip (must stay `<= 60 ms`).
pub const DESKTOP_HOVER_DELAY_MS: f32 = 55.0;
/// Grace window where moving to another tooltipped widget keeps tooltips instant.
pub const DESKTOP_WARM_MS: f32 = 180.0;
/// Mobile long-press duration to open the inspect strip (`>= 500 ms`, as phones have it). The strip opens a
/// frame later: on a slow page a release can arrive after the frame that follows it.
pub const MOBILE_LONG_PRESS_MS: f32 = 500.0;
/// Shortest time the mobile inspect strip stays after the finger has left (`4.0 s`).
pub const MOBILE_DISMISS_MS: f32 = 4000.0;
/// Reading time for one character of a longer explanation, and the longest time a strip stays.
const MOBILE_READ_MS: f32 = 50.0;
const MOBILE_LONGEST_MS: f32 = 12_000.0;
/// With the Add button in it there is something to read and then to press.
const MOBILE_ADD_DISMISS_MS: f32 = 9000.0;
/// Maximum finger movement before a mobile touch is treated as a drag instead of a long-press.
const MOBILE_MOVE_SLOP_PX: f32 = 14.0;

const CARD_MAX_W: f32 = 324.0;
const EDGE_MARGIN: f32 = 8.0;
/// What `replay::spawn_cast_log_panel` keeps free at the right of the match summary's cast log on a desktop.
pub(super) const LOG_MARGIN: f32 = 48.;
const ANCHOR_GAP: f32 = 8.0;

/// Keeps text rendered in Bevy's built-in `FiraMono-subset.ttf` strictly inside ASCII glyphs
/// so typographic separators never draw missing-glyph tofu boxes.
pub(super) fn mono_ascii(s: &str) -> String {
    s.replace('·', "|")
        .replace(['—', '–'], "-")
        .replace('…', "...")
        .replace('→', "->")
        .replace('×', "x")
        .replace(['‘', '’'], "'")
        .replace(['“', '”'], "\"")
        .replace('−', "-")
        .replace('›', ">")
        .replace('≥', ">=")
}

/// Visible `QaTag` nodes carrying a `Tooltip`, in paint order (topmost last), window logical px.
/// Includes disabled buttons/cards and `Role::Hud` pills so players can inspect locked spells,
/// Apex runes, stains, and danger indicators without making them clickable.
#[derive(Resource, Default)]
pub struct TooltipTargets(pub Vec<(Rect, u8, QaId)>);

impl TooltipTargets {
    /// Where that node is on the screen.
    fn of(&self, id: &QaId) -> Option<Rect> {
        self.0.iter().find(|(_, _, t)| t == id).map(|(r, _, _)| *r)
    }

    pub fn at(&self, p: Vec2) -> Option<(Rect, QaId)> {
        self.0
            .iter()
            .enumerate()
            .filter(|(_, (r, _, _))| r.contains(p))
            .max_by_key(|(i, (_, layer, _))| (*layer, *i))
            .map(|(_, (r, _, id))| (*r, id.clone()))
    }
}

/// Persistent root entity for the floating tooltip card / mobile inspect strip.
#[derive(Component)]
pub struct TooltipRoot;

/// Marker on the summary `Text` child so overflowing mobile strips shorten only the summary
/// using Bevy's real post-wrap `ComputedTextBlock` layout (keeping chips and keywords intact).
#[derive(Component)]
pub struct TooltipSummary;

#[derive(Clone, Debug)]
struct TouchHold {
    finger: u64,
    id: QaId,
    rect: Rect,
    start: Vec2,
    elapsed_ms: f32,
    triggered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MobileAnchor {
    at_top: bool,
    left: f32,
    width: f32,
    edge_inset: f32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ShortenedKey {
    id: QaId,
    title: String,
    summary: String,
    keywords: Vec<String>,
    add: bool,
}

#[derive(Clone, Debug)]
struct MobileInspect {
    id: QaId,
    rect: Rect,
    remaining_ms: f32,
    /// Viewport + safe-area snapshot when geometry was chosen; a change (rotation / cutouts)
    /// drops cached geometry and re-reads the held element's rect.
    env: Option<(IVec2, [i32; 4])>,
    /// Fixed horizontal span and anchored screen edge (`height` grows/shrinks freely).
    anchor: Option<MobileAnchor>,
    /// Waiting for post-rotation `TooltipTargets` to pick up the held element's new rect.
    refresh_rect: bool,
    /// Post-wrap, post-`mono_ascii` shortened summary when the full strip would leave the screen.
    shortened_summary: Option<String>,
    /// Raw tooltip identity excluding live status `chips`, so ticking cooldowns/recovery keep
    /// `shortened_summary` instead of flashing the full text for one frame.
    shortened_for: Option<ShortenedKey>,
}

impl MobileInspect {
    fn open(id: QaId, rect: Rect, remaining_ms: f32) -> Self {
        Self {
            id,
            rect,
            remaining_ms,
            env: None,
            anchor: None,
            refresh_rect: false,
            shortened_summary: None,
            shortened_for: None,
        }
    }
}

#[derive(Resource, Default)]
pub struct TooltipState {
    // Remember the pointer that chose a station or spell. On the next
    // screen a different card may now be under that same stationary cursor.
    instrument_screen: bool,
    quiet_at: Option<Vec2>,
    hover_id: Option<QaId>,
    hover_rect: Rect,
    hover_ms: f32,
    warm_ms: f32,
    touch_hold: Option<TouchHold>,
    mobile_active: Option<MobileInspect>,
    /// Touch finger IDs that triggered a mobile long-press inspect strip; consumed on finger
    /// release/cancel by `input::pointer_and_keys` so lifting the finger never fires `UiAction::Click`.
    suppressed_touch_fingers: BTreeSet<u64>,
    shown_key: Option<(QaId, Tooltip, LayoutMode, bool)>,
    /// Active desktop tooltip `(id, anchor_ui)` placed after `UiSystems::PostLayout` in [`place`].
    desktop_anchor: Option<(QaId, Rect)>,
    /// Where the card lies, window logical px.
    shown_at: Rect,
}

impl TooltipState {
    /// A quick first tap on a rune has the same inspect affordance as a
    /// long press. The strip is transparent to input and clears on tap two.
    pub(super) fn inspect_rune(&mut self, id: QaId, rect: Rect, _tooltip: Tooltip) {
        self.mobile_active = Some(MobileInspect::open(id, rect, MOBILE_ADD_DISMISS_MS));
    }

    fn quiet_pointer(&mut self, instrument: bool, cursor: Option<Vec2>, click: bool) -> bool {
        if instrument && (!self.instrument_screen || click) {
            self.quiet_at = cursor;
        } else if !instrument || self.quiet_at != cursor {
            self.quiet_at = None;
        }
        self.instrument_screen = instrument;
        self.quiet_at.is_some()
    }

    /// Returns `true` and clears suppression if `finger` already triggered a mobile long-press.
    pub fn take_suppressed_touch(&mut self, finger: u64) -> bool {
        self.suppressed_touch_fingers.remove(&finger)
    }

    /// Dismiss the previous strip on press, before input dispatches releases.
    /// Down and up can arrive in the same frame on a fast touch.
    pub fn begin_touch(&mut self, finger: u64) {
        self.mobile_active = None;
        self.suppressed_touch_fingers.remove(&finger);
    }

    /// Whether `finger` is currently marked as consumed by a mobile long-press.
    #[cfg(test)]
    pub fn is_touch_suppressed(&self, finger: u64) -> bool {
        self.suppressed_touch_fingers.contains(&finger)
    }
}

/// Spawns the single persistent `TooltipRoot` entity once at startup.
pub fn setup(mut commands: Commands) {
    commands.spawn((
        TooltipRoot,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(EDGE_MARGIN),
            top: Val::Px(EDGE_MARGIN),
            width: Val::Px(CARD_MAX_W),
            max_width: Val::Px(CARD_MAX_W),
            height: Val::Auto,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Stretch,
            row_gap: Val::Px(5.0),
            padding: UiRect::axes(Val::Px(15.0), Val::Px(13.0)),
            border: UiRect::all(Val::Px(2.0)),
            ..default()
        },
        BackgroundColor(Color::srgba_u8(12, 15, 21, 255)),
        BorderColor::all(Color::srgb_u8(0xC4, 0x9A, 0x54)),
        GlobalZIndex(25),
        Visibility::Hidden,
    ));
}

type TooltipRootQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Node,
        &'static mut Visibility,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
        &'static ComputedNode,
    ),
    With<TooltipRoot>,
>;

type TooltipSummaryQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Text,
        &'static ComputedTextBlock,
        &'static ComputedNode,
    ),
    (With<TooltipSummary>, Without<TooltipRoot>),
>;

/// Updates the persistent tooltip card / mobile inspect strip in place (zero `UiRoot` rebuilds).
#[allow(clippy::too_many_arguments)]
pub fn update(
    mut commands: Commands,
    time: Res<Time>,
    window: Single<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    scale: Res<UiScale>,
    theme: Res<Theme>,
    targets: Res<TooltipTargets>,
    mut state: ResMut<TooltipState>,
    mut root_q: TooltipRootQuery,
    mut summary_q: TooltipSummaryQuery,
) {
    let Ok((root_entity, mut node, mut vis, mut bg, mut border, computed)) = root_q.single_mut()
    else {
        return;
    };

    let dt_ms = (time.delta_secs() * 1000.0).clamp(0.0, 100.0);
    let win_vp = Vec2::new(window.width(), window.height());
    let ui_scale = scale.0.max(0.01);
    let ui_vp = win_vp / ui_scale;

    let (layout, safe_area, open_select, desired, asked) = core::with(|c| {
        let snap = c.shell.snapshot_arc();
        let layout = snap.layout;
        let safe_area = c.safe_area;
        let open_select = c.open_select.is_some();
        // Under walker `manual_clock` (deterministic UI suites on slow SwiftShader), treat each
        // frame as one nominal 60 Hz step so a 2-frame tap never exceeds `MOBILE_LONG_PRESS_MS`.
        let step_dt_ms = if c.manual_clock { 16.0 } else { dt_ms };

        let inspect = c.inspect_on_release.take();
        // The card in the library that was tapped or clicked: its explanation has the Add button.
        let mut asked = (snap.nodes)
            .contains_key(&ui::ids::BTN_CRAFT_ADD_RUNE.id())
            .then(|| c.shell.model.asked_card().cloned())
            .flatten();
        let desired: Option<(QaId, Tooltip, Rect)> = match layout {
            LayoutMode::Desktop => {
                state.touch_hold = None;
                state.mobile_active = None;
                let mut quiet = state.quiet_pointer(
                    matches!(
                        snap.active_screen.as_str(),
                        "screen.spellcraft" | "screen.match_hud"
                    ),
                    window.cursor_position(),
                    mouse.pressed(MouseButton::Left) || mouse.just_released(MouseButton::Left),
                );
                if let Some(requested) = inspect
                    && window
                        .cursor_position()
                        .and_then(|p| targets.at(p))
                        .is_some_and(|(_, id)| id == requested)
                {
                    state.quiet_at = None;
                    state.warm_ms = DESKTOP_WARM_MS;
                    quiet = false;
                }
                // After a click it stays, so that the pointer can go to the button, until the pointer
                // points at another thing with an explanation.
                if let Some(id) = &asked {
                    let left = window.cursor_position().is_some_and(|p| {
                        !state.shown_at.contains(p)
                            && !mouse.pressed(MouseButton::Left)
                            && targets.at(p).is_some_and(|(_, other)| other != *id)
                    });
                    if left || open_select || targets.of(id).is_none() {
                        c.act(UiAction::Inspect(None));
                        asked = None;
                    }
                }
                if let Some(id) = &asked
                    && let Some(rect) = targets.of(id)
                    && let Some(tip) = snap.nodes.get(id).and_then(|n| n.tooltip.clone())
                {
                    state.warm_ms = DESKTOP_WARM_MS;
                    Some((id.clone(), tip, rect))
                } else if open_select || quiet || mouse.pressed(MouseButton::Left) {
                    state.hover_id = None;
                    state.hover_ms = 0.0;
                    None
                } else if let Some(cursor) = window.cursor_position()
                    && let Some((rect, id)) = targets.at(cursor)
                    && let Some(tip) = snap.nodes.get(&id).and_then(|n| n.tooltip.clone())
                {
                    if state.hover_id.as_ref() == Some(&id) {
                        state.hover_ms += dt_ms;
                        state.hover_rect = rect;
                    } else {
                        state.hover_id = Some(id.clone());
                        state.hover_rect = rect;
                        // Warm scrubbing across adjacent swatches/runes opens immediately.
                        state.hover_ms = if state.warm_ms > 0.0 {
                            DESKTOP_HOVER_DELAY_MS
                        } else {
                            0.0
                        };
                    }
                    if state.hover_ms >= DESKTOP_HOVER_DELAY_MS {
                        state.warm_ms = DESKTOP_WARM_MS;
                        Some((id, tip, rect))
                    } else {
                        None
                    }
                } else {
                    state.hover_id = None;
                    state.hover_ms = 0.0;
                    state.warm_ms = (state.warm_ms - dt_ms).max(0.0);
                    None
                }
            }
            LayoutMode::CompactTouch => {
                state.hover_id = None;
                state.hover_ms = 0.0;
                state.warm_ms = 0.0;

                if touches.any_just_pressed() {
                    if let Some(t) = touches.iter_just_pressed().next() {
                        let pos = super::input::touch_logical_pos(t.position(), &window);
                        if let Some((rect, id)) = targets.at(pos)
                            && snap.nodes.get(&id).is_some_and(|n| n.tooltip.is_some())
                        {
                            state.touch_hold = Some(TouchHold {
                                finger: t.id(),
                                id,
                                rect,
                                start: pos,
                                elapsed_ms: 0.0,
                                triggered: false,
                            });
                        } else {
                            state.touch_hold = None;
                        }
                    }
                } else if let Some(hold) = &mut state.touch_hold {
                    // Advance long-press timer on frames after the initial touch-down while
                    // the same finger stays still (never count the pre-touch frame's dt).
                    if let Some(t) = touches.get_pressed(hold.finger) {
                        let pos = super::input::touch_logical_pos(t.position(), &window);
                        if pos.distance(hold.start) > MOBILE_MOVE_SLOP_PX
                            || (!hold.triggered
                                && snap.nodes.get(&hold.id).is_none_or(|n| n.tooltip.is_none()))
                        {
                            state.touch_hold = None;
                        } else {
                            // Judged by the time up to the last frame. This frame's may have
                            // passed with the finger already up, and its release on the way.
                            let held_ms = hold.elapsed_ms;
                            hold.elapsed_ms += step_dt_ms;
                            if !hold.triggered
                                && held_ms >= MOBILE_LONG_PRESS_MS
                                && let Some(tip) =
                                    snap.nodes.get(&hold.id).and_then(|n| n.tooltip.as_ref())
                            {
                                hold.triggered = true;
                                let finger = hold.finger;
                                let id = hold.id.clone();
                                let rect = hold.rect;
                                state.suppressed_touch_fingers.insert(finger);
                                let card = id.as_str().starts_with("card.craft.rune.");
                                if card {
                                    c.act(UiAction::Inspect(Some(id.clone())));
                                }
                                let duration = if card {
                                    MOBILE_ADD_DISMISS_MS
                                } else {
                                    reading_ms(tip)
                                };
                                state.mobile_active = Some(MobileInspect::open(id, rect, duration));
                            }
                        }
                    } else {
                        state.touch_hold = None;
                    }
                }

                // The strip of the tap that opened a list would cover the list.
                if open_select {
                    state.mobile_active = None;
                }
                // It stays as long as the finger that asked for it rests, following the current
                // snapshot and closing as soon as the node disappears or loses its tooltip.
                let resting = state.touch_hold.as_ref().is_some_and(|h| h.triggered);
                let mut live_tip = None;
                if let Some(active) = &mut state.mobile_active {
                    if !resting {
                        active.remaining_ms = (active.remaining_ms - step_dt_ms).max(0.0);
                    }
                    let tip_now = snap
                        .nodes
                        .get(&active.id)
                        .and_then(|n| n.tooltip.as_ref())
                        .cloned();
                    if active.remaining_ms <= 0.0 || tip_now.is_none() {
                        state.mobile_active = None;
                    } else {
                        live_tip = tip_now;
                    }
                }
                // Add was pressed, or the strip went by itself: the two go together.
                let asked_now = c.shell.model.asked_card().cloned();
                match &state.mobile_active {
                    Some(a) if a.id.as_str().starts_with("card.craft.rune.") => {
                        if asked_now.is_none() && snap.nodes.get(&a.id).is_some_and(|n| n.enabled) {
                            state.mobile_active = None;
                            live_tip = None;
                        }
                    }
                    _ if asked_now.is_some() => c.act(UiAction::Inspect(None)),
                    _ => {}
                }

                state
                    .mobile_active
                    .as_ref()
                    .zip(live_tip)
                    .map(|(m, tip)| (m.id.clone(), tip, m.rect))
            }
        };

        c.active_tooltip = desired
            .as_ref()
            .map(|(id, tip, _)| format!("{id}: {}", tip.title));
        (layout, safe_area, open_select, desired, asked)
    });

    let _ = open_select;
    let Some((id, mut tip, mut anchor_win)) = desired else {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
            // Hidden nodes still take taps, and the Add button would lie over the library unseen.
            commands.entity(root_entity).despawn_children();
            node.bottom = Val::Auto;
            node.height = Val::Auto;
            node.max_height = Val::Auto;
            node.overflow = Overflow::DEFAULT;
            state.shown_key = None;
        }
        state.desktop_anchor = None;
        state.shown_at = Rect::EMPTY;
        return;
    };

    let compact = layout == LayoutMode::CompactTouch;
    let card_w = if compact {
        compact_card_width(ui_vp.x, safe_area)
    } else {
        CARD_MAX_W
    };

    // A full starter book can leave no space beside the rail for a hint.
    if id.as_str().starts_with("card.craft.rune.") {
        tip.chips.push(
            if compact {
                "Double-tap to add"
            } else {
                "Double-click to add"
            }
            .into(),
        );
    } else if id.as_str().starts_with("slot.craft.rune.") && tip.title != "(empty)" {
        tip.chips.push(
            if compact {
                "Double-tap to remove"
            } else {
                "Double-click to remove"
            }
            .into(),
        );
    }
    let add = asked.as_ref() == Some(&id);

    // On a phone, keep the anchored screen edge and width fixed while letting height grow or
    // shrink freely on the other side (never silently clipping). On rotation or safe-area change,
    // drop cached geometry and shortened text, adopt the held node's new rect, and lay out again.
    let st = &mut *state;
    let mut mobile_anchor_now = None;
    if compact && let Some(active) = &mut st.mobile_active {
        let env_now = (
            IVec2::new(ui_vp.x.round() as i32, ui_vp.y.round() as i32),
            [
                safe_area.top.round() as i32,
                safe_area.right.round() as i32,
                safe_area.bottom.round() as i32,
                safe_area.left.round() as i32,
            ],
        );
        if active.env.is_some_and(|prev| prev != env_now) {
            active.anchor = None;
            active.shortened_summary = None;
            active.shortened_for = None;
            active.refresh_rect = true;
            if let Some(new_rect) = targets.of(&active.id) {
                active.rect = new_rect;
                anchor_win = new_rect;
                if let Some(hold) = &mut st.touch_hold
                    && hold.id == active.id
                {
                    hold.rect = new_rect;
                }
            }
        } else if active.refresh_rect
            && let Some(new_rect) = targets.of(&active.id)
        {
            if new_rect != active.rect {
                active.rect = new_rect;
                anchor_win = new_rect;
                active.anchor = None;
                active.shortened_summary = None;
                active.shortened_for = None;
                if let Some(hold) = &mut st.touch_hold
                    && hold.id == active.id
                {
                    hold.rect = new_rect;
                }
            }
            active.refresh_rect = false;
        }
        active.env = Some(env_now);

        let raw_key = ShortenedKey {
            id: id.clone(),
            title: tip.title.clone(),
            summary: tip.summary.clone(),
            keywords: tip.keywords.clone(),
            add,
        };
        if active.shortened_for.as_ref() != Some(&raw_key) {
            active.shortened_summary = None;
            active.shortened_for = Some(raw_key);
        }
        let anchor_ui = Rect::from_corners(anchor_win.min / ui_scale, anchor_win.max / ui_scale);
        let a = *active
            .anchor
            .get_or_insert_with(|| mobile_anchor(anchor_ui, card_w, ui_vp, safe_area));
        mobile_anchor_now = Some(a);
        if let Some(short) = &active.shortened_summary {
            tip.summary = short.clone();
        }
    }

    let key = (id.clone(), tip.clone(), layout, add);
    let content_changed = st.shown_key.as_ref() != Some(&key);
    if content_changed {
        st.shown_key = Some(key);
        *bg = BackgroundColor(theme.void.mix(&theme.slate_bg, 0.85).with_alpha(1.0));
        *border = BorderColor::all(theme.brass);
        commands
            .entity(root_entity)
            .insert(theme.metal.plate(super::metalwork::Finish::Panel));
        node.padding = if compact {
            UiRect::axes(Val::Px(13.0), Val::Px(10.0))
        } else {
            UiRect::axes(Val::Px(12.0), Val::Px(10.0))
        };
        node.row_gap = Val::Px(if compact { 3.0 } else { 5.0 });
        commands.entity(root_entity).despawn_children();
        commands.entity(root_entity).with_children(|card| {
            let icon = core::with(|c| {
                let key = id.as_str();
                if let Some(slot) = key
                    .strip_prefix("btn.hud.spell.")
                    .and_then(|s| s.parse::<u8>().ok())
                {
                    return theme.spell_icon(
                        &c.shell.model.catalog().tables,
                        c.shell.model.hud_book_ref(),
                        slot,
                    );
                }
                if key.starts_with("slot.craft.rune.") || key.starts_with("card.craft.rune.") {
                    let snap = c.shell.snapshot_arc();
                    let node = snap.nodes.get(&id)?;
                    return Some(theme.rune_icon(&node.label, node.value.as_deref()));
                }
                None
            });
            build_tooltip_contents(card, &theme, &tip, compact, icon);
            if add {
                add_button(card, &theme, compact);
            }
        });
    } else if compact
        && let Some(active) = &mut st.mobile_active
        && let Some(a) = mobile_anchor_now
        && computed.size.x > 1.0
        && computed.size.y > 1.0
    {
        // Limit the strip to the free space on its side of the held element (keeping a small gap)
        // by shortening only the summary with "..." after wrapping and mono_ascii replacement.
        // Deliberate: if chips and keyword lines alone need more than that, they stay complete
        // and may cover the held element rather than be cut off.
        let safe_h = (ui_vp.y - safe_area.top - safe_area.bottom - 2.0 * EDGE_MARGIN).max(40.0);
        let anchor_ui = Rect::from_corners(anchor_win.min / ui_scale, anchor_win.max / ui_scale);
        let side_h = if a.at_top {
            anchor_ui.min.y - ANCHOR_GAP - a.edge_inset
        } else {
            (ui_vp.y - a.edge_inset) - (anchor_ui.max.y + ANCHOR_GAP)
        }
        .max(40.0);
        let max_strip_h = safe_h.min(side_h);
        let measured_h = computed.size.y * computed.inverse_scale_factor;
        if measured_h > max_strip_h + 0.5
            && let Ok((mut summary_text, block, summary_node)) = summary_q.single_mut()
            && summary_node.size.x > 1.0
            && summary_node.size.y > 1.0
        {
            let total_lines = wrapped_line_count(block);
            if total_lines > 1 {
                let summary_h = summary_node.size.y * summary_node.inverse_scale_factor;
                let line_h = (summary_h / total_lines as f32).max(1.0);
                let drop_lines = ((measured_h - max_strip_h) / line_h).ceil().max(1.0) as usize;
                let keep_lines = total_lines.saturating_sub(drop_lines).max(1);
                if let Some(shorter) =
                    shorten_wrapped_summary(&summary_text.0, block, summary_node.size.x, keep_lines)
                {
                    summary_text.0 = shorter.clone();
                    active.shortened_summary = Some(shorter.clone());
                    let mut updated_tip = tip.clone();
                    updated_tip.summary = shorter;
                    st.shown_key = Some((id.clone(), updated_tip, layout, add));
                }
            }
        }
    }

    node.height = Val::Auto;
    node.max_height = Val::Auto;
    node.overflow = Overflow::DEFAULT;
    if let Some(a) = mobile_anchor_now {
        st.desktop_anchor = None;
        node.width = Val::Px(a.width);
        node.max_width = Val::Px(a.width);
        node.left = Val::Px(a.left);
        if a.at_top {
            node.top = Val::Px(a.edge_inset);
            node.bottom = Val::Auto;
        } else {
            node.top = Val::Auto;
            node.bottom = Val::Px(a.edge_inset);
        }
    } else {
        // Desktop cards are positioned after `UiSystems::PostLayout` in `place` using Bevy's
        // real measured size for this frame's children, so neither first opens nor live status
        // ticks ever render at a guessed position.
        let anchor_ui = Rect::from_corners(anchor_win.min / ui_scale, anchor_win.max / ui_scale);
        st.desktop_anchor = Some((id, anchor_ui));
        node.width = Val::Px(card_w);
        node.max_width = Val::Px(card_w);
        node.left = Val::Px(0.0);
        node.top = Val::Px(0.0);
        node.bottom = Val::Auto;
    }
    if *vis != Visibility::Visible {
        *vis = Visibility::Visible;
    }
}

/// Translates the laid-out desktop tooltip card after `UiSystems::PostLayout` using its real
/// measured size, and records `shown_at` for both desktop cards and compact strips (without
/// moving compact strips).
pub fn place(
    window: Single<&Window, With<PrimaryWindow>>,
    scale: Res<UiScale>,
    state: Option<ResMut<TooltipState>>,
    root_q: Query<(Entity, &ComputedNode, &Visibility), With<TooltipRoot>>,
    children: Query<&Children>,
    mut transforms: Query<&mut UiGlobalTransform>,
) {
    let Some(mut state) = state else { return };
    let Ok((root_entity, computed, vis)) = root_q.single() else {
        return;
    };
    if *vis != Visibility::Visible {
        return;
    }
    let inv = computed.inverse_scale_factor;
    if computed.size.x <= 1.0 || computed.size.y <= 1.0 || inv <= 0.0 {
        return;
    }
    let Ok(root_xf) = transforms.get(root_entity) else {
        return;
    };
    let measured_ui = computed.size * inv;
    let ui_scale = scale.0.max(0.01);
    let current_min_phys = super::rect_of(computed, root_xf).min;
    let pos_ui = if let Some((id, anchor_ui)) = state.desktop_anchor.clone() {
        let ui_vp = Vec2::new(window.width(), window.height()) / ui_scale;
        let pos_ui = clamp_desktop_pos(&id, anchor_ui, measured_ui, ui_vp).round();
        let delta_phys = pos_ui / inv - current_min_phys;
        if delta_phys.abs().max_element() > 1e-4 {
            for entity in std::iter::once(root_entity).chain(children.iter_descendants(root_entity))
            {
                if let Ok(mut xf) = transforms.get_mut(entity) {
                    let mut affine = xf.affine();
                    affine.translation += delta_phys;
                    *xf = affine.into();
                }
            }
        }
        pos_ui
    } else {
        current_min_phys * inv
    };
    // With the gap to the card, which the pointer crosses on its way to the button.
    state.shown_at = Rect::from_corners(
        (pos_ui - ANCHOR_GAP) * ui_scale,
        (pos_ui + measured_ui + ANCHOR_GAP) * ui_scale,
    );
}

fn compact_card_width(viewport_w: f32, safe_area: SafeAreaInsets) -> f32 {
    (viewport_w - safe_area.left - safe_area.right - 24.0).clamp(240.0, 560.0)
}

fn mobile_anchor(anchor: Rect, card_w: f32, viewport: Vec2, safe: SafeAreaInsets) -> MobileAnchor {
    let min_x = safe.left + EDGE_MARGIN;
    let max_x = (viewport.x - safe.right - card_w - EDGE_MARGIN).max(min_x);
    let usable_w = (viewport.x - safe.left - safe.right).max(1.0);
    let left = (safe.left + (usable_w - card_w) * 0.5)
        .clamp(min_x, max_x)
        .round();
    let at_top = anchor.center().y > viewport.y * 0.5;
    let edge_inset = if at_top {
        (safe.top + EDGE_MARGIN).round()
    } else {
        (safe.bottom + EDGE_MARGIN).round()
    };
    MobileAnchor {
        at_top,
        left,
        width: card_w,
        edge_inset,
    }
}

fn wrapped_line_count(block: &ComputedTextBlock) -> usize {
    block
        .buffer()
        .lines()
        .filter(|line| line.runs().any(|r| r.visual_clusters().next().is_some()))
        .count()
}

/// Shortens an already-`mono_ascii`-replaced summary text to at most `keep_lines` wrapped lines
/// with an ASCII `"..."` suffix using Bevy's real `ComputedTextBlock` line layout and cluster
/// advances (measured after wrapping and character replacement, never by character count).
fn shorten_wrapped_summary(
    text: &str,
    block: &ComputedTextBlock,
    avail_w: f32,
    keep_lines: usize,
) -> Option<String> {
    let mut line_clusters: Vec<Vec<(std::ops::Range<usize>, f32)>> = Vec::new();
    for line in block.buffer().lines() {
        let mut clusters = Vec::new();
        for run in line.runs() {
            for cluster in run.visual_clusters() {
                clusters.push((cluster.text_range(), cluster.advance()));
            }
        }
        if !clusters.is_empty() {
            line_clusters.push(clusters);
        }
    }
    let total_lines = line_clusters.len();
    if total_lines == 0 {
        return None;
    }
    let target_line = keep_lines.clamp(1, total_lines) - 1;
    let clusters = &line_clusters[target_line];
    let max_adv = clusters
        .iter()
        .map(|(_, adv)| *adv)
        .fold(0.0_f32, f32::max)
        .max(1.0);
    let ellipsis_w = max_adv * 3.0;
    let line_end = clusters
        .iter()
        .map(|(r, _)| r.end)
        .max()
        .unwrap_or(0)
        .min(text.len());
    let mut used_w: f32 = clusters.iter().map(|(_, adv)| *adv).sum();
    let mut cut = line_end;
    for (range, adv) in clusters.iter().rev() {
        if used_w + ellipsis_w <= avail_w + 0.5 {
            break;
        }
        used_w = (used_w - *adv).max(0.0);
        cut = range.start.min(cut);
    }
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let line_start = clusters
        .iter()
        .map(|(r, _)| r.start)
        .min()
        .unwrap_or(0)
        .min(cut);
    let mut head = text[..cut].trim_end();
    if line_start < head.len()
        && cut < text.len()
        && !text[cut..].starts_with(char::is_whitespace)
        && let Some(space) = head[line_start..].rfind(char::is_whitespace)
        && space > 0
    {
        head = head[..line_start + space].trim_end();
    }
    let candidate = format!("{head}...");
    (candidate != text).then_some(candidate)
}

/// How long a phone shows an explanation that a hold has opened.
fn reading_ms(tip: &Tooltip) -> f32 {
    (tip.summary.chars().count() as f32 * MOBILE_READ_MS)
        .clamp(MOBILE_DISMISS_MS, MOBILE_LONGEST_MS)
}

/// Computes a clamped top-left position for a Desktop hover tooltip card (`UI-8` safe).
pub fn clamp_desktop_pos(id: &QaId, anchor: Rect, card_size: Vec2, viewport: Vec2) -> Vec2 {
    let max_x = (viewport.x - card_size.x - EDGE_MARGIN).max(EDGE_MARGIN);
    let max_y = (viewport.y - card_size.y - EDGE_MARGIN).max(EDGE_MARGIN);

    // Below the cast log are the buttons and above it the scores. Beside it the card may lie over the
    // last few pixels of the log, which no line reaches.
    let right = anchor.max.x + ANCHOR_GAP;
    if *id == ui::ids::PANEL_POST_CAST_LOG.id() && right - max_x <= LOG_MARGIN {
        let y = anchor.max.y - card_size.y;
        return Vec2::new(right.min(max_x), y.clamp(EDGE_MARGIN, max_y));
    }
    // Above the scores are the winner and title. Open beside the table
    // if there is room, otherwise below its right edge.
    if *id == ui::ids::LIST_POST_STATS.id() {
        let y = if right <= max_x {
            anchor.min.y
        } else {
            anchor.max.y + ANCHOR_GAP
        };
        return Vec2::new(right.clamp(EDGE_MARGIN, max_x), y.clamp(EDGE_MARGIN, max_y));
    }

    let above_y = anchor.min.y - card_size.y - ANCHOR_GAP;
    let y = if above_y >= EDGE_MARGIN {
        above_y
    } else {
        let below_y = anchor.max.y + ANCHOR_GAP;
        if below_y + card_size.y + EDGE_MARGIN <= viewport.y {
            below_y
        } else {
            above_y.clamp(EDGE_MARGIN, max_y)
        }
    };

    let x = anchor.min.x.clamp(EDGE_MARGIN, max_x);
    Vec2::new(x, y.clamp(EDGE_MARGIN, max_y))
}

/// Computes a clamped top-left position for a CompactTouch inspect strip away from the pressed target.
pub fn clamp_mobile_strip_pos(
    anchor: Rect,
    card_size: Vec2,
    viewport: Vec2,
    safe: SafeAreaInsets,
) -> Vec2 {
    let min_x = safe.left + EDGE_MARGIN;
    let max_x = (viewport.x - safe.right - card_size.x - EDGE_MARGIN).max(min_x);
    let min_y = safe.top + EDGE_MARGIN;
    let max_y = (viewport.y - safe.bottom - card_size.y - EDGE_MARGIN).max(min_y);

    let usable_w = (viewport.x - safe.left - safe.right).max(1.0);
    let x = (safe.left + (usable_w - card_size.x) * 0.5).clamp(min_x, max_x);
    let y = if anchor.center().y > viewport.y * 0.5 {
        min_y
    } else {
        max_y
    };
    Vec2::new(x, y.clamp(min_y, max_y))
}

fn chip_color(t: &Theme, chip: &str) -> Color {
    let up = chip.to_ascii_uppercase();
    if up == "ENHANCEMENT" || up.contains("APEX") || up.contains("LEGENDARY") || up.contains("ULT")
    {
        t.brass_bright
    } else if up.contains("HAZARD")
        || up.contains("DANGER")
        || up.contains("LOCKED")
        || up.contains("OVER")
        || up.contains("EXPLOSIVE")
        || up.contains("CORROSIVE")
        || up == "NO EFFECT"
        || up == "IDLE"
    {
        t.amber
    } else if up == "EMITTER"
        || up.contains("DELIVERY")
        || up.contains("SWIFT")
        || up.contains("CONDUCTIVE")
    {
        t.cyan
    } else if up == "FORK" {
        Color::srgb_u8(255, 157, 103)
    } else if up.contains("TRIGGER") {
        t.amber
    } else {
        t.parchment
    }
}

/// Does what the card does on a second tap, for whoever doesn't know about that.
fn add_button(card: &mut ChildSpawnerCommands, t: &Theme, compact: bool) {
    let id = ui::ids::BTN_CRAFT_ADD_RUNE.id();
    card.spawn((
        Node {
            align_self: AlignSelf::FlexEnd,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            column_gap: Val::Px(8.),
            min_width: Val::Px(if compact { 120. } else { 96. }),
            min_height: Val::Px(if compact { 44. } else { 30. }),
            flex_shrink: 0.,
            border: UiRect::all(Val::Px(1.)),
            ..default()
        },
        BackgroundColor(t.brass_bright),
        BorderColor::all(t.brass),
        QaTag(id.clone()),
        Hit::Node(id),
        LAYER_TIP,
    ))
    .with_children(|b| {
        b.spawn((
            Text::new("Add"),
            t.body_font_px(if compact { 15. } else { 14. }),
            TextColor(t.void),
        ));
        if !compact {
            b.spawn((
                Text::new("Enter"),
                t.mono_font(10.),
                TextColor(t.void.with_alpha(0.7)),
            ));
        }
    });
}

fn build_tooltip_contents(
    card: &mut ChildSpawnerCommands,
    t: &Theme,
    tip: &Tooltip,
    compact: bool,
    icon: Option<Handle<Image>>,
) {
    card.spawn((Node {
        width: Val::Percent(100.0),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        column_gap: Val::Px(6.0),
        ..default()
    },))
        .with_children(|row| {
            if let Some(handle) = icon {
                row.spawn((
                    Node {
                        width: Val::Px(24.0),
                        height: Val::Px(24.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    ImageNode::new(handle),
                ));
            }
            row.spawn((
                Text::new(tip.title.clone()),
                t.body_font_px(if compact { 14.0 } else { 17.0 }),
                TextColor(t.brass_bright),
            ));
        });
    if !tip.summary.is_empty() {
        card.spawn((
            TooltipSummary,
            Node {
                width: Val::Percent(100.0),
                flex_shrink: 0.0,
                ..default()
            },
            Text::new(mono_ascii(&tip.summary)),
            t.mono_font(if compact { 11.0 } else { 12.0 }),
            TextColor(t.parchment),
        ));
    }

    // Tier 2: Compact mechanical stat / role / cost / hazard chips.
    if !tip.chips.is_empty() {
        card.spawn((Node {
            width: Val::Percent(100.0),
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            flex_shrink: 0.0,
            column_gap: Val::Px(5.0),
            row_gap: Val::Px(4.0),
            margin: UiRect::top(Val::Px(1.0)),
            ..default()
        },))
            .with_children(|row| {
                for chip in &tip.chips {
                    let sign = crate::damage::SIGNS
                        .into_iter()
                        .find(|s| chip.split_whitespace().any(|word| word == s.name));
                    let col = sign.map_or_else(|| chip_color(t, chip), |s| s.color());
                    row.spawn((
                        Node {
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(4.),
                            padding: UiRect::axes(Val::Px(6.0), Val::Px(2.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            flex_shrink: 0.0,
                            ..default()
                        },
                        BackgroundColor(t.slate_panel),
                        BorderColor::all(col.with_alpha(0.55)),
                    ))
                    .with_children(|pill| {
                        if let Some(s) = sign {
                            t.damage_icon(pill, s, 14.);
                        }
                        pill.spawn((
                            Text::new(mono_ascii(chip)),
                            t.mono_font(if compact { 9.5 } else { 10.5 }),
                            TextColor(col),
                        ));
                    });
                }
            });
    }

    // Keyword glossary 1-liners.
    let expanded: Vec<(&str, &'static str)> = tip
        .keywords
        .iter()
        .filter_map(|k| ui::keywords::lookup(k).map(|d| (k.as_str(), d)))
        .take(if compact { 1 } else { 4 })
        .collect();
    if !expanded.is_empty() {
        card.spawn((
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                flex_shrink: 0.0,
                row_gap: Val::Px(3.0),
                margin: UiRect::top(Val::Px(2.0)),
                padding: UiRect::top(Val::Px(5.0)),
                border: UiRect::top(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(t.ink_border),
        ))
        .with_children(|kw_box| {
            for (k, def) in expanded {
                kw_box.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    Text::new(mono_ascii(&format!("{k}: {def}"))),
                    t.mono_font(if compact { 9.5 } else { 10.5 }),
                    TextColor(t.ash),
                ));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn walking_into_spellcraft_or_selecting_a_spell_requires_a_fresh_hover() {
        let mut state = super::TooltipState::default();
        let dock = Some(bevy::math::Vec2::new(430., 659.));
        let moved = Some(bevy::math::Vec2::new(429., 659.));
        assert!(!state.quiet_pointer(false, dock, false));
        assert!(state.quiet_pointer(true, dock, false));
        assert!(state.quiet_pointer(true, dock, false));
        assert!(!state.quiet_pointer(true, moved, false));
        assert!(state.quiet_pointer(true, moved, true));
        assert!(state.quiet_pointer(true, moved, false));
        assert!(!state.quiet_pointer(true, dock, false));
        assert!(!state.quiet_pointer(false, dock, false));
    }

    use super::*;

    #[test]
    fn the_score_tip_leaves_the_winner_above_the_table_visible() {
        let scores = Rect::new(300., 264., 980., 394.);
        let card = Vec2::new(CARD_MAX_W, 150.);
        for width in [1280., 1600.] {
            let vp = Vec2::new(width, 720.);
            let p = clamp_desktop_pos(&ui::ids::LIST_POST_STATS.id(), scores, card, vp);
            assert!(p.y >= scores.min.y);
            assert!(p.x >= scores.max.x || p.y >= scores.max.y);
            assert!(p.x + card.x <= vp.x - EDGE_MARGIN && p.y + card.y <= vp.y - EDGE_MARGIN);
            // The log's card ends where the log does, so the buttons below stay free.
            let log = Rect::new(300., 402., 980., 519.);
            let p = clamp_desktop_pos(&ui::ids::PANEL_POST_CAST_LOG.id(), log, card, vp);
            assert!(
                p.x >= log.max.x - LOG_MARGIN && p.y + card.y <= log.max.y,
                "{p:?}"
            );
            assert!(p.x + card.x <= vp.x - EDGE_MARGIN);
        }
    }

    #[test]
    fn desktop_tooltip_clamps_inside_viewport_on_all_edges() {
        let vp = Vec2::new(1280.0, 720.0);
        let card = Vec2::new(300.0, 120.0);

        // Top-left corner: flips below anchor and stays >= EDGE_MARGIN.
        let top_left = Rect::from_corners(Vec2::new(4.0, 4.0), Vec2::new(60.0, 32.0));
        let p = clamp_desktop_pos(&ui::ids::BTN_HUD_UTILITY.id(), top_left, card, vp);
        assert!(p.x >= EDGE_MARGIN && p.x + card.x <= vp.x - EDGE_MARGIN);
        assert!(p.y >= top_left.max.y);
        assert!(p.y + card.y <= vp.y - EDGE_MARGIN);

        // Bottom-right corner: stays above anchor and clamped left of right edge.
        let bot_right = Rect::from_corners(Vec2::new(1220.0, 680.0), Vec2::new(1276.0, 716.0));
        let p = clamp_desktop_pos(&ui::ids::BTN_HUD_UTILITY.id(), bot_right, card, vp);
        assert!(p.x >= EDGE_MARGIN && p.x + card.x <= vp.x - EDGE_MARGIN);
        assert!(p.y >= EDGE_MARGIN && p.y + card.y <= bot_right.min.y);
    }

    #[test]
    fn mobile_strip_avoids_pressed_half_and_respects_safe_area() {
        let vp = Vec2::new(844.0, 390.0);
        let card = Vec2::new(400.0, 80.0);
        let safe = SafeAreaInsets {
            top: 10.0,
            right: 34.0,
            bottom: 20.0,
            left: 34.0,
        };
        let low_target = Rect::from_corners(Vec2::new(100.0, 310.0), Vec2::new(180.0, 360.0));
        let p = clamp_mobile_strip_pos(low_target, card, vp, safe);
        assert_eq!(p.y, safe.top + EDGE_MARGIN);
        assert!(p.x >= safe.left + EDGE_MARGIN);
        assert!(p.x + card.x <= vp.x - safe.right - EDGE_MARGIN);

        let high_target = Rect::from_corners(Vec2::new(100.0, 20.0), Vec2::new(180.0, 60.0));
        let p = clamp_mobile_strip_pos(high_target, card, vp, safe);
        assert!(p.y + card.y <= vp.y - safe.bottom - EDGE_MARGIN);
        assert!(p.y > 200.0);
    }

    /// A phone page with one node at `rect`, after its first frame.
    fn touch_app(rect: Rect, id: &QaId) -> (App, Entity) {
        use bevy::input::InputSystems;

        use super::super::input::{self, HitList};
        use super::super::view::Hit;

        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin);
        app.init_resource::<Time>()
            .init_resource::<Time<Real>>()
            .init_resource::<UiScale>()
            .init_resource::<HitList>()
            .init_resource::<TooltipTargets>()
            .init_resource::<TooltipState>()
            .init_resource::<crate::pointer::Pointer>()
            .init_resource::<crate::input::InputGate>();

        let mut fonts = Assets::<Font>::default();
        let mut images = Assets::<Image>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        app.insert_resource(theme);

        let mut win = Window::default();
        win.resolution.set(844.0, 390.0);
        let win_entity = app.world_mut().spawn((win, PrimaryWindow)).id();

        app.world_mut()
            .resource_mut::<HitList>()
            .0
            .push((rect, 1, Hit::Node(id.clone())));
        app.world_mut()
            .resource_mut::<TooltipTargets>()
            .0
            .push((rect, 1, id.clone()));

        app.add_systems(Startup, setup)
            .add_systems(PreUpdate, input::pointer_and_keys.after(InputSystems))
            .add_systems(Update, update);

        // Startup frame.
        app.update();
        (app, win_entity)
    }

    /// Hold a rune until it explains itself, then carry it to the rail: it is added there.
    #[test]
    fn a_rune_dragged_after_a_long_press_lands_on_the_rail() {
        use std::time::Duration;

        use bevy::input::touch::{TouchInput, TouchPhase};

        use super::super::input::HitList;
        use super::super::view::Hit;

        let card = ui::ids::CARD_CRAFT_RUNE.named("bouncy").unwrap();
        let slot = ui::ids::SLOT_CRAFT_RUNE.at(1).unwrap();
        for held in [0, 14] {
            core::with(|c| {
                *c = core::Core::with_mode(crate::play::Mode::Stub);
                c.shell.set_layout(LayoutMode::CompactTouch);
                c.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
                assert_eq!(c.shell.snapshot_arc().nodes[&slot].label, "(empty)");
            });
            let from = Rect::from_corners(Vec2::new(500.0, 200.0), Vec2::new(620.0, 250.0));
            let to = Rect::from_corners(Vec2::new(100.0, 100.0), Vec2::new(180.0, 150.0));
            let (mut app, window) = touch_app(from, &card);
            let target = (to, 1, Hit::Node(slot.clone()));
            app.world_mut().resource_mut::<HitList>().0.push(target);
            let mut finger = |phase, position: Vec2, frames| {
                app.world_mut().write_message(TouchInput {
                    phase,
                    position,
                    window,
                    force: None,
                    id: 1,
                });
                for _ in 0..frames {
                    let step = Duration::from_millis(50);
                    app.world_mut().resource_mut::<Time>().advance_by(step);
                    app.update();
                }
            };
            finger(TouchPhase::Started, from.center(), 1 + held);
            finger(TouchPhase::Moved, from.center().lerp(to.center(), 0.5), 1);
            finger(TouchPhase::Moved, to.center(), 1);
            finger(TouchPhase::Ended, to.center(), 1);
            let label = core::with(|c| c.shell.snapshot_arc().nodes[&slot].label.clone());
            assert_ne!(label, "(empty)", "held for {} ms", held * 50);
        }
        core::with(|c| *c = core::Core::new());
    }

    /// Two quick taps on Element add it and open the list of elements: nothing may cover that list.
    #[test]
    fn the_explanation_of_a_tap_closes_when_the_tap_opens_a_list() {
        use bevy::input::touch::{TouchInput, TouchPhase};

        let card = ui::ids::CARD_CRAFT_RUNE.named("element").unwrap();
        core::with(|c| {
            *c = core::Core::new();
            c.shell.set_layout(LayoutMode::CompactTouch);
            c.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
            c.act(ui::UiAction::Click(ui::ids::BTN_CRAFT_ADD_BOOK.id()));
            let node = &c.shell.snapshot_arc().nodes[&card];
            assert!(node.enabled && node.tooltip.is_some());
        });
        let rect = Rect::from_corners(Vec2::new(500.0, 200.0), Vec2::new(620.0, 250.0));
        let (mut app, window) = touch_app(rect, &card);
        let mut tap = |id| {
            for phase in [TouchPhase::Started, TouchPhase::Ended] {
                app.world_mut().write_message(TouchInput {
                    phase,
                    position: rect.center(),
                    window,
                    force: None,
                    id,
                });
            }
            app.update();
            app.update();
            let open = core::with(|c| c.open_select.is_some());
            let explained = app
                .world()
                .resource::<TooltipState>()
                .mobile_active
                .is_some();
            (open, explained)
        };
        assert_eq!(tap(1), (false, true), "one tap explains");
        assert_eq!(tap(2), (true, false), "the second opens the list");
        core::with(|c| *c = core::Core::new());
    }

    /// The cast log's explanation went after four seconds, even under a resting finger.
    #[test]
    fn an_explanation_stays_under_the_finger_and_then_long_enough_to_read() {
        use std::time::Duration;

        use bevy::input::touch::{TouchInput, TouchPhase};

        let id = ui::ids::PANEL_POST_CAST_LOG.id();
        let rect = Rect::from_corners(Vec2::new(200.0, 230.0), Vec2::new(600.0, 310.0));
        core::with(|c| {
            *c = core::Core::with_mode(crate::play::Mode::Real);
            crate::play::tests::quick_duel(c, 0);
            c.shell.set_layout(LayoutMode::CompactTouch);
            let facts = ui::PostMatchFacts {
                outcome: Some(sim::Outcome::Draw),
                rows: vec![],
                highlight: None,
                cast_log: vec![],
                has_replay: false,
                gave_up: false,
                why: None,
            };
            let over = ui::UiAction::MatchOver(Box::new(facts));
            c.shell.model.update(over);
        });
        let (mut app, window) = touch_app(rect, &id);
        // Seconds pass in frames of 50 ms. Is there still an explanation?
        let mut after = |phase: Option<TouchPhase>, seconds: u32| {
            if let Some(phase) = phase {
                app.world_mut().write_message(TouchInput {
                    phase,
                    position: rect.center(),
                    window,
                    force: None,
                    id: 1,
                });
            }
            for _ in 0..seconds * 20 {
                let step = Duration::from_millis(50);
                app.world_mut().resource_mut::<Time>().advance_by(step);
                app.update();
            }
            let state = app.world().resource::<TooltipState>();
            state.mobile_active.is_some()
        };
        assert!(after(Some(TouchPhase::Started), 20), "the finger rests");
        assert!(after(Some(TouchPhase::Ended), 9), "time to read");
        assert!(!after(None, 4), "it goes by itself");
        core::with(|c| *c = core::Core::new());

        let tip = |chars| Tooltip {
            title: String::new(),
            summary: "x".repeat(chars),
            chips: vec![],
            keywords: vec![],
        };
        assert_eq!(reading_ms(&tip(20)), MOBILE_DISMISS_MS);
        assert_eq!(reading_ms(&tip(900)), MOBILE_LONGEST_MS);
    }

    /// Slow thumbs count: only a press as long as a phone's own long press explains a button.
    #[test]
    fn a_slow_press_on_a_phone_still_presses_the_button() {
        use std::time::Duration;

        use bevy::input::touch::{TouchInput, TouchPhase};

        let id = ui::ids::TAB_CRAFT_SPELL.at(2).unwrap();
        let rect = Rect::from_corners(Vec2::new(200.0, 260.0), Vec2::new(320.0, 320.0));
        // Frames of 50 ms after the one in which the finger lands.
        // Explained by the first frame that finds it still down after 500 ms.
        for (frames, presses) in [(1, true), (7, true), (10, true), (11, false), (14, false)] {
            core::with(|c| {
                *c = core::Core::with_mode(crate::play::Mode::Stub);
                c.shell.set_layout(LayoutMode::CompactTouch);
                c.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
                let tab = &c.shell.snapshot_arc().nodes[&id];
                assert!(tab.enabled && !tab.selected && tab.tooltip.is_some());
            });
            let (mut app, window) = touch_app(rect, &id);
            let mut finger = |phase| {
                app.world_mut().write_message(TouchInput {
                    phase,
                    position: rect.center(),
                    window,
                    force: None,
                    id: 1,
                });
                let steps = if phase == TouchPhase::Started {
                    frames + 1
                } else {
                    1
                };
                for _ in 0..steps {
                    let step = Duration::from_millis(50);
                    app.world_mut().resource_mut::<Time>().advance_by(step);
                    app.update();
                }
            };
            finger(TouchPhase::Started);
            finger(TouchPhase::Ended);
            let explained = app
                .world()
                .resource::<TooltipState>()
                .mobile_active
                .is_some();
            let pressed = core::with(|c| c.shell.snapshot_arc().nodes[&id].selected);
            assert_eq!(
                (pressed, explained),
                (presses, !presses),
                "{} ms",
                frames * 50
            );
        }
        core::with(|c| *c = core::Core::new());
    }

    /// Frames measured on a slow phone page: the finger lifted after 485 ms, during a long frame, and the
    /// release arrived only with the frame after the next. A press shorter than 500 ms presses.
    #[test]
    fn a_release_that_arrives_late_on_a_slow_phone_still_presses_the_button() {
        use std::time::Duration;

        use bevy::input::touch::{TouchInput, TouchPhase};

        let id = ui::ids::TAB_CRAFT_SPELL.at(2).unwrap();
        let rect = Rect::from_corners(Vec2::new(200.0, 260.0), Vec2::new(320.0, 320.0));
        let measured = [75, 88, 90, 89, 71, 71, 94].as_slice();
        // Somebody who means it: over a second, at ten frames a second.
        let long = [100; 12].as_slice();
        for (frames, presses) in [(measured, true), (long, false)] {
            core::with(|c| {
                *c = core::Core::with_mode(crate::play::Mode::Stub);
                c.shell.set_layout(LayoutMode::CompactTouch);
                c.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
            });
            let (mut app, window) = touch_app(rect, &id);
            let mut finger = |phase, frames: &[u64]| {
                app.world_mut().write_message(TouchInput {
                    phase,
                    position: rect.center(),
                    window,
                    force: None,
                    id: 1,
                });
                for &ms in frames {
                    let step = Duration::from_millis(ms);
                    app.world_mut().resource_mut::<Time>().advance_by(step);
                    app.update();
                }
            };
            finger(TouchPhase::Started, frames);
            finger(TouchPhase::Ended, &[76]);
            let pressed = core::with(|c| c.shell.snapshot_arc().nodes[&id].selected);
            assert_eq!(pressed, presses, "{frames:?}");
        }
        core::with(|c| *c = core::Core::new());
    }

    #[test]
    fn mobile_long_press_does_not_prime_a_pair_and_only_two_quick_taps_add_a_rune() {
        use std::time::Duration;

        use bevy::input::touch::{TouchInput, TouchPhase};

        // Reset shared UI core to CompactTouch on Spellcraft, where `card.craft.rune.bouncy` is
        // enabled, carries a tooltip, and inserts before Spark Bolt on a double tap.
        let target_id = ui::ids::CARD_CRAFT_RUNE.named("bouncy").unwrap();
        let next_slot_id = ui::ids::SLOT_CRAFT_RUNE.at(1).unwrap();
        core::with(|c| {
            *c = core::Core::with_mode(crate::play::Mode::Stub);
            c.shell.set_layout(LayoutMode::CompactTouch);
            c.act(ui::UiAction::Click(ui::ids::STATION_HUB_CRAFTING.id()));
            let snap = c.shell.snapshot_arc();
            assert!(
                snap.nodes
                    .get(&target_id)
                    .is_some_and(|n| n.enabled && n.tooltip.is_some()),
                "expected enabled tooltipped card.craft.rune.bouncy"
            );
            assert_eq!(
                snap.nodes.get(&next_slot_id).map(|n| n.label.as_str()),
                Some("(empty)")
            );
        });

        let rect = Rect::from_corners(Vec2::new(200.0, 260.0), Vec2::new(320.0, 320.0));
        let tap_pos = rect.center();
        let (mut app, win_entity) = touch_app(rect, &target_id);

        // 1) Long-press (>= 500 ms) opens the mobile inspect strip and suppresses release click.
        app.world_mut().write_message(TouchInput {
            phase: TouchPhase::Started,
            position: tap_pos,
            window: win_entity,
            force: None,
            id: 1,
        });
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(16));
        app.update();
        assert!(
            !app.world()
                .resource::<TooltipState>()
                .is_touch_suppressed(1)
        );

        for _ in 0..8 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(80));
            app.update();
        }
        {
            let st = app.world().resource::<TooltipState>();
            assert!(
                st.mobile_active.is_some(),
                "long-press >= 500 ms must open mobile inspect strip"
            );
            assert!(
                st.is_touch_suppressed(1),
                "triggered long-press finger must be marked suppressed"
            );
        }
        // Verify P2 opaque background (alpha == 1.0, no linear-space bleed-through).
        let bg_alpha = app
            .world_mut()
            .query_filtered::<&BackgroundColor, With<TooltipRoot>>()
            .single(app.world())
            .expect("TooltipRoot exists")
            .0
            .alpha();
        assert_eq!(bg_alpha, 1.0, "tooltip background must be fully opaque");

        // Release finger 1: must NOT emit UiAction::Click (slot 2 stays empty).
        app.world_mut().write_message(TouchInput {
            phase: TouchPhase::Ended,
            position: tap_pos,
            window: win_entity,
            force: None,
            id: 1,
        });
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(16));
        app.update();

        assert!(
            !app.world()
                .resource::<TooltipState>()
                .is_touch_suppressed(1),
            "suppression entry must clear after finger release"
        );
        assert!(
            app.world()
                .resource::<TooltipState>()
                .mobile_active
                .is_some(),
            "inspect strip stays visible after releasing the long-press finger"
        );
        core::with(|c| {
            let snap = c.shell.snapshot_arc();
            assert_eq!(
                snap.nodes.get(&next_slot_id).map(|n| n.label.as_str()),
                Some("(empty)"),
                "long-press release must NOT click card.craft.rune.bouncy"
            );
        });

        // A quick tap may arrive entirely in one animation frame.
        // The down event dismisses the old strip and the release opens
        // a new one. Even a previous long press cannot prime a pair.
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            app.world_mut().write_message(TouchInput {
                phase,
                position: tap_pos,
                window: win_entity,
                force: None,
                id: 4,
            });
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(16));
        app.update();
        core::with(|c| {
            assert_eq!(c.shell.snapshot_arc().nodes[&next_slot_id].label, "(empty)");
            assert!(
                c.active_tooltip
                    .as_deref()
                    .is_some_and(|tip| tip.starts_with("card.craft.rune.bouncy:")),
                "a same-frame tap must leave the inspect strip open"
            );
        });

        // The tap deadline uses the real clock, independent of virtual frame time.
        app.world_mut()
            .resource_mut::<Time<Real>>()
            .advance_by(Duration::from_millis(451));
        app.update();
        app.world_mut().write_message(TouchInput {
            phase: TouchPhase::Started,
            position: tap_pos,
            window: win_entity,
            force: None,
            id: 2,
        });
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        app.update();

        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        app.update();

        app.world_mut().write_message(TouchInput {
            phase: TouchPhase::Ended,
            position: tap_pos,
            window: win_entity,
            force: None,
            id: 2,
        });
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(16));
        app.update();

        core::with(|c| {
            assert_eq!(c.shell.snapshot_arc().nodes[&next_slot_id].label, "(empty)");
        });
        assert!(
            app.world()
                .resource::<TooltipState>()
                .mobile_active
                .is_some()
        );
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            app.world_mut().write_message(TouchInput {
                phase,
                position: tap_pos,
                window: win_entity,
                force: None,
                id: 3,
            });
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
        }
        core::with(|c| {
            let snap = c.shell.snapshot_arc();
            assert_eq!(
                snap.nodes.get(&next_slot_id).map(|n| n.label.as_str()),
                Some("Spark Bolt"),
                "only a pair of short taps should add a rune"
            );
            assert_eq!(
                snap.nodes[&ui::ids::SLOT_CRAFT_RUNE.at(0).unwrap()].label,
                "Bouncy"
            );
            // Restore clean default core state for any other tests in the process.
            *c = core::Core::new();
        });
    }

    fn rendered_tooltip_texts(world: &mut World) -> Vec<String> {
        let root = world
            .query_filtered::<Entity, With<TooltipRoot>>()
            .single(world)
            .expect("TooltipRoot exists");
        let mut out = Vec::new();
        let mut stack = vec![root];
        while let Some(e) = stack.pop() {
            if let Some(t) = world.get::<Text>(e) {
                out.push(t.0.clone());
            }
            if let Some(children) = world.get::<Children>(e) {
                stack.extend(children.iter());
            }
        }
        out
    }

    #[test]
    fn mobile_inspect_follows_live_cooldown_swift_and_stain_and_closes_when_gone() {
        use std::time::Duration;

        use bevy::input::touch::{TouchInput, TouchPhase};
        use sim::tables::StatusKind;

        let setup_match = |cd: u8, swift_used: bool, stain: Option<(StatusKind, u8)>| {
            core::with(|c| {
                *c = core::Core::with_mode(crate::play::Mode::Real);
                crate::play::tests::quick_duel(c, 0);
                c.shell.set_layout(LayoutMode::CompactTouch);
                let mut f = c.shell.model.hud_facts().clone();
                f.spell_cooldowns[0] = cd;
                f.swift_used = swift_used;
                f.artificers[0].stain = stain;
                c.act(UiAction::HudFacts(Box::new(f)));
            });
        };

        let update_hud = |cd: u8, swift_used: bool, stain: Option<(StatusKind, u8)>| {
            core::with(|c| {
                let mut f = c.shell.model.hud_facts().clone();
                f.spell_cooldowns[0] = cd;
                f.swift_used = swift_used;
                f.artificers[0].stain = stain;
                c.act(UiAction::HudFacts(Box::new(f)));
            });
        };

        let hold_open = |app: &mut App, window: Entity, pos: Vec2, finger: u64| {
            app.world_mut().write_message(TouchInput {
                phase: TouchPhase::Started,
                position: pos,
                window,
                force: None,
                id: finger,
            });
            for _ in 0..12 {
                app.world_mut()
                    .resource_mut::<Time>()
                    .advance_by(Duration::from_millis(50));
                app.update();
            }
        };

        // 1) Spell cooldown updates live while finger rests: Cooldown -> Ready.
        let spell_id = ui::ids::BTN_HUD_SPELL.at(0).unwrap();
        let spell_rect = Rect::from_corners(Vec2::new(160.0, 320.0), Vec2::new(220.0, 380.0));
        setup_match(3, false, None);
        let (mut app, win) = touch_app(spell_rect, &spell_id);
        hold_open(&mut app, win, spell_rect.center(), 1);
        let t0 = rendered_tooltip_texts(app.world_mut());
        assert!(
            t0.iter().any(|s| s.contains("Cooldown: 3 turns")),
            "initial cooldown chip missing: {t0:?}"
        );
        update_hud(0, false, None);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        app.update();
        let t1 = rendered_tooltip_texts(app.world_mut());
        assert!(
            t1.iter().any(|s| s == "Ready") && !t1.iter().any(|s| s.contains("Cooldown: 3")),
            "held spell strip must update live to Ready: {t1:?}"
        );

        // 2) Swift utility updates live while finger rests: Ready -> Used this turn.
        let swift_id = ui::ids::BTN_HUD_UTILITY.id();
        let swift_rect = Rect::from_corners(Vec2::new(660.0, 320.0), Vec2::new(720.0, 380.0));
        setup_match(0, false, None);
        let (mut app, win) = touch_app(swift_rect, &swift_id);
        hold_open(&mut app, win, swift_rect.center(), 2);
        let s0 = rendered_tooltip_texts(app.world_mut());
        assert!(s0.iter().any(|s| s == "Ready"), "{s0:?}");
        update_hud(0, true, None);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        app.update();
        let s1 = rendered_tooltip_texts(app.world_mut());
        assert!(
            s1.iter().any(|s| s == "Used this turn"),
            "held swift strip must update live to Used this turn: {s1:?}"
        );

        // 3) Player stain updates live (Wet -> Burning) and closes immediately when gone.
        let stain_id = ui::ids::HUD_ARTIFICER_STAIN.at(0).unwrap();
        let stain_rect = Rect::from_corners(Vec2::new(90.0, 12.0), Vec2::new(124.0, 32.0));
        setup_match(0, false, Some((StatusKind::Wet, 80)));
        let (mut app, win) = touch_app(stain_rect, &stain_id);
        hold_open(&mut app, win, stain_rect.center(), 3);
        let p0 = rendered_tooltip_texts(app.world_mut());
        assert!(
            p0.iter().any(|s| s == "Wet") && p0.iter().any(|s| s == "Gauge: 80%"),
            "{p0:?}"
        );
        update_hud(0, false, Some((StatusKind::Burning, 45)));
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        app.update();
        let p1 = rendered_tooltip_texts(app.world_mut());
        assert!(
            p1.iter().any(|s| s == "Burning") && p1.iter().any(|s| s == "Gauge: 45%"),
            "held stain strip must update live to Burning 45%: {p1:?}"
        );

        // Stain expires while finger still rests: strip closes cleanly.
        update_hud(0, false, None);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        app.update();
        assert!(
            app.world()
                .resource::<TooltipState>()
                .mobile_active
                .is_none(),
            "strip must close when inspected node disappears"
        );
        let vis = *app
            .world_mut()
            .query_filtered::<&Visibility, With<TooltipRoot>>()
            .single(app.world())
            .unwrap();
        assert_eq!(vis, Visibility::Hidden);
        assert!(rendered_tooltip_texts(app.world_mut()).is_empty());
        assert!(core::with(|c| c.active_tooltip.is_none()));

        core::with(|c| *c = core::Core::new());
    }
}
