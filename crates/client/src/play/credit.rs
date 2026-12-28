//! Whose knockout it is in a Live Trial: one rule for the match summary and the cast log, in both
//! modes. It is the rule by which the simulation takes a leader's life. In turns this decides only
//! about falling pieces.

use sim::{ArtificerId, KNOCKOUT_CREDIT_TICKS, SeatId, SimEvent};

/// The last rival who hurt each Artificer in its current life, and when. The simulation forgets it
/// within the tick of the knockout and reports only a life that moves, so the page keeps its own.
/// Nobody else is ever credited: a cast that happens to run while the world knocks somebody out
/// proves nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LiveCredit(Vec<Option<(SeatId, u32)>>);

impl LiveCredit {
    /// Takes in a whole tick before any knockout of that tick is looked at, as the simulation does.
    /// `rival` says whether a seat plays against an Artificer.
    pub fn note(
        &mut self,
        events: &[SimEvent],
        tick: u32,
        rival: impl Fn(SeatId, ArtificerId) -> bool,
    ) {
        for e in events {
            if let SimEvent::Damage {
                artificer,
                by: Some(by),
                amount: 1..,
                ..
            } = *e
                && rival(by, artificer)
            {
                let i = usize::from(artificer.0);
                if self.0.len() <= i {
                    self.0.resize(i + 1, None);
                }
                self.0[i] = Some((by, tick));
            }
        }
    }

    /// The rival with a claim on `victim` now, and the tick of their hit.
    pub fn rival(&self, victim: ArtificerId, tick: u32) -> Option<(SeatId, u32)> {
        let hit = self.0.get(usize::from(victim.0)).copied().flatten();
        hit.filter(|&(_, at)| tick.wrapping_sub(at) <= KNOCKOUT_CREDIT_TICKS)
    }

    /// Settles a knockout of `victim`. The next life starts without a claim.
    pub fn take(&mut self, victim: ArtificerId, tick: u32) -> Option<(SeatId, u32)> {
        let hit = self.rival(victim, tick);
        if let Some(claim) = self.0.get_mut(usize::from(victim.0)) {
            *claim = None;
        }
        hit
    }
}

/// Turns: a falling piece counts for the last cast. The simulation doesn't know who cut it loose,
/// but the world moves only for a while after each cast or pass. That cast keeps the credit when
/// the turn changes during the fall. A rope that one player lit can burn through after the next
/// one's cast, which then gets the credit: a known limit.
///
/// `T` is what the summary or the cast log needs to find the caster again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LastCast<T> {
    last: Option<T>,
    /// Who a piece has finished, and by whose cast. The knockout can follow many ticks later.
    crushed: Vec<(ArtificerId, Option<T>)>,
}

impl<T> Default for LastCast<T> {
    fn default() -> Self {
        Self {
            last: None,
            crushed: Vec::new(),
        }
    }
}

impl<T: Copy> LastCast<T> {
    pub fn cast(&mut self, by: T) {
        self.last = Some(by);
    }

    pub fn last(&self) -> Option<T> {
        self.last
    }

    /// A piece took the last health of `victim`.
    pub fn crushed(&mut self, victim: ArtificerId) {
        self.crushed.retain(|c| c.0 != victim);
        self.crushed.push((victim, self.last));
    }

    /// Settles a knockout: `None` unless a piece did it, else whose cast it was, if anybody's.
    pub fn take(&mut self, victim: ArtificerId) -> Option<Option<T>> {
        let i = self.crushed.iter().position(|c| c.0 == victim)?;
        Some(self.crushed.swap_remove(i).1)
    }
}
