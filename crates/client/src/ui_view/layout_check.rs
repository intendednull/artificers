//! Lays the real view out without a window or a GPU and checks where the nodes land. A browser
//! walk sees the few states it happens to meet. This sees every one we name.
use super::*;
use crate::play::Mode;
use bevy::camera::RenderTargetInfo;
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
    .add_systems(PostUpdate, measure.after(UiSystems::PostLayout));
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
    let lobby = Box::new(model.room().unwrap().lobby.clone());
    let facts = Box::new(model.hud_facts().clone());
    model.update(UiAction::RoomJoined { lobby, seat: None });
    model.update(UiAction::HudFacts(facts));
    model.update(UiAction::Watchers(vec!["Moonstone".into()]));
    model.update(UiAction::Transport(TransportState::Relay { rtt_ms: 68 }));
    model.update(UiAction::CameraFree(true));
    assert!(model.watching());
    core::with(|c| *c = core);
    for size in [Vec2::new(667., 375.), Vec2::new(844., 390.)] {
        let mut app = phone(size, SafeAreaInsets::default());
        for _ in 0..3 {
            app.update();
        }
        core::with(|c| {
            assert_eq!(c.shell.model.layout(), LayoutMode::CompactTouch);
            assert!(c.bounds.contains_key(&ids::BTN_HUD_LEAVE.id()));
            check(&app, &c.bounds);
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
            ids::BTN_FEEDBACK_OPEN,
            ids::HUD_NET_TRANSPORT,
            ids::BTN_HUD_WATCHERS,
            ids::BTN_HUD_LEAVE,
            ids::BTN_HUD_FOLLOW,
        ];
        for (i, id) in controls.iter().enumerate() {
            let a = bounds[&id.id()];
            assert!(a.w > 0 && a.h > 0);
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

/// The reference samples for comparing small figures. Read the actual
/// UI atlas after shaping and rasterisation, at one physical px per CSS px.
#[test]
fn reference_cast_figures() {
    use bevy::text::TextLayoutInfo;
    let mut core = core::Core::with_mode(Mode::Real);
    core.layout_override = Some(LayoutMode::CompactTouch);
    core.manual_clock = true;
    core::with(|c| *c = core);
    let mut app = phone(Vec2::new(844., 390.), SafeAreaInsets::default());
    let theme = app.world().resource::<Theme>().clone();
    let mut samples = Vec::new();
    for px in [11, 12, 14, 20] {
        let mut labels =
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789.,:!?%/+-·() "
                .chars()
                .map(|c| c.to_string())
                .collect::<Vec<_>>();
        labels.extend(
            [
                "120",
                "180",
                "15",
                "18",
                "58",
                "85",
                "7.8s",
                "S5",
                "Hit 12",
                "35%",
                "1/7",
                "0123456789",
                "58/85",
                "120/180",
                "1.8s",
                "7.8",
                "5/8",
                "S5 · 35%",
                "15/18",
                "1/2",
                "7/8",
                "12",
                "27",
                "147",
                "8/15",
                "2/5",
                "1.8",
                "18s",
            ]
            .map(str::to_owned),
        );
        for label in labels {
            let id = app
                .world_mut()
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    Text::new(label.clone()),
                    theme.body_font_px(px as f32),
                    TextLayout::no_wrap(),
                ))
                .id();
            samples.push((px, label, id));
        }
    }
    for _ in 0..4 {
        app.update();
    }
    let world = app.world();
    let images = world.resource::<Assets<Image>>();
    for (px, label, id) in samples {
        let layout = world.get::<TextLayoutInfo>(id).unwrap();
        let advance = layout
            .run_geometry
            .first()
            .map_or(layout.size.x, |r| r.bounds.width());
        let mut points = Vec::new();
        for glyph in &layout.glyphs {
            let a = &glyph.atlas_info;
            let image = images.get(a.texture).unwrap();
            let size = a.rect.size();
            let pos = (glyph.position - size * 0.5).round().as_ivec2();
            let origin = a.rect.min.as_uvec2();
            for y in 0..size.y as u32 {
                let mut row = 0u32;
                for x in 0..size.x as u32 {
                    let pixel = image
                        .pixel_bytes(UVec3::new(origin.x + x, origin.y + y, 0))
                        .unwrap();
                    if pixel[3] > 0 {
                        row |= 1 << x;
                    }
                }
                if row > 0 {
                    points.push((pos.x, pos.y + y as i32, row));
                }
            }
        }
        if label == "120" {
            assert!(!points.is_empty());
        }
        println!(
            "FIGURES {}",
            serde_json::to_string(&(px, label, advance, layout.size.y, points)).unwrap()
        );
    }
}
