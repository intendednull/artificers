//! What a Split does to a spell: damage to a rival and to the caster, reach, and what a cascade of
//! Splits adds up to. No clock is read, so a busy machine changes nothing.
//!
//! ```sh
//! cargo run --release -p harness --example split_shares            # or: -- damage|reach|cascade
//! ```
//! Damage is the mean over a sweep of aims at a rival with plenty of health on a level floor, and
//! `best` the best of them. `hurt` is how many of those casts cost the caster health.
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, Needs, Sim, SimEvent, Tables, TickInput, TurnPhase,
    WindPreset,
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
        ("ball explosive S", 90),
        ("line S", 60),
        ("liquid:Lava S", 60),
        ("gas element:Fire S", 60),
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
                let p = s.preview_shot(ArtificerId(0), 0, agent::angle_from_decideg(a), 100, 1_200).unwrap();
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

/// Balls that split into Balls that split, on up to 100 points.
fn cascade(t: &Arc<Tables>) {
    println!(
        "spell | stages | rays each | points | balls in the last stage | most bodies | blasts | best to rival | to caster then | mean to rival"
    );
    for blast in ["", " explosive"] {
        for stages in 1..=5usize {
            let text = |n: usize| {
                vec![format!("ball{blast}{}", " split".repeat(n - 1)); stages].join(" on_impact ")
            };
            let cost = |n: usize| {
                let r = content::starter::recipe(t, 0, &text(n)).ok()?;
                (r.0.len() <= sim::SPELL_MAX_MODULES).then(|| sim::spell_weight(t, &r.0))
            };
            let most = (1..=99)
                .rev()
                .find(|n| cost(*n).is_some_and(|c| c <= 100))
                .unwrap();
            for n in [1, 3, most] {
                if cost(n).is_none_or(|c| c > 100) {
                    continue;
                }
                let start = arena(t, &text(n), 90, 7);
                let shots: Vec<_> = (0..=600)
                    .step_by(50)
                    .map(|aim| cast(&start, aim, 75))
                    .collect();
                let best = shots.iter().max_by_key(|s| s[1]).unwrap();
                println!(
                    "ball{blast} | {stages} | {n} | {} | {} | {} | {} | {} | {} | {:.1}",
                    cost(n).unwrap(),
                    n.pow(stages as u32),
                    shots.iter().map(|s| s[3]).max().unwrap(),
                    shots.iter().map(|s| s[2]).max().unwrap(),
                    best[1],
                    best[0],
                    shots.iter().map(|s| f64::from(s[1])).sum::<f64>() / shots.len() as f64
                );
            }
        }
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
    ] {
        if only.as_deref().is_none_or(|o| o == name) {
            run(&t);
        }
    }
}
