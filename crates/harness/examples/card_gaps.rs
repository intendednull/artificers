//! What a card promises and what the spell takes: every emitter with every element, cast at a rival on flat
//! stone, dry and wet. `card_gaps [DISTANCE...]` prints the health lost in the first second after the hit and
//! until the clouds are gone, best of a few aims, beside "Hit" and "Blast" of the card.
use sim::{Act, Level, MatchInit, Needs, Sim, TickInput, WindPreset};

const FLOOR: u16 = 200;

fn main() {
    let distances: Vec<u16> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let distances = if distances.is_empty() {
        vec![50, 90]
    } else {
        distances
    };
    let (t, _) = harness::play::content().unwrap();
    let element = t.modules.iter().find(|m| m.id == "element").unwrap();
    let names: Vec<String> = (element.materials.iter())
        .map(|m| t.mat(*m).unwrap().name.clone())
        .collect();
    let stone = t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8;
    println!(
        "spell | card hit | card blast | taken in 1 s | taken in all | taken by the caster | wet rival in 1 s | the hits of that second"
    );
    for emitter in ["ball", "line", "gas", "liquid:Water", "brush:Stone"] {
        for name in std::iter::once("").chain(names.iter().map(String::as_str)) {
            let mut spec = emitter.to_owned();
            if !name.is_empty() {
                spec += &format!(" element:{name}");
            }
            let recipe = content::starter::recipe(&t, 0, &spec).unwrap();
            let card = sim::cast_stats(&t, &recipe.0);
            let mut best = [0u16; 4];
            let mut hits = std::collections::BTreeMap::<String, u32>::new();
            for &far in &distances {
                for (aim, power) in [
                    (0, 60),
                    (64_800, 60),
                    (63_500, 45),
                    (62_000, 40),
                    (600, 100),
                    (1_800, 80),
                ] {
                    for wet in [false, true] {
                        let mut init = MatchInit::duel(3, &t);
                        init.config.wind = WindPreset::Calm;
                        init.level = Level::flat(512, 288);
                        for (i, c) in init.level.cells.iter_mut().enumerate() {
                            let y = i / 512;
                            *c = if (usize::from(FLOOR)..287).contains(&y) {
                                sim::MatId(stone)
                            } else {
                                *c
                            };
                        }
                        if wet {
                            let water =
                                t.materials.iter().position(|m| m.name == "Water").unwrap() as u8;
                            let at = usize::from(200 + far);
                            for y in usize::from(FLOOR) - 3..usize::from(FLOOR) {
                                for x in at - 5..at + 5 {
                                    init.level.cells[y * 512 + x] = sim::MatId(water);
                                }
                            }
                        }
                        init.level.spawns = vec![(200, FLOOR), (200 + far, FLOOR)];
                        for seat in &mut init.seats {
                            seat.spellbook.spells[0] = recipe.clone();
                        }
                        let Ok(mut sim) = Sim::new(t.clone(), &init) else {
                            continue;
                        };
                        for _ in 0..600 {
                            if matches!(sim.needs(), Needs::Input(_)) {
                                break;
                            }
                            sim.tick(TickInput::default(), &mut vec![]);
                        }
                        let me = sim.turn().active_artificer.unwrap();
                        let all = sim.artificers();
                        let mine = all.iter().find(|a| a.id == me).unwrap();
                        let foe = all.iter().find(|a| a.id != me).unwrap();
                        let right = foe.pos.x > mine.pos.x;
                        let turn = if right {
                            aim as u16
                        } else {
                            (32_768i32 - aim).rem_euclid(65_536) as u16
                        };
                        let full = foe.hp;
                        let foe = foe.id;
                        let health = |s: &Sim, id| {
                            s.artificers()
                                .iter()
                                .find(|a| a.id == id)
                                .map_or(0, |a| a.hp)
                        };
                        let act = Act::Cast { slot: 0, power };
                        sim.tick(
                            TickInput {
                                aim: turn,
                                act: Some(act),
                                ..Default::default()
                            },
                            &mut vec![],
                        );
                        let (mut hit_at, mut second, mut last) = (None, 0, full);
                        let mut seen = std::collections::BTreeMap::<String, u32>::new();
                        for k in 0..900u32 {
                            let mut out = vec![];
                            sim.tick(TickInput::default(), &mut out);
                            for e in &out {
                                if let sim::SimEvent::Damage {
                                    artificer,
                                    amount,
                                    cause,
                                    ..
                                } = e
                                    && *artificer == foe
                                    && hit_at.is_none_or(|h| k <= h + 60)
                                {
                                    let what = match cause {
                                        sim::DamageCause::Contact { mat } => {
                                            t.mat(*mat).unwrap().name.clone()
                                        }
                                        other => format!("{other:?}"),
                                    };
                                    *seen.entry(format!("{what} {amount}")).or_default() += 1;
                                }
                            }

                            last = health(&sim, foe);
                            if last < full && hit_at.is_none() {
                                hit_at = Some(k);
                            }
                            if hit_at.is_some_and(|h| k <= h + 60) {
                                second = full - last;
                            }
                        }
                        if wet {
                            best[3] = best[3].max(second);
                        } else {
                            if second > best[0] {
                                hits = seen;
                            }
                            best[0] = best[0].max(second);
                            best[1] = best[1].max(full - last);
                            best[2] = best[2].max(120 - health(&sim, me).min(120));
                        }
                    }
                }
            }
            let (hit, blast) = card.map_or((0, 0), |c| (c.direct_total, c.blast_total));
            let flag = if best[0] > hit + blast + 8 {
                "  <-- more than the card says"
            } else {
                ""
            };
            let hits: Vec<_> = hits
                .iter()
                .map(|(what, n)| format!("{n}x {what}"))
                .collect();
            println!(
                "{spec} | {hit} | {blast} | {} | {} | {} | {}{flag} | {}",
                best[0],
                best[1],
                best[2],
                best[3],
                hits.join(", ")
            );
        }
    }
}
