//! Who made what hurts? (`--blame`)
//!
//! `SimEvent::Damage::by` names nobody for lava, fire, embers, acid, falls, slams and Gunpowder
//! that something hot set off. This follows every cell instead: a cell that moves keeps its
//! maker, one that a spell places belongs to the caster, and one that a reaction makes belongs to
//! whoever placed the fuel, or else to whoever placed the spark. The level's own cells and the
//! tide belong to the arena. It only reads the sim, so a duel ends on the same hash with it.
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

pub struct Ledger {
    /// Who made each cell: [`ARENA`], or the seat plus one.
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
        }
    }

    /// Read the tick that just ended. Returns what each player lost in it, as
    /// `(victim, "maker:cause", health)`, never counting past zero health.
    pub fn saw(&mut self, sim: &Sim, events: &[SimEvent]) -> Vec<(usize, String, u32)> {
        for ev in events {
            if let SimEvent::Cast { artificer, .. } = ev {
                self.caster = artificer.0 + 1;
            }
        }
        let now: Vec<_> = sim
            .bodies()
            .iter()
            .map(|b| (b.owner.0 + 1, b.pos))
            .collect();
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
                    ..
                } => {
                    let v = usize::from(artificer.0);
                    let Some(me) = actors.get(v) else { continue };
                    let who = by.map_or_else(|| self.unowned(sim, me, v, cause, events), seat);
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
                    let side = match who {
                        ARENA => "arena",
                        w if usize::from(w) == v + 1 => "own",
                        _ => "rival",
                    };
                    let key = format!("{side}:{}", super::cause_name(sim.tables(), &cause));
                    if took > 0 {
                        *self.lost[v].entry(key.clone()).or_default() += took as u32;
                        out.push((v, key, took as u32));
                    }
                }
                _ => {}
            }
        }
        for (h, a) in self.hp.iter_mut().zip(&actors) {
            *h = hp(a);
        }
        self.bodies = now;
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
            DamageCause::Tide => ARENA,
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
