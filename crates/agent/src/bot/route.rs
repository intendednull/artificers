//! The way to a rival that isn't a straight line: around walls, out of a pocket, and which wall to
//! open if there is no way around. A coarse search over the whole map; [`Step::MoveTo`] and a
//! rehearsal see to the rest.
use super::*;
use crate::world::{EDGE_MARGIN, H, W};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Side of a search cell, in px.
const CELL: i32 = 4;
/// Price of a cell across and diagonally. The extras are for rising, for a wall in the way, for a
/// place that burns or lies at the edge, and for more air below than a fall forgives.
const STEP: u32 = 5;
const DIAGONAL: u32 = 7;
const RISE: u32 = 3;
const WALL: u32 = 30;
/// Metal and bedrock, which nothing in a spellbook cuts.
const TOO_HARD: u8 = 160;
const HARD: u32 = 400;
const HAZARD: u32 = 20;
const DEEP: u32 = 5;
const DEEP_CELLS: u8 = 16;
/// Footing within this many cells below makes a place to stand.
const LOW_CELLS: u8 = 4;
/// Every other round, patches of this many cells cost up to this much more, each its own amount. A
/// bot remembers nothing, and would try the same way that fails for ever.
const PATCH: i32 = 8;
const WHIM: u32 = 4;
/// So deep into the rock on the way is where a digging spell is aimed.
const DIG_CELLS: usize = 7;
/// How far one turn goes along the way, in px.
const REACH_PX: i32 = 480;
/// A blast throws somebody about this far.
const BRINK_PX: i32 = 48;
/// Longest time for it, in ticks: a turn has 1,200.
const WALK_TICKS: i32 = 900;
/// Cells at most between two points of a walk.
const LINE_CELLS: usize = 14;
/// Footholds tried from the far end, if the way there has too many corners.
const HOLDS_TRIED: usize = 40;

pub(super) struct Route {
    cols: i32,
    rows: i32,
    /// Price from each cell to the nearest rival.
    price: Vec<u32>,
    /// The hitbox fits here.
    open: Vec<bool>,
    /// By how much, off the middle of the cell.
    shift: Vec<(i8, i8)>,
    /// What a cell costs on top of the step into it.
    extra: Vec<u32>,
    /// Cells of air below, up to 255.
    air: Vec<u8>,
}

impl Route {
    /// Prices for the whole map, or `None` without a rival.
    pub(super) async fn to_rivals(
        sim: &Sim,
        info: &MatchInfo,
        roles: &MaterialRoles,
        me: &ArtificerView,
    ) -> Option<Route> {
        let foes = enemies(sim, me);
        if foes.is_empty() {
            return None;
        }
        let (gw, gh) = sim.size();
        let (gw, gh) = (i32::from(gw), i32::from(gh));
        let (cols, rows) = (gw / CELL, gh / CELL);
        // How many blocking cells lie above and to the left, so that any box is four look-ups.
        let stride = (gw + 1) as usize;
        let mut sum = vec![0u32; stride * (gh + 1) as usize];
        for y in 0..gh {
            let mut line = 0;
            for x in 0..gw {
                line += u32::from(blocks(sim, x, y));
                let i = (y + 1) as usize * stride + (x + 1) as usize;
                sum[i] = sum[i - stride] + line;
            }
            if y % 16 == 0 {
                breathe().await;
            }
        }
        // Off the grid counts as closed.
        let fits = |cx: i32, cy: i32| {
            let (l, t) = (cx - W / 2, cy - H / 2);
            let (r, b) = (l + W, t + H);
            if l < 0 || t < 0 || r > gw || b > gh {
                return false;
            }
            let at = |x: i32, y: i32| sum[y as usize * stride + x as usize];
            at(r, b) + at(l, t) == at(r, t) + at(l, b)
        };
        let n = (cols * rows) as usize;
        let mut route = Route {
            cols,
            rows,
            price: vec![u32::MAX; n],
            open: vec![false; n],
            extra: vec![0; n],
            shift: vec![(0, 0); n],
            air: vec![0; n],
        };
        let t = sim.turn();
        let across = cols / PATCH + 1;
        let patches = (rows / PATCH + 1) * across;
        let whim: Vec<u32> = (0..patches as u16)
            .map(|k| match t.round % 2 {
                0 => sim::rng::rng(info.seed, t.turn, u16::from(me.id.0), k, 11) % (WHIM + 1),
                _ => 0,
            })
            .collect();
        for row in (0..rows).rev() {
            for col in 0..cols {
                let i = (row * cols + col) as usize;
                let c = route.centre(i);
                let shift = [0i8, -1, 1]
                    .iter()
                    .flat_map(|dx| [0i8, -1, 1, -2].map(|dy| (*dx, dy)))
                    .find(|(dx, dy)| fits(c.x + i32::from(*dx), c.y + i32::from(*dy)));
                let open = shift.is_some();
                route.shift[i] = shift.unwrap_or_default();
                route.open[i] = open;
                let below = (row + 1 < rows).then(|| i + cols as usize);
                route.air[i] = match below {
                    _ if !open => 0,
                    // Nothing but the abyss.
                    None => u8::MAX,
                    Some(j) if route.open[j] => route.air[j].saturating_add(1),
                    Some(_) => 0,
                };
                let hard = !open
                    && [(0, 0), (-3, -5), (3, -5), (-3, 5), (3, 5)]
                        .iter()
                        .any(|(dx, dy)| {
                            world::mat_at(sim, c.x + dx, c.y + dy)
                                .is_some_and(|m| roles.solid(m) && roles.hardness(m) > TOO_HARD)
                        });
                let hot = [(0, 0), (0, H / 2), (0, -H / 2)].iter().any(|(dx, dy)| {
                    world::mat_at(sim, c.x + dx, c.y + dy).is_some_and(|m| world::dangerous(sim, m))
                });
                let edge = c.x < EDGE_MARGIN || c.x >= gw - EDGE_MARGIN;
                route.extra[i] = if hard {
                    HARD
                } else if open {
                    0
                } else {
                    WALL
                } + if hot || edge { HAZARD } else { 0 }
                    + if route.air[i] >= DEEP_CELLS { DEEP } else { 0 }
                    + whim[(row / PATCH * across + col / PATCH) as usize];
            }
            if row % 8 == 0 {
                breathe().await;
            }
        }
        let mut heap = BinaryHeap::new();
        for foe in &foes {
            let i = route.cell(foe.pos);
            route.price[i] = 0;
            heap.push(Reverse((0u32, i)));
        }
        let mut popped = 0u32;
        while let Some(Reverse((p, i))) = heap.pop() {
            if p > route.price[i] {
                continue;
            }
            popped += 1;
            if popped.is_multiple_of(512) {
                breathe().await;
            }
            let (col, row) = (i as i32 % cols, i as i32 / cols);
            for (dx, dy) in NEXT {
                let (c, r) = (col + dx, row + dy);
                if c < 0 || r < 0 || c >= cols || r >= rows {
                    continue;
                }
                let j = (r * cols + c) as usize;
                // The search runs backwards: whoever walks goes from `j` to `i`.
                let q = p
                    + if dx != 0 && dy != 0 { DIAGONAL } else { STEP }
                    + if dy > 0 { RISE } else { 0 }
                    + route.extra[i];
                if q < route.price[j] {
                    route.price[j] = q;
                    heap.push(Reverse((q, j)));
                }
            }
        }
        Some(route)
    }

    fn cell(&self, p: Px) -> usize {
        let col = (p.x / CELL).clamp(0, self.cols - 1);
        let row = (p.y / CELL).clamp(0, self.rows - 1);
        (row * self.cols + col) as usize
    }

    fn centre(&self, i: usize) -> Px {
        let i = i as i32;
        Px {
            x: i % self.cols * CELL + CELL / 2,
            y: i / self.cols * CELL + CELL / 2,
        }
    }

    /// What is left of the way from `p`, as px of open ground.
    pub(super) fn left(&self, p: Px) -> i32 {
        (self.price[self.cell(p)].min(1 << 24) * CELL as u32 / STEP) as i32
    }

    /// The cells from `p` to the nearest rival, without `p`'s own.
    fn way(&self, p: Px) -> Vec<usize> {
        let mut i = self.cell(p);
        let mut way = Vec::new();
        while self.price[i] > 0 && way.len() < self.price.len() {
            let (col, row) = (i as i32 % self.cols, i as i32 / self.cols);
            let next = NEXT
                .iter()
                .map(|(dx, dy)| (col - dx, row - dy, *dy))
                .filter(|(c, r, _)| *c >= 0 && *r >= 0 && *c < self.cols && *r < self.rows)
                .map(|(c, r, dy)| {
                    let j = (r * self.cols + c) as usize;
                    let across = if c != col && r != row { DIAGONAL } else { STEP };
                    let rise = if dy > 0 { RISE } else { 0 };
                    (
                        self.price[j].saturating_add(across + rise + self.extra[j]),
                        j,
                    )
                })
                .min();
            match next {
                Some((_, j)) if self.price[j] < self.price[i] => {
                    way.push(j);
                    i = j;
                }
                _ => break,
            }
        }
        way
    }

    /// There is a way from `p` that a player can walk or dig.
    pub(super) fn leads_on(&self, p: Px) -> bool {
        self.way(p).iter().all(|&i| self.extra[i] < HARD)
    }

    /// The rock on the way, up to `within` px from `p`: where to aim to dig through it, and the
    /// cells it fills.
    pub(super) fn rock_ahead(&self, p: Px, within: i32) -> Option<(Px, Vec<Px>)> {
        let near = |c: &Px| dist(c.x - p.x, c.y - p.y) <= within;
        let cells: Vec<Px> = (self.way(p).into_iter())
            .map(|i| (self.open[i], self.centre(i)))
            .take_while(|(_, c)| near(c))
            .filter(|(open, _)| !open)
            .map(|(_, c)| c)
            .collect();
        // The nearest cell may be one that merely touches the shaft it stands in.
        let at = *cells.get(cells.len().min(DIG_CELLS).checked_sub(1)?)?;
        Some((at, cells))
    }

    /// Walks along the way: as far as one turn goes, and one to a nearer foothold in case that
    /// fails. Empty if it leads nowhere worth going. Not right into a rival's arms: it ends where one
    /// comes in sight at arm's length.
    pub(super) fn walks(&self, sim: &Sim, me: &ArtificerView) -> Vec<Step> {
        let p = me.pos;
        let foes = enemies(sim, me);
        let in_reach = |c: Px| {
            foes.iter().any(|f| {
                dist(f.pos.x - c.x, f.pos.y - c.y) < ARMS_LENGTH_PX
                    && line_of_sight(sim, c, f.pos).is_none()
            })
        };
        let mut gone = 0;
        let mut last = p;
        // The way in px, and every place on it where one could stand.
        let mut line: Vec<Px> = Vec::new();
        let mut holds: Vec<(usize, i32, Px)> = Vec::new();
        for i in self.way(p) {
            if !self.open[i] {
                break;
            }
            let c = self.body(i);
            gone += dist(c.x - last.x, c.y - last.y);
            last = c;
            if gone > REACH_PX || in_reach(c) {
                break;
            }
            let hold = foothold(sim, c).filter(|_| self.air[i] <= LOW_CELLS);
            // On the ground wherever there is some, not a few px above it.
            line.push(hold.unwrap_or(c));
            if let Some(at) = hold
                && dist(at.x - p.x, at.y - p.y) >= 16
            {
                holds.push((line.len(), gone, at));
            }
        }
        let clear = |a: Px, b: Px| {
            let n = ((b.x - a.x).abs().max((b.y - a.y).abs()) / 2).max(1);
            (1..=n).all(|k| {
                self.open[self.cell(Px {
                    x: a.x + (b.x - a.x) * k / n,
                    y: a.y + (b.y - a.y) * k / n,
                })]
            })
        };
        let walk = |(n, px, hold): (usize, i32, Px)| {
            // As few points as keep to the way.
            let mut points = Vec::new();
            let (mut at, mut from) = (p, 0);
            while from < n {
                let k = (from..n)
                    .take_while(|k| k - from < LINE_CELLS)
                    .filter(|&k| clear(at, line[k]))
                    .last()
                    .unwrap_or(from);
                at = line[k];
                from = k + 1;
                points.push(at);
            }
            points.push(hold);
            if points.len() > crate::action::WAY_POINTS {
                return None;
            }
            Some(Step::Follow {
                way: crate::action::Way::new(&points)?,
                max_ticks: (px * 2 + 90).min(WALK_TICKS) as u16, // clamped
            })
        };
        let Some(&(_, far, _)) = holds.last() else {
            return Vec::new();
        };
        let nearer = holds.iter().rev().find(|(_, px, _)| px * 2 <= far);
        (holds.iter().rev().take(HOLDS_TRIED).find_map(|h| walk(*h)))
            .into_iter()
            .chain(nearer.and_then(|h| walk(*h)))
            .collect()
    }

    /// Where a hitbox in this search cell has its middle.
    fn body(&self, i: usize) -> Px {
        let c = self.centre(i);
        let (dx, dy) = self.shift[i];
        Px {
            x: c.x + i32::from(dx),
            y: c.y + i32::from(dy),
        }
    }
}

/// Open lava, acid or the like beside this place, near enough to be thrown into by one blast.
pub(super) fn brink(sim: &Sim, at: Px) -> bool {
    (-BRINK_PX..=BRINK_PX).step_by(4).any(|dx| {
        (-H..=2 * H).step_by(4).any(|dy| {
            world::mat_at(sim, at.x + dx, at.y + dy).is_some_and(|m| {
                world::dangerous(sim, m)
                    && world::phase_of(sim, m) == sim::Phase::Liquid
                    && line_of_sight(
                        sim,
                        at,
                        Px {
                            x: at.x + dx,
                            y: at.y - H,
                        },
                    )
                    .is_none()
            })
        })
    })
}

/// Blocking px in search cells, a little wider than they are, so that a body fits through.
pub(super) fn rock(sim: &Sim, cells: &[Px]) -> i32 {
    let r = CELL / 2 + 2;
    let at = |c: &Px| {
        (-r..r)
            .map(|dy| (-r..r).filter(|dx| blocks(sim, c.x + dx, c.y + dy)).count() as i32)
            .sum::<i32>()
    };
    cells.iter().map(at).sum()
}

/// The hitbox centre of whoever stands in or just below the search cell around `c`.
fn foothold(sim: &Sim, c: Px) -> Option<Px> {
    [0, -1, 1, -2, 2].iter().find_map(|dx| {
        let (px, top) = (c.x + dx - W / 2, c.y - H / 2);
        (top - 3..=top + CELL * (1 + i32::from(LOW_CELLS)))
            .find(|&py| world::free(sim, px, py) && world::support(sim, px, py).is_some())
            .map(|py| Px {
                x: c.x + dx,
                y: py + H / 2,
            })
    })
}

/// Neighbours, as steps from a cell to where the way there comes from.
const NEXT: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (-1, 1),
    (1, -1),
    (-1, -1),
];
