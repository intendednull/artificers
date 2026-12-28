//! [`P2pHost`]: the serverless room (tech §4.6). The host's tab runs `proto::RoomCore` through
//! [`RoomHost`], the same sequencer the relay runs (D4), over a star of links: one [`RtcWeb`]
//! per guest plus the host's own seat over [`Loopback`].
//!
//! A guest link stays *pending* from its invite until its data channel opens; only then does
//! the room adopt it, so a failed handshake is reported as [`HostEvent::GuestFailed`]
//! (`err.p2p.ice_failed`) instead of a silent connection drop. The match ends if the host tab
//! leaves (v1 limit): dropping the `P2pHost` closes every link.

use std::cell::Cell;
use std::rc::Rc;

use proto::{RoomCode, RoomConfig, RoomKind};

use crate::guest_version::GuestLink;
use crate::rtc_web::{RtcConfig, RtcWeb};
use crate::signal::CodeError;
use crate::{Loopback, RoomHost, Transport, TransportEvent};

/// Guests waiting on an answer or ICE at once (bounds memory; the room holds 6 seats + 8
/// spectators).
pub const MAX_PENDING: usize = 8;

/// What happened to pending guests during [`P2pHost::pump`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostEvent {
    /// The invite's code is ready to show (`readout.p2p.invite_link`).
    Invite { id: u16, code: String },
    /// The guest's channel opened; the room now serves it (its `Hello` follows).
    GuestConnected { id: u16 },
    /// The handshake failed (`err.p2p.ice_failed`) or the invite could not be made.
    GuestFailed { id: u16, why: String },
    /// The room refused the guest: their page has another version.
    GuestOtherVersion { id: u16 },
}

/// Why [`P2pHost::invite`] or [`P2pHost::accept`] refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostError {
    /// Too many guests pending already.
    Busy,
    /// Not an answer to any pending invite (`err.p2p.invalid_answer`).
    InvalidAnswer(CodeError),
}

pub struct P2pHost {
    host: RoomHost<Box<dyn Transport>>,
    rtc: RtcConfig,
    room: RoomCode,
    /// Links from invite to open, ascending by id; `bool` = its code was reported.
    pending: Vec<(RtcWeb, bool)>,
    /// Guests whose first answer from the room may still come.
    answers: Vec<(u16, Rc<Cell<bool>>)>,
    next_invite: u16,
}

impl P2pHost {
    /// A P2P room named `room`. Returns the host and the host player's own end, to give to its
    /// `Session` (`TransportKind::P2p`). `entropy` should be `crypto.getRandomValues`.
    pub fn new(
        room: RoomCode,
        rtc: RtcConfig,
        entropy: Box<dyn FnMut() -> [u8; 16]>,
    ) -> (P2pHost, Loopback) {
        let mut host: RoomHost<Box<dyn Transport>> =
            RoomHost::new(RoomConfig::new(room.clone(), RoomKind::P2pHost), entropy);
        let (mine, theirs) = Loopback::pair();
        // A fresh room always has ids left.
        let _ = host.accept(Box::new(theirs));
        (
            P2pHost {
                host,
                rtc,
                room,
                pending: Vec::new(),
                answers: Vec::new(),
                next_invite: 1,
            },
            mine,
        )
    }

    pub fn room_host(&self) -> &RoomHost<Box<dyn Transport>> {
        &self.host
    }

    /// Starts an invite for the next guest (`btn.p2p.generate_invite`). Its code arrives as
    /// [`HostEvent::Invite`] once ICE gathering completes.
    pub fn invite(&mut self) -> Result<u16, HostError> {
        if self.pending.len() >= MAX_PENDING {
            return Err(HostError::Busy);
        }
        let id = self.next_invite;
        self.next_invite = self.next_invite.wrapping_add(1).max(1);
        self.pending
            .push((RtcWeb::offer(&self.rtc, id, &self.room.0), false));
        Ok(id)
    }

    /// Completes a guest's handshake with their answer (`btn.p2p.accept_answer`).
    pub fn accept(&mut self, answer: &str) -> Result<u16, HostError> {
        let sig = crate::signal::Signal::decode(answer, crate::signal::SignalKind::Answer)
            .map_err(HostError::InvalidAnswer)?;
        let Some((link, _)) = self
            .pending
            .iter_mut()
            .find(|(l, _)| l.invite_id() == Some(sig.id))
        else {
            return Err(HostError::InvalidAnswer(CodeError::Malformed));
        };
        link.accept(answer).map_err(HostError::InvalidAnswer)?;
        Ok(sig.id)
    }

    /// Forces every pending invite's code out with the candidates gathered so far (call after
    /// a few seconds when a STUN server does not answer).
    pub fn finish_gathering(&mut self) {
        for (l, _) in &mut self.pending {
            l.finish_gathering();
        }
    }

    /// Drops a pending invite (the host closed it, or it expired).
    pub fn cancel(&mut self, id: u16) {
        self.pending.retain(|(l, _)| l.invite_id() != Some(id));
    }

    /// The host tab is leaving (`pagehide`): closes every guest link and pending invite now,
    /// so guests fail with `Failure::HostLeft` at once instead of after the 8 s silence rule.
    /// The host's own `Loopback` session sees its link close too. Idempotent.
    pub fn shutdown(&mut self) {
        self.pending.clear();
        self.host.close_all();
    }

    /// Advances handshakes and the room. Call once per frame, and also from a timer
    /// (`setInterval`): the room lives in this tab, and `requestAnimationFrame` stops while the
    /// tab is hidden, which would stall every guest. Extra calls are harmless (`now` in ms,
    /// monotonic).
    pub fn pump(&mut self, now: u64) -> Vec<HostEvent> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < self.pending.len() {
            let (link, reported) = &mut self.pending[i];
            let id = link.invite_id().unwrap_or(0);
            if !*reported && let Some(code) = link.local_code() {
                *reported = true;
                match code {
                    Ok(code) => out.push(HostEvent::Invite { id, code }),
                    Err(e) => {
                        out.push(HostEvent::GuestFailed {
                            id,
                            why: format!("{e:?}"),
                        });
                        self.pending.remove(i);
                        continue;
                    }
                }
            }
            match link.poll() {
                None => i += 1,
                Some(TransportEvent::Open) => {
                    let (link, _) = self.pending.remove(i);
                    let (link, refused) = GuestLink::new(link);
                    if self.host.accept(Box::new(link)).is_some() {
                        self.answers.push((id, refused));
                        out.push(HostEvent::GuestConnected { id });
                    }
                }
                // The channel is reliable: nothing arrives before `Open`.
                Some(TransportEvent::Message(_)) => i += 1,
                Some(TransportEvent::Closed(why)) => {
                    self.pending.remove(i);
                    out.push(HostEvent::GuestFailed {
                        id,
                        why: format!("{why:?}"),
                    });
                }
            }
        }
        self.host.pump(now);
        self.answers.retain(|(id, refused)| {
            if refused.get() {
                out.push(HostEvent::GuestOtherVersion { id: *id });
            }
            // The room drops the link of a guest who is gone.
            !refused.get() && Rc::strong_count(refused) > 1
        });
        out
    }
}
