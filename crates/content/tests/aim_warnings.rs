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
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    let t = DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    });
    let mut init = MatchInit::duel(2, t);
    init.config.mode = mode;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(256, 128);
    init.level.spawns = vec![(64, 103), (224, 103)];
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
fn aim_warning_is_per_ray_and_respects_power_and_the_short_horizon() {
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
        ("ball straight on_impact ball explosive", 74, 0, 0, false),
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
