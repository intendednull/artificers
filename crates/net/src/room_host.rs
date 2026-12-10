//! [`RoomHost`]: serves one `proto::RoomCore` over any set of [`Transport`]s.
//!
//! The host owns the clock: [`RoomHost::pump`] takes `now` (ms) and is called once per frame
//! (P2P host tab, local hot-seat) or per wakeup (relay). Frames are decoded with the size caps
//! of tech §4.3; outputs are encoded and sent; `Out::Close` closes the transport.

use proto::{ConnId, Out, RoomConfig, RoomCore, encode};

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
}

impl<T: Transport> RoomHost<T> {
    pub fn new(cfg: RoomConfig, entropy: Box<dyn FnMut() -> [u8; 16]>) -> RoomHost<T> {
        RoomHost {
            room: RoomCore::new(cfg),
            entropy,
            conns: Vec::new(),
            next_id: 1,
        }
    }

    pub fn room(&self) -> &RoomCore {
        &self.room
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
        outs.extend(self.room.tick(now));
        self.deliver(now, outs);
    }

    fn deliver(&mut self, now: u64, outs: Vec<Out>) {
        let mut failed = Vec::new();
        for o in outs {
            match o {
                Out::Send(to, msg) => {
                    if let Some((_, t)) = self.conns.iter_mut().find(|(c, _)| *c == to)
                        && t.send(&encode(&msg)).is_err()
                    {
                        failed.push(to);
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
