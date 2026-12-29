//! Who made what hurts? (`--blame`)
//!
//! `SimEvent::Damage::by` names nobody for lava, fire, embers, acid, falls, slams and Gunpowder
//! that something hot set off. This follows every cell instead: a cell that moves keeps its
//! maker, one that a spell places belongs to the caster, and one that a reaction makes belongs to
//! whoever placed the fuel, or else to whoever placed the spark. The level's own cells and the
//! tide belong to the arena. It only reads the sim, so a duel ends on the same hash with it.
//!
//! A cast announced with [`Ledger::trap`] gets a tag of its own, which its bodies, waiting triggers and
//! cells keep for the rest of the match. What a trap does five turns later is then the trap's doing and not
//! that of its owner's last cast.
use sim::tables::MatTags;
use sim::{ArtificerView, Cell, CellFlags, DamageCause, Px, SeatId, Sim, SimEvent};
use std::collections::BTreeMap;

/// Nobody: the level, the weather and the tide.
const ARENA: u8 = 0;
/// A projectile this close is what placed a new cell.
const TOUCHING: i32 = 14;
const NEAR: i32 = 72;
/// A shove explains a fall or a slam for this long.
const SHOVE_TICKS: u32 = 150;

/// Health one player lost in the tick that just ended.
#[derive(Clone)]
pub struct Harm {
    pub victim: usize,
    /// [`ARENA`], a seat plus one, or a trap. See [`Ledger::seat_of`] and [`Ledger::trap_of`].
    tag: u8,
    pub amount: u32,
    pub kind: sim::DamageKind,
    /// It came with the damage tick, twice a second, and not from a direct hit.
    pub ticked: bool,
}

#[derive(Clone)]
pub struct Ledger {
    /// Who made each cell: [`ARENA`], the seat plus one, or a trap's tag.
    maker: Vec<u8>,
    prev: Vec<Cell>,
    bodies: Vec<(u8, Px)>,
    /// The seat whose cast went out last.
    caster: u8,
    hp: Vec<i32>,
    /// The last blast to reach each player, and the last thing that burned them.
    shove: Vec<(u32, u8)>,
    burn: Vec<u8>,
    /// Health each player lost since they last stood at full health, by "maker:cause".
    pub lost: Vec<BTreeMap<String, u32>>,
    /// The same as the last [`Ledger::saw`] returned, in the same order.
    pub harm: Vec<Harm>,
    /// Whose each trap is, as the seat plus one. Trap `i` has the tag `players + 1 + i`.
    traps: Vec<u8>,
    /// The tag of the cast that is about to go out.
    next: Option<u8>,
    /// Bodies and waiting triggers that came from a trap, by their id, and the lowest id nobody has yet.
    tagged: BTreeMap<u32, u8>,
    newest: u32,
    /// Every body and waiting trigger, the last `fresh` of them as of this tick, those before a tick older.
    spots: Vec<(u8, Px)>,
    fresh: usize,
    /// The last trap to lose a body or a trigger, and when.
    sprung: Option<(u32, u8)>,
}

fn live(sim: &Sim, c: Cell) -> bool {
    c.flags.intersects(CellFlags::BURNING | CellFlags::CHARGED)
        || sim
            .tables()
            .mat(c.mat)
            .is_some_and(|m| m.contact_damage.is_some())
}

fn fuel(sim: &Sim, c: Cell) -> bool {
    sim.tables().mat(c.mat).is_some_and(|m| {
        m.burn.is_some() || m.tags.intersects(MatTags::EXPLOSIVE | MatTags::HAZARD)
    })
}

fn far(a: Px, b: Px) -> i32 {
    (a.x - b.x).abs().max((a.y - b.y).abs())
}

fn hp(a: &ArtificerView) -> i32 {
    if a.alive { i32::from(a.hp) } else { 0 }
}

impl Ledger {
    pub fn new(sim: &Sim) -> Self {
        let actors = sim.artificers();
        let n = actors.len();
        Ledger {
            maker: vec![ARENA; sim.cells().len()],
            prev: sim.cells().to_vec(),
            bodies: Vec::new(),
            caster: ARENA,
            hp: actors.iter().map(hp).collect(),
            shove: vec![(0, ARENA); n],
            burn: vec![ARENA; n],
            lost: vec![BTreeMap::new(); n],
            harm: Vec::new(),
            traps: Vec::new(),
            next: None,
            tagged: BTreeMap::new(),
            newest: 0,
            spots: Vec::new(),
            fresh: 0,
            sprung: None,
        }
    }

    /// The cast `seat` makes in the tick about to be read is a trap. Returns its number, counted from 0,
    /// or `None` when there are too many to tell apart.
    pub fn trap(&mut self, seat: usize) -> Option<usize> {
        let i = self.traps.len();
        self.next = Some(u8::try_from(self.hp.len() + 1 + i).ok()?);
        self.traps.push(seat as u8 + 1);
        Some(i)
    }

    /// Which trap did this.
    pub fn trap_of(&self, harm: &Harm) -> Option<usize> {
        self.trap_index(harm.tag)
    }

    /// Whose spell did this, trap or not. `None` for the arena.
    pub fn seat_of(&self, harm: &Harm) -> Option<usize> {
        usize::from(self.owner(harm.tag)).checked_sub(1)
    }

    /// Whether a body or a trigger of this trap is still out there. A pool or a cloud without a trigger
    /// never is.
    pub fn waiting(&self, trap: usize) -> bool {
        self.tagged
            .values()
            .any(|tag| self.trap_index(*tag) == Some(trap))
    }

    fn trap_index(&self, tag: u8) -> Option<usize> {
        usize::from(tag).checked_sub(self.hp.len() + 1)
    }

    /// The seat plus one behind a tag, or [`ARENA`].
    fn owner(&self, tag: u8) -> u8 {
        self.trap_index(tag)
            .map_or(tag, |i| self.traps.get(i).copied().unwrap_or(ARENA))
    }

    /// Everything that flies or waits, with whoever is behind it. A new body on the tick of a cast is the
    /// caster's. A later one belongs to whichever thing of the same player was nearest to it.
    fn things(&mut self, sim: &Sim, cast: bool) -> Vec<(u8, Px)> {
        let bodies = sim.bodies();
        let ids = bodies.iter().map(|b| b.id.0);
        let ids = ids.chain(sim.pending_triggers().map(|w| w.id));
        let newest = ids.max().map_or(self.newest, |id| self.newest.max(id + 1));
        if self.traps.is_empty() {
            self.newest = newest;
            return bodies.iter().map(|b| (b.owner.0 + 1, b.pos)).collect();
        }
        let waits: Vec<_> = sim.pending_triggers().map(|w| (w.id, w.at)).collect();
        let mut tagged = BTreeMap::new();
        let mut spots = Vec::new();
        let all = bodies
            .iter()
            .map(|b| (b.id.0, Some(b.owner.0 + 1), b.pos))
            .chain(waits.iter().map(|&(id, at)| (id, None, at)));
        for (id, owner, at) in all {
            let tag = match self.tagged.get(&id) {
                Some(&tag) => tag,
                None if id < self.newest => owner.unwrap_or(ARENA),
                None => self.heir(owner, at, cast),
            };
            if self.trap_index(tag).is_some() {
                tagged.insert(id, tag);
            }
            spots.push((tag, at));
        }
        self.newest = newest;
        if let Some((_, &tag)) = self.tagged.iter().find(|(id, _)| !tagged.contains_key(*id)) {
            self.sprung = Some((sim.tick_count(), tag));
        }
        self.tagged = tagged;
        let flying = spots[..bodies.len()].to_vec();
        self.fresh = spots.len();
        self.spots.extend(spots);
        flying
    }

    fn heir(&self, owner: Option<u8>, at: Px, cast: bool) -> u8 {
        let theirs = |tag: u8| tag != ARENA && owner.is_none_or(|o| self.owner(tag) == o);
        let caster = Some(self.caster).filter(|tag| theirs(*tag));
        caster
            .filter(|_| cast)
            .or_else(|| self.nearest(at, theirs))
            .or(caster)
            .or(owner)
            .unwrap_or(ARENA)
    }

    fn nearest(&self, at: Px, which: impl Fn(u8) -> bool) -> Option<u8> {
        self.spots
            .iter()
            .filter(|(tag, _)| which(*tag))
            .map(|&(tag, p)| (far(p, at), tag))
            .min()
            .filter(|(d, _)| *d <= NEAR)
            .map(|(_, tag)| tag)
    }

    /// The sim names the player behind a hit or a blast. Say whether it was one of their traps: their
    /// nearest body or trigger, else the trap that has just gone off.
    fn which(&self, sim: &Sim, by: u8, at: Px) -> u8 {
        if self.traps.is_empty() {
            return by;
        }
        self.nearest(at, |tag| self.owner(tag) == by)
            .or_else(|| {
                let (when, tag) = self.sprung?;
                (self.owner(tag) == by && sim.tick_count() <= when + 2).then_some(tag)
            })
            .unwrap_or(by)
    }

    /// Read the tick that just ended. Returns what each player lost in it, as
    /// `(victim, "maker:cause", health)`, never counting past zero health.
    pub fn saw(&mut self, sim: &Sim, events: &[SimEvent]) -> Vec<(usize, String, u32)> {
        self.harm.clear();
        let mut cast = false;
        for ev in events {
            if let SimEvent::Cast { artificer, .. } = ev {
                self.caster = self.next.take().unwrap_or(artificer.0 + 1);
                cast = true;
            }
        }
        let now = self.things(sim, cast);
        let mut near = std::mem::take(&mut self.bodies);
        near.extend(&now);
        self.follow(sim, &near);
        let actors = sim.artificers();
        let mut out = Vec::new();
        for ev in events {
            match *ev {
                SimEvent::Explosion { at, radius } => {
                    let who = self.blast(sim, at);
                    for (i, a) in actors.iter().enumerate() {
                        if far(a.pos, at) <= i32::from(radius) + 16 {
                            self.shove[i] = (sim.tick_count(), who);
                        }
                    }
                }
                SimEvent::Respawned { artificer, .. } => {
                    let v = usize::from(artificer.0);
                    self.lost[v].clear();
                    self.hp[v] = actors.get(v).map_or(0, hp);
                }
                SimEvent::Damage {
                    artificer,
                    amount,
                    cause,
                    by,
                    at,
                    kind,
                    ticked,
                    ..
                } => {
                    let v = usize::from(artificer.0);
                    let Some(me) = actors.get(v) else { continue };
                    let who = by.map_or_else(
                        || self.unowned(sim, me, v, cause, events),
                        |s| self.which(sim, seat(s), at),
                    );
                    if matches!(
                        cause,
                        DamageCause::Contact { .. } | DamageCause::Status { .. }
                    ) {
                        self.burn[v] = who;
                    }
                    if by.is_some() && matches!(cause, DamageCause::Hit | DamageCause::Blast) {
                        self.shove[v] = (sim.tick_count(), who);
                    }
                    let took = i32::from(amount).min(self.hp[v]).max(0);
                    self.hp[v] -= took;
                    let side = match self.owner(who) {
                        ARENA => "arena",
                        w if usize::from(w) == v + 1 => "own",
                        _ => "rival",
                    };
                    let key = format!("{side}:{}", super::cause_name(sim.tables(), &cause));
                    if took > 0 {
                        *self.lost[v].entry(key.clone()).or_default() += took as u32;
                        out.push((v, key, took as u32));
                        self.harm.push(Harm {
                            victim: v,
                            tag: who,
                            amount: took as u32,
                            kind,
                            ticked,
                        });
                    }
                }
                _ => {}
            }
        }
        for (h, a) in self.hp.iter_mut().zip(&actors) {
            *h = hp(a);
        }
        self.bodies = now;
        self.spots.drain(..self.spots.len() - self.fresh);
        out
    }

    /// Carry each cell's maker over to where it went or what it became.
    fn follow(&mut self, sim: &Sim, near: &[(u8, Px)]) {
        let w = i32::from(sim.size().0);
        let cells = sim.cells();
        let same = |a: Cell, b: Cell| a.mat == b.mat && a.flags == b.flags;
        let mut next = Vec::new();
        for (i, (&c, &p)) in cells.iter().zip(&self.prev).enumerate() {
            if same(c, p) {
                continue;
            }
            if !live(sim, c) && !fuel(sim, c) {
                next.push((i, ARENA));
                continue;
            }
            let at = Px {
                x: i as i32 % w,
                y: i as i32 / w,
            };
            // Nearest first: where a cell like this one was a tick ago and no longer is.
            let (mut moved, mut like, mut spark) = (None, None, None);
            for r in 1..=4i32 {
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx.abs().max(dy.abs()) != r || !(0..w).contains(&(at.x + dx)) {
                            continue;
                        }
                        let j = i as i64 + i64::from(dy * w + dx);
                        let Some((&q, &who)) = usize::try_from(j)
                            .ok()
                            .and_then(|j| Some((self.prev.get(j)?, self.maker.get(j)?)))
                        else {
                            continue;
                        };
                        // Burning wood comes from the spark, not from the wood beside it.
                        let hot = live(sim, c);
                        if q.mat == c.mat && live(sim, q) == hot {
                            let still = cells[j as usize];
                            if still.mat != c.mat || live(sim, still) != hot {
                                moved = moved.or(Some(who));
                            }
                            like = like.or(Some(who));
                        }
                        if live(sim, q) {
                            spark = spark.or(Some(who));
                        }
                    }
                }
            }
            let body = near
                .iter()
                .map(|&(who, p)| (far(p, at), who))
                .min()
                .filter(|(d, _)| *d <= NEAR);
            let fuelled = (fuel(sim, p) && self.maker[i] != ARENA).then_some(self.maker[i]);
            let who = fuelled
                .or(moved)
                .or(body.filter(|(d, _)| *d <= TOUCHING).map(|b| b.1))
                .or(like)
                .or(spark)
                .or(body.map(|b| b.1))
                .unwrap_or(self.caster);
            next.push((i, who));
        }
        for (i, who) in next {
            self.maker[i] = who;
        }
        self.prev.copy_from_slice(cells);
    }

    /// Who placed most of the cells near `at` that `pick` accepts.
    fn most(
        &self,
        sim: &Sim,
        x: (i32, i32),
        y: (i32, i32),
        pick: impl Fn(Cell) -> bool,
    ) -> Option<u8> {
        let (w, h) = (i32::from(sim.size().0), i32::from(sim.size().1));
        let mut n = BTreeMap::new();
        for y in y.0.max(0)..=y.1.min(h - 1) {
            for x in x.0.max(0)..=x.1.min(w - 1) {
                let i = (y * w + x) as usize;
                if pick(sim.cells()[i]) {
                    *n.entry(self.maker[i]).or_insert(0) += 1;
                }
            }
        }
        n.into_iter().max_by_key(|&(_, k)| k).map(|(who, _)| who)
    }

    /// Who set off an explosion nobody is credited with.
    fn blast(&self, sim: &Sim, at: Px) -> u8 {
        let body = self.bodies.iter().map(|&(who, p)| (far(p, at), who)).min();
        body.filter(|(d, _)| *d <= TOUCHING)
            .map(|b| b.1)
            .or_else(|| {
                self.most(sim, (at.x - 6, at.x + 6), (at.y - 6, at.y + 6), |c| {
                    live(sim, c) || fuel(sim, c)
                })
            })
            .unwrap_or(self.caster)
    }

    fn unowned(
        &self,
        sim: &Sim,
        me: &ArtificerView,
        v: usize,
        cause: DamageCause,
        events: &[SimEvent],
    ) -> u8 {
        match cause {
            DamageCause::Storm | DamageCause::Tide | DamageCause::Crush => ARENA,
            DamageCause::Contact { mat } => {
                let burning = sim.tables().flags.burning_as == mat;
                let charged = sim.tables().flags.charged_as == mat;
                let hot = |c: Cell| {
                    c.mat == mat
                        || (burning && c.flags.contains(CellFlags::BURNING))
                        || (charged && c.flags.contains(CellFlags::CHARGED))
                };
                // The hitbox and the row under the feet, then a little further for cells that
                // moved on after they hurt.
                let (x, y) = (me.pos.x, me.pos.y);
                self.most(sim, (x - 4, x + 4), (y - 8, y + 8), hot)
                    .or_else(|| self.most(sim, (x - 9, x + 9), (y - 13, y + 13), hot))
                    .unwrap_or(self.burn[v])
            }
            DamageCause::Blast => events
                .iter()
                .filter_map(|e| match e {
                    SimEvent::Explosion { at, .. } => Some((far(*at, me.pos), *at)),
                    _ => None,
                })
                .min_by_key(|(d, _)| *d)
                .map_or(self.caster, |(_, at)| self.blast(sim, at)),
            DamageCause::Fall | DamageCause::Slam => {
                let (at, who) = self.shove[v];
                if at > 0 && sim.tick_count() - at <= SHOVE_TICKS {
                    who
                } else {
                    // Nobody pushed them: their own feet.
                    v as u8 + 1
                }
            }
            _ => self.burn[v],
        }
    }
}

fn seat(s: SeatId) -> u8 {
    s.0 + 1
}
