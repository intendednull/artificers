//! What somebody who had never seen the game ran into on their first evening.
use super::*;
use bevy::input::ButtonState;
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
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
                    c.act(click(ids::STATION_HUB_PRACTICE));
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

/// The workshop on a desktop, with the real pointer.
fn workshop(size: Vec2) -> App {
    let mut c = core::Core::with_mode(Mode::Real);
    c.manual_clock = true;
    c.layout_override = Some(LayoutMode::Desktop);
    c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
    c.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
    core::with(|slot| *slot = c);
    let mut app = phone(size, default());
    app.init_resource::<super::tooltip::TooltipState>()
        .init_resource::<crate::input::InputGate>()
        .add_systems(
            PreUpdate,
            super::input::pointer_and_keys.after(bevy::input::InputSystems),
        );
    for _ in 0..4 {
        app.update();
    }
    app
}

fn point(app: &mut App, at: Vec2) -> Entity {
    let world = app.world_mut();
    let mut window = world.query_filtered::<(Entity, &mut Window), With<PrimaryWindow>>();
    let (entity, mut window) = window.single_mut(world).unwrap();
    window.set_cursor_position(Some(at));
    app.update();
    entity
}

fn press(app: &mut App, at: Vec2) {
    let window = point(app, at);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state,
            window,
        });
        app.update();
    }
}

/// Seek and Boomerang stand in the last row of the rune library at 1280 by 720. The edge of the library cuts a little
/// off that row, and until now that made it deaf: no press, no explanation.
#[test]
fn a_rune_row_cut_by_the_edge_of_the_library_still_takes_a_double_click() {
    let mut cut = 0;
    for size in DESKTOPS {
        let mut app = workshop(size);
        let world = app.world_mut();
        let library = (world.query::<(&ScrollClip, &ComputedNode, &UiGlobalTransform)>())
            .iter(world)
            .find(|(clip, ..)| clip.0 == "forge.library")
            .map(|(_, node, xf)| rect_of(node, xf))
            .unwrap();
        let rows: Vec<(QaId, Rect)> = (world
            .query::<(&QaTag, &ComputedNode, &UiGlobalTransform)>())
        .iter(world)
        .filter(|(tag, ..)| tag.0.as_str().starts_with("card.craft.rune."))
        .map(|(tag, node, xf)| (tag.0.clone(), rect_of(node, xf).intersect(library)))
        .filter(|(id, seen)| {
            seen.height() >= LEAST_ROW_PX && !core::with(|c| c.bounds.contains_key(id))
        })
        .collect();
        for (id, seen) in rows {
            cut += 1;
            let hits = app.world().resource::<HitList>();
            assert_eq!(
                hits.at(seen.center()).map(|(_, h)| h.clone()),
                Some(Hit::Node(id.clone())),
                "{id:?} at {size}, in sight {seen:?}"
            );
            // Below the edge nothing of it may be left.
            let under = Vec2::new(seen.center().x, library.max.y + 2.);
            assert_ne!(
                hits.at(under).map(|(_, h)| h.clone()),
                Some(Hit::Node(id.clone())),
                "{id:?} at {size}"
            );
        }
        if size.x != 1280. {
            continue;
        }
        let seek = QaId::parse("card.craft.rune.seek").unwrap();
        let world = app.world_mut();
        let at = (world.query::<(&QaTag, &ComputedNode, &UiGlobalTransform)>())
            .iter(world)
            .find(|(tag, ..)| tag.0 == seek)
            .map(|(_, node, xf)| rect_of(node, xf).intersect(library).center())
            .unwrap();
        press(&mut app, at);
        press(&mut app, at);
        let labels: Vec<String> = core::with(|c| {
            (c.shell.snapshot_arc().nodes.iter())
                .filter(|(id, _)| id.as_str().starts_with("slot.craft.rune."))
                .map(|(_, n)| n.label.clone())
                .collect()
        });
        assert!(labels.iter().any(|l| l == "Seek"), "{labels:?}");
    }
    assert!(cut > 0, "no screen cuts a row, so this checked nothing");
}

/// The newcomer's wheel came from a tool that turned it without moving the mouse there. The game scrolls what is under
/// the pointer, and that still stood over the test cavern.
#[test]
fn the_wheel_moves_the_rune_library_under_the_pointer_and_nothing_else() {
    let mut app = workshop(Vec2::new(1280., 720.));
    let scrolled = || core::with(|c| c.scroll_offsets.get("forge.library").copied().unwrap_or(0.));
    for (at, moves) in [
        (Vec2::new(1100., 250.), false),
        (Vec2::new(580., 600.), true),
    ] {
        let window = point(&mut app, at);
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Pixel,
            x: 0.,
            y: -250.,
            window,
            phase: bevy::input::touch::TouchPhase::Moved,
        });
        app.update();
        assert_eq!(scrolled() > 0., moves, "pointer at {at}");
    }
}

/// A tap on the doorway did nothing on a phone, where nobody can walk through it.
#[test]
fn the_doorway_takes_a_tap_and_leaves_the_world_table_alone() {
    use ui::shell::Storage;
    for (w, h, side) in [
        (568., 320., 59.),
        (568., 320., 0.),
        (640., 360., 59.),
        (800., 360., 44.),
        (932., 430., 59.),
        (1280., 720., 0.),
    ] {
        let size = Vec2::new(w, h);
        let desktop = w > 1000.;
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            ..default()
        };
        let mut c = core::Core::with_mode(Mode::Stub);
        c.shell.storage.save(ui::model::keys::DISPLAY_NAME, b"Ada");
        c.layout_override = Some(if desktop {
            LayoutMode::Desktop
        } else {
            LayoutMode::CompactTouch
        });
        c.safe_area = safe;
        c.manual_clock = true;
        core::with(|slot| *slot = c);
        let mut app = phone(size, safe);
        for _ in 0..4 {
            app.update();
        }
        let (door, table) = core::with(|c| {
            let at = |id: ids::FixedId| c.bounds.get(&id.id()).copied();
            (at(ids::STATION_HUB_PRACTICE), at(ids::STATION_HUB_WORLDS))
        });
        let at = format!("{w}x{h} cut {side}");
        let (door, table) = (door.expect("a doorway"), table.expect("a table"));
        assert!(door.w >= 44 && door.h >= 44, "{at}: {door:?}");
        assert!((door.x + door.w) as f32 <= w - side + 1., "{at}: {door:?}");
        assert!(!overlap(door, table), "{at}: {door:?} over {table:?}");
    }
}

/// The yard called everybody Artificer.
#[test]
fn practice_calls_the_player_by_name() {
    use ui::shell::Storage;
    let mut c = core::Core::with_mode(Mode::Real);
    c.shell.storage.save(ui::model::keys::DISPLAY_NAME, b"Pim");
    c.shell.act(UiAction::Loaded {
        key: ui::model::keys::DISPLAY_NAME.into(),
        bytes: Some(b"Pim".to_vec()),
    });
    c.act(UiAction::Click(ids::STATION_HUB_PRACTICE.id()));
    c.tick(32);
    let names: Vec<String> = (c.shell.model.hud_facts().artificers.iter())
        .map(|a| a.name.clone())
        .collect();
    assert!(names.contains(&"Pim".to_owned()), "{names:?}");
    assert!(!names.contains(&"Artificer".to_owned()), "{names:?}");
}
