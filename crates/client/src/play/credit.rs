//! Whose knockout it is in a Live Trial: one rule for the match summary and the cast log, in both
//! modes. It is the rule by which the simulation takes a leader's life. In turns this decides only
//! about falling pieces.

use std::collections::BTreeMap;

use sim::{ArtificerId, DamageCause, KNOCKOUT_CREDIT_TICKS, SeatId, SimEvent, tables::StatusKind};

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

/// A spell's claim: whose, and the tick of the hit.
pub(crate) type Claim = (SeatId, u32);

/// The finale's one rule, for the summary, the cast log and the replay: a spell that hit or stained somebody keeps
/// what follows from it, and what has no spell behind it is nobody's.
///
/// What follows: a status, as long as it lasts, if it began within a damage tick of a hit, and the flash of an oiled
/// coat. Other harm without an owner within a damage tick of a hit. A fall or the lava within five seconds of one. The
/// knockout goes with the harm that was fatal. It is the same for one's own spell, which is then self-damage.
///
/// The simulation tells of hits. It doesn't tell whose pool somebody stands in, or who dug a floor away: a player
/// who digs away their own floor in the finale falls by nobody's hand, unless their spell also hit them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Claims {
    /// The Storm strikes or the lava rises. It never ends before the match.
    pub finale: bool,
    hits: BTreeMap<u8, Claim>,
    /// By Artificer and status.
    statuses: BTreeMap<(u8, u8), Claim>,
    /// Whose harm was fatal. The knockout can follow many ticks later.
    fatal: BTreeMap<u8, Option<Claim>>,
}

impl Claims {
    /// Takes in a whole tick's hits first: a status can be reported before the hit that brought it.
    pub fn note(&mut self, events: &[SimEvent], tick: u32) {
        for e in events {
            if let SimEvent::Damage {
                artificer,
                by: Some(by),
                amount: 1..,
                ..
            } = *e
            {
                self.hits.insert(artificer.0, (by, tick));
            }
        }
    }

    fn hit(&self, victim: ArtificerId, tick: u32, within: u32) -> Option<Claim> {
        let hit = self.hits.get(&victim.0).copied();
        hit.filter(|&(_, at)| tick.wrapping_sub(at) <= within)
    }

    /// Then each event in its order.
    pub fn follow(&mut self, e: &SimEvent, tick: u32) {
        let (victim, status) = match *e {
            SimEvent::StainChanged {
                artificer,
                stain,
                gauge: 0,
            } => {
                self.statuses.remove(&(artificer.0, stain));
                return;
            }
            SimEvent::StainChanged {
                artificer, stain, ..
            } => (artificer, stain),
            SimEvent::StatusApplied { artificer, status } => (artificer, status),
            // Fire on an oiled coat: whoever brought one of the two has the burn as well.
            SimEvent::Damage {
                artificer,
                cause: DamageCause::Inferno,
                by: None,
                ..
            } => {
                if let Some(claim) = self.behind(artificer, DamageCause::Inferno, tick) {
                    let burning = StatusKind::Burning as u8;
                    self.statuses.insert((artificer.0, burning), claim);
                }
                return;
            }
            _ => return,
        };
        if let Some(claim) = self.hit(victim, tick, sim::DAMAGE_TICK) {
            self.statuses.insert((victim.0, status), claim);
        }
    }

    /// Whose is this harm? By the simulation's word, else by the rule. `last`: it took the last health.
    pub fn harm(
        &mut self,
        victim: ArtificerId,
        cause: DamageCause,
        by: Option<SeatId>,
        last: bool,
        tick: u32,
    ) -> Option<Claim> {
        let claim = by.map(|by| (by, tick));
        let claim = claim.or_else(|| self.behind(victim, cause, tick));
        if last {
            self.finished(victim, claim);
        }
        claim
    }

    /// The spell behind harm that the simulation gives no owner.
    fn behind(&self, victim: ArtificerId, cause: DamageCause, tick: u32) -> Option<Claim> {
        let status = |k: u8| self.statuses.get(&(victim.0, k)).copied();
        let hit = self.hit(victim, tick, sim::DAMAGE_TICK);
        match cause {
            DamageCause::Status { stain } => status(stain).or(hit),
            DamageCause::Inferno => hit.or(status(StatusKind::Oiled as u8)),
            DamageCause::Fall | DamageCause::Slam | DamageCause::Tide => {
                self.hit(victim, tick, KNOCKOUT_CREDIT_TICKS)
            }
            _ => hit,
        }
    }

    /// This harm took the last health of `victim`.
    pub fn finished(&mut self, victim: ArtificerId, claim: Option<Claim>) {
        self.fatal.insert(victim.0, claim);
    }

    /// Settles a knockout, or a fall out of the arena: whose it is, if anybody's. `None` outside this rule, also if
    /// the fatal harm came just before the finale.
    /// The next life starts without a claim.
    pub fn take(&mut self, victim: ArtificerId, fell: bool, tick: u32) -> Option<Option<Claim>> {
        let pushed = self.hit(victim, tick, KNOCKOUT_CREDIT_TICKS);
        self.hits.remove(&victim.0);
        self.statuses.retain(|k, _| k.0 != victim.0);
        let fatal = self.fatal.remove(&victim.0);
        fatal.or((self.finale && fell).then_some(pushed))
    }
}
