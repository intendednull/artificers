//! Reproducible first-turn samples on authored arenas. Run with
//! cargo run --locked -p content --example opening_study
//! Add `-- --sweep` for a range of charges and elevations with the default
//! Duel wind setting, or `-- --confirm` for suggested shots on twenty
//! held-out seeds. The optional `--arena <id>` restricts any pass to one
//! level. `--lobby` runs the third shortcut with each selected arena's
//! actual lobby gravity and wind. The old comparisons keep their original
//! duel settings. Output is CSV. No player data or network access.

use std::sync::Arc;

use sim::{Act, ArtificerId, MatchConfig, Needs, Sim, SimEvent, TeamId, TickInput, WindPreset};

const HORIZON: u16 = 180;

fn opening(
    t: &Arc<sim::Tables>,
    level: &content::LevelData,
    book: &sim::Spellbook,
    seed: u64,
    wind: WindPreset,
    gravity: sim::GravityPreset,
) -> Sim {
    let seats = [0, 1].map(|team| content::LocalSeat {
        team: TeamId(team),
        spellbook: book.clone(),
        skin: None,
    });
    let cfg = MatchConfig {
        wind,
        gravity,
        ..MatchConfig::duel()
    };
    let (start, blobs) = content::local_start(seed, cfg, level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, t).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut events = Vec::new();
    for _ in 0..600 {
        if matches!(sim.needs(), Needs::Input(_)) {
            return sim;
        }
        events.clear();
        sim.tick(TickInput::default(), &mut events);
    }
    panic!("Did not reach the opening action");
}

#[derive(Default)]
struct Sample {
    casts: u16,
    blasts: u32,
    self_hp: u32,
    opponent_hp: u32,
    first_hit: u16,
}

fn run(mut sim: Sim, me: ArtificerId, slot: Option<u8>, aim: u16, power: u8) -> (Sim, Sample) {
    let mut sample = Sample::default();
    let mut events = Vec::new();
    for tick in 1..=HORIZON {
        events.clear();
        sim.tick(
            TickInput {
                aim,
                act: if tick == 1 {
                    slot.map(|slot| Act::Cast { slot, power })
                } else {
                    None
                },
                ..TickInput::default()
            },
            &mut events,
        );
        for event in &events {
            match *event {
                SimEvent::Cast {
                    artificer,
                    slot: fired,
                    ..
                } if artificer == me && Some(fired) == slot => sample.casts += 1,
                SimEvent::Explosion { .. } => sample.blasts += 1,
                SimEvent::Damage {
                    artificer, amount, ..
                } if artificer == me => sample.self_hp += u32::from(amount),
                SimEvent::Damage { amount, .. } if amount > 0 => {
                    sample.opponent_hp += u32::from(amount);
                    if sample.first_hit == 0 {
                        sample.first_hit = tick;
                    }
                }
                SimEvent::InputRejected { reason, .. } => {
                    panic!("Unexpected rejection: {reason:?}")
                }
                _ => {}
            }
        }
    }
    assert_eq!(sample.casts, u16::from(slot.is_some()));
    (sim, sample)
}

// Fixed before the second set of seeds. Include the per-book alternative
// so a well-placed wall or crater is not mistaken for an intended direct hit.
fn confirm_shot(name: &str, slot: u8, angle: i32, power: u8) -> bool {
    matches!(
        (name, slot, angle, power),
        ("Ignis", 1, 5, 80)
            | ("Ignis", 3, 35 | 45, 100)
            | ("Volta", 3, 25, 55)
            | ("Volta", 3, 10, 80)
            | ("Volta", 4, 15, 55)
            | ("Vial", 2, 10, 100)
            | ("Vial", 3, 35 | 45, 100)
            | ("Geoclast", 3, 45, 100)
            | ("Geoclast", 4, 40 | 45, 100)
    )
}

fn main() {
    let option = |flag: &str| std::env::args().any(|v| v == flag);
    let lobby = option("--lobby");
    let confirm = option("--confirm") && !lobby;
    let (angles, powers, wind): (&[i32], &[u8], _) = if lobby {
        (
            &[0, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60, 70],
            &[55, 70, 80, 90, 95, 100],
            MatchConfig::duel().wind,
        )
    } else if confirm {
        (
            &[5, 10, 15, 25, 35, 40, 45],
            &[55, 80, 100],
            MatchConfig::duel().wind,
        )
    } else if option("--sweep") {
        (
            &[0, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 55, 60, 70],
            &[55, 80, 100],
            MatchConfig::duel().wind,
        )
    } else {
        (&[0, 15, 35], &[100], WindPreset::Calm)
    };
    let files = content::builtin::files();
    let set = content::load(&files).unwrap();
    let t = Arc::new(content::compile(&set).unwrap());
    // Apply current Attack hints to the workshop roster. Zephyr teaches
    // Gas, Mist and Bolt instead of a third-key attack. Preserve the historical
    // comparisons for the earlier non-lobby studies.
    let books = if lobby {
        content::starter::books(&t)
            .unwrap()
            .into_iter()
            .map(|(book, _)| book)
            .filter(|book| book.name != "Zephyr")
            .collect()
    } else {
        content::spellbooks(&set, &t).unwrap()
    };
    let mut maps = content::builtin::levels().unwrap();
    if let Some(pos) = std::env::args().position(|arg| arg == "--arena") {
        let id = std::env::args()
            .nth(pos + 1)
            .expect("expected an id after --arena");
        maps.retain(|(name, _)| *name == id);
        assert!(!maps.is_empty(), "unknown arena: {id}");
    }
    eprintln!(
        "SIM {}. {} maps, {} books. {}, {powers:?} percent, {} ticks.",
        sim::SIM_VERSION,
        maps.len(),
        books.len(),
        if lobby {
            String::from("selected map gravity and wind")
        } else {
            format!("duel gravity and {wind:?} wind")
        },
        HORIZON
    );
    println!(
        "arena,book,seed,from_x,to_x,slot,angle,power,foe_damage,self_damage,first_hit,blasts,changed,added,removed"
    );
    for (id, level) in &maps {
        let (gravity, wind) = if lobby {
            (
                level.meta.gravity().expect("authored gravity"),
                level.meta.wind(),
            )
        } else {
            (MatchConfig::duel().gravity, wind)
        };
        let seeds = if lobby {
            400..402
        } else if confirm {
            100..120
        } else {
            42..44
        };
        for seed in seeds {
            for book in &books {
                let sim = opening(&t, level, book, seed, wind, gravity);
                let me = sim.turn().active_artificer.unwrap();
                let players = sim.artificers();
                let from = players.iter().find(|p| p.id == me).unwrap();
                let to = players.iter().find(|p| p.id != me).unwrap();
                let (control, baseline) = run(sim.clone(), me, None, 0, 0);
                assert_eq!(
                    baseline.opponent_hp, 0,
                    "{id} opponent took spontaneous damage"
                );
                assert_eq!(baseline.self_hp, 0, "{id} caster took spontaneous damage");
                for slot in if lobby { 2..3u8 } else { 0..4u8 } {
                    assert_eq!(from.cooldowns[usize::from(slot)], 0);
                    for &degrees in angles {
                        let rise = degrees * 65536 / 360;
                        let aim = if from.pos.x < to.pos.x {
                            rise
                        } else {
                            32768 - rise
                        };
                        for &power in powers {
                            if confirm && !confirm_shot(&book.name, slot + 1, degrees, power) {
                                continue;
                            }
                            let (cast, s) = run(sim.clone(), me, Some(slot), aim as u16, power);
                            let (mut diff, mut added, mut removed) = (0, 0, 0);
                            for (a, b) in control.cells().iter().zip(cast.cells()) {
                                if a.mat != b.mat {
                                    diff += 1;
                                    added += u32::from(a.mat == sim::MatId::AIR);
                                    removed += u32::from(b.mat == sim::MatId::AIR);
                                }
                            }
                            println!(
                                "{id},{},{seed},{},{},{},{degrees},{power},{},{},{},{},{diff},{added},{removed}",
                                book.name,
                                from.pos.x,
                                to.pos.x,
                                slot + 1,
                                s.opponent_hp,
                                s.self_hp,
                                s.first_hit,
                                s.blasts
                            );
                        }
                    }
                }
            }
        }
    }
}
