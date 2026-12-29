//! Artificers and bodies (tech §2.5, CD §1.2): axis-aligned boxes swept against the grid one pixel
//! at a time, plus explosion damage and knockback, stains and contact damage (tech §2.6 steps
//! 2, 3, 4 and 6).
//!
//! Bodies collide with the grid, not with each other; the only body–artificer interaction is a
//! projectile's hit test against artificer hitboxes. Artificers pass through each other.

use serde::{Deserialize, Serialize};

use super::Sim;
use super::ca::{BlastSource, cell_rng, tick_key};
use super::status;
use crate::tables::StatusKind;
use crate::trig::isqrt;
use crate::{
    ARTIFICER_H, ARTIFICER_W, ArtificerId, DamageCause, DamageKind, FOOTSTEP_PX, Fx, MatId, Phase,
    Px, STATUS_KINDS, SeatId, SimEvent, StampKind, Tables,
};

const SALT_CRUMBLE: u64 = 0x4352_554D_424C_4500;

// ------------------------------------------------------------------------ tuning (TUNE(neon))

/// Walk speed, px/tick in Fx (60 px/s).
pub(super) const WALK: Fx = 256;
/// Panic Sprint in `Retreat` (CD §1.3: +25 %).
const PANIC_PCT: i32 = 125;
/// Walking while at least half submerged in a liquid.
const LIQUID_WALK_PCT: i32 = 60;
/// Gravity at 100 %, Fx/tick² (0.19 px/tick²).
pub(super) const GRAVITY: Fx = 48;
/// Hover thrust, Fx/tick², applied against gravity (net 0.16 px/tick² upward at 100 % gravity).
const HOVER_THRUST: Fx = 88;
/// Fastest hover climb, Fx/tick.
const HOVER_MAX_UP: Fx = 2 * 256;
/// Launch speed of a jump, Fx/tick: 35 px up at 100 % gravity, which clears 96 % of the ledges on
/// the shipped maps that are too tall to step up.
pub(super) const JUMP_SPEED: Fx = 960;
/// Height of a jump at 100 % gravity, in pixels. A fall is measured from this much lower, so
/// jumping off a safe ledge is safe too.
const JUMP_RISE_PX: i32 = JUMP_SPEED * (JUMP_SPEED - GRAVITY) / (2 * GRAVITY) / 256;
/// A held jump turns into hover once it rises no faster than this, Fx/tick. A shorter press
/// (a quarter of a second) is a plain jump and burns no fuel.
const JUMP_HOVER_SPEED: Fx = 256;
/// Ticks after walking off a ledge in which a press still jumps.
pub(super) const JUMP_GRACE_TICKS: u8 = 6;
/// Ticks an airborne press with a (nearly) empty tank is remembered, so it jumps on landing.
pub(super) const JUMP_EARLY_TICKS: u8 = 6;
/// Full hover gauge in hundredths of a unit (100 units, CD §1.2).
pub(super) const HOVER_FULL: u16 = 10_000;
/// Hover drain per tick in hundredths: a full gauge lasts about 2 s of thrust.
const HOVER_DRAIN: u16 = 84;
/// Horizontal acceleration under air control, Fx/tick².
const AIR_CONTROL: Fx = 16;
/// Ground friction on a sliding (knocked-back) artificer, Fx/tick².
const GROUND_DECEL: Fx = 48;
/// Speed cap for artificers and bodies, so sweeps are bounded (tech §2.5: 12 px/tick).
pub(super) const MAX_SPEED: Fx = 12 * 256;
/// Liquid drag cap on speed, Fx/tick.
const LIQUID_MAX_SPEED: Fx = 384;
/// Auto-step height in pixels (CD §1.2: 1–3 px).
const STEP_UP: i32 = 3;
/// Falls longer than this hurt (CD §1.2).
const FALL_SAFE_PX: i32 = 70;
/// Horizontal speed at which hitting a wall hurts, Fx/tick.
const SLAM_SPEED: Fx = 6 * 256;
/// Fall/slam damage range (CD §1.2: 8–20 HP).
const IMPACT_MIN: u16 = 8;
const IMPACT_MAX: u16 = 20;
/// Below this speed a artificer counts as at rest for quiescence, Fx/tick.
pub(super) const REST_SPEED: Fx = 64;
/// How far a buried artificer is lifted out of the terrain per tick, at most.
const UNSTICK_PX: i32 = 24;
/// Ticks inside solid rock, with nowhere to lift them, before it crumbles around a player at the
/// top edge: a third of a second.
const ENTOMBED_TICKS: u8 = 20;
/// Ticks between later tries to find them a free place.
const ENTOMBED_RETRY: u32 = 64;
/// Map edges for artificers (QA1 F4, Neon's ruling): `false` = the left and right edges are walls
/// (only the bottom is the abyss); `true` = walking or flying off a side rings out, as the
/// bottom does. Bodies always leave through the sides and the bottom; the sky stays open to them.
pub(super) const SIDE_EDGES_RING_OUT: bool = false;
/// While the Rising Lava Tide touches a artificer, check this often (ticks) whether it is sealed in
/// a pocket it cannot fit out of (P2b F1).
const SEALED_CHECK_TICKS: u32 = 15;
/// Bodies alive at once (tech §3.4, INV-8).
pub(super) const MAX_BODIES: usize = super::MAX_SEATS * crate::MAX_RAYS as usize;
/// Explosions reach this far beyond their crater radius (Juice-2: 8 → 12 px shockwave envelope).
const BLAST_REACH: i32 = 12;
/// Player impulse only. Four linked kegs must still throw someone about
/// 100 px along the bridge when just one grain supplies the impulse.
const POWDER_SHOVE_PCT: i64 = 250;
/// A new keg can catch a flying player within the same half second, but the
/// first six steps clear its own shower of sparks before another shove.
pub(super) const KEG_FLIGHT: u8 = crate::DAMAGE_TICK as u8;
const SPARK_STEPS: u8 = 6;
/// Vine Grapple reel-in speed, Fx/tick (TUNE(neon)).
const REEL_SPEED: Fx = 6 * 256;
/// The reel ends this close to the anchor, in pixels.
const REEL_DONE_PX: i32 = 10;
/// No seat: a sandbox training dummy.
pub(super) const NO_SEAT: u8 = u8::MAX;

const W: i32 = ARTIFICER_W as i32;
const H: i32 = ARTIFICER_H as i32;

// ------------------------------------------------------------------------ state

/// What the jump remembers between ticks. The sim finds a new press itself, from the buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Jump {
    /// `HOVER` was down last tick.
    pub held: bool,
    /// The press now held made a jump that has not turned into hover yet.
    pub rising: bool,
    /// In the air from a jump: the fall is measured from [`JUMP_RISE_PX`] lower.
    pub airborne: bool,
    /// Ticks left in which a press off a ledge still jumps.
    pub grace: u8,
    /// Ticks left in which a landing plays the remembered press.
    pub early: u8,
}

/// Kinds of damage, for one [`Harm`] each.
const HARM_KINDS: usize = DamageKind::Choke as usize + 1;

/// The kinds of damage that come in ticks: all but `Impact`.
pub(super) const TICK_KINDS: usize = 5;
/// Reaction blasts share a damage allowance. A keg can redirect a launch
/// after the initial sparks clear, without reopening that allowance.
pub(super) const BLAST_SLOT: usize = 0;

/// Where [`Artificer::dealt`] keeps `kind`. `None`: always direct.
pub(super) const fn tick_slot(kind: DamageKind) -> Option<usize> {
    match kind {
        DamageKind::Impact => None,
        DamageKind::Blast => Some(BLAST_SLOT),
        DamageKind::Burn => Some(1),
        DamageKind::Corrode => Some(2),
        DamageKind::Shock => Some(3),
        DamageKind::Choke => Some(4),
    }
}

/// Something that hurts for as long as a player is in it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Harm {
    /// In each [`crate::DAMAGE_TICK`], before the player's statuses.
    pub hit: u16,
    pub kind: DamageKind,
    pub cause: DamageCause,
    pub by: Option<SeatId>,
}

/// A artificer (state). `x`, `y` are the top-left of the 8×14 hitbox in Fx.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Artificer {
    pub id: u8,
    pub seat: u8,
    pub team: u8,
    pub x: Fx,
    pub y: Fx,
    pub vx: Fx,
    pub vy: Fx,
    pub facing_left: bool,
    pub hp: u16,
    pub max_hp: u16,
    /// Hundredths of a hover unit, `0..=HOVER_FULL`.
    pub hover: u16,
    pub stains: [u8; STATUS_KINDS],
    pub cooldowns: [u8; crate::SLOTS],
    pub swift_cd: u8,
    pub grounded: bool,
    pub hovering: bool,
    pub alive: bool,
    /// Highest (smallest) top row since the artificer was last supported, for fall damage.
    pub fall_top: i32,
    /// Pixels walked since the last footstep.
    pub stride: u16,
    /// What each kind of damage has taken in this [`crate::DAMAGE_TICK`], by [`tick_slot`].
    pub dealt: [u16; TICK_KINDS],
    /// Remaining steps of a powder launch. Independent of the damage clock.
    pub keg: u8,
    /// Consecutive ticks spent overlapping terrain (INV-6).
    pub stuck: u8,
    /// Vine Grapple: ticks of reel-in left (0 = not reeling) and the anchor in pixels.
    pub reel: u8,
    pub reel_x: i16,
    pub reel_y: i16,
    pub travel: super::travel::Journey,
    pub jump: Jump,
}

impl Artificer {
    pub(super) fn new(id: u8, seat: u8, team: u8, feet: (u16, u16), hp: u16) -> Artificer {
        let px = i32::from(feet.0) - W / 2;
        let py = i32::from(feet.1) - (H - 1);
        Artificer {
            id,
            seat,
            team,
            x: px << 8,
            y: py << 8,
            vx: 0,
            vy: 0,
            facing_left: false,
            hp,
            max_hp: hp,
            hover: HOVER_FULL,
            stains: [0; STATUS_KINDS],
            cooldowns: [0; crate::SLOTS],
            swift_cd: 0,
            grounded: false,
            hovering: false,
            alive: true,
            fall_top: py,
            stride: 0,
            dealt: [0; TICK_KINDS],
            keg: 0,
            stuck: 0,
            reel: 0,
            reel_x: 0,
            reel_y: 0,
            travel: Default::default(),
            jump: Default::default(),
        }
    }

    pub(super) fn px(&self) -> (i32, i32) {
        (self.x >> 8, self.y >> 8)
    }

    /// Hitbox centre in pixels.
    pub(super) fn centre(&self) -> Px {
        let (px, py) = self.px();
        Px {
            x: px + W / 2,
            y: py + H / 2,
        }
    }

    pub(super) fn contains(&self, x: i32, y: i32) -> bool {
        let (px, py) = self.px();
        x >= px && x < px + W && y >= py && y < py + H
    }

    /// Alive and above 0 HP: can act, counts for the win check.
    pub(super) fn standing(&self) -> bool {
        self.alive && self.hp > 0
    }
}

pub(super) fn clamp_speed(v: Fx) -> Fx {
    v.clamp(-MAX_SPEED, MAX_SPEED)
}

fn impact_damage(excess: i32, per: i32) -> u16 {
    let extra = (excess / per.max(1)).clamp(0, i32::from(IMPACT_MAX - IMPACT_MIN));
    IMPACT_MIN + extra as u16 // ≤ 12
}

// ------------------------------------------------------------------------ grid queries

pub(super) fn blast_damage(base: u16, power_pct: u16, (ray, share): (u16, u16)) -> u16 {
    let whole = u32::from(base) * u32::from(power_pct) / 100;
    super::spell::part_of(whole, ray, share).min(u32::from(u16::MAX)) as u16
}

/// The shockwave reaches farther than the crater. Actor damage and the
/// frozen-world aim guide both measure this from the actor's centre.
pub(super) fn blast_reach(b: &crate::tables::BlastProps, crater_pct: u16, share: u16) -> i32 {
    i32::from(super::ca::scaled_blast_radius(b, crater_pct)) + BLAST_REACH / i32::from(share.max(1))
}

/// Transient candidates for this physics step. The first hit sets the Blast
/// slot, but every reaction in that same step can compete for the shove.
pub(super) type ReactionShoves = [ReactionShove; super::turn::SANDBOX_MAX_ARTIFICERS];

#[derive(Clone, Copy, Default)]
pub(super) struct ReactionShove {
    best: Option<(Impulse, bool)>,
    powder_shot: bool,
    /// Only the initial hit opens competition to non-powder reactions too.
    first_hit: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Impulse(i64, i64);

impl Impulse {
    fn strength(self) -> i128 {
        let (x, y) = (i128::from(self.0), i128::from(self.1));
        x * x + y * y
    }

    fn push(self, vx: &mut Fx, vy: &mut Fx, limit: Fx) {
        let limit = i64::from(limit);
        *vx = (i64::from(*vx) + self.0).clamp(-limit, limit) as Fx;
        *vy = (i64::from(*vy) + self.1).clamp(-limit, limit) as Fx;
    }

    /// A keg throws up and away even if the grain was above the player's
    /// centre. Limit the sideways speed so there is time to see the arc.
    fn throw(self, w: &mut Artificer) {
        const SIDE: Fx = 9 * 256 / 2;
        const MIN_LIFT: Fx = 9 * 256 / 2;
        const MAX_LIFT: Fx = 6 * 256;
        if self.0.signum() == -i64::from(w.vx.signum()) {
            w.vx = 0;
        }
        self.launch(w);
        w.vx = w.vx.clamp(-SIDE, SIDE);
        w.vy = w.vy.clamp(-MAX_LIFT, -MIN_LIFT);
        w.keg = KEG_FLIGHT;
    }

    fn launch(self, w: &mut Artificer) {
        self.push(&mut w.vx, &mut w.vy, MAX_SPEED);
        w.grounded = false;
        w.reel = 0;
    }
}

impl Sim {
    /// The cell at `(x, y)`, or `None` off the grid.
    pub(super) fn cell_mat(&self, x: i32, y: i32) -> Option<MatId> {
        let (w, h) = (i32::from(self.state.w), i32::from(self.state.h));
        if x < 0 || y < 0 || x >= w || y >= h {
            return None;
        }
        Some(self.state.cells[self.idx(x as u16, y as u16)].mat)
    }

    /// Solid and powder cells stop bodies; off the grid is open (the abyss, the sky).
    pub(super) fn blocks(&self, x: i32, y: i32) -> bool {
        self.cell_mat(x, y)
            .is_some_and(|m| matches!(self.info(m).phase, Phase::Solid | Phase::Powder))
    }

    /// [`Sim::blocks`] for a body in flight. What a caster throws passes through a glowing speck in
    /// the air, so the first ray of a Fan does not set off the rest. A payload (`stage` above 0) may
    /// be born in the embers of its own carrier, and still goes off there.
    pub(super) fn stops_shot(&self, x: i32, y: i32, stage: u8) -> bool {
        self.blocks(x, y) && (stage > 0 || !self.floating_ember(x, y))
    }

    /// An Ember, or up to sixteen on top of each other, with nothing underneath.
    fn floating_ember(&self, x: i32, y: i32) -> bool {
        let ember = |y| {
            self.cell_mat(x, y).is_some_and(|m| {
                self.info(m).phase == Phase::Powder
                    && self.info_tags(m).contains(crate::tables::MatTags::IGNITER)
            })
        };
        ember(y)
            && (y + 1..=y + 16)
                .find(|&y| !ember(y))
                .is_some_and(|y| !self.blocks(x, y))
    }

    /// Whether `(x, y)` is a `Phase::Solid` cell.
    fn is_solid(&self, x: i32, y: i32) -> bool {
        self.cell_mat(x, y)
            .is_some_and(|m| self.info(m).phase == Phase::Solid)
    }

    /// Thin non-blocking solid rule (TF-Sim-Polish Rank 8 / Q5-6): returns `true` when `(x, y)`
    /// is a destructible `Phase::Solid` cell (`hardness < u8::MAX`, so indestructible Bedrock
    /// boundaries never become pass-through) and its contiguous horizontal run of `Phase::Solid`
    /// cells on row `y` has width `<= 3` px (such as 2 px ropes, chains, posts, decorative
    /// braces, and 1–3 px floating blast debris). Two structural shapes stay solid:
    /// - 1-px vessel/dam walls separating `Liquid`/`Powder` on one side from open space on the
    ///   other (sealed Crystal flasks and Wood Gunpowder kegs).
    /// - Walkable sloping/sagging 3-px-thick bridges whose 3-px row continues diagonally across
    ///   `y - 1` and `y + 1`, so Artificers never slip through bridges.
    ///
    /// Bounded O(1): at most 6 horizontal reads plus at most 4 neighbor reads.
    fn is_thin_nonblocking_solid(&self, x: i32, y: i32) -> bool {
        let Some(m) = self.cell_mat(x, y) else {
            return false;
        };
        let info = self.info(m);
        if info.phase != Phase::Solid || info.hardness == u8::MAX {
            return false;
        }
        let mut left = 0;
        while left < 3 && self.is_solid(x - left - 1, y) {
            left += 1;
        }
        let mut right = 0;
        while right < 3 && self.is_solid(x + right + 1, y) {
            right += 1;
        }
        let width = 1 + left + right;
        if width > 3 {
            return false;
        }
        let dense = |cx: i32, cy: i32| {
            self.cell_mat(cx, cy)
                .is_some_and(|m| matches!(self.info(m).phase, Phase::Liquid | Phase::Powder))
        };
        if width == 1 {
            if dense(x - 1, y) != dense(x + 1, y) {
                return false;
            }
        } else if width == 3 {
            let xl = x - left;
            let xr = x + right;
            // Keep sealed flask caps (3-px cap directly over an enclosed fluid/powder neck) solid.
            if dense(xl + 1, y + 1) || dense(xl + 1, y + 2) {
                return false;
            }
            let slopes_up_right = self.is_solid(xl - 1, y + 1) && self.is_solid(xr + 1, y - 1);
            let slopes_down_right = self.is_solid(xl - 1, y - 1) && self.is_solid(xr + 1, y + 1);
            if slopes_up_right || slopes_down_right {
                return false;
            }
        }
        true
    }

    /// Whether the hitbox at `(px, py)` overlaps a climbable vertical rope/chain/post: any
    /// [`Self::is_thin_nonblocking_solid`] cell whose contiguous vertical thin-solid span
    /// (scanning up/down up to 10 px) is at least 10 px tall.
    fn overlapping_vertical_rope(&self, px: i32, py: i32) -> bool {
        const MIN_ROPE_H: i32 = 10;
        for x in px..px + W {
            let mut y = py;
            while y < py + H {
                if !self.is_thin_nonblocking_solid(x, y) {
                    y += 1;
                    continue;
                }
                let mut span = 1;
                for dy in 1..MIN_ROPE_H {
                    if self.is_thin_nonblocking_solid(x, y - dy) {
                        span += 1;
                        if span >= MIN_ROPE_H {
                            return true;
                        }
                    } else {
                        break;
                    }
                }
                let mut down = 0;
                for dy in 1..MIN_ROPE_H {
                    if self.is_thin_nonblocking_solid(x, y + dy) {
                        down += 1;
                        span += 1;
                        if span >= MIN_ROPE_H {
                            return true;
                        }
                    } else {
                        break;
                    }
                }
                y += down + 2;
            }
        }
        false
    }

    /// Solids block artificers unless they are thin background/debris solids
    /// ([`Self::is_thin_nonblocking_solid`]); powders block only when settled on a blocking solid
    /// or deep pile (never loose/falling embers, ash, or sand raining through the air, Q4-8 /
    /// Juice-2).
    pub(super) fn artificer_blocks(&self, x: i32, y: i32) -> bool {
        self.blocks_motion(x, y, false)
    }

    fn blocks_motion(&self, x: i32, y: i32, launched: bool) -> bool {
        let Some(m) = self.cell_mat(x, y) else {
            return false;
        };
        match self.info(m).phase {
            Phase::Solid => !self.is_thin_nonblocking_solid(x, y),
            Phase::Powder => {
                // Ember is the only igniting powder. It still burns on contact.
                if launched && self.info_tags(m).contains(crate::tables::MatTags::IGNITER) {
                    return false;
                }
                let mut depth = 0;
                for k in 1..=8 {
                    match self.cell_mat(x, y + k) {
                        Some(below) => match self.info(below).phase {
                            Phase::Solid => return !self.is_thin_nonblocking_solid(x, y + k),
                            Phase::Powder => depth += 1,
                            _ => return false,
                        },
                        None => return false,
                    }
                }
                depth >= 8
            }
            _ => false,
        }
    }

    /// The hitbox at top-left `(px, py)` overlaps no blocking cell and stays inside the map's
    /// bounds for artificers: below the top edge, and between the side edges unless
    /// [`SIDE_EDGES_RING_OUT`]. Below the bottom edge is open (the abyss).
    pub(super) fn free(&self, px: i32, py: i32) -> bool {
        self.free_for_motion(px, py, false)
    }

    fn free_for_motion(&self, px: i32, py: i32, launched: bool) -> bool {
        if py < 0 || (!SIDE_EDGES_RING_OUT && (px < 0 || px + W > i32::from(self.state.w))) {
            return false;
        }
        (py..py + H).all(|y| (px..px + W).all(|x| !self.blocks_motion(x, y, launched)))
    }

    /// The hitbox at top-left `(px, py)` overlaps a blocking `Solid`-phase cell (INV-6).
    fn overlaps_solid(&self, px: i32, py: i32) -> bool {
        (py..py + H).any(|y| {
            (px..px + W).any(|x| self.is_solid(x, y) && !self.is_thin_nonblocking_solid(x, y))
        })
    }

    /// Where a buried hitbox at `(px, py)` goes:
    /// - When overlapping `Solid` terrain (INV-6): straight up by at most `UNSTICK_PX`, else the
    ///   nearest free spot up to `UNSTICK_PX` sideways (towards the map centre first) and up.
    /// - When overlapping only `Powder`: lift by at most `STEP_UP` only if the overlap is settled
    ///   powder burying the feet (bottom `STEP_UP` rows, supported below). Loose/falling grains
    ///   (embers, ash, sand raining past a hitbox) never teleport the artificer upward (Q4-8).
    ///
    /// Bounded: ≤ 25 + 48 × 25 hitbox probes.
    fn unstick(&self, px: i32, py: i32) -> Option<(i32, i32)> {
        if !self.overlaps_solid(px, py) {
            let feet_top = py + H - STEP_UP;
            let settled_at_feet = (py..py + H).all(|y| {
                (px..px + W).all(|x| {
                    !self.artificer_blocks(x, y) || (y >= feet_top && self.blocks(x, y + 1))
                })
            });
            if !settled_at_feet {
                return None;
            }
            return (1..=STEP_UP)
                .find(|&d| self.free(px, py - d))
                .map(|d| (px, py - d));
        }
        if let Some(d) = (1..=UNSTICK_PX).find(|&d| self.free(px, py - d)) {
            return Some((px, py - d));
        }
        let grid_w = i32::from(self.state.w);
        let inward = if px + W / 2 < grid_w / 2 { 1 } else { -1 };
        for s in 1..=UNSTICK_PX {
            for dx in [inward * s, -inward * s] {
                let nx = px + dx;
                if nx < 0 || nx + W > grid_w {
                    continue;
                }
                if let Some(d) = (0..=UNSTICK_PX).find(|&d| self.free(nx, py - d)) {
                    return Some((nx, py - d));
                }
            }
        }
        // Fallback when boxed against the top edge or a ceiling (e.g. Lava+Water Stone crust or
        // Cryo Ice forming near y = 0): search downward inside the grid so an artificer cannot be
        // pinned at py = 0 (INV-6).
        let grid_h = i32::from(self.state.h);
        if let Some(d) = (1..=UNSTICK_PX).find(|&d| py + d + H <= grid_h && self.free(px, py + d)) {
            return Some((px, py + d));
        }
        for s in 1..=UNSTICK_PX {
            for dx in [inward * s, -inward * s] {
                let nx = px + dx;
                if nx < 0 || nx + W > grid_w {
                    continue;
                }
                if let Some(d) =
                    (1..=UNSTICK_PX).find(|&d| py + d + H <= grid_h && self.free(nx, py + d))
                {
                    return Some((nx, py + d));
                }
            }
        }
        None
    }

    /// A artificer at `(px, py)` is sealed in: no chain of 1 px moves through free hitbox positions
    /// (walking, hovering, falling) gets it `UNSTICK_PX` away. If so, the nearest free spot outside
    /// that pocket (as [`Sim::unstick`]: least sideways first, towards the map centre, then up),
    /// so a pocket the tide floods is not a death trap (P2b F1). Bounded: a flood fill over at
    /// most 49 × 49 hitbox positions, then as many probes.
    fn sealed_escape(&self, px: i32, py: i32) -> Option<(i32, i32)> {
        const R: i32 = UNSTICK_PX;
        const SIDE: i32 = 2 * R + 1;
        let at = |dx: i32, dy: i32| ((dy + R) * SIDE + dx + R) as usize; // |dx|, |dy| ≤ R
        let mut seen = vec![false; (SIDE * SIDE) as usize];
        let mut queue = vec![(0i32, 0i32)];
        seen[at(0, 0)] = true;
        let mut head = 0;
        while let Some(&(dx, dy)) = queue.get(head) {
            head += 1;
            if dx.abs() == R || dy.abs() == R {
                return None; // reached the edge of the window: not sealed
            }
            for (nx, ny) in [(dx + 1, dy), (dx - 1, dy), (dx, dy + 1), (dx, dy - 1)] {
                if !seen[at(nx, ny)] && self.free(px + nx, py + ny) {
                    seen[at(nx, ny)] = true;
                    queue.push((nx, ny));
                }
            }
        }
        let grid_w = i32::from(self.state.w);
        let inward = if px + W / 2 < grid_w / 2 { 1 } else { -1 };
        for s in 0..R {
            for dx in [inward * s, -inward * s] {
                let nx = px + dx;
                if nx < 0 || nx + W > grid_w {
                    continue;
                }
                if let Some(d) = (0..R).find(|&d| !seen[at(dx, -d)] && self.free(nx, py - d)) {
                    return Some((nx, py - d));
                }
            }
        }
        None
    }

    /// The material supporting a hitbox at `(px, py)`: the blocking cell under its centre, else
    /// the first under its bottom edge.
    pub(super) fn support_mat(&self, px: i32, py: i32) -> Option<MatId> {
        self.support(px, py)
    }

    fn support(&self, px: i32, py: i32) -> Option<MatId> {
        self.support_for_motion(px, py, false)
    }

    fn support_for_motion(&self, px: i32, py: i32, launched: bool) -> Option<MatId> {
        let y = py + H;
        core::iter::once(px + W / 2)
            .chain(px..px + W)
            .find(|&x| self.blocks_motion(x, y, launched))
            .and_then(|x| self.cell_mat(x, y))
    }

    fn liquid_cells(&self, px: i32, py: i32) -> i32 {
        let mut n = 0;
        for y in py..py + H {
            for x in px..px + W {
                if let Some(m) = self.cell_mat(x, y)
                    && self.info(m).phase == Phase::Liquid
                {
                    n += 1;
                }
            }
        }
        n
    }

    /// Rung out: wholly below the bottom edge, or (with [`SIDE_EDGES_RING_OUT`]) wholly past a
    /// side edge. Symmetric: a hitbox rings out once its last column leaves either side.
    fn off_grid(&self, px: i32, py: i32) -> bool {
        let (w, h) = (i32::from(self.state.w), i32::from(self.state.h));
        py >= h || (SIDE_EDGES_RING_OUT && (px + W <= 0 || px >= w))
    }

    // -------------------------------------------------------------------- artificers (step 2)

    /// The dummy's facing is its direction, already in the snapshot and hash.
    /// Only choose a button. The ordinary step below handles water, traps and knocks.
    fn dummy_buttons(&self, w: &Artificer) -> u8 {
        use crate::buttons::{LEFT, RIGHT};
        if !self.walking_dummies()
            || w.seat != NO_SEAT
            || !w.standing()
            || !w.grounded
            || w.vx.abs() > WALK
            || w.vy != 0
        {
            return 0;
        }
        let (ahead, back) = if w.facing_left {
            (LEFT, RIGHT)
        } else {
            (RIGHT, LEFT)
        };
        if self.can_patrol(w, ahead) {
            ahead
        } else if self.can_patrol(w, back) {
            back
        } else {
            0
        }
    }

    fn can_patrol(&self, w: &Artificer, button: u8) -> bool {
        let (x, y) = w.px();
        // WALK is one pixel per tick on dry ground and slower in liquid.
        let next = x + if button == crate::buttons::LEFT {
            -1
        } else {
            1
        };
        // Most steps are on level ground. A full wall blocks even the highest step.
        if self.free(next, y) && self.support(next, y).is_some() {
            return true;
        }
        if !(0..=STEP_UP).any(|k| self.free(next, y - k) && self.free(x, y - k)) {
            return false;
        }
        // At a ledge, try the step and the resulting fall on just this actor.
        // Let it drop to a lower path if it can land alive on today's terrain.
        // No sim clone, no world steps, at most a second of falling.
        let mut trial = *w;
        let mut ignored = Vec::new();
        self.step_artificer(&self.tables, &mut trial, button, false, &mut ignored);
        for _ in 0..crate::TICKS_PER_SECOND {
            if !trial.standing() || self.off_grid(trial.px().0, trial.px().1) {
                return false;
            }
            if trial.grounded {
                return true;
            }
            self.step_artificer(&self.tables, &mut trial, 0, false, &mut ignored);
        }
        false
    }

    /// Moves every living artificer one tick. `intent` (buttons) applies to `active` only.
    pub(super) fn step_artificers(
        &mut self,
        active: Option<u8>,
        intent: u8,
        panic: bool,
        out: &mut Vec<SimEvent>,
    ) {
        let t = self.tables.clone();
        for i in 0..self.state.artificers.len() {
            let mut w = self.state.artificers[i];
            if !w.alive {
                continue;
            }
            let my_intent = if active == Some(w.id) && w.hp > 0 {
                intent
            } else {
                self.dummy_buttons(&w)
            };
            let thrust = self.step_artificer(&t, &mut w, my_intent, panic, out);
            self.count_hover(thrust);
            self.state.artificers[i] = w;
        }
        self.free_the_entombed(out);
    }

    /// Moves every living artificer one tick using per-seat movement `intents` (Live / open Sandbox).
    pub(super) fn step_artificers_multi(
        &mut self,
        intents: &[u8; super::MAX_SEATS],
        out: &mut Vec<SimEvent>,
    ) {
        let t = self.tables.clone();
        for i in 0..self.state.artificers.len() {
            let mut w = self.state.artificers[i];
            if !w.alive {
                continue;
            }
            let my_intent = if w.hp > 0 && usize::from(w.seat) < super::MAX_SEATS {
                intents[usize::from(w.seat)]
            } else {
                self.dummy_buttons(&w)
            };
            let thrust = self.step_artificer(&t, &mut w, my_intent, false, out);
            self.count_hover(thrust);
            self.state.artificers[i] = w;
        }
        self.free_the_entombed(out);
    }

    /// Whoever was lifted all the way to the top edge and is still encased there gets a hole of their
    /// own size, so they can walk, dig or fall out of it (INV-6). Rock that nothing can break moves them
    /// to the nearest free place instead, wherever that is.
    fn free_the_entombed(&mut self, out: &mut Vec<SimEvent>) {
        for i in 0..self.state.artificers.len() {
            let w = &self.state.artificers[i];
            let (px, py) = w.px();
            // The search below looks at the whole map, so a hopeless case retries only now and then.
            let due = w.stuck == ENTOMBED_TICKS
                || w.stuck > ENTOMBED_TICKS && self.state.tick.is_multiple_of(ENTOMBED_RETRY);
            if !w.alive || py > 0 || !due || !self.overlaps_solid(px, py) {
                continue;
            }
            let key = tick_key(self.state.seed, self.state.tick, SALT_CRUMBLE);
            for y in py..py + H {
                for x in px..px + W {
                    let breaks = self.cell_mat(x, y).is_some_and(|m| {
                        let i = self.info(m);
                        matches!(i.phase, Phase::Solid | Phase::Powder) && i.hardness < u8::MAX
                    });
                    if breaks {
                        let air = self.new_cell(MatId::AIR, cell_rng(key, x as u16, y as u16));
                        self.put(x as u16, y as u16, air); // on the grid (cell_mat)
                    }
                }
            }
            let at = self.state.artificers[i].centre();
            out.push(SimEvent::Stamp {
                kind: StampKind::Erase,
                at,
                to: at,
                size: ARTIFICER_W,
                mat: MatId::AIR,
            });
            if !self.free(px, py)
                && let Some((nx, ny)) = self.nearest_free(px, py)
            {
                let w = &mut self.state.artificers[i];
                (w.x, w.y) = ((nx << 8) | 0x80, (ny << 8) | 0x80);
                (w.vx, w.vy) = (0, 0);
                w.fall_top = ny;
            }
        }
    }

    /// A free hitbox position near `(px, py)`, ring by ring over the whole map. Looks at one in
    /// sixteen, others at each retry, so a map without any costs little per tick.
    fn nearest_free(&self, px: i32, py: i32) -> Option<(i32, i32)> {
        const STEP: i32 = 4;
        let (w, h) = (i32::from(self.state.w) - W, i32::from(self.state.h) - H);
        let retry = (self.state.tick / ENTOMBED_RETRY % 16) as i32;
        let (cx, cy) = (px + retry % STEP, py + retry / STEP);
        let open =
            |(x, y): &(i32, i32)| (0..=w).contains(x) && (0..=h).contains(y) && self.free(*x, *y);
        (0..=w.max(h) / STEP + 1).find_map(|ring| {
            let r = ring * STEP;
            let along = (-ring..=ring).flat_map(|k| {
                let k = k * STEP;
                [
                    (cx + k, cy + r),
                    (cx + k, cy - r),
                    (cx + r, cy + k),
                    (cx - r, cy + k),
                ]
            });
            let near = |&(x, y): &(i32, i32)| ((x - px).pow(2) + (y - py).pow(2), y, x);
            along.filter(open).min_by_key(near)
        })
    }

    /// Counts one tick of hover thrust at column `x` for the tick's sound statistics.
    fn count_hover(&mut self, thrust: Option<i32>) {
        if let Some(x) = thrust {
            let hover = &mut self.stats.hover;
            hover.count = hover.count.saturating_add(1);
            hover.x_sum = hover
                .x_sum
                .saturating_add(u64::try_from(x.max(0)).unwrap_or(0));
        }
    }

    /// Moves `w`, a copy of an artificer, one tick through the cells as they are. Changes nothing
    /// else, so [`Sim::predict_walk`] shares it. Returns the column it hovered at, if it did.
    pub(super) fn step_artificer(
        &self,
        t: &Tables,
        w: &mut Artificer,
        intent: u8,
        panic: bool,
        out: &mut Vec<SimEvent>,
    ) -> Option<i32> {
        use crate::buttons::{HOVER, LEFT, RIGHT};
        if intent & HOVER != 0 {
            w.leave_journey();
        }
        let (mut px, mut py) = w.px();

        let launched = w.keg > KEG_FLIGHT - SPARK_STEPS;
        w.keg = w.keg.saturating_sub(1);
        let free = |x, y| self.free_for_motion(x, y, launched);
        let support = |x, y| self.support_for_motion(x, y, launched);
        // Buried (sand poured in, a painted wall, a crust setting round it): lift out, bounded
        // (INV-6).
        if !free(px, py) {
            match self.unstick(px, py) {
                Some((nx, ny)) => {
                    if nx != px {
                        w.x = (nx << 8) | (w.x & 0xFF);
                        w.vx = 0;
                        px = nx;
                    }
                    py = ny;
                    w.y = (py << 8) | (w.y & 0xFF);
                    w.stuck = 0;
                }
                // Encased with no room within reach (e.g. under an overhang while a crust sets
                // through the hitbox): rise through the terrain, `UNSTICK_PX` a tick, until a
                // free spot is in reach, at most to the top edge (artificers stay below it; at the
                // edge itself INV-6 reports the artificer rather than it leaving the map).
                None if self.overlaps_solid(px, py) => {
                    py = (py - UNSTICK_PX).max(0);
                    w.y = (py << 8) | (w.y & 0xFF);
                    w.vy = w.vy.min(0);
                    w.stuck = w.stuck.saturating_add(1);
                }
                // INV-6 counts solid overlap only: loose powder (embers, sand) raining through
                // a hitbox is not "inside terrain" and passes on its own.
                None => w.stuck = 0,
            }
        } else {
            w.stuck = 0;
        }

        let grounded = support(px, py).is_some();
        let submerged = self.liquid_cells(px, py) * 2 >= W * H;
        // Ground that formed under a falling body since its last step.
        if grounded && !w.grounded && w.vy > 0 && w.reel == 0 && !submerged {
            let speed = u16::try_from(w.vy).unwrap_or(u16::MAX);
            w.vy = 0;
            self.land(t, w, (px, py), speed, out);
            w.fall_top = py;
        }
        let dir = i32::from(intent & RIGHT != 0) - i32::from(intent & LEFT != 0);
        if dir != 0 {
            w.facing_left = dir < 0;
        }

        // Horizontal intent.
        // Two seconds from the Lab spawn to the Sluice. Scale braking
        // and steering with speed so the stations are still easy to stop at.
        let pace = if self.is_lab() { 2 } else { 1 };
        let mut speed = pace * WALK;
        if panic {
            speed = speed * PANIC_PCT / 100;
        }
        if submerged {
            speed = speed * LIQUID_WALK_PCT / 100;
        }
        if grounded {
            if dir != 0 && w.vx.abs() <= speed {
                w.vx = dir * speed;
            } else {
                // Sliding after knockback, or standing still.
                w.vx -= w.vx.signum() * w.vx.abs().min(pace * GROUND_DECEL);
            }
        } else if dir != 0 && (w.vx * dir) < speed {
            w.vx = (w.vx + dir * pace * AIR_CONTROL)
                .clamp(-speed.max(w.vx.abs()), speed.max(w.vx.abs()));
        }

        // Vertical: hover, gravity.
        let mut gravity = GRAVITY * i32::from(self.state.config.gravity.pct()) / 100;
        // Vine Grapple: reel straight toward the anchor, weightless, until close or blocked.
        if w.reel > 0 {
            let c = w.centre();
            let (dx, dy) = (i32::from(w.reel_x) - c.x, i32::from(w.reel_y) - c.y);
            let d = i32::try_from(isqrt((dx * dx + dy * dy) as u64)).unwrap_or(i32::MAX);
            if d <= REEL_DONE_PX {
                w.reel = 0;
                w.vx /= 4;
                w.vy /= 4;
            } else {
                w.reel -= 1;
                let speed =
                    (REEL_SPEED * i32::from(w.travel.pull_pct.max(100)) / 100).min(MAX_SPEED);
                w.vx = speed * dx / d;
                w.vy = speed * dy / d;
                w.fall_top = py;
                gravity = 0;
            }
        }
        // A new press jumps from the ground, just past a ledge, or as a stroke in liquid.
        let held = intent & HOVER != 0;
        let press = held && !w.jump.held;
        w.jump.held = held;
        let footing = grounded || submerged || (w.jump.grace > 0 && w.vy >= 0);
        let jumped = w.reel == 0 && footing && (press || w.jump.early > 0);
        if jumped {
            w.vy = w.vy.min(-JUMP_SPEED);
            w.jump = Jump {
                held,
                rising: held,
                airborne: true,
                grace: 0,
                early: 0,
            };
            if grounded {
                out.push(self.footstep(w.id, px, py));
            }
        } else if press && w.hover <= HOVER_DRAIN * u16::from(JUMP_EARLY_TICKS) {
            // Too little fuel to stay up until it is forgotten.
            w.jump.early = JUMP_EARLY_TICKS;
        } else {
            w.jump.early = w.jump.early.saturating_sub(1);
        }
        w.jump.rising &= held && w.vy < -JUMP_HOVER_SPEED;
        // Holding HOVER while overlapping a vertical rope/chain/post climbs upward cleanly
        // without spending Hover fuel; walking or falling past without HOVER never snags.
        let rope_climb = w.reel == 0 && held && self.overlapping_vertical_rope(px, py);
        w.hovering = !rope_climb && held && !w.jump.rising && w.hover > 0;
        // Thrust never slows a rise that is already faster than it can climb.
        let lift = |vy: Fx| vy.min((vy - HOVER_THRUST).max(-HOVER_MAX_UP));
        let mut thrust = None;
        if rope_climb {
            w.vy = lift(w.vy);
            w.fall_top = py;
            w.jump.airborne = false;
        } else if w.hovering {
            w.hover = w.hover.saturating_sub(HOVER_DRAIN);
            w.vy = lift(w.vy);
            w.fall_top = py;
            w.jump.airborne = false;
            thrust = Some(w.centre().x);
        }
        if grounded && w.vy >= 0 && w.reel == 0 {
            w.vy = 0;
        } else {
            w.vy += gravity;
        }
        if submerged {
            w.vx = w.vx * 7 / 8;
            w.vy = (w.vy * 7 / 8).clamp(-LIQUID_MAX_SPEED.max(HOVER_MAX_UP), LIQUID_MAX_SPEED);
            w.fall_top = py;
        }
        w.vx = clamp_speed(w.vx);
        w.vy = clamp_speed(w.vy);

        // Sweep x, one pixel at a time, with auto-step.
        let nx = w.x + w.vx;
        let steps = (nx >> 8) - px;
        let s = steps.signum();
        let mut walked = 0u16;
        let mut blocked_x = false;
        for _ in 0..steps.abs() {
            if free(px + s, py) {
                px += s;
            } else if let Some(k) = (1..=STEP_UP)
                .find(|&k| (grounded || w.vy >= 0) && free(px + s, py - k) && free(px, py - k))
            {
                px += s;
                py -= k;
                w.y = (py << 8) | (w.y & 0xFF);
            } else {
                blocked_x = true;
                break;
            }
            walked += 1;
        }
        if blocked_x && w.reel > 0 {
            w.reel = 0;
        }
        if blocked_x {
            let slam = w.vx.abs();
            w.vx = 0;
            w.x = (px << 8) | 0x80;
            if slam >= SLAM_SPEED {
                let dmg = impact_damage((slam - SLAM_SPEED) >> 8, 1);
                status::hurt(t, w, dmg, DamageKind::Impact, DamageCause::Slam, None, out);
            }
        } else {
            w.x = nx;
        }

        // Stay on the ground walking down a slope (snap down up to STEP_UP).
        if grounded
            && dir != 0
            && w.vy == 0
            && support(px, py).is_none()
            && let Some(k) = (1..=STEP_UP).find(|&k| support(px, py + k).is_some())
            && free(px, py + k)
        {
            py += k;
            w.y = (py << 8) | (w.y & 0xFF);
        }

        // Sweep y.
        let ny = w.y + w.vy;
        let steps = (ny >> 8) - py;
        let s = steps.signum();
        let mut blocked_y = false;
        for _ in 0..steps.abs() {
            if free(px, py + s) {
                py += s;
            } else {
                blocked_y = true;
                break;
            }
        }
        if blocked_y {
            w.reel = 0;
        }
        // A fall can also end exactly on the ground, with nothing left to block.
        let down = s > 0 || w.vy > 0;
        let touched = down && !grounded && w.reel == 0 && support(px, py).is_some();
        if blocked_y || touched {
            let landing = down && !grounded;
            let speed = u16::try_from(w.vy.max(0)).unwrap_or(u16::MAX);
            w.vy = 0;
            w.y = if down { (py << 8) | 0xFF } else { py << 8 };
            if landing {
                self.land(t, w, (px, py), speed, out);
            }
        } else {
            w.y = ny;
        }

        let now_grounded = support(px, py).is_some();
        if now_grounded || submerged {
            w.fall_top = py;
            w.jump.airborne = false;
        } else {
            let rise = if w.jump.airborne { JUMP_RISE_PX } else { 0 };
            w.fall_top = w.fall_top.min(py + rise);
        }
        w.grounded = now_grounded;
        w.jump.grace = if now_grounded && !jumped {
            JUMP_GRACE_TICKS
        } else if w.vy < 0 {
            0
        } else {
            w.jump.grace.saturating_sub(1)
        };

        // Footsteps.
        if grounded && now_grounded && dir != 0 && walked > 0 {
            w.stride = w.stride.saturating_add(walked);
            if w.stride >= FOOTSTEP_PX {
                w.stride %= FOOTSTEP_PX;
                out.push(self.footstep(w.id, px, py));
            }
        }
        thrust
    }

    /// A fall ended at `speed` on what supports the hitbox at `(px, py)`.
    fn land(
        &self,
        t: &Tables,
        w: &mut Artificer,
        (px, py): (i32, i32),
        speed: u16,
        out: &mut Vec<SimEvent>,
    ) {
        out.push(SimEvent::Landed {
            artificer: ArtificerId(w.id),
            mat: self.support(px, py).unwrap_or(MatId::AIR),
            at: Px {
                x: px + W / 2,
                y: py + H,
            },
            speed,
        });
        let drop = py - w.fall_top;
        if drop > FALL_SAFE_PX {
            let dmg = impact_damage(drop - FALL_SAFE_PX, 5);
            status::hurt(t, w, dmg, DamageKind::Impact, DamageCause::Fall, None, out);
        }
    }

    /// The sound and dust of a foot leaving the ground under the hitbox at `(px, py)`.
    fn footstep(&self, id: u8, px: i32, py: i32) -> SimEvent {
        SimEvent::Footstep {
            artificer: ArtificerId(id),
            mat: self.support(px, py).unwrap_or(MatId::AIR),
            at: Px {
                x: px + W / 2,
                y: py + H,
            },
        }
    }

    // -------------------------------------------------------------------- explosions (step 4)

    /// Damage and knockback from an explosion at `(x, y)` to artificers and bodies in reach,
    /// falling off linearly from the centre (tech §2.6 step 4, `Impulse`). `by` is the seat that
    /// set it off, [`NO_SEAT`] for none.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn blast_actors(
        &mut self,
        (x, y): (u16, u16),
        blast: u8,
        impulse_pct: u16,
        power_pct: u16,
        crater_pct: u16,
        share: (u16, u16),
        by: u8,
        source: BlastSource,
        shoves: &mut ReactionShoves,
        out: &mut Vec<SimEvent>,
    ) {
        let t = self.tables.clone();
        let Some(b) = t.blasts.get(usize::from(blast)) else {
            return;
        };
        let imp_pct = i64::from(impulse_pct);
        let reach = blast_reach(b, crater_pct, share.1);
        let reach64 = i64::from(reach);
        let (x, y) = (i32::from(x), i32::from(y));
        let impulse = |dx: i32, dy: i32| {
            let d2 = i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy);
            if d2 >= reach64 * reach64 {
                return None;
            }
            let d = i32::try_from(isqrt(d2 as u64)).unwrap_or(i32::MAX);
            if d >= reach {
                return None;
            }
            let fall = reach - d;
            // Plumper shockwave knockback falloff (100% at centre down to 25% at edge of reach)
            // so glancing blasts still pop artificers and bodies dramatically.
            let imp_weight = i64::from(fall) * 3 + reach64;
            let mag = (i64::from(b.impulse).saturating_mul(imp_pct) / 100)
                .saturating_mul(imp_weight)
                / (reach64 * 4);
            let (ux, uy) = if d == 0 { (0, -1) } else { (dx, dy) };
            let dd = i64::from(d.max(1));
            let dvx = mag * i64::from(ux) / dd;
            // Strong upward launch bias (Juice-2: 60% vs 33%) so blasts loft artificers in
            // dramatic Worms-style arcs across the arena rather than skidding along the floor.
            let dvy = mag * i64::from(uy) / dd - mag * 60 / 100;
            Some((fall, Impulse(dvx, dvy)))
        };
        let chain = source == BlastSource::Reaction;
        let direct_cause = if source == BlastSource::Storm {
            DamageCause::Storm
        } else {
            DamageCause::Blast
        };
        let powder = Some(blast) == t.flags.chain_blast;
        for (w, candidate) in self.state.artificers.iter_mut().zip(shoves) {
            // The final burn can already have spent this life before the impact.
            if source == BlastSource::Storm && !w.standing() {
                continue;
            }
            // Only another powder wave can bat a flying player on. It gets no
            // new damage allowance, even if it comes from a different player.
            let repeat = powder && !w.grounded && (1..=KEG_FLIGHT - SPARK_STEPS).contains(&w.keg);
            if !w.alive || (chain && w.dealt[BLAST_SLOT] > 0 && !candidate.first_hit && !repeat) {
                continue;
            }
            let c = w.centre();
            if let Some((fall, mut kick)) = impulse(c.x - x, c.y - y) {
                if chain {
                    candidate.first_hit |= w.dealt[BLAST_SLOT] == 0;
                    // A lone powder shove has to carry a keg. Scale the player's
                    // impulse only. Bodies still get the original per-grain push.
                    if powder {
                        kick = Impulse(
                            kick.0 * POWDER_SHOVE_PCT / 100,
                            kick.1 * POWDER_SHOVE_PCT / 100,
                        );
                    }
                    if candidate
                        .best
                        .is_none_or(|(old, _)| kick.strength() > old.strength())
                    {
                        candidate.best = Some((kick, powder));
                    }
                    // Equal flat damage, credited to the first reaction in reach.
                    // See reaction_blasts_share_one_flat_hit.
                    status::tick(
                        &t,
                        w,
                        b.damage,
                        DamageKind::Blast,
                        DamageCause::Blast,
                        seat(by),
                        out,
                    );
                } else {
                    candidate.powder_shot |= source == BlastSource::PowderShot;
                    kick.launch(w);
                    let base = i64::from(blast_damage(b.damage, power_pct, share));
                    let dmg = (base * i64::from(fall) + reach64 - 1) / reach64;
                    let dmg = u16::try_from(dmg).unwrap_or(u16::MAX);
                    status::hurt(&t, w, dmg, DamageKind::Blast, direct_cause, seat(by), out);
                }
            }
        }
        for body in self.state.bodies.iter_mut().filter(|b| b.live()) {
            if let Some((_, kick)) = impulse((body.x >> 8) - x, (body.y >> 8) - y) {
                kick.push(&mut body.vx, &mut body.vy, body.node.motion_limit());
            }
        }
    }

    /// Direct pushes happen immediately. Reactions come last, after the
    /// effects loop, so the largest impulse wins before the speed clamp.
    pub(super) fn launch_reactions(&mut self, shoves: ReactionShoves) {
        for (w, shove) in self.state.artificers.iter_mut().zip(shoves) {
            if let Some((kick, powder)) = shove.best {
                // A direct blast and its powder payload already have a combined
                // impulse. Preserve it and the contact with the liquids it laid.
                if powder && !shove.powder_shot {
                    kick.throw(w);
                } else {
                    kick.launch(w);
                }
            }
        }
    }

    // -------------------------------------------------------------------- contact (step 6)

    /// Forgets what each kind of damage has taken when a new [`crate::DAMAGE_TICK`] begins.
    pub(super) fn start_damage_tick(&mut self) {
        if self.damage_tick_begins() {
            self.stats.damage_tick = !self.stands;
            for w in &mut self.state.artificers {
                w.dealt = [0; TICK_KINDS];
            }
        }
    }

    /// Before a player's input while the world stands: what the walk so far has taken, and a clean slate for the
    /// world that a cast sets going.
    pub(super) fn take_dealt(&mut self) -> [[u16; TICK_KINDS]; Sim::MAX_ARTIFICERS as usize] {
        let mut taken = [[0; TICK_KINDS]; Sim::MAX_ARTIFICERS as usize];
        for (t, w) in taken.iter_mut().zip(&mut self.state.artificers) {
            *t = core::mem::take(&mut w.dealt);
        }
        taken
    }

    /// The input was no cast: the walk goes on.
    pub(super) fn put_dealt(&mut self, taken: &[[u16; TICK_KINDS]]) {
        for (t, w) in taken.iter().zip(&mut self.state.artificers) {
            for (was, now) in t.iter().zip(&mut w.dealt) {
                *now = (*now).max(*was);
            }
        }
    }

    /// What touching cells and clouds and active statuses do; ring-out. While the world stands only `mover`,
    /// who walked, flew or was carried this tick, feels anything.
    pub(super) fn contact_artificers(&mut self, mover: Option<u8>, out: &mut Vec<SimEvent>) {
        let t = self.tables.clone();
        // Cells the Rising Lava Tide has filled: its material, from row `tide_top` down.
        let (tide_mat, tide_hit) = match t.calamity(crate::Calamity::LavaTide) {
            Some(&crate::tables::CalamityProps::LavaTide { mat, per_tick, .. }) => (mat, per_tick),
            _ => (MatId::AIR, 0),
        };
        let tide_top = i32::from(self.state.h) - i32::from(self.state.turn.tide);
        for i in 0..self.state.artificers.len() {
            let mut w = self.state.artificers[i];
            if !w.alive {
                continue;
            }
            let (px, py) = w.px();
            if self.off_grid(px, py) {
                w.hp = 0;
                w.leave_journey();
                w.alive = false;
                out.push(SimEvent::RingOut {
                    artificer: ArtificerId(w.id),
                    at: w.centre(),
                });
                self.state.artificers[i] = w;
                continue;
            }
            if self.stands && mover != Some(w.id) {
                continue;
            }
            let mut rates = [0u8; STATUS_KINDS];
            let mut in_tide = false;
            // The strongest of each kind.
            let mut worst = [None::<Harm>; HARM_KINDS];
            let mut hurts = |h: Harm| {
                let slot = &mut worst[h.kind as usize];
                if h.hit > slot.map_or(0, |s| s.hit) {
                    *slot = Some(h);
                }
            };
            // The hitbox and the row under the feet.
            for y in py..=py + H {
                for x in px..px + W {
                    let Some(m) = self.cell_mat(x, y) else {
                        continue;
                    };
                    let c = self.state.cells[self.idx(x as u16, y as u16)];
                    let mut touch = |m: MatId| {
                        let Some(p) = t.mat(m) else {
                            return;
                        };
                        if let Some(s) = p.stain {
                            let k = s.kind as usize;
                            rates[k] = rates[k].max(s.rate);
                        }
                        let Some(cd) = p.contact_damage else {
                            return;
                        };
                        let tide = m == tide_mat && y >= tide_top;
                        in_tide |= tide;
                        hurts(Harm {
                            hit: if tide { tide_hit } else { cd.per_tick },
                            kind: cd.kind,
                            cause: if tide {
                                DamageCause::Tide
                            } else if c.flags.contains(crate::CellFlags::STORM) {
                                DamageCause::Storm
                            } else {
                                DamageCause::Contact { mat: m }
                            },
                            by: None,
                        });
                    };
                    touch(m);
                    if c.flags.contains(crate::CellFlags::BURNING) {
                        touch(t.flags.burning_as);
                    }
                    if c.flags.contains(crate::CellFlags::CHARGED) {
                        touch(t.flags.charged_as);
                    }
                }
            }
            self.cloud_harm(&w)
                .into_iter()
                .flatten()
                .for_each(&mut hurts);
            // In turns a status hurts in its victim's own turn, or it would hurt more the more rivals play.
            if self.state.live.is_some() || self.state.turn.active_artificer == w.id {
                status::harms(&t, &w).for_each(hurts);
            }
            // Fire on an Oiled coat: Inferno (CD §2.3).
            if rates[StatusKind::Burning as usize] > 0 {
                status::ignite(&t, &mut w, out);
            }
            status::stain(&t, &mut w, &rates, out);
            // Sealed in a pocket the tide is flooding: move out of it (P2b F1).
            if in_tide
                && self.state.tick.is_multiple_of(SEALED_CHECK_TICKS)
                && let Some((nx, ny)) = self.sealed_escape(px, py)
            {
                w.x = (nx << 8) | 0x80;
                w.y = (ny << 8) | (w.y & 0xFF);
                w.vx = 0;
                w.vy = 0;
                w.fall_top = ny;
            }
            for h in worst.into_iter().flatten() {
                status::tick(&t, &mut w, h.hit, h.kind, h.cause, h.by, out);
            }
            self.state.artificers[i] = w;
        }
    }
}

/// A seat byte as a responsible seat: [`NO_SEAT`] is nobody.
pub(super) fn seat(s: u8) -> Option<SeatId> {
    (s != NO_SEAT).then_some(SeatId(s))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{MatchInit, MatchMode, TickInput};

    fn chain_scene() -> Sim {
        let mut tables = Tables::phase1_stub();
        let powder = &mut tables.blasts[0];
        powder.damage = 20;
        let mut violet = powder.clone();
        violet.name = "slime_flux".into();
        violet.impulse *= 2;
        let mut flash = violet.clone();
        flash.name = "gas_flash".into();
        tables.blasts.extend([violet, flash]);
        let mut init = MatchInit::duel(771, &tables);
        init.config.mode = MatchMode::Live;
        let mut sim = Sim::new(Arc::new(tables), &init).unwrap();
        sim.tick_multi(&[TickInput::default(); 2], &mut Vec::new());
        sim
    }

    fn detonate(sim: &mut Sim, blast: u8, chain: bool, out: &mut Vec<SimEvent>) {
        let c = sim.state.artificers[0].centre();
        let at = ((c.x - 3) as u16, c.y as u16);
        let mut shoves = ReactionShoves::default();
        let source = if chain {
            BlastSource::Reaction
        } else {
            BlastSource::Shot
        };
        sim.blast_actors(
            at,
            blast,
            100,
            100,
            100,
            (0, 1),
            1,
            source,
            &mut shoves,
            out,
        );
        sim.launch_reactions(shoves);
    }

    #[test]
    fn a_keg_launch_clears_sparks_but_not_the_wall_behind_them() {
        let mut sim = chain_scene();
        let (x, y) = sim.state.artificers[0].px();
        let mat = |name| {
            MatId(
                sim.tables
                    .materials
                    .iter()
                    .position(|m| m.name == name)
                    .unwrap() as u8,
            )
        };
        let (ember, stone, powder) = (mat("Ember"), mat("Stone"), mat("Gunpowder"));
        for dy in 0..H {
            sim.paint_cell((x + W - 1) as u16, (y + dy) as u16, ember);
            sim.paint_cell((x + W) as u16, (y + dy) as u16, ember);
            sim.paint_cell((x - 1) as u16, (y + dy) as u16, powder);
        }
        // A one- to three-pixel post is normally passable.
        for dy in -24..H {
            for dx in 7..11 {
                sim.paint_cell((x + W + dx) as u16, (y + dy) as u16, stone);
            }
        }
        assert!(!sim.free(x, y));
        assert!(sim.free_for_motion(x, y, true));
        assert!(!sim.free_for_motion(x - 1, y, true));
        let mut out = Vec::new();
        detonate(&mut sim, 0, true, &mut out);
        let mut actor = sim.state.artificers[0];
        for i in 1..=SPARK_STEPS {
            sim.step_artificer(&sim.tables, &mut actor, 0, false, &mut out);
            if i == 1 {
                assert!(actor.px().0 > x && actor.px().1 < y);
            }
            assert!(actor.px().0 <= x + 7);
        }
        assert_eq!(actor.px().0, x + 7);
        assert_eq!(sim.cell_mat(x + W, y + H - 1), Some(ember));
        assert!(actor.px().1 < y - 18);
    }

    #[test]
    fn storm_follows_the_highest_keg_flight_even_after_restore() {
        let mut sim = chain_scene();
        super::super::storm::test_barrage(&mut sim);
        sim.state.tick = sim.live_warning_tick() + 1 + u32::from(Sim::STORM_HEAT) + 54;
        let mut out = Vec::new();
        detonate(&mut sim, 0, true, &mut out);
        for _ in 0..5 {
            sim.tick_multi(&[TickInput::default(); 2], &mut out);
        }
        let flyer = sim.state.artificers[0];
        assert!(flyer.keg > 0 && !flyer.grounded && flyer.vy < 0);
        assert_eq!(sim.storm_target(), Some(flyer.centre()));
        let mut copy = Sim::restore(sim.tables.clone(), &sim.snapshot()).unwrap();
        out.clear();
        let mut again = Vec::new();
        sim.tick_multi(&[TickInput::default(); 2], &mut out);
        copy.tick_multi(&[TickInput::default(); 2], &mut again);
        assert_eq!(out, again);
        assert_eq!(sim.state_hash(), copy.state_hash());
        assert!(out.iter().any(|e| matches!(
            e,
            SimEvent::Damage {
                artificer: crate::ArtificerId(0),
                kind: DamageKind::Burn,
                cause: DamageCause::Storm,
                by: None,
                ..
            }
        )));
    }

    #[test]
    fn a_second_keg_redirects_a_player_without_another_hit_even_after_restore() {
        let mut sim = chain_scene();
        let mut out = Vec::new();
        let hp = sim.state.artificers[0].hp;
        detonate(&mut sim, 0, true, &mut out);
        let mut copy = Sim::restore(sim.tables.clone(), &sim.snapshot()).unwrap();
        for game in [&mut sim, &mut copy] {
            let start = game.state.artificers[0].centre();
            for _ in 0..SPARK_STEPS {
                game.tick_multi(&[TickInput::default(); 2], &mut Vec::new());
            }
            let w = game.state.artificers[0];
            let c = w.centre();
            assert!(c.x > start.x && c.y < start.y && w.vx > 0);
            let mut batch = ReactionShoves::default();
            out.clear();
            for blast in [0, 1, 0] {
                game.blast_actors(
                    ((c.x + 3) as u16, c.y as u16),
                    blast,
                    100,
                    100,
                    100,
                    (0, 1),
                    1,
                    BlastSource::Reaction,
                    &mut batch,
                    &mut out,
                );
            }
            game.launch_reactions(batch);
            let w = game.state.artificers[0];
            assert!(w.vx < 0 && w.vy < 0);
            assert_eq!(w.keg, KEG_FLIGHT);
            assert_eq!(w.hp, hp - 20);
            assert!(out.is_empty());
        }
        assert_eq!(sim.state_hash(), copy.state_hash());
        sim.state.artificers[0].keg = KEG_FLIGHT + 1;
        assert!(Sim::restore(sim.tables.clone(), &sim.snapshot()).is_err());
    }

    #[test]
    fn a_shot_that_lights_a_keg_is_different_from_a_shot_delivering_powder() {
        for source in [BlastSource::Shot, BlastSource::PowderShot] {
            let mut sim = chain_scene();
            let c = sim.state.artificers[0].centre();
            let mut batch = ReactionShoves::default();
            let mut out = Vec::new();
            for effect in [source, BlastSource::Reaction] {
                sim.blast_actors(
                    ((c.x - 3) as u16, c.y as u16),
                    0,
                    100,
                    100,
                    100,
                    (0, 1),
                    0,
                    effect,
                    &mut batch,
                    &mut out,
                );
            }
            sim.launch_reactions(batch);
            let w = sim.state.artificers[0];
            assert_eq!(w.keg > 0, source == BlastSource::Shot);
            assert!(w.hp < w.max_hp - 20);
            if source == BlastSource::PowderShot {
                let raw = sim.tables.blasts[0].impulse * 55 / 64;
                assert_eq!(w.vx, raw + raw * 5 / 2);
            }
        }
    }

    #[test]
    fn reaction_shove_boosts_only_players_hit_by_powder() {
        for blast in [0, 2] {
            let mut sim = chain_scene();
            let c = sim.state.artificers[0].centre();
            let origin = crate::sim::spell::Origin {
                ray: 0,
                owner: 0,
                book: 0,
                slot: 0,
                journey: sim.begin_journey(0, 0),
                x: c.x,
                y: c.y,
                motion: (0, 0),
            };
            let mut out = Vec::new();
            let shots = sim.cast_group(0, 0, 0).unwrap();
            sim.launch_group(origin, 0, &shots, (1 << 14, 0), 90, &mut out);
            let body = &mut sim.state.bodies[0];
            (body.x, body.y, body.vx, body.vy) = (c.x << 8, c.y << 8, 0, 0);
            // At three pixels from the centre, reach 16, weight (3*13+16)/64.
            let raw = sim.tables.blasts[usize::from(blast)].impulse * 55 / 64;
            detonate(&mut sim, blast, true, &mut out);
            let player = if blast == 0 { raw * 5 / 2 } else { raw };
            assert_eq!(sim.state.artificers[0].vx, player);
            assert_eq!(sim.state.bodies[0].vx, raw);
            detonate(&mut sim, blast, true, &mut out);
            assert_eq!(sim.state.artificers[0].vx, player);
            assert_eq!(sim.state.bodies[0].vx, raw * 2);
        }
    }

    #[test]
    fn reaction_shove_uses_the_strongest_grain_in_either_order() {
        let launch = |offsets: &[i32]| {
            let mut sim = chain_scene();
            let c = sim.state.artificers[0].centre();
            for dx in offsets {
                sim.enqueue(crate::sim::ca::Effect::Explode {
                    x: (c.x - dx) as u16,
                    y: c.y as u16,
                    blast: 0,
                    impulse_pct: 100,
                    power_pct: 100,
                    crater_pct: 100,
                    share: (0, 1),
                    by: 1,
                    source: BlastSource::Reaction,
                });
            }
            sim.run_effects(&mut Vec::new());
            let w = sim.state.artificers[0];
            (w.vx, w.vy, w.hp)
        };
        let strong = launch(&[2]);
        assert!(strong.0 > 0);
        assert!(launch(&[-14]).0 < 0);
        assert_eq!(launch(&[-14, 2]), strong);
        assert_eq!(launch(&[2, -14]), strong);
        assert_eq!(launch(&[2, -2]), strong, "first wins ties");
    }

    #[test]
    fn reaction_shove_once_across_kinds_and_restore() {
        for (first, second) in [(0, 0), (1, 1), (0, 1), (1, 0), (2, 0), (0, 2)] {
            let mut sim = chain_scene();
            let hp = sim.state.artificers[0].hp;
            let mut out = Vec::new();
            detonate(&mut sim, first, true, &mut out);
            let w = sim.state.artificers[0];
            assert!(w.vx > 0);
            assert_eq!(w.hp, hp - 20);
            let mut copy = Sim::restore(sim.tables.clone(), &sim.snapshot()).unwrap();
            for game in [&mut sim, &mut copy] {
                out.clear();
                detonate(game, second, true, &mut out);
                assert!(out.is_empty());
                let now = game.state.artificers[0];
                assert_eq!((now.hp, now.vx, now.vy), (w.hp, w.vx, w.vy));
            }
            assert_eq!(sim.state_hash(), copy.state_hash());
            detonate(&mut copy, second, false, &mut out);
            assert!(copy.state.artificers[0].vx > w.vx);
            assert!(copy.state.artificers[0].hp < w.hp);

            sim.state.tick = crate::DAMAGE_TICK;
            sim.start_damage_tick();
            detonate(&mut sim, second, true, &mut out);
            assert!(sim.state.artificers[0].vx > w.vx);
            assert_eq!(sim.state.artificers[0].hp, hp - 40);
        }
    }

    #[test]
    fn reaction_shove_under_shield_and_damage_on_release() {
        for cast in [false, true] {
            let mut sim = chain_scene();
            let hp = sim.state.artificers[0].hp;
            let mut out = Vec::new();
            sim.state.live.as_mut().unwrap().actors[0].invuln = if cast { 60 } else { 2 };
            let snap = sim.shield_capture(&out);
            detonate(&mut sim, 0, true, &mut out);
            sim.shield_restore(&snap, &mut out);
            assert!(out.is_empty());
            let vx = sim.state.artificers[0].vx;
            assert!(vx > 0);
            let snap = sim.shield_capture(&out);
            detonate(&mut sim, 1, true, &mut out);
            sim.shield_restore(&snap, &mut out);
            assert_eq!(sim.state.artificers[0].vx, vx);
            assert_eq!(sim.state.artificers[0].hp, hp);
            let mut inputs = [TickInput::default(); 2];
            if cast {
                inputs[0].act = Some(crate::Act::Cast { slot: 0, power: 90 });
            } else {
                sim.tick_multi(&inputs, &mut out);
            }
            sim.tick_multi(&inputs, &mut out);
            assert_eq!(sim.state.live.as_ref().unwrap().actors[0].invuln, 0);
            assert_eq!(sim.state.artificers[0].hp, hp);
            detonate(&mut sim, 2, true, &mut out);
            assert_eq!(sim.state.artificers[0].hp, hp - 20);
        }
    }

    /// The automaton can put ground right under a falling body after its step. That is a landing
    /// like any other: one event, and the damage of the whole fall.
    #[test]
    fn ground_that_forms_under_a_falling_body_is_a_landing() {
        let t = Arc::new(Tables::minimal());
        let mut init = MatchInit::duel(771, &t);
        init.config.mode = MatchMode::Live;
        let mut sim = Sim::new(t, &init).unwrap();
        let mut out = Vec::new();
        for _ in 0..30 {
            sim.tick_multi(&[TickInput::default(); 2], &mut out);
        }
        if let Some(live) = &mut sim.state.live {
            live.actors[0].invuln = 0;
        }
        let w = &mut sim.state.artificers[0];
        assert!(w.grounded);
        let (hp, py) = (w.hp, w.y >> 8);
        (w.grounded, w.vy, w.fall_top) = (false, 1_500, py - 90);
        for tick in 0..3 {
            out.clear();
            sim.tick_multi(&[TickInput::default(); 2], &mut out);
            let landed = out
                .iter()
                .filter(|e| matches!(e, SimEvent::Landed { speed: 1_500, .. }))
                .count();
            assert_eq!(landed, usize::from(tick == 0), "tick {tick}: {out:?}");
        }
        assert!(sim.state.artificers[0].hp < hp, "a 90 px fall hurts");
    }
}
