//! A Ball takes its caster's speed along the aim, so nobody runs into the back of their own shot.
//! Only forwards, only the opening release, and the guide shows exactly the same flight.
use std::sync::{Arc, OnceLock};

use sim::buttons::{HOVER, LEFT, RIGHT};
use sim::{
    Act, ArtificerId, BodyView, DamageCause, Level, MatId, MatchInit, MatchMode, Px, ShotPreview,
    Sim, SimEvent, Tables, TickInput, WindPreset,
};

const W: usize = 1024;
const H: usize = 320;
const FEET: u16 = 299;
const ME: ArtificerId = ArtificerId(0);
const EAST: u16 = 0;
const WEST: u16 = 32_768;
const UP: u16 = 16_384;

fn tables() -> Arc<Tables> {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    DATA.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    })
    .clone()
}

/// A wide flat arena, the rival far off to the right, and `recipe` in the first slot.
fn world(recipe: &str) -> Sim {
    let t = tables();
    let mut init = MatchInit::duel(5, &t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(W as u16, H as u16);
    let rock = t
        .materials
        .iter()
        .position(|m| m.name == "Bedrock")
        .unwrap();
    for (y, row) in init.level.cells.chunks_mut(W).enumerate() {
        row.fill(MatId(if y > usize::from(FEET) { rock as u8 } else { 0 }));
    }
    init.level.spawns = vec![(400, FEET), (1000, FEET)];
    let book = &mut init.seats[0].spellbook;
    for spell in book.spells.iter_mut().chain(&mut book.ultimates) {
        spell.0.clear();
    }
    book.spells[0] = content::starter::recipe(&t, 0, recipe).unwrap();
    Sim::new(t, &init).unwrap()
}

fn step(s: &mut Sim, buttons: u8, aim: u16, cast: Option<u8>) -> Vec<SimEvent> {
    let mut out = Vec::new();
    let input = TickInput {
        buttons,
        aim,
        act: cast.map(|power| Act::Cast { slot: 0, power }),
    };
    s.tick_multi(&[input, TickInput::default()], &mut out);
    out
}

/// `n` ticks of `buttons`, then a cast. Returns the Balls as launched.
fn cast(s: &mut Sim, n: usize, buttons: u8, aim: u16, power: u8) -> Vec<BodyView> {
    for _ in 0..n {
        step(s, buttons, aim, None);
    }
    let before = s.bodies();
    step(s, buttons, aim, Some(power));
    let new = s
        .bodies()
        .into_iter()
        .filter(|b| before.iter().all(|a| a.id != b.id));
    new.collect()
}

/// Running, jumping and hovering forwards at any power, a plain Ball is never caught from behind.
#[test]
fn nobody_catches_their_own_plain_ball() {
    for recipe in ["ball", "ball straight"] {
        for power in [1, 5, 20, 60, 100] {
            for (warm, buttons) in [(20, RIGHT), (12, RIGHT | HOVER), (60, RIGHT | HOVER)] {
                let mut s = world(recipe);
                let ball = cast(&mut s, warm, buttons, EAST, power)[0];
                for tick in 0..240 {
                    let out = step(&mut s, buttons, EAST, None);
                    let hit = out.iter().any(|e| {
                        matches!(
                            e,
                            SimEvent::Damage {
                                artificer: ME,
                                cause: DamageCause::Hit,
                                ..
                            }
                        )
                    });
                    assert!(!hit, "{recipe} at {power} %, {buttons:#x}, tick {tick}");
                    let me = s.artificers()[0];
                    let Some(b) = s.bodies().into_iter().find(|b| b.id == ball.id) else {
                        break;
                    };
                    assert!(
                        b.pos.x >= me.pos.x,
                        "{recipe} at {power} %: behind at {tick}"
                    );
                }
            }
        }
    }
}

#[test]
fn only_speed_along_the_aim_counts_and_only_forwards() {
    let speed = |buttons, aim| {
        let mut s = world("ball straight");
        let b = cast(&mut s, 20, buttons, aim, 50)[0];
        (b.vx, b.vy)
    };
    let (east, west, up) = (speed(0, EAST), speed(0, WEST), speed(0, UP));
    // Forwards: the walking pace, 1 px a tick.
    let run = speed(RIGHT, EAST);
    assert!((run.0 - east.0 - 256).abs() <= 3, "{east:?} {run:?}");
    assert_eq!(run.1, east.1);
    // Backwards and sideways: not a hair of difference.
    assert_eq!(speed(RIGHT, WEST), west);
    assert_eq!(speed(LEFT, EAST), east);
    assert_eq!(speed(RIGHT, UP), up);
}

/// A ring thrown at a run: the rays ahead gain, the ones behind do not.
#[test]
fn every_ray_gains_along_its_own_direction() {
    let launch = |buttons| {
        let mut s = world("ball straight split split");
        cast(&mut s, 20, buttons, EAST, 50)
    };
    let (still, run) = (launch(0), launch(RIGHT));
    assert!(
        still.len() > 1 && still.len() == run.len(),
        "{}",
        still.len()
    );
    for (a, b) in still.iter().zip(&run) {
        let gain = (f64::from(b.vx).hypot(b.vy.into())) - f64::from(a.vx).hypot(a.vy.into());
        let along = 256. * f64::from(a.vx) / f64::from(a.vx).hypot(a.vy.into());
        assert!(
            (gain - along.max(0.)).abs() < 6.,
            "{a:?} {b:?}: {gain} for {along}"
        );
        let turn = f64::from(a.vy).atan2(a.vx.into()) - f64::from(b.vy).atan2(b.vx.into());
        assert!(turn.abs() < 0.01, "the ray keeps its direction: {turn}");
    }
}

/// What a spell releases later starts from the Ball, not from its caster.
#[test]
fn a_later_release_gains_nothing() {
    let child = |buttons| {
        let mut s = world("ball straight airburst ball straight");
        let first = cast(&mut s, 20, 0, UP, 60)[0].id;
        for _ in 0..200 {
            step(&mut s, buttons, UP, None);
            if let Some(b) = s.bodies().iter().find(|b| b.id != first) {
                return (b.vx, b.vy);
            }
        }
        panic!("nothing was released");
    };
    assert_eq!(child(0), child(RIGHT));
}

/// Carry and Warp put the caster along the Ball. Cast again and again on the move, nothing adds up.
#[test]
fn carry_and_warp_never_run_away() {
    for recipe in ["ball straight carry", "ball straight warp", "ball straight"] {
        let mut s = world(recipe);
        let base = cast(&mut world(recipe), 20, 0, EAST, 100)[0].vx;
        let mut most = 0;
        for tick in 0..1_800 {
            let act = (tick % 7 == 0).then_some(100);
            let aim = if tick / 300 % 2 == 0 { EAST } else { WEST };
            step(
                &mut s,
                if aim == EAST { RIGHT } else { LEFT } | HOVER,
                aim,
                act,
            );
            s.check_actors().unwrap();
            for b in s.bodies() {
                most = most.max(b.vx.abs());
            }
        }
        assert!(
            most > 0 && most <= base + 12 * 256,
            "{recipe}: {most} from {base}"
        );
    }
}

/// The guide drawn on the tick of the cast is the flight, whatever the caster is doing.
#[test]
fn the_guide_is_the_real_flight_while_moving() {
    for recipe in [
        "ball",
        "ball straight",
        "ball lob",
        "ball split split",
        "ball bounce",
        // Wide: its edge touches the ground well before its centre would.
        "ball lob explosive size_up size_up",
    ] {
        for (warm, buttons) in [(0, 0), (20, RIGHT), (12, RIGHT | HOVER), (50, LEFT | HOVER)] {
            for aim in [EAST, 5_000, UP, 28_000, WEST, 60_000] {
                let mut s = world(recipe);
                for _ in 0..warm {
                    step(&mut s, buttons, aim, None);
                }
                let mut shot = ShotPreview::default();
                s.preview_guide(ME, 0, aim, 70, 600, &mut shot).unwrap();
                let before = s.bodies();
                step(&mut s, buttons, aim, Some(70));
                let near = |a: Px, b: Px| (a.x - b.x).abs() <= 1 && (a.y - b.y).abs() <= 1;
                let mut balls: Vec<_> = s.bodies();
                balls.retain(|b| before.iter().all(|a| a.id != b.id));
                assert!(!balls.is_empty(), "{recipe} at {aim}");
                // The guide freezes the world: a Ball coming back down on the caster ends there,
                // though they have really walked on by then.
                let until = match shot.impact {
                    Some(i) if matches!(i.hit, sim::PreviewHit::Artificer(_)) => i.tick - 1,
                    _ => 300,
                };
                for tick in 0..until {
                    if s.bodies().is_empty() {
                        break;
                    }
                    for b in s.bodies() {
                        let on = std::iter::once(&shot.path)
                            .chain(&shot.extra_paths)
                            .any(|p| p.iter().any(|&at| near(at, b.pos)));
                        assert!(
                            on,
                            "{recipe}, {buttons:#x} at {aim}, tick {tick}: {:?}",
                            b.pos
                        );
                    }
                    step(&mut s, buttons, aim, None);
                }
            }
        }
    }
}
