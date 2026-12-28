//! Real-socket WebSocket E2E tests for `Live-2 + Lab-2` against a real `Relay`:
//! - 3 players run a live open session (`BUNDLE_TICKS = 2`), mutate terrain & spawn dummies, then
//!   Seat 4 drops in mid-session via donor snapshot + tail catch-up and converges bit-for-bit;
//! - Seat 2 leaves (`SeatLeft`) and re-joins (`SeatJoined`) with a different spellbook while all
//!   clients stay bit-identical;
//! - Malicious donor sending corrupt / zip-bomb / oversized snapshot is rejected cleanly and fails
//!   over to an honest donor;
//! - Stalled donor times out and fails over cleanly to the next honest donor;
//! - Hidden-tab seat leave & empty open-session auto-close (`relay.rooms() == (0, 0)`).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use net::{
    BlobStore, MatchFactory, Session, SessionConfig, SessionEvent, SessionState, Transport,
    TransportEvent, TransportKind, WsNative,
};
use proto::testkit::{FakeRules, FakeSim, default_spellbook};
use proto::{
    Act, BlobHash, ClientMsg, LobbyOp, LockstepSim, MatId, MatchConfig, MatchMode, MatchStart,
    Role, RoomCode, SandboxOp, SeatId, SeatStart, ServerMsg, TeamId, TickInput, TombstoneMask,
    buttons, decode_server, encode,
};
use relay::siblings::Siblings;
use relay::{Config, Relay};

fn sandbox_cfg() -> MatchConfig {
    MatchConfig {
        mode: MatchMode::Sandbox,
        ..MatchConfig::duel()
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn static_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("relay-live2-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start_relay(rt: &tokio::runtime::Runtime, tag: &str) -> Relay {
    rt.block_on(Relay::start(Config {
        addr: "127.0.0.1:0".into(),
        internal_addr: "127.0.0.1:0".into(),
        static_dir: static_dir(tag),
        machine_id: format!("m-{tag}"),
        siblings: Siblings::None,
        max_rooms: 100,
    }))
    .unwrap()
}

fn create_room(addr: SocketAddr) -> String {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "POST /api/rooms HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    )
    .unwrap();
    let mut buf = Vec::new();
    let _ = s.read_to_end(&mut buf);
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let body = String::from_utf8(buf[end + 4..].to_vec()).unwrap();
    let code = body
        .trim_start_matches("{\"room\":\"")
        .trim_end_matches("\"}")
        .to_string();
    assert_eq!(code.len(), 6, "{body}");
    code
}

fn seat_start(team: u8, book_name: &str) -> SeatStart {
    SeatStart {
        team: TeamId(team),
        artificers: 1,
        spellbook: default_spellbook(book_name),
        tombstone: TombstoneMask::SOLID,
        skin: None,
    }
}

/// Donor modes for testing honest, stalled, corrupt, and zip-bomb snapshot behavior.
const MODE_HONEST: u8 = 0;
const MODE_STALL: u8 = 1;
const MODE_CORRUPT: u8 = 2;
const MODE_ZIP_BOMB: u8 = 3;

/// Marker header inside test compressed snapshots to test bounded inflate / zip-bomb rejection.
const SNAP_MAGIC_OK: [u8; 4] = *b"FSOK";
const SNAP_MAGIC_BOMB: [u8; 4] = *b"BOMB";

struct LiveTestFactory {
    donor_mode: Arc<AtomicU8>,
}

impl LiveTestFactory {
    fn with_mode(mode: Arc<AtomicU8>) -> Self {
        Self { donor_mode: mode }
    }
}

impl MatchFactory<FakeSim> for LiveTestFactory {
    fn check_level(&mut self, _hash: BlobHash, bytes: &[u8]) -> bool {
        !bytes.is_empty()
    }

    fn build(&mut self, start: &MatchStart, blobs: &BlobStore) -> Result<FakeSim, String> {
        if blobs.get(start.level).is_none() {
            return Err("missing level".into());
        }
        Ok(FakeSim::from_start(start, FakeRules::default()))
    }

    fn encode_snapshot(&mut self, sim: &FakeSim) -> Option<Vec<u8>> {
        match self.donor_mode.load(Ordering::Relaxed) {
            MODE_STALL => None,
            MODE_CORRUPT => Some(vec![0xDE, 0xAD, 0xBE, 0xEF, 1, 2, 3, 4]),
            MODE_ZIP_BOMB => {
                // Small compressed wire payload claiming a 16 MiB inflated output (> MAX_SNAPSHOT_RAW_BYTES).
                let mut out = Vec::from(SNAP_MAGIC_BOMB);
                out.extend_from_slice(&(16u32 * 1024 * 1024).to_le_bytes());
                out.resize(128, 0x55);
                Some(out)
            }
            _ => {
                let raw = sim.snapshot();
                let mut out = Vec::with_capacity(8 + raw.len());
                out.extend_from_slice(&SNAP_MAGIC_OK);
                out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
                out.extend_from_slice(&raw);
                Some(out)
            }
        }
    }

    fn restore_snapshot(&mut self, compressed: &[u8]) -> Result<FakeSim, String> {
        if compressed.len() < 8 {
            return Err("truncated".into());
        }
        let magic = &compressed[..4];
        let declared_raw =
            u32::from_le_bytes([compressed[4], compressed[5], compressed[6], compressed[7]])
                as usize;
        if magic == SNAP_MAGIC_BOMB || declared_raw > proto::MAX_SNAPSHOT_RAW_BYTES {
            return Err("zip-bomb output cap exceeded".into());
        }
        if magic != SNAP_MAGIC_OK || compressed.len() != 8 + declared_raw {
            return Err("corrupt snapshot framing".into());
        }
        FakeSim::restore(&compressed[8..])
    }
}

type LiveSess = Session<WsNative, FakeSim, LiveTestFactory>;

struct LiveClient {
    s: LiveSess,
    events: Vec<SessionEvent>,
    mode: Arc<AtomicU8>,
}

struct LiveTable {
    clients: Vec<LiveClient>,
    t0: Instant,
}

impl LiveTable {
    fn new() -> Self {
        Self {
            clients: Vec::new(),
            t0: Instant::now(),
        }
    }

    fn join(&mut self, addr: SocketAddr, room: &str, name: &str) -> usize {
        self.join_with_mode(addr, room, name, MODE_HONEST)
    }

    fn join_with_mode(&mut self, addr: SocketAddr, room: &str, name: &str, mode_val: u8) -> usize {
        let url = format!("ws://{addr}/ws?room={room}");
        let connect = Box::new(move || WsNative::connect(&url));
        let cfg = SessionConfig::new(
            RoomCode(room.into()),
            name,
            Role::Player,
            77,
            TransportKind::Relay,
        );
        let mode = Arc::new(AtomicU8::new(mode_val));
        let factory = LiveTestFactory::with_mode(Arc::clone(&mode));
        self.clients.push(LiveClient {
            s: Session::new(cfg, connect, factory),
            events: Vec::new(),
            mode,
        });
        self.clients.len() - 1
    }

    fn step(&mut self) {
        let now = self.t0.elapsed().as_millis() as u64;
        for c in &mut self.clients {
            c.s.pump(now);
            if let Some(ls) = c.s.lockstep_mut() {
                let mut ev = Vec::new();
                ls.advance(256, &mut ev);
            }
            c.s.flush();
            c.events.extend(c.s.drain_events());
        }
        std::thread::sleep(Duration::from_millis(2));
    }

    fn until(&mut self, secs: u64, what: &str, pred: impl Fn(&LiveTable) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while !pred(self) {
            if Instant::now() >= deadline {
                let snap: Vec<_> = self
                    .clients
                    .iter()
                    .map(|c| {
                        (
                            c.s.state().clone(),
                            c.s.owned_seats(),
                            c.s.lockstep().map(|l| l.sim().tick_count()),
                            c.events.clone(),
                        )
                    })
                    .collect();
                panic!("timed out waiting for {what}: {snap:?}");
            }
            self.step();
        }
    }

    fn start_open_session_with_three_players(&mut self, addr: SocketAddr, code: &str) {
        self.join(addr, code, "Ada");
        self.join(addr, code, "Bo");
        self.join(addr, code, "Cy");
        self.until(10, "3 players in lobby", |t| {
            t.clients
                .iter()
                .all(|c| c.s.state() == &SessionState::Lobby)
                && t.clients
                    .iter()
                    .all(|c| c.s.lobby().is_some_and(|l| l.seats.len() == 3))
        });
        let admin = (0..3).find(|&i| self.clients[i].s.is_admin()).unwrap();
        self.clients[admin]
            .s
            .lobby_op(LobbyOp::SetConfig(sandbox_cfg()))
            .unwrap();
        self.clients[admin].s.set_level(vec![42; 1024]).unwrap();
        self.until(10, "admin level acked", |t| {
            t.clients[admin]
                .s
                .lobby()
                .is_some_and(|l| l.seats[usize::from(l.admin.0)].level_ack == proto::LevelAck::Ok)
        });
        // StartOpenSession requires NO ready check (`hub-spec.md` §5.1)!
        self.clients[admin].s.start_open_session().unwrap();
        self.until(10, "all 3 in live open session", |t| {
            t.clients
                .iter()
                .all(|c| c.s.lockstep().is_some_and(|l| l.is_live()))
        });
    }

    /// Drives all connected clients until every listed peer reaches at least `min_tick` and
    /// shares a common 120-tick `LiveHash` checkpoint (`>= min_tick`), then asserts exact
    /// equality of `state_hash()` at that tick.
    fn assert_exact_hash_convergence(&mut self, indices: &[usize], min_tick: u32) {
        let common_ticks = |t: &LiveTable| -> Vec<u32> {
            let mut common: Option<Vec<u32>> = None;
            for &i in indices {
                let Some(ls) = t.clients[i].s.lockstep() else {
                    return Vec::new();
                };
                if ls.sim().tick_count() < min_tick {
                    return Vec::new();
                }
                let ticks: Vec<u32> = ls
                    .live_hash_trail()
                    .iter()
                    .map(|h| h.tick)
                    .filter(|&tk| tk >= min_tick)
                    .collect();
                common = Some(match common {
                    None => ticks,
                    Some(prev) => prev.into_iter().filter(|tk| ticks.contains(tk)).collect(),
                });
            }
            common.unwrap_or_default()
        };
        self.until(15, "all peers share a common LiveHash >= min_tick", |t| {
            !common_ticks(t).is_empty()
        });
        let common_tick = *common_ticks(self)
            .iter()
            .max()
            .expect("common LiveHash tick exists");
        let mut hashes = Vec::new();
        for &i in indices {
            let ls = self.clients[i].s.lockstep().unwrap();
            let h = ls
                .live_hash_trail()
                .iter()
                .find(|h| h.tick == common_tick)
                .map(|h| h.hash)
                .unwrap_or_else(|| {
                    panic!(
                        "client {i} missing LiveHash at tick {common_tick}: {:?}",
                        ls.live_hash_trail()
                    )
                });
            hashes.push((i, h));
        }
        let first = hashes[0].1;
        for (i, h) in &hashes {
            assert_eq!(
                *h, first,
                "client {i} diverged at tick {common_tick}: {hashes:?}"
            );
        }
    }
}

#[test]
fn open_session_three_players_mutate_and_seat4_snapshot_join_converges() {
    let rt = runtime();
    let relay = start_relay(&rt, "snap-join");
    // Use fast_forward_max_ticks = 60 so after ~1.2 s Seat 4 takes the Donor Snapshot Join path!
    relay.set_live_timings(60, 2_000, 10_000, 30_000);
    let code = create_room(relay.addr);

    let mut t = LiveTable::new();
    t.start_open_session_with_three_players(relay.addr, &code);

    // Seats 0..2 mutate terrain (Paint) and spawn dummies (SpawnDummy) over live bundles!
    for idx in 0..3 {
        let seat = t.clients[idx].s.owned_seats()[0];
        let ls = t.clients[idx].s.lockstep_mut().unwrap();
        ls.push_live_input(
            seat,
            TickInput {
                buttons: buttons::RIGHT,
                aim: 4096,
                act: Some(Act::Sandbox(SandboxOp::Paint {
                    x: 40 + u16::from(seat.0) * 20,
                    y: 120,
                    radius: 4,
                    mat: MatId(2),
                })),
            },
        );
        ls.push_live_input(
            seat,
            TickInput {
                buttons: 0,
                aim: 4096,
                act: Some(Act::Sandbox(SandboxOp::SpawnDummy {
                    x: 200 + u16::from(seat.0) * 16,
                    y: 150,
                })),
            },
        );
    }

    // Advance past tick 80 (> fast_forward_max_ticks = 60) so terrain & dummies are committed.
    t.until(10, "3 players reach tick 80 with mutations", |t| {
        t.clients.iter().all(|c| {
            c.s.lockstep().is_some_and(|l| {
                l.sim().tick_count() >= 80
                    && l.sim().paint_ops() >= 3
                    && l.sim().dummies().len() >= 3
            })
        })
    });

    // Seat 4 drops in mid-session -> MUST receive donor snapshot + tail catch-up!
    let j4 = t.join(relay.addr, &code, "Dee");
    t.until(15, "Seat 4 restores donor snapshot", |t| {
        t.clients[j4]
            .events
            .iter()
            .any(|e| matches!(e, SessionEvent::SnapshotRestored { tick: 120, .. }))
    });
    assert!(
        t.clients[j4]
            .events
            .iter()
            .any(|e| matches!(e, SessionEvent::SnapshotPending { .. }))
    );

    // Seat 4 enters a live seat dynamically (`EnterSeat` -> `Ctl::SeatJoined`).
    t.clients[j4]
        .s
        .enter_seat(seat_start(3, "Tempest"), Some((300, 120)))
        .unwrap();
    t.until(10, "Seat 4 seated on all 4 peers", |t| {
        t.clients[j4].s.owned_seats() == vec![SeatId(3)]
            && t.clients.iter().all(|c| {
                c.s.lockstep()
                    .is_some_and(|l| l.sim().seat_alive(SeatId(3)))
            })
    });

    // Verify bit-for-bit identical LiveHash at tick >= 240 across ALL 4 clients!
    t.assert_exact_hash_convergence(&[0, 1, 2, j4], 240);
    // Seat 4 has the exact same terrain paint count and dummies as Seat 0!
    assert_eq!(
        t.clients[j4].s.lockstep().unwrap().sim().paint_ops(),
        t.clients[0].s.lockstep().unwrap().sim().paint_ops()
    );
    assert_eq!(
        t.clients[j4].s.lockstep().unwrap().sim().dummies(),
        t.clients[0].s.lockstep().unwrap().sim().dummies()
    );
}

#[test]
fn open_session_seat2_leaves_and_rejoins_with_different_spellbook_bit_identical() {
    let rt = runtime();
    let relay = start_relay(&rt, "seat-churn");
    relay.set_live_timings(600, 2_000, 10_000, 30_000);
    let code = create_room(relay.addr);

    let mut t = LiveTable::new();
    t.start_open_session_with_three_players(relay.addr, &code);
    t.until(10, "reach tick 30", |t| {
        t.clients
            .iter()
            .all(|c| c.s.lockstep().is_some_and(|l| l.sim().tick_count() >= 30))
    });

    // Find whichever client owns SeatId(1) ("Seat 2" in 1-based naming).
    let s2_idx = (0..3)
        .find(|&i| t.clients[i].s.owned_seats() == vec![SeatId(1)])
        .unwrap();
    let old_book_hash = t.clients[0]
        .s
        .lockstep()
        .unwrap()
        .sim()
        .seat_book_hash(SeatId(1));

    // Seat 2 leaves cleanly (`LeaveSeat` -> `Ctl::SeatLeft`).
    t.clients[s2_idx].s.leave_seat(SeatId(1)).unwrap();
    t.until(10, "Seat 2 removed on all peers", |t| {
        t.clients[s2_idx].s.owned_seats().is_empty()
            && t.clients.iter().all(|c| {
                c.s.lockstep()
                    .is_some_and(|l| !l.sim().seat_alive(SeatId(1)))
            })
    });

    // Seat 2 re-joins with a DIFFERENT spellbook ("Caelum") and reuses slot SeatId(1)!
    t.clients[s2_idx]
        .s
        .enter_seat(seat_start(1, "Caelum"), Some((180, 110)))
        .unwrap();
    t.until(10, "Seat 2 rejoined with Caelum on all peers", |t| {
        t.clients[s2_idx].s.owned_seats() == vec![SeatId(1)]
            && t.clients.iter().all(|c| {
                c.s.lockstep().is_some_and(|l| {
                    l.sim().seat_alive(SeatId(1))
                        && l.sim().seat_book_hash(SeatId(1)) != old_book_hash
                })
            })
    });

    // Cast with the new spellbook and verify all 3 clients stay bit-for-bit identical at tick >= 240!
    t.clients[s2_idx].s.lockstep_mut().unwrap().push_live_input(
        SeatId(1),
        TickInput {
            buttons: buttons::LEFT,
            aim: 12345,
            act: Some(Act::Cast { slot: 0, power: 90 }),
        },
    );
    t.assert_exact_hash_convergence(&[0, 1, 2], 240);
}

#[test]
fn corrupt_zip_bomb_and_oversized_donor_rejected_and_fails_over_to_honest_donor() {
    let rt = runtime();
    let relay = start_relay(&rt, "malicious-donor");
    relay.set_live_timings(40, 2_000, 10_000, 30_000);
    let code = create_room(relay.addr);

    let mut t = LiveTable::new();
    t.start_open_session_with_three_players(relay.addr, &code);
    t.until(10, "advance past fast-forward threshold", |t| {
        t.clients
            .iter()
            .all(|c| c.s.lockstep().is_some_and(|l| l.sim().tick_count() >= 50))
    });

    // Turn the admin (first-priority donor) into a malicious ZIP-BOMB donor!
    let admin = (0..3).find(|&i| t.clients[i].s.is_admin()).unwrap();
    t.clients[admin]
        .mode
        .store(MODE_ZIP_BOMB, Ordering::Relaxed);

    // Seat 4 joins -> gets zip-bomb from Admin, rejects via SnapshotReject, relay fails over
    // to honest Donor 2, and Seat 4 converges bit-for-bit!
    let j4 = t.join(relay.addr, &code, "HonestJoiner");
    t.until(
        20,
        "Seat 4 rejects zip-bomb and restores from honest failover donor",
        |t| {
            let rejected = t.clients[j4]
                .events
                .iter()
                .any(|e| matches!(e, SessionEvent::SnapshotRejected { .. }));
            let restored = t.clients[j4]
                .events
                .iter()
                .any(|e| matches!(e, SessionEvent::SnapshotRestored { .. }));
            rejected && restored
        },
    );
    t.assert_exact_hash_convergence(&[0, 1, 2, j4], 360);

    // Now test corrupt snapshot bytes from Admin -> Seat 5 rejects & fails over to honest Donor 2!
    t.clients[admin].mode.store(MODE_CORRUPT, Ordering::Relaxed);
    let j5 = t.join(relay.addr, &code, "Joiner5");
    t.until(
        20,
        "Seat 5 rejects corrupt donor and restores from honest failover donor",
        |t| {
            let rejected = t.clients[j5]
                .events
                .iter()
                .any(|e| matches!(e, SessionEvent::SnapshotRejected { .. }));
            let restored = t.clients[j5]
                .events
                .iter()
                .any(|e| matches!(e, SessionEvent::SnapshotRestored { .. }));
            rejected && restored
        },
    );
    t.assert_exact_hash_convergence(&[0, 1, 2, j4, j5], 600);
}

#[test]
fn oversized_donor_snapshot_header_rejected_at_relay_and_fails_over() {
    let rt = runtime();
    let relay = start_relay(&rt, "oversized-donor");
    relay.set_live_timings(40, 2_000, 10_000, 30_000);
    let code = create_room(relay.addr);

    // Raw malicious donor connects first (becomes Admin -> first donor picked!) alongside an
    // honest net::Session client.
    let mut mal = WsNative::connect(&format!("ws://{}/ws?room={code}", relay.addr));
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut mal_open = false;
    while !mal_open && Instant::now() < deadline {
        if let Some(TransportEvent::Open) = mal.poll() {
            mal_open = true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(mal_open);
    mal.send(&encode(&ClientMsg::Hello {
        proto: proto::PROTO_VERSION,
        sim_id: 77,
        room: RoomCode(code.clone()),
        token: None,
        name: "EvilAdmin".into(),
        role: Role::Player,
        resume_seq: None,
    }))
    .unwrap();
    // Wait for Welcome so EvilAdmin is seat 0 (admin).
    let mut welcomed = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !welcomed && Instant::now() < deadline {
        if let Some(TransportEvent::Message(b)) = mal.poll()
            && matches!(decode_server(&b), Ok(ServerMsg::Welcome { .. }))
        {
            welcomed = true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(welcomed);

    // Honest Donor 2 joins via Session.
    let mut t = LiveTable::new();
    let honest_idx = t.join(relay.addr, &code, "Honest2");
    t.until(5, "Honest2 in lobby", |t| {
        t.clients[honest_idx].s.state() == &SessionState::Lobby
    });

    // EvilAdmin sets Sandbox mode, uploads level, acks it, and starts Open Session!
    let level_bytes = vec![7u8; 256];
    let level_hash = BlobHash::of(&level_bytes);
    mal.send(&encode(&ClientMsg::Lobby(
        LobbyOp::SetConfig(sandbox_cfg()),
    )))
    .unwrap();
    mal.send(&encode(&ClientMsg::Blob {
        hash: level_hash,
        offset: 0,
        bytes: level_bytes,
    }))
    .unwrap();
    mal.send(&encode(&ClientMsg::Lobby(LobbyOp::SetLevel(level_hash))))
        .unwrap();
    mal.send(&encode(&ClientMsg::Lobby(LobbyOp::BlobOk(level_hash))))
        .unwrap();
    mal.send(&encode(&ClientMsg::Lobby(LobbyOp::StartOpenSession)))
        .unwrap();

    t.until(10, "Honest2 advances past tick 50", |t| {
        t.clients[honest_idx]
            .s
            .lockstep()
            .is_some_and(|l| l.sim().tick_count() >= 50)
    });

    // Seat 3 joins -> relay sends SnapshotWanted to EvilAdmin!
    let j3 = t.join(relay.addr, &code, "Joiner3");
    // The relay answers TooLarge and hangs up at once. A Ping sent to a closed socket can discard
    // the answer before it is read, so the hang-up alone also counts as the refusal here. The
    // exact answer is checked without sockets in `proto/tests/live2_lab2.rs`.
    let mut sent_oversized = false;
    let mut refusal = None;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        // Keep EvilAdmin alive and answer SnapshotWanted with a 2 MiB oversized SnapshotBegin!
        while let Some(ev) = mal.poll() {
            if sent_oversized && matches!(ev, TransportEvent::Closed(_)) {
                refusal.get_or_insert("closed");
            }
            if let TransportEvent::Message(b) = ev {
                match decode_server(&b) {
                    Ok(ServerMsg::SnapshotWanted { transfer_id, tick }) => {
                        let _ = mal.send(&encode(&ClientMsg::SnapshotBegin {
                            transfer_id,
                            tick,
                            total_len: 2 * 1024 * 1024, // > 1 MiB cap!
                            hash: BlobHash(0xBAD),
                        }));
                        sent_oversized = true;
                    }
                    Ok(ServerMsg::Error {
                        code: proto::ErrorCode::TooLarge,
                    }) => {
                        refusal = Some("TooLarge");
                    }
                    _ => {}
                }
            }
        }
        let _ = mal.send(&encode(&ClientMsg::Ping));
        t.step();
        if refusal.is_some()
            && t.clients[j3]
                .events
                .iter()
                .any(|e| matches!(e, SessionEvent::SnapshotRestored { .. }))
        {
            break;
        }
    }
    assert!(
        refusal.is_some(),
        "relay must refuse a >1 MiB SnapshotBegin (sent: {sent_oversized})"
    );
    println!("refusal seen as {refusal:?}");
    assert!(
        t.clients[j3]
            .events
            .iter()
            .any(|e| matches!(e, SessionEvent::SnapshotRestored { .. })),
        "joiner must recover via honest donor failover"
    );
    t.assert_exact_hash_convergence(&[honest_idx, j3], 360);
}

#[test]
fn donor_timeout_failover_works_cleanly_over_real_sockets() {
    let rt = runtime();
    let relay = start_relay(&rt, "donor-timeout");
    // Short 400 ms donor begin timeout so the test completes rapidly over real sockets!
    relay.set_live_timings(40, 400, 5_000, 30_000);
    let code = create_room(relay.addr);

    let mut t = LiveTable::new();
    t.start_open_session_with_three_players(relay.addr, &code);
    t.until(10, "advance past tick 50", |t| {
        t.clients
            .iter()
            .all(|c| c.s.lockstep().is_some_and(|l| l.sim().tick_count() >= 50))
    });

    // Admin stalls (ignores SnapshotWanted) -> relay times out Admin after 400 ms and fails over
    // to honest Donor 2!
    let admin = (0..3).find(|&i| t.clients[i].s.is_admin()).unwrap();
    t.clients[admin].mode.store(MODE_STALL, Ordering::Relaxed);

    let j4 = t.join(relay.addr, &code, "TimeoutJoiner");
    t.until(
        15,
        "Joiner restores via failover donor after timeout",
        |t| {
            t.clients[j4]
                .events
                .iter()
                .any(|e| matches!(e, SessionEvent::SnapshotRestored { .. }))
        },
    );
    t.assert_exact_hash_convergence(&[0, 1, 2, j4], 360);
}

#[test]
fn hidden_tab_seat_leave_and_empty_open_session_auto_close() {
    let rt = runtime();
    let relay = start_relay(&rt, "hidden-autoclose");
    // Fast 300 ms hidden-tab leave & 400 ms empty open-session auto-close for quick E2E test.
    relay.set_live_timings(1_800, 3_000, 15_000, 300);
    relay.set_open_session_empty_ttl_ms(400);
    let code = create_room(relay.addr);

    let mut t = LiveTable::new();
    t.start_open_session_with_three_players(relay.addr, &code);
    assert_eq!(relay.rooms(), (1, 1));

    // Client 1 hides its tab -> loses its seat after ~300 ms while remaining connected!
    let seat1 = t.clients[1].s.owned_seats()[0];
    t.clients[1].s.set_tab_hidden(true).unwrap();
    t.until(5, "hidden tab leaves seat automatically", |t| {
        t.clients[1].s.owned_seats().is_empty()
            && t.clients[0]
                .s
                .lockstep()
                .is_some_and(|l| !l.sim().seat_alive(seat1))
    });
    assert_eq!(t.clients[1].s.state(), &SessionState::Playing);

    // Everyone leaves -> open session auto-closes promptly so Fly Machine scales to zero!
    for c in &mut t.clients {
        c.s.leave();
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    while relay.rooms().0 != 0 {
        assert!(
            Instant::now() < deadline,
            "empty open session never auto-closed: {:?}",
            relay.rooms()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(relay.rooms(), (0, 0));
}

/// Regression helper (B5): Real-socket late join past the 256-frame channel cap catches up via
/// paged replay with ZERO channel overflows / `SessionEvent::Reconnecting` drops and converges
/// bit-for-bit.
fn assert_late_join_burst(workers: usize, wait_s: u64) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .enable_all()
        .build()
        .unwrap();
    let relay = start_relay(&rt, &format!("burst-w{workers}-{wait_s}s"));
    let addr = relay.addr;
    let code = create_room(addr);

    let mut t = LiveTable::new();
    t.start_open_session_with_three_players(addr, &code);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(wait_s) {
        t.step();
    }
    let room_tick = t.clients[0].s.lockstep().unwrap().sim().tick_count();
    if wait_s >= 10 {
        assert!(
            room_tick >= 600,
            "expected >= 300 bundles (>256 channel cap), got tick {room_tick}"
        );
    }

    let j = t.join(addr, &code, "LateBurst");
    t.until(15, "late joiner catches up past room_tick", |t| {
        t.clients[j]
            .s
            .lockstep()
            .is_some_and(|l| l.sim().tick_count() >= room_tick)
    });
    let reconnects = t.clients[j]
        .events
        .iter()
        .filter(|e| matches!(e, SessionEvent::Reconnecting))
        .count();
    assert_eq!(
        reconnects, 0,
        "workers={workers} wait={wait_s}s: joiner must never drop/reconnect on burst (events: {:?})",
        t.clients[j].events
    );
    assert_eq!(t.clients[j].s.state(), &SessionState::Playing);
    t.assert_exact_hash_convergence(&[0, 1, 2, j], room_tick + 120);
}

#[test]
fn late_join_burst_one_worker_12s_catches_up_without_reconnects() {
    assert_late_join_burst(1, 12);
}

#[test]
#[ignore = "extra multi-worker timing variant; 1-worker 12 s runs in default CI"]
fn late_join_burst_two_workers_12s_catches_up_without_reconnects() {
    assert_late_join_burst(2, 12);
}

#[test]
#[ignore = "short baseline timing variant; 1-worker 12 s runs in default CI"]
fn late_join_burst_one_worker_3s_catches_up_without_reconnects() {
    assert_late_join_burst(1, 3);
}

/// Hold back bulk delivery on a real WebSocket. Control messages, including
/// Welcome and the result, still pass through the normal relay queues.
struct WaitingForPages(relay::chan::ChanTransport);

impl Transport for WaitingForPages {
    fn send(&mut self, bytes: &[u8]) -> Result<(), net::SendError> {
        self.0.send(bytes)
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        self.0.poll()
    }
    fn close(&mut self) {
        self.0.close();
    }
    fn send_spare_capacity(&self) -> usize {
        0
    }
}

#[test]
fn a_trial_ending_during_reload_reaches_the_socket_without_a_world() {
    use axum::{Router, extract::ws::WebSocketUpgrade, routing::get};
    use proto::{RoomConfig, RoomKind};

    let rt = runtime();
    let (tx, rx) = std::sync::mpsc::channel();
    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let app = Router::new().route(
        "/ws",
        get(move |ws: WebSocketUpgrade| {
            let tx = tx.clone();
            async move {
                ws.on_upgrade(move |socket| async move {
                    let (transport, ends) = relay::chan::channel(Arc::default());
                    if tx.send(transport).is_ok() {
                        ends.run(socket).await;
                    }
                })
            }
        }),
    );
    rt.spawn(async move { axum::serve(listener, app).await.unwrap() });

    let code = RoomCode("ABC123".into());
    let mut serial = 0_u128;
    let mut host = net::RoomHost::<Box<dyn Transport>>::new(
        RoomConfig::new(code.clone(), RoomKind::Relay),
        Box::new(move || {
            serial += 1;
            serial.to_le_bytes()
        }),
    );
    let mut t = LiveTable::new();
    for name in ["Ada", "Bo", "Cy"] {
        t.join(addr, &code.0, name);
    }
    // The returning socket alone has no spare page budget. The other
    // clients must really reach Finished and vote via their own locksteps.
    let mut until = |table: &mut LiveTable, wait: bool, ready: &dyn Fn(&LiveTable) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(25);
        while !ready(table) {
            assert!(
                Instant::now() < deadline,
                "sessions: {:?}",
                table
                    .clients
                    .iter()
                    .map(|c| c.s.state())
                    .collect::<Vec<_>>()
            );
            table.step();
            for transport in rx.try_iter() {
                if wait {
                    host.accept(Box::new(WaitingForPages(transport))).unwrap();
                } else {
                    host.accept(Box::new(transport)).unwrap();
                }
            }
            host.pump(table.t0.elapsed().as_millis() as u64);
        }
    };
    until(&mut t, false, &|t| {
        t.clients
            .iter()
            .all(|c| c.s.lobby().is_some_and(|l| l.seats.len() == 3))
    });
    let admin = t.clients.iter().position(|c| c.s.is_admin()).unwrap();
    let cfg = MatchConfig {
        mode: MatchMode::Live,
        ..MatchConfig::duel()
    };
    t.clients[admin]
        .s
        .lobby_op(LobbyOp::SetConfig(cfg))
        .unwrap();
    t.clients[admin].s.set_level(vec![5; 1024]).unwrap();
    until(&mut t, false, &|t| {
        t.clients[admin]
            .s
            .lobby()
            .unwrap()
            .seats
            .iter()
            .all(|s| s.level_ack == proto::LevelAck::Ok)
    });
    for c in &mut t.clients {
        c.s.lobby_op(LobbyOp::SetReady(true)).unwrap();
    }
    until(&mut t, false, &|t| {
        t.clients[admin]
            .s
            .lobby()
            .unwrap()
            .seats
            .iter()
            .all(|s| s.ready)
    });
    t.clients[admin].s.lobby_op(LobbyOp::Start).unwrap();
    until(&mut t, false, &|t| {
        t.clients
            .iter()
            .all(|c| c.s.lockstep().is_some_and(|l| l.sim().tick_count() > 12))
    });

    let mut cfg = SessionConfig::new(code, "Cy", Role::Player, 77, TransportKind::Relay);
    cfg.token = t.clients[2].s.token().cloned();
    assert!(cfg.token.is_some());
    t.clients[2].s.leave();
    let url = format!("ws://{addr}/ws");
    t.clients[2].s = Session::new(
        cfg,
        Box::new(move || WsNative::connect(&url)),
        LiveTestFactory::with_mode(Arc::new(AtomicU8::new(MODE_HONEST))),
    );
    t.clients[2].events.clear();
    until(&mut t, true, &|t| {
        t.clients[2].s.state() == &SessionState::Playing
    });
    assert!(t.clients[2].s.lockstep().is_none());
    until(&mut t, true, &|t| {
        t.clients[2].s.state() == &SessionState::Ended
    });
    let outcome = t.clients[0].s.lockstep().unwrap().outcome().unwrap();
    assert_eq!(t.clients[1].s.lockstep().unwrap().outcome(), Some(outcome));
    assert!(t.clients[2].s.lockstep().is_none());
    assert!(
        t.clients[2]
            .events
            .contains(&SessionEvent::MatchEnded(outcome))
    );
}
