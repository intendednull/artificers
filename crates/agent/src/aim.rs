//! Aim preview (tech §5.3, CD §5.2): the deterministic trajectory of a cast, integrated exactly
//! as the sim integrates bodies, against the grid and wizards as they are now.
//!
//! The HUD draws the first 0.6 s ([`HUD_TICKS`]); bots run it to impact. It is a **mirror** of
//! `sim`'s `Shot::compile`, `spawn_shot` and `step_bodies` (A2): the constants below are copied
//! from `sim/src/sim/actors.rs` and `tests::preview_matches_the_sim` fails if they drift. Fable
//! is ruling on a sim-owned `preview_shot` that would replace this mirror.
//!
//! What the mirror cannot see: terrain the cast itself changes in flight (the grid is frozen),
//! wizards moving during the flight, bodies pushed by other explosions, and anything A3's spell
//! compiler adds after the first delivery (triggers, payloads, homing).

use sim::tables::{DeliveryKind, ModuleKind, StatMod};
use sim::trig::{Q14, cos, sin};
use sim::{Angle, Fx, MatId, ModuleRef, Px, Sim, Tables, WizardId};

use crate::world::{blocks, mat_at};

/// The HUD arc: 0.6 s at 60 Hz (CD §5.2).
pub const HUD_TICKS: u32 = 36;

// Mirrored from sim/src/sim/actors.rs (A2). Keep in step; the test against the sim checks.
const GRAVITY: Fx = 48;
const WIND_ACCEL: i32 = 8;
const MAX_SPEED: Fx = 12 * 256;
const BOLT_SPEED: Fx = 9 * 256;
const LOB_SPEED: Fx = 6 * 256;
/// A body that has hit nothing after this many ticks detonates where it is.
pub const BODY_LIFETIME: u32 = 600;

/// The first delivery of a wand and the stat modifiers before it (mirror of `Shot::compile`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShotParams {
    /// Delivery module index.
    pub module: u8,
    pub speed: Fx,
    pub gravity_pct: u16,
    pub wind_pct: u16,
    pub damage: u16,
    /// Index into `Tables::blasts`.
    pub blast: Option<u8>,
    pub bounces: u8,
    pub copies: u8,
    pub spread: Angle,
}

impl ShotParams {
    /// `None` when the wand has no delivery module (the sim rejects such a cast as `BadWand`).
    pub fn of_wand(t: &Tables, wand: &[ModuleRef]) -> Option<ShotParams> {
        let (mut dmg_pct, mut grav_pct) = (100u32, 100u32);
        let (mut bounces, mut copies, mut spread) = (0u8, 1u8, 0u16);
        for mref in wand {
            let m = t.modules.get(usize::from(mref.module))?;
            for md in &m.mods {
                match *md {
                    StatMod::Copies(n) => copies = n.clamp(1, 3),
                    StatMod::Spread(a) => spread = a,
                    StatMod::DamagePct(p) => dmg_pct = dmg_pct * u32::from(p) / 100,
                    StatMod::GravityPct(p) => grav_pct = grav_pct * u32::from(p) / 100,
                    StatMod::Bounces(n) => bounces = bounces.saturating_add(n),
                    StatMod::ImpulsePct(_) | StatMod::CraterPct(_) | StatMod::CellsPct(_) => {}
                }
            }
            if let ModuleKind::Delivery(kind) = m.kind {
                let s = m.stats;
                let speed = match (s.speed, kind) {
                    (v, _) if v > 0 => v,
                    (_, DeliveryKind::Bolt) => BOLT_SPEED,
                    _ => LOB_SPEED,
                };
                let pct = |v: u32, p: u32| u16::try_from(v * p / 100).unwrap_or(u16::MAX);
                return Some(ShotParams {
                    module: mref.module,
                    speed: speed.min(MAX_SPEED),
                    gravity_pct: pct(u32::from(s.gravity_pct), grav_pct),
                    wind_pct: s.wind_pct,
                    damage: pct(u32::from(s.damage), dmg_pct),
                    blast: s.blast,
                    bounces: bounces.saturating_add(s.bounces),
                    copies,
                    spread,
                });
            }
        }
        None
    }

    /// Launch angle of copy `k` (mirror of `spawn_shot`).
    pub fn copy_angle(&self, aim: Angle, k: u8) -> Angle {
        let n = self.copies.max(1);
        if n == 1 {
            return aim;
        }
        let off =
            i32::from(self.spread) * i32::from(k) / i32::from(n - 1) - i32::from(self.spread) / 2;
        aim.wrapping_add(off as u16) // wrapping angle arithmetic, as the sim
    }
}

/// How a previewed flight ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewEnd {
    /// Still flying after the requested ticks.
    Flying,
    /// Hit a blocking cell (out of bounces).
    Terrain { at: Px, mat: MatId },
    /// Hit a wizard's hitbox.
    Wizard { at: Px, wizard: WizardId },
    /// Left the grid (sides or bottom): no effect.
    OffGrid,
    /// Lifetime ran out: detonates where it is.
    Expired { at: Px },
}

impl PreviewEnd {
    /// Where the shot takes effect, if anywhere.
    pub fn at(&self) -> Option<Px> {
        match *self {
            PreviewEnd::Terrain { at, .. }
            | PreviewEnd::Wizard { at, .. }
            | PreviewEnd::Expired { at } => Some(at),
            PreviewEnd::Flying | PreviewEnd::OffGrid => None,
        }
    }
}

/// One previewed flight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    /// Pixel position after each tick of flight (index 0 = after the cast tick), while the body
    /// still exists. A body consumed on a tick has no point for that tick.
    pub points: Vec<Px>,
    pub end: PreviewEnd,
}

/// Where the sim spawns a cast: the caster's hitbox centre.
#[derive(Clone, Copy, Debug)]
pub struct Launch {
    pub owner: WizardId,
    pub from: Px,
    /// Wind in signed percent, from `TurnView::wind`.
    pub wind: i8,
    /// `MatchConfig::gravity.pct()`.
    pub gravity_pct: u16,
}

impl Launch {
    /// The active wizard of `sim`, launching now.
    pub fn now(sim: &Sim, gravity_pct: u16, owner: WizardId) -> Option<Launch> {
        let w = sim.wizards().into_iter().find(|w| w.id == owner)?;
        Some(Launch {
            owner,
            from: w.pos,
            wind: sim.turn().wind,
            gravity_pct,
        })
    }
}

/// Previews copy 0 (the centre copy for an odd count) of `shot` cast along `aim` at `power`
/// percent, for at most `ticks` ticks.
pub fn preview(
    sim: &Sim,
    launch: &Launch,
    shot: &ShotParams,
    aim: Angle,
    power: u8,
    ticks: u32,
) -> Preview {
    let k = if shot.copies >= 3 { 1 } else { 0 };
    preview_copy(sim, launch, shot, shot.copy_angle(aim, k), power, ticks)
}

/// Previews one body launched at exactly `angle` (no spread applied).
pub fn preview_copy(
    sim: &Sim,
    launch: &Launch,
    shot: &ShotParams,
    angle: Angle,
    power: u8,
    ticks: u32,
) -> Preview {
    let wizards: Vec<_> = sim.wizards().into_iter().filter(|w| w.alive).collect();
    let contains = |w: &sim::WizardView, x: i32, y: i32| {
        let (px, py) = crate::world::top_left(w);
        x >= px && x < px + crate::world::W && y >= py && y < py + crate::world::H
    };
    let owner = wizards.iter().find(|w| w.id == launch.owner).copied();
    let clamp = |v: Fx| v.clamp(-MAX_SPEED, MAX_SPEED);
    let gravity = GRAVITY * i32::from(launch.gravity_pct) / 100;
    let wind = i32::from(launch.wind);
    let speed = shot.speed * i32::from(power.clamp(1, 100)) / 100;
    let (mut x, mut y) = ((launch.from.x << 8) | 0x80, (launch.from.y << 8) | 0x80);
    let (mut vx, mut vy) = (speed * cos(angle) / Q14, -speed * sin(angle) / Q14);
    let mut bounces = shot.bounces;
    let mut armed = false;
    let mut points = Vec::with_capacity(ticks.min(BODY_LIFETIME) as usize);
    for age in 1..=ticks.min(BODY_LIFETIME) {
        vy = clamp(vy + gravity * i32::from(shot.gravity_pct) / 100);
        vx = clamp(vx + WIND_ACCEL * wind * i32::from(shot.wind_pct) / 10_000);
        let (x0, y0) = (x >> 8, y >> 8);
        let (nx, ny) = (x + vx, y + vy);
        let (dx, dy) = ((nx >> 8) - x0, (ny >> 8) - y0);
        let n = dx.abs().max(dy.abs());
        let (mut lx, mut ly) = (x0, y0);
        let mut bounced = false;
        for k in 1..=n {
            let (cx, cy) = (x0 + dx * k / n, y0 + dy * k / n);
            let (gw, gh) = sim.size();
            if cx < 0 || cx >= i32::from(gw) || cy >= i32::from(gh) {
                return Preview {
                    points,
                    end: PreviewEnd::OffGrid,
                };
            }
            if let Some(w) = wizards
                .iter()
                .find(|w| (armed || w.id != launch.owner) && contains(w, cx, cy))
            {
                return Preview {
                    points,
                    end: PreviewEnd::Wizard {
                        at: Px { x: cx, y: cy },
                        wizard: w.id,
                    },
                };
            }
            if !armed && owner.is_none_or(|o| !contains(&o, cx, cy)) {
                armed = true;
            }
            if blocks(sim, cx, cy) {
                if bounces > 0 {
                    bounces -= 1;
                    let hx = blocks(sim, cx, ly);
                    let hy = blocks(sim, lx, cy);
                    if hx || !hy {
                        vx = -vx * 3 / 4;
                    }
                    if hy || !hx {
                        vy = -vy * 3 / 4;
                    }
                    x = (lx << 8) | 0x80;
                    y = (ly << 8) | 0x80;
                    bounced = true;
                    break;
                }
                return Preview {
                    points,
                    end: PreviewEnd::Terrain {
                        at: Px { x: cx, y: cy },
                        mat: mat_at(sim, cx, cy).unwrap_or(MatId::AIR),
                    },
                };
            }
            (lx, ly) = (cx, cy);
        }
        if !bounced {
            x = nx;
            y = ny;
        }
        if age >= BODY_LIFETIME {
            return Preview {
                points,
                end: PreviewEnd::Expired {
                    at: Px {
                        x: x >> 8,
                        y: y >> 8,
                    },
                },
            };
        }
        points.push(Px {
            x: x >> 8,
            y: y >> 8,
        });
    }
    Preview {
        points,
        end: PreviewEnd::Flying,
    }
}

/// The mirror of A3's `Sim::preview_shot` (Fable's ruling), same contract: the lead projectile of
/// a cast of `wand` (0-based) by `wizard` from where it stands now, for at most `max_ticks`
/// (clamped to 600), into `out` (reused; `path` is cleared). Cooldown and mana do not block a
/// preview. `Err` only for an unknown wizard (`BadTarget`), a bad wand, bad power, or a wizard
/// that cannot cast. When A3 lands, this becomes a call to `sim.preview_shot(..)`.
#[allow(clippy::too_many_arguments)]
pub fn shot_preview(
    sim: &Sim,
    info: &crate::MatchInfo,
    wizard: WizardId,
    wand: u8,
    aim: Angle,
    power: u8,
    max_ticks: u16,
    out: &mut sim::ShotPreview,
) -> Result<(), sim::RejectReason> {
    use sim::{PreviewHit, PreviewImpact, RejectReason};
    out.path.clear();
    out.instant = false;
    out.impact = None;
    out.overcast = false;
    let w = sim
        .wizards()
        .into_iter()
        .find(|w| w.id == wizard)
        .ok_or(RejectReason::BadTarget)?;
    if wand > 3 {
        return Err(RejectReason::BadWand);
    }
    if !(1..=100).contains(&power) {
        return Err(RejectReason::BadPower);
    }
    if !w.alive || w.hp == 0 {
        return Err(RejectReason::CannotCast);
    }
    let book = w
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let costs = sim::validate_spellbook(sim.tables(), book).map_err(|_| RejectReason::BadWand)?;
    let shot = ShotParams::of_wand(sim.tables(), &book.wands[usize::from(wand)].0)
        .ok_or(RejectReason::BadWand)?;
    out.overcast = costs[usize::from(wand)].mana > u16::from(w.mana);
    let launch = Launch {
        owner: wizard,
        from: w.pos,
        wind: sim.turn().wind,
        gravity_pct: info.config.gravity.pct(),
    };
    let p = preview(
        sim,
        &launch,
        &shot,
        aim,
        power,
        u32::from(max_ticks.min(600)),
    );
    let tick = u16::try_from(p.points.len() + 1).unwrap_or(u16::MAX);
    let last = p.points.last().copied().unwrap_or(w.pos);
    out.impact = match p.end {
        PreviewEnd::Flying => None,
        PreviewEnd::Terrain { at, mat } => Some(PreviewImpact {
            tick,
            at,
            hit: PreviewHit::Terrain(mat),
        }),
        PreviewEnd::Wizard { at, wizard } => Some(PreviewImpact {
            tick,
            at,
            hit: PreviewHit::Wizard(wizard),
        }),
        PreviewEnd::OffGrid => Some(PreviewImpact {
            tick,
            at: last,
            hit: PreviewHit::OutOfBounds,
        }),
        PreviewEnd::Expired { at } => Some(PreviewImpact {
            tick,
            at,
            hit: PreviewHit::Terrain(mat_at(sim, at.x, at.y).unwrap_or(MatId::AIR)),
        }),
    };
    out.path = p.points;
    Ok(())
}
