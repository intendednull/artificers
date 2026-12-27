//! A single human choice, from input through the room to both simulations.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    Normal,
    Retransmit,
    Upstream(u64),
    Cut,
    Unanswered,
    Reload,
    ReloadBeforeDelivery,
}

#[derive(Debug)]
struct ResultOfPick {
    ticks: u32,
    fallback: bool,
    logged: usize,
}

fn choose(path: Path, rtt: u64, frame_ms: u32, rejoin: bool, seed: u64) -> ResultOfPick {
    let NetemRoom {
        link,
        mut room,
        mut peers,
        pipes,
        dials,
        base,
        mut t,
    } = netem_room(2, rtt, 0, 5, Recovery::Tcp, None, seed, Some(1));
    let seat = peers[1].local_human_seat().unwrap();
    let me = peers[1]
        .sim()
        .unwrap()
        .artificers()
        .into_iter()
        .find(|w| w.seat == Some(seat))
        .unwrap()
        .id;
    let mut guest = pipes[1].clone();
    let cut = |room: &mut RoomHost<NetemEnd>, guest: &mut Rc<RefCell<NetemPipe>>, nonce| {
        guest.borrow_mut().cut = Some([false; 2]);
        let (client, server, new) = NetemEnd::pair(link.clone(), seed + nonce);
        room.accept(server).unwrap();
        dials[1]
            .borrow_mut()
            .push_back(AnyTransport(Box::new(client)));
        *guest = new;
    };
    let mut humans = [HumanFrame::default(), HumanFrame::default()];
    humans[1].aim = 49_152;
    let mut offline = false;
    let mut sent = None;
    let mut next = t;
    let mut cast_at = t;
    let end = t + 30000;
    loop {
        assert!(t < end, "{path:?} rtt={rtt} seed={seed} sent={sent:?}");
        t += 1;
        link.clock.set(t);
        room.pump(base + t);
        if t < next {
            continue;
        }
        next = t + u64::from(frame_ms);
        let down = peers[1].sim().unwrap().live_life(me).unwrap().down;
        if sent.is_none() && down == 0 && t >= cast_at {
            peers[1].m.as_mut().unwrap().pending = Some(Act::Cast { slot: 6, power: 20 });
            cast_at = t + 100;
        }
        if rejoin && !offline && down > 0 {
            offline = true;
            cut(&mut room, &mut guest, 100);
        }
        let first = sent.is_none()
            && peers[1].local_pick().is_some()
            && (!rejoin || peers[1].reconnects > 0);
        if first {
            let sim = peers[1].sim().unwrap();
            let mut spots = Vec::new();
            sim.respawn_spots(me, &mut spots);
            assert!(!spots.is_empty());
            for spot in &spots {
                assert_eq!(sim.respawn_snap(me, spot.x, spot.y), Some((spot.x, spot.y)));
            }
            let fallback = sim.respawn_fallback(me);
            let spot = spots.iter().find(|s| (s.x, s.y) != fallback).unwrap();
            sent = Some((sim.tick_count(), (spot.x, spot.y)));
            match path {
                Path::Upstream(ms) => guest.borrow_mut().upstream_until = t + ms,
                Path::Retransmit => {
                    link.loss_ppm.set(30_000);
                    guest.borrow_mut().drop_next_input = true;
                }
                Path::Unanswered => guest.borrow_mut().omit_input = true,
                _ => {}
            }
            peers[1].queue_respawn(spot.x, spot.y);
        }
        for (p, h) in peers.iter_mut().zip(&mut humans) {
            p.step(frame_ms, h);
            p.records.clear();
        }
        if first && path == Path::Cut {
            // After the browser's send succeeded, before the room has polled.
            assert!(!guest.borrow().tcp[0].segs.is_empty());
            cut(&mut room, &mut guest, 200);
        }
        if first && matches!(path, Path::Reload | Path::ReloadBeforeDelivery) {
            let token = peers[1].session.token().unwrap().clone();
            assert_eq!(peers[1].bridge_respawn()["pick"]["attempts"], 1);
            // The page closes before seeing any answer. In one case the
            // room has logged the choice, in the other the socket lost it.
            if path == Path::Reload {
                let started = t;
                while !logged_inputs(&pipes[0], seat)
                    .iter()
                    .any(|(_, i)| matches!(i.act, Some(Act::Respawn { .. })))
                {
                    assert!(t < started + 1000);
                    t += 1;
                    link.clock.set(t);
                    room.pump(base + t);
                }
            }
            assert!(peers[1].local_pick().is_some());
            cut(&mut room, &mut guest, 300);
            let dial = dials[1].clone();
            let mut page = Net::new_with_token(
                Link::Remote,
                "NETEM1",
                "Ada",
                TransportKind::Relay,
                Some(token),
                Box::new(move || dial.borrow_mut().pop_front().unwrap()),
            );
            while page.session.lockstep().is_none() {
                assert!(t < end);
                t += 1;
                link.clock.set(t);
                room.pump(base + t);
                page.pump();
            }
            page.begin_match();
            assert_eq!(page.local_human_seat(), Some(seat));
            assert!(page.replaying_history);
            while page.catching_up() {
                assert!(t < end);
                t += 17;
                link.clock.set(t);
                room.pump(base + t);
                page.step(17, &mut humans[1]);
                assert!(page.records.is_empty());
            }
            assert!(page.bridge_respawn()["pick"].is_null());
            assert!(page.refused_pick().is_none());
            if path == Path::ReloadBeforeDelivery {
                // The new page has only a seat token. The window is still
                // open and a fresh click must work without a stale retry.
                assert!(page.local_pick().is_some());
                let (_, (x, y)) = sent.unwrap();
                page.queue_respawn(x, y);
            } else {
                assert!(page.local_pick().is_none());
            }
            peers[1] = page;
        }
        let Some((tick, cell)) = sent else { continue };
        let position =
            |p: &Net| p.session.lockstep().unwrap().sim().last_placement[usize::from(me.0)];
        if let (Some((at, fallback)), Some(own)) = (position(&peers[0]), position(&peers[1])) {
            assert_eq!((at, fallback), own);
            let logged = logged_inputs(&pipes[0], seat)
                .iter()
                .filter(|(_, i)| matches!(i.act, Some(Act::Respawn { .. })))
                .count();
            EMULATED_CLOCK.set(None);
            return ResultOfPick {
                ticks: at - tick,
                fallback,
                logged,
            };
        }
        let sim = peers[0].sim().unwrap();
        if sim.live_pick_open(me) {
            assert_eq!(sim.respawn_snap(me, cell.0, cell.1), Some(cell));
        }
    }
}

#[test]
fn reload_while_a_choice_is_still_on_its_way() {
    for path in [Path::Reload, Path::ReloadBeforeDelivery] {
        let result = choose(path, 190, 17, false, 41);
        assert!(!result.fallback, "{path:?}: {result:?}");
        assert_eq!(result.logged, 1);
    }
}

#[test]
fn a_pick_survives_a_cut_or_a_missing_answer() {
    for path in [Path::Cut, Path::Unanswered] {
        let result = choose(path, 190, 17, true, 41);
        assert!(
            !result.fallback && result.logged > 0 && result.ticks < 150,
            "{path:?}: {result:?}"
        );
    }
}

#[test]
#[ignore = "timing matrix for both revisions"]
fn measure_pick_delivery() {
    for path in [
        Path::Normal,
        Path::Retransmit,
        Path::Upstream(450),
        Path::Upstream(1000),
        Path::Cut,
        Path::Unanswered,
    ] {
        let mut ticks = vec![];
        let (mut missing, mut fallback, mut multiple) = (0, 0, 0);
        for rtt in [40, 190, 320] {
            for frame in [17, 67, 133, 200] {
                for rejoin in [false, true] {
                    for seed in [41, 123] {
                        let p = choose(path, rtt, frame, rejoin, seed);
                        fallback += usize::from(p.fallback);
                        missing += usize::from(p.logged == 0);
                        multiple += usize::from(p.logged > 1);
                        if !p.fallback {
                            ticks.push(p.ticks);
                        }
                    }
                }
            }
        }
        ticks.sort_unstable();
        let late = ticks.iter().filter(|&&t| t >= 60).count();
        eprintln!(
            "{path:?} placed={} fallback={fallback} no_log={missing} multiple={multiple} late={late} ticks={ticks:?}",
            ticks.len()
        );
    }
}

#[test]
fn two_players_see_one_open_spot_and_the_second_gets_a_refusal() {
    let NetemRoom {
        link,
        mut room,
        mut peers,
        pipes,
        base,
        mut t,
        ..
    } = netem_room(2, 320, 0, 0, Recovery::Tcp, None, 41, Some(1));
    let mut down = HumanFrame {
        aim: 49_152,
        ..Default::default()
    };
    let mut spot = None;
    let mut saw_refusal = false;
    let mut placements = 0;
    for frame in 0..1200 {
        t += 17;
        link.clock.set(t);
        room.pump(base + t);
        if spot.is_none() {
            for p in &mut peers {
                if p.local_pick().is_none() && frame % 6 == 0 && p.human_turn() {
                    p.m.as_mut().unwrap().pending = Some(Act::Cast { slot: 6, power: 20 });
                }
            }
            if peers.iter().all(|p| p.local_pick().is_some()) {
                let mut candidates = Vec::new();
                let id = peers[0].local_pick().unwrap();
                peers[0].sim().unwrap().respawn_spots(id, &mut candidates);
                let s = &candidates[0];
                peers[0].queue_respawn(s.x, s.y);
                spot = Some((frame, s.x, s.y));
            }
        }
        if let Some((first, x, y)) = spot {
            if frame == first + 7 {
                // The first player's choice has not reached the second page.
                let id = peers[1].local_pick().unwrap();
                let sim = peers[1].sim().unwrap();
                assert_eq!(sim.respawn_snap(id, x, y), Some((x, y)));
                peers[1].queue_respawn(x, y);
            }
            if let Some(cell) = peers[1].refused_pick() {
                assert_eq!(cell, (x, y));
                saw_refusal = true;
            }
            if frame > first + 100 {
                break;
            }
        }
        for (i, p) in peers.iter_mut().enumerate() {
            p.step(17, &mut down);
            for (_, events) in p.records.drain(..) {
                if i == 0 {
                    placements += events
                        .iter()
                        .filter(|e| matches!(e, SimEvent::Respawned { .. }))
                        .count();
                }
            }
        }
    }
    assert!(saw_refusal);
    assert_eq!(placements, 1);
    let guest = peers[1].local_human_seat().unwrap();
    let picks = logged_inputs(&pipes[0], guest)
        .iter()
        .filter(|(_, i)| matches!(i.act, Some(Act::Respawn { .. })))
        .count();
    assert_eq!(picks, 1, "a refused choice is answered, not retried");
    EMULATED_CLOCK.set(None);
}
