//! Lays the real view out without a window or a GPU and checks where the nodes land. A browser
//! walk sees the few states it happens to meet. This sees every one we name.
use super::*;
use crate::play::Mode;
use bevy::camera::RenderTargetInfo;
use std::collections::BTreeSet;
use ui::{HudLive, LayoutMode, TransportState, ids};

/// The layout systems of [`UiViewPlugin`] on the shared core, for a phone of `size`.
fn phone(size: Vec2, safe: SafeAreaInsets) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::asset::AssetPlugin::default(),
        bevy::transform::TransformPlugin,
        bevy::input::InputPlugin,
        bevy::window::WindowPlugin {
            primary_window: Some(Window {
                resolution: (size.x as u32, size.y as u32).into(),
                ..default()
            }),
            ..default()
        },
        bevy::image::ImagePlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::camera::visibility::VisibilityPlugin,
        bevy::text::TextPlugin,
        bevy::ui::UiPlugin,
    ))
    .init_asset::<TextureAtlasLayout>()
    .init_resource::<HitList>()
    .init_resource::<ScrollList>()
    .init_resource::<tooltip::TooltipTargets>()
    .init_resource::<CanvasImages>()
    .init_resource::<crate::anvil::AnvilTextures>()
    .init_resource::<Synced>()
    .insert_resource(safe)
    .init_resource::<crate::pointer::Pointer>()
    .add_systems(Startup, (setup, joystick::setup).chain())
    .add_systems(Update, (scale_to_window, sync, joystick::update).chain())
    .add_systems(PostUpdate, measure.after(UiSystems::PostLayout))
    .add_systems(Last, digits::draw);
    let mut fonts = app.world_mut().resource_mut::<Assets<Font>>();
    let fonts = crate::fonts::Fonts::add(&mut fonts);
    app.insert_resource(fonts);
    app.update();
    // The renderer usually reads this from the window.
    let mut cameras = app.world_mut().query::<&mut Camera>();
    for mut camera in cameras.iter_mut(app.world_mut()) {
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: size.as_uvec2(),
            scale_factor: 1.,
        });
    }
    app
}

fn overlap(a: ui::Rect, b: ui::Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[test]
fn a_party_lobby_keeps_feedback_and_add_bot_inside_the_phone() {
    let mut core = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut core, 0);
    core.manual_clock = true;
    core.layout_override = Some(LayoutMode::CompactTouch);
    let mut lobby = core.shell.model.room().unwrap().lobby.clone();
    lobby.started = false;
    lobby.room = proto::RoomCode("ABC234".into());
    lobby.seats[1].kind = proto::SeatKind::Human;
    lobby.seats[1].owner = Some(proto::ConnId(2));
    let state = proto::PartyState {
        code: proto::PartyCode("23456789ABCDE".into()),
        leader: proto::MemberId(1),
        members: (1..=3)
            .map(|i| proto::PartyMember {
                id: proto::MemberId(i),
                name: format!("Friend {i}"),
                online: true,
                presence: proto::Presence::InLab,
            })
            .collect(),
        open: true,
        members_can_launch: true,
        lab: None,
        practice: None,
        game: Some(lobby.room.clone()),
        watchable: false,
    };
    core::with(|c| *c = core);
    let safe = SafeAreaInsets {
        top: 0.,
        right: 44.,
        bottom: 16.,
        left: 44.,
    };
    for size in [Vec2::new(667., 375.), Vec2::new(844., 390.)] {
        for (seat, syncing) in [(1, true), (1, false), (0, true), (0, false)] {
            let seat = sim::SeatId(seat);
            lobby.seats[1].level_ack = if syncing {
                proto::LevelAck::Pending
            } else {
                proto::LevelAck::Ok
            };
            core::with(|c| {
                let m = &mut c.shell.model;
                m.update(UiAction::RoomJoined {
                    lobby: Box::new(lobby.clone()),
                    seat: Some(seat),
                });
                m.update(UiAction::Party(ui::PartyUiEvent::Welcome {
                    member_id: proto::MemberId(if seat == lobby.admin { 1 } else { 2 }),
                    state: Box::new(state.clone()),
                }));
                m.update(UiAction::Transport(TransportState::Relay { rtt_ms: 268 }));
            });
            let mut app = phone(size, safe);
            for _ in 0..3 {
                app.update();
            }
            let bounds = core::with(|c| c.bounds.clone());
            let sync_id = ids::BADGE_LOBBY_MAP_SYNCING.id();
            assert_eq!(bounds.contains_key(&sync_id), syncing);
            if syncing {
                let notice = bounds[&sync_id];
                assert!(notice.y >= 56 && notice.x + notice.w <= size.x as i32 - 44);
            }
            let mut row = vec![
                ids::BADGE_LOBBY_ROOM_CODE,
                ids::BTN_LOBBY_COPY_LINK,
                ids::BADGE_LOBBY_TRANSPORT,
                ids::BTN_PARTY_OPEN,
                ids::BTN_FEEDBACK_OPEN,
            ];
            if seat == lobby.admin {
                row.push(ids::BTN_LOBBY_ADD_BOT);
            }
            for (i, id) in row.iter().enumerate() {
                let b = bounds[&id.id()];
                assert!(
                    b.x >= 44 && b.x + b.w <= size.x as i32 - 44,
                    "{size} {id:?} {b:?}"
                );
                assert!(b.y >= 0 && b.y + b.h <= 56, "{size} {id:?} {b:?}");
                if id.0.starts_with("btn.") {
                    assert!(b.w >= 44 && b.h >= 44, "{size} {id:?} {b:?}");
                }
                for prev in &row[..i] {
                    assert!(
                        !overlap(b, bounds[&prev.id()]),
                        "{size} {id:?} over {prev:?}"
                    );
                }
            }
        }
    }
}

/// The old centered label lost both the price and half the range at 667.
#[test]
fn phone_cast_line_keeps_whole_facts_beside_power() {
    use bevy::ecs::system::RunSystemOnce;
    let mut core = core::Core::with_mode(Mode::Real);
    core.layout_override = Some(LayoutMode::CompactTouch);
    core.manual_clock = true;
    core::with(|c| *c = core);
    let mut app = phone(Vec2::new(844., 390.), SafeAreaInsets::default());
    let stats = "7 pts · Hit 12 · Lightning 10/s · Every 3rd turn/1.8s · Reach 147px";
    // The bars sit between the touch controls (124 and 98 px).
    for width in [667. - 88., 667., 844.] {
        let plate = app
            .world_mut()
            .run_system_once(move |mut commands: Commands, theme: Res<Theme>| {
                let mut plate = Entity::PLACEHOLDER;
                commands
                    .spawn(Node {
                        width: Val::Px(width - 124. - 98.),
                        column_gap: Val::Px(3.),
                        justify_content: JustifyContent::Center,
                        ..default()
                    })
                    .with_children(|bars| {
                        bars.spawn(Node {
                            width: Val::Px(86.),
                            flex_shrink: 0.,
                            ..default()
                        });
                        plate = bars
                            .spawn(view::spell_plate(true))
                            .with_children(|row| {
                                view::phone_cast_line(row, &theme, stats);
                                row.spawn((Text::new("Lightning Line"), theme.body_font_px(11.)));
                            })
                            .id();
                    });
                plate
            })
            .unwrap();
        for _ in 0..3 {
            app.update();
        }
        let world = app.world();
        let bounds = |id| {
            rect_of(
                world.get::<ComputedNode>(id).unwrap(),
                world.get::<UiGlobalTransform>(id).unwrap(),
            )
        };
        let row = world.get::<Children>(plate).unwrap()[0];
        let clip = bounds(row);
        let mut visible = Vec::new();
        for child in world.get::<Children>(row).unwrap().iter() {
            let fact = bounds(child);
            if fact.min.y >= clip.max.y {
                continue;
            }
            let label = world.get::<Text>(child).unwrap().as_str();
            assert!(
                clip.contains(fact.min) && clip.contains(fact.max),
                "{width} {label} {fact:?} outside {clip:?}"
            );
            visible.push(label);
        }
        assert!(
            visible.starts_with(&["7 pts", "· Hit 12", "· Lightning 10/s"]),
            "{width}: {visible:?}"
        );
        assert_eq!(
            visible.contains(&"· Reach 147px"),
            width >= 667.,
            "{width}: {visible:?}"
        );
    }
}

fn watching_phones(check: impl Fn(&App, &BTreeMap<QaId, ui::Rect>)) {
    let mut core = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut core, 0);
    core.manual_clock = true;
    core.layout_override = Some(LayoutMode::CompactTouch);
    let model = &mut core.shell.model;
    let mut lobby = Box::new(model.room().unwrap().lobby.clone());
    lobby.seats[0].name = "W".repeat(16);
    let mut facts = Box::new(model.hud_facts().clone());
    facts.phase = Some(sim::TurnPhase::Retreat);
    facts.active_seat = Some(sim::SeatId(0));
    facts.ticks_left = Some(144);
    model.update(UiAction::RoomJoined { lobby, seat: None });
    model.update(UiAction::HudFacts(facts));
    model.update(UiAction::Watchers(vec!["Moonstone".into()]));
    model.update(UiAction::Transport(TransportState::Relay { rtt_ms: 68 }));
    assert!(model.watching());
    core::with(|c| *c = core);
    for size in [Vec2::new(667., 375.), Vec2::new(844., 390.)] {
        core::with(|c| c.shell.model.update(UiAction::CameraFree(true)));
        let safe = SafeAreaInsets {
            left: 44.,
            right: 44.,
            bottom: 16.,
            top: 0.,
        };
        let mut app = phone(size, safe);
        for _ in 0..3 {
            app.update();
        }
        core::with(|c| {
            assert_eq!(c.shell.model.layout(), LayoutMode::CompactTouch);
            assert!(c.bounds.contains_key(&ids::BTN_HUD_LEAVE.id()));
            check(&app, &c.bounds);
        });
        let before = core::with(|c| {
            let follow = ids::BTN_HUD_FOLLOW.id();
            c.shell.model.update(UiAction::Click(follow));
            c.bounds.clone()
        });
        for _ in 0..3 {
            app.update();
        }
        core::with(|c| {
            assert!(!c.bounds.contains_key(&ids::BTN_HUD_FOLLOW.id()));
            for id in [ids::BTN_HUD_LEAVE.id(), ids::BTN_HUD_WATCHERS.id()] {
                assert_eq!(before[&id], c.bounds[&id], "{id:?} moved at {size}");
            }
        });
    }
}

#[test]
fn watching_on_a_phone_draws_no_play_controls() {
    watching_phones(|app, bounds| {
        let root = app.world().resource::<joystick::JoystickOverlay>().root;
        assert_eq!(
            app.world().get::<Visibility>(root),
            Some(&Visibility::Hidden)
        );
        for id in bounds.keys().map(QaId::as_str) {
            if id.starts_with("btn.") || id.starts_with("hold.") {
                assert!(
                    matches!(
                        id,
                        "btn.feedback.open"
                            | "btn.hud.watchers"
                            | "btn.hud.leave"
                            | "btn.hud.follow"
                    ),
                    "unexpected control {id}"
                );
            }
        }
        assert!(!bounds.contains_key(&ids::HUD_DOCK_SPELLS.id()));
    });
}

#[test]
fn watching_on_a_phone_keeps_the_readout_and_controls_apart() {
    watching_phones(|_, bounds| {
        let controls = [
            ids::HUD_BANNER_TURN,
            ids::HUD_BAR_RETREAT,
            ids::HUD_ROUND_COUNTER,
            ids::BTN_FEEDBACK_OPEN,
            ids::HUD_NET_TRANSPORT,
            ids::BTN_HUD_WATCHERS,
            ids::BTN_HUD_LEAVE,
            ids::BTN_HUD_FOLLOW,
        ];
        for (i, id) in controls.iter().enumerate() {
            let a = bounds[&id.id()];
            assert!(a.w > 0 && a.h > 0);
            if id.0.starts_with("btn.hud.") {
                let world = bounds[&ids::CANVAS_HUD_WORLD.id()];
                assert!(a.w >= 44 && a.h >= 44);
                assert!(a.y >= world.y + world.h - 52);
                assert!(a.x >= world.x + 100 && a.x + a.w <= world.x + world.w - 100);
            }
            for other in &controls[..i] {
                let b = bounds[&other.id()];
                assert!(!overlap(a, b), "{id:?} {a:?} covers {other:?} {b:?}");
            }
        }
    });
}

/// At 800 × 360 the "Relay … stutters" line lay over the Live Trial clock.
#[test]
fn a_phones_network_readout_never_covers_the_rest_of_a_live_trial_hud() {
    let mut core = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut core, 0);
    core.manual_clock = true;
    core.layout_override = Some(LayoutMode::CompactTouch);
    let playing = core.shell.model.hud_facts().clone();
    core::with(|c| *c = core);

    let relay = |rtt_ms| TransportState::Relay { rtt_ms };
    let p2p = |rtt_ms| TransportState::P2p { rtt_ms };
    let nets = [
        (relay(24), None, 0),
        (relay(52), Some(85), 0),
        (relay(999), Some(999), 10),
        (relay(65_534), Some(u16::MAX), u8::MAX),
        (relay(u16::MAX), None, 0),
        (p2p(38), Some(60), 3),
        (p2p(65_534), Some(u16::MAX), u8::MAX),
        (p2p(u16::MAX), None, 0),
        (TransportState::Reconnecting, None, 0),
    ];
    // Playing with a long clock, choosing where to drop in, about to be dropped in, and Sudden Death.
    let trials = [
        (Some(36_000), None, false, false),
        (Some(3_000), Some(400), false, false),
        (Some(3_000), Some(400), false, true),
        (None, None, true, false),
    ];
    let cutout = SafeAreaInsets {
        top: 0.,
        right: 44.,
        bottom: 21.,
        left: 44.,
    };
    let mut faults = Vec::new();
    let mut shown = std::collections::BTreeSet::new();
    for size in [Vec2::new(800., 360.), Vec2::new(844., 390.)] {
        for safe in [SafeAreaInsets::default(), cutout] {
            core::with(|c| {
                c.safe_area = safe;
                c.synced = false;
            });
            let mut app = phone(size, safe);
            for (net, input_delay_ms, stutters_10s) in nets {
                for (sudden_death_in, down_ticks, sudden_death, dropping_in) in trials {
                    let mut facts = playing.clone();
                    facts.phase = Some(sim::TurnPhase::Sandbox);
                    facts.live = Some(HudLive {
                        lives: 3,
                        sudden_death_in,
                        down_ticks,
                        dropping_in,
                        sudden_death,
                        input_delay_ms,
                        stutters_10s,
                        ..Default::default()
                    });
                    core::with(|c| {
                        c.shell.model.update(UiAction::HudFacts(Box::new(facts)));
                        c.shell.model.update(UiAction::Transport(net));
                    });
                    // One update builds or refreshes the text and the next draws its size.
                    for _ in 0..3 {
                        app.update();
                    }
                    let (snap, bounds) = core::with(|c| (c.shell.snapshot_arc(), c.bounds.clone()));
                    assert_eq!(snap.layout, LayoutMode::CompactTouch);
                    let at = |id: ids::FixedId| {
                        *(bounds.get(&id.id()))
                            .unwrap_or_else(|| panic!("{} is not on screen", id.id().as_str()))
                    };
                    let readout = at(ids::HUD_NET_TRANSPORT);
                    let clock = at(ids::HUD_TIMER_TURN);
                    assert!(clock.w > 0 && clock.h > 0 && readout.w > 10 && readout.h > 5);
                    let text = snap.nodes[&ids::HUD_NET_TRANSPORT.id()].value.clone();
                    let what = format!(
                        "{size} safe {} {text:?} {readout:?}",
                        if safe.right > 0. { "cutout" } else { "none" }
                    );
                    shown.insert(text);
                    let (right, bottom) = (size.x - safe.right, size.y - safe.bottom);
                    if (readout.x as f32) < safe.left
                        || (readout.x + readout.w) as f32 > right
                        || (readout.y + readout.h) as f32 > bottom
                    {
                        faults.push(format!("{what} leaves the safe area"));
                    }
                    for (id, other) in &bounds {
                        let whole = id.as_str().starts_with("screen.")
                            || *id == ids::CANVAS_HUD_WORLD.id()
                            || *id == ids::HUD_NET_TRANSPORT.id();
                        if !whole && overlap(readout, *other) {
                            faults.push(format!("{what} covers {} {other:?}", id.as_str()));
                        }
                    }
                }
            }
        }
    }
    assert!(
        faults.is_empty(),
        "{} faults, first:\n{}",
        faults.len(),
        faults[..faults.len().min(12)].join("\n")
    );
    assert_eq!(
        shown.len(),
        nets.len(),
        "every state of the readout: {shown:?}"
    );
}

/// On phones the plate took two lines and covered the upper middle of the arena.
#[test]
fn a_phones_sudden_death_plate_is_one_line_above_the_middle() {
    let mut core = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut core, 0);
    core.manual_clock = true;
    core.layout_override = Some(LayoutMode::CompactTouch);
    let playing = core.shell.model.hud_facts().clone();
    core::with(|c| *c = core);
    let cutout = SafeAreaInsets {
        left: 44.,
        right: 44.,
        ..default()
    };
    for size in [
        Vec2::new(640., 360.),
        Vec2::new(667., 375.),
        Vec2::new(800., 360.),
        Vec2::new(844., 390.),
    ] {
        for safe in [SafeAreaInsets::default(), cutout] {
            core::with(|c| {
                c.safe_area = safe;
                c.synced = false;
            });
            let mut app = phone(size, safe);
            for text in [
                "SUDDEN DEATH — LAVA TIDE RISING!",
                "SUDDEN DEATH!",
                crate::play::FINAL_TIDE_ALERT,
            ] {
                let mut facts = playing.clone();
                facts.phase = Some(sim::TurnPhase::Sandbox);
                facts.live = Some(HudLive {
                    lives: 3,
                    sudden_death: true,
                    ..Default::default()
                });
                facts.callout = Some(text.into());
                core::with(|c| c.shell.model.update(UiAction::HudFacts(Box::new(facts))));
                for _ in 0..3 {
                    app.update();
                }
                let plate = core::with(|c| c.bounds[&ids::HUD_TOAST_CALLOUT.id()]);
                let what = format!("{text} at {size}, safe {}: {plate:?}", safe.left);
                assert!(plate.w > 60 && plate.h > 10, "{what}");
                assert!(plate.h <= 40, "more than one line: {what}");
                assert!((plate.y + plate.h) as f32 <= size.y * 0.3, "{what}");
                let (left, right) = (safe.left + 160., size.x - safe.right - 160.);
                assert!(
                    plate.x as f32 >= left && (plate.x + plate.w) as f32 <= right,
                    "{what}"
                );
            }
        }
    }
}

/// At 667 × 375 the arrow to the last runes of a long spell lay under the library.
#[test]
fn a_phone_shows_every_rune_of_every_ready_made_spell_beside_free_arrows() {
    let notch = SafeAreaInsets {
        left: 44.,
        right: 44.,
        ..default()
    };
    check_rail(&[
        (Vec2::new(667., 375.), SafeAreaInsets::default(), 5),
        (Vec2::new(844., 390.), SafeAreaInsets::default(), 6),
        (Vec2::new(800., 360.), notch, 5),
        (Vec2::new(640., 360.), SafeAreaInsets::default(), 4),
    ]);
}

#[test]
fn rail_review_narrow_cutouts_and_exact_limits() {
    let safe = SafeAreaInsets {
        left: 44.,
        right: 44.,
        ..default()
    };
    check_rail(&[
        (Vec2::new(667., 375.), safe, 4),
        (Vec2::new(660., 360.), default(), 5),
        (Vec2::new(752., 360.), default(), 6),
        (Vec2::new(568., 320.), default(), 4),
    ]);
}

#[test]
fn rail_review_two_groups_beside_arrows() {
    check_rail(&[(Vec2::new(384., 320.), default(), 2)]);
}

#[test]
fn rail_review_minimum_width() {
    check_rail(&[(Vec2::new(320., 240.), default(), 1)]);
}

fn check_rail(cases: &[(Vec2, SafeAreaInsets, usize)]) {
    let (prev, next) = (ids::BTN_CRAFT_RAIL_PREV.id(), ids::BTN_CRAFT_RAIL_NEXT.id());
    for &(size, safe, fits) in cases {
        let mut core = core::Core::with_mode(Mode::Real);
        core.manual_clock = true;
        core.layout_override = Some(LayoutMode::CompactTouch);
        core.safe_area = safe;
        core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        let presets = core.shell.model.catalog().presets.clone();
        core::with(|c| *c = core);
        let mut app = phone(size, safe);
        let click = |app: &mut App, id: &QaId| {
            core::with(|c| c.act(UiAction::Click(id.clone())));
            for _ in 0..3 {
                app.update();
            }
        };
        let (mut spells, mut paged) = (0, 0);
        for preset in &presets {
            // By its name, however the books are numbered.
            let tab = core::with(|c| {
                let nodes = &c.shell.snapshot_arc().nodes;
                let mut books = nodes
                    .iter()
                    .filter(|(id, _)| id.as_str().starts_with("tab.craft."));
                books
                    .find(|(_, n)| n.label.ends_with(&preset.name))
                    .unwrap()
                    .0
                    .clone()
            });
            click(&mut app, &tab);
            for spell in 0..7 {
                click(&mut app, &ids::TAB_CRAFT_SPELL.at(spell).unwrap());
                spells += 1;
                let mut seen = BTreeSet::new();
                loop {
                    let more = core::with(|c| {
                        let snap = c.shell.snapshot_arc();
                        let at = format!("{size}: {} {spell}", preset.name);
                        let slots: Vec<_> = snap
                            .nodes
                            .keys()
                            .filter(|id| id.as_str().starts_with("slot.craft.rune."))
                            .collect();
                        let arrows = snap.nodes.contains_key(&next);
                        let row = slots
                            .iter()
                            .copied()
                            .chain([&prev, &next].into_iter().filter(|_| arrows));
                        for id in row {
                            let a = *c
                                .bounds
                                .get(id)
                                .unwrap_or_else(|| panic!("{at}: {id} has no bounds"));
                            assert!(a.w >= 44 && a.h >= 44, "{at}: {id} is {a:?}");
                            for (other, b) in &c.bounds {
                                let inner = other.as_str().starts_with("screen.");
                                assert!(
                                    other == id || inner || !overlap(a, *b),
                                    "{at}: {id} {a:?} and {other} {b:?}"
                                );
                            }
                        }
                        assert!(!arrows || slots.len() == fits, "{at}: {}", slots.len());
                        seen.extend(slots.into_iter().cloned());
                        snap.nodes.get(&next).is_some_and(|n| n.enabled)
                    });
                    if !more {
                        break;
                    }
                    paged += 1;
                    click(&mut app, &next);
                }
                // The open end comes last, so the last rune has been in view.
                let runes = core::with(|c| c.shell.model.rail_len());
                assert!(
                    (0..runes).all(|i| seen.contains(&ids::SLOT_CRAFT_RUNE.at(i as u16).unwrap())),
                    "{size}: {} {spell}: {} of {runes}",
                    preset.name,
                    seen.len()
                );
            }
        }
        assert_eq!(spells, 35);
        assert!(paged > 3, "{size}: no spell was long enough");
    }
}

/// Every ready-made spell on the real match screen. What a narrow phone leaves out is only what
/// comes last: never the price or the damage.
#[test]
fn a_phones_cast_line_keeps_price_and_damage_of_every_ready_made_spell() {
    let cut = |side| SafeAreaInsets {
        left: side,
        right: side,
        bottom: side / 2.,
        ..default()
    };
    let presets = crate::play::real_catalog().presets.clone();
    let mut left_out = std::collections::BTreeMap::<String, u32>::new();
    let mut seen = 0;
    for preset in &presets {
        let mut core = core::Core::with_mode(Mode::Real);
        for id in ["station.hub.simulator", "btn.title.quick_duel"] {
            core.act(UiAction::Click(QaId::parse(id).unwrap()));
        }
        core.tick(16);
        let seat = QaId::parse("select.lobby.spellbook.0").unwrap();
        let books = core.shell.model.options(&seat);
        let (option, _) = books
            .iter()
            .find(|(o, _)| o.contains(&preset.name))
            .unwrap_or_else(|| panic!("{books:?}"))
            .clone();
        core.act(UiAction::Select { id: seat, option });
        for id in ["btn.lobby.toggle_ready", "btn.lobby.start_match"] {
            core.act(UiAction::Click(QaId::parse(id).unwrap()));
        }
        for _ in 0..4000 {
            if core.shell.model.my_turn() {
                break;
            }
            core.tick(16);
        }
        assert!(core.shell.model.my_turn(), "{}", preset.name);
        assert_eq!(core.shell.model.hud_book_ref().spells, preset.spells);
        core.manual_clock = true;
        core.layout_override = Some(LayoutMode::CompactTouch);
        let turns = core.shell.model.hud_facts().clone();
        core::with(|c| *c = core);
        for (size, safe) in [
            (Vec2::new(667., 375.), cut(0.)),
            (Vec2::new(667., 375.), cut(44.)),
            (Vec2::new(844., 390.), cut(0.)),
        ] {
            core::with(|c| {
                c.safe_area = safe;
                c.synced = false;
            });
            let mut app = phone(size, safe);
            for live in [false, true] {
                for spell in 0..7 {
                    let mut facts = turns.clone();
                    facts.phase = Some(sim::TurnPhase::Action);
                    facts.spell_cooldowns = Default::default();
                    if live {
                        facts.phase = Some(sim::TurnPhase::Sandbox);
                        facts.live = Some(HudLive {
                            lives: 3,
                            sudden_death_in: Some(3_000),
                            ..Default::default()
                        });
                    }
                    core::with(|c| {
                        c.shell.model.update(UiAction::HudFacts(Box::new(facts)));
                        c.shell.model.set_selected_spell(spell);
                    });
                    for _ in 0..3 {
                        app.update();
                    }
                    let at = format!(
                        "{size} cut {} live {live} {} {spell}",
                        safe.left, preset.name
                    );
                    let stats =
                        core::with(|c| c.shell.model.hud_cast_stats()).unwrap_or_else(|| {
                            panic!(
                                "{at}: no figures, {:?}",
                                core::with(|c| c.shell.model.cast_selection())
                            )
                        });
                    let facts: Vec<_> = stats.split(" · ").map(str::to_owned).collect();
                    let world = app.world_mut();
                    let mut texts = world.query::<(Entity, &Text)>();
                    let first: Vec<_> = texts
                        .iter(world)
                        .filter(|(_, x)| x.0 == facts[0])
                        .map(|(e, _)| e)
                        .collect();
                    assert_eq!(first.len(), 1, "{at}: {stats}");
                    let line = world.get::<ChildOf>(first[0]).unwrap().parent();
                    let plate = world.get::<ChildOf>(line).unwrap().parent();
                    let rect = |e| {
                        rect_of(
                            world.get::<ComputedNode>(e).unwrap(),
                            world.get::<UiGlobalTransform>(e).unwrap(),
                        )
                    };
                    let clip = rect(line);
                    let mut shown = 0;
                    for (i, child) in world.get::<Children>(line).unwrap().iter().enumerate() {
                        let r = rect(child);
                        if r.min.y >= clip.max.y {
                            continue;
                        }
                        assert_eq!(i, shown, "{at}: a fact in the middle is missing: {stats}");
                        shown += 1;
                        assert!(
                            clip.contains(r.min) && clip.contains(r.max),
                            "{at}: {r:?} outside {clip:?}"
                        );
                    }
                    let must = facts
                        .iter()
                        .rposition(|f| {
                            f.starts_with("Hit ") || f.starts_with("Blast ") || f.ends_with("/s")
                        })
                        .unwrap();
                    assert!(shown > must, "{at}: only {shown} of {stats}");
                    if shown < facts.len() {
                        *left_out
                            .entry(format!(
                                "{size} cut {}: {}",
                                safe.left,
                                facts[shown..].join(" · ")
                            ))
                            .or_default() += 1;
                    }
                    // Power is the other part of this row.
                    let bars = world.get::<ChildOf>(plate).unwrap().parent();
                    let others: Vec<_> = world
                        .get::<Children>(bars)
                        .unwrap()
                        .iter()
                        .filter(|e| *e != plate)
                        .collect();
                    assert!(!others.is_empty(), "{at}: no Power");
                    for other in others {
                        let both = rect(plate).intersect(rect(other));
                        assert!(
                            both.is_empty() || both.width() < 0.5,
                            "{at}: the line covers Power by {both:?}"
                        );
                        let (r, row) = (rect(other), rect(bars));
                        assert!(
                            r.min.x >= row.min.x - 0.5 && r.max.x <= row.max.x + 0.5,
                            "{at}: Power {r:?} outside {row:?}"
                        );
                    }
                    let p = rect(plate);
                    let plate = ui::Rect {
                        x: p.min.x.ceil() as i32,
                        y: p.min.y.ceil() as i32,
                        w: p.width().floor() as i32,
                        h: p.height().floor() as i32,
                    };
                    core::with(|c| {
                        for (id, b) in &c.bounds {
                            let id = id.as_str();
                            if (id.starts_with("btn.")
                                || id.starts_with("hold.")
                                || id.starts_with("hud.aim"))
                                && overlap(plate, *b)
                            {
                                panic!("{at}: the line {plate:?} covers {id} {b:?}");
                            }
                        }
                    });
                    seen += 1;
                }
            }
        }
    }
    assert_eq!(seen, 35 * 3 * 2);
    println!("LEFT OUT {left_out:#?}");
}

/// Compare the real shaped label with the same label after applying the
/// number sprites. Keep bearings and masks of the surrounding letters.
#[test]
fn small_figures_keep_their_original_layout_and_neighbouring_letters() {
    use bevy::{ecs::system::RunSystemOnce, text::TextLayoutInfo};
    let mut c = core::Core::with_mode(Mode::Real);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    #[derive(Component)]
    struct Original(TextLayoutInfo);
    let sample = "S5 Sand 15 18 58 85 7.8s 120/180 35%";
    app.add_systems(
        PostUpdate,
        (move |mut cmd: Commands,
               theme: Res<Theme>,
               query: Query<(Entity, &Text, &TextLayoutInfo), Changed<TextLayoutInfo>>| {
            for (entity, text, info) in &query {
                // Drawing the figures is a change too. That copy would compare new with new.
                let fresh = info
                    .glyphs
                    .iter()
                    .all(|g| g.atlas_info.texture != theme.figures.id());
                if text.0 == sample && fresh {
                    cmd.entity(entity).insert(Original(info.clone()));
                }
            }
        })
        .after(UiSystems::PostLayout),
    );
    let theme = app.world().resource::<Theme>().clone();
    let mut labels = vec![];
    for px in [10.5, 11., 12., 14., 20., 24.] {
        let id = app
            .world_mut()
            .spawn((
                Text::new(sample),
                theme.body_font_px(px),
                TextLayout::no_wrap(),
            ))
            .id();
        labels.push((id, px));
    }
    for font in [theme.header_font_px(20.), theme.mono_font(12.)] {
        let id = app
            .world_mut()
            .spawn((Text::new(sample), font, TextLayout::no_wrap()))
            .id();
        labels.push((id, 12.));
    }
    for _ in 0..3 {
        app.update();
    }
    for &(id, px) in &labels {
        let info = app.world().get::<TextLayoutInfo>(id).unwrap();
        let original = &app.world().get::<Original>(id).unwrap().0;
        assert_eq!(info.size, original.size);
        assert_eq!(info.glyphs.len(), sample.len());
        for (k, (ch, g)) in sample.bytes().zip(&info.glyphs).enumerate() {
            let changed = px <= 20. && (ch.is_ascii_digit() || matches!(ch, b'/' | b'%') || k == 0);
            if !changed {
                let old = &original.glyphs[k];
                assert_eq!(g.position, old.position);
                assert_eq!(g.atlas_info.texture, old.atlas_info.texture);
                assert_eq!(g.atlas_info.rect, old.atlas_info.rect);
            }
            assert_eq!(
                g.atlas_info.texture == theme.figures.id(),
                changed,
                "at {px} {k} {}",
                ch as char
            );
        }
    }
    let id = labels[1].0;
    let before = app.world().get::<TextLayoutInfo>(id).unwrap().clone();
    app.world_mut().run_system_once(digits::draw).unwrap();
    let after = app.world().get::<TextLayoutInfo>(id).unwrap();
    assert_eq!(before.size, after.size);
    for (a, b) in before.glyphs.iter().zip(&after.glyphs) {
        assert_eq!(a.position, b.position);
        assert_eq!(a.atlas_info.rect, b.atlas_info.rect);
    }
}

#[test]
fn small_figures_leave_a_clear_column_and_stay_inside_the_health_slot() {
    use bevy::text::TextLayoutInfo;
    let mut c = core::Core::with_mode(Mode::Real);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    let t = app.world().resource::<Theme>().clone();
    let mut rows = Vec::new();
    let digits = "1201801518588578S5/35%1234567890";
    for font in [
        t.body_font_px(10.5),
        t.body_font_px(11.),
        t.body_font_px(12.),
        t.body_font_px(14.),
        t.body_font_px(20.),
        t.mono_font(11.),
        t.header_font_px(20.),
    ] {
        let id = app
            .world_mut()
            .spawn((Text::new(digits), font, TextLayout::no_wrap()))
            .id();
        rows.push((id, None));
    }
    for (label, room) in [("120", 20.), ("180", 20.), ("111", 20.), ("85", 18.)] {
        let parent = app
            .world_mut()
            .spawn(Node {
                width: Val::Px(room),
                ..default()
            })
            .id();
        let id = app
            .world_mut()
            .spawn((
                ChildOf(parent),
                Text::new(label),
                TextLayout::no_wrap(),
                t.body_font_px(11.),
                Bind {
                    id: QaId::parse("hud.artificer.0.hp").unwrap(),
                    part: view::Part::Value,
                },
            ))
            .id();
        rows.push((id, Some(room)));
    }
    for _ in 0..3 {
        app.update();
    }
    for (id, room) in rows {
        let info = app.world().get::<TextLayoutInfo>(id).unwrap();
        let text = app.world().get::<Text>(id).unwrap();
        assert_eq!(text.len(), info.glyphs.len());
        let mut right = -1.;
        for (n, glyph) in info.glyphs.iter().enumerate() {
            let w = glyph.atlas_info.rect.width();
            let left = glyph.position.x - w * 0.5;
            assert_eq!(glyph.atlas_info.texture, t.figures.id(), "{text:?} at {n}");
            assert!(left >= right + 1., "{text:?} at {n}: {left} after {right}");
            right = left + w;
            if let Some(px) = room {
                assert!(right <= px, "{text:?} at {n}: {right} exceeds {px}");
                assert_eq!(w, if px >= 20. { 6. } else { 5. });
            }
        }
    }
}

/// Review: figures beside each other, at every size that is redrawn. No two may touch or cover.
#[test]
fn digits_review_neighbouring_figures_never_touch() {
    use bevy::text::TextLayoutInfo;
    let mut c = core::Core::with_mode(Mode::Real);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    let theme = app.world().resource::<Theme>().clone();
    let sheet = digits::atlas();
    let lit = |r: Rect| -> Option<(f32, f32)> {
        let on = |x: u32| {
            (r.min.y as u32..r.max.y as u32)
                .any(|y| sheet.pixel_bytes(UVec3::new(x, y, 0)).unwrap()[3] > 0)
        };
        let xs: Vec<u32> = (r.min.x as u32..r.max.x as u32)
            .filter(|x| on(*x))
            .collect();
        Some((
            *xs.first()? as f32 - r.min.x,
            *xs.last()? as f32 + 1. - r.min.x,
        ))
    };
    let marks = "0123456789/%";
    let pairs: String = marks
        .chars()
        .flat_map(|a| marks.chars().map(move |b| format!("{a}{b} ")))
        .collect();
    let mut labels = vec![];
    for (face, heads) in [("body", false), ("header", true)] {
        for half in 16..=40 {
            let px = half as f32 / 2.;
            let font = if heads {
                theme.header_font_px(px)
            } else {
                theme.body_font_px(px)
            };
            let id = app
                .world_mut()
                .spawn((Text::new(pairs.clone()), font, TextLayout::no_wrap()))
                .id();
            labels.push((id, face, px));
        }
    }
    for _ in 0..3 {
        app.update();
    }
    let text = pairs.as_bytes();
    let mut faults = 0;
    for (id, face, px) in labels {
        let info = app.world().get::<TextLayoutInfo>(id).unwrap();
        let (mut covers, mut touches, mut examples, mut swapped) = (0, 0, vec![], 0);
        for k in (0..info.glyphs.len() - 1).step_by(3) {
            let span = |g: &bevy::text::PositionedGlyph| {
                (g.atlas_info.texture == theme.figures.id()).then(|| {
                    let left = g.position.x - g.atlas_info.rect.width() / 2.;
                    let (a, b) = lit(g.atlas_info.rect).unwrap();
                    (left + a, left + b)
                })
            };
            let (Some(a), Some(b)) = (span(&info.glyphs[k]), span(&info.glyphs[k + 1])) else {
                continue;
            };
            swapped += 1;
            let gap = b.0 - a.1;
            if gap < 0. {
                covers += 1;
            } else if gap < 1. {
                touches += 1;
            }
            if gap < 1. && examples.len() < 8 {
                examples.push(format!("{}{}:{gap}", text[k] as char, text[k + 1] as char));
            }
        }
        faults += covers + touches;
        println!("GAP {face} {px}: {swapped} pairs, {covers} cover, {touches} touch {examples:?}");
    }
    assert_eq!(faults, 0);
}

/// Review: health and the turn timer as they get short. Prints whether each is drawn bold.
#[test]
fn digits_review_short_health_and_time_stay_bold() {
    use bevy::text::TextLayoutInfo;
    let mut core = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut core, 0);
    for _ in 0..4000 {
        if core.shell.model.my_turn() {
            break;
        }
        core.tick(16);
    }
    core.manual_clock = true;
    let playing = core.shell.model.hud_facts().clone();
    core::with(|c| *c = core);
    let mut lost = vec![];
    for (layout, size) in [
        (LayoutMode::CompactTouch, Vec2::new(667., 375.)),
        (LayoutMode::Desktop, Vec2::new(1280., 720.)),
    ] {
        core::with(|c| {
            c.layout_override = Some(layout);
            c.shell.set_layout(layout);
            c.synced = false;
        });
        let mut app = phone(size, SafeAreaInsets::default());
        for (hp, secs) in [
            (120, 45),
            (100, 20),
            (99, 11),
            (45, 10),
            (11, 9),
            (9, 5),
            (1, 1),
        ] {
            let mut facts = playing.clone();
            facts.phase = Some(sim::TurnPhase::Action);
            facts.ticks_left = Some(secs * 60);
            for a in &mut facts.artificers {
                a.hp = hp;
            }
            core::with(|c| {
                c.shell.model.update(UiAction::HudFacts(Box::new(facts)));
            });
            for _ in 0..4 {
                app.update();
            }
            let world = app.world_mut();
            let sheet = world.resource::<Theme>().figures.id();
            let mut q = world.query::<(&Bind, &Text, &TextLayoutInfo, &ChildOf)>();
            let found: Vec<_> = q
                .iter(world)
                .filter(|(b, x, _, _)| {
                    let id = b.id.as_str();
                    (id == "hud.timer.turn" || id.ends_with(".hp"))
                        && x.0.contains(|c: char| c.is_ascii_digit())
                })
                .map(|(b, x, info, p)| {
                    // Check the actual bold range. Condensed masks follow it.
                    let bold = info
                        .glyphs
                        .iter()
                        .filter(|g| g.atlas_info.texture == sheet)
                        .any(|g| digits::bold_ink(g.atlas_info.rect));
                    let room = world.get::<ComputedNode>(p.parent()).unwrap().size.x;
                    let last = info
                        .glyphs
                        .last()
                        .map_or(0., |g| g.position.x + g.atlas_info.rect.width() / 2.);
                    (b.id.to_string(), x.0.clone(), bold, room, last, info.size.x)
                })
                .collect();
            assert!(!found.is_empty());
            for (id, text, bold, room, last, width) in found {
                println!(
                    "BOLD {layout:?} {id} {text:?}: bold {bold}, room {room}, ink ends {last}, text {width}"
                );
                if !bold {
                    lost.push(format!("{layout:?} {id} {text}"));
                }
            }
        }
    }
    assert!(lost.is_empty(), "{lost:?}");
}

/// Review: the figure drawn at a place is the one the font put there, whatever stands around it,
/// in the interface and in the world.
#[test]
#[allow(clippy::type_complexity)] // One query, used once.
fn digits_review_mixed_names_keep_every_figure_in_its_place() {
    use bevy::text::TextLayoutInfo;
    let mut c = core::Core::with_mode(Mode::Real);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    #[derive(Component, Clone)]
    struct Was(TextLayoutInfo);
    #[derive(Component)]
    struct Sample;
    app.add_systems(
        PostUpdate,
        (
            // World text is laid out only for a camera that sees a sprite.
            |mut eyes: Query<(Entity, &mut bevy::camera::visibility::VisibleEntities)>| {
                for (e, mut seen) in &mut eyes {
                    let kind = std::any::TypeId::of::<Sprite>();
                    if seen.get(kind).is_empty() {
                        seen.push(e, kind);
                    }
                }
            },
            bevy::sprite::update_text2d_layout,
            |mut cmd: Commands,
             theme: Res<Theme>, texts: Query<(Entity, &TextLayoutInfo), (With<Sample>, Changed<TextLayoutInfo>)>| {
                for (e, info) in &texts {
                    // Drawing the figures is a change too. That copy would compare new with new.
                    if info.glyphs.iter().all(|g| g.atlas_info.texture != theme.figures.id()) {
                        cmd.entity(e).insert(Was(info.clone()));
                    }
                }
            },
        )
            .chain()
            .after(UiSystems::PostLayout),
    );
    let theme = app.world().resource::<Theme>().clone();
    let samples = [
        "Zoë 15 · 58",
        "Je\u{301}ro\u{302}me85 27%",
        "fi15 ffl8/2 ->3 =>5",
        "محمد 158 S5 27",
        "דנה 85/120 a5",
        "15 שלום 82",
        "漢字5漢8 27",
        "🧙‍♀️7 🇫🇷25 8",
        "a\u{200d}5\u{fe0f}\u{20e3} 8",
        "S5 S58 SS 5S",
        "Ada 12\nBo 58\n\n7 85",
        "٣٤ 34 ５８ 58",
    ];
    let mut labels = vec![];
    for px in [11., 12., 16., 20.] {
        for heading in [false, true] {
            let font = if heading {
                theme.header_font_px(px)
            } else {
                theme.body_font_px(px)
            };
            for world in [false, true] {
                let mut put = |text: &str, narrow: bool| {
                    let mut e = app.world_mut().spawn((font.clone(), Sample));
                    if world {
                        // The only camera here looks at the interface's layer.
                        e.insert((
                            Text2d::new(text),
                            bevy::camera::visibility::RenderLayers::layer(UI_ONLY_LAYER),
                        ));
                        if narrow {
                            e.insert(bevy::text::TextBounds::new_horizontal(px * 4.));
                        }
                    } else {
                        e.insert((
                            Text::new(text),
                            Node {
                                max_width: if narrow { Val::Px(px * 4.) } else { Val::Auto },
                                ..default()
                            },
                        ));
                    }
                    e.id()
                };
                let single: Vec<_> = "0123456789%/"
                    .chars()
                    .map(|c| (c, put(&c.to_string(), false)))
                    .collect();
                for text in samples {
                    for narrow in [false, true] {
                        labels.push((
                            put(text, narrow),
                            text,
                            px,
                            heading,
                            world,
                            narrow,
                            single.clone(),
                        ));
                    }
                }
            }
        }
    }
    for _ in 0..4 {
        app.update();
    }
    let sheet = theme.figures.id();
    let world_ = app.world();
    let read = |e: Entity| {
        (
            &world_.get::<Was>(e).unwrap().0,
            world_.get::<TextLayoutInfo>(e).unwrap(),
        )
    };
    let (mut wrong, mut swapped, mut kept, mut in_world) = (vec![], 0, 0, 0);
    for (e, text, px, heading, world, narrow, single) in labels {
        let at = format!("{text:?} {px} heading {heading} world {world} narrow {narrow}");
        let (was, now) = read(e);
        assert_eq!(
            (was.glyphs.len(), was.size),
            (now.glyphs.len(), now.size),
            "{at}"
        );
        let figure = |g: &bevy::text::PositionedGlyph| {
            single.iter().find_map(|(c, s)| {
                let (was, now) = read(*s);
                let old = &was.glyphs[0].atlas_info;
                (old.rect == g.atlas_info.rect && old.texture == g.atlas_info.texture).then(|| {
                    (
                        *c,
                        now.glyphs[0].atlas_info.rect,
                        now.glyphs[0].atlas_info.texture,
                    )
                })
            })
        };
        let mut count = 0;
        for (k, (old, new)) in was.glyphs.iter().zip(&now.glyphs).enumerate() {
            if new.atlas_info.texture == sheet {
                count += 1;
                match figure(old) {
                    Some((c, rect, _)) if rect.min == new.atlas_info.rect.min => {
                        let off = (old.position - new.position).abs();
                        if off.x > px * 0.5 || off.y > px * 0.5 {
                            wrong.push(format!("{at}: {c} at {k} moved by {off}"));
                        }
                    }
                    // The S before a figure is redrawn too.
                    None if text.contains("S5") => {}
                    other => wrong.push(format!(
                        "{at}: glyph {k} drawn as {:?}, was {other:?}",
                        new.atlas_info.rect
                    )),
                }
            } else {
                kept += 1;
                assert_eq!(
                    (old.position, old.atlas_info.rect),
                    (new.position, new.atlas_info.rect),
                    "{at}"
                );
                if let Some((c, _, texture)) = figure(old)
                    && texture == sheet
                    && !text.contains('\u{20e3}')
                {
                    wrong.push(format!("{at}: {c} at {k} kept its old shape"));
                }
            }
        }
        swapped += count;
        in_world += if world { count } else { 0 };
    }
    println!(
        "MIXED {swapped} figures redrawn, {in_world} of them in the world, {kept} glyphs kept, {} wrong",
        wrong.len()
    );
    for w in wrong.iter().take(25) {
        println!("MIXED {w}");
    }
    assert!(swapped > 500 && in_world > 200);
    assert!(wrong.is_empty());
}

/// Review: health and the turn timer from 1 to 120. A number is all bold or all thin.
#[test]
fn digits_review_no_number_mixes_bold_and_thin() {
    use bevy::text::TextLayoutInfo;
    let mut core = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut core, 0);
    for _ in 0..4000 {
        if core.shell.model.my_turn() {
            break;
        }
        core.tick(16);
    }
    core.manual_clock = true;
    let playing = core.shell.model.hud_facts().clone();
    core::with(|c| *c = core);
    let mut lost = vec![];
    for (layout, size) in [
        (LayoutMode::CompactTouch, Vec2::new(667., 375.)),
        (LayoutMode::Desktop, Vec2::new(1280., 720.)),
    ] {
        core::with(|c| {
            c.layout_override = Some(layout);
            c.shell.set_layout(layout);
            c.synced = false;
        });
        let mut app = phone(size, SafeAreaInsets::default());
        for (hp, secs) in (1..=120).map(|n| (n, n as u32)) {
            let mut facts = playing.clone();
            facts.phase = Some(sim::TurnPhase::Action);
            facts.ticks_left = Some(secs * 60);
            for a in &mut facts.artificers {
                a.hp = hp;
            }
            core::with(|c| {
                c.shell.model.update(UiAction::HudFacts(Box::new(facts)));
            });
            for _ in 0..4 {
                app.update();
            }
            let world = app.world_mut();
            let sheet = world.resource::<Theme>().figures.id();
            let mut q = world.query::<(&Bind, &Text, &TextLayoutInfo, &ChildOf)>();
            let found: Vec<_> = q
                .iter(world)
                .filter(|(b, x, _, _)| {
                    let id = b.id.as_str();
                    (id == "hud.timer.turn" || id.ends_with(".hp"))
                        && x.0.contains(|c: char| c.is_ascii_digit())
                })
                .map(|(b, x, info, p)| {
                    let faces: String =
                        x.0.bytes()
                            .zip(&info.glyphs)
                            .filter(|(c, _)| c.is_ascii_digit())
                            .map(|(_, g)| {
                                if g.atlas_info.texture != sheet {
                                    '?'
                                } else if digits::bold_ink(g.atlas_info.rect) {
                                    'B'
                                } else {
                                    'n'
                                }
                            })
                            .collect();
                    let _ = p;
                    (b.id.to_string(), x.0.clone(), faces)
                })
                .collect();
            assert!(!found.is_empty());
            for (id, text, faces) in found {
                if faces.contains(['n', '?']) {
                    lost.push(format!(
                        "{layout:?} {} {text}={faces}",
                        if id.ends_with("hp") { "hp" } else { "timer" }
                    ));
                }
            }
        }
    }
    lost.dedup();
    println!(
        "MIXED {} numbers not all bold: {:?}",
        lost.len(),
        &lost[..lost.len().min(60)]
    );
    assert!(lost.is_empty());
}

/// Review: figures beside each other, at every size that is redrawn. No two may touch or cover.
#[test]
fn digits_review_neighbours_never_touch_on_a_sharp_screen() {
    use bevy::text::TextLayoutInfo;
    let mut c = core::Core::with_mode(Mode::Real);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    let sharp = 2f32;
    let mut cameras = app.world_mut().query::<&mut Camera>();
    for mut camera in cameras.iter_mut(app.world_mut()) {
        let info = camera.computed.target_info.as_mut().unwrap();
        info.scale_factor = sharp;
        info.physical_size = (Vec2::new(667., 375.) * sharp).as_uvec2();
    }
    let theme = app.world().resource::<Theme>().clone();
    let sheet = digits::atlas();
    let lit = |r: Rect| -> Option<(f32, f32)> {
        let on = |x: u32| {
            (r.min.y as u32..r.max.y as u32)
                .any(|y| sheet.pixel_bytes(UVec3::new(x, y, 0)).unwrap()[3] > 0)
        };
        let xs: Vec<u32> = (r.min.x as u32..r.max.x as u32)
            .filter(|x| on(*x))
            .collect();
        Some((
            *xs.first()? as f32 - r.min.x,
            *xs.last()? as f32 + 1. - r.min.x,
        ))
    };
    let marks = "0123456789/%";
    let pairs: String = marks
        .chars()
        .flat_map(|a| marks.chars().map(move |b| format!("{a}{b} ")))
        .collect();
    let mut labels = vec![];
    for (face, heads) in [("body", false), ("header", true)] {
        for half in 16..=40 {
            let px = half as f32 / 2.;
            let font = if heads {
                theme.header_font_px(px)
            } else {
                theme.body_font_px(px)
            };
            let id = app
                .world_mut()
                .spawn((Text::new(pairs.clone()), font, TextLayout::no_wrap()))
                .id();
            labels.push((id, face, px));
        }
    }
    for _ in 0..3 {
        app.update();
    }
    let text = pairs.as_bytes();
    let mut faults = 0;
    for (id, face, px) in labels {
        let info = app.world().get::<TextLayoutInfo>(id).unwrap();
        let (mut covers, mut touches, mut examples, mut swapped) = (0, 0, vec![], 0);
        for k in (0..info.glyphs.len() - 1).step_by(3) {
            let span = |g: &bevy::text::PositionedGlyph| {
                (g.atlas_info.texture == theme.figures.id()).then(|| {
                    let left = g.position.x - g.atlas_info.rect.width() / 2.;
                    let (a, b) = lit(g.atlas_info.rect).unwrap();
                    (left + a, left + b)
                })
            };
            let (Some(a), Some(b)) = (span(&info.glyphs[k]), span(&info.glyphs[k + 1])) else {
                continue;
            };
            swapped += 1;
            let gap = b.0 - a.1;
            if gap < 0. {
                covers += 1;
            } else if gap < 1. {
                touches += 1;
            }
            if gap < 1. && examples.len() < 8 {
                examples.push(format!("{}{}:{gap}", text[k] as char, text[k + 1] as char));
            }
        }
        faults += covers + touches;
        println!(
            "GAP x{sharp} {face} {px}: {swapped} pairs, {covers} cover, {touches} touch {examples:?}"
        );
    }
    assert_eq!(faults, 0);
}

/// Review: health and the turn timer from 1 to 120. A number is all bold or all thin.
#[test]
fn digits_review_slim_roster_keeps_health_bold_in_its_slot() {
    use bevy::text::TextLayoutInfo;
    let mut core = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut core, 0);
    for _ in 0..4000 {
        if core.shell.model.my_turn() {
            break;
        }
        core.tick(16);
    }
    core.manual_clock = true;
    let playing = core.shell.model.hud_facts().clone();
    core::with(|c| *c = core);
    let mut lost = vec![];
    for (layout, size) in [
        (LayoutMode::CompactTouch, Vec2::new(667., 375.)),
        (LayoutMode::Desktop, Vec2::new(1280., 720.)),
    ] {
        core::with(|c| {
            c.layout_override = Some(layout);
            c.shell.set_layout(layout);
            c.synced = false;
        });
        let mut app = phone(size, SafeAreaInsets::default());
        for (hp, secs) in (1..=120).map(|n| (n, n as u32)) {
            let mut facts = playing.clone();
            facts.phase = Some(sim::TurnPhase::Action);
            facts.ticks_left = Some(secs * 60);
            let one = facts.artificers[1].clone();
            for id in 2..6 {
                facts.artificers.push(ui::HudArtificer {
                    id: sim::ArtificerId(id),
                    team: sim::TeamId(id),
                    seat: Some(sim::SeatId(id)),
                    ..one.clone()
                });
            }
            for a in &mut facts.artificers {
                a.hp = hp;
            }
            core::with(|c| {
                c.shell.model.update(UiAction::HudFacts(Box::new(facts)));
            });
            for _ in 0..4 {
                app.update();
            }
            let world = app.world_mut();
            let sheet = world.resource::<Theme>().figures.id();
            let mut q = world.query::<(&Bind, &Text, &TextLayoutInfo, &ChildOf)>();
            let found: Vec<_> = q
                .iter(world)
                .filter(|(b, x, _, _)| {
                    let id = b.id.as_str();
                    (id == "hud.timer.turn" || id.ends_with(".hp"))
                        && x.0.contains(|c: char| c.is_ascii_digit())
                })
                .map(|(b, x, info, p)| {
                    let faces: String =
                        x.0.bytes()
                            .zip(&info.glyphs)
                            .filter(|(c, _)| c.is_ascii_digit())
                            .map(|(_, g)| {
                                if g.atlas_info.texture != sheet {
                                    '?'
                                } else if digits::bold_ink(g.atlas_info.rect) {
                                    'B'
                                } else {
                                    'n'
                                }
                            })
                            .collect();
                    let room = world.get::<ComputedNode>(p.parent()).unwrap().size.x;
                    let (lo, hi) = info.glyphs.iter().fold((f32::MAX, 0f32), |(lo, hi), g| {
                        (
                            lo.min(g.position.x - g.atlas_info.rect.width() / 2.),
                            hi.max(g.position.x + g.atlas_info.rect.width() / 2.),
                        )
                    });
                    if hp == 120 || hp == 88 || hp == 7 {
                        println!(
                            "MIXED {layout:?} {} {:?} {faces} room {room} ink {lo}..{hi}",
                            b.id, x.0
                        );
                    }
                    assert!(
                        !b.id.as_str().ends_with(".hp") || hi - lo <= room,
                        "{:?} {room} {lo} {hi}",
                        x.0
                    );
                    (b.id.to_string(), x.0.clone(), faces)
                })
                .collect();
            assert!(!found.is_empty());
            for (id, text, faces) in found {
                if faces.contains(['n', '?']) {
                    lost.push(format!(
                        "{layout:?} {} {text}={faces}",
                        if id.ends_with("hp") { "hp" } else { "timer" }
                    ));
                }
            }
        }
    }
    lost.dedup();
    println!(
        "MIXED {} numbers not all bold: {:?}",
        lost.len(),
        &lost[..lost.len().min(60)]
    );
    assert!(lost.is_empty());
}

/// Review: a point, sign or letter beside a figure keeps its clear column, as in the font itself.
#[test]
fn digits_review_decimal_points_and_signs_stay_clear_of_figures() {
    use bevy::text::{PositionedGlyph, TextLayoutInfo};
    let mut c = core::Core::with_mode(Mode::Real);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    #[derive(Component)]
    struct Was(TextLayoutInfo);
    app.add_systems(
        PostUpdate,
        (|mut cmd: Commands,
          theme: Res<Theme>,
          texts: Query<(Entity, &TextLayoutInfo), Changed<TextLayoutInfo>>| {
            for (e, info) in &texts {
                // Drawing the figures is a change too. That copy would compare new with new.
                if info
                    .glyphs
                    .iter()
                    .all(|g| g.atlas_info.texture != theme.figures.id())
                {
                    cmd.entity(e).insert(Was(info.clone()));
                }
            }
        })
        .after(UiSystems::PostLayout),
    );
    let theme = app.world().resource::<Theme>().clone();
    let mut pairs = String::new();
    for d in "0123456789".chars() {
        for o in ".,:+-·()xspRdBtnk".chars() {
            pairs.push_str(&format!("{d}{o} {o}{d} "));
        }
    }
    let chars: Vec<char> = pairs.chars().collect();
    let mut labels = vec![];
    for (face, heads) in [("body", false), ("header", true)] {
        for px in [10., 10.5, 11., 12., 13., 14., 16., 18., 20.] {
            let font = if heads {
                theme.header_font_px(px)
            } else {
                theme.body_font_px(px)
            };
            let id = app
                .world_mut()
                .spawn((Text::new(pairs.clone()), font, TextLayout::no_wrap()))
                .id();
            labels.push((id, face, px));
        }
    }
    let wind = app
        .world_mut()
        .spawn((
            Text::new("0.13 S5"),
            theme.body_font_px(10.5),
            TextLayout::no_wrap(),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    let sheet = digits::atlas();
    let world = app.world();
    let images = world.resource::<Assets<Image>>();
    // Lit pixels of a glyph on the screen, as whole columns and rows.
    let ink = |g: &PositionedGlyph| -> Vec<IVec2> {
        let info = &g.atlas_info;
        let image = if info.texture == theme.figures.id() {
            &sheet
        } else {
            images.get(info.texture).unwrap()
        };
        let corner = (g.position - info.rect.size() / 2.).round().as_ivec2();
        let r = info.rect.as_urect();
        (r.min.y..r.max.y)
            .flat_map(|y| (r.min.x..r.max.x).map(move |x| (x, y)))
            .filter(|(x, y)| image.pixel_bytes(UVec3::new(*x, *y, 0)).unwrap()[3] > 127)
            .map(|(x, y)| corner + IVec2::new((x - r.min.x) as i32, (y - r.min.y) as i32))
            .collect()
    };
    // Whether two glyphs touch, corners included.
    let joined = |a: &[IVec2], b: &[IVec2]| {
        a.iter()
            .any(|p| b.iter().any(|q| (*p - *q).abs().max_element() <= 1))
    };
    // Shaping the whole string rounds differently from the isolated pair.
    let wind = &world.get::<TextLayoutInfo>(wind).unwrap().glyphs;
    for k in 0..3 {
        let a = ink(&wind[k]);
        let b = ink(&wind[k + 1]);
        assert!(
            !a.is_empty() && !b.is_empty() && !joined(&a, &b),
            "0.13 at {k}: {a:?} and {b:?}"
        );
    }
    // A full clear column between numbers is tested separately at
    // multiple densities. Here we guard numeric punctuation in running
    // text. Record diagonal corner contacts with letters for inspection.
    let mut joined_numbers = Vec::new();
    for (id, face, px) in labels {
        let (was, now) = (
            &world.get::<Was>(id).unwrap().0,
            world.get::<TextLayoutInfo>(id).unwrap(),
        );
        assert_eq!(now.glyphs.len(), chars.len());
        let (mut new, mut old) = (vec![], 0);
        for k in (0..chars.len() - 1).step_by(3) {
            let touch = |i: &TextLayoutInfo| joined(&ink(&i.glyphs[k]), &ink(&i.glyphs[k + 1]));
            let before = touch(was);
            old += usize::from(before);
            if touch(now) && !before {
                let pair = format!("{}{}", chars[k], chars[k + 1]);
                if face == "body" && px >= 11. && pair.contains(['.', ',', ':', '-']) {
                    joined_numbers.push(format!("{px} {pair}"));
                }
                new.push(pair);
            }
        }
        println!(
            "MIXED {face} {px}: {} of {} pairs newly touch, {old} did before: {}",
            new.len(),
            chars.len() / 3,
            new.join(" ")
        );
    }
    assert!(joined_numbers.is_empty(), "{joined_numbers:?}");
}

/// Review: points, colons and minus signs in whole numbers, where each starts at another fraction of a pixel.
#[test]
fn digits_review_whole_numbers_keep_their_points() {
    use bevy::text::{PositionedGlyph, TextLayoutInfo};
    let mut c = core::Core::with_mode(Mode::Real);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    #[derive(Component)]
    struct Was(TextLayoutInfo);
    app.add_systems(
        PostUpdate,
        (|mut cmd: Commands,
          theme: Res<Theme>,
          texts: Query<(Entity, &TextLayoutInfo), Changed<TextLayoutInfo>>| {
            for (e, info) in &texts {
                // Drawing the figures is a change too. That copy would compare new with new.
                if info
                    .glyphs
                    .iter()
                    .all(|g| g.atlas_info.texture != theme.figures.id())
                {
                    cmd.entity(e).insert(Was(info.clone()));
                }
            }
        })
        .after(UiSystems::PostLayout),
    );
    let theme = app.world().resource::<Theme>().clone();
    let mut pairs = String::new();
    for n in 0..1000 {
        pairs.push_str(&format!(
            "{}.{:02} {}.{}s -{} {}:{:02} ",
            n / 100,
            n % 100,
            n / 10,
            n % 10,
            n,
            n / 60,
            n % 60
        ));
    }
    let chars: Vec<char> = pairs.chars().collect();
    let mut labels = vec![];
    for (face, heads) in [("body", false), ("header", true)] {
        for px in [10., 10.5, 11., 12., 13., 14., 16., 18., 20.] {
            let font = if heads {
                theme.header_font_px(px)
            } else {
                theme.body_font_px(px)
            };
            let id = app
                .world_mut()
                .spawn((Text::new(pairs.clone()), font, TextLayout::no_wrap()))
                .id();
            labels.push((id, face, px));
        }
    }
    for _ in 0..3 {
        app.update();
    }
    let sheet = digits::atlas();
    let world = app.world();
    let images = world.resource::<Assets<Image>>();
    // Lit pixels of a glyph on the screen, as whole columns and rows.
    let ink = |g: &PositionedGlyph| -> Vec<IVec2> {
        let info = &g.atlas_info;
        let image = if info.texture == theme.figures.id() {
            &sheet
        } else {
            images.get(info.texture).unwrap()
        };
        let corner = (g.position - info.rect.size() / 2.).round().as_ivec2();
        let r = info.rect.as_urect();
        (r.min.y..r.max.y)
            .flat_map(|y| (r.min.x..r.max.x).map(move |x| (x, y)))
            .filter(|(x, y)| image.pixel_bytes(UVec3::new(*x, *y, 0)).unwrap()[3] > 127)
            .map(|(x, y)| corner + IVec2::new((x - r.min.x) as i32, (y - r.min.y) as i32))
            .collect()
    };
    // Whether two glyphs touch, corners included.
    let joined = |a: &[IVec2], b: &[IVec2]| {
        a.iter()
            .any(|p| b.iter().any(|q| (*p - *q).abs().max_element() <= 1))
    };
    // A full clear column between numbers is tested separately at
    // multiple densities. Here we guard numeric punctuation in running
    // text. Record diagonal corner contacts with letters for inspection.
    let mut joined_numbers = Vec::new();
    for (id, face, px) in labels {
        let (was, now) = (
            &world.get::<Was>(id).unwrap().0,
            world.get::<TextLayoutInfo>(id).unwrap(),
        );
        assert_eq!(now.glyphs.len(), chars.len());
        let (mut new, mut old) = (vec![], 0);
        let mut tested = 0;
        for k in 0..chars.len() - 1 {
            let mark = |c: char| ".:-".contains(c);
            let (a, b) = (chars[k], chars[k + 1]);
            if !(mark(a) && b.is_ascii_digit() || a.is_ascii_digit() && mark(b)) {
                continue;
            }
            tested += 1;
            let touch = |i: &TextLayoutInfo| joined(&ink(&i.glyphs[k]), &ink(&i.glyphs[k + 1]));
            let before = touch(was);
            old += usize::from(before);
            if touch(now) && !before {
                new.push(format!("{a}{b}"));
            }
        }
        let count = new.len();
        new.sort();
        new.dedup();
        if face == "body" && px >= 10.5 {
            joined_numbers.extend(new.iter().map(|p| format!("{px} {p}")));
        }
        println!(
            "MIXED {face} {px}: {count} of {tested} newly touch, {old} did before: {}",
            new.join(" ")
        );
    }
    assert!(joined_numbers.is_empty(), "{joined_numbers:?}");
}

/// A mixed reading should cost one texture run just as it did before
/// the figures changed. Compare actual glyph pixels with the fallback,
/// including the short slot for health and the special 1 after a point.
#[test]
fn figures_share_the_letter_texture_without_changing_ink_or_order() {
    use bevy::{ecs::system::RunSystemOnce, text::TextLayoutInfo};
    let mut c = core::Core::with_mode(Mode::Real);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    let theme = app.world().resource::<Theme>().clone();
    let labels = |app: &mut App| {
        let mut ids = vec![];
        for px in [10., 10.5, 11., 12., 14., 16., 20.] {
            for (s, id) in [
                ("Hit 14 · S5 0.13 0123456789 65% 5/8", ""),
                ("120", "hud.artificer.0.hp"),
                ("31s", "hud.timer.turn"),
            ] {
                let parent = app
                    .world_mut()
                    .spawn(Node {
                        width: Val::Px(320.),
                        ..default()
                    })
                    .id();
                let mut e = app.world_mut().spawn((
                    ChildOf(parent),
                    Text::new(s),
                    theme.body_font_px(px),
                    TextLayout::no_wrap(),
                ));
                if !id.is_empty() {
                    e.insert(Bind {
                        id: QaId::parse(id).unwrap(),
                        part: view::Part::Value,
                    });
                }
                ids.push(e.id());
            }
        }
        for _ in 0..3 {
            app.update();
        }
        ids
    };
    let reference = labels(&mut app);
    digits::share_pages(&mut app);
    let shared = labels(&mut app);
    let check = |app: &App| {
        let world = app.world();
        let images = world.resource::<Assets<Image>>();
        for (&ref_id, &test_id) in reference.iter().zip(&shared) {
            let before = world.get::<TextLayoutInfo>(ref_id).unwrap();
            let after = world.get::<TextLayoutInfo>(test_id).unwrap();
            assert!(
                before
                    .glyphs
                    .iter()
                    .any(|g| g.atlas_info.texture == theme.figures.id())
            );
            assert_eq!(before.glyphs.len(), after.glyphs.len());
            let page = after.glyphs[0].atlas_info.texture;
            assert_ne!(page, theme.figures.id());
            for (old, glyph) in before.glyphs.iter().zip(&after.glyphs) {
                assert_eq!(glyph.atlas_info.texture, page);
                assert_eq!(old.position, glyph.position);
                let a = &old.atlas_info;
                let b = &glyph.atlas_info;
                assert_eq!(a.rect.size(), b.rect.size());
                if a.texture != theme.figures.id() {
                    assert_eq!(a.texture, b.texture);
                    assert_eq!(a.rect, b.rect);
                    continue;
                }
                let mut va = a.rect.min.as_uvec2();
                let mut vb = b.rect.min.as_uvec2();
                for _ in 0..a.rect.height() as u32 {
                    for dx in 0..a.rect.width() as u32 {
                        assert_eq!(
                            images
                                .get(a.texture)
                                .unwrap()
                                .pixel_bytes(UVec3::new(va.x + dx, va.y, 0))
                                .unwrap(),
                            images
                                .get(b.texture)
                                .unwrap()
                                .pixel_bytes(UVec3::new(vb.x + dx, vb.y, 0))
                                .unwrap()
                        );
                    }
                    va.y += 1;
                    vb.y += 1;
                }
            }
        }
    };
    check(&app);
    app.world_mut().run_system_once(digits::draw).unwrap();
    check(&app);
}

/// Review: the same in both faces, on sharp screens and in the world. A mixed reading should cost one texture run just as it did before
/// the figures changed. Compare actual glyph pixels with the fallback,
/// including the short slot for health and the special 1 after a point.
#[test]
fn digits_review_shared_pages_in_every_face_density_and_world() {
    use bevy::{ecs::system::RunSystemOnce, text::TextLayoutInfo};
    let mut c = core::Core::with_mode(Mode::Real);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|core| *core = c);
    for sharp in [1f32, 1.5, 2., 3.] {
        for heading in [false, true] {
            for world_text in [false, true] {
                let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
                let mut cameras = app.world_mut().query::<&mut Camera>();
                for mut camera in cameras.iter_mut(app.world_mut()) {
                    let info = camera.computed.target_info.as_mut().unwrap();
                    info.scale_factor = sharp;
                    info.physical_size = (Vec2::new(667., 375.) * sharp).as_uvec2();
                }
                app.add_systems(
                    PostUpdate,
                    (
                        |mut eyes: Query<(
                            Entity,
                            &mut bevy::camera::visibility::VisibleEntities,
                        )>| {
                            for (e, mut seen) in &mut eyes {
                                let kind = std::any::TypeId::of::<Sprite>();
                                if seen.get(kind).is_empty() {
                                    seen.push(e, kind);
                                }
                            }
                        },
                        bevy::sprite::update_text2d_layout,
                    )
                        .chain()
                        .after(UiSystems::PostLayout),
                );
                let theme = app.world().resource::<Theme>().clone();
                let labels = |app: &mut App| {
                    let mut ids = vec![];
                    for px in [10., 10.5, 11., 12., 14., 16., 20.] {
                        for (s, id) in [
                            ("Hit 14 · S5 0.13 0123456789 65% 5/8", ""),
                            ("120", "hud.artificer.0.hp"),
                            ("31s", "hud.timer.turn"),
                        ] {
                            let parent = app
                                .world_mut()
                                .spawn(Node {
                                    width: Val::Px(320.),
                                    ..default()
                                })
                                .id();
                            let font = if heading {
                                theme.header_font_px(px)
                            } else {
                                theme.body_font_px(px)
                            };
                            let mut e = app.world_mut().spawn((font, TextLayout::no_wrap()));
                            if world_text {
                                e.insert((
                                    Text2d::new(s),
                                    bevy::camera::visibility::RenderLayers::layer(UI_ONLY_LAYER),
                                ));
                            } else {
                                e.insert((ChildOf(parent), Text::new(s)));
                            }
                            if !id.is_empty() {
                                e.insert(Bind {
                                    id: QaId::parse(id).unwrap(),
                                    part: view::Part::Value,
                                });
                            }
                            ids.push(e.id());
                        }
                    }
                    for _ in 0..3 {
                        app.update();
                    }
                    ids
                };
                let reference = labels(&mut app);
                digits::share_pages(&mut app);
                let shared = labels(&mut app);
                let (replaced, runs) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
                let check = |app: &App| {
                    let world = app.world();
                    let images = world.resource::<Assets<Image>>();
                    for (&ref_id, &test_id) in reference.iter().zip(&shared) {
                        let before = world.get::<TextLayoutInfo>(ref_id).unwrap();
                        let after = world.get::<TextLayoutInfo>(test_id).unwrap();
                        replaced.set(
                            replaced.get()
                                + before
                                    .glyphs
                                    .iter()
                                    .filter(|g| g.atlas_info.texture == theme.figures.id())
                                    .count(),
                        );
                        assert_eq!(before.glyphs.len(), after.glyphs.len());
                        runs.set(
                            runs.get()
                                + after
                                    .glyphs
                                    .windows(2)
                                    .filter(|w| w[0].atlas_info.texture != w[1].atlas_info.texture)
                                    .count(),
                        );
                        for (old, glyph) in before.glyphs.iter().zip(&after.glyphs) {
                            assert_ne!(glyph.atlas_info.texture, theme.figures.id());
                            assert_eq!(old.position, glyph.position);
                            let a = &old.atlas_info;
                            let b = &glyph.atlas_info;
                            assert_eq!(a.rect.size(), b.rect.size());
                            if a.texture != theme.figures.id() {
                                assert_eq!(a.texture, b.texture);
                                assert_eq!(a.rect, b.rect);
                                continue;
                            }
                            let mut va = a.rect.min.as_uvec2();
                            let mut vb = b.rect.min.as_uvec2();
                            for _ in 0..a.rect.height() as u32 {
                                for dx in 0..a.rect.width() as u32 {
                                    assert_eq!(
                                        images
                                            .get(a.texture)
                                            .unwrap()
                                            .pixel_bytes(UVec3::new(va.x + dx, va.y, 0))
                                            .unwrap(),
                                        images
                                            .get(b.texture)
                                            .unwrap()
                                            .pixel_bytes(UVec3::new(vb.x + dx, vb.y, 0))
                                            .unwrap()
                                    );
                                }
                                va.y += 1;
                                vb.y += 1;
                            }
                        }
                    }
                };
                check(&app);
                app.world_mut().run_system_once(digits::draw).unwrap();
                check(&app);
                println!(
                    "MIXED x{sharp} heading {heading} world {world_text}: {} figures, {} switches of texture",
                    replaced.get() / 2,
                    runs.get() / 2
                );
                assert!(replaced.get() > 0);
                assert_eq!(runs.get(), 0);
            }
        }
    }
}
