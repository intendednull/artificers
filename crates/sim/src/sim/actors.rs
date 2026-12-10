//! Wizards and bodies (tech §2.5, CD §1.2): axis-aligned boxes swept against the grid one pixel
//! at a time, plus explosion damage and knockback, stains and contact damage (tech §2.6 steps
//! 2, 3, 4 and 6).
//!
//! Bodies collide with the grid, not with each other; the only body–wizard interaction is a
//! projectile's hit test against wizard hitboxes. Wizards pass through each other.

use serde::{Deserialize, Serialize};

use super::Sim;
use super::ca::Effect;
use crate::tables::{ModuleKind, StatusKind};
use crate::trig::{Q14, cos, isqrt, sin};
use crate::{
    Angle, BodyId, DamageKind, FOOTSTEP_PX, Fx, MatId, Phase, Px, STATUS_KINDS, SimEvent, Tables,
    WIZARD_H, WIZARD_W, WizardId,
};

// ------------------------------------------------------------------------ tuning (TUNE(neon))

/// Walk speed, px/tick in Fx (60 px/s).
const WALK: Fx = 256;
/// Panic Sprint in `Retreat` (CD §1.3: +25 %).
const PANIC_PCT: i32 = 125;
/// Walking while at least half submerged in a liquid.
const LIQUID_WALK_PCT: i32 = 60;
/// Gravity at 100 %, Fx/tick² (0.19 px/tick²).
const GRAVITY: Fx = 48;
/// Hover thrust, Fx/tick², applied against gravity (net 0.16 px/tick² upward at 100 % gravity).
const HOVER_THRUST: Fx = 88;
/// Fastest hover climb, Fx/tick.
const HOVER_MAX_UP: Fx = 2 * 256;
/// Full hover gauge in hundredths of a unit (100 units, CD §1.2).
pub(super) const HOVER_FULL: u16 = 10_000;
/// Hover drain per tick in hundredths: a full gauge lasts about 2 s of thrust.
const HOVER_DRAIN: u16 = 84;
/// Horizontal acceleration under air control, Fx/tick².
const AIR_CONTROL: Fx = 16;
/// Ground friction on a sliding (knocked-back) wizard, Fx/tick².
const GROUND_DECEL: Fx = 48;
/// Speed cap for wizards and bodies, so sweeps are bounded (tech §2.5: 12 px/tick).
const MAX_SPEED: Fx = 12 * 256;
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
/// Below this speed a wizard counts as at rest for quiescence, Fx/tick.
pub(super) const REST_SPEED: Fx = 64;
/// How far a buried wizard is lifted out of the terrain per tick, at most.
const UNSTICK_PX: i32 = 24;
/// Bodies alive at once (tech §3.4, INV-8).
pub(super) const MAX_BODIES: usize = 256;
/// A projectile that has not hit anything after this many ticks detonates where it is.
const BODY_LIFETIME: u16 = 600;
/// Wind acceleration on a body at wind 100 % and `wind_pct` 100, Fx/tick².
const WIND_ACCEL: i32 = 8;
/// Explosions reach this far beyond their crater radius (half a wizard's height).
const BLAST_REACH: i32 = 8;
/// Fallback launch speeds when a module's `speed` is 0, Fx/tick.
const BOLT_SPEED: Fx = 9 * 256;
const LOB_SPEED: Fx = 6 * 256;
/// Direct-hit knockback for projectiles without a blast, Fx/tick.
const HIT_IMPULSE: Fx = 256;
/// Stain gauges lose this much at the start of their wizard's own turn (so a full stain
/// lasts two turns, CD §2.3 "Burning lasts 2 turns").
pub(super) const STAIN_DECAY_PER_TURN: u8 = 50;
/// No seat: a sandbox training dummy.
pub(super) const NO_SEAT: u8 = u8::MAX;

const W: i32 = WIZARD_W as i32;
const H: i32 = WIZARD_H as i32;

// ------------------------------------------------------------------------ state

/// A wizard (state). `x`, `y` are the top-left of the 8×14 hitbox in Fx.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Wizard {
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
    pub mana: u8,
    /// Hundredths of a hover unit, `0..=HOVER_FULL`.
    pub hover: u16,
    pub stains: [u8; STATUS_KINDS],
    pub cooldowns: [u8; 4],
    pub swift_cd: u8,
    pub grounded: bool,
    pub hovering: bool,
    pub alive: bool,
    /// Highest (smallest) top row since the wizard was last supported, for fall damage.
    pub fall_top: i32,
    /// Pixels walked since the last footstep.
    pub stride: u16,
    /// Contact damage owed, in HP/60.
    pub contact_acc: u16,
    /// Consecutive ticks spent overlapping terrain (INV-6).
    pub stuck: u8,
}

impl Wizard {
    pub(super) fn new(id: u8, seat: u8, team: u8, feet: (u16, u16), hp: u16) -> Wizard {
        let px = i32::from(feet.0) - W / 2;
        let py = i32::from(feet.1) - (H - 1);
        Wizard {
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
            mana: 100,
            hover: HOVER_FULL,
            stains: [0; STATUS_KINDS],
            cooldowns: [0; 4],
            swift_cd: 0,
            grounded: false,
            hovering: false,
            alive: true,
            fall_top: py,
            stride: 0,
            contact_acc: 0,
            stuck: 0,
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

    fn contains(&self, x: i32, y: i32) -> bool {
        let (px, py) = self.px();
        x >= px && x < px + W && y >= py && y < py + H
    }

    /// Alive and above 0 HP: can act, counts for the win check.
    pub(super) fn standing(&self) -> bool {
        self.alive && self.hp > 0
    }
}

/// A projectile body (state).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Body {
    pub id: u32,
    pub owner: u8,
    pub module: u8,
    pub x: Fx,
    pub y: Fx,
    pub vx: Fx,
    pub vy: Fx,
    pub gravity_pct: u16,
    pub wind_pct: u16,
    pub damage: u16,
    pub blast: Option<u8>,
    pub impulse_pct: u16,
    pub bounces: u8,
    pub age: u16,
    /// Has left the owner's hitbox; until then it cannot hit its owner.
    pub armed: bool,
}

/// What a cast spawns, compiled from a wand (A2: the first delivery and the stat modifiers
/// before it; triggers and payloads are A3's spell compiler).
#[derive(Clone, Copy, Debug)]
pub(super) struct Shot {
    pub module: u8,
    pub speed: Fx,
    pub gravity_pct: u16,
    pub wind_pct: u16,
    pub damage: u16,
    pub blast: Option<u8>,
    pub impulse_pct: u16,
    pub bounces: u8,
    pub copies: u8,
    pub spread: Angle,
}

impl Shot {
    pub(super) fn compile(t: &Tables, wand: &[crate::ModuleRef]) -> Option<Shot> {
        use crate::tables::{DeliveryKind, StatMod};
        let (mut dmg_pct, mut imp_pct, mut grav_pct) = (100u32, 100u32, 100u32);
        let (mut bounces, mut copies, mut spread) = (0u8, 1u8, 0u16);
        for mref in wand {
            let m = t.modules.get(usize::from(mref.module))?;
            for md in &m.mods {
                match *md {
                    StatMod::Copies(n) => copies = n.clamp(1, 3),
                    StatMod::Spread(a) => spread = a,
                    StatMod::DamagePct(p) => dmg_pct = dmg_pct * u32::from(p) / 100,
                    StatMod::ImpulsePct(p) => imp_pct = imp_pct * u32::from(p) / 100,
                    StatMod::GravityPct(p) => grav_pct = grav_pct * u32::from(p) / 100,
                    StatMod::Bounces(n) => bounces = bounces.saturating_add(n),
                    StatMod::CraterPct(_) | StatMod::CellsPct(_) => {}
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
                return Some(Shot {
                    module: mref.module,
                    speed: speed.min(MAX_SPEED),
                    gravity_pct: pct(u32::from(s.gravity_pct), grav_pct),
                    wind_pct: s.wind_pct,
                    damage: pct(u32::from(s.damage), dmg_pct),
                    blast: s.blast,
                    impulse_pct: pct(100, imp_pct),
                    bounces: bounces.saturating_add(s.bounces),
                    copies,
                    spread,
                });
            }
        }
        None
    }
}

fn clamp_speed(v: Fx) -> Fx {
    v.clamp(-MAX_SPEED, MAX_SPEED)
}

fn hurt(w: &mut Wizard, amount: u16, kind: DamageKind, out: &mut Vec<SimEvent>) {
    if amount == 0 || !w.alive {
        return;
    }
    w.hp = w.hp.saturating_sub(amount);
    out.push(SimEvent::Damage {
        wizard: WizardId(w.id),
        amount,
        kind,
        at: w.centre(),
    });
}

fn impact_damage(excess: i32, per: i32) -> u16 {
    let extra = (excess / per.max(1)).clamp(0, i32::from(IMPACT_MAX - IMPACT_MIN));
    IMPACT_MIN + extra as u16 // ≤ 12
}

// ------------------------------------------------------------------------ grid queries

impl Sim {
    /// The cell at `(x, y)`, or `None` off the grid.
    fn cell_mat(&self, x: i32, y: i32) -> Option<MatId> {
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

    /// The hitbox at top-left `(px, py)` overlaps no blocking cell.
    fn free(&self, px: i32, py: i32) -> bool {
        (py..py + H).all(|y| (px..px + W).all(|x| !self.blocks(x, y)))
    }

    /// The material supporting a hitbox at `(px, py)`: the blocking cell under its centre, else
    /// the first under its bottom edge.
    pub(super) fn support_mat(&self, px: i32, py: i32) -> Option<MatId> {
        self.support(px, py)
    }

    fn support(&self, px: i32, py: i32) -> Option<MatId> {
        let y = py + H;
        core::iter::once(px + W / 2)
            .chain(px..px + W)
            .find(|&x| self.blocks(x, y))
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

    fn off_grid(&self, px: i32, py: i32) -> bool {
        let (w, h) = (i32::from(self.state.w), i32::from(self.state.h));
        py >= h || px + W <= 0 || px >= w
    }

    // -------------------------------------------------------------------- wizards (step 2)

    /// Moves every living wizard one tick. `intent` (buttons) applies to `active` only.
    pub(super) fn step_wizards(
        &mut self,
        active: Option<u8>,
        intent: u8,
        panic: bool,
        out: &mut Vec<SimEvent>,
    ) {
        for i in 0..self.state.wizards.len() {
            let mut w = self.state.wizards[i];
            if !w.alive {
                continue;
            }
            let my_intent = if active == Some(w.id) && w.hp > 0 {
                intent
            } else {
                0
            };
            self.step_wizard(&mut w, my_intent, panic, out);
            self.state.wizards[i] = w;
        }
    }

    fn step_wizard(&mut self, w: &mut Wizard, intent: u8, panic: bool, out: &mut Vec<SimEvent>) {
        use crate::buttons::{HOVER, LEFT, RIGHT};
        let (mut px, mut py) = w.px();

        // Buried (sand poured in, a painted wall): lift out, bounded (INV-6).
        if !self.free(px, py) {
            match (1..=UNSTICK_PX).find(|&d| self.free(px, py - d)) {
                Some(d) => {
                    py -= d;
                    w.y = (py << 8) | (w.y & 0xFF);
                    w.stuck = 0;
                }
                None => w.stuck = w.stuck.saturating_add(1),
            }
        } else {
            w.stuck = 0;
        }

        let grounded = self.support(px, py).is_some();
        let submerged = self.liquid_cells(px, py) * 2 >= W * H;
        let dir = i32::from(intent & RIGHT != 0) - i32::from(intent & LEFT != 0);
        if dir != 0 {
            w.facing_left = dir < 0;
        }

        // Horizontal intent.
        let mut speed = WALK;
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
                w.vx -= w.vx.signum() * w.vx.abs().min(GROUND_DECEL);
            }
        } else if dir != 0 && (w.vx * dir) < speed {
            w.vx = (w.vx + dir * AIR_CONTROL).clamp(-speed.max(w.vx.abs()), speed.max(w.vx.abs()));
        }

        // Vertical: hover, gravity.
        let gravity = GRAVITY * i32::from(self.state.config.gravity.pct()) / 100;
        w.hovering = intent & HOVER != 0 && w.hover > 0;
        if w.hovering {
            w.hover = w.hover.saturating_sub(HOVER_DRAIN);
            w.vy = (w.vy - HOVER_THRUST).max(-HOVER_MAX_UP);
            w.fall_top = py;
            self.stats.hover.count = self.stats.hover.count.saturating_add(1);
            self.stats.hover.x_sum = self
                .stats
                .hover
                .x_sum
                .saturating_add(u64::try_from(w.centre().x.max(0)).unwrap_or(0));
        }
        if grounded && w.vy >= 0 {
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
            if self.free(px + s, py) {
                px += s;
            } else if let Some(k) = (1..=STEP_UP).find(|&k| {
                (grounded || w.vy >= 0) && self.free(px + s, py - k) && self.free(px, py - k)
            }) {
                px += s;
                py -= k;
                w.y = (py << 8) | (w.y & 0xFF);
            } else {
                blocked_x = true;
                break;
            }
            walked += 1;
        }
        if blocked_x {
            let slam = w.vx.abs();
            w.vx = 0;
            w.x = (px << 8) | 0x80;
            if slam >= SLAM_SPEED {
                let dmg = impact_damage((slam - SLAM_SPEED) >> 8, 1);
                hurt(w, dmg, DamageKind::Impact, out);
            }
        } else {
            w.x = nx;
        }

        // Stay on the ground walking down a slope (snap down up to STEP_UP).
        if grounded
            && dir != 0
            && w.vy == 0
            && self.support(px, py).is_none()
            && let Some(k) = (1..=STEP_UP).find(|&k| self.support(px, py + k).is_some())
            && self.free(px, py + k)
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
            if self.free(px, py + s) {
                py += s;
            } else {
                blocked_y = true;
                break;
            }
        }
        if blocked_y {
            let landing = s > 0 && !grounded;
            let speed = u16::try_from(w.vy.max(0)).unwrap_or(u16::MAX);
            w.vy = 0;
            w.y = if s > 0 { (py << 8) | 0xFF } else { py << 8 };
            if landing {
                let mat = self.support(px, py).unwrap_or(MatId::AIR);
                out.push(SimEvent::Landed {
                    wizard: WizardId(w.id),
                    mat,
                    at: Px {
                        x: px + W / 2,
                        y: py + H,
                    },
                    speed,
                });
                let drop = py - w.fall_top;
                if drop > FALL_SAFE_PX {
                    let dmg = impact_damage(drop - FALL_SAFE_PX, 5);
                    hurt(w, dmg, DamageKind::Impact, out);
                }
            }
        } else {
            w.y = ny;
        }

        let now_grounded = self.support(px, py).is_some();
        if now_grounded || submerged {
            w.fall_top = py;
        } else {
            w.fall_top = w.fall_top.min(py);
        }
        w.grounded = now_grounded;

        // Footsteps.
        if grounded && now_grounded && dir != 0 && walked > 0 {
            w.stride += walked;
            if w.stride >= FOOTSTEP_PX {
                w.stride %= FOOTSTEP_PX;
                out.push(SimEvent::Footstep {
                    wizard: WizardId(w.id),
                    mat: self.support(px, py).unwrap_or(MatId::AIR),
                    at: Px {
                        x: px + W / 2,
                        y: py + H,
                    },
                });
            }
        }
    }

    // -------------------------------------------------------------------- casting

    /// Spawns a cast's projectiles from wizard `wi` along `aim` at `power` percent.
    pub(super) fn spawn_shot(
        &mut self,
        wi: usize,
        shot: Shot,
        aim: Angle,
        power: u8,
        out: &mut Vec<SimEvent>,
    ) {
        let Some(w) = self.state.wizards.get(wi).copied() else {
            return;
        };
        let c = w.centre();
        let speed = shot.speed * i32::from(power.clamp(1, 100)) / 100;
        let n = shot.copies.max(1);
        for k in 0..n {
            if self.state.bodies.len() >= MAX_BODIES {
                break;
            }
            let a = if n == 1 {
                aim
            } else {
                let off = i32::from(shot.spread) * i32::from(k) / i32::from(n - 1)
                    - i32::from(shot.spread) / 2;
                aim.wrapping_add(off as u16) // wrapping angle arithmetic
            };
            let id = self.state.next_body;
            self.state.next_body = self.state.next_body.wrapping_add(1);
            self.state.bodies.push(Body {
                id,
                owner: w.id,
                module: shot.module,
                x: (c.x << 8) | 0x80,
                y: (c.y << 8) | 0x80,
                vx: speed * cos(a) / Q14,
                vy: -speed * sin(a) / Q14,
                gravity_pct: shot.gravity_pct,
                wind_pct: shot.wind_pct,
                damage: shot.damage,
                blast: shot.blast,
                impulse_pct: shot.impulse_pct,
                bounces: shot.bounces,
                age: 0,
                armed: false,
            });
            out.push(SimEvent::BodySpawned {
                body: BodyId(id),
                at: c,
            });
        }
    }

    // -------------------------------------------------------------------- bodies (step 3)

    pub(super) fn step_bodies(&mut self, out: &mut Vec<SimEvent>) {
        let gravity = GRAVITY * i32::from(self.state.config.gravity.pct()) / 100;
        let wind = i32::from(self.state.wind);
        let mut i = 0;
        while i < self.state.bodies.len() {
            let mut b = self.state.bodies[i];
            b.age = b.age.saturating_add(1);
            b.vy = clamp_speed(b.vy + gravity * i32::from(b.gravity_pct) / 100);
            b.vx = clamp_speed(b.vx + WIND_ACCEL * wind * i32::from(b.wind_pct) / 10_000);
            let (x0, y0) = (b.x >> 8, b.y >> 8);
            let (nx, ny) = (b.x + b.vx, b.y + b.vy);
            let (dx, dy) = ((nx >> 8) - x0, (ny >> 8) - y0);
            let n = dx.abs().max(dy.abs());
            let mut done: Option<(i32, i32, Option<usize>)> = None;
            let mut gone = false;
            let mut bounced = false;
            let (mut lx, mut ly) = (x0, y0);
            for k in 1..=n {
                let (cx, cy) = (x0 + dx * k / n, y0 + dy * k / n);
                if self.off_grid_point(cx, cy) {
                    gone = true;
                    break;
                }
                // Wizard hit test (ascending id).
                let hit =
                    self.state.wizards.iter().position(|w| {
                        w.alive && (b.armed || w.id != b.owner) && w.contains(cx, cy)
                    });
                if let Some(wi) = hit {
                    done = Some((cx, cy, Some(wi)));
                    break;
                }
                if !b.armed
                    && let Some(o) = self.state.wizards.iter().find(|w| w.id == b.owner)
                    && !o.contains(cx, cy)
                {
                    b.armed = true;
                }
                if self.blocks(cx, cy) {
                    if b.bounces > 0 {
                        b.bounces -= 1;
                        let hx = self.blocks(cx, ly);
                        let hy = self.blocks(lx, cy);
                        if hx || !hy {
                            b.vx = -b.vx * 3 / 4;
                        }
                        if hy || !hx {
                            b.vy = -b.vy * 3 / 4;
                        }
                        b.x = (lx << 8) | 0x80;
                        b.y = (ly << 8) | 0x80;
                        bounced = true;
                    } else {
                        done = Some((cx, cy, None));
                    }
                    break;
                }
                (lx, ly) = (cx, cy);
            }
            if !bounced && done.is_none() {
                b.x = nx;
                b.y = ny;
            }
            if done.is_none() && !gone && b.age >= BODY_LIFETIME {
                done = Some((b.x >> 8, b.y >> 8, None));
            }
            if gone {
                self.state.bodies.remove(i);
                continue;
            }
            if let Some((hx, hy, wizard)) = done {
                self.state.bodies.remove(i);
                self.impact(&b, hx, hy, wizard, out);
                continue;
            }
            self.state.bodies[i] = b;
            i += 1;
        }
    }

    fn off_grid_point(&self, x: i32, y: i32) -> bool {
        let (w, h) = (i32::from(self.state.w), i32::from(self.state.h));
        x < 0 || x >= w || y >= h
    }

    fn impact(&mut self, b: &Body, x: i32, y: i32, wizard: Option<usize>, out: &mut Vec<SimEvent>) {
        let at = Px { x, y };
        out.push(SimEvent::Impact {
            body: BodyId(b.id),
            at,
            mat: self.cell_mat(x, y).unwrap_or(MatId::AIR),
        });
        if let Some(wi) = wizard {
            let mut w = self.state.wizards[wi];
            hurt(&mut w, b.damage, DamageKind::Impact, out);
            if b.blast.is_none() {
                let imp = HIT_IMPULSE * i32::from(b.impulse_pct) / 100;
                let len = isqrt((i64::from(b.vx).pow(2) + i64::from(b.vy).pow(2)) as u64).max(1);
                let len = i32::try_from(len).unwrap_or(i32::MAX);
                w.vx = clamp_speed(w.vx + imp * b.vx / len);
                w.vy = clamp_speed(w.vy + imp * b.vy / len);
            }
            self.state.wizards[wi] = w;
        }
        if let Some(blast) = b.blast {
            let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
            let ex = x.clamp(0, gw - 1) as u16; // clamped to the grid
            let ey = y.clamp(0, gh - 1) as u16;
            self.enqueue(Effect::Explode {
                x: ex,
                y: ey,
                blast,
                impulse_pct: b.impulse_pct,
            });
        }
    }

    // -------------------------------------------------------------------- explosions (step 4)

    /// Damage and knockback from an explosion at `(x, y)` to wizards and bodies in reach,
    /// falling off linearly from the centre (tech §2.6 step 4, `Impulse`).
    pub(super) fn blast_actors(
        &mut self,
        t: &Tables,
        x: u16,
        y: u16,
        blast: u8,
        impulse_pct: u16,
        out: &mut Vec<SimEvent>,
    ) {
        let Some(b) = t.blasts.get(usize::from(blast)) else {
            return;
        };
        let imp_pct = i32::from(impulse_pct);
        let reach = i32::from(b.radius.min(64)) + BLAST_REACH;
        let (x, y) = (i32::from(x), i32::from(y));
        let push = |vx: &mut Fx, vy: &mut Fx, dx: i32, dy: i32| -> Option<i32> {
            let d = i32::try_from(isqrt((dx * dx + dy * dy) as u64)).unwrap_or(i32::MAX);
            if d >= reach {
                return None;
            }
            let fall = reach - d;
            let mag = b.impulse * imp_pct / 100 * fall / reach;
            let (ux, uy) = if d == 0 { (0, -1) } else { (dx, dy) };
            let dd = d.max(1);
            *vx = clamp_speed(*vx + mag * ux / dd);
            // A little extra lift, so blasts launch rather than skid.
            *vy = clamp_speed(*vy + mag * uy / dd - mag / 3);
            Some(fall)
        };
        for i in 0..self.state.wizards.len() {
            let mut w = self.state.wizards[i];
            if !w.alive {
                continue;
            }
            let c = w.centre();
            if let Some(fall) = push(&mut w.vx, &mut w.vy, c.x - x, c.y - y) {
                let dmg = (i32::from(b.damage) * fall + reach - 1) / reach;
                hurt(
                    &mut w,
                    u16::try_from(dmg).unwrap_or(u16::MAX),
                    DamageKind::Blast,
                    out,
                );
                w.grounded = false;
            }
            self.state.wizards[i] = w;
        }
        for body in &mut self.state.bodies {
            let _ = push(
                &mut body.vx,
                &mut body.vy,
                (body.x >> 8) - x,
                (body.y >> 8) - y,
            );
        }
    }

    // -------------------------------------------------------------------- contact (step 6)

    /// Stains and contact damage from touching cells; ring-out.
    pub(super) fn contact_wizards(&mut self, out: &mut Vec<SimEvent>) {
        let t = self.tables.clone();
        for i in 0..self.state.wizards.len() {
            let mut w = self.state.wizards[i];
            if !w.alive {
                continue;
            }
            let (px, py) = w.px();
            if self.off_grid(px, py) {
                w.hp = 0;
                w.alive = false;
                out.push(SimEvent::RingOut {
                    wizard: WizardId(w.id),
                    at: w.centre(),
                });
                self.state.wizards[i] = w;
                continue;
            }
            let mut rates = [0u8; STATUS_KINDS];
            let mut hps = 0u16;
            let mut kind = DamageKind::Burn;
            // The hitbox and the row under the feet.
            for y in py..=py + H {
                for x in px..px + W {
                    let Some(m) = self.cell_mat(x, y) else {
                        continue;
                    };
                    let c = self.state.cells[self.idx(x as u16, y as u16)];
                    let mut touch = |m: MatId| {
                        if let Some(p) = t.mat(m) {
                            if let Some(s) = p.stain {
                                let k = s.kind as usize;
                                rates[k] = rates[k].max(s.rate);
                            }
                            if let Some(cd) = p.contact_damage
                                && cd.hp_per_second > hps
                            {
                                hps = cd.hp_per_second;
                                kind = cd.kind;
                            }
                        }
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
            self.apply_stains(&mut w, &rates, out);
            if hps > 0 {
                w.contact_acc = w.contact_acc.saturating_add(hps);
                let dmg = w.contact_acc / 60;
                w.contact_acc %= 60;
                hurt(&mut w, dmg, kind, out);
            } else {
                w.contact_acc = 0;
            }
            self.state.wizards[i] = w;
        }
    }

    fn apply_stains(&self, w: &mut Wizard, rates: &[u8; STATUS_KINDS], out: &mut Vec<SimEvent>) {
        let before = w.stains;
        for (g, &r) in w.stains.iter_mut().zip(rates) {
            *g = g.saturating_add(r).min(100);
        }
        // Water washes off fire, oil, acid and slime (CD §2.3).
        if rates[StatusKind::Wet as usize] > 0 {
            for k in [
                StatusKind::Burning,
                StatusKind::Oiled,
                StatusKind::Corroding,
                StatusKind::Slimed,
            ] {
                w.stains[k as usize] = 0;
            }
        }
        report_stains(w, &before, out);
    }
}

/// `StainChanged` when a gauge crosses a quarter mark or empties, not on every tick.
pub(super) fn report_stains(w: &Wizard, before: &[u8; STATUS_KINDS], out: &mut Vec<SimEvent>) {
    for (k, (&a, &b)) in before.iter().zip(&w.stains).enumerate() {
        if a / 25 != b / 25 || (a > 0 && b == 0) {
            out.push(SimEvent::StainChanged {
                wizard: WizardId(w.id),
                stain: k as u8, // < STATUS_KINDS
                gauge: b,
            });
        }
    }
}

/// Spends `drop` from every stain gauge (start of the wizard's own turn).
pub(super) fn decay_stains(w: &mut Wizard, out: &mut Vec<SimEvent>) {
    let before = w.stains;
    for g in &mut w.stains {
        *g = g.saturating_sub(STAIN_DECAY_PER_TURN);
    }
    report_stains(w, &before, out);
}

pub(super) fn damage(w: &mut Wizard, amount: u16, kind: DamageKind, out: &mut Vec<SimEvent>) {
    hurt(w, amount, kind, out);
}
