//! Real casts on shipped maps. The optional second argument
//! saves just that demonstration for playback in the normal replay viewer.
#[path = "league/film.rs"]
mod film;

use sim::{Act, CellFlags, Needs, Sim, SimEvent, Stroke, TickInput, TurnPhase, buttons};

fn scene(kind: &str, path: Option<&str>) {
    let (tables, _) = harness::play::content().unwrap();
    let arena = match kind {
        "bell" => "belltower_foundry",
        "baths" => "acid_catacombs",
        "fruit" => "sunken_orchard",
        _ => "gallows_bridges",
    };
    let map = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(id, _)| *id == arena)
        .unwrap()
        .1;
    let mut book = tables.default_spellbook.clone();
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    let spell = if kind == "burn" {
        "ball straight element:Fire"
    } else {
        "brush:Stone dig range_up range_up"
    };
    if matches!(kind, "bell" | "baths" | "fruit") {
        let recipe = format!("brush:Stone dig{}", " range_up".repeat(12));
        for i in 0..2 {
            book.spells[i] = content::starter::recipe(&tables, i, &recipe).unwrap();
        }
    } else {
        book.spells[0] = content::starter::recipe(&tables, 0, spell).unwrap();
    }
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: sim::TeamId(i),
        spellbook: book.clone(),
        skin: None,
    });
    let mut cfg = sim::MatchConfig::duel();
    if kind == "baths" {
        cfg.hp = 1000; // the most a replay file takes
    }
    let (start, blobs) = content::local_start(4, cfg, &map, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &tables).unwrap();
    let mut s = Sim::new(tables.clone(), &init).unwrap();
    let mut log = vec![];
    let mut events = vec![];
    let mut burning = false;
    let mut was = s.piece_counts();
    let mut jumped = false;
    let mut rode = false;
    let mut shed = false;
    let mut cast_at = 160;
    let turns = if kind == "baths" { 3 } else { 1 };
    while s.tick_count() < 3000 {
        let tick = s.tick_count();
        if matches!(s.needs(), Needs::Finished(_))
            || (s.turn().turn >= turns && matches!(s.needs(), Needs::Input(_)))
        {
            break;
        }
        let me = s.artificers()[0];
        let mut frame = TickInput::default();
        if kind == "ride" && s.turn().phase == TurnPhase::Action && me.pos.x < 200 {
            frame.buttons = buttons::RIGHT;
            if tick == 62 {
                frame.buttons |= buttons::HOVER;
            }
        }
        if tick >= cast_at && s.turn().phase == TurnPhase::Action {
            cast_at = tick + 340;
            frame.aim = 2400;
            frame.act = Some(match kind {
                "cut" => Act::CastStroke {
                    slot: 0,
                    stroke: Stroke::from_slice(&[(238, 76), (238, 89)]).unwrap(),
                },
                "burn" => Act::Cast { slot: 0, power: 90 },
                "ride" => Act::CastStroke {
                    slot: 0,
                    stroke: Stroke::from_slice(&[(177, 138), (177, 110), (230, 110), (230, 128)])
                        .unwrap(),
                },
                "bell" => Act::CastStroke {
                    slot: 0,
                    stroke: Stroke::from_slice(&[(374, 128), (394, 128)]).unwrap(),
                },
                "fruit" => Act::CastStroke {
                    slot: 0,
                    stroke: Stroke::from_slice(&[(32, 236), (44, 236)]).unwrap(),
                },
                "baths" => {
                    let turn = s.turn().turn;
                    let path = match turn {
                        0 => [(60, 24), (207, 24)],
                        1 => [(452, 24), (305, 24)],
                        _ => [(225, 21), (285, 21)],
                    };
                    Act::CastStroke {
                        slot: u8::from(turn == 2),
                        stroke: Stroke::from_slice(&path).unwrap(),
                    }
                }
                _ => panic!("choose cut, burn, ride, bell, baths or fruit"),
            });
        }
        if kind == "ride"
            && tick > 160
            && me.grounded
            && me.pos.y > 138
            && s.falling_pieces().next().is_some()
        {
            rode = true;
            if me.pos.y > 156 && !jumped {
                frame.buttons = buttons::HOVER;
                jumped = true;
            }
        }
        // Jump for the island before the span hits bottom.
        if jumped && tick < 227 {
            frame.buttons = buttons::HOVER | buttons::RIGHT;
        }
        if let Needs::Input(seat) = s.needs() {
            log.push((seat, s.turn().turn, frame));
        }
        events.clear();
        s.tick(frame, &mut events);
        for e in &events {
            if let SimEvent::SupportLost { at, bell, .. } = e {
                println!("cue {tick} {} {}", at.x, u8::from(*bell));
            }
        }
        if kind == "burn" {
            burning |=
                (76..118).any(|y| s.cells()[y * 512 + 238].flags.contains(CellFlags::BURNING));
        }
        if s.piece_counts() != was
            || events
                .iter()
                .any(|e| matches!(e, SimEvent::InputRejected { .. }))
            || kind == "ride" && tick <= 260 && tick.is_multiple_of(15)
        {
            was = s.piece_counts();
            println!(
                "{kind} {tick} {:?} x={} y={} grounded={} {events:?}",
                was, me.pos.x, me.pos.y, me.grounded
            );
        }
        shed |= s.piece_counts()[2] > 0;
        s.check_cells().unwrap();
        s.check_actors().unwrap();
    }
    let bytes = film::save(&tables, &map, &init, &log, &["Pip", "Lark"], s.state_hash()).unwrap();
    if let Some(path) = path {
        std::fs::write(path, bytes).unwrap();
    }
    println!("{kind}: burning={burning} dropped={shed} rode={rode} jumped={jumped}");
    assert!(shed);
    if kind == "baths" {
        assert_eq!(s.piece_counts(), [0, 0, 5]);
    }
    if kind == "burn" {
        assert!(burning);
    }
    if kind == "ride" {
        assert!(rode && jumped);
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    scene(&args[1], args.get(2).map(String::as_str));
}
#[test]
fn cut() {
    scene("cut", None);
}
#[test]
fn burn() {
    scene("burn", None);
}
#[test]
fn ride() {
    scene("ride", None);
}

#[test]
fn bell() {
    scene("bell", None);
}
#[test]
fn baths() {
    scene("baths", None);
}
#[test]
fn fruit() {
    scene("fruit", None);
}
