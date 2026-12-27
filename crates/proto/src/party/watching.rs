//! Private state for linking a party to the current match.
use super::*;
use crate::{WatchKey, WatchTicket};

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pending {
    ticket: WatchTicket,
    issued: u64,
    due: u64,
    attempts: u8,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct MemberWatch {
    pub(super) joined: u64,
    last_offer: Option<u64>,
    offer: Option<Pending>,
    signed: Option<RoomCode>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Watching {
    seed: Option<crate::watch::WatchSeed>,
    ready: Option<RoomCode>,
    live: Option<(u64, u64, LiveWatch)>,
    // Logical party time preserves elapsed times across unrelated machine clocks.
    origin: u64,
    carried: u64,
    next_call: u64,
    next_member: u16,
    pub(super) clear_at: Option<u64>,
    credit: u64,
    refilled: u64,
}

impl Default for Watching {
    fn default() -> Self {
        Self {
            seed: None,
            ready: None,
            live: None,
            origin: 0,
            carried: 0,
            next_call: 0,
            next_member: 0,
            clear_at: None,
            credit: 240_000,
            refilled: 0,
        }
    }
}

impl Watching {
    pub(super) fn time(&self, now: u64) -> u64 {
        self.carried.saturating_add(now.saturating_sub(self.origin))
    }
    pub(super) fn export(&self, now: u64) -> Self {
        Self {
            carried: self.time(now),
            origin: 0,
            ..self.clone()
        }
    }
    pub(super) fn imported(self, now: u64) -> Self {
        Self {
            origin: now,
            ..self
        }
    }
    pub(super) fn valid(&self, body: &PartyHandoff) -> bool {
        self.credit <= 240_000
            && (self.clear_at.is_none()
                || self.live.is_some() && body.game.is_some() && self.ready == body.game)
            && (self.seed.is_some() || self.ready.is_none())
            && self
                .ready
                .iter()
                .chain(body.members.iter().filter_map(|m| m.watch.signed.as_ref()))
                .all(|r| normalize_activity_room_code(&r.0).as_ref() == Some(r))
            && body
                .members
                .iter()
                .all(|m| m.watch.offer.is_none() || body.game.is_some() && self.seed.is_some())
    }
}

/// Instructions for the relay's private listener. Never a page frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchOffer {
    pub room: RoomCode,
    pub ticket: WatchTicket,
    pub key: WatchKey,

    member: MemberId,
}

impl MemberWatch {
    pub(super) fn at(joined: u64) -> Self {
        Self {
            joined,
            ..Self::default()
        }
    }
}
/// Offer limits follow the measured time to catch a moving stream, including
/// the initial five seconds. A slow page gets the shorter window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LiveWatch {
    All,
    Desktop,
    Closed,
}

impl LiveWatch {
    fn at(age: u64) -> Self {
        match age {
            0..45_000 => Self::All,
            45_000..100_000 => Self::Desktop,
            _ => Self::Closed,
        }
    }
}

impl PartyCore {
    pub(super) fn live_watch(&self) -> Option<LiveWatch> {
        self.watch
            .live
            .filter(|_| self.watchable())
            .map(|(_, _, window)| window)
    }
    pub(super) fn advance_live_watch(&mut self, now: u64) -> bool {
        let t = self.watch.time(now);
        let Some((at, age, window)) = &mut self.watch.live else {
            return false;
        };
        let age = age.saturating_add(t.saturating_sub(*at));
        let next = LiveWatch::at(age);
        let changed = next != *window;
        *window = next;
        changed
    }

    pub(super) fn watchable(&self) -> bool {
        self.game.is_some() && self.game == self.watch.ready && self.watch.seed.is_some()
    }
    pub(super) fn clear_offers(&mut self) {
        for m in &mut self.members {
            m.watch.offer = None;
        }
    }

    pub(super) fn offer(
        &mut self,
        now: u64,
        ci: usize,
        room: RoomCode,
        ticket: WatchTicket,
        fresh: [u8; 16],
    ) -> Result<(), PartyErrorCode> {
        if self.game.as_ref() != Some(&room) {
            return Err(PartyErrorCode::CannotWatch);
        }
        let t = self.watch.time(now);
        let member = self.conns[ci].member_id;
        let ready = self.watchable();
        let m = self.member_mut(member).ok_or(PartyErrorCode::CannotWatch)?;
        if m.watch
            .last_offer
            .is_some_and(|last| t.saturating_sub(last) < 5000)
        {
            return Err(PartyErrorCode::RateLimited);
        }
        m.watch.last_offer = Some(t);
        if !ready {
            m.watch.offer = Some(Pending {
                ticket,
                issued: t,
                due: t,
                attempts: 0,
            });
            self.watch
                .seed
                .get_or_insert(crate::watch::WatchSeed(fresh));
        }
        Ok(())
    }

    /// Called only while no private request is in flight. Scheduling the
    /// retry here also covers a lost response during a drain.
    pub fn next_watch_offer(&mut self, now: u64) -> Option<WatchOffer> {
        let t = self.watch.time(now);
        if self.watchable() || t < self.watch.next_call {
            return None;
        }
        let room = self.game.as_ref()?;
        let seed = self.watch.seed.as_ref()?;
        for m in &mut self.members {
            if m.watch
                .offer
                .as_ref()
                .is_some_and(|o| t.saturating_sub(o.issued) >= 120_000)
            {
                m.watch.offer = None;
            }
        }
        let start = usize::from(self.watch.next_member);
        let n = self.members.len();
        for k in 0..n {
            let i = (start + k) % n;
            let m = &mut self.members[i];
            let Some(o) = m.watch.offer.as_mut().filter(|o| o.due <= t) else {
                continue;
            };
            let delay = match o.attempts {
                0 => 1000,
                1 => 2000,
                2 => 5000,
                _ => 10000,
            };
            o.attempts = o.attempts.saturating_add(1);
            o.due = t.saturating_add(delay);
            self.watch.next_member = ((i + 1) % n) as u16;
            self.watch.next_call = t.saturating_add(1000);
            return Some(WatchOffer {
                room: room.clone(),
                ticket: o.ticket.clone(),
                key: seed.for_room(room),
                member: m.id,
            });
        }
        None
    }

    pub fn watch_result(&mut self, offer: &WatchOffer, status: u16) -> Vec<PartyOut> {
        self.watch_confirmation(0, offer, status, None)
    }

    pub fn watch_confirmation(
        &mut self,
        now: u64,
        offer: &WatchOffer,
        status: u16,
        live_age_ms: Option<u64>,
    ) -> Vec<PartyOut> {
        let mut out = Vec::new();
        if self.game.as_ref() != Some(&offer.room) || self.watchable() {
            return out;
        }
        if status == 200
            && self
                .watch
                .seed
                .as_ref()
                .is_some_and(|s| s.for_room(&offer.room) == offer.key)
        {
            self.watch.ready = Some(offer.room.clone());
            self.watch.live =
                live_age_ms.map(|age| (self.watch.time(now), age, LiveWatch::at(age)));
            self.clear_offers();
            self.broadcast_state(&mut out);
        } else if matches!(status, 403 | 409)
            && let Some(m) = self.member_mut(offer.member)
            && m.watch
                .offer
                .as_ref()
                .is_some_and(|o| o.ticket == offer.ticket)
        {
            m.watch.offer = None;
        }
        out
    }

    pub(super) fn sign(
        &mut self,
        now: u64,
        from: ConnId,
        room: RoomCode,
        nonce: [u8; 16],
    ) -> Result<PartyServerMsg, PartyErrorCode> {
        if !self.watchable() || self.game.as_ref() != Some(&room) {
            return Err(PartyErrorCode::CannotWatch);
        }
        let t = self.watch.time(now);
        let m = self
            .members
            .iter_mut()
            .find(|m| m.conn == Some(from))
            .ok_or(PartyErrorCode::CannotWatch)?;
        let left = m
            .credit(now)
            .checked_sub(5000)
            .ok_or(PartyErrorCode::RateLimited)?;
        let first =
            m.watch.signed.as_ref() != Some(&room) && t.saturating_sub(m.watch.joined) < 120_000;
        if first {
            let available = self
                .watch
                .credit
                .saturating_add(t.saturating_sub(self.watch.refilled))
                .min(240_000);
            self.watch.credit = available
                .checked_sub(60_000)
                .ok_or(PartyErrorCode::RateLimited)?;
            self.watch.refilled = t;
        }
        let mac = self
            .watch
            .seed
            .as_ref()
            .and_then(|s| s.for_room(&room).sign(&room, nonce, m.id, &m.name))
            .ok_or(PartyErrorCode::CannotWatch)?;
        m.sign_credit = left;
        m.sign_at = now;
        m.watch.signed = Some(room.clone());
        Ok(PartyServerMsg::WatchProof {
            room,
            nonce,
            member: m.id,
            name: m.name.clone(),
            mac,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PartyClientMsg::*, WatchTicket};
    fn code() -> RoomCode {
        RoomCode("ABC234".into())
    }
    fn offer(ticket: u8) -> PartyClientMsg {
        OfferWatch {
            room: code(),
            ticket: WatchTicket([ticket; 16]),
        }
    }
    fn setup() -> PartyCore {
        let mut p = PartyCore::new(PartyConfig::from_secret(PartySecret([3; 16])));
        for i in 1..=2 {
            p.handle(
                0,
                ConnId(i),
                Hello {
                    proto: PARTY_PROTO_VERSION,
                    code: p.code().clone(),
                    token: None,
                    secret: None,
                    name: "Mara".into(),
                },
                [i as u8; 16],
            );
        }
        announce(&mut p, 0, code());
        p
    }
    fn announce(p: &mut PartyCore, t: u64, room: RoomCode) {
        p.handle(
            t,
            ConnId(2),
            AnnounceActivity {
                kind: ActivityKind::Game,
                room,
                replacing: p.state().game,
            },
            [0; 16],
        );
    }
    #[test]
    fn live_offers_expire_but_watchers_can_still_renew() {
        let mut p = setup();
        let a = ConnId(1);
        p.handle(1, a, offer(7), [8; 16]);
        let call = p.next_watch_offer(1).unwrap();
        p.watch_confirmation(1, &call, 200, Some(44_998));
        assert_eq!(p.state().live_watch, Some(LiveWatch::All));
        p.tick(2);
        assert_eq!(p.state().live_watch, Some(LiveWatch::All));
        p.tick(3);
        assert_eq!(p.state().live_watch, Some(LiveWatch::Desktop));
        assert!(p.sign(3, a, code(), [1; 16]).is_ok());
        for now in [8000, 16000, 24000, 32000, 40000, 48000, 55002, 55003] {
            p.handle(now, a, Ping, [0; 16]);
            p.tick(now);
            assert_eq!(
                p.state().live_watch,
                Some(if now < 55003 {
                    LiveWatch::Desktop
                } else {
                    LiveWatch::Closed
                })
            );
        }
        assert!(p.sign(55004, a, code(), [2; 16]).is_ok());
    }

    #[test]
    fn a_live_summary_cannot_give_away_the_end_early() {
        let mut p = setup();
        let a = ConnId(1);
        p.handle(1, a, offer(7), [8; 16]);
        let call = p.next_watch_offer(1).unwrap();
        p.watch_confirmation(1, &call, 200, Some(0));
        p.handle(10, a, SetPresence(Presence::InMatch), [0; 16]);
        p.handle(1000, a, SetPresence(Presence::ReadingSummary), [0; 16]);
        p.handle(3000, a, SetPresence(Presence::ReadingSummary), [0; 16]);
        p.tick(5999);
        assert_eq!(p.state().members[0].presence, Presence::InMatch);
        p.tick(6000);
        assert_eq!(p.state().members[0].presence, Presence::ReadingSummary);
    }

    #[test]
    fn a_live_clear_and_an_immediate_return_to_the_lab_wait_together() {
        for replace in [false, true] {
            let mut p = setup();
            let a = ConnId(1);
            p.handle(1, a, offer(7), [8; 16]);
            let call = p.next_watch_offer(1).unwrap();
            p.watch_confirmation(1, &call, 200, Some(0));
            for id in [a, ConnId(2)] {
                p.handle(100, id, SetPresence(Presence::InMatch), [0; 16]);
            }
            p.handle(1000, a, SetPresence(Presence::ReadingSummary), [0; 16]);
            let clear = ClearActivity {
                kind: ActivityKind::Game,
                room: code(),
            };
            assert!(p.handle(1000, a, clear.clone(), [0; 16]).is_empty());
            p.handle(
                1500,
                ConnId(2),
                SetPresence(Presence::ReadingSummary),
                [0; 16],
            );
            p.handle(2000, a, SetPresence(Presence::InLab), [0; 16]);
            p.handle(2001, a, clear, [0; 16]);
            p.tick(5999);
            assert!(
                p.state()
                    .members
                    .iter()
                    .all(|m| m.presence == Presence::InMatch)
            );
            assert!(p.sign(5999, a, code(), [9; 16]).is_ok());
            let next = RoomCode("ABC235".into());
            if replace {
                announce(&mut p, 5999, next.clone());
                assert_eq!(p.state().game.as_ref(), Some(&next));
            }
            p.tick(6000);
            assert_eq!(p.state().game, replace.then_some(next));
            assert_eq!(p.state().members[0].presence, Presence::InLab);
            let expected = if replace {
                Presence::ReadingSummary
            } else {
                Presence::InMatch
            };
            assert_eq!(p.state().members[1].presence, expected);
            p.tick(6500);
            assert_eq!(p.state().members[1].presence, Presence::ReadingSummary);
        }
    }
    #[test]
    fn opening_the_next_lobby_releases_both_players_in_either_order() {
        for announce_first in [false, true] {
            let mut p = setup();
            let a = ConnId(1);
            p.handle(1, a, offer(7), [8; 16]);
            let call = p.next_watch_offer(1).unwrap();
            p.watch_confirmation(1, &call, 200, Some(0));
            for id in [a, ConnId(2)] {
                p.handle(100, id, SetPresence(Presence::InMatch), [0; 16]);
                p.handle(1000, id, SetPresence(Presence::ReadingSummary), [0; 16]);
            }
            let next = RoomCode("ABC235".into());
            let at = Presence::AtStation(Presence::STATION_SIMULATOR);
            if announce_first {
                announce(&mut p, 1999, next.clone());
            }
            p.handle(2000, a, SetPresence(at), [0; 16]);
            if !announce_first {
                announce(&mut p, 2001, next.clone());
            }
            assert_eq!(p.state().game, Some(next));
            assert_eq!(p.state().members[0].presence, at);
            assert_eq!(p.state().members[1].presence, Presence::ReadingSummary);
        }
    }

    #[test]
    fn older_party_pages_get_a_version_error_before_any_state() {
        let mut p = setup();
        let id = ConnId(9);
        let out = p.handle(
            10,
            id,
            Hello {
                proto: 2,
                code: p.code().clone(),
                token: None,
                secret: None,
                name: "Mira".into(),
            },
            [9; 16],
        );
        assert_eq!(
            out,
            [
                PartyOut::Send(
                    id,
                    PartyServerMsg::Error {
                        code: PartyErrorCode::VersionMismatch
                    }
                ),
                PartyOut::Close(id)
            ]
        );
    }

    #[test]
    fn a_party_waits_for_the_room() {
        for status in [403, 409] {
            let mut p = setup();
            let a = ConnId(1);
            p.handle(1, a, offer(7), [8; 16]);
            let call = p.next_watch_offer(1).unwrap();
            assert!(!p.state().watchable);
            assert!(p.sign(1, a, code(), [0; 16]).is_err());
            p.watch_result(&call, status);
            assert!(p.next_watch_offer(5000).is_none());
            assert!(!p.state().watchable);
            assert!(
                p.handle(5000, a, offer(7), [2; 16])
                    .contains(&PartyOut::Send(
                        a,
                        PartyServerMsg::Error {
                            code: PartyErrorCode::RateLimited
                        }
                    ))
            );
            p.handle(5001, a, offer(7), [2; 16]);
            assert!(p.next_watch_offer(5001).is_some());
        }
    }
    #[test]
    fn confirmation_counts_after_the_creator_leaves_or_is_kicked() {
        for kicked in [false, true] {
            let mut party = setup();
            let creator = ConnId(1);
            let friend = ConnId(2);
            party.handle(0, creator, offer(7), [8; 16]);
            let call = party.next_watch_offer(0).unwrap();
            if kicked {
                party.handle(1, creator, TransferLeader(MemberId(2)), [9; 16]);
                party.handle(2, friend, Kick(MemberId(1)), [10; 16]);
            } else {
                party.handle(2, creator, Leave, [11; 16]);
            }
            assert_eq!(party.member_count(), 1);
            assert!(!party.state().watchable);
            assert!(party.sign(3, friend, code(), [0; 16]).is_err());
            let out = party.watch_result(&call, 200);
            assert!(party.state().watchable);
            assert!(out.iter().any(|o| matches!(
                o, PartyOut::Send(to, PartyServerMsg::State(s)) if *to == friend && s.watchable
            )));
            let nonce = [12; 16];
            let signed = party.sign(4, friend, code(), nonce).unwrap();
            assert!(matches!(
                signed, PartyServerMsg::WatchProof { member, name, mac, .. }
                if member == MemberId(2) && call.key.verify(&code(), nonce, member, &name, &mac)
            ));
            assert!(party.sign(5, creator, code(), nonce).is_err());
        }
    }

    #[test]
    fn a_repeated_offer_after_a_lost_answer_is_ready() {
        let mut p = setup();
        p.handle(0, ConnId(1), offer(4), [1; 16]);
        let first = p.next_watch_offer(0).unwrap();
        let mut p = PartyCore::import(p.cfg.clone(), &p.export(500), 0).unwrap();
        assert!(p.next_watch_offer(499).is_none());
        let second = p.next_watch_offer(500).unwrap();
        assert_eq!(first, second);
        p.watch_result(&first, 200);
        assert!(p.state().watchable);
        assert!(p.next_watch_offer(5000).is_none());
    }
    #[test]
    fn a_wrong_ticket_does_not_block_the_right_one() {
        let mut p = setup();
        p.handle(0, ConnId(1), offer(4), [1; 16]);
        p.handle(0, ConnId(2), offer(5), [2; 16]);
        let bad = p.next_watch_offer(0).unwrap();
        p.watch_result(&bad, 403);
        assert!(p.next_watch_offer(999).is_none());
        let good = p.next_watch_offer(1000).unwrap();
        assert_ne!(bad.ticket, good.ticket);
        assert_eq!(bad.key, good.key);
        p.watch_result(&good, 200);
        assert!(p.state().watchable);
    }
    #[test]
    fn the_same_room_is_watchable_again() {
        let mut p = setup();
        p.handle(0, ConnId(1), offer(4), [1; 16]);
        let first = p.next_watch_offer(0).unwrap();
        p.watch_result(&first, 200);
        let other = RoomCode("BCD345".into());
        announce(&mut p, 1, other.clone());
        assert!(!p.state().watchable);
        announce(&mut p, 2, code());
        assert!(p.state().watchable);
        announce(&mut p, 3, other.clone());
        p.handle(
            5000,
            ConnId(2),
            OfferWatch {
                room: other,
                ticket: WatchTicket([1; 16]),
            },
            [3; 16],
        );
        let second = p.next_watch_offer(5000).unwrap();
        assert_ne!(second.key, first.key);
        p.watch_result(&second, 200);
        announce(&mut p, 6000, code());
        assert!(!p.state().watchable);
        p.handle(6001, ConnId(1), offer(4), [7; 16]);
        let third = p.next_watch_offer(6001).unwrap();
        assert_eq!(third.key, first.key);
        p.watch_result(&third, 200);
        assert!(p.state().watchable);
    }
    #[test]
    fn one_room_always_gets_one_key() {
        let mut p = setup();
        p.handle(0, ConnId(1), offer(4), [7; 16]);
        let first = p.next_watch_offer(0).unwrap();
        for t in [1000, 3000, 8000, 18000, 119999] {
            assert!(p.next_watch_offer(t - 1).is_none() || t == 119999);
            if t != 119999 {
                let call = p.next_watch_offer(t).unwrap();
                assert_eq!(call.key, first.key);
                p.watch_result(&call, 503);
            }
        }
        assert!(p.next_watch_offer(120000).is_none());
    }
}
