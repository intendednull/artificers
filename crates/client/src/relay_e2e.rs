//! Native end-to-end tests of relay rooms (Integration 2): two clients, each a full UI core on
//! its own thread (the room and match live in thread-locals), talk to a relay room served by
//! `net::RoomHost` on a third thread. The transport is a channel pair instead of a WebSocket;
//! everything above it (`Session`, `ClientRooms`, the model, the lockstep sim) is the code the
//! browser runs. The browser run over the real relay is `scripts/ui-walk.mjs --relay`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use net::{CloseReason, RoomHost, SendError, Transport, TransportEvent};
use proto::{RoomCode, RoomConfig, RoomKind};
use serde_json::{Value, json};
use ui::{QaId, UiAction};

use crate::play::{Mode, bridge_call};
use crate::relay_link::{AnyTransport, Endpoint, set_endpoint};
use crate::ui_view::core::Core;

const CODE: &str = "TEST23";

enum Msg {
    Data(Vec<u8>),
    Close,
}

/// One end of a cross-thread connection. `kill` drops it as a dead socket would.
struct Chan {
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    opened: bool,
    done: bool,
    kill: Arc<AtomicBool>,
}

fn chan_pair() -> (Chan, Chan, Arc<AtomicBool>) {
    let (a_tx, b_rx) = channel();
    let (b_tx, a_rx) = channel();
    let kill = Arc::new(AtomicBool::new(false));
    let mk = |tx, rx, kill| Chan {
        tx,
        rx,
        opened: false,
        done: false,
        kill,
    };
    (
        mk(a_tx, a_rx, Arc::clone(&kill)),
        mk(b_tx, b_rx, Arc::new(AtomicBool::new(false))),
        kill,
    )
}

impl Transport for Chan {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        if self.done {
            return Err(SendError);
        }
        self.tx
            .send(Msg::Data(bytes.to_vec()))
            .map_err(|_| SendError)
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        if self.done {
            return None;
        }
        if !self.opened {
            self.opened = true;
            return Some(TransportEvent::Open);
        }
        if self.kill.load(Ordering::Relaxed) {
            self.done = true;
            let _ = self.tx.send(Msg::Close);
            return Some(TransportEvent::Closed(CloseReason::Error("killed".into())));
        }
        match self.rx.try_recv() {
            Ok(Msg::Data(b)) => Some(TransportEvent::Message(b)),
            Ok(Msg::Close) | Err(TryRecvError::Disconnected) => {
                self.done = true;
                Some(TransportEvent::Closed(CloseReason::Remote))
            }
            Err(TryRecvError::Empty) => None,
        }
    }
    fn close(&mut self) {
        if !self.done {
            self.done = true;
            let _ = self.tx.send(Msg::Close);
        }
    }
}

/// The relay as one client sees it: one room, `CODE`.
struct TestEndpoint {
    conns: Sender<Chan>,
    created: Option<Result<String, String>>,
    /// The kill switch of this client's latest connection.
    kill: Arc<Mutex<Option<Arc<AtomicBool>>>>,
}

impl Endpoint for TestEndpoint {
    fn create(&mut self) {
        self.created = Some(Ok(CODE.into()));
    }
    fn poll_create(&mut self) -> Option<Result<String, String>> {
        self.created.take()
    }
    fn connect(&mut self, code: &str) -> AnyTransport {
        let (client, server, kill) = chan_pair();
        if code == CODE {
            let _ = self.conns.send(server);
        }
        *self.kill.lock().unwrap() = Some(kill);
        AnyTransport(Box::new(client))
    }
}

/// The relay room on its own thread until `stop`.
fn serve(stop: Arc<AtomicBool>) -> (Sender<Chan>, thread::JoinHandle<()>) {
    let (tx, rx) = channel::<Chan>();
    let h = thread::spawn(move || {
        let mut cfg = RoomConfig::new(RoomCode(CODE.into()), RoomKind::Relay);
        // The test plays faster than real time; the relay's limit is for real clients.
        cfg.rate.per_sec = 100_000;
        cfg.rate.burst = 100_000;
        let mut n = 0u64;
        let mut host: RoomHost<Chan> = RoomHost::new(
            cfg,
            Box::new(move || {
                n += 1;
                let mut b = [7u8; 16];
                b[..8].copy_from_slice(&n.to_le_bytes());
                b
            }),
        );
        let t0 = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            while let Ok(c) = rx.try_recv() {
                let _ = host.accept(c);
            }
            host.pump(t0.elapsed().as_millis() as u64);
            thread::sleep(Duration::from_micros(300));
        }
    });
    (tx, h)
}

fn click(c: &mut Core, id: &str) {
    c.act(UiAction::Click(
        QaId::parse(id).unwrap_or_else(|| panic!("{id}")),
    ));
}

fn typ(c: &mut Core, id: &str, text: &str) {
    c.act(UiAction::Type {
        id: QaId::parse(id).unwrap(),
        text: text.into(),
    });
}

fn screen(c: &Core) -> String {
    c.shell.snapshot().active_screen.as_str().to_owned()
}

fn has_modal(c: &Core, m: &str) -> bool {
    c.shell
        .snapshot()
        .open_modals
        .iter()
        .any(|x| x.as_str() == m)
}

fn val(c: &Core, id: &str) -> Option<String> {
    c.shell
        .snapshot()
        .nodes
        .get(&QaId::parse(id)?)
        .and_then(|n| n.value.clone())
}

fn state() -> Value {
    serde_json::from_str(&bridge_call("state", "")).unwrap()
}

/// Ticks (with a short real sleep, so the other threads run) until `done` or `secs` pass.
fn until(c: &mut Core, secs: u64, what: &str, mut done: impl FnMut(&mut Core) -> bool) {
    let t0 = Instant::now();
    while !done(c) {
        assert!(
            t0.elapsed().as_secs() < secs,
            "timed out waiting for {what}: screen {} modals {:?} rej {:?} lobby {:?}",
            screen(c),
            c.shell.snapshot().open_modals,
            c.shell.model.last_rejection(),
            c.shell.model.room().map(|r| &r.lobby)
        );
        c.tick(16);
        thread::sleep(Duration::from_micros(500));
    }
}

fn client(conns: &Sender<Chan>) -> (Core, Arc<Mutex<Option<Arc<AtomicBool>>>>) {
    let kill = Arc::new(Mutex::new(None));
    set_endpoint(Box::new(TestEndpoint {
        conns: conns.clone(),
        created: None,
        kill: Arc::clone(&kill),
    }));
    (Core::with_mode(Mode::Real), kill)
}

// Ready and the arena blob travel separately. Wait for the lobby to show
// the actual map and acknowledge it before signalling the other thread.
fn wait_for_default_map(c: &mut Core, seat: usize) {
    let title = crate::play::real_catalog().arenas[0].0.clone();
    until(c, 10, "the arena name and map acknowledgement", |c| {
        val(c, "select.lobby.map").as_ref() == Some(&title)
            && c.shell.model.room().is_some_and(|r| {
                r.lobby
                    .seats
                    .get(seat)
                    .is_some_and(|s| s.level_ack == proto::LevelAck::Ok)
            })
    });
}

fn create_room(c: &mut Core, name: &str) {
    create_room_of(c, name, None);
}

fn create_room_of(c: &mut Core, name: &str, mode: Option<&str>) {
    click(c, "station.hub.simulator");
    click(c, "btn.title.create_room");
    typ(c, "input.create.player_name", name);
    if let Some(mode) = mode {
        c.act(UiAction::Select {
            id: QaId::parse("select.create.mode").unwrap(),
            option: mode.into(),
        });
    }
    click(c, "btn.create.confirm");
    until(c, 10, "the created lobby", |c| {
        screen(c) == "screen.lobby_room"
    });
    assert_eq!(val(c, "badge.lobby.room_code").as_deref(), Some(CODE));
    wait_for_default_map(c, 0);
    assert!(
        val(c, "badge.lobby.transport").is_some_and(|v| v.contains("Relay")),
        "{:?}",
        val(c, "badge.lobby.transport")
    );
}

fn join_room(c: &mut Core, name: &str) {
    click(c, "station.hub.simulator");
    click(c, "btn.title.join_room");
    typ(c, "input.join.player_name", name);
    typ(c, "input.join.room_code", CODE);
    click(c, "btn.join.confirm");
    until(c, 10, "the joined lobby", |c| {
        screen(c) == "screen.lobby_room"
    });
}

/// The active local seat casts spell 1 toward the nearest other artificer each turn, through the
/// game bridge (as an LLM would). Returns once the post-match modal is open.
fn play_turns(c: &mut Core, planned: &mut Option<Value>) {
    let s = state();
    if s["running"] == true
        && s["driver"] == "human"
        && s["phase"] == "Action"
        && *planned != Some(s["turn"].clone())
    {
        *planned = Some(s["turn"].clone());
        let obs: Value = serde_json::from_str(&bridge_call("observe", "brief")).unwrap();
        let bearing = obs["artificers"]
            .as_array()
            .and_then(|w| w.iter().find(|w| w["rel"].is_object()))
            .and_then(|w| w["rel"]["bearing_deg"].as_f64())
            .unwrap_or(0.0);
        let plan = json!({"steps": [{"cast": {"slot": 1, "aim_deg": bearing + 8.0, "power": 0.8, "retreat": "stay"}}]});
        bridge_call("act", &plan.to_string());
    }
    c.tick(133); // 8 ticks: faster than real time
}

// A predicted last turn can have the same winner but no final hash.
fn assert_same_confirmed_result(h: &Value, g: &Value) {
    assert!(h["outcome"].is_object() || h["outcome"] == "draw", "{h}");
    assert_eq!(h["outcome"], g["outcome"]);
    assert_eq!(h["hash"], g["hash"]);
    assert_eq!(h["hashes"], g["hashes"]);
    assert_eq!(h["hashes"], h["turn"].as_u64().unwrap() + 1);
    assert_eq!(h["tick"], g["tick"]);
    assert_eq!(h["state_hash"], g["state_hash"]);
}

/// Two clients create and join a relay room, play a match to the end, and agree on the
/// result and the final confirmed turn hash. Mid-match the guest's connection dies; it
/// reconnects with its token (badge "Reconnecting", then back to the relay) and the match goes
/// on.
#[test]
fn two_clients_play_a_relay_match_with_a_reconnect() {
    let stop = Arc::new(AtomicBool::new(false));
    let (conns, server) = serve(Arc::clone(&stop));
    let (open_tx, open_rx) = channel::<()>();
    let (joined_tx, joined_rx) = channel::<()>();
    let (ready_tx, ready_rx) = channel::<()>();

    let host_conns = conns.clone();
    let host = thread::spawn(move || {
        let (mut c, _) = client(&host_conns);
        create_room(&mut c, "Morgana");
        open_tx.send(()).unwrap();
        joined_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        until(&mut c, 10, "the guest's seat", |c| {
            c.shell
                .model
                .room()
                .is_some_and(|r| r.lobby.seats.len() == 2)
        });
        click(&mut c, "btn.lobby.toggle_ready");
        ready_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        until(&mut c, 10, "everyone ready with the map", |c| {
            c.shell.model.room().is_some_and(|r| {
                r.lobby
                    .seats
                    .iter()
                    .all(|s| s.ready && s.level_ack == proto::LevelAck::Ok && s.spellbook.is_some())
            })
        });
        click(&mut c, "btn.lobby.start_match");
        until(&mut c, 10, "the match", |c| screen(c) == "screen.match_hud");
        let mut planned = None;
        until(&mut c, 240, "the host's result", |c| {
            play_turns(c, &mut planned);
            has_modal(c, "modal.post_match")
        });
        state()
    });

    let guest_conns = conns.clone();
    let guest = thread::spawn(move || {
        let (mut c, kill) = client(&guest_conns);
        open_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        join_room(&mut c, "Hecate");
        wait_for_default_map(&mut c, 1);
        joined_tx.send(()).unwrap();
        assert!(
            val(&c, "badge.lobby.transport").is_some_and(|v| v.contains("Relay")),
            "{:?}",
            val(&c, "badge.lobby.transport")
        );
        // Guests cannot start or add seats.
        let snap = c.shell.snapshot();
        assert!(
            !snap
                .nodes
                .contains_key(&QaId::parse("btn.lobby.start_match").unwrap())
        );
        click(&mut c, "btn.lobby.toggle_ready");
        until(&mut c, 10, "our ready flag", |c| {
            c.shell
                .model
                .room()
                .and_then(|r| r.lobby.seats.get(1).map(|s| s.ready))
                == Some(true)
        });
        ready_tx.send(()).unwrap();
        until(&mut c, 20, "the match", |c| screen(c) == "screen.match_hud");
        let mut planned = None;
        // Play two turns, then lose the connection.
        until(&mut c, 120, "turn 2", |c| {
            play_turns(c, &mut planned);
            state()["turn"].as_u64().unwrap_or(0) >= 2
        });
        kill.lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .store(true, Ordering::Relaxed);
        // The badge may flip to "Reconnecting" and back within one frame; the session counts.
        until(&mut c, 20, "a reconnect", |c| {
            play_turns(c, &mut planned);
            state()["reconnects"] == 1
        });
        assert!(
            val(&c, "hud.net.transport").is_some_and(|t| t.contains("Relay")),
            "{:?}",
            val(&c, "hud.net.transport")
        );
        until(&mut c, 240, "the guest's result", |c| {
            play_turns(c, &mut planned);
            has_modal(c, "modal.post_match")
        });
        state()
    });

    let h = host.join();
    let g = guest.join();
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    let (h, g) = (h.expect("host thread"), g.expect("guest thread"));
    eprintln!("host  {h}\nguest {g}");
    assert_same_confirmed_result(&h, &g);
    assert!(h["hashes"].as_u64().unwrap() > 2, "{h}");
}

/// Joining a code the relay does not know shows `err.join.not_found`; a guest joining past an
/// LLM-harness slot keeps following its own seat when the slot is kicked; a kicked guest goes
/// back to the title with a toast.
#[test]
fn relay_join_errors_kick_and_llm_slot() {
    let stop = Arc::new(AtomicBool::new(false));
    let (conns, server) = serve(Arc::clone(&stop));
    let (step_tx, step_rx) = channel::<&'static str>();
    let (back_tx, back_rx) = channel::<&'static str>();

    let host_conns = conns.clone();
    let host = thread::spawn(move || {
        let (mut c, _) = client(&host_conns);
        create_room(&mut c, "Morgana");
        // Easy, Tactical, LLM harness; keep only the harness slot.
        for _ in 0..3 {
            click(&mut c, "btn.lobby.add_bot");
            until(&mut c, 5, "a bot", |c| c.shell.settled());
        }
        let snap = c.shell.snapshot();
        assert!(
            snap.nodes
                .get(&QaId::parse("btn.lobby.team.3").unwrap())
                .is_some_and(|n| n.label.contains("LLM Harness")),
            "{:?}",
            c.shell.model.room().map(|r| &r.lobby.seats)
        );
        click(&mut c, "btn.lobby.kick.1");
        until(&mut c, 5, "kick", |c| c.shell.settled());
        click(&mut c, "btn.lobby.kick.1");
        until(&mut c, 5, "the harness slot alone", |c| {
            c.shell.settled()
                && c.shell
                    .model
                    .room()
                    .is_some_and(|r| r.lobby.seats.len() == 2)
        });
        // The admin sees the slot's claim token (PROTO 2), 32 hex digits.
        let token = val(&c, "readout.lobby.llm_token.1").unwrap_or_default();
        assert!(
            token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()),
            "{token:?}"
        );
        click(&mut c, "btn.lobby.copy_llm_token.1");
        assert_eq!(c.shell.clipboard.as_deref(), Some(token.as_str()));
        step_tx.send("open").unwrap();
        assert_eq!(
            back_rx.recv_timeout(Duration::from_secs(20)).unwrap(),
            "joined"
        );
        until(&mut c, 5, "the guest's seat", |c| {
            c.shell
                .model
                .room()
                .is_some_and(|r| r.lobby.seats.len() == 3)
        });
        // Kick the harness slot: the guest moves from seat 2 to seat 1.
        click(&mut c, "btn.lobby.kick.1");
        until(&mut c, 5, "two seats", |c| {
            c.shell
                .model
                .room()
                .is_some_and(|r| r.lobby.seats.len() == 2)
        });
        step_tx.send("shifted").unwrap();
        assert_eq!(
            back_rx.recv_timeout(Duration::from_secs(20)).unwrap(),
            "followed"
        );
        click(&mut c, "btn.lobby.kick.1");
        until(&mut c, 5, "the guest gone", |c| {
            c.shell
                .model
                .room()
                .is_some_and(|r| r.lobby.seats.len() == 1)
        });
        step_tx.send("kicked").unwrap();
        assert_eq!(
            back_rx.recv_timeout(Duration::from_secs(20)).unwrap(),
            "done"
        );
    });

    let guest_conns = conns.clone();
    let guest = thread::spawn(move || {
        let (mut c, _) = client(&guest_conns);
        // A code the relay does not have.
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.join_room");
        typ(&mut c, "input.join.player_name", "Hecate");
        typ(&mut c, "input.join.room_code", "ZZZZZZ");
        click(&mut c, "btn.join.confirm");
        until(&mut c, 10, "not found", |c| c.shell.settled());
        assert!(
            c.shell
                .snapshot()
                .nodes
                .contains_key(&QaId::parse("err.join.not_found").unwrap()),
            "{:?}",
            c.shell.model.last_rejection()
        );
        click(&mut c, "btn.join.cancel");
        assert_eq!(
            step_rx.recv_timeout(Duration::from_secs(20)).unwrap(),
            "open"
        );
        join_room(&mut c, "Hecate");
        // A tokenless join does not take the harness slot (PROTO 2): a new seat after it.
        let r = c.shell.model.room().unwrap();
        assert_eq!(r.seat, Some(sim::SeatId(2)));
        assert_eq!(
            r.lobby.seats[1].kind,
            proto::SeatKind::Bot(proto::BotKind::LlmHarness)
        );
        back_tx.send("joined").unwrap();
        assert_eq!(
            step_rx.recv_timeout(Duration::from_secs(20)).unwrap(),
            "shifted"
        );
        until(&mut c, 5, "our seat to follow the kick", |c| {
            c.shell
                .model
                .room()
                .is_some_and(|r| r.lobby.seats.len() == 2)
        });
        let r = c.shell.model.room().unwrap();
        assert_eq!(r.seat, Some(sim::SeatId(1)), "{:?}", r.lobby);
        assert_eq!(r.lobby.seats[1].name, "Hecate");
        // Our own controls follow: the ready badge we can toggle is seat 1's.
        click(&mut c, "btn.lobby.toggle_ready");
        until(&mut c, 5, "ready", |c| {
            c.shell.model.room().is_some_and(|r| r.lobby.seats[1].ready)
        });
        back_tx.send("followed").unwrap();
        assert_eq!(
            step_rx.recv_timeout(Duration::from_secs(20)).unwrap(),
            "kicked"
        );
        until(&mut c, 15, "back at the title", |c| {
            screen(c) == "screen.title"
        });
        assert!(
            c.shell
                .snapshot()
                .nodes
                .contains_key(&QaId::parse("toast.lobby.host_left").unwrap())
        );
        back_tx.send("done").unwrap();
    });

    let (h, g) = (host.join(), guest.join());
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    h.expect("host");
    g.expect("guest");
}

/// A fresh client (simulating a page reload) rejoins a running relay match using only the stored
/// `(room, SeatToken)`, catches up the whole log, finishes with the exact same final hash as the
/// host, and a stale token on a missing room clears silently on `screen.title`.
#[test]
fn reloaded_guest_rejoins_mid_match_from_stored_token_and_converges() {
    let stop = Arc::new(AtomicBool::new(false));
    let (conns, server) = serve(Arc::clone(&stop));
    let (open_tx, open_rx) = channel::<()>();
    let (joined_tx, joined_rx) = channel::<()>();
    let (ready_tx, ready_rx) = channel::<()>();

    let host_conns = conns.clone();
    let host = thread::spawn(move || {
        let (mut c, _) = client(&host_conns);
        create_room(&mut c, "Morgana");
        open_tx.send(()).unwrap();
        joined_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        until(&mut c, 10, "the guest's seat", |c| {
            c.shell
                .model
                .room()
                .is_some_and(|r| r.lobby.seats.len() == 2)
        });
        click(&mut c, "btn.lobby.toggle_ready");
        ready_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        until(&mut c, 10, "everyone ready with the map", |c| {
            c.shell.model.room().is_some_and(|r| {
                r.lobby
                    .seats
                    .iter()
                    .all(|s| s.ready && s.level_ack == proto::LevelAck::Ok && s.spellbook.is_some())
            })
        });
        click(&mut c, "btn.lobby.start_match");
        until(&mut c, 10, "the match", |c| screen(c) == "screen.match_hud");
        let mut planned = None;
        until(&mut c, 240, "the host's result", |c| {
            play_turns(c, &mut planned);
            has_modal(c, "modal.post_match")
        });
        state()
    });

    let guest_conns = conns.clone();
    let guest = thread::spawn(move || {
        let (mut c, _) = client(&guest_conns);
        open_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        click(&mut c, "station.hub.crafting");
        click(&mut c, "btn.craft.add_book");
        typ(&mut c, "input.craft.book_name", "Kelpsong");
        typ(&mut c, "input.craft.spell_name", "Highwater");
        click(&mut c, "btn.craft.save_back");
        join_room(&mut c, "Hecate");
        wait_for_default_map(&mut c, 1);
        c.act(UiAction::Select {
            id: QaId::parse("select.lobby.spellbook.1").unwrap(),
            option: "Kelpsong".into(),
        });
        until(&mut c, 10, "guest's spell title shared", |c| {
            c.shell
                .model
                .room()
                .and_then(|r| r.lobby.seats.get(1)?.spellbook.as_ref())
                .is_some_and(|b| b.spell_names[0] == "Highwater")
        });
        let saved_token = crate::play::current_seat_token().expect("relay seat token granted");
        joined_tx.send(()).unwrap();
        click(&mut c, "btn.lobby.toggle_ready");
        until(&mut c, 10, "our ready flag", |c| {
            c.shell
                .model
                .room()
                .and_then(|r| r.lobby.seats.get(1).map(|s| s.ready))
                == Some(true)
        });
        ready_tx.send(()).unwrap();
        until(&mut c, 20, "the match", |c| screen(c) == "screen.match_hud");
        let mut planned = None;
        until(&mut c, 120, "turn 2", |c| {
            play_turns(c, &mut planned);
            state()["turn"].as_u64().unwrap_or(0) >= 2
        });

        // Simulate a page reload: drop the old Core/room completely and create a fresh Core that
        // silently rejoins using only (CODE, saved_token).
        drop(c);
        let mut reloaded = Core::with_mode(Mode::Real);
        reloaded.rejoin_stored(CODE, saved_token);
        until(&mut reloaded, 20, "reloaded match screen", |c| {
            screen(c) == "screen.match_hud" && state()["running"] == true
        });
        assert_eq!(
            reloaded.shell.model.hud_book_ref().spell_names[0],
            "Highwater"
        );
        assert_eq!(
            reloaded.shell.snapshot().nodes[&QaId::parse("btn.hud.spell.0").unwrap()]
                .tooltip
                .as_ref()
                .unwrap()
                .title,
            "Highwater"
        );
        planned = None;
        until(&mut reloaded, 240, "reloaded guest result", |c| {
            play_turns(c, &mut planned);
            has_modal(c, "modal.post_match")
        });
        let end = state();

        // A stale token on a missing room must stay cleanly on screen.title with no modal error.
        let mut stale = Core::with_mode(Mode::Real);
        stale.rejoin_stored("ZZZZZZ", proto::SeatToken([0xAB; 16]));
        for _ in 0..40 {
            stale.tick(16);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(screen(&stale), "screen.title");
        assert!(stale.shell.snapshot().open_modals.is_empty());
        end
    });

    let h = host.join();
    let g = guest.join();
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    let (h, g) = (h.expect("host"), g.expect("guest"));
    eprintln!("reload host  {h}\nreload guest {g}");
    assert_same_confirmed_result(&h, &g);
}

/// Spawns one relay room server for an arbitrary 6-char `code`.
fn serve_code(code: &'static str, stop: Arc<AtomicBool>) -> (Sender<Chan>, thread::JoinHandle<()>) {
    let (tx, rx) = channel::<Chan>();
    let h = thread::spawn(move || {
        let mut cfg = RoomConfig::new(RoomCode(code.into()), RoomKind::Relay);
        cfg.rate.per_sec = 100_000;
        cfg.rate.burst = 100_000;
        let mut n = 0u64;
        let mut host: RoomHost<Chan> = RoomHost::new(
            cfg,
            Box::new(move || {
                n += 1;
                let mut b = [9u8; 16];
                b[..8].copy_from_slice(&n.to_le_bytes());
                b
            }),
        );
        let t0 = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            while let Ok(c) = rx.try_recv() {
                let _ = host.accept(c);
            }
            host.pump(t0.elapsed().as_millis() as u64);
            thread::sleep(Duration::from_micros(300));
        }
    });
    (tx, h)
}

/// Multi-room test relay endpoint: hands out `codes` in sequence on `create()` and routes
/// `connect(code)` to the corresponding room's `Sender<Chan>`.
struct MultiRoomEndpoint {
    rooms: Vec<(&'static str, Sender<Chan>)>,
    next_create: usize,
    created: Option<Result<String, String>>,
}

impl Endpoint for MultiRoomEndpoint {
    fn create(&mut self) {
        let code = self
            .rooms
            .get(self.next_create)
            .map(|(c, _)| (*c).to_owned())
            .ok_or_else(|| "no more test rooms".to_owned());
        self.next_create += 1;
        self.created = Some(code);
    }
    fn poll_create(&mut self) -> Option<Result<String, String>> {
        self.created.take()
    }
    fn connect(&mut self, code: &str) -> AnyTransport {
        let (client, server, _) = chan_pair();
        if let Some((_, tx)) = self.rooms.iter().find(|(c, _)| *c == code) {
            let _ = tx.send(server);
        }
        AnyTransport(Box::new(client))
    }
}

#[test]
fn relay_rematch_opens_fresh_joinable_room_not_zombie_lobby() {
    // QM-3 regression: after a Relay match completes, clicking `btn.post.rematch` ("New Room")
    // must allocate a fresh live Relay room where `Ready` actually flips and a friend can join
    // cleanly without `err.join.in_progress`.
    let stop = Arc::new(AtomicBool::new(false));
    let (r1_tx, r1_srv) = serve_code("RMCH01", Arc::clone(&stop));
    let (r2_tx, r2_srv) = serve_code("RMCH02", Arc::clone(&stop));
    let (r1_open_tx, r1_open_rx) = channel::<()>();
    let (r1_ready_tx, r1_ready_rx) = channel::<()>();
    let (r2_open_tx, r2_open_rx) = channel::<String>();
    let (r2_seen_tx, r2_seen_rx) = channel::<()>();

    let host_rooms = vec![("RMCH01", r1_tx.clone()), ("RMCH02", r2_tx.clone())];
    let guest_rooms = vec![("RMCH01", r1_tx), ("RMCH02", r2_tx)];

    let host = thread::spawn(move || {
        set_endpoint(Box::new(MultiRoomEndpoint {
            rooms: host_rooms,
            next_create: 0,
            created: None,
        }));
        let mut c = Core::with_mode(Mode::Real);
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.create_room");
        typ(&mut c, "input.create.player_name", "Morgana");
        click(&mut c, "btn.create.confirm");
        until(&mut c, 10, "room 1 lobby", |c| {
            screen(c) == "screen.lobby_room"
                && val(c, "badge.lobby.room_code").as_deref() == Some("RMCH01")
        });
        wait_for_default_map(&mut c, 0);
        r1_open_tx.send(()).unwrap();
        r1_ready_rx.recv_timeout(Duration::from_secs(15)).unwrap();
        click(&mut c, "btn.lobby.toggle_ready");
        until(&mut c, 10, "both ready in room 1", |c| {
            c.shell.model.room().is_some_and(|r| {
                r.lobby.seats.len() == 2
                    && r.lobby.seats.iter().all(|s| {
                        s.ready && s.level_ack == proto::LevelAck::Ok && s.spellbook.is_some()
                    })
            })
        });
        click(&mut c, "btn.lobby.start_match");
        until(&mut c, 10, "match 1 hud", |c| {
            screen(c) == "screen.match_hud"
        });

        // End Match 1 via 2-player forfeit -> modal.post_match.
        click(&mut c, "btn.hud.pause");
        click(&mut c, "btn.pause.forfeit");
        click(&mut c, "btn.forfeit.confirm");
        until(&mut c, 15, "host post_match", |c| {
            has_modal(c, "modal.post_match")
        });

        // QM-3: button is labeled "New Room" and enabled; clicking it opens fresh room RMCH02.
        let snap = c.shell.snapshot();
        let rematch = &snap.nodes[&QaId::parse("btn.post.rematch").unwrap()];
        assert!(
            rematch.enabled,
            "Relay completed rematch button must be enabled"
        );
        assert_eq!(rematch.label, "New Room");

        click(&mut c, "btn.post.rematch");
        until(&mut c, 10, "fresh room 2 lobby", |c| {
            screen(c) == "screen.lobby_room"
                && val(c, "badge.lobby.room_code").as_deref() == Some("RMCH02")
        });
        // Prove the new lobby is LIVE (not a zombie): Toggle Ready flips badge.lobby.ready.0!
        click(&mut c, "btn.lobby.toggle_ready");
        until(&mut c, 10, "host Ready in room 2", |c| {
            c.shell
                .snapshot()
                .nodes
                .get(&QaId::parse("badge.lobby.ready.0").unwrap())
                .is_some_and(|n| n.selected)
        });
        r2_open_tx.send("RMCH02".into()).unwrap();

        // Wait until Guest successfully joins RMCH02!
        until(&mut c, 10, "guest joined room 2", |c| {
            c.shell
                .model
                .room()
                .is_some_and(|r| r.lobby.seats.len() == 2)
        });
        // Leaving frees the seat at once: only after the guest has seen both.
        r2_seen_rx.recv_timeout(Duration::from_secs(15)).unwrap();
        click(&mut c, "btn.lobby.leave");
        c.tick(16);
        assert_eq!(screen(&c), "screen.title");
        assert!(c.shell.model.leaks().is_empty());
    });

    let guest = thread::spawn(move || {
        set_endpoint(Box::new(MultiRoomEndpoint {
            rooms: guest_rooms,
            next_create: 0,
            created: None,
        }));
        let mut c = Core::with_mode(Mode::Real);
        r1_open_rx.recv_timeout(Duration::from_secs(15)).unwrap();
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.join_room");
        typ(&mut c, "input.join.player_name", "Hecate");
        typ(&mut c, "input.join.room_code", "RMCH01");
        click(&mut c, "btn.join.confirm");
        until(&mut c, 10, "guest joined room 1", |c| {
            screen(c) == "screen.lobby_room"
        });
        wait_for_default_map(&mut c, 1);
        click(&mut c, "btn.lobby.toggle_ready");
        until(&mut c, 10, "guest ready in room 1", |c| {
            c.shell
                .model
                .room()
                .and_then(|r| r.lobby.seats.get(1).map(|s| s.ready))
                == Some(true)
        });
        r1_ready_tx.send(()).unwrap();
        until(&mut c, 15, "guest match 1 hud", |c| {
            screen(c) == "screen.match_hud"
        });
        until(&mut c, 15, "guest post_match", |c| {
            has_modal(c, "modal.post_match")
                && c.shell
                    .snapshot()
                    .nodes
                    .get(&QaId::parse("btn.post.main_menu").unwrap())
                    .is_some_and(|n| n.enabled)
        });

        // Return to Title, then join the Host's fresh rematch room RMCH02 cleanly.
        click(&mut c, "btn.post.main_menu");
        c.tick(16);
        assert_eq!(screen(&c), "screen.title");
        let new_code = r2_open_rx.recv_timeout(Duration::from_secs(15)).unwrap();
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.join_room");
        typ(&mut c, "input.join.player_name", "Hecate");
        typ(&mut c, "input.join.room_code", &new_code);
        click(&mut c, "btn.join.confirm");
        until(&mut c, 10, "guest joined fresh room 2", |c| {
            screen(c) == "screen.lobby_room"
                && val(c, "badge.lobby.room_code").as_deref() == Some("RMCH02")
                && c.shell
                    .model
                    .room()
                    .is_some_and(|r| r.lobby.seats.len() == 2)
        });
        r2_seen_tx.send(()).unwrap();
        assert!(
            !c.shell
                .snapshot()
                .nodes
                .contains_key(&QaId::parse("err.join.in_progress").unwrap()),
            "joining fresh rematch room must never fail with err.join.in_progress"
        );
        click(&mut c, "btn.lobby.leave");
        c.tick(16);
        assert_eq!(screen(&c), "screen.title");
    });

    host.join().expect("host");
    guest.join().expect("guest");
    stop.store(true, Ordering::Relaxed);
    r1_srv.join().unwrap();
    r2_srv.join().unwrap();
}

#[test]
fn two_clients_load_and_play_custom_world_canvas_map_over_relay() {
    let stop = Arc::new(AtomicBool::new(false));
    let (conns, server) = serve(Arc::clone(&stop));
    let (host_ready_tx, host_ready_rx) = channel::<()>();
    let (guest_joined_tx, guest_joined_rx) = channel::<()>();
    let (guest_ready_tx, guest_ready_rx) = channel::<()>();

    let cat = crate::play::real_catalog();
    let stone = cat.mat("Stone").expect("Stone");
    let wood = cat.mat("Wood").expect("Wood");

    let host_conns = conns.clone();
    let host = thread::spawn(move || {
        let (mut c, _) = client(&host_conns);

        // Paint a distinctive Stone floor + central Wood pillar in World Canvas.
        click(&mut c, "station.hub.worlds");
        assert_eq!(screen(&c), "screen.world_canvas");
        click(&mut c, "toggle.canvas.mirror_x");
        click(&mut c, &format!("palette.canvas.mat.{}", stone.0));
        click(&mut c, "tool.canvas.line");
        c.act(UiAction::Select {
            id: QaId::parse("slider.canvas.brush_size").unwrap(),
            option: "32".into(),
        });
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::DragPath(vec![(0, 240), (255, 240)]),
        });
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::DragPath(vec![(0, 272), (255, 272)]),
        });
        // Paint a tall central Wood pillar (distinctive marker absent in starter maps).
        click(&mut c, "toggle.canvas.mirror_x");
        click(&mut c, &format!("palette.canvas.mat.{}", wood.0));
        c.act(UiAction::Select {
            id: QaId::parse("slider.canvas.brush_size").unwrap(),
            option: "16".into(),
        });
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::DragPath(vec![(256, 175), (256, 223)]),
        });
        // Place two Spawn Pedestals using Q5-4 surface snap (14 px above & 9 px inside floor).
        click(&mut c, "tool.canvas.spawn");
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 110, y: 209 },
        });
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op: ui::CanvasOp::ClickAt { x: 400, y: 233 },
        });
        assert_eq!(val(&c, "badge.canvas.validator").as_deref(), Some("pass"));
        click(&mut c, "btn.canvas.save");
        assert_eq!(c.shell.model.last_rejection(), None);
        click(&mut c, "btn.canvas.exit");
        assert_eq!(screen(&c), "screen.title");

        // Create Relay room: newly saved Custom Map 1 auto-equips and uploads to the room.
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.create_room");
        typ(&mut c, "input.create.player_name", "Alice");
        click(&mut c, "btn.create.confirm");
        until(&mut c, 10, "host lobby with custom map", |c| {
            screen(c) == "screen.lobby_room"
                && val(c, "select.lobby.map").as_deref() == Some("Custom 1: Custom Map 1")
                && c.shell.model.room().is_some_and(|r| {
                    r.lobby
                        .seats
                        .first()
                        .is_some_and(|s| s.level_ack == proto::LevelAck::Ok)
                })
        });
        host_ready_tx.send(()).unwrap();

        guest_joined_rx
            .recv_timeout(Duration::from_secs(20))
            .unwrap();
        until(&mut c, 10, "guest seat visible", |c| {
            c.shell
                .model
                .room()
                .is_some_and(|r| r.lobby.seats.len() == 2)
        });
        click(&mut c, "btn.lobby.toggle_ready");
        guest_ready_rx
            .recv_timeout(Duration::from_secs(20))
            .unwrap();
        until(&mut c, 10, "both seats ready and custom map acked", |c| {
            c.shell.model.room().is_some_and(|r| {
                r.lobby
                    .seats
                    .iter()
                    .all(|s| s.ready && s.level_ack == proto::LevelAck::Ok && s.spellbook.is_some())
            })
        });
        click(&mut c, "btn.lobby.start_match");
        until(&mut c, 10, "host match start", |c| {
            screen(c) == "screen.match_hud" && state()["running"] == true
        });

        let boot_state = state();
        let (pillar, floor) = crate::play::with_net(|n| {
            let sim = n.sim().expect("host sim");
            let (w, _) = sim.size();
            let at =
                |x: u16, y: u16| sim.cells()[usize::from(y) * usize::from(w) + usize::from(x)].mat;
            (at(256, 200), at(110, 250))
        })
        .expect("host net");
        assert_eq!(pillar, wood, "host sim missing custom wood pillar");
        assert_eq!(floor, stone, "host sim missing custom stone floor");

        // Play through 2 confirmed turns to verify lockstep hash agreement on custom map.
        let mut planned = None;
        until(&mut c, 120, "host 2 confirmed turn hashes", |c| {
            play_turns(c, &mut planned);
            state()["hashes"].as_u64().unwrap_or(0) >= 2 || has_modal(c, "modal.post_match")
        });
        (boot_state, state())
    });

    let guest_conns = conns.clone();
    let guest = thread::spawn(move || {
        let (mut c, _) = client(&guest_conns);
        host_ready_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        join_room(&mut c, "Bob");
        // Guest must receive the custom map blob and display its decoded title in Lobby!
        until(
            &mut c,
            10,
            "guest sees custom map name and acks blob",
            |c| {
                val(c, "select.lobby.map").as_deref() == Some("Custom Map 1")
                    && c.shell.model.room().is_some_and(|r| {
                        r.lobby
                            .seats
                            .get(1)
                            .is_some_and(|s| s.level_ack == proto::LevelAck::Ok)
                    })
            },
        );
        guest_joined_tx.send(()).unwrap();
        click(&mut c, "btn.lobby.toggle_ready");
        until(&mut c, 10, "guest ready flag", |c| {
            c.shell
                .model
                .room()
                .and_then(|r| r.lobby.seats.get(1).map(|s| s.ready))
                == Some(true)
        });
        guest_ready_tx.send(()).unwrap();

        until(&mut c, 20, "guest match start", |c| {
            screen(c) == "screen.match_hud" && state()["running"] == true
        });
        let boot_state = state();
        let (pillar, floor) = crate::play::with_net(|n| {
            let sim = n.sim().expect("guest sim");
            let (w, _) = sim.size();
            let at =
                |x: u16, y: u16| sim.cells()[usize::from(y) * usize::from(w) + usize::from(x)].mat;
            (at(256, 200), at(110, 250))
        })
        .expect("guest net");
        assert_eq!(pillar, wood, "guest sim missing custom wood pillar");
        assert_eq!(floor, stone, "guest sim missing custom stone floor");

        let mut planned = None;
        until(&mut c, 120, "guest 2 confirmed turn hashes", |c| {
            play_turns(c, &mut planned);
            state()["hashes"].as_u64().unwrap_or(0) >= 2 || has_modal(c, "modal.post_match")
        });
        (boot_state, state())
    });

    let h = host.join();
    let g = guest.join();
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    let ((h_boot, h_end), (g_boot, g_end)) = (h.expect("host thread"), g.expect("guest thread"));
    assert_eq!(h_boot["level_title"], "Custom Map 1", "host boot: {h_boot}");
    assert_eq!(
        g_boot["level_title"], "Custom Map 1",
        "guest boot: {g_boot}"
    );
    assert_eq!(h_boot["level_hash"], g_boot["level_hash"]);
    assert_eq!(h_boot["state_hash"], g_boot["state_hash"]);
    assert_eq!(h_end["hash"], g_end["hash"]);
    assert!(h_end["hashes"].as_u64().unwrap_or(0) >= 2, "{h_end}");
}

/// A book of one's own, and then a figure from the mirror.
fn save_own_book_and_figure(c: &mut Core, book: &str) {
    click(c, "station.hub.crafting");
    click(c, "btn.craft.add_book");
    typ(c, "input.craft.book_name", book);
    click(c, "btn.craft.save_back");
    click(c, "station.hub.customize");
    typ(c, "input.wardrobe.hex", "#1234ab");
    c.act(UiAction::Canvas {
        id: QaId::parse("canvas.wardrobe.grid").unwrap(),
        op: ui::CanvasOp::ClickAt { x: 4, y: 5 },
    });
    click(c, "btn.wardrobe.save_back");
    assert_eq!(screen(c), "screen.title");
}

/// Whoever opens a room and whoever joins it play their own books there, also with a saved figure: in the lobby and in
/// the Live Trial it plays.
#[test]
fn both_sides_of_a_room_bring_their_own_books_and_figures() {
    let stop = Arc::new(AtomicBool::new(false));
    let (conns, server) = serve(Arc::clone(&stop));
    let (open_tx, open_rx) = channel::<()>();
    let (ready_tx, ready_rx) = channel::<()>();
    let (done_tx, done_rx) = channel::<()>();
    let books = |c: &Core| -> Vec<Option<String>> {
        c.shell.model.room().map_or(Vec::new(), |r| {
            (r.lobby.seats.iter())
                .map(|s| {
                    s.skin?;
                    s.spellbook.as_ref().map(|b| b.name.clone())
                })
                .collect()
        })
    };
    let wanted = || vec![Some("Garden".to_owned()), Some("Orchard".to_owned())];
    let in_match = || {
        let books = crate::play::with_net(|n| n.books()).unwrap();
        books.into_iter().map(|b| b.name).collect::<Vec<_>>()
    };

    let host_conns = conns.clone();
    let host = thread::spawn(move || {
        let (mut c, _) = client(&host_conns);
        save_own_book_and_figure(&mut c, "Garden");
        create_room_of(&mut c, "Morgana", Some("Live Trial"));
        open_tx.send(()).unwrap();
        until(&mut c, 20, "both books in the lobby", |c| {
            books(c) == wanted()
        });
        click(&mut c, "btn.lobby.toggle_ready");
        ready_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        until(&mut c, 10, "everyone ready with the map", |c| {
            c.shell.model.room().is_some_and(|r| {
                (r.lobby.seats.iter()).all(|s| s.ready && s.level_ack == proto::LevelAck::Ok)
            })
        });
        click(&mut c, "btn.lobby.start_match");
        until(&mut c, 10, "the match", |c| screen(c) == "screen.match_hud");
        let mode = c.shell.model.room().unwrap().lobby.config.mode;
        assert_eq!(mode, sim::MatchMode::Live);
        let seen = in_match();
        done_tx.send(()).unwrap();
        seen
    });
    let guest = thread::spawn(move || {
        let (mut c, _) = client(&conns);
        save_own_book_and_figure(&mut c, "Orchard");
        open_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        join_room(&mut c, "Hecate");
        wait_for_default_map(&mut c, 1);
        until(&mut c, 20, "both books in the lobby", |c| {
            books(c) == wanted()
        });
        click(&mut c, "btn.lobby.toggle_ready");
        ready_tx.send(()).unwrap();
        until(&mut c, 20, "the match", |c| screen(c) == "screen.match_hud");
        let seen = in_match();
        until(&mut c, 20, "the host to look, too", |_| {
            done_rx.try_recv().is_ok()
        });
        seen
    });
    let (h, g) = (host.join(), guest.join());
    stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
    assert_eq!(h.expect("host thread"), ["Garden", "Orchard"]);
    assert_eq!(g.expect("guest thread"), ["Garden", "Orchard"]);
}

/// A floor and three places to start, saved as the first map of one's own.
fn save_own_map(c: &mut Core) {
    let canvas = |c: &mut Core, op| {
        c.act(UiAction::Canvas {
            id: QaId::parse("canvas.canvas.level").unwrap(),
            op,
        });
    };
    let stone = crate::play::real_catalog().mat("Stone").expect("Stone");
    click(c, "station.hub.worlds");
    click(c, "toggle.canvas.mirror_x");
    click(c, &format!("palette.canvas.mat.{}", stone.0));
    click(c, "tool.canvas.line");
    c.act(UiAction::Select {
        id: QaId::parse("slider.canvas.brush_size").unwrap(),
        option: "32".into(),
    });
    canvas(c, ui::CanvasOp::DragPath(vec![(0, 240), (255, 240)]));
    canvas(c, ui::CanvasOp::DragPath(vec![(0, 272), (255, 272)]));
    click(c, "toggle.canvas.mirror_x");
    click(c, "tool.canvas.spawn");
    for x in [110, 256, 400] {
        canvas(c, ui::CanvasOp::ClickAt { x, y: 209 });
    }
    assert_eq!(val(c, "badge.canvas.validator").as_deref(), Some("pass"));
    click(c, "btn.canvas.save");
    assert_eq!(c.shell.model.last_rejection(), None);
    click(c, "btn.canvas.exit");
}

/// Alice's own map lasts into her next room. There she leaves the lobby, and Bob takes over: the seats, her bot
/// and the map, which only the room still has.
#[test]
fn a_map_of_ones_own_lasts_into_the_next_room_and_to_whoever_takes_it_over() {
    const FIRST: &str = "MYMAP2";
    const NEXT: &str = "MYMAP3";
    const BOBS: &str = "MYMAP4";
    let stop = Arc::new(AtomicBool::new(false));
    let (rooms, servers): (Vec<_>, Vec<_>) = [FIRST, NEXT, BOBS]
        .map(|code| {
            let (tx, server) = serve_code(code, Arc::clone(&stop));
            ((code, tx), server)
        })
        .into_iter()
        .unzip();
    let page = |rooms: Vec<(&'static str, Sender<Chan>)>, next_create| {
        set_endpoint(Box::new(MultiRoomEndpoint {
            rooms,
            next_create,
            created: None,
        }));
        Core::with_mode(Mode::Real)
    };
    let in_room = |c: &Core, code: &str, map: &str, seats: usize| {
        screen(c) == "screen.lobby_room"
            && val(c, "badge.lobby.room_code").as_deref() == Some(code)
            && val(c, "select.lobby.map").as_deref() == Some(map)
            && c.shell.model.room().is_some_and(|r| {
                let acked = |s: &proto::LobbySeat| s.level_ack == proto::LevelAck::Ok;
                r.lobby.seats.len() == seats && r.lobby.seats.iter().all(acked)
            })
    };
    let ready = |c: &mut Core| {
        click(c, "btn.lobby.toggle_ready");
        until(c, 10, "all ready", |c| {
            let start = QaId::parse("btn.lobby.start_match").unwrap();
            c.shell.model.room().is_some_and(|r| {
                (r.lobby.seats.iter()).all(|s| s.ready && s.spellbook.is_some())
                    && (!r.is_admin() || c.shell.snapshot().nodes[&start].enabled)
            })
        });
    };
    let forfeit = |c: &mut Core| {
        for id in ["btn.hud.pause", "btn.pause.forfeit", "btn.forfeit.confirm"] {
            click(c, id);
        }
    };
    let over = |c: &mut Core| has_modal(c, "modal.post_match");
    let (made_tx, made_rx) = channel::<()>();
    let (joined_tx, joined_rx) = channel::<()>();
    let wait = Duration::from_secs(30);

    let alices = rooms.clone();
    let alice = thread::spawn(move || {
        let mut c = page(alices, 0);
        save_own_map(&mut c);
        let map = "Custom 1: Custom Map 1";
        click(&mut c, "station.hub.simulator");
        click(&mut c, "btn.title.create_room");
        typ(&mut c, "input.create.player_name", "Alice");
        click(&mut c, "btn.create.confirm");
        until(&mut c, 10, "Alice's room", |c| in_room(c, FIRST, map, 1));
        made_tx.send(()).unwrap();
        until(&mut c, 20, "Bob", |c| in_room(c, FIRST, map, 2));
        ready(&mut c);
        click(&mut c, "btn.lobby.start_match");
        until(&mut c, 10, "the match", |c| screen(c) == "screen.match_hud");
        forfeit(&mut c);
        until(&mut c, 15, "the end", over);
        click(&mut c, "btn.post.rematch");
        until(&mut c, 10, "the next room with her map", |c| {
            in_room(c, NEXT, map, 1)
        });
        made_tx.send(()).unwrap();
        until(&mut c, 20, "Bob again", |c| in_room(c, NEXT, map, 2));
        click(&mut c, "btn.lobby.add_bot");
        until(&mut c, 10, "her bot", |c| in_room(c, NEXT, map, 3));
        // Leaving frees the seat at once: only after Bob has seen everything.
        joined_rx.recv_timeout(wait).unwrap();
        click(&mut c, "btn.lobby.leave");
        c.tick(16);
        assert_eq!(screen(&c), "screen.title");
    });

    let bob = thread::spawn(move || {
        let mut c = page(rooms, 2);
        let join = |c: &mut Core, code: &str| {
            click(c, "station.hub.simulator");
            click(c, "btn.title.join_room");
            typ(c, "input.join.player_name", "Bob");
            typ(c, "input.join.room_code", code);
            click(c, "btn.join.confirm");
        };
        made_rx.recv_timeout(wait).unwrap();
        join(&mut c, FIRST);
        until(&mut c, 10, "the first room", |c| {
            in_room(c, FIRST, "Custom Map 1", 2)
        });
        ready(&mut c);
        until(&mut c, 20, "the match", |c| screen(c) == "screen.match_hud");
        until(&mut c, 20, "the end", |c| {
            over(c)
                && c.shell
                    .snapshot()
                    .nodes
                    .get(&QaId::parse("btn.post.main_menu").unwrap())
                    .is_some_and(|n| n.enabled)
        });
        click(&mut c, "btn.post.main_menu");
        c.tick(16);
        made_rx.recv_timeout(wait).unwrap();
        join(&mut c, NEXT);
        until(&mut c, 20, "the next room and the bot", |c| {
            in_room(c, NEXT, "Custom Map 1", 3)
        });
        joined_tx.send(()).unwrap();

        until(&mut c, 20, "Bob is the host", |c| {
            in_room(c, NEXT, "Custom Map 1", 2)
                && c.shell.model.room().is_some_and(|r| r.is_admin())
        });
        let lobby = c.shell.model.room().unwrap().lobby.clone();
        assert_eq!(lobby.seats[0].name, "Bob");
        assert!(matches!(lobby.seats[1].kind, proto::SeatKind::Bot(_)));
        assert_eq!(lobby.seats[1].owner, lobby.seats[0].owner);
        assert!(c.shell.snapshot().nodes[&QaId::parse("select.lobby.map").unwrap()].enabled);
        ready(&mut c);
        click(&mut c, "btn.lobby.start_match");
        until(&mut c, 10, "his match", |c| screen(c) == "screen.match_hud");
        // The bot takes its turns, driven by his page now.
        let mut planned = None;
        until(&mut c, 120, "two turns on her map", |c| {
            play_turns(c, &mut planned);
            state()["hashes"].as_u64().unwrap_or(0) >= 2 || over(c)
        });
        if !over(&mut c) {
            forfeit(&mut c);
            until(&mut c, 15, "the end of his match", over);
        }
        until(&mut c, 5, "rematch ready", |c| {
            c.shell
                .snapshot()
                .nodes
                .get(&QaId::parse("btn.post.rematch").unwrap())
                .is_some_and(|n| n.enabled)
        });
        // His own next room cannot have a map that he does not have.
        click(&mut c, "btn.post.rematch");
        let first = crate::play::real_catalog().arenas[0].0.clone();
        until(&mut c, 10, "his room", |c| in_room(c, BOBS, &first, 1));
    });

    alice.join().expect("Alice");
    bob.join().expect("Bob");
    stop.store(true, Ordering::Relaxed);
    for server in servers {
        server.join().unwrap();
    }
}
