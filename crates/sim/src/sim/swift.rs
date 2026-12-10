//! Swift utilities, the `Q` slot (CD §3.3 D, §1.3): once per turn in `Action`, never ending
//! the turn; each costs mana and starts its own cooldown. A utility that fizzles (Blink into
//! rock, a grapple that finds nothing) still spends its mana and cooldown.

use super::Sim;
use super::actors::{NO_SEAT, clamp_speed};
use super::ca::{cell_rng, tick_key};
use super::status;
use crate::tables::{StatusKind, UtilityKind, UtilityProps};
use crate::trig::{Q14, cos, sin};
use crate::{
    Angle, CellFlags, MatId, Phase, RejectReason, SimEvent, TurnPhase, WIZARD_H, WIZARD_W, WizardId,
};

// TUNE(neon) throughout.
/// Gust Wave: cone half-angle as a cosine in Q14 (30°) and knockback at the caster, Fx/tick.
const GUST_COS: i32 = 14_189;
const GUST_IMPULSE: i32 = 5 * 256;
/// Gust Wave cell budgets: flames fanned, liquid cells pushed (per cast).
const GUST_FANS: u32 = 200;
const GUST_PUSHES: u32 = 600;
/// How far Gust Wave pushes a liquid cell, px.
const GUST_SHOVE: i32 = 3;
/// Vine Grapple reel-in cap, ticks.
const REEL_TICKS: u8 = 60;
/// Painter's Bridge thickness, px (CD: 38 × 5).
const BRIDGE_THICK: i32 = 5;
/// Cleanse Splash leaves this much Wet ("briefly").
const CLEANSE_WET: u8 = 60;
const SALT_SWIFT: u64 = 0x5357_4946_5400_0000;

const W: i32 = WIZARD_W as i32;
const H: i32 = WIZARD_H as i32;

impl Sim {
    /// `Act::Swift` from the active wizard (tech §3.5). Sandbox allows it every tick.
    pub(super) fn swift(
        &mut self,
        power: u8,
        aim: Angle,
        out: &mut Vec<SimEvent>,
    ) -> Result<(), RejectReason> {
        if !(1..=100).contains(&power) {
            return Err(RejectReason::BadPower);
        }
        let wi = self
            .wizard_index(self.state.turn.active_wizard)
            .ok_or(RejectReason::CannotCast)?;
        let w = self.state.wizards[wi];
        if !w.standing() {
            return Err(RejectReason::CannotCast);
        }
        let sandbox = self.state.turn.phase == TurnPhase::Sandbox;
        let infinite = self.state.turn.infinite_mana;
        if self.state.turn.swift_used && !sandbox {
            return Err(RejectReason::SwiftAlreadyUsed);
        }
        let id = if w.seat == NO_SEAT {
            self.tables.default_spellbook.swift
        } else {
            self.state
                .books
                .get(usize::from(w.seat))
                .ok_or(RejectReason::CannotCast)?
                .swift
        };
        let u: UtilityProps = self
            .tables
            .utilities
            .get(usize::from(id.0))
            .cloned()
            .ok_or(RejectReason::CannotCast)?;
        if w.swift_cd > 0 && !infinite {
            return Err(RejectReason::OnCooldown { turns: w.swift_cd });
        }
        if w.mana < u.mana && !infinite {
            return Err(RejectReason::NotEnoughMana {
                short_by: u.mana - w.mana,
            });
        }
        {
            let w = &mut self.state.wizards[wi];
            if !infinite {
                w.mana -= u.mana;
                w.swift_cd = u.cooldown_turns;
            }
            w.facing_left = cos(aim) < 0;
        }
        self.state.turn.swift_used = true;
        out.push(SimEvent::SwiftCast {
            wizard: WizardId(w.id),
            utility: id.0,
        });
        let dir = (cos(aim), -sin(aim));
        match u.kind {
            UtilityKind::Blink => self.blink(wi, dir, u.range, power),
            UtilityKind::Bridge => self.bridge(wi, dir, &u),
            UtilityKind::Grapple => self.grapple(wi, dir, u.range),
            UtilityKind::Gust => self.gust(wi, dir, u.range),
            UtilityKind::Cleanse => self.cleanse(wi, u.range, out),
        }
        Ok(())
    }

    /// Blink Step: warp the hitbox centre up to `range × power %` px along `dir`, if the line
    /// there is open and the hitbox fits (backing off up to 8 px); otherwise fizzle.
    fn blink(&mut self, wi: usize, dir: (i32, i32), range: u16, power: u8) {
        let w = self.state.wizards[wi];
        let c = w.centre();
        let dist = (i32::from(range) * i32::from(power) / 100).max(8);
        for k in 1..=dist {
            if self.blocks(c.x + dir.0 * k / Q14, c.y + dir.1 * k / Q14) {
                return; // bonk
            }
        }
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        for k in (dist.saturating_sub(8)..=dist).rev() {
            let (tx, ty) = (c.x + dir.0 * k / Q14 - W / 2, c.y + dir.1 * k / Q14 - H / 2);
            if tx < 0 || tx + W > gw || ty + H > gh || !self.free(tx, ty) {
                continue;
            }
            let w = &mut self.state.wizards[wi];
            w.x = (tx << 8) | 0x80;
            w.y = ty << 8;
            w.vx = 0;
            w.vy = 0;
            w.fall_top = ty;
            w.reel = 0;
            return;
        }
    }

    /// Painter's Bridge: a `range × 5` plank of the utility's material along `dir`, starting
    /// just past the hitbox. Fills open cells only, never inside a wizard.
    fn bridge(&mut self, wi: usize, dir: (i32, i32), u: &UtilityProps) {
        let Some(mat) = u.material.filter(|m| self.tables.mat(*m).is_some()) else {
            return;
        };
        let c = self.state.wizards[wi].centre();
        let key = tick_key(self.state.seed, self.state.tick, SALT_SWIFT);
        let start = 6;
        for t in 0..i32::from(u.range) {
            for s in -(BRIDGE_THICK / 2)..=(BRIDGE_THICK / 2) {
                let d = start + t;
                let x = c.x + (dir.0 * d - dir.1 * s) / Q14;
                let y = c.y + (dir.1 * d + dir.0 * s) / Q14;
                if self.open_for(mat, x, y, true) {
                    let cell = self.new_cell(mat, cell_rng(key, x as u16, y as u16));
                    self.put(x as u16, y as u16, cell); // on the grid (open_for)
                }
            }
        }
    }

    /// Vine Grapple: a line up to `range` px; on terrain, reel straight in (v1, CD §3.3).
    fn grapple(&mut self, wi: usize, dir: (i32, i32), range: u16) {
        let c = self.state.wizards[wi].centre();
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        let mut last = (c.x, c.y);
        for k in 1..=i32::from(range) {
            let p = (c.x + dir.0 * k / Q14, c.y + dir.1 * k / Q14);
            if p.0 < 0 || p.0 >= gw || p.1 >= gh {
                return; // nothing to hold
            }
            if self.blocks(p.0, p.1) {
                if k <= 10 {
                    return;
                }
                let w = &mut self.state.wizards[wi];
                w.reel = REEL_TICKS;
                w.reel_x = i16::try_from(last.0).unwrap_or(0);
                w.reel_y = i16::try_from(last.1).unwrap_or(0);
                w.grounded = false;
                return;
            }
            last = p;
        }
    }

    fn in_cone(&self, c: (i32, i32), dir: (i32, i32), range: i32, x: i32, y: i32) -> Option<i32> {
        let (dx, dy) = (x - c.0, y - c.1);
        let d2 = dx * dx + dy * dy;
        if d2 > range * range || d2 == 0 {
            return None;
        }
        let d = i32::try_from(crate::trig::isqrt(d2 as u64))
            .unwrap_or(i32::MAX)
            .max(1);
        ((dx * dir.0 + dy * dir.1) / d >= GUST_COS).then_some(d)
    }

    /// Gust Wave: a 60° cone of `range` px that shoves wizards and bodies, clears gases, fans
    /// flames downwind and pushes liquid along (CD §3.3).
    fn gust(&mut self, wi: usize, dir: (i32, i32), range: u16) {
        let me = self.state.wizards[wi];
        let c = me.centre();
        let c = (c.x, c.y);
        let r = i32::from(range);
        let push = |d: i32| GUST_IMPULSE * (r - d).max(0) / r.max(1);
        for i in 0..self.state.wizards.len() {
            let w = self.state.wizards[i];
            let wc = w.centre();
            if !w.alive || w.id == me.id {
                continue;
            }
            if let Some(d) = self.in_cone(c, dir, r, wc.x, wc.y) {
                let m = push(d);
                let w = &mut self.state.wizards[i];
                w.vx = clamp_speed(w.vx + m * dir.0 / Q14);
                w.vy = clamp_speed(w.vy + m * dir.1 / Q14 - m / 4);
                w.grounded = false;
                w.reel = 0;
            }
        }
        for i in 0..self.state.bodies.len() {
            let b = self.state.bodies[i];
            if !b.live() {
                continue;
            }
            if let Some(d) = self.in_cone(c, dir, r, b.x >> 8, b.y >> 8) {
                let m = push(d);
                let b = &mut self.state.bodies[i];
                b.vx = clamp_speed(b.vx + m * dir.0 / Q14);
                b.vy = clamp_speed(b.vy + m * dir.1 / Q14);
            }
        }
        // Cells: scan the cone's bounding box, far side first along the shove so a pushed
        // liquid cell is not pushed twice.
        let t = self.tables.clone();
        let key = tick_key(self.state.seed, self.state.tick, SALT_SWIFT ^ 1);
        let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
        let (x0, x1) = ((c.0 - r).max(0), (c.0 + r).min(gw - 1));
        let (y0, y1) = ((c.1 - r).max(0), (c.1 + r).min(gh - 1));
        let sx = if dir.0 >= 0 { 1 } else { -1 };
        let (mut fans, mut pushes) = (0u32, 0u32);
        for y in y0..=y1 {
            for i in 0..=(x1 - x0) {
                let x = if sx > 0 { x1 - i } else { x0 + i };
                if self.in_cone(c, dir, r, x, y).is_none() {
                    continue;
                }
                let (ux, uy) = (x as u16, y as u16); // on the grid (clamped box)
                let cell = self.state.cells[self.idx(ux, uy)];
                let info = self.info(cell.mat);
                let rr = cell_rng(key, ux, uy);
                if cell.mat != MatId::AIR && info.phase == Phase::Gas {
                    let air = self.new_cell(MatId::AIR, rr);
                    self.put(ux, uy, air);
                } else if cell.flags.contains(CellFlags::BURNING)
                    && fans < GUST_FANS
                    && t.flags.burning_as != MatId::AIR
                {
                    // Fan the flame one or two pixels downwind.
                    let k = 1 + (rr & 1) as i32;
                    let (fx, fy) = (x + dir.0 * 2 * k / Q14, y + dir.1 * 2 * k / Q14);
                    let (fx, fy) = (fx.clamp(0, gw - 1), fy.clamp(0, gh - 1));
                    if self.cell_mat(fx, fy) == Some(MatId::AIR) {
                        let f = self.new_cell(t.flags.burning_as, rr);
                        self.put(fx as u16, fy as u16, f); // clamped to the grid
                        fans += 1;
                    }
                } else if info.phase == Phase::Liquid && pushes < GUST_PUSHES {
                    for k in (1..=GUST_SHOVE).rev() {
                        let nx = x + sx * k;
                        if self.cell_mat(nx, y) == Some(MatId::AIR) {
                            let air = self.new_cell(MatId::AIR, rr);
                            self.put(nx as u16, uy, cell); // on the grid (cell_mat)
                            self.put(ux, uy, air);
                            pushes += 1;
                            break;
                        }
                    }
                }
            }
        }
    }

    /// Cleanse Splash: `cells` Water (the material that stains Wet) over the caster, which
    /// washes off Burning, Oiled, Corroding and Slimed and leaves it briefly Wet (CD §3.3).
    fn cleanse(&mut self, wi: usize, cells: u16, out: &mut Vec<SimEvent>) {
        let t = self.tables.clone();
        let water = t
            .materials
            .iter()
            .position(|m| m.stain.is_some_and(|s| s.kind == StatusKind::Wet))
            .and_then(|i| u8::try_from(i).ok())
            .map(MatId);
        let mut w = self.state.wizards[wi];
        let before = w.stains;
        for k in [
            StatusKind::Burning,
            StatusKind::Oiled,
            StatusKind::Corroding,
            StatusKind::Slimed,
        ] {
            w.stains[k as usize] = 0;
        }
        let g = &mut w.stains[StatusKind::Wet as usize];
        *g = (*g).max(CLEANSE_WET);
        status::report(&t, &w, &before, out);
        self.state.wizards[wi] = w;
        if let Some(water) = water {
            let c = w.centre();
            let key = tick_key(self.state.seed, self.state.tick, SALT_SWIFT ^ 2);
            for i in 0..cells {
                let r = cell_rng(key, i, 0);
                self.place_near(
                    water,
                    c.x - W / 2 + i32::from(i % 8),
                    c.y - H / 2 - 2,
                    false,
                    r,
                );
            }
        }
    }
}
