//! Shaping, legibility and shared font pages for small figures.
use super::*;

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
    // The heading face keeps its own figures at this size, like any large type.
    for (font, px) in [
        (theme.header_font_px(20.), 24.),
        (theme.mono_font(12.), 12.),
    ] {
        let id = app
            .world_mut()
            .spawn((Text::new(sample), font, TextLayout::no_wrap()))
            .id();
        labels.push((id, px));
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
                // The smallest label here has 10 px.
                assert_eq!(replaced.get() > 0, !heading || 10. * sharp < 16.);
                assert_eq!(runs.get(), 0);
            }
        }
    }
}

/// "Live Trial · 5 s behind" said ":" on a phone: our narrowest 5, stretched over the height of a heading.
#[test]
fn a_number_in_a_phones_heading_keeps_the_shape_of_the_heading() {
    use bevy::text::TextLayoutInfo;
    let mut core = core::Core::with_mode(Mode::Real);
    crate::play::tests::quick_duel(&mut core, 0);
    core.manual_clock = true;
    core.layout_override = Some(LayoutMode::CompactTouch);
    // Two people share this phone, and the second has a number in the name.
    let mut lobby = core.shell.model.room().unwrap().lobby.clone();
    lobby.seats[0].owner = Some(proto::ConnId(2));
    lobby.seats[1].owner = lobby.seats[0].owner;
    lobby.seats[1].kind = proto::SeatKind::Human;
    lobby.seats[1].name = "Ada 2".into();
    core.shell.model.update(UiAction::RoomJoined {
        lobby: Box::new(lobby),
        seat: Some(sim::SeatId(0)),
    });
    let mut facts = core.shell.model.hud_facts().clone();
    facts.active_seat = Some(sim::SeatId(1));
    facts.phase = Some(sim::TurnPhase::Action);
    core.shell.model.update(UiAction::HudFacts(Box::new(facts)));
    core::with(|c| *c = core);
    let mut app = phone(Vec2::new(667., 375.), SafeAreaInsets::default());
    let theme = app.world().resource::<Theme>().clone();
    for px in [16., 18., 20.] {
        for text in [
            "Live Trial · 5 s behind",
            "Catching up · 18 s left",
            "Catching up · 58 s left",
        ] {
            app.world_mut().spawn((
                Text::new(text),
                theme.header_font_px(px),
                TextLayout::no_wrap(),
            ));
        }
        // The small print keeps the figures that can be told apart there.
        app.world_mut()
            .spawn((Text::new("small 5 18 58"), theme.header_font_px(12.)));
    }
    for _ in 0..4 {
        app.update();
    }
    let (mut headings, mut banner, mut small) = (0, 0, 0);
    let mut texts = app
        .world_mut()
        .query::<(&Text, &TextFont, &TextLayoutInfo)>();
    for (text, font, info) in texts.iter(app.world()) {
        let ours = info
            .glyphs
            .iter()
            .filter(|g| g.atlas_info.texture == theme.figures.id())
            .count();
        if text.starts_with("small") {
            small += ours;
        } else if font.font == theme.header_font(24.).font
            && text.chars().any(|c| c.is_ascii_digit())
        {
            assert_eq!(ours, 0, "{:?} at {:?}", text.0, font.font_size);
            headings += 1;
            banner += usize::from(text.contains("Ada 2"));
        }
    }
    assert!(headings >= 10, "{headings}");
    assert!(banner > 0, "no turn banner with the name");
    assert!(small > 0, "nothing drawn at 12 px");
}
