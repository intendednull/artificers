//! The way to a place with a shot, for a Live Trial bot that has lost sight of everyone.
//!
//! [`Search`] spreads out from where the bot stands, nearest places first, over a grid of
//! [`CELL`] px cells, and stops at the first footing from which a rival is in sight. It keeps count of the fuel since the last
//! footing, so it only finds ways that can be flown. Rock costs extra: such a way has to be dug. A
//! search never looks at more than [`POPS`] cells a tick and is carried on in the next one.
//!
//! [`Way`] then goes along it: waits for the fuel a flight takes, says what to dig, and gives up as soon as it
//! is off the way or gets nowhere.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use sim::buttons::{HOVER, LEFT, RIGHT};
use sim::{ArtificerView, Px, Sim};

use crate::stride::lifts;
use crate::world::{self, EDGE_MARGIN, H, W, dist, free, line_of_sight, support};

/// Side of a search cell, px. As wide as a body.
const CELL: i32 = 8;
/// Cells looked at in one tick.
const POPS: usize = 120;
/// Nobody goes this close to the bottom of the map on purpose where there is no floor.
const BOTTOM: i32 = 24;
/// Ticks a cell takes on foot or in the air, and falling. Rock takes a spell and some waiting.
const STEP: u32 = 8;
const FALL: u32 = 4;
const ROCK: u32 = 90;
/// What burns or bites is gone through only if the way around is much longer.
const HOT: u32 = 50;
/// Metal and bedrock, which nothing in a spellbook cuts.
const TOO_HARD: u8 = 160;
/// Fuel of 100 a flight may take between two footings, and what a jump saves.
const TANK: i32 = 88;
const JUMP: i32 = 14;
/// From how near and how far a rival in sight makes a good place.
const NEAR: i32 = 56;
const FAR: i32 = 280;
/// Without any place like that, one that is this much nearer to a rival will do.
const NEARER: i32 = 40;
/// A place that turned out no good, and how far around it none is better.
const BAD_PX: i32 = 40;
const BAD_KEPT: usize = 4;
/// Cells it got stuck at, kept for the next searches.
const SHUT_KEPT: usize = 8;
/// Ticks on one spot of the ground before it tries a jump.
const HOP_AFTER: u32 = 20;
/// Close enough to a point of the way to go on to the next, sideways and up or down.
const AT: (i32, i32) = (5, 9);
/// Points ahead looked at for a short cut, and how far off the way is lost.
const SKIP: usize = 5;
const LOST_PX: i32 = 44;
/// Longest time for one point of the way, in ticks, on top of waiting for fuel.
const PATIENCE: u32 = 100;
/// And for the fuel. A full tank takes 92.
const FILL: u32 = 130;
/// Longest time for one wall.
const DIG_PATIENCE: u32 = 180;
/// Digs what is this near along the way.
const DIG_FROM: i32 = 90;

/// Somewhere a body fits, or rock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Room {
    Unknown,
    /// Not to be entered: too hard, burning, or at the edge of the map.
    Never,
    Rock,
    Air(Px),
    /// Something to stand on.
    Hold(Px),
}

#[derive(Clone, Copy, Debug)]
struct Node {
    room: Room,
    /// Something there burns or bites.
    hot: bool,
    price: u32,
    fuel: i32,
    from: u32,
    done: bool,
}

const NONE: u32 = u32::MAX;

#[derive(Clone, Debug)]
struct Search {
    start: Px,
    cols: i32,
    rows: i32,
    pull: i32,
    nodes: Vec<Node>,
    heap: BinaryHeap<Reverse<(u32, u32)>>,
    bad: Vec<Px>,
    /// Up out of the tide, wherever that is: no lower than this.
    above: Option<i32>,
    /// It may count on digging.
    digs: bool,
    /// The footing nearest to a rival so far, and how near.
    near: Option<(i32, usize)>,
}

enum Found {
    /// Not done yet.
    Going,
    Way(Way),
    /// There is no way to anywhere better.
    Nothing,
}

impl Search {
    /// From where `me` stands. Places near one of `bad` don't count.
    fn new(
        sim: &Sim,
        me: &ArtificerView,
        pull: u16,
        bad: &[Px],
        shut: &[Px],
        above: Option<i32>,
    ) -> Search {
        let (gw, gh) = sim.size();
        let (cols, rows) = (i32::from(gw) / CELL, i32::from(gh) / CELL);
        let empty = Node {
            room: Room::Unknown,
            hot: false,
            price: u32::MAX,
            fuel: 0,
            from: NONE,
            done: false,
        };
        let mut search = Search {
            start: me.pos,
            cols,
            rows,
            pull: i32::from(pull),
            nodes: vec![empty; (cols * rows).max(1) as usize], // both positive
            heap: BinaryHeap::new(),
            bad: bad.to_vec(),
            above,
            digs: true,
            near: None,
        };
        let i = search.cell(me.pos);
        search.nodes[i].room = Room::Hold(me.pos);
        search.nodes[i].price = 0;
        search.heap.push(Reverse((0, i as u32)));
        for p in shut {
            let j = search.cell(*p);
            if j != i {
                search.nodes[j].room = Room::Never;
            }
        }
        search
    }

    fn cell(&self, p: Px) -> usize {
        let col = (p.x / CELL).clamp(0, self.cols - 1);
        let row = (p.y / CELL).clamp(0, self.rows - 1);
        (row * self.cols + col) as usize
    }

    fn room(&mut self, sim: &Sim, i: usize) -> Room {
        if self.nodes[i].room == Room::Unknown {
            let at = Px {
                x: i as i32 % self.cols * CELL + CELL / 2,
                y: i as i32 / self.cols * CELL + CELL / 2,
            };
            self.nodes[i].room = look(sim, at);
            self.nodes[i].hot = hot(sim, at);
        }
        self.nodes[i].room
    }

    /// One tick's worth of searching.
    fn go_on(&mut self, sim: &Sim, me: &ArtificerView, foes: &[ArtificerView]) -> Found {
        for _ in 0..POPS {
            let Some(Reverse((price, i))) = self.heap.pop() else {
                // Nowhere with a shot: then nearer to somebody, if that is any nearer.
                let gap = |p: Px| {
                    foes.iter()
                        .map(|f| dist(f.pos.x - p.x, f.pos.y - p.y))
                        .min()
                };
                return match self.near {
                    Some((left, i)) if gap(self.start).is_some_and(|g| left + NEARER <= g) => {
                        Found::Way(self.way(i, sim.tick_count(), me))
                    }
                    _ => Found::Nothing,
                };
            };
            let i = i as usize;
            if self.nodes[i].done {
                continue;
            }
            self.nodes[i].done = true;
            let here = self.nodes[i];
            if let Room::Hold(p) = here.room
                && !here.hot
                && dist(p.x - self.start.x, p.y - self.start.y) >= CELL * 2
                && !self.bad.iter().any(|b| dist(b.x - p.x, b.y - p.y) < BAD_PX)
            {
                if let Some(line) = self.above {
                    if p.y <= line {
                        return Found::Way(self.way(i, sim.tick_count(), me));
                    }
                } else {
                    for f in foes {
                        let far = dist(f.pos.x - p.x, f.pos.y - p.y);
                        if (NEAR..=FAR).contains(&far) && line_of_sight(sim, p, f.pos).is_none() {
                            return Found::Way(self.way(i, sim.tick_count(), me));
                        }
                        if self.near.is_none_or(|(least, _)| far < least) {
                            self.near = Some((far, i));
                        }
                    }
                }
            }
            let (col, row) = (i as i32 % self.cols, i as i32 / self.cols);
            for (dx, dy) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, 1),
                (1, -1),
                (-1, -1),
            ] {
                let (c, r) = (col + dx, row + dy);
                if c < 0 || r < 0 || c >= self.cols || r >= self.rows {
                    continue;
                }
                let j = (r * self.cols + c) as usize;
                if self.nodes[j].done {
                    continue;
                }
                let stands = matches!(here.room, Room::Hold(_));
                let burns = if dy > 0 {
                    0
                } else {
                    i32::from(dx != 0) * self.pull / 25 + i32::from(dy < 0) * 4
                };
                let used = if stands { -JUMP } else { here.fuel } + burns;
                let (fuel, extra) = match self.room(sim, j) {
                    Room::Unknown | Room::Never => continue,
                    // Rock is dug from where one stands, straight ahead.
                    Room::Rock if !self.digs || (dx != 0 && dy != 0) => continue,
                    Room::Rock => (0, ROCK),
                    // The tank fills up again there.
                    Room::Hold(_) => (0, if stands { 0 } else { used.max(0) as u32 }),
                    Room::Air(_) => (used, 0),
                };
                if used > TANK {
                    continue;
                }
                let burn = if self.nodes[j].hot { HOT } else { 0 };
                let next = price + if dy > 0 { FALL } else { STEP } + extra + burn;
                let node = &mut self.nodes[j];
                if next < node.price {
                    node.price = next;
                    node.fuel = fuel;
                    node.from = i as u32;
                    self.heap.push(Reverse((next, j as u32)));
                }
            }
        }
        Found::Going
    }

    fn way(&self, goal: usize, now: u32, me: &ArtificerView) -> Way {
        let mut points = Vec::new();
        let mut i = goal;
        // What the flight ahead takes, from its last point back to where it starts.
        let mut need = 0;
        while points.len() < self.nodes.len() {
            let node = self.nodes[i];
            let (at, kind) = match node.room {
                Room::Hold(p) => (p, Kind::Hold),
                Room::Air(p) => (p, Kind::Air),
                _ => (
                    Px {
                        x: i as i32 % self.cols * CELL + CELL / 2,
                        y: i as i32 / self.cols * CELL + CELL / 2,
                    },
                    Kind::Rock,
                ),
            };
            if kind == Kind::Air {
                need = need.max(node.fuel);
            }
            points.push(Point {
                at,
                cell: Px {
                    x: i as i32 % self.cols * CELL + CELL / 2,
                    y: i as i32 / self.cols * CELL + CELL / 2,
                },
                kind,
                need: need.max(0),
            });
            if kind != Kind::Air {
                need = 0;
            }
            if node.from == NONE {
                break;
            }
            i = node.from as usize;
        }
        points.reverse();
        Way {
            goal: points.last().map_or(me.pos, |p| p.at),
            points,
            next: 0,
            since: now,
            filled: 0,
        }
    }
}

/// Something in the cell around `c` burns or bites, or it is close to where the map ends.
fn hot(sim: &Sim, c: Px) -> bool {
    let (gw, gh) = sim.size();
    if c.x - W / 2 < EDGE_MARGIN
        || c.x + W / 2 > i32::from(gw) - EDGE_MARGIN
        || (c.y + BOTTOM > i32::from(gh) && world::stand_below(sim, c.x, c.y).is_none())
    {
        return true;
    }
    [0, H / 2, -H / 2]
        .iter()
        .any(|dy| world::mat_at(sim, c.x, c.y + dy).is_some_and(|m| world::dangerous(sim, m)))
}

/// What the cell around `c` is.
fn look(sim: &Sim, c: Px) -> Room {
    let (gw, gh) = sim.size();
    if c.x - W / 2 < 2
        || c.x + W / 2 > i32::from(gw) - 2
        || c.y < H
        || c.y + H / 2 + 2 > i32::from(gh)
    {
        return Room::Never;
    }
    // A body fits in gaps hardly wider than itself: every pixel counts sideways.
    let spot = [0, -1, 1, -2, 2, -3, 3]
        .iter()
        .flat_map(|dx| [0, -3, 3].map(|dy| (c.x + dx, c.y + dy)))
        .find(|(x, y)| free(sim, x - W / 2, y - H / 2));
    let Some((x, y)) = spot else {
        let hard = [(0, 0), (0, -6), (0, 6), (-3, 0), (3, 0)]
            .iter()
            .any(|(dx, dy)| {
                world::mat_at(sim, c.x + dx, c.y + dy)
                    .and_then(|m| sim.tables().mat(m))
                    .is_some_and(|m| m.phase == sim::Phase::Solid && m.hardness > TOO_HARD)
            });
        return if hard { Room::Never } else { Room::Rock };
    };
    let (px, py) = (x - W / 2, y - H / 2);
    for k in 0..=CELL {
        if support(sim, px, py + k).is_some() {
            return Room::Hold(Px { x, y: y + k });
        }
    }
    Room::Air(Px { x, y })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Hold,
    Air,
    Rock,
}

#[derive(Clone, Copy, Debug)]
struct Point {
    at: Px,
    /// The middle of the search cell it belongs to.
    cell: Px,
    kind: Kind,
    /// Fuel from here to the next footing.
    need: i32,
}

#[derive(Clone, Debug)]
struct Way {
    goal: Px,
    points: Vec<Point>,
    next: usize,
    /// When it came to the last point.
    since: u32,
    /// Ticks it has waited for fuel there.
    filled: u32,
}

/// What to do on the way this tick.
enum Go {
    Keys(u8),
    /// Stand here and make a hole there.
    Dig(Px),
    /// It is there.
    There,
    /// Off the way, or stuck.
    Lost,
    /// The rock won't open.
    Shut(Px),
}

impl Way {
    fn go(&mut self, sim: &Sim, me: &ArtificerView) -> Go {
        let now = sim.tick_count();
        let near = |p: &Point| {
            let (dx, dy) = ((p.at.x - me.pos.x).abs(), p.at.y - me.pos.y);
            dx <= AT.0 && (dy.abs() <= AT.1 || (me.grounded && (0..=2 * CELL).contains(&dy)))
        };
        // The furthest of the next few it has come to.
        let end = (self.next + SKIP).min(self.points.len());
        if let Some(k) = (self.next..end).rev().find(|&k| near(&self.points[k])) {
            self.next = k + 1;
            self.since = now;
            self.filled = 0;
        }
        let Some(p) = self.points.get(self.next).copied() else {
            return if me.grounded { Go::There } else { Go::Keys(0) };
        };
        let off = dist(p.at.x - me.pos.x, p.at.y - me.pos.y);
        // Rock on the way that is still there, seen from here.
        let rock = self.points[self.next..]
            .iter()
            .take_while(|p| dist(p.at.x - me.pos.x, p.at.y - me.pos.y) <= DIG_FROM)
            .find(|p| p.kind == Kind::Rock && look(sim, p.at) == Room::Rock)
            .filter(|p| {
                line_of_sight(sim, me.pos, p.at)
                    .is_none_or(|(hit, _)| dist(hit.x - p.at.x, hit.y - p.at.y) <= CELL * 2)
            });
        if let Some(rock) = rock
            && me.grounded
        {
            return if now - self.since > DIG_PATIENCE {
                Go::Shut(rock.cell)
            } else {
                Go::Dig(rock.at)
            };
        }
        if off > LOST_PX || now - self.since > PATIENCE {
            return Go::Lost;
        }
        let flies = p.kind == Kind::Air;
        if me.grounded && flies && i32::from(me.hover) < (p.need + 12).min(98) {
            // Filling up first.
            self.since = now;
            self.filled += 1;
            return if self.filled > FILL {
                Go::Lost
            } else {
                Go::Keys(0)
            };
        }
        // Along a straight stretch it heads for a point further on. In the air it needs a while to
        // stop or turn: 16 Fx a tick each tick.
        let ahead = self.points[self.next..]
            .iter()
            .take(3)
            .take_while(|q| q.kind == p.kind && (q.at.x - me.pos.x) * (p.at.x - me.pos.x) > 0)
            .last()
            .unwrap_or(&p);
        let glide = if me.grounded {
            0
        } else {
            me.vx * me.vx.abs() / (32 * 256)
        };
        let dx = ahead.at.x - me.pos.x - glide;
        let mut keys = match dx {
            3.. => RIGHT,
            ..=-3 => LEFT,
            _ => 0,
        };
        // A step up on foot is three px; anything higher is a jump.
        let up = if me.grounded {
            p.at.y < me.pos.y - 4 || (flies && p.at.y <= me.pos.y)
        } else {
            lifts(me.pos.y, me.vy, p.at.y)
        };
        // Caught on something too small for the map in its head.
        let caught = me.grounded && keys != 0 && now - self.since > HOP_AFTER;
        if up || caught {
            keys |= HOVER;
        }
        Go::Keys(keys)
    }
}

/// Ticks before it looks for a way up again after there was none.
const RETRY_TICKS: u32 = 60;
/// So many times off the way to a place, and it tries another.
const LOST_OFTEN: u8 = 3;

/// So many holes that never opened, and it does without.
const DIGS_IN_VAIN: u8 = 2;
/// So many times scared off, and then it dares.
const DARES_AFTER: u8 = 3;

/// Adds to a short memory, whose oldest entry goes.
fn keep(memory: &mut Vec<Px>, p: Px, most: usize) {
    if memory.len() >= most {
        memory.remove(0);
    }
    memory.push(p);
}

/// Finds a bot its way back to a fight: when it has had nobody in sight for a while, it looks for a
/// way to a place with a shot, and goes along it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scout {
    /// The last tick with a rival in sight.
    seen: u32,
    search: Option<Box<Search>>,
    way: Option<Way>,
    /// Places it went to that were no good after all.
    bad: Vec<Px>,
    /// How often in a row it lost its way.
    lost: u8,
    /// Where it got stuck.
    shut: Vec<Px>,
    /// How often something scared it off its way.
    turned: u8,
    /// Holes that never opened.
    in_vain: u8,
    /// It is getting away from the tide.
    up: bool,
    /// There was no way up: it tries again from this tick.
    no_way_up: u32,
    /// Rock it means to open.
    pub(crate) dig: Option<Px>,
}

impl Scout {
    pub(crate) fn start_again(&mut self, now: u32) {
        *self = Scout {
            seen: now,
            ..Scout::default()
        };
    }

    /// It has its mind on somebody else now, and nobody in sight.
    pub(crate) fn look_elsewhere(&mut self) {
        self.search = None;
        self.drop_way();
        self.bad.clear();
        self.seen = 0;
    }

    /// Somebody is in sight.
    pub(crate) fn sees(&mut self, now: u32) {
        self.seen = now;
        self.lost = 0;
        self.turned = 0;
        self.in_vain = 0;
    }

    fn drop_way(&mut self) {
        self.way = None;
        self.dig = None;
    }

    /// Something on the way scared it off: another way then, if there is one.
    pub(crate) fn turns_back(&mut self) {
        if let Some(way) = self.way.take() {
            self.turned += 1;
            for p in way.points.iter().skip(way.next).take(2) {
                keep(&mut self.shut, p.cell, SHUT_KEPT);
            }
        }
        self.dig = None;
    }

    /// Turned back so often that it goes through with it now, whatever it costs.
    pub(crate) fn dares(&self) -> bool {
        self.turned >= DARES_AFTER && self.way.is_some()
    }

    /// On its way, or thinking about it.
    pub(crate) fn busy(&self) -> bool {
        self.way.is_some() || self.search.is_some()
    }

    /// One tick's worth of looking for a way: up to `above` if the tide is that close, or else to a
    /// place with a shot, if it has seen nobody for `patience` ticks.
    pub(crate) fn think(
        &mut self,
        sim: &Sim,
        me: &ArtificerView,
        foes: &[ArtificerView],
        pull: u16,
        patience: u32,
        above: Option<i32>,
    ) {
        let now = sim.tick_count();
        let above = above.filter(|_| now >= self.no_way_up);
        if above.is_some() && !self.up {
            self.drop_way();
            self.search = None;
        }
        self.up = above.is_some();
        if self.way.is_some() || (above.is_none() && now < self.seen + patience) {
            self.search = None;
            return;
        }
        let here = |s: &Search| dist(s.start.x - me.pos.x, s.start.y - me.pos.y) <= 2 * CELL;
        if !self.search.as_deref().is_some_and(here) {
            let digs = self.in_vain < DIGS_IN_VAIN;
            self.search = me.grounded.then(|| {
                let search = Search::new(sim, me, pull, &self.bad, &self.shut, above);
                Box::new(Search { digs, ..search })
            });
            return;
        }
        match self.search.as_mut().map(|s| s.go_on(sim, me, foes)) {
            Some(Found::Way(way)) => {
                self.way = Some(way);
                self.search = None;
            }
            Some(Found::Nothing) => {
                // As before for a while, and then with a fresh eye.
                self.no_way_up = now + RETRY_TICKS;
                self.bad.clear();
                self.shut.clear();
                self.seen = now;
                self.search = None;
            }
            _ => {}
        }
    }

    /// The keys along the way, or `None` without one.
    pub(crate) fn keys(&mut self, sim: &Sim, me: &ArtificerView) -> Option<u8> {
        self.dig = None;
        if self.search.is_some() {
            // Thinking about where to go, it stands.
            return me.grounded.then_some(0);
        }
        let way = self.way.as_mut()?;
        let end = match way.go(sim, me) {
            Go::Keys(k) => return Some(k),
            Go::Dig(at) => {
                self.dig = Some(at);
                return Some(0);
            }
            end => end,
        };
        // Nobody in sight from there after all, or no getting there: not again soon.
        self.lost += 1;
        let stuck = match end {
            Go::Lost => way.points.get(way.next).map(|p| p.cell),
            Go::Shut(rock) => {
                self.in_vain += 1;
                Some(rock)
            }
            _ => None,
        };
        if let Some(at) = stuck {
            keep(&mut self.shut, at, SHUT_KEPT);
        }
        let useless = !matches!(end, Go::Lost) && !self.up;
        if useless || self.lost >= LOST_OFTEN {
            keep(&mut self.bad, way.goal, BAD_KEPT);
            self.lost = 0;
        }
        self.way = None;
        None
    }
}
