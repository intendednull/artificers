//! [`Loopback`]: an in-process transport pair (hot-seat, the P2P host's own seat, tests).
//!
//! Single-threaded (`Rc<RefCell<…>>`), so it works the same natively and on wasm32.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use crate::{CloseReason, SendError, Transport, TransportEvent};

/// Frames queued per direction before `send` fails (a stuck peer must not grow memory forever).
const MAX_QUEUED: usize = 4096;

#[derive(Debug, Default)]
struct Pipe {
    /// Events for end `i`.
    queues: [VecDeque<TransportEvent>; 2],
    closed: bool,
}

/// One end of an in-process connection. Create both ends with [`Loopback::pair`].
#[derive(Debug)]
pub struct Loopback {
    pipe: Rc<RefCell<Pipe>>,
    end: usize,
    /// This end has yielded `Closed` (nothing more follows).
    done: bool,
}

impl Loopback {
    /// Two connected ends. Each yields `Open` first.
    pub fn pair() -> (Loopback, Loopback) {
        let mut pipe = Pipe::default();
        pipe.queues[0].push_back(TransportEvent::Open);
        pipe.queues[1].push_back(TransportEvent::Open);
        let pipe = Rc::new(RefCell::new(pipe));
        (
            Loopback {
                pipe: Rc::clone(&pipe),
                end: 0,
                done: false,
            },
            Loopback {
                pipe,
                end: 1,
                done: false,
            },
        )
    }
}

impl Transport for Loopback {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        let mut p = self.pipe.borrow_mut();
        if self.done || p.closed || p.queues[1 - self.end].len() >= MAX_QUEUED {
            return Err(SendError);
        }
        p.queues[1 - self.end].push_back(TransportEvent::Message(bytes.to_vec()));
        Ok(())
    }

    fn poll(&mut self) -> Option<TransportEvent> {
        if self.done {
            return None;
        }
        let ev = self.pipe.borrow_mut().queues[self.end].pop_front();
        if let Some(TransportEvent::Closed(_)) = ev {
            self.done = true;
        }
        ev
    }

    fn close(&mut self) {
        let mut p = self.pipe.borrow_mut();
        if p.closed {
            return;
        }
        p.closed = true;
        let end = self.end;
        // Our own pending messages are dropped; the peer still reads what we sent before.
        p.queues[end].clear();
        p.queues[end].push_back(TransportEvent::Closed(CloseReason::Local));
        p.queues[1 - end].push_back(TransportEvent::Closed(CloseReason::Remote));
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_both_ways_then_closed() {
        let (mut a, mut b) = Loopback::pair();
        assert_eq!(a.poll(), Some(TransportEvent::Open));
        assert_eq!(b.poll(), Some(TransportEvent::Open));
        a.send(b"1").unwrap();
        a.send(b"2").unwrap();
        b.send(b"x").unwrap();
        assert_eq!(b.poll(), Some(TransportEvent::Message(b"1".to_vec())));
        assert_eq!(b.poll(), Some(TransportEvent::Message(b"2".to_vec())));
        assert_eq!(a.poll(), Some(TransportEvent::Message(b"x".to_vec())));
        assert_eq!(a.poll(), None);
        a.send(b"last").unwrap();
        a.close();
        assert_eq!(a.send(b"no"), Err(SendError));
        assert_eq!(a.poll(), Some(TransportEvent::Closed(CloseReason::Local)));
        assert_eq!(a.poll(), None);
        assert_eq!(b.poll(), Some(TransportEvent::Message(b"last".to_vec())));
        assert_eq!(b.poll(), Some(TransportEvent::Closed(CloseReason::Remote)));
        assert_eq!(b.poll(), None);
        assert_eq!(b.send(b"no"), Err(SendError));
    }

    #[test]
    fn dropping_one_end_closes_the_other() {
        let (a, mut b) = Loopback::pair();
        drop(a);
        assert_eq!(b.poll(), Some(TransportEvent::Open));
        assert_eq!(b.poll(), Some(TransportEvent::Closed(CloseReason::Remote)));
    }
}
