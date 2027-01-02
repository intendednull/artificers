//! What somebody who had never seen the game ran into on their first evening.
use super::*;
use bevy::text::TextLayoutInfo;

const DESKTOPS: [Vec2; 3] = [
    Vec2::new(1024., 600.),
    Vec2::new(1280., 720.),
    Vec2::new(1920., 1080.),
];

/// The line with the keys in Pause > Controls never wrapped. It was wider than its window and stretched every button
/// below it out of the window, too.
#[test]
fn every_pause_and_settings_page_stays_inside_its_window() {
    let phones = [
        (568., 320., 0.),
        (640., 360., 59.),
        (667., 375., 44.),
        (800., 360., 44.),
        (844., 390., 59.),
        (932., 430., 59.),
    ]
    .map(|(w, h, side)| (Vec2::new(w, h), side, LayoutMode::CompactTouch));
    let screens = (phones.into_iter()).chain(DESKTOPS.map(|s| (s, 0., LayoutMode::Desktop)));
    let click = |id: ids::FixedId| UiAction::Click(id.id());
    let controls = vec![click(ids::BTN_HUD_PAUSE), click(ids::BTN_PAUSE_CONTROLS)];
    let tab = |tab| {
        vec![
            click(ids::BTN_HUD_PAUSE),
            click(ids::BTN_PAUSE_SETTINGS),
            click(tab),
        ]
    };
    let pages = [
        ("pause", vec![click(ids::BTN_HUD_PAUSE)]),
        ("controls", controls),
        ("audio", tab(ids::TAB_SETTINGS_AUDIO)),
        ("video", tab(ids::TAB_SETTINGS_VIDEO)),
        ("a11y", tab(ids::TAB_SETTINGS_A11Y)),
        ("keys", tab(ids::TAB_SETTINGS_CONTROLS)),
        ("profile", tab(ids::TAB_SETTINGS_PROFILE)),
    ];
    let mut faults = Vec::new();
    for (size, side, layout) in screens {
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            bottom: if side > 0. { 21. } else { 0. },
            ..default()
        };
        for practice in [false, true] {
            for (page, steps) in &pages {
                let at = format!("{page} at {size} cut {side} practice {practice}");
                let mut c = core::Core::with_mode(Mode::Real);
                c.manual_clock = true;
                if practice {
                    c.act(click(ids::STATION_HUB_SIMULATOR));
                    c.act(click(ids::BTN_TITLE_SANDBOX));
                    c.tick(16);
                } else {
                    crate::play::tests::quick_duel(&mut c, 0);
                }
                c.layout_override = Some(layout);
                c.safe_area = safe;
                core::with(|slot| *slot = c);
                let mut app = phone(size, safe);
                app.update();
                for step in steps {
                    core::with(|c| c.act(step.clone()));
                }
                for _ in 0..4 {
                    app.update();
                }
                let open = core::with(|c| c.shell.snapshot().open_modals);
                let window = open
                    .last()
                    .unwrap_or_else(|| panic!("{at}: nothing is open"));
                let world = app.world_mut();
                let (frame, panel) = (world
                    .query::<(Entity, &QaTag, &ComputedNode, &UiGlobalTransform)>())
                .iter(world)
                .find(|(_, tag, ..)| tag.0 == *window)
                .map(|(e, _, node, xf)| (rect_of(node, xf), e))
                .unwrap_or_else(|| panic!("{at}: {window:?} is not drawn"));
                if frame.min.x < side
                    || frame.max.x > size.x - side
                    || frame.min.y < 0.
                    || frame.max.y > size.y
                {
                    faults.push(format!("{at}: the window {frame:?} leaves the screen"));
                }
                let mut parts = world.query::<(
                    Entity,
                    &ComputedNode,
                    &UiGlobalTransform,
                    Option<&QaTag>,
                    Option<(&Text, &TextLayoutInfo)>,
                )>();
                let parents = world.query::<&ChildOf>();
                let mut seen = 0;
                for (e, node, xf, tag, text) in parts.iter(world) {
                    let inside = parents
                        .query_manual(world)
                        .iter_ancestors(e)
                        .any(|a| a == panel);
                    if !inside || node.size.x <= 0. {
                        continue;
                    }
                    let mut r = rect_of(node, xf);
                    let what = match (tag, text) {
                        (Some(tag), _) => tag.0.to_string(),
                        (None, Some((text, info))) => {
                            r.max.x = r.max.x.max(r.min.x + info.size.x);
                            text.0.clone()
                        }
                        _ => continue,
                    };
                    seen += 1;
                    let below = layout == LayoutMode::Desktop && r.max.y > frame.max.y;
                    if r.min.x < frame.min.x || r.max.x > frame.max.x || below {
                        faults.push(format!("{at}: {what:?} {r:?} leaves {frame:?}"));
                    }
                }
                assert!(seen > 3, "{at}: only {seen} parts");
            }
        }
    }
    let first = faults[..faults.len().min(12)].join("\n");
    assert!(
        faults.is_empty(),
        "{} faults, first:\n{first}",
        faults.len()
    );
}
