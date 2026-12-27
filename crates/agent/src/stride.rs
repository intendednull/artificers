//! How a Live Trial bot gets along: on foot where there is ground, a hop over what is too high to
//! step up, and hover only for a gap or a wall it has the fuel for.
//!
//! Every way is tried out with [`Sim::predict_walk`] first, the step the real tick uses, so a bot
//! does not set out over a pit it cannot cross. In the air it makes for the nearest footing before
//! the tank is empty. Being thrown into a pit is still possible: a blast asks nobody.
//!
//! Integer-only and bounded: at most three walks of [`LOOK`] ticks and nine flights of
//! [`FLIGHT`] for each decision.

use sim::buttons::{HOVER, LEFT, RIGHT};
use sim::{ArtificerView, Px, Sim};

use crate::world::{self, EDGE_MARGIN, H, W, free, support};

/// Ticks a way on foot is tried out for. Longer than the slowest bot's time between two decisions.
const LOOK: usize = 40;
/// Getting along at all, in px over [`LOOK`] ticks. Walking makes 40.
const ALONG: i32 = 20;
/// Ticks a flight is followed for. A full tank lasts 119.
const FLIGHT: i32 = 200;
/// Heights tried for it, in px above here.
const HEIGHTS: [i32; 4] = [0, -60, 40, 100];
/// Fuel kept back for a landing, of 100.
const SPARE: i32 = 6;
/// And to set out from the ground at all.
const SPARE_START: i32 = 22;
/// Nobody lands or flies this close to the bottom of the map on purpose.
const BOTTOM: i32 = 10;
/// The sim's walking pace and jump, Fx a tick, and a fall it brakes.
const WALK: i32 = 256;
const JUMP: i32 = 960;
const FAST: i32 = 900;
/// Columns looked at on each side when nothing is in reach, and how far apart they are.
const COLUMNS: i32 = 26;
const COLUMN: i32 = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Gait {
    #[default]
    Stay,
    /// On foot, or falling with a hand on the rudder.
    Walk,
    /// One press at this tick: a jump burns no fuel.
    Hop { at: u32 },
    /// Hover at the height of `top`.
    Fly { top: i32 },
}

/// The way a bot is going, held until it decides again.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stride {
    gait: Gait,
    dir: i32,
    /// Gravity in percent.
    pull: i32,
}

impl Default for Stride {
    fn default() -> Self {
        Stride {
            gait: Gait::Stay,
            dir: 0,
            pull: 100,
        }
    }
}

fn key(dir: i32) -> u8 {
    match dir {
        1.. => RIGHT,
        0 => 0,
        _ => LEFT,
    }
}

/// Where somebody in the column at `x` with the middle at height `y` comes to stand. `None` over a
/// pit, over anything that burns, inside rock and at the edge of the map.
fn footing(sim: &Sim, x: i32, y: i32) -> Option<i32> {
    let (gw, gh) = sim.size();
    let (px, py) = (x - W / 2, y - H / 2);
    if px < EDGE_MARGIN || px + W > i32::from(gw) - EDGE_MARGIN || !free(sim, px, py) {
        return None;
    }
    let at = (py..i32::from(gh)).find(|&t| support(sim, px, t).is_some())?;
    let hot = [0, H / 2, H - 1, H]
        .iter()
        .any(|dy| world::mat_at(sim, x, at + dy).is_some_and(|m| world::dangerous(sim, m)));
    (!hot).then_some(at + H / 2)
}

/// Hover, on the way to somewhere at this height? Up to it, and never faster down than is good for
/// the legs.
pub(crate) fn lifts(y: i32, vy: i32, top: i32) -> bool {
    y > top || vy > FAST
}

/// A body in the air: where, how fast, and what is in the tank, in hundredths.
#[derive(Clone, Copy)]
struct Body {
    at: Px,
    vx: i32,
    vy: i32,
    hover: i32,
    grounded: bool,
}

/// Flies towards `dir` by [`lifts`] until it comes down somewhere else, and says what is left in
/// the tank, of 100. `None` if that is a pit, something that burns, or nowhere within
/// [`FLIGHT`] ticks.
fn flight(sim: &Sim, pull: i32, body: Body, dir: i32, top: i32) -> Option<i32> {
    let Body {
        at,
        hover,
        grounded,
        ..
    } = body;
    let (gw, gh) = (i32::from(sim.size().0), i32::from(sim.size().1));
    let (mut vx, mut vy, mut fuel) = (body.vx, body.vy, hover);
    let (mut x, mut y) = (at.x * 256 + 128, at.y * 256 + 128);
    let mut rising = grounded;
    if grounded {
        vy = -JUMP;
    }
    for tick in 0..FLIGHT {
        rising &= vy < -256;
        if !rising && fuel > 0 && lifts(y >> 8, vy, top) {
            vy = vy.min((vy - 88).max(-512));
            fuel -= 84;
        }
        vy += 48 * pull / 100;
        if vx * dir < WALK {
            vx = (vx + 16 * dir).clamp(-WALK.max(vx.abs()), WALK.max(vx.abs()));
        }
        // Sideways, up a step if there is one, and then up or down, both in strides of a few px.
        let (px, py) = ((x >> 8) - W / 2, (y >> 8) - H / 2);
        let nx = ((x + vx) >> 8) - W / 2;
        if nx == px {
            x += vx;
        } else if let Some(k) = (0..=3).find(|k| free(sim, nx, py - k)) {
            x += vx;
            y -= k * 256;
        } else {
            vx = 0;
        }
        let (px, py) = ((x >> 8) - W / 2, (y >> 8) - H / 2);
        if px < EDGE_MARGIN || px + W > gw - EDGE_MARGIN {
            return None;
        }
        let ny = ((y + vy) >> 8) - H / 2;
        if vy > 0
            && let Some(stand) = (py..=ny).find(|&t| support(sim, px, t).is_some())
        {
            if tick > 8 && ((x >> 8) - at.x).abs() >= ALONG / 2 {
                // Wide enough to land on, not a stone that sticks out of a cliff.
                let wide = [-3, 0, 3].iter().all(|dx| {
                    footing(sim, (x >> 8) + dx, stand + H / 2 - 3).is_some_and(|y| y < gh - BOTTOM)
                });
                let least = if grounded { SPARE_START } else { SPARE };
                return (wide && fuel >= least * 100).then_some(fuel / 100);
            }
            y = (stand + H / 2) * 256 + 128;
            vy = 0;
        } else if vy < 0 && !free(sim, px, ny) {
            vy = 0;
        } else {
            y += vy;
        }
        if (y >> 8) + H > gh {
            return None;
        }
    }
    None
}

/// The height to fly at to come down on the side of `dir`, and what is left in the tank then.
fn reach(sim: &Sim, pull: i32, body: Body, dir: i32) -> Option<(i32, i32)> {
    HEIGHTS.iter().find_map(|up| {
        let top = (body.at.y - up).clamp(H, i32::from(sim.size().1) - 5 * BOTTOM);
        flight(sim, pull, body, dir, top).map(|left| (left, top))
    })
}

impl Stride {
    pub(crate) fn set_pull(&mut self, percent: u16) {
        self.pull = i32::from(percent).max(1);
    }

    /// Decides how to go in `dir` (0: stay here). `held`: up was pressed last tick.
    pub(crate) fn choose(&mut self, sim: &Sim, me: &ArtificerView, dir: i32, held: bool) {
        let pull = self.pull;
        let body = Body {
            at: me.pos,
            vx: me.vx,
            vy: me.vy,
            hover: i32::from(me.hover) * 100,
            grounded: me.grounded,
        };
        let sound = |keys: &[u8]| {
            let p = sim.predict_walk(me.id, keys)?;
            let ok = footing(sim, p.pos.x, p.pos.y).is_some();
            ok.then_some((p.pos.x - me.pos.x) * dir)
        };
        // On the way to somewhere in the air: see it through, whoever has moved meanwhile.
        if let Gait::Fly { top } = self.gait
            && !me.grounded
            && (dir == self.dir || footing(sim, me.pos.x, me.pos.y).is_none())
            && flight(sim, pull, body, self.dir, top).is_some()
        {
            return;
        }
        *self = Stride {
            gait: Gait::Stay,
            dir,
            pull,
        };
        let walk = [key(dir); LOOK];
        let there = sound(&walk);
        if dir == 0 && (me.grounded || there.is_some()) {
            return;
        }
        if dir != 0 && there.is_some_and(|px| px >= ALONG || !me.grounded) {
            self.gait = Gait::Walk;
            return;
        }
        let at = sim.tick_count() + u32::from(held);
        if me.grounded {
            let mut hop = walk;
            hop[usize::from(held)] |= HOVER;
            if sound(&hop).is_some_and(|px| px >= ALONG) {
                self.gait = Gait::Hop { at };
                return;
            }
            // A gap or a wall.
            if let Some((_, top)) = reach(sim, pull, body, dir) {
                self.gait = Gait::Fly { top };
            } else {
                // Up to the edge, with room to stop.
                let mut some = [0; LOOK / 2 + 8];
                some[..LOOK / 2].fill(key(dir));
                if sound(&some).is_some_and(|px| px >= ALONG / 2) {
                    self.gait = Gait::Walk;
                }
            }
            return;
        }
        // In the air with nothing below: over to the side that takes less, or the wanted one if that
        // is easily done.
        let side = [1, -1]
            .iter()
            .filter_map(|&d| reach(sim, pull, body, d).map(|(left, top)| (left, d, top)))
            .max_by_key(|&(left, d, _)| left + if d == dir { 20 } else { 0 })
            .map(|(_, d, top)| (d, top));
        // Out of reach of everything: at least towards the nearest.
        let side = side.or_else(|| {
            (1..=COLUMNS).find_map(|k| {
                [1, -1].iter().find_map(|&d| {
                    footing(sim, me.pos.x + d * k * COLUMN, me.pos.y - 30).map(|y| (d, y - H))
                })
            })
        });
        if let Some((dir, top)) = side {
            *self = Stride {
                gait: Gait::Fly { top },
                dir,
                pull,
            };
        }
    }

    /// Floats at this height, going `dir`.
    pub(crate) fn stay_up(&mut self, top: i32, dir: i32) {
        self.gait = Gait::Fly { top };
        self.dir = dir;
    }

    /// The keys for this tick.
    pub(crate) fn keys(&self, sim: &Sim, me: &ArtificerView) -> u8 {
        match self.gait {
            Gait::Stay => 0,
            Gait::Walk => key(self.dir),
            Gait::Hop { at } if sim.tick_count() == at => key(self.dir) | HOVER,
            Gait::Hop { .. } => key(self.dir),
            Gait::Fly { top } => {
                let up = me.grounded || lifts(me.pos.y, me.vy, top);
                key(self.dir) | if up { HOVER } else { 0 }
            }
        }
    }

    /// Holding `keys` for a while ends well.
    pub(crate) fn holds(&self, sim: &Sim, me: &ArtificerView, keys: u8) -> bool {
        sim.predict_walk(me.id, &[keys; LOOK / 2]).is_none_or(|p| {
            let body = Body {
                at: p.pos,
                vx: p.vx,
                vy: p.vy,
                hover: i32::from(p.hover) * 100,
                grounded: p.grounded,
            };
            footing(sim, p.pos.x, p.pos.y).is_some()
                || [-1, 1]
                    .iter()
                    .any(|&d| flight(sim, self.pull, body, d, p.pos.y).is_some())
        })
    }
}
