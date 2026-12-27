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

    /// Uses a fresh id, skipping open transports and any retained room references.
    pub fn accept(&mut self, transport: T) -> Option<ConnId> {
        self.opening.retain(|id| {
            self.conns.binary_search_by_key(id, |(c, _)| *c).is_ok()
                && !self.room.references_connection(*id)
        });
        if self.conns.len() >= 32 {
            // The oldest socket still waiting for its first message makes room.
            let old = *self.opening.first()?;
            self.opening.remove(0);
            let i = self.conns.binary_search_by_key(&old, |(c, _)| *c).ok()?;
            self.conns.remove(i).1.close();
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
        self.pump_with_file_limit(now, proto::room::MAX_ROOM_BLOB_BYTES);
    }

    pub fn pump_with_file_limit(&mut self, now: u64, file_limit: usize) {
        self.room.pace_delivery(file_limit);
        // Finish each delivery before polling the next frame. A close can remove
        // either endpoint, including a superseded transport later in this pump.
        let ids: Vec<_> = self.conns.iter().map(|(id, _)| *id).collect();
        for &id in &ids {
            for _ in 0..READS_PER_PUMP {
                let Ok(i) = self.conns.binary_search_by_key(&id, |(c, _)| *c) else {
                    break;
                };
                match self.conns[i].1.poll() {
                    None => break,
                    Some(TransportEvent::Open) => {}
                    Some(TransportEvent::Message(bytes)) => {
                        let out = self.room.handle_bytes(now, id, &bytes, (self.entropy)());
                        self.deliver(now, out);
                    }
                    Some(TransportEvent::Closed(_)) => {
                        self.conns.remove(i);
                        let out = self.room.closed(now, id);
                        self.deliver(now, out);
                        break;
                    }
                }
            }
        }
        for id in ids {
            let Some((_, t)) = self.conns.iter().find(|(c, _)| *c == id) else {
                continue;
            };
            let frames = t.send_spare_capacity().saturating_sub(64);
            let bytes = t
                .send_spare_bytes()
                .min(512 * 1024)
                .saturating_sub(64 * 1024);
            let out = self.room.deliver_files(now, id, frames, bytes);
            self.deliver(now, out);
        }
        let conns = &self.conns;
        let mut remaining = usize::MAX;
        let tick_outs = self.room.tick_with_replay_budget(now, |id| {
            let Some((_, t)) = conns.iter().find(|(c, _)| *c == id) else {
                return 0;
            };
            remaining = remaining.min(t.shared_spare_bytes());
            let unit = proto::MAX_ROSTER_MSG as usize;
            let frames = t
                .send_spare_capacity()
                .saturating_sub(64)
                .min(
                    t.send_spare_bytes()
                        .min(remaining)
                        .saturating_sub(64 * 1024)
                        / unit,
                )
                .min(proto::LIVE_REPLAY_PAGE_ENTRIES);
            remaining = remaining.saturating_sub(frames * unit);
            frames
        });
        self.deliver(now, tick_outs);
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
