//! [`RoomHost`]: serves one `proto::RoomCore` over any set of [`Transport`]s.
//!
//! The host owns the clock: [`RoomHost::pump`] takes `now` (ms) and is called once per frame
//! (P2P host tab, local hot-seat) or per wakeup (relay). Frames are decoded with the size caps
//! of tech §4.3; outputs are encoded and sent; `Out::Close` closes the transport.

use proto::{ConnId, Out, RoomConfig, RoomCore, ServerMsg, encode};

use crate::{Transport, TransportEvent};

/// Messages read per connection per pump, so one chatty peer cannot starve the others.
const READS_PER_PUMP: usize = 256;

pub struct RoomHost<T> {
    room: RoomCore,
    /// Fresh random bytes for every message (seat tokens, seeds): the OS generator on the
    /// relay, `crypto.getRandomValues` in a tab, a counter in tests.
    entropy: Box<dyn FnMut() -> [u8; 16]>,
    /// Open connections, ascending by id.
    conns: Vec<(ConnId, T)>,
    next_id: u16,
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
            draining: false,
        }
    }

    pub fn room(&self) -> &RoomCore {
        &self.room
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

    /// Adopts a new connection. `None` when ids are exhausted (65 535 connections in one room).
    pub fn accept(&mut self, transport: T) -> Option<ConnId> {
        let id = ConnId(self.next_id);
        self.next_id = self.next_id.checked_add(1)?;
        self.conns.push((id, transport));
        Some(id)
    }

    /// Reads every connection, feeds the room, ticks it, and delivers its outputs.
    pub fn pump(&mut self, now: u64) {
        let mut outs = Vec::new();
        let mut closed = Vec::new();
        for (id, t) in &mut self.conns {
            for _ in 0..READS_PER_PUMP {
                match t.poll() {
                    None => break,
                    Some(TransportEvent::Open) => {}
                    Some(TransportEvent::Message(bytes)) => {
                        outs.extend(self.room.handle_bytes(now, *id, &bytes, (self.entropy)()));
                    }
                    Some(TransportEvent::Closed(_)) => {
                        closed.push(*id);
                        break;
                    }
                }
            }
        }
        for id in closed {
            self.conns.retain(|(c, _)| *c != id);
            outs.extend(self.room.closed(now, id));
        }
        // Keep headroom in bounded per-socket queues so paged live-log catch-up never overflows
        // them (reserving 64 slots for live bundles, blobs, and control frames).
        let conns = &self.conns;
        let queued = &outs;
        let tick_outs = self.room.tick_with_replay_budget(now, |cid| {
            let spare = conns
                .iter()
                .find(|(c, _)| *c == cid)
                .map_or(0, |(_, t)| t.send_spare_capacity());
            let already_queued = queued
                .iter()
                .filter(|o| matches!(o, Out::Send(to, _) if *to == cid))
                .count();
            spare
                .saturating_sub(already_queued)
                .saturating_sub(64)
                .min(proto::LIVE_REPLAY_PAGE_ENTRIES)
        });
        outs.extend(tick_outs);
        self.deliver(now, outs);
    }

    fn deliver(&mut self, now: u64, outs: Vec<Out>) {
        let mut failed = Vec::new();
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
        assert!(h.accept(Loopback::pair().1).is_none());
        clients.pop();
        h.pump(0);
        assert!(h.accept(Loopback::pair().1).is_some());
    }
}
