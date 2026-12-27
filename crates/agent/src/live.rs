//! The reactive Live Trial bot (`live-and-wego-spec.md` §2.4).
//!
//! It decides a few times a second and holds that decision between decisions. Each decision
//! previews a handful of shots with [`Sim::lead_previewer`] on the world as it is (no sim clone):
//! approach or back off, hover over walls and away from hot ground, and fire the best ready spell
//! whose preview lands near the nearest standing enemy and clear of itself. It runs on the
//! owner's client and returns a [`TickInput`] like a player's sample.
//!
//! The match seed, seat and sequence of game states determine every choice,
//! including memory of the last cast. No wall clock or external random state.

mod deck;
mod wall;
use deck::Deck;
use sim::{
    Act, ArtificerId, ArtificerView, CastExtent, PreviewHit, Px, SLOTS, SeatId, ShotPreview, Sim,
    TickInput, buttons,
};
use std::sync::Arc;

use crate::aim::ShotParams;
use crate::attention::{self, Attention};
use crate::footwork::{Brake, Care, Footwork, brakes, room_beside};
use crate::stride::Stride;
use crate::terrain::{GAS_BRINE_CONDUCT, MaterialRoles, SpellProfile, gas_at_artificer};
use crate::way::Scout;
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

/// Out of position and less than this far along in so many ticks: this way leads nowhere, so it
/// tries the other for a while.
const STUCK_PX: i32 = 16;
const MARK_TICKS: u32 = 60;
const DETOUR_TICKS: u32 = 80;

/// How far off Easy's shots go, at most, at somebody who walks: tenths of a degree. At a runaway in
/// the air it is up to twice that, at one who stands still nothing.
const EASY_WOBBLE: i32 = 200;

/// How many px closer a rival seems for each life they have left.
const LIFE_PX: i32 = 80;

/// A rival in sight and this near is somebody to fight here.
const SIGHT_PX: i32 = 300;

/// Ticks between two looks at where the feet are going.
const STEP_TICKS: u32 = 10;
/// And from aiming to the next look.
const STEER_AFTER: u32 = 3;

/// Tactical drops in about this far from the nearest enemy, in pixels.
const RESPAWN_RANGE_PX: i32 = 160;

/// Per-seat state of one reactive bot.
#[derive(Clone, Debug)]
pub struct LiveBot {
    seat: SeatId,
    kind: BotKind,
    /// Tick of the next decision.
    next: u32,
    /// Keys held until the next decision, if it is not simply going somewhere.
    held: Option<u8>,
    lift: crate::footwork::Lift,
    /// Decisions in a row that found no shot: the bot is out of position.
    stalled: u16,
    aim: u16,
    preview: ShotPreview,
    deck: Option<Arc<Deck>>,
    /// Only the repeat penalty resets on knockout. Keeping the previous
    /// cast tick avoids starting every life with the same search order.
    last_slot: Option<u8>,
    last_tick: u32,
    feet: Footwork,
    stride: Stride,
    /// Up was pressed last tick.
    up: bool,
    /// When it looks where it is going again. Both bots do that equally often: only their aim
    /// differs.
    look: u32,
    /// The keys it would like to hold, or else the way it would like to go: tried out on the next
    /// tick.
    wish: Option<(Option<u8>, i32)>,
    /// The height at which it stays above a cloud that lies on the ground.
    aloft: Option<i32>,
    /// Where it was a second ago, and until when it goes the other way because that got it nowhere.
    mark: (u32, Px),
    detour: u32,
    scout: Scout,
    attention: Attention,
    /// The player it goes looking for, whoever else is nearer.
    target: Option<ArtificerId>,
    /// Getting out of its own cloud: until this tick, and which way.
    clear: (u32, i32),
    cover: Option<wall::Cover>,
}

impl LiveBot {
    pub fn new(kind: BotKind, seat: SeatId) -> LiveBot {
        LiveBot {
            seat,
            kind,
            next: 0,
            held: None,
            lift: Default::default(),
            stalled: 0,
            aim: 0,
            preview: ShotPreview::default(),
            deck: None,
            last_slot: None,
            last_tick: 0,
            feet: Footwork::default(),
            stride: Stride::default(),
            up: false,
            look: 0,
            wish: None,
            aloft: None,
            mark: (0, Px { x: 0, y: 0 }),
            detour: 0,
            scout: Scout::default(),
            attention: Attention::default(),
            target: None,
            clear: (0, 0),
            cover: None,
        }
    }

    pub fn digging(&self)->bool{self.scout.dig.is_some()}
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
        self.attention.watch(sim, &actors);
        let Some(me) = actors
            .iter()
            .find(|a| a.seat == Some(self.seat) && a.alive && a.hp > 0)
        else {
            self.last_slot = None;
            self.held = None;
            self.stride = Stride::default();
            self.wish = None;
            self.scout.start_again(tick);
            self.cover = None;
            self.attention.forget();
            self.target = None;
            return TickInput {
                act: self.pick_respawn(sim),
                ..TickInput::default()
            };
        };
        // Stand behind actual cover briefly instead of immediately
        // steering into it or searching for a way through it.
        if let Some(cover) = self.cover {
            if cover.shields(sim, me) && tick >= self.clear.0 {
                if tick >= self.look {
                    self.look = tick + STEP_TICKS;
                    self.feet.keys(sim, me, CARE);
                }
                if !self.feet.in_trouble() {
                    self.stalled = 0;
                    self.scout.sees(tick);
                    self.wish = None;
                    self.up = false;
                    return TickInput {
                        aim: self.aim,
                        ..TickInput::default()
                    };
                }
            }
            self.cover = None;
        }
        if tick < self.next {
            // Aiming and looking where it goes never fall on the same tick.
            if tick >= self.look {
                self.steer(sim, me, &actors);
            } else if let Some((keys, dir)) = self.wish.take() {
                self.set_out(sim, info, me, keys, dir);
            } else {
                let foes: Vec<ArtificerView> = rivals(me, &actors)
                    .filter(|a| self.target.is_none_or(|t| t == a.id))
                    .copied()
                    .collect();
                let patience = match self.kind {
                    BotKind::Easy => 60,
                    BotKind::Tactical => 20,
                };
                let pull = info.config.gravity.pct();
                let above = self.tide_line(sim).filter(|&line| me.pos.y > line);
                self.scout.think(sim, me, &foes, pull, patience, above);
            }
            return TickInput {
                buttons: self.press(sim, me),
                aim: self.aim,
                act: None,
            };
        }
        self.next = tick + self.period() + u32::from(self.seat.0) % 3;
        self.look = tick + STEER_AFTER;
        let target = self.attention.target(sim, me, &actors);
        if target.is_some() && target != self.target {
            self.scout.look_elsewhere();
        }
        self.target = target;
        // Whoever is in sight first, then the nearest and the liveliest. Without a shot for a while, the others in turn.
        let mut foes: Vec<(bool, i32, &ArtificerView)> = rivals(me, &actors)
            .map(|a| {
                let far = world::dist(a.pos.x - me.pos.x, a.pos.y - me.pos.y);
                let hidden = far > SIGHT_PX || world::line_of_sight(sim, me.pos, a.pos).is_some();
                // Whoever has most lives left is worth going a little further for.
                let lives = sim.live_life(a.id).map_or(0, |l| i32::from(l.lives));
                (hidden, far - lives * LIFE_PX, a)
            })
            .collect();
        foes.sort_by_key(|(hidden, far, a)| (*hidden, *far, a.id));
        // Its own player before anyone else, once it sees them. Until then only they count as seen.
        foes.sort_by_key(|(hidden, _, a)| *hidden || target != Some(a.id));
        let sees = match target {
            Some(id) => foes.iter().any(|(hidden, _, a)| !hidden && a.id == id),
            None => foes.first().is_none_or(|(hidden, ..)| !hidden),
        };
        if sees {
            self.scout.sees(tick);
            self.attention.found(tick);
        }
        let turn = usize::from(self.stalled / 2) % foes.len().max(1);
        let foe = foes.get(turn).map(|f| f.2);
        // Getting its breath back is not the same as finding nothing.
        let ready = sim
            .live_cooldowns(me.id)
            .is_some_and(|(_, _, recovery)| recovery == 0);
        let early = attention::opening(sim);
        if ready
            && let Some(book) = info.book(self.seat)
            && self
                .deck
                .as_ref()
                .is_none_or(|d| !d.matches(sim.tables(), book))
        {
            self.deck = Some(Arc::new(Deck::new(sim.tables(), book)));
            self.last_slot = None;
        }
        let mut cast = foe
            .filter(|_| !early)
            .and_then(|foe| self.pick_cast(sim, info, me, foe));
        if self.kind == BotKind::Easy
            && let (Some((_, aim, _)), Some(foe)) = (&mut cast, foe)
        {
            // It shoots at where they are, and not steadily at somebody who runs.
            let speed = world::dist(foe.vx, foe.vy).min(512);
            let off = speed * EASY_WOBBLE / 256;
            let die = sim::rng::rng(info.seed, tick, u16::from(self.seat.0), 0, 21);
            let by = (die % (2 * off as u32 + 1)) as i32 - off; // off is not negative
            *aim = crate::angle_from_decideg(crate::decideg_from_angle(*aim) + by);
        }
        match cast {
            Some((_, aim, _)) => {
                self.aim = aim;
                self.stalled = 0;
            }
            None if !ready || early => {}
            None => self.stalled = self.stalled.saturating_add(1),
        }
        if cast.is_none()
            && let Some(at) = self.scout.dig
        {
            cast = self.pick_dig(sim, me, at);
            if let Some((_, aim, _)) = cast {
                self.aim = aim;
            }
        }
        if let Some((slot, _, _)) = cast {
            self.last_slot = Some(slot);
            self.last_tick = tick;
        }
        if self.kind == BotKind::Tactical
            && let Some((slot, aim, _)) = cast
            && self
                .deck
                .as_ref()
                .and_then(|d| d.shots[usize::from(slot)])
                .and_then(|s| s.cloud())
                .is_some()
        {
            let left = (900..2700).contains(&crate::decideg_from_angle(aim));
            self.clear = (tick + CLEAR_TICKS, if left { 1 } else { -1 });
        }
        let mut act = cast.map(|(slot, _, power)| Act::Cast { slot, power });
        if act.is_none()
            && ready
            && !early
            && self.kind == BotKind::Tactical
            && self.target.is_none()
            && tick >= self.clear.0
            && let Some(deck) = self.deck.as_ref()
            && let Some(rival) = foes.iter().find(|(hidden, _, _)| !hidden)
            && let Some((stroke, cover)) = wall::plan(sim, deck, me, rival.2, &actors)
        {
            act = Some(stroke);
            self.cover = Some(cover);
        }
        TickInput {
            buttons: self.press(sim, me),
            aim: self.aim,
            act,
        }
    }

    /// The height to stay above once the Lava Tide rises: Easy lets it come closer.
    fn tide_line(&self, sim: &Sim) -> Option<i32> {
        let room = match self.kind {
            BotKind::Easy => 34,
            BotKind::Tactical => 56,
        };
        let line = i32::from(sim.size().1) - i32::from(sim.lava_tide_px()) - room;
        sim.turn().sudden_death.then_some(line)
    }

    /// Decides where to put its feet until it looks again.
    fn steer(&mut self, sim: &Sim, me: &ArtificerView, actors: &[ArtificerView]) {
        let tick = sim.tick_count();
        self.look = tick + STEP_TICKS;
        if tick >= self.mark.0 {
            let was = self.mark.1;
            let gone = world::dist(me.pos.x - was.x, me.pos.y - was.y);
            if self.stalled >= 2 && gone < STUCK_PX {
                self.detour = tick + DETOUR_TICKS;
            }
            self.mark = (tick + MARK_TICKS, me.pos);
        }
        let mind = rivals(me, actors).find(|a| Some(a.id) == self.target);
        let dir = movement(
            sim,
            me,
            mind.or_else(|| nearest(me, actors)),
            self.stalled >= 2,
            tick < self.detour,
        );
        // What cannot wait: out of its own cloud, or away from something that burns or comes down.
        let keys = match self.kind {
            BotKind::Easy => None,
            BotKind::Tactical => {
                let keys = self.feet.keys(sim, me, CARE);
                if tick < self.clear.0 {
                    Some(self.step_clear(sim, me))
                } else {
                    (self.feet.in_trouble() && !self.scout.dares()).then_some(keys)
                }
            }
        };
        let dir = match keys {
            Some(k) => side(k),
            None if self.kind == BotKind::Tactical && self.feet.trouble_ahead(dir) => 0,
            None => dir,
        };
        self.aloft = match self.kind {
            BotKind::Tactical if keys.is_none() => {
                above_the_gas(sim, me, dir, self.aloft.is_some())
            }
            _ => None,
        };
        self.wish = Some((keys, dir));
    }

    /// Goes where it wished to, if that is not into a pit, whatever burns here.
    fn set_out(
        &mut self,
        sim: &Sim,
        info: &MatchInfo,
        me: &ArtificerView,
        keys: Option<u8>,
        dir: i32,
    ) {
        self.stride.set_pull(info.config.gravity.pct());
        if keys.is_some() {
            self.scout.turns_back();
        }
        self.held = keys.filter(|&k| self.stride.holds(sim, me, k));
        if self.held.is_none() && !self.scout.busy() {
            match self.aloft {
                Some(top) => self.stride.stay_up(top, dir),
                None => self.stride.choose(sim, me, dir, self.up),
            }
        }
    }

    /// The buttons for this tick.
    fn press(&mut self, sim: &Sim, me: &ArtificerView) -> u8 {
        let along = match self.held {
            None => self.scout.keys(sim, me),
            held => held,
        };
        let keys = along.unwrap_or_else(|| self.stride.keys(sim, me));
        let keys = self.lift.press(me, keys | self.brake(me));
        self.up = keys & buttons::HOVER != 0;
        keys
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
        // Nobody drops into the tide, as long as there is anything above it.
        if let Some(line) = self.tide_line(sim)
            && spots.iter().any(|s| i32::from(s.y) <= line)
        {
            spots.retain(|s| i32::from(s.y) <= line);
        }
        let spot = match self.kind {
            BotKind::Easy if !spots.is_empty() => {
                let h = sim
                    .tick_count()
                    .wrapping_mul(0x9E37_79B9)
                    .wrapping_add(u32::from(self.seat.0).wrapping_mul(0x85EB_CA6B));
                spots.get((h >> 16) as usize % spots.len()).copied()
            }
            BotKind::Easy => None,
            // In sight of somebody at mid range, and of whoever has been left alone before anyone else.
            BotKind::Tactical => {
                let alone = self.attention.lonely(sim, &actors, down).map(|a| a.pos);
                spots.iter().copied().min_by_key(|s| {
                    let at = Px {
                        x: i32::from(s.x),
                        y: i32::from(s.y),
                    };
                    let (hidden, far) = match alone {
                        Some(p) => (
                            world::line_of_sight(sim, at, p).is_some(),
                            world::dist(p.x - at.x, p.y - at.y),
                        ),
                        None => (!s.sightline, i32::from(s.enemy_dist)),
                    };
                    (hidden, (far - RESPAWN_RANGE_PX).unsigned_abs(), s.x)
                })
            }
        }?;
        Some(Act::Respawn {
            x: spot.x,
            y: spot.y,
        })
    }

    /// Up and back from where the cloud went, or straight up with no room behind.
    fn step_clear(&self, sim: &Sim, me: &ArtificerView) -> u8 {
        let dir = self.clear.1;
        let back = if !room_beside(sim, me, dir) {
            0
        } else if dir > 0 {
            buttons::RIGHT
        } else {
            buttons::LEFT
        };
        buttons::HOVER | back
    }

    /// A spell that opens the rock at `at`: what digs before what blows up.
    fn pick_dig(&self, sim: &Sim, me: &ArtificerView, at: Px) -> Option<(u8, u16, u8)> {
        let (slot_cd, _, recovery) = sim.live_cooldowns(me.id)?;
        if recovery > 0 {
            return None;
        }
        let deck = self.deck.as_ref()?;
        let far = world::dist(at.x - me.pos.x, at.y - me.pos.y);
        (0..SLOTS as u8)
            .filter(|&s| slot_cd[usize::from(s)] == 0)
            .filter_map(|s| deck.shots[usize::from(s)].map(|shot| shot.profile))
            .filter_map(|p| {
                let digs = p.carves_soft || p.drill_power > 0;
                let blast = i32::from(p.max_blast_radius);
                (digs || p.corrosive || (blast > 0 && far > blast + 8))
                    .then_some((!digs, blast, p.slot))
            })
            .min()
            .map(|(_, _, slot)| {
                let aim = crate::obs::bearing(at.x - me.pos.x, me.pos.y - at.y);
                (slot, aim, 100)
            })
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
        let shots = &self.deck.as_ref()?.shots;
        let gas = shots
            .iter()
            .flatten()
            .any(|s| s.bolt || (self.kind == BotKind::Tactical && s.cloud() == Some(true)))
            .then(|| sim.gas_snapshot())
            .flatten();
        let fog = |w: &ArtificerView| {
            gas.as_ref()
                .is_some_and(|g| gas_at_artificer(g, sim.size(), w).brine >= GAS_BRINE_CONDUCT)
        };
        // The first conducting pool on a bolt's path discharges. If the
        // caster is in mist too, a useful discharge is no longer a safe bet.
        let in_mist = fog(me);
        let conducting = !in_mist && fog(foe);
        let tick = sim.tick_count();
        // Keep Tactical's order stable across failed searches. Its rotation
        // must reach even the last candidate. Easy doesn't rotate.
        let roll = match self.kind {
            BotKind::Tactical => self.last_tick,
            BotKind::Easy => tick,
        };
        let mut ready: Vec<_> = shots
            .iter()
            .flatten()
            .filter(|s| slot_cd[usize::from(s.profile.slot)] == 0)
            .map(|s| {
                let slot = s.profile.slot;
                let die =
                    sim::rng::rng(info.seed, roll, u16::from(self.seat.0), u16::from(slot), 22);
                let recent = self.last_slot == Some(slot)
                    && tick.saturating_sub(self.last_tick) < 10 * sim::TICKS_PER_SECOND;
                (deck::priority(s, die, recent, conducting), die, s)
            })
            .collect();
        ready.sort_unstable_by_key(|&(score, die, s)| {
            (core::cmp::Reverse(score), die, s.profile.slot)
        });
        // The previews only reach the first few. After nothing came of those, Tactical tries the
        // others, and in between the angles.
        let again = match self.kind {
            BotKind::Easy => 0,
            BotKind::Tactical => usize::from(self.stalled),
        };
        let first = again % ready.len().max(1);
        ready.rotate_left(first);
        let between = if again % 2 == 1 { 50 } else { 0 };
        // In an electric cloud, letting out another one strikes the whole of it.
        if self.kind == BotKind::Tactical && in_mist {
            ready.retain(|&(_, _, s)| s.cloud() != Some(true));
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
        for (_, _, s) in ready {
            let slot = s.profile.slot;
            let Some(preview) = sim.lead_previewer(me.id, slot, PREVIEW_TICKS) else {
                continue;
            };
            let params = &s.profile.shot;
            let tol = tolerance(params);
            let clear = match self.kind {
                BotKind::Easy => SELF_SAFE_PX,
                BotKind::Tactical => s.clearance,
            };
            for lift in LIFTS {
                for power in POWERS {
                    if budget == 0 {
                        return best.or(near).map(|(_, s, a, p)| (s, a, p));
                    }
                    budget -= 1;
                    let aim = crate::angle_from_decideg(base + side * (lift + between));
                    preview(aim, power, &mut self.preview);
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
                        best = Some((miss, slot, aim, power));
                    }
                    let ratio = miss * 16 / tol.max(1);
                    if miss <= tol * NEAR_MISS && near.is_none_or(|(r, ..)| ratio < r) {
                        near = Some((ratio, slot, aim, power));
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

fn rivals<'a>(
    me: &ArtificerView,
    actors: &'a [ArtificerView],
) -> impl Iterator<Item = &'a ArtificerView> {
    let team = me.team;
    actors
        .iter()
        .filter(move |a| a.team != team && a.alive && a.hp > 0)
}

fn nearest<'a>(me: &ArtificerView, actors: &'a [ArtificerView]) -> Option<&'a ArtificerView> {
    rivals(me, actors).min_by_key(|a| (world::dist(a.pos.x - me.pos.x, a.pos.y - me.pos.y), a.id))
}

/// How far above the ground it floats over a cloud that lies there, px.
const ALOFT_PX: i32 = 30;
/// Fuel to take off with, and to come down with, of 100.
const ALOFT_FROM: u8 = 45;
const ALOFT_TO: u8 = 14;

/// The height to float at when harmful gas lies on the ground below and there is fuel for it.
fn above_the_gas(sim: &Sim, me: &ArtificerView, dir: i32, up: bool) -> Option<i32> {
    if me.hover < (if up { ALOFT_TO } else { ALOFT_FROM }) {
        return None;
    }
    // Something to come down on, here and where it is going.
    let ground = world::stand_below(sim, me.pos.x, me.pos.y)?;
    world::stand_below(sim, me.pos.x + dir * 2 * ALOFT_PX, me.pos.y)?;
    if ground - me.pos.y > 2 * ALOFT_PX {
        return None;
    }
    let there = ArtificerView {
        pos: Px {
            x: me.pos.x,
            y: ground,
        },
        ..*me
    };
    let gas = gas_at_artificer(&sim.gas_snapshot()?, sim.size(), &there);
    (gas.brine.max(gas.flame) >= GAS_BRINE_CONDUCT).then_some(ground - ALOFT_PX)
}

fn side(keys: u8) -> i32 {
    i32::from(keys & buttons::RIGHT != 0) - i32::from(keys & buttons::LEFT != 0)
}

/// Which way to go: approach to mid range, back off when crowded and away from hot ground. Without
/// a shot (`lost`) it closes in, or goes the other way for a while (`back`) to get out of a pocket.
fn movement(
    sim: &Sim,
    me: &ArtificerView,
    foe: Option<&ArtificerView>,
    lost: bool,
    back: bool,
) -> i32 {
    if let Some(world::Danger::Hot { .. }) = world::danger(sim, me) {
        return foe.map_or(1, |f| if f.pos.x >= me.pos.x { -1 } else { 1 });
    }
    let Some(foe) = foe else {
        return 0;
    };
    let dx = foe.pos.x - me.pos.x;
    let toward = if dx >= 0 { 1 } else { -1 };
    match dx.abs() {
        _ if lost && back => -toward,
        _ if lost => toward,
        221.. => toward,
        ..70 => -toward,
        _ => 0,
    }
}
