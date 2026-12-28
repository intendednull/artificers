//! Whether a room turned a guest away for their version. The host of a direct connection runs the room in
//! their own page, but its answer goes only to the guest.

use std::cell::Cell;
use std::rc::Rc;

use proto::{ErrorCode, ServerMsg};

use crate::{SendError, Transport, TransportEvent};

/// A guest's link that reads the room's first answer on its way out.
pub(crate) struct GuestLink<T> {
    link: T,
    answered: bool,
    refused: Rc<Cell<bool>>,
}

impl<T> GuestLink<T> {
    /// The link, and what becomes true once the room has refused the guest for their version.
    pub(crate) fn new(link: T) -> (Self, Rc<Cell<bool>>) {
        let refused = Rc::new(Cell::new(false));
        let guest = GuestLink {
            link,
            answered: false,
            refused: Rc::clone(&refused),
        };
        (guest, refused)
    }
}

impl<T: Transport> Transport for GuestLink<T> {
    fn send(&mut self, bytes: &[u8]) -> Result<(), SendError> {
        if !std::mem::replace(&mut self.answered, true) {
            let code = ErrorCode::VersionMismatch;
            self.refused
                .set(proto::decode_server(bytes) == Ok(ServerMsg::Error { code }));
        }
        self.link.send(bytes)
    }
    fn poll(&mut self) -> Option<TransportEvent> {
        self.link.poll()
    }
    fn close(&mut self) {
        self.link.close();
    }
    fn origin(&self) -> Option<usize> {
        self.link.origin()
    }
    fn shared_spare_bytes(&self) -> usize {
        self.link.shared_spare_bytes()
    }
    fn send_spare_bytes(&self) -> usize {
        self.link.send_spare_bytes()
    }
    fn send_spare_capacity(&self) -> usize {
        self.link.send_spare_capacity()
    }
}

#[cfg(test)]
mod tests {
    use proto::{ClientMsg, PROTO_VERSION, Role, RoomCode, RoomConfig, RoomKind};

    use super::*;
    use crate::{Loopback, RoomHost};

    #[test]
    fn a_host_learns_which_guest_has_another_version() {
        let room = RoomCode("DIRECT".into());
        let cfg = RoomConfig::new(room.clone(), RoomKind::P2pHost);
        let mut host: RoomHost<Box<dyn Transport>> = RoomHost::new(cfg, Box::new(|| [7; 16]));
        // The host's own page fixes the simulation, as it is there first.
        let mut join = |proto, sim_id, room: &RoomCode| {
            let (mut page, link) = Loopback::pair();
            let (link, refused) = GuestLink::new(link);
            assert!(host.accept(Box::new(link)).is_some());
            let hello = ClientMsg::Hello {
                proto,
                sim_id,
                room: room.clone(),
                token: None,
                name: "Ada".into(),
                role: Role::Player,
                resume_seq: None,
            };
            page.send(&proto::encode(&hello)).unwrap();
            host.pump(1);
            refused.get()
        };
        assert!(!join(PROTO_VERSION, 1, &room), "the host's own page");
        assert!(
            !join(PROTO_VERSION, 1, &room),
            "a guest of the same version"
        );
        assert!(join(PROTO_VERSION - 1, 1, &room), "an older protocol");
        assert!(join(PROTO_VERSION, 2, &room), "another simulation");
        let elsewhere = RoomCode("OTHERS".into());
        assert!(!join(PROTO_VERSION, 1, &elsewhere), "refused for the room");
    }
}
