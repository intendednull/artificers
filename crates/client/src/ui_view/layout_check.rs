//! Lays the real view out without a window or a GPU and checks where the nodes land. A browser
//! walk sees the few states it happens to meet. This sees every one we name.
mod figures;
mod in_place;
mod newcomer;

use super::*;
use crate::play::Mode;
use bevy::camera::RenderTargetInfo;
use std::collections::BTreeSet;
use ui::{HudLive, LayoutMode, TransportState, ids};

/// The layout systems of [`UiViewPlugin`] on the shared core, for a phone of `size`.
pub(crate) fn phone(size: Vec2, safe: SafeAreaInsets) -> App {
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
    .add_systems(
        PostUpdate,
        (
            notices::place,
            tooltip::place,
            roster::clear_health,
            roster::clear_caption,
            measure,
        )
            .chain()
            .after(UiSystems::PostLayout)
            // Measure only after both the hit order and inherited
            // visibility reflect newly opened menus and tooltips.
            .after(UiSystems::Stack)
            .after(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
    )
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
fn a_late_return_notice_leaves_watch_in_reach() {
    use ui::shell::Storage;
    for size in [Vec2::new(667., 375.), Vec2::new(844., 390.)] {
        let mut c = core::Core::with_mode(Mode::Stub);
        // This player already has a name. Startup must go straight to the Lab.
        c.shell.storage.save(ui::model::keys::DISPLAY_NAME, b"Ada");
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::CompactTouch);
        let m = &mut c.shell.model;
        m.update(UiAction::Party(ui::PartyUiEvent::Welcome {
            member_id: proto::MemberId(2),
            state: Box::new(proto::PartyState {
                code: proto::PartyCode("23456789ABCDE".into()),
                leader: proto::MemberId(1),
                members: [proto::Presence::InMatch, proto::Presence::InLab]
                    .into_iter()
                    .enumerate()
                    .map(|(i, presence)| proto::PartyMember {
                        id: proto::MemberId(i as u16 + 1),
                        name: format!("Friend {i}"),
                        online: true,
                        presence,
                    })
                    .collect(),
                open: true,
                members_can_launch: true,
                lab: None,
                practice: None,
                game: Some(proto::RoomCode("ABC234".into())),
                watchable: true,
                live_watch: Some(proto::LiveWatch::All),
            }),
        }));
        m.update(UiAction::LateReturn);
        core::with(|core| *core = c);
        let mut app = phone(
            size,
            SafeAreaInsets {
                left: 44.,
                right: 44.,
                bottom: 16.,
                top: 0.,
            },
        );
        for _ in 0..3 {
            app.update();
        }
        core::with(|c| {
            assert!(!c.shell.model.waiting_for_name());
            assert!(c.shell.snapshot().nodes[&ids::BTN_PARTY_WATCH.id()].enabled);
            let watch = c.bounds[&ids::BTN_PARTY_WATCH.id()];
            let notice = c.bounds[&ids::TOAST_LOBBY_LATE_RETURN.id()];
            assert!(watch.w >= 44 && watch.h >= 44);
            assert!(notice.w > 0 && notice.h > 0);
            assert!(!overlap(watch, notice));
        });
    }
}

/// The line and its button lay over the portal and the player on phones.
#[test]
fn an_outdated_page_says_so_beside_everything_in_the_lab() {
    use bevy::text::TextLayoutInfo;
    use ui::shell::Storage;
    let cases = [
        (Vec2::new(640., 360.), 59., LayoutMode::CompactTouch),
        (Vec2::new(640., 360.), 44., LayoutMode::CompactTouch),
        (Vec2::new(667., 375.), 44., LayoutMode::CompactTouch),
        (Vec2::new(844., 390.), 59., LayoutMode::CompactTouch),
        (Vec2::new(1280., 720.), 0., LayoutMode::Desktop),
    ];
    for (size, side, layout) in cases {
        for party in [false, true] {
            let safe = SafeAreaInsets {
                left: side,
                right: side,
                bottom: if side > 0. { 16. } else { 0. },
                top: 0.,
            };
            let mut c = core::Core::with_mode(Mode::Stub);
            c.shell.storage.save(ui::model::keys::DISPLAY_NAME, b"Ada");
            c.manual_clock = true;
            c.layout_override = Some(layout);
            c.safe_area = safe;
            let m = &mut c.shell.model;
            m.can_reload = true;
            if party {
                m.update(UiAction::Party(ui::PartyUiEvent::Welcome {
                    member_id: proto::MemberId(1),
                    state: Box::new(proto::PartyState {
                        code: proto::PartyCode("23456789ABCDE".into()),
                        leader: proto::MemberId(1),
                        members: (1..=8)
                            .map(|i| proto::PartyMember {
                                id: proto::MemberId(i),
                                name: format!("Friend {i}"),
                                online: true,
                                presence: proto::Presence::InMatch,
                            })
                            .collect(),
                        open: true,
                        members_can_launch: true,
                        lab: None,
                        practice: None,
                        game: Some(proto::RoomCode("ABC234".into())),
                        watchable: true,
                        live_watch: None,
                    }),
                }));
            }
            m.update(UiAction::Outdated);
            core::with(|core| *core = c);
            let mut app = phone(size, safe);
            for _ in 0..4 {
                app.update();
            }
            let at = format!("{size} cut {side} party {party}");
            let bounds = core::with(|c| c.bounds.clone());
            let line = bounds[&ids::TOAST_LOBBY_OUTDATED.id()];
            let button = bounds[&ids::BTN_PAGE_RELOAD.id()];
            let high = if layout == LayoutMode::Desktop {
                24
            } else {
                44
            };
            assert!(button.w >= 44 && button.h >= high, "{at} {button:?}");
            // The button stands in the line's own frame.
            assert!(
                line.x <= button.x && button.x + button.w <= line.x + line.w,
                "{at}"
            );
            assert!(
                line.y <= button.y && button.y + button.h <= line.y + line.h,
                "{at}"
            );
            let (left, right) = (side as i32, (size.x - side) as i32);
            assert!(line.x >= left && line.x + line.w <= right, "{at} {line:?}");
            for (id, b) in &bounds {
                let s = id.as_str();
                let other =
                    s.starts_with("station.") || s.starts_with("btn.") || s.starts_with("badge.");
                if other && *id != ids::BTN_PAGE_RELOAD.id() && b.w > 0 {
                    assert!(!overlap(line, *b), "{at}: {line:?} over {s} {b:?}");
                }
            }
            let mut texts = app
                .world_mut()
                .query::<(&Text, &ComputedNode, &TextLayoutInfo)>();
            let (_, node, info) = (texts.iter(app.world()))
                .find(|(text, ..)| text.contains("out of date"))
                .expect("the line");
            let whole = info.size.x <= node.size().x + 1. && info.size.y <= node.size().y + 1.;
            assert!(whole, "{at}: {:?} in {:?}", info.size, node.size());
        }
    }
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
        live_watch: None,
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

fn long_cast() -> ui::CastLogEntry {
    ui::CastLogEntry {
        tick: 58 * sim::TICKS_PER_SECOND,
        round: 1,
        turn: 1,
        seat: sim::SeatId(0),
        slot: 0,
        caster: "M".repeat(16),
        spell_name: "W".repeat(sim::Spellbook::NAME_MAX),
        rune_chain: "Power · ".repeat(24),
        damage: 20,
        self_damage: 14,
        indirect: Some(ui::CastIndirect {
            others: 4,
            caster: 4,
        }),
        chain: 3,
        knockouts: 1,
        is_archived: false,
        stolen_from: Vec::new(),
        is_ultimate: false,
        is_local: true,
        crushed_self: 0,
    }
}

#[test]
fn a_long_spell_name_gives_way_to_both_damage_readings_on_a_phone() {
    let cast = long_cast();
    let spell = cast.spell_name.clone();
    for side in [0., 44.] {
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            ..default()
        };
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.layout_override = Some(LayoutMode::CompactTouch);
        c.safe_area = safe;
        c.manual_clock = true;
        c.shell
            .model
            .update(UiAction::MatchOver(Box::new(ui::PostMatchFacts {
                outcome: Some(sim::Outcome::Draw),
                rows: vec![ui::PostMatchRow {
                    name: "Ash".into(),
                    team: sim::TeamId(0),
                    survived_ticks: 3600,
                    damage_dealt: 2,
                    env_damage: 106,
                    self_damage: 14,
                    kos: 1,
                    stolen: 0,
                }],
                highlight: None,
                cast_log: vec![cast.clone()],
                has_replay: false,
                knockout_without_line: false,
                gave_up: false,
                why: None,
            })));
        let snap = c.shell.snapshot_arc();
        let panel = &snap.nodes[&ids::PANEL_POST_CAST_LOG.id()];
        assert!(panel.value.as_deref().unwrap().contains(&spell));
        // Includes the four on this cast. Nothing is counted twice.
        assert!(panel.label.contains("106 indirect in scores"));
        assert!(
            panel
                .tooltip
                .as_ref()
                .unwrap()
                .summary
                .contains("Pools and burning")
        );
        core::with(|core| *core = c);
        let mut app = phone(Vec2::new(667., 375.), safe);
        for _ in 0..3 {
            app.update();
        }
        let world = app.world_mut();
        let mut texts = world.query::<(&Text, &bevy::text::TextLayoutInfo, &ChildOf)>();
        let (line, info, parent) = texts
            .iter(world)
            .find(|(s, ..)| s.contains("self-hit"))
            .unwrap();
        assert!(line.contains('…') && !line.contains(&spell));
        assert!(
            line.ends_with(
                "2 direct + 4 indirect · self-hit: 10 direct + 4 indirect · 3 blasts · 1 KO"
            ),
            "{line:?}"
        );
        let width = world.get::<ComputedNode>(parent.parent()).unwrap().size.x - 12.;
        assert!(
            info.size.x <= width && info.glyphs.iter().all(|g| g.line_index == 0),
            "{line:?} {:?} in {width}",
            info.size
        );
        // The hint stands beside the title, in the title's own line.
        let mut found = world.query::<(&Text, &ComputedNode, &UiGlobalTransform)>();
        let mut place = |start: &str| {
            let all: Vec<_> = (found.iter(world))
                .filter(|(text, ..)| text.starts_with(start))
                .map(|(_, node, at)| rect_of(node, at))
                .collect();
            assert_eq!(all.len(), 1, "{start}");
            all[0]
        };
        let (title, hint) = (place("Cast Log ("), place(replay::HOLD_HINT));
        assert!(
            title.max.x + 8. <= hint.min.x && (title.min.y - hint.min.y).abs() < 0.5,
            "{title:?} {hint:?}"
        );
        assert!((title.height() - hint.height()).abs() < 0.5);
        let note = place("Pools and burning");
        assert!(
            note.height() > 0. && note.min.y >= title.max.y && note.max.y <= place("0:58").min.y,
            "{note:?}"
        );
    }
}

/// The longest result a cast can have takes two rows below its names. Nothing of it is cut or leaves the log.
#[test]
fn a_cast_that_crushed_its_caster_stays_whole_in_a_phones_cast_log() {
    let safe = SafeAreaInsets {
        left: 44.,
        right: 44.,
        ..default()
    };
    let longest = ui::CastLogEntry {
        tick: 188 * sim::TICKS_PER_SECOND,
        round: 1,
        turn: 1,
        seat: sim::SeatId(0),
        slot: 0,
        caster: "M".repeat(16),
        spell_name: "W".repeat(sim::Spellbook::NAME_MAX),
        rune_chain: "Power · ".repeat(24),
        damage: 488,
        self_damage: 220,
        crushed_self: 120,
        indirect: Some(ui::CastIndirect {
            others: 134,
            caster: 170,
        }),
        chain: 12,
        knockouts: 2,
        is_archived: false,
        stolen_from: Vec::new(),
        is_ultimate: true,
        is_local: true,
    };
    let crush = ui::CastLogEntry {
        damage: 120,
        self_damage: 120,
        indirect: Some(ui::CastIndirect {
            others: 0,
            caster: 120,
        }),
        chain: 3,
        knockouts: 0,
        is_ultimate: false,
        ..longest.clone()
    };
    let casts = [
        (
            longest,
            2,
            "ULT · 134 direct + 134 indirect · self-hit: 50 direct + 50 indirect · crushed themselves: 120 · 12 blasts · 2 KO",
        ),
        (crush, 0, "crushed themselves: 120 · 3 blasts"),
    ];
    for (cast, last_row, result) in casts {
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.layout_override = Some(LayoutMode::CompactTouch);
        c.safe_area = safe;
        c.manual_clock = true;
        c.shell
            .model
            .update(UiAction::MatchOver(Box::new(ui::PostMatchFacts {
                outcome: Some(sim::Outcome::Draw),
                rows: vec![],
                highlight: None,
                cast_log: vec![cast],
                has_replay: false,
                knockout_without_line: false,
                gave_up: false,
                why: None,
            })));
        core::with(|core| *core = c);
        let mut app = phone(Vec2::new(667., 375.), safe);
        for _ in 0..3 {
            app.update();
        }
        let world = app.world_mut();
        let mut texts = world.query::<(&Text, &bevy::text::TextLayoutInfo, &ChildOf)>();
        let (line, info, parent) = (texts.iter(world))
            .find(|(s, ..)| s.contains("crushed themselves"))
            .unwrap();
        assert!(line.ends_with(result), "{line:?}");
        let width = world.get::<ComputedNode>(parent.parent()).unwrap().size.x - 12.;
        let last = info.glyphs.iter().map(|g| g.line_index).max();
        assert!(
            info.size.x <= width && last.is_some_and(|l| l <= last_row),
            "{line:?} {:?} in {width}, last row {last:?}",
            info.size
        );
    }
}

/// The reason, highlight and long cast log together used to push all four buttons
/// past the bottom of the panel, even at 1280 x 720.
#[test]
fn six_scores_and_a_long_log_keep_the_buttons_inside_the_summary() {
    for size in [
        Vec2::new(1280., 720.),
        Vec2::new(1366., 768.),
        Vec2::new(1280., 640.),
        Vec2::new(1024., 600.),
        Vec2::new(1024., 576.),
        Vec2::new(1440., 900.),
    ] {
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::Desktop);
        let rows = (0..6)
            .map(|i| ui::PostMatchRow {
                name: format!("P{} Tactical Bot", i + 1),
                team: sim::TeamId(i),
                survived_ticks: 7800,
                damage_dealt: 456,
                env_damage: 125,
                self_damage: 78,
                kos: 5,
                stolen: 2,
            })
            .collect();
        c.shell.model.update(UiAction::MatchOver(Box::new(ui::PostMatchFacts {
            outcome: Some(sim::Outcome::Win(sim::TeamId(3))),
            rows,
            highlight: Some("Heaviest Hand: P4 Tactical Bot · 456 damage".into()),
            why: Some("2:10 · P4 Tactical Bot knocked out P3 Tactical Bot, the last rival, with Thunder Shock".into()),
            cast_log: vec![long_cast(); 138],
            has_replay: true,
            knockout_without_line: false,
            gave_up: false,
        })));
        core::with(|core| *core = c);
        let mut app = phone(size, default());
        for _ in 0..4 {
            app.update();
        }
        let bounds = core::with(|c| c.bounds.clone());
        let frame = bounds[&ids::MODAL_POST_MATCH.id()];
        let log = bounds[&ids::PANEL_POST_CAST_LOG.id()];
        assert!(
            log.h >= 40 && bounds.contains_key(&ids::READOUT_POST_WHY.id()),
            "{size}: {log:?}"
        );
        for button in [
            ids::BTN_POST_MAIN_MENU,
            ids::BTN_POST_REMATCH,
            ids::BTN_POST_WATCH_REPLAY,
            ids::BTN_POST_EXPORT_REPLAY,
        ] {
            let b = bounds[&button.id()];
            assert!(
                b.y + b.h < frame.y + frame.h
                    && b.y > log.y + log.h
                    && b.x >= frame.x
                    && b.x + b.w <= frame.x + frame.w,
                "{size}: {button:?} {b:?} must be inside {frame:?}, below {log:?}"
            );
        }
    }
}

/// The end of a replay, with the longest names: the bar stays above the arena's middle, inside the screen, and beside its
/// buttons.
#[test]
fn the_winner_fits_the_bar_of_a_finished_replay() {
    use bevy::ui::UiGlobalTransform;
    let long = "W".repeat(16);
    for (size, side, layout) in [
        (Vec2::new(640., 360.), 59., LayoutMode::CompactTouch),
        (Vec2::new(667., 375.), 44., LayoutMode::CompactTouch),
        (Vec2::new(667., 375.), 0., LayoutMode::CompactTouch),
        (Vec2::new(1024., 600.), 0., LayoutMode::Desktop),
        (Vec2::new(1280., 720.), 0., LayoutMode::Desktop),
    ] {
        let mut c = core::Core::with_mode(Mode::Stub);
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.safe_area = SafeAreaInsets {
            left: side,
            right: side,
            ..default()
        };
        let safe = c.safe_area;
        c.shell.model.set_layout(layout);
        let spell = "W".repeat(sim::Spellbook::NAME_MAX);
        let facts = ui::ReplayFacts {
            current_tick: 7_140,
            total_ticks: 7_140,
            finished: true,
            hash_verified: true,
            winner: Some(format!("Winner · P1 {long}")),
            why: Some(format!(
                "1:59 · P1 {long} knocked out P3 {long}, the last rival, with {spell}"
            )),
            ..default()
        };
        (c.shell.model).update(UiAction::ReplayFacts(Box::new(facts)));
        (c.shell.model).update(UiAction::Click(ids::BTN_REPLAY_TOGGLE_LOG.id()));
        core::with(|core| *core = c);
        let mut app = phone(size, safe);
        for _ in 0..4 {
            app.update();
        }
        let bounds = core::with(|c| c.bounds.clone());
        let bar = bounds[&ids::READOUT_REPLAY_STATUS.id()];
        let at = format!("{size} cut {side}: {bar:?}");
        if layout == LayoutMode::CompactTouch {
            // The camera leaves this much to the controls (`camera::phone_room`).
            let room = core::with(|c| crate::camera::phone_room(c, size));
            for (id, b) in bounds.iter().filter(|(id, _)| {
                let id = id.as_str();
                let in_log = id == "btn.replay.log_filter";
                !in_log && (id.starts_with("btn.replay.") || id.starts_with("slider."))
            }) {
                let above = (b.y + b.h) as f32 <= room.top;
                let below = b.y as f32 >= size.y - room.bottom;
                assert!(above || below, "{at}: {id:?} {b:?}, {room:?}");
            }
        }
        println!("{at}");
        // Not a narrow column beside the buttons.
        assert!(bar.w > 100 && bar.x >= side as i32 && bar.y >= 0, "{at}");
        assert!(bar.y + bar.h <= size.y as i32 / 4, "{at}");
        // Neither the words nor the buttons reach the cast log, which opens below them.
        let log = bounds[&ids::PANEL_REPLAY_CAST_LOG.id()];
        assert!(!overlap(bar, log), "{at} over the log {log:?}");
        for (id, b) in &bounds {
            if id.as_str().starts_with("btn.") {
                assert!(!overlap(bar, *b), "{at} over {id:?} {b:?}");
                assert!(
                    !overlap(log, *b) || id == &ids::BTN_REPLAY_LOG_FILTER.id(),
                    "{at} log {log:?}, {id:?} {b:?}"
                );
                assert!(b.x + b.w <= (size.x - side) as i32, "{at} {id:?} {b:?}");
            }
        }
        let mut texts = (app.world_mut()).query::<(
            &Text,
            &ComputedNode,
            &UiGlobalTransform,
            &bevy::text::TextLayoutInfo,
        )>();
        let mut whole = 0;
        let mut saw_percent = false;
        for (t, node, xf, info) in texts.iter(app.world()) {
            if layout == LayoutMode::CompactTouch && t.0 == "100%" {
                saw_percent = true;
                let slider = bounds[&ids::SLIDER_REPLAY_TIMELINE.id()];
                let value = rect_of(node, xf);
                assert!(
                    value.max.x <= (slider.x + slider.w) as f32 + 1.
                        && info.size.x <= value.width() + 1.
                        && info.glyphs.iter().all(|g| g.line_index == 0),
                    "{at}: timeline value {value:?} past {slider:?}"
                );
            }
            if t.contains("Winner ·") || t.contains("1:59") {
                whole += 1;
                let r = rect_of(node, xf);
                assert!(
                    info.size.x <= node.size().x + 8.,
                    "{at} {t:?} {:?}",
                    info.size
                );
                assert!(
                    r.min.x >= side && r.max.x <= size.x - side,
                    "{at} {t:?} {r:?}"
                );
            }
        }
        assert_eq!(whole, 2, "{at}");
        assert!(
            layout == LayoutMode::Desktop || saw_percent,
            "{at}: missing 100%"
        );
    }
}

/// The plate behind "Stole a life" has a fixed size, so the words must have room on it.
#[test]
fn the_words_of_a_stolen_life_fit_their_plate() {
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    let font = app.world().resource::<crate::fonts::Fonts>().body.clone();
    for ppc in [1., 1.3, 2.5, 4.] {
        let (px, room) = crate::juice::leader::room(ppc);
        let words = app
            .world_mut()
            .spawn((
                Text::new(crate::juice::leader::WORDS),
                TextFont::from_font_size(px).with_font(font.clone()),
            ))
            .id();
        for _ in 0..3 {
            app.update();
        }
        let size = app.world().get::<ComputedNode>(words).unwrap().size;
        println!("{px} px: words {size}, room {room}");
        assert!(size.x > 40. && size.x <= room.x, "{size} in {room}");
        app.world_mut().entity_mut(words).despawn();
    }
}

/// What went wrong in the windows that lead into a room or take a code must be read whole between the fields
/// and the buttons.
/// At 640x360 it began below what could be seen. On a desktop the longest message didn't wrap, and widened
/// every field and button until they ran out of the window.
#[test]
fn errors_stand_whole_inside_their_window() {
    use bevy::text::TextLayoutInfo;
    use bevy::ui::UiGlobalTransform;
    let click = |id: ids::FixedId| UiAction::Click(id.id());
    let typ = |id: ids::FixedId, text: &str| UiAction::Type {
        id: id.id(),
        text: text.into(),
    };
    let other_version = || UiAction::P2p(ui::P2pEvent::Failed(ui::P2pError::OtherVersion));
    let code = || "A".repeat(600);
    // The window, the button at its end, how to open it, what goes wrong, and what the player then reads:
    // the longest message of each window, what an outdated page says, and two messages at once.
    let create = || {
        vec![
            click(ids::STATION_HUB_SIMULATOR),
            click(ids::BTN_TITLE_CREATE_ROOM),
        ]
    };
    let join = || {
        vec![
            click(ids::STATION_HUB_SIMULATOR),
            click(ids::BTN_TITLE_JOIN_ROOM),
        ]
    };
    let cases = [
        (
            ids::MODAL_P2P_JOIN,
            ids::BTN_P2P_CANCEL,
            [
                join(),
                vec![
                    click(ids::BTN_JOIN_P2P_JOIN),
                    UiAction::P2p(ui::P2pEvent::Answer(code())),
                ],
            ]
            .concat(),
            vec![other_version()],
            vec!["You and the host have different versions"],
        ),
        (
            ids::MODAL_P2P_HOST,
            ids::BTN_P2P_CLOSE,
            [
                create(),
                vec![
                    click(ids::BTN_CREATE_P2P_HOST),
                    UiAction::P2p(ui::P2pEvent::Invite(code())),
                ],
            ]
            .concat(),
            vec![other_version()],
            vec!["You and your guest have different versions"],
        ),
        (
            ids::MODAL_LOBBY_CREATE,
            ids::BTN_CREATE_CANCEL,
            create(),
            vec![UiAction::CreateFailed],
            vec!["Could not reach the relay"],
        ),
        (
            ids::MODAL_LOBBY_CREATE,
            ids::BTN_CREATE_CANCEL,
            create(),
            vec![
                UiAction::CreateFailed,
                typ(ids::INPUT_CREATE_PLAYER_NAME, ""),
                click(ids::BTN_CREATE_CONFIRM),
            ],
            vec!["Could not reach the relay", "Enter a display name"],
        ),
        (
            ids::MODAL_LOBBY_CREATE,
            ids::BTN_CREATE_CANCEL,
            create(),
            vec![UiAction::Outdated],
            vec!["is out of date"],
        ),
        (
            ids::MODAL_LOBBY_JOIN,
            ids::BTN_JOIN_CANCEL,
            join(),
            vec![UiAction::Outdated],
            vec!["is out of date"],
        ),
        (
            ids::MODAL_LOBBY_JOIN,
            ids::BTN_JOIN_CANCEL,
            join(),
            vec![
                typ(ids::INPUT_JOIN_PLAYER_NAME, ""),
                typ(ids::INPUT_JOIN_ROOM_CODE, "?"),
                click(ids::BTN_JOIN_CONFIRM),
            ],
            vec!["Enter a display name", "Room codes are"],
        ),
        (
            ids::MODAL_IMPORT_CODE,
            ids::BTN_IMPORT_CANCEL,
            vec![
                click(ids::STATION_HUB_CRAFTING),
                click(ids::BTN_CRAFT_PAINT_ITEM),
                click(ids::BTN_ANVIL_IMPORT),
                typ(ids::INPUT_IMPORT_CODE, "not a code"),
            ],
            vec![click(ids::BTN_IMPORT_CONFIRM)],
            vec!["Not a valid item icon code"],
        ),
    ];
    let rect = |node: &ComputedNode, at: &UiGlobalTransform| {
        Rect::from_center_size(at.translation, node.size())
    };
    for (size, side, layout) in [
        (Vec2::new(640., 360.), 59., LayoutMode::CompactTouch),
        (Vec2::new(640., 360.), 44., LayoutMode::CompactTouch),
        (Vec2::new(667., 375.), 44., LayoutMode::CompactTouch),
        (Vec2::new(844., 390.), 59., LayoutMode::CompactTouch),
        (Vec2::new(1024., 600.), 0., LayoutMode::Desktop),
        (Vec2::new(1280., 720.), 0., LayoutMode::Desktop),
        (Vec2::new(1920., 1080.), 0., LayoutMode::Desktop),
    ] {
        let phone_size = layout == LayoutMode::CompactTouch;
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            bottom: if phone_size { 16. } else { 0. },
            ..default()
        };
        // Everything with a name in the open window, after these steps.
        let draw = |window: ids::FixedId, steps: &[UiAction]| {
            let mut c = core::Core::with_mode(Mode::Stub);
            c.manual_clock = true;
            c.layout_override = Some(layout);
            c.safe_area = safe;
            c.shell.model.can_reload = true;
            let store = &mut c.shell.storage;
            ui::shell::Storage::save(store, ui::model::keys::DISPLAY_NAME, b"Ada");
            for step in steps {
                c.shell.act(step.clone());
            }
            let open = c.shell.snapshot().open_modals;
            assert_eq!(open.last(), Some(&window.id()), "{size}");
            core::with(|core| *core = c);
            let mut app = phone(size, safe);
            for _ in 0..4 {
                app.update();
            }
            let mut tags = (app.world_mut()).query::<(&QaTag, &ComputedNode, &UiGlobalTransform)>();
            let parts = ["modal.", "btn.", "input.", "select.", "readout.", "badge."];
            let named: BTreeMap<QaId, Rect> = (tags.iter(app.world()))
                .filter(|(tag, ..)| parts.iter().any(|p| tag.0.as_str().starts_with(p)))
                .map(|(tag, node, at)| (tag.0.clone(), rect(node, at)))
                .collect();
            (app, named)
        };
        for (window, button, open, wrong, says) in &cases {
            let at = format!("{window:?} {size} cut {side} {says:?}");
            let (_, before) = draw(*window, open);
            let (mut app, named) = draw(*window, &[open.clone(), wrong.clone()].concat());
            let (frame, button) = (named[&window.id()], named[&button.id()]);
            assert!(frame.min.y >= 0. && frame.max.y <= size.y, "{at} {frame:?}");
            assert!(button.max.y <= frame.max.y, "{at} {button:?}");
            // The message changes nothing about the width of the window, its fields and its buttons.
            let mut compared = 0;
            for (id, was) in &before {
                let Some(is) = named.get(id).filter(|_| frame.contains(was.center())) else {
                    continue;
                };
                compared += 1;
                // This one comes down to the buttons on a phone (below).
                let moves = phone_size && *id == ids::BTN_CREATE_P2P_HOST.id();
                let same = moves || (is.width() - was.width()).abs() <= 1.;
                assert!(same, "{at} {id:?} was {was:?}, is {is:?}");
                assert!(is.max.x <= frame.max.x, "{at} {id:?} {is:?} past {frame:?}");
            }
            assert!(compared >= 4, "{at} compared {compared}");
            // Nor does anything that came with it, such as Retry, stick out.
            assert!(
                frame.min.x >= side && frame.max.x <= size.x - side,
                "{at} {frame:?}"
            );
            for (id, r) in named.iter().filter(|(_, r)| frame.contains(r.center())) {
                let inside = r.min.x >= frame.min.x && r.max.x <= frame.max.x;
                assert!(inside, "{at} {id:?} {r:?} past {frame:?}");
            }

            let mut clips =
                (app.world_mut()).query::<(&ScrollClip, &ComputedNode, &UiGlobalTransform)>();
            let body = (clips.iter(app.world()))
                .find(|(clip, ..)| clip.0 == "modal.body")
                .map(|(_, node, at)| rect(node, at));
            assert_eq!(body.is_some(), phone_size, "{at}: only a phone scrolls");
            if let Some(body) = body {
                assert!(body.height() >= 44., "{at} no field to touch: {body:?}");
            }
            // What the message recommends instead is there without scrolling.
            if let Some(body) = body
                && let Some(host) = named.get(&ids::BTN_CREATE_P2P_HOST.id())
            {
                let there = frame.contains(host.min) && frame.contains(host.max);
                assert!(there && host.min.y >= body.max.y, "{at} {host:?} {body:?}");
            }
            let mut texts =
                (app.world_mut())
                    .query::<(&Text, &ComputedNode, &UiGlobalTransform, &TextLayoutInfo)>();
            for message in says {
                let (line, info) = (texts.iter(app.world()))
                    .find(|(text, ..)| text.contains(message))
                    .map(|(_, node, at, info)| (rect(node, at), info))
                    .unwrap_or_else(|| panic!("{at}: nothing says {message}"));
                // The space at the end of a wrapped line may stand past the field, but no letter past
                // the window's edge, with its padding of at least 10.
                let right = line.min.x + info.size.x;
                let whole = info.size.y <= line.height() + 1. && right <= frame.max.x - 10.;
                assert!(whole, "{at} {line:?} in {frame:?} is cut, {:?}", info.size);
                let inside = frame.contains(line.min) && frame.contains(line.max);
                assert!(inside, "{at} {line:?} outside {frame:?}");
                assert!(line.max.y <= button.min.y, "{at} {line:?} over {button:?}");
                let below = body.is_none_or(|body| body.max.y <= line.min.y);
                assert!(below, "{at} {line:?} over {body:?}");
            }
        }
    }
}

/// Hosting without a server is hidden: its button, the warning that came with it on phones and the advice to use it. The
/// window closes up behind them, and everything left is in reach.
#[test]
fn create_room_closes_up_where_the_p2p_button_stood() {
    use bevy::ui::UiGlobalTransform;
    for (size, side, layout) in [
        (Vec2::new(568., 320.), 0., LayoutMode::CompactTouch),
        (Vec2::new(640., 360.), 59., LayoutMode::CompactTouch),
        (Vec2::new(667., 375.), 44., LayoutMode::CompactTouch),
        (Vec2::new(844., 390.), 59., LayoutMode::CompactTouch),
        (Vec2::new(932., 430.), 59., LayoutMode::CompactTouch),
        (Vec2::new(1280., 720.), 0., LayoutMode::Desktop),
        (Vec2::new(1920., 1080.), 0., LayoutMode::Desktop),
    ] {
        let phone_size = layout == LayoutMode::CompactTouch;
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            bottom: if phone_size { 16. } else { 0. },
            ..default()
        };
        for failed in [false, true] {
            let at = format!("{size} cut {side} failed {failed}");
            let mut c = core::Core::with_mode(Mode::Stub);
            c.shell.model.offer_p2p_host(ui::model::P2P_HOST_OFFERED);
            c.manual_clock = true;
            c.layout_override = Some(layout);
            c.safe_area = safe;
            for id in [ids::STATION_HUB_SIMULATOR, ids::BTN_TITLE_CREATE_ROOM] {
                c.shell.act(UiAction::Click(id.id()));
            }
            if failed {
                c.shell.act(UiAction::CreateFailed);
            }
            core::with(|core| *core = c);
            let mut app = phone(size, safe);
            for _ in 0..4 {
                app.update();
            }
            let mut texts = app.world_mut().query::<&Text>();
            for text in texts.iter(app.world()) {
                assert!(!text.0.contains("P2P"), "{at}: {text:?}");
            }
            let mut tags = (app.world_mut()).query::<(&QaTag, &ComputedNode, &UiGlobalTransform)>();
            let named: BTreeMap<QaId, Rect> = (tags.iter(app.world()))
                .map(|(tag, node, at)| {
                    (
                        tag.0.clone(),
                        Rect::from_center_size(at.translation, node.size()),
                    )
                })
                .collect();
            let frame = named[&ids::MODAL_LOBBY_CREATE.id()];
            let mut buttons = vec![ids::BTN_CREATE_CONFIRM, ids::BTN_CREATE_CANCEL];
            if failed {
                buttons.push(ids::BTN_CREATE_RETRY);
            }
            for id in buttons {
                let b = named[&id.id()];
                assert!(
                    frame.contains(b.min) && frame.contains(b.max),
                    "{at}: {id:?} {b:?} outside {frame:?}"
                );
                assert!(!phone_size || b.height() >= 44., "{at}: {id:?} {b:?}");
            }
            // The line about the mode is the last of the fields, with the buttons right below.
            let line = named[&ids::READOUT_CREATE_MODE.id()];
            let gap = named[&ids::BTN_CREATE_CONFIRM.id()].min.y - line.max.y;
            println!("{at}: window {frame:?}, gap {gap}");
            assert!(failed || gap <= 40., "{at}: a gap of {gap}");
        }
    }
}

#[test]
fn lab_station_taps_go_to_the_nearer_picture_at_the_cutout() {
    use ui::shell::Storage;
    let size = Vec2::new(640., 360.);
    let safe = SafeAreaInsets {
        left: 59.,
        right: 59.,
        bottom: 16.,
        ..default()
    };
    let mut c = core::Core::with_mode(Mode::Stub);
    c.shell.storage.save(ui::model::keys::DISPLAY_NAME, b"Ada");
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.manual_clock = true;
    core::with(|slot| *slot = c);
    let mut app = phone(size, safe);
    for _ in 0..4 {
        app.update();
    }
    let wardrobe = ids::STATION_HUB_CUSTOMIZE.id();
    let crafting = ids::STATION_HUB_CRAFTING.id();
    let (a, b) = core::with(|c| (c.bounds[&wardrobe], c.bounds[&crafting]));
    assert!(a.w >= 44 && b.w >= 44 && !overlap(a, b), "{a:?}, {b:?}");
    // The art centres are at x=80 and 175. Exercise the actual hit list.
    let hits = app.world().resource::<HitList>();
    for (x, expected) in [(126., wardrobe), (129., crafting)] {
        let tap = Vec2::new(x, 268.);
        assert_eq!(hits.at(tap).map(|(_, h)| h), Some(&Hit::Node(expected)));
    }
}

/// The same turn runs through a normal name, a wide one, resolution and retreat.
/// Measure the rendered box and glyph lines after refresh as well as after a rebuild.
fn match_messages(
    size: Vec2,
    safe: SafeAreaInsets,
    layout: LayoutMode,
    wrong: &mut BTreeSet<String>,
) {
    use sim::TurnPhase::{Action, Retreat, TurnResolve};
    let phone_size = layout == LayoutMode::CompactTouch;
    let id = ids::TOAST_PARTY_NOTICE.id();
    let long: String = "A friend joined the party and will play in the next match. "
        .chars()
        .cycle()
        .take(ui::model::message_limit(id.as_str()))
        .collect();
    for seat in [Some(sim::SeatId(0)), None] {
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.safe_area = safe;
        let model = &mut c.shell.model;
        let mut lobby = model.room().unwrap().lobby.clone();
        lobby.seats[0].name = "WWWWWWWWWWWWWWWW 2".into();
        let base = model.hud_facts().clone();
        model.update(UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat,
        });
        model.update(UiAction::Watchers(vec!["Moonstone".into()]));
        model.update(UiAction::Transport(TransportState::Relay { rtt_ms: 115 }));
        core::with(|slot| *slot = c);
        let mut app = phone(size, safe);
        for (phase, active, note, alert) in [
            (Action, 0, "Room link copied", false),
            (Action, 1, long.as_str(), true),
            (TurnResolve, 0, long.as_str(), false),
            (Retreat, 0, long.as_str(), true),
            (sim::TurnPhase::Sandbox, 0, long.as_str(), false),
        ] {
            let hint = (phone_size && seat.is_some() && active == 0)
                .then_some(Rect::new(120., 96., 392., 151.));
            crate::cast_hint::stage_hint(hint);
            let mut f = base.clone();
            f.phase = Some(phase);
            f.active_seat = Some(sim::SeatId(active));
            f.wind_pct = -88;
            f.round = 12;
            f.ticks_left = Some(if phase == Retreat { 144 } else { 960 });
            f.callout = alert.then(|| "SUDDEN DEATH!".into());
            if phase == TurnResolve && seat.is_some() {
                // A second player on the keyboard puts the long local name in the heading font.
                core::with(|c| {
                    let mut lobby = Box::new(c.shell.model.room().unwrap().lobby.clone());
                    lobby.seats[1].kind = proto::SeatKind::Human;
                    lobby.seats[1].owner = lobby.seats[0].owner;
                    c.shell.model.update(UiAction::RoomJoined { lobby, seat });
                });
            }
            if phase == sim::TurnPhase::Sandbox {
                f.live = Some(HudLive {
                    lives: 3,
                    sudden_death: true,
                    ..default()
                });
                f.full_tide = true;
                for n in 2..6 {
                    let mut extra = f.artificers[1].clone();
                    extra.id = sim::ArtificerId(n);
                    extra.seat = Some(sim::SeatId(n));
                    extra.lives = Some(3);
                    f.artificers.push(extra);
                }
                core::with(|c| {
                    let mut lobby = Box::new(c.shell.model.room().unwrap().lobby.clone());
                    lobby.config.mode = sim::MatchMode::Live;
                    c.shell.model.update(UiAction::RoomJoined { lobby, seat });
                    c.shell
                        .model
                        .update(UiAction::Watchers(vec!["Moonstone".into()]));
                    c.shell
                        .model
                        .update(UiAction::Transport(TransportState::Relay { rtt_ms: 115 }));
                });
            }
            core::with(|c| {
                c.shell.model.update(UiAction::HudFacts(Box::new(f)));
                c.shell
                    .model
                    .update(UiAction::Party(ui::PartyUiEvent::Failed(note.into())));
            });
            for _ in 0..4 {
                app.update();
            }
            crate::cast_hint::stage_hint(None);
            let bounds = core::with(|c| c.bounds.clone());
            let what = format!("{size} cut {} {phase:?} seat {seat:?}", safe.left);
            let Some(&notice) = bounds.get(&id) else {
                wrong.insert(format!("{what}: missing notice"));
                continue;
            };
            if !phone_size {
                for (key, r) in &bounds {
                    if (key.as_str().starts_with("btn.hud.") || key.as_str().starts_with("hud."))
                        && overlap(notice, *r)
                    {
                        wrong.insert(format!(
                            "{what}: desktop notice {notice:?} covers {key} {r:?}"
                        ));
                    }
                }
                continue;
            }
            let mut bad = |reason: String| {
                wrong.insert(format!("{what}: {reason}"));
            };
            let mut labels = app.world_mut().query::<(&Text, &UiGlobalTransform)>();
            let font_scale = labels
                .iter(app.world())
                .find(|(t, _)| t.0.trim_end() == note.trim_end())
                .map_or(0., |(_, xf)| xf.to_scale_angle_translation().0.y);
            if phase == sim::TurnPhase::Sandbox {
                let network = ids::HUD_NET_TRANSPORT.id();
                if !bounds.contains_key(&network) {
                    bad("missing network readout".into());
                }
            }
            if notice.h < 16 || font_scale * 13. < 10.99 {
                bad(format!(
                    "notice missing or too small: {notice:?} scale {font_scale}"
                ));
            }
            let first = if phase == Retreat && seat.is_some() {
                ids::HUD_PHASE
            } else {
                ids::HUD_BANNER_TURN
            };
            let time = match phase {
                Retreat => ids::HUD_BAR_RETREAT,
                TurnResolve => ids::HUD_PHASE,
                _ => ids::HUD_TIMER_TURN,
            };
            let Some(banner) = bounds.get(&first.id()) else {
                bad("missing banner".into());
                continue;
            };
            if !bounds.contains_key(&time.id()) {
                bad(format!("missing {}", time.0));
            }
            let floor = size.y - safe.bottom - if seat.is_some() { 114. } else { 48. };
            if notice.y < banner.y + banner.h || (notice.y + notice.h) as f32 > floor {
                bad(format!(
                    "notice {notice:?} outside the space below {banner:?}"
                ));
            }
            if let Some(hint) = hint
                && notice.x < hint.max.x as i32
                && notice.x + notice.w > hint.min.x as i32
                && notice.y < hint.max.y as i32
                && notice.y + notice.h > hint.min.y as i32
            {
                bad(format!("notice {notice:?} over hint"));
            }
            for (key, b) in &bounds {
                if ["btn.", "hud.", "badge.", "slot."]
                    .iter()
                    .any(|p| key.as_str().starts_with(p))
                    && b.w > 0
                    && b.h > 0
                    && overlap(notice, *b)
                {
                    bad(format!("notice {notice:?} over {key:?} {b:?}"));
                }
            }
            let parts = [first, time, ids::HUD_WIND_VANE, ids::HUD_ROUND_COUNTER].map(|id| id.id());
            let mut texts = app
                .world_mut()
                .query::<(&Text, &bevy::text::TextLayoutInfo, &ChildOf)>();
            for (text, info, parent) in texts.iter(app.world()) {
                let Some(tag) = app.world().get::<QaTag>(parent.parent()) else {
                    continue;
                };
                if tag.0 == first.id() && phase == TurnResolve && !text.0.contains(" 2") {
                    bad(format!("lost seat number in {:?}", text.0));
                }
                if parts.contains(&tag.0) && info.glyphs.iter().any(|g| g.line_index > 0) {
                    bad(format!("wrapped {:?}", text.0));
                }
            }
            let end = size.x - safe.right - if seat.is_some() { 156. } else { 88. };
            for key in parts {
                if let Some(b) = bounds.get(&key)
                    && ((b.x as f32) < safe.left + 160. || (b.x + b.w) as f32 > end)
                {
                    bad(format!("part {key:?} outside banner {b:?}"));
                }
            }
        }
    }
}

/// Every error and notice in the registry, wherever it belongs, as long as it may be: it wraps inside the screen and its
/// window, nothing cuts it, it covers nothing that can be used, and nothing changes its width for it. Only
/// a notice may lie over something, for the seconds it stays. A new error or window needs no test of its own. Whatever is wrong is listed at once.
#[test]
fn every_message_fits_wherever_it_belongs() {
    use bevy::text::TextLayoutInfo;
    use bevy::ui::{CalculatedClip, UiGlobalTransform};
    let words = "This is what went wrong and what the player can do about it now, in plain words. ";
    let cases = [
        (Vec2::new(640., 360.), 0., LayoutMode::CompactTouch),
        (Vec2::new(640., 360.), 59., LayoutMode::CompactTouch),
        (Vec2::new(667., 375.), 44., LayoutMode::CompactTouch),
        (Vec2::new(1280., 720.), 0., LayoutMode::Desktop),
    ];
    let mut wrong = BTreeSet::new();
    for (size, side, layout) in cases {
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            bottom: if side > 0. { 16. } else { 0. },
            ..default()
        };
        match_messages(size, safe, layout, &mut wrong);
    }
    let mut drawn = 0;
    let families = ids::FAMILIES.iter().flat_map(|family| family.all());
    let errors = (ids::FIXED.iter().map(|id| id.id()))
        .chain(families)
        .filter(|id| {
            ["err.", "toast.", ids::READOUT_POST_WHY.0]
                .iter()
                .any(|kind| id.as_str().starts_with(kind))
        });
    for id in errors {
        let notice = id.as_str().starts_with("toast.");
        let most = ui::model::message_limit(id.as_str());
        let text: String = words.chars().cycle().take(most).collect();
        let text = text.trim_end().to_owned();
        for (size, side, layout) in cases {
            let phone_size = layout == LayoutMode::CompactTouch;
            // The keys are set at a desk.
            if phone_size && id == ids::ERR_CONTROLS_CONFLICT.id() {
                continue;
            }
            let safe = SafeAreaInsets {
                left: side,
                right: side,
                bottom: if side > 0. { 16. } else { 0. },
                ..default()
            };
            let mut places = 0;
            while places < 4 {
                let draw = |text: &str| {
                    let mut c = core::Core::with_mode(Mode::Stub);
                    c.manual_clock = true;
                    c.layout_override = Some(layout);
                    c.safe_area = safe;
                    let store = &mut c.shell.storage;
                    ui::shell::Storage::save(store, ui::model::keys::DISPLAY_NAME, b"Ada");
                    // A lobby to come back to, for what belongs there.
                    for click in [ids::STATION_HUB_SIMULATOR, ids::BTN_TITLE_QUICK_DUEL] {
                        c.shell.act(UiAction::Click(click.id()));
                    }
                    c.shell.model.set_layout(layout);
                    let there = c.shell.model.stage_message(&id, places, text);
                    let snap = c.shell.snapshot();
                    let place = snap.open_modals.last().unwrap_or(&snap.active_screen);
                    let place = place.as_str().to_owned();
                    core::with(|core| *core = c);
                    let mut app = phone(size, safe);
                    for _ in 0..4 {
                        app.update();
                    }
                    let bounds = core::with(|c| c.bounds.clone());
                    there.then_some((app, bounds, place))
                };
                let Some((_, before, _)) = draw("") else {
                    break;
                };
                let (mut app, bounds, place) = draw(&text).expect("the same place");
                places += 1;
                drawn += 1;
                let mut say = |what: String| {
                    wrong.insert(format!(
                        "{} in {place} {size} cut {side}: {what}",
                        id.as_str()
                    ));
                };
                let mut texts = (app.world_mut()).query::<(
                    &Text,
                    &ComputedNode,
                    &UiGlobalTransform,
                    &TextLayoutInfo,
                    Option<&CalculatedClip>,
                    Option<&QaTag>,
                )>();
                // Where there is no room for the whole sentence, the window has a short one of its own.
                let found = (texts.iter(app.world()))
                    .find(|(t, .., tag)| {
                        t.0.trim_end() == text || tag.is_some_and(|tag| tag.0 == id)
                    })
                    .map(|(_, node, at, info, clip, _)| {
                        let field = Rect::from_center_size(at.translation, node.size());
                        (field, info.size, clip.cloned())
                    });
                let Some((field, words, clip)) = found else {
                    say("not to be read".into());
                    continue;
                };
                // A line's last space may stand past the field.
                let text = Rect::from_corners(
                    field.min,
                    field.min + Vec2::new(words.x.min(field.width()), words.y),
                );
                if words.y > field.height() + 1. || words.x > field.width() + 8. {
                    say(format!("{words:?} in a field of {:?}", field.size()));
                }
                let screen = Rect::new(side, 0., size.x - side, size.y);
                let ends = [text.min + 1., text.max - 1.];
                if !ends.iter().all(|p| screen.contains(*p)) {
                    say(format!("{text:?} leaves the screen"));
                }
                if let Some(clip) = clip
                    && !ends.iter().all(|p| clip.contains_point(*p))
                {
                    say(format!("{text:?} is cut off or scrolled away"));
                }
                let line = ui::Rect {
                    x: text.min.x as i32,
                    y: text.min.y as i32,
                    w: text.width() as i32,
                    h: text.height() as i32,
                };
                let parts = [
                    "btn.", "input.", "select.", "tab.", "toggle.", "slider.", "tool.",
                ];
                for (other, b) in &bounds {
                    let s = other.as_str();
                    if !parts.iter().any(|p| s.starts_with(p)) || b.w <= 0 || b.h <= 0 {
                        continue;
                    }
                    if !notice && overlap(line, *b) {
                        say(format!("{line:?} over {s} {b:?}"));
                    }
                    // It comes down to the window's buttons with the message that recommends it.
                    let moves = phone_size
                        && id == ids::ERR_CREATE_SERVER_FAILED.id()
                        && *other == ids::BTN_CREATE_P2P_HOST.id();
                    if let Some(was) = before.get(other)
                        && !moves
                        && (was.w - b.w).abs() > 1
                    {
                        say(format!("{s} was {} wide, is {}", was.w, b.w));
                    }
                }
            }
            if places == 0 {
                wrong.insert(format!("{} belongs nowhere", id.as_str()));
            }
        }
    }
    println!("{drawn} drawn");
    let list: Vec<_> = wrong.iter().map(String::as_str).collect();
    assert!(
        list.is_empty(),
        "{} faults:\n{}",
        list.len(),
        list.join("\n")
    );
}

/// The longest row a Live Trial can reasonably end with.
#[test]
fn a_stolen_life_fits_the_summary_row_on_the_smallest_phone() {
    let safe = SafeAreaInsets {
        left: 44.,
        right: 44.,
        ..default()
    };
    let mut c = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut c, 0);
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.safe_area = safe;
    c.manual_clock = true;
    let row = ui::PostMatchRow {
        name: "M".repeat(16),
        team: sim::TeamId(0),
        survived_ticks: 188 * sim::TICKS_PER_SECOND,
        damage_dealt: 888,
        env_damage: 888,
        self_damage: 888,
        kos: 10,
        stolen: 2,
    };
    c.shell
        .model
        .update(UiAction::MatchOver(Box::new(ui::PostMatchFacts {
            outcome: Some(sim::Outcome::Draw),
            rows: vec![row.clone(), row],
            highlight: None,
            cast_log: vec![],
            has_replay: false,
            knockout_without_line: false,
            gave_up: false,
            why: None,
        })));
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), safe);
    for _ in 0..3 {
        app.update();
    }
    let mut texts = (app.world_mut()).query::<(&Text, &bevy::text::TextLayoutInfo)>();
    let (line, info) = (texts.iter(app.world()))
        .find(|(t, _)| t.contains("stole 2 lives"))
        .expect("the row");
    let whole = info.glyphs.iter().all(|g| g.line_index == 0);
    assert!(whole, "{line:?} wraps, {:?}", info.size);
}

/// The top bar broke the second Live mode's longer first name, "Lava in 1:12" and "3 lives" in two on the smallest phone, and a viewer's
/// "Live Trial · 5 s behind" as well.
#[test]
fn the_live_mode_stands_on_one_line_on_the_smallest_phone() {
    let safe = SafeAreaInsets {
        top: 0.,
        right: 44.,
        bottom: 16.,
        left: 44.,
    };
    let one_line = |app: &mut App, wanted: &[&str], what: &str| {
        let mut texts = (app.world_mut()).query::<(&Text, &bevy::text::TextLayoutInfo)>();
        for want in wanted {
            let (_, info) = (texts.iter(app.world()))
                .find(|(t, _)| t.0 == *want)
                .unwrap_or_else(|| panic!("{what}: no {want:?}"));
            let whole = info.glyphs.iter().all(|g| g.line_index == 0);
            assert!(whole, "{what}: {want:?} wraps");
        }
    };
    for w in &ui::model::live_mode::WORDS {
        for seat in [Some(sim::SeatId(0)), None] {
            let mut c = core::Core::with_mode(Mode::Real);
            crate::play::tests::quick_duel(&mut c, 0);
            c.manual_clock = true;
            c.layout_override = Some(LayoutMode::CompactTouch);
            let m = &mut c.shell.model;
            let mut lobby = Box::new(m.room().unwrap().lobby.clone());
            w.mode.set(&mut lobby.config);
            let mut facts = Box::new(m.hud_facts().clone());
            facts.phase = Some(sim::TurnPhase::Sandbox);
            facts.active_seat = Some(sim::SeatId(0));
            facts.wind_pct = -88;
            facts.live = Some(HudLive {
                lives: 3,
                sudden_death_in: Some(142 * sim::TICKS_PER_SECOND),
                ..Default::default()
            });
            m.update(UiAction::RoomJoined { lobby, seat });
            m.update(UiAction::HudFacts(facts));
            core::with(|core| *core = c);
            let mut app = phone(Vec2::new(667., 375.), safe);
            for _ in 0..4 {
                app.update();
            }
            let viewer = format!("{} · 5 s behind", w.name);
            let wanted: &[&str] = match seat {
                Some(_) => &[w.name, "Lava in 2:22", "3 lives"],
                None => &[&viewer, "Lava in 2:22"],
            };
            one_line(&mut app, wanted, &format!("{seat:?}"));
            core::with(|c| {
                for id in [
                    ids::HUD_BANNER_TURN,
                    ids::HUD_TIMER_TURN,
                    ids::HUD_WIND_VANE,
                ] {
                    let b = c.bounds[&id.id()];
                    assert!(!overlap(b, c.bounds[&ids::BTN_FEEDBACK_OPEN.id()]));
                    // The player list ends here.
                    assert!(b.x >= 44 + 153, "{seat:?} {id:?} {b:?}");
                }
            });
        }
        // The two share a row, and every map's name leaves the mode another width.
        let maps =
            (core::Core::with_mode(Mode::Real).shell.model).options(&ids::SELECT_LOBBY_MAP.id());
        assert!(maps.len() > 1);
        for (map, (map_name, _)) in maps.iter().enumerate() {
            let mut c = core::Core::with_mode(Mode::Real);
            crate::play::tests::quick_duel(&mut c, map);
            c.manual_clock = true;
            c.layout_override = Some(LayoutMode::CompactTouch);
            let m = &mut c.shell.model;
            let mut lobby = Box::new(m.room().unwrap().lobby.clone());
            lobby.started = false;
            w.mode.set(&mut lobby.config);
            m.update(UiAction::RoomJoined {
                lobby,
                seat: Some(sim::SeatId(0)),
            });
            core::with(|core| *core = c);
            let mut app = phone(Vec2::new(667., 375.), safe);
            for _ in 0..4 {
                app.update();
            }
            // The first drawing shortens the map's name. Any news from the room, such as the time of
            // its connection, writes it in full.
            for rtt_ms in [71, 28] {
                core::with(|c| {
                    let net = TransportState::Relay { rtt_ms };
                    c.shell.model.update(UiAction::Transport(net));
                });
                app.update();
                app.update();
            }
            one_line(&mut app, &[w.name], map_name);
            // Neither over its arrow nor out of its frame.
            let field = core::with(|c| c.bounds[&ids::SELECT_LOBBY_PLAY_STYLE.id()]);
            let mut parts = app.world_mut().query::<(
                &Text,
                &bevy::text::TextLayoutInfo,
                &bevy::ui::UiGlobalTransform,
            )>();
            let span = |x: f32, w: f32| (x - w / 2., x + w / 2.);
            let inside: Vec<_> = (parts.iter(app.world()))
                .filter(|(_, _, at)| {
                    let (x, y) = (at.translation.x as i32, at.translation.y as i32);
                    x > field.x && x < field.x + field.w && y > field.y && y < field.y + field.h
                })
                .map(|(t, info, at)| (t.0.clone(), span(at.translation.x, info.size.x)))
                .collect();
            let of = |want: &str| {
                inside
                    .iter()
                    .find(|(t, _)| t == want)
                    .expect("in the field")
                    .1
            };
            assert!(
                of(w.name).1 + 2. <= of("v").0,
                "{map_name}: {inside:?} {field:?}"
            );
            assert!(
                of("v").1 <= (field.x + field.w) as f32,
                "{inside:?} {field:?}"
            );
        }
    }
}

/// Play Style and the map share a row of the lobby's narrow column. With the longest map names beside them the map's box
/// stood 6 px past the column at 640x360 with cutouts.
/// Who is away, and whom Start Match waits for, with the longest names there are.
#[test]
fn the_lobby_shows_in_full_who_is_away() {
    use bevy::text::TextLayoutInfo;
    use bevy::ui::CalculatedClip;
    let mut wrong = Vec::new();
    for (size, side, layout) in [
        (Vec2::new(568., 320.), 0., LayoutMode::CompactTouch),
        (Vec2::new(640., 360.), 59., LayoutMode::CompactTouch),
        (Vec2::new(800., 360.), 44., LayoutMode::CompactTouch),
        (Vec2::new(1280., 720.), 0., LayoutMode::Desktop),
    ] {
        for (seat, away) in [
            (1, &[0][..]),
            (1, &[0, 2]),
            (1, &[0, 2, 3]),
            (0, &[1]),
            (0, &[1, 2]),
            (0, &[1, 2, 3]),
        ] {
            let mut c = core::Core::with_mode(Mode::Real);
            crate::play::tests::quick_duel(&mut c, 0);
            c.manual_clock = true;
            c.layout_override = Some(layout);
            let safe = SafeAreaInsets {
                left: side,
                right: side,
                bottom: if side > 0. { 16. } else { 0. },
                ..default()
            };
            c.safe_area = safe;
            let m = &mut c.shell.model;
            let mut lobby = Box::new(m.room().unwrap().lobby.clone());
            lobby.started = false;
            let one = lobby.seats[0].clone();
            lobby.seats = (0..4)
                .map(|i| proto::LobbySeat {
                    name: "W".repeat(16),
                    kind: proto::SeatKind::Human,
                    team: sim::TeamId(i as u8),
                    ready: true,
                    owner: (!away.contains(&i)).then_some(proto::ConnId(i as u16 + 1)),
                    level_ack: proto::LevelAck::Ok,
                    ..one.clone()
                })
                .collect();
            m.update(UiAction::RoomJoined {
                lobby,
                seat: Some(sim::SeatId(seat)),
            });
            m.update(UiAction::Transport(TransportState::Relay { rtt_ms: 268 }));
            core::with(|core| *core = c);
            let mut app = phone(size, safe);
            for _ in 0..4 {
                app.update();
            }
            let snap = core::with(|c| c.shell.snapshot());
            let badge = ids::BADGE_LOBBY_PEER_DROPPED.id();
            let error = ids::ERR_LOBBY_CANNOT_START.id();
            // Guests have the notice, and the host has the reason.
            let said = if seat == 0 {
                assert!(!snap.nodes.contains_key(&badge));
                let why = snap.nodes[&error].error_text.clone();
                [(error, why.expect("a reason"))]
            } else {
                [(badge.clone(), snap.nodes[&badge].label.clone())]
            };
            let bounds = core::with(|c| c.bounds.clone());
            let mut texts = (app.world_mut()).query::<(
                &Text,
                &ComputedNode,
                &UiGlobalTransform,
                &TextLayoutInfo,
                Option<&CalculatedClip>,
            )>();
            for (id, words) in said {
                let mut say = |what: String| {
                    wrong.push(format!(
                        "{size} seat {seat} away {away:?} {words:?}: {what}"
                    ));
                };
                let found = texts.iter(app.world()).find(|(t, ..)| t.0.contains(&words));
                let Some((_, node, at, info, clip)) = found else {
                    say("not to be read".into());
                    continue;
                };
                let field = Rect::from_center_size(at.translation, node.size());
                if info.size.y > field.height() + 1. || info.size.x > field.width() + 8. {
                    say(format!("{:?} in a field of {:?}", info.size, field.size()));
                }
                let screen = Rect::new(side, 0., size.x - side, size.y);
                for p in [field.min + 1., field.max - 1.] {
                    if !screen.contains(p) || clip.is_some_and(|c| !c.contains_point(p)) {
                        say(format!("{field:?} is cut off"));
                    }
                }
                let line = ui::Rect {
                    x: field.min.x as i32,
                    y: field.min.y as i32,
                    w: field.width() as i32,
                    h: field.height() as i32,
                };
                for (other, b) in &bounds {
                    let button = ["btn.", "select."]
                        .iter()
                        .any(|p| other.as_str().starts_with(p));
                    if *other != id && button && b.w > 0 && overlap(line, *b) {
                        say(format!("over {}", other.as_str()));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// "You are the host now" lies over buttons on a small phone, just when the new host wants to press one.
#[test]
fn a_press_through_a_notice_reaches_the_button_below() {
    let size = Vec2::new(568., 320.);
    let mut c = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut c, 0);
    c.manual_clock = true;
    c.layout_override = Some(LayoutMode::CompactTouch);
    let m = &mut c.shell.model;
    let mut lobby = m.room().unwrap().lobby.clone();
    lobby.started = false;
    for (i, name) in ["Mara", "Ben"].into_iter().enumerate() {
        lobby.seats[i].name = name.into();
        lobby.seats[i].kind = proto::SeatKind::Human;
        lobby.seats[i].owner = (i == 1).then_some(proto::ConnId(2));
    }
    m.update(UiAction::RoomJoined {
        lobby: Box::new(lobby.clone()),
        seat: Some(sim::SeatId(1)),
    });
    lobby.admin = sim::SeatId(1);
    m.update(UiAction::LobbyChanged(Box::new(lobby)));
    core::with(|slot| *slot = c);
    let mut app = phone(size, default());
    app.init_resource::<super::tooltip::TooltipState>()
        .init_resource::<crate::input::InputGate>()
        .add_systems(
            PreUpdate,
            super::input::pointer_and_keys.after(bevy::input::InputSystems),
        );
    // Buttons whose meaning has just changed rest for a moment.
    core::with(|c| c.tick(700));
    for _ in 0..4 {
        app.update();
    }
    let at = |id: ids::FixedId| core::with(|c| c.bounds[&id.id()]);
    let notice = at(ids::TOAST_LOBBY_HOST_LEFT);
    let under = |id: ids::FixedId| {
        let b = at(id);
        let (x0, y0) = (b.x.max(notice.x), b.y.max(notice.y));
        let (x1, y1) = (
            (b.x + b.w).min(notice.x + notice.w),
            (b.y + b.h).min(notice.y + notice.h),
        );
        assert!(
            x1 > x0 + 2 && y1 > y0 + 2,
            "{notice:?} isn't over {id:?} {b:?}"
        );
        Vec2::new((x0 + x1) as f32 / 2., (y0 + y1) as f32 / 2.)
    };
    for id in [ids::BTN_LOBBY_TOGGLE_READY, ids::BTN_LOBBY_OPEN_WARDROBE] {
        let hits = app.world().resource::<HitList>();
        let hit = hits.at(under(id)).map(|(_, h)| h.clone());
        assert_eq!(hit, Some(Hit::Node(id.id())), "{id:?}");
    }
    newcomer::press(&mut app, under(ids::BTN_LOBBY_OPEN_WARDROBE));
    let screen = core::with(|c| c.shell.snapshot().active_screen);
    assert_eq!(screen.as_str(), "screen.wardrobe");
}

#[test]
fn the_lobbys_map_box_ends_with_its_column() {
    let maps = (core::Core::with_mode(Mode::Real).shell.model).options(&ids::SELECT_LOBBY_MAP.id());
    assert!(maps.len() > 1);
    let mut wrong = Vec::new();
    for (size, side) in [
        (Vec2::new(568., 320.), 0.),
        (Vec2::new(640., 360.), 44.),
        (Vec2::new(640., 360.), 59.),
        (Vec2::new(667., 375.), 44.),
    ] {
        let safe = SafeAreaInsets {
            top: 0.,
            right: side,
            bottom: 16.,
            left: side,
        };
        for w in &ui::model::live_mode::WORDS {
            for (map, (map_name, _)) in maps.iter().enumerate() {
                let mut c = core::Core::with_mode(Mode::Real);
                crate::play::tests::quick_duel(&mut c, map);
                c.manual_clock = true;
                c.layout_override = Some(LayoutMode::CompactTouch);
                c.safe_area = safe;
                let m = &mut c.shell.model;
                let mut lobby = Box::new(m.room().unwrap().lobby.clone());
                lobby.started = false;
                w.mode.set(&mut lobby.config);
                m.update(UiAction::RoomJoined {
                    lobby,
                    seat: Some(sim::SeatId(0)),
                });
                core::with(|core| *core = c);
                let mut app = phone(size, safe);
                for _ in 0..4 {
                    app.update();
                }
                // Any news from the room writes the map's name in full for a moment.
                for rtt_ms in [71, 28] {
                    core::with(|c| {
                        let net = TransportState::Relay { rtt_ms };
                        c.shell.model.update(UiAction::Transport(net));
                    });
                    app.update();
                    app.update();
                    let (column, map) = core::with(|c| {
                        let at = |id: ids::FixedId| c.bounds[&id.id()];
                        (at(ids::BTN_LOBBY_TOGGLE_RULES), at(ids::SELECT_LOBBY_MAP))
                    });
                    let past = map.x + map.w - (column.x + column.w);
                    if past > 1 {
                        wrong.push(format!("{size} cut {side} {} {map_name}: {past}", w.name));
                    }
                }
            }
        }
    }
    wrong.dedup();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Both ways to play a Live Trial stand in the lists with a line about each, whole and within
/// reach of a finger, and the chosen one is named in the room.
#[test]
fn the_live_modes_can_be_read_and_tapped() {
    use bevy::text::TextLayoutInfo;
    use bevy::ui::UiGlobalTransform;
    use ui::model::live_mode::{WORDS, note};
    let cutout = SafeAreaInsets {
        top: 0.,
        right: 44.,
        bottom: 16.,
        left: 44.,
    };
    for (size, layout, safe) in [
        (Vec2::new(667., 375.), LayoutMode::CompactTouch, cutout),
        (Vec2::new(844., 390.), LayoutMode::CompactTouch, cutout),
        (Vec2::new(1280., 720.), LayoutMode::Desktop, default()),
    ] {
        for lobby in [false, true] {
            let mut c = core::Core::with_mode(Mode::Real);
            crate::play::tests::quick_duel(&mut c, 0);
            let mut room = c.shell.model.room().unwrap().lobby.clone();
            room.started = false;
            WORDS[1].mode.set(&mut room.config);
            let mut c = core::Core::with_mode(Mode::Stub);
            ui::shell::Storage::save(&mut c.shell.storage, ui::model::keys::DISPLAY_NAME, b"Ada");
            c.manual_clock = true;
            c.layout_override = Some(layout);
            let m = &mut c.shell.model;
            let select = if lobby {
                m.update(UiAction::RoomJoined {
                    lobby: Box::new(room),
                    seat: Some(sim::SeatId(0)),
                });
                ids::SELECT_LOBBY_PLAY_STYLE.id()
            } else {
                for id in [ids::STATION_HUB_SIMULATOR, ids::BTN_TITLE_CREATE_ROOM] {
                    m.update(UiAction::Click(id.id()));
                }
                m.update(UiAction::Select {
                    id: ids::SELECT_CREATE_MODE.id(),
                    option: WORDS[1].name.into(),
                });
                ids::SELECT_CREATE_MODE.id()
            };
            core::with(|core| *core = c);
            let mut app = phone(size, safe);
            for _ in 0..3 {
                app.update();
            }
            let what = format!("{size} {select}");
            let whole = |app: &mut App, wanted: &str| {
                let mut texts =
                    app.world_mut()
                        .query::<(&Text, &ComputedNode, &UiGlobalTransform, &TextLayoutInfo)>();
                let found = texts.iter(app.world()).find(|(t, ..)| t.0 == wanted);
                let (_, node, at, info) = found.unwrap_or_else(|| panic!("{what}: no {wanted:?}"));
                let (min, max) = (
                    at.translation - node.size() / 2.,
                    at.translation + node.size() / 2.,
                );
                assert!(
                    info.size.x <= node.size().x + 1.,
                    "{what}: {wanted:?} is cut"
                );
                assert!(
                    min.x >= safe.left
                        && max.x <= size.x - safe.right
                        && min.y >= 0.
                        && max.y <= size.y,
                    "{what}: {wanted:?} at {min} {max}"
                );
            };
            whole(&mut app, WORDS[1].name);
            if !lobby {
                whole(&mut app, WORDS[1].line);
                let bounds = core::with(|c| c.bounds.clone());
                for id in [ids::BTN_CREATE_CONFIRM, ids::BTN_CREATE_CANCEL] {
                    let b = bounds[&id.id()];
                    assert!(b.y + b.h <= size.y as i32, "{what}: {id:?} {b:?}");
                }
            }
            core::with(|c| {
                c.open_select = Some(select.clone());
                c.synced = false;
            });
            for _ in 0..4 {
                app.update();
            }
            let options = core::with(|c| c.options.get(&select).cloned()).unwrap_or_default();
            for w in &WORDS {
                let o = options.iter().find(|o| o.label == w.name);
                let r = o
                    .and_then(|o| o.rect)
                    .unwrap_or_else(|| panic!("{what}: {}", w.name));
                assert!(r.y >= 0 && r.y + r.h <= size.y as i32, "{what} {r:?}");
                assert!(layout == LayoutMode::Desktop || r.h >= 44, "{what} {r:?}");
            }
            for o in &options {
                whole(
                    &mut app,
                    note(select.as_str(), &o.label).expect("every way has its line"),
                );
            }
        }
    }
}

/// The status of every friend stays whole beside the longest name and the leader's buttons.
#[test]
fn a_long_name_gives_way_to_the_word_in_the_party_window() {
    use bevy::text::TextLayoutInfo;
    use bevy::ui::UiGlobalTransform;
    use proto::Presence::*;
    use ui::model::status::Status;
    let doing = [
        InLab,
        InPractice,
        InPractice,
        Watching,
        InMatch,
        AtStation(1),
        ReadingSummary,
        Away,
    ];
    let members: Vec<_> = (1..)
        .zip(doing)
        .map(|(i, presence)| proto::PartyMember {
            id: proto::MemberId(i),
            name: "W".repeat(16),
            online: presence != Away,
            presence,
        })
        .collect();
    let state = proto::PartyState {
        code: proto::PartyCode("23456789ABCDE".into()),
        leader: proto::MemberId(1),
        members: members.clone(),
        open: true,
        members_can_launch: true,
        lab: None,
        practice: None,
        game: None,
        watchable: false,
        live_watch: None,
    };
    for (size, layout) in [
        (Vec2::new(667., 375.), LayoutMode::CompactTouch),
        (Vec2::new(844., 390.), LayoutMode::CompactTouch),
        (Vec2::new(1280., 720.), LayoutMode::Desktop),
        (Vec2::new(1024., 600.), LayoutMode::Desktop),
    ] {
        let phone_size = layout == LayoutMode::CompactTouch;
        let mut c = core::Core::with_mode(Mode::Stub);
        ui::shell::Storage::save(&mut c.shell.storage, ui::model::keys::DISPLAY_NAME, b"Ada");
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.shell
            .model
            .update(UiAction::Party(ui::PartyUiEvent::Welcome {
                member_id: proto::MemberId(1),
                state: Box::new(state.clone()),
            }));
        for id in [ids::STATION_HUB_SIMULATOR, ids::BTN_PARTY_OPEN] {
            c.shell.model.update(UiAction::Click(id.id()));
        }
        core::with(|core| *core = c);
        let safe = if phone_size {
            SafeAreaInsets {
                top: 0.,
                right: 44.,
                bottom: 16.,
                left: 44.,
            }
        } else {
            SafeAreaInsets::default()
        };
        let mut app = phone(size, safe);
        for _ in 0..4 {
            app.update();
        }
        // `bounds` leaves out what the window's scrolling cuts, such as a list of eight.
        let rect = |node: &ComputedNode, at: &UiGlobalTransform| {
            let corner = at.translation - node.size() / 2.;
            ui::Rect {
                x: corner.x as i32,
                y: corner.y as i32,
                w: node.size().x as i32,
                h: node.size().y as i32,
            }
        };
        let mut tagged = (app.world_mut()).query::<(&QaTag, &ComputedNode, &UiGlobalTransform)>();
        let bounds: BTreeMap<_, _> = tagged
            .iter(app.world())
            .map(|(tag, node, at)| (tag.0.clone(), rect(node, at)))
            .collect();
        let list = bounds[&ids::LIST_PARTY_MEMBERS.id()];
        let join = bounds[&ids::BTN_PARTY_JOIN_PRACTICE.id()];
        assert!(!phone_size || join.h >= 44, "{size} {join:?}");
        // On a phone the visible part of the list still says the full sentences.
        let targets = &app.world().resource::<tooltip::TooltipTargets>().0;
        let list_id = ids::LIST_PARTY_MEMBERS.id();
        let read_out = |t: &&(Rect, u8, QaId)| t.2 == list_id && t.1 == view::LAYER_MODAL.0;
        let shown = targets.iter().find(read_out).map(|t| t.0);
        assert_eq!(shown.is_some(), phone_size, "{size}");
        assert!(shown.is_none_or(|r| r.height() >= 44. && r.max.y <= size.y));
        // Eight friends once pushed these through the bottom of the window.
        let window = bounds[&ids::MODAL_PARTY.id()];
        assert!(window.y >= 0 && window.y + window.h <= size.y as i32);
        for id in [ids::BTN_PARTY_CLOSE, ids::BTN_PARTY_LEAVE] {
            let b = bounds[&id.id()];
            let below = window.y + window.h - (b.y + b.h);
            assert!(below >= 6, "{size} {id:?} ends {below} px above the frame");
            if size.y == 720. {
                let last = bounds[&ids::TOGGLE_PARTY_OPEN.id()];
                assert!(last.y + last.h <= b.y, "{size} {last:?} {id:?} {b:?}");
            }
        }
        let mut texts = app
            .world_mut()
            .query::<(&Text, &ComputedNode, &UiGlobalTransform, &TextLayoutInfo)>();
        let mut found: Vec<(String, ui::Rect)> = texts
            .iter(app.world())
            .filter(|(_, node, ..)| node.size().x > 0.)
            .map(|(text, node, at, info)| {
                let whole = info.size.x <= node.size().x + 1.;
                assert!(whole, "{size} {:?} is cut", text.0);
                (text.0.clone(), rect(node, at))
            })
            .filter(|(_, r)| overlap(*r, list))
            .collect();
        found.sort_by_key(|(_, r)| r.y);
        for (i, m) in members.iter().enumerate() {
            let want = if i == 1 {
                "Practice · join in"
            } else {
                Status::of(m).word()
            };
            let at = found.iter().position(|(text, _)| text == want);
            let (_, word) = found.remove(at.unwrap_or_else(|| panic!("{size} no {want}")));
            assert!(word.x + word.w <= list.x + list.w, "{size} {want} {word:?}");
            for family in [ids::BTN_PARTY_PROMOTE, ids::BTN_PARTY_KICK] {
                if let Some(b) = family.at(i as u16).and_then(|id| bounds.get(&id)) {
                    assert!(!overlap(word, *b), "{size} {want} {word:?} {b:?}");
                    assert!(b.x + b.w <= list.x + list.w, "{size} {b:?} {list:?}");
                }
            }
            for (text, r) in &found {
                assert!(!overlap(word, *r), "{size} {want} over {text}");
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

/// Nothing else stands in Feedback's corner while a viewer catches up, and the corner was left out.
#[test]
fn feedback_stays_while_a_viewer_catches_up() {
    for (size, layout) in [
        (Vec2::new(667., 375.), LayoutMode::CompactTouch),
        (Vec2::new(1280., 720.), LayoutMode::Desktop),
    ] {
        let mut core = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut core, 0);
        core.manual_clock = true;
        core.layout_override = Some(layout);
        let model = &mut core.shell.model;
        let mut lobby = Box::new(model.room().unwrap().lobby.clone());
        lobby.config.mode = sim::MatchMode::Live;
        let mut facts = Box::new(model.hud_facts().clone());
        facts.phase = Some(sim::TurnPhase::Sandbox);
        facts.live = Some(HudLive {
            catch_up_percent: Some(35),
            syncing: true,
            ..Default::default()
        });
        model.update(UiAction::RoomJoined { lobby, seat: None });
        model.update(UiAction::HudFacts(facts));
        model.update(UiAction::Transport(TransportState::Relay { rtt_ms: 68 }));
        core::with(|c| *c = core);
        let mut app = phone(size, SafeAreaInsets::default());
        for _ in 0..3 {
            app.update();
        }
        // A running number stands in plain figures, not in the heading's old ones.
        let plain = app.world().resource::<Theme>().body_font_px(18.).font;
        let mut texts = app.world_mut().query::<(&Text, &TextFont)>();
        let shown = texts
            .iter(app.world())
            .find(|(t, _)| t.0 == "Catching up 35%");
        assert!(shown.is_some_and(|(_, font)| font.font == plain), "{size}");
        core::with(|c| {
            let banner = &c.shell.snapshot_arc().nodes[&ids::HUD_BANNER_TURN.id()];
            assert_eq!(banner.value.as_deref(), Some("Catching up 35%"));
            assert!(!c.bounds.contains_key(&ids::HUD_NET_TRANSPORT.id()));
            let feedback = c.bounds.get(&ids::BTN_FEEDBACK_OPEN.id());
            let b = feedback.unwrap_or_else(|| panic!("no Feedback at {size}"));
            assert!(b.w > 0 && b.x + b.w <= size.x as i32 && b.y >= 0);
            assert!(!overlap(*b, c.bounds[&ids::HUD_BANNER_TURN.id()]));
        });
    }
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
        (Some(36_000), None, false, None),
        (Some(3_000), Some(400), false, None),
        (Some(3_000), Some(480), false, Some(180)),
        (None, None, true, None),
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

/// "Dropping you in · 1s · tap to choose" broke "Lava in 0:46" and "1 life" in two on the smallest phone.
/// The moments follow each other in one running page, because most of these texts change without a rebuild.
#[test]
fn the_top_bar_of_a_live_trial_stays_on_one_line() {
    let sizes = [
        (640., 360.),
        (667., 375.),
        (740., 360.),
        (800., 360.),
        (844., 390.),
        (932., 430.),
    ];
    let mut screens: Vec<_> = (sizes.iter())
        .flat_map(|&(w, h)| {
            [0., 44., 59.].map(|side| (Vec2::new(w, h), side, LayoutMode::CompactTouch))
        })
        .collect();
    screens.push((Vec2::new(1280., 720.), 0., LayoutMode::Desktop));
    let playing = HudLive {
        lives: 3,
        sudden_death_in: Some(142 * sim::TICKS_PER_SECOND),
        ..Default::default()
    };
    let lava = |seconds: u32| HudLive {
        sudden_death_in: Some(seconds * sim::TICKS_PER_SECOND),
        ..playing
    };
    let down = |down_ticks, dropping_in| HudLive {
        down_ticks: Some(down_ticks),
        dropping_in,
        ..playing
    };
    let syncing = HudLive {
        syncing: true,
        ..playing
    };
    let catching = |percent| HudLive {
        catch_up_percent: Some(percent),
        ..syncing
    };
    let picks = sim::RESPAWN_PICK_TICKS;
    // Live facts, the final tide, wind.
    let watched = [
        (catching(0), false, -88),
        (catching(99), false, -88),
        (catching(100), false, -88),
        (syncing, false, -88),
        (lava(600), false, -88),
        (lava(71), false, 11),
        (lava(600), false, 0),
        (playing, true, 100),
    ];
    let played = [
        (
            HudLive {
                shield_ticks: 60,
                ..lava(600)
            },
            false,
            -88,
        ),
        (
            HudLive {
                sudden_death_in: None,
                sudden_death: true,
                ..playing
            },
            false,
            -88,
        ),
        (
            HudLive {
                lives: 0,
                ..playing
            },
            false,
            -88,
        ),
        (down(picks + 60, None), false, -88),
        (down(picks, None), false, -88),
        (down(picks, None), true, -88),
        (
            HudLive {
                syncing: true,
                ..down(picks, None)
            },
            false,
            -88,
        ),
        (down(400, Some(180)), false, -88),
        (down(400, Some(180)), true, -88),
        (down(300, Some(0)), false, -88),
        (playing, false, -88),
    ];
    let mut faults = Vec::new();
    for (size, side, layout) in screens {
        let safe = SafeAreaInsets {
            top: 0.,
            right: side,
            bottom: if side > 0. { 16. } else { 0. },
            left: side,
        };
        for seat in [Some(sim::SeatId(0)), None] {
            let mut c = core::Core::with_mode(Mode::Real);
            crate::play::tests::quick_duel(&mut c, 0);
            c.manual_clock = true;
            c.layout_override = Some(layout);
            let m = &mut c.shell.model;
            let mut lobby = Box::new(m.room().unwrap().lobby.clone());
            // The mode with the longest name.
            (ui::model::live_mode::WORDS.iter())
                .max_by_key(|w| w.name.chars().count())
                .unwrap()
                .mode
                .set(&mut lobby.config);
            m.update(UiAction::RoomJoined { lobby, seat });
            let start = m.hud_facts().clone();
            core::with(|core| *core = c);
            let mut app = phone(size, safe);
            // Nobody asks a viewer for a place.
            let own = if seat.is_some() { &played[..] } else { &[] };
            for &(live, full_tide, wind_pct) in watched.iter().chain(own) {
                let mut facts = Box::new(start.clone());
                facts.phase = Some(sim::TurnPhase::Sandbox);
                facts.active_seat = Some(sim::SeatId(0));
                facts.wind_pct = wind_pct;
                facts.full_tide = full_tide;
                facts.live = Some(live);
                core::with(|c| c.shell.model.update(UiAction::HudFacts(facts)));
                for _ in 0..4 {
                    app.update();
                }
                let (snap, bounds) = core::with(|c| (c.shell.snapshot_arc(), c.bounds.clone()));
                // In the order in which they stay.
                let parts = [
                    ids::HUD_BANNER_TURN,
                    ids::HUD_TIMER_TURN,
                    ids::HUD_WIND_VANE,
                    ids::HUD_ROUND_COUNTER,
                ]
                .map(|id| id.id());
                let parts: Vec<_> = (parts.iter())
                    .filter(|id| snap.nodes.contains_key(*id))
                    .collect();
                let text = |id: &QaId| snap.nodes[id].value.clone().unwrap_or_default();
                let who = if seat.is_some() { "player" } else { "viewer" };
                let what = format!(
                    "{size} cutouts {side} {who} {:?}",
                    parts.iter().map(|id| text(id)).collect::<Vec<_>>()
                );
                let shown: Vec<_> = (parts.iter())
                    .filter_map(|id| bounds.get(*id).map(|b| (*id, *b)))
                    .collect();
                assert!(!shown.is_empty(), "{what}");
                if shown.iter().zip(&parts).any(|((id, _), part)| id != part) {
                    faults.push(format!("{what} shows {shown:?}"));
                }
                let right = shown.iter().map(|(_, b)| b.x + b.w).max().unwrap() as f32;
                let left = shown.iter().map(|(_, b)| b.x).min().unwrap() as f32;
                let beside = 160. + if seat.is_some() { 156. } else { 88. };
                let edges = if full_tide { 16. } else { 14. };
                let free = size.x - 2. * side - beside - (right - left) - edges;
                if layout == LayoutMode::Desktop {
                    if shown.len() < parts.len() {
                        faults.push(format!("{what} hides something on a desktop"));
                    }
                } else if free < 0. {
                    faults.push(format!("{what} is {free} too wide"));
                } else if let Some(next) = parts.get(shown.len()) {
                    // Nothing gives way without need. These are generous widths of the first one missing. "3 lives"
                    // needs 45 px with its divider. The bar also keeps up to 11 px for wider digits than "1:11" and "0.11".
                    let need = match text(next).as_str() {
                        "LAVA" => 45.,
                        "SD" => 85.,
                        "—" => 25.,
                        clock if clock.contains(':') => 90.,
                        _ => 60.,
                    };
                    if free > need {
                        faults.push(format!("{what} has {free} free and hides {next:?}"));
                    }
                }
                let mut texts = app
                    .world_mut()
                    .query::<(&Text, &bevy::text::TextLayoutInfo, &Bind)>();
                for (text, info, bind) in texts.iter(app.world()) {
                    if shown.iter().any(|(id, _)| **id == bind.id)
                        && info.glyphs.iter().any(|g| g.line_index > 0)
                    {
                        faults.push(format!("{what} breaks {:?}", text.0));
                    }
                }
                for (id, b) in &shown {
                    for (other, o) in &bounds {
                        let list = other.as_str().starts_with("hud.artificer.");
                        let button =
                            [ids::BTN_FEEDBACK_OPEN.id(), ids::BTN_HUD_PAUSE.id()].contains(other);
                        if (list || button) && overlap(*b, *o) {
                            faults.push(format!("{what}: {id:?} {b:?} lies on {other:?} {o:?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(
        faults.is_empty(),
        "{} faults:\n{}",
        faults.len(),
        faults.join("\n")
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
        Vec2::new(568., 320.),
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
            let other = [
                "SUDDEN DEATH — LAVA TIDE RISING!",
                "SUDDEN DEATH!",
                crate::play::FINAL_TIDE_ALERT,
            ];
            for text in crate::scene::ROUND_FORECASTS
                .into_iter()
                .chain(crate::scene::LIVE_FORECASTS)
                .chain(other.into_iter().filter(|_| size.x >= 640.))
            {
                let mut facts = playing.clone();
                if !text.starts_with("Next round: ") {
                    facts.phase = Some(sim::TurnPhase::Sandbox);
                    facts.live = Some(HudLive {
                        lives: 3,
                        sudden_death: true,
                        ..Default::default()
                    });
                } else {
                    facts.phase = Some(sim::TurnPhase::TurnIntro);
                    facts.live = None;
                }
                facts.callout = Some(text.into());
                core::with(|c| c.shell.model.update(UiAction::HudFacts(Box::new(facts))));
                for _ in 0..3 {
                    app.update();
                }
                let plate = core::with(|c| c.bounds[&ids::HUD_TOAST_CALLOUT.id()]);
                let what = format!("{text} at {size}, safe {}: {plate:?}", safe.left);
                let mut labels = app
                    .world_mut()
                    .query::<(&Text, &bevy::text::TextLayoutInfo)>();
                let displayed = super::view::display_case(text);
                let (_, info) = labels
                    .iter(app.world())
                    .find(|(label, _)| label.0 == displayed)
                    .unwrap_or_else(|| panic!("missing {what}"));
                assert!(
                    !info.glyphs.is_empty() && info.glyphs.iter().all(|g| g.line_index == 0),
                    "{what}"
                );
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

#[test]
fn a_live_wait_and_a_turn_wait_share_the_cooling_frame_and_clock() {
    let mut c = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut c, 0);
    c.manual_clock = true;
    let base = c.shell.model.hud_facts().clone();
    core::with(|core| *core = c);
    for (width, height, side, layout) in [
        (667., 375., 0., LayoutMode::CompactTouch),
        (667., 375., 44., LayoutMode::CompactTouch),
        (640., 360., 59., LayoutMode::CompactTouch),
        (568., 320., 44., LayoutMode::CompactTouch),
        (568., 320., 59., LayoutMode::CompactTouch),
        (844., 390., 0., LayoutMode::CompactTouch),
        (1280., 720., 0., LayoutMode::Desktop),
    ] {
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            ..default()
        };
        core::with(|c| {
            c.layout_override = Some(layout);
            c.safe_area = safe;
            c.synced = false;
        });
        let mut app = phone(Vec2::new(width, height), safe);
        for live in [true, false] {
            let mut f = base.clone();
            f.phase = Some(if live {
                sim::TurnPhase::Sandbox
            } else {
                sim::TurnPhase::Action
            });
            f.live = live.then_some(HudLive {
                lives: 3,
                ..default()
            });
            f.spell_cooldowns = [1, 3, 0, 0, 0, if live { 60 } else { 5 }, 0];
            f.swift_cooldown = 2;
            f.swift_used = false;
            core::with(|c| c.shell.model.update(UiAction::HudFacts(Box::new(f))));
            for _ in 0..3 {
                app.update();
            }
            let world = app.world_mut();
            let mut tags = world.query::<(Entity, &view::QaTag)>();
            let t = world.resource::<Theme>();
            let cooling = t.metal.plate(metalwork::Finish::Cooling).image;
            let rect = |e| {
                rect_of(
                    world.get::<ComputedNode>(e).unwrap(),
                    world.get::<UiGlobalTransform>(e).unwrap(),
                )
            };
            for (id, turns, seconds) in [
                (ids::BTN_HUD_SPELL.at(0).unwrap(), "1", "1s"),
                (ids::BTN_HUD_SPELL.at(1).unwrap(), "3", "3s"),
                (ids::BTN_HUD_SPELL.at(5).unwrap(), "5", "60s"),
                (ids::BTN_HUD_UTILITY.id(), "2", "2s"),
            ] {
                let (tile, _) = tags.iter(world).find(|(_, tag)| tag.0 == id).unwrap();
                let what = format!("{width} cut {side} {id} live={live}");
                assert_eq!(
                    world.get::<ImageNode>(tile).unwrap().image,
                    cooling,
                    "{what}"
                );
                let expected = if live { seconds } else { turns };
                let mut todo = vec![tile];
                let (mut clock, mut label) = (None, None);
                while let Some(e) = todo.pop() {
                    if let Some(children) = world.get::<Children>(e) {
                        todo.extend(children.iter());
                    }
                    if world
                        .get::<ImageNode>(e)
                        .is_some_and(|img| img.image == t.small_clock)
                    {
                        clock = Some(rect(e));
                    }
                    if world.get::<Text>(e).is_some_and(|text| text.0 == expected) {
                        label = Some(rect(e));
                    }
                }
                let (clock, label) = (clock.expect(&what), label.expect(&what));
                assert!(
                    clock.intersect(label).is_empty(),
                    "{what}: clock over {label:?}"
                );
                for r in [clock, label] {
                    assert!(
                        rect(tile).contains(r.min) && rect(tile).contains(r.max),
                        "{what}: {r:?} outside {:?}",
                        rect(tile)
                    );
                }
            }
        }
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
                    // A short tile and the full selected name must both
                    // fit. Measure the actual laid-out text before clipping.
                    let full = crate::play::real_catalog().display_spell_name(preset, spell);
                    assert!(!full.is_empty(), "{at}");
                    let check = |e: Entity| {
                        let text = world.get::<Text>(e).unwrap();
                        let info = world.get::<bevy::text::TextLayoutInfo>(e).unwrap();
                        assert!(
                            info.size.x <= rect(e).width() + 1.
                                && info.size.y <= rect(e).height() + 1.,
                            "{at}: {:?} needs {:?} inside {:?}",
                            text.0,
                            info.size,
                            rect(e)
                        );
                        &text.0
                    };
                    let caption = world
                        .get::<Children>(plate)
                        .unwrap()
                        .iter()
                        .find(|e| world.get::<Text>(*e).is_some())
                        .unwrap();
                    assert!(
                        check(caption).contains(full.as_str()),
                        "{at}: {}",
                        check(caption)
                    );
                    let socket = ids::BTN_HUD_SPELL.at(u16::from(spell)).unwrap();
                    let text = texts
                        .iter(world)
                        .find_map(|(e, _)| {
                            let parent = world.get::<ChildOf>(e)?.parent();
                            (world.get::<view::QaTag>(parent)?.0 == socket).then_some(e)
                        })
                        .unwrap_or_else(|| panic!("{at}: missing tile"));
                    let label = check(text);
                    assert!((1..=2).contains(&label.lines().count()), "{at}: {label}");
                    let tile = rect(world.get::<ChildOf>(text).unwrap().parent());
                    let gap = tile.max.y - rect(text).max.y;
                    if label.contains('\n') {
                        assert!(gap >= 5., "{at}: {label:?} only {gap}px above the trim");
                    } else {
                        // The one-line name remains centred with its 24 px socket and 1 px gap.
                        assert!(
                            (rect(text).center().y - tile.center().y - 12.5).abs() <= 1.,
                            "{at}: moved {label}"
                        );
                    }
                    assert!(
                        label.starts_with(full.chars().next().unwrap()),
                        "{at}: {label}"
                    );
                    if full == "Eye of the Storm" || full == "Steam Engine" {
                        assert!(
                            label.contains(full.split_whitespace().next_back().unwrap()),
                            "{at}: {label}"
                        );
                    }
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

/// With cutouts at both sides, Save stood beyond the edge of phones up to 750 px wide.
#[test]
fn back_and_save_stay_on_every_phone_and_no_tool_gets_lost() {
    let tools = [
        (ids::BTN_CRAFT_COMBOS, "Combos"),
        (ids::BTN_CRAFT_EXPORT, "Export"),
        (ids::BTN_CRAFT_IMPORT, "Import"),
        (ids::BTN_CRAFT_TESTBOX_RESET, "Reset"),
    ];
    let more = ids::SELECT_CRAFT_MORE.id();
    let mut faults = vec![];
    let mut folded = 0;
    for side in [0., 34., 44., 59.] {
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            ..default()
        };
        for width in (640..=850).step_by(10) {
            let mut core = core::Core::with_mode(Mode::Real);
            core.manual_clock = true;
            core.layout_override = Some(LayoutMode::CompactTouch);
            core.safe_area = safe;
            core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
            core::with(|c| *c = core);
            let mut app = phone(Vec2::new(width as f32, 375.), safe);
            for _ in 0..3 {
                app.update();
            }
            core::with(|c| {
                let snap = c.shell.snapshot_arc();
                let row: Vec<_> = (c.bounds.iter())
                    .filter(|(id, b)| b.y < 50 && b.h <= 60 && snap.nodes[*id].role != Role::Screen)
                    .collect();
                let (left, right) = (side as i32, width - side as i32);
                for (k, (id, a)) in row.iter().enumerate() {
                    if a.x < left || a.x + a.w > right || a.w < 44 || a.h < 44 {
                        faults.push(format!("{width} with {side}: {id} {a:?}"));
                    }
                    for (other, b) in &row[..k] {
                        if overlap(**a, **b) {
                            faults.push(format!("{width} with {side}: {id} covers {other}"));
                        }
                    }
                }
                for id in [ids::BTN_CRAFT_CANCEL, ids::BTN_CRAFT_SAVE_BACK] {
                    assert!(
                        row.iter().any(|(i, _)| **i == id.id()),
                        "{width} {side} {id:?}"
                    );
                }
                // All seven spells below it, whole and apart.
                for tab in ids::TAB_CRAFT_SPELL.all() {
                    let a = c.bounds[&tab];
                    if a.w < 44 || a.h < 44 || a.x < left || a.x + a.w > right {
                        faults.push(format!("{width} with {side}: {tab} {a:?}"));
                    }
                    for (other, b) in &c.bounds {
                        let around = snap.nodes[other].role == Role::Screen;
                        if *other != tab && !around && overlap(a, *b) {
                            faults.push(format!("{width} with {side}: {tab} and {other}"));
                        }
                    }
                }
                let list = c.shell.model.options(&more);
                assert_eq!(c.bounds.contains_key(&more), !list.is_empty());
                folded += usize::from(!list.is_empty());
                for (id, name) in &tools {
                    let drawn = c.bounds.contains_key(&id.id());
                    let listed = list.iter().any(|(o, _)| o == name);
                    assert!(
                        drawn != listed,
                        "{width} with {side}: {name} {drawn} {listed}"
                    );
                }
            });
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
    assert!(folded > 10, "no phone was narrow enough");
}

/// Widening the safe area can remove the control which owns a dropdown.
#[test]
fn toolbar_review_an_open_menu_does_not_outlive_its_button() {
    let mut c = core::Core::with_mode(Mode::Real);
    c.manual_clock = true;
    c.layout_override = Some(LayoutMode::CompactTouch);
    let side = SafeAreaInsets {
        left: 59.,
        right: 59.,
        ..default()
    };
    c.safe_area = side;
    c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
    core::with(|x| *x = c);
    let mut app = phone(Vec2::new(740., 360.), side);
    let more = ids::SELECT_CRAFT_MORE.id();
    for _ in 0..3 {
        app.update();
    }
    core::with(|c| {
        assert!(c.bounds.contains_key(&more));
        c.open_select = Some(more.clone());
        c.synced = false;
    });
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(core::with(|c| c.options[&more].len()), 3);
    app.insert_resource(SafeAreaInsets::default());
    for _ in 0..4 {
        app.update();
    }
    let root = |app: &mut App| {
        let world = app.world_mut();
        world
            .query_filtered::<Entity, With<UiRoot>>()
            .single(world)
            .unwrap()
    };
    let a = root(&mut app);
    app.update();
    let b = root(&mut app);
    let stale = core::with(|c| {
        assert!(!c.bounds.contains_key(&more));
        assert!(c.bounds.contains_key(&ids::BTN_CRAFT_SAVE_BACK.id()));
        c.open_select.clone()
    });
    app.insert_resource(side);
    for _ in 0..3 {
        app.update();
    }
    let returned = core::with(|c| c.options.get(&more).map_or(0, Vec::len));
    assert!(
        stale.is_none() && returned == 0 && a == b,
        "menu after widening {stale:?}, idle roots {a:?} then {b:?}, options reopened {returned}"
    );
}

#[test]
fn toolbar_review_exact_cutoffs_and_the_lobby_without_duel() {
    for lobby in [false, true] {
        for usable in [
            450, 480, 512, 522, 549, 550, 551, 552, 579, 622, 649, 650, 651, 719, 720, 779, 780,
            799, 800, 844,
        ] {
            // Side insets are capped at 64px. Use a real 568px window for
            // the two tightest layouts rather than asking for 95px insets.
            let width = if usable < 512 { 568 } else { usable.max(640) };
            let side = (width - usable) as f32 / 2.;
            let safe = SafeAreaInsets {
                left: side,
                right: side,
                ..default()
            };
            let mut c = core::Core::with_mode(Mode::Real);
            c.manual_clock = true;
            c.layout_override = Some(LayoutMode::CompactTouch);
            c.safe_area = safe;
            if lobby {
                c.act(UiAction::Click(ids::STATION_HUB_SIMULATOR.id()));
                c.act(UiAction::Click(ids::BTN_TITLE_QUICK_DUEL.id()));
                c.tick(16);
                c.act(UiAction::Click(ids::BTN_LOBBY_OPEN_CRAFT.id()));
            } else {
                c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
            }
            core::with(|x| *x = c);
            let mut app = phone(Vec2::new(width as f32, 360.), safe);
            for _ in 0..3 {
                app.update();
            }
            core::with(|c| {
                let at = format!("lobby={lobby}, usable={usable}");
                let more = ids::SELECT_CRAFT_MORE.id();
                let tools = c.shell.model.options(&more);
                assert_eq!(
                    c.bounds.contains_key(&ids::BTN_CRAFT_DUEL.id()),
                    !lobby,
                    "{at}"
                );
                assert_eq!(c.bounds.contains_key(&more), !tools.is_empty(), "{at}");
                for (id, label) in [
                    (ids::BTN_CRAFT_COMBOS, "Combos"),
                    (ids::BTN_CRAFT_IMPORT, "Import"),
                    (ids::BTN_CRAFT_EXPORT, "Export"),
                    (ids::BTN_CRAFT_TESTBOX_RESET, "Reset"),
                ] {
                    let count = tools.iter().filter(|(n, _)| n == label).count()
                        + usize::from(c.bounds.contains_key(&id.id()));
                    assert_eq!(count, 1, "{at} {label}");
                }
                for id in [ids::BTN_CRAFT_SAVE_BACK, ids::BTN_CRAFT_CANCEL] {
                    let a = c.bounds[&id.id()];
                    assert!(
                        a.x >= side.floor() as i32
                            && a.x + a.w <= width - side.floor() as i32
                            && a.w >= 44
                            && a.h >= 44,
                        "{at} {id:?} {a:?}"
                    );
                    for (other, b) in &c.bounds {
                        assert!(
                            *other == id.id()
                                || other.as_str().starts_with("screen.")
                                || !overlap(a, *b),
                            "{at} {id:?} {a:?} over {other} {b:?}"
                        );
                    }
                }
            });
        }
    }
}

/// One tap on a card only explained it, and what adds it stood in small print. The button lies over the
/// library, so it has to win the tap there, be large enough for a finger, and go with the explanation.
#[test]
fn the_explanation_of_a_card_has_an_add_button_that_takes_the_tap() {
    use super::tooltip::{TooltipState, setup as setup_tip, update as update_tip};
    let add = ids::BTN_CRAFT_ADD_RUNE.id();
    let cutout = SafeAreaInsets {
        left: 44.,
        right: 44.,
        ..default()
    };
    for (size, safe, layout) in [
        (Vec2::new(1280., 720.), default(), LayoutMode::Desktop),
        (Vec2::new(800., 360.), cutout, LayoutMode::CompactTouch),
        (Vec2::new(844., 390.), default(), LayoutMode::CompactTouch),
        (Vec2::new(667., 375.), cutout, LayoutMode::CompactTouch),
    ] {
        let compact = layout == LayoutMode::CompactTouch;
        let mut tried = 0;
        for name in ["ball", "element", "bounce", "split"] {
            let card = QaId::parse(&format!("card.craft.rune.{name}")).unwrap();
            let mut core = core::Core::with_mode(Mode::Real);
            core.manual_clock = true;
            core.layout_override = Some(layout);
            core.safe_area = safe;
            core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
            core.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
            core::with(|c| *c = core);
            let mut app = phone(size, safe);
            app.init_resource::<TooltipState>()
                .init_resource::<bevy::input::touch::Touches>()
                .add_systems(Update, update_tip.after(sync));
            app.world_mut().run_system_cached(setup_tip).unwrap();
            for _ in 0..3 {
                app.update();
            }
            assert!(!core::with(|c| c.bounds.contains_key(&add)));

            // On a short phone the lower cards wait below the edge of the library.
            if !core::with(|c| c.bounds.contains_key(&card)) {
                continue;
            }
            tried += 1;
            // What the first tap does (`RuneTaps::dispatch`).
            let (rect, tip) = core::with(|c| {
                let r = c.bounds[&card];
                let min = Vec2::new(r.x as f32, r.y as f32);
                let rect = Rect::from_corners(min, min + Vec2::new(r.w as f32, r.h as f32));
                let tip = c.shell.snapshot_arc().nodes[&card].tooltip.clone();
                (rect, tip.unwrap())
            });
            if compact {
                let mut state = app.world_mut().resource_mut::<TooltipState>();
                state.inspect_rune(card.clone(), rect, tip);
            }
            core::with(|c| c.act(UiAction::Inspect(Some(card.clone()))));
            for _ in 0..4 {
                app.update();
            }
            let what = format!("{name} at {size}");
            let r = core::with(|c| *c.bounds.get(&add).unwrap_or_else(|| panic!("{what}")));
            let least = if compact { 44 } else { 30 };
            assert!(r.w >= 90 && r.h >= least, "{what}: {r:?}");
            let (right, bottom) = (size.x - safe.right, size.y - safe.bottom);
            assert!(
                r.x as f32 >= safe.left
                    && r.y >= 0
                    && (r.x + r.w) as f32 <= right
                    && (r.y + r.h) as f32 <= bottom,
                "{what}: {r:?}"
            );
            let middle = Vec2::new((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
            let hits = app.world().resource::<HitList>();
            assert!(
                matches!(hits.at(middle), Some((_, Hit::Node(id))) if *id == add),
                "{what}"
            );

            core::with(|c| c.act(UiAction::Click(add.clone())));
            for _ in 0..3 {
                app.update();
            }
            assert!(!core::with(|c| c.bounds.contains_key(&add)), "{what}");
            let tips = app.world().resource::<HitList>();
            assert!(
                !matches!(tips.at(middle), Some((_, Hit::Node(id))) if *id == add),
                "{what}: an invisible button"
            );
        }
        assert!(tried >= 2, "{size}: {tried} cards");
    }
}

/// A second tap on a card puts the rune in and lets the player choose its material or variant at once. Add only
/// put it in.
#[test]
fn add_opens_the_choice_that_a_second_tap_on_the_card_opens() {
    let choice = |name: &str, by_add: bool| {
        let card = QaId::parse(&format!("card.craft.rune.{name}")).unwrap();
        let mut core = core::Core::with_mode(Mode::Real);
        core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        core.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        if by_add {
            core.act(UiAction::Inspect(Some(card)));
            assert_eq!(core.open_select, None, "{name}: only explained");
            core.act(UiAction::Click(ids::BTN_CRAFT_ADD_RUNE.id()));
        } else {
            core.act(UiAction::Click(card));
        }
        core.open_select
    };
    // Liquid is Water at first, which harms nobody. The choice of something else opens by itself.
    assert_eq!(
        choice("liquid", false),
        Some(ids::SELECT_CRAFT_MAT_PARAM.id())
    );
    let mut opened = 0;
    for name in [
        "ball",
        "liquid",
        "gas",
        "element",
        "bounce",
        "on_impact",
        "split",
    ] {
        let tapped = choice(name, false);
        opened += usize::from(tapped.is_some());
        assert_eq!(choice(name, true), tapped, "{name}");
    }
    assert!(opened > 0, "no rune here has a choice");
}

/// The explanation offers "Add, Enter". After Tab, Enter would have added another card.
#[test]
fn enter_adds_the_explained_card_or_nothing_is_offered() {
    let card = |name: &str| QaId::parse(&format!("card.craft.rune.{name}")).unwrap();
    let explained = || {
        let mut core = core::Core::with_mode(Mode::Real);
        core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        core.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        core.focus = Some(card("gas"));
        core.act(UiAction::Inspect(Some(card("gas"))));
        assert!(core.shell.model.asked_card().is_some());
        core
    };
    for (next, stays) in [
        (Some(card("line")), false),
        (Some(ids::BTN_CRAFT_SAVE_BACK.id()), false),
        (None, false),
        (Some(card("gas")), true),
        (Some(ids::BTN_CRAFT_ADD_RUNE.id()), true),
    ] {
        let mut core = explained();
        core.move_focus(next.clone());
        assert_eq!(core.shell.model.asked_card().is_some(), stays, "{next:?}");
        assert_eq!(core.focus, next);
    }
    let mut core = explained();
    core.act(UiAction::Key("Escape".into()));
    assert_eq!(core.shell.model.asked_card(), None);
    assert_eq!(core.focus, None, "Enter would add it unseen");
}

/// "Burning" and the red "!" each took a line of their own in a phone's list of two players, so the list grew
/// and everything under it jumped.
#[test]
fn a_status_and_a_warning_never_move_the_players_on_a_phone() {
    use sim::tables::StatusKind::*;
    let mut core = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut core, 0);
    core.manual_clock = true;
    core.layout_override = Some(LayoutMode::CompactTouch);
    let playing = core.shell.model.hud_facts().clone();
    assert_eq!(playing.artificers.len(), 2);
    core::with(|c| *c = core);
    let cutout = SafeAreaInsets {
        left: 44.,
        right: 44.,
        ..default()
    };
    for (size, safe) in [
        (Vec2::new(667., 375.), cutout),
        (Vec2::new(800., 360.), cutout),
        (Vec2::new(844., 390.), default()),
    ] {
        core::with(|c| {
            c.safe_area = safe;
            c.synced = false;
        });
        let mut app = phone(size, safe);
        for lives in [None, Some(3)] {
            let mut usual = None;
            for stain in [None, Some(Burning), Some(Corroding), Some(Polymorphed)] {
                for danger in [false, true] {
                    let mut facts = playing.clone();
                    if lives.is_some() {
                        facts.phase = Some(sim::TurnPhase::Sandbox);
                        facts.live = Some(HudLive {
                            lives: 3,
                            ..Default::default()
                        });
                    }
                    for a in &mut facts.artificers {
                        a.hp = 120;
                        a.stain = stain.map(|s| (s, 9));
                        a.danger = danger;
                        a.lives = lives;
                        // The crown of a Live Trial's leader comes and goes too.
                        a.leads = lives.is_some() && danger;
                    }
                    core::with(|c| c.shell.model.update(UiAction::HudFacts(Box::new(facts))));
                    for _ in 0..3 {
                        app.update();
                    }
                    let what = format!("{size}, {stain:?}, warning {danger}, lives {lives:?}");
                    let rows = core::with(|c| {
                        let of = |family: ids::FamilyId, i| {
                            family.at(i).and_then(|id| c.bounds.get(&id)).copied()
                        };
                        [0, 1].map(|i| {
                            let hp = of(ids::HUD_ARTIFICER_HP, i).expect(&what);
                            let status = of(ids::HUD_ARTIFICER_STAIN, i);
                            let warning = of(ids::HUD_ARTIFICER_DANGER, i);
                            assert_eq!(status.is_some(), stain.is_some(), "{what}");
                            assert_eq!(warning.is_some(), danger, "{what}");
                            let line: Vec<_> =
                                [Some(hp), status, warning].into_iter().flatten().collect();
                            for pair in line.windows(2) {
                                assert!(pair[0].x + pair[0].w <= pair[1].x, "{what}: {line:?}");
                                let middle = |r: &ui::Rect| r.y + r.h / 2;
                                let apart = middle(&pair[0]).abs_diff(middle(&pair[1]));
                                assert!(apart <= 2, "another line, {what}: {line:?}");
                            }
                            // The list takes a fifth of the width.
                            let end = line.last().map_or(0, |r| r.x + r.w) as f32;
                            let edge = safe.left + (size.x - safe.left - safe.right) * 0.21;
                            assert!(end <= edge, "{what}: {end} beyond {edge}");
                            hp
                        })
                    });
                    assert_eq!(*usual.get_or_insert(rows), rows, "moved: {what}");
                }
            }
        }
    }
}

/// The longest damage lines in the Workshop and in Try combos: two rows at most, inside their box.
#[test]
fn a_phone_shows_who_hits_what_lasts_and_how_fast_it_throws() {
    for side in [0., 44.] {
        let size = Vec2::new(667., 375.);
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            ..default()
        };
        for (spell, kept) in [
            (
                "ball.airburst.split.liquid-Water",
                &["Ball hits 14", "Water hits 5"][..],
            ),
            (
                "ball.airburst.split.liquid-Acid",
                &["Ball hits 14", "Corrode 10"],
            ),
            (
                "ball.explosive.force_up.force_up.force_up",
                &["Blast 18", "Throws up to 720 px/s (limit)"],
            ),
            (
                "ball.element-Acid.explosive.on_impact.gas.element-Electricity",
                &["Ball hits 14", "Blast 18", "Corrode 10", "Shock"],
            ),
        ] {
            let mut core = core::Core::with_mode(Mode::Real);
            core.manual_clock = true;
            core.layout_override = Some(LayoutMode::CompactTouch);
            core.safe_area = safe;
            core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
            core.act(UiAction::Click(ids::BTN_CRAFT_CANCEL.id()));
            core.act(UiAction::TrySpell(format!("#spell=1.{spell}")));
            core::with(|c| *c = core);
            let mut app = phone(size, safe);
            for workshop in [false, true] {
                if workshop {
                    core::with(|c| c.act(UiAction::Click(ids::BTN_COMBO_USE.id())));
                }
                for _ in 0..4 {
                    app.update();
                }
                let world = app.world_mut();
                let mut labels = world.query::<(Entity, &Text)>();
                let at = format!("{spell} cut {side} workshop {workshop}");
                let found = labels
                    .iter(world)
                    .find(|(_, s)| kept.iter().all(|k| s.0.contains(k)))
                    .map(|(e, _)| e);
                let text = found.unwrap_or_else(|| {
                    let all: Vec<_> = labels.iter(world).map(|(_, s)| s.0.clone()).collect();
                    panic!("{at}: no line with {kept:?} in {all:?}")
                });
                let rect = |e| {
                    rect_of(
                        world.get::<ComputedNode>(e).unwrap(),
                        world.get::<UiGlobalTransform>(e).unwrap(),
                    )
                };
                let line = rect(text);
                // The row with the signs, the body of the card or the summary, and the card.
                let mut parent = text;
                for _ in 0..3 {
                    parent = world.get::<ChildOf>(parent).unwrap().parent();
                    let around = rect(parent).inflate(1.);
                    assert!(
                        around.contains(line.min) && around.contains(line.max),
                        "{at}: {line:?} outside {around:?}"
                    );
                }
                // A mix has always had a line of its own for the rates.
                let rows = if spell.contains("Electricity") {
                    4.
                } else {
                    2.
                };
                assert!(line.height() <= rows * 13.5, "{at}: {line:?}");
            }
        }
    }
}

#[test]
fn the_combination_result_has_a_solid_backing_over_the_flask() {
    for (size, layout) in [
        (Vec2::new(667., 375.), LayoutMode::CompactTouch),
        (Vec2::new(1280., 720.), LayoutMode::Desktop),
    ] {
        let mut c = core::Core::with_mode(Mode::Real);
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        c.act(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
        core::with(|core| *core = c);
        let mut app = phone(size, default());
        for _ in 0..3 {
            app.update();
        }
        let world = app.world_mut();
        let mut captions = world.query::<(&Bind, &Text, &ChildOf, &ComputedNode)>();
        let (_, text, parent, ink) = captions
            .iter(world)
            .find(|(b, ..)| matches!(b.part, view::Part::ShotResult { .. }))
            .expect("Try combos needs a result");
        let strip = world.get::<ComputedNode>(parent.parent()).unwrap();
        let bg = world.get::<BackgroundColor>(parent.parent()).unwrap();
        assert_eq!(bg.0, world.resource::<Theme>().void);
        assert!(!text.is_empty() && strip.size.x >= ink.size.x + 12. && strip.size.y >= ink.size.y);
    }
}

#[test]
fn shot_result_is_below_the_live_cavern_on_a_phone() {
    for (w, h) in [(667., 375.), (844., 390.)] {
        let mut c = core::Core::with_mode(Mode::Real);
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::CompactTouch);
        c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        core::with(|core| *core = c);
        let mut app = phone(Vec2::new(w, h), default());
        for over_budget in [false, true] {
            if over_budget {
                core::with(|c| {
                    c.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(3).unwrap()));
                    c.act(UiAction::Click(
                        ids::CARD_CRAFT_RUNE.named("explosive").unwrap(),
                    ));
                    assert!(
                        c.shell
                            .snapshot_arc()
                            .nodes
                            .contains_key(&ids::ERR_CRAFT_BUDGET.id())
                    );
                });
            }
            for _ in 0..3 {
                app.update();
            }
            let world = app.world_mut();
            let mut labels = world.query::<(&Bind, &Text, &ComputedNode, &UiGlobalTransform)>();
            let (_, text, node, xf) = labels
                .iter(world)
                .find(|(b, _, _, _)| matches!(b.part, view::Part::ShotResult { .. }))
                .expect("a phone needs a result under the preview");
            let caption = rect_of(node, xf);
            let cavern = core::with(|c| c.bounds[&ids::CANVAS_CRAFT_TESTBOX.id()]);
            assert!(
                !text.is_empty()
                    && caption.min.y >= (cavern.y + cavern.h) as f32
                    && caption.max.y <= h - 9.,
                "{w}: {text:?} at {caption:?}, cavern {cavern:?}"
            );
        }
    }
}

fn anvil_phones() -> impl Iterator<Item = (Vec2, SafeAreaInsets)> {
    [(568., 320.), (640., 360.), (667., 375.)]
        .into_iter()
        .flat_map(|(w, h)| {
            [0., 44., 59.].map(move |side| {
                (
                    Vec2::new(w, h),
                    SafeAreaInsets {
                        left: side,
                        right: side,
                        bottom: if side == 0. { 0. } else { 21. },
                        ..default()
                    },
                )
            })
        })
}

fn open_phone_anvil(size: Vec2, safe: SafeAreaInsets) -> App {
    let mut c = core::Core::with_mode(Mode::Real);
    c.manual_clock = true;
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.safe_area = safe;
    c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
    core::with(|slot| *slot = c);
    let mut app = phone(size, safe);
    for _ in 0..3 {
        app.update();
    }
    app
}

#[test]
fn editor_notices_clear_every_ink_and_tool_after_close() {
    let mut errors = BTreeSet::new();
    for (size, safe) in anvil_phones().chain([(
        Vec2::new(640., 360.),
        SafeAreaInsets {
            left: 59.,
            right: 59.,
            bottom: 16.,
            ..default()
        },
    )]) {
        for wardrobe in [false, true] {
            let mut c = core::Core::with_mode(Mode::Real);
            c.manual_clock = true;
            c.safe_area = safe;
            c.layout_override = Some(LayoutMode::CompactTouch);
            c.shell.model.set_layout(LayoutMode::CompactTouch);
            let keys = if wardrobe {
                [
                    ids::STATION_HUB_CUSTOMIZE,
                    ids::BTN_WARDROBE_EDIT,
                    ids::BTN_WARDROBE_EXPORT,
                ]
            } else {
                [
                    ids::STATION_HUB_CRAFTING,
                    ids::BTN_CRAFT_PAINT_ITEM,
                    ids::BTN_ANVIL_EXPORT,
                ]
            };
            for key in keys
                .into_iter()
                .chain([ids::BTN_SHARE_COPY, ids::BTN_SHARE_CLOSE])
            {
                if key == ids::BTN_SHARE_COPY {
                    c.tick(2200);
                }
                c.act(UiAction::Click(key.id()));
            }
            core::with(|slot| *slot = c);
            let mut app = phone(size, safe);
            for stage in 0..if wardrobe { 2 } else { 4 } {
                let id = if stage % 2 == 0 {
                    ids::TOAST_SHARE_COPIED
                } else {
                    ids::TOAST_PROFILE_NOTICE
                }
                .id();
                core::with(|c| {
                    if stage == 2 {
                        c.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
                    }
                    if stage % 2 == 1 {
                        c.act(UiAction::Profile(ui::ProfileEvent::Notice(
                            "Session only · Back up in Settings / Profile".into(),
                        )));
                    }
                });
                for _ in 0..3 {
                    app.update();
                }
                core::with(|c| {
                    let snap = c.shell.snapshot_arc();
                    let what =
                        format!("{size} cut {} wardrobe {wardrobe} stage {stage}", safe.left);
                    assert!(snap.nodes.contains_key(&id), "{what}: no {id}");
                    let Some(&toast) = c.bounds.get(&id) else {
                        errors.insert(format!("{what}: no visible {id}"));
                        return;
                    };
                    if toast.x < safe.left as i32
                        || toast.x + toast.w > (size.x - safe.right) as i32
                        || toast.y < 0
                        || toast.y + toast.h > (size.y - safe.bottom) as i32
                        || toast.h < 11
                    {
                        errors.insert(format!("{what}: {id} clipped {toast:?}"));
                    }
                    for (other, &r) in &c.bounds {
                        if !matches!(
                            snap.nodes[other].role,
                            Role::Screen
                                | Role::Modal
                                | Role::Toast
                                | Role::Readout
                                | Role::Badge
                                | Role::Error
                                | Role::Panel
                                | Role::Meter
                        ) && overlap(toast, r)
                        {
                            errors.insert(format!("{what} {id} over {other}"));
                        }
                    }
                });
            }
        }
    }
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn phone_health_digits_leave_room_for_a_player_and_come_back() {
    use crate::game::{Actors, stand_ins};
    for (count, live) in [(2, false), (6, false), (2, true), (6, true)] {
        let size = Vec2::new(568., 320.);
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::CompactTouch);
        let mut f = c.shell.model.hud_facts().clone();
        for n in 2..count {
            let mut w = f.artificers[1].clone();
            w.id = sim::ArtificerId(n);
            w.seat = Some(sim::SeatId(n));
            f.artificers.push(w);
        }
        if live {
            f.phase = Some(sim::TurnPhase::Sandbox);
            f.live = Some(HudLive {
                lives: 3,
                ..default()
            });
            for w in &mut f.artificers {
                w.lives = Some(3);
            }
        }
        c.shell.model.update(UiAction::HudFacts(Box::new(f)));
        core::with(|slot| *slot = c);
        let mut app = phone(size, default());
        let mut actors = Actors::default();
        actors.size = (568, 320);
        app.insert_resource(crate::camera::CameraRig::for_test(Vec2::ZERO, 1., size))
            .insert_resource(actors);
        for _ in 0..3 {
            app.update();
        }
        let (tag, original) = core::with(|c| {
            c.bounds
                .iter()
                .filter(|(id, _)| id.as_str().ends_with(".hp"))
                .max_by_key(|(_, r)| r.y)
                .map(|(id, b)| (id.clone(), *b))
                .unwrap()
        });
        let (x, y) = (original.x + original.w / 2, original.y + original.h / 2);
        app.world_mut().resource_mut::<Actors>().artificers =
            stand_ins(&[(x as u16, (y + 6) as u16)]);
        let player = ui::Rect {
            x: x - 11,
            y: y - 18,
            w: 22,
            h: 36,
        };
        for _ in 0..3 {
            app.update();
        }
        core::with(|c| {
            let r = c.bounds[&tag];
            assert!(
                !overlap(r, player)
                    && r.w >= original.w
                    && r.y == original.y - if live { 3 } else { 0 },
                "{tag}: {r:?} over {player:?}"
            );
            if live {
                let lives: Vec<_> = c
                    .bounds
                    .iter()
                    .filter(|(k, _)| k.as_str().ends_with(".lives"))
                    .collect();
                assert_eq!(lives.len(), usize::from(count));
                for (_, b) in lives {
                    assert!(!overlap(*b, r), "{tag}: HP {r:?} covers lives {b:?}");
                }
            }
        });
        app.world_mut().resource_mut::<Actors>().artificers.clear();
        for _ in 0..3 {
            app.update();
        }
        core::with(|c| assert_eq!(c.bounds[&tag], original));
    }
}

#[test]
fn phone_painter_keeps_every_ink_and_tool_in_reach_and_the_grid_still() {
    use ui::CanvasOp;
    let mut errors = BTreeSet::new();
    for (size, safe) in anvil_phones().chain([
        (
            Vec2::new(640., 360.),
            SafeAreaInsets {
                left: 59.,
                right: 59.,
                bottom: 16.,
                ..default()
            },
        ),
        (
            Vec2::new(568., 320.),
            SafeAreaInsets {
                left: 64.,
                right: 64.,
                bottom: 21.,
                ..default()
            },
        ),
        (Vec2::new(800., 360.), default()),
    ]) {
        let mut app = open_phone_anvil(size, safe);
        let grid = ids::CANVAS_ANVIL_GRID.id();
        let draw = |op| UiAction::Canvas {
            id: grid.clone(),
            op,
        };
        let mut initial = None;
        for action in [
            UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()),
            UiAction::Click(ids::BTN_ANVIL_CLEAR.id()),
            UiAction::Click(ids::PALETTE_ANVIL_COLOR.at(23).unwrap()),
            draw(CanvasOp::StrokeStart { x: 0, y: 0 }),
            draw(CanvasOp::StrokeMove { x: 0, y: 15 }),
            draw(CanvasOp::StrokeEnd { x: 0, y: 15 }),
            UiAction::Click(ids::TAB_ANVIL_INKS.id()),
            UiAction::Click(ids::PALETTE_ANVIL_CUSTOM.at(6).unwrap()),
            UiAction::Click(ids::TAB_ANVIL_SHAPES.id()),
            UiAction::Click(ids::TOGGLE_ANVIL_MIRROR_X.id()),
        ] {
            core::with(|c| c.act(action));
            for _ in 0..3 {
                app.update();
            }
            core::with(|c| {
                let snap = c.shell.snapshot_arc();
                let what = format!("{size} cut {}", safe.left);
                let mut controls = Vec::new();
                for (id, n) in &snap.nodes {
                    if !(id.as_str().contains(".anvil.") || *id == ids::BTN_FEEDBACK_OPEN.id()) {
                        continue;
                    }
                    let Some(&b) = c.bounds.get(id) else {
                        errors.insert(format!("{what} missing {id}"));
                        continue;
                    };
                    let text = matches!(n.role, Role::Error | Role::Badge);
                    if (!text && (b.w < 44 || b.h < 44))
                        || b.x < safe.left as i32
                        || b.y < safe.top as i32
                        || b.x + b.w > (size.x - safe.right) as i32
                        || b.y + b.h > (size.y - safe.bottom) as i32
                    {
                        errors.insert(format!("{what} {id} {b:?}"));
                    }
                    // The error is one of the labels in the validator itself.
                    if n.role == Role::Error {
                        assert!(overlap(b, c.bounds[&ids::BADGE_ANVIL_VALIDATOR.id()]));
                        continue;
                    }
                    for (other, rect) in &controls {
                        if overlap(b, *rect) {
                            errors.insert(format!("{what} {id} over {other}"));
                        }
                    }
                    controls.push((id, b));
                }
                let b = c.bounds[&grid];
                let minimum = if size.x - safe.left - safe.right >= 522. {
                    160
                } else {
                    128
                };
                if b.w != b.h || b.w % 16 != 0 || b.w < minimum || *initial.get_or_insert(b) != b {
                    errors.insert(format!("{what} grid {b:?}, first {initial:?}"));
                }
            });
        }
        core::with(|c| {
            for y in 0..16 {
                assert_eq!(c.shell.model.anvil_state().get(0, y), Some(24));
            }
        });
    }
    assert!(
        errors.is_empty(),
        "{} faults: {:?}",
        errors.len(),
        errors.iter().take(18).collect::<Vec<_>>()
    );
}

#[test]
fn phone_painter_warns_when_all_seven_inks_are_taken() {
    let safe = SafeAreaInsets {
        left: 59.,
        right: 59.,
        bottom: 21.,
        ..default()
    };
    let mut app = open_phone_anvil(Vec2::new(568., 320.), safe);
    core::with(|c| {
        let pixel = |i| UiAction::Canvas {
            id: ids::CANVAS_ANVIL_GRID.id(),
            op: ui::CanvasOp::ClickAt { x: i, y: 0 },
        };
        c.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        c.act(UiAction::Click(ids::TAB_ANVIL_INKS.id()));
        for i in 0..7 {
            c.act(UiAction::Click(ids::PALETTE_ANVIL_CUSTOM.at(i).unwrap()));
            c.act(pixel(i32::from(i)));
        }
        c.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
        c.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(1).unwrap()));
        c.act(UiAction::Click(ids::BTN_CRAFT_PAINT_ITEM.id()));
        c.act(UiAction::Click(ids::TAB_ANVIL_INKS.id()));
        c.act(UiAction::Type {
            id: ids::INPUT_ANVIL_HEX.id(),
            text: "#123456".into(),
        });
        c.act(pixel(0));
    });
    for _ in 0..3 {
        app.update();
    }
    core::with(|c| {
        let id = ids::BADGE_ANVIL_VALIDATOR.id();
        let snap = c.shell.snapshot_arc();
        assert_eq!(snap.nodes[&id].label, "7 inks per book");
        let b = c.bounds[&id];
        let top = c.bounds[&ids::BTN_ANVIL_SAVE.id()];
        let tabs = c.bounds[&ids::TAB_ANVIL_INKS.id()];
        assert!(
            b.x + b.w <= 509 && b.y >= top.y + top.h && b.y + b.h <= tabs.y,
            "{b:?}"
        );
    });
    let mut query = app.world_mut().query::<(
        &Text,
        &ComputedNode,
        &UiGlobalTransform,
        &bevy::text::TextLayoutInfo,
    )>();
    let mut labels = 0;
    for (text, node, xf, info) in query.iter(app.world()) {
        if text.0 == "7 inks per book"
            || text.0 == "Use a palette color"
            || text.0.contains("Private in matches")
        {
            let r = Rect::from_center_size(xf.translation, node.size().max(info.size));
            assert!(
                r.min.x >= 59. && r.max.x <= 509. && r.height() <= 16.,
                "{r:?} {}",
                text.0
            );
            labels += 1;
        }
    }
    assert_eq!(labels, 3);
}

#[test]
fn phone_anvil_renames_the_tab_while_the_field_has_focus() {
    let field = ids::INPUT_CRAFT_BOOK_NAME.id();
    let tab = ids::TAB_CRAFT_BOOK.at(0).unwrap();
    for (size, safe) in anvil_phones() {
        let mut app = open_phone_anvil(size, safe);
        core::with(|c| c.move_focus(Some(field.clone())));
        for name in ["Ash", "Amber", "Blue Moon"] {
            core::with(|c| {
                c.act(UiAction::Type {
                    id: field.clone(),
                    text: name.into(),
                })
            });
            for _ in 0..3 {
                app.update();
            }
            core::with(|c| {
                assert_eq!(c.focus.as_ref(), Some(&field));
                assert_eq!(c.shell.snapshot_arc().nodes[&tab].label, name);
                assert!(
                    c.bounds.contains_key(&field) && c.bounds.contains_key(&tab),
                    "{size}, {safe:?}"
                );
            });
            let mut texts = app.world_mut().query::<(&Text, &ChildOf)>();
            let label = texts
                .iter(app.world())
                .find(|(_, p)| {
                    app.world()
                        .get::<QaTag>(p.parent())
                        .is_some_and(|t| t.0 == tab)
                })
                .unwrap()
                .0;
            assert_eq!(label.0, name.replace(' ', "\n"), "{size}, {safe:?}");
        }
    }
}

#[test]
fn phone_anvil_keeps_paint_reachable_and_the_rail_still() {
    let mut errors = Vec::new();
    for (size, safe) in anvil_phones() {
        let mut app = open_phone_anvil(size, safe);
        let mut start = None;
        let rail = ids::SLOT_CRAFT_RUNE.at(0).unwrap();
        let paint = ids::BTN_CRAFT_PAINT_ITEM.id();
        for step in [
            None,
            Some(ids::TAB_CRAFT_UTILITY.id()),
            Some(ids::TAB_CRAFT_UTILITY.id()),
            Some(rail.clone()),
        ] {
            if let Some(id) = step {
                core::with(|c| c.act(UiAction::Click(id)));
            }
            for _ in 0..3 {
                app.update();
            }
            core::with(|c| {
                let what = format!("{size} cut {}", safe.left);
                let r = c.bounds[&rail];
                assert_eq!(*start.get_or_insert((r.x, r.y)), (r.x, r.y), "{what}");
                let Some(&b) = c.bounds.get(&paint) else {
                    errors.push(format!("{what}: missing Paint"));
                    return;
                };
                if b.h < 44
                    || b.w < 44
                    || b.x < safe.left as i32
                    || (b.x + b.w) as f32 > size.x - safe.right
                    || (b.y + b.h) as f32 > size.y - safe.bottom
                {
                    errors.push(format!("{what}: {b:?}"));
                }
                for (other, rect) in &c.bounds {
                    if other != &paint
                        && !other.as_str().starts_with("screen.")
                        && overlap(b, *rect)
                    {
                        errors.push(format!("{what}: Paint over {other:?}"));
                    }
                }
            });
        }
    }
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn phone_anvil_shows_both_prices_inside_their_combo_cards() {
    let mut errors = BTreeSet::new();
    for (size, safe) in anvil_phones() {
        let mut app = open_phone_anvil(size, safe);
        core::with(|c| {
            if c.bounds.contains_key(&ids::BTN_CRAFT_COMBOS.id()) {
                c.act(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
            } else {
                c.act(UiAction::Select {
                    id: ids::SELECT_CRAFT_MORE.id(),
                    option: "Combos".into(),
                });
            }
        });
        let count = core::with(|c| c.shell.model.options(&ids::SELECT_COMBO_LESSON.id()).len());
        assert!(count > 1);
        for lesson in 0..count {
            for _ in 0..3 {
                app.update();
            }
            let snap = core::with(|c| c.shell.snapshot_arc());
            let mut texts = app.world_mut().query::<(
                &Text,
                &ChildOf,
                &ComputedNode,
                &UiGlobalTransform,
                &bevy::text::TextLayoutInfo,
            )>();
            let mut seen = 0;
            let mut help = None;
            for (text, parent, node, xf, info) in texts.iter(app.world()) {
                let line = Rect::from_center_size(xf.translation, node.size().max(info.size));
                if text.0.starts_with("Tap a row") {
                    help = Some(line);
                }
                let Some(card) = app
                    .world()
                    .get::<ChildOf>(parent.parent())
                    .map(ChildOf::parent)
                else {
                    continue;
                };
                let Some(tag) = app.world().get::<QaTag>(card) else {
                    continue;
                };
                if ![ids::BTN_COMBO_A.id(), ids::BTN_COMBO_B.id()].contains(&tag.0)
                    || snap.nodes[&tag.0].value.as_ref() != Some(&text.0)
                {
                    continue;
                }
                seen += 1;
                let bounds = rect_of(
                    app.world().get::<ComputedNode>(card).unwrap(),
                    app.world().get::<UiGlobalTransform>(card).unwrap(),
                );
                if !bounds.inflate(-1.).contains(line.max)
                    || !bounds.inflate(-1.).contains(line.min)
                    || bounds.max.y > size.y - safe.bottom
                {
                    errors.insert(format!(
                        "{size} cut {} lesson {lesson} {:?} {line:?} in {bounds:?}",
                        safe.left, tag.0
                    ));
                }
            }
            assert_eq!(seen, 2, "{size} {lesson}");
            core::with(|c| {
                let rule = c.bounds[&ids::READOUT_COMBO_RULE.id()];
                let cavern = c.bounds[&ids::CANVAS_CRAFT_TESTBOX.id()];
                let card = c.bounds[&ids::BTN_COMBO_B.id()];
                let hint = help.unwrap();
                if rule.y < c.bounds[&ids::BTN_COMBO_PREV.id()].y
                    || rule.y + rule.h > cavern.y
                    || hint.min.y < (cavern.y + cavern.h) as f32
                    || hint.min.x < (card.x + card.w) as f32
                    || hint.max.x > size.x - safe.right
                    || hint.max.y > size.y - safe.bottom
                {
                    errors.insert(format!("{size} cut {} lesson {lesson} rule {rule:?} cavern {cavern:?} hint {hint:?}", safe.left));
                }
                c.act(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
            });
        }
    }
    assert!(
        errors.is_empty(),
        "{} faults: {:?}",
        errors.len(),
        errors.iter().take(14).collect::<Vec<_>>()
    );
}

/// While a rune without points to spend was selected, the preview kept its full size below the arrows, and a low
/// phone lost its lower edge and the line that says what the shot did. The Swift row, an error and a dear spell's
/// long numbers push it down as well.
#[test]
fn the_preview_and_its_line_stay_whole_on_low_phones() {
    let click = |c: &mut core::Core, id: QaId| c.act(UiAction::Click(id));
    let card = |c: &mut core::Core, name: &str| click(c, ids::CARD_CRAFT_RUNE.named(name).unwrap());
    let spell = |c: &mut core::Core, runes: &[&str]| {
        click(c, ids::BTN_CRAFT_CLEAR_SPELL.id());
        for name in runes {
            card(c, name);
        }
    };
    // What stands above the preview, in an own book and in Ignis with its dear seventh spell.
    type Step<'a> = (&'a str, &'a dyn Fn(&mut core::Core));
    let steps: [Step; 12] = [
        ("own book", &|c| click(c, ids::BTN_CRAFT_ADD_BOOK.id())),
        ("arrows", &|c| spell(c, &["ball", "explosive"])),
        ("points", &|c| spell(c, &["ball", "size_up"])),
        ("choice", &|c| spell(c, &["ball", "element"])),
        ("choice of Split", &|c| spell(c, &["ball", "split"])),
        ("choice and shape", &|c| {
            spell(c, &["ball", "create_terrain"])
        }),
        ("no emitter", &|c| spell(c, &["explosive"])),
        ("nothing at all", &|c| spell(c, &[])),
        ("Ignis 7", &|c| {
            click(c, ids::TAB_CRAFT_BOOK.at(0).unwrap());
            click(c, ids::TAB_CRAFT_SPELL.at(6).unwrap());
        }),
        ("Ignis 7, first rune", &|c| {
            click(c, ids::SLOT_CRAFT_RUNE.at(0).unwrap());
        }),
        ("Ignis 7, second rune", &|c| {
            click(c, ids::SLOT_CRAFT_RUNE.at(1).unwrap());
        }),
        ("Ignis 7 over budget", &|c| {
            card(c, "gas");
            card(c, "gas");
        }),
    ];
    let mut faults = vec![];
    let mut tight = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut dear = 0;
    for (side, bottom) in [(0., 0.), (44., 21.), (59., 21.)] {
        let safe = SafeAreaInsets {
            left: side,
            right: side,
            bottom,
            ..default()
        };
        for width in [640., 667., 740., 800., 844., 932.] {
            for height in [340., 350., 360., 370., 375., 380., 390., 400.] {
                let size = Vec2::new(width, height);
                let mut core = core::Core::with_mode(Mode::Real);
                core.manual_clock = true;
                core.layout_override = Some(LayoutMode::CompactTouch);
                core.safe_area = safe;
                core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
                core::with(|c| *c = core);
                let mut app = phone(size, safe);
                for (state, step) in &steps {
                    core::with(|c| step(c));
                    for swift in [false, true] {
                        let shown = core::with(|c| {
                            if swift {
                                click(c, ids::TAB_CRAFT_UTILITY.id());
                            }
                            let nodes = &c.shell.snapshot_arc().nodes;
                            let has =
                                |start: &str| nodes.keys().any(|k| k.as_str().starts_with(start));
                            assert_eq!(swift, has("btn.craft.util."), "{state}");
                            let left = &nodes[&ids::METER_CRAFT_SPELL_BUDGET.id()].value;
                            if let Some(points) = left.as_deref().and_then(|v| v.split(' ').next())
                            {
                                dear = dear.max(points.parse().unwrap_or(0));
                            }
                            [
                                "btn.craft.move_",
                                "btn.craft.tune_",
                                "select.craft.mat_param",
                                "btn.craft.shape",
                                "err.craft.budget",
                                "err.craft.missing",
                            ]
                            .map(has)
                        });
                        seen.insert(shown);
                        for _ in 0..3 {
                            app.update();
                        }
                        let world = app.world_mut();
                        let mut tags =
                            world.query::<(&view::QaTag, &ComputedNode, &UiGlobalTransform)>();
                        let preview = tags
                            .iter(world)
                            .find(|(tag, ..)| tag.0.as_str() == "canvas.craft.testbox")
                            .map(|(_, node, at)| rect_of(node, at))
                            .unwrap();
                        let mut lines = world.query::<(&Bind, &ComputedNode, &UiGlobalTransform)>();
                        let line = lines
                            .iter(world)
                            .find(|(b, ..)| matches!(b.part, view::Part::ShotResult { .. }))
                            .map(|(_, node, at)| rect_of(node, at))
                            .unwrap();
                        let free = size.y - bottom;
                        let what = format!("{size} with {side}, {state}, swift {swift}");
                        let over = line.max.y - free;
                        if preview.width() < 87.5 || line.min.y < preview.max.y {
                            faults.push(format!("{what}: {preview:?}, {line:?}"));
                        } else if over > 0. {
                            // The preview is as small as it can be. Where seven tabs need two rows, or less
                            // than 335 px are free, a phone may have to swipe for the line.
                            let entry = format!("{what}: {over} over, {} wide", preview.width());
                            let little = size.x - 2. * side < 660. || free < 335.;
                            if little && preview.width() < 88.5 {
                                tight.insert(entry);
                            } else {
                                faults.push(entry);
                            }
                        }
                        if swift {
                            core::with(|c| click(c, ids::TAB_CRAFT_UTILITY.id()));
                        }
                    }
                }
            }
        }
    }
    println!("{seen:?}, dearest {dear}");
    println!("{} only by swiping {tight:#?}", tight.len());
    for k in 0..6 {
        assert!(seen.iter().any(|s| s[k]), "never saw row {k}");
    }
    assert!(dear >= 20, "no dear spell: {dear}");
    assert!(faults.is_empty(), "{} faults {faults:#?}", faults.len());
}

#[test]
fn every_live_pair_hint_fits_on_one_line_with_cutouts() {
    let size = Vec2::new(667., 375.);
    let safe = SafeAreaInsets {
        left: 44.,
        right: 44.,
        bottom: 16.,
        ..default()
    };
    let mut core = core::Core::with_mode(Mode::Real);
    core.manual_clock = true;
    core.layout_override = Some(LayoutMode::CompactTouch);
    core.safe_area = safe;
    core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
    core::with(|c| *c = core);
    let mut app = phone(size, safe);
    for (book, slots) in [(1, &[2, 3, 4, 5, 6][..]), (4, &[0, 3][..])] {
        core::with(|c| c.act(UiAction::Click(ids::TAB_CRAFT_BOOK.at(book).unwrap())));
        for &slot in slots {
            let hint = core::with(|c| {
                c.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(slot).unwrap()));
                let snap = c.shell.snapshot_arc();
                ui::model::spell_pair_hint(&snap.nodes[&ids::READOUT_CRAFT_SPELL_STATS.id()])
                    .unwrap()
                    .to_owned()
            });
            for _ in 0..3 {
                app.update();
            }
            let world = app.world_mut();
            let mut labels = world.query::<(Entity, &Text)>();
            let (text, _) = labels.iter(world).find(|(_, s)| s.0 == hint).unwrap();
            let rect = |e| {
                rect_of(
                    world.get::<ComputedNode>(e).unwrap(),
                    world.get::<UiGlobalTransform>(e).unwrap(),
                )
            };
            let panel = rect(world.get::<ChildOf>(text).unwrap().parent());
            let line = rect(text);
            assert!(
                line.height() <= 13. && panel.contains(line.min) && panel.contains(line.max),
                "{book} {slot}: {hint} at {line:?} outside {panel:?}"
            );
        }
    }
}

/// The top row of Try combos: every button between the cutouts, apart from the others and large enough for a
/// finger, its text inside its own frame. A and B and the shortcut's number are always there.
#[test]
fn the_top_row_of_try_combos_fits_every_phone() {
    let mut faults = vec![];
    let (mut seen, mut mine) = (
        std::collections::BTreeSet::new(),
        std::collections::BTreeSet::new(),
    );
    let friends = proto::PartyState {
        code: proto::PartyCode("23456789ABCDE".into()),
        leader: proto::MemberId(1),
        members: (1..=4)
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
        game: None,
        watchable: false,
        live_watch: None,
    };
    for cutout in [0., 34., 44., 59.] {
        for size in [
            [640., 360.],
            [667., 375.],
            [740., 360.],
            [800., 360.],
            [844., 390.],
        ] {
            let (size, safe) = (
                Vec2::from(size),
                SafeAreaInsets {
                    left: cutout,
                    right: cutout,
                    ..default()
                },
            );
            // An example, the player's own spell, a shared one, and an empty shortcut. Each of them also for a book
            // with a long, wide name, and with friends who join while the page is open.
            for (stage, long) in (0..4).flat_map(|stage| [(stage, false), (stage, true)]) {
                let mut core = core::Core::with_mode(Mode::Real);
                core.manual_clock = true;
                core.layout_override = Some(LayoutMode::CompactTouch);
                core.safe_area = safe;
                core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
                if long {
                    core.act(UiAction::Type {
                        id: ids::INPUT_CRAFT_BOOK_NAME.id(),
                        text: "MWMWMWMWMWMWMWMW".into(),
                    });
                }
                if stage == 2 {
                    core.act(UiAction::Click(ids::BTN_CRAFT_SAVE_BACK.id()));
                    core.act(UiAction::TrySpell("#spell=1.ball.on_impact.gas".into()));
                } else {
                    core.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(6).unwrap()));
                    if stage == 3 {
                        core.act(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
                    }
                    core.act(UiAction::Click(ids::BTN_CRAFT_COMBOS.id()));
                }
                if stage == 1 {
                    core.act(UiAction::Click(ids::BTN_COMBO_MINE.id()));
                    core.act(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
                }
                core::with(|c| *c = core);
                let mut app = phone(size, safe);
                for _ in 0..3 {
                    app.update();
                }
                if long {
                    // Their number needs room as well.
                    core::with(|c| {
                        c.act(UiAction::Party(ui::PartyUiEvent::Welcome {
                            member_id: proto::MemberId(1),
                            state: Box::new(friends.clone()),
                        }));
                    });
                    for _ in 0..3 {
                        app.update();
                    }
                }
                let row = [
                    ids::BTN_COMBO_BACK,
                    ids::BTN_FEEDBACK_OPEN,
                    ids::BTN_COMBO_MINE,
                    ids::BTN_SHARE_SPELL,
                    ids::BTN_PARTY_OPEN,
                    ids::BTN_COMBO_USE,
                ];
                let boxes: Vec<_> = core::with(|c| {
                    let there = row
                        .iter()
                        .filter_map(|id| Some((id.id(), *c.bounds.get(&id.id())?)));
                    there.collect()
                });
                let what = format!("{size} with {cutout}, stage {stage}, long {long}");
                let mut wrong = |s: String| faults.push(format!("{what}: {s}"));
                if boxes.len() < 5 {
                    wrong(format!("only {boxes:?}"));
                }
                let world = app.world_mut();
                let mut texts = world.query::<(&Text, &ComputedNode, &UiGlobalTransform)>();
                for (k, (id, b)) in boxes.iter().enumerate() {
                    if b.w < 44
                        || b.h < 44
                        || (b.x as f32) < safe.left
                        || (b.x + b.w) as f32 > size.x - safe.right
                    {
                        wrong(format!("{id} at {b:?}"));
                    }
                    if let Some((other, _)) = boxes[..k].iter().find(|(_, o)| overlap(*o, *b)) {
                        wrong(format!("{id} covers {other}"));
                    }
                    let mut words = vec![];
                    for (text, node, at) in texts.iter(world) {
                        let r = rect_of(node, at);
                        let c = r.center();
                        let near = (b.x as f32..(b.x + b.w) as f32).contains(&c.x)
                            && (b.y as f32..(b.y + b.h) as f32).contains(&c.y);
                        if !near || text.is_empty() {
                            continue;
                        }
                        words.push(text.0.clone());
                        let frame = Rect::new(
                            b.x as f32,
                            b.y as f32,
                            (b.x + b.w) as f32,
                            (b.y + b.h) as f32,
                        )
                        .inflate(0.5);
                        if !frame.contains(r.min) || !frame.contains(r.max) {
                            wrong(format!("{:?} at {r:?} leaves {id} at {b:?}", text.0));
                        }
                    }
                    if words.is_empty() {
                        wrong(format!("{id} without words"));
                    }
                    if *id == ids::BTN_COMBO_USE.id() {
                        seen.insert(words.join("|"));
                    } else if *id == ids::BTN_COMBO_MINE.id() {
                        mine.extend(words);
                    }
                }
                // Behind a dialog the page is still there, and its button keeps its place and its words.
                let button = |app: &mut App| {
                    let world = app.world_mut();
                    let mut texts = world.query::<(&Text, &ComputedNode, &UiGlobalTransform)>();
                    let found = texts.iter(world).find(|(s, ..)| s.starts_with("Use "));
                    found.map(|(s, node, at)| (s.0.clone(), rect_of(node, at)))
                };
                let before = button(&mut app);
                core::with(|c| c.act(UiAction::Click(ids::BTN_PARTY_OPEN.id())));
                for _ in 0..3 {
                    app.update();
                }
                assert!(core::with(|c| !c
                    .shell
                    .snapshot_arc()
                    .open_modals
                    .is_empty()));
                let behind = button(&mut app);
                if before.is_none() || before != behind {
                    faults.push(format!(
                        "{what}: {before:?} becomes {behind:?} behind a dialog"
                    ));
                }
            }
        }
    }
    assert!(
        mine.contains("Need 2 runes") && mine.contains("Next book"),
        "{mine:?}"
    );
    let named = |s: &str| seen.iter().any(|w| w.contains(s));
    assert!(named("New book · Spell 1") && named("Ignis · Spell 7") && named("… · Spell 7"));
    assert!(named("in Spell 7") && named("in Spell 1"), "{seen:?}");
    assert!(
        (seen.iter()).all(|w| w.starts_with("Use ") && w.contains("Spell ")),
        "{seen:?}"
    );
    assert!(
        faults.is_empty(),
        "{} faults:\n{}",
        faults.len(),
        faults.join("\n")
    );
}

/// Over budget every spell tab says what its spell costs. The tabs stay whole and large enough for a finger, and
/// the sentence that points at them can be read to its end.
#[test]
fn points_on_the_spell_tabs_fit_every_workshop() {
    let side = |x| SafeAreaInsets {
        left: x,
        right: x,
        ..default()
    };
    use LayoutMode::{CompactTouch, Desktop};
    let mut cases = vec![
        (Vec2::new(1280., 720.), side(0.), Desktop),
        (Vec2::new(1024., 700.), side(0.), Desktop),
    ];
    for cutout in [0., 34., 44., 59.] {
        for size in [
            [640., 360.],
            [667., 375.],
            [740., 360.],
            [800., 360.],
            [844., 390.],
        ] {
            cases.push((Vec2::from(size), side(cutout), CompactTouch));
        }
    }
    let mut faults = vec![];
    let mut narrowest = i32::MAX;
    for (size, safe, layout) in cases {
        let what = format!("{size} with {}", safe.left);
        let mut core = core::Core::with_mode(Mode::Real);
        core.manual_clock = true;
        core.layout_override = Some(layout);
        core.safe_area = safe;
        core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        core::with(|c| *c = core);
        let mut app = phone(size, safe);
        let tabs = |app: &mut App| {
            for _ in 0..3 {
                app.update();
            }
            core::with(|c| {
                let tabs = ids::TAB_CRAFT_SPELL.all();
                tabs.iter().map(|id| c.bounds[id]).collect::<Vec<_>>()
            })
        };
        let before = tabs(&mut app);
        let card = |name| UiAction::Click(ids::CARD_CRAFT_RUNE.named(name).unwrap());
        // First a rune too many. Then another shortcut is empty as well, and an empty one has no picture.
        // Last the dearest spell that fits a shortcut, with an idle rune: the price has four digits, and a dot
        // stands in the corner of the tab.
        // It takes a while to build, so only on a desktop, on the narrowest phone and with the narrowest tabs.
        let dear = [(1280., 0.), (640., 59.), (740., 34.)].contains(&(size.x, safe.left));
        for stage in 0..if dear { 3 } else { 2 } {
            if stage == 2 {
                core::with(|c| {
                    c.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(0).unwrap()));
                    c.act(card("on_impact"));
                    for _ in 0..180 {
                        c.act(card("gas"));
                    }
                    c.act(card("on_expire"));
                    c.act(card("on_impact"));
                });
            } else if stage == 1 {
                core::with(|c| {
                    c.act(card("gas"));
                    c.act(card("gas"));
                    c.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(1).unwrap()));
                    c.act(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
                });
            } else {
                core::with(|c| c.act(card("explosive")));
            }
            let what = format!("{what}, stage {stage}");
            let after = tabs(&mut app);
            if before != after {
                faults.push(format!("{what}: the tabs moved, {before:?} to {after:?}"));
            }
            for (k, a) in after.iter().enumerate() {
                // A small window scales a desktop's tabs down. There they only have to stay as they were.
                let least = if layout == CompactTouch { 44 } else { 1 };
                let (left, right) = (safe.left as i32, (size.x - safe.right) as i32);
                if a.w < least || a.h < least || a.x < left || a.x + a.w > right {
                    faults.push(format!("{what}: tab {} at {a:?}", k + 1));
                }
                if after[..k].iter().any(|b| overlap(*a, *b)) {
                    faults.push(format!("{what}: tab {} covers another", k + 1));
                }
            }
            let error = core::with(|c| {
                let id = ids::ERR_CRAFT_BUDGET.id();
                (
                    c.bounds[&id],
                    c.shell.snapshot_arc().nodes[&id].error_text.clone(),
                )
            });
            // Whole numbers inside their tabs, and the whole sentence inside its box.
            let world = app.world_mut();
            let mut texts = world.query::<(&Text, &ComputedNode, &UiGlobalTransform)>();
            let (mut points, mut sentence, mut numbers) = (0, 0, vec![]);
            // The dot in the corner of a tab with an idle or a wrong rune: 10 px, 2 px from the edges.
            let dots: Vec<_> = core::with(|c| {
                let snap = c.shell.snapshot_arc();
                let tabs = ids::TAB_CRAFT_SPELL.all();
                (tabs.iter().zip(&after))
                    .filter(|(id, _)| {
                        let n = &snap.nodes[*id];
                        let idle = |t: &ui::Tooltip| t.chips.iter().any(|chip| chip == "Idle");
                        n.error_text.is_some() || n.tooltip.as_ref().is_some_and(idle)
                    })
                    .map(|(_, a)| {
                        let corner = Vec2::new((a.x + a.w) as f32, a.y as f32);
                        Rect::from_corners(
                            corner + Vec2::new(-13., 3.),
                            corner + Vec2::new(-3., 13.),
                        )
                    })
                    .collect()
            });
            if stage == 2 {
                narrowest = narrowest.min(after[0].w);
            }
            if stage == 2 && dots.is_empty() {
                faults.push(format!("{what}: no dot to look at"));
            }
            for (text, node, at) in texts.iter(world) {
                let r = rect_of(node, at);
                let inside = |b: &ui::Rect| {
                    r.min.x >= b.x as f32 - 0.5
                        && r.min.y >= b.y as f32 - 0.5
                        && r.max.x <= (b.x + b.w) as f32 + 0.5
                        && r.max.y <= (b.y + b.h) as f32 + 0.5
                };
                let near = |b: &&ui::Rect| {
                    let c = r.center();
                    (b.x as f32..(b.x + b.w) as f32).contains(&c.x)
                        && (b.y as f32..(b.y + b.h) as f32).contains(&c.y)
                };
                if let Some(tab) = after.iter().find(near) {
                    match text.parse::<usize>() {
                        Ok(n) if n > 999 => points += 1,
                        Ok(n) => numbers.push(n),
                        Err(_) => {
                            points += usize::from(text.ends_with(" pts") || text.ends_with(" pt"));
                        }
                    }
                    if dots.iter().any(|dot| !dot.intersect(r).is_empty()) {
                        faults.push(format!("{what}: a dot covers {:?}", text.0));
                    }
                    if !inside(tab) {
                        faults.push(format!("{what}: {:?} at {r:?} leaves {tab:?}", text.0));
                    }
                }
                if Some(&text.0) == error.1.as_ref() {
                    sentence += 1;
                    if !inside(&error.0) {
                        faults.push(format!("{what}: the sentence {r:?} leaves {:?}", error.0));
                    }
                }
            }
            numbers.sort_unstable();
            if (points, sentence) != (7, 1) || numbers != [1, 2, 3, 4, 5, 6, 7] {
                faults.push(format!(
                    "{what}: {points} prices, {sentence} sentences, tabs {numbers:?}"
                ));
            }
            let e = error.0;
            if e.x < 0 || e.y < 0 || e.x + e.w > size.x as i32 || e.y + e.h > size.y as i32 {
                faults.push(format!("{what}: the sentence is cut off, {e:?}"));
            }
        }
        // Gone again once the book fits.
        core::with(|c| {
            c.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(0).unwrap()));
            c.act(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
        });
        let after = tabs(&mut app);
        let world = app.world_mut();
        let mut texts = world.query::<(&Text, &ComputedNode, &UiGlobalTransform)>();
        let left_over = texts
            .iter(world)
            .filter(|(text, node, at)| {
                let c = rect_of(node, at).center();
                text.ends_with(" pts")
                    && after.iter().any(|b| {
                        Rect::new(
                            b.x as f32,
                            b.y as f32,
                            (b.x + b.w) as f32,
                            (b.y + b.h) as f32,
                        )
                        .contains(c)
                    })
            })
            .count();
        if left_over > 0 {
            faults.push(format!("{what}: {left_over} prices stay"));
        }
    }
    assert_eq!(narrowest, 44, "no four digits on the narrowest tab");
    assert!(faults.is_empty(), "{faults:#?}");
}

/// Everything an explanation can say, as it is drawn there. Bevy's small font has few signs beyond ASCII, and
/// draws a box for the others: "the top of a Ball□s arc". Whoever writes one gets its name here.
#[test]
fn the_font_of_the_explanations_has_every_sign_they_use() {
    use bevy::text::TextLayoutInfo;
    let mut said = std::collections::BTreeMap::<char, String>::new();
    let mut read = |text: &str| {
        for c in super::tooltip::mono_ascii(text).chars() {
            if !c.is_ascii() {
                said.entry(c).or_insert_with(|| text.to_owned());
            }
        }
    };
    let set = content::load(&content::builtin::files()).unwrap();
    let tables = content::compile(&set).unwrap();
    for m in &tables.modules {
        read(ui::keywords::module_summary(&m.id).0);
    }
    for u in &tables.utilities {
        read(ui::keywords::utility_summary(&u.id).0);
    }
    for k in ui::keywords::GLOSSARY {
        read(k.key);
        read(k.summary);
    }
    // And whatever the screens put together from numbers and names.
    let mut tips = 0;
    let mut look = |c: &core::Core, read: &mut dyn FnMut(&str)| {
        for n in c.shell.snapshot_arc().nodes.values() {
            if let Some(tip) = &n.tooltip {
                tips += 1;
                read(&tip.summary);
                tip.chips.iter().for_each(|chip| read(chip));
            }
        }
    };
    for layout in [LayoutMode::Desktop, LayoutMode::CompactTouch] {
        let fresh = || {
            let mut c = core::Core::with_mode(Mode::Real);
            c.layout_override = Some(layout);
            c
        };
        let mut c = fresh();
        look(&c, &mut read);
        c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        for book in 0..5 {
            c.act(UiAction::Click(ids::TAB_CRAFT_BOOK.at(book).unwrap()));
            for tab in ids::TAB_CRAFT_SPELL.all() {
                c.act(UiAction::Click(tab));
                look(&c, &mut read);
                for slot in 0..8 {
                    c.act(UiAction::Click(ids::SLOT_CRAFT_RUNE.at(slot).unwrap()));
                    look(&c, &mut read);
                }
            }
        }
        // Every rune behind every emitter, with its choice open.
        let cards = ids::CARD_CRAFT_RUNE;
        for emitter in ["ball", "line", "gas", "liquid", "brush"] {
            for m in &tables.modules {
                let Some(card) = cards.named(&m.id) else {
                    continue;
                };
                c.act(UiAction::Click(ids::BTN_CRAFT_CLEAR_SPELL.id()));
                c.act(UiAction::Click(cards.named(emitter).unwrap()));
                c.act(UiAction::Click(card));
                look(&c, &mut read);
                if let Some(menu) = c.shell.model.rune_menu() {
                    menu.options.iter().for_each(|o| read(&o.effect));
                }
            }
        }
        for open in [
            ids::STATION_HUB_CUSTOMIZE,
            ids::STATION_HUB_WORLDS,
            ids::STATION_HUB_SIMULATOR,
        ] {
            let mut c = fresh();
            c.act(UiAction::Click(open.id()));
            look(&c, &mut read);
        }
        let mut c = fresh();
        crate::play::tests::quick_duel(&mut c, 0);
        look(&c, &mut read);
    }
    assert!(tips > 5_000, "{tips}");

    let size = Vec2::new(1280., 720.);
    let mut app = phone(size, default());
    let font = app.world().resource::<Theme>().mono_font(12.);
    let mut put = |c: char| {
        let label = (
            Text::new(c.to_string()),
            font.clone(),
            TextLayout::no_wrap(),
        );
        app.world_mut().spawn(label).id()
    };
    // A letter it has, and one that nobody has.
    let (letter, nobodys) = (put('A'), put('\u{e000}'));
    let known_missing = put('’');
    let signs: Vec<_> = said.iter().map(|(c, text)| (*c, text, put(*c))).collect();
    for _ in 0..3 {
        app.update();
    }
    let drawn = |e: Entity| {
        let info = app.world().get::<TextLayoutInfo>(e).unwrap();
        info.glyphs
            .first()
            .map(|g| (g.atlas_info.texture, g.atlas_info.rect))
    };
    let (page, _) = drawn(letter).unwrap();
    // The page in a browser has no other font to help out, so a sign from another one counts as missing.
    let missing = |e| drawn(e).is_none_or(|at| at.0 != page || Some(at) == drawn(nobodys));
    assert!(
        !missing(letter) && missing(known_missing),
        "this test sees nothing"
    );
    let boxes: Vec<_> = signs
        .iter()
        .filter(|(_, _, e)| missing(*e))
        .map(|(c, text, _)| format!("{c:?} (U+{:04X}) in {text:?}", *c as u32))
        .collect();
    assert!(boxes.is_empty(), "drawn as a box: {boxes:#?}");
}

/// What a long wait means in a match stands beside the wait: whole, on one line and inside the window.
#[test]
fn a_long_wait_is_explained_on_one_line_in_every_workshop() {
    let note = ids::READOUT_CRAFT_WAIT_NOTE.id();
    let cutout = SafeAreaInsets {
        left: 44.,
        right: 44.,
        ..default()
    };
    for (size, safe, layout) in [
        (Vec2::new(1280., 720.), default(), LayoutMode::Desktop),
        (Vec2::new(800., 360.), cutout, LayoutMode::CompactTouch),
        (Vec2::new(844., 390.), default(), LayoutMode::CompactTouch),
        (Vec2::new(667., 375.), cutout, LayoutMode::CompactTouch),
    ] {
        let mut core = core::Core::with_mode(Mode::Real);
        core.manual_clock = true;
        core.layout_override = Some(layout);
        core.safe_area = safe;
        core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        core.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        core::with(|c| *c = core);
        let mut app = phone(size, safe);
        let mut said = std::collections::BTreeSet::new();
        for name in [
            "ball",
            "on_impact",
            "liquid",
            "on_impact",
            "ball",
            "power_up",
        ] {
            let card = QaId::parse(&format!("card.craft.rune.{name}")).unwrap();
            core::with(|c| c.act(UiAction::Click(card)));
            for _ in 0..3 {
                app.update();
            }
            let (text, place) = core::with(|c| {
                let node = c.shell.snapshot_arc().nodes.get(&note).cloned();
                (node.map(|n| n.label), c.bounds.get(&note).copied())
            });
            let what = format!("{size}, after {name}: {text:?} at {place:?}");
            assert_eq!(text.is_some(), place.is_some(), "{what}");
            let (Some(text), Some(r)) = (text, place) else {
                continue;
            };
            said.insert(text);
            assert!(r.h <= 17, "more than one line, {what}");
            assert!(
                r.x as f32 >= safe.left
                    && (r.x + r.w) as f32 <= size.x - safe.right
                    && r.y >= 0
                    && (r.y + r.h) as f32 <= size.y,
                "{what}"
            );
        }
        assert!(!said.is_empty(), "{size}");
    }
}

/// Seven shortcuts fit in a row here only just. A player can still add
/// runes past the budget and select an idle modifier on another tab.
#[test]
fn the_points_keep_the_idle_dot_off_the_number_and_fit_a_long_price() {
    let mut c = core::Core::with_mode(Mode::Real);
    c.manual_clock = true;
    c.layout_override = Some(LayoutMode::CompactTouch);
    c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
    let card = |name| UiAction::Click(ids::CARD_CRAFT_RUNE.named(name).unwrap());
    c.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(0).unwrap()));
    for _ in 0..130 {
        c.act(card("gas"));
    }
    c.act(UiAction::Click(ids::TAB_CRAFT_SPELL.at(3).unwrap()));
    c.act(card("bounce")); // A Line cannot bounce.
    let price_id = ids::TAB_CRAFT_SPELL.at(0).unwrap();
    let idle_id = ids::TAB_CRAFT_SPELL.at(3).unwrap();
    let snap = c.shell.snapshot_arc();
    let value = snap.nodes[&price_id].value.clone().unwrap();
    let amount = value.split_whitespace().next().unwrap();
    assert!(amount.len() >= 4, "{value}");
    let tip = snap.nodes[&idle_id].tooltip.as_ref().unwrap();
    assert!(tip.chips.iter().any(|c| c == "Idle"), "{tip:?}");
    core::with(|core| *core = c);
    let mut app = phone(Vec2::new(667., 375.), default());
    for _ in 0..3 {
        app.update();
    }
    let world = app.world_mut();
    let mut tags = world.query::<(Entity, &view::QaTag)>();
    let mut faults = Vec::new();
    for (id, expected) in [(&price_id, amount), (&idle_id, "4")] {
        let (tile, _) = tags.iter(world).find(|(_, t)| &t.0 == id).unwrap();
        let rect = |e| {
            rect_of(
                world.get::<ComputedNode>(e).unwrap(),
                world.get::<UiGlobalTransform>(e).unwrap(),
            )
        };
        let area = rect(tile);
        let mut todo = vec![tile];
        let mut ink = None;
        let mut dot = None;
        while let Some(e) = todo.pop() {
            if let Some(children) = world.get::<Children>(e) {
                todo.extend(children.iter());
            }
            if world
                .get::<Text>(e)
                .is_some_and(|label| label.split_whitespace().next() == Some(expected))
            {
                let r = rect(e);
                let size = world.get::<bevy::text::TextLayoutInfo>(e).unwrap().size;
                if r.min.x < area.min.x || r.max.x > area.max.x || size.x > area.width() {
                    faults.push(format!(
                        "{id} {expected} needs {size:?} at {r:?} in {area:?}"
                    ));
                }
                ink = Some(r);
            }
            if e != tile
                && world
                    .get::<Node>(e)
                    .is_some_and(|n| n.position_type == PositionType::Absolute)
                && rect(e).size() == Vec2::splat(10.)
            {
                dot = Some(rect(e));
            }
        }
        let ink = ink.unwrap_or_else(|| panic!("missing {id} {expected}"));
        if id == &idle_id {
            let dot = dot.expect("idle dot on the fourth tab");
            if !dot.intersect(ink).is_empty() {
                faults.push(format!("{id} {expected} at {ink:?} under {dot:?}"));
            }
        }
    }
    assert!(faults.is_empty(), "{faults:?}");
}

/// On the narrowest phones "Save + Duel" touched its frame, the filters ran into each other, and "+ Add" and "All 6"
/// began half below the edge. Whatever stands on these buttons keeps clear of their frames.
#[test]
fn the_workshops_buttons_hold_their_own_text_on_every_phone() {
    // The trim of a button is 2 px wide, and 4 px on the lit one.
    const FRAME: f32 = 2.;
    let mut faults = vec![];
    let mut dearest = 0;
    for cutout in [0., 34., 44., 59.] {
        let safe = SafeAreaInsets {
            left: cutout,
            right: cutout,
            ..default()
        };
        for size in [
            [640., 360.],
            [667., 375.],
            [740., 360.],
            [800., 360.],
            [844., 390.],
        ] {
            let size = Vec2::from(size);
            // With the ready-made books, with one's own, and with wide names and dear emitters.
            for stage in 0usize..5 {
                let what = format!("{size} with {cutout}, stage {stage}");
                let mut core = core::Core::with_mode(Mode::Real);
                core.manual_clock = true;
                core.layout_override = Some(LayoutMode::CompactTouch);
                core.safe_area = safe;
                core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
                if stage > 0 {
                    core.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
                }
                if let Some(name) =
                    ["WWWWWW", "mmmmmmm", "Wwwwwww mmmmmmmm (3)"].get(stage.wrapping_sub(2))
                {
                    core.act(UiAction::Type {
                        id: ids::INPUT_CRAFT_BOOK_NAME.id(),
                        text: (*name).into(),
                    });
                    let card = |name| UiAction::Click(ids::CARD_CRAFT_RUNE.named(name).unwrap());
                    for _ in 0..2 {
                        core.act(card("pulse"));
                        core.act(card("split"));
                        for _ in 0..[1, 3, 9][stage - 2] {
                            core.act(UiAction::Click(ids::BTN_CRAFT_TUNE_UP.id()));
                        }
                        core.act(card("ball"));
                    }
                    core.act(card("pulse"));
                    core.act(card("split"));
                    let price = core.shell.snapshot_arc();
                    let gas = &price.nodes[&ids::CARD_CRAFT_RUNE.named("gas").unwrap()];
                    dearest = dearest.max(gas.value.as_deref().unwrap().parse::<u32>().unwrap());
                }
                core::with(|c| *c = core);
                let mut app = phone(size, safe);
                for _ in 0..3 {
                    app.update();
                }
                let world = app.world_mut();
                let mut tags = world.query::<(Entity, &view::QaTag)>();
                let rect = |e| {
                    rect_of(
                        world.get::<ComputedNode>(e).unwrap(),
                        world.get::<UiGlobalTransform>(e).unwrap(),
                    )
                };
                let mut seen = [0; 4];
                for (e, tag) in tags.iter(world) {
                    let id = tag.0.as_str();
                    let place = if id == "btn.craft.duel" || id == "btn.craft.save_back" {
                        0
                    } else if id.starts_with("filter.craft.category.") {
                        1
                    } else if id.starts_with("tab.craft.book.")
                        || id == "btn.craft.add_book"
                        || id == "btn.craft.books"
                    {
                        2
                    } else if id.starts_with("card.craft.rune.") {
                        3
                    } else {
                        continue;
                    };
                    seen[place] += 1;
                    let button = rect(e);
                    if button.width() < 44. || button.height() < 44. {
                        faults.push(format!("{what}: {id} is {:?}", button.size()));
                    }
                    let lit = if id == "btn.craft.duel" { 2. } else { 0. };
                    let room = button.inflate(-FRAME - lit);
                    let mut todo = vec![e];
                    while let Some(part) = todo.pop() {
                        if let Some(children) = world.get::<Children>(part) {
                            todo.extend(children.iter());
                        }
                        let text = world.get::<Text>(part).map(|t| t.0.clone());
                        if part == e || text.is_none() && world.get::<ImageNode>(part).is_none() {
                            continue;
                        }
                        // The glyphs can be wider than the box that was left for them.
                        let mut r = rect(part);
                        if let Some(info) = world.get::<bevy::text::TextLayoutInfo>(part) {
                            r = Rect::from_center_size(r.center(), r.size().max(info.size));
                        }
                        if !(room.contains(r.min) && room.contains(r.max)) {
                            let by = (room.min - r.min).max(r.max - room.max).max(Vec2::ZERO);
                            faults.push(format!("{what}: {id} {text:?} is {by} over"));
                        }
                    }
                    // Whole at first sight, without scrolling. Only below 575 px one swipes for the last books, on a
                    // page that can be swiped.
                    let edge = size.y - 4.;
                    let swipes = size.x - 2. * cutout < 575.;
                    // The tuning row takes the room of the second row of books.
                    if place == 2 && button.max.y > edge && !swipes && stage < 2 {
                        faults.push(format!("{what}: {id} ends {} below", button.max.y - edge));
                    }
                }
                if seen[0] == 0 || seen[1] != 5 || seen[2] < 7 || seen[3] < 30 {
                    faults.push(format!("{what}: only saw {seen:?}"));
                }
            }
        }
    }
    assert!(faults.is_empty(), "{} faults {faults:#?}", faults.len());
    assert!(
        dearest > 100,
        "no emitter with a price of three digits: {dearest}"
    );
}

#[test]
fn workshop_review_custom_names_and_split_prices() {
    // The trim of a button is 2 px wide, and 4 px on the lit one.
    const FRAME: f32 = 2.;
    let mut faults = vec![];
    for cutout in [0., 44.] {
        let safe = SafeAreaInsets {
            left: cutout,
            right: cutout,
            ..default()
        };
        for usable in [
            522., 575., 576., 579., 606., 621., 622., 627., 640., 667., 720., 740., 741., 742.,
            844.,
        ] {
            let size = Vec2::new(usable + 2. * cutout, 360.);
            for name in ["WWWWWW", "mmmmmmm", "New book (128)"] {
                let what = format!("{size} with {cutout}, {name}");
                let mut core = core::Core::with_mode(Mode::Real);
                core.manual_clock = true;
                core.layout_override = Some(LayoutMode::CompactTouch);
                core.safe_area = safe;
                core.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
                core.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
                core.act(UiAction::Type {
                    id: ids::INPUT_CRAFT_BOOK_NAME.id(),
                    text: name.to_owned(),
                });
                for rune in [
                    "split", "split", "split", "split", "pulse", "ball", "split", "split", "split",
                    "split", "pulse", "ball",
                ] {
                    core.act(UiAction::Click(ids::CARD_CRAFT_RUNE.named(rune).unwrap()));
                }
                core.open_select = None;
                core::with(|c| *c = core);
                let mut app = phone(size, safe);
                for _ in 0..3 {
                    app.update();
                }
                let world = app.world_mut();
                let mut tags = world.query::<(Entity, &view::QaTag)>();
                let rect = |e| {
                    rect_of(
                        world.get::<ComputedNode>(e).unwrap(),
                        world.get::<UiGlobalTransform>(e).unwrap(),
                    )
                };
                let mut seen = [0; 4];
                for (e, tag) in tags.iter(world) {
                    let id = tag.0.as_str();
                    let place = if id == "btn.craft.duel" || id == "btn.craft.save_back" {
                        0
                    } else if id.starts_with("filter.craft.category.") {
                        1
                    } else if id.starts_with("tab.craft.book.")
                        || id == "btn.craft.add_book"
                        || id == "btn.craft.books"
                    {
                        2
                    } else if id.starts_with("card.craft.rune.") {
                        3
                    } else {
                        continue;
                    };
                    seen[place] += 1;
                    let button = rect(e);
                    if button.width() < 44. || button.height() < 44. {
                        faults.push(format!("{what}: {id} is {:?}", button.size()));
                    }
                    let lit = if id == "btn.craft.duel" { 2. } else { 0. };
                    let room = button.inflate(-FRAME - lit);
                    let mut todo = vec![e];
                    while let Some(part) = todo.pop() {
                        if let Some(children) = world.get::<Children>(part) {
                            todo.extend(children.iter());
                        }
                        let text = world.get::<Text>(part).map(|t| t.0.clone());
                        if part == e || text.is_none() && world.get::<ImageNode>(part).is_none() {
                            continue;
                        }
                        // The glyphs can be wider than the box that was left for them.
                        let mut r = rect(part);
                        if let Some(info) = world.get::<bevy::text::TextLayoutInfo>(part) {
                            r = Rect::from_center_size(r.center(), r.size().max(info.size));
                        }
                        if !(room.contains(r.min) && room.contains(r.max)) {
                            let by = (room.min - r.min).max(r.max - room.max).max(Vec2::ZERO);
                            faults.push(format!("{what}: {id} {text:?} is {by} over"));
                        }
                    }
                }
                if seen[0] == 0 || seen[1] != 5 || seen[2] < 7 || seen[3] < 30 {
                    faults.push(format!("{what}: only saw {seen:?}"));
                }
            }
        }
    }
    faults.sort();
    faults.dedup();
    assert!(faults.is_empty(), "{} faults {faults:#?}", faults.len());
}

/// At 640 × 360 with 59 px cutouts Swift lay over 18 px of the seventh spell.
#[test]
fn the_match_buttons_stay_apart_on_every_phone() {
    let sizes = [
        (568., 320.),
        (640., 360.),
        (667., 375.),
        (740., 360.),
        (800., 360.),
        (812., 375.),
        (844., 390.),
        (852., 393.),
        (915., 412.),
        (932., 430.),
    ];
    let mut faults = Vec::new();
    for controls in [
        ui::TouchControlMode::Joystick,
        ui::TouchControlMode::Buttons,
    ] {
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::CompactTouch);
        c.shell.model.set_touch_controls(controls);
        let base = c.shell.model.hud_facts().clone();
        core::with(|core| *core = c);
        for (w, h) in sizes {
            for side in [0., 44., 59.] {
                let size = Vec2::new(w, h);
                let safe = SafeAreaInsets {
                    top: 0.,
                    right: side,
                    bottom: if side > 0. { 21. } else { 0. },
                    left: side,
                };
                core::with(|c| {
                    c.safe_area = safe;
                    c.synced = false;
                });
                let mut app = phone(size, safe);
                for live in [false, true] {
                    let mut facts = base.clone();
                    facts.phase = Some(sim::TurnPhase::Action);
                    if live {
                        facts.phase = Some(sim::TurnPhase::Sandbox);
                        facts.live = Some(HudLive {
                            lives: 3,
                            ..default()
                        });
                    }
                    core::with(|c| c.shell.model.update(UiAction::HudFacts(Box::new(facts))));
                    for _ in 0..3 {
                        app.update();
                    }
                    let bounds = core::with(|c| c.bounds.clone());
                    let at = format!("{w}x{h} cut {side} {controls:?} live {live}");
                    let buttons: Vec<_> = (bounds.iter())
                        .filter(|(id, _)| {
                            let id = id.as_str();
                            id.starts_with("btn.hud.spell.")
                                || id.starts_with("hold.hud.touch.")
                                || id == ids::BTN_HUD_TOUCH_PASS.id().as_str()
                                || id == ids::BTN_HUD_UTILITY.id().as_str()
                        })
                        .collect();
                    let spells = (buttons.iter())
                        .filter(|(id, _)| id.as_str().starts_with("btn.hud.spell."))
                        .count();
                    assert_eq!(spells, sim::SLOTS, "{at}");
                    assert!(bounds.contains_key(&ids::BTN_HUD_UTILITY.id()), "{at}");
                    let pad = (buttons.iter())
                        .filter(|(id, _)| id.as_str().starts_with("hold."))
                        .count();
                    let by_buttons = controls == ui::TouchControlMode::Buttons;
                    assert_eq!(pad, if by_buttons { 3 } else { 0 }, "{at}");
                    let usable = w - 2. * side;
                    // The narrowest phones with cutouts have no room for seven full targets.
                    let least = if usable >= 522. {
                        44
                    } else if usable >= 480. {
                        38
                    } else {
                        33
                    };
                    let ring = crate::pointer::joystick_rest_center(size, safe).x
                        + crate::pointer::JOYSTICK_RADIUS_PX;
                    for (i, (id, a)) in buttons.iter().enumerate() {
                        let spell = id.as_str().starts_with("btn.hud.spell.");
                        if a.w < if spell { least } else { 44 } || a.h < 44 {
                            faults.push(format!("{at}: {id} is small: {a:?}"));
                        }
                        if (a.x as f32) < safe.left
                            || (a.x + a.w) as f32 > w - safe.right
                            || a.y < 0
                            || (a.y + a.h) as f32 > h - safe.bottom
                        {
                            faults.push(format!("{at}: {id} leaves the safe area: {a:?}"));
                        }
                        if spell && !by_buttons && (a.x as f32) < ring {
                            faults.push(format!("{at}: {id} over the stick: {a:?}"));
                        }
                        for (other, b) in &buttons[..i] {
                            if overlap(**a, **b) {
                                faults.push(format!("{at}: {id} {a:?} over {other} {b:?}"));
                            }
                        }
                    }
                    // What fitted before keeps its place.
                    let swift = bounds[&ids::BTN_HUD_UTILITY.id()];
                    if swift.w != if usable >= 546. { 84 } else { 72 } {
                        faults.push(format!("{at}: Swift is {} px wide", swift.w));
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
}

#[test]
fn phone_held_inspect_updates_live_without_jumping_position_or_size() {
    use super::tooltip::{TooltipRoot, TooltipState, setup as setup_tip, update as update_tip};
    use bevy::input::touch::{TouchInput, TouchPhase};
    use bevy::text::TextLayoutInfo;
    use sim::tables::StatusKind;

    let inspect_strip = |world: &mut World,
                         size: Vec2,
                         safe: SafeAreaInsets,
                         what: &str|
     -> (Rect, Visibility, Vec<String>) {
        let (root, vis, root_rect) = {
            let (e, cn, xf, vis) = world
                .query_filtered::<(Entity, &ComputedNode, &UiGlobalTransform, &Visibility), With<TooltipRoot>>()
                .single(world)
                .unwrap();
            (e, *vis, rect_of(cn, xf))
        };
        let mut texts = Vec::new();
        let mut stack = vec![root];
        let mut descendants = Vec::new();
        while let Some(e) = stack.pop() {
            if e != root {
                descendants.push(e);
            }
            if let Some(t) = world.get::<Text>(e) {
                texts.push(t.0.clone());
            }
            if let Some(children) = world.get::<Children>(e) {
                stack.extend(children.iter());
            }
        }
        if vis == Visibility::Visible {
            assert!(
                root_rect.min.x >= safe.left - 0.5
                    && root_rect.max.x <= size.x - safe.right + 0.5
                    && root_rect.min.y >= safe.top - 0.5
                    && root_rect.max.y <= size.y - safe.bottom + 0.5,
                "{what}: strip {root_rect:?} leaves safe area {safe:?} of {size:?}"
            );
            for e in descendants {
                if let (Some(cn), Some(xf)) = (
                    world.get::<ComputedNode>(e),
                    world.get::<UiGlobalTransform>(e),
                ) {
                    if cn.size.x <= 0.5 || cn.size.y <= 0.5 {
                        continue;
                    }
                    let child = rect_of(cn, xf);
                    assert!(
                        child.min.x >= root_rect.min.x - 1.5
                            && child.max.x <= root_rect.max.x + 1.5
                            && child.min.y >= root_rect.min.y - 1.5
                            && child.max.y <= root_rect.max.y + 1.5,
                        "{what}: child {child:?} escapes strip {root_rect:?}"
                    );
                    if let Some(info) = world.get::<TextLayoutInfo>(e) {
                        assert!(
                            info.size.x <= cn.size.x + 8.0 && info.size.y <= cn.size.y + 2.0,
                            "{what}: text {:?} clipped ({:?} > {:?})",
                            world.get::<Text>(e).map(|t| t.0.as_str()),
                            info.size,
                            cn.size
                        );
                    }
                }
            }
        }
        (root_rect, vis, texts)
    };

    let sizes = [
        (Vec2::new(568., 320.), SafeAreaInsets::default()),
        (
            Vec2::new(640., 360.),
            SafeAreaInsets {
                left: 59.,
                right: 59.,
                bottom: 16.,
                ..default()
            },
        ),
        (
            Vec2::new(844., 390.),
            SafeAreaInsets {
                left: 44.,
                right: 44.,
                bottom: 16.,
                ..default()
            },
        ),
    ];

    // 1) Growing/shrinking stains: Wet -> Burning -> Corroding -> None.
    for &(size, safe) in &sizes {
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.safe_area = safe;
        c.layout_override = Some(LayoutMode::CompactTouch);
        let mut facts = c.shell.model.hud_facts().clone();
        facts.artificers[0].stain = Some((StatusKind::Wet, 85));
        c.act(UiAction::HudFacts(Box::new(facts)));
        core::with(|slot| *slot = c);

        let mut app = phone(size, safe);
        app.init_resource::<TooltipState>()
            .add_systems(Update, update_tip.after(sync));
        app.world_mut().run_system_cached(setup_tip).unwrap();
        for _ in 0..3 {
            app.update();
        }
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let stain_id = ids::HUD_ARTIFICER_STAIN.at(0).unwrap();
        let sb = core::with(|c| c.bounds[&stain_id]);
        let hold_pos = Vec2::new(
            sb.x as f32 + sb.w as f32 * 0.5,
            sb.y as f32 + sb.h as f32 * 0.5,
        );
        app.world_mut().write_message(TouchInput {
            phase: TouchPhase::Started,
            position: hold_pos,
            window,
            force: None,
            id: 1,
        });
        for _ in 0..40 {
            app.update();
        }
        let (r_wet, v_wet, t_wet) =
            inspect_strip(app.world_mut(), size, safe, &format!("{size} Wet"));
        assert_eq!(v_wet, Visibility::Visible);
        assert!(
            t_wet.iter().any(|s| s == "Wet") && t_wet.iter().any(|s| s == "Gauge: 85%"),
            "{t_wet:?}"
        );

        for (kind, gauge, name) in [
            (StatusKind::Burning, 40, "Burning"),
            (StatusKind::Corroding, 65, "Corroding"),
        ] {
            core::with(|c| {
                let mut f = c.shell.model.hud_facts().clone();
                f.artificers[0].stain = Some((kind, gauge));
                c.act(UiAction::HudFacts(Box::new(f)));
            });
            for _ in 0..5 {
                app.update();
            }
            let what = format!("{size} {name}");
            let (r_now, v_now, t_now) = inspect_strip(app.world_mut(), size, safe, &what);
            assert_eq!(v_now, Visibility::Visible);
            assert!(
                t_now.iter().any(|s| s == name)
                    && t_now.iter().any(|s| s == &format!("Gauge: {gauge}%")),
                "{what}: strip must follow live stain update: {t_now:?}"
            );
            assert!(
                (r_now.width() - r_wet.width()).abs() <= 1.0
                    && (r_now.min.x - r_wet.min.x).abs() <= 1.0,
                "{what}: width/left jumped ({r_wet:?} -> {r_now:?})"
            );
            assert!(
                (r_now.max.y - r_wet.max.y).abs() <= 1.0,
                "{what}: anchored bottom edge jumped ({r_wet:?} -> {r_now:?})"
            );
        }

        // Stain clears -> closes immediately.
        core::with(|c| {
            let mut f = c.shell.model.hud_facts().clone();
            f.artificers[0].stain = None;
            c.act(UiAction::HudFacts(Box::new(f)));
        });
        for _ in 0..2 {
            app.update();
        }
        let (_, v_gone, t_gone) =
            inspect_strip(app.world_mut(), size, safe, &format!("{size} gone"));
        assert_eq!(v_gone, Visibility::Hidden);
        assert!(t_gone.is_empty());
    }

    // 2) Growing spell status: "Ready" -> "Locked Round 1 - heavy spell" at all 3 sizes.
    for &(size, safe) in &sizes {
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.safe_area = safe;
        c.layout_override = Some(LayoutMode::CompactTouch);
        let legacy_heavy = {
            let tables = &c.shell.model.catalog().tables;
            let m = |name: &str| {
                let idx = tables
                    .modules
                    .iter()
                    .position(|r| r.id == name)
                    .unwrap_or_else(|| panic!("missing module {name}"))
                    as u8;
                sim::ModuleRef {
                    module: idx,
                    material: None,
                }
            };
            let rail = vec![m("triple_cast"), m("heavy_mortar"), m("meteor_orb")];
            assert!(sim::legacy_ultimate(tables, &rail));
            sim::SpellRef(rail)
        };
        let mut lobby = Box::new(c.shell.model.room().unwrap().lobby.clone());
        let mut book = c.shell.model.hud_book_ref().clone();
        book.spells[0] = legacy_heavy;
        lobby.seats[0].spellbook = Some(book);
        c.act(UiAction::RoomJoined {
            lobby,
            seat: Some(sim::SeatId(0)),
        });
        let ult_slot = 0usize;
        let mut f = c.shell.model.hud_facts().clone();
        f.round = 2;
        f.spell_cooldowns = [0; sim::SLOTS];
        c.act(UiAction::HudFacts(Box::new(f)));
        core::with(|slot| *slot = c);

        let mut app = phone(size, safe);
        app.init_resource::<TooltipState>()
            .add_systems(Update, update_tip.after(sync));
        app.world_mut().run_system_cached(setup_tip).unwrap();
        for _ in 0..3 {
            app.update();
        }
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let spell_id = ids::BTN_HUD_SPELL.at(ult_slot as u16).unwrap();
        let b = core::with(|c| c.bounds[&spell_id]);
        let hold_pos = Vec2::new(b.x as f32 + b.w as f32 * 0.5, b.y as f32 + b.h as f32 * 0.5);
        app.world_mut().write_message(TouchInput {
            phase: TouchPhase::Started,
            position: hold_pos,
            window,
            force: None,
            id: 2,
        });
        for _ in 0..40 {
            app.update();
        }
        let (r0, v0, t0) = inspect_strip(app.world_mut(), size, safe, &format!("{size} Ready"));
        assert_eq!(v0, Visibility::Visible);
        assert!(t0.iter().any(|s| s == "Ready"), "{t0:?}");

        core::with(|c| {
            let mut f = c.shell.model.hud_facts().clone();
            f.round = 1;
            f.spell_cooldowns[ult_slot] = 1;
            c.act(UiAction::HudFacts(Box::new(f)));
        });
        for _ in 0..5 {
            app.update();
        }
        let (r1, v1, t1) = inspect_strip(
            app.world_mut(),
            size,
            safe,
            &format!("{size} Locked Round 1"),
        );
        assert_eq!(v1, Visibility::Visible);
        assert!(
            t1.iter().any(|s| s == "Locked Round 1 - heavy spell"),
            "{size}: expected full Locked Round 1 chip: {t1:?}"
        );
        assert!(
            (r1.width() - r0.width()).abs() <= 1.0
                && (r1.min.x - r0.min.x).abs() <= 1.0
                && (r1.min.y - r0.min.y).abs() <= 1.0,
            "{size}: top-anchored spell strip jumped ({r0:?} -> {r1:?})"
        );
    }

    // 3) Rotation / safe-area change drops cached geometry and adopts held element's new rect.
    {
        let s0 = Vec2::new(844., 390.);
        let safe0 = SafeAreaInsets {
            left: 44.,
            right: 44.,
            bottom: 16.,
            ..default()
        };
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.safe_area = safe0;
        c.layout_override = Some(LayoutMode::CompactTouch);
        core::with(|slot| *slot = c);

        let mut app = phone(s0, safe0);
        app.init_resource::<TooltipState>()
            .add_systems(Update, update_tip.after(sync));
        app.world_mut().run_system_cached(setup_tip).unwrap();
        for _ in 0..3 {
            app.update();
        }
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let spell_id = ids::BTN_HUD_SPELL.at(0).unwrap();
        let b0 = core::with(|c| c.bounds[&spell_id]);
        app.world_mut().write_message(TouchInput {
            phase: TouchPhase::Started,
            position: Vec2::new(
                b0.x as f32 + b0.w as f32 * 0.5,
                b0.y as f32 + b0.h as f32 * 0.5,
            ),
            window,
            force: None,
            id: 3,
        });
        for _ in 0..40 {
            app.update();
        }
        let (r0, _, _) = inspect_strip(app.world_mut(), s0, safe0, "rotate before");
        assert!((r0.width() - 560.0).abs() <= 2.0, "{r0:?}");

        // Rotate / change to 640x360 with 59 px cutouts while finger stays open.
        let s1 = Vec2::new(640., 360.);
        let safe1 = SafeAreaInsets {
            left: 59.,
            right: 59.,
            bottom: 16.,
            ..default()
        };
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .resolution
            .set(s1.x, s1.y);
        let mut cams = app.world_mut().query::<&mut Camera>();
        for mut cam in cams.iter_mut(app.world_mut()) {
            cam.computed.target_info = Some(RenderTargetInfo {
                physical_size: s1.as_uvec2(),
                scale_factor: 1.,
            });
        }
        *app.world_mut().resource_mut::<SafeAreaInsets>() = safe1;
        core::with(|c| {
            c.safe_area = safe1;
            c.synced = false;
        });
        for _ in 0..5 {
            app.update();
        }
        let (r1, v1, _) = inspect_strip(app.world_mut(), s1, safe1, "rotate after");
        assert_eq!(v1, Visibility::Visible);
        assert!(
            r1.width() < r0.width() - 40.0,
            "strip width must re-layout after rotation ({r0:?} -> {r1:?})"
        );
    }

    // 4) On 568x320, a growing strip stays clear of the held element on its side (small gap)
    //    by shortening only the summary with "..." after mono_ascii & wrapping.
    {
        let size = Vec2::new(568., 320.);
        let safe = SafeAreaInsets::default();
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.safe_area = safe;
        c.layout_override = Some(LayoutMode::CompactTouch);
        let watchers: Vec<String> = (1..=90).map(|i| format!("WatcherName{i:02}")).collect();
        c.act(UiAction::Watchers(watchers));
        core::with(|slot| *slot = c);

        let mut app = phone(size, safe);
        app.init_resource::<TooltipState>()
            .add_systems(Update, update_tip.after(sync));
        app.world_mut().run_system_cached(setup_tip).unwrap();
        for _ in 0..3 {
            app.update();
        }
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let watch_id = ids::BTN_HUD_WATCHERS.id();
        let wb = core::with(|c| c.bounds[&watch_id]);
        app.world_mut().write_message(TouchInput {
            phase: TouchPhase::Started,
            position: Vec2::new(
                wb.x as f32 + wb.w as f32 * 0.5,
                wb.y as f32 + wb.h as f32 * 0.5,
            ),
            window,
            force: None,
            id: 4,
        });
        for _ in 0..45 {
            app.update();
        }
        let (strip, vis, texts) = inspect_strip(app.world_mut(), size, safe, "568x320 overflow");
        assert_eq!(vis, Visibility::Visible);
        assert!(
            strip.min.y >= (wb.y + wb.h) as f32 + 6.0,
            "strip {strip:?} must stay clear of top held button {wb:?}"
        );
        let summary = texts
            .iter()
            .find(|t| t.contains("WatcherName01"))
            .expect("watcher summary rendered");
        assert!(
            summary.ends_with("...") && summary.contains('|') && !summary.contains('·'),
            "overflowing summary must shorten after mono_ascii & wrapping: {summary:?}"
        );
    }

    // 5) Held multi-stage spell on 568x320 (with and without 59 px cutouts) stays clear of the
    //    held spell button at the bottom while keeping all chips and keyword lines intact.
    for safe in [
        SafeAreaInsets::default(),
        SafeAreaInsets {
            left: 59.,
            right: 59.,
            bottom: 16.,
            ..default()
        },
    ] {
        let size = Vec2::new(568., 320.);
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.safe_area = safe;
        c.layout_override = Some(LayoutMode::CompactTouch);
        let long_spell = {
            let tables = &c.shell.model.catalog().tables;
            let m = |name: &str| {
                let idx = tables
                    .modules
                    .iter()
                    .position(|r| r.id == name)
                    .unwrap_or_else(|| panic!("missing module {name}"))
                    as u8;
                sim::ModuleRef {
                    module: idx,
                    material: None,
                }
            };
            sim::SpellRef(vec![
                m("ball"),
                m("straight"),
                m("explosive"),
                m("trail"),
                m("size_up"),
                m("on_impact"),
                m("ball"),
                m("split"),
                m("explosive"),
                m("on_expire"),
                m("gas"),
            ])
        };
        let mut lobby = Box::new(c.shell.model.room().unwrap().lobby.clone());
        let mut book = c.shell.model.hud_book_ref().clone();
        book.spells[0] = long_spell;
        lobby.seats[0].spellbook = Some(book);
        c.act(UiAction::RoomJoined {
            lobby,
            seat: Some(sim::SeatId(0)),
        });
        core::with(|slot| *slot = c);

        let mut app = phone(size, safe);
        app.init_resource::<TooltipState>()
            .add_systems(Update, update_tip.after(sync));
        app.world_mut().run_system_cached(setup_tip).unwrap();
        for _ in 0..3 {
            app.update();
        }
        let window = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let spell_id = ids::BTN_HUD_SPELL.at(0).unwrap();
        let sb = core::with(|c| c.bounds[&spell_id]);
        app.world_mut().write_message(TouchInput {
            phase: TouchPhase::Started,
            position: Vec2::new(
                sb.x as f32 + sb.w as f32 * 0.5,
                sb.y as f32 + sb.h as f32 * 0.5,
            ),
            window,
            force: None,
            id: 5,
        });
        for _ in 0..45 {
            app.update();
        }
        let what = format!("568x320 held spell safe={safe:?}");
        let (strip, vis, texts) = inspect_strip(app.world_mut(), size, safe, &what);
        assert_eq!(vis, Visibility::Visible);
        assert!(
            strip.max.y <= sb.y as f32 - 6.0,
            "{what}: strip {strip:?} must stay clear of held spell {sb:?}"
        );
        assert!(
            texts.iter().any(|t| t == "Ready"),
            "{what}: status chip must remain complete: {texts:?}"
        );
    }

    core::with(|c| *c = core::Core::new());
}

#[test]
fn desktop_anvil_notices_clear_cards_prices_and_test_cavern() {
    use std::time::Duration;
    use ui::shell::Storage;

    let sizes = [
        Vec2::new(800., 600.),
        Vec2::new(1024., 600.),
        Vec2::new(1280., 720.),
        Vec2::new(1920., 1080.),
        Vec2::new(2560., 1080.),
        Vec2::new(2560., 1440.),
    ];
    let party_welcome = |count: usize| {
        UiAction::Party(ui::PartyUiEvent::Welcome {
            member_id: proto::MemberId(2),
            state: Box::new(proto::PartyState {
                code: proto::PartyCode("23456789ABCDE".into()),
                leader: proto::MemberId(1),
                members: (0..count)
                    .map(|i| proto::PartyMember {
                        id: proto::MemberId(i as u16 + 1),
                        name: format!("Friend {i}"),
                        online: true,
                        presence: if i == 0 {
                            proto::Presence::InMatch
                        } else {
                            proto::Presence::AtStation(1)
                        },
                    })
                    .collect(),
                open: true,
                members_can_launch: true,
                lab: None,
                practice: None,
                game: Some(proto::RoomCode("ABC234".into())),
                watchable: true,
                live_watch: Some(proto::LiveWatch::All),
            }),
        })
    };

    let mut errors = BTreeSet::new();
    for size in sizes {
        for (mode_name, three, with_party, full_books) in [
            ("one", false, false, false),
            ("three", true, false, false),
            ("three+party", true, true, false),
            ("three+party+full_books", true, true, true),
        ] {
            let mut c = core::Core::with_mode(Mode::Real);
            c.shell.storage.save(ui::model::keys::DISPLAY_NAME, b"Ada");
            c.manual_clock = true;
            c.layout_override = Some(LayoutMode::Desktop);
            c.shell.model.set_layout(LayoutMode::Desktop);
            if with_party {
                c.act(party_welcome(if full_books { 8 } else { 2 }));
            }
            c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
            if full_books {
                for _ in 0..7 {
                    c.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
                }
            }
            if three {
                c.act(UiAction::LateReturn);
                c.act(UiAction::ReplayImportFailed(
                    "Not a valid replay code (expected arrp1.… container)".into(),
                ));
            }
            c.act(UiAction::Profile(ui::ProfileEvent::Notice(
                ui::codex::FULL.into(),
            )));
            core::with(|slot| *slot = c);
            let mut app = phone(size, SafeAreaInsets::default());
            for _ in 0..6 {
                app.update();
            }
            let what = format!("{size} {mode_name}");
            let check_layout = |what: &str, errors: &mut BTreeSet<String>| {
                core::with(|c| {
                    let visible_toasts: Vec<(QaId, ui::Rect)> = c
                        .bounds
                        .iter()
                        .filter(|(id, _)| id.as_str().starts_with("toast."))
                        .map(|(id, &r)| (id.clone(), r))
                        .collect();
                    if visible_toasts.is_empty() {
                        errors.insert(format!("{what}: no visible toasts"));
                        return;
                    }
                    let testbox_y = c
                        .bounds
                        .get(&ids::CANVAS_CRAFT_TESTBOX.id())
                        .map_or(0, |r| r.y);
                    let mut cards_checked = 0;
                    let mut prices_checked = 0;
                    let mut testbox_checked = false;
                    let max_h = visible_toasts.iter().map(|(_, r)| r.h).max().unwrap_or(0);
                    if max_h < 22 {
                        errors.insert(format!(
                            "{what}: visible toasts too short (max_h={max_h}): {visible_toasts:?}"
                        ));
                    }
                    for (toast_id, toast) in &visible_toasts {
                        if toast.x < 0
                            || toast.y < 0
                            || toast.x + toast.w > size.x as i32
                            || toast.y + toast.h > size.y as i32
                            || toast.w < 100
                        {
                            errors.insert(format!(
                                "{what}: {toast_id} out of viewport or tiny: {toast:?}"
                            ));
                        }
                        // Never sit in a sliver above the testbox preview.
                        if toast.y + toast.h <= testbox_y + 2 {
                            errors.insert(format!(
                                "{what}: {toast_id} {toast:?} placed above testbox y={testbox_y}"
                            ));
                        }
                        for (other, &r) in &c.bounds {
                            if other.as_str().starts_with("toast.") {
                                continue;
                            }
                            let key = other.as_str();
                            let protected = key.starts_with("card.craft.rune.")
                                || key.starts_with("slot.craft.rune.")
                                || key.starts_with("meter.craft.")
                                || key.starts_with("readout.craft.")
                                || key == "canvas.craft.testbox"
                                || key == "btn.craft.testbox_reset"
                                || key.starts_with("tab.craft.")
                                || key.starts_with("filter.craft.")
                                || key.starts_with("btn.craft.")
                                || key.starts_with("panel.party.")
                                || key.starts_with("btn.party.")
                                || key == "list.party.members";
                            if key.starts_with("card.craft.rune.") {
                                cards_checked += 1;
                            }
                            if key.starts_with("meter.craft.") || key.starts_with("readout.craft.")
                            {
                                prices_checked += 1;
                            }
                            if key == "canvas.craft.testbox" {
                                testbox_checked = true;
                            }
                            if protected && overlap(*toast, r) {
                                errors.insert(format!(
                                    "{what}: {toast_id} {toast:?} covers {key} {r:?}"
                                ));
                            }
                        }
                    }
                    assert!(cards_checked >= 8, "{what}: expected rune cards");
                    assert!(
                        prices_checked >= 2,
                        "{what}: expected price/budget readouts"
                    );
                    assert!(testbox_checked, "{what}: expected testbox fire area");
                    if full_books {
                        let book_count = c
                            .shell
                            .snapshot_arc()
                            .nodes
                            .keys()
                            .filter(|k| k.as_str().starts_with("tab.craft.book."))
                            .count();
                        assert!(
                            book_count >= 8,
                            "{what}: expected full book list, got {book_count}"
                        );
                        assert!(
                            c.bounds.contains_key(&ids::LIST_PARTY_MEMBERS.id()),
                            "{what}: expected party roster in left column"
                        );
                    }
                });
            };
            check_layout(&what, &mut errors);

            // At 2560x1080 with 3 notices, all 3 move cleanly below the books in the left column.
            if size == Vec2::new(2560., 1080.) && three && !with_party {
                core::with(|c| {
                    let visible: Vec<_> = c
                        .bounds
                        .iter()
                        .filter(|(id, _)| id.as_str().starts_with("toast."))
                        .collect();
                    assert_eq!(visible.len(), 3, "{what}: expected all 3 notices visible");
                    for (id, r) in visible {
                        assert!(r.x < 100, "{what}: expected {id} below books, got {r:?}");
                    }
                });
            }

            // Advance real time via c.tick() to exercise scrolling overflow and clean expiry.
            if three && with_party && !full_books && size == Vec2::new(1024., 600.) {
                for step in 0..3 {
                    core::with(|c| c.tick(500));
                    app.world_mut()
                        .resource_mut::<Time<Real>>()
                        .advance_by(Duration::from_millis(500));
                    app.update();
                    app.update();
                    check_layout(&format!("{what} tick {}", (step + 1) * 500), &mut errors);
                }
                core::with(|c| c.tick(6000));
                app.update();
                app.update();
                core::with(|c| {
                    let left: Vec<_> = c
                        .bounds
                        .keys()
                        .filter(|id| id.as_str().starts_with("toast."))
                        .collect();
                    assert!(left.is_empty(), "{what}: toasts did not expire: {left:?}");
                });
            }
        }
    }
    core::with(|c| *c = core::Core::new());
    assert!(errors.is_empty(), "{errors:#?}");
}

#[test]
fn phone_live_overflowing_spell_keeps_shortened_text_on_next_frame_status_change() {
    use super::tooltip::{
        TooltipRoot, TooltipState, TooltipSummary, setup as setup_tip, update as update_tip,
    };
    use bevy::input::touch::{TouchInput, TouchPhase};

    let size = Vec2::new(568., 320.);
    let safe = SafeAreaInsets::default();
    let mut c = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut c, 0);
    c.manual_clock = true;
    c.safe_area = safe;
    c.layout_override = Some(LayoutMode::CompactTouch);

    let huge_spell = {
        let tables = &c.shell.model.catalog().tables;
        let m = |name: &str| {
            let idx = tables
                .modules
                .iter()
                .position(|r| r.id == name)
                .unwrap_or_else(|| panic!("missing module {name}")) as u8;
            sim::ModuleRef {
                module: idx,
                material: None,
            }
        };
        let mut rail = Vec::new();
        for _ in 0..6 {
            rail.extend([
                m("ball"),
                m("straight"),
                m("explosive"),
                m("trail"),
                m("size_up"),
                m("on_impact"),
            ]);
        }
        rail.push(m("gas"));
        sim::SpellRef(rail)
    };
    let mut lobby = Box::new(c.shell.model.room().unwrap().lobby.clone());
    ui::model::live_mode::WORDS[0].mode.set(&mut lobby.config);
    let mut book = c.shell.model.hud_book_ref().clone();
    book.spells[0] = huge_spell;
    lobby.seats[0].spellbook = Some(book);
    c.act(UiAction::RoomJoined {
        lobby,
        seat: Some(sim::SeatId(0)),
    });
    let set_live_status = |c: &mut core::Core, cd: u8, recovery_ticks: u16| {
        let mut f = c.shell.model.hud_facts().clone();
        f.phase = Some(sim::TurnPhase::Sandbox);
        f.spell_cooldowns[0] = cd;
        f.live = Some(HudLive {
            lives: 3,
            recovery_ticks,
            ..Default::default()
        });
        c.act(UiAction::HudFacts(Box::new(f)));
    };
    set_live_status(&mut c, 4, 0);
    core::with(|slot| *slot = c);

    let mut app = phone(size, safe);
    app.init_resource::<TooltipState>()
        .add_systems(Update, update_tip.after(sync));
    app.world_mut().run_system_cached(setup_tip).unwrap();
    for _ in 0..3 {
        app.update();
    }
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    let spell_id = ids::BTN_HUD_SPELL.at(0).unwrap();
    let sb = core::with(|c| c.bounds[&spell_id]);

    app.world_mut().write_message(TouchInput {
        phase: TouchPhase::Started,
        position: Vec2::new(
            sb.x as f32 + sb.w as f32 * 0.5,
            sb.y as f32 + sb.h as f32 * 0.5,
        ),
        window,
        force: None,
        id: 1,
    });
    for _ in 0..45 {
        app.update();
    }

    let read_strip = |world: &mut World| {
        let (root, vis, strip) = {
            let (e, cn, xf, vis) = world
                .query_filtered::<(Entity, &ComputedNode, &UiGlobalTransform, &Visibility), With<TooltipRoot>>()
                .single(world)
                .unwrap();
            (e, *vis, rect_of(cn, xf))
        };
        let summary = world
            .query_filtered::<&Text, With<TooltipSummary>>()
            .single(world)
            .expect("summary text exists")
            .0
            .clone();
        let mut texts = Vec::new();
        let mut stack = vec![root];
        while let Some(e) = stack.pop() {
            if let Some(t) = world.get::<Text>(e) {
                texts.push(t.0.clone());
            }
            if let Some(children) = world.get::<Children>(e) {
                stack.extend(children.iter());
            }
        }
        (vis, strip, summary, texts)
    };

    let (vis0, strip0, sum0, texts0) = read_strip(app.world_mut());
    assert_eq!(vis0, Visibility::Visible);
    assert!(
        sum0.ends_with("..."),
        "full spell text must overflow and shorten on 568x320: {sum0:?}"
    );
    assert!(
        strip0.max.y <= sb.y as f32 - 6.0,
        "initial strip {strip0:?} must stay clear of held spell {sb:?}"
    );
    assert!(
        texts0.iter().any(|t| t == "Ready in 4 seconds"),
        "{texts0:?}"
    );

    // Change live status and inspect the VERY NEXT FRAME (1 update, not 5):
    // must keep the shortened summary and never flash full text over the held spell.
    for (cd, recovery, expected) in [
        (3, 0, "Ready in 3 seconds"),
        (0, 24, "Recovering 0.4s"),
        (0, 18, "Recovering 0.3s"),
        (0, 0, "Ready"),
    ] {
        core::with(|c| set_live_status(c, cd, recovery));
        app.update();
        let (vis, strip, sum, texts) = read_strip(app.world_mut());
        assert_eq!(vis, Visibility::Visible, "{expected}");
        assert!(
            texts.iter().any(|t| t == expected),
            "{expected}: missing updated status chip on very next frame: {texts:?}"
        );
        assert!(
            sum.ends_with("..."),
            "{expected}: status change dropped shortened summary on very next frame: {sum:?}"
        );
        assert!(
            strip.max.y <= sb.y as f32 - 6.0,
            "{expected}: strip {strip:?} flickered over held spell {sb:?} on very next frame"
        );
    }

    // Longer status after Ready must still keep shortened text on Frame 1 and stay clear after re-measure.
    core::with(|c| set_live_status(c, 15, 0));
    app.update();
    let (_, strip_f1, sum_f1, texts_f1) = read_strip(app.world_mut());
    assert!(
        texts_f1.iter().any(|t| t == "Ready in 15 seconds"),
        "{texts_f1:?}"
    );
    assert!(
        sum_f1.ends_with("..."),
        "must keep shortened form on longer status frame 1: {sum_f1:?}"
    );
    assert!(
        strip_f1.max.y <= sb.y as f32 - 6.0,
        "longer status frame 1 {strip_f1:?} covered held spell {sb:?}"
    );
    app.update();
    let (_, strip_f2, _, _) = read_strip(app.world_mut());
    assert!(
        strip_f2.max.y <= sb.y as f32 - 6.0,
        "longer status after re-measure {strip_f2:?} covered held spell {sb:?}"
    );

    core::with(|c| *c = core::Core::new());
}

#[test]
fn desktop_anvil_three_notices_never_flash_over_header_on_first_frames() {
    use ui::shell::Storage;

    let size = Vec2::new(2560., 1080.);
    // Test both mid-session arrival (checks Right probe frame 1 directly) and initial arrival
    // with full party + full books (checks both Right and Left probe frames before Scroll).
    for (case_name, with_party_and_books, arrive_after_open, expect_left) in [
        ("three_notices_after_open", false, true, true),
        ("three_notices_party_and_books", true, false, false),
        (
            "three_notices_party_and_books_after_open",
            true,
            true,
            false,
        ),
    ] {
        let mut c = core::Core::with_mode(Mode::Real);
        c.shell.storage.save(ui::model::keys::DISPLAY_NAME, b"Ada");
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::Desktop);
        c.shell.model.set_layout(LayoutMode::Desktop);
        if with_party_and_books {
            c.act(UiAction::Party(ui::PartyUiEvent::Welcome {
                member_id: proto::MemberId(2),
                state: Box::new(proto::PartyState {
                    code: proto::PartyCode("23456789ABCDE".into()),
                    leader: proto::MemberId(1),
                    members: (0..8)
                        .map(|i| proto::PartyMember {
                            id: proto::MemberId(i as u16 + 1),
                            name: format!("Friend {i}"),
                            online: true,
                            presence: if i == 0 {
                                proto::Presence::InMatch
                            } else {
                                proto::Presence::AtStation(1)
                            },
                        })
                        .collect(),
                    open: true,
                    members_can_launch: true,
                    lab: None,
                    practice: None,
                    game: Some(proto::RoomCode("ABC234".into())),
                    watchable: true,
                    live_watch: Some(proto::LiveWatch::All),
                }),
            }));
        }
        c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        if with_party_and_books {
            for _ in 0..7 {
                c.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
            }
        }
        let fire_notices = |c: &mut core::Core| {
            c.act(UiAction::LateReturn);
            c.act(UiAction::ReplayImportFailed(
                "Not a valid replay code (expected arrp1.… container)".into(),
            ));
            c.act(UiAction::Profile(ui::ProfileEvent::Notice(
                ui::codex::FULL.into(),
            )));
        };
        if !arrive_after_open {
            fire_notices(&mut c);
        }
        core::with(|slot| *slot = c);

        let mut app = phone(size, SafeAreaInsets::default());
        if arrive_after_open {
            for _ in 0..3 {
                app.update();
            }
            core::with(fire_notices);
        }
        let mut final_visible = 0usize;
        for frame in 1..=6 {
            app.update();
            let header_rects: Vec<(QaId, ui::Rect)> = core::with(|c| {
                c.bounds
                    .iter()
                    .filter(|(id, _)| {
                        matches!(
                            id.as_str(),
                            "btn.craft.cancel"
                                | "input.craft.book_name"
                                | "input.craft.spell_name"
                                | "btn.craft.combos"
                                | "btn.craft.export"
                                | "btn.craft.import"
                                | "btn.party.open"
                                | "btn.feedback.open"
                                | "btn.craft.duel"
                                | "btn.craft.save_back"
                        )
                    })
                    .map(|(id, &r)| (id.clone(), r))
                    .collect()
            });
            let testbox_y = core::with(|c| {
                c.bounds
                    .get(&ids::CANVAS_CRAFT_TESTBOX.id())
                    .map_or(0, |r| r.y)
            });
            let world = app.world_mut();
            let mut q = world.query::<(
                &QaTag,
                &ComputedNode,
                &UiGlobalTransform,
                &InheritedVisibility,
            )>();
            let mut visible_now = 0usize;
            for (tag, cn, xf, vis) in q.iter(world) {
                if !tag.0.as_str().starts_with("toast.") || !vis.get() {
                    continue;
                }
                visible_now += 1;
                let r = rect_of(cn, xf);
                let qr = to_qa_rect(r);
                assert!(
                    qr.y + qr.h > testbox_y + 2,
                    "{case_name} frame {frame}: visible {} at {qr:?} flashed above testbox y={testbox_y}",
                    tag.0
                );
                for (hid, hr) in &header_rects {
                    assert!(
                        !overlap(qr, *hr),
                        "{case_name} frame {frame}: visible {} at {qr:?} flashed over header {} {hr:?}",
                        tag.0,
                        hid
                    );
                }
                if expect_left && frame == 6 {
                    assert!(
                        qr.x < 100,
                        "{case_name} frame 6: expected {} below books in left column, got {qr:?}",
                        tag.0
                    );
                }
            }
            final_visible = visible_now;
        }
        assert_eq!(
            final_visible, 3,
            "{case_name}: all 3 notices must be visible by frame 6"
        );
    }
    core::with(|c| *c = core::Core::new());
}

/// The spells with the longest lines on their card: every emitter after every other one, as they are and as
/// strong as they get, and a chain long enough for two-digit places.
fn spells_with_the_longest_lines(t: &sim::Tables) -> Vec<sim::SpellRef> {
    let mut parts: Vec<String> = ["ball", "line"].map(String::from).to_vec();
    for brush in ["liquid", "gas element"] {
        let id = brush.split(' ').next_back().unwrap();
        let module = t.modules.iter().find(|m| m.id == id).unwrap();
        let names = module.materials.iter().filter_map(|&m| t.mat(m));
        parts.extend(names.map(|m| format!("{brush}:{}", m.name)));
    }
    let chain = |n: usize| vec!["ball explosive"; n].join(" on_impact ");
    let mut specs = vec![
        chain(12),
        format!(
            "{} power_up on_impact ball split explosive power_up",
            chain(11)
        ),
    ];
    for first in &parts {
        for second in &parts {
            for more in ["", " split", " split explosive power_up"] {
                specs.push(format!("{first}{more} on_impact {second}{more}"));
            }
        }
    }
    let mut wide: Vec<_> = specs
        .iter()
        .filter_map(|spec| content::starter::recipe(t, 0, spec).ok())
        .map(|spell| {
            let chips = ui::model::spell_card_lines(t, &spell.0);
            let longest = chips.iter().map(|c| c.chars().count()).max();
            (longest.unwrap_or(0), spell)
        })
        .collect();
    assert!(wide.len() > 300, "only {} spells", wide.len());
    wide.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    wide.truncate(21);
    wide.into_iter().map(|(_, spell)| spell).collect()
}

/// "All rays: Ball hits 42 · ..." of Crater Fan ran 75 px over the right edge of its card.
#[test]
fn every_line_of_a_spells_card_stays_inside_the_card() {
    use super::tooltip::{TooltipRoot, TooltipState, setup as setup_tip, update as update_tip};
    use std::time::Duration;

    let tables = crate::play::real_catalog().tables.clone();
    let mut books: Vec<(String, Vec<sim::SpellRef>)> = (crate::play::real_catalog().presets.iter())
        .map(|b| {
            (
                b.name.clone(),
                b.spells.iter().chain(&b.ultimates).cloned().collect(),
            )
        })
        .collect();
    let long = spells_with_the_longest_lines(&tables);
    books.extend(
        long.chunks(7)
            .map(|c| ("the longest lines".into(), c.to_vec())),
    );

    for size in [Vec2::new(1280., 720.), Vec2::new(1024., 600.)] {
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::Desktop);
        c.shell.model.set_layout(LayoutMode::Desktop);
        core::with(|slot| *slot = c);
        let mut app = phone(size, SafeAreaInsets::default());
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_millis(50),
        ))
        .init_resource::<TooltipState>()
        .add_systems(Update, update_tip.after(sync));
        app.world_mut().run_system_cached(setup_tip).unwrap();
        let point = |app: &mut App, at: Option<Vec2>| {
            let world = app.world_mut();
            let mut windows = world.query_filtered::<&mut Window, With<PrimaryWindow>>();
            let mut window = windows.single_mut(world).unwrap();
            window.set_cursor_position(at);
        };
        let (mut cards, mut wrapped) = (0, 0);
        for (name, spells) in &books {
            core::with(|c| {
                let mut lobby = Box::new(c.shell.model.room().unwrap().lobby.clone());
                let mut book = c.shell.model.hud_book_ref().clone();
                let slots = book.spells.len();
                for (i, spell) in spells.iter().enumerate() {
                    match i.checked_sub(slots) {
                        None => book.spells[i] = spell.clone(),
                        Some(i) => book.ultimates[i] = spell.clone(),
                    }
                }
                lobby.seats[0].spellbook = Some(book);
                c.act(UiAction::RoomJoined {
                    lobby,
                    seat: Some(sim::SeatId(0)),
                });
                let mut f = c.shell.model.hud_facts().clone();
                f.phase = Some(sim::TurnPhase::Action);
                f.active_seat = Some(sim::SeatId(0));
                f.round = 2;
                c.act(UiAction::HudFacts(Box::new(f)));
            });
            for (slot, spell) in spells.iter().enumerate() {
                let at = format!("{size} {name}, spell {}", slot + 1);
                point(&mut app, None);
                for _ in 0..3 {
                    app.update();
                }
                let id = ids::BTN_HUD_SPELL.at(slot as u16).unwrap();
                let button = core::with(|c| c.bounds[&id]);
                let middle = Vec2::new(
                    button.x as f32 + button.w as f32 * 0.5,
                    button.y as f32 + button.h as f32 * 0.5,
                );
                point(&mut app, Some(middle));
                let world = app.world_mut();
                let mut roots = world.query_filtered::<(Entity, &Visibility), With<TooltipRoot>>();
                let mut open = None;
                for _ in 0..12 {
                    app.update();
                    let (e, shown) = roots.single(app.world()).unwrap();
                    if *shown == Visibility::Visible {
                        open = Some(e);
                        break;
                    }
                }
                let root = open.unwrap_or_else(|| panic!("{at}: no card"));
                app.update();
                let world = app.world();
                let rect = |e| {
                    rect_of(
                        world.get::<ComputedNode>(e).unwrap(),
                        world.get::<UiGlobalTransform>(e).unwrap(),
                    )
                };
                let card = rect(root);
                assert!(
                    card.min.cmpge(Vec2::ZERO).all()
                        && card.max.x <= size.x
                        && card.max.y < button.y as f32,
                    "{at}: the card {card:?}"
                );
                let wanted = ui::model::spell_card_lines(&tables, &spell.0);
                let mut lines = 0;
                let mut stack = vec![root];
                while let Some(e) = stack.pop() {
                    stack.extend(world.get::<Children>(e).into_iter().flat_map(|c| c.iter()));
                    let Some(text) = world.get::<Text>(e) else {
                        continue;
                    };
                    let (r, ink) = (rect(e), world.get::<bevy::text::TextLayoutInfo>(e).unwrap());
                    // The space at which a line wraps counts as ink, and hangs over.
                    assert!(
                        r.min.x >= card.min.x + 8.
                            && r.max.x <= card.max.x - 8.
                            && ink.size.x <= r.width() + 8.,
                        "{at}: {:?} {r:?} needs {:?} inside {card:?}",
                        text.0,
                        ink.size
                    );
                    assert!(ink.size.y <= r.height() + 1., "{at}: {:?} is cut", text.0);
                    if wanted
                        .iter()
                        .any(|w| super::tooltip::mono_ascii(w) == text.0)
                    {
                        lines += 1;
                        // One row is 13 px high, or 11 px on the smaller page.
                        wrapped += u32::from(ink.size.y > 16.);
                    }
                }
                assert!(lines >= wanted.len(), "{at}: {lines} of {wanted:?}");
                cards += 1;
            }
        }
        println!("{size}: {cards} cards, {wrapped} lines on more than one row");
        assert!(wrapped > 0, "no line was long enough to show the fault");
    }
}

#[test]
fn desktop_match_tooltip_never_drops_over_dock_on_next_frame_status_change() {
    use super::tooltip::{TooltipRoot, TooltipState, setup as setup_tip, update as update_tip};
    use std::time::Duration;

    let read_card = |world: &mut World| {
        let (root, vis, card) = {
            let (e, cn, xf, vis) = world
                .query_filtered::<(Entity, &ComputedNode, &UiGlobalTransform, &Visibility), With<TooltipRoot>>()
                .single(world)
                .unwrap();
            (e, *vis, rect_of(cn, xf))
        };
        let mut texts = Vec::new();
        let mut stack = vec![root];
        while let Some(e) = stack.pop() {
            if let Some(t) = world.get::<Text>(e) {
                texts.push(t.0.clone());
            }
            if let Some(children) = world.get::<Children>(e) {
                stack.extend(children.iter());
            }
        }
        (vis, card, texts)
    };

    let set_cursor = |app: &mut App, pos: Vec2| {
        let mut win = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>()
            .single_mut(app.world_mut())
            .unwrap();
        win.set_cursor_position(Some(pos));
    };

    for size in [Vec2::new(1280., 720.), Vec2::new(1024., 600.)] {
        for live in [true, false] {
            let mode_name = if live { "live" } else { "turns" };
            let mut c = core::Core::with_mode(Mode::Real);
            crate::play::tests::quick_duel(&mut c, 0);
            c.manual_clock = true;
            c.layout_override = Some(LayoutMode::Desktop);
            c.shell.model.set_layout(LayoutMode::Desktop);

            // Multi-chip, multi-keyword spell matching the live dock cards where a guessed
            // height underestimates by ~80 px and drops the card onto the dock button.
            let rich_spell = {
                let tables = &c.shell.model.catalog().tables;
                let m = |name: &str| {
                    let idx = tables
                        .modules
                        .iter()
                        .position(|r| r.id == name)
                        .unwrap_or_else(|| panic!("missing module {name}"))
                        as u8;
                    sim::ModuleRef {
                        module: idx,
                        material: None,
                    }
                };
                sim::SpellRef(vec![
                    m("ball"),
                    m("straight"),
                    m("explosive"),
                    m("trail"),
                    m("size_up"),
                    m("on_impact"),
                    m("gas"),
                ])
            };
            let mut lobby = Box::new(c.shell.model.room().unwrap().lobby.clone());
            if live {
                ui::model::live_mode::WORDS[0].mode.set(&mut lobby.config);
            }
            let mut book = c.shell.model.hud_book_ref().clone();
            book.spells[0] = rich_spell;
            lobby.seats[0].spellbook = Some(book);
            c.act(UiAction::RoomJoined {
                lobby,
                seat: Some(sim::SeatId(0)),
            });

            let set_hud = |c: &mut core::Core,
                           spell_cd: u8,
                           recovery_ticks: u16,
                           swift_cd: u8,
                           swift_used: bool| {
                let mut f = c.shell.model.hud_facts().clone();
                f.phase = Some(if live {
                    sim::TurnPhase::Sandbox
                } else {
                    sim::TurnPhase::Action
                });
                f.active_seat = Some(sim::SeatId(0));
                f.round = 2;
                f.spell_cooldowns[0] = spell_cd;
                f.swift_cooldown = swift_cd;
                f.swift_used = swift_used;
                f.live = live.then_some(HudLive {
                    lives: 3,
                    recovery_ticks,
                    ..Default::default()
                });
                c.act(UiAction::HudFacts(Box::new(f)));
            };
            set_hud(&mut c, 0, 0, 0, false);
            core::with(|slot| *slot = c);

            let mut app = phone(size, SafeAreaInsets::default());
            app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_millis(20),
            ))
            .init_resource::<TooltipState>()
            .add_systems(Update, update_tip.after(sync));
            app.world_mut().run_system_cached(setup_tip).unwrap();
            for _ in 0..3 {
                app.update();
            }

            let spell_id = ids::BTN_HUD_SPELL.at(0).unwrap();
            let swift_id = ids::BTN_HUD_UTILITY.id();
            let spell_btn = core::with(|c| c.bounds[&spell_id]);
            let swift_btn = core::with(|c| c.bounds[&swift_id]);

            let check_clear =
                |what: &str, card: Rect, btn: ui::Rect, settled_max_y: Option<f32>| {
                    assert!(
                        card.min.x >= 0.0
                            && card.min.y >= 0.0
                            && card.max.x <= size.x + 0.5
                            && card.max.y <= size.y + 0.5,
                        "{what}: card {card:?} outside viewport {size:?}"
                    );
                    assert!(
                        card.max.y <= btn.y as f32 - 4.0,
                        "{what}: card {card:?} dropped over dock button {btn:?}"
                    );
                    if let Some(prev_max_y) = settled_max_y {
                        assert!(
                            (card.max.y - prev_max_y).abs() <= 1.5,
                            "{what}: card bottom jumped from {prev_max_y} to {} ({card:?})",
                            card.max.y
                        );
                    }
                };

            // 1) Spell button: check very first visible frame AND the very next frame after every
            // countdown / recovery transition.
            set_cursor(
                &mut app,
                Vec2::new(
                    spell_btn.x as f32 + spell_btn.w as f32 * 0.5,
                    spell_btn.y as f32 + spell_btn.h as f32 * 0.5,
                ),
            );
            let mut opened = None;
            for _ in 0..6 {
                app.update();
                let (vis, card, texts) = read_card(app.world_mut());
                if vis == Visibility::Visible {
                    opened = Some((card, texts));
                    break;
                }
            }
            let (first_card, first_texts) =
                opened.unwrap_or_else(|| panic!("{size} {mode_name} spell: tooltip never opened"));
            assert!(
                first_texts.iter().any(|t| t == "Ready"),
                "{size} {mode_name} spell first frame: {first_texts:?}"
            );
            check_clear(
                &format!("{size} {mode_name} spell open frame 1"),
                first_card,
                spell_btn,
                None,
            );
            app.update();
            let (_, settled_spell, _) = read_card(app.world_mut());
            check_clear(
                &format!("{size} {mode_name} spell settled"),
                settled_spell,
                spell_btn,
                Some(first_card.max.y),
            );

            let spell_steps: &[(u8, u16, &str)] = if live {
                &[
                    (4, 0, "Ready in 4 seconds"),
                    (3, 0, "Ready in 3 seconds"),
                    (0, 24, "Recovering 0.4s"),
                    (0, 18, "Recovering 0.3s"),
                    (0, 0, "Ready"),
                ]
            } else {
                &[
                    (3, 0, "Cooldown: 3 turns"),
                    (2, 0, "Cooldown: 2 turns"),
                    (1, 0, "Cooldown: 1 turn"),
                    (0, 0, "Ready"),
                ]
            };
            for &(cd, rec, expected) in spell_steps {
                core::with(|c| set_hud(c, cd, rec, 0, false));
                app.update();
                let (vis, card, texts) = read_card(app.world_mut());
                let what = format!("{size} {mode_name} spell -> {expected} (next frame)");
                assert_eq!(vis, Visibility::Visible, "{what}");
                assert!(
                    texts.iter().any(|t| t == expected),
                    "{what}: missing updated chip in {texts:?}"
                );
                check_clear(&what, card, spell_btn, Some(settled_spell.max.y));
            }

            // 2) Warm-scrub directly onto Swift button: check the very first frame on Swift AND
            // the very next frame after every Swift status transition.
            set_cursor(
                &mut app,
                Vec2::new(
                    swift_btn.x as f32 + swift_btn.w as f32 * 0.5,
                    swift_btn.y as f32 + swift_btn.h as f32 * 0.5,
                ),
            );
            app.update();
            let (vis, swift_first, swift_texts) = read_card(app.world_mut());
            assert_eq!(
                vis,
                Visibility::Visible,
                "{size} {mode_name} swift warm frame 1"
            );
            assert!(
                swift_texts.iter().any(|t| t == "Ready"),
                "{size} {mode_name} swift warm frame 1: {swift_texts:?}"
            );
            check_clear(
                &format!("{size} {mode_name} swift warm frame 1"),
                swift_first,
                swift_btn,
                None,
            );
            app.update();
            let (_, settled_swift, _) = read_card(app.world_mut());
            check_clear(
                &format!("{size} {mode_name} swift settled"),
                settled_swift,
                swift_btn,
                Some(swift_first.max.y),
            );

            let swift_steps: &[(u8, bool, &str)] = if live {
                &[
                    (4, false, "Ready in 4 seconds"),
                    (3, false, "Ready in 3 seconds"),
                    (1, false, "Ready in 1 second"),
                    (0, false, "Ready"),
                ]
            } else {
                &[
                    (0, true, "Used this turn"),
                    (2, false, "Cooldown: 2 turns"),
                    (0, false, "Ready"),
                ]
            };
            for &(scd, sused, expected) in swift_steps {
                core::with(|c| set_hud(c, 0, 0, scd, sused));
                app.update();
                let (vis, card, texts) = read_card(app.world_mut());
                let what = format!("{size} {mode_name} swift -> {expected} (next frame)");
                assert_eq!(vis, Visibility::Visible, "{what}");
                assert!(
                    texts.iter().any(|t| t == expected),
                    "{what}: missing updated chip in {texts:?}"
                );
                check_clear(&what, card, swift_btn, Some(settled_swift.max.y));
            }
        }
    }
    core::with(|c| *c = core::Core::new());
}

#[test]
fn compact_strip_records_shown_at_and_mouse_clicks_add() {
    use super::tooltip::{TooltipRoot, TooltipState, setup as setup_tip, update as update_tip};
    use bevy::input::ButtonState;
    use bevy::input::mouse::MouseButtonInput;

    let size = Vec2::new(800., 360.);
    let safe = SafeAreaInsets::default();
    let card = QaId::parse("card.craft.rune.ball").unwrap();
    let add = ids::BTN_CRAFT_ADD_RUNE.id();

    let filled_slots = || {
        core::with(|c| {
            c.shell
                .snapshot_arc()
                .nodes
                .iter()
                .filter(|(id, n)| {
                    id.as_str().starts_with("slot.craft.rune.") && n.label != "(empty)"
                })
                .count()
        })
    };

    let set_cursor = |app: &mut App, pos: Vec2| {
        let mut win = app
            .world_mut()
            .query_filtered::<&mut Window, With<PrimaryWindow>>()
            .single_mut(app.world_mut())
            .unwrap();
        win.set_cursor_position(Some(pos));
    };

    let open_compact_strip = || {
        let mut c = core::Core::with_mode(Mode::Real);
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::CompactTouch);
        c.safe_area = safe;
        c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        c.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        core::with(|slot| *slot = c);

        let mut app = phone(size, safe);
        app.init_resource::<TooltipState>()
            .init_resource::<crate::input::InputGate>()
            .add_systems(
                PreUpdate,
                super::input::pointer_and_keys.after(bevy::input::InputSystems),
            )
            .add_systems(Update, update_tip.after(sync));
        app.world_mut().run_system_cached(setup_tip).unwrap();
        for _ in 0..3 {
            app.update();
        }
        let filled_before = filled_slots();
        let (card_rect, tip) = core::with(|c| {
            let r = c.bounds[&card];
            let min = Vec2::new(r.x as f32, r.y as f32);
            let rect = Rect::from_corners(min, min + Vec2::new(r.w as f32, r.h as f32));
            let tip = c.shell.snapshot_arc().nodes[&card]
                .tooltip
                .clone()
                .expect("rune card has tooltip");
            (rect, tip)
        });
        app.world_mut()
            .resource_mut::<TooltipState>()
            .inspect_rune(card.clone(), card_rect, tip);
        core::with(|c| c.act(UiAction::Inspect(Some(card.clone()))));
        for _ in 0..4 {
            app.update();
        }
        let strip_rect = {
            let (cn, xf, vis) = app
                .world_mut()
                .query_filtered::<(&ComputedNode, &UiGlobalTransform, &Visibility), With<TooltipRoot>>()
                .single(app.world())
                .unwrap();
            assert_eq!(*vis, Visibility::Visible);
            rect_of(cn, xf)
        };
        let add_rect = core::with(|c| c.bounds[&add]);
        let targets = app.world().resource::<tooltip::TooltipTargets>();
        let strip_pt = targets
            .0
            .iter()
            .filter(|(_, _, id)| *id != card && *id != add)
            .filter_map(|(r, _, _)| {
                let inter = strip_rect.intersect(*r);
                (!inter.is_empty()).then(|| inter.center())
            })
            .find(|&p| targets.at(p).is_some_and(|(_, id)| id != card))
            .unwrap_or_else(|| {
                panic!("expected compact strip {strip_rect:?} to overlap another tooltipped node")
            });
        (app, filled_before, strip_rect, add_rect, strip_pt)
    };

    // 1) CompactTouch with a mouse: move pointer onto the strip (strip stays put and open),
    // move onto Add, click with real mouse press/release, and confirm the rune is added.
    {
        let (mut app, filled_before, strip_rect, add_rect, strip_pt) = open_compact_strip();
        let win_entity = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        set_cursor(&mut app, strip_pt);
        app.update();
        assert_eq!(
            core::with(|c| c.shell.model.asked_card().cloned()),
            Some(card.clone()),
            "moving mouse onto compact strip must keep card inspected"
        );
        let strip_after = {
            let (cn, xf) = app
                .world_mut()
                .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<TooltipRoot>>()
                .single(app.world())
                .unwrap();
            rect_of(cn, xf)
        };
        assert!(
            (strip_after.min - strip_rect.min).length() <= 1.0
                && (strip_after.max - strip_rect.max).length() <= 1.0,
            "place must not move compact strip: was {strip_rect:?}, became {strip_after:?}"
        );

        let add_center = Vec2::new(
            add_rect.x as f32 + add_rect.w as f32 * 0.5,
            add_rect.y as f32 + add_rect.h as f32 * 0.5,
        );
        set_cursor(&mut app, add_center);
        app.update();
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: win_entity,
        });
        app.update();
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Released,
            window: win_entity,
        });
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            filled_slots(),
            filled_before + 1,
            "clicking Add on compact strip with mouse must add the rune"
        );
        assert_eq!(core::with(|c| c.shell.model.asked_card().cloned()), None);
        assert!(!core::with(|c| c.bounds.contains_key(&add)));
    }

    // 2) `place` must populate `shown_at` from the compact strip's laid-out rectangle so a
    // pointer crossing the strip over another tooltipped card is recognized as inside `shown_at`
    // (fails on 1204cd0a where CompactTouch cleared `shown_at` to `Rect::EMPTY`).
    {
        let (mut app, _, _, _, strip_pt) = open_compact_strip();
        set_cursor(&mut app, strip_pt);
        core::with(|c| c.layout_override = Some(LayoutMode::Desktop));
        app.update();
        assert_eq!(
            core::with(|c| c.shell.model.asked_card().cloned()),
            Some(card.clone()),
            "pointer inside compact strip at {strip_pt:?} must stay inside shown_at instead of closing Inspect"
        );
    }

    core::with(|c| *c = core::Core::new());
}

#[test]
fn desktop_anvil_adjustment_row_never_wraps_for_any_rune_or_choice() {
    use bevy::text::TextLayoutInfo;
    use ui::CanvasOp;

    let sizes = [
        Vec2::new(1280., 720.),
        Vec2::new(1024., 600.),
        Vec2::new(1920., 1080.),
    ];
    let row_keys = [
        "btn.craft.tune_down",
        "btn.craft.tune_up",
        "select.craft.mat_param",
        "btn.craft.shape",
        "btn.craft.clear_spell",
        "btn.craft.try_swap",
        "btn.craft.paint_item",
    ];
    let picker_id = ids::SELECT_CRAFT_MAT_PARAM.id();
    let paint_id = ids::BTN_CRAFT_PAINT_ITEM.id();
    let clear_id = ids::BTN_CRAFT_CLEAR_SPELL.id();
    let shape_id = ids::BTN_CRAFT_SHAPE.id();

    let mut errors = BTreeSet::new();

    for size in sizes {
        let mut c = core::Core::with_mode(Mode::Real);
        c.manual_clock = true;
        c.layout_override = Some(LayoutMode::Desktop);
        c.shell.model.set_layout(LayoutMode::Desktop);
        c.act(UiAction::Click(ids::STATION_HUB_CRAFTING.id()));
        c.act(UiAction::Click(ids::BTN_CRAFT_ADD_BOOK.id()));
        core::with(|slot| *slot = c);

        let mut app = phone(size, SafeAreaInsets::default());
        for _ in 0..3 {
            app.update();
        }

        let clear_rail = |c: &mut core::Core| {
            let snap = c.shell.snapshot_arc();
            if let Some(n) = snap.nodes.get(&clear_id)
                && n.label == "Clear spell"
                && n.enabled
            {
                c.act(UiAction::Click(clear_id.clone()));
            }
        };
        let add = |c: &mut core::Core, name: &str| {
            c.act(UiAction::Click(ids::CARD_CRAFT_RUNE.named(name).unwrap()));
        };

        let mut check_row = |app: &mut App, case: &str, expect_adjusting: bool| {
            for _ in 0..3 {
                app.update();
            }
            let what = format!("{size} {case}");
            let (row_bounds, filter_top, testbox_x, paint_val, paint_tip_has_val) =
                core::with(|c| {
                    let snap = c.shell.snapshot_arc();
                    let mut row_bounds = Vec::new();
                    for key in row_keys {
                        let id = QaId::parse(key).unwrap();
                        if snap.nodes.contains_key(&id) {
                            if let Some(&r) = c.bounds.get(&id) {
                                row_bounds.push((key, r));
                            } else {
                                errors.insert(format!(
                                    "{what}: {key} present in snapshot but missing bounds"
                                ));
                            }
                        }
                    }
                    let filter_top = c
                        .bounds
                        .iter()
                        .filter(|(id, _)| {
                            let s = id.as_str();
                            s.starts_with("filter.craft.category.")
                                || s == "btn.craft.move_left"
                                || s == "btn.craft.move_right"
                        })
                        .map(|(_, r)| r.y)
                        .min()
                        .unwrap_or(size.y as i32);
                    let testbox_x = c
                        .bounds
                        .get(&ids::CANVAS_CRAFT_TESTBOX.id())
                        .map_or(size.x as i32, |r| r.x);
                    let paint_node = &snap.nodes[&paint_id];
                    let paint_val = paint_node.value.clone().unwrap_or_default();
                    let paint_tip_has_val = paint_node.tooltip.as_ref().is_some_and(|tip| {
                        tip.title.contains(&paint_val)
                            || tip.summary.contains(&paint_val)
                            || tip.chips.iter().any(|ch| ch.contains(&paint_val))
                    });
                    (
                        row_bounds,
                        filter_top,
                        testbox_x,
                        paint_val,
                        paint_tip_has_val,
                    )
                });

            if row_bounds.is_empty() {
                errors.insert(format!("{what}: empty adjustment row"));
                return;
            }
            let cy0 = row_bounds[0].1.y as f32 + row_bounds[0].1.h as f32 * 0.5;
            for (key, r) in &row_bounds {
                let cy = r.y as f32 + r.h as f32 * 0.5;
                if (cy - cy0).abs() > 3.0 {
                    errors.insert(format!(
                        "{what}: {key} wrapped onto another row ({r:?}, row0={:?})",
                        row_bounds[0].1
                    ));
                }
                if r.y + r.h > filter_top {
                    errors.insert(format!(
                        "{what}: {key} {r:?} touches filter tabs (top={filter_top})"
                    ));
                }
                if r.x < 0 || r.x + r.w > testbox_x {
                    errors.insert(format!(
                        "{what}: {key} {r:?} crosses testbox (x={testbox_x})"
                    ));
                }
            }
            let mut sorted = row_bounds.clone();
            sorted.sort_by_key(|(_, r)| r.x);
            for pair in sorted.windows(2) {
                if overlap(pair[0].1, pair[1].1) {
                    errors.insert(format!(
                        "{what}: {} {:?} overlaps {} {:?}",
                        pair[0].0, pair[0].1, pair[1].0, pair[1].1
                    ));
                }
            }

            // Check that no text inside any row control is cut off, and verify Paint Icon's
            // value visibility toggles cleanly with adjustment controls.
            let world = app.world_mut();
            let row_entities: Vec<(String, Entity, Rect)> = {
                let mut q = world.query::<(Entity, &QaTag, &ComputedNode, &UiGlobalTransform)>();
                q.iter(world)
                    .filter(|(_, tag, ..)| row_keys.contains(&tag.0.as_str()))
                    .map(|(e, tag, cn, xf)| (tag.0.as_str().to_owned(), e, rect_of(cn, xf)))
                    .collect()
            };
            for (key, root, owner_rect) in row_entities {
                let mut stack = vec![root];
                let mut texts = Vec::new();
                while let Some(e) = stack.pop() {
                    if let (Some(t), Some(cn), Some(xf), Some(info)) = (
                        world.get::<Text>(e),
                        world.get::<ComputedNode>(e),
                        world.get::<UiGlobalTransform>(e),
                        world.get::<TextLayoutInfo>(e),
                    ) {
                        texts.push(t.0.clone());
                        let tr = rect_of(cn, xf);
                        if info.size.x > cn.size().x + 8.0 || info.size.y > cn.size().y + 2.0 {
                            errors.insert(format!(
                                "{what}: {key} text {:?} cut off: info={:?} node={:?}",
                                t.0,
                                info.size,
                                cn.size()
                            ));
                        }
                        if tr.min.x < owner_rect.min.x - 2.0
                            || tr.max.x > owner_rect.max.x + 2.0
                            || tr.min.y < owner_rect.min.y - 2.0
                            || tr.max.y > owner_rect.max.y + 2.0
                        {
                            errors.insert(format!(
                                "{what}: {key} text {:?} {tr:?} escapes control {owner_rect:?}",
                                t.0
                            ));
                        }
                    }
                    if let Some(ch) = world.get::<Children>(e) {
                        stack.extend(ch.iter());
                    }
                }
                if key == "btn.craft.paint_item" && !paint_val.is_empty() {
                    let shows_val = texts.iter().any(|t| t == &paint_val);
                    if expect_adjusting {
                        if shows_val {
                            errors.insert(format!(
                                "{what}: Paint Icon still showed {paint_val:?} while adjusting: {texts:?}"
                            ));
                        }
                        if !paint_tip_has_val {
                            errors.insert(format!(
                                "{what}: Paint Icon tooltip missing {paint_val:?}"
                            ));
                        }
                    } else if !shows_val {
                        errors.insert(format!(
                            "{what}: Paint Icon should show {paint_val:?} when idle: {texts:?}"
                        ));
                    }
                }
            }
        };

        // 0) Baseline with no adjustment controls: Paint Icon shows its value.
        core::with(|c| {
            clear_rail(c);
            add(c, "ball");
        });
        check_row(&mut app, "ball (no adjustments)", false);

        // 1) Split cascade (the exact failing case from ui-walk.mjs) — both Fan and Ring,
        // both default icon and custom painted icon (which adds the 20 px icon preview).
        for custom_icon in [false, true] {
            if custom_icon {
                core::with(|c| {
                    c.act(UiAction::Click(paint_id.clone()));
                    c.act(UiAction::Canvas {
                        id: ids::CANVAS_ANVIL_GRID.id(),
                        op: CanvasOp::ClickAt { x: 4, y: 4 },
                    });
                    c.act(UiAction::Click(ids::BTN_ANVIL_SAVE.id()));
                });
            }
            core::with(|c| {
                clear_rail(c);
                for r in ["ball", "bounce", "bounce", "on_bounce", "split"] {
                    add(c, r);
                }
            });
            let options = core::with(|c| c.shell.model.options(&picker_id));
            assert_eq!(options.len(), 2, "{size}: expected Fan/Ring split choices");
            for (opt, _) in options {
                core::with(|c| {
                    c.act(UiAction::Select {
                        id: picker_id.clone(),
                        option: opt.clone(),
                    });
                });
                let tag = if custom_icon {
                    "custom_icon"
                } else {
                    "default_icon"
                };
                check_row(&mut app, &format!("split/{opt}/{tag}"), true);
            }
        }

        // 2) Every other variant group & every choice: Fuse, Flight, Gravity Well.
        for (group_name, recipe) in [
            ("fuse", &["ball", "short_fuse"][..]),
            ("flight", &["ball", "straight"][..]),
            ("gravity_well", &["ball", "black_hole"][..]),
        ] {
            core::with(|c| {
                clear_rail(c);
                for r in recipe {
                    add(c, r);
                }
            });
            let options = core::with(|c| c.shell.model.options(&picker_id));
            assert!(options.len() >= 2, "{size} {group_name}: missing options");
            for (opt, _) in options {
                core::with(|c| {
                    c.act(UiAction::Select {
                        id: picker_id.clone(),
                        option: opt.clone(),
                    });
                });
                check_row(&mut app, &format!("{group_name}/{opt}"), true);
            }
        }

        // 3) Every material/element picker rune & every material choice (including Create Terrain
        // with every shape preset).
        for (case_name, recipe) in [
            ("create_terrain", &["ball", "create_terrain"][..]),
            ("gas_element", &["gas", "element"][..]),
            ("ball_element", &["ball", "element"][..]),
            ("brush", &["brush"][..]),
            ("liquid", &["liquid"][..]),
            ("transmute", &["ball", "transmute"][..]),
        ] {
            core::with(|c| {
                clear_rail(c);
                for r in recipe {
                    add(c, r);
                }
            });
            let options = core::with(|c| c.shell.model.options(&picker_id));
            assert!(options.len() >= 7, "{size} {case_name}: missing materials");
            for (opt, _) in &options {
                core::with(|c| {
                    c.act(UiAction::Select {
                        id: picker_id.clone(),
                        option: opt.clone(),
                    });
                });
                check_row(&mut app, &format!("{case_name}/{opt}"), true);
            }
            if case_name == "create_terrain" {
                // Keep widest material ("BouncyShroom") while cycling every shape preset.
                core::with(|c| {
                    c.act(UiAction::Select {
                        id: picker_id.clone(),
                        option: "BouncyShroom".into(),
                    });
                });
                for (preset, (preset_name, _)) in sim::STAMP_PRESETS.into_iter().enumerate() {
                    core::with(|c| {
                        c.act(UiAction::Click(shape_id.clone()));
                        c.act(UiAction::Click(
                            ids::BTN_STAMP_PRESET.at(preset as u16).unwrap(),
                        ));
                        c.act(UiAction::Click(ids::BTN_STAMP_APPLY.id()));
                    });
                    check_row(
                        &mut app,
                        &format!("create_terrain/BouncyShroom/{preset_name}"),
                        true,
                    );
                }
            }
        }

        // 4) Every enhancement rune (`range_up`, `size_up`, `duration_up`, `cooldown_up`,
        // `force_up`, `power_up`) including the longest stepper value captions.
        for (case_name, recipe) in [
            ("range_up_ball", &["ball", "range_up"][..]),
            ("range_up_near", &["ball", "when_near", "range_up"][..]),
            ("size_up_brush", &["brush", "size_up"][..]),
            (
                "size_up_terrain",
                &["ball", "create_terrain", "size_up"][..],
            ),
            ("duration_up_gas", &["gas", "duration_up"][..]),
            (
                "duration_up_fuse",
                &["ball", "short_fuse", "duration_up"][..],
            ),
            ("cooldown_up", &["ball", "explosive", "cooldown_up"][..]),
            ("force_up", &["ball", "force_up"][..]),
            ("power_up_direct", &["ball", "power_up"][..]),
            ("power_up_blast", &["ball", "explosive", "power_up"][..]),
        ] {
            core::with(|c| {
                clear_rail(c);
                for r in recipe {
                    add(c, r);
                }
            });
            check_row(&mut app, case_name, true);
        }

        // 5) Returning to a non-adjusted rune restores Paint Icon's value.
        core::with(|c| {
            clear_rail(c);
            add(c, "ball");
        });
        check_row(&mut app, "ball (restored after adjustments)", false);
    }

    core::with(|c| *c = core::Core::new());
    assert!(errors.is_empty(), "{errors:#?}");
}

/// Pressing down on "Keep watching" while the match ends must never leave for a new room on
/// release (even if held past the 0.6 s pause); fresh pointer/keyboard presses are ignored
/// during the 0.6 s pause and work afterwards; on desktop the summary footer stays put.
#[test]
fn summary_buttons_resist_mid_press_change_pause_and_keep_desktop_footer_still() {
    use super::tooltip::TooltipState;
    use bevy::input::ButtonState;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::mouse::MouseButtonInput;
    use bevy::input::touch::{TouchInput, TouchPhase};

    let rematch_id = ids::BTN_POST_REMATCH.id();
    let menu_id = ids::BTN_POST_MAIN_MENU.id();
    let post_modal = ids::MODAL_POST_MATCH.id();

    let relay_lobby = || proto::LobbyState {
        room: proto::RoomCode("ABC234".into()),
        admin: sim::SeatId(0),
        config: sim::MatchConfig::duel(),
        level: None,
        llm_think_s: 120,
        seats: vec![
            proto::LobbySeat {
                name: "Morgana".into(),
                kind: proto::SeatKind::Human,
                team: sim::TeamId(0),
                ready: true,
                spellbook: None,
                skin: None,
                tombstone: sim::TombstoneMask::SOLID,
                owner: Some(proto::ConnId(1)),
                level_ack: proto::LevelAck::Ok,
            },
            proto::LobbySeat {
                name: "Hecate".into(),
                kind: proto::SeatKind::Human,
                team: sim::TeamId(1),
                ready: true,
                spellbook: None,
                skin: None,
                tombstone: sim::TombstoneMask::SOLID,
                owner: Some(proto::ConnId(2)),
                level_ack: proto::LevelAck::Ok,
            },
        ],
        started: true,
    };

    let rows = || {
        vec![
            ui::PostMatchRow {
                name: "Morgana".into(),
                team: sim::TeamId(0),
                survived_ticks: 1800,
                damage_dealt: 65,
                env_damage: 10,
                self_damage: 0,
                kos: 0,
                stolen: 0,
            },
            ui::PostMatchRow {
                name: "Hecate".into(),
                team: sim::TeamId(1),
                survived_ticks: 2400,
                damage_dealt: 120,
                env_damage: 0,
                self_damage: 0,
                kos: 1,
                stolen: 0,
            },
        ]
    };

    let continuing_facts = || ui::PostMatchFacts {
        outcome: None,
        rows: rows(),
        highlight: None,
        why: None,
        cast_log: vec![],
        has_replay: false,
        knockout_without_line: false,
        gave_up: true,
    };

    let finished_facts = || ui::PostMatchFacts {
        outcome: Some(sim::Outcome::Win(sim::TeamId(1))),
        rows: rows(),
        highlight: Some("Heaviest Hand: Hecate · 120 damage".into()),
        why: Some("0:40 · Hecate knocked out Morgana with Thunder Shock".into()),
        cast_log: vec![long_cast(); 12],
        has_replay: true,
        knockout_without_line: false,
        gave_up: false,
    };

    let open_forfeit = |size: Vec2, safe: SafeAreaInsets, layout: LayoutMode| -> App {
        let mut c = core::Core::with_mode(Mode::Stub);
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.safe_area = safe;
        c.act(UiAction::RoomJoined {
            lobby: Box::new(relay_lobby()),
            seat: Some(sim::SeatId(0)),
        });
        c.act(UiAction::ContinuingMatch(Box::new(continuing_facts())));
        c.tick(650);
        core::with(|slot| *slot = c);

        let mut app = phone(size, safe);
        app.init_resource::<TooltipState>()
            .init_resource::<crate::input::InputGate>()
            .add_systems(
                PreUpdate,
                super::input::pointer_and_keys.after(bevy::input::InputSystems),
            );
        for _ in 0..4 {
            app.update();
        }
        app
    };

    let primary_win = |app: &mut App| -> Entity {
        app.world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap()
    };

    let pointer_down = |app: &mut App, layout: LayoutMode, pos: Vec2, touch_id: u64| {
        let win = primary_win(app);
        if layout == LayoutMode::CompactTouch {
            app.world_mut().write_message(TouchInput {
                phase: TouchPhase::Started,
                position: pos,
                window: win,
                force: None,
                id: touch_id,
            });
        } else {
            let mut w = app
                .world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(app.world_mut())
                .unwrap();
            w.set_cursor_position(Some(pos));
            app.update();
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Pressed,
                window: win,
            });
        }
        app.update();
    };

    let pointer_up = |app: &mut App, layout: LayoutMode, pos: Vec2, touch_id: u64| {
        let win = primary_win(app);
        if layout == LayoutMode::CompactTouch {
            app.world_mut().write_message(TouchInput {
                phase: TouchPhase::Ended,
                position: pos,
                window: win,
                force: None,
                id: touch_id,
            });
        } else {
            let mut w = app
                .world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(app.world_mut())
                .unwrap();
            w.set_cursor_position(Some(pos));
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Released,
                window: win,
            });
        }
        for _ in 0..3 {
            app.update();
        }
    };

    let rect_center =
        |r: ui::Rect| Vec2::new(r.x as f32 + r.w as f32 * 0.5, r.y as f32 + r.h as f32 * 0.5);
    let contains = |r: ui::Rect, p: Vec2| {
        p.x >= r.x as f32
            && p.x <= (r.x + r.w) as f32
            && p.y >= r.y as f32
            && p.y <= (r.y + r.h) as f32
    };
    let on_summary = || core::with(|c| c.shell.snapshot_arc().open_modals.contains(&post_modal));

    let cases = [
        (
            Vec2::new(568., 320.),
            SafeAreaInsets::default(),
            LayoutMode::CompactTouch,
        ),
        (
            Vec2::new(800., 360.),
            SafeAreaInsets {
                left: 59.,
                right: 59.,
                bottom: 16.,
                top: 0.,
            },
            LayoutMode::CompactTouch,
        ),
        (
            Vec2::new(1280., 720.),
            SafeAreaInsets::default(),
            LayoutMode::Desktop,
        ),
    ];

    for (size, safe, layout) in cases {
        let tag = format!("{size} {layout:?}");

        // 0) Measure button bounds before and after MatchOver; verify desktop footer stays put
        // and locate a press point that lies inside BOTH "Keep watching" and "New Room".
        let press_pos = {
            let mut app = open_forfeit(size, safe, layout);
            let (before_rematch, before_menu) =
                core::with(|c| (c.bounds[&rematch_id], c.bounds[&menu_id]));
            core::with(|c| c.act(UiAction::MatchOver(Box::new(finished_facts()))));
            for _ in 0..4 {
                app.update();
            }
            let (after_rematch, after_menu) =
                core::with(|c| (c.bounds[&rematch_id], c.bounds[&menu_id]));
            if layout == LayoutMode::Desktop {
                assert!(
                    (after_rematch.y - before_rematch.y).abs() <= 1
                        && (after_menu.y - before_menu.y).abs() <= 1,
                    "{tag}: desktop summary footer moved vertically: rematch {before_rematch:?} -> {after_rematch:?}, menu {before_menu:?} -> {after_menu:?}"
                );
            }
            let ox0 = before_rematch.x.max(after_rematch.x);
            let oy0 = before_rematch.y.max(after_rematch.y);
            let ox1 = (before_rematch.x + before_rematch.w).min(after_rematch.x + after_rematch.w);
            let oy1 = (before_rematch.y + before_rematch.h).min(after_rematch.y + after_rematch.h);
            assert!(
                ox1 > ox0 && oy1 > oy0,
                "{tag}: expected Keep watching {before_rematch:?} and New Room {after_rematch:?} to overlap"
            );
            Vec2::new((ox0 + ox1) as f32 * 0.5, (oy0 + oy1) as f32 * 0.5)
        };

        // 1) Press down on "Keep watching", match ends, release immediately (0 ms) AND after
        // the pause has expired (700 ms): neither release may leave the summary.
        for hold_ms in [0u32, 700] {
            let mut app = open_forfeit(size, safe, layout);
            let before = core::with(|c| {
                assert_eq!(
                    c.shell.snapshot_arc().nodes[&rematch_id].label,
                    "Keep watching"
                );
                c.bounds[&rematch_id]
            });
            assert!(
                contains(before, press_pos),
                "{tag} hold={hold_ms}: {press_pos} not in {before:?}"
            );
            pointer_down(&mut app, layout, press_pos, 10 + u64::from(hold_ms));

            core::with(|c| c.act(UiAction::MatchOver(Box::new(finished_facts()))));
            for _ in 0..4 {
                app.update();
            }
            if hold_ms > 0 {
                core::with(|c| c.tick(hold_ms));
                for _ in 0..4 {
                    app.update();
                }
            }
            let after = core::with(|c| {
                let n = &c.shell.snapshot_arc().nodes[&rematch_id];
                assert_eq!(n.label, "New Room");
                if hold_ms >= 600 {
                    assert!(n.enabled, "{tag}: expected enabled after {hold_ms} ms");
                }
                c.bounds[&rematch_id]
            });
            assert!(
                contains(after, press_pos),
                "{tag} hold={hold_ms}: {press_pos} not in {after:?}"
            );
            pointer_up(&mut app, layout, press_pos, 10 + u64::from(hold_ms));
            assert!(
                on_summary(),
                "{tag} hold={hold_ms}: releasing a press started on Keep watching must not leave the summary"
            );
        }

        // 2) Fresh pointer press and keyboard Enter/Space within the 0.6 s pause do nothing
        // (and button is dimmed); after the pause both pointer and keyboard work.
        {
            let mut app = open_forfeit(size, safe, layout);
            core::with(|c| {
                c.move_focus(Some(rematch_id.clone()));
                c.act(UiAction::MatchOver(Box::new(finished_facts())));
            });
            for _ in 0..4 {
                app.update();
            }
            let after = core::with(|c| {
                let n = &c.shell.snapshot_arc().nodes[&rematch_id];
                assert_eq!(n.label, "New Room");
                assert!(
                    !n.enabled,
                    "{tag}: button must be dimmed during meaning-change pause"
                );
                c.bounds[&rematch_id]
            });

            core::with(|c| c.tick(300));
            for _ in 0..3 {
                app.update();
            }
            assert!(
                !core::with(|c| c.shell.snapshot_arc().nodes[&rematch_id].enabled),
                "{tag}: still paused at 300 ms"
            );
            // Pointer tap/click during pause: ignored.
            let mid = rect_center(after);
            pointer_down(&mut app, layout, mid, 21);
            pointer_up(&mut app, layout, mid, 21);
            assert!(
                on_summary(),
                "{tag}: pointer press during pause must do nothing"
            );

            // Keyboard Enter and Space during pause: ignored.
            let win = primary_win(&mut app);
            for (key_code, logical_key) in
                [(KeyCode::Enter, Key::Enter), (KeyCode::Space, Key::Space)]
            {
                core::with(|c| c.move_focus(Some(rematch_id.clone())));
                app.world_mut().write_message(KeyboardInput {
                    key_code,
                    logical_key,
                    state: ButtonState::Pressed,
                    text: None,
                    repeat: false,
                    window: win,
                });
                for _ in 0..3 {
                    app.update();
                }
                assert!(
                    on_summary(),
                    "{tag}: keyboard {key_code:?} during pause must do nothing"
                );
            }

            // After 650 ms total, pointer click leaves the summary.
            core::with(|c| c.tick(350));
            for _ in 0..4 {
                app.update();
            }
            assert!(
                core::with(|c| c.shell.snapshot_arc().nodes[&rematch_id].enabled),
                "{tag}: button must re-enable after pause"
            );
            let after_pos = rect_center(core::with(|c| c.bounds[&rematch_id]));
            pointer_down(&mut app, layout, after_pos, 22);
            pointer_up(&mut app, layout, after_pos, 22);
            assert!(
                !on_summary(),
                "{tag}: pointer press after pause must leave the summary"
            );
        }

        // 3) Keyboard Enter after the 0.6 s pause works too.
        {
            let mut app = open_forfeit(size, safe, layout);
            core::with(|c| c.act(UiAction::MatchOver(Box::new(finished_facts()))));
            core::with(|c| c.tick(650));
            for _ in 0..4 {
                app.update();
            }
            core::with(|c| c.move_focus(Some(rematch_id.clone())));
            let win = primary_win(&mut app);
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::Enter,
                logical_key: Key::Enter,
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window: win,
            });
            for _ in 0..3 {
                app.update();
            }
            assert!(
                !on_summary(),
                "{tag}: keyboard Enter after pause must leave the summary"
            );
        }
    }

    core::with(|c| *c = core::Core::new());
}

/// In the lobby, per-row controls carry the seat they act on: pressing Kick on row 2 while
/// player 1 leaves must not kick the person who slid into row 2 (neither immediately nor after
/// holding past the 0.6 s pause); after the pause a fresh press kicks the person now shown; and
/// an open per-row spellbook select closes when its row shifts to a different occupant.
#[test]
fn lobby_row_targets_guard_kick_press_and_open_select_on_shift() {
    use super::tooltip::TooltipState;
    use bevy::input::ButtonState;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::mouse::MouseButtonInput;
    use bevy::input::touch::{TouchInput, TouchPhase};

    let kick1 = ids::BTN_LOBBY_KICK.at(1).unwrap();
    let kick2 = ids::BTN_LOBBY_KICK.at(2).unwrap();
    let team1 = ids::BTN_LOBBY_TEAM.at(1).unwrap();
    let team2 = ids::BTN_LOBBY_TEAM.at(2).unwrap();
    let sel1 = ids::SELECT_LOBBY_SPELLBOOK.at(1).unwrap();
    let sel2 = ids::SELECT_LOBBY_SPELLBOOK.at(2).unwrap();

    let seat = |name: &str, team: u8, owner: Option<u16>| proto::LobbySeat {
        name: name.into(),
        kind: proto::SeatKind::Human,
        team: sim::TeamId(team),
        ready: false,
        spellbook: None,
        skin: None,
        tombstone: sim::TombstoneMask::SOLID,
        owner: owner.map(proto::ConnId),
        level_ack: proto::LevelAck::Ok,
    };
    let make_lobby = |seats: Vec<proto::LobbySeat>| proto::LobbyState {
        room: proto::RoomCode("ABC234".into()),
        admin: sim::SeatId(0),
        config: sim::MatchConfig::duel(),
        level: None,
        llm_think_s: 120,
        seats,
        started: false,
    };

    let open_lobby = |size: Vec2,
                      layout: LayoutMode,
                      seats: Vec<proto::LobbySeat>,
                      my_seat: sim::SeatId|
     -> App {
        let mut c = core::Core::with_mode(Mode::Stub);
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.safe_area = SafeAreaInsets::default();
        c.act(UiAction::RoomJoined {
            lobby: Box::new(make_lobby(seats)),
            seat: Some(my_seat),
        });
        core::with(|slot| *slot = c);

        let mut app = phone(size, SafeAreaInsets::default());
        app.init_resource::<TooltipState>()
            .init_resource::<crate::input::InputGate>()
            .add_systems(
                PreUpdate,
                super::input::pointer_and_keys.after(bevy::input::InputSystems),
            );
        for _ in 0..4 {
            app.update();
        }
        app
    };

    let primary_win = |app: &mut App| -> Entity {
        app.world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap()
    };
    let rect_center =
        |r: ui::Rect| Vec2::new(r.x as f32 + r.w as f32 * 0.5, r.y as f32 + r.h as f32 * 0.5);
    let pointer_down = |app: &mut App, layout: LayoutMode, pos: Vec2, touch_id: u64| {
        let win = primary_win(app);
        if layout == LayoutMode::CompactTouch {
            app.world_mut().write_message(TouchInput {
                phase: TouchPhase::Started,
                position: pos,
                window: win,
                force: None,
                id: touch_id,
            });
        } else {
            let mut w = app
                .world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(app.world_mut())
                .unwrap();
            w.set_cursor_position(Some(pos));
            app.update();
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Pressed,
                window: win,
            });
        }
        app.update();
    };
    let pointer_up = |app: &mut App, layout: LayoutMode, pos: Vec2, touch_id: u64| {
        let win = primary_win(app);
        if layout == LayoutMode::CompactTouch {
            app.world_mut().write_message(TouchInput {
                phase: TouchPhase::Ended,
                position: pos,
                window: win,
                force: None,
                id: touch_id,
            });
        } else {
            let mut w = app
                .world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(app.world_mut())
                .unwrap();
            w.set_cursor_position(Some(pos));
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Released,
                window: win,
            });
        }
        for _ in 0..3 {
            app.update();
        }
    };

    let kick_count = || {
        core::with(|c| {
            c.shell
                .effects
                .iter()
                .filter(|e| matches!(e, ui::UiEffect::Lobby(proto::LobbyOp::Kick(_))))
                .count()
        })
    };
    let set_book_count = || {
        core::with(|c| {
            c.shell
                .effects
                .iter()
                .filter(|e| matches!(e, ui::UiEffect::Lobby(proto::LobbyOp::SetSpellbook { .. })))
                .count()
        })
    };

    for (size, layout) in [
        (Vec2::new(568., 320.), LayoutMode::CompactTouch),
        (Vec2::new(1280., 720.), LayoutMode::Desktop),
    ] {
        let tag = format!("{size} {layout:?}");

        // 1) Host presses Kick on row 2 (Bob), player 1 (Alice) leaves so Carol moves into row 2,
        // release both immediately (0 ms) and after holding past the pause (700 ms): nobody kicked.
        for hold_ms in [0u32, 700] {
            let mut app = open_lobby(
                size,
                layout,
                vec![
                    seat("Host", 0, Some(1)),
                    seat("Alice", 1, Some(2)),
                    seat("Bob", 2, Some(3)),
                    seat("Carol", 3, Some(4)),
                ],
                sim::SeatId(0),
            );
            let before_rect = core::with(|c| {
                assert_eq!(c.shell.snapshot_arc().nodes[&team2].label, "Bob");
                c.bounds[&kick2]
            });
            assert!(
                before_rect.w > 0 && before_rect.h > 0,
                "{tag}: kick2 visible {before_rect:?}"
            );
            let pos = rect_center(before_rect);
            let kicks_before = kick_count();
            pointer_down(&mut app, layout, pos, 10 + u64::from(hold_ms));

            core::with(|c| {
                c.act(UiAction::LobbyChanged(Box::new(make_lobby(vec![
                    seat("Host", 0, Some(1)),
                    seat("Bob", 2, Some(3)),
                    seat("Carol", 3, Some(4)),
                ]))));
            });
            for _ in 0..4 {
                app.update();
            }
            if hold_ms > 0 {
                core::with(|c| c.tick(hold_ms));
                for _ in 0..4 {
                    app.update();
                }
            }
            let after_rect = core::with(|c| {
                let snap = c.shell.snapshot_arc();
                assert_eq!(snap.nodes[&team2].label, "Carol");
                if hold_ms >= 600 {
                    assert!(
                        snap.nodes[&kick2].enabled,
                        "{tag}: expected kick2 re-enabled after {hold_ms} ms"
                    );
                }
                c.bounds[&kick2]
            });
            assert!(
                pos.x >= after_rect.x as f32
                    && pos.x <= (after_rect.x + after_rect.w) as f32
                    && pos.y >= after_rect.y as f32
                    && pos.y <= (after_rect.y + after_rect.h) as f32,
                "{tag} hold={hold_ms}: release point {pos} must still lie in row 2 kick {after_rect:?}"
            );
            pointer_up(&mut app, layout, pos, 10 + u64::from(hold_ms));
            assert_eq!(
                kick_count(),
                kicks_before,
                "{tag} hold={hold_ms}: releasing a Kick started on Bob must not kick Carol"
            );
        }

        // 2) Rapid bot removal: three bots on rows 1..=3, Kick on row 1 at 0, 250, and 500 ms ->
        // all three go (and host's own kick does not pause row 1 Team). Meanwhile an unsolicited
        // departure still pauses row 2 Team for pointer and keyboard during the 600 ms window.
        {
            let bot = |name: &str, kind: proto::BotKind, team: u8| proto::LobbySeat {
                name: name.into(),
                kind: proto::SeatKind::Bot(kind),
                team: sim::TeamId(team),
                ready: true,
                spellbook: None,
                skin: None,
                tombstone: sim::TombstoneMask::SOLID,
                owner: Some(proto::ConnId(1)),
                level_ack: proto::LevelAck::Ok,
            };
            let mut seats = vec![
                seat("Host", 0, Some(1)),
                bot("Easy Bot", proto::BotKind::Easy, 1),
                bot("Tactical Bot", proto::BotKind::Tactical, 2),
                bot("Easy Bot", proto::BotKind::Easy, 3),
            ];
            let mut app = open_lobby(size, layout, seats.clone(), sim::SeatId(0));
            let kicks_before = kick_count();
            for step in 0..3u64 {
                if step > 0 {
                    core::with(|c| c.tick(250));
                    for _ in 0..3 {
                        app.update();
                    }
                }
                let pos = rect_center(core::with(|c| c.bounds[&kick1]));
                pointer_down(&mut app, layout, pos, 30 + step);
                pointer_up(&mut app, layout, pos, 30 + step);
                assert_eq!(
                    kick_count(),
                    kicks_before + step as usize + 1,
                    "{tag}: Kick {step} at {} ms must fire",
                    step * 250
                );
                seats.remove(1);
                core::with(|c| {
                    c.act(UiAction::LobbyChanged(Box::new(make_lobby(seats.clone()))));
                });
                for _ in 0..4 {
                    app.update();
                }
                if seats.len() > 1 {
                    assert!(
                        core::with(|c| {
                            let s = c.shell.snapshot_arc();
                            s.nodes[&kick1].enabled && s.nodes[&team1].enabled
                        }),
                        "{tag}: host's own kick must leave row 1 Kick and Team enabled"
                    );
                }
            }
            assert_eq!(seats.len(), 1);

            // Unsolicited departure still pauses non-Kick row controls (e.g. Team) for keyboard too.
            let mut app = open_lobby(
                size,
                layout,
                vec![
                    seat("Host", 0, Some(1)),
                    seat("Alice", 1, Some(2)),
                    seat("Bob", 2, Some(3)),
                    seat("Carol", 3, Some(4)),
                ],
                sim::SeatId(0),
            );
            core::with(|c| {
                c.move_focus(Some(team2.clone()));
                c.act(UiAction::LobbyChanged(Box::new(make_lobby(vec![
                    seat("Host", 0, Some(1)),
                    seat("Bob", 2, Some(3)),
                    seat("Carol", 3, Some(4)),
                ]))));
            });
            for _ in 0..4 {
                app.update();
            }
            assert!(
                !core::with(|c| c.shell.snapshot_arc().nodes[&team2].enabled),
                "{tag}: unsolicited shift must pause row 2 Team"
            );
            let win = primary_win(&mut app);
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::Enter,
                logical_key: Key::Enter,
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window: win,
            });
            for _ in 0..3 {
                app.update();
            }
            assert!(
                core::with(|c| {
                    !c.shell
                        .effects
                        .iter()
                        .any(|e| matches!(e, ui::UiEffect::Lobby(proto::LobbyOp::SetTeam { .. })))
                }),
                "{tag}: keyboard Enter on paused row 2 Team must do nothing"
            );
        }

        // 3) Open per-row spellbook select whose occupant changes while remaining owned closes
        // immediately, and an in-flight option press does not choose for the new occupant.
        {
            let mut app = open_lobby(
                size,
                layout,
                vec![
                    seat("Host", 0, Some(1)),
                    seat("Alice", 1, None),
                    seat("Bob", 2, Some(3)),
                ],
                sim::SeatId(1),
            );
            let sel_pos = rect_center(core::with(|c| c.bounds[&sel1]));
            pointer_down(&mut app, layout, sel_pos, 41);
            pointer_up(&mut app, layout, sel_pos, 41);
            assert_eq!(
                core::with(|c| c.open_select.clone()),
                Some(sel1.clone()),
                "{tag}: expected select.lobby.spellbook.1 to open"
            );
            let opt_rect = core::with(|c| {
                c.options
                    .get(&sel1)
                    .and_then(|opts| opts.get(1))
                    .and_then(|o| o.rect)
                    .expect("second spellbook option rect")
            });
            let opt_pos = rect_center(opt_rect);
            let books_before = set_book_count();
            // Press down on an option, then Alice leaves so Bob slides into row 1.
            pointer_down(&mut app, layout, opt_pos, 42);
            core::with(|c| {
                c.act(UiAction::LobbyChanged(Box::new(make_lobby(vec![
                    seat("Host", 0, Some(1)),
                    seat("Bob", 2, Some(3)),
                ]))));
            });
            for _ in 0..4 {
                app.update();
            }
            assert_eq!(
                core::with(|c| c.open_select.clone()),
                None,
                "{tag}: open per-row spellbook list must close when Bob shifts into Alice's row"
            );
            pointer_up(&mut app, layout, opt_pos, 42);
            assert_eq!(
                set_book_count(),
                books_before,
                "{tag}: releasing option after row shift must not set Bob's spellbook"
            );
        }

        // 4) Normal 4-player lobby: Me at row 2 opens select.lobby.spellbook.2.
        // Removing row 3 (below Me) keeps the list open; removing row 1 (above Me) closes it.
        {
            let mut app = open_lobby(
                size,
                layout,
                vec![
                    seat("Host", 0, Some(1)),
                    seat("Alice", 1, Some(2)),
                    seat("Me", 2, Some(3)),
                    seat("Carol", 3, Some(4)),
                ],
                sim::SeatId(2),
            );
            let sel_pos = rect_center(core::with(|c| c.bounds[&sel2]));
            pointer_down(&mut app, layout, sel_pos, 51);
            pointer_up(&mut app, layout, sel_pos, 51);
            assert_eq!(core::with(|c| c.open_select.clone()), Some(sel2.clone()));

            // Carol (below Me) leaves: Me is still row 2 -> list stays open.
            core::with(|c| {
                c.act(UiAction::LobbyChanged(Box::new(make_lobby(vec![
                    seat("Host", 0, Some(1)),
                    seat("Alice", 1, Some(2)),
                    seat("Me", 2, Some(3)),
                ]))));
            });
            for _ in 0..4 {
                app.update();
            }
            assert_eq!(
                core::with(|c| c.open_select.clone()),
                Some(sel2.clone()),
                "{tag}: removing a lower row must keep Me's open spellbook list open"
            );

            // Alice (above Me) leaves: Me moves to row 1 -> list on row 2 closes.
            core::with(|c| {
                c.act(UiAction::LobbyChanged(Box::new(make_lobby(vec![
                    seat("Host", 0, Some(1)),
                    seat("Me", 2, Some(3)),
                ]))));
            });
            for _ in 0..4 {
                app.update();
            }
            assert_eq!(
                core::with(|c| c.open_select.clone()),
                None,
                "{tag}: removing an upper row must close the moved row's open list"
            );
        }
    }

    core::with(|c| *c = core::Core::new());
}

/// `btn.hud.watchers` ("1 watching" -> "2 watching") keeps the same action when another viewer
/// joins mid-press, so a tap/click started before the count changed must still show the watchers.
#[test]
fn watchers_count_change_mid_press_keeps_the_tap_alive() {
    use super::tooltip::TooltipState;
    use bevy::input::ButtonState;
    use bevy::input::mouse::MouseButtonInput;
    use bevy::input::touch::{TouchInput, TouchPhase};

    let watchers_id = ids::BTN_HUD_WATCHERS.id();
    let notice_id = ids::TOAST_PARTY_NOTICE.id();

    for (size, layout) in [
        (Vec2::new(800., 360.), LayoutMode::CompactTouch),
        (Vec2::new(1280., 720.), LayoutMode::Desktop),
    ] {
        let mut c = core::Core::with_mode(Mode::Real);
        crate::play::tests::quick_duel(&mut c, 0);
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.safe_area = SafeAreaInsets::default();
        c.act(UiAction::Watchers(vec!["Mara".into()]));
        core::with(|slot| *slot = c);

        let mut app = phone(size, SafeAreaInsets::default());
        app.init_resource::<TooltipState>()
            .init_resource::<crate::input::InputGate>()
            .add_systems(
                PreUpdate,
                super::input::pointer_and_keys.after(bevy::input::InputSystems),
            );
        for _ in 0..4 {
            app.update();
        }
        let win = app
            .world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let rect = core::with(|c| {
            let n = &c.shell.snapshot_arc().nodes[&watchers_id];
            assert_eq!(n.label, "1 watching");
            assert!(n.enabled);
            c.bounds[&watchers_id]
        });
        let pos = Vec2::new(
            rect.x as f32 + rect.w as f32 * 0.5,
            rect.y as f32 + rect.h as f32 * 0.5,
        );

        if layout == LayoutMode::CompactTouch {
            app.world_mut().write_message(TouchInput {
                phase: TouchPhase::Started,
                position: pos,
                window: win,
                force: None,
                id: 7,
            });
        } else {
            let mut w = app
                .world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(app.world_mut())
                .unwrap();
            w.set_cursor_position(Some(pos));
            app.update();
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Pressed,
                window: win,
            });
        }
        app.update();

        // A second viewer joins while the finger/mouse is held down.
        core::with(|c| c.act(UiAction::Watchers(vec!["Mara".into(), "Theo".into()])));
        for _ in 0..3 {
            app.update();
        }
        core::with(|c| {
            let n = &c.shell.snapshot_arc().nodes[&watchers_id];
            assert_eq!(n.label, "2 watching");
            assert!(
                n.enabled,
                "{size} {layout:?}: watchers count update must not pause btn.hud.watchers"
            );
        });

        if layout == LayoutMode::CompactTouch {
            app.world_mut().write_message(TouchInput {
                phase: TouchPhase::Ended,
                position: pos,
                window: win,
                force: None,
                id: 7,
            });
        } else {
            let mut w = app
                .world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(app.world_mut())
                .unwrap();
            w.set_cursor_position(Some(pos));
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Released,
                window: win,
            });
        }
        for _ in 0..3 {
            app.update();
        }
        let shown = core::with(|c| {
            c.shell
                .snapshot_arc()
                .nodes
                .get(&notice_id)
                .map(|n| n.label.clone())
        });
        assert!(
            shown
                .as_deref()
                .is_some_and(|s| s.contains("Mara") && s.contains("Theo")),
            "{size} {layout:?}: releasing watchers press after count change must show watchers, got {shown:?}"
        );
    }

    core::with(|c| *c = core::Core::new());
}

/// On desktop, the post-match summary anchors near the bottom so its footer stays put, so notices
/// (such as "Replay download requested" or a stack of three) must stay clear of the footer buttons.
#[test]
fn desktop_summary_notices_stay_off_the_footer_buttons() {
    let footer_buttons = [
        ids::BTN_POST_WATCH_REPLAY,
        ids::BTN_POST_EXPORT_REPLAY,
        ids::BTN_POST_REMATCH,
        ids::BTN_POST_MAIN_MENU,
    ];
    let mut errors = BTreeSet::new();

    for size in [
        Vec2::new(1024., 600.),
        Vec2::new(1280., 720.),
        Vec2::new(1920., 1080.),
    ] {
        for count in [1usize, 3] {
            let mut c = core::Core::with_mode(Mode::Real);
            crate::play::tests::quick_duel(&mut c, 0);
            c.manual_clock = true;
            c.layout_override = Some(LayoutMode::Desktop);
            c.safe_area = SafeAreaInsets::default();
            let rows = (0..4)
                .map(|i| ui::PostMatchRow {
                    name: format!("Artificer {}", i + 1),
                    team: sim::TeamId(i),
                    survived_ticks: 3600,
                    damage_dealt: 220,
                    env_damage: 30,
                    self_damage: 10,
                    kos: 2,
                    stolen: 0,
                })
                .collect();
            c.act(UiAction::MatchOver(Box::new(ui::PostMatchFacts {
                outcome: Some(sim::Outcome::Win(sim::TeamId(0))),
                rows,
                highlight: Some("Heaviest Hand: Artificer 1 · 220 damage".into()),
                why: Some("1:00 · Artificer 1 knocked out Artificer 2 with Thunder Shock".into()),
                cast_log: vec![long_cast(); 20],
                has_replay: true,
                gave_up: false,
                knockout_without_line: false,
            })));
            c.tick(650);
            c.act(UiAction::ReplayDownloadStarted);
            if count == 3 {
                c.act(UiAction::Profile(ui::ProfileEvent::Notice(
                    "Session only · Back up in Settings / Profile".into(),
                )));
                c.act(UiAction::LateReturn);
            }
            core::with(|slot| *slot = c);

            let mut app = phone(size, SafeAreaInsets::default());
            for _ in 0..5 {
                app.update();
            }

            let tag = format!("{size} notices={count}");
            core::with(|c| {
                let toasts: Vec<(QaId, ui::Rect)> = c
                    .bounds
                    .iter()
                    .filter(|(id, _)| id.as_str().starts_with("toast."))
                    .map(|(id, &r)| (id.clone(), r))
                    .collect();
                if toasts.len() != count {
                    errors.insert(format!(
                        "{tag}: expected {count} visible notices, got {}",
                        toasts.len()
                    ));
                }
                for (tid, tr) in &toasts {
                    if tr.x < 0
                        || tr.y < 0
                        || tr.x + tr.w > size.x as i32
                        || tr.y + tr.h > size.y as i32
                        || tr.h < 10
                    {
                        errors.insert(format!("{tag}: {tid} clipped or outside screen: {tr:?}"));
                    }
                    for btn in footer_buttons {
                        let br = c.bounds[&btn.id()];
                        if overlap(*tr, br) {
                            errors.insert(format!(
                                "{tag}: {tid} {tr:?} overlaps footer button {btn:?} {br:?}"
                            ));
                        }
                    }
                }
            });
        }
    }

    core::with(|c| *c = core::Core::new());
    assert!(errors.is_empty(), "{errors:#?}");
}

/// Pressing "Keep watching" closes the summary; when the match then ends and re-opens the summary
/// by itself with "New Room" in the same place, its buttons start with a 600 ms pause (mouse,
/// touch, and keyboard) while player-opened windows (such as Pause) still answer immediately.
#[test]
fn unsolicited_summary_open_after_keep_watching_pauses_buttons_for_600ms() {
    use super::tooltip::TooltipState;
    use bevy::input::ButtonState;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::mouse::MouseButtonInput;
    use bevy::input::touch::{TouchInput, TouchPhase};

    let rematch_id = ids::BTN_POST_REMATCH.id();
    let pause_btn_id = ids::BTN_HUD_PAUSE.id();
    let pause_resume_id = ids::BTN_PAUSE_RESUME.id();
    let post_modal = ids::MODAL_POST_MATCH.id();
    let pause_modal = ids::MODAL_PAUSE.id();

    let relay_lobby = || proto::LobbyState {
        room: proto::RoomCode("ABC234".into()),
        admin: sim::SeatId(0),
        config: sim::MatchConfig::duel(),
        level: None,
        llm_think_s: 120,
        seats: vec![
            proto::LobbySeat {
                name: "Morgana".into(),
                kind: proto::SeatKind::Human,
                team: sim::TeamId(0),
                ready: true,
                spellbook: None,
                skin: None,
                tombstone: sim::TombstoneMask::SOLID,
                owner: Some(proto::ConnId(1)),
                level_ack: proto::LevelAck::Ok,
            },
            proto::LobbySeat {
                name: "Hecate".into(),
                kind: proto::SeatKind::Human,
                team: sim::TeamId(1),
                ready: true,
                spellbook: None,
                skin: None,
                tombstone: sim::TombstoneMask::SOLID,
                owner: Some(proto::ConnId(2)),
                level_ack: proto::LevelAck::Ok,
            },
        ],
        started: true,
    };

    let finished_facts = || ui::PostMatchFacts {
        outcome: Some(sim::Outcome::Win(sim::TeamId(1))),
        rows: vec![ui::PostMatchRow {
            name: "Morgana".into(),
            team: sim::TeamId(0),
            survived_ticks: 1800,
            damage_dealt: 65,
            env_damage: 10,
            self_damage: 0,
            kos: 0,
            stolen: 0,
        }],
        highlight: Some("Heaviest Hand: Hecate · 120 damage".into()),
        why: Some("0:40 · Hecate won".into()),
        cast_log: vec![long_cast(); 4],
        has_replay: true,
        gave_up: false,
        knockout_without_line: false,
    };

    let rect_center =
        |r: ui::Rect| Vec2::new(r.x as f32 + r.w as f32 * 0.5, r.y as f32 + r.h as f32 * 0.5);
    let primary_win = |app: &mut App| -> Entity {
        app.world_mut()
            .query_filtered::<Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap()
    };
    let tap_or_click = |app: &mut App, layout: LayoutMode, pos: Vec2, touch_id: u64| {
        let win = primary_win(app);
        if layout == LayoutMode::CompactTouch {
            app.world_mut().write_message(TouchInput {
                phase: TouchPhase::Started,
                position: pos,
                window: win,
                force: None,
                id: touch_id,
            });
            app.update();
            app.world_mut().write_message(TouchInput {
                phase: TouchPhase::Ended,
                position: pos,
                window: win,
                force: None,
                id: touch_id,
            });
        } else {
            let mut w = app
                .world_mut()
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(app.world_mut())
                .unwrap();
            w.set_cursor_position(Some(pos));
            app.update();
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Pressed,
                window: win,
            });
            app.update();
            app.world_mut().write_message(MouseButtonInput {
                button: MouseButton::Left,
                state: ButtonState::Released,
                window: win,
            });
        }
        for _ in 0..3 {
            app.update();
        }
    };
    let on_summary = || core::with(|c| c.shell.snapshot_arc().open_modals.contains(&post_modal));

    let setup_reopened_summary = |size: Vec2, safe: SafeAreaInsets, layout: LayoutMode| -> App {
        let mut c = core::Core::with_mode(Mode::Stub);
        c.manual_clock = true;
        c.layout_override = Some(layout);
        c.safe_area = safe;
        c.act(UiAction::RoomJoined {
            lobby: Box::new(relay_lobby()),
            seat: Some(sim::SeatId(0)),
        });
        c.act(UiAction::ContinuingMatch(Box::new(ui::PostMatchFacts {
            outcome: None,
            rows: vec![],
            highlight: None,
            why: None,
            cast_log: vec![],
            has_replay: false,
            gave_up: true,
            knockout_without_line: false,
        })));
        c.tick(650);
        core::with(|slot| *slot = c);

        let mut app = phone(size, safe);
        app.init_resource::<TooltipState>()
            .init_resource::<crate::input::InputGate>()
            .add_systems(
                PreUpdate,
                super::input::pointer_and_keys.after(bevy::input::InputSystems),
            );
        for _ in 0..4 {
            app.update();
        }

        // First press: player taps/clicks "Keep watching", closing the summary.
        let keep_pos = rect_center(core::with(|c| {
            let n = &c.shell.snapshot_arc().nodes[&rematch_id];
            assert_eq!(n.label, "Keep watching");
            assert!(n.enabled);
            c.bounds[&rematch_id]
        }));
        tap_or_click(&mut app, layout, keep_pos, 1);
        assert!(
            !on_summary(),
            "{size} {layout:?}: Keep watching must close the summary"
        );

        // Match ends right after: summary re-opens BY ITSELF with "New Room".
        core::with(|c| c.act(UiAction::MatchOver(Box::new(finished_facts()))));
        for _ in 0..4 {
            app.update();
        }
        assert!(on_summary());
        app
    };

    for (size, safe, layout) in [
        (
            Vec2::new(800., 360.),
            SafeAreaInsets {
                left: 59.,
                right: 59.,
                bottom: 16.,
                top: 0.,
            },
            LayoutMode::CompactTouch,
        ),
        (
            Vec2::new(1280., 720.),
            SafeAreaInsets::default(),
            LayoutMode::Desktop,
        ),
    ] {
        let tag = format!("{size} {layout:?}");

        // 1) Pointer + keyboard at 0 ms and 300 ms do nothing; at 650 ms pointer works.
        {
            let mut app = setup_reopened_summary(size, safe, layout);
            let pos = rect_center(core::with(|c| {
                let n = &c.shell.snapshot_arc().nodes[&rematch_id];
                assert_eq!(n.label, "New Room");
                assert!(
                    !n.enabled,
                    "{tag}: externally opened summary must pause New Room at 0 ms"
                );
                c.bounds[&rematch_id]
            }));

            // 0 ms: second tap/click and keyboard Enter/Space/Escape do nothing.
            tap_or_click(&mut app, layout, pos, 2);
            assert!(on_summary(), "{tag}: pointer press at 0 ms must do nothing");
            let win = primary_win(&mut app);
            for (key_code, logical_key) in [
                (KeyCode::Enter, Key::Enter),
                (KeyCode::Space, Key::Space),
                (KeyCode::Escape, Key::Escape),
            ] {
                core::with(|c| c.move_focus(Some(rematch_id.clone())));
                app.world_mut().write_message(KeyboardInput {
                    key_code,
                    logical_key,
                    state: ButtonState::Pressed,
                    text: None,
                    repeat: false,
                    window: win,
                });
                for _ in 0..3 {
                    app.update();
                }
                assert!(
                    on_summary(),
                    "{tag}: keyboard {key_code:?} at 0 ms must do nothing"
                );
            }

            // 300 ms: still paused for pointer and keyboard.
            core::with(|c| c.tick(300));
            for _ in 0..3 {
                app.update();
            }
            assert!(
                !core::with(|c| c.shell.snapshot_arc().nodes[&rematch_id].enabled),
                "{tag}: still paused at 300 ms"
            );
            tap_or_click(&mut app, layout, pos, 3);
            assert!(
                on_summary(),
                "{tag}: pointer press at 300 ms must do nothing"
            );
            core::with(|c| c.move_focus(Some(rematch_id.clone())));
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::Enter,
                logical_key: Key::Enter,
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window: win,
            });
            for _ in 0..3 {
                app.update();
            }
            assert!(
                on_summary(),
                "{tag}: keyboard Enter at 300 ms must do nothing"
            );

            // 650 ms total: re-enabled, pointer press leaves the summary.
            core::with(|c| c.tick(350));
            for _ in 0..4 {
                app.update();
            }
            assert!(
                core::with(|c| c.shell.snapshot_arc().nodes[&rematch_id].enabled),
                "{tag}: re-enabled at 650 ms"
            );
            let pos = rect_center(core::with(|c| c.bounds[&rematch_id]));
            tap_or_click(&mut app, layout, pos, 4);
            assert!(
                !on_summary(),
                "{tag}: pointer press at 650 ms must leave the summary"
            );
        }

        // 2) Keyboard Enter at 650 ms leaves the summary.
        {
            let mut app = setup_reopened_summary(size, safe, layout);
            core::with(|c| c.tick(650));
            for _ in 0..4 {
                app.update();
            }
            core::with(|c| c.move_focus(Some(rematch_id.clone())));
            let win = primary_win(&mut app);
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::Enter,
                logical_key: Key::Enter,
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window: win,
            });
            for _ in 0..3 {
                app.update();
            }
            assert!(
                !on_summary(),
                "{tag}: keyboard Enter at 650 ms must leave the summary"
            );
        }

        // 3) A window the player opened themselves (Pause) answers at 0 ms with no pause.
        {
            let mut c = core::Core::with_mode(Mode::Stub);
            c.manual_clock = true;
            c.layout_override = Some(layout);
            c.safe_area = safe;
            c.act(UiAction::RoomJoined {
                lobby: Box::new(relay_lobby()),
                seat: Some(sim::SeatId(0)),
            });
            core::with(|slot| *slot = c);

            let mut app = phone(size, safe);
            app.init_resource::<TooltipState>()
                .init_resource::<crate::input::InputGate>()
                .add_systems(
                    PreUpdate,
                    super::input::pointer_and_keys.after(bevy::input::InputSystems),
                );
            for _ in 0..4 {
                app.update();
            }
            let pause_pos = rect_center(core::with(|c| c.bounds[&pause_btn_id]));
            tap_or_click(&mut app, layout, pause_pos, 10);
            assert!(
                core::with(|c| {
                    let s = c.shell.snapshot_arc();
                    s.open_modals.contains(&pause_modal) && s.nodes[&pause_resume_id].enabled
                }),
                "{tag}: player-opened Pause modal must enable Resume immediately at 0 ms"
            );
            let resume_pos = rect_center(core::with(|c| c.bounds[&pause_resume_id]));
            tap_or_click(&mut app, layout, resume_pos, 11);
            assert!(
                core::with(|c| !c.shell.snapshot_arc().open_modals.contains(&pause_modal)),
                "{tag}: player-opened Pause modal must answer immediately at 0 ms"
            );
        }
    }

    core::with(|c| *c = core::Core::new());
}
