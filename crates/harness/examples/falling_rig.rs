//! The Gallows Bridges prototype. Cut the upright with a real Brush + Dig.
//! The other seat is staged beneath the rack. Reproduce with Simulations
//! 'falling_rig {part} {parts}' (one runner).
use sim::{Act, MatId, MatchMode, Needs, Sim, SimEvent, Stroke, TickInput, TurnPhase};
use std::sync::Arc;

#[path = "league/film.rs"]
mod film;

fn run(part: usize, path: Option<&str>) -> (u16, u16) {
    let (t, _) = harness::play::content().unwrap();
    let mut level = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(m, _)| *m == "gallows_bridges")
        .unwrap()
        .1;
    let mut book = t.default_spellbook.clone();
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] = content::starter::recipe(&t, 0, "brush:Stone dig range_up range_up").unwrap();
    let mut config = sim::MatchConfig::duel();
    config.hp = 300;
    let live = part == 1;
    if live {
        config.mode = MatchMode::Live;
    }
    if part <= 1 {
        level.meta.spawns[1] = [268, 117];
    }
    assert!(level.validate(&t).ok(), "{:?}", level.validate(&t));
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: sim::TeamId(i),
        spellbook: book.clone(),
        skin: None,
    });
    let (start, blobs) = content::local_start(4, config, &level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &t).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut off = (*t).clone();
    off.materials[4].collapses = false;
    let mut control = Sim::new(Arc::new(off), &init).unwrap();
    assert_eq!(control.rig_counts(), [0; 3]);
    let mut off_events = vec![];
    let mut inputs = vec![];
    let mut out = vec![];
    let mut stats = sim.rig_counts();
    assert_eq!(stats, [5, 0, 0]);
    let mut impact = 0;
    let mut replay: Option<Sim> = None;
    let mut check = Vec::new();
    let mut moving = 0;
    let mut cast = false;
    let mut peak = 0;
    let mut zipped = 0;
    while sim.tick_count() < 1400 {
        let tick = sim.tick_count();
        if !live && sim.turn().turn > 0 && matches!(sim.needs(), Needs::Input(_)) {
            break;
        }
        if matches!(sim.needs(), Needs::Finished(_)) || live && tick >= 480 {
            break;
        }
        let mut input = TickInput::default();
        if part == 3 && tick == 90 {
            // A cut during aim: the accident still settles on a stopped clock.
            for x in [91, 92] {
                sim.paint_cell(x, 79, MatId::AIR);
                control.paint_cell(x, 79, MatId::AIR);
            }
        }
        if tick >= 120 && !cast && (live || sim.turn().phase == TurnPhase::Action) {
            let route = match part {
                3 | 4 => [(87, 79), (97, 79)],
                _ => [(238, 76), (238, 89)],
            };
            input.aim = 4000;
            input.act = Some(Act::CastStroke {
                slot: 0,
                stroke: Stroke::from_slice(&route).unwrap(),
            });
            cast = true;
        }
        if let Needs::Input(seat) = sim.needs() {
            inputs.push((seat, sim.turn().turn, input));
        }
        let advance = |s: &mut Sim, ev: &mut Vec<SimEvent>| {
            ev.clear();
            if live {
                s.tick_multi(&[input, TickInput::default()], ev);
            } else {
                s.tick(input, ev);
            }
        };
        advance(&mut sim, &mut out);
        advance(&mut control, &mut off_events);
        if tick < if part == 3 { 90 } else { 120 } {
            assert_eq!(sim.artificers(), control.artificers());
            assert_eq!(out, off_events);
            assert_eq!(sim.rig_counts(), [5, 0, 0]);
        }
        if let Some(copy) = &mut replay {
            advance(copy, &mut check);
            assert_eq!(sim.state_hash(), copy.state_hash(), "tick {tick}");
            assert_eq!(check, out);
        }
        for e in &out {
            match *e {
                SimEvent::Damage {
                    artificer,
                    amount,
                    kind,
                    cause,
                    ..
                } => {
                    if kind == sim::DamageKind::Impact && cause == sim::DamageCause::Slam {
                        impact += amount;
                    }
                    if tick < 180 {
                        println!("damage {tick} {artificer:?} {amount} {kind:?} {cause:?}");
                    }
                }
                SimEvent::Cast { .. } | SimEvent::InputRejected { .. } => {
                    println!("event {tick} {e:?}")
                }
                _ => {}
            }
        }
        let now = sim.rig_counts();
        if now != stats || tick == 0 {
            let bytes = sim.snapshot();
            println!(
                "piece {part} {tick} {now:?} raw={} zipped={} stands={}",
                bytes.len(),
                content::pixel::encode_deflate(&bytes).len(),
                sim.world_stands()
            );
            stats = now;
        }
        if now[1] > 0 {
            moving += 1;
            let bytes = sim.snapshot();
            let mut joined = Sim::restore(Arc::clone(&t), &bytes).unwrap();
            assert_eq!(joined.state_hash(), sim.state_hash());
            peak = peak.max(bytes.len());
            zipped = zipped.max(content::pixel::encode_deflate(&bytes).len());
            if moving == 6 {
                replay = Some(joined);
            }
        }
        sim.check_cells().unwrap();
        sim.check_actors().unwrap();
    }
    println!(
        "end {part} frames={moving} impact={impact} peak={peak} zipped={zipped} hp={:?} hash={:016x}",
        sim.artificers().iter().map(|a| a.hp).collect::<Vec<_>>(),
        sim.state_hash()
    );
    if !live && part != 3 {
        let bytes = film::save(
            &t,
            &level,
            &init,
            &inputs,
            ["Saw", "Catch"],
            sim.state_hash(),
        )
        .unwrap();
        if let Some(path) = path {
            std::fs::write(path, bytes).unwrap();
        }
    }
    assert!(moving >= 6 && stats[2] >= 1);
    if part <= 1 {
        assert_eq!(impact, 51);
        assert_eq!(sim.artificers()[1].hp, 229);
        assert_eq!(control.artificers()[1].hp, 300);
    }
    if part == 3 {
        assert_eq!(stats[2], 2, "the vat spill also severs a lantern");
    }
    println!(
        "control {part} hp={:?} hash={:016x}",
        control
            .artificers()
            .iter()
            .map(|a| a.hp)
            .collect::<Vec<_>>(),
        control.state_hash()
    );
    (impact, sim.artificers()[1].hp)
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let part = args[1].parse().unwrap();
    run(part, args.get(3).map(String::as_str));
}
#[test]
fn release_lands_and_restores() {
    assert_eq!(run(0, None), run(1, None));
    for i in 2..5 {
        run(i, None);
    }
}
