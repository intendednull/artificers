//! One release clock for all viewers. A stalled sequencer can close many old
//! ticks together, so measure from actual closure, never from the tick number.
use super::*;
use crate::history::History;
use std::collections::VecDeque;

const DELAY: u64 = 5_000;
const BUCKET: u64 = 50;

#[derive(Clone, Debug, Default)]
pub(crate) struct Delay {
    released: Seq,
    due: VecDeque<(u64, Seq)>,
    tail: History,
    finishing: Vec<crate::MemberId>,
}

impl Delay {
    pub(super) fn can_finish(&self, member: crate::MemberId) -> bool {
        self.finishing.contains(&member) && self.tail.has_start()
    }
    pub(super) fn imported(phase: &Phase, now: u64) -> Self {
        let mut clock = Self::default();
        if let Phase::Live(l) = phase
            && !l.open_session
        {
            // No timestamps cross machines. Re-age even the newest imported byte.
            clock.record(now, l.next_seq);
        }
        clock
    }
    pub(crate) fn record(&mut self, now: u64, next: Seq) {
        while let Some(&(at, end)) = self.due.front() {
            if at > now {
                break;
            }
            self.released = end;
            self.due.pop_front();
        }
        let at = now
            .div_ceil(BUCKET)
            .saturating_mul(BUCKET)
            .saturating_add(DELAY);
        if let Some((last, end)) = self.due.back_mut()
            && *last >= at
        {
            *end = next;
        } else {
            self.due.push_back((at, next));
        }
    }
    pub(super) fn cutoff(&self, now: u64) -> Seq {
        self.due
            .iter()
            .take_while(|(at, _)| *at <= now)
            .last()
            .map_or(self.released, |(_, end)| *end)
    }
}

impl RoomCore {
    /// Active history or the frozen ending, including page capacity.
    pub fn history_bytes(&self) -> usize {
        match &self.phase {
            Phase::Live(l) => l.ring.bytes(),
            _ => self.delay.tail.bytes(),
        }
    }

    pub(super) fn viewer_setup(&self) -> LobbyState {
        let mut lobby = self.lobby();
        // Exclude owner changes, including who disconnected or took over bots.
        lobby.admin = SeatId(0);
        for seat in &mut lobby.seats {
            seat.owner = None;
            seat.ready = true;
        }
        lobby
    }

    pub(super) fn final_setup_due(&self, i: usize, now: u64) -> bool {
        matches!(self.phase, Phase::Over(_))
            && self.finished_at.is_some_and(|at| now >= at)
            && self.conns[i]
                .replay_next_seq
                .is_some_and(|next| self.delay.tail.end().is_some_and(|end| next >= end))
    }

    pub fn delayed_viewer(&self, id: ConnId) -> bool {
        self.conn_index(id).is_some_and(|i| self.conns[i].delayed)
    }

    pub fn live_watch_age(&self, now: u64) -> Option<u64> {
        let Phase::Live(l) = &self.phase else {
            return None;
        };
        (!l.open_session).then(|| {
            now.saturating_sub(l.start_ms)
                .max(u64::from(l.next_bundle_tick) * 1000 / 60)
        })
    }

    pub(crate) fn freeze_delayed(&mut self, now: u64) {
        if let Phase::Live(l) = &mut self.phase
            && self.conns.iter().any(|c| c.delayed)
        {
            self.delay.tail = std::mem::take(&mut l.ring);
            self.delay.finishing = self
                .conns
                .iter()
                .filter_map(|c| c.watcher.as_ref().map(|w| w.member))
                .collect();
            self.finished_at = Some(now.saturating_add(DELAY + BUCKET));
        }
    }

    pub(super) fn tick_delayed(
        &mut self,
        now: u64,
        budget: &mut impl FnMut(ConnId) -> usize,
        out: &mut Vec<Out>,
    ) {
        if !self.conns.iter().any(|c| c.delayed) {
            if !self.delay.tail.is_empty() && self.finished_at.is_some_and(|at| now >= at) {
                self.delay = Delay::default();
            }
            return;
        }
        if let Phase::Desynced(turn) = self.phase
            && self.finished_at.is_some_and(|t| now >= t)
            && !self.delay.tail.is_empty()
        {
            for c in self.conns.iter().filter(|c| c.delayed) {
                out.push(Out::Send(c.id, ServerMsg::Desync { turn }));
            }
            self.delay.tail = History::default();
        }
        if !self.paged {
            let ids: Vec<_> = self
                .conns
                .iter()
                .filter(|c| c.delayed)
                .map(|c| c.id)
                .collect();
            for id in ids {
                self.page_delayed(now, id, budget(id), out);
            }
        }
    }

    pub(super) fn page_delayed(&mut self, now: u64, id: ConnId, budget: usize, out: &mut Vec<Out>) {
        let Some(i) = self.conn_index(id) else { return };
        let Some(seq) = self.conns[i].replay_next_seq else {
            return;
        };
        // Only the final lobby broadcast reaches a Live viewer. It follows
        // this socket's last bundle and costs one normal roster frame.
        if budget > 0 && self.final_setup_due(i, now) {
            self.conns[i].replay_next_seq = None;
            out.push(Out::Send(id, ServerMsg::LobbyState(self.viewer_setup())));
            return;
        }
        let end = self.delay.cutoff(now);
        let ring = match &self.phase {
            Phase::Live(l) => &l.ring,
            _ => &self.delay.tail,
        };
        if matches!(self.phase, Phase::Desynced(_)) && ring.is_empty() {
            return;
        }
        let Some(items) = ring.portion(seq, end, budget.min(crate::LIVE_REPLAY_PAGE_ENTRIES))
        else {
            // A slow viewer never requests a snapshot or interferes with a player.
            err(out, id, ErrorCode::CannotWatch);
            out.push(Out::Close(id));
            self.drop_conn(now, now, id, out);
            return;
        };
        for item in items {
            out.push(Out::Send(
                id,
                ServerMsg::Log {
                    seq: item.seq,
                    entry: item.entry,
                },
            ));
            self.conns[i].replay_next_seq = Some(item.seq.saturating_add(1));
        }
    }
}
