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
    // Playing with a long clock, choosing where to drop in, and Sudden Death.
    let trials = [
        (Some(36_000), None, false),
        (Some(3_000), Some(400), false),
        (None, None, true),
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
                for (sudden_death_in, down_ticks, sudden_death) in trials {
                    let mut facts = playing.clone();
                    facts.phase = Some(sim::TurnPhase::Sandbox);
                    facts.live = Some(HudLive {
                        lives: 3,
                        sudden_death_in,
                        down_ticks,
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
