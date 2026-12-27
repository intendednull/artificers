//! Real-`Sim` + real `miniz_oxide` E2E integration tests for `Live-2 + Lab-2`:
//!
//! 1. 3 players run a live Open Sandbox session (`BUNDLE_TICKS = 2`) on the real `512×288`
//!    `drowned_apothecary` arena, mutate real terrain (`SandboxOp::Paint`), spawn real training
//!    dummies (`SandboxOp::SpawnDummy`), and cast real spells from shipped spellbooks.
//! 2. Seat 4 drops in mid-session via `miniz_oxide`-compressed `Sim::snapshot()` streamed in
//!    bounded `<= 60 KiB` chunks with 128-bit `BlobHash` checksum, strict raw inflate cap
//!    (`<= MAX_SNAPSHOT_RAW_BYTES`), Fable-approved `Sim::restore`, and tail bundle catch-up —
//!    converging to the **EXACT SAME `Sim::state_hash()`** as Seats 1–3!
//! 3. Seat 2 leaves (`LeaveSeat` -> `Ctl::SeatLeft`) and re-joins (`EnterSeat` -> `Ctl::SeatJoined`)
//!    with a different shipped spellbook, casts from the new book, and all 4 `Sim` instances stay
//!    bit-for-bit identical!
//! 4. Malicious Donor 1 injects a real `miniz_oxide` zlib zip-bomb (8 MiB of zeros deflated to
//!    ~8 KiB, passing the 1 MiB wire cap!) -> joiner's bounded `restore_open` rejects it cleanly
//!    with zero OOM, sends `SnapshotReject`, relay fails over to honest Donor 2, and Seat 4
//!    converges bit-for-bit!
//! 5. Real `MatchMode::Live` 2-player Live Trial match with `Sim::tick_multi` and 120-tick
//!    `LiveHash` cross-checks converges bit-for-bit!

use std::collections::BTreeMap;
use std::sync::Arc;

use content::snapshot::{self, SnapshotError};
use proto::{
    BlobHash, ClientMsg, ConnId, LobbyOp, Lockstep, LogEntry, MAX_SNAPSHOT_COMPRESSED_BYTES,
    MAX_SNAPSHOT_RAW_BYTES, Out, PROTO_VERSION, Role, RoomCode, RoomConfig, RoomCore, RoomKind,
    SNAPSHOT_CHUNK_BYTES, SeatId, SeatStart, ServerMsg,
};
use sim::{
    Act, MatId, MatchConfig, MatchMode, SandboxOp, Sim, Tables, TeamId, TickInput, TombstoneMask,
};

fn sandbox_cfg() -> MatchConfig {
    MatchConfig {
        mode: MatchMode::Sandbox,
        ..MatchConfig::duel()
    }
}

struct RealPeer {
    conn: ConnId,
    level: BlobHash,
    tables: Arc<Tables>,
    blobs: BTreeMap<BlobHash, Vec<u8>>,
    ls: Option<Lockstep<Sim>>,
    incoming: Option<IncomingSnap>,
    /// This fixture bypasses net::Session. Mirror its capture/release handshake
    /// for the three seated voters in the real open-session test.
    held_request: Option<(u32, u32)>,
    awaiting_snapshot: bool,
    malicious_zip_bomb: bool,
    rejected_transfers: Vec<u32>,
    restored_ticks: Vec<u32>,
}

struct IncomingSnap {
    transfer_id: u32,
    tick: u32,
    tail_from_seq: u32,
    total_len: u32,
    expected_hash: BlobHash,
    expected_state_hash: Option<u64>,
    buf: Vec<u8>,
}

impl RealPeer {
    fn new(conn: ConnId, tables: Arc<Tables>, blobs: BTreeMap<BlobHash, Vec<u8>>) -> Self {
        let level = *blobs.keys().next().expect("fixture provides the arena");
        Self {
            conn,
            level,
            tables,
            blobs,
            ls: None,
            incoming: None,
            held_request: None,
            awaiting_snapshot: false,
            malicious_zip_bomb: false,
            rejected_transfers: Vec::new(),
            restored_ticks: Vec::new(),
        }
    }

    fn on_server(&mut self, msg: ServerMsg, out: &mut Vec<(ConnId, ClientMsg)>) {
        match msg {
            ServerMsg::Blob { hash, bytes, .. } => {
                self.blobs
                    .entry(hash)
                    .or_default()
                    .extend_from_slice(&bytes);
            }
            ServerMsg::SnapshotPending { .. } => {
                self.awaiting_snapshot = true;
                self.incoming = None;
            }
            ServerMsg::SnapshotWanted { transfer_id, tick } => {
                if self.held_request == Some((transfer_id, tick)) {
                    self.held_request = None;
                } else if let Some(ls) = &mut self.ls {
                    ls.request_donation(transfer_id, tick);
                    if ls.sim().is_open_sandbox() {
                        self.held_request = Some((transfer_id, tick));
                    }
                }
            }
            ServerMsg::SnapshotAbort { transfer_id } => {
                if self.held_request.is_some_and(|(id, _)| id == transfer_id) {
                    self.held_request = None;
                }
                if self
                    .incoming
                    .as_ref()
                    .is_some_and(|s| s.transfer_id == transfer_id)
                {
                    self.incoming = None;
                }
                if let Some(ls) = &mut self.ls {
                    ls.cancel_donation(transfer_id);
                }
            }
            ServerMsg::SnapshotBegin {
                transfer_id,
                tick,
                tail_from_seq,
                total_len,
                hash,
                state_hash,
                ..
            } => {
                assert!(
                    state_hash.is_some(),
                    "three voters must corroborate the donor"
                );
                if total_len == 0 || total_len as usize > MAX_SNAPSHOT_COMPRESSED_BYTES {
                    self.rejected_transfers.push(transfer_id);
                    out.push((self.conn, ClientMsg::SnapshotReject { transfer_id }));
                    return;
                }
                self.incoming = Some(IncomingSnap {
                    transfer_id,
                    tick,
                    tail_from_seq,
                    total_len,
                    expected_hash: hash,
                    expected_state_hash: state_hash,
                    buf: Vec::new(),
                });
            }
            ServerMsg::SnapshotChunk {
                transfer_id,
                offset,
                bytes,
            } => {
                let Some(snap) = &mut self.incoming else {
                    return;
                };
                if snap.transfer_id != transfer_id || offset as usize != snap.buf.len() {
                    self.incoming = None;
                    self.rejected_transfers.push(transfer_id);
                    out.push((self.conn, ClientMsg::SnapshotReject { transfer_id }));
                    return;
                }
                snap.buf.extend_from_slice(&bytes);
                if snap.buf.len() < snap.total_len as usize {
                    return;
                }
                let snap = self.incoming.take().unwrap();
                let reject = |peer: &mut Self, out: &mut Vec<(ConnId, ClientMsg)>| {
                    peer.awaiting_snapshot = true;
                    peer.rejected_transfers.push(snap.transfer_id);
                    out.push((
                        peer.conn,
                        ClientMsg::SnapshotReject {
                            transfer_id: snap.transfer_id,
                        },
                    ));
                };
                if BlobHash::of(&snap.buf) != snap.expected_hash {
                    return reject(self, out);
                }
                let mut sim = match snapshot::restore_open(
                    Arc::clone(&self.tables),
                    &snap.buf,
                    self.level,
                    content::MAP_SIZE_SMALL,
                ) {
                    Ok(world) => world,
                    Err(err) => {
                        // A broken header would miss the actual inflation limit.
                        assert_eq!(err, SnapshotError::RawSize);
                        return reject(self, out);
                    }
                };
                if sim.tick_count() != snap.tick {
                    return reject(self, out);
                }
                if snap
                    .expected_state_hash
                    .is_some_and(|expected| sim.state_hash() != expected)
                {
                    return reject(self, out);
                }
                self.ls = Some(Lockstep::from_snapshot(sim, snap.tail_from_seq, Vec::new()));
                self.awaiting_snapshot = false;
                self.restored_ticks.push(snap.tick);
            }
            ServerMsg::Log { seq, entry } => {
                if let LogEntry::OpenStart { start, .. } = entry {
                    self.held_request = None;
                    let init = content::resolve_open_sandbox(&start, &self.blobs, &self.tables)
                        .expect("resolve open start");
                    let sim = Sim::new_open_sandbox(Arc::clone(&self.tables), &init)
                        .expect("open sandbox");
                    self.ls = Some(Lockstep::new(sim, seq, Vec::new()));
                    self.awaiting_snapshot = false;
                    return;
                }
                if self.awaiting_snapshot {
                    return;
                }
                match (&mut self.ls, entry) {
                    (None, LogEntry::Start(start)) => {
                        let init = content::resolve(&start, &self.blobs, &self.tables)
                            .expect("resolve live start");
                        let sim = Sim::new(Arc::clone(&self.tables), &init).expect("Sim::new");
                        self.ls = Some(Lockstep::new(sim, seq, Vec::new()));
                    }
                    (Some(ls), entry) => ls.on_log(seq, entry).expect("on_log"),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn advance_and_flush(&mut self, out: &mut Vec<(ConnId, ClientMsg)>) {
        let Some(ls) = &mut self.ls else {
            return;
        };
        let mut ev = Vec::new();
        let advanced = ls.advance(256, &mut ev);
        if advanced > 0
            && self.conn == ConnId(1)
            && ls.sim().is_open_sandbox()
            && ls.sim().tick_count().is_multiple_of(120)
        {
            let n = snapshot::encode_open(ls.sim(), self.level).unwrap().len();
            eprintln!("open sample tick={} bytes={n}", ls.sim().tick_count());
        }
        let mut msgs = Vec::new();
        ls.drain_outgoing(&mut msgs);
        out.extend(msgs.into_iter().map(|m| (self.conn, m)));
        if self.held_request.is_some() {
            return;
        }
        if let Some((transfer_id, tick, sim_clone)) = ls.take_ready_donation() {
            let compressed = if self.malicious_zip_bomb {
                // Real miniz_oxide deflate zip-bomb: 8 MiB of zeros -> ~8 KiB compressed!
                let bomb_raw = vec![0u8; 8 * 1024 * 1024];
                // Wrap the raw deflate fixture in zlib. Adler-32 of N zeros has
                // low half 1 and high half N modulo 65521.
                let mut z = vec![0x78, 0xda];
                z.extend(content::pixel::encode_deflate(&bomb_raw));
                let checksum = ((bomb_raw.len() as u32 % 65521) << 16) | 1;
                z.extend_from_slice(&checksum.to_be_bytes());
                assert!(
                    z.len() < 32 * 1024,
                    "zip-bomb should easily fit under 1 MiB wire cap (got {} B)",
                    z.len()
                );
                z
            } else {
                let z = snapshot::encode_open(&sim_clone, self.level).expect("encode donor");
                eprintln!("donation bytes={}", z.len());
                assert!(
                    z.len() <= MAX_SNAPSHOT_COMPRESSED_BYTES,
                    "compressed S-map snapshot {} B must fit <= 1 MiB",
                    z.len()
                );
                z
            };
            let hash = BlobHash::of(&compressed);
            out.push((
                self.conn,
                ClientMsg::SnapshotBegin {
                    transfer_id,
                    tick,
                    total_len: compressed.len() as u32,
                    hash,
                },
            ));
            let mut offset = 0u32;
            for chunk in compressed.chunks(SNAPSHOT_CHUNK_BYTES) {
                out.push((
                    self.conn,
                    ClientMsg::SnapshotChunk {
                        transfer_id,
                        offset,
                        bytes: chunk.to_vec(),
                    },
                ));
                offset += chunk.len() as u32;
            }
        }
    }
}

fn deliver_all(room: &mut RoomCore, peers: &mut [RealPeer], now: u64, initial: Vec<Out>) {
    let mut queue = initial;
    let mut fresh_n = 10u8;
    for _ in 0..32 {
        let mut next_client_msgs = Vec::new();
        for o in queue.drain(..) {
            if let Out::Send(to, msg) = o
                && let Some(p) = peers.iter_mut().find(|p| p.conn == to)
            {
                p.on_server(msg, &mut next_client_msgs);
            }
        }
        for p in peers.iter_mut() {
            p.advance_and_flush(&mut next_client_msgs);
        }
        if next_client_msgs.is_empty() {
            break;
        }
        for (from, msg) in next_client_msgs {
            fresh_n = fresh_n.wrapping_add(1);
            queue.extend(room.handle(now, from, msg, [fresh_n; 16]));
        }
    }
}

#[test]
fn real_sim_open_session_donor_snapshot_zip_bomb_failover_and_book_swap_converge_bit_for_bit() {
    assert_eq!(
        proto::room::MAX_OPEN_SKIN_BYTES,
        content::skin::SKIN_BLOB_MAX
    );
    // Open-session history also uses the minimum raw artwork size to bound
    // the record count independently of the total payload bytes.
    assert_eq!(
        content::skin::Slot::ALL
            .into_iter()
            .map(|slot| slot.pixels())
            .sum::<usize>(),
        512
    );
    assert_eq!(
        snapshot::MAX_COMPRESSED_BYTES,
        MAX_SNAPSHOT_COMPRESSED_BYTES
    );
    assert_eq!(snapshot::MAX_RAW_BYTES, MAX_SNAPSHOT_RAW_BYTES);
    let (tables, books) = harness::play::content().expect("builtin content");
    assert!(books.len() >= 2, "need at least 2 shipped spellbooks");
    let levels = content::builtin::levels().expect("builtin levels");
    let (_, level) = levels
        .iter()
        .find(|(id, _)| *id == "drowned_apothecary")
        .unwrap_or(&levels[0]);
    let level_blob = level.to_blob().expect("level blob");
    let level_hash = BlobHash::of(&level_blob);
    let sim_id = sim::sim_id(tables.content_hash);

    let mut blobs = BTreeMap::new();
    blobs.insert(level_hash, level_blob);

    let cfg = RoomConfig::new(RoomCode("REALS2".into()), RoomKind::Relay);
    let mut room = RoomCore::new(cfg);

    let mut peers = vec![
        RealPeer::new(ConnId(1), Arc::clone(&tables), blobs.clone()),
        RealPeer::new(ConnId(2), Arc::clone(&tables), blobs.clone()),
        RealPeer::new(ConnId(3), Arc::clone(&tables), blobs.clone()),
    ];
    let mut now = 0u64;
    for (i, name) in ["Ada", "Bo", "Cy"].iter().enumerate() {
        let outs = room.handle(
            now,
            peers[i].conn,
            ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id,
                room: RoomCode("REALS2".into()),
                token: None,
                name: (*name).into(),
                role: Role::Player,
                resume_seq: None,
            },
            [i as u8 + 1; 16],
        );
        deliver_all(&mut room, &mut peers, now, outs);
        let outs = room.handle(
            now,
            peers[i].conn,
            ClientMsg::Lobby(LobbyOp::SetSpellbook {
                seat: SeatId(i as u8),
                spellbook: books[i % books.len()].clone(),
            }),
            [i as u8 + 10; 16],
        );
        deliver_all(&mut room, &mut peers, now, outs);
    }
    let outs = room.handle(
        now,
        ConnId(1),
        ClientMsg::Lobby(LobbyOp::SetConfig(sandbox_cfg())),
        [20; 16],
    );
    deliver_all(&mut room, &mut peers, now, outs);
    let outs = room.handle(
        now,
        ConnId(1),
        ClientMsg::Lobby(LobbyOp::SetLevel(level_hash)),
        [21; 16],
    );
    deliver_all(&mut room, &mut peers, now, outs);
    let outs = room.handle(
        now,
        ConnId(1),
        ClientMsg::Lobby(LobbyOp::BlobOk(level_hash)),
        [22; 16],
    );
    deliver_all(&mut room, &mut peers, now, outs);
    let outs = room.handle(
        now,
        ConnId(1),
        ClientMsg::Lobby(LobbyOp::StartOpenSession),
        [23; 16],
    );
    deliver_all(&mut room, &mut peers, now, outs);

    for (i, p) in peers.iter_mut().enumerate() {
        let ls = p.ls.as_mut().expect("open session started");
        ls.set_local_seats(vec![SeatId(i as u8)]);
        assert!(ls.sim().is_open_sandbox());
    }

    // Mutate real terrain (Paint with Sand/Water), spawn real dummies, and cast a real spell!
    let sand_id = tables
        .materials
        .iter()
        .position(|m| m.name == "Sand")
        .map(|i| MatId(i as u8))
        .unwrap_or(MatId(1));
    let mut init_msgs = Vec::new();
    for (i, p) in peers.iter_mut().enumerate() {
        let seat = SeatId(i as u8);
        let ls = p.ls.as_mut().unwrap();
        ls.push_live_input(
            seat,
            TickInput {
                buttons: 0,
                aim: 8192,
                act: Some(Act::Sandbox(SandboxOp::Paint {
                    x: 120 + (i as u16) * 40,
                    y: 120,
                    radius: 8,
                    mat: sand_id,
                })),
            },
        );
        ls.push_live_input(
            seat,
            TickInput {
                buttons: 0,
                aim: 8192,
                act: Some(Act::Sandbox(SandboxOp::SpawnDummy {
                    x: 200 + (i as u16) * 30,
                    y: 140,
                })),
            },
        );
        ls.push_live_input(
            seat,
            TickInput {
                buttons: 0,
                aim: 6000,
                act: Some(Act::Cast { slot: 0, power: 70 }),
            },
        );
        ls.flush_live_inputs();
        p.advance_and_flush(&mut init_msgs);
    }
    for (from, m) in init_msgs {
        let outs = room.handle(now, from, m, [30; 16]);
        deliver_all(&mut room, &mut peers, now, outs);
    }

    // Cross the production log fast-forward limit, with normal heartbeats and votes.
    for _ in 0..900 {
        now += 34;
        let outs = room.tick(now);
        deliver_all(&mut room, &mut peers, now, outs);
    }
    let at_join = peers[0].ls.as_ref().unwrap().sim().tick_count();
    assert!(at_join >= proto::FAST_FORWARD_LOG_TICKS);
    let first_checkpoint =
        (at_join / proto::LIVE_HASH_INTERVAL_TICKS + 1) * proto::LIVE_HASH_INTERVAL_TICKS;
    assert!(
        peers[0].ls.as_ref().unwrap().sim().artificers().len() >= 6,
        "3 seated artificers + 3 spawned dummies"
    );

    // Make Admin (ConnId(1)) a MALICIOUS REAL ZIP-BOMB DONOR (8 MiB zeros -> ~8 KiB deflate)!
    peers[0].malicious_zip_bomb = true;

    // Seat 4 drops in mid-session!
    peers.push(RealPeer::new(ConnId(4), Arc::clone(&tables), blobs.clone()));
    let outs = room.handle(
        now,
        ConnId(4),
        ClientMsg::Hello {
            proto: PROTO_VERSION,
            sim_id,
            room: RoomCode("REALS2".into()),
            token: None,
            name: "Dee".into(),
            role: Role::Player,
            resume_seq: None,
        },
        [40; 16],
    );
    deliver_all(&mut room, &mut peers, now, outs);

    // The admin sends a corrupt snapshot at the first checkpoint. The next donor
    // releases its own capture only after a new quorum on the following checkpoint.
    for _ in 0..140 {
        now += 34;
        let outs = room.tick(now);
        deliver_all(&mut room, &mut peers, now, outs);
        if !peers[3].restored_ticks.is_empty() {
            break;
        }
    }
    assert!(
        !peers[3].rejected_transfers.is_empty(),
        "Seat 4 must reject malicious miniz_oxide zip-bomb from Donor 1"
    );
    assert_eq!(
        peers[3].restored_ticks,
        vec![first_checkpoint + proto::LIVE_HASH_INTERVAL_TICKS],
        "Seat 4 must fail over to honest Donor 2 at the next checkpoint"
    );

    // Step 10 more bundles so all 4 real Sims are caught up and compare exact state_hash()!
    for _ in 0..10 {
        now += 34;
        let outs = room.tick(now);
        deliver_all(&mut room, &mut peers, now, outs);
    }
    let h0 = peers[0].ls.as_mut().unwrap().sim_mut().state_hash();
    let proto::RoomPhase::Live { tick, .. } = room.phase() else {
        panic!("open room should still be running")
    };
    assert!(tick >= peers[3].restored_ticks[0] + 20);
    for (i, p) in peers.iter_mut().enumerate() {
        let ls = p.ls.as_mut().unwrap();
        assert_eq!(ls.sim().tick_count(), tick, "peer {i} tick");
        assert_eq!(
            ls.sim_mut().state_hash(),
            h0,
            "peer {i} diverged after real-Sim donor snapshot join + tail catch-up!"
        );
    }

    // Seat 4 enters live seat 3 dynamically (`EnterSeat` -> `Ctl::SeatJoined`).
    let outs = room.handle(
        now,
        ConnId(4),
        ClientMsg::EnterSeat {
            start: Box::new(SeatStart {
                team: TeamId(3),
                artificers: 1,
                spellbook: books[3 % books.len()].clone(),
                tombstone: TombstoneMask::SOLID,
                skin: None,
            }),
            at: Some((260, 120)),
        },
        [41; 16],
    );
    deliver_all(&mut room, &mut peers, now, outs);
    peers[3]
        .ls
        .as_mut()
        .unwrap()
        .set_local_seats(vec![SeatId(3)]);

    // Seat 2 (ConnId(2), SeatId(1)) leaves (`LeaveSeat`) and re-joins (`EnterSeat`) with a
    // DIFFERENT shipped spellbook (`books[0]` vs `books[1]`)!
    let alt_book = books[0].clone();
    let outs = room.handle(now, ConnId(2), ClientMsg::LeaveSeat(SeatId(1)), [42; 16]);
    deliver_all(&mut room, &mut peers, now, outs);
    let outs = room.handle(
        now,
        ConnId(2),
        ClientMsg::EnterSeat {
            start: Box::new(SeatStart {
                team: TeamId(1),
                artificers: 1,
                spellbook: alt_book,
                tombstone: TombstoneMask::SOLID,
                skin: None,
            }),
            at: Some((180, 120)),
        },
        [43; 16],
    );
    deliver_all(&mut room, &mut peers, now, outs);

    // Seat 2 casts from its new spellbook & Seat 4 casts too; advance 30 more bundles (60 ticks).
    let mut cast_msgs = Vec::new();
    for &(peer_idx, seat) in &[(1usize, SeatId(1)), (3usize, SeatId(3))] {
        let ls = peers[peer_idx].ls.as_mut().unwrap();
        ls.push_live_input(
            seat,
            TickInput {
                buttons: sim::buttons::RIGHT,
                aim: 5000,
                act: Some(Act::Cast { slot: 0, power: 85 }),
            },
        );
        ls.flush_live_inputs();
        peers[peer_idx].advance_and_flush(&mut cast_msgs);
    }
    for (from, m) in cast_msgs {
        let outs = room.handle(now, from, m, [44; 16]);
        deliver_all(&mut room, &mut peers, now, outs);
    }
    for _ in 0..30 {
        now += 34;
        let outs = room.tick(now);
        deliver_all(&mut room, &mut peers, now, outs);
    }

    // ALL 4 real `sim::Sim` peers MUST have the EXACT SAME `state_hash()`!
    let final_h0 = peers[0].ls.as_mut().unwrap().sim_mut().state_hash();
    let final_tick = peers[0].ls.as_ref().unwrap().sim().tick_count();
    for (i, p) in peers.iter_mut().enumerate() {
        let ls = p.ls.as_mut().unwrap();
        assert_eq!(ls.sim().tick_count(), final_tick);
        assert_eq!(
            ls.sim_mut().state_hash(),
            final_h0,
            "peer {i} diverged after Seat 4 join + Seat 2 leave/rejoin book swap!"
        );
    }
}

#[test]
fn real_sim_live_trial_two_players_converge_with_periodic_live_hashes() {
    let (tables, books) = harness::play::content().expect("builtin content");
    let levels = content::builtin::levels().expect("builtin levels");
    let (_, level) = levels
        .iter()
        .find(|(id, _)| *id == "drowned_apothecary")
        .unwrap_or(&levels[0]);
    let level_blob = level.to_blob().expect("level blob");
    let level_hash = BlobHash::of(&level_blob);
    let sim_id = sim::sim_id(tables.content_hash);
    let mut blobs = BTreeMap::new();
    blobs.insert(level_hash, level_blob);

    let mut cfg = RoomConfig::new(RoomCode("LIVET1".into()), RoomKind::Relay);
    cfg.leave_grace_ms = 600_000;
    let mut room = RoomCore::new(cfg);
    let mut peers = vec![
        RealPeer::new(ConnId(1), Arc::clone(&tables), blobs.clone()),
        RealPeer::new(ConnId(2), Arc::clone(&tables), blobs),
    ];

    let mut now = 0u64;
    for (i, name) in ["Ada", "Bo"].iter().enumerate() {
        let outs = room.handle(
            now,
            peers[i].conn,
            ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id,
                room: RoomCode("LIVET1".into()),
                token: None,
                name: (*name).into(),
                role: Role::Player,
                resume_seq: None,
            },
            [i as u8 + 1; 16],
        );
        deliver_all(&mut room, &mut peers, now, outs);
        let outs = room.handle(
            now,
            peers[i].conn,
            ClientMsg::Lobby(LobbyOp::SetSpellbook {
                seat: SeatId(i as u8),
                spellbook: books[i % books.len()].clone(),
            }),
            [i as u8 + 5; 16],
        );
        deliver_all(&mut room, &mut peers, now, outs);
    }
    let mut live_cfg = MatchConfig::duel();
    live_cfg.mode = MatchMode::Live;
    for (c, op) in [
        (ConnId(1), LobbyOp::SetConfig(live_cfg)),
        (ConnId(1), LobbyOp::SetLevel(level_hash)),
        (ConnId(1), LobbyOp::BlobOk(level_hash)),
        (ConnId(2), LobbyOp::BlobOk(level_hash)),
        (ConnId(1), LobbyOp::SetReady(true)),
        (ConnId(2), LobbyOp::SetReady(true)),
        (ConnId(1), LobbyOp::Start),
    ] {
        let outs = room.handle(now, c, ClientMsg::Lobby(op), [19; 16]);
        deliver_all(&mut room, &mut peers, now, outs);
    }
    for (i, p) in peers.iter_mut().enumerate() {
        let ls = p.ls.as_mut().expect("Live Trial started");
        ls.set_local_seats(vec![SeatId(i as u8)]);
        assert!(ls.is_live());
    }

    // Play 240 ticks (2 LiveHash cross-checks at ticks 120 and 240) with simultaneous movement/casts.
    for step in 0..120 {
        if step % 15 == 0 {
            let mut msgs = Vec::new();
            for (i, p) in peers.iter_mut().enumerate() {
                let ls = p.ls.as_mut().unwrap();
                ls.push_live_input(
                    SeatId(i as u8),
                    TickInput {
                        buttons: if i == 0 {
                            sim::buttons::RIGHT
                        } else {
                            sim::buttons::LEFT
                        },
                        aim: if i == 0 { 4000 } else { 28000 },
                        act: Some(Act::Cast { slot: 0, power: 75 }),
                    },
                );
                ls.flush_live_inputs();
                p.advance_and_flush(&mut msgs);
            }
            for (from, m) in msgs {
                let outs = room.handle(now, from, m, [50; 16]);
                deliver_all(&mut room, &mut peers, now, outs);
            }
        }
        now += 34;
        let outs = room.tick(now);
        deliver_all(&mut room, &mut peers, now, outs);
    }

    assert!(room.desyncs().is_empty(), "zero desyncs in Live Trial");
    let h0 = peers[0].ls.as_mut().unwrap().sim_mut().state_hash();
    let h1 = peers[1].ls.as_mut().unwrap().sim_mut().state_hash();
    assert_eq!(h0, h1, "Live Trial peers must be bit-for-bit identical");
    assert_eq!(
        peers[0].ls.as_ref().unwrap().live_hash_trail(),
        peers[1].ls.as_ref().unwrap().live_hash_trail()
    );
    assert!(peers[0].ls.as_ref().unwrap().live_hash_trail().len() >= 2);
}

/// Live Trial end to end over the sequencer (Live-3/Live-4): three peers, each driving its own
/// seat with the reactive bot through `LiveInput`, play a whole match with lives and respawns.
/// Every peer must agree on every 120-tick hash, the room must record no desync, and the match
/// must end with an outcome well before Sudden Death runs out the clock.
#[test]
fn real_sim_live_trial_reactive_bots_play_a_whole_match_over_the_sequencer() {
    let (tables, books) = harness::play::content().expect("builtin content");
    let levels = content::builtin::levels().expect("builtin levels");
    let (_, level) = levels
        .iter()
        .find(|(id, _)| *id == "drowned_apothecary")
        .unwrap_or(&levels[0]);
    let level_blob = level.to_blob().expect("level blob");
    let level_hash = BlobHash::of(&level_blob);
    let sim_id = sim::sim_id(tables.content_hash);
    let mut blobs = BTreeMap::new();
    blobs.insert(level_hash, level_blob);

    let mut cfg = RoomConfig::new(RoomCode("LIVEBOT".into()), RoomKind::Relay);
    cfg.leave_grace_ms = 600_000;
    let mut room = RoomCore::new(cfg);
    const SEATS: usize = 3;
    let mut peers: Vec<RealPeer> = (0..SEATS)
        .map(|i| RealPeer::new(ConnId(i as u16 + 1), Arc::clone(&tables), blobs.clone()))
        .collect();
    let mut now = 0u64;
    for i in 0..SEATS {
        let outs = room.handle(
            now,
            peers[i].conn,
            ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id,
                room: RoomCode("LIVEBOT".into()),
                token: None,
                name: format!("Bot{i}"),
                role: Role::Player,
                resume_seq: None,
            },
            [i as u8 + 1; 16],
        );
        deliver_all(&mut room, &mut peers, now, outs);
        let outs = room.handle(
            now,
            peers[i].conn,
            ClientMsg::Lobby(LobbyOp::SetSpellbook {
                seat: SeatId(i as u8),
                spellbook: books[i % books.len()].clone(),
            }),
            [i as u8 + 9; 16],
        );
        deliver_all(&mut room, &mut peers, now, outs);
    }
    let mut live_cfg = MatchConfig::duel();
    live_cfg.mode = MatchMode::Live;
    let mut ops = vec![
        (ConnId(1), LobbyOp::SetConfig(live_cfg)),
        (ConnId(1), LobbyOp::SetLevel(level_hash)),
    ];
    for i in 0..SEATS {
        ops.push((ConnId(i as u16 + 1), LobbyOp::BlobOk(level_hash)));
        ops.push((ConnId(i as u16 + 1), LobbyOp::SetReady(true)));
    }
    ops.push((ConnId(1), LobbyOp::Start));
    for (c, op) in ops {
        let outs = room.handle(now, c, ClientMsg::Lobby(op), [29; 16]);
        deliver_all(&mut room, &mut peers, now, outs);
    }
    let info = agent::MatchInfo {
        seed: 0,
        config: live_cfg_for_info(),
        seats: (0..SEATS)
            .map(|i| agent::SeatInfo {
                team: TeamId(i as u8),
                spellbook: books[i % books.len()].clone(),
            })
            .collect(),
    };
    let mut bots: Vec<agent::LiveBot> = (0..SEATS)
        .map(|i| agent::LiveBot::new(agent::BotKind::Tactical, SeatId(i as u8)))
        .collect();
    for (i, p) in peers.iter_mut().enumerate() {
        let ls = p.ls.as_mut().unwrap();
        ls.set_local_seats(vec![SeatId(i as u8)]);
        assert!(ls.is_live());
    }

    let mut ended = false;
    // Six minutes of wall clock at most, two ticks per 33 ms step.
    for _ in 0..(6 * 60 * 30) {
        let mut msgs = Vec::new();
        for (i, p) in peers.iter_mut().enumerate() {
            let ls = p.ls.as_mut().unwrap();
            for _ in 0..2 {
                let input = bots[i].input(ls.sim(), &info);
                ls.push_live_input(SeatId(i as u8), input);
            }
            ls.flush_live_inputs();
            p.advance_and_flush(&mut msgs);
        }
        for (from, m) in msgs {
            let outs = room.handle(now, from, m, [51; 16]);
            deliver_all(&mut room, &mut peers, now, outs);
        }
        now += 33;
        let outs = room.tick(now);
        deliver_all(&mut room, &mut peers, now, outs);
        if peers.iter().all(|p| {
            matches!(
                p.ls.as_ref().unwrap().sim().needs(),
                sim::Needs::Finished(_)
            )
        }) {
            ended = true;
            break;
        }
    }

    assert!(room.desyncs().is_empty(), "no desync in a whole Live Trial");
    assert!(ended, "the match ends with an outcome");
    // Lives were spent and respawns happened: every losing Artificer used all four lives.
    let sim0 = peers[0].ls.as_ref().unwrap().sim();
    let lives: Vec<u8> = sim0
        .artificers()
        .iter()
        .map(|w| sim0.live_life(w.id).unwrap().lives)
        .collect();
    let lost: u32 = lives
        .iter()
        .map(|&l| u32::from(sim::LIVE_TRIAL_LIVES - l))
        .sum();
    assert!(
        lost >= (SEATS as u32 - 1) * u32::from(sim::LIVE_TRIAL_LIVES),
        "lives left {lives:?}"
    );
    assert_eq!(lives.iter().filter(|&&l| l > 0).count(), 1, "one survivor");
    let trail0 = peers[0].ls.as_ref().unwrap().live_hash_trail().to_vec();
    assert!(trail0.len() >= 10, "hash checkpoints: {}", trail0.len());
    let h0 = peers[0].ls.as_mut().unwrap().sim_mut().state_hash();
    for (i, p) in peers.iter_mut().enumerate() {
        let ls = p.ls.as_mut().unwrap();
        assert_eq!(
            ls.live_hash_trail(),
            trail0.as_slice(),
            "peer {i} hash trail"
        );
        assert_eq!(ls.sim_mut().state_hash(), h0, "peer {i} final state");
    }
}

fn live_cfg_for_info() -> MatchConfig {
    MatchConfig {
        mode: MatchMode::Live,
        ..MatchConfig::duel()
    }
}
