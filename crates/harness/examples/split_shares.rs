//! What a Split does to a spell: damage to a rival and to the caster, reach, and what a cascade of
//! Splits adds up to. No clock is read, so a busy machine changes nothing.
//!
//! ```sh
//! cargo run --release -p harness --example split_shares            # or: -- damage|reach|cascade|kept
//! ```
//! Damage is the mean over a sweep of aims at a rival with plenty of health on a level floor, and
//! `best` the best of them. `hurt` is how many of those casts cost the caster health.
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, Needs, ShotPreview, Sim, SimEvent, Tables,
    TickInput, TurnPhase, WindPreset,
};
use std::sync::Arc;

const HP: u16 = 9_999;
const FLOOR: u16 = 500;

fn arena(t: &Arc<Tables>, spell: &str, gap: u16, seed: u64) -> Sim {
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    let mut init = MatchInit::duel(seed, t);
    init.config.wind = WindPreset::Calm;
    init.config.hp = HP;
    init.level = Level::flat(1024, 576);
    init.level.spawns = vec![(300, FLOOR - 1), (300 + gap, FLOOR - 1)];
    for (y, row) in init.level.cells.chunks_mut(1024).enumerate() {
        row.fill(if y >= usize::from(FLOOR) {
            stone
        } else {
            MatId::AIR
        });
    }
    for s in &mut init.seats {
        let book = &mut s.spellbook;
        for r in book.spells.iter_mut().chain(&mut book.ultimates) {
            r.0.clear();
        }
        s.spellbook.spells[0] = content::starter::recipe(t, 0, spell).expect(spell);
    }
    let mut sim = Sim::new(t.clone(), &init).unwrap_or_else(|e| panic!("{spell}: {e:?}"));
    // The first player's first Action.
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

/// Health lost by the caster and by the rival, blasts, and the most bodies at once, by the time
/// everything has settled and the rival has passed.
fn cast(start: &Sim, aim: i32, power: u8) -> [u32; 4] {
    let mut s = start.clone();
    let mut act = Some(Act::Cast { slot: 0, power });
    let (mut lost, mut ev, turn) = ([0u32; 4], vec![], s.turn().turn);
    for _ in 0..4_000 {
        let input = TickInput {
            aim: agent::angle_from_decideg(aim),
            act: match s.needs() {
                Needs::Input(_) if s.turn().turn == turn => act.take(),
                Needs::Input(sim::SeatId(0)) => break,
                Needs::Input(_) => Some(Act::EndTurn),
                Needs::Finished(_) => break,
                _ => None,
            },
            ..TickInput::default()
        };
        s.tick(input, &mut ev);
        lost[3] = lost[3].max(s.bodies().len() as u32);
        for e in ev.drain(..) {
            match e {
                SimEvent::Damage {
                    artificer, amount, ..
                } => {
                    lost[usize::from(artificer.0.min(1))] += u32::from(amount);
                }
                SimEvent::Explosion { .. } => lost[2] += 1,
                _ => {}
            }
        }
    }
    lost
}

fn rays(recipe: &str, n: usize) -> String {
    recipe.replace(" S", &" split".repeat(n - 1))
}

fn damage(t: &Arc<Tables>) {
    println!("recipe | rival at | rays | mean to rival | best | mean to caster | hurt");
    for (recipe, gap) in [
        ("ball S", 90),
        ("ball S", 24),
        ("ball explosive S", 90),
        ("ball explosive S", 24),
        ("line S", 60),
        ("line S", 24),
        ("liquid:Lava S", 60),
        ("liquid:Lava S", 24),
        ("gas element:Fire S", 60),
        ("gas element:Fire S", 24),
        ("ball element:Lava S", 90),
    ] {
        for n in [1, 2, 4, 10] {
            let start = arena(t, &rays(recipe, n), gap, 7);
            let shots: Vec<_> = (-50..=600)
                .step_by(25)
                .flat_map(|aim| [50, 75, 100].map(|p| cast(&start, aim, p)))
                .collect();
            let mean =
                |k: usize| shots.iter().map(|s| f64::from(s[k])).sum::<f64>() / shots.len() as f64;
            println!(
                "{recipe} | {gap} | {n} | {:.1} | {} | {:.1} | {:.0}%",
                mean(1),
                shots.iter().map(|s| s[1]).max().unwrap(),
                mean(0),
                100.0 * shots.iter().filter(|s| s[0] > 0).count() as f64 / shots.len() as f64
            );
        }
    }
}

/// How far the middle ray of a level cast goes, and one lobbed at 45 degrees, to the height it left.
fn reach(t: &Arc<Tables>) {
    println!("recipe | rays | reach px | part of one");
    for (recipe, aim) in [
        ("ball S", 450),
        ("ball straight S", 0),
        ("line S", 0),
        ("liquid:Water S", 0),
        ("gas S", 0),
        ("brush:Stone S", 0),
    ] {
        let mut one = 0.0;
        for n in [1usize, 2, 3, 4, 10, 99] {
            let text = rays(recipe, n);
            if sim::spell_weight(t, &content::starter::recipe(t, 0, &text).unwrap().0) > 100 {
                continue;
            }
            let s = arena(t, &text, 700, 7);
            let me = s.artificers()[0].pos;
            // An even Fan has no ray on the aim itself: turn it back.
            let step = if n < 2 {
                0
            } else {
                (44 + 12 * (n as i32 - 2)).min(176) * 10 / (n as i32 - 1)
            };
            let turn = if n % 2 == 0 { step / 2 } else { 0 };
            let far = [aim - turn, aim + turn].map(|a| {
                let mut p = ShotPreview::default();
                s.preview_shot(ArtificerId(0), 0, agent::angle_from_decideg(a), 100, 1_200, &mut p).unwrap();
                let end = p.path.iter().enumerate().rev().find(|(_, p)| aim == 0 || p.y <= me.y);
                end.map_or(0.0, |(i, a)| match p.path.get(i + 1) {
                    // Where it comes back down through the height it left, between two ticks.
                    Some(b) if aim > 0 => {
                        f64::from(a.x) + f64::from((b.x - a.x) * (me.y - a.y)) / f64::from((b.y - a.y).max(1))
                    }
                    _ => f64::from(a.x),
                } - f64::from(me.x))
            });
            let far = far[0].max(far[1]);
            if n == 1 {
                one = far;
            }
            println!("{recipe} | {n} | {far:.1} | 1/{:.2}", one / far.max(0.01));
        }
    }
}

/// Balls that split into Balls that split, on up to 100 points, against the same chain without its
/// Splits. An On Bounce link releases up to three times for each Ball, with or without a Split.
fn cascade(t: &Arc<Tables>) {
    println!(
        "chain | points | with its Splits: best to rival, then to caster, mean to rival, blasts, most bodies | without: best to rival, then to caster, mean, blasts"
    );
    let up = |rune: &str, n: usize| format!(" {rune}").repeat(n);
    let mut chains: Vec<(String, String)> = vec![];
    for (link, hops) in [("on_impact", 0), ("on_bounce", 3)] {
        for blast in ["", " explosive"] {
            for stages in 2..=5usize {
                let text = |n: usize| {
                    let stage = |k: usize| {
                        let hop = if k + 1 < stages {
                            up("bounce", hops)
                        } else {
                            String::new()
                        };
                        format!("ball{blast}{hop}{}", up("split", n - 1))
                    };
                    (0..stages)
                        .map(stage)
                        .collect::<Vec<_>>()
                        .join(&format!(" {link} "))
                };
                let fits = |n: &usize| {
                    content::starter::recipe(t, 0, &text(*n)).is_ok_and(|r| {
                        r.0.len() <= sim::SPELL_MAX_MODULES && sim::spell_weight(t, &r.0) <= 100
                    })
                };
                let Some(most) = (2..=99).rev().find(fits) else {
                    continue;
                };
                for n in [2, 3, most] {
                    if fits(&n) && (n == most || n < most) {
                        chains.push((format!("{stages} x ball{blast} in {n}, {link}"), text(n)));
                    }
                }
            }
        }
    }
    let ring = |n: usize| up("split_ring", n - 1);
    let link = format!("ball{}{} on_bounce ", up("bounce", 3), up("split", 1));
    chains.push((
        "worst 1: Splits of 2 2 2 2 14, on_bounce, last explodes".into(),
        format!(
            "{}ball explosive{}{}",
            link.repeat(4),
            up("size_up", 2),
            up("split", 13)
        ),
    ));
    chains.push((
        "worst 2: 34 Bounces, explosive, 20 Size, on_bounce, Ring of 20".into(),
        format!(
            "ball{} explosive{} on_bounce{}",
            up("bounce", 34),
            up("size_up", 20),
            ring(20)
        ),
    ));
    let sweep = |text: &str| {
        let start = arena(t, text, 90, 7);
        let shots: Vec<_> = (0..=600)
            .step_by(100)
            .map(|aim| cast(&start, aim, 75))
            .collect();
        let best = *shots.iter().max_by_key(|s| s[1]).unwrap();
        let top = |k: usize| shots.iter().map(|s| s[k]).max().unwrap();
        let mean = shots.iter().map(|s| f64::from(s[1])).sum::<f64>() / shots.len() as f64;
        (best, mean, top(2), top(3))
    };
    std::thread::scope(|scope| {
        for part in chains.chunks(4) {
            let jobs: Vec<_> = part
                .iter()
                .map(|(name, text)| {
                    let sweep = &sweep;
                    scope.spawn(move || {
                        let cost = content::starter::recipe(t, 0, text).map(|r| sim::spell_weight(t, &r.0));
                        let plain = text.replace(" split_ring", "").replace(" split", "");
                        let (with, mean, blasts, bodies) = sweep(text);
                        let (one, one_mean, one_blasts, _) = sweep(&plain);
                        format!(
                            "{name} | {cost:?} | {} {} {mean:.0} {blasts} {bodies} | {} {} {one_mean:.0} {one_blasts}",
                            with[1], with[0], one[1], one[0]
                        )
                    })
                })
                .collect();
            for j in jobs {
                println!("{}", j.join().unwrap());
            }
        }
    });
}

/// What rounding leaves: the damage of all rays together as a part of the unsplit spell, when every
/// one of them hits, and the ray count from which a ray does none.
fn kept(t: &Arc<Tables>) {
    println!(
        "recipe | direct hit + blast of one | kept at 2, 3, 4, 6, 10, 20, 50 rays | none from | worst before that"
    );
    for recipe in [
        "ball S",
        "ball S power_up power_up power_up power_up power_up power_up power_up power_up power_up power_up",
        "ball explosive S",
        "ball explosive S power_up power_up power_up power_up power_up power_up power_up power_up power_up power_up",
        "line S",
        "line S power_up power_up power_up power_up power_up power_up power_up power_up power_up power_up",
        "liquid:Water S",
        "gas element:Fire S",
        "ball S on_impact ball S",
        "ball S on_impact ball explosive S",
        "ball S on_impact ball S on_impact ball explosive S",
    ] {
        let last = |r: &sim::SpellRef| {
            let emits = |m: &sim::ModuleRef| {
                matches!(
                    t.modules[usize::from(m.module)].kind,
                    sim::tables::ModuleKind::Delivery(_)
                )
            };
            r.0.iter().rposition(emits).unwrap()
        };
        let of = |n: usize| {
            let r = content::starter::recipe(t, 0, &rays(recipe, n)).ok()?;
            (sim::spell_weight(t, &r.0) <= 100).then(|| sim::power_values(t, &r.0, last(&r)))?
        };
        let (direct, blast) = of(1).unwrap();
        let one = f64::from(direct) + f64::from(blast);
        // All balls of the last stage hit at once.
        let part = |n: usize| {
            let r = content::starter::recipe(t, 0, &rays(recipe, n)).ok()?;
            if sim::spell_weight(t, &r.0) > 100 {
                return None;
            }
            let (d, b) = sim::power_shares(t, &r.0, last(&r))?;
            Some(100.0 * (f64::from(d.total) + f64::from(b.total)) / one)
        };
        let shown: Vec<_> = [2, 3, 4, 6, 10, 20, 50]
            .map(|n| part(n).map_or("-".into(), |p| format!("{p:.0}%")))
            .to_vec();
        let none = (2..=99)
            .map_while(|n| part(n).map(|p| (n, p)))
            .find(|(_, p)| *p == 0.0);
        let worst = (2..none.map_or(100, |x| x.0))
            .map_while(|n| part(n).map(|p| (n, p)))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        println!(
            "{} | {direct} + {blast} | {} | {} | {}",
            recipe.replace(" power_up", "").to_owned()
                + if recipe.contains("power_up") {
                    " +10 Power"
                } else {
                    ""
                },
            shown.join(" "),
            none.map_or("never".into(), |(n, _)| n.to_string()),
            worst.map_or("-".into(), |(n, p)| format!("{p:.0}% at {n}"))
        );
    }
}

fn main() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let only = std::env::args().nth(1);
    println!("SIM {}", sim::SIM_VERSION);
    for (name, run) in [
        ("damage", damage as fn(&Arc<Tables>)),
        ("reach", reach),
        ("cascade", cascade),
        ("kept", kept),
    ] {
        if only.as_deref().is_none_or(|o| o == name) {
            run(&t);
        }
    }
}
