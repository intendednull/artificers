//! A fresh page with only a seat token. Use the real session and simulation,
//! with a controlled relay clock so delivery and replay can be measured separately.
use super::*;
use net::{Loopback, RoomHost, SendError, Transport, TransportEvent};
use proto::{RoomConfig, RoomKind, SeatToken};

type Page = Session<Loopback, sim::Sim, Factory>;
type Peer = (Page, Rc<RefCell<Portion>>);

#[derive(Default)]
struct Portion {
    frames: usize,
    bytes: usize,
}

struct Link(Loopback, Rc<RefCell<Portion>>);

impl Transport for Link {
    fn poll(&mut self) -> Option<TransportEvent> {
        self.0.poll()
    }
    fn close(&mut self) {
        self.0.close()
    }
    fn send(&mut self, frame: &[u8]) -> Result<(), SendError> {
        assert!(self.send_spare_capacity() > 0 && self.send_spare_bytes() >= frame.len());
        let mut sent = self.1.borrow_mut();
        sent.frames += 1;
        sent.bytes += frame.len();
        self.0.send(frame)
    }
    fn send_spare_capacity(&self) -> usize {
        256 - self.1.borrow().frames
    }
    fn send_spare_bytes(&self) -> usize {
        (512 << 10) - self.1.borrow().bytes
    }
}

#[test]
fn a_six_seat_trial_replays_from_start_on_a_fresh_page() {
    let (tables, _) = crate::play::content().unwrap();
    let level = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(name, _)| *name == "belltower_foundry")
        .unwrap()
        .1
        .to_blob()
        .unwrap();
    let code = RoomCode("TRIAL1".into());
    let mut entropy = 0u8;
    let mut host = RoomHost::new(
        RoomConfig::new(code.clone(), RoomKind::Relay),
        Box::new(move || {
            entropy = entropy.wrapping_add(1);
            [entropy; 16]
        }),
    );
    let join = |host: &mut RoomHost<Link>, now, token: Option<SeatToken>| {
        let (client, server) = Loopback::pair();
        let meter = Rc::new(RefCell::new(Portion::default()));
        host.accept(Link(server, meter.clone())).unwrap();
        let mut cfg = SessionConfig::new(
            code.clone(),
            "Ada",
            Role::Player,
            sim::sim_id(tables.content_hash),
            TransportKind::Relay,
        );
        cfg.token = token;
        let mut client = Some(client);
        let mut page = Session::new(
            cfg,
            Box::new(move || client.take().expect("unexpected retry")),
            Factory {
                tables: tables.clone(),
                init: Rc::default(),
            },
        );
        page.pump(now);
        (page, meter)
    };
    let mut peers: Vec<_> = (0..6).map(|_| join(&mut host, 0, None)).collect();
    let pump = |host: &mut RoomHost<Link>, peers: &mut [Peer], now| {
        host.pump(now);
        for (page, _) in peers.iter_mut() {
            page.pump(now);
            assert!(!page.is_awaiting_snapshot());
            assert!(!matches!(page.state(), SessionState::Failed(_)));
            let _ = page.drain_events();
        }
        let sent = peers[5].1.take();
        for (_, meter) in &peers[..5] {
            meter.take();
        }
        sent
    };
    pump(&mut host, &mut peers, 0);
    let mut config = sim::MatchConfig::duel();
    config.mode = MatchMode::Live;
    config.sudden_death.calamity = None;
    peers[0].0.lobby_op(LobbyOp::SetConfig(config)).unwrap();
    peers[0].0.set_level(level).unwrap();
    for _ in 0..4 {
        pump(&mut host, &mut peers, 0);
    }
    for (page, _) in &mut peers {
        page.lobby_op(LobbyOp::SetReady(true)).unwrap();
    }
    pump(&mut host, &mut peers, 0);
    peers[0].0.lobby_op(LobbyOp::Start).unwrap();
    pump(&mut host, &mut peers, 0);
    // All six read and send controls. Simulate one reference and the returning page.
    let mut now = 0;
    for at in [60_000, 170_000] {
        while now < at {
            now += 100;
            for (i, (page, _)) in peers.iter_mut().enumerate() {
                let ls = page.lockstep_mut().unwrap();
                assert!(ls.push_live_input(
                    SeatId(i as u8),
                    TickInput {
                        aim: (now / 100) as u16,
                        ..TickInput::default()
                    }
                ));
                ls.flush_live_inputs();
                page.flush();
            }
            pump(&mut host, &mut peers, now);
            peers[0].0.lockstep_mut().unwrap().advance(6, &mut vec![]);
        }
        let token = peers[5].0.token().unwrap().clone();
        peers[5] = join(&mut host, now, Some(token));
        let mut peak = Portion::default();
        let mut portions = 0;
        let mut replay = Duration::ZERO;
        let mut max_pump = Duration::ZERO;
        let mut delivered = None;
        let mut next = 0;
        loop {
            let before = Instant::now();
            let sent = pump(&mut host, &mut peers, now);
            max_pump = max_pump.max(before.elapsed());
            let expected = 1 + (now * 30 / 1000) as u32;
            for (peer, _) in &peers[..5] {
                assert_eq!(peer.lockstep().unwrap().next_seq(), expected);
            }
            let reference = peers[0].0.lockstep_mut().unwrap();
            reference.advance(2, &mut vec![]);
            assert_eq!(reference.sim().tick_count(), (expected - 1) * 2);
            let back = &mut peers[5].0;
            assert_eq!(back.owned_seats(), [SeatId(5)]);
            peak.frames = peak.frames.max(sent.frames);
            peak.bytes = peak.bytes.max(sent.bytes);
            if let Some(ls) = back.lockstep_mut() {
                let count = ls.next_seq() - next;
                // At most one newly closed bundle can follow a replay portion.
                assert!(count as usize <= proto::LIVE_REPLAY_PAGE_ENTRIES + 1);
                if count > 1 {
                    portions += 1;
                }
                next = ls.next_seq();
                if next == expected {
                    delivered.get_or_insert(now - at);
                }
                let before = Instant::now();
                ls.advance(128, &mut vec![]);
                replay += before.elapsed();
                if next == expected && ls.live_buffered_ticks() == 0 {
                    break;
                }
            }
            now += 10;
            assert!(now < at + 5000);
        }
        assert!(portions > 1);
        let state = |p: &mut Page| p.lockstep_mut().unwrap().sim_mut().state_hash();
        assert_eq!(state(&mut peers[0].0), state(&mut peers[5].0));
        assert!(host.room().desyncs().is_empty());
        eprintln!(
            "reload {at} ms: {} ms relay clock, {portions} portions, peak {} frames / {} B, native replay {replay:?}, longest delivery pump {max_pump:?}",
            delivered.unwrap(),
            peak.frames,
            peak.bytes
        );
        // Return to the cadence of the first part of the trial.
        now = now.div_ceil(100) * 100;
        pump(&mut host, &mut peers, now);
        peers[0].0.lockstep_mut().unwrap().advance(6, &mut vec![]);
    }
}
