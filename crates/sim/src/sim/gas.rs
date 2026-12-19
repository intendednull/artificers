//! Coarse-grid deterministic, integer-only 2D gas/fluid simulation.
//!
//! Strictly obeys `AGENTS.md` rule 1 / tech §2.2:
//! - No floats (`f32`/`f64`), no `HashMap`/`HashSet`, no `std::time`, no `rand`, no threads.
//! - Fixed `64×36` coarse grid (`1/8` of `512×288`), `FX_ONE = 256` fixed-point velocity,
//!   12-bit densities (`0..=4096`), compact `i16`/`u16`/`u8` state (~46 KB while active).
//! - Four distinct reactive gas species (`Miasma`, `Brine`, `Ether`, `Steam`) plus transient
//!   `flame` combustion waves and `gust` wind tracers, each with its own buoyancy, diffusion,
//!   decay, actor/projectile forces, and chain-reaction chemistry.
//! - Optional `Option<GasField>` on `State`: completely `None` when idle so non-gas turns
//!   pay zero CPU, zero snapshot bytes, and zero hash cost.

use serde::{Deserialize, Serialize};

use crate::cell::{Cell, Phase};
use crate::fixed::FX_ONE;
use crate::sim::actors::NO_SEAT;
use crate::sim::ca::MatInfo;
use crate::tables::GasSpecies;

/// Coarse fluid grid dimensions (`1/8` of `512×288`).
pub const GAS_W: u16 = 64;
pub const GAS_H: u16 = 36;
pub const GAS_N: usize = 64 * 36;

/// Density scale (`0..=4096`). Preserves thin wisps without integer-truncation fadeout.
pub const GAS_DENS_MAX: u16 = 4096;
/// Hard velocity clamp in fixed-point coarse cells/tick (`4.0` cells/tick).
pub const MAX_VEL: i32 = 4 * FX_ONE;
/// Hard pressure clamp (prevents runaway on extreme blasts).
pub const MAX_PRESS: i32 = 64 * FX_ONE;
/// Red-Black Gauss-Seidel pressure iterations per tick.
const GS_ITERS: usize = 4;
/// Vorticity confinement strength (integer fixed-point multiplier).
const VORT_EPS: i32 = 42;
/// Minimum peak density/velocity before the field goes back to sleep (`None`).
const SLEEP_DENS: u16 = 10;
const SLEEP_VEL: i32 = 4;
/// Per-tick cap on CA ignitions / snow flakes spawned by gas reactions (bounded work).
const MAX_CA_IGNITES_PER_TICK: usize = 16;
const MAX_SNOW_SPAWNS_PER_TICK: usize = 24;
/// Maximum cells visited during a single `Brine` lightning conductance wave.
const BRINE_ARC_FLOOD_CAP: usize = 256;

/// Read-only snapshot exposed to the client renderer (decoupled presentation layer).
#[derive(Clone, Debug)]
pub struct GasSnapshot {
    pub w: u16,
    pub h: u16,
    pub tick: u32,
    pub vx: Vec<i16>,
    pub vy: Vec<i16>,
    pub miasma: Vec<u16>,
    pub brine: Vec<u16>,
    pub ether: Vec<u16>,
    pub steam: Vec<u16>,
    pub flame: Vec<u16>,
    pub gust: Vec<u16>,
}

/// Persistent integer-only gas simulation state + skipped reusable scratch buffers.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GasField {
    pub demo: bool,
    pub demo_tick: u32,
    pub mask_dirty: bool,
    pub last_world_w: u16,
    pub last_world_h: u16,

    // Compact persistent state (~46 KB at 64×36).
    pub(super) solid: Vec<u8>,
    pub(super) vx: Vec<i16>,
    pub(super) vy: Vec<i16>,
    pub(super) press: Vec<i16>,
    pub(super) miasma: Vec<u16>,
    pub(super) brine: Vec<u16>,
    pub(super) ether: Vec<u16>,
    pub(super) steam: Vec<u16>,
    pub(super) flame: Vec<u16>,
    pub(super) gust: Vec<u16>,
    /// Seat id (`0..=5`) responsible for the dominant gas in each cell, or `NO_SEAT` (255).
    pub(super) owner: Vec<u8>,

    // Reusable scratch buffers (never serialized or hashed).
    #[serde(skip)]
    vx_tmp: Vec<i16>,
    #[serde(skip)]
    vy_tmp: Vec<i16>,
    #[serde(skip)]
    div: Vec<i32>,
    #[serde(skip)]
    curl: Vec<i32>,
    #[serde(skip)]
    d_tmp: Vec<u16>,
    #[serde(skip)]
    d2_tmp: Vec<u16>,
    #[serde(skip)]
    o_tmp: Vec<u8>,
}

impl PartialEq for GasField {
    fn eq(&self, o: &Self) -> bool {
        self.demo == o.demo
            && self.demo_tick == o.demo_tick
            && self.mask_dirty == o.mask_dirty
            && self.last_world_w == o.last_world_w
            && self.last_world_h == o.last_world_h
            && self.solid == o.solid
            && self.vx == o.vx
            && self.vy == o.vy
            && self.press == o.press
            && self.miasma == o.miasma
            && self.brine == o.brine
            && self.ether == o.ether
            && self.steam == o.steam
            && self.flame == o.flame
            && self.gust == o.gust
            && self.owner == o.owner
    }
}

impl Eq for GasField {}

impl Default for GasField {
    fn default() -> Self {
        Self::new()
    }
}

impl GasField {
    pub fn new() -> Self {
        Self {
            demo: false,
            demo_tick: 0,
            mask_dirty: true,
            last_world_w: 0,
            last_world_h: 0,
            solid: vec![0; GAS_N],
            vx: vec![0; GAS_N],
            vy: vec![0; GAS_N],
            press: vec![0; GAS_N],
            miasma: vec![0; GAS_N],
            brine: vec![0; GAS_N],
            ether: vec![0; GAS_N],
            steam: vec![0; GAS_N],
            flame: vec![0; GAS_N],
            gust: vec![0; GAS_N],
            owner: vec![NO_SEAT; GAS_N],
            vx_tmp: vec![0; GAS_N],
            vy_tmp: vec![0; GAS_N],
            div: vec![0; GAS_N],
            curl: vec![0; GAS_N],
            d_tmp: vec![0; GAS_N],
            d2_tmp: vec![0; GAS_N],
            o_tmp: vec![NO_SEAT; GAS_N],
        }
    }

    #[inline]
    fn ensure_scratch(&mut self) {
        if self.vx_tmp.len() != GAS_N {
            self.vx_tmp = vec![0; GAS_N];
            self.vy_tmp = vec![0; GAS_N];
            self.div = vec![0; GAS_N];
            self.curl = vec![0; GAS_N];
            self.d_tmp = vec![0; GAS_N];
            self.d2_tmp = vec![0; GAS_N];
            self.o_tmp = vec![NO_SEAT; GAS_N];
        }
    }

    #[inline]
    pub fn idx(gx: usize, gy: usize) -> usize {
        gy * usize::from(GAS_W) + gx
    }

    #[inline]
    pub fn world_to_gas(wx: i32, wy: i32, world_w: u16, world_h: u16) -> (i32, i32) {
        let gw = i32::from(GAS_W);
        let gh = i32::from(GAS_H);
        let ww = i32::from(world_w.max(1));
        let wh = i32::from(world_h.max(1));
        let gx = (wx * gw / ww).clamp(0, gw - 1);
        let gy = (wy * gh / wh).clamp(0, gh - 1);
        (gx, gy)
    }

    #[inline]
    pub fn gas_to_world(gx: usize, gy: usize, world_w: u16, world_h: u16) -> (i32, i32) {
        let gw = i32::from(GAS_W);
        let gh = i32::from(GAS_H);
        let ww = i32::from(world_w.max(1));
        let wh = i32::from(world_h.max(1));
        let wx = ((gx as i32 * 2 + 1) * ww / (gw * 2)).clamp(0, ww - 1);
        let wy = ((gy as i32 * 2 + 1) * wh / (gh * 2)).clamp(0, wh - 1);
        (wx, wy)
    }

    #[inline]
    fn clamp_vel(v: i32) -> i16 {
        v.clamp(-MAX_VEL, MAX_VEL) as i16
    }

    #[inline]
    fn clamp_dens(d: i32) -> u16 {
        d.clamp(0, i32::from(GAS_DENS_MAX)) as u16
    }

    /// Rebuilds the `64×36` obstacle mask from the full world grid.
    /// `Solid`, `Powder`, and `Liquid` block gas so fumes wrap cleanly around pillars and skim
    /// across pools without sinking underwater.
    pub fn sync_mask(&mut self, cells: &[Cell], world_w: u16, world_h: u16, infos: &[MatInfo]) {
        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);
        let ww = usize::from(world_w.max(1));
        let wh = usize::from(world_h.max(1));
        for gy in 0..gh {
            let y0 = gy * wh / gh;
            let y1 = ((gy + 1) * wh / gh).max(y0 + 1).min(wh);
            for gx in 0..gw {
                let x0 = gx * ww / gw;
                let x1 = ((gx + 1) * ww / gw).max(x0 + 1).min(ww);
                let mut total = 0u32;
                let mut blocked = 0u32;
                let sy = ((y1 - y0) / 3).max(1);
                let sx = ((x1 - x0) / 3).max(1);
                let mut y = y0;
                while y < y1 {
                    let row = y * ww;
                    let mut x = x0;
                    while x < x1 {
                        total += 1;
                        let m = cells[row + x].mat.0;
                        if m != 0
                            && let Some(info) = infos.get(usize::from(m))
                            && matches!(info.phase, Phase::Solid | Phase::Powder | Phase::Liquid)
                        {
                            blocked += 1;
                        }
                        x += sx;
                    }
                    y += sy;
                }
                let is_wall = gx == 0
                    || gx + 1 == gw
                    || gy == 0
                    || gy + 1 == gh
                    || blocked * 2 >= total.max(1);
                let i = Self::idx(gx, gy);
                self.solid[i] = u8::from(is_wall);
                if is_wall {
                    self.vx[i] = 0;
                    self.vy[i] = 0;
                    self.miasma[i] = 0;
                    self.brine[i] = 0;
                    self.ether[i] = 0;
                    self.steam[i] = 0;
                    self.flame[i] = 0;
                    self.gust[i] = 0;
                    self.owner[i] = NO_SEAT;
                }
            }
        }
        self.mask_dirty = false;
        self.last_world_w = world_w;
        self.last_world_h = world_h;
    }

    pub fn snapshot(&self, tick: u32) -> GasSnapshot {
        GasSnapshot {
            w: GAS_W,
            h: GAS_H,
            tick,
            vx: self.vx.clone(),
            vy: self.vy.clone(),
            miasma: self.miasma.clone(),
            brine: self.brine.clone(),
            ether: self.ether.clone(),
            steam: self.steam.clone(),
            flame: self.flame.clone(),
            gust: self.gust.clone(),
        }
    }

    /// Appends canonical compact little-endian state bytes to `out` for `Sim::state_hash()`.
    pub fn hash_into(&self, out: &mut Vec<u8>) {
        for &v in &self.vx {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.vy {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &d in &self.miasma {
            out.extend_from_slice(&d.to_le_bytes());
        }
        for &d in &self.brine {
            out.extend_from_slice(&d.to_le_bytes());
        }
        for &d in &self.ether {
            out.extend_from_slice(&d.to_le_bytes());
        }
        for &d in &self.steam {
            out.extend_from_slice(&d.to_le_bytes());
        }
        for &d in &self.flame {
            out.extend_from_slice(&d.to_le_bytes());
        }
        for &d in &self.gust {
            out.extend_from_slice(&d.to_le_bytes());
        }
        out.extend_from_slice(&self.owner);
    }

    /// Injects a cloud of `species` centered at `(wx, wy)` with coarse radius `rad_g` (`1..=8`).
    pub fn emit_species(
        &mut self,
        species: GasSpecies,
        wx: i32,
        wy: i32,
        world_w: u16,
        world_h: u16,
        rad_g: i32,
        amount: u16,
        by: u8,
    ) {
        let (cx, cy) = Self::world_to_gas(wx, wy, world_w, world_h);
        let r = rad_g.clamp(1, 8);
        let r2 = r * r;
        let gw = i32::from(GAS_W);
        let gh = i32::from(GAS_H);
        for dy in -r..=r {
            let gy = cy + dy;
            if gy <= 0 || gy >= gh - 1 {
                continue;
            }
            for dx in -r..=r {
                let d2 = dx * dx + dy * dy;
                if d2 > r2 {
                    continue;
                }
                let gx = cx + dx;
                if gx <= 0 || gx >= gw - 1 {
                    continue;
                }
                let i = Self::idx(gx as usize, gy as usize);
                if self.solid[i] != 0 {
                    continue;
                }
                let fall = (r2 + 1 - d2) * i32::from(amount) / (r2 + 1);
                let target = match species {
                    GasSpecies::Miasma => &mut self.miasma[i],
                    GasSpecies::Brine => &mut self.brine[i],
                    GasSpecies::Ether => &mut self.ether[i],
                    GasSpecies::Steam => &mut self.steam[i],
                };
                *target = Self::clamp_dens(i32::from(*target) + fall);
                if by != NO_SEAT {
                    self.owner[i] = by;
                }
                // Give each species its signature initial kick!
                match species {
                    GasSpecies::Miasma => {
                        // Gentle outward creep.
                        self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + dx * 36);
                        self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + dy * 28);
                    }
                    GasSpecies::Brine => {
                        // Heavy downward flop into craters/trenches.
                        self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + 110);
                    }
                    GasSpecies::Ether => {
                        // Buoyant upward lift burst.
                        self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) - 130);
                    }
                    GasSpecies::Steam => {
                        // Pressurized radial expansion puff.
                        let dist = isqrt(d2.max(1) * 256).max(16);
                        self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + dx * 256 * 260 / dist);
                        self.vy[i] =
                            Self::clamp_vel(i32::from(self.vy[i]) + dy * 256 * 260 / dist - 40);
                    }
                }
            }
        }
    }

    /// Injects a directional jet (e.g. `Gust Wave`) into the gas field.
    pub fn inject_jet(
        &mut self,
        wx: i32,
        wy: i32,
        world_w: u16,
        world_h: u16,
        dir_x_q14: i32,
        dir_y_q14: i32,
        len_g: i32,
        rad_g: i32,
        strength: i32,
        gust_amt: u16,
    ) {
        let (sx, sy) = Self::world_to_gas(wx, wy, world_w, world_h);
        let gw = i32::from(GAS_W);
        let gh = i32::from(GAS_H);
        let ivx = (dir_x_q14 * strength) >> 14;
        let ivy = (dir_y_q14 * strength) >> 14;
        let r = rad_g.clamp(1, 6);
        let r2 = r * r;
        let steps = len_g.clamp(1, 14);
        for step in 0..=steps {
            let cx = sx + ((dir_x_q14 * step) >> 14);
            let cy = sy + ((dir_y_q14 * step) >> 14);
            let taper = 100 - (step * 55 / steps.max(1));
            for dy in -r..=r {
                let gy = cy + dy;
                if gy <= 0 || gy >= gh - 1 {
                    continue;
                }
                for dx in -r..=r {
                    let d2 = dx * dx + dy * dy;
                    if d2 > r2 {
                        continue;
                    }
                    let gx = cx + dx;
                    if gx <= 0 || gx >= gw - 1 {
                        continue;
                    }
                    let i = Self::idx(gx as usize, gy as usize);
                    if self.solid[i] != 0 {
                        continue;
                    }
                    let w = (r2 + 1 - d2) * taper / (r2 + 1);
                    self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + ivx * w / 100);
                    self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + ivy * w / 100);
                    let g_add = (i32::from(gust_amt) * w / 100).max(0);
                    self.gust[i] = Self::clamp_dens(i32::from(self.gust[i]) + g_add);
                }
            }
        }
    }

    /// Injects a radial wind/pressure burst (explosions or `tempest_burst`).
    pub fn inject_radial(
        &mut self,
        wx: i32,
        wy: i32,
        world_w: u16,
        world_h: u16,
        rad_g: i32,
        strength: i32,
        flame_amt: u16,
        steam_amt: u16,
        gust_amt: u16,
        by: u8,
    ) {
        let (cx, cy) = Self::world_to_gas(wx, wy, world_w, world_h);
        let gw = i32::from(GAS_W);
        let gh = i32::from(GAS_H);
        let r = rad_g.clamp(1, 10);
        let r2 = r * r;
        for dy in -r..=r {
            let gy = cy + dy;
            if gy <= 0 || gy >= gh - 1 {
                continue;
            }
            for dx in -r..=r {
                let d2 = dx * dx + dy * dy;
                if d2 > r2 {
                    continue;
                }
                let gx = cx + dx;
                if gx <= 0 || gx >= gw - 1 {
                    continue;
                }
                let i = Self::idx(gx as usize, gy as usize);
                if self.solid[i] != 0 {
                    continue;
                }
                let fall = (r2 + 1 - d2) * 256 / (r2 + 1);
                if d2 > 0 {
                    let dist = isqrt(d2 * 256).max(16);
                    let push = strength * fall / 256;
                    self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + dx * 256 * push / dist);
                    self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + dy * 256 * push / dist);
                }
                if flame_amt > 0 && d2 <= (r * r / 2).max(1) {
                    let add = i32::from(flame_amt) * fall / 256;
                    self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) + add);
                    // Also ignite any overlapping volatile miasma/ether or flash-boil brine!
                    if self.miasma[i] > 180 {
                        let m = i32::from(self.miasma[i]);
                        self.miasma[i] = 0;
                        self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) + m);
                    }
                    if self.ether[i] > 220 {
                        let e = i32::from(self.ether[i]);
                        self.ether[i] = 0;
                        self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) + e);
                        // Overhead ceiling blast pushes downward!
                        self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + 280);
                    }
                    if self.brine[i] > 240 {
                        let b = i32::from(self.brine[i]) / 2;
                        self.brine[i] = Self::clamp_dens(i32::from(self.brine[i]) - b);
                        self.steam[i] = Self::clamp_dens(i32::from(self.steam[i]) + b + 400);
                    }
                }
                if steam_amt > 0 {
                    let add = i32::from(steam_amt) * fall / 256;
                    self.steam[i] = Self::clamp_dens(i32::from(self.steam[i]) + add);
                }
                if gust_amt > 0 {
                    let add = i32::from(gust_amt) * fall / 256;
                    self.gust[i] = Self::clamp_dens(i32::from(self.gust[i]) + add);
                }
                if by != NO_SEAT && (flame_amt > 0 || steam_amt > 0) {
                    self.owner[i] = by;
                }
            }
        }
    }

    /// Freezes buoyant `Ether` near `(wx, wy)` and returns world positions to seed `Snow`.
    pub fn cryo_condense(
        &mut self,
        wx: i32,
        wy: i32,
        world_w: u16,
        world_h: u16,
        rad_g: i32,
    ) -> Vec<(u16, u16)> {
        let (cx, cy) = Self::world_to_gas(wx, wy, world_w, world_h);
        let gw = i32::from(GAS_W);
        let gh = i32::from(GAS_H);
        let r = rad_g.clamp(1, 6);
        let r2 = r * r;
        let mut snow = Vec::new();
        for dy in -r..=r {
            let gy = cy + dy;
            if gy <= 0 || gy >= gh - 1 {
                continue;
            }
            for dx in -r..=r {
                if dx * dx + dy * dy > r2 {
                    continue;
                }
                let gx = cx + dx;
                if gx <= 0 || gx >= gw - 1 {
                    continue;
                }
                let i = Self::idx(gx as usize, gy as usize);
                if self.ether[i] >= 350 && snow.len() < MAX_SNOW_SPAWNS_PER_TICK {
                    self.ether[i] = self.ether[i].saturating_sub(900);
                    let (px, py) = Self::gas_to_world(gx as usize, gy as usize, world_w, world_h);
                    snow.push((px as u16, py as u16));
                }
                if self.steam[i] >= 400 && snow.len() < MAX_SNOW_SPAWNS_PER_TICK {
                    self.steam[i] = self.steam[i].saturating_sub(800);
                    let (px, py) = Self::gas_to_world(gx as usize, gy as usize, world_w, world_h);
                    snow.push((px as u16, py as u16));
                }
            }
        }
        snow
    }

    /// Floods electricity through connected `Brine` cells starting near `(wx, wy)`.
    /// Returns world coordinates of electrified brine cells (bounded by `BRINE_ARC_FLOOD_CAP`).
    pub fn arc_electrify_brine(
        &mut self,
        wx: i32,
        wy: i32,
        world_w: u16,
        world_h: u16,
    ) -> Vec<(i32, i32, u8)> {
        let (sx, sy) = Self::world_to_gas(wx, wy, world_w, world_h);
        let gw = i32::from(GAS_W);
        let gh = i32::from(GAS_H);
        let mut seed = None;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (gx, gy) = (sx + dx, sy + dy);
                if gx > 0 && gx < gw - 1 && gy > 0 && gy < gh - 1 {
                    let i = Self::idx(gx as usize, gy as usize);
                    if self.brine[i] >= 350 {
                        seed = Some((gx as usize, gy as usize));
                        break;
                    }
                }
            }
            if seed.is_some() {
                break;
            }
        }
        let Some(start) = seed else {
            return Vec::new();
        };
        let mut visited = [false; GAS_N];
        let mut queue = std::collections::VecDeque::with_capacity(64);
        let mut hits = Vec::new();
        let si = Self::idx(start.0, start.1);
        visited[si] = true;
        queue.push_back(start);
        while let Some((gx, gy)) = queue.pop_front() {
            if hits.len() >= BRINE_ARC_FLOOD_CAP {
                break;
            }
            let i = Self::idx(gx, gy);
            let owner = self.owner[i];
            // Electrifying brine flashes a bright gust/steam surge and weakens density slightly.
            self.gust[i] = Self::clamp_dens(i32::from(self.gust[i]) + 2200);
            self.brine[i] = self.brine[i].saturating_sub(280);
            let (px, py) = Self::gas_to_world(gx, gy, world_w, world_h);
            hits.push((px, py, owner));
            for (nx, ny) in [
                (gx.wrapping_sub(1), gy),
                (gx + 1, gy),
                (gx, gy.wrapping_sub(1)),
                (gx, gy + 1),
            ] {
                if nx == 0
                    || nx + 1 >= usize::from(GAS_W)
                    || ny == 0
                    || ny + 1 >= usize::from(GAS_H)
                {
                    continue;
                }
                let ni = Self::idx(nx, ny);
                if !visited[ni] && self.solid[ni] == 0 && self.brine[ni] >= 300 {
                    visited[ni] = true;
                    queue.push_back((nx, ny));
                }
            }
        }
        hits
    }

    /// Optional four-species showcase loop for `--gas-demo` on `drowned_apothecary`:
    /// - Left basin: heavy `Brine` sinking and pooling above the water.
    /// - Upper arches: buoyant `Ether` floating up under the ceiling rafters.
    /// - Right->left: creeping `Miasma` split by `Gust` and sparked into an ignition wave.
    /// - Periodic `Steam` puff from the central pedestal.
    fn step_demo(&mut self, world_w: u16, world_h: u16) {
        if !self.demo {
            return;
        }
        let t = self.demo_tick % 240;
        self.demo_tick = self.demo_tick.wrapping_add(1);
        if t < 65 {
            // Sinking Brine mist pouring into the left canal pocket.
            self.emit_species(
                GasSpecies::Brine,
                148,
                178,
                world_w,
                world_h,
                2,
                1100,
                NO_SEAT,
            );
            // Buoyant Ether plume rising toward the upper ceiling arch.
            self.emit_species(
                GasSpecies::Ether,
                256,
                148,
                world_w,
                world_h,
                2,
                1050,
                NO_SEAT,
            );
            // Creeping Grave Miasma injected from the right ledge.
            self.emit_species(
                GasSpecies::Miasma,
                378,
                128,
                world_w,
                world_h,
                3,
                1200,
                NO_SEAT,
            );
        }
        if (24..110).contains(&t) {
            self.inject_jet(120, 120, world_w, world_h, 16384, -400, 10, 3, 460, 1900);
        }
        if (92..108).contains(&t) {
            self.emit_species(
                GasSpecies::Steam,
                256,
                170,
                world_w,
                world_h,
                2,
                1500,
                NO_SEAT,
            );
        }
        if (114..126).contains(&t) {
            // Spark ignites both the creeping Miasma and overhead Ether!
            self.inject_radial(320, 128, world_w, world_h, 3, 520, 3800, 0, 1100, NO_SEAT);
            self.inject_radial(256, 56, world_w, world_h, 2, 340, 2600, 0, 800, NO_SEAT);
        }
    }

    /// Advances one deterministic integer fluid tick. Returns `(still_active, ignite_world_pts)`
    /// where `ignite_world_pts` are hot `flame` sample cells to ignite CA terrain (`Wood`/`Oil`/`Gunpowder`).
    pub fn step(&mut self, world_w: u16, world_h: u16) -> (bool, Vec<(i32, i32)>) {
        self.ensure_scratch();
        self.step_demo(world_w, world_h);

        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);

        // 1. Species-specific buoyancy, viscous drag, and volatile combustion / flash-boil reactions!
        let mut ignites = Vec::new();
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    continue;
                }
                let m = i32::from(self.miasma[i]);
                let b = i32::from(self.brine[i]);
                let e = i32::from(self.ether[i]);
                let s = i32::from(self.steam[i]);
                let f = i32::from(self.flame[i]);

                // Gentle drag (keeps gas energetic without runaway).
                let vx = i32::from(self.vx[i]) * 246 / 256;
                let mut vy = i32::from(self.vy[i]) * 246 / 256;

                // Distinct gravity/buoyancy personality per species!
                let buoyancy_vy =
                    (m * 18 + b * 96 - e * 110 - s * 42 - f * 155) / i32::from(GAS_DENS_MAX);
                vy += buoyancy_vy;

                // Miasma & Steam slowly push outward into neighboring open cells (expansion!).
                if m > 300 || s > 400 {
                    let expand_m = m / 22;
                    let expand_s = s / 10;
                    let push = expand_m + expand_s;
                    if push > 0 {
                        if self.solid[i - 1] == 0 {
                            self.vx[i - 1] = Self::clamp_vel(i32::from(self.vx[i - 1]) - push);
                        }
                        if self.solid[i + 1] == 0 {
                            self.vx[i + 1] = Self::clamp_vel(i32::from(self.vx[i + 1]) + push);
                        }
                        if self.solid[i - gw] == 0 {
                            self.vy[i - gw] = Self::clamp_vel(i32::from(self.vy[i - gw]) - push);
                        }
                        if self.solid[i + gw] == 0 {
                            self.vy[i + gw] = Self::clamp_vel(i32::from(self.vy[i + gw]) + push);
                        }
                    }
                }

                // Propagating combustion & cross-species reactions!
                if f > 280 {
                    if ignites.len() < MAX_CA_IGNITES_PER_TICK && f > 1600 && ((gx + gy) & 1) == 0 {
                        let (wx, wy) = Self::gas_to_world(gx, gy, world_w, world_h);
                        ignites.push((wx, wy));
                    }
                    // Ignite adjacent Miasma -> shape-following explosion wave!
                    for ni in [i - 1, i + 1, i - gw, i + gw] {
                        if self.solid[ni] != 0 {
                            continue;
                        }
                        if self.miasma[ni] > 140 {
                            let burn = (i32::from(self.miasma[ni]) * 3 / 4).max(160);
                            self.miasma[ni] = Self::clamp_dens(i32::from(self.miasma[ni]) - burn);
                            self.flame[ni] =
                                Self::clamp_dens(i32::from(self.flame[ni]) + burn + 420);
                            let dx = (ni % gw) as i32 - gx as i32;
                            let dy = (ni / gw) as i32 - gy as i32;
                            self.vx[ni] = Self::clamp_vel(i32::from(self.vx[ni]) + dx * 220);
                            self.vy[ni] = Self::clamp_vel(i32::from(self.vy[ni]) + dy * 220 - 80);
                        } else if self.ether[ni] > 180 {
                            // Ether overhead blast pushes sharply DOWNWARD!
                            let burn = (i32::from(self.ether[ni]) * 2 / 3).max(180);
                            self.ether[ni] = Self::clamp_dens(i32::from(self.ether[ni]) - burn);
                            self.flame[ni] =
                                Self::clamp_dens(i32::from(self.flame[ni]) + burn + 300);
                            self.vy[ni] = Self::clamp_vel(i32::from(self.vy[ni]) + 340);
                        } else if self.brine[ni] > 280 {
                            // Brine flash-boils into rising pressurized Steam!
                            let boil = (i32::from(self.brine[ni]) / 2).max(180);
                            self.brine[ni] = Self::clamp_dens(i32::from(self.brine[ni]) - boil);
                            self.steam[ni] =
                                Self::clamp_dens(i32::from(self.steam[ni]) + boil + 380);
                            self.flame[i] = Self::clamp_dens(i32::from(self.flame[i]) - 220);
                            self.vy[ni] = Self::clamp_vel(i32::from(self.vy[ni]) - 150);
                        }
                    }
                }

                self.vx[i] = Self::clamp_vel(vx);
                self.vy[i] = Self::clamp_vel(vy);
            }
        }

        // 2. Vorticity confinement (keeps pillar curls lush & alive).
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.curl[i] = 0;
                    continue;
                }
                let dv_y = i32::from(self.vy[i + 1]) - i32::from(self.vy[i - 1]);
                let du_y = i32::from(self.vx[i + gw]) - i32::from(self.vx[i - gw]);
                self.curl[i] = (dv_y - du_y) >> 1;
            }
        }
        for gy in 2..gh - 2 {
            for gx in 2..gw - 2 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    continue;
                }
                let dw_dx = self.curl[i + 1].abs() - self.curl[i - 1].abs();
                let dw_dy = self.curl[i + gw].abs() - self.curl[i - gw].abs();
                let mag = dw_dx.abs() + dw_dy.abs();
                if mag > 8 {
                    let nx = dw_dx * 256 / mag;
                    let ny = dw_dy * 256 / mag;
                    let c = self.curl[i];
                    let fx = (ny * c * VORT_EPS) >> 16;
                    let fy = (-nx * c * VORT_EPS) >> 16;
                    self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) + fx);
                    self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) + fy);
                }
            }
        }

        // 3. Incompressible projection (4 Red-Black Gauss-Seidel iters, branchless interior).
        self.project();

        // 4. Semi-Lagrangian integer advection for velocity + all 6 density/tracer channels.
        self.advect_vel();
        // Copy velocities to scratch? No, `vx_tmp`/`vy_tmp` now hold advected velocities; swap in!
        core::mem::swap(&mut self.vx, &mut self.vx_tmp);
        core::mem::swap(&mut self.vy, &mut self.vy_tmp);
        self.project();

        // Each species gets its own diffusion & decay personality!
        self.advect_scalar_miasma();
        self.advect_scalar_brine();
        self.advect_scalar_ether();
        self.advect_scalar_steam();
        self.advect_scalar_flame();
        self.advect_scalar_gust();

        // 5. Sleep check (keeps non-gas matches at 0 cost once clouds dissipate).
        let mut max_d = 0u16;
        let mut max_v = 0i32;
        for i in 0..GAS_N {
            let d = self.miasma[i]
                .max(self.brine[i])
                .max(self.ether[i])
                .max(self.steam[i])
                .max(self.flame[i])
                .max(self.gust[i]);
            if d > max_d {
                max_d = d;
            }
            let v = i32::from(self.vx[i]).abs().max(i32::from(self.vy[i]).abs());
            if v > max_v {
                max_v = v;
            }
        }
        let still_active = self.demo || max_d >= SLEEP_DENS || max_v >= SLEEP_VEL;
        (still_active, ignites)
    }

    fn project(&mut self) {
        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.div[i] = 0;
                    self.press[i] = 0;
                    continue;
                }
                let vx_l = if self.solid[i - 1] != 0 {
                    0
                } else {
                    i32::from(self.vx[i - 1])
                };
                let vx_r = if self.solid[i + 1] != 0 {
                    0
                } else {
                    i32::from(self.vx[i + 1])
                };
                let vy_u = if self.solid[i - gw] != 0 {
                    0
                } else {
                    i32::from(self.vy[i - gw])
                };
                let vy_d = if self.solid[i + gw] != 0 {
                    0
                } else {
                    i32::from(self.vy[i + gw])
                };
                self.div[i] = -((vx_r - vx_l) + (vy_d - vy_u)) >> 1;
            }
        }
        for _ in 0..GS_ITERS {
            for color in 0..2 {
                for gy in 1..gh - 1 {
                    let start_x = 1 + ((gy + color) & 1);
                    let mut gx = start_x;
                    while gx < gw - 1 {
                        let i = Self::idx(gx, gy);
                        if self.solid[i] == 0 {
                            let s_l = self.solid[i - 1];
                            let s_r = self.solid[i + 1];
                            let s_u = self.solid[i - gw];
                            let s_d = self.solid[i + gw];
                            let p = if (s_l | s_r | s_u | s_d) == 0 {
                                (self.div[i]
                                    + i32::from(self.press[i - 1])
                                    + i32::from(self.press[i + 1])
                                    + i32::from(self.press[i - gw])
                                    + i32::from(self.press[i + gw]))
                                    >> 2
                            } else {
                                let mut sum = self.div[i];
                                let mut cnt = 0i32;
                                if s_l == 0 {
                                    sum += i32::from(self.press[i - 1]);
                                    cnt += 1;
                                }
                                if s_r == 0 {
                                    sum += i32::from(self.press[i + 1]);
                                    cnt += 1;
                                }
                                if s_u == 0 {
                                    sum += i32::from(self.press[i - gw]);
                                    cnt += 1;
                                }
                                if s_d == 0 {
                                    sum += i32::from(self.press[i + gw]);
                                    cnt += 1;
                                }
                                if cnt > 0 { sum / cnt } else { 0 }
                            };
                            self.press[i] = p.clamp(-MAX_PRESS, MAX_PRESS) as i16;
                        }
                        gx += 2;
                    }
                }
            }
        }
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.vx[i] = 0;
                    self.vy[i] = 0;
                    continue;
                }
                let p_c = i32::from(self.press[i]);
                let p_l = if self.solid[i - 1] != 0 {
                    p_c
                } else {
                    i32::from(self.press[i - 1])
                };
                let p_r = if self.solid[i + 1] != 0 {
                    p_c
                } else {
                    i32::from(self.press[i + 1])
                };
                let p_u = if self.solid[i - gw] != 0 {
                    p_c
                } else {
                    i32::from(self.press[i - gw])
                };
                let p_d = if self.solid[i + gw] != 0 {
                    p_c
                } else {
                    i32::from(self.press[i + gw])
                };
                self.vx[i] = Self::clamp_vel(i32::from(self.vx[i]) - ((p_r - p_l) >> 1));
                self.vy[i] = Self::clamp_vel(i32::from(self.vy[i]) - ((p_d - p_u) >> 1));
            }
        }
    }

    #[inline]
    fn sample_back_cell(&self, gx: usize, gy: usize) -> (usize, usize, i32, i32) {
        let i = Self::idx(gx, gy);
        let max_x = (i32::from(GAS_W) - 2) * FX_ONE + 128;
        let max_y = (i32::from(GAS_H) - 2) * FX_ONE + 128;
        let bx = (gx as i32 * FX_ONE - i32::from(self.vx[i])).clamp(FX_ONE, max_x);
        let by = (gy as i32 * FX_ONE - i32::from(self.vy[i])).clamp(FX_ONE, max_y);
        let x0 = (bx >> 8) as usize;
        let y0 = (by >> 8) as usize;
        let fx = bx & 0xFF;
        let fy = by & 0xFF;
        (x0, y0, fx, fy)
    }

    #[inline]
    fn bilerp_i16(
        field: &[i16],
        solid: &[u8],
        x0: usize,
        y0: usize,
        fx: i32,
        fy: i32,
        fb: i32,
    ) -> i32 {
        let gw = usize::from(GAS_W);
        let i00 = y0 * gw + x0;
        let i10 = i00 + 1;
        let i01 = i00 + gw;
        let i11 = i01 + 1;
        let v00 = if solid[i00] != 0 {
            fb
        } else {
            i32::from(field[i00])
        };
        let v10 = if solid[i10] != 0 {
            fb
        } else {
            i32::from(field[i10])
        };
        let v01 = if solid[i01] != 0 {
            fb
        } else {
            i32::from(field[i01])
        };
        let v11 = if solid[i11] != 0 {
            fb
        } else {
            i32::from(field[i11])
        };
        let top = v00 * (256 - fx) + v10 * fx;
        let bot = v01 * (256 - fx) + v11 * fx;
        let num = top * (256 - fy) + bot * fy;
        (num + 32768) >> 16
    }

    #[inline]
    fn bilerp_u16(
        field: &[u16],
        solid: &[u8],
        x0: usize,
        y0: usize,
        fx: i32,
        fy: i32,
        fb: i32,
    ) -> i32 {
        let gw = usize::from(GAS_W);
        let i00 = y0 * gw + x0;
        let i10 = i00 + 1;
        let i01 = i00 + gw;
        let i11 = i01 + 1;
        let v00 = if solid[i00] != 0 {
            fb
        } else {
            i32::from(field[i00])
        };
        let v10 = if solid[i10] != 0 {
            fb
        } else {
            i32::from(field[i10])
        };
        let v01 = if solid[i01] != 0 {
            fb
        } else {
            i32::from(field[i01])
        };
        let v11 = if solid[i11] != 0 {
            fb
        } else {
            i32::from(field[i11])
        };
        let top = v00 * (256 - fx) + v10 * fx;
        let bot = v01 * (256 - fx) + v11 * fx;
        let num = top * (256 - fy) + bot * fy;
        (num + 32768) >> 16
    }

    fn advect_vel(&mut self) {
        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.vx_tmp[i] = 0;
                    self.vy_tmp[i] = 0;
                    continue;
                }
                let (x0, y0, fx, fy) = self.sample_back_cell(gx, gy);
                let nvx = Self::bilerp_i16(&self.vx, &self.solid, x0, y0, fx, fy, 0);
                let nvy = Self::bilerp_i16(&self.vy, &self.solid, x0, y0, fx, fy, 0);
                self.vx_tmp[i] = Self::clamp_vel(nvx);
                self.vy_tmp[i] = Self::clamp_vel(nvy);
            }
        }
    }

    fn advect_scalar_miasma(&mut self) {
        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);
        self.o_tmp.copy_from_slice(&self.owner);
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.d_tmp[i] = 0;
                    continue;
                }
                let (x0, y0, fx, fy) = self.sample_back_cell(gx, gy);
                let fb = i32::from(self.miasma[i]);
                let adv = Self::bilerp_u16(&self.miasma, &self.solid, x0, y0, fx, fy, fb);
                // Slow outward creep diffusion + very low decay so rooms stay ominous.
                let lap = i32::from(self.miasma[i - 1])
                    + i32::from(self.miasma[i + 1])
                    + i32::from(self.miasma[i - gw])
                    + i32::from(self.miasma[i + gw])
                    - 4 * fb;
                let next = (adv + (lap >> 5)) * 254 / 256;
                self.d_tmp[i] = Self::clamp_dens(next - 1);
                let src = Self::idx(x0, y0);
                if self.miasma[src] > 180 && self.owner[src] != NO_SEAT {
                    self.o_tmp[i] = self.owner[src];
                }
            }
        }
        core::mem::swap(&mut self.miasma, &mut self.d_tmp);
        core::mem::swap(&mut self.owner, &mut self.o_tmp);
    }

    fn advect_scalar_brine(&mut self) {
        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);
        self.o_tmp.copy_from_slice(&self.owner);
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.d_tmp[i] = 0;
                    continue;
                }
                let (x0, y0, fx, fy) = self.sample_back_cell(gx, gy);
                let fb = i32::from(self.brine[i]);
                let adv = Self::bilerp_u16(&self.brine, &self.solid, x0, y0, fx, fy, fb);
                // High cohesion (no lateral blur) + ultra-slow decay so pits stay poisoned!
                let next = adv * 255 / 256;
                self.d_tmp[i] = Self::clamp_dens(next - 1);
                let src = Self::idx(x0, y0);
                if self.brine[src] > 200 && self.owner[src] != NO_SEAT {
                    self.o_tmp[i] = self.owner[src];
                }
            }
        }
        core::mem::swap(&mut self.brine, &mut self.d_tmp);
        core::mem::swap(&mut self.owner, &mut self.o_tmp);
    }

    fn advect_scalar_ether(&mut self) {
        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);
        self.o_tmp.copy_from_slice(&self.owner);
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.d_tmp[i] = 0;
                    continue;
                }
                let (x0, y0, fx, fy) = self.sample_back_cell(gx, gy);
                let fb = i32::from(self.ether[i]);
                let adv = Self::bilerp_u16(&self.ether, &self.solid, x0, y0, fx, fy, fb);
                let lap = i32::from(self.ether[i - 1])
                    + i32::from(self.ether[i + 1])
                    + i32::from(self.ether[i - gw])
                    + i32::from(self.ether[i + gw])
                    - 4 * fb;
                let next = (adv + (lap >> 6)) * 254 / 256;
                self.d_tmp[i] = Self::clamp_dens(next - 2);
                let src = Self::idx(x0, y0);
                if self.ether[src] > 180 && self.owner[src] != NO_SEAT {
                    self.o_tmp[i] = self.owner[src];
                }
            }
        }
        core::mem::swap(&mut self.ether, &mut self.d_tmp);
        core::mem::swap(&mut self.owner, &mut self.o_tmp);
    }

    fn advect_scalar_steam(&mut self) {
        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.d_tmp[i] = 0;
                    continue;
                }
                let (x0, y0, fx, fy) = self.sample_back_cell(gx, gy);
                let fb = i32::from(self.steam[i]);
                let adv = Self::bilerp_u16(&self.steam, &self.solid, x0, y0, fx, fy, fb);
                // Billowing expansion + faster dissipation than miasma/brine.
                let lap = i32::from(self.steam[i - 1])
                    + i32::from(self.steam[i + 1])
                    + i32::from(self.steam[i - gw])
                    + i32::from(self.steam[i + gw])
                    - 4 * fb;
                let next = (adv + (lap >> 4)) * 249 / 256;
                self.d_tmp[i] = Self::clamp_dens(next - 6);
            }
        }
        core::mem::swap(&mut self.steam, &mut self.d_tmp);
    }

    fn advect_scalar_flame(&mut self) {
        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.d2_tmp[i] = 0;
                    continue;
                }
                let (x0, y0, fx, fy) = self.sample_back_cell(gx, gy);
                let fb = i32::from(self.flame[i]);
                let adv = Self::bilerp_u16(&self.flame, &self.solid, x0, y0, fx, fy, fb);
                let next = adv * 238 / 256;
                self.d2_tmp[i] = Self::clamp_dens(next - 18);
            }
        }
        core::mem::swap(&mut self.flame, &mut self.d2_tmp);
    }

    fn advect_scalar_gust(&mut self) {
        let gw = usize::from(GAS_W);
        let gh = usize::from(GAS_H);
        for gy in 1..gh - 1 {
            for gx in 1..gw - 1 {
                let i = Self::idx(gx, gy);
                if self.solid[i] != 0 {
                    self.d2_tmp[i] = 0;
                    continue;
                }
                let (x0, y0, fx, fy) = self.sample_back_cell(gx, gy);
                let fb = i32::from(self.gust[i]);
                let adv = Self::bilerp_u16(&self.gust, &self.solid, x0, y0, fx, fy, fb);
                let next = adv * 236 / 256;
                self.d2_tmp[i] = Self::clamp_dens(next - 12);
            }
        }
        core::mem::swap(&mut self.gust, &mut self.d2_tmp);
    }

    /// Reads `(vx, vy, miasma, brine, ether, steam, flame, owner)` at world pixel `(wx, wy)`.
    #[inline]
    pub fn sample_world(
        &self,
        wx: i32,
        wy: i32,
        world_w: u16,
        world_h: u16,
    ) -> (i16, i16, u16, u16, u16, u16, u16, u8) {
        let (gx, gy) = Self::world_to_gas(wx, wy, world_w, world_h);
        let i = Self::idx(gx as usize, gy as usize);
        (
            self.vx[i],
            self.vy[i],
            self.miasma[i],
            self.brine[i],
            self.ether[i],
            self.steam[i],
            self.flame[i],
            self.owner[i],
        )
    }
}

/// Deterministic integer square root (floor).
#[inline]
fn isqrt(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

// -----------------------------------------------------------------------------
// Sim integration helpers

use crate::sim::Sim;
use crate::sim::actors::{clamp_speed, seat};
use crate::sim::ca::{cell_rng, tick_key};
use crate::tables::StatusKind;
use crate::{DamageCause, SeatId, SimEvent};

const SALT_GAS: u64 = 0x4741_535F_4649_454C;

impl Sim {
    /// Returns a read-only snapshot of the active gas fluid field, or `None` when idle.
    pub fn gas_snapshot(&self) -> Option<GasSnapshot> {
        self.state.gas.as_ref().map(|g| g.snapshot(self.state.tick))
    }

    /// Enables or disables the four-species gas showcase loop (used by `--gas-demo`).
    pub fn set_gas_demo(&mut self, on: bool) {
        if on {
            let g = self.ensure_gas();
            g.demo = true;
            g.demo_tick = 0;
        } else if let Some(g) = self.state.gas.as_mut() {
            g.demo = false;
        }
    }

    /// Lazily allocates `State::gas` and refreshes its obstacle mask if needed.
    pub(super) fn ensure_gas(&mut self) -> &mut GasField {
        let (w, h) = (self.state.w, self.state.h);
        if self.state.gas.is_none() {
            let mut g = GasField::new();
            g.sync_mask(&self.state.cells, w, h, self.mats.as_ref());
            self.state.gas = Some(g);
        }
        let g = self.state.gas.as_mut().expect("gas allocated above");
        if g.mask_dirty || g.last_world_w != w || g.last_world_h != h {
            g.sync_mask(&self.state.cells, w, h, self.mats.as_ref());
        }
        g
    }

    /// Flags the gas obstacle mask for refresh when terrain changes (only if gas is active).
    #[inline]
    pub(super) fn mark_gas_mask_dirty(&mut self) {
        if let Some(g) = self.state.gas.as_mut() {
            g.mask_dirty = true;
        }
    }

    /// Emits a gas fluid cloud from a spell rune or reaction.
    pub(super) fn emit_gas(
        &mut self,
        species: GasSpecies,
        wx: i32,
        wy: i32,
        rad_g: u8,
        amount: u16,
        by: u8,
    ) {
        let (w, h) = (self.state.w, self.state.h);
        self.ensure_gas()
            .emit_species(species, wx, wy, w, h, i32::from(rad_g), amount, by);
    }

    /// Injects a radial wind/pressure impulse into the gas field (e.g. `tempest_burst`).
    pub(super) fn gas_impulse_radial(
        &mut self,
        wx: i32,
        wy: i32,
        rad_g: u8,
        strength: u16,
        steam_amt: u16,
        gust_amt: u16,
        by: u8,
    ) {
        let (w, h) = (self.state.w, self.state.h);
        self.ensure_gas().inject_radial(
            wx,
            wy,
            w,
            h,
            i32::from(rad_g),
            i32::from(strength),
            0,
            steam_amt,
            gust_amt,
            by,
        );
    }

    /// Couples `Gust Wave` swift casts into the gas field (only wakes gas if already active
    /// OR keeps wind live briefly so players can immediately feel wind interaction).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn gas_gust_jet(
        &mut self,
        wx: i32,
        wy: i32,
        dir_x_q14: i32,
        dir_y_q14: i32,
        len_g: i32,
        rad_g: i32,
        strength: i32,
        gust_amt: u16,
    ) {
        if self.state.gas.is_none() {
            return;
        }
        let (w, h) = (self.state.w, self.state.h);
        self.ensure_gas().inject_jet(
            wx, wy, w, h, dir_x_q14, dir_y_q14, len_g, rad_g, strength, gust_amt,
        );
    }

    /// Couples explosions into active gas clouds (pressure blast + flame ignition + steam burst).
    pub(super) fn gas_on_explosion(&mut self, wx: i32, wy: i32, radius: u16, by: u8) {
        if self.state.gas.is_none() {
            return;
        }
        let (w, h) = (self.state.w, self.state.h);
        let rad_g = (i32::from(radius) / 5).clamp(2, 6);
        let strength = (i32::from(radius) * 42).clamp(260, 760);
        self.ensure_gas()
            .inject_radial(wx, wy, w, h, rad_g, strength, 2400, 900, 1200, by);
    }

    /// Condenses `Ether`/`Steam` into falling `Snow` CA flakes when hit by `Cryo`.
    pub(super) fn gas_on_cryo(&mut self, wx: i32, wy: i32, radius: i32) {
        if self.state.gas.is_none() {
            return;
        }
        let snow_mat = self
            .tables
            .materials
            .iter()
            .position(|m| m.name == "Snow")
            .and_then(|i| u8::try_from(i).ok())
            .map(crate::MatId);
        let (w, h) = (self.state.w, self.state.h);
        let rad_g = (radius / 8).clamp(2, 5);
        let pts = self.ensure_gas().cryo_condense(wx, wy, w, h, rad_g);
        if let Some(snow) = snow_mat {
            let key = tick_key(self.state.seed, self.state.tick, SALT_GAS ^ 1);
            for (sx, sy) in pts {
                if self.cell_mat(i32::from(sx), i32::from(sy)) == Some(crate::MatId::AIR) {
                    let c = self.new_cell(snow, cell_rng(key, sx, sy));
                    self.put(sx, sy, c);
                }
            }
        }
    }

    /// Discharges `lightning_arc` through any connected `Brine` pool, zapping Artificers inside.
    pub(super) fn gas_on_arc(&mut self, wx: i32, wy: i32, caster: SeatId, out: &mut Vec<SimEvent>) {
        if self.state.gas.is_none() {
            return;
        }
        let (w, h) = (self.state.w, self.state.h);
        let hits = self.ensure_gas().arc_electrify_brine(wx, wy, w, h);
        if hits.is_empty() {
            return;
        }
        let shock_targets: Vec<usize> = self
            .state
            .artificers
            .iter()
            .enumerate()
            .filter(|(_, a)| a.standing())
            .filter(|(_, a)| {
                let (ax, ay) = a.px();
                hits.iter()
                    .any(|&(hx, hy, _)| (hx - ax).abs() <= 14 && (hy - ay).abs() <= 16)
            })
            .map(|(i, _)| i)
            .collect();
        let t = self.tables.clone();
        for wi in shock_targets {
            super::status::hurt(
                &t,
                &mut self.state.artificers[wi],
                10,
                crate::DamageKind::Shock,
                DamageCause::Arc,
                Some(caster),
                out,
            );
        }
    }

    /// Steps the gas field, applies buoyancy/wind forces to Artificers and bodies, deals
    /// periodic species-specific hazard ticks, and ignites CA terrain from hot `flame` waves.
    pub(super) fn step_gas(&mut self, out: &mut Vec<SimEvent>) {
        if self.state.gas.is_none() {
            return;
        }
        let (w, h) = (self.state.w, self.state.h);
        let (still_active, ignites) = {
            let g = self.state.gas.as_mut().expect("checked is_some");
            if g.mask_dirty || g.last_world_w != w || g.last_world_h != h {
                g.sync_mask(&self.state.cells, w, h, self.mats.as_ref());
            }
            g.step(w, h)
        };

        // Ignite flammable CA cells touched by a hot gas combustion wave.
        if !ignites.is_empty() {
            let fire = self.tables.flags.burning_as;
            let key = tick_key(self.state.seed, self.state.tick, SALT_GAS ^ 2);
            for (ix, iy) in ignites {
                if fire == crate::MatId::AIR {
                    break;
                }
                if let Some(m) = self.cell_mat(ix, iy)
                    && m != crate::MatId::AIR
                {
                    let info = self.info(m);
                    if info.explosive || info.burn.is_some() {
                        let rr = cell_rng(key, ix as u16, iy as u16);
                        let c = self.new_cell(fire, rr);
                        self.put(ix as u16, iy as u16, c);
                    }
                }
            }
        }

        // Apply gas forces & periodic species hazard ticks to Artificers and projectiles.
        let tick = self.state.tick;
        let mut dmg_queue: Vec<(usize, u16, DamageCause, Option<SeatId>)> = Vec::new();
        {
            let g = self.state.gas.as_ref().expect("checked is_some");
            for (wi, a) in self.state.artificers.iter_mut().enumerate() {
                if !a.standing() {
                    continue;
                }
                let (ax, ay) = a.px();
                let (vx, vy, _miasma, brine, ether, steam, flame, owner) =
                    g.sample_world(ax, ay, w, h);
                let by = seat(owner);
                // Ether provides buoyant upward lift!
                if ether >= 900 {
                    let lift = (i32::from(ether) * 92 / i32::from(GAS_DENS_MAX)).max(24);
                    a.vy = clamp_speed(a.vy - lift);
                }
                // Steam violently shoves Artificers outward along velocity!
                if steam >= 850 {
                    let sx = i32::from(vx) / 3;
                    let sy = i32::from(vy) / 3;
                    a.vx = clamp_speed(a.vx + sx);
                    a.vy = clamp_speed(a.vy + sy);
                }
                // Periodic species hazards (fairly bounded & attributed).
                if flame >= 1500 && tick.is_multiple_of(12) {
                    dmg_queue.push((
                        wi,
                        4,
                        DamageCause::Status {
                            stain: StatusKind::Burning as u8,
                        },
                        by,
                    ));
                } else if brine >= 1200 && tick.is_multiple_of(20) {
                    dmg_queue.push((
                        wi,
                        2,
                        DamageCause::Status {
                            stain: StatusKind::Choking as u8,
                        },
                        by,
                    ));
                } else if steam >= 1900 && tick.is_multiple_of(24) {
                    dmg_queue.push((
                        wi,
                        1,
                        DamageCause::Status {
                            stain: StatusKind::Burning as u8,
                        },
                        by,
                    ));
                }
            }
            for b in &mut self.state.bodies {
                if !b.live() {
                    continue;
                }
                let (bx, by) = (b.x >> 8, b.y >> 8);
                let (vx, vy, _m, _br, ether, steam, _fl, _own) = g.sample_world(bx, by, w, h);
                if ether >= 900 {
                    let lift = (i32::from(ether) * 72 / i32::from(GAS_DENS_MAX)).max(18);
                    b.vy = clamp_speed(b.vy - lift);
                }
                if steam >= 850 || vx.abs() > 140 || vy.abs() > 140 {
                    b.vx = clamp_speed(b.vx + i32::from(vx) / 5);
                    b.vy = clamp_speed(b.vy + i32::from(vy) / 5);
                }
            }
        }
        let t = self.tables.clone();
        for (wi, amt, cause, by) in dmg_queue {
            let kind = match cause {
                DamageCause::Status { stain } if stain == StatusKind::Choking as u8 => {
                    crate::DamageKind::Choke
                }
                _ => crate::DamageKind::Burn,
            };
            super::status::hurt(
                &t,
                &mut self.state.artificers[wi],
                amt,
                kind,
                cause,
                by,
                out,
            );
        }

        if !still_active {
            self.state.gas = None;
        }
    }
}

/// Validates an untrusted `GasField` inside a restored snapshot.
pub(super) fn validate_gas_field(g: &GasField) -> Result<(), crate::RestoreError> {
    let ok_len = g.solid.len() == GAS_N
        && g.vx.len() == GAS_N
        && g.vy.len() == GAS_N
        && g.press.len() == GAS_N
        && g.miasma.len() == GAS_N
        && g.brine.len() == GAS_N
        && g.ether.len() == GAS_N
        && g.steam.len() == GAS_N
        && g.flame.len() == GAS_N
        && g.gust.len() == GAS_N
        && g.owner.len() == GAS_N;
    if !ok_len {
        return Err(crate::RestoreError::Malformed);
    }
    if g.solid.iter().any(|&s| s > 1)
        || g.vx.iter().any(|&v| i32::from(v).abs() > MAX_VEL)
        || g.vy.iter().any(|&v| i32::from(v).abs() > MAX_VEL)
        || g.press.iter().any(|&p| i32::from(p).abs() > MAX_PRESS)
        || g.miasma.iter().any(|&d| d > GAS_DENS_MAX)
        || g.brine.iter().any(|&d| d > GAS_DENS_MAX)
        || g.ether.iter().any(|&d| d > GAS_DENS_MAX)
        || g.steam.iter().any(|&d| d > GAS_DENS_MAX)
        || g.flame.iter().any(|&d| d > GAS_DENS_MAX)
        || g.gust.iter().any(|&d| d > GAS_DENS_MAX)
    {
        return Err(crate::RestoreError::Malformed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MatchInit, Tables, TickInput};
    use std::sync::Arc;

    fn test_sim() -> Sim {
        let t = Arc::new(Tables::phase1_stub());
        let mut init = MatchInit::duel(7, &t);
        init.config.mode = crate::MatchMode::Sandbox;
        init.seats.truncate(1);
        init.level.w = 512;
        init.level.h = 288;
        init.level.cells = vec![crate::MatId::AIR; 512 * 288];
        for x in 0..512 {
            init.level.cells[280 * 512 + x] = crate::MatId(1);
        }
        Sim::new(t, &init).expect("sim")
    }

    fn centroid_y(field: &[u16]) -> i64 {
        let (mut num, mut den) = (0i64, 0i64);
        for gy in 0..usize::from(GAS_H) {
            for gx in 0..usize::from(GAS_W) {
                let d = i64::from(field[gy * usize::from(GAS_W) + gx]);
                num += d * gy as i64;
                den += d;
            }
        }
        if den == 0 { 0 } else { num * 100 / den }
    }

    #[test]
    fn brine_sinks_while_ether_rises() {
        let mut sim = test_sim();
        sim.emit_gas(GasSpecies::Brine, 180, 140, 3, 3600, 0);
        sim.emit_gas(GasSpecies::Ether, 330, 140, 3, 3600, 0);
        let y0_b = centroid_y(&sim.gas_snapshot().unwrap().brine);
        let y0_e = centroid_y(&sim.gas_snapshot().unwrap().ether);
        let mut out = Vec::new();
        for _ in 0..45 {
            sim.tick(TickInput::default(), &mut out);
        }
        let snap = sim.gas_snapshot().unwrap();
        let y1_b = centroid_y(&snap.brine);
        let y1_e = centroid_y(&snap.ether);
        assert!(
            y1_b > y0_b + 300,
            "Brine must sink noticeably: {y0_b} -> {y1_b}"
        );
        assert!(
            y1_e < y0_e - 300,
            "Ether must rise noticeably: {y0_e} -> {y1_e}"
        );
    }

    #[test]
    fn miasma_ignites_into_flame_and_brine_boils_to_steam() {
        let mut sim = test_sim();
        sim.emit_gas(GasSpecies::Miasma, 200, 140, 3, 3400, 0);
        sim.emit_gas(GasSpecies::Brine, 340, 140, 3, 3400, 0);
        sim.gas_on_explosion(200, 140, 12, 0);
        sim.gas_on_explosion(340, 140, 12, 0);
        let mut out = Vec::new();
        for _ in 0..6 {
            sim.tick(TickInput::default(), &mut out);
        }
        let snap = sim.gas_snapshot().unwrap();
        let flame_sum: u64 = snap.flame.iter().map(|&v| u64::from(v)).sum();
        let steam_sum: u64 = snap.steam.iter().map(|&v| u64::from(v)).sum();
        assert!(
            flame_sum > 5000,
            "Miasma must ignite into flame wave: {flame_sum}"
        );
        assert!(
            steam_sum > 4000,
            "Brine must flash-boil into steam: {steam_sum}"
        );
    }

    #[test]
    fn brine_conducts_lightning_and_damages_artificer_in_pool() {
        let mut sim = test_sim();
        let (ax, ay) = sim.state.artificers[0].px();
        let hp0 = sim.state.artificers[0].hp;
        sim.emit_gas(GasSpecies::Brine, ax, ay, 4, 3400, 0);
        let mut out = Vec::new();
        sim.gas_on_arc(ax - 24, ay, SeatId(0), &mut out);
        assert!(
            sim.state.artificers[0].hp < hp0,
            "lightning through Brine pool must shock Artificer inside"
        );
    }

    #[test]
    fn snapshot_restore_round_trips_active_gas_and_rejects_corrupt_gas() {
        let mut sim = test_sim();
        assert!(sim.gas_snapshot().is_none(), "idle sim has no gas field");
        sim.emit_gas(GasSpecies::Miasma, 256, 140, 3, 3000, 0);
        let mut out = Vec::new();
        sim.tick(TickInput::default(), &mut out);
        let h1 = sim.state_hash();
        let bytes = sim.snapshot();
        let mut restored = Sim::restore(sim.tables.clone(), &bytes).expect("restore");
        assert_eq!(
            restored.state_hash(),
            h1,
            "active gas snapshot hash mismatch"
        );

        // Reject hostile out-of-range density.
        let mut bad = sim.state.gas.clone().unwrap();
        bad.miasma[100] = GAS_DENS_MAX + 50;
        assert!(validate_gas_field(&bad).is_err());
    }
}
