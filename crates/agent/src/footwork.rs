//! Where a bot stands and how it gets out of the way: the one place for its feet.
//!
//! [`Footwork`] looks at the world as a player would (what burns, what is about to run or fall
//! here, which clouds hurt, where shots in the air are heading) a few times a second, picks a
//! nearby place to stand and holds the keys that go there. It never plays the world forward. The
//! turn controller uses it for [`crate::Retreat::Dodge`] and the Live Trial bot between casts, so
//! a new way to move only has to be taught here.
//!
//! Integer-only and bounded: [`SPOTS`] places a side, each reading one hitbox and its
//! surroundings, and at most [`MAX_SHOTS`] shots followed for [`LOOK_AHEAD`] ticks.

use sim::buttons::{HOVER, LEFT, RIGHT};
use sim::tables::MatTags;
use sim::{ArtificerView, CellFlags, Px, Sim};

use crate::control::SAFE_DROP;
use crate::terrain::{GAS_BRINE_CONDUCT, gas_at_artificer};
use crate::world::{self, EDGE_MARGIN, H, W, blocks, dist, free, mat_at, stand_below, top_left};

/// Places looked at on each side, and how far apart.
const SPOTS: i32 = 9;
const STEP: i32 = 14;
/// How far hazards beside, below and above a place still matter.
const SPLASH: i32 = 22;
const OVERHEAD: i32 = 56;
/// Shots followed, and for how many ticks.
const MAX_SHOTS: usize = 24;
const LOOK_AHEAD: i32 = 90;
/// A shot that comes down this close to a place counts against it.
const BLAST: i32 = 52;
/// Gravity on a shot, in 1/256 px per tick each tick. Close enough to see where a lob comes down.
const DROP: i32 = 30;
/// Gunpowder this close is about to be a problem.
const POWDER: i32 = 40;
/// Gas densities that choke or burn, with room for the cloud to thicken. Charged fog strikes
/// anyone in it well before it chokes them.
const GAS_BAD: u16 = GAS_BRINE_CONDUCT;
/// A place this much better is worth walking to.
const WORTH_IT: i32 = 12;
/// Danger a bot with something else to do still reacts to.
const TROUBLE: i32 = 40;
/// Danger at which standing on the ground is worse than burning hover.
const TOO_HOT: i32 = 120;

/// What a bot cares about besides not getting hurt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Care {
    /// Ticks between looks around. A slow bot reacts late.
    pub delay: u8,
    /// With nothing to run from, prefer somewhere the nearest enemy cannot see.
    pub cover: bool,
}

/// One bot's feet: the choice it made last and when it looks again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Footwork {
    next: u32,
    goal: Option<i32>,
    hover: bool,
    /// Danger of the place it stood in when it last looked.
    here: i32,
    /// Danger a stride to the left and to the right of it.
    beside: [i32; 2],
}

impl Footwork {
    /// The movement keys for this tick.
    pub fn keys(&mut self, sim: &Sim, me: &ArtificerView, care: Care) -> u8 {
        let now = sim.tick_count();
        if now >= self.next {
            self.next = now + u32::from(care.delay.max(1));
            *self = Footwork {
                next: self.next,
                ..choose(sim, me, care)
            };
        }
        let Some(x) = self.goal else {
            return self.lift(me);
        };
        let dx = x - me.pos.x;
        if dx.abs() <= 3 {
            return self.lift(me);
        }
        let key = if dx > 0 { RIGHT } else { LEFT };
        let (px, py) = top_left(me);
        // A step too high to walk up, or fire on the way: go over it.
        let wall = !free(sim, px + dx.signum(), py) && !free(sim, px + dx.signum(), py - 3);
        let hop = me.hover > 0 && (self.hover || wall);
        if !hop && me.grounded && stroll(sim, me, dx.signum(), 6) == 0 {
            return 0;
        }
        key | if hop { HOVER } else { 0 }
    }

    /// Something here hurts, or is about to: moving comes before anything else.
    pub fn in_trouble(&self) -> bool {
        self.here >= TROUBLE && (self.goal.is_some() || self.hover)
    }

    /// A stride in `dir` would walk into something worse than here.
    pub fn trouble_ahead(&self, dir: i32) -> bool {
        self.beside[usize::from(dir > 0)] >= self.here.max(TROUBLE)
    }

    fn lift(&self, me: &ArtificerView) -> u8 {
        if self.hover && me.hover > 0 { HOVER } else { 0 }
    }
}

struct Looks<'a> {
    sim: &'a Sim,
    /// Health a second each material takes, by id.
    burn: Vec<i32>,
    /// Materials that explode, by id.
    powder: Vec<bool>,
    shots: Vec<Px>,
    gas: Option<sim::GasSnapshot>,
    foe: Option<Px>,
}

impl<'a> Looks<'a> {
    fn new(sim: &'a Sim, me: &ArtificerView) -> Self {
        let t = sim.tables();
        let burn = t
            .materials
            .iter()
            .map(|m| m.contact_damage.map_or(0, |d| i32::from(d.hp_per_second)))
            .collect();
        let powder = t
            .materials
            .iter()
            .map(|m| m.tags.contains(MatTags::EXPLOSIVE))
            .collect();
        let shots = sim
            .bodies()
            .iter()
            .take(MAX_SHOTS)
            .map(|b| comes_down(sim, b.pos, b.vx, b.vy))
            .collect();
        let foe = sim
            .artificers()
            .into_iter()
            .filter(|a| a.team != me.team && a.alive && a.hp > 0)
            .min_by_key(|a| (dist(a.pos.x - me.pos.x, a.pos.y - me.pos.y), a.id))
            .map(|a| a.pos);
        Looks {
            sim,
            burn,
            powder,
            shots,
            gas: sim.gas_snapshot(),
            foe,
        }
    }

    /// Health a second from the cell at `(x, y)`.
    fn heat(&self, x: i32, y: i32) -> i32 {
        let Some(m) = mat_at(self.sim, x, y) else {
            return 0;
        };
        let own = self.burn.get(usize::from(m.0)).copied().unwrap_or(0);
        let i = y as usize * usize::from(self.sim.size().0) + x as usize; // on the grid
        let flags = self
            .sim
            .cells()
            .get(i)
            .map_or(CellFlags::empty(), |c| c.flags);
        let burning = if flags.contains(CellFlags::BURNING) {
            6
        } else {
            0
        };
        let charged = if flags.contains(CellFlags::CHARGED) {
            60
        } else {
            0
        };
        own.max(burning).max(charged)
    }

    /// Danger of standing with the hitbox centred on `at`: 0 is safe, 30 a second in lava is
    /// a few hundred.
    fn danger(&self, me: &ArtificerView, at: Px) -> i32 {
        let (left, top) = (at.x - W / 2, at.y - H / 2);
        let (mut touch, mut near, mut above) = (0, 0, 0);
        for y in (top - OVERHEAD..=top + H + SPLASH / 2).step_by(2) {
            for x in (left - SPLASH..=left + W + SPLASH).step_by(2) {
                let h = self.heat(x, y);
                if h == 0 {
                    continue;
                }
                let dx = (left - x).max(x - (left + W - 1)).max(0);
                let dy = (top - y).max(y - (top + H)).max(0);
                if dx <= 1 && dy <= 1 {
                    touch = touch.max(h);
                } else if dy <= SPLASH && y <= top + H + 2 {
                    // It runs and splashes: the nearer the worse.
                    near = near.max(h * (SPLASH + 6 - dx.max(dy)).max(0) / SPLASH);
                } else if dx <= 4 && y < top {
                    above = above.max(h);
                }
            }
        }
        let mut fuse = 0;
        for y in (at.y - POWDER..=at.y + POWDER).step_by(4) {
            for x in (at.x - POWDER..=at.x + POWDER).step_by(4) {
                let m = mat_at(self.sim, x, y).map_or(0, |m| usize::from(m.0));
                if self.powder.get(m).copied().unwrap_or(false) {
                    fuse = fuse.max(POWDER + 8 - dist(x - at.x, y - at.y));
                }
            }
        }
        let gas = self.gas.as_ref().map_or(0, |g| {
            let there = ArtificerView { pos: at, ..*me };
            let s = gas_at_artificer(g, self.sim.size(), &there);
            // Loose fuel gas is only a flame wave waiting for a spark.
            let worst = s.flame.max(s.brine).max(s.miasma / 2);
            if worst >= GAS_BAD {
                60 + i32::from(worst / 16)
            } else {
                i32::from(worst / 12)
            }
        });
        let shots: i32 = self
            .shots
            .iter()
            .map(|s| (BLAST - dist(s.x - at.x, s.y - at.y)).max(0) * 3)
            .sum();
        touch * 10 + near * 4 + above * 3 + fuse.max(0) * 4 + gas + shots.min(400)
    }
}

/// Pixels a player could walk in `dir`, through anything that hurts: only a wall too high to
/// step up or a drop with no ground within [`SAFE_DROP`] stops them. [`world::walk_room`] also
/// stops at the first hot cell, which leaves a bot already standing in lava with nowhere to go.
fn stroll(sim: &Sim, me: &ArtificerView, dir: i32, limit: i32) -> i32 {
    let (mut px, mut py) = top_left(me);
    for n in 0..limit {
        if world::near_edge(sim, px, dir) {
            return n;
        }
        px += dir;
        let Some(up) = (0..=3).find(|k| free(sim, px, py - k)) else {
            return n;
        };
        py -= up;
        let ground = (py..=py + SAFE_DROP).find(|y| world::support(sim, px, *y).is_some());
        let Some(ground) = ground else {
            return n;
        };
        py = ground;
    }
    limit
}

/// Where a shot in the air ends, as far as an eye can tell.
fn comes_down(sim: &Sim, from: Px, vx: i32, vy: i32) -> Px {
    let (mut x, mut y, mut vy) = (from.x * 256, from.y * 256, vy);
    let mut at = from;
    for _ in 0..LOOK_AHEAD {
        x += vx;
        y += vy;
        vy += DROP;
        let next = Px {
            x: x / 256,
            y: y / 256,
        };
        if blocks(sim, next.x, next.y) {
            break;
        }
        at = next;
    }
    at
}

/// The place to go (`None`: stay) and whether to leave the ground for it.
fn choose(sim: &Sim, me: &ArtificerView, care: Care) -> Footwork {
    let looks = Looks::new(sim, me);
    let here = looks.danger(me, me.pos);
    let exposed = |at: Px| {
        care.cover
            && looks
                .foe
                .is_some_and(|f| world::line_of_sight(sim, at, f).is_none())
    };
    let cost = |danger: i32, at: Px, k: i32| danger + k + if exposed(at) { 14 } else { 0 };
    let mut beside = [0; 2];
    // Going anywhere has to be clearly better than staying.
    let mut best = (cost(here, me.pos, 0) - WORTH_IT, None, false);
    let (w, _) = sim.size();
    let reach = i32::from(me.hover);
    for dir in [-1, 1] {
        let room = stroll(sim, me, dir, SPOTS * STEP);
        let (mut on_the_way, mut hot_way) = (0, false);
        for k in 1..=SPOTS {
            let x = me.pos.x + dir * k * STEP;
            if x < EDGE_MARGIN + W || x > i32::from(w) - EDGE_MARGIN - W {
                break;
            }
            let walk = k * STEP <= room;
            // Beyond the walk there has to be fuel left to fly it, and footing at the end.
            if !walk && k * STEP > reach {
                break;
            }
            let Some(y) = stand_below(sim, x, me.pos.y - 24) else {
                continue;
            };
            if y - me.pos.y > SAFE_DROP {
                continue;
            }
            let at = Px { x, y };
            let danger = looks.danger(me, at);
            if k == 1 {
                beside[usize::from(dir > 0)] = danger;
            }
            // Crossing a hot patch costs a little of what standing in it would.
            let c = cost(danger, at, k) + on_the_way / 8;
            if c < best.0 {
                best = (c, Some(x), !walk || hot_way);
            }
            on_the_way = on_the_way.max(danger);
            hot_way |= danger >= TOO_HOT;
        }
    }
    let standing_in_it = here >= TOO_HOT && looks.heat(me.pos.x, me.pos.y + H / 2 + 1) > 0;
    let (goal, hover) = match best {
        (_, Some(x), hover) => (Some(x), hover || standing_in_it),
        // Nowhere better: at least get off the ground.
        _ => (None, standing_in_it),
    };
    Footwork {
        next: 0,
        goal,
        hover,
        here,
        beside,
    }
}
