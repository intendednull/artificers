//! The rays of a Split share the spell: each has 1/N of everything, and so has what it releases
//! later. All rays together never carry more than one would. Counts stay whole.
//!
//! On SIM 39, where every ray had the whole spell, each of these fails.
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, Needs, ShotPreview, Sim, SimEvent, SpellRef, Tables,
    TickInput, TurnPhase, WindPreset,
};
use std::sync::Arc;

const RAYS: [u16; 5] = [1, 2, 3, 10, 99];

fn tables() -> Arc<Tables> {
    Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
}

fn spell(t: &Tables, recipe: &str) -> SpellRef {
    content::starter::recipe(t, 0, recipe).unwrap_or_else(|e| panic!("{recipe}: {e}"))
}

/// `recipe` with " S" as the levels of a Split into `n`.
fn split(recipe: &str, n: u16) -> String {
    recipe.replace(" S", &" split".repeat(usize::from(n) - 1))
}

/// A level stone floor, the first player's first Action, and a rival with plenty of health.
fn arena(t: &Arc<Tables>, recipe: &str, gap: u16) -> Sim {
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    let mut init = MatchInit::duel(7, t);
    init.config.wind = WindPreset::Calm;
    init.config.hp = 9_999;
    init.level = Level::flat(1024, 576);
    init.level.spawns = vec![(300, 499), (300 + gap, 499)];
    for (y, row) in init.level.cells.chunks_mut(1024).enumerate() {
        row.fill(if y >= 500 { stone } else { MatId::AIR });
    }
    let book = &mut init.seats[0].spellbook;
    for r in book.spells.iter_mut().chain(&mut book.ultimates) {
        r.0.clear();
    }
    book.spells[0] = spell(t, recipe);
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    while !(sim.turn().phase == TurnPhase::Action && sim.needs() == Needs::Input(sim::SeatId(0))) {
        let act = matches!(sim.needs(), Needs::Input(_)).then_some(Act::EndTurn);
        sim.tick(
            TickInput {
                act,
                ..TickInput::default()
            },
            &mut vec![],
        );
    }
    sim
}

/// Health the rival loses to one cast, until the turn after next begins.
fn hurts(start: &Sim, aim: u16) -> u32 {
    let (mut s, mut lost, mut ev) = (start.clone(), 0, vec![]);
    let turn = s.turn().turn;
    let mut act = Some(Act::Cast { slot: 0, power: 75 });
    for _ in 0..4_000 {
        let act = match s.needs() {
            Needs::Input(_) if s.turn().turn == turn => act.take(),
            Needs::Input(sim::SeatId(0)) | Needs::Finished(_) => break,
            Needs::Input(_) => Some(Act::EndTurn),
            _ => None,
        };
        s.tick(
            TickInput {
                aim,
                act,
                ..TickInput::default()
            },
            &mut ev,
        );
        for e in ev.drain(..) {
            if let SimEvent::Damage {
                artificer: ArtificerId(1),
                amount,
                ..
            } = e
            {
                lost += u32::from(amount);
            }
        }
    }
    lost
}

/// The compiled numbers of one ray, for every emitter that has them.
#[test]
fn each_ray_has_its_part_of_every_stat() {
    let t = tables();
    // Enhancements first, then the share.
    let up = "power_up power_up range_up range_up range_up size_up size_up";
    for (recipe, owner) in [
        ("line S", 0),
        ("liquid:Water S", 0),
        ("gas element:Fire S", 0),
        ("brush:Stone S", 0),
        ("ball dig S", 0),
        ("ball explosive S", 0),
    ] {
        for more in ["", up] {
            let of = |n: u16| {
                let r = spell(&t, &format!("{} {more}", split(recipe, n)));
                (
                    sim::emitter_stats(&t, &r.0, owner).unwrap(),
                    sim::power_values(&t, &r.0, owner).unwrap(),
                )
            };
            let (one, (direct, blast)) = of(1);
            for n in RAYS {
                let (ray, power) = of(n);
                let what = format!("{recipe} {more} at {n} rays");
                assert_eq!(power, (direct / n, blast / n), "{what}: damage");
                assert_eq!(ray.damage, one.damage / n, "{what}");
                assert_eq!(ray.range, (one.range / n).max(1), "{what}: reach");
                if one.width > 0 && recipe != "ball explosive S" {
                    // Of the percentage, then of the width: a pixel less at most.
                    let whole = (one.width / n).max(1);
                    assert!(
                        (whole.saturating_sub(1).max(1)..=whole).contains(&ray.width),
                        "{what}: width {}",
                        ray.width
                    );
                }
                assert!(ray.cells <= (one.cells / n).max(1), "{what}: volume");
                assert_eq!(ray.bounces, one.bounces, "{what}: counts stay whole");
            }
        }
    }
}

/// A lobbed Ball flies as far as the square of its speed.
#[test]
fn a_lobbed_ray_lands_at_its_part_of_the_distance() {
    let t = tables();
    for (recipe, aim) in [("ball S", 8192u16), ("line S", 0), ("liquid:Water S", 0)] {
        // The first ray of a Ring follows the aim.
        let far = |n: u16| {
            let s = arena(&t, &split(recipe, n).replace("split", "split_ring"), 600);
            let me = s.artificers()[0].pos;
            let mut p = ShotPreview::default();
            s.preview_shot(ArtificerId(0), 0, aim, 100, 1_200, &mut p)
                .unwrap();
            let level = p.path.iter().rev().find(|p| aim == 0 || p.y <= me.y);
            level.map_or(0, |p| p.x - me.x)
        };
        let one = far(1);
        assert!(one > 90, "{recipe} {one}");
        for n in [2u16, 3, 10] {
            let (ray, want) = (far(n), one / i32::from(n));
            // A path ends on a whole tick and a whole pixel.
            assert!(
                (ray - want).abs() <= 4 + want / 12,
                "{recipe} at {n}: {ray} of {want}"
            );
        }
    }
}

/// A straight Ball has no arc to end it: it flies more slowly, and for less long.
#[test]
fn a_straight_ray_flies_its_part_of_the_distance() {
    let t = tables();
    let s = arena(
        &t,
        "ball straight split_ring split_ring split_ring split_ring split_ring split_ring split_ring split_ring split_ring",
        700,
    );
    let mut p = ShotPreview::default();
    s.preview_shot(ArtificerId(0), 0, 0, 100, 1_200, &mut p)
        .unwrap();
    let far = p.path.last().unwrap().x - s.artificers()[0].pos.x;
    // Alone: 8.5 px a tick for 600 ticks, further than any map is wide.
    assert!((480..=510).contains(&far), "{far} of 510");
}

/// Three Balls that each release three, that each release three: 27 with a 27th each.
#[test]
fn shares_multiply_through_every_stage() {
    let t = tables();
    for blast in ["", " explosive"] {
        let one = sim::power_values(
            &t,
            &spell(&t, &format!("ball{blast} power_up power_up power_up")).0,
            0,
        )
        .unwrap();
        for stages in 2..=5usize {
            let stage = format!("ball{blast} split split power_up power_up power_up");
            let r = spell(&t, &vec![stage; stages].join(" on_impact "));
            for k in 0..stages {
                let owner =
                    r.0.iter()
                        .enumerate()
                        .filter(|(_, m)| t.modules[usize::from(m.module)].id == "ball")
                        .nth(k)
                        .unwrap()
                        .0;
                let balls = 3u16.pow(k as u32 + 1);
                let ray = sim::power_values(&t, &r.0, owner).unwrap();
                assert_eq!(
                    ray,
                    (one.0 / balls, one.1 / balls),
                    "{blast} stage {k} of {stages}"
                );
                // And all of them together exactly what one would.
                let (hit, burst) = sim::power_shares(&t, &r.0, owner).unwrap();
                assert_eq!((hit.total, burst.total), one);
                assert_eq!((hit.least, burst.least), ray);
                assert!(hit.most - hit.least <= 1 && burst.most - burst.least <= 1);
            }
        }
    }
}

/// Hundreds of tiny Balls add up to no more than one of them in each stage. A spread can still land
/// a stage that a single Ball would have missed.
#[test]
fn no_stage_of_a_cascade_carries_more_than_one_ball() {
    let t = tables();
    for blast in ["", " explosive"] {
        let (direct, burst) =
            sim::power_values(&t, &spell(&t, &format!("ball{blast}")).0, 0).unwrap();
        for (stages, rays) in [(3usize, 3u16), (4, 3), (5, 2)] {
            let stage = split(&format!("ball{blast} S"), rays);
            let s = arena(&t, &vec![stage; stages].join(" on_impact "), 60);
            let most = (0..=12).map(|k| hurts(&s, k * 910)).max().unwrap();
            // Embers and falls are not the Balls' own.
            let carried = u32::from(direct + burst) * stages as u32;
            assert!(
                most <= carried,
                "{blast} {stages} stages of {rays}: {most} of {carried}"
            );
        }
    }
}

/// Each rebound divides what is left: five of them make 32 children with a 32nd each.
#[test]
fn every_rebound_divides_the_ball_again() {
    let t = tables();
    let mut s = arena(
        &t,
        "ball power_up power_up power_up power_up power_up element:Water bounce bounce bounce bounce bounce on_bounce split",
        700,
    );
    let whole = s.artificers().len();
    assert_eq!(whole, 2);
    let mut most = 0;
    let mut ev = vec![];
    let mut speeds = vec![];
    for k in 0..900 {
        let act = (k == 0).then_some(Act::Cast {
            slot: 0,
            power: 100,
        });
        s.tick(
            TickInput {
                aim: 10_922,
                act,
                ..TickInput::default()
            },
            &mut ev,
        );
        most = most.max(s.bodies().len());
        if let Some(b) = s.bodies().first() {
            speeds.push((
                s.bodies().len(),
                i64::from(b.vx).pow(2) + i64::from(b.vy).pow(2),
            ));
        }
    }
    assert!(most >= 8, "the children split again: {most}");
    // The energy a Ball can fly on at least halves with every split.
    let top = |n: usize| speeds.iter().filter(|(k, _)| *k == n).map(|s| s.1).max();
    let (one, two) = (top(1).unwrap(), top(2).unwrap());
    assert!(two * 2 <= one + one / 10, "{two} of {one}");
}

/// The guide shows where the rays really go.
#[test]
fn the_guide_follows_a_shared_ray_like_the_cast() {
    let t = tables();
    for recipe in [
        "ball S",
        "ball straight S",
        "ball S on_impact ball explosive",
    ] {
        for n in [2u16, 3, 10] {
            let text = split(recipe, n).replace("split", "split_ring");
            let mut s = arena(&t, &text, 700);
            let mut shown = ShotPreview::default();
            s.preview_shot(ArtificerId(0), 0, 8192, 100, 1_200, &mut shown)
                .unwrap();
            let shown = shown.path;
            let act = Some(Act::Cast {
                slot: 0,
                power: 100,
            });
            s.tick(
                TickInput {
                    aim: 8192,
                    act,
                    ..TickInput::default()
                },
                &mut vec![],
            );
            let id = s.bodies().first().unwrap().id;
            let mut flown = vec![];
            for _ in 0..200 {
                if let Some(b) = s.bodies().iter().find(|b| b.id == id) {
                    flown.push(b.pos);
                }
                s.tick(TickInput::default(), &mut vec![]);
            }
            let same = flown.iter().zip(&shown).filter(|(a, b)| a == b).count();
            assert!(
                !flown.is_empty() && same + 1 >= flown.len().min(shown.len()),
                "{text}: {same} of {}",
                flown.len()
            );
        }
    }
}

/// Splitting never changed the price, and still does not.
#[test]
fn a_ray_still_costs_one_point() {
    let t = tables();
    for recipe in ["ball S", "line S", "ball explosive S"] {
        let points = |n| sim::spell_weight(&t, &spell(&t, &split(recipe, n)).0);
        let stacks = recipe.matches(" S").count() as u16;
        for n in [2u16, 3, 10] {
            assert_eq!(points(n), points(1) + stacks * (n - 1), "{recipe} at {n}");
        }
    }
    // As on SIM 39.
    for (recipe, points) in [
        ("ball split on_impact ball split", 14),
        ("ball split split on_impact ball split split", 17),
    ] {
        assert_eq!(
            sim::spell_weight(&t, &spell(&t, recipe).0),
            points,
            "{recipe}"
        );
    }
}

/// A snapshot of a half-flown cascade restores, and goes on the same way.
#[test]
fn a_cascade_in_the_air_survives_a_snapshot() {
    let t = tables();
    for recipe in [
        "ball split split on_impact ball split split explosive",
        "ball split split timed_fuse gas element:Fire",
        "liquid:Lava split split split",
        "gas element:Fire split split",
        "ball bounce bounce on_bounce split",
        "ball volcano split split",
        "ball black_hole split split",
        "ball when_near split split on_impact ball",
    ] {
        let Ok(r) = content::starter::recipe(&t, 0, recipe) else {
            continue;
        };
        assert!(!r.0.is_empty());
        let mut s = arena(&t, recipe, 80);
        let act = Some(Act::Cast { slot: 0, power: 60 });
        s.tick(
            TickInput {
                aim: 8192,
                act,
                ..TickInput::default()
            },
            &mut vec![],
        );
        for tick in 0..240 {
            if tick % 12 == 0 {
                let mut again = Sim::restore(t.clone(), &s.snapshot())
                    .unwrap_or_else(|e| panic!("{recipe} at {tick}: {e:?}"));
                again.tick(TickInput::default(), &mut vec![]);
                let mut same = s.clone();
                same.tick(TickInput::default(), &mut vec![]);
                assert_eq!(again.state_hash(), same.state_hash(), "{recipe} at {tick}");
            }
            s.tick(TickInput::default(), &mut vec![]);
        }
    }
}
