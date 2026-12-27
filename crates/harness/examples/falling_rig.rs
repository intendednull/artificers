//! Real casts on unedited Gallows Bridges. The optional second argument
//! saves just that demonstration for playback in the normal replay viewer.
#[path = "league/film.rs"]
mod film;

use sim::{Act, CellFlags, Needs, Sim, SimEvent, Stroke, TickInput, TurnPhase, buttons};

fn scene(kind: &str, path: Option<&str>) {
    let (tables, _) = harness::play::content().unwrap();
    let map = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(id, _)| *id == "gallows_bridges")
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
    book.spells[0] = content::starter::recipe(&tables, 0, spell).unwrap();
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: sim::TeamId(i),
        spellbook: book.clone(),
        skin: None,
    });
    let (start, blobs) = content::local_start(4, sim::MatchConfig::duel(), &map, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &tables).unwrap();
    let mut s = Sim::new(tables.clone(), &init).unwrap();
    let mut log = vec![];
    let mut events = vec![];
    let mut burning = false;
    let mut was = s.piece_counts();
    let mut jumped = false;
    let mut rode = false;
    let mut shed = false;
    while s.tick_count() < 1100 {
        let tick = s.tick_count();
        if matches!(s.needs(), Needs::Finished(_))
            || (s.turn().turn > 0 && matches!(s.needs(), Needs::Input(_)))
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
        if tick == 160 {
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
                _ => panic!("choose cut, burn or ride"),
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
        if kind == "burn" {
            burning |=
                (76..118).any(|y| s.cells()[y * 512 + 238].flags.contains(CellFlags::BURNING));
        }
        if s.piece_counts() != was
            || events
                .iter()
                .any(|e| matches!(e, SimEvent::InputRejected { .. }))
            || kind == "ride" && tick <= 260 && tick % 15 == 0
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
