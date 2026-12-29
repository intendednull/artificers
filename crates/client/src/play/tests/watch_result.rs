//! A real room has sent the end to the watcher, but the view is behind.
use super::*;

fn viewer(complete: bool) -> (ClientRooms, ClientSim) {
    let code = RoomCode("FALL22".into());
    let (mut room, mut host, mut guest) = duel_room(&code.0);
    host.session.want_watch_ticket().unwrap();
    room.pump(wall_ms());
    host.session.pump(wall_ms());
    let ticket = host
        .session
        .drain_events()
        .into_iter()
        .find_map(|e| {
            if let SessionEvent::WatchTicket(t) = e {
                Some(t)
            } else {
                None
            }
        })
        .expect("the room offers watching");
    let key = proto::WatchKey([7; 16]);
    assert_eq!(room.set_watch_key(&ticket, key.clone()), 200);
    let mut eye = connect_relay_peer(&mut room, &code.0, "Mara");
    eye.session.watch();
    pump_relay(&mut room, &mut [&mut host, &mut guest, &mut eye], 5);
    let nonce = eye.session.watch_challenge().unwrap();
    let member = proto::MemberId(1);
    eye.session.answer_watch(
        &code,
        nonce,
        member,
        "Mara".into(),
        key.sign(&code, nonce, member, "Mara").unwrap(),
    );
    pump_relay(&mut room, &mut [&mut host, &mut guest, &mut eye], 16);
    assert!(eye.session.watching());
    assert!(eye.session.lockstep().is_some());
    eye.begin_match();
    if complete {
        let active = host.sim().unwrap().turn().active_seat.unwrap();
        let player = if active == SeatId(0) {
            &mut host
        } else {
            &mut guest
        };
        player.session.concede(active).unwrap();
        pump_relay(&mut room, &mut [&mut host, &mut guest, &mut eye], 8);
        assert!(
            eye.session
                .lockstep()
                .unwrap()
                .log()
                .iter()
                .any(|e| matches!(e, proto::LogEntry::Ctl(proto::Ctl::Concede(_))))
        );
    }
    assert!(!eye.finished());
    // Lose the connection with the terminal entry already in the local log,
    // or with a turn that really does still need input.
    eye.session.leave();
    eye.events.clear();
    eye.events.push(SessionEvent::Failed(Failure::Refused(
        ErrorCode::CannotWatch,
    )));
    let mut rooms = ClientRooms::new(Mode::Real, level_table()[0].0);
    rooms.lobby = eye.lobby_for_model(None);
    rooms.install_net(eye);
    rooms.local = true;
    rooms.online = Some(OnlineRoom {
        kind: OnlineKind::Relay,
        phase: OnlinePhase::InRoom,
        shown: None,
        waiting_since: None,
        last_change: 0,
        tokens: Vec::new(),
        over: false,
    });
    let mut sim = ClientSim::new(Mode::Real);
    sim.real = true;
    (rooms, sim)
}

#[test]
fn a_watcher_keeps_result_if_the_closing_turn_is_buffered() {
    let (mut rooms, mut sim) = viewer(true);
    let mut results = 0;
    for _ in 0..200 {
        let mut actions = rooms.tick();
        actions.extend(sim.tick(16));
        for a in actions {
            match a {
                UiAction::MatchOver(facts) => {
                    assert!(facts.outcome.is_some() && facts.has_replay);
                    results += 1;
                }
                UiAction::JoinFailed(code) => panic!("the last turn was already here: {code:?}"),
                _ => {}
            }
        }
    }
    assert_eq!(results, 1);
}

#[test]
fn a_watcher_without_the_last_input_cannot_invent_a_result() {
    let (mut rooms, mut sim) = viewer(false);
    for _ in 0..200 {
        let mut actions = rooms.tick();
        actions.extend(sim.tick(16));
        for a in actions {
            match a {
                UiAction::MatchOver(_) => panic!("no outcome is known"),
                UiAction::JoinFailed(ErrorCode::CannotWatch) => return,
                _ => {}
            }
        }
    }
    panic!("a disconnected watcher is still waiting");
}

#[test]
fn a_late_watch_refusal_does_not_follow_a_viewer_back_to_the_lab() {
    NET.with(|n| *n.borrow_mut() = None);
    assert!(watch_refused(&RoomCode("FALL22".into()), [0; 16]));
}
