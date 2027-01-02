//! [`RoomHost`]: serves one `proto::RoomCore` over any set of [`Transport`]s.
//!
//! The host owns the clock: [`RoomHost::pump`] takes `now` (ms) and is called once per frame
//! (P2P host tab, local hot-seat) or per wakeup (relay). Frames are decoded with the size caps
//! of tech §4.3; outputs are encoded and sent; `Out::Close` closes the transport.

use proto::{ConnId, Out, RoomConfig, RoomCore, ServerMsg, encode};

use crate::{Transport, TransportEvent};

/// Messages read per connection per pump, so one chatty peer cannot starve the others.
const READS_PER_PUMP: usize = 256;
/// Shared space that viewers leave to players.
const VIEWER_RESERVE: usize = 512 << 10;

fn fullest(waiting: &[(ConnId, Option<usize>)]) -> Option<ConnId> {
    let mut most = 0;
    let mut oldest = None;
    for &(id, origin) in waiting {
        let count = if origin.is_some() {
            waiting.iter().filter(|(_, g)| *g == origin).count()
        } else {
            1
        };
        if count > most {
            oldest = Some(id);
            most = count;
        }
    }
    oldest
}

pub struct RoomHost<T> {
    room: RoomCore,
    /// Fresh random bytes for every message (seat tokens, seeds): the OS generator on the
    /// relay, `crypto.getRandomValues` in a tab, a counter in tests.
    entropy: Box<dyn FnMut() -> [u8; 16]>,
    /// Open connections, ascending by id.
    conns: Vec<(ConnId, T)>,
    next_id: u16,
    opening: Vec<ConnId>,
    /// The host is shutting down (relay `SIGTERM`): every connection, including ones welcomed
    /// later, is told `Draining`; the room runs to completion.
    draining: bool,
}

impl<T: Transport> RoomHost<T> {
    pub fn new(cfg: RoomConfig, entropy: Box<dyn FnMut() -> [u8; 16]>) -> RoomHost<T> {
        RoomHost::from_room(RoomCore::new(cfg), entropy)
    }

    /// Serves an existing room (for example, one rebuilt via [`RoomCore::import`]).
    pub fn from_room(room: RoomCore, entropy: Box<dyn FnMut() -> [u8; 16]>) -> RoomHost<T> {
        RoomHost {
            room,
            entropy,
            conns: Vec::new(),
            next_id: 1,
            opening: Vec::new(),
            draining: false,
        }
    }

    pub fn set_watch_key(&mut self, ticket: &proto::WatchTicket, key: proto::WatchKey) -> u16 {
        if self.draining {
            return 503;
        }
        self.room.set_watch_key(ticket, key)
    }
    pub fn room(&self) -> &RoomCore {
        &self.room
    }

    /// The Live Trial that has ended since the last call, counted without anybody's name.
    pub fn take_finished_trial(&mut self) -> Option<proto::TrialReport> {
        self.room.take_finished_trial()
    }

    /// What the log of a turn-based match may use ([`RoomCore::turn_bytes`]).
    pub fn set_turn_log_limit(&mut self, limit: usize) {
        self.room.set_turn_log_limit(limit);
    }

    /// Open connections.
    pub fn connections(&self) -> usize {
        self.conns.len()
    }

    /// Enters draining (tech §4.5 deploys): sends `ServerMsg::Draining` to every connection now
    /// and after every later `Welcome`. Idempotent.
    pub fn set_draining(&mut self, now: u64) {
        if self.draining {
            return;
        }
        self.draining = true;
        let outs = self
            .conns
            .iter()
            .map(|(id, _)| Out::Send(*id, ServerMsg::Draining))
            .collect();
        self.deliver(now, outs);
    }

    pub fn draining(&self) -> bool {
        self.draining
    }

    /// Closes every connection without telling the room (the host itself is going away: the
    /// P2P host tab's `pagehide`). Peers see their transport close at once.
    pub fn close_all(&mut self) {
        for (_, t) in &mut self.conns {
            t.close();
        }
        self.conns.clear();
    }

    /// Waiting ids are in arrival order. Only comparable origins are
    /// grouped. Equal counts therefore keep the oldest candidate.
    fn make_room(&mut self, asked_only: bool) -> Option<()> {
        let eligible: Vec<_> = self
            .opening
            .iter()
            .filter_map(|&id| {
                if !(self.room.asked(id) || !asked_only && self.room.opening(id)) {
                    return None;
                }
                let (_, t) = self.conns.iter().find(|(c, _)| *c == id)?;
                Some((id, t.origin()))
            })
            .collect();
        let id = fullest(&eligible)?;
        let i = self.conns.binary_search_by_key(&id, |(c, _)| *c).ok()?;
        self.opening.retain(|c| *c != id);
        let (_, mut t) = self.conns.remove(i);
        if self.room.cancel_request(id) {
            let _ = t.send(&encode(&ServerMsg::Error {
                code: proto::ErrorCode::RateLimited,
            }));
        }
        t.close();
        Some(())
    }
    pub fn has_opening(&self) -> bool {
        self.conns.iter().any(|(id, _)| self.room.opening(*id))
    }

    /// Uses a fresh id, skipping open transports and any retained room references.
    pub fn accept(&mut self, transport: T) -> Option<ConnId> {
        self.opening.retain(|id| {
            self.conns.binary_search_by_key(id, |(c, _)| *c).is_ok()
                && !self.room.references_connection(*id)
        });
        if self.conns.len() >= 32 {
            self.make_room(false)?;
        }
        for _ in 0..u16::MAX {
            let id = ConnId(self.next_id);
            self.next_id = self.next_id.wrapping_add(1).max(1);
            if let Err(i) = self.conns.binary_search_by_key(&id, |(c, _)| *c)
                && !self.room.references_connection(id)
            {
                self.conns.insert(i, (id, transport));
                self.opening.push(id);
                return Some(id);
            }
        }
        None
    }

    pub fn pump(&mut self, now: u64) {
        self.pump_with_limits(
            now,
            proto::room::MAX_ROOM_BLOB_BYTES,
            proto::MAX_SNAPSHOT_COMPRESSED_BYTES,
        );
    }

    pub fn pump_with_file_limit(&mut self, now: u64, file_limit: usize) {
        self.pump_with_limits(now, file_limit, proto::MAX_SNAPSHOT_COMPRESSED_BYTES);
    }

    pub fn pump_with_limits(&mut self, now: u64, file_limit: usize, snapshot_limit: usize) {
        self.room.pace_delivery(file_limit);
        self.room.set_snapshot_limit(snapshot_limit);
        // Finish each delivery before polling the next frame. A close can remove
        // either endpoint, including a superseded transport later in this pump.
        let ids: Vec<_> = self.conns.iter().map(|(id, _)| *id).collect();
        for &id in &ids {
            let mut failed = Vec::new();
            for _ in 0..READS_PER_PUMP {
                let Ok(i) = self.conns.binary_search_by_key(&id, |(c, _)| *c) else {
                    break;
                };
                match self.conns[i].1.poll() {
                    None => break,
                    Some(TransportEvent::Open) => {}
                    Some(TransportEvent::Message(bytes)) => {
                        if self.room.needs_proof_slot(id, &bytes) {
                            self.make_room(true);
                        }
                        let replies = self.room.handle_bytes(now, id, &bytes, (self.entropy)());
                        let close = replies
                            .iter()
                            .any(|o| matches!(o, Out::Close(c) if *c == id));
                        self.dispatch(replies, &mut failed);
                        if close {
                            break;
                        }
                    }
                    Some(TransportEvent::Closed(_)) => {
                        self.conns.remove(i);
                        let out = self.room.closed(now, id);
                        self.deliver(now, out);
                        break;
                    }
                }
            }
            // The final input batch may contain several LeaveSeat frames
            // even if the other end has already stopped accepting replies.
            self.close_failed(now, failed);
        }
        // A returning player has first use of the shared allowance. The
        // five-second stream can also wait through a busy live tick.
        let (viewers, players): (Vec<_>, Vec<_>) = ids
            .into_iter()
            .partition(|&id| self.room.delayed_viewer(id));
        self.page(now, players, 0);
        let tick_outs = self.room.tick(now);
        self.deliver(now, tick_outs);
        self.page(now, viewers, VIEWER_RESERVE);
    }

    /// Sends more of the files, snapshots and history that wait for space, and nothing else: for when
    /// a transport has written something. [`Self::pump_with_limits`] does this as well.
    pub fn deliver_waiting(&mut self, now: u64, file_limit: usize, snapshot_limit: usize) {
        self.room.pace_delivery(file_limit);
        self.room.set_snapshot_limit(snapshot_limit);
        let (viewers, players): (Vec<_>, Vec<_>) =
            (self.conns.iter().map(|(id, _)| *id)).partition(|&id| self.room.delayed_viewer(id));
        self.page(now, players, 0);
        self.page(now, viewers, VIEWER_RESERVE);
    }

    fn page(&mut self, now: u64, ids: Vec<ConnId>, reserve: usize) {
        for id in ids {
            let Some((_, t)) = self.conns.iter().find(|(c, _)| *c == id) else {
                continue;
            };
            let frames = t.send_spare_capacity().saturating_sub(64);
            let local = t
                .send_spare_bytes()
                .min(512 * 1024)
                .saturating_sub(64 * 1024);
            let out = self.room.delivery_portion(
                now,
                id,
                frames,
                local,
                t.shared_spare_bytes().saturating_sub(reserve),
            );
            self.deliver(now, out);
        }
    }

    fn deliver(&mut self, now: u64, outs: Vec<Out>) {
        let mut failed = Vec::new();
        self.dispatch(outs, &mut failed);
        self.close_failed(now, failed);
    }
    fn dispatch(&mut self, outs: Vec<Out>, failed: &mut Vec<ConnId>) {
        for o in outs {
            match o {
                Out::Send(to, msg) => {
                    let welcome = matches!(msg, ServerMsg::Welcome { .. });
                    if let Some((_, t)) = self.conns.iter_mut().find(|(c, _)| *c == to) {
                        let mut ok = t.send(&encode(&msg)).is_ok();
                        if ok && welcome && self.draining {
                            ok = t.send(&encode(&ServerMsg::Draining)).is_ok();
                        }
                        if !ok {
                            failed.push(to);
                        }
                    }
                }
                Out::Close(to) => {
                    if let Some(i) = self.conns.iter().position(|(c, _)| *c == to) {
                        let (_, mut t) = self.conns.remove(i);
                        t.close();
                    }
                }
            }
        }
    }
    fn close_failed(&mut self, now: u64, mut failed: Vec<ConnId>) {
        failed.sort();
        failed.dedup();
        for id in failed {
            if let Some(i) = self.conns.iter().position(|(c, _)| *c == id) {
                let (_, mut t) = self.conns.remove(i);
                t.close();
                let more = self.room.closed(now, id);
                self.deliver(now, more);
            }
        }
    }
}

#[cfg(test)]
mod capacity_tests {
    use super::*;
    use crate::Loopback;
    use proto::{ClientMsg, PROTO_VERSION, Role, RoomCode, RoomKind, decode_server};
    #[test]
    fn the_fullest_address_makes_room() {
        let mut peers = vec![
            (ConnId(9), Some(1)),
            (ConnId(1), Some(2)),
            (ConnId(4), Some(2)),
        ];
        assert_eq!(fullest(&peers), Some(ConnId(1)));
        peers.push((ConnId(2), Some(1)));
        assert_eq!(fullest(&peers), Some(ConnId(9)));
        assert_eq!(
            fullest(&[(ConnId(10), None), (ConnId(3), None)]),
            Some(ConnId(10))
        );
    }

    fn host() -> RoomHost<Loopback> {
        RoomHost::new(
            RoomConfig::new(RoomCode("ABC123".into()), RoomKind::Relay),
            Box::new(|| [1; 16]),
        )
    }

    #[test]
    fn room_capacity_cycles_ids_and_preserves_old_seat() {
        let mut h = host();
        let hello = |token| {
            encode(&ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: 1,
                room: RoomCode("ABC123".into()),
                role: Role::Player,
                name: "Ada".into(),
                token,
                resume_seq: None,
            })
        };
        let (mut first, a) = Loopback::pair();
        h.accept(a).unwrap();
        first.send(&hello(None)).unwrap();
        h.pump(0);
        drop(first);
        h.pump(1);
        for _ in 0..=u16::MAX {
            let (client, b) = Loopback::pair();
            let id = h.accept(b).unwrap();
            assert_ne!(id.0, 0);
            drop(client);
            h.pump(2);
        }
        let (mut back, b) = Loopback::pair();
        h.accept(b).unwrap();
        back.send(&hello(Some(proto::SeatToken([1; 16])))).unwrap();
        h.pump(3);
        back.poll();
        let Some(TransportEvent::Message(bytes)) = back.poll() else {
            panic!()
        };
        assert!(matches!(
            decode_server(&bytes),
            Ok(ServerMsg::Welcome {
                seat: Some(proto::SeatId(0)),
                ..
            })
        ));
    }

    #[test]
    fn room_capacity_includes_opening_transports() {
        let mut h = host();
        let mut clients = Vec::new();
        for _ in 0..32 {
            let (a, b) = Loopback::pair();
            clients.push(a);
            assert!(h.accept(b).is_some());
        }
        let (mut returning, b) = Loopback::pair();
        h.accept(b).unwrap();
        assert_eq!(h.connections(), 32);
        clients[0].poll();
        assert!(matches!(clients[0].poll(), Some(TransportEvent::Closed(_))));
        returning
            .send(&encode(&ClientMsg::Hello {
                proto: PROTO_VERSION,
                sim_id: 1,
                room: RoomCode("ABC123".into()),
                role: Role::Player,
                name: "Ada".into(),
                token: None,
                resume_seq: None,
            }))
            .unwrap();
        h.pump(0);
        returning.poll();
        assert!(matches!(returning.poll(), Some(TransportEvent::Message(_))));
        clients.pop();
        h.pump(0);
        assert!(h.accept(Loopback::pair().1).is_some());
    }
}
