//! Bevy UI layout and rendering helpers for the Replay Viewer (`screen.replay`) and Cast Log
//! panels (`panel.post.cast_log`, `panel.replay.cast_log`) (`Replay-2`).

use bevy::prelude::*;
use ui::{QaId, UiNode};

use super::layout::{Backdrop, Flow, Region, Rule, ScreenLayout};
use super::view::{BuildCtx, ScrollClip};

const fn r(name: &'static str, rect: [f32; 4], flow: Flow, panel: bool) -> Region {
    Region {
        name,
        rect,
        flow,
        panel,
        center: false,
    }
}

const fn rc(name: &'static str, rect: [f32; 4], flow: Flow, panel: bool) -> Region {
    Region {
        name,
        rect,
        flow,
        panel,
        center: true,
    }
}

const fn p(pattern: &'static str, region: &'static str) -> Rule {
    Rule {
        pattern,
        region,
        group: false,
    }
}

/// Desktop layout for `screen.replay`: translucent top status bar, non-modal right-side Cast Log
/// overlay, and bottom transport + timeline scrubber dock over the live deterministic arena.
pub const REPLAY_DESKTOP: ScreenLayout = ScreenLayout {
    regions: &[
        r("top", [1.5, 1.5, 97.0, -1.0], Flow::Row, true),
        r("log", [68.5, 11.0, 30.0, 68.0], Flow::Column, true),
        rc("transport", [8.0, 81.5, 84.0, -1.0], Flow::Wrap, true),
    ],
    rules: &[
        p("readout.replay.status", "top"),
        p("btn.replay.moment", "top"),
        p("btn.replay.toggle_log", "top"),
        p("btn.replay.builds", "top"),
        p("btn.replay.export", "top"),
        p("btn.replay.exit", "top"),
        p("btn.replay.log_filter", "log"),
        p("panel.replay.cast_log", "log"),
        p("slider.replay.timeline", "transport"),
        p("btn.replay.restart", "transport"),
        p("btn.replay.prev_turn", "transport"),
        p("btn.replay.play_pause", "transport"),
        p("btn.replay.next_turn", "transport"),
        p("btn.replay.speed", "transport"),
    ],
    header: None,
    backdrop: Backdrop::Clear,
};

/// Mobile landscape (`CompactTouch`, 844×390 & 800×360) layout for `screen.replay`.
pub const REPLAY_COMPACT: ScreenLayout = ScreenLayout {
    regions: &[
        r("top", [1.0, 1.5, 98.0, -1.0], Flow::Row, true),
        r("log", [64.0, 16.0, 35.0, 52.0], Flow::Column, true),
        r("transport", [1.0, 70.0, 98.0, -1.0], Flow::Wrap, true),
    ],
    rules: REPLAY_DESKTOP.rules,
    header: None,
    backdrop: Backdrop::Clear,
};

/// Beside its six buttons a narrow phone's bar has no room for words. There they stand in a row above them.
pub fn is_narrow(ctx: &BuildCtx) -> bool {
    ctx.layout == ui::LayoutMode::CompactTouch && ctx.usable_viewport().x < 600.0
}

/// Makes room for that row, after [`configure_compact_region`].
pub fn configure_narrow_region(region: &str, rnode: &mut Node) {
    match region {
        "top" => {
            rnode.flex_wrap = FlexWrap::Wrap;
            rnode.row_gap = Val::Px(1.0);
        }
        // The controls at the bottom take two rows there.
        "log" => {
            rnode.top = Val::Px(80.0);
            rnode.bottom = Val::Px(114.0);
        }
        _ => {}
    }
}

/// CompactTouch region geometry refinement for `screen.replay` (zero overlap on 844×390 / 800×360,
/// all actionable buttons >= 44 CSS px tall).
pub fn configure_compact_region(region: &str, rnode: &mut Node) -> bool {
    match region {
        "top" => {
            rnode.left = Val::Px(6.0);
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Px(6.0);
            rnode.width = Val::Auto;
            rnode.height = Val::Auto;
            rnode.padding = UiRect::axes(Val::Px(8.0), Val::Px(3.0));
            rnode.column_gap = Val::Px(6.0);
            rnode.align_items = AlignItems::Center;
            rnode.justify_content = JustifyContent::SpaceBetween;
            false
        }
        "log" => {
            rnode.left = Val::Auto;
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Px(58.0);
            rnode.bottom = Val::Px(66.0);
            rnode.width = Val::Px(260.0);
            rnode.height = Val::Auto;
            rnode.padding = UiRect::all(Val::Px(6.0));
            rnode.row_gap = Val::Px(4.0);
            rnode.overflow = Overflow::scroll_y();
            true
        }
        "transport" => {
            rnode.left = Val::Px(6.0);
            rnode.right = Val::Px(6.0);
            rnode.top = Val::Auto;
            rnode.bottom = Val::Px(6.0);
            rnode.width = Val::Auto;
            rnode.height = Val::Auto;
            rnode.padding = UiRect::axes(Val::Px(8.0), Val::Px(4.0));
            rnode.row_gap = Val::Px(4.0);
            rnode.column_gap = Val::Px(6.0);
            rnode.justify_content = JustifyContent::Center;
            rnode.align_items = AlignItems::Center;
            false
        }
        _ => false,
    }
}

/// Desktop region geometry refinement for `screen.replay`.
pub fn configure_desktop_region(region: &str, rnode: &mut Node) -> bool {
    match region {
        "top" => {
            rnode.padding = UiRect::axes(Val::Px(12.0), Val::Px(6.0));
            rnode.justify_content = JustifyContent::SpaceBetween;
            rnode.align_items = AlignItems::Center;
            rnode.column_gap = Val::Px(10.0);
            false
        }
        "log" => {
            rnode.padding = UiRect::all(Val::Px(10.0));
            rnode.row_gap = Val::Px(6.0);
            rnode.overflow = Overflow::scroll_y();
            true
        }
        "transport" => {
            rnode.padding = UiRect::axes(Val::Px(14.0), Val::Px(8.0));
            rnode.row_gap = Val::Px(6.0);
            rnode.column_gap = Val::Px(8.0);
            rnode.justify_content = JustifyContent::Center;
            rnode.align_items = AlignItems::Center;
            false
        }
        _ => false,
    }
}

/// Short display-only labels for Replay & Post-Match buttons in `CompactTouch` so footer and top
/// bars fit cleanly on 844×390 and 800×360 viewports while snapshots keep the full copy.
pub fn compact_button_label(id: &str) -> Option<&'static str> {
    match id {
        "btn.title.replay_import" => Some("Replay"),
        "btn.post.watch_replay" => Some("Replay"),
        "btn.post.export_replay" => Some("Export"),
        "btn.post.main_menu" => Some("Menu"),
        "btn.replay.exit" => Some("Exit"),

        "btn.replay.restart" => Some("0:00"),
        _ => None,
    }
}

/// Beside the title of a phone's cast log.
pub(super) const HOLD_HINT: &str = "Hold for details";

/// Renders a crisp, color-coded Cast Log panel (`panel.post.cast_log` or `panel.replay.cast_log`).
pub fn spawn_cast_log_panel<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let compact = ctx.layout == ui::LayoutMode::CompactTouch;
    let is_post = id.as_str() == "panel.post.cast_log";
    let max_h = if is_post {
        if compact {
            Val::Px(84.0)
        } else {
            Val::Px(150.0)
        }
    } else {
        Val::Percent(100.0)
    };
    let mut e = p.spawn((
        Node {
            width: Val::Percent(100.0),
            max_height: max_h,
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(if compact { 2.0 } else { 4.0 }),
            padding: UiRect::all(Val::Px(if compact { 5.0 } else { 8.0 })),
            border: UiRect::all(Val::Px(1.0)),
            overflow: Overflow::scroll_y(),
            // On desktop use the space left by the scores. Keep the title
            // and a cast visible even when the summary itself has to scroll.
            min_height: if is_post && !compact {
                Val::Px(64.)
            } else {
                Val::Auto
            },
            flex_shrink: if is_post && compact { 0.0 } else { 1.0 },
            ..default()
        },
        BackgroundColor(t.void.with_alpha(0.72)),
        BorderColor::all(t.ink_border),
        ScrollClip("cast.log"),
        ctx.scroll_pos("cast.log"),
    ));
    let header_font = if compact {
        t.body_font_px(11.0)
    } else {
        t.body_font(0.85)
    };
    let px = if compact { 11. } else { 14. };
    let line_font = t.body_font_px(px);
    // The widths inside the panel and its parent, in 11 px body type.
    let width = match (is_post, compact) {
        (true, _) => {
            super::layout::modal_width_for("modal.post_match", ctx.layout, ctx.usable_viewport().x)
                - if compact {
                    36.
                } else {
                    // Its explanation opens over the right end.
                    30. + super::tooltip::LOG_MARGIN
                }
        }
        (false, true) => 260. - 26.,
        (false, false) => ctx.usable_viewport().x * 0.30 - 40.,
    };
    let room = (width - 5.) * 11. / px;
    let replay_rows = if is_post {
        Vec::new()
    } else {
        ctx.replay.visible_casts()
    };
    let mut heading = n.label.lines();
    let title = heading.next().unwrap_or_default();
    let body = n.value.as_deref().unwrap_or("No casts recorded.");
    e.with_children(|col| {
        col.spawn(Node {
            width: Val::Percent(100.0),
            justify_content: JustifyContent::SpaceBetween,
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Text::new(title),
                header_font.clone(),
                TextColor(t.brass_bright),
            ));
            // Nothing else on a phone tells that the log explains what it counts.
            if is_post && compact {
                row.spawn((Text::new(HOLD_HINT), header_font, TextColor(t.ash)));
            }
        });
        for note in heading {
            col.spawn((
                Text::new(note),
                line_font.clone(),
                TextColor(t.ash),
                Node {
                    max_width: Val::Percent(100.0),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
        }
        for (i, line) in body.lines().enumerate() {
            let entry = if is_post {
                ctx.replay.post_cast_log.get(i)
            } else {
                replay_rows.get(i).copied()
            };
            let shown = entry.map_or_else(
                || line.to_owned(),
                |cast| super::view::fit_cast(cast, line, room),
            );
            let color = if line.contains(" KO") {
                t.crimson
            } else if line.contains("ULT") {
                t.amber
            } else if line.contains(" blasts") {
                t.cyan
            } else if line.starts_with("No casts") {
                t.ash
            } else {
                t.parchment
            };
            col.spawn((
                Text::new(shown),
                line_font.clone(),
                TextColor(color),
                Node {
                    max_width: Val::Percent(100.0),
                    flex_shrink: 0.0,
                    ..default()
                },
            ));
        }
    });
    e
}
