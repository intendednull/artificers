//! The reactive Live Trial bot (`live-and-wego-spec.md` §2.4).
//!
//! It decides a few times a second and holds that decision between decisions. Each decision
//! previews a handful of shots with [`Sim::preview_shot`] on the world as it is (no sim clone):
//! approach or back off, hover over walls and away from hot ground, and fire the best ready spell
//! whose preview lands near the nearest standing enemy and clear of itself. It runs on the
//! owner's client and returns a [`TickInput`] like a player's sample.
//!
//! Decisions are pure functions of the sim, the seat and the tick, so a bot seat replays the same
//! way on every run of the same match.

use sim::tables::DeliveryKind;
use sim::{
    Act, ArtificerView, CastExtent, PreviewHit, SLOTS, SeatId, ShotPreview, Sim, TickInput, buttons,
};

use crate::aim::ShotParams;
use crate::footwork::{Brake, Care, Footwork, brakes};
use crate::terrain::{GAS_BRINE_CONDUCT, MaterialRoles, SpellProfile, gas_at_artificer};
use crate::{BotKind, MatchInfo, world};

/// Shot previews a single decision may run (bounded work per decision).
pub const MAX_PREVIEWS: usize = 48;
/// Preview horizon in ticks (4 s): enough for a lob across a Large map.
const PREVIEW_TICKS: u16 = 240;
/// Never accept a shot that lands this close to the caster.
const SELF_SAFE_PX: i32 = 36;
/// Nor, for Tactical, inside its own blast or cloud, up to this far.
const SELF_SAFE_MAX_PX: i32 = 80;

/// Elevation offsets in tenths of a degree, tried in order from the direct bearing.
const LIFTS: [i32; 6] = [0, 100, 200, 320, 450, 600];
/// Powers tried per elevation.
const POWERS: [u8; 4] = [100, 80, 60, 45];
/// A near miss within this many times the tolerance is still worth throwing: the party game
/// rewards pressure, and blasts reshape the ground either way.
const NEAR_MISS: i32 = 3;

/// Ticks Tactical gets clear for after it lets out a cloud that turns on whoever stands in it. An
/// electric one strikes 41 ticks after the cast.
const CLEAR_TICKS: u32 = 48;

/// Tactical looks around on every decision.
const CARE: Care = Care {
    delay: 1,
    cover: false,
};

/// Tactical drops in about this far from the nearest enemy, in pixels.
const RESPAWN_RANGE_PX: i32 = 160;

/// Per-seat state of one reactive bot.
#[derive(Clone, Debug)]
pub struct LiveBot {
    seat: SeatId,
    kind: BotKind,
    /// Tick of the next decision.
    next: u32,
    /// Movement held until the next decision.
    held: u8,
    lift: crate::footwork::Lift,
    /// Decisions in a row that found no shot: the bot is out of position.
    stalled: u16,
    aim: u16,
    preview: ShotPreview,
    feet: Footwork,
    /// Getting out of its own cloud: until this tick, and which way.
    clear: (u32, i32),
}

impl LiveBot {
    pub fn new(kind: BotKind, seat: SeatId) -> LiveBot {
        LiveBot {
            seat,
            kind,
            next: 0,
            held: 0,
            lift: Default::default(),
            stalled: 0,
            aim: 0,
            preview: ShotPreview::default(),
            feet: Footwork::default(),
            clear: (0, 0),
        }
    }

    pub fn seat(&self) -> SeatId {
        self.seat
    }

    /// Ticks between decisions: Easy 3 a second, Tactical 6 a second. A seat-dependent phase
    /// keeps several bots from deciding on the same tick.
    fn period(&self) -> u32 {
        match self.kind {
            BotKind::Easy => 20,
            BotKind::Tactical => 10,
        }
    }

    /// The input for this tick: the held movement, plus a cast on decision ticks.
    pub fn input(&mut self, sim: &Sim, info: &MatchInfo) -> TickInput {
        let tick = sim.tick_count();
        let actors = sim.artificers();
        let Some(me) = actors
            .iter()
            .find(|a| a.seat == Some(self.seat) && a.alive && a.hp > 0)
        else {
            self.held = 0;
            return TickInput {
                act: self.pick_respawn(sim),
                ..TickInput::default()
            };
        };
        if tick < self.next {
            return TickInput {
                buttons: self.lift.press(me, self.held | self.brake(me)),
                aim: self.aim,
                act: None,
            };
        }
        self.next = tick + self.period() + u32::from(self.seat.0) % 3;
        let foe = actors
            .iter()
            .filter(|a| a.team != me.team && a.alive && a.hp > 0)
            .min_by_key(|a| (world::dist(a.pos.x - me.pos.x, a.pos.y - me.pos.y), a.id));
        let cast = foe.and_then(|foe| self.pick_cast(sim, info, me, foe));
        match cast {
            Some((_, aim, _)) => {
                self.aim = aim;
                self.stalled = 0;
            }
            None => self.stalled = self.stalled.saturating_add(1),
        }
        if self.kind == BotKind::Tactical
            && let Some((slot, aim, _)) = cast
            && self.cloud(sim, info, slot).is_some()
        {
            let left = (900..2700).contains(&crate::decideg_from_angle(aim));
            self.clear = (tick + CLEAR_TICKS, if left { 1 } else { -1 });
        }
        self.held = match self.kind {
            BotKind::Easy => movement(sim, me, foe, self.stalled),
            BotKind::Tactical => {
                let keys = self.feet.keys(sim, me, CARE);
                let walk = movement(sim, me, foe, self.stalled);
                let dir =
                    i32::from(walk & buttons::RIGHT != 0) - i32::from(walk & buttons::LEFT != 0);
                if tick < self.clear.0 {
                    self.step_clear(sim, me)
                } else if self.feet.in_trouble() {
                    keys
                } else if dir != 0 && self.feet.trouble_ahead(dir) {
                    0
                } else {
                    walk
                }
            }
        };
        TickInput {
            buttons: self.lift.press(me, self.held | self.brake(me)),
            aim: self.aim,
            act: cast.map(|(slot, _, power)| Act::Cast { slot, power }),
        }
    }

    /// A tap of hover in a fall that is about to hurt. Easy forgets, as people do.
    fn brake(&self, me: &ArtificerView) -> u8 {
        if self.kind == BotKind::Tactical && brakes(me, Brake::Late) {
            buttons::HOVER
        } else {
            0
        }
    }

    /// Where to drop in while this seat's Artificer is down and its pick window is open
    /// (`lives-spec.md` §5): one of [`Sim::respawn_spots`], never a sim clone. Easy takes a
    /// seeded random spot; Tactical prefers a sightline to an enemy at mid range.
    fn pick_respawn(&self, sim: &Sim) -> Option<Act> {
        let actors = sim.artificers();
        let down = actors
            .iter()
            .find(|a| a.seat == Some(self.seat) && sim.live_pick_open(a.id))?;
        let mut spots = Vec::new();
        sim.respawn_spots(down.id, &mut spots);
        let spot = match self.kind {
            BotKind::Easy if !spots.is_empty() => {
                let h = sim
                    .tick_count()
                    .wrapping_mul(0x9E37_79B9)
                    .wrapping_add(u32::from(self.seat.0).wrapping_mul(0x85EB_CA6B));
                spots.get((h >> 16) as usize % spots.len()).copied()
            }
            BotKind::Easy => None,
            BotKind::Tactical => spots.iter().copied().min_by_key(|s| {
                (
                    !s.sightline,
                    (i32::from(s.enemy_dist) - RESPAWN_RANGE_PX).unsigned_abs(),
                    s.x,
                )
            }),
        }?;
        Some(Act::Respawn {
            x: spot.x,
            y: spot.y,
        })
    }

    /// Up and back from where the cloud went, or straight up with no room behind.
    fn step_clear(&self, sim: &Sim, me: &ArtificerView) -> u8 {
        let dir = self.clear.1;
        let back = if self.feet.trouble_ahead(dir) || world::walk_room(sim, me, dir, 12) < 12 {
            0
        } else if dir > 0 {
            buttons::RIGHT
        } else {
            buttons::LEFT
        };
        buttons::HOVER | back
    }

    /// Whether the spell in `slot` lets out a cloud that hurts whoever is in it, and whether that
    /// is an electric one.
    fn cloud(&self, sim: &Sim, info: &MatchInfo, slot: u8) -> Option<bool> {
        let roles = MaterialRoles::from_tables(sim.tables());
        let (spell, _) = info.book(self.seat)?.slot(slot)?;
        let p = SpellProfile::of_spell(sim.tables(), &roles, slot, &spell.0)?;
        (p.places_gas && (p.electric || p.fire_igniter || p.places_oil || p.corrosive))
            .then_some(p.electric)
    }

    /// How close to itself Tactical lets a spell land: outside its blast or cloud.
    fn reach(&self, sim: &Sim, info: &MatchInfo, slot: u8) -> i32 {
        let area = info
            .book(self.seat)
            .and_then(|book| sim::cast_stats(sim.tables(), &book.slot(slot)?.0.0))
            .map_or(0, |stats| match stats.extent {
                CastExtent::Blast(n) | CastExtent::Field(n) | CastExtent::Sensor(n) => i32::from(n),
                _ => 0,
            });
        SELF_SAFE_PX.max((area + 12).min(SELF_SAFE_MAX_PX))
    }

    /// The best ready spell and aim against `foe`, within [`MAX_PREVIEWS`] previews.
    fn pick_cast(
        &mut self,
        sim: &Sim,
        info: &MatchInfo,
        me: &ArtificerView,
        foe: &ArtificerView,
    ) -> Option<(u8, u16, u8)> {
        let (slot_cd, _, recovery) = sim.live_cooldowns(me.id)?;
        if recovery > 0 {
            return None;
        }
        let book = info.book(self.seat)?;
        let t = sim.tables();
        // Heaviest ready spell first: the party game wants the big ones in the air.
        let mut ready: Vec<(u16, u8, ShotParams)> = (0..SLOTS as u8)
            .filter(|&s| slot_cd[usize::from(s)] == 0)
            .filter_map(|s| {
                let (spell, _) = book.slot(s)?;
                let params = ShotParams::of_spell(t, &spell.0)?;
                // Freehand strokes need a drawn path; this bot does not paint.
                (params.kind != DeliveryKind::Paint)
                    .then(|| (sim::spell_weight(t, &spell.0), s, params))
            })
            .collect();
        ready.sort_by_key(|&(w, s, _)| (core::cmp::Reverse(w), s));
        // In an electric cloud, letting out another one strikes the whole of it.
        if self.kind == BotKind::Tactical
            && sim
                .gas_snapshot()
                .is_some_and(|g| gas_at_artificer(&g, sim.size(), me).brine >= GAS_BRINE_CONDUCT)
        {
            ready.retain(|&(_, s, _)| self.cloud(sim, info, s) != Some(true));
        }
        let dx = foe.pos.x - me.pos.x;
        let up = me.pos.y - foe.pos.y;
        let base = crate::decideg_from_angle(crate::obs::bearing(dx, up));
        let side = if dx >= 0 { 1 } else { -1 };
        let tolerance = |p: &ShotParams| {
            let blast = i32::from(p.blast_radius.unwrap_or(0));
            let slack = if self.kind == BotKind::Easy { 28 } else { 16 };
            blast.max(6) + slack
        };
        let mut budget = MAX_PREVIEWS;
        let mut best: Option<(i32, u8, u16, u8)> = None;
        // Closest landing of any ready spell, scored against its own tolerance.
        let mut near: Option<(i32, u8, u16, u8)> = None;
        for (_, slot, params) in &ready {
            let tol = tolerance(params);
            let clear = match self.kind {
                BotKind::Easy => SELF_SAFE_PX,
                BotKind::Tactical => self.reach(sim, info, *slot),
            };
            for lift in LIFTS {
                for power in POWERS {
                    if budget == 0 {
                        return best.or(near).map(|(_, s, a, p)| (s, a, p));
                    }
                    budget -= 1;
                    let aim = crate::angle_from_decideg(base + side * lift);
                    if sim
                        .preview_shot(me.id, *slot, aim, power, PREVIEW_TICKS, &mut self.preview)
                        .is_err()
                    {
                        break;
                    }
                    let instant = self.preview.instant;
                    // A ray that reaches its full length ends at its last point.
                    let landing = match self.preview.impact {
                        Some(hit) => Some((hit.hit, hit.at)),
                        None if instant => self
                            .preview
                            .path
                            .last()
                            .map(|&at| (PreviewHit::OutOfBounds, at)),
                        None => None,
                    };
                    let Some((hit, at)) = landing else {
                        continue;
                    };
                    let miss = match hit {
                        PreviewHit::Artificer(id) if id == foe.id => 0,
                        PreviewHit::Artificer(id) if id == me.id => continue,
                        PreviewHit::OutOfBounds if !instant => continue,
                        _ => world::dist(at.x - foe.pos.x, at.y - foe.pos.y),
                    };
                    let safe = world::dist(at.x - me.pos.x, at.y - me.pos.y) >= clear;
                    if !safe {
                        if instant {
                            break;
                        }
                        continue;
                    }
                    if miss <= tol && best.is_none_or(|(m, ..)| miss < m) {
                        best = Some((miss, *slot, aim, power));
                    }
                    let ratio = miss * 16 / tol.max(1);
                    if miss <= tol * NEAR_MISS && near.is_none_or(|(r, ..)| ratio < r) {
                        near = Some((ratio, *slot, aim, power));
                    }
                    if instant {
                        // Power does not change an instant ray.
                        break;
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        // Easy only commits to clean shots; Tactical keeps up the pressure with near misses.
        match self.kind {
            BotKind::Easy => best,
            BotKind::Tactical => best.or(near),
        }
        .map(|(_, s, a, p)| (s, a, p))
    }
}

/// Approach to mid range, back off when crowded, hover over walls and away from hot ground.
/// Out of position (`stalled` decisions without a shot) it closes in, and every few decisions it
/// tries the other way to climb out of a pocket.
fn movement(sim: &Sim, me: &ArtificerView, foe: Option<&ArtificerView>, stalled: u16) -> u8 {
    if let Some(world::Danger::Hot { .. }) = world::danger(sim, me) {
        // Up and away from the nearest hot cell: hover and keep walking the way we face.
        let dir = foe.map_or(1, |f| if f.pos.x >= me.pos.x { -1 } else { 1 });
        return buttons::HOVER
            | if dir > 0 {
                buttons::RIGHT
            } else {
                buttons::LEFT
            };
    }
    let Some(foe) = foe else {
        return 0;
    };
    let dx = foe.pos.x - me.pos.x;
    let d = dx.abs();
    let dir = if stalled >= 2 {
        let toward = if dx >= 0 { 1 } else { -1 };
        if (stalled / 6) % 2 == 1 {
            -toward
        } else {
            toward
        }
    } else if d > 220 {
        dx.signum()
    } else if d < 70 {
        -dx.signum()
    } else {
        0
    };
    if dir == 0 {
        return 0;
    }
    let walk = if dir > 0 {
        buttons::RIGHT
    } else {
        buttons::LEFT
    };
    // A wall or a gap ahead: hover across it while hover lasts. A wall can be jumped without.
    let room = world::walk_room(sim, me, dir, 12);
    if room < 12 && (me.hover > 20 || (me.grounded && world::low_wall(sim, me, dir))) {
        walk | buttons::HOVER
    } else if room == 0 && stalled < 2 {
        0
    } else {
        // Pressing into a wall still lets the sim auto-step and slide off ledges.
        walk
    }
}
