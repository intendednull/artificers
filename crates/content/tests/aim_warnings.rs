//! Use real, paid recipes, the rendered guide's 36-tick horizon, and
//! ordinary casts to check that warnings are advisory in both modes.
use sim::{
    Act, ArtificerId, DamageKind, Level, MatId, MatchInit, MatchMode, PreviewHit, Px, ShotPreview,
    Sim, SimEvent, Stroke, Tables, TickInput, TurnPhase, WindPreset,
};
use std::sync::{Arc, OnceLock};

const ME: ArtificerId = ArtificerId(0);
const UP: u16 = 16384;

fn world(mode: MatchMode, recipe: &str, wall: usize, roof: usize) -> Sim {
    world_with(mode, recipe, wall, roof, 224)
}

fn world_with(mode: MatchMode, recipe: &str, wall: usize, roof: usize, rival: u16) -> Sim {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    let t = DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    });
    let mut init = MatchInit::duel(2, t);
    init.config.mode = mode;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(256, 128);
    init.level.spawns = vec![(64, 103), (rival, 103)];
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
    assert_eq!(sim.artificers()[0].pos, Px { x: 64, y: 97 });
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
    let s = world(MatchMode::Duel, "ball straight split_ring explosive", 48, 0);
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
