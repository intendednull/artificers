//! Admission and renewal are separate from player Hello. Until authenticated,
//! a socket never enters the broadcast list or learns the room phase.
use super::*;
use crate::MemberId;

const FIRST_MS: u64 = 10_000;
const RENEW_MS: u64 = 60_000;
const SILENCE_MS: u64 = 10_000;
const RESULT_MS: u64 = 10_000;
const MAX_ASKED: usize = 16;

#[derive(Clone, Debug)]
pub(super) struct Asked {
    pub(super) id: ConnId,
    issued: u64,
    nonce: [u8; 16],
    resume_seq: Option<Seq>,
    pings: u8,
}

#[derive(Clone, Debug)]
pub(super) struct Watcher {
    pub(super) member: MemberId,
    // Date the proof from challenge issue. Holding a signed response
    // until just before expiry must never buy extra time after a kick.
    proved: u64,
    pending: Option<(u64, [u8; 16])>,
}

fn refuse(id: ConnId, code: ErrorCode, out: &mut Vec<Out>) {
    err(out, id, code);
    out.push(Out::Close(id));
}

impl RoomCore {
    /// Called only from the private listener or its in-process equivalent.
    pub fn set_watch_key(&mut self, ticket: &crate::WatchTicket, key: WatchKey) -> u16 {
        if self.ticket.as_ref() != Some(ticket) {
            return 403;
        }
        if let Some(current) = &self.watch_key {
            return if *current == key { 200 } else { 409 };
        }
        self.watch_key = Some(key);
        200
    }

    /// Only welcomed players keep a relay room awake.
    pub fn player_connections(&self) -> usize {
        self.conns.iter().filter(|c| c.role == Role::Player).count()
    }

    /// A lobby whose players are only away: how many they are, each with all their seats. `None` in
    /// any other room, and if all have left for good.
    pub fn away_players(&self) -> Option<usize> {
        if !matches!(self.phase, Phase::Lobby) || self.player_connections() > 0 {
            return None;
        }
        let mut who: Vec<_> = (self.seats.iter().chain(&self.parked))
            .filter(|s| s.s.kind == SeatKind::Human)
            .filter_map(|s| s.token.as_ref())
            .collect();
        who.sort_unstable_by_key(|t| t.0);
        who.dedup();
        (!who.is_empty()).then_some(who.len())
    }

    pub fn asked(&self, id: ConnId) -> bool {
        self.asked.iter().any(|a| a.id == id)
    }
    pub fn opening(&self, id: ConnId) -> bool {
        !self.asked(id) && self.conn_index(id).is_none()
    }
    pub fn needs_proof_slot(&self, id: ConnId, bytes: &[u8]) -> bool {
        self.asked.len() == MAX_ASKED
            && self.opening(id)
            && matches!(decode_client(bytes),Ok(ClientMsg::Watch{room,proto,sim_id,..})
                if room==self.cfg.room && proto==PROTO_VERSION && self.cfg.sim_id.is_none_or(|s|s==sim_id))
    }
    pub fn cancel_request(&mut self, id: ConnId) -> bool {
        let Some(i) = self.asked.iter().position(|a| a.id == id) else {
            return false;
        };
        self.asked.swap_remove(i);
        true
    }
    pub(super) fn is_watching(&self, id: ConnId) -> bool {
        self.asked.iter().any(|a| a.id == id)
            || self
                .conn_index(id)
                .is_some_and(|i| self.conns[i].watcher.is_some())
    }

    pub(crate) fn watchers(&self) -> ServerMsg {
        ServerMsg::Watchers(
            self.conns
                .iter()
                .filter(|c| c.watcher.is_some())
                .map(|c| c.name.clone())
                .collect(),
        )
    }

    pub(super) fn before_welcome(
        &mut self,
        now: u64,
        id: ConnId,
        msg: ClientMsg,
        fresh: [u8; 16],
        out: &mut Vec<Out>,
    ) {
        let Some(i) = self.asked.iter().position(|a| a.id == id) else {
            let ClientMsg::Watch {
                proto,
                sim_id,
                room,
                resume_seq,
            } = msg
            else {
                return refuse(id, ErrorCode::CannotWatch, out);
            };
            if proto != PROTO_VERSION || self.cfg.sim_id.is_some_and(|s| s != sim_id) {
                return refuse(id, ErrorCode::VersionMismatch, out);
            }
            if room != self.cfg.room {
                return refuse(id, ErrorCode::RoomNotFound, out);
            }
            if self.cfg.kind != RoomKind::Relay {
                return refuse(id, ErrorCode::CannotWatch, out);
            }
            if self.asked.len() >= MAX_ASKED {
                return refuse(id, ErrorCode::RateLimited, out);
            }
            self.asked.push(Asked {
                id,
                issued: now,
                nonce: fresh,
                resume_seq,
                pings: 0,
            });
            out.push(Out::Send(id, ServerMsg::WatchChallenge { nonce: fresh }));
            return;
        };
        if now.saturating_sub(self.asked[i].issued) >= FIRST_MS {
            self.asked.swap_remove(i);
            return refuse(id, ErrorCode::CannotWatch, out);
        }
        if matches!(msg, ClientMsg::Ping) && self.asked[i].pings < 32 {
            self.asked[i].pings += 1;
            out.push(Out::Send(id, ServerMsg::Pong));
            return;
        }
        let asked = self.asked.swap_remove(i);
        let ClientMsg::WatchProof { member, name, mac } = msg else {
            return refuse(id, ErrorCode::CannotWatch, out);
        };
        if !self
            .watch_key
            .as_ref()
            .is_some_and(|k| k.verify(&self.cfg.room, asked.nonce, member, &name, &mac))
        {
            return refuse(id, ErrorCode::CannotWatch, out);
        }
        match self.phase {
            Phase::Playing(_) => {}
            Phase::Live(ref l) if !l.open_session && l.ring_has_start_for_epoch() => {}
            Phase::Over(_) | Phase::Desynced(_)
                if self.finished_at.is_some_and(|at| now < at) && self.delay.can_finish(member) => {
            }
            Phase::Lobby => return refuse(id, ErrorCode::InProgress, out),
            Phase::Live(ref live) if live.open_session => {
                return refuse(id, ErrorCode::InProgress, out);
            }
            _ => return refuse(id, ErrorCode::CannotWatch, out),
        }
        if let Some(old) = self
            .conns
            .iter()
            .position(|c| c.watcher.as_ref().is_some_and(|w| w.member == member))
        {
            let old = self.conns.remove(old);
            refuse(old.id, ErrorCode::CannotWatch, out);
        } else if self.conns.iter().filter(|c| c.watcher.is_some()).count()
            >= usize::from(MAX_SPECTATORS)
        {
            return refuse(id, ErrorCode::RoomFull, out);
        }
        let mut conn = self.new_conn(now, id, Role::Spectator, name);
        conn.delayed = !matches!(self.phase, Phase::Playing(_));
        conn.watcher = Some(Watcher {
            member,
            proved: asked.issued,
            pending: None,
        });
        let pos = self.conns.partition_point(|c| c.id < id);
        self.conns.insert(pos, conn);
        self.welcome(now, id, pos, asked.resume_seq, out);
    }

    pub(super) fn expired(&self, c: &Conn, now: u64) -> bool {
        c.watcher.as_ref().is_some_and(|w| {
            now.saturating_sub(c.last_heard) >= SILENCE_MS
                || now.saturating_sub(w.proved) >= 2 * RENEW_MS
                || self
                    .finished_at
                    .is_some_and(|t| now.saturating_sub(t) >= RESULT_MS)
        })
    }

    pub(super) fn handle_watcher(
        &mut self,
        now: u64,
        i: usize,
        msg: ClientMsg,
        fresh: [u8; 16],
        out: &mut Vec<Out>,
    ) {
        let id = self.conns[i].id;
        if !self.expired(&self.conns[i], now) && self.take_token(i, now) {
            let c = &mut self.conns[i];
            c.last_heard = now;
            let Some(w) = &mut c.watcher else { return };
            match msg {
                ClientMsg::Ping => {
                    if w.pending.is_none() && now.saturating_sub(w.proved) >= RENEW_MS {
                        w.pending = Some((now, fresh));
                        out.push(Out::Send(id, ServerMsg::WatchChallenge { nonce: fresh }));
                    }
                    out.push(Out::Send(id, ServerMsg::Pong));
                    return;
                }
                ClientMsg::WatchProof { member, name, mac } if member == w.member => {
                    if let Some((issued, nonce)) = w.pending.take()
                        && self
                            .watch_key
                            .as_ref()
                            .is_some_and(|k| k.verify(&self.cfg.room, nonce, member, &name, &mac))
                    {
                        w.proved = issued;
                        if c.name != name {
                            c.name = name;
                            self.broadcast(&self.watchers(), out);
                        }
                        return;
                    }
                }
                _ => {}
            }
        }
        refuse(id, ErrorCode::CannotWatch, out);
        self.drop_conn(now, now, id, out);
    }

    pub(super) fn expire_watchers(&mut self, now: u64, out: &mut Vec<Out>) {
        self.asked.retain(|a| {
            if now.saturating_sub(a.issued) < FIRST_MS {
                return true;
            }
            out.push(Out::Close(a.id));
            false
        });
        let expired: Vec<_> = self
            .conns
            .iter()
            .filter(|c| self.expired(c, now))
            .map(|c| c.id)
            .collect();
        for id in expired {
            refuse(id, ErrorCode::CannotWatch, out);
            self.drop_conn(now, now, id, out);
        }
    }
}
