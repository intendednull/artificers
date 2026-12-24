//! Use real, paid recipes, the rendered guide's 36-tick horizon, and
//! ordinary casts to check that warnings are advisory in both modes.
use sim::{
    Act, ArtificerId, DamageKind, Level, MatId, MatchInit, MatchMode, Pose, PreviewHit, Px,
    ShotPreview, Sim, SimEvent, Stroke, Tables, TickInput, TurnPhase, WindPreset,
};
use std::sync::{Arc, OnceLock};

const ME: ArtificerId = ArtificerId(0);
const UP: u16 = 16384;

fn world(mode: MatchMode, recipe: &str, wall: usize, roof: usize) -> Sim {
    world_with(mode, recipe, wall, roof, 224)
}

fn world_with(mode: MatchMode, recipe: &str, wall: usize, roof: usize, rival: u16) -> Sim {
    world_at(64, mode, recipe, wall, roof, rival)
}

fn world_at(x: u16, mode: MatchMode, recipe: &str, wall: usize, roof: usize, rival: u16) -> Sim {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    let t = DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    });
    let mut init = MatchInit::duel(2, t);
    init.config.mode = mode;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(256, 128);
    init.level.spawns = vec![(x, 103), (rival, 103)];
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    for (y, row) in init.level.cells.chunks_mut(256).enumerate() {
        if y >= 104 || y == roof {
            row.fill(stone);
        }
        row[wall] = stone;
    }
    let book = &mut init.seats[0].spellbook;
    for spell in book.spells.iter_mut().chain(&mut book.ultimates) {
        spell.0.clear();
    }
    book.spells[0] = content::starter::recipe(t, 0, recipe).unwrap();
    sim::validate_spellbook(t, book).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    while sim.turn().phase == TurnPhase::TurnIntro {
        sim.tick(TickInput::default(), &mut Vec::new());
    }
    assert_eq!(sim.artificers()[0].pos, Px { x: x.into(), y: 97 });
    sim
}

fn guide(sim: &Sim, aim: u16, power: u8) -> (ShotPreview, Vec<Px>) {
    let before = sim.snapshot();
    let mut path = ShotPreview::default();
    let risk = sim
        .guide_warnings(ME, 0, aim, power, 36, &mut path)
        .unwrap();
    assert_eq!(before, sim.snapshot());
    (path, risk)
}

#[test]
fn aim_warning_matches_actual_blast_boundary_and_cast_still_fires() {
    // Base shockwave radius is 17 + 12. At exactly 29 px no damage
    // occurs. A single Size purchase moves the edge to 20 + 12.
    for mode in [MatchMode::Duel, MatchMode::Live] {
        for (wall, size, expected) in [(93, "", true), (94, "", false), (94, " size_up", true)] {
            let mut s = world(mode, &format!("ball straight explosive{size}"), wall, 0);
            let (p, risk) = guide(&s, 0, 100);
            let impact = p.impact.unwrap().at;
            assert_eq!(impact.x, wall as i32 - 1);
            assert_eq!(risk.contains(&impact), expected);
            let mut events = vec![];
            let mut damage = false;
            let mut fired = false;
            for i in 0..8 {
                events.clear();
                let input = TickInput {
                    act: (i == 0).then_some(Act::Cast {
                        slot: 0,
                        power: 100,
                    }),
                    ..Default::default()
                };
                if mode == MatchMode::Live {
                    s.tick_multi(&[input, TickInput::default()], &mut events);
                } else {
                    s.tick(input, &mut events);
                }
                fired |= events
                    .iter()
                    .any(|e| matches!(e, SimEvent::Explosion { at, .. } if *at == impact));
                damage |= events.iter().any(|e| {
                    matches!(
                        e,
                        SimEvent::Damage {
                            artificer: ME,
                            kind: DamageKind::Blast,
                            ..
                        }
                    )
                });
            }
            assert!(fired);
            assert_eq!(damage, expected, "{mode:?} {wall} {size}");
        }
    }
}

#[test]
fn aim_warning_is_per_ray_respects_power_and_outlasts_the_drawn_arc() {
    // Each of two rays has half of the blast: nine Size give it back its reach.
    let spell = format!("ball straight split_ring explosive{}", " size_up".repeat(9));
    let s = world(MatchMode::Duel, &spell, 48, 0);
    let (p, risk) = guide(&s, 0, 100);
    assert_eq!(p.impact.unwrap().hit, PreviewHit::Artificer(ArtificerId(1)));
    assert_eq!(risk, vec![*p.extra_paths[0].last().unwrap()]);
    let s = world(MatchMode::Live, "ball lob explosive", 0, 0);
    assert!(guide(&s, 0, 100).1.is_empty());
    assert!(!guide(&s, 0, 20).1.is_empty());
    let s = world(MatchMode::Live, "ball straight explosive", 0, 0);
    let (p, risk) = guide(&s, 0, 5);
    assert!(p.impact.is_none() && risk.is_empty());
}

#[test]
fn aim_warning_requires_an_actual_low_roof_or_harmful_contact() {
    for (recipe, wall, roof, angle, expected) in [
        ("ball lob", 0, 79, UP, true),
        ("ball lob", 0, 40, UP, false),
        ("ball lob", 75, 0, 0, false),
        ("ball straight", 0, 79, UP, false),
        ("ball straight element:Acid", 74, 0, 0, true),
        ("ball straight element:Water", 74, 0, 0, false),
        ("gas", 74, 0, 0, false),
        ("gas element:Ice", 84, 0, 0, true),
        ("line dig", 74, 0, 0, false),
        ("line explosive", 74, 0, 0, true),
        ("line dig explosive", 74, 0, 0, false),
        ("liquid:Water", 74, 0, 0, false),
        ("liquid:Water explosive", 74, 0, 0, true),
        // A Ball that bounces off the wall and blows up at the caster's feet.
        ("ball straight on_impact ball explosive", 74, 0, 0, true),
        ("ball straight on_impact ball explosive", 200, 0, 0, false),
        ("ball straight on_impact liquid:Lava", 74, 0, 0, true),
        ("ball straight on_impact liquid:Water", 74, 0, 0, false),
        ("liquid:Lava", 80, 0, 0, true),
        ("liquid:Lava", 0, 0, 0, false),
    ] {
        let s = world(MatchMode::Live, recipe, wall, roof);
        let (_, warnings) = guide(&s, angle, 100);
        assert_eq!(!warnings.is_empty(), expected, "{recipe} {wall} {roof}");
    }
}

#[test]
fn aim_warning_uses_the_drawn_brush_endpoint() {
    let s = world(MatchMode::Duel, "brush:Stone explosive", 0, 0);
    let near = Stroke::from_slice(&[(125, 80), (74, 92)]).unwrap();
    let far = Stroke::from_slice(&[(74, 92), (125, 80)]).unwrap();
    assert_eq!(s.stroke_warnings(ME, 0, &near), vec![Px { x: 74, y: 92 }]);
    assert!(s.stroke_warnings(ME, 0, &far).is_empty());
    let safe = world(MatchMode::Live, "brush:Stone", 0, 0);
    assert!(safe.stroke_warnings(ME, 0, &near).is_empty());
}

/// Whether the caster is hurt within ten seconds of standing still.
fn hurts_me(s: &mut Sim, aim: u16, power: u8) -> bool {
    let mut events = vec![];
    for i in 0..600 {
        let input = TickInput {
            aim,
            act: (i == 0).then_some(Act::Cast { slot: 0, power }),
            ..Default::default()
        };
        s.tick_multi(&[input, TickInput::default()], &mut events);
    }
    events
        .iter()
        .any(|e| matches!(e, SimEvent::Damage { artificer: ME, .. }))
}

/// The warning follows a cast through its payloads and past the drawn arc.
/// Each expectation is checked against the cast itself.
#[test]
fn aim_warning_follows_later_stages_until_they_land() {
    let ring = "split_ring split_ring split_ring split_ring";
    for (recipe, aim, expected) in [
        // Straight up and far beyond the 36 drawn ticks, then back down.
        ("ball explosive".to_owned(), UP, true),
        ("ball airburst ball explosive".to_owned(), UP, true),
        ("ball airburst ball explosive".to_owned(), 0, false),
        (format!("ball on_impact ball explosive {ring}"), UP, true),
        ("ball short_fuse ball explosive".to_owned(), UP, true),
        ("line short_fuse ball".to_owned(), 0, false),
        ("ball bounce on_bounce ball explosive".to_owned(), UP, true),
        // Three stages deep.
        (
            "ball on_impact ball on_impact ball explosive".to_owned(),
            UP,
            true,
        ),
        ("ball on_impact ball".to_owned(), 0, false),
    ] {
        let mut s = world(MatchMode::Live, &recipe, 0, 0);
        let (path, risk) = guide(&s, aim, 45);
        assert!(
            path.instant || path.path.len() <= 40,
            "{recipe}: the drawn arc stays short"
        );
        assert_eq!(!risk.is_empty(), expected, "{recipe}: warning");
        assert_eq!(hurts_me(&mut s, aim, 45), expected, "{recipe}: cast");
    }
}

/// A chain that fans out at every stage must stop at the shared budget.
#[test]
fn aim_warning_work_is_bounded_for_the_widest_chain() {
    let fan = "split split split split";
    let chain = format!("ball {fan} on_impact ball {fan} on_impact ball explosive");
    let s = world(MatchMode::Live, &chain, 0, 0);
    let clock = std::time::Instant::now();
    for k in 0..64u16 {
        let (_, risk) = guide(&s, k * 1024, 100);
        assert!(risk.len() <= 16);
    }
    // Generous even for a debug build on a busy machine.
    assert!(clock.elapsed().as_secs() < 20);
}

/// A payload released on a player goes on into them, and so does the guide.
#[test]
fn aim_warning_follows_a_payload_through_the_player_it_hits() {
    let recipe = "ball straight on_impact ball straight explosive";
    for (rival, expected) in [(84, true), (150, false)] {
        let mut s = world_with(MatchMode::Live, recipe, 0, 0, rival);
        let (_, risk) = guide(&s, 0, 100);
        assert_eq!(!risk.is_empty(), expected, "rival at {rival}: warning");
        assert_eq!(hurts_me(&mut s, 0, 100), expected, "rival at {rival}: cast");
    }
}

/// The guide shows the vent dropping to the ground, and warns when that is
/// where the caster stands.
#[test]
fn aim_guide_shows_where_a_volcano_lands() {
    for (recipe, aim, expected) in [
        ("gas volcano", UP, true),
        ("ball straight airburst line volcano", UP, true),
        // The cone lands more than 100 px away.
        ("gas volcano", 0, false),
    ] {
        let mut s = world(MatchMode::Live, recipe, 0, 0);
        let (path, risk) = guide(&s, aim, 60);
        assert_eq!(!risk.is_empty(), expected, "{recipe}: warning");
        if recipe.starts_with("gas") {
            let end = path.path.last().unwrap();
            let fall = path.extra_paths.last().unwrap();
            assert_eq!(fall.first(), Some(end), "{recipe}: starts at the tip");
            assert_eq!(*fall.last().unwrap(), Px { x: end.x, y: 103 });
        }
        if expected {
            assert!(hurts_me(&mut s, aim, 60), "{recipe}: cast");
        }
    }
    // A shot still in the air at the edge of the drawn arc has no landing.
    let s = world(MatchMode::Live, "ball weightless volcano", 0, 0);
    assert!(guide(&s, UP, 20).0.extra_paths.is_empty());
}

/// Only peaks too close to the caster wait. Steeper throws open at the top.
#[test]
fn aim_guide_ends_where_an_airburst_opens() {
    let s = world(MatchMode::Live, "ball airburst ball explosive", 0, 0);
    for power in [60, 100] {
        let flat = guide(&s, UP / 45, power);
        assert_eq!(flat.0.path.len(), 8);
        assert!(flat.0.path.last().unwrap().x >= 64 + 35 * i32::from(power) / 60);
        assert!(flat.1.is_empty(), "{power}: {:?}", flat.1);
        assert!(!hurts_me(&mut s.clone(), UP / 45, power), "{power}");
    }
    for aim in [UP / 4, UP / 2, UP * 3 / 4] {
        let arc = guide(&s, aim, 60).0.path;
        let top = arc.iter().map(|p| p.y).min().unwrap();
        assert!(arc.len() > 8 && arc.last().unwrap().y == top);
    }
}

/// Caldera's vent opens in a later stage, often past the end of the drawn
/// arc. The guide still marks the exact spot, and warns within lava's reach.
#[test]
fn aim_guide_shows_where_a_later_volcano_lands() {
    let recipe = "ball lob on_impact line volcano duration_up";
    let deg = |d: i32| (d * 65536 / 360) as u16;
    for (degrees, power, expected) in [
        (0, 60, true),
        (4, 100, true),
        (10, 60, true),
        (15, 100, false),
        (60, 60, true),
    ] {
        // The rival stands behind the caster, clear of the shot.
        let mut s = world_with(MatchMode::Live, recipe, 0, 0, 20);
        let (path, risk) = guide(&s, deg(degrees), power);
        assert_eq!(!risk.is_empty(), expected, "{degrees} at {power}: warning");
        let fall = path.extra_paths.last().expect("the vent's fall");
        let mut probe = s.clone();
        let mut events = vec![];
        for i in 0..240 {
            let input = TickInput {
                aim: deg(degrees),
                act: (i == 0).then_some(Act::Cast { slot: 0, power }),
                ..Default::default()
            };
            probe.tick_multi(&[input, TickInput::default()], &mut events);
            if probe.active_phenomena().next().is_some() {
                break;
            }
        }
        let vent = probe.active_phenomena().next().expect("a vent opens").at;
        assert_eq!(fall.last(), Some(&vent), "{degrees} at {power}: landing");
        if degrees < 15 {
            assert_eq!(hurts_me(&mut s, deg(degrees), power), expected, "{degrees}");
        }
    }
}

/// Players see the guide without its warnings, and it is the same guide. A full set of warnings
/// used to cut the list of later Volcanoes short; now up to five of them always show.
#[test]
fn the_plain_guide_is_the_warned_guide_without_the_warnings() {
    for recipe in [
        "ball",
        "ball explosive split split",
        "ball lob on_impact line volcano duration_up",
        "ball split split split split on_impact ball split split split split on_impact line volcano",
        "line volcano",
        "ball airburst gas element:Electricity",
        "liquid:Lava",
    ] {
        let s = world(MatchMode::Live, recipe, 200, 0);
        for k in 0..24 {
            let aim = (k * 65536 / 24) as u16;
            for from in [None, Some(still(Px { x: 80, y: 90 }))] {
                let (mut plain, mut warned) = (ShotPreview::default(), ShotPreview::default());
                s.preview_guide_from(ME, 0, aim, 80, 36, from, &mut plain)
                    .unwrap();
                s.guide_warnings_from(ME, 0, aim, 80, 36, from, &mut warned)
                    .unwrap();
                let falls = plain.extra_paths.split_off(warned.extra_paths.len());
                assert!(plain == warned, "{recipe} at {aim}");
                assert!(falls.is_empty() || recipe.starts_with("ball split"));
            }
        }
    }
}

fn still(at: Px) -> Pose {
    Pose { at, vx: 0, vy: 0 }
}

/// Everything a guide shows for one aim: the paths, the warnings, the Warp landing, and for a
/// Brush its stroke and that stroke's warnings.
fn shown(
    s: &Sim,
    aim: u16,
    stroke: &Stroke,
    from: Option<Pose>,
) -> impl PartialEq + std::fmt::Debug {
    let before = s.snapshot();
    let mut p = ShotPreview::default();
    let risk = s.guide_warnings_from(ME, 0, aim, 60, 36, from, &mut p);
    let all = (
        (p.path, p.extra_paths, p.impact, p.instant, risk),
        s.warp_guide_from(ME, 0, aim, 60, None, from),
        s.warp_guide_from(ME, 0, aim, 60, Some(stroke), from),
        s.plan_stroke_from(ME, 0, stroke, from.map(|p| p.at)),
        s.stroke_warnings_from(ME, 0, stroke, from),
    );
    assert_eq!(before, s.snapshot(), "a guide changes nothing");
    all
}

const POSED: &[&str] = &[
    "ball explosive",
    "ball straight explosive",
    "ball bounce bounce explosive",
    "ball on_impact ball explosive",
    "ball straight airburst line volcano",
    "ball lob on_impact line volcano",
    "gas volcano",
    "line explosive",
    "liquid:Lava",
    "ball warp",
    "line warp",
    "gas on_impact line warp",
    "brush:Stone explosive",
    "brush:Water warp",
    "brush:Stone on_impact ball explosive",
];

/// A guide from a starting pose is the guide of a caster who really stands there: every dot,
/// later stage, warning, landing and stroke. From no pose, or from the caster's own place, it is
/// the guide there has always been.
#[test]
fn a_guide_from_a_pose_is_the_guide_of_a_caster_standing_there() {
    let stroke = Stroke::from_slice(&[(110, 80), (90, 60), (78, 92)]).unwrap();
    let place = |x| Px { x, y: 97 };
    let mut moved = 0;
    for recipe in POSED {
        let mode = MatchMode::Live;
        let here = world_at(64, mode, recipe, 140, 30, 224);
        let there = world_at(73, mode, recipe, 140, 30, 224);
        for aim in (0..32u16).map(|k| k * 2048) {
            let real = shown(&there, aim, &stroke, None);
            assert_eq!(
                shown(&here, aim, &stroke, Some(still(place(73)))),
                real,
                "{recipe} at {aim}"
            );
            let old = shown(&here, aim, &stroke, None);
            assert_eq!(
                shown(&here, aim, &stroke, Some(still(place(64)))),
                old,
                "{recipe} at {aim}"
            );
            moved += usize::from(old != real);
        }
    }
    assert!(moved > 200, "the pose changes the guide: {moved}");
}

/// Walking right and aiming back left, the shot passes where the room still has the caster. That
/// is no warning. One that comes back down on the predicted body is.
#[test]
fn the_self_hit_warning_is_about_the_predicted_body() {
    let from = Some(still(Px { x: 73, y: 97 }));
    let s = world(MatchMode::Live, "ball straight", 0, 0);
    let mut p = ShotPreview::default();
    let left = 32768;
    let risk = s.guide_warnings_from(ME, 0, left, 100, 36, from, &mut p);
    assert_eq!(risk, Ok(vec![]), "the old place is empty");
    assert!(p.path.last().unwrap().x < 50, "it flew on: {:?}", p.path);
    assert_ne!(p.impact.map(|i| i.hit), Some(PreviewHit::Artificer(ME)));

    let s = world(MatchMode::Live, "ball", 0, 0);
    let risk = s.guide_warnings_from(ME, 0, UP, 45, 600, from, &mut p);
    let hit = p.impact.unwrap();
    assert_eq!(
        hit.hit,
        PreviewHit::Artificer(ME),
        "back down on the caster"
    );
    assert_eq!(risk, Ok(vec![hit.at]));
    assert!(
        (69..=77).contains(&hit.at.x),
        "on the predicted body: {hit:?}"
    );
}

/// A stroke drawn from the predicted body and cast from the real one, up to a dozen pixels
/// either way: the room clips it to its reach and never refuses it.
#[test]
fn a_stroke_at_the_edge_of_reach_is_clipped_and_never_refused() {
    let mut furthest = 0;
    for ahead in -12..=12 {
        for end in [(255, 97), (0, 97), (64, 0), (200, 10), (5, 20), (255, 127)] {
            let mut s = world(MatchMode::Live, "brush:Water", 0, 0);
            let from = Px {
                x: 64 + ahead,
                y: 97,
            };
            let far = Stroke::from_slice(&[(from.x as u16, 90), end]).unwrap();
            let drawn = s.plan_stroke_from(ME, 0, &far, Some(from)).unwrap();
            // What the client commits: points already clamped to the reach it showed.
            let stroke = Stroke::from_slice(&drawn.waypoints).unwrap();
            let cast = s.plan_stroke(ME, 0, &stroke).unwrap();
            let (a, b) = (*drawn.pixels.last().unwrap(), *cast.pixels.last().unwrap());
            let off = |a: u16, b: u16| (i32::from(a) - i32::from(b)).abs();
            furthest = furthest.max(off(a.0, b.0).max(off(a.1, b.1)));

            let mut events = vec![];
            let input = TickInput {
                act: Some(Act::CastStroke { slot: 0, stroke }),
                ..Default::default()
            };
            s.tick_multi(&[input, TickInput::default()], &mut events);
            let has = |f: fn(&SimEvent) -> bool| events.iter().any(f);
            assert!(
                has(|e| matches!(e, SimEvent::Cast { artificer: ME, .. })),
                "{ahead} {end:?}"
            );
            assert!(
                !has(|e| matches!(e, SimEvent::InputRejected { .. })),
                "{ahead} {end:?}: {events:?}"
            );
        }
    }
    eprintln!("a stroke's end moves by up to {furthest} px for a body up to 12 px out");
    assert!(
        furthest <= 13,
        "clipped by no more than the body was out: {furthest}"
    );
}
