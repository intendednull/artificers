//! A single human choice, from input through the room to both simulations.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    Normal,
    Retransmit,
    Upstream(u64),
    Cut,
    Unanswered,
}

#[derive(Debug)]
struct ResultOfPick {
    ticks: u32,
    fallback: bool,
    logged: usize,
}

fn choose(path: Path, rtt: u64, frame_ms: u32, rejoin: bool, seed: u64) -> ResultOfPick {
    let NetemRoom { link, mut room, mut peers, pipes, dials, base, mut t } =
        netem_room(2, rtt, 0, 5, Recovery::Tcp, None, seed, Some(1));
    let seat = peers[1].local_human_seat().unwrap();
    let me = peers[1].sim().unwrap().artificers().into_iter()
        .find(|w| w.seat == Some(seat)).unwrap().id;
    let mut guest = pipes[1].clone();
    let cut = |room: &mut RoomHost<NetemEnd>, guest: &mut Rc<RefCell<NetemPipe>>, nonce| {
        guest.borrow_mut().cut = Some([false; 2]);
        let (client, server, new) = NetemEnd::pair(link.clone(), seed + nonce);
        room.accept(server).unwrap();
        dials[1].borrow_mut().push_back(AnyTransport(Box::new(client)));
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
        room.pump(base+t);
        if t < next { continue; }
        next = t + u64::from(frame_ms);
        let down = peers[1].sim().unwrap().live_life(me).unwrap().down;
        if sent.is_none() && down == 0 && t >= cast_at {
            peers[1].m.as_mut().unwrap().pending = Some(Act::Cast {slot:6,power:20});
            cast_at = t+100;
        }
        if rejoin && !offline && down > 0 {
            offline = true;
            cut(&mut room,&mut guest,100);
        }
        let first = sent.is_none() && peers[1].local_pick().is_some()
            && (!rejoin || peers[1].reconnects > 0);
        if first {
            let sim = peers[1].sim().unwrap();
            let mut spots=Vec::new();
            sim.respawn_spots(me,&mut spots);
            assert!(!spots.is_empty());
            for spot in &spots {
                assert_eq!(sim.respawn_snap(me,spot.x,spot.y),Some((spot.x,spot.y)));
            }
            let fallback = sim.respawn_fallback(me);
            let spot = spots.iter().find(|s|(s.x,s.y)!=fallback).unwrap();
            sent=Some((sim.tick_count(),(spot.x,spot.y)));
            match path {
                Path::Upstream(ms)=> guest.borrow_mut().upstream_until=t+ms,
                Path::Retransmit=>{
                    link.loss_ppm.set(30_000);
                    guest.borrow_mut().drop_next_input=true;
                },
                Path::Unanswered=>guest.borrow_mut().omit_input=true,
                _=>{}
            }
            peers[1].queue_respawn(spot.x,spot.y);
        }
        for (p,h) in peers.iter_mut().zip(&mut humans) {
            p.step(frame_ms,h);
            p.records.clear();
        }
        if first && path==Path::Cut {
            // After the browser's send succeeded, before the room has polled.
            assert!(!guest.borrow().tcp[0].segs.is_empty());
            cut(&mut room,&mut guest,200);
        }
        let Some((tick,cell))=sent else {continue};
        let position=|p:&Net| p.session.lockstep().unwrap().sim().last_placement[usize::from(me.0)];
        if let (Some((at,fallback)),Some(own))=(position(&peers[0]),position(&peers[1])) {
            assert_eq!((at,fallback),own);
            let logged=logged_inputs(&pipes[0],seat).iter()
                .filter(|(_,i)|matches!(i.act,Some(Act::Respawn{..}))).count();
            EMULATED_CLOCK.set(None);
            return ResultOfPick{ticks:at-tick,fallback,logged};
        }
        let sim=peers[0].sim().unwrap();
        if sim.live_pick_open(me) {
            assert_eq!(sim.respawn_snap(me,cell.0,cell.1),Some(cell));
        }
    }
}

#[test]
fn a_pick_survives_a_cut_or_a_missing_answer() {
    for path in [Path::Cut,Path::Unanswered] {
        let result=choose(path,190,17,true,41);
        assert!(!result.fallback && result.logged>0 && result.ticks<150,"{path:?}: {result:?}");
    }
}

#[test]
#[ignore = "timing matrix for both revisions"]
fn measure_pick_delivery() {
    for path in [Path::Normal,Path::Retransmit,Path::Upstream(450),Path::Upstream(1000),Path::Cut,Path::Unanswered] {
        let mut ticks=vec![];
        let (mut missing,mut fallback,mut multiple)=(0,0,0);
        for rtt in [40,190,320] {
            for frame in [17,67,133,200] {
                for rejoin in [false,true] {
                    for seed in [41,123] {
                        let part=usize::from(rejoin)*2+usize::from(seed==123);
                        if std::env::var("PICK_PART").ok().and_then(|s|s.parse::<usize>().ok()).is_some_and(|wanted|part!=wanted) {continue;}
                        let p=choose(path,rtt,frame,rejoin,seed);
                        fallback+=usize::from(p.fallback);
                        missing+=usize::from(p.logged==0);
                        multiple+=usize::from(p.logged>1);
                        if !p.fallback {ticks.push(p.ticks);}
                    }
                }
            }
        }
        ticks.sort_unstable();
        let late=ticks.iter().filter(|&&t|t>=60).count();
        eprintln!("{path:?} placed={} fallback={fallback} no_log={missing} multiple={multiple} late={late} ticks={ticks:?}",ticks.len());
    }
}
