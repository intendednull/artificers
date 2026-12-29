//! The spell compiler and runtime. Deliveries in a group launch together in rail order.
//! The last delivery can carry a trigger that fires the next group. Stage indexes groups,
//! so bodies still carry one node and (book, slot, stage), with depth bounded by purchase cost.
//!
//! **Bodies.** [`Sim::advance`] moves one flying body one tick against a read-only world and
//! returns what happened plus the grid writes it wants (trail cells, dug cells, ignitions). The
//! tick pipeline applies those writes; [`Sim::preview_shot`] discards them. Both run the same
//! function, so the aim preview cannot drift from the real flight (Fable's ruling).
//!
//! **Bounded work.** A shared point budget, at most five rays per fan, 256 bodies
//! total, at most an arena diagonal per component of a swept step,
//! grid-clipped terrain writes and at most two `Conduct` effects per arc.

mod reading;
pub use reading::{PLAIN_THROW, Throw, WALK_SPEED, keep_different_casts, throw};
pub(super) mod crossing;
mod growth;
mod guide;
use guide::Follow;
mod liquid;
pub(super) mod persistent;
mod sticky;
mod warp;
use crate::enhancement::{
    self as bounds, PULSE_SPACING, ball_radius_hundredths, element_volume, scale, stamp_side,
};
pub(crate) use growth::enhancement_grows;
use growth::*;

use serde::{Deserialize, Serialize};

use super::Sim;
use super::actors::{Artificer, GRAVITY, MAX_BODIES, MAX_SPEED, NO_SEAT, clamp_speed};
use super::ca::{BlastSource, Effect, cell_rng, scaled_blast_radius, scaled_radius, tick_key};
use super::stamp::{StampRule, StampShape, corridor_contains};
use super::status;
use super::stroke::{LiveStroke, plan_stroke, rotate_stroke};
use crate::tables::{
    Behaviour, ConstructShape, DeliveryKind, FlagOp, MatTags, ModuleKind, StatMod, StatusKind,
    TriggerKind,
};
use crate::trig::{Q14, cos, isqrt, sin};
use crate::{ARTIFICER_H, ARTIFICER_W};
use crate::{
    Angle, ArtificerId, BodyId, CellFlags, DamageCause, DamageKind, Fx, MAX_LIVE_STROKES, MatId,
    ModuleRef, Phase, Pose, PreviewHit, PreviewImpact, Px, RejectReason, STROKE_MAX_INK,
    STROKE_MAX_PTS, STROKE_MAX_RADIUS, ShotPreview, SimEvent, Spellbook, StampKind, Stroke, Tables,
};

/// A ray stops on the last clear pixel. Keep the reason it stopped
/// alongside that pixel so Warp cannot sidestep a blocked destination.
fn blocks_warp(hit: PreviewHit) -> bool {
    matches!(hit, PreviewHit::Artificer(_) | PreviewHit::OutOfBounds)
}

/// Interpolate crossings once for both actual releases and the Warp guide.
/// A marker on the last pixel belongs to the next nonempty segment.
fn pulse_markers(
    from: (i32, i32),
    to: (i32, i32),
    start: u32,
    limit: u8,
) -> (u32, impl Iterator<Item = (i32, i32)>) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = isqrt(((i64::from(dx).pow(2) + i64::from(dy).pow(2)) * 256) as u64) as u32;
    let end = start + length;
    let limit = u32::from(limit);
    let first = start.div_ceil(PULSE_SPACING).max(1);
    let marks = (first..limit.min(end.div_ceil(PULSE_SPACING))).map(move |k| {
        let rem = k * PULSE_SPACING - start;
        let travel = |v: i32| (i64::from(v) * i64::from(rem) / i64::from(length)) as i32;
        (from.0 + travel(dx), from.1 + travel(dy))
    });
    (end.min(limit * PULSE_SPACING), marks)
}

fn gas_nozzle(
    origin: (i32, i32),
    end: (i32, i32),
    dir: (i32, i32),
    stage: u8,
    (phase_step, share): (u16, u16),
) -> (i32, i32) {
    // Start clear of the caster where possible, but never past the first hit.
    let offset = if stage == 0 && phase_step == 0 {
        12 / i32::from(share.max(1))
    } else {
        0
    };
    let nozzle = |a: i32, b: i32, d: i32| (a + d * offset / Q14).clamp(a.min(b), a.max(b));
    (
        nozzle(origin.0, end.0, dir.0),
        nozzle(origin.1, end.1, dir.1),
    )
}

// ------------------------------------------------------------------------ tuning (TUNE(neon))

/// Direct-hit soft cap per cast for standard slots (`0..=4`), split across copies.
const DIRECT_CAP: u16 = 45;
/// Direct-hit soft cap per cast for Ultimate slots (`5..=6`), split across copies (`artificer-spec.md` §2).
pub(super) const ULTIMATE_DIRECT_CAP: u16 = 65;
/// Maximum copies per cast. The budget of a spell runs out before it.
pub(super) const MAX_COPIES: u8 = crate::spellbook::MAX_RAYS;
/// Rays, and what they set off at once, that one cast may launch. The same number is shared by
/// everything that flying spells release in a tick.
const CAST_EMISSIONS: u16 = 256;
/// Streams of Liquid, Gas and Brush material that pour in one tick: any single cast. When several
/// players fill the arena with them, they take turns, and each pours its full volume over a longer
/// time. The stream that moves its caster never waits.
const STREAMS_PER_TICK: u32 = crate::MAX_RAYS as u32;
/// The same for the fixed fans of archived recipes.
const OLD_COPIES: u8 = 5;
/// The widest Fan, in degrees: all of the side the caster aims at. Reached at thirteen rays.
const MAX_FAN: u32 = 176;
/// Exact circular spacing, starting on the aim ray. This is outside the
/// authored range of the old spread values.
const RING: Angle = Angle::MAX;
/// Launch power of a cast fired by a trigger, percent of its module speed.
const TRIGGER_POWER: u8 = 60;
/// Airburst fires at the apex or after this many ticks of flight (CD §3.3: 1.2 s).
const APEX_TICKS: u16 = 72;
/// A peak reached before this much flight waits for it. A nearly level
/// Airburst then opens clear of its caster, beyond the 29 px reach of a
/// plain blast from half power up, but still above level ground.
const APEX_MIN_TICKS: u16 = 8;
/// A projectile that has not hit anything after this many ticks detonates where it is.
const BODY_LIFETIME: u16 = 600;
/// Wind acceleration on a body at wind 100 % and `wind_pct` 100, Fx/tick².
const WIND_ACCEL: i32 = 8;
/// Fallback launch speeds when a module's `speed` is 0, Fx/tick.
const BOLT_SPEED: Fx = 9 * 256;
const LOB_SPEED: Fx = 6 * 256;
/// Fallback pen drawing speed when a Paint module's `speed` is 0 (`terrain-flux-spec.md` §5.3).
const PEN_SPEED: Fx = 12 * 256;
/// Plain `Act::Cast` straight-stroke start offset clear of caster hitbox (px).
const PAINT_CAST_START: i32 = 12;
/// Direct-hit knockback for projectiles without a blast, Fx/tick (Juice-2: 1.0 → 3.0 px/tick).
pub(super) const HIT_IMPULSE: Fx = 3 * 256;
/// Lightning Arc knockback, Fx/tick ("high shock knockback"; Juice-2: 3.0 → 6.0 [2x]); Wet 3/2.
const ARC_IMPULSE: Fx = 6 * 256;
/// Wet chaining: an arc that hits a Wet artificer jumps to the nearest other artificer this close.
const ARC_CHAIN_PX: i32 = 60;
const ARC_CHAIN_HOPS: usize = 2;
/// Homing Drift steering, Fx/tick² ("gently curves"; Juice-2: 40 → 64 for snappier projectiles).
const HOMING_ACCEL: Fx = 64;
/// Cells a spark bolt may set alight in flight, and around its impact (Juice-2: 3 → 6).
pub(super) const SPARKS: u8 = 6;
/// Material Trail: thick blob droplets every `TRAIL_CADENCE` ticks, bounded to `TRAIL_MAX` blobs.
const TRAIL_CADENCE: u16 = 2;
pub(super) const TRAIL_MAX: u16 = 48;
/// Spawn grace: no Material Trail cell, and no spark-bolt impact sparks, within this many px
/// (Chebyshev) of the caster's hitbox, so fire, acid or ice laid at launch cannot spread or fall
/// back into the caster.
const TRAIL_GRACE_PX: i32 = 14;
/// Material Brush: stream length in ticks (CD §3.3: 0.7 s), start distance from the caster's
/// centre in px. The stream is two cells thick, so its line is `cells / 2` px long.
pub(super) const BRUSH_TICKS: u8 = 42;
const BRUSH_START: i32 = 22;
/// Tunnel Drill fallbacks when module stats omit `width` / `power`, and max scaled width (§4.2).
const DRILL_WIDTH: u16 = 14;
const DRILL_POWER: u8 = 130;
pub(super) const DRILL_WIDTH_CAP: u16 = bounds::WIDTH;
/// Construct(Bridge) root cast start offset clear of caster hitbox (px).
const BRIDGE_START: i32 = 8;
/// Construct caps & Pillar growth tuning (`terrain-flux-spec.md` §4.1; TF-Sim-Polish overdrive).
pub(super) const BOULDER_RADIUS_CAP: u16 = 36;
pub(super) const DOME_RADIUS_CAP: u16 = 48;
pub(super) const PILLAR_WIDTH_CAP: u16 = 56;
pub(super) const PILLAR_HEIGHT_CAP: u16 = 220;
const PILLAR_ROOT_PX: i32 = 16;
const PILLAR_RISE_PX: i32 = 6;
/// `Behaviour::Burrow` straight tunnel speed (4 px/tick) and caps (`terrain-flux-spec.md` §4.3).
const BURROW_SPEED: Fx = 4 * 256;
/// Ball spends eight ticks spinning up against the surface before it cuts.
pub(super) const DRILL_PAUSE: u8 = 8;
pub(super) const BURROW_DIST_CAP: u16 = bounds::WORLD_SPAN;
pub(super) const BURROW_WIDTH_CAP: u16 = bounds::WIDTH;
/// `DeliveryKind::Fault` fissure caps (`terrain-flux-spec.md` §4.4).
pub(super) const FAULT_RANGE_CAP: u16 = 200;
pub(super) const FAULT_WIDTH_CAP: u16 = 36;
/// Rune Mine: in Sandbox (no turns) a stuck mine arms after this many ticks.
const MINE_ARM_TICKS: u16 = 60;
/// Cryo freezes and chills within this radius, or the blast's crater if larger.
const CRYO_RADIUS: u16 = 10;
const PLUME_CRYO_RADIUS: u16 = 26;
const CHILL_MARGIN: i32 = 8;
/// Preserve the original splash pattern around impact. A larger payload
/// keeps spreading through neighbouring open cells after these rings.
const SPLASH_RADIUS: i32 = 28;
/// OnBounce fires the payload on at most this many bounces per body (`artificer-spec.md` §14.2).
pub(super) const ON_BOUNCE_MAX: u8 = 3;
/// Maximum PhaseStep shift distance in px (caps stacked PhaseStep modifiers).
pub(super) const PHASE_STEP_MAX: u16 = 128;
/// Boomerang constant pull back along the launch direction, Fx/tick².
const BOOMERANG_ACCEL: Fx = 64;
/// Disc radii for Transmute, including the separate legacy Orb rule.
const TRANSMUTE_RADIUS_DEFAULT: u16 = 28;
pub(super) const TRANSMUTE_RADIUS_CAP: u16 = bounds::WORLD_SPAN;
const TRANSMUTE_ULT_RADIUS_CAP: u16 = 40;
/// ShedEcho drop cadence in ticks and maximum echoes dropped per middle-copy body.
const SHED_INTERVAL: u16 = 15;
pub(super) const SHED_ECHO_MAX: u8 = 3;
/// Caps on Vortex pull radius (px) and acceleration strength (Fx/tick²).
pub(super) const VORTEX_MAX_RADIUS: u16 = bounds::WORLD_SPAN;
pub(super) const VORTEX_MAX_STRENGTH: u16 = scale(256, bounds::MAX_PERCENT);
/// Low-gravity / upward-accelerating bodies still rising above this y-coordinate cull cleanly.
pub(super) const SKY_CULL_Y: i32 = -128;
/// rng salt for spell cell writes.
const SALT_SPELL: u64 = 0x5350_454C_4C00_0000;

// ------------------------------------------------------------------------ compiled casts

/// One compiled cast (a delivery with its modifiers and the trigger after it). Not authored:
/// derived from a spell and the tables at cast time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Node {
    pub module: u8,
    pub kind: DeliveryKind,
    /// The delivery's bound material (Flask, Brush).
    pub mat: Option<MatId>,
    pub speed: Fx,
    pub gravity_pct: u16,
    pub wind_pct: u16,
    /// Direct damage per copy, after `DamagePct` and the soft cap.
    pub damage: u16,
    pub blast: Option<u8>,
    pub impulse_pct: u16,
    pub crater_pct: u16,
    pub bounces: u8,
    pub copies: u8,
    pub spread: Angle,
    pub cells: u16,
    pub range: u16,
    pub width: u16,
    pub power: u8,
    pub impulse: Fx,
    pub edge_spawn: Option<(MatId, u8)>,
    pub trail: Option<MatId>,
    /// Trail blob disc radius (`1` = 5-cell blob for `material_trail`; `2` = 13-cell blob for `brimstone_wake`).
    pub trail_radius: u8,
    pub cryo: bool,
    pub dig: bool,
    /// Homing Drift radius in px; 0 = none.
    pub homing: u16,
    /// PhaseStep origin shift distance in px; 0 = none.
    pub phase_step: u16,
    /// Boomerang constant pullback along launch direction.
    pub boomerang: bool,
    /// ShedEcho: middle copy drops reduced echoes straight down every `SHED_INTERVAL` ticks.
    pub shed_echo: bool,
    /// Vortex pull radius in px (0 = none) and strength in Fx/tick².
    pub vortex_radius: u16,
    pub vortex_strength: u16,
    /// Burrow tunnel distance in px (0 = none), bore diameter in px, and hardness power (§4.3).
    pub burrow_distance: u16,
    pub burrow_width: u16,
    pub burrow_power: u8,
    /// Optional gas fluid emission on impact/detonation `(species, amount, coarse_radius)`.
    pub gas_emit: Option<(crate::tables::GasSpecies, u16, u8)>,
    // Neutral and burning streams use the same nozzle geometry, but write
    // to their own fluid channels instead of any volatile gas species.
    pub neutral_gas: bool,
    pub burning_gas: bool,
    /// Optional radial wind/pressure impulse on impact/detonation `(coarse_radius, strength)`.
    pub gas_impulse: Option<(u8, u16)>,
    /// The trigger after this delivery; it fires the next node.
    pub trigger: Option<TriggerKind>,
    pub ball: bool,
    pub emitter: bool,
    pub split_spread: Angle,
    pub repulsion: bool,
    pub weightless: bool,
    pub pulse: bool,
    pub sticky: bool,
    pub carry: bool,
    pub warp: bool,
    pub when_near: bool,
    pub on_expire: bool,
    pub near_radius: u16,
    pub pulse_limit: u8,
    pub power_pct: u16,
    pub force_pct: u16,
    pub split: u8,
    pub erode: bool,
    pub transmute: Option<MatId>,
    pub shatter: bool,
    pub deposit: Option<MatId>,
    pub element: Option<MatId>,
    pub imprint: u64,
    pub duration: u16,
    pub size_pct: u16,
    pub volcano: bool,
    pub lightning: bool,
    /// How many rays share the spell, over this Split and every one before it. All the numbers
    /// above are one ray's part already. Blasts, clocks and fixed amounts divide by this.
    pub share: u16,
    /// Which of those rays this is, counted through every stage. A number too large to count is
    /// [`NO_PART`]: such a ray gets no damage and no material.
    pub ray: u16,
    /// Points of damage and cells of material that division left over. The rays get them as they
    /// launch, evenly over the fan ([`Node::dealt`]), so a flying ray has none left.
    pub rest: (u16, u16),
}

/// The ray number of anything past the last countable ray. It never adds to a spell.
pub(super) const NO_PART: u16 = u16::MAX;

/// Whether `ray` can be one of `share` rays. Only when there are too many to count is there a ray
/// without a number.
pub(super) fn counts(ray: u16, share: u16) -> bool {
    ray < share || share == NO_PART
}

/// Part `i` of `whole` things dealt evenly to `n`: they add up to exactly `whole`.
pub(super) fn part_of(whole: u32, i: u16, n: u16) -> u32 {
    if i >= n {
        return 0;
    }
    let up_to = |k: u64| k * u64::from(whole) / u64::from(n);
    (up_to(u64::from(i) + 1) - up_to(u64::from(i))) as u32 // <= whole
}

/// First delivery as it will actually launch, including suffix modifiers.
/// Used by bot aim, inspection and paint overlays. The blast is the most
/// damaging one across the whole chain, including triggered payloads.
pub fn opening_shot(
    t: &Tables,
    rail: &[ModuleRef],
) -> Option<(ModuleRef, crate::tables::ModuleStats, u8, bool)> {
    let nodes = compile(t, rail, crate::spellbook::high_damage_cap(t, rail))?;
    let n = nodes.first()?;
    let mut stats = node_stats(t, n)?;
    stats.blast = nodes
        .iter()
        .filter_map(|s| s.blast)
        .max_by_key(|&idx| (t.blasts.get(usize::from(idx)).map_or(0, |b| b.damage), idx));
    Some((
        ModuleRef {
            module: n.module,
            material: n.mat,
        },
        stats,
        n.copies,
        n.trigger.is_some() || n.split > 0,
    ))
}

/// How many rays share the blast that [`opening_shot`] reports.
pub fn blast_share(t: &Tables, rail: &[ModuleRef]) -> u16 {
    let nodes = compile(t, rail, crate::spellbook::high_damage_cap(t, rail)).unwrap_or_default();
    let damage = |id: u8| t.blasts.get(usize::from(id)).map_or(0, |b| b.damage);
    nodes
        .iter()
        .filter_map(|n| n.blast.map(|id| (damage(id), id, n.share)))
        .max()
        .map_or(1, |best| best.2)
}

fn node_stats(t: &Tables, n: &Node) -> Option<crate::tables::ModuleStats> {
    let mut stats = t.modules.get(usize::from(n.module))?.stats;
    stats.speed = n.speed;
    stats.damage = n.damage;
    stats.bounces = n.bounces;
    stats.gravity_pct = n.gravity_pct;
    stats.cells = n.cells;
    stats.range = n.range;
    stats.width = n.width;
    stats.blast = n.blast;
    match n.kind {
        DeliveryKind::Paint => {
            stats.range = n.range.saturating_add(n.phase_step);
            stats.cells = n.cells.min(STROKE_MAX_INK);
            stats.width = scaled_radius(n.width.max(1), n.crater_pct).clamp(1, STROKE_MAX_RADIUS);
        }
        DeliveryKind::Drill => {
            let width = if n.width == 0 { DRILL_WIDTH } else { n.width };
            stats.width = scaled_radius(width, n.crater_pct).clamp(1, DRILL_WIDTH_CAP);
        }
        _ => {}
    }
    Some(stats)
}

fn emitter_at(t: &Tables, rail: &[ModuleRef], owner: usize) -> Option<Node> {
    let emitter = |r: &ModuleRef| {
        t.modules
            .get(usize::from(r.module))
            .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
    };
    if !emitter(rail.get(owner)?) {
        return None;
    }
    let rank = rail[..owner].iter().filter(|r| emitter(r)).count();
    let nodes = compile(t, rail, crate::spellbook::high_damage_cap(t, rail))?;
    nodes.get(rank).copied()
}

/// Runtime delivery after resolving the trigger and any persistent field.
pub fn emitter_kind(t: &Tables, rail: &[ModuleRef], owner: usize) -> Option<DeliveryKind> {
    Some(emitter_at(t, rail, owner)?.kind)
}

/// Effective values for the selected emitter, including a triggered payload.
/// Unlike the opening-shot summary, report only this emitter's own blast.
pub fn emitter_stats(
    t: &Tables,
    rail: &[ModuleRef],
    owner: usize,
) -> Option<crate::tables::ModuleStats> {
    let n = emitter_at(t, rail, owner)?;
    let mut stats = node_stats(t, &n)?;
    if n.ball && n.burrow_distance > 0 {
        if n.kind != DeliveryKind::Mine {
            stats.range = n.burrow_distance;
        }
        stats.width = n.burrow_width;
    }
    Some(stats)
}

/// Sensor reach for a waiting payload, independent of its carrier's reach.
pub fn near_radius(t: &Tables, rail: &[ModuleRef], owner: usize) -> Option<u16> {
    let n = emitter_at(t, rail, owner)?;
    n.when_near.then_some(n.near_radius)
}

/// Simulation ticks between launch and release of the chosen payload.
pub fn fuse_ticks(t: &Tables, rail: &[ModuleRef], owner: usize) -> Option<u16> {
    match emitter_at(t, rail, owner)?.trigger? {
        TriggerKind::Timer { ticks } => Some(ticks),
        _ => None,
    }
}

/// Direct hit and center-of-blast damage for one emitter, per ray.
/// The blast uses the same integer rounding as actor damage before falloff.
pub fn power_values(t: &Tables, rail: &[ModuleRef], owner: usize) -> Option<(u16, u16)> {
    let n = emitter_at(t, rail, owner)?;
    let blast = n
        .blast
        .and_then(|id| t.blasts.get(usize::from(id)))
        .map_or(0, |b| n.blast_damage(b));
    Some((n.damage, blast))
}

/// How the rays of a Split divide a number between them. The first ray has the least.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PowerShare {
    pub least: u16,
    pub most: u16,
    /// Of all rays together, for one release of each trigger before them: exactly the number of
    /// the same spell without its Splits.
    pub total: u16,
    /// How many rays that is, over every stage so far. 1 without a Split.
    pub rays: u16,
}

/// Direct hit and center-of-blast damage for one emitter, over all of its rays. The least are
/// [`power_values`].
pub fn power_shares(
    t: &Tables,
    rail: &[ModuleRef],
    owner: usize,
) -> Option<(PowerShare, PowerShare)> {
    let n = emitter_at(t, rail, owner)?;
    let of = |total: u32| PowerShare {
        least: (total / u32::from(n.share)).min(u32::from(u16::MAX)) as u16,
        most: total.div_ceil(u32::from(n.share)).min(u32::from(u16::MAX)) as u16,
        total: total.min(u32::from(u16::MAX)) as u16,
        rays: n.share,
    };
    let (direct, blast) = totals(t, &n);
    Some((of(direct), of(blast)))
}

/// Direct hit and center-of-blast damage of all rays of a compiled emission together.
fn totals(t: &Tables, n: &Node) -> (u32, u32) {
    let blast = n
        .blast
        .and_then(|id| t.blasts.get(usize::from(id)))
        .map_or(0, |b| {
            super::actors::blast_damage(b.damage, n.power_pct, (0, 1))
        });
    let direct = u32::from(n.damage) * u32::from(n.share) + u32::from(n.rest.0);
    (direct, blast.into())
}

/// How many rays share the emission of `owner`, over every stage so far.
pub fn spell_share(t: &Tables, rail: &[ModuleRef], owner: usize) -> u16 {
    emitter_at(t, rail, owner).map_or(1, |n| n.share)
}

/// Turns a field, a cloud or (`base` 2) a tripwire of `owner` lasts, with its share of Duration.
pub fn lasting_turns(t: &Tables, rail: &[ModuleRef], owner: usize, base: u16) -> u16 {
    let bought = emitter_at(t, rail, owner).map_or(1, |n| n.duration / 100);
    (base.max(1) - 1)
        .saturating_add(bought)
        .clamp(1, bounds::MAX_DURATION)
}

/// The principal distance in a cast comparison. A flying Ball has no fixed
/// reach. Its contact radius keeps the same fractional precision as collision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CastExtent {
    Blast(u16),
    Field(u16),
    Sensor(u16),
    Bore(u16),
    Reach(u16),
    BallHundredths(u16),
}

/// Peak direct and central blast damage per ray. These are independent maxima
/// over the active stages. An unreleased follow-up never adds guaranteed damage.
/// The first effect with the strongest shockwave takes precedence over reach.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CastStats {
    pub direct: u16,
    pub blast: u16,
    /// The same peaks of all rays together ([`PowerShare::total`]).
    pub direct_total: u16,
    pub blast_total: u16,
    pub extent: CastExtent,
}

pub fn cast_stats(t: &Tables, rail: &[ModuleRef]) -> Option<CastStats> {
    let nodes = compile(t, rail, crate::spellbook::high_damage_cap(t, rail))?;
    let first = nodes.first()?;
    let mut best = None;
    let (mut direct, mut direct_total, mut blast_total) = (0, 0, 0);
    let mut field = 0;
    let mut sensor = 0;
    for n in &nodes {
        direct = direct.max(n.damage);
        let (hit, burst) = totals(t, n);
        direct_total = direct_total.max(hit);
        blast_total = blast_total.max(burst);
        field = field.max(n.vortex_radius);
        if n.when_near {
            sensor = sensor.max(n.near_radius);
        }
        if let Some(b) = n.blast.and_then(|i| t.blasts.get(usize::from(i))) {
            let damage = n.blast_damage(b);
            let radius = n.blast_reach(b) as u16;
            best = best.max(Some((damage, radius)));
        }
    }
    let extent = if let Some((_, radius)) = best {
        CastExtent::Blast(radius)
    } else if field != 0 {
        CastExtent::Field(field)
    } else if sensor != 0 {
        CastExtent::Sensor(sensor)
    } else if first.ball && first.burrow_distance != 0 {
        CastExtent::Bore(first.burrow_distance)
    } else if first.ball {
        CastExtent::BallHundredths(ball_radius_hundredths(first.size_pct))
    } else {
        CastExtent::Reach(node_stats(t, first)?.range)
    };
    Some(CastStats {
        direct,
        blast: best.map_or(0, |p| p.0),
        direct_total: direct_total.min(u32::from(u16::MAX)) as u16,
        blast_total: blast_total.min(u32::from(u16::MAX)) as u16,
        extent,
    })
}

/// Compiled brush values shared by the hand-drawn preview and the sim.
pub fn brush_spec(t: &Tables, rail: &[ModuleRef]) -> Option<(u16, u16, u16, MatId)> {
    let (r, stats, _, _) = opening_shot(t, rail)?;
    if t.modules[usize::from(r.module)].kind != ModuleKind::Delivery(DeliveryKind::Paint) {
        return None;
    }
    Some((stats.range, stats.cells, stats.width, r.material?))
}

/// Modifiers are applied before constructing the owned emitter. Keep each
/// trigger after its carrier even when a fan precedes the next emission.
fn cast_order(t: &Tables, wand: &[ModuleRef], targets: &[Option<u8>]) -> Vec<usize> {
    let mut order: Vec<_> = (0..wand.len()).filter(|&i| targets[i].is_some()).collect();
    order.sort_by_key(|&i| {
        let rank = match t.modules[usize::from(wand[i].module)].kind {
            ModuleKind::Modifier => 0,
            ModuleKind::Delivery(_) => 1,
            ModuleKind::Trigger(_) => 2,
        };
        (targets[i], rank)
    });
    order
}

#[derive(Clone, Copy)]
enum Flight {
    Straight,
    Lob,
    Weightless,
}

#[derive(Default)]
struct Components {
    reach: u16,
    power: u16,
    force: u16,
    repulsion: bool,
    flight: Option<Flight>,
    size: u16,
    duration: u16,
    dig: bool,
    transmute: Option<MatId>,
    shatter: bool,
    proximity: bool,
    sticky: bool,
    carry: bool,
    warp: bool,
    trail: bool,
    lightning: bool,
    explosive: bool,
    volcano: bool,
    deposit: Option<MatId>,
    element: Option<MatId>,
    imprint: u64,
}

impl Components {
    fn apply(&self, t: &Tables, n: &mut Node) {
        let id = t.modules[usize::from(n.module)].id.as_str();
        n.ball = id == "ball";
        n.sticky = self.sticky && n.ball;
        // Only a workshop emitter has a movement path. A raw archive
        // can contain a new modifier beside an older delivery, but may
        // never put unsupported movement flags in a live snapshot.
        n.carry = n.emitter && self.carry;
        n.warp = n.emitter && self.warp;
        n.near_radius = scale(MINE_REACH, 100 + self.reach).min(MINE_REACH_CAP);
        n.repulsion = self.repulsion;
        n.power_pct = 100 + self.power;
        n.force_pct = 100 + self.force;
        n.pulse_limit = bounds::pulse_count(self.reach / bounds::STEP);
        n.impulse_pct = scale(n.impulse_pct, n.force_pct);
        n.vortex_strength = scale(n.vortex_strength, n.force_pct).min(VORTEX_MAX_STRENGTH);
        if id == "line" && self.force > 0 {
            n.impulse = HIT_IMPULSE;
        }
        if n.ball
            && let Some(flight) = self.flight
        {
            match flight {
                Flight::Straight => {
                    n.gravity_pct = 0;
                    n.wind_pct = 0;
                }
                Flight::Lob => n.gravity_pct = 150,
                Flight::Weightless => {
                    n.gravity_pct = 0;
                    n.weightless = true;
                }
            }
        }
        let element = self.element.and_then(|mat| t.mat(mat));
        let name = element.map(|m| m.name.as_str());
        n.lightning = self.lightning || name == Some("Electricity");
        n.cryo |= name == Some("Ice");
        n.volcano = self.volcano;
        n.deposit = self.deposit;
        n.element = self.element;
        n.imprint = self.imprint;
        n.erode = self.dig;
        n.transmute = self.transmute;
        n.shatter = self.shatter;
        n.duration = (100 + self.duration).min(bounds::MAX_DURATION_PERCENT);
        n.size_pct = 100 + self.size;
        if self.explosive {
            n.blast = workshop_blast(t);
        }
        if self.trail {
            n.trail = self
                .element
                .or(Some(t.flags.burning_as))
                .filter(|m| *m != MatId::AIR);
            n.trail_radius = if n.size_pct >= 160 { 2 } else { 1 };
        }
        n.crater_pct = scale(n.crater_pct, n.size_pct);
        n.vortex_radius = scale(n.vortex_radius, n.size_pct).min(VORTEX_MAX_RADIUS);
        if matches!(id, "ball" | "brush" | "gas" | "line" | "liquid") {
            n.range = scale(n.range, 100 + self.reach).min(REACH_CAP);
        }
        if id == "liquid" {
            // The core must flow. A solid/energy element infuses the carrier
            // instead of silently replacing a liquid with a wall or dust.
            if element.is_some_and(|m| m.phase == Phase::Liquid) {
                n.mat = self.element;
                if self.trail {
                    n.trail = Some(t.flags.burning_as).filter(|m| *m != MatId::AIR);
                }
            } else if matches!(name, Some("Snow" | "Ice")) {
                n.cryo = true;
            } else if self.element.is_some() {
                n.trail = self.element;
                n.trail_radius = n.trail_radius.max(1);
            }
            // The edge lane can be partly filled. Use the unrounded width
            // for volume so two Size purchases never buy the same jet.
            let width = (u32::from(n.width) * u32::from(n.size_pct))
                .clamp(200, u32::from(JET_WIDTH_CAP) * 100);
            n.width = width.div_ceil(100) as u16;
            n.cells = u16::try_from(u32::from(n.range) * width / 100).unwrap_or(u16::MAX);
        }
        if id == "gas" {
            n.width = scale(n.width, n.size_pct).min(PLUME_WIDTH_CAP);
            use super::gas::Vapor;
            // Numeric Element ids select the same resolved form as a
            // reaction. Retain explicit species from pre-emitter archives.
            let vapor = if n.element.is_none()
                && let Some((species, ..)) = n.gas_emit
            {
                Vapor::Reactive(species)
            } else if let Some(form) = t.reactions.field.form(n.element.unwrap_or(MatId::AIR)) {
                n.cryo |= form.cold;
                form.channel.into()
            } else {
                Vapor::Neutral
            };
            n.neutral_gas = vapor == Vapor::Neutral;
            n.burning_gas = vapor == Vapor::Burning;
            let species = match vapor {
                Vapor::Reactive(s) => s,
                Vapor::Neutral | Vapor::Burning => crate::GasSpecies::Miasma,
            };
            if n.neutral_gas {
                n.damage = 0;
            }
            n.gas_emit = Some((species, super::gas::GAS_DENS_MAX, 5));
        }
        if let Some((_, _, r)) = &mut n.gas_emit {
            *r = scale(u16::from(*r), n.size_pct).min(bounds::GAS_RADIUS) as u8;
        }
        if id == "brush" {
            n.mat = self
                .deposit
                .or(if self.trail { None } else { self.element })
                .or(n.mat);
        }
        if n.ball {
            if self.element.is_some() {
                n.cells = element_volume(n.size_pct);
            }
            if self.dig {
                n.burrow_distance = n.range.min(BURROW_DIST_CAP);
                n.burrow_width = scale(n.width, n.size_pct).min(BURROW_WIDTH_CAP);
                n.burrow_power = 130;
            } else {
                n.speed = (i64::from(n.speed) * i64::from(100 + self.reach) / 100)
                    .min(i64::from(bounds::BALL_SPEED)) as Fx;
            }
            if self.proximity {
                n.kind = DeliveryKind::Mine;
                n.range = scale(MINE_REACH, 100 + self.reach).min(MINE_REACH_CAP);
            }
        }
    }
}

/// Compiles a spell into its cast tree, root first (tech §3.4, `artificer-spec.md` §2). `None` if
/// the spell breaks the grammar or names an unknown module (a validated spellbook never does).
/// `ultimate` selects the per-cast direct-damage cap ([`ULTIMATE_DIRECT_CAP`] vs [`DIRECT_CAP`]),
/// applied to every stage of the spell (root and triggered payloads alike).
pub(super) fn compile(t: &Tables, wand: &[ModuleRef], ultimate: bool) -> Option<Vec<Node>> {
    if wand.is_empty() {
        let module = u8::try_from(t.modules.iter().position(|m| m.id == "ball")?).ok()?;
        return compile(
            t,
            &[ModuleRef {
                module,
                material: None,
            }],
            false,
        );
    }
    let mut nodes: Vec<Node> = Vec::with_capacity(wand.len().min(crate::SPELL_MAX_MODULES));
    let mut parts = Components::default();
    let (mut dmg, mut imp, mut grav, mut crater, mut cells) =
        (100u32, 100u32, 100u32, 100u32, 100u32);
    let (mut bounces, mut copies, mut spread) = (0u8, 1u8, 0u16);
    let (mut trail, mut trail_radius, mut cryo, mut dig, mut homing) =
        (None, 0u8, false, false, 0u16);
    let (mut phase_step, mut boomerang, mut shed_echo, mut vortex_radius, mut vortex_strength) =
        (0u16, false, false, 0u16, 0u16);
    let (mut burrow_distance, mut burrow_width, mut burrow_power) = (0u16, 0u16, 0u8);
    let mut gas_emit: Option<(crate::tables::GasSpecies, u16, u8)> = None;
    let mut gas_impulse: Option<(u8, u16)> = None;
    let direct_cap = if ultimate {
        ULTIMATE_DIRECT_CAP
    } else {
        DIRECT_CAP
    };
    if wand.len() > crate::SPELL_MAX_MODULES
        || wand
            .iter()
            .any(|r| usize::from(r.module) >= t.modules.len())
    {
        return None;
    }
    let mut targets = crate::rune_targets(t, wand);
    let modern = crate::uses_emitters(t, wand);
    if modern {
        for (target, on) in targets.iter_mut().zip(crate::rune_activity(t, wand)) {
            if !on {
                *target = None;
            }
        }
    }
    let mut split: Option<(u8, Angle)> = None;
    let last = targets.iter().flatten().copied().max();
    for i in cast_order(t, wand, &targets) {
        let mref = &wand[i];
        let m = t.modules.get(usize::from(mref.module))?;
        if modern && matches!(m.id.as_str(), "split" | "split_ring") {
            let terminal = targets[i] == last
                && last.is_some_and(|p| {
                    (usize::from(p)..i).any(|j| {
                        targets[j] == last
                            && t.modules[usize::from(wand[j].module)].id == "on_bounce"
                    })
                });
            let prior = if terminal {
                split.map_or(1, |s| s.0)
            } else {
                copies
            };
            let rays = (prior + 1).min(MAX_COPIES);
            let angle = if m.id == "split_ring" {
                RING
            } else {
                // V at two rays, then twelve degrees wider with every ray.
                ((44 + 12 * u32::from(rays - 2)).min(MAX_FAN) * 65536 / 360) as Angle
            };
            if terminal {
                split = Some((rays, angle));
            } else {
                copies = rays;
                spread = angle;
            }
            continue;
        }
        if targets[i] == last
            && last.is_some_and(|p| usize::from(p) < i)
            && matches!(m.kind, ModuleKind::Modifier)
            && wand[usize::from(last?)..i]
                .iter()
                .any(|r| t.modules[usize::from(r.module)].id == "on_bounce")
            && let Some(count) = m.mods.iter().find_map(|s| {
                if let StatMod::Copies(n) = s {
                    Some(*n)
                } else {
                    None
                }
            })
        {
            let angle = m
                .mods
                .iter()
                .find_map(|m| {
                    if let StatMod::Spread(a) = m {
                        Some(*a)
                    } else {
                        None
                    }
                })
                .unwrap_or(0);
            split = Some((count.min(OLD_COPIES), angle));
            continue;
        }
        match m.kind {
            ModuleKind::Modifier => {
                match m.id.as_str() {
                    "dig" => parts.dig = true,
                    "transmute" => parts.transmute = mref.material,
                    "shatter" => parts.shatter = true,
                    "proximity" => parts.proximity = true,
                    "sticky" => parts.sticky = true,
                    "carry" => parts.carry = true,
                    "warp" => parts.warp = true,
                    "explosive" => parts.explosive = true,
                    "lightning" => parts.lightning = true,
                    "volcano" => parts.volcano = true,
                    "element" => parts.element = mref.material,
                    "trail" => parts.trail = true,
                    "create_terrain" => {
                        parts.deposit = mref.material;
                        parts.imprint = crate::terrain_stamp(t, wand, i);
                    }
                    "straight" => parts.flight = Some(Flight::Straight),
                    "lob" => parts.flight = Some(Flight::Lob),
                    "weightless" => parts.flight = Some(Flight::Weightless),
                    "repulsion" => parts.repulsion = true,
                    "black_hole" => parts.repulsion = false,
                    "force_up" => parts.force += 20,
                    "power_up" => parts.power += 20,
                    "range_up" => parts.reach += 20,
                    "size_up" => parts.size += 20,
                    "duration_up" => parts.duration += 100,
                    _ => {}
                }
                let fan = modern && m.mods.iter().any(|md| matches!(md, StatMod::Copies(_)));
                for md in &m.mods {
                    // Old data also adjusted damage and material volume.
                    // A workshop fan changes only count and trajectory.
                    if fan && !matches!(md, StatMod::Copies(_) | StatMod::Spread(_)) {
                        continue;
                    }
                    match *md {
                        StatMod::Copies(n) => copies = n.clamp(1, OLD_COPIES),
                        StatMod::Spread(a) => spread = a,
                        StatMod::DamagePct(p) => dmg = dmg.saturating_mul(u32::from(p)) / 100,
                        StatMod::ImpulsePct(p) => imp = imp.saturating_mul(u32::from(p)) / 100,
                        StatMod::GravityPct(p) => grav = grav.saturating_mul(u32::from(p)) / 100,
                        StatMod::CraterPct(p) => crater = crater.saturating_mul(u32::from(p)) / 100,
                        StatMod::Bounces(n) => bounces = bounces.saturating_add(n),
                        StatMod::CellsPct(p) => cells = cells.saturating_mul(u32::from(p)) / 100,
                    }
                }
                for b in &m.behaviours {
                    match *b {
                        Behaviour::Trail => {
                            trail = mref.material;
                            trail_radius = trail_radius.max(if m.ultimate_only { 2 } else { 1 });
                        }
                        Behaviour::Cryo => cryo = true,
                        Behaviour::Dig => dig = true,
                        Behaviour::Homing { radius } => homing = radius,
                        Behaviour::PhaseStep { distance } => {
                            phase_step = phase_step.saturating_add(distance).min(PHASE_STEP_MAX);
                        }
                        Behaviour::Boomerang => boomerang = true,
                        Behaviour::ShedEcho => shed_echo = true,
                        Behaviour::Vortex { radius, strength } => {
                            vortex_radius = vortex_radius.max(radius).min(VORTEX_MAX_RADIUS);
                            vortex_strength =
                                vortex_strength.max(strength).min(VORTEX_MAX_STRENGTH);
                        }
                        Behaviour::Burrow {
                            distance,
                            width,
                            power,
                        } => {
                            burrow_distance = burrow_distance
                                .saturating_add(distance)
                                .min(BURROW_DIST_CAP);
                            burrow_width = burrow_width.max(width).min(BURROW_WIDTH_CAP);
                            burrow_power = burrow_power.max(power);
                        }
                        Behaviour::EmitGas {
                            species,
                            amount,
                            radius,
                        } => {
                            gas_emit = Some((
                                species,
                                amount.min(super::gas::GAS_DENS_MAX),
                                radius.clamp(1, 8),
                            ));
                        }
                        Behaviour::GasImpulse { radius, strength } => {
                            gas_impulse = Some((radius.clamp(1, 10), strength.min(1024)));
                        }
                    }
                }
            }
            ModuleKind::Delivery(kind) => {
                // Apply innate behaviours carried by the delivery itself (e.g. `singularity_collapse`
                // innate `Vortex`, terrain-flux-spec §4.5).
                for b in &m.behaviours {
                    match *b {
                        Behaviour::Trail => {
                            trail = mref.material;
                            trail_radius = trail_radius.max(if m.ultimate_only { 2 } else { 1 });
                        }
                        Behaviour::Cryo => cryo = true,
                        Behaviour::Dig => dig = true,
                        Behaviour::Homing { radius } => homing = homing.max(radius),
                        Behaviour::PhaseStep { distance } => {
                            phase_step = phase_step.saturating_add(distance).min(PHASE_STEP_MAX);
                        }
                        Behaviour::Boomerang => boomerang = true,
                        Behaviour::ShedEcho => shed_echo = true,
                        Behaviour::Vortex { radius, strength } => {
                            vortex_radius = vortex_radius.max(radius).min(VORTEX_MAX_RADIUS);
                            vortex_strength =
                                vortex_strength.max(strength).min(VORTEX_MAX_STRENGTH);
                        }
                        Behaviour::Burrow {
                            distance,
                            width,
                            power,
                        } => {
                            burrow_distance = burrow_distance
                                .saturating_add(distance)
                                .min(BURROW_DIST_CAP);
                            burrow_width = burrow_width.max(width).min(BURROW_WIDTH_CAP);
                            burrow_power = burrow_power.max(power);
                        }
                        Behaviour::EmitGas {
                            species,
                            amount,
                            radius,
                        } => {
                            gas_emit = Some((
                                species,
                                amount.min(super::gas::GAS_DENS_MAX),
                                radius.clamp(1, 8),
                            ));
                        }
                        Behaviour::GasImpulse { radius, strength } => {
                            gas_impulse = Some((radius.clamp(1, 10), strength.min(1024)));
                        }
                    }
                }
                let s = m.stats;
                let pct =
                    |v: u32, p: u32| u16::try_from(v.saturating_mul(p) / 100).unwrap_or(u16::MAX);
                let speed = match (s.speed, kind) {
                    (v, _) if v > 0 => v,
                    (_, DeliveryKind::Paint) => PEN_SPEED,
                    (
                        _,
                        DeliveryKind::Bolt
                        | DeliveryKind::Fault
                        | DeliveryKind::Construct(ConstructShape::Pillar),
                    ) => BOLT_SPEED,
                    _ => LOB_SPEED,
                };
                // The workshop has one safety ceiling independent of price,
                // unrelated ingredients, slot, cooldown and fan size.
                let emitter = crate::workshop_rune(m);
                let cap = if emitter {
                    u16::MAX
                } else {
                    direct_cap / u16::from(copies)
                };
                nodes.push(Node {
                    module: mref.module,
                    kind,
                    mat: mref.material,
                    speed: speed.min(MAX_SPEED),
                    gravity_pct: pct(u32::from(s.gravity_pct), grav),
                    wind_pct: s.wind_pct,
                    damage: pct(
                        u32::from(s.damage),
                        dmg.saturating_mul(100 + u32::from(parts.power)) / 100,
                    )
                    .min(cap),
                    blast: s.blast,
                    impulse_pct: pct(100, imp),
                    crater_pct: pct(100, crater),
                    bounces: bounces.saturating_add(s.bounces),
                    copies,
                    spread,
                    cells: pct(u32::from(s.cells), cells),
                    range: s.range,
                    width: s.width,
                    power: s.power,
                    impulse: s.impulse,
                    edge_spawn: s.edge_spawn,
                    trail,
                    trail_radius,
                    cryo,
                    dig,
                    homing,
                    phase_step,
                    boomerang,
                    shed_echo,
                    vortex_radius,
                    vortex_strength,
                    burrow_distance,
                    burrow_width,
                    burrow_power,
                    gas_emit,
                    neutral_gas: false,
                    burning_gas: false,
                    gas_impulse,
                    trigger: None,
                    split: 0,
                    ball: false,
                    emitter,
                    split_spread: 0,
                    repulsion: false,
                    weightless: false,
                    pulse: false,
                    sticky: false,
                    carry: false,
                    warp: false,
                    when_near: false,
                    on_expire: false,
                    near_radius: 0,
                    pulse_limit: 3,
                    power_pct: 100,
                    force_pct: 100,
                    erode: false,
                    transmute: None,
                    shatter: false,
                    deposit: None,
                    element: None,
                    imprint: 0,
                    duration: 100,
                    size_pct: 100,
                    lightning: false,
                    volcano: false,
                    share: 1,
                    ray: 0,
                    rest: (0, 0),
                });
                parts.apply(t, nodes.last_mut()?);
                parts = Components::default();
                (dmg, imp, grav, crater, cells) = (100, 100, 100, 100, 100);
                (bounces, copies, spread) = (0, 1, 0);
                (trail, trail_radius, cryo, dig, homing) = (None, 0, false, false, 0);
                (
                    phase_step,
                    boomerang,
                    shed_echo,
                    vortex_radius,
                    vortex_strength,
                ) = (0, false, false, 0, 0);
                (burrow_distance, burrow_width, burrow_power) = (0, 0, 0);
                gas_emit = None;
                gas_impulse = None;
            }
            ModuleKind::Trigger(k) => {
                if let Some((count, angle)) = split.take() {
                    let n = nodes.last_mut()?;
                    n.split_spread = angle;
                    n.split = count
                } else {
                    let n = nodes.last_mut()?;
                    n.pulse = m.id == "pulse";
                    // Only a workshop carrier can own a persistent trigger.
                    // Archived mixed-module fixtures still use the base
                    // OnImpact link and must never serialize a phantom field.
                    n.when_near = n.emitter && m.id == "when_near";
                    n.on_expire = n.emitter && m.id == "on_expire";
                    if n.when_near && n.ball && n.vortex_radius == 0 && !n.volcano {
                        n.kind = DeliveryKind::Mine;
                        n.range = n.near_radius;
                    }
                    n.trigger = Some(match k {
                        TriggerKind::Timer { ticks } if n.emitter => TriggerKind::Timer {
                            ticks: ticks.saturating_add(fuse_extension(n.duration)),
                        },
                        _ => k,
                    });
                }
            }
        }
    }
    for n in &mut nodes {
        if !n.when_near {
            n.near_radius = 0;
        }
    }
    // Every ray of a Split has its part of the spell, and so has all that it releases later.
    let mut carried = 1u16;
    for n in nodes.iter_mut().filter(|n| n.emitter) {
        *n = n.shared(carried.saturating_mul(u16::from(n.copies)));
        if n.trigger.is_some() {
            carried = n.share;
        }
    }
    (!nodes.is_empty()).then_some(nodes)
}

/// `v` divided by the square root of `by`, rounded down. A lobbed shot flies as far as the square
/// of its speed, so this is the speed, and the flight time, for a `by`th of the reach.
fn root_part(v: i32, by: u16) -> i32 {
    let part = isqrt((i64::from(v).pow(2) / i64::from(by.max(1))) as u64) as i32; // <= |v|
    if v < 0 { -part } else { part }
}

/// Five seconds per Duration purchase, measured in simulation ticks.
pub(super) fn fuse_extension(duration: u16) -> u16 {
    crate::LIVE_FIELD_TICKS_PER_TURN * (duration.clamp(100, bounds::MAX_DURATION_PERCENT) / 100 - 1)
}

/// A fork stops at the next fork or the end of its trigger stage. One
/// delivery fills any remaining rays by itself. A wider fan cycles its shots.
fn fans(mut group: &[Node]) -> impl Iterator<Item = &[Node]> {
    std::iter::from_fn(move || {
        let first = group.first()?;
        if first.emitter {
            let (one, tail) = group.split_at(1);
            group = tail;
            return Some(one);
        }
        let width = 1 + group[1..]
            .iter()
            .take(usize::from(first.copies.saturating_sub(1)))
            .take_while(|n| n.copies == 1)
            .count();
        let (fan, tail) = group.split_at(width);
        group = tail;
        Some(fan)
    })
}

/// Which streams pour this tick when there are more than [`STREAMS_PER_TICK`]: those with the most
/// left to pour, and among equals the first cast. So all streams of a crowd stay within one step of
/// each other, whoever cast them, and the order comes from the state alone.
struct StreamTurns {
    /// Streams with more left than this pour.
    above: u8,
    /// How many with exactly this much left do.
    level: u32,
}

impl StreamTurns {
    fn waits(b: &Body) -> Option<u8> {
        match b.mode {
            Mode::Brush { left } if b.journey == 0 => Some(left),
            _ => None,
        }
    }

    fn of(bodies: &[Body]) -> StreamTurns {
        let mut count = [0u32; BRUSH_TICKS as usize + 1];
        for left in bodies.iter().filter_map(Self::waits) {
            count[usize::from(left.min(BRUSH_TICKS))] += 1;
        }
        let mut room = STREAMS_PER_TICK;
        for above in (0..=BRUSH_TICKS).rev() {
            let n = count[usize::from(above)];
            if n > room {
                return StreamTurns { above, level: room };
            }
            room -= n;
        }
        StreamTurns { above: 0, level: 0 }
    }

    /// Whether `b` moves this tick. Anything but a waiting stream does.
    fn take(&mut self, b: &Body) -> bool {
        let Some(left) = Self::waits(b).filter(|left| *left <= self.above) else {
            return true;
        };
        if left < self.above || self.level == 0 {
            return self.above == 0;
        }
        self.level -= 1;
        true
    }
}

/// Number of shots each delivery rune contributes *per activation* of its
/// group. A later group may never activate or may fire repeatedly. Does not
/// count echoes or terrain reactions. Non-deliveries have zero entries.
pub fn spell_shot_counts(t: &Tables, rail: &[ModuleRef]) -> [u8; crate::SPELL_MAX_MODULES] {
    let mut counts = [0; crate::SPELL_MAX_MODULES];
    let Some(nodes) = compile(t, rail, false) else {
        return counts;
    };
    let mut positions = rail.iter().enumerate().filter_map(|(i, r)| {
        let m = t.modules.get(usize::from(r.module))?;
        matches!(m.kind, ModuleKind::Delivery(_)).then_some(i)
    });
    for group in nodes.split_inclusive(|n| n.trigger.is_some()) {
        for fan in fans(group) {
            let rays = usize::from(fan[0].copies);
            // Round-robin order, so the first rays receive the remainder.
            for (rank, i) in positions.by_ref().take(fan.len()).enumerate() {
                counts[i] = (rays / fan.len() + usize::from(rank < rays % fan.len())) as u8;
            }
        }
    }
    counts
}

/// Expand only one stage. Without a fork the first shot follows the aim and later
/// shots alternate above and below it. A fork deals its rays across the following
/// deliveries in order, wrapping within its group. Another fork starts a new fan.
/// Single-delivery fans keep the original copy logic (including paint and echoes).
fn volley(nodes: &[Node], stage: u8, ultimate: bool) -> Vec<(Node, i32)> {
    let mut shots = Vec::with_capacity(nodes.len());
    let Some(group) = nodes
        .split_inclusive(|n| n.trigger.is_some())
        .nth(usize::from(stage))
    else {
        return shots;
    };
    for (lane, fan) in fans(group).enumerate() {
        let first = &fan[0];
        let lane = lane as i32;
        // Roughly three degrees between ordinary shots, in Q16 turns.
        let center = if lane % 2 == 0 {
            -(lane / 2)
        } else {
            (lane + 1) / 2
        } * 546;
        if fan.len() == 1 {
            shots.push((*first, center));
        } else {
            for ray in 0..first.copies {
                let mut shot = fan[usize::from(ray) % fan.len()];
                // Other deliveries were compiled on their own. Apply the same
                // per-ray direct cap as a single-delivery fan to every participant.
                let cap = if ultimate {
                    ULTIMATE_DIRECT_CAP
                } else {
                    DIRECT_CAP
                };
                shot.damage = shot.damage.min(cap / u16::from(first.copies));
                shot.copies = 1;
                shots.push((shot, center + copy_angle_offset(first, ray)));
            }
        }
    }
    shots
}

/// The largest blast radius a spell can detonate with (after `CraterPct` modifiers and the sim's
/// crater cap, across all compiled cast stages), or `None` when no stage has a blast.
///
/// Shares [`compile`] and [`scaled_blast_radius`] with the runtime so observations, guards and
/// bots report the exact radius that `SimEvent::Explosion` emits.
pub fn spell_blast_radius(t: &Tables, wand: &[ModuleRef]) -> Option<u16> {
    compile(t, wand, false)?
        .into_iter()
        .filter_map(|n| {
            let b = t.blasts.get(usize::from(n.blast?))?;
            Some(scaled_blast_radius(b, n.crater_pct))
        })
        .max()
}

// ------------------------------------------------------------------------ bodies

/// What a body is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Mode {
    /// In flight (or resting while a Timed Fuse burns).
    Fly,
    /// A Rune Mine stuck to terrain.
    Stuck,
    /// A Sticky Ball. Player offsets are from the host's centre to the
    /// charge. For a wall, the offsets point from the charge to its support.
    Attached { host: Option<u8>, dx: i8, dy: i8 },
    /// A material or gas brush stream; `left` ticks to go.
    Brush { left: u8 },
    /// A waiting point for a Timed Fuse after an instant delivery or a brush stream.
    Marker,
    /// A rising `Construct(Pillar)` column (`terrain-flux-spec.md` §4.1), growing 6 px/tick.
    Pillar {
        x0: i16,
        width: u8,
        cur_y: i16,
        target_y: i16,
        blocked: u64,
        rooted: bool,
        damaged: u16,
    },
    /// A tick-paced painting pen (`DeliveryKind::Paint`, `terrain-flux-spec.md` §5.3):
    /// walks `State::strokes` matching `Body::id` at `node.speed` px/tick, stamping `Fill` discs.
    Pen { cursor: u16, radius: u8 },
}

/// Whether a delivery kind supports `Behaviour::Burrow` (`terrain-flux-spec.md` §4.3).
const fn can_burrow(kind: DeliveryKind) -> bool {
    matches!(
        kind,
        DeliveryKind::Bolt
            | DeliveryKind::Lob
            | DeliveryKind::Flask
            | DeliveryKind::Mine
            | DeliveryKind::Transmute
            | DeliveryKind::Construct(
                ConstructShape::Pillar | ConstructShape::Boulder | ConstructShape::Dome
            )
            | DeliveryKind::Fault
    )
}

/// A spell body (state).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Body {
    pub id: u32,
    pub owner: u8,
    /// Whose spellbook (seat index, or `NO_SEAT` for the default book), which slot `0..=6`, which cast.
    pub book: u8,
    pub slot: u8,
    pub journey: u32,
    pub stage: u8,
    pub node: Node,
    pub x: Fx,
    pub y: Fx,
    pub vx: Fx,
    pub vy: Fx,
    pub age: u16,
    /// Bounces left.
    pub bounces: u8,
    /// Has bounced at least once (a Ricochet Sawblade may then hit its caster).
    pub bounced: bool,
    /// Number of times `TriggerKind::OnBounce` has fired on this body (capped at `ON_BOUNCE_MAX`).
    pub bounce_triggers: u8,
    /// Echoes remaining to drop straight down (`Behaviour::ShedEcho`, middle copy only).
    pub shed_left: u8,
    /// Has left the owner's hitbox; until then it cannot hit its owner.
    pub armed: bool,
    pub mode: Mode,
    /// The turn it was cast in (Rune Mines arm once it is over).
    pub turn: u32,
    /// Spark bolt ignitions left.
    pub sparks: u8,
    /// Trail cells left.
    pub trail_left: u16,
    /// Cells of liquid its element may still act on.
    pub cross_left: u16,
    /// Direct damage dealt (resting fuse bodies, brushes hit once).
    pub hit: bool,
    /// `Behaviour::Burrow` state (§4.3): currently tunnelling, distance left (px), and whether
    /// this body already entered terrain once.
    pub burrowing: bool,
    pub burrow_left: u16,
    pub burrow_used: bool,
    /// Remaining spin-up ticks on a digging Ball. The fuse keeps running.
    pub drill_pause: u8,
    /// Distance traveled in sixteenths of a pixel, clamped at the last Pulse.
    pub pulse_distance: u32,
    /// Brush: fixed launch origin and direction (Q14),
    /// line length so far in px and cells placed.
    pub ox: i16,
    pub oy: i16,
    pub dx: i16,
    pub dy: i16,
    pub head: u16,
    pub placed: u16,
}

impl Body {
    /// Whether a rising shot tops out this tick, given its climb `vy0`
    /// before gravity. An earlier peak counts once the shot is clear.
    fn peaked(&self, vy0: Fx) -> bool {
        let rose = self.dy < 0 || self.bounced;
        match self.age.cmp(&self.node.clock(APEX_MIN_TICKS)) {
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Equal => rose && self.vy >= 0,
            std::cmp::Ordering::Greater => vy0 < 0 && self.vy >= 0,
        }
    }

    /// Free bodies can be moved by wind, gusts and explosions.
    pub(super) fn live(&self) -> bool {
        !matches!(
            self.mode,
            Mode::Stuck | Mode::Attached { .. } | Mode::Marker
        )
    }

    /// A resting fuse may outlast this turn. Do not wait for the projectile's
    /// sub-pixel gravity probes to line up with those of every other charge.
    pub(super) fn holds_turn(&self) -> bool {
        self.live()
            && !(self.mode == Mode::Fly
                && matches!(self.node.trigger, Some(TriggerKind::Timer { .. }))
                && self.vx.abs() < 256
                && self.vy.abs() < 256)
    }

    /// At rest with a fuse, or lying in wait: its age counts the world's time, not a player's thought. A Sticky Ball
    /// that only clings for a moment ([`Sim::step_attached`]) is no fuse.
    fn age_waits(&self) -> bool {
        !self.holds_turn()
            && (self.node.kind == DeliveryKind::Mine
                || matches!(self.node.trigger, Some(TriggerKind::Timer { .. })))
    }

    fn px(&self) -> (i32, i32) {
        (self.x >> 8, self.y >> 8)
    }
}

/// What one tick of flight did ([`Sim::advance`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Flying,
    /// Reflected off terrain at `free` with incoming velocity `in_v` (still flying).
    Bounce {
        free: (i32, i32),
        in_v: (Fx, Fx),
        /// Number of outgoing branches, including the continuing lead.
        branches: u8,
    },
    /// Left the grid (sides, bottom, or low-gravity sky exit).
    Gone,
    /// Hit terrain at `at` (the blocking cell) or a artificer (index), last free pixel `free`.
    Impact {
        at: (i32, i32),
        free: (i32, i32),
        artificer: Option<usize>,
    },
    /// A body waiting on a Timed Fuse came to rest instead of detonating.
    Settled {
        artificer: Option<usize>,
    },
    /// A Rune Mine stuck to terrain.
    Stuck,
    /// Airburst: apex or flight cap.
    Apex,
    /// Timed Fuse ran out.
    Fuse,
    /// Lifetime cap.
    Expired,
}

impl Step {
    pub(super) fn blocks_warp(self) -> bool {
        matches!(
            self,
            Self::Gone
                | Self::Impact {
                    artificer: Some(_),
                    ..
                }
                | Self::Settled { artificer: Some(_) }
        )
    }
}

/// Grid writes a tick of flight asks for; applied by the pipeline, ignored by the preview.
#[derive(Default)]
pub(super) struct Writes {
    pub dig: Vec<(i32, i32)>,
    pub ignite: Vec<(i32, i32)>,
    pub trail: Vec<(i32, i32)>,
    /// Liquid that a Ball's element touches on its way.
    pub cross: Vec<(i32, i32)>,
    pub burrow_half: Vec<(i32, i32)>,
    pub burrow_end: Option<(i32, i32)>,
    /// Not a write: the caster as a guide's starting pose has it, for the flight's hit tests
    /// (see [`Sim::posed`]). The tick pipeline never sets it.
    posed: Option<Artificer>,
}

impl Writes {
    /// Scratch for a preview of a cast by `posed`.
    fn guide(posed: Option<&Artificer>) -> Writes {
        Writes {
            posed: posed.copied(),
            ..Writes::default()
        }
    }

    /// `w`, or the posed caster in its place.
    fn body<'a>(&'a self, w: &'a Artificer) -> &'a Artificer {
        self.posed.as_ref().filter(|p| p.id == w.id).unwrap_or(w)
    }

    fn clear(&mut self) {
        self.dig.clear();
        self.ignite.clear();
        self.trail.clear();
        self.cross.clear();
        self.burrow_half.clear();
        self.burrow_end = None;
    }
}

/// `(x, y)` rotated by `off` binary-angle units (y down, positive counter-clockwise on
/// screen), Q14 vectors. Rotates by `|off|` and flips the sine, so a fan is exactly symmetric.
fn rotate((x, y): (i32, i32), off: i32) -> (i32, i32) {
    let a = u16::try_from(off.unsigned_abs()).unwrap_or(u16::MAX);
    let (c, s) = (cos(a), sin(a) * off.signum());
    let (x, y, c, s, q) = (
        i64::from(x),
        i64::from(y),
        i64::from(c),
        i64::from(s),
        i64::from(Q14),
    );
    (((x * c + y * s) / q) as i32, ((-x * s + y * c) / q) as i32)
}

/// Apply the visible Ball radius to contacts with players, including
/// launch arming. Terrain collision remains on the bore's centre line.
fn contacts_actor(node: &Node, w: &Artificer, x: i32, y: i32) -> bool {
    if !node.ball {
        return w.contains(x, y);
    }
    // Keep fractional coverage until the final comparison. Rounding first
    // made every third Size level do nothing to an unmodified Ball.
    let radius = ball_radius_hundredths(node.size_pct);
    let (left, top) = w.px();
    let dx = x - x.clamp(left, left + i32::from(ARTIFICER_W) - 1);
    let dy = y - y.clamp(top, top + i32::from(ARTIFICER_H) - 1);
    dx * dx + dy * dy <= i32::from(radius).pow(2) / 10_000
}

/// Fan the reflected velocity using the selected launch pattern. The children share what is left of
/// the Ball: its stats, its reach and its flight time, including in previews.
fn split_branch(mut b: Body, k: u8, branches: u8) -> Body {
    let spread = if b.node.split_spread == 0 {
        44 * 65536 / 360
    } else {
        i32::from(b.node.split_spread)
    };
    let off = ray_angle(spread, k, branches);
    let (vx, vy) = rotate((b.vx, b.vy), off);
    b.vx = b.node.velocity(vx);
    b.vy = b.node.velocity(vy);
    if b.node.emitter {
        let by = u16::from(branches.max(1));
        let ray = u32::from(b.node.ray) * u32::from(by) + u32::from(k);
        let ray = u16::try_from(ray).unwrap_or(NO_PART);
        b.node = b.node.shared(by).with_rest(ray, (u16::from(k), by));
        b.vx = root_part(b.vx, by);
        b.vy = root_part(b.vy, by);
        b.age = (root_part(i32::from(b.age), by) as u16).max(1); // <= age, which has begun
        b.trail_left /= by;
        b.cross_left /= by;
        b.burrow_left /= by;
    }
    b
}

/// Unit direction (Q14) of `aim`.
fn aim_dir(aim: Angle) -> (i32, i32) {
    (cos(aim), -sin(aim))
}

/// `(x, y)` scaled to length `Q14`; straight down for a zero vector.
fn normalise((x, y): (i32, i32)) -> (i32, i32) {
    let len = isqrt((i64::from(x).pow(2) + i64::from(y).pow(2)) as u64);
    match i32::try_from(len) {
        Ok(l) if l > 0 => {
            let axis = |v| (i64::from(v) * i64::from(Q14) / i64::from(l)) as i32;
            (axis(x), axis(y))
        }
        _ => (0, Q14),
    }
}

/// The longest direction a shot can have, a little over √2 · [`Q14`] = 23,170.5. [`normalise`] divides by a
/// length rounded down, so a slow movement gives up to √2 times too much: (1, 1), 1.41 long, becomes
/// (`Q14`, `Q14`). A turn ([`rotate`]) adds at most 42 millionths, because sine and cosine are rounded, and
/// there are at most three in each of a spell's `MAX_TRIGGERS + 1` = 15 stages: 23,213.9.
const LONGEST_DIR: i64 = 23_214;

/// Whether a shot in flight can have this direction. What follows from it, such as a burrowing shot's speed,
/// is then at most 1.42 times that of a true unit vector.
pub(super) fn possible_dir((x, y): (i16, i16)) -> bool {
    i64::from(x).pow(2) + i64::from(y).pow(2) <= LONGEST_DIR.pow(2)
}

/// Fan angle offset for copy `k` of `n` across `spread`.
fn copy_angle_offset(node: &Node, k: u8) -> i32 {
    ray_angle(i32::from(node.spread), k, node.copies)
}

fn ray_angle(spread: i32, k: u8, n: u8) -> i32 {
    if n <= 1 {
        return 0;
    }
    if spread == i32::from(RING) {
        return 65536 * i32::from(k) / i32::from(n);
    }
    spread * i32::from(k) / i32::from(n - 1) - spread / 2
}

/// Direction of copy `k` of `n` across `spread`.
fn copy_dir(dir: (i32, i32), node: &Node, k: u8) -> (i32, i32) {
    let off = copy_angle_offset(node, k);
    if off == 0 { dir } else { rotate(dir, off) }
}

/// Follow the centre of a Fan, or the Ring ray aligned with aim.
fn lead_copy(node: &Node) -> u8 {
    if node.spread == RING {
        0
    } else {
        node.copies.max(1) / 2
    }
}

/// Launch velocity for `dir` at `power` percent.
fn launch_velocity(node: &Node, dir: (i32, i32), power: u8) -> (Fx, Fx) {
    let speed = node.speed * i32::from(power.clamp(1, 100)) / 100;
    let axis = |v| (i64::from(speed) * i64::from(v) / i64::from(Q14)) as i32;
    (axis(dir.0), axis(dir.1))
}

impl Node {
    /// One ray's part of this emission when `by` rays share it. Everything rounds down, which gives
    /// the same after five halvings as after one thirty-second. What a spell cannot do without
    /// keeps one unit: a reach, a width, a percentage, a turn. What is left over of the damage and
    /// the material waits in `rest`, so that all rays together have exactly what one would.
    /// Counts stay whole: rebounds, rays.
    fn shared(mut self, by: u16) -> Node {
        if by <= 1 {
            return self;
        }
        let some = |v: u16| if v == 0 { 0 } else { (v / by).max(1) };
        if let Some(TriggerKind::Timer { ticks }) = &mut self.trigger {
            // The delay itself is flight time. What Duration bought is shared like the rest.
            let bought = fuse_extension(self.duration).min(*ticks);
            let base = root_part(i32::from(*ticks - bought), by) as u16; // <= ticks
            *ticks = (base + bought / by).max(1);
        }
        self.share = self.share.saturating_mul(by);
        self.rest = (self.damage % by, self.cells % by);
        self.damage /= by;
        if self.ball {
            self.speed = root_part(self.speed, by).max(1);
        }
        self.range = some(self.range);
        if self.kind == DeliveryKind::Paint {
            // Ink is the length of the line, thus a reach.
            self.cells = some(self.cells);
            self.rest.1 = 0;
        } else {
            self.cells /= by;
        }
        if self.kind == DeliveryKind::Brush {
            self.width = some(self.width);
        }
        self.crater_pct = some(self.crater_pct);
        self.impulse_pct = some(self.impulse_pct);
        self.size_pct = some(self.size_pct);
        self.force_pct = some(self.force_pct);
        self.duration = some(self.duration);
        self.vortex_radius = some(self.vortex_radius);
        self.vortex_strength = some(self.vortex_strength);
        self.near_radius = some(self.near_radius);
        self.burrow_distance = some(self.burrow_distance);
        self.burrow_width = some(self.burrow_width);
        if let Some((_, _, radius)) = &mut self.gas_emit {
            *radius = some(u16::from(*radius)) as u8; // <= radius
        }
        self
    }

    /// Ray `k` of this emission, released by a carrier that was ray `parent` itself. Every release
    /// of a trigger deals the whole of its carrier's part again.
    fn dealt(&self, parent: u16, k: u8) -> Node {
        let ray = u32::from(parent) * u32::from(self.copies.max(1)) + u32::from(k);
        let ray = u16::try_from(ray).unwrap_or(NO_PART);
        self.with_rest(ray, (ray, self.share))
    }

    /// This ray as number `ray`, with part `i` of `n` of what was left over.
    fn with_rest(mut self, ray: u16, (i, n): (u16, u16)) -> Node {
        if !self.emitter {
            return self;
        }
        self.ray = ray;
        if i >= n || ray == NO_PART {
            (self.damage, self.cells) = (
                0,
                if self.kind == DeliveryKind::Paint {
                    self.cells
                } else {
                    0
                },
            );
        } else {
            self.damage += part_of(u32::from(self.rest.0), i, n) as u16; // <= the whole
            self.cells += part_of(u32::from(self.rest.1), i, n) as u16; // <= the whole
        }
        self.rest = (0, 0);
        self
    }

    /// A ray's part of a fixed amount.
    fn part(&self, whole: u16) -> u16 {
        whole / self.share.max(1)
    }

    /// Flight ends sooner for a slower shot, so that a straight one shares its reach too.
    fn clock(&self, ticks: u16) -> u16 {
        (root_part(i32::from(ticks), self.share) as u16).max(1) // <= ticks
    }

    /// Whether the trail drips on this tick of flight: as far apart as ever along a path that is
    /// shorter, so all rays together lay what one would.
    fn drips(&self, age: u16) -> bool {
        let gap = i64::from(TRAIL_CADENCE).pow(2) * i64::from(self.share.max(1));
        let drops = |age: u16| isqrt((i64::from(age).pow(2) / gap) as u64);
        age > 0 && drops(age) != drops(age - 1)
    }

    /// Damage at the centre of a ray's own blast.
    pub(super) fn blast_damage(&self, b: &crate::tables::BlastProps) -> u16 {
        super::actors::blast_damage(b.damage, self.power_pct, (self.ray, self.share))
    }

    pub(super) fn blast_reach(&self, b: &crate::tables::BlastProps) -> i32 {
        super::actors::blast_reach(b, self.crater_pct, self.share)
    }

    /// Artificers use a much shorter walk and collision sweep than a
    /// projectile. Never decelerate a ranged Ball just for entering gas.
    pub(super) fn motion_limit(&self) -> Fx {
        if self.ball {
            bounds::BALL_SPEED
        } else {
            MAX_SPEED
        }
    }

    pub(super) fn valid_velocity(&self, v: Fx) -> bool {
        (-self.motion_limit()..=self.motion_limit()).contains(&v)
    }

    pub(super) fn velocity(&self, v: impl Into<i64>) -> Fx {
        let limit = i64::from(self.motion_limit());
        v.into().clamp(-limit, limit) as Fx
    }
}

/// Densify only fast gaps. Reuse the common case's buffer without a
/// copy. The same integer interpolation as the sweep never jumps a wall.
fn fill_guide(origin: &Origin, path: &mut Vec<Px>) {
    let start = Px {
        x: origin.x,
        y: origin.y,
    };
    let mut last = start;
    let mut first = None;
    for (i, &p) in path.iter().enumerate() {
        if last.x.abs_diff(p.x).max(last.y.abs_diff(p.y)) > 12 {
            first = Some(i);
            break;
        }
        last = p;
    }
    let Some(i) = first else {
        return;
    };
    let tail = path.split_off(i);
    for p in tail {
        let delta = (p.x - last.x, p.y - last.y);
        let steps = delta.0.abs().max(delta.1.abs());
        if steps > 12 {
            for k in (5..steps).step_by(5) {
                path.push(Px {
                    x: last.x + delta.0 * k / steps,
                    y: last.y + delta.1 * k / steps,
                });
            }
        }
        path.push(p);
        last = p;
    }
}

/// Where a cast is fired from.
#[derive(Clone, Copy, Debug)]
pub(super) struct Origin {
    /// The ray that released this one, or 0 for a cast ([`Node::ray`]).
    pub ray: u16,
    pub owner: u8,
    pub book: u8,
    pub slot: u8,
    pub journey: u32,
    /// Pixel position.
    pub x: i32,
    pub y: i32,
    /// The caster's velocity. Only the opening release takes any of it.
    pub motion: (Fx, Fx),
}

/// What a Ball gains from its caster along its own direction `dir` (Q14): their speed that way,
/// so nobody runs into the back of their own shot. Never less than nothing.
fn momentum((vx, vy): (Fx, Fx), dir: (i32, i32)) -> (Fx, Fx) {
    let along = (i64::from(vx) * i64::from(dir.0) + i64::from(vy) * i64::from(dir.1)).max(0);
    let axis = |v: i32| (along / i64::from(Q14) * i64::from(v) / i64::from(Q14)) as i32;
    (axis(dir.0), axis(dir.1))
}

impl Sim {
    /// Visual layers on moving emitters and planted mines, in ascending body order.
    pub fn body_adornments(&self) -> impl Iterator<Item = crate::view::BodyAdornments> + '_ {
        use crate::view::EmitterHead;
        self.state.bodies.iter().filter_map(|b| {
            let n = &b.node;
            let module = self.tables.modules.get(usize::from(n.module))?;
            let emitter = match (module.id.as_str(), b.mode) {
                ("ball", Mode::Fly | Mode::Stuck | Mode::Attached { .. }) => EmitterHead::Ball,
                ("gas", Mode::Brush { .. }) => EmitterHead::Gas,
                ("liquid", Mode::Brush { .. }) => EmitterHead::Liquid,
                ("brush", Mode::Pen { .. }) => EmitterHead::Brush,
                _ => return None,
            };
            let (x, y) = b.px();
            Some(crate::view::BodyAdornments {
                id: b.id,
                neutral_gas: n.neutral_gas,
                burning_gas: n.burning_gas,
                origin: Px {
                    x: i32::from(b.ox),
                    y: i32::from(b.oy),
                },
                power_pct: n.power_pct,
                force_pct: n.force_pct,
                pulse: n.pulse,
                weightless: n.weightless,
                repulsion: n.repulsion,
                emitter,
                range: n.range,
                range_pct: (u32::from(n.range) * 100
                    / if n.kind == DeliveryKind::Mine {
                        22
                    } else {
                        u32::from(module.stats.range.max(1))
                    })
                .min(65535) as u16,
                duration_pct: n.duration,
                gravity_pct: (n.ball && n.gravity_pct != module.stats.gravity_pct)
                    .then_some(n.gravity_pct),
                impulse_pct: n.impulse_pct,
                phase_step: n.phase_step > 0,
                width: match b.mode {
                    Mode::Pen { radius, .. } => u16::from(radius) * 2,
                    _ => n.width,
                },
                returning: n.boomerang,
                echo: b.shed_left > 0,
                mine: n.kind == DeliveryKind::Mine,
                planted: b.mode == Mode::Stuck
                    || n.kind == DeliveryKind::Mine && matches!(b.mode, Mode::Attached { .. }),
                sticky: n.sticky,
                carry_from: n
                    .carry
                    .then(|| self.journey_owner(b))
                    .flatten()
                    .filter(|&i| emitter != EmitterHead::Gas || self.touches_lift(b, i))
                    .map(|i| self.state.artificers[i].centre()),
                warp: n.warp && self.journey_owner(b).is_some(),
                contact: b.adhesive_contact(),
                sensor_armed: n.kind == DeliveryKind::Mine && self.near_armed(b),
                shatter: n.shatter,
                transmute: n.transmute,
                at: Px { x, y },
                heading: if emitter != EmitterHead::Ball || b.burrowing || (b.vx == 0 && b.vy == 0)
                {
                    (i32::from(b.dx), i32::from(b.dy))
                } else {
                    (b.vx, b.vy)
                },
                age: b.age,
                size_pct: n.size_pct,
                material: n.element.or(n.trail).or(n.deposit).or(n.mat),
                gas: n.gas_emit.map(|(species, _, _)| species),
                drill: b.burrowing || (!b.burrow_used && b.burrow_left > 0) || (n.erode && !n.ball),
                burrowing: b.burrowing,
                bounces: b.bounces,
                trigger: n.trigger,
                split: n.split,
                explosive: n.blast.is_some(),
                lightning: n.lightning,
                homing: n.homing > 0,
                vortex: n.vortex_radius > 0,
                vortex_radius: n.vortex_radius,
                volcano: n.volcano,
                build: n.deposit.is_some(),
                cryo: n.cryo,
                trail: n.trail.is_some(),
            })
        })
    }

    /// Active fuse positions, ticks remaining and original duration. A projectile
    /// resting on terrain continues counting down. A stuck mine is waiting for a
    /// victim. Streams count from the same launch tick as their endpoint marker.
    pub fn pending_fuses(&self) -> impl Iterator<Item = (Px, u16, u16)> + '_ {
        self.state.bodies.iter().filter_map(|b| {
            if matches!(b.mode, Mode::Stuck | Mode::Pillar { .. }) {
                return None;
            }
            let TriggerKind::Timer { ticks } = b.node.trigger? else {
                return None;
            };
            let left = ticks.saturating_sub(b.age);
            let (x, y) = b.px();
            (left > 0).then_some((Px { x, y }, left, ticks))
        })
    }

    fn book(&self, book: u8) -> Option<&Spellbook> {
        if book == NO_SEAT {
            Some(&self.tables.default_spellbook)
        } else {
            self.state.books.get(usize::from(book))
        }
    }

    /// A stage is a bounded volley. Child stages are recompiled from the same book.
    pub(super) fn cast_group(&self, book: u8, slot: u8, stage: u8) -> Option<Vec<(Node, i32)>> {
        let (spell, _) = self.book(book)?.slot(slot)?;
        let ultimate = crate::spellbook::high_damage_cap(&self.tables, &spell.0);
        let shots = volley(&compile(&self.tables, &spell.0, ultimate)?, stage, ultimate);
        (!shots.is_empty()).then_some(shots)
    }

    #[cfg(test)]
    pub(super) fn node_of(&self, book: u8, slot: u8, stage: u8) -> Option<Node> {
        Some(self.cast_group(book, slot, stage)?.first()?.0)
    }

    pub(super) fn root_group(&self, w: &Artificer, slot: u8) -> Option<Vec<(Node, i32)>> {
        self.cast_group(w.seat, slot, 0)
    }

    pub(super) fn launch_group(
        &mut self,
        o: Origin,
        stage: u8,
        shots: &[(Node, i32)],
        dir: (i32, i32),
        power: u8,
        out: &mut Vec<SimEvent>,
    ) {
        // A cast has its own allowance: players who cast on the same tick would otherwise use up
        // each other's. What a flying spell releases later shares one.
        let shared = self.emissions_left;
        if stage == 0 {
            self.emissions_left = CAST_EMISSIONS;
        }
        for (node, offset) in shots {
            self.launch(o, stage, node, rotate(dir, *offset), power, out);
        }
        if stage == 0 {
            self.emissions_left = shared;
        }
    }

    /// The first paint node follows the freehand gesture. Companion shots use the
    /// caster's aim, just as for a normal cast.
    pub(super) fn launch_stroke_group(
        &mut self,
        o: Origin,
        shots: &[(Node, i32)],
        stroke: &Stroke,
        aim: Angle,
        out: &mut Vec<SimEvent>,
    ) {
        if let Some(((node, off), rest)) = shots.split_first() {
            let shared = std::mem::replace(&mut self.emissions_left, CAST_EMISSIONS);
            if *off == 0 {
                self.launch_paint(o, 0, node, stroke, out);
            } else {
                let turned = rotate_stroke(
                    self.state.w,
                    self.state.h,
                    Px { x: o.x, y: o.y },
                    node.range.saturating_add(node.phase_step),
                    stroke,
                    *off,
                );
                self.launch_paint(o, 0, node, &turned, out);
            }
            self.emissions_left = shared;
            self.launch_group(o, 0, rest, aim_dir(aim), 100, out);
        }
    }

    pub(super) fn info_tags(&self, m: MatId) -> MatTags {
        self.tables.mat(m).map_or(MatTags::empty(), |p| p.tags)
    }

    pub(super) fn on_grid(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < i32::from(self.state.w) && y < i32::from(self.state.h)
    }

    /// A fresh flying body for copy `k` of `node`.
    fn new_body(&self, o: &Origin, stage: u8, node: &Node, dir: (i32, i32), power: u8) -> Body {
        let (mut vx, mut vy) = launch_velocity(node, dir, power);
        if node.ball && stage == 0 {
            let more = momentum(o.motion, dir);
            (vx, vy) = (node.velocity(vx + more.0), node.velocity(vy + more.1));
        }
        let (dx, dy) = (
            i16::try_from(dir.0).unwrap_or(0),
            i16::try_from(dir.1).unwrap_or(0),
        );
        Body {
            id: self.state.next_body,
            owner: o.owner,
            book: o.book,
            slot: o.slot,
            journey: o.journey,
            stage,
            node: *node,
            x: (o.x << 8) | 0x80,
            y: (o.y << 8) | 0x80,
            vx,
            vy,
            age: 0,
            bounces: node.bounces,
            bounced: false,
            bounce_triggers: 0,
            shed_left: 0,
            armed: false,
            mode: Mode::Fly,
            turn: self.state.turn.turn,
            sparks: if node.kind == DeliveryKind::Bolt && !node.cryo {
                SPARKS
            } else {
                0
            },
            trail_left: if node.trail.is_some() {
                node.part(TRAIL_MAX)
            } else {
                0
            },
            cross_left: if node.touch().is_some() {
                node.part(crossing::CROSS_MAX)
            } else {
                0
            },
            hit: false,
            burrowing: false,
            burrow_left: if can_burrow(node.kind) {
                node.burrow_distance
            } else {
                0
            },
            burrow_used: false,
            drill_pause: 0,
            pulse_distance: 0,
            ox: i16::try_from(o.x).unwrap_or(0),
            oy: i16::try_from(o.y).unwrap_or(0),
            dx,
            dy,
            head: 0,
            placed: 0,
        }
    }

    fn push_body(&mut self, mut b: Body, out: &mut Vec<SimEvent>) -> bool {
        if self.state.bodies.len() >= MAX_BODIES {
            #[cfg(feature = "profile")]
            {
                self.spell_profile.over_bodies += 1;
            }
            return false;
        }
        if self.state.live.is_some()
            && b.book != NO_SEAT
            && self.seat_live_bodies(b.book) >= self.seat_body_cap()
        {
            #[cfg(feature = "profile")]
            {
                self.spell_profile.over_bodies += 1;
            }
            return false;
        }
        b.id = self.state.next_body;
        self.state.next_body = self.state.next_body.wrapping_add(1);
        out.push(SimEvent::BodySpawned {
            body: BodyId(b.id),
            at: Px {
                x: b.x >> 8,
                y: b.y >> 8,
            },
        });
        self.state.bodies.push(b);
        true
    }

    /// A fresh event id for an instant delivery (it has no body, but its spawn and impact
    /// events pair up by id).
    fn flash_id(&mut self) -> u32 {
        let id = self.state.next_body;
        self.state.next_body = self.state.next_body.wrapping_add(1);
        id
    }

    /// `Behaviour::PhaseStep`: scans along `dir` up to `distance` px, stopping at the first
    /// indestructible cell (`hardness == 255`) or the map edge, and returns the farthest free
    /// (non-blocking) cell reached before stopping. Never returns a blocking cell. Pure: shared
    /// by [`Sim::launch`] and [`Sim::preview`].
    fn phase_step_origin(&self, origin: (i32, i32), dir: (i32, i32), distance: u16) -> (i32, i32) {
        let mut best = origin;
        for k in 1..=i32::from(distance) {
            let p = (origin.0 + dir.0 * k / Q14, origin.1 + dir.1 * k / Q14);
            if !self.on_grid(p.0, p.1) {
                break;
            }
            if let Some(m) = self.cell_mat(p.0, p.1)
                && self.info(m).hardness == u8::MAX
            {
                break;
            }
            if !self.blocks(p.0, p.1) {
                best = p;
            }
        }
        best
    }

    /// Instantiates cast `stage` of the origin's spell: every copy along `dir` (Q14) at `power`.
    pub(super) fn launch(
        &mut self,
        o: Origin,
        stage: u8,
        node: &Node,
        dir: (i32, i32),
        power: u8,
        out: &mut Vec<SimEvent>,
    ) {
        if node.kind == DeliveryKind::Paint {
            let stroke = self.straight_stroke_for_cast((o.x, o.y), stage, node, dir, power);
            self.launch_paint(o, stage, node, &stroke, out);
            return;
        }
        let mut o = o;
        if node.phase_step > 0 {
            let (nx, ny) = self.phase_step_origin((o.x, o.y), dir, node.phase_step);
            o.x = nx;
            o.y = ny;
        }
        let lead = lead_copy(node);
        #[cfg(feature = "profile")]
        {
            self.spell_profile.launches += u64::from(node.copies.max(1));
        }
        for k in 0..node.copies.max(1) {
            // Instantaneous stages can trigger more instantaneous stages.
            // Bound the whole tick, including hot-swapped in-flight payloads.
            if self.emissions_left == 0 {
                #[cfg(feature = "profile")]
                {
                    self.spell_profile.over_allowance += u64::from(node.copies.max(1) - k);
                }
                break;
            }
            self.emissions_left -= 1;
            let d = copy_dir(dir, node, k);
            let (o, ray) = self.claim_journey(o, stage, node.dealt(o.ray, k), k);
            let node = &ray;
            match node.kind {
                DeliveryKind::Arc => {
                    self.arc(&o, stage, node, d, false, out);
                }
                DeliveryKind::Drill => self.drill(&o, stage, node, d, out),
                DeliveryKind::Construct(ConstructShape::Bridge) => {
                    self.construct_bridge(&o, stage, node, d, out)
                }
                DeliveryKind::Brush => {
                    let mut b = self.new_body(&o, stage, node, d, power);
                    b.mode = Mode::Brush { left: BRUSH_TICKS };
                    b.vx = 0;
                    b.vy = 0;
                    self.push_body(b, out);
                }
                _ => {
                    let mut b = self.new_body(&o, stage, node, d, power);
                    if node.shed_echo && k == lead {
                        b.shed_left = SHED_ECHO_MAX;
                    }
                    self.push_body(b, out);
                }
            }
        }
    }

    /// Plain `Act::Cast` (and trigger payload) fallback for `DeliveryKind::Paint`
    /// (`terrain-flux-spec.md` §5.1): builds a straight 2-point stroke along `dir` of `power`%
    /// of `min(effective_ink, effective_range)`.
    fn straight_stroke_for_cast(
        &self,
        origin: (i32, i32),
        stage: u8,
        node: &Node,
        dir: (i32, i32),
        power: u8,
    ) -> Stroke {
        let eff_range = node.range.saturating_add(node.phase_step);
        let eff_ink = node.cells.min(STROKE_MAX_INK);
        let max_len = i32::from(eff_range.min(eff_ink));
        let len =
            (max_len * i32::from(power.clamp(1, 100)) / 100).max(if max_len > 0 { 1 } else { 0 });
        let start = if stage == 0 {
            PAINT_CAST_START.min(i32::from(eff_range))
        } else {
            0
        };
        let end = (start + len).min(i32::from(eff_range));
        let max_x = i32::from(self.state.w.saturating_sub(1));
        let max_y = i32::from(self.state.h.saturating_sub(1));
        let p0 = (
            (origin.0 + dir.0 * start / Q14).clamp(0, max_x) as u16,
            (origin.1 + dir.1 * start / Q14).clamp(0, max_y) as u16,
        );
        let p1 = (
            (origin.0 + dir.0 * end / Q14).clamp(0, max_x) as u16,
            (origin.1 + dir.1 * end / Q14).clamp(0, max_y) as u16,
        );
        let mut pts = [(0u16, 0u16); STROKE_MAX_PTS];
        pts[0] = p0;
        pts[1] = p1;
        Stroke { n: 2, pts }
    }

    /// Spawns tick-paced `Mode::Pen` bodies for a `DeliveryKind::Paint` cast (`Act::CastStroke` or
    /// straight-stroke `Act::Cast` fallback, `terrain-flux-spec.md` §5.3–§5.4).
    /// - `phase_step` adds its distance to `range`.
    /// - `copies` (`twin_fork`, `triple_cast`, `starburst_ring`, `cluster_nova`) rotate the stroke
    ///   about the caster by the fan angles.
    /// - `crater_pct` scales brush radius (capped at `STROKE_MAX_RADIUS`).
    /// - Copies beyond `MAX_LIVE_STROKES` or `MAX_BODIES` are dropped.
    pub(super) fn launch_paint(
        &mut self,
        o: Origin,
        stage: u8,
        node: &Node,
        stroke: &Stroke,
        out: &mut Vec<SimEvent>,
    ) {
        let Some(mat) = node.mat.filter(|m| self.tables.mat(*m).is_some()) else {
            return;
        };
        let eff_range = node.range.saturating_add(node.phase_step);
        let eff_ink = node.cells.min(STROKE_MAX_INK);
        let radius =
            scaled_radius(node.width.max(1), node.crater_pct).clamp(1, STROKE_MAX_RADIUS) as u8;
        let origin_px = Px { x: o.x, y: o.y };

        for k in 0..node.copies.max(1) {
            if self.emissions_left == 0
                || self.state.strokes.len() >= MAX_LIVE_STROKES
                || self.state.bodies.len() >= MAX_BODIES
            {
                break;
            }
            self.emissions_left -= 1;
            let off = copy_angle_offset(node, k);
            let copy_stroke = rotate_stroke(
                self.state.w,
                self.state.h,
                origin_px,
                eff_range,
                stroke,
                off,
            );
            let planned = plan_stroke(
                self.state.w,
                self.state.h,
                origin_px,
                eff_range,
                eff_ink,
                &copy_stroke,
            );
            let Some(&first) = planned.pixels.first() else {
                continue;
            };
            let last = *planned.pixels.last().unwrap_or(&first);
            let (o, ray) = self.claim_journey(o, stage, node.dealt(o.ray, k), k);
            let node = &ray;
            let mut b = self.new_body(
                &o,
                stage,
                node,
                (i32::from(planned.end_dir.0), i32::from(planned.end_dir.1)),
                100,
            );
            b.x = (i32::from(first.0) << 8) | 0x80;
            b.y = (i32::from(first.1) << 8) | 0x80;
            b.vx = 0;
            b.vy = 0;
            b.dx = planned.end_dir.0;
            b.dy = planned.end_dir.1;
            b.mode = Mode::Pen { cursor: 0, radius };
            if self.push_body(b, out) {
                let id = self.state.bodies.last().map_or(0, |pushed| pushed.id);
                self.state.strokes.push(LiveStroke {
                    id,
                    pts: planned.pixels,
                });
                out.push(SimEvent::Stamp {
                    kind: StampKind::Fill,
                    at: Px {
                        x: i32::from(first.0),
                        y: i32::from(first.1),
                    },
                    to: Px {
                        x: i32::from(last.0),
                        y: i32::from(last.1),
                    },
                    size: u16::from(radius),
                    mat,
                });
            }
        }
    }

    /// Payloads that already work inside terrain stay where they are set.
    /// Blasts crater it, bolts and burning Balls light powder and arcs run
    /// through metal.
    fn acts_inside(&self, n: &Node, x: i32, y: i32) -> bool {
        let fuel = || {
            self.cell_mat(x, y).is_some_and(|m| {
                self.info(m).burn.is_some()
                    || self
                        .info_tags(m)
                        .intersects(MatTags::EXPLOSIVE | MatTags::FLAMMABLE)
            })
        };
        matches!(n.kind, DeliveryKind::Bolt | DeliveryKind::Arc)
            || n.ball
                && (n.blast.is_some()
                    || n.element
                        .is_some_and(|m| self.info_tags(m).contains(MatTags::IGNITER))
                        && fuel())
    }

    /// A spell that lays terrain often ends inside it, where its payload
    /// would be sealed in. Step out to the nearest open cell across that
    /// same material, upwards first. Cells the spell cannot have made are
    /// never crossed, so a payload cannot leave through existing cover.
    fn surface_release(
        &self,
        n: &Node,
        at: (i32, i32),
        dir: (i32, i32),
    ) -> ((i32, i32), (i32, i32)) {
        const WAYS: [(i32, i32); 8] = [
            (0, -1),
            (-1, 0),
            (1, 0),
            (0, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
            (1, 1),
        ];
        let laid = |x: i32, y: i32| {
            self.blocks(x, y)
                && self.cell_mat(x, y).is_some_and(|m| {
                    [n.mat, n.deposit, n.transmute, n.element, n.trail].contains(&Some(m))
                })
        };
        if !laid(at.0, at.1) {
            return (at, dir);
        }
        let mut open = [true; WAYS.len()];
        for step in 1..=i32::from(STROKE_MAX_RADIUS) {
            for (way, open) in WAYS.iter().zip(&mut open) {
                if !*open {
                    continue;
                }
                let p = (at.0 + way.0 * step, at.1 + way.1 * step);
                if laid(p.0, p.1) {
                    continue;
                }
                if self.on_grid(p.0, p.1) && !self.blocks(p.0, p.1) {
                    // Keep the authored direction unless it points straight
                    // back into the new terrain.
                    let d = normalise(dir);
                    let next = (p.0 + d.0 * 3 / Q14, p.1 + d.1 * 3 / Q14);
                    let dir = if self.blocks(next.0, next.1) {
                        (way.0 * Q14, way.1 * Q14)
                    } else {
                        dir
                    };
                    return (p, dir);
                }
                *open = false;
            }
        }
        (at, dir)
    }

    /// The trigger of `node` fired at `(x, y)`: launches the next cast of the spell.
    fn fire_child(&mut self, b: &Body, x: i32, y: i32, dir: (i32, i32), out: &mut Vec<SimEvent>) {
        if b.node.trigger.is_none() || b.node.awaits_footprint() {
            return;
        }
        if b.stage >= crate::MAX_TRIGGERS {
            return;
        }
        let stage = b.stage + 1;
        let Some(child) = self.cast_group(b.book, b.slot, stage) else {
            return;
        };
        let sealed = !child.iter().any(|(n, _)| self.acts_inside(n, x, y));
        let ((x, y), dir) = if sealed {
            self.surface_release(&b.node, (x, y), dir)
        } else {
            ((x, y), dir)
        };
        let o = Origin {
            owner: b.owner,
            ray: b.node.ray,
            journey: b.journey,
            book: b.book,
            slot: b.slot,
            x,
            y,
            motion: (0, 0),
        };
        // A spark born inside a gas stream lights the fuel at launch. Waiting for a
        // terrain impact lets the bolt fly completely out of the cloud.
        if b.node.kind == DeliveryKind::Brush
            && b.node.gas_emit.is_some()
            && child
                .iter()
                .any(|(node, _)| node.kind == DeliveryKind::Bolt && !node.cryo)
        {
            self.gas_on_spark(x, y, self.seat_byte(b.owner));
        }
        self.launch_group(o, stage, &child, normalise(dir), TRIGGER_POWER, out);
    }

    /// Cross a release marker every 40 px. Defer an exact endpoint to the
    /// next nonempty segment so the terminal release never fires twice.
    fn pulse_segment(
        &mut self,
        b: &mut Body,
        from: (i32, i32),
        to: (i32, i32),
        out: &mut Vec<SimEvent>,
    ) {
        if !b.node.pulse || from == to {
            return;
        }
        let (distance, marks) = pulse_markers(from, to, b.pulse_distance, b.node.pulse_limit);
        for (x, y) in marks {
            self.fire_child(b, x, y, (to.0 - from.0, to.1 - from.1), out);
        }
        b.pulse_distance = distance;
    }

    // -------------------------------------------------------------------- flight (pure)

    /// One tick of flight for a `Mode::Fly` body against the current, unchanged world: forces,
    /// homing, then a pixel sweep with artificer hits, bounces, digging and the trigger clocks.
    /// Grid writes it wants go to `wr`. Shared by the tick pipeline and [`Sim::preview_shot`].
    fn advance(&self, b: &mut Body, wr: &mut Writes, preview_bore: &[(i32, i32)]) -> Step {
        let n = &b.node;
        b.age = b.age.saturating_add(1);
        if b.burrowing {
            return self.advance_burrow(b, wr);
        }
        // Homing Drift: steer toward the nearest non-allied artificer in reach (never self-lock
        // on launch; bounced ricochet saws can still hit the caster geometrically via `b.bounced`).
        if n.homing > 0 {
            let (bx, by) = b.px();
            let r = i32::from(n.homing);
            let caster_team = self.caster_team(b.owner);
            let target = self
                .state
                .artificers
                .iter()
                .filter(|w| {
                    w.standing() && w.id != b.owner && caster_team.is_none_or(|t| w.team != t)
                })
                .map(|w| {
                    let c = w.centre();
                    let (dx, dy) = (c.x - bx, c.y - by);
                    (dx * dx + dy * dy, dx, dy)
                })
                .filter(|&(d2, _, _)| d2 <= r * r)
                .min_by_key(|&(d2, _, _)| d2);
            if let Some((_, dx, dy)) = target {
                let (ux, uy) = normalise((dx, dy));
                b.vx = b.node.velocity(b.vx + HOMING_ACCEL * ux / Q14);
                b.vy = b.node.velocity(b.vy + HOMING_ACCEL * uy / Q14);
            }
        }
        let gravity = i64::from(GRAVITY) * i64::from(self.state.config.gravity.pct()) / 100;
        let wind = i64::from(self.state.wind);
        let vy0 = b.vy;
        let dv_y = if n.weightless {
            -gravity / 4
        } else {
            gravity * i64::from(n.gravity_pct) / 100
        };
        let dv_x = i64::from(WIND_ACCEL) * wind * i64::from(n.wind_pct) / 10_000;
        let (boom_ax, boom_ay) = if n.boomerang {
            (
                -i64::from(BOOMERANG_ACCEL) * i64::from(b.dx) / i64::from(Q14),
                -i64::from(BOOMERANG_ACCEL) * i64::from(b.dy) / i64::from(Q14),
            )
        } else {
            (0, 0)
        };
        let net_ay = dv_y + boom_ay;
        b.vy = n.velocity(i64::from(b.vy) + net_ay);
        b.vx = n.velocity(i64::from(b.vx) + dv_x + boom_ax);

        match n.trigger {
            Some(TriggerKind::Apex) if b.peaked(vy0) || b.age >= n.clock(APEX_TICKS) => {
                return Step::Apex;
            }
            Some(TriggerKind::Timer { ticks }) if b.age >= ticks => return Step::Fuse,
            _ => {}
        }
        if b.age >= n.clock(BODY_LIFETIME) && !matches!(n.trigger, Some(TriggerKind::Timer { .. }))
        {
            return Step::Expired;
        }

        let waits = matches!(n.trigger, Some(TriggerKind::Timer { .. }));
        let (x0, y0) = b.px();
        let (nx, ny) = (b.x + b.vx, b.y + b.vy);
        let low_grav_sky = b.vy <= 0 && (net_ay <= 0 || n.gravity_pct <= 25);
        let (dx, dy) = ((nx >> 8) - x0, (ny >> 8) - y0);
        let steps = dx.abs().max(dy.abs());
        let (mut lx, mut ly) = (x0, y0);
        // A Ball can drop back through its own tunnel. In a frozen preview
        // subtract just the half-discs this shot already carved. Live flight
        // always reads the actual grid, including any new material in the bore.
        let (ux, uy) = (i32::from(b.dx), i32::from(b.dy));
        let r = i32::from((n.burrow_width / 2).max(1));
        let blocked = |x, y| {
            self.stops_shot(x, y, b.stage)
                && (preview_bore.is_empty()
                    || self
                        .cell_mat(x, y)
                        .is_some_and(|m| self.info(m).hardness > n.burrow_power)
                    || !preview_bore.iter().rev().any(|&(cx, cy)| {
                        let (rx, ry) = (x - cx, y - cy);
                        rx * rx + ry * ry <= r * r && rx * ux + ry * uy <= 0
                    }))
        };
        // The leading ray may move its owner before the siblings in
        // this same tick have even left the muzzle. Arm those siblings
        // against their owner only after the first sweep.
        let moving_muzzle = b.age == 1
            && b.journey == 0
            && self.state.artificers.iter().any(|w| {
                w.id == b.owner
                    && w.travel.ticket > 0
                    && w.travel.next == b.stage + 1
                    && b.id >= w.travel.ticket - 1
            });
        let mut trail_budget = usize::from(b.trail_left > 0 && n.drips(b.age));
        for k in 1..=steps {
            let (cx, cy) = (x0 + dx * k / steps, y0 + dy * k / steps);
            if cx < 0
                || cx >= i32::from(self.state.w)
                || cy >= i32::from(self.state.h)
                || (cy < SKY_CULL_Y && low_grav_sky)
                || cy < -super::restore::BODY_POS_MARGIN
            {
                // Keep the last swept pixel for previews, Pulse and the
                // client trail, including shots that exit on the first tick.
                b.x = (lx << 8) | 0x80;
                b.y = (ly << 8) | 0x80;
                return Step::Gone;
            }
            // Artificer hit test (ascending id). Mines fly through artificers.
            if (n.kind != DeliveryKind::Mine || n.sticky) && !b.hit {
                let can_hit_owner = if n.carry && !b.bounced && !b.burrow_used {
                    false
                } else if n.kind == DeliveryKind::Saw {
                    b.bounced
                } else {
                    b.armed
                };
                let hit = self.state.artificers.iter().position(|w| {
                    w.alive
                        && (can_hit_owner || w.id != b.owner)
                        && contacts_actor(n, wr.body(w), cx, cy)
                });
                if let Some(wi) = hit {
                    if waits && !n.sticky {
                        b.x = (lx << 8) | 0x80;
                        b.y = (ly << 8) | 0x80;
                        b.vx = 0;
                        b.vy = 0;
                        return Step::Settled {
                            artificer: Some(wi),
                        };
                    }
                    return Step::Impact {
                        at: (cx, cy),
                        free: (lx, ly),
                        artificer: Some(wi),
                    };
                }
            }
            if !b.armed
                && !moving_muzzle
                && let Some(o) = self.state.artificers.iter().find(|w| w.id == b.owner)
                && !contacts_actor(n, wr.body(o), cx, cy)
            {
                b.armed = true;
            }
            if blocked(cx, cy) {
                // Adhesion beats even a free reflection from the surface.
                if n.sticky {
                    return Step::Impact {
                        at: (cx, cy),
                        free: (lx, ly),
                        artificer: None,
                    };
                }
                let mat = self.cell_mat(cx, cy).unwrap_or(MatId::AIR);
                let soft = self.info_tags(mat).contains(MatTags::SOFT);
                if soft && ((n.dig && !n.ball) || n.kind == DeliveryKind::Saw) {
                    wr.dig.push((cx, cy));
                    if trail_budget > 0
                        && b.armed
                        && (lx, ly) != (x0, y0)
                        && self.clear_of_owner(b.owner, lx, ly, TRAIL_GRACE_PX)
                    {
                        trail_budget -= 1;
                        b.trail_left -= 1;
                        wr.trail.push((lx, ly));
                    }
                    (lx, ly) = (cx, cy);
                    continue;
                }
                // `Behaviour::Burrow` (§4.3): postpones terrain impact (ignoring `bouncy`) when
                // touching terrain with `hardness <= burrow_power` and `< 255`.
                if !b.burrow_used
                    && b.burrow_left > 0
                    && can_burrow(n.kind)
                    && self.info(mat).hardness < u8::MAX
                    && self.info(mat).hardness <= n.burrow_power
                {
                    let (ux, uy) = normalise((b.vx, b.vy));
                    b.dx = i16::try_from(ux).unwrap_or(0);
                    b.dy = i16::try_from(uy).unwrap_or(0);
                    b.vx = BURROW_SPEED * ux / Q14;
                    b.vy = BURROW_SPEED * uy / Q14;
                    b.x = (cx << 8) | 0x80;
                    b.y = (cy << 8) | 0x80;
                    b.burrowing = true;
                    b.burrow_used = true;
                    if n.ball {
                        b.drill_pause = DRILL_PAUSE;
                        b.vx = 0;
                        b.vy = 0;
                        return Step::Flying;
                    }
                    b.burrow_left = b.burrow_left.saturating_sub(1);
                    wr.burrow_half.push((cx, cy));
                    if b.burrow_left == 0 {
                        b.burrowing = false;
                        return self.finish_burrow(b, (cx, cy), (cx, cy), None, wr);
                    }
                    return Step::Flying;
                }
                let surface = self
                    .tables
                    .mat(mat)
                    .and_then(|p| p.surface)
                    .map_or(0, |s| s.bounce);
                let free_bounce = surface > 0;
                // An emerged Ball with unused cutting distance gets one soft landing.
                // Only purchased rebounds can fork, including on reflective terrain.
                let landing = n.ball && b.burrow_used && b.burrow_left > 0;
                if free_bounce || b.bounces > 0 || landing {
                    let branches = if b.bounces > 0 {
                        n.split.clamp(1, MAX_COPIES)
                    } else {
                        1
                    };
                    if landing {
                        b.burrow_left = 0;
                    }
                    if branches > 1 || (!free_bounce && b.bounces > 0) {
                        b.bounces -= 1;
                    }
                    b.bounced = true;
                    let in_v = (b.vx, b.vy);
                    // Spark bolts mirror off reflective surfaces (CD: Crystal) at full speed.
                    let rest = match (free_bounce, n.kind) {
                        (true, DeliveryKind::Bolt) => 100,
                        (true, _) => i32::from(surface).max(30),
                        (false, _) if landing && n.bounces == 0 => 30,
                        (false, _) => 75,
                    };
                    let hx = blocked(cx, ly);
                    let hy = blocked(lx, cy);
                    if hx || !hy {
                        b.vx = b.node.velocity(-b.vx * rest / 100);
                    }
                    if hy || !hx {
                        b.vy = b.node.velocity(-b.vy * rest / 100);
                    }
                    b.x = (lx << 8) | 0x80;
                    b.y = (ly << 8) | 0x80;
                    return Step::Bounce {
                        free: (lx, ly),
                        in_v,
                        branches,
                    };
                }
                if n.kind == DeliveryKind::Mine {
                    b.x = (lx << 8) | 0x80;
                    b.y = (ly << 8) | 0x80;
                    b.vx = 0;
                    b.vy = 0;
                    return Step::Stuck;
                }
                if waits {
                    b.x = (lx << 8) | 0x80;
                    b.y = (ly << 8) | 0x80;
                    b.vx = 0;
                    b.vy = 0;
                    return Step::Settled { artificer: None };
                }
                return Step::Impact {
                    at: (cx, cy),
                    free: (lx, ly),
                    artificer: None,
                };
            }
            // A spark bolt sets flammable liquids and gases alight as it passes (CD §3.3).
            if b.sparks > 0
                && let Some(m) = self.cell_mat(cx, cy)
                && self.flammable_fluid(m)
            {
                b.sparks -= 1;
                wr.ignite.push((cx, cy));
            }
            if self.crosses(b, (lx, ly), wr.cross.len()) {
                b.cross_left -= 1;
                wr.cross.push((lx, ly));
            }
            // The trail starts once the body is well clear of its caster (no self-immolation).
            if trail_budget > 0
                && b.armed
                && self.cell_mat(lx, ly) == Some(MatId::AIR)
                && (lx, ly) != (x0, y0)
                && self.clear_of_owner(b.owner, lx, ly, TRAIL_GRACE_PX)
            {
                trail_budget -= 1;
                b.trail_left -= 1;
                wr.trail.push((lx, ly));
            }
            (lx, ly) = (cx, cy);
        }
        b.x = nx;
        b.y = ny;
        Step::Flying
    }

    /// One tick of straight-line burrowing (`Behaviour::Burrow`, §4.3): constant 4 px/tick along
    /// `(b.dx, b.dy)`, no gravity/wind/homing/boomerang, carving trailing half-discs so future
    /// centre-line probes match between live sim and `preview_shot`.
    fn advance_burrow(&self, b: &mut Body, wr: &mut Writes) -> Step {
        let n = &b.node;
        if let Some(TriggerKind::Timer { ticks }) = n.trigger
            && b.age >= ticks
        {
            b.burrowing = false;
            return Step::Fuse;
        }
        if b.age >= n.clock(BODY_LIFETIME) && !matches!(n.trigger, Some(TriggerKind::Timer { .. }))
        {
            b.burrowing = false;
            return Step::Expired;
        }
        if b.drill_pause > 0 {
            b.drill_pause -= 1;
            b.vx = 0;
            b.vy = 0;
            if b.drill_pause > 0 {
                return Step::Flying;
            }
            // The head was parked on the first solid cell, which is still intact.
            let p = b.px();
            wr.burrow_half.push(p);
            b.burrow_left = b.burrow_left.saturating_sub(1);
            if b.burrow_left == 0 {
                b.burrowing = false;
                return self.finish_burrow(b, p, p, None, wr);
            }
        }
        b.vx = BURROW_SPEED * i32::from(b.dx) / Q14;
        b.vy = BURROW_SPEED * i32::from(b.dy) / Q14;
        let (x0, y0) = b.px();
        let (nx, ny) = (b.x + b.vx, b.y + b.vy);
        let (dx, dy) = ((nx >> 8) - x0, (ny >> 8) - y0);
        let steps = dx.abs().max(dy.abs());
        let (mut lx, mut ly) = (x0, y0);
        for k in 1..=steps {
            let (cx, cy) = (x0 + dx * k / steps, y0 + dy * k / steps);
            if !self.on_grid(cx, cy) {
                b.burrowing = false;
                return self.finish_burrow(b, (lx, ly), (lx, ly), None, wr);
            }
            if n.kind != DeliveryKind::Mine && !b.hit {
                let can_hit_owner = b.armed;
                let hit = self.state.artificers.iter().position(|w| {
                    w.alive
                        && (can_hit_owner || w.id != b.owner)
                        && contacts_actor(n, wr.body(w), cx, cy)
                });
                if let Some(wi) = hit {
                    b.burrowing = false;
                    return self.finish_burrow(b, (cx, cy), (lx, ly), Some(wi), wr);
                }
            }
            if !b.armed
                && let Some(o) = self.state.artificers.iter().find(|w| w.id == b.owner)
                && !contacts_actor(n, wr.body(o), cx, cy)
            {
                b.armed = true;
            }
            if !self.blocks(cx, cy) {
                // Emerged into open cell!
                b.burrowing = false;
                if n.ball {
                    // Drop out of the wall. The next contact spends the remaining
                    // cutting distance on a small hop instead of starting a second bore.
                    b.x = (cx << 8) | 0x80;
                    b.y = (cy << 8) | 0x80;
                    b.vx = 0;
                    b.vy = 0;
                    return Step::Flying;
                }
                let free = if n.kind == DeliveryKind::Mine {
                    (lx, ly)
                } else {
                    (cx, cy)
                };
                return self.finish_burrow(b, (cx, cy), free, None, wr);
            }
            let mat = self.cell_mat(cx, cy).unwrap_or(MatId::AIR);
            let h = self.info(mat).hardness;
            if h == u8::MAX || h > n.burrow_power {
                // Stopped by harder material (e.g. Metal or Bedrock)!
                b.burrowing = false;
                return self.finish_burrow(b, (cx, cy), (lx, ly), None, wr);
            }
            wr.burrow_half.push((cx, cy));
            b.burrow_left = b.burrow_left.saturating_sub(1);
            (lx, ly) = (cx, cy);
            if b.burrow_left == 0 {
                b.burrowing = false;
                return self.finish_burrow(b, (cx, cy), (cx, cy), None, wr);
            }
        }
        b.x = nx;
        b.y = ny;
        Step::Flying
    }

    fn finish_burrow(
        &self,
        b: &mut Body,
        at: (i32, i32),
        free: (i32, i32),
        artificer: Option<usize>,
        wr: &mut Writes,
    ) -> Step {
        let waits = matches!(b.node.trigger, Some(TriggerKind::Timer { .. }));
        if b.node.kind == DeliveryKind::Mine && artificer.is_none() {
            // Keep the stone/metal face ahead intact so `step_mine` sees a solid neighbour.
            b.x = (free.0 << 8) | 0x80;
            b.y = (free.1 << 8) | 0x80;
            b.vx = 0;
            b.vy = 0;
            return Step::Stuck;
        }
        wr.burrow_end = Some(free);
        b.x = (free.0 << 8) | 0x80;
        b.y = (free.1 << 8) | 0x80;
        if waits {
            b.vx = 0;
            b.vy = 0;
            return Step::Settled { artificer };
        }
        Step::Impact {
            at,
            free,
            artificer,
        }
    }

    fn caster_team(&self, owner: u8) -> Option<u8> {
        self.state
            .artificers
            .iter()
            .find(|w| w.id == owner)
            .map(|w| w.team)
    }

    /// `(x, y)` is at least `grace` px (Chebyshev) outside the owner's hitbox, or the owner is
    /// gone.
    /// The seat of artificer `owner` (damage attribution), [`NO_SEAT`] if it has none.
    fn seat_byte(&self, owner: u8) -> u8 {
        self.state
            .artificers
            .iter()
            .find(|w| w.id == owner)
            .map_or(NO_SEAT, |w| w.seat)
    }

    fn clear_of_owner(&self, owner: u8, x: i32, y: i32, grace: i32) -> bool {
        self.state
            .artificers
            .iter()
            .find(|w| w.id == owner)
            .is_none_or(|w| {
                let (px, py) = w.px();
                let dx = (px - x).max(x - (px + i32::from(ARTIFICER_W) - 1)).max(0);
                let dy = (py - y).max(y - (py + i32::from(ARTIFICER_H) - 1)).max(0);
                dx.max(dy) >= grace
            })
    }

    /// A non-solid cell that fire reacts with: it burns, or it flashes (a fuel gas).
    fn flammable_fluid(&self, m: MatId) -> bool {
        let info = self.info(m);
        m != MatId::AIR
            && matches!(info.phase, Phase::Liquid | Phase::Gas)
            && (info.burn.is_some()
                || self
                    .tables
                    .reactions
                    .get(m, self.tables.flags.burning_as)
                    .is_some())
    }

    // -------------------------------------------------------------------- bodies (step 3)

    /// Moving and anchored vortexes pull or repel living Artificers and
    /// flying projectiles. Sample all sources before moving any carrier.
    fn apply_vortexes(&mut self) {
        struct VortexSrc {
            id: u32,
            owner: u8,
            affects_owner: bool,
            x: i32,
            y: i32,
            radius: i64,
            strength: i64,
        }
        // Sign the acceleration before summing sources. Equal attracting
        // and repelling fields cancel even when a single source would clamp.
        let signed_strength = |force: u16, repulsion: bool| {
            if repulsion {
                -i64::from(force)
            } else {
                i64::from(force)
            }
        };
        let sources: Vec<VortexSrc> = self
            .state
            .bodies
            .iter()
            .filter(|b| b.live() && b.node.vortex_radius > 0 && b.node.vortex_strength > 0)
            .map(|b| {
                let (x, y) = b.px();
                VortexSrc {
                    id: b.id,
                    owner: b.owner,
                    affects_owner: b.armed || b.age >= 6,
                    x,
                    y,
                    radius: i64::from(b.node.vortex_radius),
                    strength: signed_strength(b.node.vortex_strength, b.node.repulsion),
                }
            })
            // A field that lasts over turns is part of the world and doesn't pull while somebody thinks.
            .chain(self.anchored_vortexes().filter(|_| !self.stands).map(
                |(at, radius, strength, repulsion)| VortexSrc {
                    id: u32::MAX,
                    owner: NO_SEAT,
                    affects_owner: true,
                    x: at.x,
                    y: at.y,
                    radius: i64::from(radius),
                    strength: signed_strength(strength, repulsion),
                },
            ))
            .collect();
        if sources.is_empty() {
            return;
        }
        let force = |tx: i32, ty: i32, src: &VortexSrc| -> Option<(i64, i64)> {
            let dx = i64::from(src.x - tx);
            let dy = i64::from(src.y - ty);
            let d2 = dx * dx + dy * dy;
            if d2 == 0 || d2 > src.radius * src.radius {
                return None;
            }
            let d = (isqrt(d2 as u64) as i64).max(1);
            let mag = src.strength * (2 * src.radius - d) / (2 * src.radius);
            Some((mag * dx / d, mag * dy / d))
        };
        let art_pos: Vec<(i32, i32)> = self
            .state
            .artificers
            .iter()
            .map(|w| {
                let c = w.centre();
                (c.x, c.y)
            })
            .collect();
        for (i, w) in self.state.artificers.iter_mut().enumerate() {
            if !w.alive {
                continue;
            }
            let (tx, ty) = art_pos[i];
            let (mut dvx, mut dvy) = (0i64, 0i64);
            for src in &sources {
                if w.id == src.owner && !src.affects_owner {
                    continue;
                }
                if let Some((px, py)) = force(tx, ty, src) {
                    dvx = dvx.saturating_add(px);
                    dvy = dvy.saturating_add(py);
                }
            }
            if dvx != 0 || dvy != 0 {
                w.vx = clamp_speed(
                    (i64::from(w.vx) + dvx).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED))
                        as i32,
                );
                w.vy = clamp_speed(
                    (i64::from(w.vy) + dvy).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED))
                        as i32,
                );
                if dvy < -16 {
                    w.grounded = false;
                }
            }
        }
        let body_pos: Vec<(i32, i32)> = self.state.bodies.iter().map(Body::px).collect();
        for (i, b) in self.state.bodies.iter_mut().enumerate() {
            if b.mode != Mode::Fly {
                continue;
            }
            let (tx, ty) = body_pos[i];
            let (mut dvx, mut dvy) = (0i64, 0i64);
            for src in &sources {
                if b.id == src.id {
                    continue;
                }
                if let Some((px, py)) = force(tx, ty, src) {
                    dvx = dvx.saturating_add(px);
                    dvy = dvy.saturating_add(py);
                }
            }
            if dvx != 0 || dvy != 0 {
                b.vx = b.node.velocity(i64::from(b.vx) + dvx);
                b.vy = b.node.velocity(i64::from(b.vy) + dvy);
            }
        }
    }

    /// Tech §2.6 step 3.
    pub(super) fn step_bodies(&mut self, out: &mut Vec<SimEvent>) {
        self.apply_vortexes();
        let first_new = self.state.next_body;
        // Take the body cutoff before releasing any waiting payloads.
        self.step_pending_triggers(out);
        let mut wr = Writes::default();
        let mut turns = StreamTurns::of(&self.state.bodies);
        let mut i = 0;
        while i < self.state.bodies.len() {
            let mut b = self.state.bodies[i];
            // Bodies spawned this tick (trigger payloads) first move next tick.
            if b.id >= first_new {
                i += 1;
                continue;
            }
            // A fuse at rest burns in the world's time, not while somebody thinks. All else goes on: a mine watches,
            // what sticks to a player moves with them, and a charge falls when its hold is gone.
            if self.stands && b.age_waits() {
                let falls = b.mode == Mode::Fly && !self.has_hold(&b);
                if !falls && matches!(b.mode, Mode::Fly | Mode::Marker) {
                    i += 1;
                    continue;
                }
                if !falls {
                    b.age = b.age.saturating_sub(1); // its step counts this tick
                }
            }
            if !turns.take(&b) {
                i += 1;
                continue;
            }
            if (b.node.carry || b.node.warp) && self.journey_owner(&b).is_none() {
                b.node.carry = false;
                b.node.warp = false;
            }
            let keep = match b.mode {
                Mode::Fly => {
                    wr.clear();
                    let from = b.px();
                    let speed2 = i64::from(b.vx).pow(2) + i64::from(b.vy).pow(2);
                    let step = self.advance(&mut b, &mut wr, &[]);
                    self.apply_writes(&b, &wr);
                    if b.node.carry || b.node.warp {
                        self.travel_ball(&mut b, step);
                    }
                    let to = match step {
                        Step::Impact { at, .. } => at,
                        _ => b.px(),
                    };
                    if b.node.ball && from != to && speed2 >= (24 * i64::from(crate::FX_ONE)).pow(2)
                    {
                        // Bounded presentation history. Keep actual per-tick
                        // segments so a ricochet never cuts through a corner.
                        if self.ball_traces.len() >= MAX_BODIES * 4 {
                            self.ball_traces.pop_front();
                        }
                        self.ball_traces.push_back((
                            self.state.tick,
                            crate::view::BallTrace {
                                from: Px {
                                    x: from.0,
                                    y: from.1,
                                },
                                to: Px { x: to.0, y: to.1 },
                                speed: (isqrt(speed2 as u64) / crate::FX_ONE as u64) as u16,
                                element: b.node.element.or(b.node.trail),
                                launch: b.age == 1,
                                contact: !matches!(step, Step::Flying | Step::Gone),
                                age: 0,
                            },
                        ));
                    }
                    if b.node.pulse && b.node.ball {
                        self.pulse_segment(&mut b, from, to, out);
                    }
                    self.after_step(&mut b, step, out)
                }
                Mode::Stuck => self.step_mine(&mut b, out),
                Mode::Attached { host, dx, dy } => self.step_attached(&mut b, host, dx, dy, out),
                Mode::Brush { left } => self.step_brush(&mut b, left, out),
                Mode::Pillar { .. } => self.step_pillar(&mut b, out),
                Mode::Pen { .. } => self.step_pen(&mut b, out),
                Mode::Marker => {
                    b.age = b.age.saturating_add(1);
                    if b.node.kind == DeliveryKind::Brush && b.node.gas_emit.is_some() {
                        // Keep a small pilot plume at the fuse as the leading cloud drifts.
                        self.maybe_vent_fuse_gas(&b);
                    }
                    match b.node.trigger {
                        Some(TriggerKind::Timer { ticks }) if b.age < ticks => true,
                        _ => {
                            let (x, y) = b.px();
                            let dir = if (b.node.kind == DeliveryKind::Paint
                                || b.node.kind == DeliveryKind::Brush && b.node.gas_emit.is_some())
                                && (b.dx != 0 || b.dy != 0)
                            {
                                (i32::from(b.dx), i32::from(b.dy))
                            } else {
                                (0, Q14)
                            };
                            self.fire_child(&b, x, y, dir, out);
                            false
                        }
                    }
                }
            };
            // `after_step` may have pushed children; our index is unchanged (they append).
            if keep {
                self.state.bodies[i] = b;
                i += 1;
            } else {
                self.state.bodies.remove(i);
            }
        }
    }

    fn apply_writes(&mut self, b: &Body, wr: &Writes) {
        let key = tick_key(
            self.state.seed,
            self.state.tick,
            SALT_SPELL ^ u64::from(b.id),
        );
        for &(x, y) in &wr.dig {
            // Digging Aura carves a 3×3 bore; a sawblade chews its own pixel.
            let r = if b.node.dig { 1 } else { 0 };
            for yy in y - r..=y + r {
                for xx in x - r..=x + r {
                    if let Some(m) = self.cell_mat(xx, yy)
                        && self.info_tags(m).contains(MatTags::SOFT)
                        && self.blocks(xx, yy)
                    {
                        let air = self.new_cell(MatId::AIR, cell_rng(key, xx as u16, yy as u16));
                        self.put(xx as u16, yy as u16, air); // on the grid (cell_mat)
                    }
                }
            }
        }
        for &(x, y) in &wr.ignite {
            self.ignite_cell(x, y, cell_rng(key ^ 1, x as u16, y as u16));
        }
        self.touch_liquid(b, &wr.cross, key);
        if let Some(m) = b.node.trail
            && self.tables.mat(m).is_some()
        {
            let r = i32::from(b.node.trail_radius.clamp(1, 2));
            let r2 = r * r;
            for &(cx, cy) in &wr.trail {
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx * dx + dy * dy > r2 {
                            continue;
                        }
                        let (xx, yy) = (cx + dx, cy + dy);
                        if self.cell_mat(xx, yy) == Some(MatId::AIR)
                            && self.clear_of_owner(b.owner, xx, yy, TRAIL_GRACE_PX)
                        {
                            let c = self.new_cell(m, cell_rng(key ^ 2, xx as u16, yy as u16));
                            self.put(xx as u16, yy as u16, c);
                        }
                    }
                }
            }
        }
        if !wr.burrow_half.is_empty() || wr.burrow_end.is_some() {
            let r = (b.node.burrow_width / 2).max(1);
            let rule = StampRule::Erase {
                power: b.node.burrow_power,
            };
            let (dx, dy) = (i32::from(b.dx), i32::from(b.dy));
            for &(cx, cy) in &wr.burrow_half {
                self.stamp(StampShape::HalfDisc { cx, cy, dx, dy, r }, rule, key ^ 0xB0);
            }
            if let Some((cx, cy)) = wr.burrow_end {
                self.stamp(StampShape::Disc { cx, cy, r }, rule, key ^ 0xB1);
            }
        }
    }

    /// Drops a reduced echo straight down every `SHED_INTERVAL` ticks while `b.shed_left > 0`
    /// (`Behaviour::ShedEcho`, `artificer-spec.md` §14.2). Echoes carry no trigger and do not shed.
    fn maybe_shed_echo(&mut self, b: &mut Body, out: &mut Vec<SimEvent>) {
        if b.shed_left == 0 || b.age == 0 || !b.age.is_multiple_of(SHED_INTERVAL) {
            return;
        }
        b.shed_left -= 1;
        let mut echo_node = b.node;
        echo_node.trigger = None;
        echo_node.pulse = false;
        echo_node.when_near = false;
        echo_node.on_expire = false;
        echo_node.near_radius = 0;
        echo_node.split = 0;
        echo_node.shed_echo = false;
        echo_node.copies = 1;
        echo_node.spread = 0;
        echo_node.phase_step = 0;
        echo_node.boomerang = false;
        echo_node.vortex_radius = 0;
        echo_node.vortex_strength = 0;
        echo_node.burrow_distance = 0;
        if echo_node.damage > 0 {
            echo_node.damage = (echo_node.damage / 2).max(1);
        }
        if echo_node.cells > 0 {
            echo_node.cells = (echo_node.cells / 2).max(1);
        }
        echo_node.crater_pct =
            u16::try_from(u32::from(echo_node.crater_pct) * 75 / 100).unwrap_or(u16::MAX);
        if echo_node.blast.is_some() {
            echo_node.crater_pct = echo_node.crater_pct.max(40);
        }
        echo_node.impulse_pct =
            u16::try_from(u32::from(echo_node.impulse_pct) * 75 / 100).unwrap_or(u16::MAX);
        if echo_node.kind == DeliveryKind::Transmute {
            let base = if echo_node.range > 0 {
                echo_node.range
            } else {
                TRANSMUTE_RADIUS_DEFAULT
            };
            echo_node.range = (base * 3 / 4).max(8);
        }
        let (x, y) = b.px();
        let o = Origin {
            owner: b.owner,
            ray: b.node.ray,
            journey: b.journey,
            book: b.book,
            slot: b.slot,
            x,
            y,
            motion: (0, 0),
        };
        let mut echo = self.new_body(&o, b.stage, &echo_node, (0, Q14), TRIGGER_POWER);
        echo.shed_left = 0;
        self.push_body(echo, out);
    }

    fn maybe_vent_fuse_gas(&mut self, b: &Body) {
        if !matches!(b.node.trigger, Some(TriggerKind::Timer { .. })) {
            return;
        }
        let Some((species, amount, radius)) = b.node.gas_emit else {
            return;
        };
        if b.age >= 6 && (b.age - 6).is_multiple_of(8) {
            let (x, y) = b.px();
            let gas_by = self.seat_byte(b.owner);
            let puff = b
                .node
                .part((amount * 3 / 4).clamp(2400, super::gas::GAS_DENS_MAX));
            let vent = Node {
                gas_emit: Some((
                    species,
                    puff,
                    (radius.clamp(3, 5) / b.node.share.min(5) as u8).max(1),
                )),
                ..b.node
            };
            self.emit_spell_gas(&vent, (x, y), gas_by);
        }
    }

    /// Applies a flight step's outcome. Returns whether the body lives on.
    fn after_step(&mut self, b: &mut Body, step: Step, out: &mut Vec<SimEvent>) -> bool {
        match step {
            Step::Flying => {
                self.maybe_vent_fuse_gas(b);
                self.maybe_shed_echo(b, out);
                true
            }
            Step::Bounce {
                free,
                in_v,
                branches,
            } => {
                if branches > 1 {
                    #[cfg(feature = "profile")]
                    {
                        self.spell_profile.launches += u64::from(branches) - 1;
                    }
                    // Retain one child in the parent's slot. Siblings move next tick.
                    // Every branch inherits age, finite bounces and the same split rule.
                    for k in 0..branches {
                        if k != branches / 2 {
                            let mut child = split_branch(*b, k, branches);
                            child.shed_left = 0;
                            child.journey = 0;
                            if !self.push_body(child, out) {
                                // `push_body` counted this one. The rays after it are not tried.
                                #[cfg(feature = "profile")]
                                {
                                    let after = (k + 1..branches).filter(|k| *k != branches / 2);
                                    self.spell_profile.over_bodies += after.count() as u64;
                                }
                                break;
                            }
                        }
                    }
                    *b = split_branch(*b, branches / 2, branches);
                }
                if b.node.trigger == Some(TriggerKind::OnBounce)
                    && b.bounce_triggers < ON_BOUNCE_MAX
                {
                    b.bounce_triggers += 1;
                    let dir = self.outward(free.0, free.1, in_v);
                    self.fire_child(b, free.0, free.1, dir, out);
                }
                self.maybe_vent_fuse_gas(b);
                self.maybe_shed_echo(b, out);
                true
            }
            Step::Gone => false,
            Step::Stuck => {
                // Dropping from a destroyed support cannot restart the pulse clock.
                b.node.pulse = false;
                b.mode = Mode::Stuck;
                b.age = 0;
                b.turn = self.state.turn.turn;
                out.push(SimEvent::Impact {
                    body: BodyId(b.id),
                    at: Px {
                        x: b.x >> 8,
                        y: b.y >> 8,
                    },
                    mat: MatId::AIR,
                });
                true
            }
            Step::Settled { artificer } => {
                if let Some(wi) = artificer {
                    b.hit = true;
                    self.direct_hit(b, wi, out);
                }
                self.maybe_vent_fuse_gas(b);
                self.maybe_shed_echo(b, out);
                true
            }
            Step::Impact {
                at,
                free,
                artificer,
            } => {
                if b.can_attach() {
                    return self.attach_ball(b, at, free, artificer, out);
                }
                out.push(SimEvent::Impact {
                    body: BodyId(b.id),
                    at: Px { x: at.0, y: at.1 },
                    mat: self.cell_mat(at.0, at.1).unwrap_or(MatId::AIR),
                });
                let mut hit_mask = 0u16;
                if let Some(wi) = artificer {
                    let wid = self.state.artificers[wi].id;
                    if wid < 16 {
                        hit_mask |= 1u16 << wid;
                    }
                    self.direct_hit(b, wi, out);
                }
                if b.node.kind == DeliveryKind::Construct(ConstructShape::Pillar) {
                    let anchor = if artificer.is_some() { at } else { free };
                    return self.start_pillar(b, anchor, hit_mask, out);
                }
                self.detonate(b, free, artificer.is_none(), out);
                let fire = !matches!(b.node.trigger, Some(TriggerKind::OnBounce))
                    || b.bounce_triggers == 0;
                if fire {
                    let dir = self.impact_direction(b, free, artificer);
                    self.fire_child(b, free.0, free.1, dir, out);
                }
                false
            }
            Step::Apex => {
                let p = b.px();
                if b.node.kind == DeliveryKind::Construct(ConstructShape::Pillar) {
                    return self.start_pillar(b, p, 0, out);
                }
                self.detonate(b, p, false, out);
                self.fire_child(b, p.0, p.1, (0, Q14), out);
                false
            }
            Step::Fuse | Step::Expired => {
                let p = b.px();
                if b.node.kind == DeliveryKind::Construct(ConstructShape::Pillar) {
                    return self.start_pillar(b, p, 0, out);
                }
                self.detonate(b, p, false, out);
                let fire = !matches!(b.node.trigger, Some(TriggerKind::OnBounce))
                    || b.bounce_triggers == 0;
                if fire {
                    // A body resting on its fuse fires away from the surface it lies on.
                    let dir = if b.vx == 0 && b.vy == 0 {
                        self.outward(p.0, p.1, (0, 0))
                    } else {
                        (b.vx, b.vy)
                    };
                    self.fire_child(b, p.0, p.1, dir, out);
                }
                false
            }
        }
    }

    fn impact_direction(&self, b: &Body, free: (i32, i32), artificer: Option<usize>) -> (i32, i32) {
        match (artificer, b.node.trigger) {
            (_, Some(TriggerKind::Apex)) => (0, Q14),
            // Carry on through the player it hit, so the payload reaches them.
            (Some(_), _) => (b.vx, b.vy),
            (None, _) => self.outward(free.0, free.1, (b.vx, b.vy)),
        }
    }

    /// Direct damage and knockback (or effects) of a body hitting artificer `wi`.
    fn direct_hit(&mut self, b: &Body, wi: usize, out: &mut Vec<SimEvent>) {
        let t = self.tables.clone();
        let mut w = self.state.artificers[wi];
        let by = super::actors::seat(self.seat_byte(b.owner));
        status::hurt(
            &t,
            &mut w,
            b.node.damage,
            DamageKind::Impact,
            DamageCause::Hit,
            by,
            out,
        );
        if b.node.blast.is_none() && b.node.kind != DeliveryKind::Construct(ConstructShape::Pillar)
        {
            let imp = (i64::from(HIT_IMPULSE).saturating_mul(i64::from(b.node.impulse_pct)) / 100)
                .min(i64::from(MAX_SPEED) * 4);
            let (ux, uy) = normalise((b.vx, b.vy));
            let dvx = imp * i64::from(ux) / i64::from(Q14);
            let dvy = imp * i64::from(uy) / i64::from(Q14) - imp / 3;
            w.vx = clamp_speed(
                (i64::from(w.vx) + dvx).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED)) as i32,
            );
            w.vy = clamp_speed(
                (i64::from(w.vy) + dvy).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED)) as i32,
            );
            w.grounded = false;
        }
        if b.node.kind == DeliveryKind::Bolt && !b.node.cryo {
            status::ignite(&t, &mut w, out);
        }
        self.state.artificers[wi] = w;
    }

    /// A blast shared by so many that nothing of it is left does not go off.
    fn bursts(&self, n: &Node, blast: u8) -> bool {
        self.tables.blasts.get(usize::from(blast)).is_some_and(|b| {
            n.share <= 1 || n.blast_damage(b) > 0 || scaled_blast_radius(b, n.crater_pct) > 0
        })
    }

    /// A body's own payload where it ends: flask cells, blast, queued terrain stamps, sparks, frost.
    fn detonate(&mut self, b: &Body, (x, y): (i32, i32), terrain: bool, out: &mut Vec<SimEvent>) {
        let n = b.node;
        let key = tick_key(
            self.state.seed,
            self.state.tick,
            SALT_SPELL ^ u64::from(b.id) ^ 7,
        );
        if n.ball && (n.shatter || n.transmute.is_some()) {
            let shape = StampShape::Disc {
                cx: x,
                cy: y,
                r: scaled_radius(TRANSFORM_RADIUS, n.size_pct).min(TRANSMUTE_RADIUS_CAP),
            };
            let rule = n
                .transmute
                .map_or(StampRule::Shatter { power: 130 }, |mat| {
                    StampRule::Transmute { mat }
                });
            self.stamp(shape, rule, key);
            self.emit_stamp_event(shape, rule, out);
        }
        if n.kind == DeliveryKind::Flask
            && let Some(m) = n.mat
        {
            self.release(m, x, y, n.cells, key);
        }
        if n.kind == DeliveryKind::Transmute
            && let Some(m) = n.mat
        {
            let base_r = if n.range > 0 {
                n.range
            } else {
                TRANSMUTE_RADIUS_DEFAULT
            };
            let cap = if self
                .tables
                .modules
                .get(usize::from(n.module))
                .is_some_and(|m| m.ultimate_only)
            {
                TRANSMUTE_ULT_RADIUS_CAP
            } else {
                TRANSMUTE_RADIUS_CAP
            };
            let r = scaled_radius(base_r, n.crater_pct).min(cap);
            let shape = StampShape::Disc { cx: x, cy: y, r };
            let rule = StampRule::Transmute { mat: m };
            self.stamp(shape, rule, key);
            self.emit_stamp_event(shape, rule, out);
        }
        // A point-blank cast spark bolt fizzles at its caster's feet (no self-immolation). A
        // trigger payload (Napalm Brush's fuse, painted Gunpowder + spark_bolt) still lights
        // where it is set — even on a direct artificer hit where `terrain` is false. Gas ignition
        // also runs on direct artificer hits regardless of stage.
        if n.kind == DeliveryKind::Bolt && b.sparks > 0 {
            let clear = self.clear_of_owner(b.owner, x, y, TRAIL_GRACE_PX);
            if b.stage > 0 || (terrain && clear) {
                self.spark_burst(x, y, n.share, key);
            }
            if b.stage > 0 || !terrain || clear {
                self.gas_on_spark(x, y, self.seat_byte(b.owner));
            }
        }
        // Queue impact blast BEFORE queued terrain stamps so Boulder's knockback resolves before
        // its Fill disc is written (`terrain-flux-spec.md` §4.1).
        if let Some(blast) = n.blast.filter(|b| self.bursts(&n, *b)) {
            self.enqueue(Effect::Explode {
                x: x.clamp(0, i32::from(self.state.w) - 1) as u16, // clamped to the grid
                y: y.clamp(0, i32::from(self.state.h) - 1) as u16,
                blast,
                impulse_pct: n.impulse_pct,
                power_pct: n.power_pct,
                crater_pct: n.crater_pct,
                share: (n.ray, n.share),
                by: self.seat_byte(b.owner),
                source: if n.ball && n.element.is_some_and(|m| self.info(m).explosive) {
                    BlastSource::PowderShot
                } else {
                    BlastSource::Shot
                },
            });
        }
        let gas_by = self.seat_byte(b.owner);
        self.emit_spell_gas(&n, (x, y), gas_by);
        self.place_field(b, x, y, gas_by);
        if n.ball
            && let Some(mat) = n.element
        {
            // Element volume is a cell count. The blast radius cap does not apply.
            self.release(mat, x, y, n.cells, key);
        }
        if (n.ball || n.kind == DeliveryKind::Drill)
            && let Some(mat) = n.deposit
        {
            let rule = StampRule::Fill {
                mat,
                caster_team: self.caster_team(b.owner),
            };
            let side = i32::from(stamp_side(n.size_pct));
            for row in 0..side {
                let py = y + row - side / 2;
                let bits = (n.imprint >> (8 * (row * 8 / side))) as u8;
                if bits == 0 {
                    continue;
                }
                for col in 0..side {
                    let px = x + col - side / 2;
                    if bits & (1 << (col * 8 / side)) != 0 && self.on_grid(px, py) {
                        self.apply_stamp_cell(px as u16, py as u16, rule, 0, key);
                    }
                }
            }
            self.emit_stamp_event(
                StampShape::Disc {
                    cx: x,
                    cy: y,
                    r: (side / 2) as u16,
                },
                rule,
                out,
            );
        }
        if n.lightning {
            if let Some(seat) = super::actors::seat(gas_by) {
                self.gas_on_arc(x, y, seat, false, out);
            }
            'contact: for px in x - 2..=x + 2 {
                for py in y - 2..=y + 2 {
                    if self.conductive_at(px, py) {
                        self.enqueue(Effect::Conduct {
                            x: px as u16,
                            y: py as u16,
                        });
                        break 'contact;
                    }
                }
            }
            self.spark_burst(x, y, n.share, key);
        }
        if let Some((radius, strength)) = n.gas_impulse {
            self.gas_impulse_radial(x, y, radius, strength, 1800, 3200, gas_by);
            // Apex wind-cannon blast: directly launch nearby Artificers (Rule 12!) so the gale
            // sends targets flying across the arena instead of dissipating in fluid projection.
            let gale_r = i32::from(radius) * 9;
            let gale_r2 = gale_r * gale_r;
            let peak_imp = (i64::from(strength) * 2 * i64::from(n.impulse_pct) / 100)
                .clamp(0, i64::from(MAX_SPEED) * 2);
            for w in &mut self.state.artificers {
                if !w.standing() {
                    continue;
                }
                let c = w.centre();
                let dx = c.x - x;
                let dy = c.y - y;
                let d2 = dx * dx + dy * dy;
                if d2 > gale_r2 {
                    continue;
                }
                let dist = isqrt(d2 as u64) as i32;
                let fall = (gale_r - dist).max(0);
                // Keep a 35% floor near the edge so outer gale hits still visibly kick targets.
                let imp = (peak_imp * i64::from(fall * 65 / gale_r.max(1) + 35) / 100)
                    .clamp(0, i64::from(MAX_SPEED));
                let (ux, uy) = if dist > 0 {
                    normalise((dx, dy))
                } else {
                    (0, -Q14)
                };
                let dvx = imp * i64::from(ux) / i64::from(Q14);
                let dvy = imp * i64::from(uy) / i64::from(Q14) - imp * 2 / 5;
                w.vx = clamp_speed(
                    (i64::from(w.vx) + dvx).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED))
                        as i32,
                );
                w.vy = clamp_speed(
                    (i64::from(w.vy) + dvy).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED))
                        as i32,
                );
                w.grounded = false;
                w.hovering = false;
                w.reel = 0;
            }
        }
        match n.kind {
            DeliveryKind::Construct(ConstructShape::Boulder) => {
                if let Some(mat) = n.mat.filter(|m| self.tables.mat(*m).is_some()) {
                    let r = scaled_radius(n.range.max(1), n.crater_pct).min(BOULDER_RADIUS_CAP);
                    let caster_team = self.caster_team(b.owner);
                    self.enqueue(Effect::Stamp {
                        shape: StampShape::Disc { cx: x, cy: y, r },
                        rule: StampRule::Fill { mat, caster_team },
                        salt: b.id,
                    });
                }
            }
            DeliveryKind::Construct(ConstructShape::Dome) => {
                if let Some(mat) = n.mat.filter(|m| self.tables.mat(*m).is_some()) {
                    let r_outer =
                        scaled_radius(n.range.max(1), n.crater_pct).clamp(1, DOME_RADIUS_CAP);
                    let thickness = scaled_radius(n.width.max(1), n.crater_pct).clamp(1, r_outer);
                    let caster_team = self.caster_team(b.owner);
                    self.enqueue(Effect::Stamp {
                        shape: StampShape::Ring {
                            cx: x,
                            cy: y,
                            r_outer,
                            thickness,
                        },
                        rule: StampRule::Fill { mat, caster_team },
                        salt: b.id,
                    });
                }
            }
            DeliveryKind::Fault => {
                let len = (u32::from(n.range.max(1)).saturating_mul(u32::from(n.crater_pct)) / 100)
                    .clamp(1, u32::from(FAULT_RANGE_CAP)) as u16;
                let width = scaled_radius(n.width.max(1), n.crater_pct).clamp(1, FAULT_WIDTH_CAP);
                self.enqueue(Effect::Stamp {
                    shape: StampShape::FaultColumn {
                        cx: x,
                        y_top: y,
                        len,
                        width,
                    },
                    rule: StampRule::Shatter { power: n.power },
                    salt: b.id,
                });
            }
            _ => {}
        }
        if n.cryo {
            let plain = n.part(CRYO_RADIUS);
            let r = n
                .blast
                .and_then(|bl| self.tables.blasts.get(usize::from(bl)))
                .map_or(plain, |bp| {
                    scaled_blast_radius(bp, n.crater_pct).clamp(plain, 16.max(plain))
                });
            self.freeze(x, y, r, n.share, out);
        }
    }

    /// Converts an arrived `Construct(Pillar)` body into a growing `Mode::Pillar` column
    /// (`terrain-flux-spec.md` §4.1): roots down ≤ 16 px to the floor and rises 6 px/tick.
    fn start_pillar(
        &mut self,
        b: &mut Body,
        (ax, ay): (i32, i32),
        damaged: u16,
        out: &mut Vec<SimEvent>,
    ) -> bool {
        let Some(mat) = b.node.mat.filter(|m| self.tables.mat(*m).is_some()) else {
            return false;
        };
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        let width =
            scaled_radius(b.node.width.max(1), b.node.crater_pct).clamp(1, PILLAR_WIDTH_CAP) as u8;
        let height = (u32::from(b.node.range.max(1)).saturating_mul(u32::from(b.node.crater_pct))
            / 100)
            .clamp(1, u32::from(PILLAR_HEIGHT_CAP)) as u16;
        let x0 = (ax - i32::from(width) / 2).clamp(0, (gw - i32::from(width)).max(0));
        let ay_clamped = ay.clamp(0, gh - 1);
        // Find floor row at the impact centre (rooting down at most PILLAR_ROOT_PX = 16 px).
        let find_floor = |col_x: i32| -> Option<i32> {
            for dy in 0..=PILLAR_ROOT_PX {
                let y = ay_clamped + dy;
                if y >= gh {
                    return Some(gh - 1);
                }
                if let Some(cur) = self.cell_mat(col_x, y)
                    && !self.fill_cell_open(mat, cur)
                {
                    return Some((y - 1).max(0));
                }
            }
            None
        };
        let start_y = find_floor(ax.clamp(0, gw - 1))
            .or_else(|| {
                (0..i32::from(width))
                    .filter_map(|c| find_floor(x0 + c))
                    .min()
            })
            .unwrap_or(ay_clamped);
        let target_y = (start_y - i32::from(height) + 1).max(0);
        if b.node.cryo {
            self.freeze(ax, start_y, CRYO_RADIUS, 1, out);
        }
        out.push(SimEvent::Stamp {
            kind: StampKind::Fill,
            at: Px { x: ax, y: start_y },
            to: Px { x: ax, y: target_y },
            size: u16::from(width),
            mat,
        });
        b.mode = Mode::Pillar {
            x0: x0 as i16,
            width,
            cur_y: start_y as i16,
            target_y: target_y as i16,
            blocked: 0,
            rooted: false,
            damaged,
        };
        b.x = (ax << 8) | 0x80;
        b.y = (start_y << 8) | 0x80;
        b.vx = 0;
        b.vy = 0;
        true
    }

    /// Advances one tick of a growing `Mode::Pillar` column (`PILLAR_RISE_PX = 6` px/tick):
    /// carries riders upward, stops cleanly on ceiling contact, roots each column down ≤ 16 px on
    /// tick 1, stops individual x-columns at Solid terrain, and catapults riders with upward
    /// `impulse` when growth finishes (§4.1).
    fn step_pillar(&mut self, b: &mut Body, out: &mut Vec<SimEvent>) -> bool {
        let Mode::Pillar {
            x0,
            width,
            cur_y,
            target_y,
            mut blocked,
            mut rooted,
            mut damaged,
        } = b.mode
        else {
            return false;
        };
        let Some(mat) = b.node.mat.filter(|m| self.tables.mat(*m).is_some()) else {
            return false;
        };
        b.age = b.age.saturating_add(1);
        let x0_i = i32::from(x0);
        let w_i = i32::from(width);
        let cur_y_i = i32::from(cur_y);
        let target_y_i = i32::from(target_y);
        let desired_top = (cur_y_i - PILLAR_RISE_PX + 1).max(target_y_i);
        let caster_team = self.caster_team(b.owner);
        let mat_keep_out = self.info(mat).keep_out;
        let w_px = i32::from(ARTIFICER_W);
        let h_px = i32::from(ARTIFICER_H);

        // 1. Identify riders standing in the pillar's footprint and lift them 1 px at a time
        //    BEFORE stamping so no solid cell ever traps them (INV-6).
        let mut actual_top = desired_top;
        let mut hit_ceiling = false;
        let mut rider_mask = 0u16;
        let mut riders: Vec<usize> = Vec::new();
        for i in 0..self.state.artificers.len() {
            let w = self.state.artificers[i];
            if !w.alive {
                continue;
            }
            let is_rival = caster_team.is_none_or(|t| w.team != t);
            if mat_keep_out > 0 && is_rival {
                continue;
            }
            let (px, py) = w.px();
            let horiz = px + w_px > x0_i && px < x0_i + w_i;
            let feet = py + h_px;
            // Feet resting on or near the rising front of the pillar.
            let vert =
                feet >= desired_top && py <= cur_y_i + 2 && feet <= cur_y_i + PILLAR_ROOT_PX + 2;
            if horiz && vert {
                riders.push(i);
                if w.id < 16 {
                    rider_mask |= 1u16 << w.id;
                }
            }
        }
        for &i in &riders {
            let mut w = self.state.artificers[i];
            let (px, mut py) = w.px();
            let want_py = desired_top - h_px;
            while py > want_py {
                if self.free(px, py - 1) {
                    py -= 1;
                } else {
                    hit_ceiling = true;
                    actual_top = actual_top.max(py + h_px);
                    break;
                }
            }
            w.y = py << 8;
            w.vy = 0;
            w.fall_top = py;
            w.grounded = true;
            w.stuck = 0;
            self.state.artificers[i] = w;
        }
        // If one rider hit a lower ceiling, clamp every other rider to the same actual_top? No,
        // each rider already stands free at `py <= actual_top - h_px`; clamping `actual_top` only
        // ensures no solid cell is stamped above the lowest ceiling-stopped rider's feet.

        let key = tick_key(
            self.state.seed,
            self.state.tick,
            SALT_SPELL ^ u64::from(b.id) ^ 0x50,
        );
        let rule = StampRule::Fill { mat, caster_team };

        // 2. Tick 1: root each x-column down at most 16 px to the first closed cell.
        if !rooted {
            let gh = i32::from(self.state.h);
            for c in 0..w_i {
                let x = x0_i + c;
                if x < 0 || x >= i32::from(self.state.w) {
                    continue;
                }
                for dy in 1..=PILLAR_ROOT_PX {
                    let y = cur_y_i + dy;
                    if y >= gh {
                        break;
                    }
                    let cur = self.state.cells[self.idx(x as u16, y as u16)].mat;
                    if !self.fill_cell_open(mat, cur) {
                        break;
                    }
                    self.apply_stamp_cell(x as u16, y as u16, rule, rider_mask, key);
                }
            }
            rooted = true;
        }

        // 3. Grow bottom-up from `cur_y_i` to `actual_top`, stopping each x-column on Solid.
        if actual_top <= cur_y_i {
            for c in 0..w_i.min(64) {
                let bit = 1u64 << (c as u32);
                if (blocked & bit) != 0 {
                    continue;
                }
                let x = x0_i + c;
                if x < 0 || x >= i32::from(self.state.w) {
                    blocked |= bit;
                    continue;
                }
                for y in (actual_top..=cur_y_i).rev() {
                    if y < 0 || y >= i32::from(self.state.h) {
                        blocked |= bit;
                        break;
                    }
                    let cur = self.state.cells[self.idx(x as u16, y as u16)].mat;
                    if self.info(cur).phase == Phase::Solid {
                        blocked |= bit;
                        break;
                    }
                    self.apply_stamp_cell(x as u16, y as u16, rule, rider_mask, key);
                }
            }
        }

        let all_mask = if width >= 64 {
            u64::MAX
        } else {
            (1u64 << u32::from(width)) - 1
        };
        let done = hit_ceiling || actual_top <= target_y_i || (blocked & all_mask) == all_mask;
        let next_cur_y = actual_top - 1;
        b.x = ((x0_i + w_i / 2) << 8) | 0x80;
        b.y = (actual_top.max(0) << 8) | 0x80;

        if done {
            // Apply upward launch impulse (and pillar damage to enemies not already hit directly).
            let t = self.tables.clone();
            let by = super::actors::seat(self.seat_byte(b.owner));
            let imp = (i64::from(b.node.impulse).saturating_mul(i64::from(b.node.impulse_pct))
                / 100)
                .min(i64::from(MAX_SPEED)) as i32;
            for i in 0..self.state.artificers.len() {
                let mut w = self.state.artificers[i];
                if !w.alive {
                    continue;
                }
                let (px, py) = w.px();
                let in_mask = w.id < 16 && (rider_mask & (1u16 << w.id)) != 0;
                let on_top = px + w_px > x0_i
                    && px < x0_i + w_i
                    && py + h_px >= actual_top - 3
                    && py + h_px <= actual_top + 4;
                if in_mask || on_top {
                    if imp > 0 {
                        w.vy = clamp_speed(w.vy.min(0) - imp);
                        w.grounded = false;
                        w.reel = 0;
                    }
                    if b.node.damage > 0
                        && w.id != b.owner
                        && (w.id >= 16 || (damaged & (1u16 << w.id)) == 0)
                    {
                        if w.id < 16 {
                            damaged |= 1u16 << w.id;
                        }
                        status::hurt(
                            &t,
                            &mut w,
                            b.node.damage,
                            DamageKind::Impact,
                            DamageCause::Hit,
                            by,
                            out,
                        );
                    }
                    self.state.artificers[i] = w;
                }
            }
            let fire =
                !matches!(b.node.trigger, Some(TriggerKind::OnBounce)) || b.bounce_triggers == 0;
            if fire {
                self.fire_child(b, x0_i + w_i / 2, (actual_top - 1).max(0), (0, -Q14), out);
            }
            return false;
        }

        b.mode = Mode::Pillar {
            x0,
            width,
            cur_y: next_cur_y as i16,
            target_y,
            blocked,
            rooted,
            damaged,
        };
        true
    }

    /// The direction away from terrain around `(x, y)`: minus the sum of offsets to blocking
    /// cells in the 5×5 box; the reverse of `v` when the box is open (or balanced).
    fn outward(&self, x: i32, y: i32, v: (Fx, Fx)) -> (i32, i32) {
        let (mut sx, mut sy) = (0, 0);
        for dy in -2..=2 {
            for dx in -2..=2 {
                if self.blocks(x + dx, y + dy) {
                    sx += dx;
                    sy += dy;
                }
            }
        }
        if sx == 0 && sy == 0 {
            if v == (0, 0) { (0, -Q14) } else { (-v.0, -v.1) }
        } else {
            (-sx, -sy)
        }
    }

    // -------------------------------------------------------------------- mines, brushes

    fn step_mine(&mut self, b: &mut Body, out: &mut Vec<SimEvent>) -> bool {
        b.age = b.age.saturating_add(1);
        // Terrain blasted away underneath: fall again.
        if !self.has_hold(b) {
            b.mode = Mode::Fly;
            return true;
        }
        self.check_near(b, None, out)
    }

    /// Whether there is something firm around `b` that it can lie on or stick to.
    fn has_hold(&self, b: &Body) -> bool {
        let (x, y) = b.px();
        (-1..=1).any(|dy| (-1..=1).any(|dx| self.blocks(x + dx, y + dy)))
    }

    fn near_armed(&self, b: &Body) -> bool {
        if self.state.turn.phase == crate::TurnPhase::Sandbox {
            b.age >= MINE_ARM_TICKS
        } else {
            self.state.turn.turn != b.turn
        }
    }

    fn check_near(&mut self, b: &Body, host: Option<u8>, out: &mut Vec<SimEvent>) -> bool {
        let (x, y) = b.px();
        if !self.near_armed(b) {
            return true;
        }
        let r = i64::from(b.node.range.max(1));
        let victim = self.state.artificers.iter().position(|w| {
            let c = w.centre();
            let dx = i64::from(c.x) - i64::from(x);
            let dy = i64::from(c.y) - i64::from(y);
            Some(w.id) != host && w.standing() && dx * dx + dy * dy <= r * r
        });
        let Some(wi) = victim else {
            return true;
        };
        out.push(SimEvent::Impact {
            body: BodyId(b.id),
            at: Px { x, y },
            mat: MatId::AIR,
        });
        self.direct_hit(b, wi, out);
        self.detonate(b, (x, y), false, out);
        let fire = !matches!(b.node.trigger, Some(TriggerKind::OnBounce)) || b.bounce_triggers == 0;
        if fire {
            let dir = self.outward(x, y, (0, 0));
            self.fire_child(b, x, y, dir, out);
        }
        false
    }

    /// One tick of a Material Brush stream: about `cells / 42` cells two thick along the line
    /// from the launch origin `(b.ox, b.oy)` in the launch direction `(b.dx, b.dy)` (locked at
    /// launch so retreating does not drag the nozzle onto the caster and multi-copy fans hold
    /// their spread, Q4-5); the head advances a pixel per two cells and piles up on terrain.
    fn step_brush(&mut self, b: &mut Body, left: u8, out: &mut Vec<SimEvent>) -> bool {
        b.age = b.age.saturating_add(1);
        let root = b.stage == 0;
        if b.node.mat.is_none()
            && let Some(gas) = b.node.gas_emit
        {
            let anchor = spell_profile!(self, plume_ns, self.step_gas_brush(b, left, gas, out));
            return self.finish_brush_tick(b, left, anchor, None, out);
        }
        let Some(mat) = b.node.mat.filter(|m| self.tables.mat(*m).is_some()) else {
            return false;
        };
        if self.tables.modules[usize::from(b.node.module)].id == "liquid" {
            return spell_profile!(self, jet_ns, self.step_liquid(b, left, mat, out));
        }
        let thickness = 2;
        let total = u32::from(b.node.cells);
        let k = u32::from(BRUSH_TICKS - left.min(BRUSH_TICKS));
        let n = total * (k + 1) / u32::from(BRUSH_TICKS) - total * k / u32::from(BRUSH_TICKS);
        let (dx, dy) = (i32::from(b.dx), i32::from(b.dy));
        let (ox, oy) = (i32::from(b.ox), i32::from(b.oy));
        let key = tick_key(
            self.state.seed,
            self.state.tick,
            SALT_SPELL ^ u64::from(b.id) ^ 3,
        );
        let solid = matches!(self.info(mat).phase, Phase::Solid | Phase::Powder);
        // Keep root liquid brushes clear of the caster so downward Acid/Lava geysers do not
        // splash back onto the caster's toes.
        let avoid_owner = if root && self.info(mat).phase == Phase::Liquid {
            Some((b.owner, 10))
        } else {
            None
        };
        // A root stream starts clear of its caster unless PhaseStep already shifted its origin.
        let start = if root && b.node.phase_step == 0 {
            BRUSH_START
        } else {
            0
        };
        let point = |head: i32| {
            let d = start + head;
            (ox + dx * d / Q14, oy + dy * d / Q14)
        };
        for _ in 0..n {
            let s = i32::from(b.placed % thickness) - i32::from((thickness - 1) / 2);
            if b.placed.is_multiple_of(thickness) && b.placed > 0 {
                let next = point(i32::from(b.head) + 1);
                if !self.blocks(next.0, next.1) && self.on_grid(next.0, next.1) {
                    b.head += 1;
                }
            }
            let (hx, hy) = point(i32::from(b.head));
            // Perpendicular offset: (-dy, dx).
            let (px, py) = (hx + (-dy * s) / Q14, hy + (dx * s) / Q14);
            let placed = if avoid_owner.is_some_and(|(o, g)| !self.clear_of_owner(o, px, py, g)) {
                false
            } else {
                self.place_near(mat, px, py, solid, avoid_owner, cell_rng(key, b.placed, 0))
            };
            b.placed = b.placed.saturating_add(1);
            if !placed {
                continue;
            }
            if !b.hit
                && let Some(wi) = self
                    .state
                    .artificers
                    .iter()
                    .position(|w| w.alive && w.id != b.owner && w.contains(hx, hy))
            {
                b.hit = true;
                let t = self.tables.clone();
                let mut w = self.state.artificers[wi];
                let by = super::actors::seat(self.seat_byte(b.owner));
                status::hurt(
                    &t,
                    &mut w,
                    b.node.damage,
                    DamageKind::Impact,
                    DamageCause::Hit,
                    by,
                    out,
                );
                self.state.artificers[wi] = w;
            }
        }
        let (hx, hy) = point(i32::from(b.head));
        self.finish_brush_tick(b, left, (hx, hy), None, out)
    }

    fn finish_brush_tick(
        &mut self,
        b: &mut Body,
        left: u8,
        (hx, hy): (i32, i32),
        contact: Option<PreviewHit>,
        out: &mut Vec<SimEvent>,
    ) -> bool {
        self.travel_stream(b);
        if left == 1 {
            self.arrive_warp(b, (hx, hy), contact.is_some_and(blocks_warp));
        }
        self.pulse_segment(b, b.px(), (hx, hy), out);
        b.x = (hx << 8) | 0x80;
        b.y = (hy << 8) | 0x80;
        if left > 1 {
            self.check_stream_fuse(b, out);
            b.mode = Mode::Brush { left: left - 1 };
            return true;
        }
        if self.tables.modules[usize::from(b.node.module)].id == "liquid" {
            self.detonate(b, (hx, hy), false, out);
        }
        self.arm_stream(b);
        // The stream is spent.
        match b.node.trigger {
            Some(TriggerKind::Timer { ticks }) if b.age < ticks => {
                b.mode = Mode::Marker;
                true
            }
            Some(_) => {
                self.fire_child(b, hx, hy, (i32::from(b.dx), i32::from(b.dy)), out);
                false
            }
            None => false,
        }
    }

    /// A gas brush channels from the cast position for the same duration as a material
    /// brush. Trace from the origin (including the nozzle gap) just like the preview.
    fn step_gas_brush(
        &mut self,
        b: &mut Body,
        left: u8,
        gas: (crate::tables::GasSpecies, u16, u8),
        out: &mut Vec<SimEvent>,
    ) -> (i32, i32) {
        let dir = (i32::from(b.dx), i32::from(b.dy));
        let origin = (i32::from(b.ox), i32::from(b.oy));
        let speed = b.node.range.div_ceil(u16::from(BRUSH_TICKS)).max(10);
        let reach = b.node.range.min(b.age.saturating_mul(speed));
        let (end, hit) = self.ray(origin, dir, reach, b.owner, None);
        let by = self.seat_byte(b.owner);
        let from = gas_nozzle(origin, end, dir, b.stage, (b.node.phase_step, b.node.share));
        let mut infusion = self.cloud_effect(&b.node);
        if b.node.watches_cloud() || b.node.carry {
            infusion.track(b.id, super::gas::Vapor::for_node(&b.node, gas.0));
        }
        self.ensure_gas().inject_gas_stream(
            (
                super::gas::Vapor::for_node(&b.node, gas.0),
                gas.1,
                gas.2,
                b.node.size_pct,
                b.node.share,
            ),
            from,
            end,
            dir,
            (by, infusion),
            b.age,
        );
        // Trail follows the moving tip. A fire trail lights a volatile plume.
        if let Some(mat) = b.node.trail
            && b.age
                .is_multiple_of(TRAIL_CADENCE.saturating_mul(b.node.share))
            && self.on_grid(end.0, end.1)
            && (b.stage > 0 || self.clear_of_owner(b.owner, end.0, end.1, TRAIL_GRACE_PX))
        {
            let key = tick_key(
                self.state.seed,
                self.state.tick,
                SALT_SPELL ^ u64::from(b.id),
            );
            self.apply_stamp_cell(
                end.0 as u16,
                end.1 as u16,
                StampRule::Fill {
                    mat,
                    caster_team: self.caster_team(b.owner),
                },
                0,
                key,
            );
            if mat == self.tables.flags.burning_as {
                self.gas_on_spark(end.0, end.1, by);
            }
        }
        // The last pulse discharges the plume along its existing channel.
        // Only finish_brush_tick can start the next stage, even on a fork.
        if left == 1 {
            // Warp lands at the real nozzle tip. A trailing trigger can
            // independently stay in the heart of the cloud.
            self.arrive_warp(b, end, hit.is_some_and(blocks_warp));
            if b.node.lightning {
                let o = Origin {
                    owner: b.owner,
                    ray: b.node.ray,
                    journey: b.journey,
                    book: b.book,
                    slot: b.slot,
                    x: origin.0,
                    y: origin.1,
                    motion: (0, 0),
                };
                let arc = Node {
                    range: reach,
                    trigger: None,
                    cryo: false,
                    ..b.node
                };
                self.arc(&o, b.stage, &arc, dir, true, out);
            }
            if let Some(blast) = b.node.blast.filter(|id| self.bursts(&b.node, *id))
                && self.on_grid(end.0, end.1)
            {
                self.enqueue(Effect::Explode {
                    x: end.0 as u16,
                    y: end.1 as u16,
                    blast,
                    by,
                    impulse_pct: b.node.impulse_pct,
                    power_pct: b.node.power_pct,
                    crater_pct: b.node.crater_pct,
                    share: (b.node.ray, b.node.share),
                    source: BlastSource::Shot,
                });
            }
            self.place_field(b, end.0, end.1, by);
        }
        if b.node.cryo && (left.is_multiple_of(8) || left == 1) {
            self.freeze(
                end.0,
                end.1,
                b.node.part(PLUME_CRYO_RADIUS),
                b.node.share,
                out,
            );
        }
        if !b.node.neutral_gas
            && !b.hit
            && let Some(PreviewHit::Artificer(id)) = hit
            && let Some(wi) = self.artificer_index(id.0)
        {
            b.hit = true;
            let w = &mut self.state.artificers[wi];
            status::hurt(
                &self.tables,
                w,
                b.node.damage,
                DamageKind::Impact,
                DamageCause::Hit,
                super::actors::seat(by),
                out,
            );
            let push = 180 * i32::from(b.node.force_pct) / 100;
            w.vx = clamp_speed(w.vx + dir.0 * push / Q14);
            w.vy = clamp_speed(w.vy + dir.1 * push / Q14 - i32::from(b.node.part(40)));
            w.grounded = false;
        }
        if b.node.pulse {
            return end;
        }
        // Leave the trigger in the heart of the stream.
        ((from.0 + end.0) / 2, (from.1 + end.1) / 2)
    }

    /// Frees a stroke from the side table when its `Mode::Pen` body finishes.
    fn free_stroke(&mut self, id: u32) {
        if let Some(pos) = self.state.strokes.iter().position(|s| s.id == id) {
            self.state.strokes.remove(pos);
        }
    }

    /// Advances one tick of a `Mode::Pen` body (`terrain-flux-spec.md` §5.3): walks `speed` px
    /// (up to 12 px/tick) along the planned Bresenham path, stamping hole-free `Fill` discs of
    /// `radius` (with unified INV-6 + rival `keep_out` guard). At the end point, applies `cryo`
    /// once and fires any trigger along the last segment (or parks as `Mode::Marker` for a
    /// `Timer` fuse).
    fn step_pen(&mut self, b: &mut Body, out: &mut Vec<SimEvent>) -> bool {
        let Mode::Pen { cursor, radius } = b.mode else {
            return false;
        };
        let Some(mat) = b.node.mat.filter(|m| self.tables.mat(*m).is_some()) else {
            self.free_stroke(b.id);
            return false;
        };
        let Some(sidx) = self.state.strokes.iter().position(|s| s.id == b.id) else {
            return false;
        };
        b.age = b.age.saturating_add(1);
        let speed_px = usize::try_from((b.node.speed >> 8).clamp(1, 12)).unwrap_or(12);
        let start = usize::from(cursor);
        let total = self.state.strokes[sidx].pts.len();
        let end = (start + speed_px).min(total);

        let mut batch = [(0u16, 0u16); 12];
        let mut count = 0usize;
        if start < end {
            for &pt in &self.state.strokes[sidx].pts[start..end] {
                batch[count] = pt;
                count += 1;
            }
        }

        let caster_team = self.caster_team(b.owner);
        let rule = if let Some(mat) = b.node.transmute {
            StampRule::Transmute { mat }
        } else if b.node.shatter {
            StampRule::Shatter { power: 130 }
        } else if b.node.erode {
            StampRule::Erase { power: 130 }
        } else {
            StampRule::Fill { mat, caster_team }
        };
        let key = tick_key(
            self.state.seed,
            self.state.tick,
            SALT_SPELL ^ u64::from(b.id) ^ 0x504E,
        );
        self.dash_stroke(b, &batch[..count], end == total);
        self.stamp_stroke(&batch[..count], radius, rule, key);
        // Trail carries its own ink along the lower edge. In a digging
        // stroke put it just inside the tunnel so it can fall into the cut.
        if let Some(ink) = b.node.trail
            && self.tables.modules[usize::from(b.node.module)].id == "brush"
        {
            let dy = if matches!(rule, StampRule::Fill { .. }) {
                i32::from(radius) + 1
            } else {
                i32::from(radius) - 1
            };
            for &(px, py) in &batch[..count] {
                let y = i32::from(py) + dy;
                if self.on_grid(i32::from(px), y) {
                    self.apply_stamp_cell(
                        px,
                        y as u16,
                        StampRule::Fill {
                            mat: ink,
                            caster_team,
                        },
                        0,
                        key,
                    );
                }
            }
        }
        if count > 0 {
            let last = batch[count - 1];
            b.x = (i32::from(last.0) << 8) | 0x80;
            b.y = (i32::from(last.1) << 8) | 0x80;
        }

        if b.node.pulse {
            for index in start.max(1)..end {
                let to_xy = |(x, y): (u16, u16)| (i32::from(x), i32::from(y));
                let points = &self.state.strokes[sidx].pts;
                self.pulse_segment(b, to_xy(points[index - 1]), to_xy(points[index]), out);
            }
        }
        if end < total {
            self.check_stream_fuse(b, out);
            b.mode = Mode::Pen {
                cursor: end as u16, // <= STROKE_MAX_INK + 1 (601)
                radius,
            };
            return true;
        }

        self.arrive_warp(b, b.px(), false);
        self.arm_wire(b, sidx, radius);
        self.free_stroke(b.id);
        let (end_x, end_y) = b.px();
        if self.tables.modules[usize::from(b.node.module)].id == "brush" {
            self.detonate(b, (end_x, end_y), false, out);
        } else if b.node.cryo {
            self.freeze(end_x, end_y, b.node.part(CRYO_RADIUS), b.node.share, out);
        }
        match b.node.trigger {
            Some(TriggerKind::Timer { ticks }) if b.age < ticks => {
                b.mode = Mode::Marker;
                true
            }
            Some(TriggerKind::Apex) => {
                self.fire_child(b, end_x, end_y, (0, Q14), out);
                false
            }
            Some(_) => {
                let dir = if b.dx != 0 || b.dy != 0 {
                    (i32::from(b.dx), i32::from(b.dy))
                } else {
                    (Q14, 0)
                };
                self.fire_child(b, end_x, end_y, dir, out);
                false
            }
            None => false,
        }
    }

    // -------------------------------------------------------------------- cell writes

    /// Puts one cell of `mat` at `(x, y)` or the nearest open cell around it (Chebyshev rings,
    /// fixed order). Open: `Air`, or any gas when `mat` is not one. Solid and powder cells
    /// avoid artificer hitboxes; optional `avoid_owner` keeps root liquid brushes clear of the
    /// caster's hitbox. Returns whether a cell was placed.
    pub(super) fn place_near(
        &mut self,
        mat: MatId,
        x: i32,
        y: i32,
        solid: bool,
        avoid_owner: Option<(u8, i32)>,
        r: u64,
    ) -> bool {
        macro_rules! try_cell {
            ($dx:expr, $dy:expr) => {{
                let (xx, yy) = (x + $dx, y + $dy);
                if !avoid_owner.is_some_and(|(o, g)| !self.clear_of_owner(o, xx, yy, g))
                    && self.open_for(mat, xx, yy, solid)
                {
                    let c = self.new_cell(mat, r);
                    self.put(xx as u16, yy as u16, c); // on the grid (open_for)
                    return true;
                }
            }};
        }
        for ring in 0..=8i32 {
            if ring == 0 {
                try_cell!(0, 0);
                continue;
            }
            for dx in -ring..=ring {
                try_cell!(dx, -ring);
            }
            for dy in (-ring + 1)..ring {
                try_cell!(-ring, dy);
                try_cell!(ring, dy);
            }
            for dx in -ring..=ring {
                try_cell!(dx, ring);
            }
        }
        false
    }

    #[inline]
    pub(super) fn open_for(&self, mat: MatId, x: i32, y: i32, solid: bool) -> bool {
        let Some(m) = self.cell_mat(x, y) else {
            return false;
        };
        let open = if m == MatId::AIR {
            true
        } else {
            let mp = self.mats[usize::from(m.0)].phase;
            let matp = self.mats[usize::from(mat.0)].phase;
            mp == Phase::Gas && matp != Phase::Gas && m != mat
        };
        if !open {
            return false;
        }
        !(solid
            && self
                .state
                .artificers
                .iter()
                .any(|w| w.alive && w.contains(x, y)))
    }

    /// Releases up to `n` cells of `mat` round `(x, y)` (a shattered flask), nearest first.
    pub(super) fn release(&mut self, mat: MatId, x: i32, y: i32, n: u16, key: u64) {
        if self.tables.mat(mat).is_none() {
            return;
        }
        let solid = matches!(self.info(mat).phase, Phase::Solid | Phase::Powder);
        let mut left = n;
        self.flood.clear();
        macro_rules! try_cell {
            ($dx:expr, $dy:expr, $ring:expr) => {{
                let dx = $dx;
                let dy = $dy;
                let ring = $ring;
                if dx * dx + dy * dy <= ring * ring + ring {
                    if left == 0 {
                        return;
                    }
                    let (xx, yy) = (x + dx, y + dy);
                    if self.open_for(mat, xx, yy, solid) {
                        let c = self.new_cell(mat, cell_rng(key, xx as u16, yy as u16));
                        self.put(xx as u16, yy as u16, c); // on the grid (open_for)
                        self.flood.push((xx as u16, yy as u16));
                        left -= 1;
                    }
                }
            }};
        }
        for ring in 0..=SPLASH_RADIUS {
            if ring == 0 {
                try_cell!(0, 0, 0);
                continue;
            }
            for dx in -ring..=ring {
                try_cell!(dx, -ring, ring);
            }
            for dy in (-ring + 1)..ring {
                try_cell!(-ring, dy, ring);
                try_cell!(ring, dy, ring);
            }
            for dx in -ring..=ring {
                try_cell!(dx, ring, ring);
            }
        }
        // The old splash visits only a few cells per ring. The open
        // neighbours of each deposited cell form a bounded continuation.
        // Writing the material marks a cell visited. At most four checks
        // per delivered cell, including on a completely full map.
        let mut next = 0;
        while left > 0 && next < self.flood.len() {
            let (cx, cy) = self.flood[next];
            next += 1;
            for (dx, dy) in [(0, -1), (-1, 0), (1, 0), (0, 1)] {
                let (xx, yy) = (i32::from(cx) + dx, i32::from(cy) + dy);
                if self.open_for(mat, xx, yy, solid) {
                    let cell = self.new_cell(mat, cell_rng(key, xx as u16, yy as u16));
                    self.put(xx as u16, yy as u16, cell);
                    self.flood.push((xx as u16, yy as u16));
                    left -= 1;
                    if left == 0 {
                        break;
                    }
                }
            }
        }
    }

    /// Sets `(x, y)` alight: a burnable cell gets `BURNING`, an air or gas cell becomes flame.
    fn ignite_cell(&mut self, x: i32, y: i32, r: u64) {
        let Some(m) = self.cell_mat(x, y) else {
            return;
        };
        let (xx, yy) = (x as u16, y as u16); // on the grid (cell_mat)
        let t = self.tables.clone();
        let mut c = self.state.cells[self.idx(xx, yy)];
        if self.info(m).burn.is_some() {
            self.apply_flag(&t, &mut c, FlagOp::Set(CellFlags::BURNING), r);
            self.put(xx, yy, c);
        } else if (m == MatId::AIR || self.info(m).phase == Phase::Gas || self.info(m).explosive)
            && t.flags.burning_as != MatId::AIR
        {
            let fire = self.new_cell(t.flags.burning_as, r);
            self.put(xx, yy, fire);
        }
    }

    /// A spark bolt's impact: up to [`SPARKS`] cells alight round `(x, y)`, nearest first
    /// (burnable cells before open air/flammable fluids so sparks touch the impacted surface —
    /// including explosives like Gunpowder — rather than floating off from `dy = -2`).
    fn spark_burst(&mut self, x: i32, y: i32, share: u16, key: u64) {
        let mut left = u16::from(SPARKS) / share.max(1);
        for pass in 0..2 {
            for ring in 0..=2i32 {
                for dy in -ring..=ring {
                    for dx in -ring..=ring {
                        if dx.abs().max(dy.abs()) != ring {
                            continue;
                        }
                        if left == 0 {
                            return;
                        }
                        let (xx, yy) = (x + dx, y + dy);
                        let Some(m) = self.cell_mat(xx, yy) else {
                            continue;
                        };
                        let burns = (self.info(m).burn.is_some()
                            && !self.state.cells[self.idx(xx as u16, yy as u16)]
                                .flags
                                .contains(CellFlags::BURNING))
                            || self.info(m).explosive;
                        let fits = if pass == 0 {
                            burns
                        } else {
                            m == MatId::AIR || self.flammable_fluid(m)
                        };
                        if fits {
                            self.ignite_cell(xx, yy, cell_rng(key, xx as u16, yy as u16));
                            left -= 1;
                        }
                    }
                }
            }
        }
    }

    /// What cold turns each liquid into: the solid that melts into it, and for a hot liquid what water
    /// quenches it to (Water → Ice, Lava → Stone). Derived from the reaction table.
    fn frozen_forms(&self) -> [Option<MatId>; 64] {
        let t = &self.tables;
        let fire = t.flags.burning_as;
        let n = t.materials.len().min(64);
        let mut to = [None::<MatId>; 64];
        for (i, p) in t.materials.iter().enumerate().take(n) {
            let s = MatId(i as u8); // < 64
            if p.phase == Phase::Solid
                && let Some(rule) = t.reactions.get(s, fire)
                && let Some(crate::tables::ReactionProduct::Pixel(l)) = rule.a_becomes
                && self.info(l).phase == Phase::Liquid
            {
                to[usize::from(l.0) & 63] = Some(s);
            }
        }
        for (i, p) in t.materials.iter().enumerate().take(n) {
            let l = MatId(i as u8); // < 64
            if p.phase != Phase::Liquid || to[i].is_some() {
                continue;
            }
            let melts = to;
            for (j, f) in melts.iter().enumerate().take(n) {
                if f.is_none() {
                    continue;
                }
                if let Some(rule) = t.reactions.get(l, MatId(j as u8))
                    && let Some(crate::tables::ReactionProduct::Pixel(s)) = rule.a_becomes
                    && self.info(s).phase == Phase::Solid
                {
                    to[i] = Some(s);
                }
            }
        }
        to
    }

    /// Cryo (CD §3.3): within `r`, liquids freeze into the solid that melts into them, hot
    /// liquids quench into what water turns them into (Water → Ice, Lava → Stone), flames go
    /// out, and artificers are Chilled ([`Sim::frozen_forms`]).
    fn freeze(&mut self, x: i32, y: i32, r: u16, share: u16, out: &mut Vec<SimEvent>) {
        if r == 0 {
            return;
        }
        let share = share.max(1);
        let chill = (100 / share) as u8; // <= 100
        self.gas_on_cryo(x, y, i32::from(r));
        let t = self.tables.clone();
        let fire = t.flags.burning_as;
        let to = self.frozen_forms();
        let r = i32::from(r);
        let key = tick_key(self.state.seed, self.state.tick, SALT_SPELL ^ 0xC0);
        for dy in -r..=r {
            for dx in -r..=r {
                let (xx, yy) = (x + dx, y + dy);
                if dx * dx + dy * dy > r * r {
                    continue;
                }
                let Some(m) = self.cell_mat(xx, yy) else {
                    continue;
                };
                let (ux, uy) = (xx as u16, yy as u16); // on the grid (cell_mat)
                let mut c = self.state.cells[self.idx(ux, uy)];
                let rr = cell_rng(key, ux, uy);
                if let Some(s) = to[usize::from(m.0) & 63] {
                    let fresh = self.new_cell(s, rr);
                    self.put(ux, uy, fresh);
                } else if m == fire && fire != MatId::AIR {
                    let air = self.new_cell(MatId::AIR, rr);
                    self.put(ux, uy, air);
                } else if c.flags.contains(CellFlags::BURNING) {
                    c.flags.remove(CellFlags::BURNING);
                    c.aux = 0;
                    self.put(ux, uy, c);
                }
            }
        }
        let before: Vec<[u8; crate::STATUS_KINDS]> =
            self.state.artificers.iter().map(|w| w.stains).collect();
        for (i, w) in self.state.artificers.iter_mut().enumerate() {
            let c = w.centre();
            if w.alive
                && (c.x - x).pow(2) + (c.y - y).pow(2)
                    <= (r + CHILL_MARGIN / i32::from(share)).pow(2)
            {
                let cold = &mut w.stains[StatusKind::Chilled as usize];
                *cold = cold.saturating_add(chill).min(100);
                w.stains[StatusKind::Burning as usize] = 0;
                status::report(&t, w, &before[i], out);
            }
        }
    }

    // -------------------------------------------------------------------- instant deliveries

    /// Traces a ray from `(x, y)` along `dir` for `range` px: the last open pixel and what
    /// stopped it (terrain, a artificer other than `owner`, the grid edge, or the range).
    /// `path` receives every pixel visited. Pure.
    fn ray(
        &self,
        (x, y): (i32, i32),
        dir: (i32, i32),
        range: u16,
        owner: u8,
        mut path: Option<&mut Vec<Px>>,
    ) -> ((i32, i32), Option<PreviewHit>) {
        let mut last = (x, y);
        for k in 1..=i32::from(range) {
            let p = (x + dir.0 * k / Q14, y + dir.1 * k / Q14);
            if !self.on_grid(p.0, p.1) {
                return (last, Some(PreviewHit::OutOfBounds));
            }
            if let Some(w) = self
                .state
                .artificers
                .iter()
                .find(|w| w.alive && w.id != owner && w.contains(p.0, p.1))
            {
                return (last, Some(PreviewHit::Artificer(ArtificerId(w.id))));
            }
            if self.blocks(p.0, p.1) {
                return (
                    last,
                    Some(PreviewHit::Terrain(
                        self.cell_mat(p.0, p.1).unwrap_or(MatId::AIR),
                    )),
                );
            }
            if let Some(v) = path.as_deref_mut() {
                v.push(Px { x: p.0, y: p.1 });
            }
            last = p;
        }
        (last, None)
    }

    /// Lightning Arc (CD §3.3): an instant bolt that stops at terrain or the first artificer,
    /// jumps from Wet artificers to the next, and starts a `Conduct` flood in the first
    /// conductive cell on its path and round its end.
    fn arc(
        &mut self,
        o: &Origin,
        stage: u8,
        node: &Node,
        dir: (i32, i32),
        // Only the automatic end of a plume. A Line bought for a later stage is a full bolt.
        plume_pulse: bool,
        out: &mut Vec<SimEvent>,
    ) -> Vec<u8> {
        let t = self.tables.clone();
        let by = super::actors::seat(self.seat_byte(o.owner));
        let id = self.flash_id();
        out.push(SimEvent::BodySpawned {
            body: BodyId(id),
            at: Px { x: o.x, y: o.y },
        });
        let (end, hit) = self.ray((o.x, o.y), dir, node.range, o.owner, None);
        // Conduct: the first conductive cell on the path, then round the end.
        let mut floods = 0;
        for k in 0..=i32::from(node.range) {
            let p = (o.x + dir.0 * k / Q14, o.y + dir.1 * k / Q14);
            if self.conductive_at(p.0, p.1) {
                self.enqueue(Effect::Conduct {
                    x: p.0 as u16, // on the grid (conductive_at)
                    y: p.1 as u16,
                });
                floods += 1;
                break;
            }
            if p == end {
                break;
            }
        }
        'end: for dy in -2..=2 {
            for dx in -2..=2 {
                let (xx, yy) = (end.0 + dx, end.1 + dy);
                if floods < 2 && self.conductive_at(xx, yy) {
                    self.enqueue(Effect::Conduct {
                        x: xx as u16, // on the grid (conductive_at)
                        y: yy as u16,
                    });
                    break 'end;
                }
            }
        }
        let spark = t.flags.charged_as;
        if spark != MatId::AIR && self.cell_mat(end.0, end.1) == Some(MatId::AIR) {
            let key = tick_key(self.state.seed, self.state.tick, SALT_SPELL ^ u64::from(id));
            let c = self.new_cell(spark, cell_rng(key, end.0 as u16, end.1 as u16));
            self.put(end.0 as u16, end.1 as u16, c); // on the grid (cell_mat)
        }
        if let Some(caster_seat) = by
            && self.state.gas.is_some()
        {
            let max_k = i32::from(node.range);
            let end_d2 = (end.0 - o.x) * (end.0 - o.x) + (end.1 - o.y) * (end.1 - o.y);
            let mut k = 0i32;
            loop {
                let p = (o.x + dir.0 * k / Q14, o.y + dir.1 * k / Q14);
                let cur_d2 = (p.0 - o.x) * (p.0 - o.x) + (p.1 - o.y) * (p.1 - o.y);
                let at_end = cur_d2 >= end_d2 || k >= max_k;
                let sample = if at_end { end } else { p };
                if self.gas_on_arc(sample.0, sample.1, caster_seat, plume_pulse, out) || at_end {
                    break;
                }
                k += 8;
            }
        }
        // Damage, knockback and Wet chaining.
        let mut struck: Vec<u8> = Vec::with_capacity(ARC_CHAIN_HOPS + 1);
        let mut next = match hit {
            Some(PreviewHit::Artificer(w)) => self.artificer_index(w.0),
            _ => None,
        };
        let mut from = (o.x, o.y);
        while let Some(wi) = next {
            let mut w = self.state.artificers[wi];
            struck.push(w.id);
            let wet = status::active(&t, &w, StatusKind::Wet);
            status::hurt(
                &t,
                &mut w,
                node.damage,
                DamageKind::Shock,
                DamageCause::Arc,
                by,
                out,
            );
            let c = w.centre();
            let (ux, uy) = normalise((c.x - from.0, c.y - from.1));
            let mut imp = (i64::from(ARC_IMPULSE).saturating_mul(i64::from(node.impulse_pct))
                / 100)
                .min(i64::from(MAX_SPEED) * 4);
            if wet {
                imp = (imp * 3 / 2).min(i64::from(MAX_SPEED) * 4);
            }
            let dvx = imp * i64::from(ux) / i64::from(Q14);
            let dvy = imp * i64::from(uy) / i64::from(Q14) - imp / 2;
            w.vx = clamp_speed(
                (i64::from(w.vx) + dvx).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED)) as i32,
            );
            w.vy = clamp_speed(
                (i64::from(w.vy) + dvy).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED)) as i32,
            );
            w.grounded = false;
            w.hovering = false;
            self.state.artificers[wi] = w;
            from = (c.x, c.y);
            next = None;
            if wet && struck.len() <= ARC_CHAIN_HOPS {
                next = self
                    .state
                    .artificers
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| v.standing() && v.id != o.owner && !struck.contains(&v.id))
                    .map(|(j, v)| {
                        let d = v.centre();
                        (j, (d.x - c.x).pow(2) + (d.y - c.y).pow(2))
                    })
                    .filter(|&(_, d2)| d2 <= ARC_CHAIN_PX * ARC_CHAIN_PX)
                    .min_by_key(|&(_, d2)| d2)
                    .map(|(j, _)| j);
            }
        }
        if node.cryo {
            self.freeze(end.0, end.1, node.part(CRYO_RADIUS), node.share, out);
        }
        out.push(SimEvent::Impact {
            body: BodyId(id),
            at: Px { x: end.0, y: end.1 },
            mat: match hit {
                Some(PreviewHit::Terrain(m)) => m,
                _ => MatId::AIR,
            },
        });
        self.instant_child(o, stage, node, end, (-dir.0, -dir.1), out);
        struck
    }

    fn conductive_at(&self, x: i32, y: i32) -> bool {
        self.cell_mat(x, y).is_some_and(|m| self.info(m).conductive)
            && !self.state.cells[self.idx(x as u16, y as u16)]
                .flags
                .contains(CellFlags::CHARGED)
    }

    /// Instant `Construct(Bridge)` (`terrain-flux-spec.md` §4.1): stamps a hole-free `range × width`
    /// `Fill` corridor along `dir`, starting clear of the caster on root casts (and at `(o.x, o.y)`
    /// along the surface normal when fired as a trigger payload).
    fn construct_bridge(
        &mut self,
        o: &Origin,
        stage: u8,
        node: &Node,
        dir: (i32, i32),
        out: &mut Vec<SimEvent>,
    ) {
        let Some(mat) = node.mat.filter(|m| self.tables.mat(*m).is_some()) else {
            return;
        };
        let id = self.flash_id();
        let start = if stage == 0 && node.phase_step == 0 {
            BRIDGE_START
        } else {
            0
        };
        let ox = o.x + dir.0 * start / Q14;
        let oy = o.y + dir.1 * start / Q14;
        out.push(SimEvent::BodySpawned {
            body: BodyId(id),
            at: Px { x: ox, y: oy },
        });
        let width = scaled_radius(node.width.max(1), node.crater_pct).clamp(1, DRILL_WIDTH_CAP);
        let len = node.range;
        let key = tick_key(self.state.seed, self.state.tick, SALT_SPELL ^ u64::from(id));
        let shape = StampShape::Corridor {
            ox,
            oy,
            dx: dir.0,
            dy: dir.1,
            len,
            width,
        };
        let rule = StampRule::Fill {
            mat,
            caster_team: self.caster_team(o.owner),
        };
        self.stamp(shape, rule, key);
        self.emit_stamp_event(shape, rule, out);
        let len_i = i32::from(len);
        let end = (ox + dir.0 * len_i / Q14, oy + dir.1 * len_i / Q14);
        if node.cryo {
            for step in [len_i / 4, len_i / 2, len_i * 3 / 4, len_i] {
                self.freeze(
                    ox + dir.0 * step / Q14,
                    oy + dir.1 * step / Q14,
                    CRYO_RADIUS,
                    1,
                    out,
                );
            }
        }
        out.push(SimEvent::Impact {
            body: BodyId(id),
            at: Px { x: end.0, y: end.1 },
            mat,
        });
        self.instant_child(o, stage, node, end, dir, out);
    }

    /// Tunnel Drill & Carving/Obliteration Beams (`terrain-flux-spec.md` §4.2): bores a hole-free
    /// `width × len` corridor through cells with `hardness <= power` (stopping at the first
    /// centre-line cell harder than `power`), spawns optional edge embers, hurts & pushes other
    /// Artificers in the corridor, and fires any trigger at the far end.
    fn drill(
        &mut self,
        o: &Origin,
        stage: u8,
        node: &Node,
        dir: (i32, i32),
        out: &mut Vec<SimEvent>,
    ) {
        let t = self.tables.clone();
        let by = super::actors::seat(self.seat_byte(o.owner));
        let id = self.flash_id();
        out.push(SimEvent::BodySpawned {
            body: BodyId(id),
            at: Px { x: o.x, y: o.y },
        });
        let base_w = if node.width > 0 {
            node.width
        } else {
            DRILL_WIDTH
        };
        let width =
            u16::try_from(u32::from(base_w).saturating_mul(u32::from(node.crater_pct)) / 100)
                .unwrap_or(u16::MAX)
                .clamp(1, DRILL_WIDTH_CAP);
        // The parent may have been cast many ticks ago, or another Line
        // may be firing in parallel. Capture this exact ray before contact.
        if node.emitter {
            if self.line_flashes.len() == 64 {
                self.line_flashes.pop_front();
            }
            self.line_flashes.push_back((
                self.state.tick,
                crate::view::LineFlash {
                    body: BodyId(id),
                    width,
                    ink: node.element.or(node.trail),
                    transmute: node.transmute,
                    deposit: node.deposit,
                    shatter: node.shatter,
                    lightning: node.lightning,
                    force_pct: node.force_pct,
                    power_pct: node.power_pct,
                    pulse: node.pulse,
                },
            ));
        }
        let power = self.line_power(node);
        let len = self.drill_len((o.x, o.y), dir, node.range, power);
        let len_u16 = u16::try_from(len.max(0)).unwrap_or(0);
        self.travel_line(o, node, (o.x + dir.0 * len / Q14, o.y + dir.1 * len / Q14));
        let key = tick_key(self.state.seed, self.state.tick, SALT_SPELL ^ u64::from(id));
        let shape = StampShape::Corridor {
            ox: o.x,
            oy: o.y,
            dx: dir.0,
            dy: dir.1,
            len: len_u16,
            width,
        };
        if power != 0 {
            let rule = if let Some(mat) = node.transmute {
                StampRule::Transmute { mat }
            } else if node.shatter {
                StampRule::Shatter { power }
            } else {
                StampRule::Erase { power }
            };
            self.stamp(shape, rule, key);
            self.emit_stamp_event(shape, rule, out);
        }
        if let Some(mat) = node.element.or(node.trail) {
            let rule = StampRule::Fill {
                mat,
                caster_team: self.caster_team(o.owner),
            };
            self.stamp(shape, rule, key);
            self.emit_stamp_event(shape, rule, out);
        }
        // One ray has one direct hit per actor. Electrical conduction
        // and wet chaining still run, including after digging through cover.
        let shocked = if node.lightning {
            let mut arc = *node;
            arc.trigger = None;
            self.arc(o, stage, &arc, dir, false, out)
        } else {
            Vec::new()
        };

        // Optional edge sparks (e.g. Embers in 1 of N Air cells within 2 px of the corridor, §4.2).
        if let Some((spark_mat, one_in)) = node.edge_spawn
            && one_in >= 1
            && self.info(spark_mat).valid
        {
            let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
            let end_x = o.x + dir.0 * len / Q14;
            let end_y = o.y + dir.1 * len / Q14;
            let pad = i32::from(width) / 2 + 4;
            let (x0, x1) = (
                (o.x.min(end_x) - pad).max(0),
                (o.x.max(end_x) + pad).min(gw - 1),
            );
            let (y0, y1) = (
                (o.y.min(end_y) - pad).max(0),
                (o.y.max(end_y) + pad).min(gh - 1),
            );
            let q = i64::from(Q14);
            let outer_half = (i64::from(width) * q) / 2 + 2 * q;
            let max_dot = i64::from(len) * q;
            let min_dot = 10 * q; // keep caster clear of self-ignition at point-blank origin
            let spark_key = key ^ 0x454D_4245_5200;
            for y in y0..=y1 {
                let ry = i64::from(y - o.y);
                for x in x0..=x1 {
                    let rx = i64::from(x - o.x);
                    let dot = rx * i64::from(dir.0) + ry * i64::from(dir.1);
                    if dot < min_dot || dot > max_dot {
                        continue;
                    }
                    let cross = (rx * i64::from(dir.1) - ry * i64::from(dir.0)).abs();
                    if cross > outer_half {
                        continue;
                    }
                    let (ux, uy) = (x as u16, y as u16);
                    if self.state.cells[self.idx(ux, uy)].mat == MatId::AIR {
                        let rr = cell_rng(spark_key, ux, uy);
                        if rr.is_multiple_of(u64::from(one_in)) {
                            let fresh = self.new_cell(spark_mat, rr);
                            self.put(ux, uy, fresh);
                        }
                    }
                }
            }
        }

        let end = (o.x + dir.0 * len / Q14, o.y + dir.1 * len / Q14);
        let hit_width = width.saturating_add(ARTIFICER_W);
        let imp = (i64::from(node.impulse).saturating_mul(i64::from(node.impulse_pct)) / 100)
            .min(i64::from(MAX_SPEED) * 4);
        for i in 0..self.state.artificers.len() {
            let mut w = self.state.artificers[i];
            if !w.alive || w.id == o.owner || shocked.contains(&w.id) {
                continue;
            }
            let c = w.centre();
            if corridor_contains((o.x, o.y), dir, len_u16, hit_width, (c.x, c.y)) {
                status::hurt(
                    &t,
                    &mut w,
                    node.damage,
                    DamageKind::Impact,
                    DamageCause::Hit,
                    by,
                    out,
                );
                if imp > 0 {
                    let dvx = imp * i64::from(dir.0) / i64::from(Q14);
                    let dvy = imp * i64::from(dir.1) / i64::from(Q14) - imp / 3;
                    w.vx = clamp_speed(
                        (i64::from(w.vx) + dvx).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED))
                            as i32,
                    );
                    w.vy = clamp_speed(
                        (i64::from(w.vy) + dvy).clamp(i64::from(-MAX_SPEED), i64::from(MAX_SPEED))
                            as i32,
                    );
                    w.grounded = false;
                    w.reel = 0;
                }
                self.state.artificers[i] = w;
            }
        }
        if self.tables.modules[usize::from(node.module)].id == "line" {
            let body = self.new_body(o, stage, node, dir, 100);
            self.detonate(&body, end, false, out);
        } else if node.cryo {
            self.freeze(end.0, end.1, node.part(CRYO_RADIUS), node.share, out);
        }
        out.push(SimEvent::Impact {
            body: BodyId(id),
            at: Px { x: end.0, y: end.1 },
            mat: MatId::AIR,
        });
        let child_dir = self.line_release(o, dir, len);
        self.instant_child(o, stage, node, end, child_dir, out);
    }

    fn line_power(&self, node: &Node) -> u8 {
        let power = if node.power > 0 {
            node.power
        } else {
            DRILL_POWER
        };
        let cutting = node.erode
            || node.shatter
            || node.transmute.is_some()
            || self.tables.modules[usize::from(node.module)].id != "line";
        if cutting { power } else { 0 }
    }

    fn line_release(&self, o: &Origin, dir: (i32, i32), len: i32) -> (i32, i32) {
        let next_p = (o.x + dir.0 * (len + 1) / Q14, o.y + dir.1 * (len + 1) / Q14);
        if !self.on_grid(next_p.0, next_p.1) || len == 0 {
            let (gx, gy) = (i32::from(self.state.w), i32::from(self.state.h));
            if next_p.1 >= gy {
                (-dir.0, -dir.1)
            } else if next_p.0 < 0 || next_p.0 >= gx {
                (-dir.0, Q14)
            } else {
                (0, Q14)
            }
        } else {
            dir
        }
    }

    /// The drill's bore length: `range`, or up to the first cell on its centre line harder than
    /// `power` (or indestructible). Pure.
    fn drill_len(&self, (x, y): (i32, i32), dir: (i32, i32), range: u16, power: u8) -> i32 {
        for k in 1..=i32::from(range) {
            let p = (x + dir.0 * k / Q14, y + dir.1 * k / Q14);
            if !self.on_grid(p.0, p.1) {
                return k - 1;
            }
            if self.blocks(p.0, p.1) && !self.borable(p.0, p.1, power) {
                return k - 1;
            }
        }
        i32::from(range)
    }

    fn borable(&self, x: i32, y: i32, power: u8) -> bool {
        self.cell_mat(x, y).is_some_and(|m| {
            let i = self.info(m);
            m != MatId::AIR
                && matches!(i.phase, Phase::Solid | Phase::Powder)
                && i.hardness < u8::MAX
                && i.hardness <= power
        })
    }

    /// The trigger after an instant delivery: at once, or a marker that waits out a fuse.
    fn instant_child(
        &mut self,
        o: &Origin,
        stage: u8,
        node: &Node,
        at: (i32, i32),
        dir: (i32, i32),
        out: &mut Vec<SimEvent>,
    ) {
        let Some(trigger) = node.trigger else {
            return;
        };
        let mut b = self.new_body(o, stage, node, dir, 100);
        self.pulse_segment(&mut b, (o.x, o.y), at, out);
        b.x = (at.0 << 8) | 0x80;
        b.y = (at.1 << 8) | 0x80;
        b.vx = 0;
        b.vy = 0;
        match trigger {
            TriggerKind::Timer { .. } => {
                b.mode = Mode::Marker;
                self.push_body(b, out);
            }
            TriggerKind::Apex => self.fire_child(&b, at.0, at.1, (0, Q14), out),
            TriggerKind::OnImpact | TriggerKind::OnBounce => {
                self.fire_child(&b, at.0, at.1, dir, out)
            }
        }
    }

    // -------------------------------------------------------------------- preview

    /// Compile the same lead ray once for an aim search. Borrowing the
    /// world prevents reuse after movement, a cast or a change of book.
    /// Companions are deliberately omitted, the controller scores only the
    /// lead path. Each sample still uses the live collision and flight code.
    pub fn lead_previewer(
        &self,
        artificer: ArtificerId,
        slot: u8,
        max_ticks: u16,
    ) -> Option<impl Fn(Angle, u8, &mut ShotPreview) + '_> {
        let w = self
            .state
            .artificers
            .get(self.artificer_index(artificer.0)?)?;
        if !w.standing() {
            return None;
        }
        let (node, offset) = *self.root_group(w, slot)?.first()?;
        let c = w.centre();
        Some(move |aim: Angle, power: u8, out: &mut ShotPreview| {
            out.path.clear();
            out.extra_paths.clear();
            out.impact = None;
            out.instant = false;
            if !(1..=100).contains(&power) {
                return;
            }
            let aim_d = rotate(aim_dir(aim), offset);
            let (x, y) = if node.phase_step > 0 && node.kind != DeliveryKind::Paint {
                self.phase_step_origin((c.x, c.y), aim_d, node.phase_step)
            } else {
                (c.x, c.y)
            };
            let o = Origin {
                ray: 0,
                journey: 0,
                owner: w.id,
                book: w.seat,
                slot,
                x,
                y,
                motion: (w.vx, w.vy),
            };
            (out.instant, out.impact) = self.trace_preview_copy(
                &o,
                &node,
                copy_dir(aim_d, &node, lead_copy(&node)),
                power,
                max_ticks,
                &mut out.path,
                None,
                None,
            );
        })
    }

    /// Artificer `wi` in the pose `from` where a guide gives one. A client that draws the player
    /// ahead of the room starts the guide where it draws them, and as fast.
    pub(super) fn posed(&self, wi: usize, from: Option<Pose>) -> Artificer {
        let mut w = self.state.artificers[wi];
        if let Some(Pose { at, vx, vy }) = from {
            (w.vx, w.vy) = (
                vx.clamp(-MAX_SPEED, MAX_SPEED),
                vy.clamp(-MAX_SPEED, MAX_SPEED),
            );
            let c = w.centre();
            w.x += (at.x.clamp(0, i32::from(self.state.w)) - c.x) * crate::FX_ONE;
            w.y += (at.y.clamp(0, i32::from(self.state.h)) - c.y) * crate::FX_ONE;
        }
        w
    }

    /// The aim preview (Fable's ruling; tech §2.3, §5.3): where artificer `artificer`'s `wand` would
    /// go at `aim` and `power`, in the world as it is now. Pure: runs the same launch code and
    /// the same per-tick step ([`Sim::advance`]) as the tick pipeline, but writes nothing.
    #[allow(clippy::too_many_arguments)] // one aim, a starting pose and the path to fill
    pub(super) fn preview<const ALL_RAYS: bool, const GUIDE: bool, const WARN: bool>(
        &self,
        artificer: ArtificerId,
        slot: u8,
        aim: Angle,
        power: u8,
        max_ticks: u16,
        from: Option<Pose>,
        out: &mut ShotPreview,
    ) -> Result<Vec<Px>, RejectReason> {
        out.path.clear();
        // Reuse the existing per-ray buffers while aiming. Taking them here
        // also leaves an empty result on every early rejection.
        let mut paths = std::mem::take(&mut out.extra_paths);
        let mut used = 0;
        out.instant = false;
        out.impact = None;
        let wi = self
            .artificer_index(artificer.0)
            .ok_or(RejectReason::BadTarget)?;
        if usize::from(slot) >= crate::SLOTS {
            return Err(RejectReason::BadSpell);
        }
        if !(1..=100).contains(&power) {
            return Err(RejectReason::BadPower);
        }
        let w = self.posed(wi, from);
        let posed = from.is_some().then_some(&w);
        if !w.standing() {
            return Err(RejectReason::CannotCast);
        }
        let book = if w.seat == NO_SEAT { NO_SEAT } else { w.seat };
        // A seat's book was checked when it came in (at the start, on joining, from a snapshot). Bots
        // ask for many previews a tick, so only the default book, which no seat brought in, is checked here.
        let known = self.book(book).ok_or(RejectReason::BadSpell)?;
        let valid = || crate::validate_spellbook(&self.tables, known).is_ok();
        debug_assert!(
            book == NO_SEAT || valid(),
            "an unchecked book in seat {book}"
        );
        if book == NO_SEAT && !valid() {
            return Err(RejectReason::BadSpell);
        }
        let shots = self.root_group(&w, slot).ok_or(RejectReason::BadSpell)?;
        let c = w.centre();
        for (index, (node, offset)) in shots.iter().enumerate() {
            let aim_d = rotate(aim_dir(aim), *offset);
            let (x, y) = if node.phase_step > 0 && node.kind != DeliveryKind::Paint {
                self.phase_step_origin((c.x, c.y), aim_d, node.phase_step)
            } else {
                (c.x, c.y)
            };
            let o = Origin {
                ray: 0,
                journey: 0,
                owner: w.id,
                book,
                slot,
                x,
                y,
                motion: (w.vx, w.vy),
            };
            let lead = lead_copy(node);
            let companions = (0..node.copies).filter(|&k| {
                k != lead && (ALL_RAYS || (node.copies.is_multiple_of(2) && k + 1 == lead))
            });
            for k in std::iter::once(lead).chain(companions) {
                let dir = copy_dir(aim_d, node, k);
                let primary = index == 0 && k == lead;
                let path = if primary {
                    &mut out.path
                } else {
                    if used == paths.len() {
                        paths.push(Vec::new());
                    }
                    let path = &mut paths[used];
                    path.clear();
                    used += 1;
                    path
                };
                let mut follow = Follow::default();
                let report = (GUIDE && node.volcano).then_some(&mut follow);
                let (instant, impact) =
                    self.trace_preview_copy(&o, node, dir, power, max_ticks, path, report, posed);
                follow.settle(instant, impact, path);
                if primary {
                    (out.instant, out.impact) = (instant, impact);
                }
                if GUIDE && node.ball {
                    fill_guide(&o, path);
                }
                if GUIDE
                    && node.volcano
                    && let Some(end) = follow.end
                    && let drop = self.vent_floor(end).y
                    && drop > end.y
                {
                    // Show where the cone lands below the end of this ray.
                    if used == paths.len() {
                        paths.push(Vec::new());
                    }
                    let fall = &mut paths[used];
                    fall.clear();
                    fall.extend((end.y..=drop).map(|y| Px { x: end.x, y }));
                    used += 1;
                }
            }
        }
        paths.truncate(used);
        out.extra_paths = paths;
        // Following the later stages is the dear part. Without warnings it only has to show where
        // a later Volcano lands.
        Ok(
            if GUIDE && (WARN || self.later_volcano(w.seat, slot, &shots)) {
                let falls = &mut out.extra_paths;
                self.volley_warnings::<WARN>(&w, posed, slot, &shots, aim_dir(aim), power, falls)
            } else {
                Vec::new()
            },
        )
    }

    /// Traces a single copy's trajectory for [`Sim::preview`], sharing [`Sim::advance`],
    /// [`Sim::ray`] and [`Sim::drill_len`] with the live runtime. `follow` traces a later stage
    /// and collects where this copy would release the next one.
    #[allow(clippy::too_many_arguments)] // one call per ray, with a scratch path and report
    fn trace_preview_copy(
        &self,
        o: &Origin,
        node: &Node,
        dir: (i32, i32),
        power: u8,
        max_ticks: u16,
        path: &mut Vec<Px>,
        mut follow: Option<&mut Follow>,
        posed: Option<&Artificer>,
    ) -> (bool, Option<PreviewImpact>) {
        let stage = follow.as_ref().map_or(0, |f| f.stage);
        let mut release = |at: (i32, i32), dir: (i32, i32)| {
            if let Some(f) = follow.as_deref_mut() {
                f.releases.push((at, dir));
            }
        };
        match node.kind {
            DeliveryKind::Arc => {
                let (end, hit) = self.ray((o.x, o.y), dir, node.range, o.owner, Some(path));
                release(end, dir);
                let impact = hit.map(|hit| PreviewImpact {
                    tick: 0,
                    at: Px { x: end.0, y: end.1 },
                    hit,
                });
                return (true, impact);
            }
            DeliveryKind::Drill => {
                let len = self.drill_len((o.x, o.y), dir, node.range, self.line_power(node));
                for k in 1..=len {
                    path.push(Px {
                        x: o.x + dir.0 * k / Q14,
                        y: o.y + dir.1 * k / Q14,
                    });
                }
                let end = (o.x + dir.0 * len / Q14, o.y + dir.1 * len / Q14);
                release(
                    end,
                    if node.trigger == Some(TriggerKind::Apex) {
                        (0, Q14)
                    } else {
                        self.line_release(o, dir, len)
                    },
                );
                return (true, None);
            }
            DeliveryKind::Construct(ConstructShape::Bridge) => {
                let start = if node.phase_step == 0 {
                    BRIDGE_START
                } else {
                    0
                };
                for k in 0..=i32::from(node.range) {
                    let d = start + k;
                    let px = o.x + dir.0 * d / Q14;
                    let py = o.y + dir.1 * d / Q14;
                    if !self.on_grid(px, py) {
                        break;
                    }
                    path.push(Px { x: px, y: py });
                }
                return (true, None);
            }
            DeliveryKind::Brush => {
                if self.tables.modules[usize::from(node.module)].id == "liquid" {
                    let impact = self.preview_liquid(o, node, dir, path);
                    let end = path.last().map_or((o.x, o.y), |p| (p.x, p.y));
                    release(end, dir);
                    return (true, impact);
                }
                let start = if node.phase_step == 0 && stage == 0 {
                    BRUSH_START
                } else {
                    0
                };
                let len = if node.mat.is_none() && node.gas_emit.is_some() {
                    node.range
                } else {
                    u16::try_from(i32::from(node.cells) / i32::from(node.width.max(2)) + start)
                        .unwrap_or(0)
                };
                let (end, hit) = self.ray((o.x, o.y), dir, len, o.owner, Some(path));
                if node.mat.is_none() && node.gas_emit.is_some() {
                    // A cloud keeps its trigger in the heart of the stream.
                    let from =
                        gas_nozzle((o.x, o.y), end, dir, stage, (node.phase_step, node.share));
                    release(((from.0 + end.0) / 2, (from.1 + end.1) / 2), dir);
                } else {
                    release(end, dir);
                }
                let impact = hit.map(|hit| PreviewImpact {
                    tick: 0,
                    at: Px { x: end.0, y: end.1 },
                    hit,
                });
                return (true, impact);
            }
            DeliveryKind::Paint => {
                let stroke = self.straight_stroke_for_cast((o.x, o.y), stage, node, dir, power);
                let eff_range = node.range.saturating_add(node.phase_step);
                let eff_ink = node.cells.min(STROKE_MAX_INK);
                let planned = plan_stroke(
                    self.state.w,
                    self.state.h,
                    Px { x: o.x, y: o.y },
                    eff_range,
                    eff_ink,
                    &stroke,
                );
                if let Some(&(x, y)) = planned.pixels.last() {
                    let (dx, dy) = planned.end_dir;
                    release((x.into(), y.into()), (dx.into(), dy.into()));
                }
                for (px, py) in planned.pixels {
                    path.push(Px {
                        x: i32::from(px),
                        y: i32::from(py),
                    });
                }
                return (true, None);
            }
            _ => {}
        }
        let mut b = self.new_body(o, stage, node, dir, power);
        let mut wr = Writes::guide(posed);
        let mut preview_bore = Vec::new();
        for tick in 1..=max_ticks.min(BODY_LIFETIME) {
            wr.clear();
            let step = self.advance(&mut b, &mut wr, &preview_bore);
            if node.ball {
                preview_bore.extend_from_slice(&wr.burrow_half);
            }
            let (x, y) = b.px();
            let at = |p: (i32, i32)| Px { x: p.0, y: p.1 };
            let impact = |hit| {
                Some(PreviewImpact {
                    tick,
                    at: Px { x, y },
                    hit,
                })
            };
            match step {
                Step::Flying => path.push(Px { x, y }),
                Step::Bounce {
                    free,
                    in_v,
                    branches,
                } => {
                    if branches > 1 {
                        b = split_branch(b, branches / 2, branches);
                    }
                    if node.trigger == Some(TriggerKind::OnBounce)
                        && b.bounce_triggers < ON_BOUNCE_MAX
                    {
                        b.bounce_triggers += 1;
                        release(free, self.outward(free.0, free.1, in_v));
                    }
                    path.push(Px { x, y });
                }
                Step::Gone => {
                    path.push(Px { x, y });
                    return (false, impact(PreviewHit::OutOfBounds));
                }
                Step::Impact {
                    at: hp,
                    free,
                    artificer,
                } => {
                    path.push(at(free));
                    if node.trigger != Some(TriggerKind::OnBounce) || b.bounce_triggers == 0 {
                        release(free, self.impact_direction(&b, free, artificer));
                    }
                    let hit = match artificer {
                        Some(i) => PreviewHit::Artificer(ArtificerId(self.state.artificers[i].id)),
                        None => {
                            PreviewHit::Terrain(self.cell_mat(hp.0, hp.1).unwrap_or(MatId::AIR))
                        }
                    };
                    return (
                        false,
                        Some(PreviewImpact {
                            tick,
                            at: at(free),
                            hit,
                        }),
                    );
                }
                Step::Settled { .. } | Step::Stuck => {
                    path.push(Px { x, y });
                    if matches!(node.trigger, Some(TriggerKind::Timer { .. })) {
                        release((x, y), self.outward(x, y, (0, 0)));
                    }
                    let hit = match artificer_of(step) {
                        Some(i) => PreviewHit::Artificer(ArtificerId(self.state.artificers[i].id)),
                        None => PreviewHit::Terrain(self.support_below(x, y)),
                    };
                    return (false, impact(hit));
                }
                Step::Apex | Step::Fuse | Step::Expired => {
                    path.push(Px { x, y });
                    if node.trigger != Some(TriggerKind::OnBounce) || b.bounce_triggers == 0 {
                        let dir = if step == Step::Apex {
                            (0, Q14)
                        } else if b.vx == 0 && b.vy == 0 {
                            self.outward(x, y, (0, 0))
                        } else {
                            (b.vx, b.vy)
                        };
                        release((x, y), dir);
                    }
                    if let Some(f) = follow {
                        f.burst = Some(Px { x, y });
                    }
                    return (false, None);
                }
            }
        }
        (false, None)
    }

    /// The first blocking material round a resting point (for preview reports).
    fn support_below(&self, x: i32, y: i32) -> MatId {
        for (dx, dy) in [
            (0, 1),
            (1, 0),
            (-1, 0),
            (0, -1),
            (1, 1),
            (-1, 1),
            (1, -1),
            (-1, -1),
        ] {
            if self.blocks(x + dx, y + dy) {
                return self.cell_mat(x + dx, y + dy).unwrap_or(MatId::AIR);
            }
        }
        MatId::AIR
    }
}

fn artificer_of(step: Step) -> Option<usize> {
    match step {
        Step::Settled { artificer } => artificer,
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::{ModuleProps, ModuleStats};

    /// A snapshot with such a shot was refused, so nobody could join that match while it flew.
    #[test]
    fn every_direction_a_slow_movement_gives_can_be_restored() {
        let mut longest = 0;
        for (x, y) in (-8..=8).flat_map(|x| (-8..=8).map(move |y| (x, y))) {
            for off in (-65_536..=65_536).step_by(331) {
                let mut dir = normalise((x, y));
                for _ in 0..3 * (crate::MAX_TRIGGERS + 1) {
                    dir = rotate(dir, off);
                    longest = longest.max(dir.0.abs()).max(dir.1.abs());
                    let at = |v| i16::try_from(v).expect("fits a body");
                    let dir = (at(dir.0), at(dir.1));
                    assert!(possible_dir(dir), "({x}, {y}) turned by {off}: {dir:?}");
                }
            }
        }
        assert!(
            longest > 23_100,
            "the limit is no wider than needed: {longest}"
        );
        assert!(!possible_dir((0, 23_215)) && !possible_dir((17_000, 17_000)));
    }

    fn module(kind: ModuleKind, mods: Vec<StatMod>, behaviours: Vec<Behaviour>) -> ModuleProps {
        ModuleProps {
            id: String::new(),
            kind,
            pts: 1,
            stats: ModuleStats {
                damage: 30,
                speed: 1024,
                gravity_pct: 100,
                cells: 100,
                ..ModuleStats::default()
            },
            mods,
            behaviours,
            materials: vec![],
            ultimate_only: false,
        }
    }

    /// A Ball, Split, On Impact, Power, and an Explode with a blast of 18.
    fn split_tables() -> Tables {
        let mut t = Tables::minimal();
        let named = |id: &str, kind, damage| {
            let mut m = module(kind, vec![], vec![]);
            m.id = id.into();
            m.stats = ModuleStats {
                damage,
                speed: if id == "ball" { 2_176 } else { 0 },
                gravity_pct: 90,
                range: 64,
                width: 8,
                ..ModuleStats::default()
            };
            m
        };
        t.blasts = vec![crate::tables::BlastProps {
            radius: 17,
            damage: 18,
            name: "bomb".into(),
            power: 125,
            impulse: 9 * 256,
            debris: None,
            ignite_pct: 0,
            halo_spawn: None,
            shatter: false,
        }];
        let mut bomb = named("lobbed_bomb", ModuleKind::Delivery(DeliveryKind::Lob), 28);
        bomb.stats.blast = Some(0);
        t.modules = vec![
            named("ball", ModuleKind::Delivery(DeliveryKind::Lob), 14),
            named("split", ModuleKind::Modifier, 0),
            named("on_impact", ModuleKind::Trigger(TriggerKind::OnImpact), 0),
            named("power_up", ModuleKind::Modifier, 0),
            named("explosive", ModuleKind::Modifier, 0),
            bomb,
        ];
        t
    }

    /// Every ray of the last of `stages`, as they would launch one release after another.
    fn last_stage(t: &Tables, rays: usize, stages: usize, power: usize) -> Vec<Node> {
        let mut rail = vec![];
        for k in 0..stages {
            rail.extend(std::iter::repeat_n(2u8, usize::from(k > 0)));
            rail.push(0);
            rail.extend(std::iter::repeat_n(1, rays - 1));
            rail.extend(std::iter::repeat_n(3, power));
            rail.push(4);
        }
        let nodes = compile(t, &wand(&rail), false).unwrap();
        assert_eq!(nodes.len(), stages);
        let mut parents = vec![0u16];
        let mut out = vec![];
        for n in &nodes {
            out = parents
                .iter()
                .flat_map(|p| (0..n.copies).map(|k| n.dealt(*p, k)))
                .collect();
            parents = out.iter().map(|n: &Node| n.ray).collect();
        }
        out
    }

    #[test]
    fn all_rays_of_a_stage_add_up_to_exactly_one_spell() {
        let t = split_tables();
        let blast = &t.blasts[0];
        for power in [0usize, 1, 7] {
            for (stages, counts) in [
                (1, vec![1usize, 2, 3, 5, 6, 10, 46, 99]),
                (2, vec![2, 3, 6, 10, 28]),
                (3, vec![2, 3, 7]),
                (5, vec![2, 3]),
            ] {
                let one = &last_stage(&t, 1, 1, power)[0];
                for rays in counts {
                    if (rays + power + 3) * stages > crate::SPELL_MAX_MODULES {
                        continue;
                    }
                    let all = last_stage(&t, rays, stages, power);
                    let what = format!("{rays} rays, {stages} stages, {power} Power");
                    assert_eq!(all.len(), rays.pow(stages as u32), "{what}");
                    let direct: u32 = all.iter().map(|n| u32::from(n.damage)).sum();
                    let burst: u32 = all.iter().map(|n| u32::from(n.blast_damage(blast))).sum();
                    assert_eq!(direct, u32::from(one.damage), "{what}: direct");
                    assert_eq!(burst, u32::from(one.blast_damage(blast)), "{what}: blast");
                    // No ray has more than one point above another.
                    let of = |f: &dyn Fn(&Node) -> u16| {
                        let v: Vec<_> = all.iter().map(f).collect();
                        (*v.iter().min().unwrap(), *v.iter().max().unwrap())
                    };
                    for (least, most) in [of(&|n| n.damage), of(&|n| n.blast_damage(blast))] {
                        assert!(most - least <= 1, "{what}: {least} to {most}");
                    }
                }
            }
        }
    }

    /// The remainder is dealt over the whole fan, not to one edge of it.
    #[test]
    fn a_remainder_is_spread_evenly_over_the_fan() {
        let t = split_tables();
        let hits: Vec<_> = last_stage(&t, 28, 1, 0).iter().map(|n| n.damage).collect();
        assert_eq!(hits.iter().sum::<u16>(), 14);
        for pair in hits.chunks(2) {
            assert_eq!(pair.iter().sum::<u16>(), 1, "{hits:?}");
        }
    }

    /// 41 to the third is more rays than two bytes count. Those past the last number have nothing,
    /// and neither has anything they release.
    #[test]
    fn more_rays_than_can_be_counted_only_lose() {
        let t = split_tables();
        let all = last_stage(&t, 28, 3, 0);
        assert_eq!(all.len(), 21_952);
        assert_eq!(all.iter().map(|n| u32::from(n.damage)).sum::<u32>(), 14);
        let all = last_stage(&t, 41, 3, 0);
        assert_eq!(all.len(), 68_921);
        assert!(all.iter().map(|n| u32::from(n.damage)).sum::<u32>() <= 14);
        let burst = |n: &Node| u32::from(n.blast_damage(&t.blasts[0]));
        assert!(all.iter().map(burst).sum::<u32>() <= 18);
        let last = all.last().unwrap();
        assert_eq!(
            (last.ray, last.share, last.damage, burst(last)),
            (NO_PART, NO_PART, 0, 0)
        );
        assert_eq!(last.dealt(last.ray, 0).damage, 0);
        // Rebounds go on dividing in the same way.
        let mut b = last_stage(&t, 41, 3, 0)[1_000];
        for _ in 0..3 {
            b = b.shared(2).with_rest(NO_PART, (1, 2));
            assert_eq!((b.damage, burst(&b)), (0, 0));
        }
    }

    /// Two children of a rebound have exactly what their parent had, five times over.
    #[test]
    fn the_children_of_a_rebound_share_out_their_parent() {
        let t = split_tables();
        let one = last_stage(&t, 1, 1, 3)[0];
        let mut balls = vec![one];
        for generation in 1..=5u32 {
            balls = balls
                .iter()
                .flat_map(|b| (0..2u16).map(|k| b.shared(2).with_rest(b.ray * 2 + k, (k, 2))))
                .collect();
            assert_eq!(balls.len(), 2usize.pow(generation));
            assert!(balls.iter().all(|b| b.share == 1 << generation));
            let direct: u32 = balls.iter().map(|b| u32::from(b.damage)).sum();
            let burst: u32 = balls
                .iter()
                .map(|b| u32::from(b.blast_damage(&t.blasts[0])))
                .sum();
            assert_eq!(
                (direct, burst),
                (one.damage.into(), one.blast_damage(&t.blasts[0]).into())
            );
        }
    }

    const MOD: u8 = 0;
    const BOLT: u8 = 1;
    const IMPACT: u8 = 2;
    const TRIPLE: u8 = 3;
    const FUSE: u8 = 4;
    const CRYO: u8 = 5;

    fn tables() -> Tables {
        let mut t = Tables::minimal();
        t.modules = vec![
            module(
                ModuleKind::Modifier,
                vec![StatMod::DamagePct(50), StatMod::Bounces(2)],
                vec![],
            ),
            module(ModuleKind::Delivery(DeliveryKind::Bolt), vec![], vec![]),
            module(ModuleKind::Trigger(TriggerKind::OnImpact), vec![], vec![]),
            module(
                ModuleKind::Modifier,
                vec![
                    StatMod::Copies(3),
                    StatMod::Spread(3277),
                    StatMod::CellsPct(60),
                ],
                vec![],
            ),
            module(
                ModuleKind::Trigger(TriggerKind::Timer { ticks: 90 }),
                vec![],
                vec![],
            ),
            module(ModuleKind::Modifier, vec![], vec![Behaviour::Cryo]),
        ];
        t
    }

    fn wand(ids: &[u8]) -> Vec<ModuleRef> {
        ids.iter()
            .map(|&m| ModuleRef {
                module: m,
                material: None,
            })
            .collect()
    }

    fn ball_lane(surface_bounce: u8, rail: &[u8]) -> (Sim, Origin, Node) {
        let mut t = Tables::minimal();
        t.materials[1].hardness = 130;
        t.materials[1].tags = MatTags::SOFT;
        t.materials[1].surface.as_mut().unwrap().bounce = surface_bounce;
        t.modules[0].kind = ModuleKind::Delivery(DeliveryKind::Lob);
        t.modules[0].stats.speed = 2 * 256;
        t.modules[0].stats.gravity_pct = 100;
        t.modules[0].id = "ball".into();
        t.modules[0].stats.range = 32;
        t.modules[0].stats.width = 8;
        for (id, kind, mods) in [
            ("dig", ModuleKind::Modifier, vec![]),
            ("bounce", ModuleKind::Modifier, vec![StatMod::Bounces(1)]),
            (
                "on_bounce",
                ModuleKind::Trigger(TriggerKind::OnBounce),
                vec![],
            ),
            ("twin_fork", ModuleKind::Modifier, vec![StatMod::Copies(2)]),
        ] {
            let mut part = module(kind, mods, vec![]);
            part.id = id.into();
            t.modules.push(part);
        }
        let node = compile(&t, &wand(rail), false).unwrap()[0];
        assert!(node.ball);
        let mut level = crate::Level::flat(256, 64);
        for y in 16..40 {
            level.cells[256 * y + 130..256 * y + 142].fill(MatId(1));
        }
        let sim = Sim::from_grid(t.into(), 1, level.w, level.h, &level.cells, 0);
        let o = Origin {
            ray: 0,
            journey: 0,
            owner: 0,
            book: NO_SEAT,
            slot: 0,
            x: 128,
            y: 24,
            motion: (0, 0),
        };
        (sim, o, node)
    }

    #[test]
    fn ball_dig_spins_before_cutting_then_drops_and_hops_once() {
        let (mut sim, o, node) = ball_lane(0, &[0, 1]);
        assert_eq!(
            (node.burrow_distance, node.burrow_width, node.burrow_power),
            (32, 8, 130)
        );
        let mut path = Vec::new();
        let (_, impact) =
            sim.trace_preview_copy(&o, &node, (Q14, 0), 100, 90, &mut path, None, None);
        let mut out = Vec::new();
        sim.launch(o, 0, &node, (Q14, 0), 100, &mut out);
        for _ in 0..DRILL_PAUSE {
            sim.step_bodies(&mut out);
            let b = sim.state.bodies[0];
            assert!(b.burrowing);
            assert_eq!((b.px(), b.vx, b.vy), ((130, 24), 0, 0));
            assert_eq!(sim.cell_mat(130, 24), Some(MatId(1)));
        }
        sim.step_bodies(&mut out);
        assert_eq!(sim.state.bodies[0].px(), (134, 24));
        assert_eq!(sim.cell_mat(132, 26), Some(MatId::AIR));
        assert_eq!(sim.cell_mat(132, 29), Some(MatId(1)));
        assert_eq!(sim.cell_mat(135, 24), Some(MatId(1)));
        sim.step_bodies(&mut out);
        sim.step_bodies(&mut out);
        let b = sim.state.bodies[0];
        assert_eq!((b.px(), b.vx, b.vy), ((142, 25), 0, 0));
        assert!(!b.burrowing);
        assert!((130..142).all(|x| sim.cell_mat(x, 24) == Some(MatId::AIR)));
        let mut hops = 0;
        let impact = impact.unwrap();
        for tick in b.age + 1..=impact.tick {
            sim.step_bodies(&mut out);
            if tick < impact.tick {
                let ball = sim.state.bodies[0];
                let p = path[usize::from(tick - 1)];
                assert_eq!(ball.px(), (p.x, p.y));
                if ball.vy < 0 && ball.px().1 == 62 {
                    hops += 1;
                }
            }
        }
        assert_eq!(hops, 1);
        assert!(sim.state.bodies.is_empty());
    }

    #[test]
    fn ball_falling_back_through_its_bore_matches_preview() {
        let (mut sim, mut o, node) = ball_lane(0, &[0, 1]);
        o.x = 135;
        o.y = 42;
        let mut path = Vec::new();
        let (_, impact) =
            sim.trace_preview_copy(&o, &node, (0, -Q14), 100, 100, &mut path, None, None);
        let impact = impact.unwrap();
        assert_eq!(impact.at, Px { x: 135, y: 62 });
        let mut out = Vec::new();
        sim.launch(o, 0, &node, (0, -Q14), 100, &mut out);
        for tick in 1..=impact.tick {
            sim.step_bodies(&mut out);
            if tick < impact.tick {
                let p = path[usize::from(tick - 1)];
                assert_eq!(sim.state.bodies[0].px(), (p.x, p.y));
            }
        }
        assert!(sim.state.bodies.is_empty());
    }

    #[test]
    fn ball_bounce_fork_inherits_budget_and_preview_tracks_lead() {
        for surface in [0, 85] {
            let (mut sim, mut o, node) = ball_lane(surface, &[0, 2, 2, 2, 2, 2, 3, 4]);
            o.y = 61;
            assert_eq!((node.bounces, node.split, node.trigger), (5, 2, None));
            let mut path = Vec::new();
            sim.trace_preview_copy(&o, &node, (0, Q14), 100, 100, &mut path, None, None);
            let mut out = Vec::new();
            sim.launch(o, 0, &node, (0, Q14), 100, &mut out);
            for age in 1..=BODY_LIFETIME {
                sim.step_bodies(&mut out);
                if age == 1 {
                    let [a, b] = sim.state.bodies.as_slice() else {
                        panic!("expected one pair")
                    };
                    assert_eq!((a.bounces, b.bounces), (4, 4));
                    assert_eq!(a.vx, -b.vx);
                    assert!(b.vx != 0 && a.vy < 0 && b.vy < 0);
                }
                assert!(sim.state.bodies.len() <= 32);
                for b in &sim.state.bodies {
                    // The children share the flight time that is left.
                    assert!(b.age <= age && b.node.share == 1 << (5 - b.bounces));
                    if b.id == 0
                        && let Some(p) = path.get(usize::from(age - 1))
                    {
                        assert_eq!(b.px(), (p.x, p.y));
                    }
                }
                if sim.state.bodies.is_empty() {
                    break;
                }
            }
            let spawns = out
                .iter()
                .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
                .count();
            assert_eq!(spawns, 32, "surface bounce {surface}");
            assert!(sim.state.bodies.is_empty());
        }
    }

    #[test]
    fn grammar_compiles_to_a_cast_tree() {
        let t = tables();
        let n = compile(&t, &wand(&[MOD, BOLT, IMPACT, CRYO, BOLT]), false).unwrap();
        assert_eq!(n.len(), 2);
        // Modifiers apply only to the cast they precede.
        assert_eq!((n[0].damage, n[0].bounces, n[0].cryo), (15, 2, false));
        assert_eq!((n[1].damage, n[1].bounces, n[1].cryo), (30, 0, true));
        assert_eq!(n[0].trigger, Some(TriggerKind::OnImpact));
        assert_eq!(n[1].trigger, None);
        let chain = compile(&t, &wand(&[BOLT, IMPACT, BOLT, FUSE, BOLT]), false).unwrap();
        assert_eq!(chain[1].trigger, Some(TriggerKind::Timer { ticks: 90 }));
        assert_eq!(volley(&chain, 2, false).len(), 1);
        for rail in [[BOLT, MOD], [BOLT, IMPACT], [IMPACT, BOLT]] {
            let plain = compile(&t, &wand(&rail), false).unwrap();
            assert_eq!(plain[0].damage, 30);
            assert_eq!(plain[0].trigger, None);
        }
        assert!(compile(&t, &wand(&[MOD]), false).is_none());
    }

    #[test]
    fn every_short_rail_has_consistent_targets_and_bounded_groups() {
        let t = tables();
        let alphabet = [MOD, TRIPLE, IMPACT, FUSE, BOLT];
        for len in 1..=5 {
            for mut code in 0..alphabet.len().pow(len as u32) {
                let ids: Vec<_> = (0..len)
                    .map(|_| {
                        let m = alphabet[code % alphabet.len()];
                        code /= alphabet.len();
                        m
                    })
                    .collect();
                let rail = wand(&ids);
                let targets = crate::rune_targets(&t, &rail);
                let nodes = compile(&t, &rail, false);
                assert_eq!(nodes.is_some(), ids.contains(&BOLT));
                let Some(nodes) = nodes else { continue };
                let links = ids
                    .iter()
                    .zip(targets)
                    .filter(|(id, target)| matches!(**id, IMPACT | FUSE) && target.is_some())
                    .count();
                assert_eq!(links, nodes.iter().filter(|n| n.trigger.is_some()).count());
                assert!(links <= usize::from(crate::MAX_TRIGGERS));
                let counts = spell_shot_counts(&t, &rail);
                let mut predicted = counts.iter().copied().filter(|&n| n > 0);
                for stage in 0..=links as u8 {
                    let group = volley(&nodes, stage, false);
                    assert!(!group.is_empty());
                    let n = nodes
                        .split_inclusive(|s| s.trigger.is_some())
                        .nth(usize::from(stage))
                        .unwrap()
                        .len();
                    let actual: u8 = group.iter().map(|(shot, _)| shot.copies).sum();
                    assert_eq!(
                        predicted.by_ref().take(n).sum::<u8>(),
                        actual,
                        "{ids:?} stage {stage}"
                    );
                    assert!(
                        group
                            .iter()
                            .map(|(n, _)| usize::from(n.copies))
                            .sum::<usize>()
                            <= 11
                    );
                }
                assert!(predicted.next().is_none());
                assert!(volley(&nodes, links as u8 + 1, false).is_empty());
            }
        }
    }

    #[test]
    fn fan_counts_identify_the_exact_delivery_and_stop_at_each_link() {
        let t = tables();
        let counts = |ids: &[u8]| {
            let shots = spell_shot_counts(&t, &wand(ids));
            assert!(shots[ids.len()..].iter().all(|&n| n == 0));
            shots[..ids.len()].to_vec()
        };
        assert_eq!(counts(&[TRIPLE, BOLT, BOLT]), [0, 2, 1]);
        assert_eq!(counts(&[BOLT, TRIPLE, BOLT]), [1, 0, 3]);
        assert_eq!(counts(&[TRIPLE, BOLT, FUSE, BOLT, BOLT]), [0, 3, 0, 1, 1]);
        assert_eq!(counts(&[BOLT, FUSE, TRIPLE, BOLT, BOLT]), [1, 0, 0, 2, 1]);
        assert_eq!(counts(&[TRIPLE, BOLT, TRIPLE, BOLT, BOLT]), [0, 3, 0, 2, 1]);
        assert_eq!(counts(&[TRIPLE, BOLT, MOD]), [0, 3, 0]);
        assert_eq!(counts(&[TRIPLE]), [0]);
        assert_eq!(counts(&[BOLT; 6]), [1; 6]);
        assert_eq!(counts(&[u8::MAX, BOLT]), [0; 2]);
        assert_eq!(
            spell_shot_counts(&t, &wand(&[BOLT; crate::SPELL_MAX_MODULES + 1])),
            [0; crate::SPELL_MAX_MODULES]
        );
    }

    #[test]
    fn copies_split_the_direct_hit_cap() {
        let mut t = tables();
        t.modules[usize::from(BOLT)].stats.damage = 200;
        let five_mod = t.modules.len() as u8;
        t.modules.push(module(
            ModuleKind::Modifier,
            vec![
                StatMod::Copies(5),
                StatMod::Spread(6554),
                StatMod::CellsPct(65),
            ],
            vec![],
        ));
        let nine_mod = t.modules.len() as u8;
        t.modules.push(module(
            ModuleKind::Modifier,
            vec![StatMod::Copies(9)],
            vec![],
        ));
        let mixed = compile(&t, &wand(&[TRIPLE, BOLT, BOLT]), false).unwrap();
        let rays = volley(&mixed, 0, false);
        assert_eq!(rays.len(), 3);
        assert_eq!(rays.iter().map(|(n, _)| n.damage).sum::<u16>(), DIRECT_CAP);
        let one = compile(&t, &wand(&[BOLT]), false).unwrap();
        assert_eq!(one[0].damage, DIRECT_CAP);
        let one_ult = compile(&t, &wand(&[BOLT]), true).unwrap();
        assert_eq!(one_ult[0].damage, ULTIMATE_DIRECT_CAP);
        let three = compile(&t, &wand(&[TRIPLE, BOLT]), false).unwrap();
        assert_eq!((three[0].copies, three[0].damage), (3, DIRECT_CAP / 3));
        assert_eq!(three[0].cells, 60);
        // 5-copy Ultimate: 65 / 5 = 13 direct damage per copy (`artificer-spec.md` §2).
        let five_ult = compile(&t, &wand(&[five_mod, BOLT]), true).unwrap();
        assert_eq!(
            (five_ult[0].copies, five_ult[0].damage),
            (5, ULTIMATE_DIRECT_CAP / 5)
        );
        assert_eq!(five_ult[0].damage, 13);
        assert_eq!(five_ult[0].cells, 65);
        // Copies above 5 clamp to 5, and a later Copies replaces an earlier one (non-multiplying).
        let clamped = compile(&t, &wand(&[five_mod, nine_mod, BOLT]), true).unwrap();
        assert_eq!((clamped[0].copies, clamped[0].damage), (5, 13));
        let replaced = compile(&t, &wand(&[five_mod, TRIPLE, BOLT]), true).unwrap();
        assert_eq!(
            (replaced[0].copies, replaced[0].damage),
            (3, ULTIMATE_DIRECT_CAP / 3)
        );
        // Triggered payload inherits the slot's direct cap (standard 45 vs Ultimate 65).
        let std_chain = compile(&t, &wand(&[BOLT, IMPACT, BOLT]), false).unwrap();
        assert_eq!((std_chain[0].damage, std_chain[1].damage), (45, 45));
        let ult_chain = compile(&t, &wand(&[BOLT, IMPACT, five_mod, BOLT]), true).unwrap();
        assert_eq!((ult_chain[0].damage, ult_chain[1].damage), (65, 13));
    }

    #[test]
    fn stacked_pct_multipliers_saturate_without_overflow() {
        let mut t = tables();
        let huge = t.modules.len() as u8;
        t.modules.push(module(
            ModuleKind::Modifier,
            vec![
                StatMod::DamagePct(u16::MAX),
                StatMod::ImpulsePct(u16::MAX),
                StatMod::GravityPct(u16::MAX),
                StatMod::CraterPct(u16::MAX),
                StatMod::CellsPct(u16::MAX),
            ],
            vec![],
        ));
        let nodes = compile(&t, &wand(&[huge, huge, huge, huge, BOLT]), true).unwrap();
        assert_eq!(nodes[0].damage, ULTIMATE_DIRECT_CAP);
        assert_eq!(nodes[0].impulse_pct, u16::MAX);
        assert_eq!(nodes[0].gravity_pct, u16::MAX);
        assert_eq!(nodes[0].crater_pct, u16::MAX);
        assert_eq!(nodes[0].cells, u16::MAX);
    }

    #[test]
    fn fan_is_symmetric_and_the_lead_copy_is_the_centre() {
        let t = tables();
        let n = compile(&t, &wand(&[TRIPLE, BOLT]), false).unwrap()[0];
        let d = aim_dir(0);
        assert_eq!(copy_dir(d, &n, lead_copy(&n)), d);
        let (a, b) = (copy_dir(d, &n, 0), copy_dir(d, &n, 2));
        assert_eq!(a.0, b.0);
        assert_eq!(a.1, -b.1);
        assert!(a.1 > 0, "copy 0 is the lower edge of the fan");
    }

    #[test]
    fn spell_blast_radius_applies_crater_pct_and_cap() {
        let mut t = tables();
        t.blasts.push(crate::tables::BlastProps {
            name: "bomb".into(),
            radius: 9,
            power: 120,
            damage: 12,
            impulse: 1024,
            debris: None,
            ignite_pct: 0,
            halo_spawn: None,
            shatter: false,
        });
        let bomb_mod = t.modules.len() as u8;
        t.modules.push(ModuleProps {
            id: "lobbed_bomb".into(),
            kind: ModuleKind::Delivery(DeliveryKind::Lob),
            pts: 3,
            stats: ModuleStats {
                blast: Some(0),
                ..ModuleStats::default()
            },
            mods: vec![],
            behaviours: vec![],
            materials: vec![],
            ultimate_only: false,
        });
        let mortar_mod = t.modules.len() as u8;
        t.modules.push(ModuleProps {
            id: "heavy_mortar".into(),
            kind: ModuleKind::Modifier,
            pts: 2,
            stats: ModuleStats::default(),
            mods: vec![StatMod::CraterPct(135)],
            behaviours: vec![],
            materials: vec![],
            ultimate_only: false,
        });
        assert_eq!(spell_blast_radius(&t, &wand(&[BOLT])), None);
        assert_eq!(spell_blast_radius(&t, &wand(&[bomb_mod])), Some(9));
        assert_eq!(
            spell_blast_radius(&t, &wand(&[mortar_mod, bomb_mod])),
            Some(12)
        );
        // Triggered payload blast also uses its own stage's CraterPct.
        assert_eq!(
            spell_blast_radius(&t, &wand(&[BOLT, IMPACT, mortar_mod, bomb_mod])),
            Some(12)
        );
    }
}
