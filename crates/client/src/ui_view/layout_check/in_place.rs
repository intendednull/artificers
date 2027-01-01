use super::*;
use crate::play::Mode;
use bevy::input::ButtonState;
use bevy::input::mouse::MouseButtonInput;
use bevy::ui::Outline;
use sim::tables::StatusKind;
use ui::{CastSelection, HudArtificer, HudFacts, HudLive, LayoutMode, UiAction, ids};

fn rgba(c: Color) -> [u8; 4] {
    let s = c.to_srgba();
    [
        (s.red.clamp(0., 1.) * 255.).round() as u8,
        (s.green.clamp(0., 1.) * 255.).round() as u8,
        (s.blue.clamp(0., 1.) * 255.).round() as u8,
        (s.alpha.clamp(0., 1.) * 255.).round() as u8,
    ]
}

#[derive(Debug, PartialEq)]
struct NodeSnap {
    qa: Option<QaId>,
    display: Display,
    vis: Visibility,
    inherited_vis: bool,
    rect: [i32; 4],
    text: Option<String>,
    text_color: Option<[u8; 4]>,
    font_size: Option<bevy::text::FontSize>,
    bg: Option<[u8; 4]>,
    border: Option<[[u8; 4]; 4]>,
    base_border: Option<([u8; 4], Option<[u8; 4]>)>,
    outline: Option<[u8; 4]>,
    image: Option<(AssetId<Image>, [u8; 4])>,
    children: Vec<NodeSnap>,
}

fn snap_entity(world: &World, e: Entity) -> NodeSnap {
    let node = world.get::<Node>(e);
    let display = node.map_or(Display::Flex, |n| n.display);
    let vis = world.get::<Visibility>(e).copied().unwrap_or_default();
    let inherited_vis = world.get::<InheritedVisibility>(e).is_none_or(|v| v.get());
    let rect = match (
        world.get::<ComputedNode>(e),
        world.get::<UiGlobalTransform>(e),
    ) {
        (Some(cn), Some(xf)) => {
            let r = rect_of(cn, xf);
            [
                (r.min.x * 10.).round() as i32,
                (r.min.y * 10.).round() as i32,
                (r.max.x * 10.).round() as i32,
                (r.max.y * 10.).round() as i32,
            ]
        }
        _ => [0; 4],
    };
    let children = world
        .get::<Children>(e)
        .map(|c| c.iter().map(|ch| snap_entity(world, ch)).collect())
        .unwrap_or_default();
    NodeSnap {
        qa: world.get::<view::QaTag>(e).map(|t| t.0.clone()),
        display,
        vis,
        inherited_vis,
        rect,
        text: world.get::<Text>(e).map(|t| t.0.clone()),
        text_color: world.get::<TextColor>(e).map(|c| rgba(c.0)),
        font_size: world.get::<TextFont>(e).map(|f| f.font_size),
        bg: world.get::<BackgroundColor>(e).map(|c| rgba(c.0)),
        border: world
            .get::<BorderColor>(e)
            .map(|b| [rgba(b.left), rgba(b.top), rgba(b.right), rgba(b.bottom)]),
        base_border: world
            .get::<view::BaseBorder>(e)
            .map(|b| (rgba(b.all), b.left.map(rgba))),
        outline: world.get::<Outline>(e).map(|o| rgba(o.color)),
        image: world
            .get::<ImageNode>(e)
            .map(|i| (i.image.id(), rgba(i.color))),
        children,
    }
}

fn ui_root_entity(app: &mut App) -> Entity {
    app.world_mut()
        .query_filtered::<Entity, With<view::UiRoot>>()
        .single(app.world())
        .expect("UiRoot present")
}

fn dump_tree(app: &mut App) -> NodeSnap {
    let root = ui_root_entity(app);
    snap_entity(app.world(), root)
}

fn hud_app(size: Vec2, safe: SafeAreaInsets) -> App {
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
    .init_resource::<tooltip::TooltipState>()
    .init_resource::<crate::input::InputGate>()
    .init_resource::<CanvasImages>()
    .init_resource::<crate::anvil::AnvilTextures>()
    .init_resource::<Synced>()
    .insert_resource(safe)
    .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_millis(20),
    ))
    .init_resource::<crate::pointer::Pointer>()
    .add_systems(Startup, (setup, (joystick::setup, tooltip::setup)).chain())
    .add_systems(
        PreUpdate,
        input::pointer_and_keys.after(bevy::input::InputSystems),
    )
    .add_systems(
        Update,
        (scale_to_window, sync, tooltip::update, joystick::update).chain(),
    )
    .add_systems(
        PostUpdate,
        (
            notices::place,
            tooltip::place,
            roster::clear_health,
            measure,
            hover_style,
        )
            .chain()
            .after(UiSystems::PostLayout)
            .after(UiSystems::Stack)
            .after(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
    )
    .add_systems(Last, digits::draw);
    let mut fonts = app.world_mut().resource_mut::<Assets<Font>>();
    let fonts = crate::fonts::Fonts::add(&mut fonts);
    app.insert_resource(fonts);
    app.update();
    let mut cameras = app.world_mut().query::<&mut Camera>();
    for mut camera in cameras.iter_mut(app.world_mut()) {
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: size.as_uvec2(),
            scale_factor: 1.,
        });
    }
    app
}

fn make_match_core(layout: LayoutMode, safe: SafeAreaInsets) -> core::Core {
    let mut c = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut c, 0);
    c.manual_clock = true;
    c.layout_override = Some(layout);
    c.safe_area = safe;
    c
}

fn base_facts(players: u8, live: bool) -> HudFacts {
    let artificers = (0..players)
        .map(|i| HudArtificer {
            id: sim::ArtificerId(i),
            team: sim::TeamId(i),
            hp: 120,
            hover: 100,
            stain: None,
            danger: false,
            name: format!("Artificer{}", i + 1),
            seat: Some(sim::SeatId(i)),
            is_local: i == 0,
            is_active: i == 0,
            lives: live.then_some(3),
            down: false,
            leads: live && i == 0,
        })
        .collect();
    HudFacts {
        phase: Some(if live {
            sim::TurnPhase::Sandbox
        } else {
            sim::TurnPhase::Action
        }),
        active_seat: Some(sim::SeatId(0)),
        ticks_left: Some(600),
        round: 2,
        wind_pct: 10,
        artificers,
        live: live.then_some(HudLive {
            lives: 3,
            ..Default::default()
        }),
        ..Default::default()
    }
}

struct Step {
    name: &'static str,
    expect_in_place: bool,
    select: Option<CastSelection>,
    facts: HudFacts,
}

fn build_steps(players: u8, live: bool) -> Vec<Step> {
    use StatusKind::*;
    let f0 = base_facts(players, live);

    // 1. Selected spell change -> slot 1
    let s1 = Step {
        name: "select spell 1",
        expect_in_place: true,
        select: Some(CastSelection::Spell(1)),
        facts: f0.clone(),
    };

    // 2. Selected spell change -> slot 6 (ultimate)
    let s2 = Step {
        name: "select ultimate spell 6",
        expect_in_place: true,
        select: Some(CastSelection::Spell(6)),
        facts: f0.clone(),
    };

    // 3. Select Swift (hides power gauge + spell caption)
    let s3 = Step {
        name: "select swift",
        expect_in_place: true,
        select: Some(CastSelection::Swift),
        facts: f0.clone(),
    };

    // 4. Cooldown start on multiple spells + swift, switch from Swift back to ready spell 2
    let mut f4 = f0.clone();
    f4.spell_cooldowns = [12, 3, 0, 0, 0, 0, 1];
    f4.swift_cooldown = 4;
    f4.swift_used = !live;
    let s4 = Step {
        name: "cooldown start",
        expect_in_place: true,
        select: Some(CastSelection::Spell(2)),
        facts: f4,
    };

    // 5. Cooldown tick + stains appearing on all players
    let mut f5 = f0.clone();
    f5.spell_cooldowns = [11, 2, 0, 0, 0, 0, 1];
    f5.swift_cooldown = 3;
    f5.swift_used = !live;
    let stains_a = [Wet, Burning, Corroding, Shocked, Oiled, Polymorphed];
    for (i, a) in f5.artificers.iter_mut().enumerate() {
        a.stain = Some((stains_a[i % stains_a.len()], 75));
    }
    let s5 = Step {
        name: "cooldown tick + stains appear",
        expect_in_place: true,
        select: None,
        facts: f5,
    };

    // 6. Cooldown tick + stains changing (Burning -> Corroding tests text<->icon on wide phone!)
    //    + not affordable / recovering (live recovery_ticks or round-1 heavy lock)
    let mut f6 = f0.clone();
    f6.spell_cooldowns = [1, 1, 0, 0, 0, 0, 1];
    f6.swift_cooldown = 1;
    f6.round = 1;
    if let Some(l) = &mut f6.live {
        l.recovery_ticks = 30;
    }
    f6.artificers[0].stain = None;
    if let Some(a) = f6.artificers.get_mut(1) {
        a.stain = Some((Corroding, 40));
    }
    for a in f6.artificers.iter_mut().skip(2) {
        a.stain = Some((Chilled, 50));
    }
    let s6 = Step {
        name: "cooldown tick + stains change + recovering/locked",
        expect_in_place: true,
        select: None,
        facts: f6,
    };

    // 7. Cooldown end + all stains gone
    let mut f7 = f0.clone();
    f7.spell_cooldowns = [0; sim::SLOTS];
    f7.swift_cooldown = 0;
    f7.swift_used = false;
    let s7 = Step {
        name: "cooldown end + stains cleared",
        expect_in_place: true,
        select: Some(CastSelection::Spell(0)),
        facts: f7,
    };

    // 8. Rival knocked out (hp = 0)
    let mut f8 = f0.clone();
    if let Some(a) = f8.artificers.get_mut(1) {
        a.hp = 0;
    }
    let s8 = Step {
        name: "rival knocked out",
        expect_in_place: false,
        select: None,
        facts: f8,
    };

    // 9. Local player knocked out (hp = 0)
    let mut f9 = f0.clone();
    f9.artificers[0].hp = 0;
    if let Some(l) = &mut f9.live {
        l.down_ticks = Some(120);
    }
    let s9 = Step {
        name: "local knocked out",
        expect_in_place: false,
        select: None,
        facts: f9,
    };

    // 10. Local player comes back after knockout (respawned with full HP, dock restored)
    let mut f10 = f0.clone();
    if let Some(l) = &mut f10.live {
        l.lives = 2;
        l.down_ticks = None;
    }
    if live {
        f10.artificers[0].lives = Some(2);
    }
    let s10 = Step {
        name: "respawn after knockout",
        expect_in_place: false,
        select: Some(CastSelection::Spell(1)),
        facts: f10.clone(),
    };

    // 11. In-place cooldown + selection + stain update after coming back from knockout
    let mut f11 = f10;
    f11.spell_cooldowns = [12, 0, 0, 0, 0, 0, 0];
    f11.artificers[0].stain = Some((Burning, 65));
    let s11 = Step {
        name: "in-place update after respawn",
        expect_in_place: true,
        select: Some(CastSelection::Spell(3)),
        facts: f11,
    };

    vec![
        Step {
            name: "initial",
            expect_in_place: false,
            select: Some(CastSelection::Spell(0)),
            facts: f0,
        },
        s1,
        s2,
        s3,
        s4,
        s5,
        s6,
        s7,
        s8,
        s9,
        s10,
        s11,
    ]
}

fn apply_step(app: &mut App, step: &Step, force_rebuild: bool) {
    core::with(|c| {
        c.shell
            .model
            .update(UiAction::HudFacts(Box::new(step.facts.clone())));
        if let Some(sel) = step.select {
            match sel {
                CastSelection::Spell(slot) => c.shell.model.set_selected_spell(slot),
                CastSelection::Swift => c.act(UiAction::Click(ids::BTN_HUD_UTILITY.id())),
                CastSelection::Disarmed => {}
            }
        }
        if force_rebuild {
            c.generation += 1;
        }
        c.synced = false;
    });
    for _ in 0..3 {
        app.update();
    }
}

#[test]
fn hud_in_place_updates_match_full_rebuild() {
    let configs = [
        (
            "desktop 2p turns",
            Vec2::new(1280., 720.),
            SafeAreaInsets::default(),
            LayoutMode::Desktop,
            2u8,
            false,
        ),
        (
            "desktop 6p live",
            Vec2::new(1280., 720.),
            SafeAreaInsets::default(),
            LayoutMode::Desktop,
            6u8,
            true,
        ),
        (
            "phone 640x360 cutouts 6p live",
            Vec2::new(640., 360.),
            SafeAreaInsets {
                left: 59.,
                right: 59.,
                ..default()
            },
            LayoutMode::CompactTouch,
            6u8,
            true,
        ),
        (
            "phone 568x320 cutouts 6p live",
            Vec2::new(568., 320.),
            SafeAreaInsets {
                left: 59.,
                right: 59.,
                ..default()
            },
            LayoutMode::CompactTouch,
            6u8,
            true,
        ),
        (
            "phone 844x390 2p turns",
            Vec2::new(844., 390.),
            SafeAreaInsets::default(),
            LayoutMode::CompactTouch,
            2u8,
            false,
        ),
    ];

    fn find_qa<'a>(node: &'a NodeSnap, want: &QaId) -> Option<&'a NodeSnap> {
        if node.qa.as_ref() == Some(want) {
            return Some(node);
        }
        node.children.iter().find_map(|c| find_qa(c, want))
    }

    let spell0_id = ids::BTN_HUD_SPELL.at(0).unwrap();
    for (label, size, safe, layout, players, live) in configs {
        let steps = build_steps(players, live);
        core::with(|c| *c = make_match_core(layout, safe));
        let mut app = hud_app(size, safe);

        // Pass 1: natural in-place updates.
        let mut in_place_snaps = Vec::with_capacity(steps.len());
        let mut prev_root = None;
        for step in &steps {
            apply_step(&mut app, step, false);
            let root = ui_root_entity(&mut app);
            if step.expect_in_place {
                assert_eq!(
                    Some(root),
                    prev_root,
                    "{label} step {:?}: expected in-place refresh, but UiRoot rebuilt",
                    step.name
                );
            }
            prev_root = Some(root);
            let tree = dump_tree(&mut app);
            // At 568x320 with 59 px cutouts, "12s" triggers `look.bare`, hiding the socket.
            if label == "phone 568x320 cutouts 6p live" {
                if step.name == "cooldown start" || step.name == "in-place update after respawn" {
                    let slot0 = find_qa(&tree, &spell0_id).expect("spell 0 present");
                    let socket = &slot0.children[0].children[0];
                    assert_eq!(
                        (socket.display, socket.vis),
                        (Display::None, Visibility::Hidden),
                        "{label} step {:?}: socket must be hidden under bare 12s layout",
                        step.name
                    );
                } else if step.name == "cooldown end + stains cleared" {
                    let slot0 = find_qa(&tree, &spell0_id).expect("spell 0 present");
                    let socket = &slot0.children[0].children[0];
                    assert_eq!(
                        (socket.display, socket.vis),
                        (Display::Flex, Visibility::Inherited),
                        "{label} step {:?}: socket must reappear when cooldown ends",
                        step.name
                    );
                }
            }
            in_place_snaps.push(tree);
        }

        // Pass 2: same sequence with forced full rebuild at every step (same App so AssetIds match).
        core::with(|c| *c = make_match_core(layout, safe));
        for (idx, step) in steps.iter().enumerate() {
            apply_step(&mut app, step, true);
            let rebuilt = dump_tree(&mut app);
            assert_eq!(
                in_place_snaps[idx], rebuilt,
                "{label} step {:?}: in-place tree differed from full rebuild",
                step.name
            );
        }
    }
    core::with(|c| *c = core::Core::new());
}

fn tooltip_texts(world: &World) -> Vec<String> {
    let Some(root) = world
        .iter_entities()
        .find(|e| e.contains::<tooltip::TooltipRoot>())
        .map(|e| e.id())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(e) = stack.pop() {
        if let Some(t) = world.get::<Text>(e) {
            out.push(t.0.clone());
        }
        if let Some(ch) = world.get::<Children>(e) {
            stack.extend(ch.iter());
        }
    }
    out
}

fn tooltip_visible(world: &World) -> bool {
    world
        .iter_entities()
        .find(|e| e.contains::<tooltip::TooltipRoot>())
        .and_then(|e| e.get::<Visibility>())
        .is_some_and(|v| *v == Visibility::Visible)
}

fn set_cursor(app: &mut App, pos: Vec2) {
    let mut win = app
        .world_mut()
        .query_filtered::<&mut Window, With<PrimaryWindow>>()
        .single_mut(app.world_mut())
        .unwrap();
    win.set_cursor_position(Some(pos));
}

#[test]
fn hud_in_place_updates_preserve_tooltip_focus_hover_and_press() {
    let size = Vec2::new(1280., 720.);
    let safe = SafeAreaInsets::default();
    let c = make_match_core(LayoutMode::Desktop, safe);
    core::with(|cur| *cur = c);
    let mut app = hud_app(size, safe);

    let mut facts = base_facts(2, true);
    facts.artificers[0].stain = Some((StatusKind::Wet, 80));
    core::with(|c| {
        c.shell
            .model
            .update(UiAction::HudFacts(Box::new(facts.clone())));
        c.synced = false;
    });
    for _ in 0..3 {
        app.update();
    }

    let root0 = ui_root_entity(&mut app);
    let spell0_id = ids::BTN_HUD_SPELL.at(0).unwrap();
    let spell1_id = ids::BTN_HUD_SPELL.at(1).unwrap();
    let spell2_id = ids::BTN_HUD_SPELL.at(2).unwrap();
    let stain0_id = ids::HUD_ARTIFICER_STAIN.at(0).unwrap();

    // 1. Tooltip open on spell 0 while cooldown starts and ticks.
    let spell0_rect = core::with(|c| c.bounds[&spell0_id]);
    let spell0_center = Vec2::new(
        spell0_rect.x as f32 + spell0_rect.w as f32 * 0.5,
        spell0_rect.y as f32 + spell0_rect.h as f32 * 0.5,
    );
    set_cursor(&mut app, spell0_center);
    // Advance hover delay past DESKTOP_HOVER_DELAY_MS (20 ms per frame via ManualDuration).
    for _ in 0..6 {
        app.update();
    }
    assert!(tooltip_visible(app.world()), "spell 0 tooltip should open");
    assert!(
        tooltip_texts(app.world()).iter().any(|t| t == "Ready"),
        "expected Ready chip: {:?}",
        tooltip_texts(app.world())
    );

    facts.spell_cooldowns[0] = 5;
    core::with(|c| {
        c.shell
            .model
            .update(UiAction::HudFacts(Box::new(facts.clone())))
    });
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        ui_root_entity(&mut app),
        root0,
        "cooldown start must not rebuild UiRoot"
    );
    assert!(
        tooltip_visible(app.world()),
        "tooltip stays visible across cooldown start"
    );
    assert!(
        tooltip_texts(app.world())
            .iter()
            .any(|t| t.contains("Ready in 5 seconds")),
        "expected updated 5s cooldown tooltip: {:?}",
        tooltip_texts(app.world())
    );

    facts.spell_cooldowns[0] = 4;
    core::with(|c| {
        c.shell
            .model
            .update(UiAction::HudFacts(Box::new(facts.clone())))
    });
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        ui_root_entity(&mut app),
        root0,
        "cooldown tick must not rebuild UiRoot"
    );
    assert!(
        tooltip_texts(app.world())
            .iter()
            .any(|t| t.contains("Ready in 4 seconds")),
        "expected updated 4s cooldown tooltip: {:?}",
        tooltip_texts(app.world())
    );

    // 2. Tooltip open on stain badge while gauge changes, stain changes, and stain disappears.
    let stain_rect = core::with(|c| c.bounds[&stain0_id]);
    set_cursor(
        &mut app,
        Vec2::new(
            stain_rect.x as f32 + stain_rect.w as f32 * 0.5,
            stain_rect.y as f32 + stain_rect.h as f32 * 0.5,
        ),
    );
    for _ in 0..5 {
        app.update();
    }
    assert!(tooltip_visible(app.world()), "stain tooltip should open");
    assert!(
        tooltip_texts(app.world())
            .iter()
            .any(|t| t.contains("Gauge: 80%")),
        "expected 80% stain gauge: {:?}",
        tooltip_texts(app.world())
    );

    facts.artificers[0].stain = Some((StatusKind::Wet, 45));
    core::with(|c| {
        c.shell
            .model
            .update(UiAction::HudFacts(Box::new(facts.clone())))
    });
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        ui_root_entity(&mut app),
        root0,
        "stain gauge change must not rebuild"
    );
    assert!(
        tooltip_texts(app.world())
            .iter()
            .any(|t| t.contains("Gauge: 45%")),
        "expected 45% stain gauge: {:?}",
        tooltip_texts(app.world())
    );

    facts.artificers[0].stain = Some((StatusKind::Burning, 60));
    core::with(|c| {
        c.shell
            .model
            .update(UiAction::HudFacts(Box::new(facts.clone())))
    });
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        ui_root_entity(&mut app),
        root0,
        "stain change must not rebuild"
    );
    assert!(
        tooltip_texts(app.world()).iter().any(|t| t == "Burning"),
        "expected Burning tooltip: {:?}",
        tooltip_texts(app.world())
    );

    facts.artificers[0].stain = None;
    core::with(|c| {
        c.shell
            .model
            .update(UiAction::HudFacts(Box::new(facts.clone())))
    });
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        ui_root_entity(&mut app),
        root0,
        "stain clear must not rebuild"
    );
    assert!(
        !tooltip_visible(app.world()),
        "stain tooltip should hide when stain clears"
    );
    assert!(
        core::with(|c| !c.bounds.contains_key(&stain0_id)),
        "cleared stain should not appear in measured bounds"
    );

    // 3a. Focus on spell 1 + hover on spell 2 survive in-place updates.
    core::with(|c| {
        c.focus = Some(spell1_id.clone());
        c.synced = false;
    });
    let spell2_rect = core::with(|c| c.bounds[&spell2_id]);
    let spell2_center = Vec2::new(
        spell2_rect.x as f32 + spell2_rect.w as f32 * 0.5,
        spell2_rect.y as f32 + spell2_rect.h as f32 * 0.5,
    );
    set_cursor(&mut app, spell2_center);
    for _ in 0..3 {
        app.update();
    }
    let root_focused = ui_root_entity(&mut app);
    let find_tag = |app: &mut App, want: &QaId| -> Entity {
        app.world_mut()
            .query::<(Entity, &view::QaTag)>()
            .iter(app.world())
            .find_map(|(e, t)| (t.0 == *want).then_some(e))
            .expect("tagged entity exists")
    };
    let slot1_before = find_tag(&mut app, &spell1_id);
    let slot2_before = find_tag(&mut app, &spell2_id);

    facts.spell_cooldowns[0] = 3;
    facts.spell_cooldowns[1] = 2;
    facts.artificers[0].stain = Some((StatusKind::Oiled, 90));
    core::with(|c| {
        c.shell
            .model
            .update(UiAction::HudFacts(Box::new(facts.clone())))
    });
    for _ in 0..3 {
        app.update();
    }

    assert_eq!(
        ui_root_entity(&mut app),
        root_focused,
        "UiRoot must stay intact"
    );
    assert_eq!(
        find_tag(&mut app, &spell1_id),
        slot1_before,
        "focused slot entity must stay intact"
    );
    assert_eq!(
        find_tag(&mut app, &spell2_id),
        slot2_before,
        "hovered slot entity must stay intact"
    );
    assert_eq!(core::with(|c| c.focus.clone()), Some(spell1_id.clone()));

    let theme = app.world().resource::<Theme>();
    let cyan = rgba(theme.cyan);
    let brass = rgba(theme.brass_bright);
    let slot1_outline = app
        .world()
        .get::<Outline>(slot1_before)
        .map(|o| rgba(o.color));
    let slot1_border = rgba(app.world().get::<BorderColor>(slot1_before).unwrap().top);
    let slot2_border = rgba(app.world().get::<BorderColor>(slot2_before).unwrap().top);
    assert_eq!(slot1_outline, Some(cyan), "focused slot keeps cyan outline");
    assert_eq!(
        slot1_border, brass,
        "focused slot keeps brass_bright border"
    );
    assert_eq!(
        slot2_border, brass,
        "hovered slot keeps brass_bright border"
    );

    // 3b. Focus + in-flight pointer press on spell 2 survive in-place updates and complete on release.
    core::with(|c| {
        c.focus = Some(spell2_id.clone());
        c.synced = false;
    });
    for _ in 0..3 {
        app.update();
    }
    let root_pressed = ui_root_entity(&mut app);
    let slot2_pressed = find_tag(&mut app, &spell2_id);
    let win_entity = app
        .world_mut()
        .query_filtered::<Entity, With<PrimaryWindow>>()
        .single(app.world())
        .unwrap();
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Pressed,
        window: win_entity,
    });
    app.update();

    // Drive cooldown tick + stain change mid-press.
    facts.spell_cooldowns[0] = 2;
    facts.spell_cooldowns[1] = 1;
    facts.artificers[0].stain = Some((StatusKind::Wet, 55));
    core::with(|c| {
        c.shell
            .model
            .update(UiAction::HudFacts(Box::new(facts.clone())))
    });
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        ui_root_entity(&mut app),
        root_pressed,
        "UiRoot must stay intact mid-press"
    );
    assert_eq!(
        find_tag(&mut app, &spell2_id),
        slot2_pressed,
        "pressed slot entity must stay intact"
    );
    assert_eq!(core::with(|c| c.focus.clone()), Some(spell2_id.clone()));

    // Release press on spell 2 -> completes the click and selects spell 2.
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: ButtonState::Released,
        window: win_entity,
    });
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        ui_root_entity(&mut app),
        root_pressed,
        "selecting spell 2 via click must not rebuild"
    );
    assert_eq!(
        core::with(|c| c.shell.model.cast_selection()),
        CastSelection::Spell(2),
        "in-flight press on spell 2 must complete after in-place updates"
    );
    core::with(|c| *c = core::Core::new());
}
